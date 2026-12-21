//! Voice session controller: coordinates audio I/O, the realtime provider, barge-in, transcript
//! events, and delegated task handoffs to bravebot's planner.

use crate::audio::{AudioError, AudioIO, CpalAudio, SAMPLE_RATE};
use crate::config::{VoiceConfig, VoiceProviderKind};
use crate::openai::OpenAiRealtime;
use crate::provider::{ClientCommand, ProviderEvent, VoiceError, VoiceProvider};
use crate::queue::{Lane, PushError, Queue};
use crate::reply::Replies;
use bravebot_core::capability::{Capability, CapabilitySet};
use bravebot_core::event::{NullSink, Sink};
use bravebot_core::label::Label;
use bravebot_core::permissions::Permissions;
use bravebot_core::policy::{Policy, ReleasePlan, Routing};
use bravebot_core::slot::SlotId;
use bravebot_core::value::Labelled;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::{self, JoinHandle};
use std::time::Duration;

/// Events waiting for the UI. Streaming assistant text deltas are dropped oldest first beyond
/// this; every other event is kept, and a UI that lets this many of them wait ends the session
/// with an error rather than growing the queue ([`crate::queue`]).
const EVENT_BOUND: usize = 256;

/// Commands waiting for the session loop, which drains them every few milliseconds. None is
/// dropped; `Stop` is queued past the bound.
const COMMAND_BOUND: usize = 64;

/// Chunk size for outgoing microphone audio (~100 ms at 24 kHz).
const MIC_CHUNK_SAMPLES: usize = (SAMPLE_RATE as usize) / 10;

/// Small sleep when neither audio nor provider had work, to avoid spinning a core.
const IDLE_SLEEP: Duration = Duration::from_millis(5);

/// The one slot the release plan of a voice session names: the planner's reply to a task the
/// voice model handed over, on its way back to the voice model.
pub const TASK_RESULT_SLOT: &str = "task_result";

/// What the voice model is told when the release gate refuses a task's reply.
///
/// Written by the driver and never derived from the reply, so the voice model is not left
/// waiting for a result that will not come.
pub const TASK_RESULT_WITHHELD: &str =
    "The result of the task could not be released to the voice session.";

/// What the release plan of a voice session allows: one slot, [`TASK_RESULT_SLOT`], released
/// from the label the planner's reply may carry to the voice model. The plan is fixed before
/// any reply exists, so a reply cannot nominate another slot or another place for itself. The
/// caller caps the reply's length before it reaches the session.
fn task_result_plan() -> ReleasePlan {
    ReleasePlan::new().allow(SlotId::new(TASK_RESULT_SLOT))
}

/// Pass a task's reply through the session's release gate.
///
/// The reply is labelled untrusted and private, because the session cannot know what the
/// planner's context held: it may hold content read from files, the web or command output. The
/// text is read only where the plan names the slot, and the gate records the release in the
/// trail. Where the slot is not in the plan the gate refuses and the driver's fixed sentence is
/// sent in its place. Nothing here looks at the bytes of the reply.
fn release_task_result<S: Sink>(policy: Option<&mut Policy<'_, S>>, summary: String) -> String {
    let Some(policy) = policy else {
        return TASK_RESULT_WITHHELD.to_string();
    };
    let labelled = Labelled::new(summary, Label::untrusted_private());
    match policy.declassify(&SlotId::new(TASK_RESULT_SLOT), labelled.label()) {
        Ok(proof) => labelled.declassify(&proof),
        Err(_) => TASK_RESULT_WITHHELD.to_string(),
    }
}

/// Observable state of the voice-to-voice session.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum VoiceState {
    #[default]
    Off,
    Connecting,
    Listening,
    UserSpeaking,
    Thinking,
    Speaking,
    DelegatedTask,
    Muted,
}

impl VoiceState {
    /// Whether a voice session is active (any state other than `Off`).
    pub const fn is_active(self) -> bool {
        !matches!(self, Self::Off)
    }

    /// Short human-readable label for indicators and `/voice status`.
    pub const fn label(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Connecting => "connecting",
            Self::Listening => "listening",
            Self::UserSpeaking => "hearing you",
            Self::Thinking => "thinking",
            Self::Speaking => "speaking",
            Self::DelegatedTask => "running task",
            Self::Muted => "muted",
        }
    }
}

/// Events emitted by the voice session to the UI (TUI, desktop, etc.).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VoiceEvent {
    StateChanged(VoiceState),
    UserSaid(String),
    AssistantDelta(String),
    AssistantSaid(String),
    RunTask {
        call_id: String,
        task: String,
    },
    Error(String),
    /// The microphone or speaker could not be opened, or stopped working. The session ends with
    /// this, then `StateChanged(Off)` and `Stopped`, and the caller carries on without voice, as
    /// a text session. Holds the audio layer's own description of what failed.
    AudioUnavailable(String),
    Stopped,
}

impl Lane for VoiceEvent {
    fn droppable(&self) -> bool {
        matches!(self, Self::AssistantDelta(_))
    }
}

/// Commands sent from the UI to the running voice session thread.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VoiceCommand {
    SetMuted(bool),
    TaskCompleted { call_id: String, summary: String },
    Stop,
}

impl Lane for VoiceCommand {
    fn droppable(&self) -> bool {
        false
    }

    fn urgent(&self) -> bool {
        matches!(self, Self::Stop)
    }
}

/// The session's side of the event queue. A send that finds the queue full of events that may not
/// be dropped sets `overflowed`, which ends the session loop with an error.
struct Events {
    queue: Queue<VoiceEvent>,
    overflowed: AtomicBool,
}

impl Events {
    fn new() -> Self {
        Self {
            queue: Queue::new(EVENT_BOUND),
            overflowed: AtomicBool::new(false),
        }
    }

    fn send(&self, event: VoiceEvent) {
        if self.queue.push(event) == Err(PushError::Full) {
            self.overflowed.store(true, Ordering::Release);
        }
    }

    fn overflowed(&self) -> bool {
        self.overflowed.load(Ordering::Acquire)
    }

    /// The closing events, queued past the bound so the UI always sees the session end.
    fn finish(&self, closing: Option<VoiceEvent>) {
        if let Some(event) = closing {
            self.queue.push_final(event);
        }
        self.queue
            .push_final(VoiceEvent::StateChanged(VoiceState::Off));
        self.queue.push_final(VoiceEvent::Stopped);
    }
}

/// Connect the provider `config.provider` names. The match has no wildcard arm, so a provider
/// added to [`VoiceProviderKind`] does not compile until it is connected here.
fn connect_provider<S: Sink>(
    config: &VoiceConfig,
    permissions: &Permissions,
    sink: &mut S,
) -> Result<Box<dyn VoiceProvider>, VoiceError> {
    match config.provider {
        VoiceProviderKind::OpenAiRealtime => OpenAiRealtime::connect(config, permissions, sink)
            .map(|provider| Box::new(provider) as Box<dyn VoiceProvider>),
    }
}

/// Handle to a running background voice-to-voice session.
pub struct VoiceHandle {
    model: String,
    voice: String,
    commands: Arc<Queue<VoiceCommand>>,
    events: Arc<Events>,
    worker: Option<JoinHandle<()>>,
}

impl std::fmt::Debug for VoiceHandle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("VoiceHandle")
            .field("model", &self.model)
            .field("voice", &self.voice)
            .finish()
    }
}

impl VoiceHandle {
    /// Start a live voice session asynchronously on a background worker thread.
    ///
    /// Returns immediately in [`VoiceState::Connecting`] so the caller's event loop never blocks
    /// on audio-device setup, DNS, TCP connect, or the TLS/WebSocket handshake. Connection and
    /// connection failures are delivered as [`VoiceEvent::Error`] and audio failures as
    /// [`VoiceEvent::AudioUnavailable`], each followed by [`VoiceEvent::Stopped`].
    ///
    /// The connection is made under `permissions`, the session's rules, and its gate decisions, and
    /// those of the voice loop after it, go to `sink`, the session's trace (NET-14).
    pub fn start_live<S: Sink + Send + 'static>(
        config: VoiceConfig,
        permissions: Permissions,
        sink: S,
    ) -> Self {
        Self::start_live_with(config, permissions, sink, || {
            CpalAudio::open().map(|audio| Box::new(audio) as Box<dyn AudioIO>)
        })
    }

    /// [`VoiceHandle::start_live`] with the audio device opened by `open_audio` on the worker
    /// thread, so a caller without a sound device can still start the live connection.
    pub fn start_live_with<S, A>(
        config: VoiceConfig,
        permissions: Permissions,
        mut sink: S,
        open_audio: A,
    ) -> Self
    where
        S: Sink + Send + 'static,
        A: FnOnce() -> Result<Box<dyn AudioIO>, AudioError> + Send + 'static,
    {
        let model = config.model.clone();
        let voice = config.voice.clone();
        let commands = Arc::new(Queue::new(COMMAND_BOUND));
        let events = Arc::new(Events::new());
        let (cmd_rx, event_tx) = (Arc::clone(&commands), Arc::clone(&events));

        let worker = thread::Builder::new()
            .name("bravebot-voice".to_string())
            .spawn(move || {
                event_tx.send(VoiceEvent::StateChanged(VoiceState::Connecting));
                let audio = match open_audio() {
                    Ok(audio) => audio,
                    Err(err) => {
                        event_tx.finish(Some(VoiceEvent::AudioUnavailable(err.to_string())));
                        return;
                    }
                };
                if matches!(cmd_rx.pop(), Some(VoiceCommand::Stop)) {
                    event_tx.finish(None);
                    return;
                }
                let provider = match connect_provider(&config, &permissions, &mut sink) {
                    Ok(provider) => provider,
                    Err(err) => {
                        event_tx.finish(Some(VoiceEvent::Error(err.to_string())));
                        return;
                    }
                };
                run_voice_loop(
                    provider,
                    audio,
                    &cmd_rx,
                    &event_tx,
                    task_result_plan(),
                    &mut sink,
                );
            })
            .ok();

        Self {
            model,
            voice,
            commands,
            events,
            worker,
        }
    }

    /// Start a voice session with an injectable [`VoiceProvider`] and [`AudioIO`].
    pub fn start_with(
        provider: Box<dyn VoiceProvider>,
        audio: Box<dyn AudioIO>,
        model: String,
        voice: String,
    ) -> Self {
        Self::start_with_trail(provider, audio, model, voice, NullSink)
    }

    /// Like [`VoiceHandle::start_with`], recording the session's gate decisions to `sink`.
    pub fn start_with_trail<S: Sink + Send + 'static>(
        provider: Box<dyn VoiceProvider>,
        audio: Box<dyn AudioIO>,
        model: String,
        voice: String,
        sink: S,
    ) -> Self {
        Self::start_gated(provider, audio, model, voice, task_result_plan(), sink)
    }

    fn start_gated<S: Sink + Send + 'static>(
        provider: Box<dyn VoiceProvider>,
        audio: Box<dyn AudioIO>,
        model: String,
        voice: String,
        plan: ReleasePlan,
        mut sink: S,
    ) -> Self {
        let commands = Arc::new(Queue::new(COMMAND_BOUND));
        let events = Arc::new(Events::new());
        let (cmd_rx, event_tx) = (Arc::clone(&commands), Arc::clone(&events));

        let worker = thread::Builder::new()
            .name("bravebot-voice".to_string())
            .spawn(move || {
                run_voice_loop(provider, audio, &cmd_rx, &event_tx, plan, &mut sink);
            })
            .ok();

        Self {
            model,
            voice,
            commands,
            events,
            worker,
        }
    }

    /// The voice model name in use.
    pub fn model(&self) -> &str {
        &self.model
    }

    /// The voice persona name in use.
    pub fn voice(&self) -> &str {
        &self.voice
    }

    /// Non-blocking receive of the next [`VoiceEvent`].
    pub fn try_recv(&self) -> Option<VoiceEvent> {
        self.events.queue.pop()
    }

    /// Mute or unmute microphone capture.
    pub fn set_muted(&self, muted: bool) {
        drop(self.commands.push(VoiceCommand::SetMuted(muted)));
    }

    /// Deliver the planner's completed answer for a delegated `run_task` call.
    pub fn complete_task(&self, call_id: String, summary: String) {
        drop(
            self.commands
                .push(VoiceCommand::TaskCompleted { call_id, summary }),
        );
    }

    /// Signal the voice session to stop without blocking the caller's thread.
    ///
    /// Detaches the worker handle so stopping while connecting never stalls a UI event loop; the
    /// worker observes `Stop` (or channel disconnect) as soon as connect returns, closes the
    /// provider/audio, and exits.
    pub fn stop(&mut self) {
        self.commands.push_final(VoiceCommand::Stop);
        drop(self.worker.take());
    }

    /// Signal the voice session to stop and wait for its worker thread to exit.
    ///
    /// Intended for tests that inspect mock provider state after shutdown.
    pub fn stop_and_join(&mut self) {
        self.commands.push_final(VoiceCommand::Stop);
        if let Some(worker) = self.worker.take() {
            drop(worker.join());
        }
    }
}

impl Drop for VoiceHandle {
    fn drop(&mut self) {
        self.stop();
    }
}

fn emit_state(event_tx: &Events, current: &mut VoiceState, next: VoiceState) {
    if *current != next {
        *current = next;
        event_tx.send(VoiceEvent::StateChanged(next));
    }
}

#[expect(
    clippy::too_many_arguments,
    reason = "the loop's own state, passed on rather than bundled in a type used once"
)]
fn handle_provider_event(
    event: ProviderEvent,
    provider: &mut dyn VoiceProvider,
    audio: &mut dyn AudioIO,
    event_tx: &Events,
    state: &mut VoiceState,
    muted: bool,
    waiting_for_task: &mut bool,
    replies: &mut Replies,
) {
    match event {
        ProviderEvent::SessionReady { .. } => {
            let ready_state = if muted {
                VoiceState::Muted
            } else {
                VoiceState::Listening
            };
            emit_state(event_tx, state, ready_state);
        }
        ProviderEvent::UserSpeechStarted => {
            // Barge-in: stop what the person hears now, and tell the provider how much of the
            // reply that was. The speaker is read before it is cleared, so the heard duration is
            // what it had played.
            let barge_in = replies.barge_in(audio.pending_playback());
            audio.clear_playback();
            // The truncation is queued first and the cancel after it: both go to the front of
            // the outgoing queue, so the cancel is written first.
            if let Some((item_id, audio_end_ms)) = barge_in.truncate {
                drop(provider.send(ClientCommand::TruncateItem {
                    item_id,
                    audio_end_ms,
                }));
            }
            if barge_in.cancel {
                drop(provider.send(ClientCommand::CancelResponse));
            }
            if !*waiting_for_task {
                emit_state(event_tx, state, VoiceState::UserSpeaking);
            }
        }
        ProviderEvent::UserSpeechStopped => {
            if !*waiting_for_task {
                emit_state(event_tx, state, VoiceState::Thinking);
            }
        }
        ProviderEvent::UserTranscript { text, .. } => {
            event_tx.send(VoiceEvent::UserSaid(text));
        }
        ProviderEvent::AssistantTextDelta { delta, .. } => {
            event_tx.send(VoiceEvent::AssistantDelta(delta));
        }
        ProviderEvent::AssistantTextDone { response_id, text } => {
            replies.text_done(&response_id, text);
        }
        ProviderEvent::ResponseCreated { response_id } => {
            replies.created(response_id);
        }
        ProviderEvent::AssistantAudioDelta {
            response_id,
            item_id,
            samples,
        } => {
            // Audio of a response that was cancelled or has finished is not played and does not
            // change the state, so a reply the person spoke over does not start again.
            if replies.audio(&response_id, &item_id, samples.len()) {
                audio.queue_playback(&samples);
                if !*waiting_for_task {
                    emit_state(event_tx, state, VoiceState::Speaking);
                }
            }
        }
        ProviderEvent::AssistantAudioDone => {
            replies.audio_generated();
            if !*waiting_for_task {
                let rest = if muted {
                    VoiceState::Muted
                } else {
                    VoiceState::Listening
                };
                emit_state(event_tx, state, rest);
            }
        }
        ProviderEvent::ResponseDone { response_id } => {
            replies.response_ended(&response_id);
            if !*waiting_for_task {
                let rest = if muted {
                    VoiceState::Muted
                } else {
                    VoiceState::Listening
                };
                emit_state(event_tx, state, rest);
            }
        }
        ProviderEvent::TaskRequested { call_id, task } => {
            *waiting_for_task = true;
            emit_state(event_tx, state, VoiceState::DelegatedTask);
            event_tx.send(VoiceEvent::RunTask { call_id, task });
        }
        ProviderEvent::Error(message) => {
            event_tx.send(VoiceEvent::Error(message));
        }
    }
}

#[expect(clippy::too_many_lines, reason = "one loop of one voice session")]
fn run_voice_loop<S: Sink>(
    mut provider: Box<dyn VoiceProvider>,
    mut audio: Box<dyn AudioIO>,
    cmd_rx: &Queue<VoiceCommand>,
    event_tx: &Events,
    plan: ReleasePlan,
    sink: &mut S,
) {
    // The policy lives as long as the session so the trail holds every release. Routing is
    // never read here: the voice session sends no effect that content could steer. Beginning
    // fails only on empty routing, which is not the case; were it to fail, every reply is
    // withheld.
    let mut routing = Routing::new();
    routing.insert_trusted("task", "voice realtime session");
    let mut policy = Policy::begin(
        routing,
        plan,
        CapabilitySet::from_iter(std::iter::empty::<Capability>()),
        sink,
    )
    .ok();
    let mut state = VoiceState::Connecting;
    event_tx.send(VoiceEvent::StateChanged(state));

    let mut muted = false;
    let mut waiting_for_task = false;
    let mut replies = Replies::default();
    let mut mic_buf: Vec<i16> = Vec::with_capacity(MIC_CHUNK_SAMPLES * 2);
    let mut audio_lost: Option<VoiceEvent> = None;

    loop {
        // 1. Drain UI commands.
        let mut should_stop = false;
        loop {
            match cmd_rx.pop() {
                Some(VoiceCommand::Stop) => {
                    should_stop = true;
                    break;
                }
                Some(VoiceCommand::SetMuted(next_muted)) => {
                    muted = next_muted;
                    audio.set_muted(muted);
                    if muted {
                        mic_buf.clear();
                        if !waiting_for_task && state != VoiceState::Speaking {
                            emit_state(event_tx, &mut state, VoiceState::Muted);
                        }
                    } else if state == VoiceState::Muted {
                        emit_state(event_tx, &mut state, VoiceState::Listening);
                    }
                }
                Some(VoiceCommand::TaskCompleted { call_id, summary }) => {
                    waiting_for_task = false;
                    emit_state(event_tx, &mut state, VoiceState::Thinking);
                    let output = release_task_result(policy.as_mut(), summary);
                    if let Err(err) =
                        provider.send(ClientCommand::SendToolResult { call_id, output })
                    {
                        event_tx.send(VoiceEvent::Error(err.to_string()));
                        should_stop = true;
                        break;
                    }
                }
                None => break,
            }
        }
        if should_stop {
            break;
        }

        // A device that was removed, or kept failing, captures and plays nothing, which the
        // reads below cannot tell from silence.
        if let Some(err) = audio.failure() {
            audio_lost = Some(VoiceEvent::AudioUnavailable(err.to_string()));
            break;
        }

        // 2. Capture and forward microphone audio (unless muted or a delegated task is running).
        let mut did_work = false;
        if !muted && !waiting_for_task {
            audio.drain_mic(&mut mic_buf);
            if !mic_buf.is_empty() {
                did_work = true;
                while !mic_buf.is_empty() {
                    let take = mic_buf.len().min(MIC_CHUNK_SAMPLES);
                    let chunk: Vec<i16> = mic_buf.drain(..take).collect();
                    if let Err(err) = provider.send(ClientCommand::SendAudio(chunk)) {
                        event_tx.send(VoiceEvent::Error(err.to_string()));
                        should_stop = true;
                        break;
                    }
                }
                if should_stop {
                    break;
                }
            }
        } else {
            // Discard any residual captured audio while muted/delegating.
            mic_buf.clear();
            let mut discard = Vec::new();
            audio.drain_mic(&mut discard);
        }

        // 3. Poll provider events.
        match provider.poll() {
            Ok(Some(event)) => {
                did_work = true;
                handle_provider_event(
                    event,
                    provider.as_mut(),
                    audio.as_mut(),
                    event_tx,
                    &mut state,
                    muted,
                    &mut waiting_for_task,
                    &mut replies,
                );
            }
            Ok(None) => {}
            Err(VoiceError::Closed) => break,
            Err(err) => {
                event_tx.send(VoiceEvent::Error(err.to_string()));
                break;
            }
        }

        // 4. Record each reply once the speaker has played it, or the part of it that was heard.
        replies.played_out(audio.pending_playback());
        for text in replies.take_said() {
            event_tx.send(VoiceEvent::AssistantSaid(text));
        }

        if event_tx.overflowed() {
            break;
        }

        if !did_work {
            thread::sleep(IDLE_SLEEP);
        }
    }

    // Ending the session cuts the reply off where the speaker is.
    replies.barge_in(audio.pending_playback());
    for text in replies.take_said() {
        event_tx.send(VoiceEvent::AssistantSaid(text));
    }
    audio.clear_playback();
    provider.close();
    event_tx.finish(audio_lost.or_else(|| {
        event_tx.overflowed().then(|| {
            VoiceEvent::Error("the interface did not keep up with voice events".to_string())
        })
    }));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio::NullAudio;
    use bravebot_core::event::{Event, RecordingSink};
    use std::collections::VecDeque;
    use std::sync::mpsc::{self, Receiver, Sender};
    use std::sync::{Arc, Mutex};

    struct MockProvider {
        incoming: VecDeque<ProviderEvent>,
        sent: Arc<Mutex<Vec<ClientCommand>>>,
    }

    impl VoiceProvider for MockProvider {
        fn send(&mut self, cmd: ClientCommand) -> Result<(), VoiceError> {
            self.sent.lock().unwrap().push(cmd);
            Ok(())
        }

        fn poll(&mut self) -> Result<Option<ProviderEvent>, VoiceError> {
            Ok(self.incoming.pop_front())
        }

        fn close(&mut self) {}
    }

    fn drain_until<F>(handle: &VoiceHandle, mut pred: F) -> Vec<VoiceEvent>
    where
        F: FnMut(&VoiceEvent) -> bool,
    {
        let mut events = Vec::new();
        let deadline = std::time::Instant::now() + Duration::from_secs(2);
        while std::time::Instant::now() < deadline {
            if let Some(ev) = handle.try_recv() {
                let done = pred(&ev);
                events.push(ev);
                if done {
                    return events;
                }
            } else {
                thread::sleep(Duration::from_millis(5));
            }
        }
        events
    }

    #[test]
    fn voice_session_handles_transcripts_barge_in_and_delegated_task() {
        let sent = Arc::new(Mutex::new(Vec::new()));
        let provider = MockProvider {
            incoming: VecDeque::from([
                ProviderEvent::SessionReady {
                    session_id: "sess_1".to_string(),
                },
                ProviderEvent::UserSpeechStarted,
                ProviderEvent::UserSpeechStopped,
                ProviderEvent::UserTranscript {
                    item_id: "i1".to_string(),
                    text: "list the crates".to_string(),
                },
                ProviderEvent::TaskRequested {
                    call_id: "call_1".to_string(),
                    task: "list the crates in this workspace".to_string(),
                },
            ]),
            sent: Arc::clone(&sent),
        };
        let audio = NullAudio::default();
        let mut handle = VoiceHandle::start_with(
            Box::new(provider),
            Box::new(audio),
            "gpt-realtime".to_string(),
            "alloy".to_string(),
        );

        let events = drain_until(&handle, |e| matches!(e, VoiceEvent::RunTask { .. }));
        assert!(events.contains(&VoiceEvent::StateChanged(VoiceState::Listening)));
        assert!(events.contains(&VoiceEvent::UserSaid("list the crates".to_string())));
        assert!(events.contains(&VoiceEvent::StateChanged(VoiceState::DelegatedTask)));
        assert!(events.contains(&VoiceEvent::RunTask {
            call_id: "call_1".to_string(),
            task: "list the crates in this workspace".to_string(),
        }));

        // Complete the delegated task and verify the result is sent back to the voice provider.
        handle.complete_task("call_1".to_string(), "Found 38 crates.".to_string());
        let after = drain_until(&handle, |e| {
            matches!(e, VoiceEvent::StateChanged(VoiceState::Thinking))
        });
        assert!(after.contains(&VoiceEvent::StateChanged(VoiceState::Thinking)));

        handle.stop_and_join();
        let recorded = sent.lock().unwrap();
        assert!(recorded.contains(&ClientCommand::SendToolResult {
            call_id: "call_1".to_string(),
            output: "Found 38 crates.".to_string(),
        }));
    }

    /// A speaker that has played `played` samples of what it was given and holds the rest, so a
    /// barge-in can be tested at a known point in a reply.
    struct PartlyPlayed {
        played: usize,
        queued: Arc<Mutex<Vec<i16>>>,
        total: usize,
    }

    impl AudioIO for PartlyPlayed {
        fn drain_mic(&mut self, _out: &mut Vec<i16>) {}

        fn queue_playback(&mut self, samples: &[i16]) {
            self.queued.lock().unwrap().extend_from_slice(samples);
            self.total += samples.len();
        }

        fn clear_playback(&mut self) {
            self.total = 0;
            self.played = 0;
        }

        fn pending_playback(&self) -> usize {
            self.total.saturating_sub(self.played)
        }

        fn set_muted(&mut self, _muted: bool) {}
    }

    /// What a session did with `incoming`, given a speaker that had played `played` samples of
    /// what it was handed: the commands sent, the events emitted up to `until`, and the samples
    /// queued for playback.
    fn run_replies(
        incoming: Vec<ProviderEvent>,
        played: usize,
        until: fn(&VoiceEvent) -> bool,
    ) -> (Vec<ClientCommand>, Vec<VoiceEvent>, Vec<i16>) {
        let sent = Arc::new(Mutex::new(Vec::new()));
        let queued = Arc::new(Mutex::new(Vec::new()));
        let mut handle = VoiceHandle::start_with(
            Box::new(MockProvider {
                incoming: incoming.into(),
                sent: Arc::clone(&sent),
            }),
            Box::new(PartlyPlayed {
                played,
                queued: Arc::clone(&queued),
                total: 0,
            }),
            "gpt-realtime".to_string(),
            "alloy".to_string(),
        );
        let events = drain_until(&handle, until);
        handle.stop_and_join();
        let sent = sent.lock().unwrap().clone();
        let queued = queued.lock().unwrap().clone();
        (sent, events, queued)
    }

    fn audio(response: &str, item: &str, samples: usize) -> ProviderEvent {
        ProviderEvent::AssistantAudioDelta {
            response_id: response.to_string(),
            item_id: item.to_string(),
            samples: vec![7; samples],
        }
    }

    fn created(response: &str) -> ProviderEvent {
        ProviderEvent::ResponseCreated {
            response_id: response.to_string(),
        }
    }

    fn user_said_done() -> ProviderEvent {
        ProviderEvent::UserTranscript {
            item_id: "u".to_string(),
            text: "done".to_string(),
        }
    }

    fn is_user_said_done(event: &VoiceEvent) -> bool {
        *event == VoiceEvent::UserSaid("done".to_string())
    }

    /// A barge-in 2400 samples into a 4800-sample reply truncates the item at 100 ms, cancels the
    /// response, and records half of the transcript, which is the half the person heard.
    ///
    /// Rejects a session that sends no truncate, truncates at the length generated and not the
    /// length played, or records the whole transcript the model generated.
    #[test]
    fn barge_in_truncates_the_item_at_the_heard_duration_and_records_only_what_was_heard() {
        let (sent, events, _) = run_replies(
            vec![
                created("r1"),
                audio("r1", "item_1", 4800),
                ProviderEvent::AssistantTextDone {
                    response_id: "r1".to_string(),
                    text: "abcdefghijklmnopqrst".to_string(),
                },
                ProviderEvent::UserSpeechStarted,
                user_said_done(),
            ],
            2400,
            is_user_said_done,
        );

        assert!(sent.contains(&ClientCommand::TruncateItem {
            item_id: "item_1".to_string(),
            audio_end_ms: 100,
        }));
        assert!(sent.contains(&ClientCommand::CancelResponse));
        let said: Vec<_> = events
            .iter()
            .filter_map(|e| match e {
                VoiceEvent::AssistantSaid(text) => Some(text.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(said, ["abcdefghij"]);
    }

    /// A reply the speaker played in full is recorded whole once it has played, and sends
    /// nothing to the provider.
    ///
    /// Rejects a session that records a reply only on a barge-in, or that sends a truncate for
    /// audio the person heard to the end.
    #[test]
    fn a_reply_that_played_in_full_is_recorded_whole_and_sends_nothing() {
        let (sent, events, _) = run_replies(
            vec![
                created("r1"),
                audio("r1", "item_1", 4800),
                ProviderEvent::AssistantTextDone {
                    response_id: "r1".to_string(),
                    text: "all of it".to_string(),
                },
                ProviderEvent::AssistantAudioDone,
                ProviderEvent::ResponseDone {
                    response_id: "r1".to_string(),
                },
            ],
            4800,
            |e| matches!(e, VoiceEvent::AssistantSaid(_)),
        );

        assert!(events.contains(&VoiceEvent::AssistantSaid("all of it".to_string())));
        assert!(sent.is_empty(), "{sent:?}");
    }

    /// A cancel goes out while a response is being generated, even before any audio has played,
    /// and not when no response is active. A truncate is not sent for a reply with no audio.
    ///
    /// Rejects sending the cancel based on the state being `Speaking` rather than on a response
    /// being active.
    #[test]
    fn response_cancel_is_sent_only_while_a_response_is_active() {
        let (sent, _, _) = run_replies(
            vec![
                created("r1"),
                ProviderEvent::UserSpeechStarted,
                user_said_done(),
            ],
            0,
            is_user_said_done,
        );
        assert_eq!(sent, [ClientCommand::CancelResponse]);

        let (sent, _, _) = run_replies(
            vec![
                audio("r1", "item_1", 480),
                ProviderEvent::UserSpeechStarted,
                user_said_done(),
            ],
            0,
            is_user_said_done,
        );
        assert!(
            !sent.contains(&ClientCommand::CancelResponse),
            "a cancel was sent with no response active: {sent:?}"
        );

        let (sent, _, _) = run_replies(
            vec![
                created("r1"),
                audio("r1", "item_1", 480),
                ProviderEvent::ResponseDone {
                    response_id: "r1".to_string(),
                },
                ProviderEvent::UserSpeechStarted,
                user_said_done(),
            ],
            0,
            is_user_said_done,
        );
        assert!(
            !sent.contains(&ClientCommand::CancelResponse),
            "a cancel was sent for a response that had finished: {sent:?}"
        );
    }

    /// Audio that is still in flight for a response the person spoke over is not played, and does
    /// not set the state back to `Speaking`. The next response's audio is played.
    ///
    /// Rejects a session that queues every audio delta it receives.
    #[test]
    fn audio_in_flight_after_a_barge_in_is_dropped_and_does_not_resume_speaking() {
        let (_, events, queued) = run_replies(
            vec![
                created("r1"),
                audio("r1", "item_1", 3),
                ProviderEvent::UserSpeechStarted,
                audio("r1", "item_1", 5),
                created("r2"),
                audio("r2", "item_2", 7),
                user_said_done(),
            ],
            0,
            is_user_said_done,
        );

        assert_eq!(queued.len(), 3 + 7, "the cancelled response's audio played");
        let speaking_after_barge_in = events
            .iter()
            .skip_while(|e| **e != VoiceEvent::StateChanged(VoiceState::UserSpeaking))
            .filter(|e| **e == VoiceEvent::StateChanged(VoiceState::Speaking))
            .count();
        assert_eq!(
            speaking_after_barge_in, 1,
            "only the next response's audio sets Speaking again"
        );
    }

    #[test]
    fn barge_in_cancels_assistant_response_and_clears_playback() {
        let sent = Arc::new(Mutex::new(Vec::new()));
        let provider = MockProvider {
            incoming: VecDeque::from([
                ProviderEvent::SessionReady {
                    session_id: "sess_2".to_string(),
                },
                created("r1"),
                ProviderEvent::AssistantAudioDelta {
                    response_id: "r1".to_string(),
                    item_id: "i1".to_string(),
                    samples: vec![100, 200, 300],
                },
                ProviderEvent::UserSpeechStarted,
            ]),
            sent: Arc::clone(&sent),
        };
        let audio = NullAudio::default();
        let mut handle = VoiceHandle::start_with(
            Box::new(provider),
            Box::new(audio),
            "gpt-realtime".to_string(),
            "alloy".to_string(),
        );

        let events = drain_until(&handle, |e| {
            matches!(e, VoiceEvent::StateChanged(VoiceState::UserSpeaking))
        });
        assert!(events.contains(&VoiceEvent::StateChanged(VoiceState::Speaking)));
        assert!(events.contains(&VoiceEvent::StateChanged(VoiceState::UserSpeaking)));

        handle.stop_and_join();
        let recorded = sent.lock().unwrap();
        assert!(recorded.contains(&ClientCommand::CancelResponse));
    }

    /// A sink the test keeps a handle to after the session thread owns the policy.
    #[derive(Clone, Default)]
    struct SharedTrail(Arc<Mutex<RecordingSink>>);

    impl Sink for SharedTrail {
        fn emit(&mut self, event: Event) {
            self.0.lock().unwrap().emit(event);
        }

        fn recording_for(&mut self, delegate: Option<bravebot_core::delegate::DelegateId>) {
            self.0.lock().unwrap().recording_for(delegate);
        }
    }

    fn run_one_task(plan: ReleasePlan, trail: &SharedTrail, summary: &str) -> Vec<ClientCommand> {
        let sent = Arc::new(Mutex::new(Vec::new()));
        let provider = MockProvider {
            incoming: VecDeque::from([ProviderEvent::TaskRequested {
                call_id: "call_9".to_string(),
                task: "list the crates".to_string(),
            }]),
            sent: Arc::clone(&sent),
        };
        let mut handle = VoiceHandle::start_gated(
            Box::new(provider),
            Box::new(NullAudio::default()),
            "gpt-realtime".to_string(),
            "alloy".to_string(),
            plan,
            trail.clone(),
        );
        drain_until(&handle, |e| matches!(e, VoiceEvent::RunTask { .. }));
        handle.complete_task("call_9".to_string(), summary.to_string());
        drain_until(&handle, |e| {
            matches!(e, VoiceEvent::StateChanged(VoiceState::Thinking))
        });
        handle.stop_and_join();
        sent.lock().unwrap().clone()
    }

    /// Rejects a loop that sends the reply without asking the gate: the trail would hold no
    /// release for the slot.
    #[test]
    fn a_task_result_is_released_through_the_plan_and_the_trail_records_it() {
        let trail = SharedTrail::default();
        let sent = run_one_task(task_result_plan(), &trail, "Found 38 crates.");

        assert!(sent.contains(&ClientCommand::SendToolResult {
            call_id: "call_9".to_string(),
            output: "Found 38 crates.".to_string(),
        }));
        let recorded = trail.0.lock().unwrap();
        let releases: Vec<_> = recorded
            .events()
            .iter()
            .filter_map(|e| match e {
                Event::Declassified { slot, from, to, .. } => Some((slot.as_str(), *from, *to)),
                _ => None,
            })
            .collect();
        assert_eq!(
            releases,
            [(
                TASK_RESULT_SLOT,
                Label::untrusted_private(),
                Label::untrusted_public()
            )]
        );
        assert!(recorded.clean());
    }

    /// Rejects a loop that falls back to sending the reply when the gate refuses, or that sends
    /// nothing and leaves the voice model waiting.
    #[test]
    fn a_task_result_outside_the_plan_is_refused_and_a_fixed_sentence_is_sent() {
        let trail = SharedTrail::default();
        let sent = run_one_task(ReleasePlan::new(), &trail, "secret planner reply");

        assert_eq!(
            sent,
            [ClientCommand::SendToolResult {
                call_id: "call_9".to_string(),
                output: TASK_RESULT_WITHHELD.to_string(),
            }]
        );
        let recorded = trail.0.lock().unwrap();
        assert_eq!(recorded.blocked().count(), 1);
        assert!(
            !recorded
                .events()
                .iter()
                .any(|e| matches!(e, Event::Declassified { .. }))
        );
    }

    /// Rejects a fallback that sends the reply when the session has no policy: with no gate to ask,
    /// nothing leaves but the fixed sentence.
    #[test]
    fn a_task_result_is_withheld_when_the_session_has_no_policy() {
        assert_eq!(
            release_task_result::<NullSink>(None, "secret planner reply".to_string()),
            TASK_RESULT_WITHHELD
        );
    }

    /// An audio device that reports its failure once it has been asked `after` times.
    struct FailingAudio {
        asked: usize,
        after: usize,
        error: AudioError,
    }

    impl AudioIO for FailingAudio {
        fn drain_mic(&mut self, _out: &mut Vec<i16>) {}

        fn queue_playback(&mut self, _samples: &[i16]) {}

        fn clear_playback(&mut self) {}

        fn pending_playback(&self) -> usize {
            0
        }

        fn set_muted(&mut self, _muted: bool) {}

        fn failure(&mut self) -> Option<AudioError> {
            self.asked += 1;
            (self.asked > self.after).then(|| self.error.clone())
        }
    }

    fn every_event_until_stopped(handle: &VoiceHandle) -> Vec<VoiceEvent> {
        drain_until(handle, |e| matches!(e, VoiceEvent::Stopped))
    }

    /// A machine whose audio cannot be opened ends the voice session with the audio layer's
    /// description of why, as an audio failure and not as a connection error, and dials nothing:
    /// the endpoint is a port nothing listens on, so a start that reached it would add a
    /// connection error ahead of `Stopped`.
    ///
    /// Rejects: an open failure reported as `Error`, which the person reads as a network problem,
    /// and a start that connects to the provider before the audio is known to work.
    #[test]
    fn audio_that_cannot_be_opened_ends_the_session_as_unavailable_before_connecting() {
        let config = VoiceConfig {
            provider: crate::config::VoiceProviderKind::OpenAiRealtime,
            endpoint: "ws://127.0.0.1:9/realtime".to_string(),
            model: "gpt-realtime".to_string(),
            voice: "alloy".to_string(),
            transcription_model: "gpt-4o-mini-transcribe".to_string(),
            api_key: bravebot_config::Secret::new("sk-unused"),
            instructions: "x".to_string(),
        };
        let mut handle =
            VoiceHandle::start_live_with(config, Permissions::default(), NullSink, || {
                Err(AudioError::LibraryUnavailable(
                    "libasound.so.2: cannot open shared object file".to_string(),
                ))
            });

        let events = every_event_until_stopped(&handle);

        assert_eq!(
            events,
            [
                VoiceEvent::StateChanged(VoiceState::Connecting),
                VoiceEvent::AudioUnavailable(
                    "the system audio library could not be loaded: libasound.so.2: cannot open shared object file"
                        .to_string()
                ),
                VoiceEvent::StateChanged(VoiceState::Off),
                VoiceEvent::Stopped,
            ]
        );
        handle.stop_and_join();
    }

    /// A device that is lost while the session runs ends it with the device's failure, after the
    /// session has been listening, and the provider is closed.
    ///
    /// Rejects: a loop that never asks the device, which goes on sending silence to the model with
    /// the screen still showing "listening".
    #[test]
    fn a_device_lost_mid_session_ends_the_session_and_closes_the_provider() {
        struct Closing(Arc<AtomicBool>);
        impl VoiceProvider for Closing {
            fn send(&mut self, _cmd: ClientCommand) -> Result<(), VoiceError> {
                Ok(())
            }

            fn poll(&mut self) -> Result<Option<ProviderEvent>, VoiceError> {
                Ok(None)
            }

            fn close(&mut self) {
                self.0.store(true, Ordering::SeqCst);
            }
        }
        let closed = Arc::new(AtomicBool::new(false));
        let mut handle = VoiceHandle::start_with(
            Box::new(Closing(Arc::clone(&closed))),
            Box::new(FailingAudio {
                asked: 0,
                after: 3,
                error: AudioError::DeviceLost("ALSA capture failed: No such device".to_string()),
            }),
            "gpt-realtime".to_string(),
            "alloy".to_string(),
        );

        let events = every_event_until_stopped(&handle);
        handle.stop_and_join();

        assert!(
            events.contains(&VoiceEvent::AudioUnavailable(
                "the audio device stopped working: ALSA capture failed: No such device".to_string()
            )),
            "{events:?}"
        );
        assert_eq!(events.last(), Some(&VoiceEvent::Stopped));
        assert!(
            !events.iter().any(|e| matches!(e, VoiceEvent::Error(_))),
            "{events:?}"
        );
        assert!(
            closed.load(Ordering::SeqCst),
            "the provider connection was left open"
        );
    }

    struct BlockingProvider {
        entered_tx: Option<Sender<()>>,
        release_rx: Option<Receiver<()>>,
    }

    impl VoiceProvider for BlockingProvider {
        fn send(&mut self, _cmd: ClientCommand) -> Result<(), VoiceError> {
            Ok(())
        }

        fn poll(&mut self) -> Result<Option<ProviderEvent>, VoiceError> {
            if let Some(tx) = self.entered_tx.take() {
                tx.send(()).ok();
            }
            if let Some(rx) = self.release_rx.take() {
                rx.recv_timeout(Duration::from_secs(5)).ok();
            }
            Ok(None)
        }

        fn close(&mut self) {}
    }

    /// A provider that produces events without end.
    struct Flood {
        make: fn(usize) -> ProviderEvent,
        produced: Arc<std::sync::atomic::AtomicUsize>,
    }

    impl VoiceProvider for Flood {
        fn send(&mut self, _cmd: ClientCommand) -> Result<(), VoiceError> {
            Ok(())
        }

        fn poll(&mut self) -> Result<Option<ProviderEvent>, VoiceError> {
            let n = self
                .produced
                .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            Ok(Some((self.make)(n)))
        }

        fn close(&mut self) {}
    }

    /// A UI that never reads events does not make the queue grow with streaming text: deltas are
    /// dropped oldest first and the queue stays at its bound however many arrive.
    #[test]
    fn unread_streaming_deltas_are_bounded_and_do_not_stop_the_session() {
        let produced = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let mut handle = VoiceHandle::start_with(
            Box::new(Flood {
                make: |n| ProviderEvent::AssistantTextDelta {
                    response_id: "r".to_string(),
                    delta: format!("word{n} "),
                },
                produced: Arc::clone(&produced),
            }),
            Box::new(NullAudio::default()),
            "gpt-realtime".to_string(),
            "alloy".to_string(),
        );
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        while produced.load(std::sync::atomic::Ordering::Relaxed) < 10 * EVENT_BOUND
            && std::time::Instant::now() < deadline
        {
            thread::sleep(Duration::from_millis(5));
        }
        assert!(produced.load(std::sync::atomic::Ordering::Relaxed) >= 10 * EVENT_BOUND);
        let queued = handle.events.queue.len();
        assert!(queued <= EVENT_BOUND, "{queued} events queued");
        assert!(handle.events.queue.dropped() > 0, "deltas were dropped");
        assert!(
            !handle.events.overflowed(),
            "dropping deltas is not an overflow"
        );
        handle.stop_and_join();
    }

    /// A UI that never reads events while the provider produces events that may not be dropped
    /// ends the session with an error followed by `Off` and `Stopped`, and the queue never holds
    /// more than its bound plus those closing events.
    #[test]
    fn unread_transcript_events_end_the_session_with_an_error_at_the_bound() {
        let produced = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let mut handle = VoiceHandle::start_with(
            Box::new(Flood {
                make: |n| ProviderEvent::UserTranscript {
                    item_id: n.to_string(),
                    text: format!("said {n}"),
                },
                produced: Arc::clone(&produced),
            }),
            Box::new(NullAudio::default()),
            "gpt-realtime".to_string(),
            "alloy".to_string(),
        );
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        while !handle.events.overflowed() && std::time::Instant::now() < deadline {
            thread::sleep(Duration::from_millis(5));
        }
        assert!(handle.events.overflowed(), "the queue reached its bound");
        handle.stop_and_join();
        let queued = handle.events.queue.len();
        assert!(queued <= EVENT_BOUND + 3, "{queued} events queued");
        let mut seen = Vec::new();
        while let Some(event) = handle.try_recv() {
            seen.push(event);
        }
        assert!(
            seen.iter()
                .any(|e| matches!(e, VoiceEvent::Error(m) if m.contains("did not keep up"))),
            "an error says the interface fell behind"
        );
        assert_eq!(seen.last(), Some(&VoiceEvent::Stopped));
    }

    #[test]
    fn stop_returns_without_blocking_when_worker_is_blocked_and_detached_worker_exits() {
        let (entered_tx, entered_rx) = mpsc::channel();
        let (release_tx, release_rx) = mpsc::channel();
        let provider = BlockingProvider {
            entered_tx: Some(entered_tx),
            release_rx: Some(release_rx),
        };
        let mut handle = VoiceHandle::start_with(
            Box::new(provider),
            Box::new(NullAudio::default()),
            "gpt-realtime".to_string(),
            "alloy".to_string(),
        );

        // Wait until the worker is blocked inside `provider.poll()`.
        entered_rx.recv_timeout(Duration::from_secs(2)).unwrap();

        let started = std::time::Instant::now();
        handle.stop();
        let elapsed = started.elapsed();
        assert!(
            elapsed < Duration::from_secs(1),
            "stop() must not block on a stuck worker; elapsed {elapsed:?}"
        );

        // Release the blocked provider and verify the detached worker observes Stop and exits.
        release_tx.send(()).ok();
        let events = drain_until(&handle, |e| matches!(e, VoiceEvent::Stopped));
        assert!(events.contains(&VoiceEvent::Stopped));
    }
}
