//! Voice session controller: coordinates audio I/O, the realtime provider, barge-in, transcript
//! events, and delegated task handoffs to bravebot's planner.

use crate::audio::{AudioDevices, AudioError, AudioIO, CpalAudio, SAMPLE_RATE};
use crate::config::{OutputModality, VadMode, VoiceConfig, VoiceProviderKind};
use crate::heard::{Due, Said, Talk};
use crate::openai::OpenAiRealtime;
use crate::provider::{
    ClientCommand, ContextItem, ContextRole, ProviderEvent, VoiceError, VoiceProvider,
};
use crate::queue::{Lane, PushError, Queue};
use crate::reply::Replies;
use bravebot_core::capability::{Capability, CapabilitySet};
use bravebot_core::event::{Event, NullSink, Sink};
use bravebot_core::label::Label;
use bravebot_core::permissions::Permissions;
use bravebot_core::policy::{Policy, ReleasePlan, Routing};
use bravebot_core::slot::SlotId;
use bravebot_core::value::Labelled;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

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

/// How often a session waiting to reconnect looks for a command.
const RECONNECT_POLL: Duration = Duration::from_millis(20);

/// Most lines of what was said that are replayed into a new session after a reconnect. Older
/// lines are left out, so the replay stays small however long the conversation was.
const MOST_REPLAYED_LINES: usize = 40;

/// Most characters of one replayed line. Counted in characters so a cut never lands inside one.
const MOST_REPLAYED_CHARS: usize = 4000;
/// The most tool calls that wait for an answer at once.
const MOST_OPEN_CALLS: usize = 64;

/// How a session that lost its connection tries again.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Backoff {
    /// The wait before each attempt. Its length is the most attempts made in a row.
    pub delays: Vec<Duration>,
    /// How long a reconnected session has to stay up before the attempts are counted afresh, so a
    /// server that accepts a connection and closes it at once is not retried without end.
    pub stable_after: Duration,
}

impl Default for Backoff {
    fn default() -> Self {
        Self {
            delays: [1, 2, 4, 8].map(Duration::from_secs).to_vec(),
            stable_after: Duration::from_secs(30),
        }
    }
}

/// A sink the live connection and the voice loop both write to, so a reconnect can be made while
/// the loop's policy holds its sink.
struct SharedSink<S>(Arc<Mutex<S>>);

impl<S> Clone for SharedSink<S> {
    fn clone(&self) -> Self {
        Self(Arc::clone(&self.0))
    }
}

impl<S: Sink> Sink for SharedSink<S> {
    fn emit(&mut self, event: Event) {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .emit(event);
    }

    fn recording_for(&mut self, delegate: Option<bravebot_core::delegate::DelegateId>) {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .recording_for(delegate);
    }
}

/// Opens a new provider session. Called by the voice loop on its own thread.
pub type Reconnect = Box<dyn FnMut() -> Result<Box<dyn VoiceProvider>, VoiceError> + Send>;

/// Borrowed form of [`Reconnect`] for the voice loop.
type Connect<'a> = &'a mut dyn FnMut() -> Result<Box<dyn VoiceProvider>, VoiceError>;

/// What the voice loop needs to open a new connection after the first one ends.
struct Reconnecting<'a> {
    connect: Connect<'a>,
    backoff: Backoff,
}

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
    UserSaid {
        text: String,
        /// The provider's id for the spoken item.
        item_id: String,
    },
    /// The provider opened its session, with the id it gave it.
    Ready {
        session_id: String,
    },
    AssistantDelta(String),
    AssistantSaid {
        text: String,
        /// The provider's id for the spoken item, empty where the reply had no audio item.
        item_id: String,
    },
    /// The voice model handed the planner a task. `said` is the tail of the conversation as the
    /// session heard it, bounded in characters, and `said_cut` says earlier lines were dropped.
    RunTask {
        call_id: String,
        task: String,
        said: Vec<Said>,
        said_cut: bool,
    },
    /// The voice model asked to stop the running task.
    CancelTask {
        call_id: String,
    },
    Error(String),
    /// The microphone or speaker could not be opened, or stopped working. The session ends with
    /// this, then `StateChanged(Off)` and `Stopped`, and the caller carries on without voice, as
    /// a text session. Holds the audio layer's own description of what failed.
    AudioUnavailable(String),
    /// The connection ended and a new one is being made. `attempt` of `of`; `reason` is why the
    /// last one ended.
    Reconnecting {
        attempt: usize,
        of: usize,
        reason: String,
    },
    /// A new connection is open and what was said is being replayed into it.
    Reconnected,
    /// A push-to-talk turn ended with too little audio to send, so no reply was asked for.
    NothingSent,
    /// A push-to-talk turn ended, and its audio is being committed for a reply.
    TurnSent,
    /// A push-to-talk turn was discarded: its audio was dropped and no reply was asked for.
    TurnDiscarded,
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
    TaskCompleted {
        call_id: String,
        summary: String,
    },
    /// Answer a tool call with a sentence the program wrote, leaving the waiting state alone.
    Answer {
        call_id: String,
        output: String,
    },
    /// Have the voice model say a status sentence the program wrote.
    Announce(String),
    /// Push to talk: `true` begins a turn, `false` ends it. Has no effect unless the session was
    /// started with manual turns.
    Talk(bool),
    /// Push to talk: drop the open turn's audio without committing it. Has no effect unless the
    /// session was started with manual turns and a turn is open.
    Discard,
    /// Give the voice model a line the person typed.
    TypedText(String),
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
    manual: bool,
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
        let devices = AudioDevices {
            input: config.input_device.clone(),
            output: config.output_device.clone(),
        };
        Self::start_live_with(config, permissions, sink, move || {
            CpalAudio::open_with(&devices).map(|audio| Box::new(audio) as Box<dyn AudioIO>)
        })
    }

    /// [`VoiceHandle::start_live`] with the audio device opened by `open_audio` on the worker
    /// thread, so a caller without a sound device can still start the live connection.
    pub fn start_live_with<S, A>(
        config: VoiceConfig,
        permissions: Permissions,
        sink: S,
        open_audio: A,
    ) -> Self
    where
        S: Sink + Send + 'static,
        A: FnOnce() -> Result<Box<dyn AudioIO>, AudioError> + Send + 'static,
    {
        Self::start_live_backed_off(config, permissions, sink, open_audio, Backoff::default())
    }

    /// [`VoiceHandle::start_live_with`] with the waits between reconnect attempts given.
    pub fn start_live_backed_off<S, A>(
        config: VoiceConfig,
        permissions: Permissions,
        sink: S,
        open_audio: A,
        backoff: Backoff,
    ) -> Self
    where
        S: Sink + Send + 'static,
        A: FnOnce() -> Result<Box<dyn AudioIO>, AudioError> + Send + 'static,
    {
        let model = config.model.clone();
        let voice = config.voice.clone();
        let half_duplex = config.half_duplex;
        let manual = config.vad_mode == VadMode::Manual;
        let text_only = config.output_modality == OutputModality::Text;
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
                let shared = SharedSink(Arc::new(Mutex::new(sink)));
                let mut connect_sink = shared.clone();
                let mut connect = || connect_provider(&config, &permissions, &mut connect_sink);
                let provider = match connect() {
                    Ok(provider) => provider,
                    Err(err) => {
                        event_tx.finish(Some(VoiceEvent::Error(err.to_string())));
                        return;
                    }
                };
                let mut loop_sink = shared;
                run_voice_loop(
                    provider,
                    audio,
                    &cmd_rx,
                    &event_tx,
                    task_result_plan(),
                    &mut loop_sink,
                    Some(Reconnecting {
                        connect: &mut connect,
                        backoff,
                    }),
                    half_duplex,
                    manual,
                    text_only,
                );
            })
            .ok();

        Self {
            model,
            voice,
            commands,
            events,
            worker,
            manual,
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

    /// [`VoiceHandle::start_with`] with push to talk: the microphone is sent only between
    /// [`VoiceHandle::set_talking`]`(true)` and `(false)` ([`VadMode::Manual`]).
    pub fn start_with_push_to_talk(
        provider: Box<dyn VoiceProvider>,
        audio: Box<dyn AudioIO>,
        model: String,
        voice: String,
    ) -> Self {
        Self::start_gated(
            provider,
            audio,
            model,
            voice,
            task_result_plan(),
            NullSink,
            None,
            false,
            true,
            false,
        )
    }

    /// [`VoiceHandle::start_with`] with half duplex as `half_duplex` says: while the assistant
    /// speaks, the microphone is not sent to the provider ([`VoiceConfig::half_duplex`]).
    pub fn start_with_half_duplex(
        provider: Box<dyn VoiceProvider>,
        audio: Box<dyn AudioIO>,
        model: String,
        voice: String,
        half_duplex: bool,
    ) -> Self {
        Self::start_gated(
            provider,
            audio,
            model,
            voice,
            task_result_plan(),
            NullSink,
            None,
            half_duplex,
            false,
            false,
        )
    }

    /// [`VoiceHandle::start_with`] for a session that answers in text only, as
    /// [`VoiceConfig::output_modality`] says: audio from the provider is not queued for playback.
    pub fn start_with_text_only(
        provider: Box<dyn VoiceProvider>,
        audio: Box<dyn AudioIO>,
        model: String,
        voice: String,
    ) -> Self {
        Self::start_gated(
            provider,
            audio,
            model,
            voice,
            task_result_plan(),
            NullSink,
            None,
            false,
            false,
            true,
        )
    }

    /// Like [`VoiceHandle::start_with`], recording the session's gate decisions to `sink`.
    pub fn start_with_trail<S: Sink + Send + 'static>(
        provider: Box<dyn VoiceProvider>,
        audio: Box<dyn AudioIO>,
        model: String,
        voice: String,
        sink: S,
    ) -> Self {
        Self::start_gated(
            provider,
            audio,
            model,
            voice,
            task_result_plan(),
            sink,
            None,
            false,
            false,
            false,
        )
    }

    /// Start a voice session that opens a new provider with `reconnect` when the connection is
    /// lost for a reason a new one may fix ([`VoiceError::is_recoverable`]), waiting as `backoff`
    /// says between attempts and sending what was said into each new provider.
    pub fn start_with_reconnect<S: Sink + Send + 'static>(
        provider: Box<dyn VoiceProvider>,
        audio: Box<dyn AudioIO>,
        model: String,
        voice: String,
        sink: S,
        reconnect: Reconnect,
        backoff: Backoff,
    ) -> Self {
        Self::start_gated(
            provider,
            audio,
            model,
            voice,
            task_result_plan(),
            sink,
            Some((reconnect, backoff)),
            false,
            false,
            false,
        )
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "the one constructor every start function ends in"
    )]
    fn start_gated<S: Sink + Send + 'static>(
        provider: Box<dyn VoiceProvider>,
        audio: Box<dyn AudioIO>,
        model: String,
        voice: String,
        plan: ReleasePlan,
        mut sink: S,
        reconnect: Option<(Reconnect, Backoff)>,
        half_duplex: bool,
        manual: bool,
        text_only: bool,
    ) -> Self {
        let commands = Arc::new(Queue::new(COMMAND_BOUND));
        let events = Arc::new(Events::new());
        let (cmd_rx, event_tx) = (Arc::clone(&commands), Arc::clone(&events));

        let worker = thread::Builder::new()
            .name("bravebot-voice".to_string())
            .spawn(move || {
                let mut reconnect = reconnect;
                let reconnecting = reconnect.as_mut().map(|(connect, backoff)| Reconnecting {
                    connect: &mut **connect,
                    backoff: backoff.clone(),
                });
                run_voice_loop(
                    provider,
                    audio,
                    &cmd_rx,
                    &event_tx,
                    plan,
                    &mut sink,
                    reconnecting,
                    half_duplex,
                    manual,
                    text_only,
                );
            })
            .ok();

        Self {
            model,
            voice,
            commands,
            events,
            worker,
            manual,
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

    /// Whether the session was started with push to talk.
    pub fn push_to_talk(&self) -> bool {
        self.manual
    }

    /// Begin or end a push-to-talk turn. Beginning cuts off the reply, clears audio the service
    /// holds and opens the microphone; ending closes it, commits the audio and asks for a response,
    /// unless under 100 ms was captured ([`VoiceEvent::NothingSent`]). A session that was not
    /// started with `vadMode` `manual` ignores it.
    pub fn set_talking(&self, talking: bool) {
        drop(self.commands.push(VoiceCommand::Talk(talking)));
    }

    /// Discard the open push-to-talk turn: the audio captured so far is dropped here and cleared
    /// from the service's buffer, nothing is committed and no response is asked for
    /// ([`VoiceEvent::TurnDiscarded`]). A session that was not started with `vadMode` `manual`, or
    /// that has no open turn, ignores it.
    pub fn discard_turn(&self) {
        drop(self.commands.push(VoiceCommand::Discard));
    }

    /// Deliver the planner's completed answer for a delegated `run_task` call.
    pub fn complete_task(&self, call_id: String, summary: String) {
        drop(
            self.commands
                .push(VoiceCommand::TaskCompleted { call_id, summary }),
        );
    }

    /// Answer a tool call other than the completion of the task, such as `cancel_task`, with a
    /// sentence the program wrote. The voice session stays in its waiting state.
    pub fn answer_call(&self, call_id: String, output: String) {
        drop(self.commands.push(VoiceCommand::Answer { call_id, output }));
    }

    /// Have the voice model tell the person a status sentence the program wrote. It is said when no
    /// response is being generated and the person is not speaking.
    pub fn announce(&self, text: String) {
        drop(self.commands.push(VoiceCommand::Announce(text)));
    }

    /// Give the voice model a line the person typed, as a user message it answers. It is sent when
    /// no response is being generated, so a reply is never asked for during another.
    pub fn say_typed(&self, text: String) {
        drop(self.commands.push(VoiceCommand::TypedText(text)));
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

    /// Signal the voice session to stop, then collect the events it still sends until it reports
    /// `Stopped` or `within` has passed, so what the person said and the heard part of a reply
    /// still playing reach the caller. The worker is detached as in [`VoiceHandle::stop`], so a
    /// session still connecting costs the caller at most `within`.
    pub fn stop_and_drain(&mut self, within: Duration) -> Vec<VoiceEvent> {
        self.commands.push_final(VoiceCommand::Stop);
        let deadline = Instant::now() + within;
        let mut events = Vec::new();
        loop {
            match self.try_recv() {
                Some(event) => {
                    let done = event == VoiceEvent::Stopped;
                    events.push(event);
                    if done {
                        break;
                    }
                }
                None if Instant::now() >= deadline => break,
                None => thread::sleep(Duration::from_millis(2)),
            }
        }
        drop(self.worker.take());
        events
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

/// Barge-in: stop what the person hears now, and tell the provider how much of the reply that
/// was. The speaker is read before it is cleared, so the heard duration is what it had played.
fn interrupt_reply(
    provider: &mut dyn VoiceProvider,
    audio: &mut dyn AudioIO,
    replies: &mut Replies,
) {
    let barge_in = replies.barge_in(audio.pending_playback());
    audio.clear_playback();
    // The truncation is queued first and the cancel after it: both go to the front of the
    // outgoing queue, so the cancel is written first.
    if let Some((item_id, audio_end_ms)) = barge_in.truncate {
        drop(provider.send(ClientCommand::TruncateItem {
            item_id,
            audio_end_ms,
        }));
    }
    if barge_in.cancel {
        drop(provider.send(ClientCommand::CancelResponse));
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
    talk: &mut Talk,
) {
    match event {
        ProviderEvent::SessionReady { session_id } => {
            event_tx.send(VoiceEvent::Ready { session_id });
            let ready_state = if muted {
                VoiceState::Muted
            } else {
                VoiceState::Listening
            };
            emit_state(event_tx, state, ready_state);
        }
        ProviderEvent::UserSpeechStarted => {
            talk.person_speaking = true;
            interrupt_reply(provider, audio, replies);
            if !*waiting_for_task {
                emit_state(event_tx, state, VoiceState::UserSpeaking);
            }
        }
        ProviderEvent::UserSpeechStopped => {
            talk.person_speaking = false;
            if !*waiting_for_task {
                emit_state(event_tx, state, VoiceState::Thinking);
            }
        }
        ProviderEvent::UserTranscript { text, item_id } => {
            talk.heard.push(true, &text);
            event_tx.send(VoiceEvent::UserSaid { text, item_id });
        }
        ProviderEvent::AssistantTextDelta { response_id, delta } => {
            replies.text_delta(&response_id, &delta);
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
            if !talk.text_only && replies.audio(&response_id, &item_id, samples.len()) {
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
            event_tx.send(VoiceEvent::RunTask {
                call_id,
                task,
                said: talk.heard.tail(),
                said_cut: talk.heard.cut(),
            });
        }
        ProviderEvent::CancelRequested { call_id } => {
            event_tx.send(VoiceEvent::CancelTask { call_id });
        }
        ProviderEvent::SilenceRequested { call_id } => {
            // The call is answered at once and no response is requested, so the model stays
            // silent. It is not held for a quiet moment as a task's result is: an output added to
            // the conversation asks for nothing, and the answer carries no content.
            if let Err(err) = provider.send(ClientCommand::AnswerSilently { call_id }) {
                event_tx.send(VoiceEvent::Error(err.to_string()));
            }
        }
        ProviderEvent::Error(message) => {
            event_tx.send(VoiceEvent::Error(message));
        }
    }
}

/// What [`reconnect`] ended with.
enum Reconnected {
    /// A new connection is open and the conversation has been sent into it.
    Provider(Box<dyn VoiceProvider>),
    /// The person stopped the session while it waited.
    Stop,
    /// Every attempt failed. Holds the message the person is shown.
    GaveUp(String),
}

/// The counts [`reconnect`] keeps between one lost connection and the next.
struct Link<'a> {
    reconnecting: Reconnecting<'a>,
    /// Attempts made since the connection last stayed up for [`Backoff::stable_after`].
    attempts: usize,
    /// When the connection now in use was opened.
    up_since: Instant,
}

/// Wait `delay` for the next attempt, still answering what the person does: a stop ends the wait
/// and returns `true`, mute is applied, and a delegated task's result is not sent, because the
/// call it answers belongs to a session that no longer exists.
fn wait_out(
    delay: Duration,
    cmd_rx: &Queue<VoiceCommand>,
    event_tx: &Events,
    audio: &mut dyn AudioIO,
    muted: &mut bool,
) -> bool {
    let until = Instant::now() + delay;
    let mut discard = Vec::new();
    loop {
        match cmd_rx.pop() {
            Some(VoiceCommand::Stop) => return true,
            Some(VoiceCommand::SetMuted(next)) => {
                *muted = next;
                audio.set_muted(next);
            }
            Some(VoiceCommand::TaskCompleted { .. }) => {
                event_tx.send(VoiceEvent::Error(TASK_RESULT_LOST.to_string()));
            }
            // An answer to a call of the lost session has no call to answer, and a status
            // sentence is said again at the next interval once the connection is back.
            Some(
                VoiceCommand::Answer { .. }
                | VoiceCommand::Announce(_)
                | VoiceCommand::Talk(_)
                | VoiceCommand::Discard
                | VoiceCommand::TypedText(_),
            ) => {}
            None => {
                if Instant::now() >= until {
                    return false;
                }
                discard.clear();
                audio.drain_mic(&mut discard);
                thread::sleep(RECONNECT_POLL);
            }
        }
    }
}

/// Open a new session after `failure` ended the last one, following the link's backoff, and send
/// what was said into it so the conversation goes on.
fn reconnect(
    link: &mut Link<'_>,
    failure: VoiceError,
    history: &[ContextItem],
    cmd_rx: &Queue<VoiceCommand>,
    event_tx: &Events,
    audio: &mut dyn AudioIO,
    muted: &mut bool,
) -> Reconnected {
    if link.up_since.elapsed() >= link.reconnecting.backoff.stable_after {
        link.attempts = 0;
    }
    let delays = link.reconnecting.backoff.delays.clone();
    let mut reason = failure;
    loop {
        let Some(delay) = delays.get(link.attempts).copied() else {
            return Reconnected::GaveUp(format!(
                "{reason}; gave up reconnecting after {} attempts",
                link.attempts
            ));
        };
        link.attempts += 1;
        event_tx.send(VoiceEvent::Reconnecting {
            attempt: link.attempts,
            of: delays.len(),
            reason: reason.to_string(),
        });
        if wait_out(delay, cmd_rx, event_tx, audio, muted) {
            return Reconnected::Stop;
        }
        match (link.reconnecting.connect)() {
            Ok(mut provider) => {
                if !history.is_empty()
                    && let Err(err) = provider.send(ClientCommand::ReplayContext(history.to_vec()))
                {
                    provider.close();
                    reason = err;
                    continue;
                }
                link.up_since = Instant::now();
                return Reconnected::Provider(provider);
            }
            Err(err) => reason = err,
        }
    }
}

/// Add what the provider reported being said to the conversation that a reconnect replays. From
/// the provider only the voice model's own transcripts are kept; the send loop adds the lines the
/// person typed. A delegated task's result is not kept, so a replay releases nothing the release
/// gate has not already passed.
fn remember(history: &mut Vec<ContextItem>, event: &ProviderEvent) {
    let (role, text) = match event {
        ProviderEvent::UserTranscript { text, .. } => (ContextRole::User, text),
        ProviderEvent::AssistantTextDone { text, .. } => (ContextRole::Assistant, text),
        _ => return,
    };
    history.push(ContextItem {
        role,
        text: text.chars().take(MOST_REPLAYED_CHARS).collect(),
    });
    if history.len() > MOST_REPLAYED_LINES {
        history.remove(0);
    }
}

/// What the person is told when a delegated task finishes after the session it came from ended.
pub const TASK_RESULT_LOST: &str =
    "A task finished after the voice connection was replaced, so its result was not spoken.";

#[expect(clippy::too_many_lines, reason = "one loop of one voice session")]
#[expect(
    clippy::too_many_arguments,
    reason = "the one loop every start function ends in"
)]
fn run_voice_loop<S: Sink>(
    mut provider: Box<dyn VoiceProvider>,
    mut audio: Box<dyn AudioIO>,
    cmd_rx: &Queue<VoiceCommand>,
    event_tx: &Events,
    plan: ReleasePlan,
    sink: &mut S,
    reconnecting: Option<Reconnecting<'_>>,
    half_duplex: bool,
    manual: bool,
    text_only: bool,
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
    // Push to talk: whether a turn is open. The microphone is sent only while it is.
    let mut talking = false;
    // Samples sent in the open turn, and whether the reply a turn asked for has yet to start.
    let mut turn_samples = 0_usize;
    let mut awaiting_reply = false;
    let mut waiting_for_task = false;
    let mut replies = if text_only {
        Replies::text_only()
    } else {
        Replies::default()
    };
    let mut talk = Talk {
        text_only,
        ..Talk::default()
    };
    let mut mic_buf: Vec<i16> = Vec::with_capacity(MIC_CHUNK_SAMPLES * 2);
    let mut audio_lost: Option<VoiceEvent> = None;
    let mut history: Vec<ContextItem> = Vec::new();
    // Calls the voice model has asked for and not had answered, and those among them that belonged
    // to a session that was replaced, whose result must not be sent to the new one.
    let mut open_calls: Vec<String> = Vec::new();
    let mut lost_calls: Vec<String> = Vec::new();
    let mut link = reconnecting.map(|reconnecting| Link {
        reconnecting,
        attempts: 0,
        up_since: Instant::now(),
    });
    let mut final_error: Option<String> = None;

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
                    if lost_calls.contains(&call_id) {
                        lost_calls.retain(|lost| *lost != call_id);
                        event_tx.send(VoiceEvent::Error(TASK_RESULT_LOST.to_string()));
                        continue;
                    }
                    open_calls.retain(|open| *open != call_id);
                    waiting_for_task = false;
                    emit_state(event_tx, &mut state, VoiceState::Thinking);
                    let output = release_task_result(policy.as_mut(), summary);
                    talk.announcements.push_task_result(call_id, output);
                }
                Some(VoiceCommand::Answer { call_id, output }) => {
                    // An answer to a call of a session that was replaced has no call to answer.
                    if lost_calls.contains(&call_id) {
                        lost_calls.retain(|lost| *lost != call_id);
                        continue;
                    }
                    open_calls.retain(|open| *open != call_id);
                    talk.announcements.push_result(call_id, output);
                }
                Some(VoiceCommand::Announce(text)) => talk.announcements.push(text),
                Some(VoiceCommand::Talk(begin)) => {
                    if manual && begin != talking {
                        talking = begin;
                        let rest = if muted {
                            VoiceState::Muted
                        } else {
                            VoiceState::Listening
                        };
                        let sent = if begin {
                            // No server detection reports speech, so the turn barges in.
                            interrupt_reply(provider.as_mut(), audio.as_mut(), &mut replies);
                            mic_buf.clear();
                            turn_samples = 0;
                            if !waiting_for_task {
                                emit_state(event_tx, &mut state, VoiceState::UserSpeaking);
                            }
                            provider.send(ClientCommand::ClearAudio)
                        } else {
                            // Send what was captured before the turn ended, then close it.
                            audio.drain_mic(&mut mic_buf);
                            let mut result = Ok(());
                            while !mic_buf.is_empty() && result.is_ok() {
                                let take = mic_buf.len().min(MIC_CHUNK_SAMPLES);
                                let chunk: Vec<i16> = mic_buf.drain(..take).collect();
                                turn_samples += chunk.len();
                                result = provider.send(ClientCommand::SendAudio(chunk));
                            }
                            // The service refuses to commit under 100 ms, which is one chunk.
                            if turn_samples < MIC_CHUNK_SAMPLES {
                                event_tx.send(VoiceEvent::NothingSent);
                                if !waiting_for_task {
                                    emit_state(event_tx, &mut state, rest);
                                }
                                result
                            } else {
                                awaiting_reply = true;
                                event_tx.send(VoiceEvent::TurnSent);
                                if !waiting_for_task {
                                    emit_state(event_tx, &mut state, VoiceState::Thinking);
                                }
                                result
                                    .and_then(|()| provider.send(ClientCommand::CommitAudio))
                                    .and_then(|()| provider.send(ClientCommand::RequestResponse))
                            }
                        };
                        if let Err(err) = sent {
                            event_tx.send(VoiceEvent::Error(err.to_string()));
                            should_stop = true;
                            break;
                        }
                    }
                }
                Some(VoiceCommand::Discard) => {
                    if manual && talking {
                        talking = false;
                        mic_buf.clear();
                        turn_samples = 0;
                        event_tx.send(VoiceEvent::TurnDiscarded);
                        if !waiting_for_task {
                            let rest = if muted {
                                VoiceState::Muted
                            } else {
                                VoiceState::Listening
                            };
                            emit_state(event_tx, &mut state, rest);
                        }
                        if let Err(err) = provider.send(ClientCommand::ClearAudio) {
                            event_tx.send(VoiceEvent::Error(err.to_string()));
                            should_stop = true;
                            break;
                        }
                    }
                }
                Some(VoiceCommand::TypedText(text)) => talk.announcements.push_typed(text),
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

        // 2. Capture and forward microphone audio unless muted. It is forwarded while a delegated
        // task runs, so the person can steer or cancel it by voice. With half duplex on, it is also
        // withheld while the assistant speaks, in the state and for as long as the speaker still
        // plays what was queued, so the service does not hear the assistant's own voice. The
        // service then cannot hear the person either, which ends barge-in by voice.
        let mut did_work = false;
        if muted
            || (manual && !talking)
            || (half_duplex && (state == VoiceState::Speaking || audio.pending_playback() > 0))
        {
            // Discard any residual captured audio while muted or gated.
            mic_buf.clear();
            let mut discard = Vec::new();
            audio.drain_mic(&mut discard);
        } else {
            audio.drain_mic(&mut mic_buf);
            if !mic_buf.is_empty() {
                did_work = true;
                while !mic_buf.is_empty() {
                    let take = mic_buf.len().min(MIC_CHUNK_SAMPLES);
                    let chunk: Vec<i16> = mic_buf.drain(..take).collect();
                    turn_samples = turn_samples.saturating_add(chunk.len());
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
        }

        // 3. Poll provider events.
        let failure = match provider.poll() {
            // A call past the most that wait at once is not taken: nobody would be told of it,
            // and no answer to it is ever sent.
            Ok(Some(
                ProviderEvent::TaskRequested { .. } | ProviderEvent::CancelRequested { .. },
            )) if open_calls.len() >= MOST_OPEN_CALLS => {
                did_work = true;
                None
            }
            Ok(Some(event)) => {
                did_work = true;
                remember(&mut history, &event);
                if let ProviderEvent::TaskRequested { call_id, .. }
                | ProviderEvent::CancelRequested { call_id } = &event
                {
                    open_calls.push(call_id.clone());
                }
                let created = matches!(event, ProviderEvent::ResponseCreated { .. });
                if created || matches!(event, ProviderEvent::Error(_)) {
                    awaiting_reply = false;
                }
                handle_provider_event(
                    event,
                    provider.as_mut(),
                    audio.as_mut(),
                    event_tx,
                    &mut state,
                    muted,
                    &mut waiting_for_task,
                    &mut replies,
                    &mut talk,
                );
                // A reply asked for before the turn opened can start inside it.
                if created && talking {
                    interrupt_reply(provider.as_mut(), audio.as_mut(), &mut replies);
                }
                None
            }
            Ok(None) => None,
            Err(VoiceError::Closed) => break,
            Err(err) => Some(err),
        };
        if let Some(failure) = failure {
            let Some(link) = link.as_mut().filter(|_| failure.is_recoverable()) else {
                final_error = Some(failure.to_string());
                break;
            };
            provider.close();
            // The reply the lost connection was making is over, as it is when the session ends:
            // record the part that was heard and clear the active response, so the first
            // barge-in on the new connection does not cancel a response that session never had.
            replies.barge_in(audio.pending_playback());
            for said in replies.take_said() {
                event_tx.send(VoiceEvent::AssistantSaid {
                    text: said.text,
                    item_id: said.item_id,
                });
            }
            audio.clear_playback();
            waiting_for_task = false;
            lost_calls.append(&mut open_calls);
            let past = lost_calls.len().saturating_sub(MOST_OPEN_CALLS);
            lost_calls.drain(..past);
            // The speech-stopped event of the lost connection never arrives, and a stale flag
            // would hold every status sentence until the person spoke again.
            talk.person_speaking = false;
            // The open turn's audio went with the lost connection, so the turn is over.
            talking = false;
            awaiting_reply = false;
            // A result or an answer held back by an active response or the gap between sentences
            // has left `open_calls` but belongs to the session that ended, as one still in the
            // command queue does ([`wait_out`]). The new session never made the call.
            for _ in 0..talk.announcements.drop_for_a_replaced_session() {
                event_tx.send(VoiceEvent::Error(TASK_RESULT_LOST.to_string()));
            }
            mic_buf.clear();
            emit_state(event_tx, &mut state, VoiceState::Connecting);
            match reconnect(
                link,
                failure,
                &history,
                cmd_rx,
                event_tx,
                audio.as_mut(),
                &mut muted,
            ) {
                Reconnected::Provider(next) => {
                    provider = next;
                    event_tx.send(VoiceEvent::Reconnected);
                }
                Reconnected::Stop => break,
                Reconnected::GaveUp(message) => {
                    final_error = Some(message);
                    break;
                }
            }
        }

        // Answers to tool calls and status sentences go when no response is being generated: the
        // API refuses a response asked for while another is active. They also wait out an open
        // push-to-talk turn and the start of the reply it asked for.
        if let Some(due) = talk.announcements.take_due(
            replies.is_active() || talking || awaiting_reply,
            talk.person_speaking,
            std::time::Instant::now(),
        ) {
            did_work = true;
            let command = match due {
                Due::Result { call_id, output } => {
                    ClientCommand::SendToolResult { call_id, output }
                }
                Due::Say(text) => ClientCommand::Announce(text),
                Due::Typed(text) => {
                    // A reconnect replays what was typed, as it replays what was said.
                    history.push(ContextItem {
                        role: ContextRole::User,
                        text: text.chars().take(MOST_REPLAYED_CHARS).collect(),
                    });
                    if history.len() > MOST_REPLAYED_LINES {
                        history.remove(0);
                    }
                    ClientCommand::TypedText(text)
                }
            };
            if let Err(err) = provider.send(command) {
                event_tx.send(VoiceEvent::Error(err.to_string()));
                break;
            }
        }

        // 4. Record each reply once the speaker has played it, or the part of it that was heard.
        replies.played_out(audio.pending_playback());
        for said in replies.take_said() {
            talk.heard.push(false, &said.text);
            event_tx.send(VoiceEvent::AssistantSaid {
                text: said.text,
                item_id: said.item_id,
            });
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
    for said in replies.take_said() {
        event_tx.send(VoiceEvent::AssistantSaid {
            text: said.text,
            item_id: said.item_id,
        });
    }
    audio.clear_playback();
    provider.close();
    event_tx.finish(
        audio_lost
            .or_else(|| final_error.map(VoiceEvent::Error))
            .or_else(|| {
                event_tx.overflowed().then(|| {
                    VoiceEvent::Error("the interface did not keep up with voice events".to_string())
                })
            }),
    );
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
        assert!(events.contains(&VoiceEvent::Ready {
            session_id: "sess_1".to_string()
        }));
        assert!(events.contains(&VoiceEvent::UserSaid {
            text: "list the crates".to_string(),
            item_id: "i1".to_string(),
        }));
        assert!(events.contains(&VoiceEvent::StateChanged(VoiceState::DelegatedTask)));
        assert!(events.contains(&VoiceEvent::RunTask {
            call_id: "call_1".to_string(),
            task: "list the crates in this workspace".to_string(),
            said: vec![Said {
                by_person: true,
                text: "list the crates".to_string(),
            }],
            said_cut: false,
        }));

        // Complete the delegated task and verify the result is sent back to the voice provider.
        handle.complete_task("call_1".to_string(), "Found 38 crates.".to_string());
        let after = drain_until(&handle, |e| {
            matches!(e, VoiceEvent::StateChanged(VoiceState::Thinking))
        });
        assert!(after.contains(&VoiceEvent::StateChanged(VoiceState::Thinking)));

        // `Thinking` is emitted as the completion is taken into the queue, before the result is
        // written, so stopping on the state change alone can end the session first.
        wait_until_sent(
            &sent,
            |c| matches!(c, ClientCommand::SendToolResult { .. }),
            "the task result was not sent",
        );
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
        matches!(event, VoiceEvent::UserSaid { text, item_id } if text == "done" && item_id == "u")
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
                VoiceEvent::AssistantSaid { text, item_id } => {
                    Some((text.as_str(), item_id.as_str()))
                }
                _ => None,
            })
            .collect();
        assert_eq!(said, [("abcdefghij", "item_1")]);
    }

    /// Stopping a call while a reply is still playing hands the caller the heard part of that
    /// reply, then `Stopped`, so `/voice off` and leaving a session keep what was said.
    ///
    /// Rejects a stop that detaches the worker and drops its last events unread.
    #[test]
    fn stopping_while_a_reply_plays_returns_the_heard_part_and_then_stopped() {
        let sent = Arc::new(Mutex::new(Vec::new()));
        let queued = Arc::new(Mutex::new(Vec::new()));
        let mut handle = VoiceHandle::start_with(
            Box::new(MockProvider {
                incoming: vec![
                    created("r1"),
                    audio("r1", "item_1", 4800),
                    ProviderEvent::AssistantTextDone {
                        response_id: "r1".to_string(),
                        text: "abcdefghijklmnopqrst".to_string(),
                    },
                    user_said_done(),
                ]
                .into(),
                sent: Arc::clone(&sent),
            }),
            Box::new(PartlyPlayed {
                played: 2400,
                queued: Arc::clone(&queued),
                total: 0,
            }),
            "gpt-realtime".to_string(),
            "alloy".to_string(),
        );
        // The reply is in the worker before the stop, so what is left to it is the cut.
        drain_until(&handle, is_user_said_done);

        let events = handle.stop_and_drain(Duration::from_secs(5));

        assert!(events.contains(&VoiceEvent::AssistantSaid {
            text: "abcdefghij".to_string(),
            item_id: "item_1".to_string(),
        }));
        assert_eq!(events.last(), Some(&VoiceEvent::Stopped));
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
            |e| matches!(e, VoiceEvent::AssistantSaid { .. }),
        );

        assert!(events.contains(&VoiceEvent::AssistantSaid {
            text: "all of it".to_string(),
            item_id: "item_1".to_string(),
        }));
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

    /// An audio device whose speaker never finishes what it was handed, and whose microphone
    /// holds the samples a test puts in `mic`. `queued` is shared so a test can say the speaker
    /// has finished playing.
    struct EchoAudio {
        mic: Arc<Mutex<Vec<i16>>>,
        queued: Arc<std::sync::atomic::AtomicUsize>,
    }

    impl AudioIO for EchoAudio {
        fn drain_mic(&mut self, out: &mut Vec<i16>) {
            out.append(&mut self.mic.lock().unwrap());
        }

        fn queue_playback(&mut self, samples: &[i16]) {
            self.queued.fetch_add(samples.len(), Ordering::SeqCst);
        }

        fn clear_playback(&mut self) {
            self.queued.store(0, Ordering::SeqCst);
        }

        fn pending_playback(&self) -> usize {
            self.queued.load(Ordering::SeqCst)
        }

        fn set_muted(&mut self, _muted: bool) {}
    }

    /// An `EchoAudio`-like device whose `drain_mic` hands samples over only where the preceding
    /// [`AudioIO::pending_playback`] call answered 0, closing the race a test using plain
    /// `EchoAudio` has between checking the half-duplex gate and draining the microphone: between
    /// those two calls, the test thread can clear `queued` and write fresh samples, which
    /// `EchoAudio::drain_mic` would then hand over from a pass the gate had already decided to
    /// discard. `mic_released` starts `true` so a caller that never calls `pending_playback`
    /// (half duplex off) still gets its samples; the session always calls `pending_playback`
    /// before deciding whether a pass is gated, so `drain_mic` here never disagrees with that
    /// decision. `drain_mic` always empties `mic`, as a real capture buffer is drained whether or
    /// not the caller keeps what it returns.
    struct GatedMicAudio {
        mic: Arc<Mutex<Vec<i16>>>,
        queued: Arc<std::sync::atomic::AtomicUsize>,
        mic_released: Arc<AtomicBool>,
    }

    impl AudioIO for GatedMicAudio {
        fn drain_mic(&mut self, out: &mut Vec<i16>) {
            let mut taken = std::mem::take(&mut *self.mic.lock().unwrap());
            if self.mic_released.load(Ordering::SeqCst) {
                out.append(&mut taken);
            }
        }

        fn queue_playback(&mut self, samples: &[i16]) {
            self.queued.fetch_add(samples.len(), Ordering::SeqCst);
        }

        fn clear_playback(&mut self) {
            self.queued.store(0, Ordering::SeqCst);
        }

        fn pending_playback(&self) -> usize {
            let pending = self.queued.load(Ordering::SeqCst);
            self.mic_released.store(pending == 0, Ordering::SeqCst);
            pending
        }

        fn set_muted(&mut self, _muted: bool) {}
    }

    /// Put `samples` in the shared microphone and wait until the session has taken them, which is
    /// the end of the pass that read them, then do it once more so the pass that read the first
    /// batch has finished sending or discarding it. Fails with `what` at the deadline.
    fn wait_until_microphone_is_read(mic: &Mutex<Vec<i16>>, samples: usize, what: &str) {
        for _ in 0..2 {
            mic.lock().unwrap().extend(vec![5_i16; samples]);
            let deadline = std::time::Instant::now() + Duration::from_secs(5);
            while !mic.lock().unwrap().is_empty() {
                assert!(std::time::Instant::now() < deadline, "{what}");
                thread::sleep(Duration::from_millis(5));
            }
        }
    }

    /// Whether microphone audio captured while the assistant speaks reaches the provider, for a
    /// session started with `half_duplex`.
    fn microphone_reaches_the_provider_while_speaking(half_duplex: bool) -> bool {
        let sent = Arc::new(Mutex::new(Vec::new()));
        let mic = Arc::new(Mutex::new(Vec::new()));
        let mut handle = VoiceHandle::start_with_half_duplex(
            Box::new(MockProvider {
                incoming: VecDeque::from([created("r1"), audio("r1", "item_1", 64)]),
                sent: Arc::clone(&sent),
            }),
            Box::new(EchoAudio {
                mic: Arc::clone(&mic),
                queued: Arc::default(),
            }),
            "gpt-realtime".to_string(),
            "alloy".to_string(),
            half_duplex,
        );
        drain_until(&handle, |e| {
            *e == VoiceEvent::StateChanged(VoiceState::Speaking)
        });
        mic.lock().unwrap().extend([5_i16; 64]);
        let deadline =
            std::time::Instant::now() + Duration::from_secs(if half_duplex { 1 } else { 5 });
        let mut reached = false;
        while !reached && std::time::Instant::now() < deadline {
            reached = sent
                .lock()
                .unwrap()
                .iter()
                .any(|c| matches!(c, ClientCommand::SendAudio(samples) if samples.len() == 64));
            thread::sleep(Duration::from_millis(5));
        }
        handle.stop_and_join();
        reached
    }

    /// With push to talk, microphone audio is sent only between the start and end of a turn, the
    /// start clears the service's buffer, and the end sends the audio, a commit and a response request
    /// in that order.
    ///
    /// Rejects a loop that forwards the microphone outside a turn, one that never commits, and one
    /// that commits before the last captured audio is sent.
    #[test]
    fn push_to_talk_sends_audio_only_inside_a_turn_and_then_commits() {
        let sent = Arc::new(Mutex::new(Vec::new()));
        let mic = Arc::new(Mutex::new(Vec::new()));
        let mut handle = VoiceHandle::start_with_push_to_talk(
            Box::new(MockProvider {
                incoming: VecDeque::new(),
                sent: Arc::clone(&sent),
            }),
            Box::new(EchoAudio {
                mic: Arc::clone(&mic),
                queued: Arc::default(),
            }),
            "gpt-realtime".to_string(),
            "alloy".to_string(),
        );
        wait_until_microphone_is_read(&mic, 64, "the microphone was not read before the turn");
        assert!(sent.lock().unwrap().is_empty(), "audio sent outside a turn");

        handle.set_talking(true);
        wait_until(&sent, |s| s.contains(&ClientCommand::ClearAudio));
        mic.lock().unwrap().extend(vec![2_i16; MIC_CHUNK_SAMPLES]);
        wait_until(&sent, |s| {
            s.iter()
                .any(|c| matches!(c, ClientCommand::SendAudio(a) if a[0] == 2))
        });
        handle.set_talking(false);
        wait_until(&sent, |s| s.contains(&ClientCommand::RequestResponse));
        wait_until_microphone_is_read(&mic, 64, "the microphone was not read after the turn");
        handle.stop_and_join();

        assert_eq!(
            *sent.lock().unwrap(),
            [
                ClientCommand::ClearAudio,
                ClientCommand::SendAudio(vec![2; MIC_CHUNK_SAMPLES]),
                ClientCommand::CommitAudio,
                ClientCommand::RequestResponse
            ]
        );
    }

    /// A provider whose events a test adds while the session runs. With `hold` set, the first
    /// audio sent reports on the first channel and waits for the second.
    struct LiveProvider {
        incoming: Arc<Mutex<VecDeque<ProviderEvent>>>,
        sent: Arc<Mutex<Vec<ClientCommand>>>,
        hold: Option<(Sender<()>, Receiver<()>)>,
    }

    impl VoiceProvider for LiveProvider {
        fn send(&mut self, cmd: ClientCommand) -> Result<(), VoiceError> {
            let audio = matches!(cmd, ClientCommand::SendAudio(_));
            self.sent
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .push(cmd);
            if audio && let Some((entered, release)) = self.hold.take() {
                entered.send(()).ok();
                release.recv_timeout(Duration::from_secs(5)).ok();
            }
            Ok(())
        }

        fn poll(&mut self) -> Result<Option<ProviderEvent>, VoiceError> {
            Ok(self
                .incoming
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .pop_front())
        }

        fn close(&mut self) {}
    }

    /// A push-to-talk session and what a test reads and feeds it through.
    struct PushToTalk {
        handle: VoiceHandle,
        incoming: Arc<Mutex<VecDeque<ProviderEvent>>>,
        sent: Arc<Mutex<Vec<ClientCommand>>>,
        mic: Arc<Mutex<Vec<i16>>>,
        queued: Arc<std::sync::atomic::AtomicUsize>,
    }

    fn push_to_talk_session(hold: Option<(Sender<()>, Receiver<()>)>) -> PushToTalk {
        let incoming = Arc::new(Mutex::new(VecDeque::new()));
        let sent = Arc::new(Mutex::new(Vec::new()));
        let mic = Arc::new(Mutex::new(Vec::new()));
        let queued = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let handle = VoiceHandle::start_with_push_to_talk(
            Box::new(LiveProvider {
                incoming: Arc::clone(&incoming),
                sent: Arc::clone(&sent),
                hold,
            }),
            Box::new(EchoAudio {
                mic: Arc::clone(&mic),
                queued: Arc::clone(&queued),
            }),
            "gpt-realtime".to_string(),
            "alloy".to_string(),
        );
        PushToTalk {
            handle,
            incoming,
            sent,
            mic,
            queued,
        }
    }

    /// Audio still unread when the turn ends is sent before the commit. The loop is held inside a
    /// send while the audio and the end are queued, so the next thing it handles is the end.
    ///
    /// Rejects a loop that commits without reading the microphone, or reads it after the commit.
    #[test]
    fn the_last_captured_audio_is_sent_before_the_turn_is_committed() {
        let (entered_tx, entered) = mpsc::channel();
        let (release, release_rx) = mpsc::channel();
        let mut talk = push_to_talk_session(Some((entered_tx, release_rx)));
        talk.handle.set_talking(true);
        wait_until(&talk.sent, |s| s.contains(&ClientCommand::ClearAudio));
        talk.mic
            .lock()
            .unwrap()
            .extend(vec![2_i16; MIC_CHUNK_SAMPLES]);
        entered.recv_timeout(Duration::from_secs(5)).unwrap();
        talk.mic.lock().unwrap().extend([4_i16; 64]);
        talk.handle.set_talking(false);
        release.send(()).unwrap();
        wait_until(&talk.sent, |s| s.contains(&ClientCommand::RequestResponse));
        talk.handle.stop_and_join();

        assert_eq!(
            *talk.sent.lock().unwrap(),
            [
                ClientCommand::ClearAudio,
                ClientCommand::SendAudio(vec![2; MIC_CHUNK_SAMPLES]),
                ClientCommand::SendAudio(vec![4; 64]),
                ClientCommand::CommitAudio,
                ClientCommand::RequestResponse
            ]
        );
    }

    /// A turn that captured under 100 ms asks for nothing and says so.
    ///
    /// Rejects a loop that commits an empty or near-empty buffer and asks for a reply to it.
    #[test]
    fn a_turn_with_too_little_audio_is_neither_committed_nor_answered() {
        let mut talk = push_to_talk_session(None);
        talk.handle.set_talking(true);
        wait_until(&talk.sent, |s| s.contains(&ClientCommand::ClearAudio));
        talk.handle.set_talking(false);
        let events = drain_until(&talk.handle, |e| *e == VoiceEvent::NothingSent);
        talk.handle.stop_and_join();

        assert_eq!(events.last(), Some(&VoiceEvent::NothingSent), "{events:?}");
        assert_eq!(*talk.sent.lock().unwrap(), [ClientCommand::ClearAudio]);
    }

    /// Starting a turn during a reply cancels and truncates it and empties the speaker, and so
    /// does a reply that starts inside a turn.
    ///
    /// Rejects a turn that opens the microphone over a reply that keeps playing.
    #[test]
    fn a_turn_interrupts_the_reply() {
        let mut talk = push_to_talk_session(None);
        talk.incoming
            .lock()
            .unwrap()
            .extend([created("r1"), audio("r1", "item_1", 4800)]);
        drain_until(&talk.handle, |e| {
            *e == VoiceEvent::StateChanged(VoiceState::Speaking)
        });
        talk.handle.set_talking(true);
        wait_until(&talk.sent, |s| s.contains(&ClientCommand::ClearAudio));
        assert_eq!(talk.queued.load(Ordering::SeqCst), 0);
        talk.incoming.lock().unwrap().push_back(created("r2"));
        wait_until(&talk.sent, |s| {
            s.iter()
                .filter(|c| **c == ClientCommand::CancelResponse)
                .count()
                == 2
        });
        talk.handle.stop_and_join();

        assert!(
            talk.sent
                .lock()
                .unwrap()
                .contains(&ClientCommand::TruncateItem {
                    item_id: "item_1".to_string(),
                    audio_end_ms: 0,
                })
        );
    }

    /// An answer and a status sentence wait while a turn is open, and until the reply the turn
    /// asked for has started and ended.
    ///
    /// Rejects a loop that speaks over the person, or asks for a second response before the first
    /// is reported as created.
    #[test]
    fn nothing_else_is_asked_for_during_a_turn_or_before_its_reply_starts() {
        let mut talk = push_to_talk_session(None);
        let held = |sent: &Mutex<Vec<ClientCommand>>| {
            !sent.lock().unwrap().iter().any(|c| {
                matches!(
                    c,
                    ClientCommand::Announce(_) | ClientCommand::SendToolResult { .. }
                )
            })
        };
        talk.handle.set_talking(true);
        wait_until(&talk.sent, |s| s.contains(&ClientCommand::ClearAudio));
        talk.handle.announce("still working".to_string());
        talk.handle
            .answer_call("call_1".to_string(), "busy".to_string());
        wait_until_microphone_is_read(&talk.mic, MIC_CHUNK_SAMPLES, "the turn was not read");
        assert!(held(&talk.sent), "sent during the turn");

        talk.handle.set_talking(false);
        wait_until(&talk.sent, |s| s.contains(&ClientCommand::RequestResponse));
        wait_until_microphone_is_read(&talk.mic, 64, "the loop did not go on");
        assert!(held(&talk.sent), "sent before the reply started");

        talk.incoming.lock().unwrap().extend([
            created("r1"),
            ProviderEvent::ResponseDone {
                response_id: "r1".to_string(),
            },
        ]);
        wait_until(&talk.sent, |s| {
            s.iter()
                .any(|c| matches!(c, ClientCommand::SendToolResult { .. }))
        });
        talk.handle.stop_and_join();
    }

    /// A turn open when the connection is lost is closed, so the new session hears nothing until
    /// the person starts another.
    ///
    /// Rejects a loop that keeps the turn open across a reconnect.
    #[test]
    fn a_reconnect_closes_the_open_turn() {
        let released = Arc::new(AtomicBool::new(false));
        let first_sent = Arc::new(Mutex::new(Vec::new()));
        let next_sent = Arc::new(Mutex::new(Vec::new()));
        let into_next = Arc::clone(&next_sent);
        let mic = Arc::new(Mutex::new(Vec::new()));
        let reconnect: Reconnect = Box::new(move || {
            Ok(Box::new(MockProvider {
                incoming: VecDeque::new(),
                sent: Arc::clone(&into_next),
            }))
        });
        let mut handle = VoiceHandle::start_gated(
            Box::new(HeldFailure {
                inner: EndingProvider {
                    events: VecDeque::new(),
                    end: Some(VoiceError::ServerClosed {
                        code: Some(1001),
                        reason: "going away".to_string(),
                    }),
                    sent: Arc::clone(&first_sent),
                },
                released: Arc::clone(&released),
            }),
            Box::new(EchoAudio {
                mic: Arc::clone(&mic),
                queued: Arc::default(),
            }),
            "gpt-realtime".to_string(),
            "alloy".to_string(),
            task_result_plan(),
            NullSink,
            Some((reconnect, quick_backoff(1))),
            false,
            true,
            false,
        );
        handle.set_talking(true);
        wait_until(&first_sent, |s| s.contains(&ClientCommand::ClearAudio));
        released.store(true, Ordering::SeqCst);
        let events = drain_until(&handle, |e| *e == VoiceEvent::Reconnected);
        assert_eq!(events.last(), Some(&VoiceEvent::Reconnected), "{events:?}");
        wait_until_microphone_is_read(&mic, 64, "the new session did not read the microphone");
        handle.stop_and_join();

        assert!(next_sent.lock().unwrap().is_empty());
    }

    /// A session with server detection ignores the start and end of a turn.
    ///
    /// Rejects a loop that clears, commits or asks for a response in `server` mode.
    #[test]
    fn a_server_detection_session_ignores_talk() {
        let sent = Arc::new(Mutex::new(Vec::new()));
        let mic = Arc::new(Mutex::new(Vec::new()));
        let mut handle = VoiceHandle::start_with(
            Box::new(MockProvider {
                incoming: VecDeque::new(),
                sent: Arc::clone(&sent),
            }),
            Box::new(EchoAudio {
                mic: Arc::clone(&mic),
                queued: Arc::default(),
            }),
            "gpt-realtime".to_string(),
            "alloy".to_string(),
        );
        handle.set_talking(true);
        wait_until_microphone_is_read(&mic, 64, "the microphone was not read");
        handle.set_talking(false);
        wait_until_microphone_is_read(&mic, 64, "the microphone was not read again");
        handle.stop_and_join();

        let sent = sent.lock().unwrap();
        assert!(!sent.is_empty());
        assert!(
            sent.iter()
                .all(|c| matches!(c, ClientCommand::SendAudio(_))),
            "{sent:?}"
        );
    }

    /// Discarding the open turn drops what was captured, clears the service's buffer and asks for
    /// nothing, and the next turn is a whole turn of its own.
    ///
    /// Rejects a discard that commits or asks for a reply, one that leaves the service's buffer
    /// uncleared, one that leaves the turn open so the next turn cannot begin, and one that does
    /// not say the turn was discarded.
    #[test]
    fn discarding_a_turn_clears_the_audio_and_the_next_turn_still_commits() {
        let mut talk = push_to_talk_session(None);
        talk.handle.set_talking(true);
        wait_until(&talk.sent, |s| s.contains(&ClientCommand::ClearAudio));
        talk.mic
            .lock()
            .unwrap()
            .extend(vec![2_i16; MIC_CHUNK_SAMPLES]);
        wait_until(&talk.sent, |s| {
            s.iter()
                .any(|c| matches!(c, ClientCommand::SendAudio(a) if a[0] == 2))
        });
        talk.handle.discard_turn();
        let events = drain_until(&talk.handle, |e| *e == VoiceEvent::TurnDiscarded);
        assert_eq!(
            events.last(),
            Some(&VoiceEvent::TurnDiscarded),
            "{events:?}"
        );
        wait_until(&talk.sent, |s| {
            s.iter()
                .filter(|c| **c == ClientCommand::ClearAudio)
                .count()
                == 2
        });
        wait_until_microphone_is_read(
            &talk.mic,
            64,
            "the microphone was not read after discarding",
        );
        assert!(
            !talk.sent.lock().unwrap().iter().any(|c| matches!(
                c,
                ClientCommand::CommitAudio | ClientCommand::RequestResponse
            )),
            "a discarded turn was committed"
        );

        talk.handle.set_talking(true);
        wait_until(&talk.sent, |s| {
            s.iter()
                .filter(|c| **c == ClientCommand::ClearAudio)
                .count()
                == 3
        });
        talk.mic
            .lock()
            .unwrap()
            .extend(vec![3_i16; MIC_CHUNK_SAMPLES]);
        wait_until(&talk.sent, |s| {
            s.iter()
                .any(|c| matches!(c, ClientCommand::SendAudio(a) if a[0] == 3))
        });
        talk.handle.set_talking(false);
        wait_until(&talk.sent, |s| s.contains(&ClientCommand::RequestResponse));
        talk.handle.stop_and_join();

        assert_eq!(
            *talk.sent.lock().unwrap(),
            [
                ClientCommand::ClearAudio,
                ClientCommand::SendAudio(vec![2; MIC_CHUNK_SAMPLES]),
                ClientCommand::ClearAudio,
                ClientCommand::ClearAudio,
                ClientCommand::SendAudio(vec![3; MIC_CHUNK_SAMPLES]),
                ClientCommand::CommitAudio,
                ClientCommand::RequestResponse
            ]
        );
    }

    /// A discard with no turn open sends nothing and reports nothing.
    ///
    /// Rejects a loop that clears the service's buffer, or reports a discarded turn, when there
    /// was no turn to discard.
    #[test]
    fn discarding_with_no_turn_open_does_nothing() {
        let mut talk = push_to_talk_session(None);
        talk.handle.discard_turn();
        wait_until_microphone_is_read(&talk.mic, 64, "the microphone was not read");
        talk.handle.set_talking(true);
        wait_until(&talk.sent, |s| s.contains(&ClientCommand::ClearAudio));
        talk.handle.set_talking(false);
        let events = drain_until(&talk.handle, |e| *e == VoiceEvent::NothingSent);
        talk.handle.stop_and_join();

        assert!(!events.contains(&VoiceEvent::TurnDiscarded), "{events:?}");
        assert_eq!(*talk.sent.lock().unwrap(), [ClientCommand::ClearAudio]);
    }

    /// A session with server detection has no turns, so a discard sends nothing even after a start.
    ///
    /// Rejects a loop that clears the service's buffer on a discard in `server` mode.
    #[test]
    fn a_server_detection_session_ignores_discard() {
        let sent = Arc::new(Mutex::new(Vec::new()));
        let mic = Arc::new(Mutex::new(Vec::new()));
        let mut handle = VoiceHandle::start_with(
            Box::new(MockProvider {
                incoming: VecDeque::new(),
                sent: Arc::clone(&sent),
            }),
            Box::new(EchoAudio {
                mic: Arc::clone(&mic),
                queued: Arc::default(),
            }),
            "gpt-realtime".to_string(),
            "alloy".to_string(),
        );
        handle.set_talking(true);
        handle.discard_turn();
        wait_until_microphone_is_read(&mic, 64, "the microphone was not read");
        handle.stop_and_join();

        let sent = sent.lock().unwrap();
        assert!(
            sent.iter()
                .all(|c| matches!(c, ClientCommand::SendAudio(_))),
            "{sent:?}"
        );
    }

    fn wait_until(sent: &Arc<Mutex<Vec<ClientCommand>>>, done: impl Fn(&[ClientCommand]) -> bool) {
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        while !done(&sent.lock().unwrap()) {
            assert!(std::time::Instant::now() < deadline, "timed out");
            thread::sleep(Duration::from_millis(5));
        }
    }

    /// With half duplex on, microphone audio captured while the assistant speaks is not sent to the
    /// provider, and with it off the same audio is sent, so the person can still interrupt.
    ///
    /// Rejects a loop that ignores the setting and always forwards the microphone, which lets the
    /// assistant's own voice from the speakers reach the service, and one that always withholds it,
    /// which ends interrupting by voice for a person who did not choose that.
    #[test]
    fn half_duplex_withholds_the_microphone_while_the_assistant_speaks() {
        assert!(
            microphone_reaches_the_provider_while_speaking(false),
            "the microphone was withheld with half duplex off"
        );
        assert!(
            !microphone_reaches_the_provider_while_speaking(true),
            "the microphone was sent while the assistant spoke with half duplex on"
        );
    }

    /// With half duplex on, microphone audio captured after the reply has ended, while the speaker
    /// still plays what was queued, is not sent to the provider.
    ///
    /// Rejects a gate that looks only at the state, which opens the microphone as soon as the
    /// provider reports the reply done, while the speaker is still playing its tail. Once the
    /// speaker has played everything, the same session sends the microphone.
    #[test]
    fn half_duplex_withholds_the_microphone_while_queued_playback_remains() {
        let sent = Arc::new(Mutex::new(Vec::new()));
        let mic = Arc::new(Mutex::new(Vec::new()));
        let queued = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let mut handle = VoiceHandle::start_with_half_duplex(
            Box::new(MockProvider {
                incoming: VecDeque::from([
                    created("r1"),
                    audio("r1", "item_1", 64),
                    ProviderEvent::AssistantAudioDone,
                ]),
                sent: Arc::clone(&sent),
            }),
            Box::new(GatedMicAudio {
                mic: Arc::clone(&mic),
                queued: Arc::clone(&queued),
                mic_released: Arc::new(AtomicBool::new(true)),
            }),
            "gpt-realtime".to_string(),
            "alloy".to_string(),
            true,
        );
        let events = drain_until(&handle, |e| {
            *e == VoiceEvent::StateChanged(VoiceState::Listening)
        });
        assert!(
            events.contains(&VoiceEvent::StateChanged(VoiceState::Speaking))
                && events.last() == Some(&VoiceEvent::StateChanged(VoiceState::Listening)),
            "the session did not go from Speaking to Listening: {events:?}"
        );
        assert!(
            queued.load(Ordering::SeqCst) > 0,
            "the speaker was not handed any audio"
        );
        wait_until_microphone_is_read(
            &mic,
            64,
            "the session did not read the microphone while queued playback remained",
        );
        assert!(
            !sent
                .lock()
                .unwrap()
                .iter()
                .any(|c| matches!(c, ClientCommand::SendAudio(_))),
            "the microphone was sent while queued playback remained"
        );

        // The speaker has played what it was handed, so the same session forwards the microphone.
        queued.store(0, Ordering::SeqCst);
        mic.lock().unwrap().extend([5_i16; 64]);
        wait_until_sent(
            &sent,
            |c| matches!(c, ClientCommand::SendAudio(samples) if samples.len() == 64),
            "the microphone was not sent after the queued playback was played",
        );
        handle.stop_and_join();
    }

    /// A text-only session shows the reply as it arrives and hands the speaker nothing, even when
    /// the provider sends audio.
    ///
    /// Rejects a loop that queues playback regardless of the modality, which makes a text-only
    /// session speak, and one that drops the text, which leaves the reply unseen.
    #[test]
    fn a_text_only_session_shows_text_and_plays_no_audio() {
        let sent = Arc::new(Mutex::new(Vec::new()));
        let queued = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let mut handle = VoiceHandle::start_with_text_only(
            Box::new(MockProvider {
                incoming: VecDeque::from([
                    created("r1"),
                    ProviderEvent::AssistantTextDelta {
                        response_id: "r1".to_string(),
                        delta: "hel".to_string(),
                    },
                    ProviderEvent::AssistantTextDone {
                        response_id: "r1".to_string(),
                        text: "hello".to_string(),
                    },
                    audio("r1", "item_1", 64),
                    ProviderEvent::ResponseDone {
                        response_id: "r1".to_string(),
                    },
                ]),
                sent: Arc::clone(&sent),
            }),
            Box::new(EchoAudio {
                mic: Arc::default(),
                queued: Arc::clone(&queued),
            }),
            "gpt-realtime".to_string(),
            "alloy".to_string(),
        );
        let (mut said, mut rested) = (false, false);
        let events = drain_until(&handle, |e| {
            said |= matches!(e, VoiceEvent::AssistantSaid { .. });
            rested |= *e == VoiceEvent::StateChanged(VoiceState::Listening);
            said && rested
        });
        handle.stop_and_join();
        assert!(
            events.contains(&VoiceEvent::AssistantSaid {
                text: "hello".to_string(),
                item_id: String::new(),
            }),
            "the reply was not recorded: {events:?}"
        );
        assert!(
            events.contains(&VoiceEvent::AssistantDelta("hel".to_string())),
            "the text was not shown: {events:?}"
        );
        assert!(
            !events.contains(&VoiceEvent::StateChanged(VoiceState::Speaking)),
            "a text-only session spoke: {events:?}"
        );
        assert_eq!(queued.load(Ordering::SeqCst), 0, "audio was queued");
    }

    /// A text-only session shows a reply that the person interrupts before its text is complete,
    /// and records what had arrived. Nothing was queued for the speaker, so nothing can be cut by
    /// what was heard.
    ///
    /// Rejects a barge-in that records a text reply by the share of audio heard, which drops it.
    #[test]
    fn a_text_only_reply_interrupted_before_it_is_complete_is_recorded_as_received() {
        let sent = Arc::new(Mutex::new(Vec::new()));
        let mut handle = VoiceHandle::start_with_text_only(
            Box::new(MockProvider {
                incoming: VecDeque::from([
                    created("r1"),
                    ProviderEvent::AssistantTextDelta {
                        response_id: "r1".to_string(),
                        delta: "hel".to_string(),
                    },
                    ProviderEvent::UserSpeechStarted,
                ]),
                sent: Arc::clone(&sent),
            }),
            Box::new(NullAudio::default()),
            "gpt-realtime".to_string(),
            "alloy".to_string(),
        );
        let events = drain_until(&handle, |e| matches!(e, VoiceEvent::AssistantSaid { .. }));
        handle.stop_and_join();
        assert!(
            events.contains(&VoiceEvent::AssistantSaid {
                text: "hel".to_string(),
                item_id: String::new(),
            }),
            "the interrupted reply was not recorded: {events:?}"
        );
        assert!(
            sent.lock()
                .unwrap()
                .contains(&ClientCommand::CancelResponse),
            "the response was not cancelled"
        );
    }

    /// A `remain_silent` call is answered with one function call output and nothing else: no
    /// request for a spoken reply, no status sentence and no delegated task.
    ///
    /// Rejects a loop that answers it as a task result (`SendToolResult`, which asks for a response
    /// and so makes the model speak) or that leaves the call unanswered.
    #[test]
    fn a_remain_silent_call_is_answered_without_a_spoken_reply() {
        let sent = Arc::new(Mutex::new(Vec::new()));
        let mut handle = VoiceHandle::start_with(
            Box::new(MockProvider {
                incoming: VecDeque::from([ProviderEvent::SilenceRequested {
                    call_id: "call_s".to_string(),
                }]),
                sent: Arc::clone(&sent),
            }),
            Box::new(NullAudio::default()),
            "gpt-realtime".to_string(),
            "alloy".to_string(),
        );
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        while sent.lock().unwrap().is_empty() && std::time::Instant::now() < deadline {
            thread::sleep(Duration::from_millis(5));
        }
        // The loop would send a result or a sentence within a few passes, so wait past them.
        thread::sleep(Duration::from_millis(300));
        handle.stop_and_join();
        assert_eq!(
            *sent.lock().unwrap(),
            [ClientCommand::AnswerSilently {
                call_id: "call_s".to_string()
            }]
        );
    }

    /// Microphone audio of a person speaking while a delegated task runs goes to the provider, so
    /// the person can steer or cancel the task by voice, and a muted microphone sends none.
    ///
    /// Rejects a loop that discards microphone audio while a task is running.
    #[test]
    fn microphone_audio_is_forwarded_while_a_task_runs_and_not_while_muted() {
        struct Mic(Arc<Mutex<Vec<i16>>>, Arc<AtomicBool>);
        impl AudioIO for Mic {
            fn drain_mic(&mut self, out: &mut Vec<i16>) {
                out.append(&mut self.0.lock().unwrap());
            }
            fn queue_playback(&mut self, _samples: &[i16]) {}
            fn clear_playback(&mut self) {}
            fn pending_playback(&self) -> usize {
                0
            }
            fn set_muted(&mut self, muted: bool) {
                self.1.store(muted, Ordering::SeqCst);
            }
        }
        let sent = Arc::new(Mutex::new(Vec::new()));
        let mic = Arc::new(Mutex::new(Vec::new()));
        let applied = Arc::new(AtomicBool::new(false));
        let mut handle = VoiceHandle::start_with(
            Box::new(MockProvider {
                incoming: VecDeque::from([ProviderEvent::TaskRequested {
                    call_id: "call_1".to_string(),
                    task: "list the crates".to_string(),
                }]),
                sent: Arc::clone(&sent),
            }),
            Box::new(Mic(Arc::clone(&mic), Arc::clone(&applied))),
            "gpt-realtime".to_string(),
            "alloy".to_string(),
        );
        drain_until(&handle, |e| matches!(e, VoiceEvent::RunTask { .. }));
        mic.lock().unwrap().extend([5_i16; 64]);
        let deadline = std::time::Instant::now() + Duration::from_secs(2);
        while !sent
            .lock()
            .unwrap()
            .iter()
            .any(|c| matches!(c, ClientCommand::SendAudio(_)))
            && std::time::Instant::now() < deadline
        {
            thread::sleep(Duration::from_millis(5));
        }
        assert!(
            sent.lock()
                .unwrap()
                .iter()
                .any(|c| matches!(c, ClientCommand::SendAudio(samples) if samples.len() == 64)),
            "audio was discarded while the task ran"
        );

        // The loop applies a mute on the microphone before it reads the next samples, and a task
        // that is waiting emits no state for it, so the stub's flag is the signal to wait for.
        handle.set_muted(true);
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        while !applied.load(Ordering::SeqCst) {
            assert!(
                std::time::Instant::now() < deadline,
                "the mute was not applied to the microphone"
            );
            thread::sleep(Duration::from_millis(5));
        }
        let before = sent.lock().unwrap().len();
        mic.lock().unwrap().extend([5_i16; 64]);
        // Nothing is sent for muted audio, so no event says the loop read and dropped these
        // samples. This delay is several passes of the loop (it sleeps `IDLE_SLEEP` between idle
        // passes), and the first half of the test shows the same loop does forward audio.
        thread::sleep(Duration::from_millis(100));
        assert_eq!(sent.lock().unwrap().len(), before, "muted audio was sent");
        handle.stop_and_join();
    }

    /// The loop takes no more calls than [`MOST_OPEN_CALLS`] at once, and takes one again once a
    /// call has been answered. Rejects a loop that keeps every call id the server sends, and one
    /// that stops taking calls for good.
    #[test]
    fn a_call_past_the_most_open_at_once_is_not_taken() {
        let sent = Arc::new(Mutex::new(Vec::new()));
        let (events, incoming) = mpsc::channel();
        let mut handle = VoiceHandle::start_with(
            Box::new(FedProvider {
                incoming,
                sent: Arc::clone(&sent),
            }),
            Box::new(NullAudio::default()),
            "gpt-realtime".to_string(),
            "alloy".to_string(),
        );
        let call = |n: usize| ProviderEvent::CancelRequested {
            call_id: format!("call_{n}"),
        };
        let is_marker = |e: &VoiceEvent| matches!(e, VoiceEvent::Error(m) if m == "marker");
        let taken = |seen: &[VoiceEvent]| {
            seen.iter()
                .filter(|e| matches!(e, VoiceEvent::CancelTask { .. }))
                .count()
        };
        for n in 0..MOST_OPEN_CALLS + 5 {
            events.send(call(n)).unwrap();
        }
        events
            .send(ProviderEvent::Error("marker".to_string()))
            .unwrap();
        let seen = drain_until(&handle, is_marker);
        assert_eq!(taken(&seen), MOST_OPEN_CALLS);

        handle.answer_call("call_0".to_string(), "Stopped.".to_string());
        wait_until_sent(
            &sent,
            |c| matches!(c, ClientCommand::SendToolResult { .. }),
            "the answer was not sent",
        );
        events.send(call(1000)).unwrap();
        events
            .send(ProviderEvent::Error("marker".to_string()))
            .unwrap();
        let seen = drain_until(&handle, is_marker);
        assert_eq!(taken(&seen), 1);
        handle.stop_and_join();
    }

    /// A `cancel_task` call reaches the UI as an event, and an announcement the UI asks for is sent
    /// to the provider as one, after the task is requested.
    ///
    /// Rejects a loop that drops the cancel call, or that never sends a status sentence.
    #[test]
    fn a_cancel_call_is_surfaced_and_a_status_sentence_is_sent() {
        let (sent, events, _) = run_replies(
            vec![
                ProviderEvent::CancelRequested {
                    call_id: "call_c".to_string(),
                },
                user_said_done(),
            ],
            0,
            is_user_said_done,
        );
        assert!(events.contains(&VoiceEvent::CancelTask {
            call_id: "call_c".to_string()
        }));
        assert!(sent.is_empty(), "{sent:?}");

        let sent = Arc::new(Mutex::new(Vec::new()));
        let mut handle = VoiceHandle::start_with(
            Box::new(MockProvider {
                incoming: VecDeque::new(),
                sent: Arc::clone(&sent),
            }),
            Box::new(NullAudio::default()),
            "gpt-realtime".to_string(),
            "alloy".to_string(),
        );
        handle.announce("The task is still running.".to_string());
        handle.answer_call("call_c".to_string(), "Stopped.".to_string());
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        while sent.lock().unwrap().len() < 2 && std::time::Instant::now() < deadline {
            thread::sleep(Duration::from_millis(5));
        }
        handle.stop_and_join();
        let sent = sent.lock().unwrap();
        assert_eq!(
            sent[0],
            ClientCommand::SendToolResult {
                call_id: "call_c".to_string(),
                output: "Stopped.".to_string()
            }
        );
        assert_eq!(
            sent[1],
            ClientCommand::Announce("The task is still running.".to_string())
        );
    }

    /// A provider whose events arrive through a channel, so a test decides when each one is
    /// delivered. It records what it was sent.
    struct FedProvider {
        incoming: Receiver<ProviderEvent>,
        sent: Arc<Mutex<Vec<ClientCommand>>>,
    }

    impl VoiceProvider for FedProvider {
        fn send(&mut self, cmd: ClientCommand) -> Result<(), VoiceError> {
            self.sent
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push(cmd);
            Ok(())
        }

        fn poll(&mut self) -> Result<Option<ProviderEvent>, VoiceError> {
            Ok(self.incoming.try_recv().ok())
        }

        fn close(&mut self) {}
    }

    /// A status sentence is held while a response is being generated and sent once it ends.
    ///
    /// Rejects a loop that asks for a response while another is active, which the API refuses, and
    /// one that holds the sentence and never sends it.
    #[test]
    fn a_status_sentence_waits_for_the_active_response_to_end() {
        let sent = Arc::new(Mutex::new(Vec::new()));
        let (events, incoming) = mpsc::channel();
        let mut handle = VoiceHandle::start_with(
            Box::new(FedProvider {
                incoming,
                sent: Arc::clone(&sent),
            }),
            Box::new(NullAudio::default()),
            "gpt-realtime".to_string(),
            "alloy".to_string(),
        );
        // The response is started before the sentence is asked for, and the loop takes commands
        // before it polls the provider and sends after both, so the sentence is held at every pass.
        events.send(created("r1")).unwrap();
        handle.announce("Working.".to_string());
        // Nothing is sent while the response is active, so no event says the loop considered the
        // sentence and held it. This delay is several passes of the loop, which sleeps
        // `IDLE_SLEEP` between idle passes; the sentence going out below shows it was held and
        // not lost.
        thread::sleep(Duration::from_millis(300));
        assert!(
            sent.lock().unwrap().is_empty(),
            "announced during a response"
        );

        events
            .send(ProviderEvent::ResponseDone {
                response_id: "r1".to_string(),
            })
            .unwrap();
        wait_until_sent(
            &sent,
            |c| *c == ClientCommand::Announce("Working.".to_string()),
            "the status sentence was not sent after the response ended",
        );
        handle.stop_and_join();
    }

    /// A line the person typed is held while a response is being generated, and sent once, as typed
    /// text, after it ends.
    ///
    /// Rejects a loop that asks for a response while another is active, and one that sends the
    /// text twice or never.
    #[test]
    fn typed_text_waits_for_the_active_response_and_is_sent_once() {
        let sent = Arc::new(Mutex::new(Vec::new()));
        let (events, incoming) = mpsc::channel();
        let mut handle = VoiceHandle::start_with(
            Box::new(FedProvider {
                incoming,
                sent: Arc::clone(&sent),
            }),
            Box::new(NullAudio::default()),
            "gpt-realtime".to_string(),
            "alloy".to_string(),
        );
        events.send(created("r1")).unwrap();
        handle.say_typed("hello".to_string());
        // Nothing is sent while the response is active, so no event says the loop considered the
        // line and held it. This delay is several passes of the loop, which sleeps `IDLE_SLEEP`
        // between idle passes; the line going out below shows it was held and not lost.
        thread::sleep(Duration::from_millis(300));
        assert!(sent.lock().unwrap().is_empty(), "sent during a response");

        events
            .send(ProviderEvent::ResponseDone {
                response_id: "r1".to_string(),
            })
            .unwrap();
        wait_until_sent(
            &sent,
            |c| *c == ClientCommand::TypedText("hello".to_string()),
            "the typed text was not sent after the response ended",
        );
        // A second send would be one that should not happen, so there is nothing to wait for.
        // This delay is several passes of the loop, any of which could send the line again.
        thread::sleep(Duration::from_millis(300));
        let count = sent
            .lock()
            .unwrap()
            .iter()
            .filter(|c| matches!(c, ClientCommand::TypedText(_)))
            .count();
        assert_eq!(count, 1);
        handle.stop_and_join();
    }

    /// A task's result that the session holds back while a response is being generated belongs to
    /// the connection that made the call. When the connection is replaced it is dropped and the
    /// person is told it was not spoken, and the new session is sent nothing for the call.
    ///
    /// Rejects a reconnect that leaves the held result in the queue, which sends the new session a
    /// result for a call it never made as soon as its first response is idle.
    #[test]
    fn a_task_result_held_back_by_a_response_is_not_sent_to_the_replacement_session() {
        let replacement_sent = Arc::new(Mutex::new(Vec::new()));
        let into_next = Arc::clone(&replacement_sent);
        let released = Arc::new(AtomicBool::new(false));
        let mut handle = VoiceHandle::start_with_reconnect(
            Box::new(HeldFailure {
                inner: EndingProvider {
                    // The response never ends, so the result is held when the task completes.
                    events: VecDeque::from([
                        created("r1"),
                        ProviderEvent::TaskRequested {
                            call_id: "call_old".to_string(),
                            task: "list crates".to_string(),
                        },
                    ]),
                    end: Some(VoiceError::Dropped),
                    sent: Arc::default(),
                },
                released: Arc::clone(&released),
            }),
            Box::new(NullAudio::default()),
            "gpt-realtime".to_string(),
            "alloy".to_string(),
            NullSink,
            Box::new(move || {
                Ok(Box::new(EndingProvider {
                    events: VecDeque::new(),
                    end: None,
                    sent: Arc::clone(&into_next),
                }) as Box<dyn VoiceProvider>)
            }),
            quick_backoff(3),
        );
        drain_until(&handle, |e| matches!(e, VoiceEvent::RunTask { .. }));
        handle.complete_task("call_old".to_string(), "Found 38 crates.".to_string());
        // `Thinking` is emitted as the completion is taken into the queue.
        drain_until(&handle, |e| {
            matches!(e, VoiceEvent::StateChanged(VoiceState::Thinking))
        });
        released.store(true, Ordering::SeqCst);
        let seen = drain_until(&handle, |e| matches!(e, VoiceEvent::Reconnected));

        assert!(
            seen.contains(&VoiceEvent::Error(TASK_RESULT_LOST.to_string())),
            "{seen:?}"
        );
        // A result held across the reconnect would go first, and the first send of a queue is not
        // held by the gap, so this answer being sent first shows nothing was ahead of it.
        handle.answer_call("call_new".to_string(), "Stopped.".to_string());
        wait_until_sent(
            &replacement_sent,
            |c| matches!(c, ClientCommand::SendToolResult { call_id, .. } if call_id == "call_new"),
            "the new session was not sent its own answer",
        );
        handle.stop_and_join();
        assert_eq!(
            *replacement_sent.lock().unwrap(),
            [ClientCommand::SendToolResult {
                call_id: "call_new".to_string(),
                output: "Stopped.".to_string(),
            }],
            "the new session was sent a result for a call it never made"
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
            None,
            false,
            false,
            false,
        );
        drain_until(&handle, |e| matches!(e, VoiceEvent::RunTask { .. }));
        handle.complete_task("call_9".to_string(), summary.to_string());
        // The result is sent on a later pass of the loop than the state change, so a stop after
        // the state change alone can end the session before it is written.
        wait_until_sent(
            &sent,
            |c| matches!(c, ClientCommand::SendToolResult { .. }),
            "the task result was not sent",
        );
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
            noise_reduction: crate::config::NoiseReduction::NearField,
            half_duplex: false,
            vad_mode: Default::default(),
            vad_threshold: 0.5,
            vad_prefix_padding_ms: 300,
            vad_silence_ms: 500,
            output_modality: crate::config::OutputModality::Audio,
            input_device: None,
            output_device: None,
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

    /// A microphone the system does not allow ends the session as unavailable before it has
    /// listened, with the refusal and where to change it, and the session continues as text.
    ///
    /// Rejects: a session that treats a refused open as success and shows "listening" over a
    /// microphone that delivers silence, and a refusal that reaches the person as a generic error
    /// and not as the unavailable-audio message.
    #[test]
    fn a_refused_microphone_ends_the_session_as_unavailable_without_listening() {
        let config = VoiceConfig {
            provider: crate::config::VoiceProviderKind::OpenAiRealtime,
            endpoint: "ws://127.0.0.1:9/realtime".to_string(),
            model: "gpt-realtime".to_string(),
            voice: "alloy".to_string(),
            transcription_model: "gpt-4o-mini-transcribe".to_string(),
            api_key: bravebot_config::Secret::new("sk-unused"),
            instructions: "x".to_string(),
            noise_reduction: crate::config::NoiseReduction::NearField,
            half_duplex: false,
            vad_mode: Default::default(),
            vad_threshold: 0.5,
            vad_prefix_padding_ms: 300,
            vad_silence_ms: 500,
            output_modality: crate::config::OutputModality::Audio,
            input_device: None,
            output_device: None,
        };
        let mut handle =
            VoiceHandle::start_live_with(config, Permissions::default(), NullSink, || {
                crate::health::microphone_access(2)
                    .map(|()| Box::new(NullAudio::default()) as Box<dyn AudioIO>)
            });

        let events = every_event_until_stopped(&handle);
        handle.stop_and_join();

        assert!(
            events.iter().any(|e| matches!(
                e,
                VoiceEvent::AudioUnavailable(message)
                    if message.contains("not allowed") && message.contains("System Settings")
            )),
            "{events:?}"
        );
        assert!(
            !events
                .iter()
                .any(|e| matches!(e, VoiceEvent::StateChanged(VoiceState::Listening))),
            "{events:?}"
        );
        assert_eq!(events.last(), Some(&VoiceEvent::Stopped));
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

    /// A provider that reports `events`, and then fails with `end`. It records what it was sent.
    struct EndingProvider {
        events: VecDeque<ProviderEvent>,
        end: Option<VoiceError>,
        sent: Arc<Mutex<Vec<ClientCommand>>>,
    }

    impl VoiceProvider for EndingProvider {
        fn send(&mut self, cmd: ClientCommand) -> Result<(), VoiceError> {
            self.sent
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push(cmd);
            Ok(())
        }

        fn poll(&mut self) -> Result<Option<ProviderEvent>, VoiceError> {
            if let Some(event) = self.events.pop_front() {
                return Ok(Some(event));
            }
            self.end.take().map_or(Ok(None), Err)
        }

        fn close(&mut self) {}
    }

    fn quick_backoff(attempts: usize) -> Backoff {
        Backoff {
            delays: vec![Duration::from_millis(10); attempts],
            stable_after: Duration::from_secs(60),
        }
    }

    fn spoken(text: &str, reply: &str) -> VecDeque<ProviderEvent> {
        VecDeque::from([
            ProviderEvent::SessionReady {
                session_id: "s".to_string(),
            },
            ProviderEvent::UserTranscript {
                item_id: "u".to_string(),
                text: text.to_string(),
            },
            ProviderEvent::AssistantTextDone {
                response_id: "r".to_string(),
                text: reply.to_string(),
            },
        ])
    }

    fn all_events_until_stopped(handle: &VoiceHandle) -> Vec<VoiceEvent> {
        drain_until(handle, |e| matches!(e, VoiceEvent::Stopped))
    }

    /// A server close the session cannot recover from is shown with its code and reason before the
    /// session stops, and no new connection is tried. The loop used to end on any provider error
    /// with the error text, and on a plain close with nothing, so a person saw only that voice mode
    /// stopped. An implementation that retries a policy violation connects again and again.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_server_close_with_a_refusing_code_is_shown_with_its_code_and_is_not_retried() {
        let connects = Arc::new(Mutex::new(0_usize));
        let counted = Arc::clone(&connects);
        let mut handle = VoiceHandle::start_with_reconnect(
            Box::new(EndingProvider {
                events: VecDeque::new(),
                end: Some(VoiceError::ServerClosed {
                    code: Some(1008),
                    reason: "policy".to_string(),
                }),
                sent: Arc::default(),
            }),
            Box::new(NullAudio::default()),
            "gpt-realtime".to_string(),
            "alloy".to_string(),
            NullSink,
            Box::new(move || {
                *counted.lock().unwrap() += 1;
                Err(VoiceError::Connect("unreachable".to_string()))
            }),
            quick_backoff(3),
        );
        let events = all_events_until_stopped(&handle);
        handle.stop_and_join();

        let shown = events
            .iter()
            .find_map(|e| match e {
                VoiceEvent::Error(message) => Some(message.clone()),
                _ => None,
            })
            .expect("the session reported why it ended");
        assert!(
            shown.contains("1008") && shown.contains("policy"),
            "{shown}"
        );
        assert_eq!(
            *connects.lock().unwrap(),
            0,
            "a refused session was retried"
        );
        assert_eq!(events.last(), Some(&VoiceEvent::Stopped));
    }

    /// An [`EndingProvider`] that reports its failure only once `released` is set, so a test can
    /// act on the connection while it is still up and have it fail afterwards.
    struct HeldFailure {
        inner: EndingProvider,
        released: Arc<AtomicBool>,
    }

    impl VoiceProvider for HeldFailure {
        fn send(&mut self, cmd: ClientCommand) -> Result<(), VoiceError> {
            self.inner.send(cmd)
        }

        fn poll(&mut self) -> Result<Option<ProviderEvent>, VoiceError> {
            if self.inner.events.is_empty() && !self.released.load(Ordering::SeqCst) {
                return Ok(None);
            }
            self.inner.poll()
        }

        fn close(&mut self) {}
    }

    /// Wait until `sent` holds a command `wanted` accepts, and fail with `what` at the deadline.
    fn wait_until_sent(
        sent: &Mutex<Vec<ClientCommand>>,
        wanted: fn(&ClientCommand) -> bool,
        what: &str,
    ) {
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        loop {
            if sent
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .iter()
                .any(wanted)
            {
                return;
            }
            assert!(std::time::Instant::now() < deadline, "{what}");
            thread::sleep(Duration::from_millis(5));
        }
    }

    /// A dropped connection is reopened and what was said is sent into the new session, in order,
    /// as the voice model's own transcripts. A delegated task's result, completed and sent on the
    /// first connection before it dropped, is not among it. An implementation that reconnects
    /// without replaying starts the new session with no memory of the conversation, and one that
    /// replays the task result releases text past the gate.
    #[test]
    fn a_dropped_connection_is_reopened_and_the_conversation_is_replayed_into_it() {
        let replayed = Arc::new(Mutex::new(Vec::new()));
        let into_next = Arc::clone(&replayed);
        let first_sent = Arc::new(Mutex::new(Vec::new()));
        let released = Arc::new(AtomicBool::new(false));
        let mut events = spoken("what is in the repo", "There are 38 crates.");
        events.push_back(ProviderEvent::TaskRequested {
            call_id: "call_1".to_string(),
            task: "list crates".to_string(),
        });
        let mut handle = VoiceHandle::start_with_reconnect(
            Box::new(HeldFailure {
                inner: EndingProvider {
                    events,
                    end: Some(VoiceError::Dropped),
                    sent: Arc::clone(&first_sent),
                },
                released: Arc::clone(&released),
            }),
            Box::new(NullAudio::default()),
            "gpt-realtime".to_string(),
            "alloy".to_string(),
            NullSink,
            Box::new(move || {
                Ok(Box::new(EndingProvider {
                    events: VecDeque::new(),
                    end: None,
                    sent: Arc::clone(&into_next),
                }) as Box<dyn VoiceProvider>)
            }),
            quick_backoff(3),
        );
        drain_until(&handle, |e| matches!(e, VoiceEvent::RunTask { .. }));
        handle.complete_task("call_1".to_string(), "Found 38 crates.".to_string());
        wait_until_sent(
            &first_sent,
            |c| matches!(c, ClientCommand::SendToolResult { .. }),
            "the task result was not sent on the first connection",
        );
        released.store(true, Ordering::SeqCst);
        let seen = drain_until(&handle, |e| matches!(e, VoiceEvent::Reconnected));
        handle.stop_and_join();

        assert!(
            seen.iter().any(|e| matches!(
                e,
                VoiceEvent::Reconnecting { attempt: 1, of: 3, reason } if reason.contains("dropped")
            )),
            "{seen:?}"
        );
        assert!(seen.contains(&VoiceEvent::Reconnected), "{seen:?}");
        assert!(!seen.contains(&VoiceEvent::Stopped), "{seen:?}");
        assert_eq!(
            *replayed.lock().unwrap(),
            [ClientCommand::ReplayContext(vec![
                ContextItem {
                    role: ContextRole::User,
                    text: "what is in the repo".to_string()
                },
                ContextItem {
                    role: ContextRole::Assistant,
                    text: "There are 38 crates.".to_string()
                },
            ])]
        );
    }

    /// A typed line that was sent is replayed into the new session, and one still held when the
    /// connection drops is neither replayed nor sent.
    ///
    /// Rejects a loop that leaves typed lines out of the replay, and one that keeps a held line
    /// for the replacement session.
    #[test]
    fn a_sent_typed_line_is_replayed_and_a_held_one_is_dropped_with_the_connection() {
        let first_sent = Arc::new(Mutex::new(Vec::new()));
        let replacement_sent = Arc::new(Mutex::new(Vec::new()));
        let into_next = Arc::clone(&replacement_sent);
        let released = Arc::new(AtomicBool::new(false));
        let mut handle = VoiceHandle::start_with_reconnect(
            Box::new(HeldFailure {
                inner: EndingProvider {
                    events: VecDeque::new(),
                    end: Some(VoiceError::Dropped),
                    sent: Arc::clone(&first_sent),
                },
                released: Arc::clone(&released),
            }),
            Box::new(NullAudio::default()),
            "gpt-realtime".to_string(),
            "alloy".to_string(),
            NullSink,
            Box::new(move || {
                Ok(Box::new(EndingProvider {
                    events: VecDeque::new(),
                    end: None,
                    sent: Arc::clone(&into_next),
                }) as Box<dyn VoiceProvider>)
            }),
            quick_backoff(3),
        );
        handle.say_typed("sent".to_string());
        wait_until_sent(
            &first_sent,
            |c| *c == ClientCommand::TypedText("sent".to_string()),
            "the first line was not sent",
        );
        // The gap between sends holds this line. Commands are taken in order, so the muted state
        // shows the loop has taken it from the queue and is holding it.
        handle.say_typed("held".to_string());
        handle.set_muted(true);
        drain_until(&handle, |e| {
            *e == VoiceEvent::StateChanged(VoiceState::Muted)
        });
        released.store(true, Ordering::SeqCst);
        drain_until(&handle, |e| matches!(e, VoiceEvent::Reconnected));
        handle.say_typed("after".to_string());
        wait_until_sent(
            &replacement_sent,
            |c| matches!(c, ClientCommand::TypedText(_)),
            "nothing typed was sent on the new connection",
        );
        handle.stop_and_join();

        assert_eq!(
            *replacement_sent.lock().unwrap(),
            [
                ClientCommand::ReplayContext(vec![ContextItem {
                    role: ContextRole::User,
                    text: "sent".to_string()
                }]),
                ClientCommand::TypedText("after".to_string()),
            ]
        );
    }

    /// A response that was being generated when the connection dropped is over, so the first
    /// barge-in on the new connection sends no cancel: the new session has no response, and the
    /// API answers a cancel for one with an error that the person would be shown. An
    /// implementation that keeps the reply state across the reconnect cancels a response the new
    /// session never had.
    #[test]
    fn a_response_cut_off_by_a_dropped_connection_is_not_cancelled_on_the_new_one() {
        let replacement_sent = Arc::new(Mutex::new(Vec::new()));
        let into_next = Arc::clone(&replacement_sent);
        let mut handle = VoiceHandle::start_with_reconnect(
            Box::new(EndingProvider {
                events: VecDeque::from([created("r1")]),
                end: Some(VoiceError::Dropped),
                sent: Arc::default(),
            }),
            Box::new(NullAudio::default()),
            "gpt-realtime".to_string(),
            "alloy".to_string(),
            NullSink,
            Box::new(move || {
                Ok(Box::new(EndingProvider {
                    events: VecDeque::from([ProviderEvent::UserSpeechStarted, user_said_done()]),
                    end: None,
                    sent: Arc::clone(&into_next),
                }) as Box<dyn VoiceProvider>)
            }),
            quick_backoff(3),
        );
        let seen = drain_until(&handle, is_user_said_done);
        handle.stop_and_join();

        assert!(seen.contains(&VoiceEvent::Reconnected), "{seen:?}");
        assert!(
            seen.iter().any(is_user_said_done),
            "the new connection's events were not handled: {seen:?}"
        );
        assert!(
            !replacement_sent
                .lock()
                .unwrap()
                .contains(&ClientCommand::CancelResponse),
            "the new session was asked to cancel a response it never had"
        );
    }

    /// A task result that arrives after the session it belongs to was replaced is not sent to the
    /// new session, whose model never made the call, and the person is told it was not spoken. An
    /// implementation that forwards it sends a function call output for a call the new session does
    /// not know.
    #[test]
    fn a_task_result_for_a_replaced_session_is_not_sent_to_the_new_one() {
        let replacement_sent = Arc::new(Mutex::new(Vec::new()));
        let into_next = Arc::clone(&replacement_sent);
        let mut events = spoken("run it", "On it.");
        events.push_back(ProviderEvent::TaskRequested {
            call_id: "call_old".to_string(),
            task: "list crates".to_string(),
        });
        let mut handle = VoiceHandle::start_with_reconnect(
            Box::new(EndingProvider {
                events,
                end: Some(VoiceError::Dropped),
                sent: Arc::default(),
            }),
            Box::new(NullAudio::default()),
            "gpt-realtime".to_string(),
            "alloy".to_string(),
            NullSink,
            Box::new(move || {
                Ok(Box::new(EndingProvider {
                    events: VecDeque::new(),
                    end: None,
                    sent: Arc::clone(&into_next),
                }) as Box<dyn VoiceProvider>)
            }),
            quick_backoff(3),
        );
        drain_until(&handle, |e| matches!(e, VoiceEvent::Reconnected));
        handle.complete_task("call_old".to_string(), "Found 38 crates.".to_string());
        let seen = drain_until(
            &handle,
            |e| matches!(e, VoiceEvent::Error(m) if m == TASK_RESULT_LOST),
        );
        handle.stop_and_join();

        assert!(
            seen.contains(&VoiceEvent::Error(TASK_RESULT_LOST.to_string())),
            "{seen:?}"
        );
        assert!(
            !replacement_sent
                .lock()
                .unwrap()
                .iter()
                .any(|c| matches!(c, ClientCommand::SendToolResult { .. })),
            "the new session was sent a result for a call it never made"
        );
    }

    /// A reply to a `cancel_task` call of a replaced session is not sent to the new one, which
    /// never made the call, and a reply to a call of the new session still is. An implementation
    /// that tracks only `run_task` call ids forwards a function call output for an unknown call.
    #[test]
    fn an_answer_to_a_cancel_call_of_a_replaced_session_is_not_sent_to_the_new_one() {
        let replacement_sent = Arc::new(Mutex::new(Vec::new()));
        let into_next = Arc::clone(&replacement_sent);
        let released = Arc::new(AtomicBool::new(false));
        let mut handle = VoiceHandle::start_with_reconnect(
            Box::new(HeldFailure {
                inner: EndingProvider {
                    events: VecDeque::from([ProviderEvent::CancelRequested {
                        call_id: "call_old".to_string(),
                    }]),
                    end: Some(VoiceError::Dropped),
                    sent: Arc::default(),
                },
                released: Arc::clone(&released),
            }),
            Box::new(NullAudio::default()),
            "gpt-realtime".to_string(),
            "alloy".to_string(),
            NullSink,
            Box::new(move || {
                Ok(Box::new(EndingProvider {
                    events: VecDeque::new(),
                    end: None,
                    sent: Arc::clone(&into_next),
                }) as Box<dyn VoiceProvider>)
            }),
            quick_backoff(3),
        );
        drain_until(&handle, |e| matches!(e, VoiceEvent::CancelTask { .. }));
        released.store(true, Ordering::SeqCst);
        drain_until(&handle, |e| matches!(e, VoiceEvent::Reconnected));
        handle.answer_call("call_old".to_string(), "Stopped.".to_string());
        handle.answer_call("call_new".to_string(), "Stopped.".to_string());
        wait_until_sent(
            &replacement_sent,
            |c| matches!(c, ClientCommand::SendToolResult { call_id, .. } if call_id == "call_new"),
            "the answer to the new session's call was not sent",
        );
        handle.stop_and_join();

        assert!(
            !replacement_sent.lock().unwrap().iter().any(|c| matches!(
                c,
                ClientCommand::SendToolResult { call_id, .. } if call_id == "call_old"
            )),
            "the new session was sent an answer for a call it never made"
        );
    }

    /// A connection that dropped while the person was speaking never reports that they stopped, so
    /// a status sentence is still said on the new one. An implementation that keeps the flag holds
    /// every sentence until the person speaks again.
    #[test]
    fn a_status_sentence_is_said_on_a_new_connection_after_a_drop_mid_speech() {
        let replacement_sent = Arc::new(Mutex::new(Vec::new()));
        let into_next = Arc::clone(&replacement_sent);
        let released = Arc::new(AtomicBool::new(false));
        let mut handle = VoiceHandle::start_with_reconnect(
            Box::new(HeldFailure {
                inner: EndingProvider {
                    events: VecDeque::from([ProviderEvent::UserSpeechStarted]),
                    end: Some(VoiceError::Dropped),
                    sent: Arc::default(),
                },
                released: Arc::clone(&released),
            }),
            Box::new(NullAudio::default()),
            "gpt-realtime".to_string(),
            "alloy".to_string(),
            NullSink,
            Box::new(move || {
                Ok(Box::new(EndingProvider {
                    events: VecDeque::new(),
                    end: None,
                    sent: Arc::clone(&into_next),
                }) as Box<dyn VoiceProvider>)
            }),
            quick_backoff(3),
        );
        drain_until(&handle, |e| {
            matches!(e, VoiceEvent::StateChanged(VoiceState::UserSpeaking))
        });
        released.store(true, Ordering::SeqCst);
        drain_until(&handle, |e| matches!(e, VoiceEvent::Reconnected));
        handle.announce("Still working.".to_string());
        wait_until_sent(
            &replacement_sent,
            |c| matches!(c, ClientCommand::Announce(text) if text == "Still working."),
            "the status sentence was held for a person who had stopped speaking",
        );
        handle.stop_and_join();
    }

    /// When every attempt fails the session stops, says why it ended and that it gave up, and made
    /// exactly as many attempts as the backoff allows. An implementation that retries without a
    /// limit never stops, and one that gives up silently ends with nothing for the person to read.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_session_that_cannot_reconnect_gives_up_after_its_attempts_and_says_so() {
        let attempts = Arc::new(Mutex::new(0_usize));
        let counted = Arc::clone(&attempts);
        let mut handle = VoiceHandle::start_with_reconnect(
            Box::new(EndingProvider {
                events: VecDeque::new(),
                end: Some(VoiceError::Network("connection reset".to_string())),
                sent: Arc::default(),
            }),
            Box::new(NullAudio::default()),
            "gpt-realtime".to_string(),
            "alloy".to_string(),
            NullSink,
            Box::new(move || {
                *counted.lock().unwrap() += 1;
                Err(VoiceError::Connect("no route".to_string()))
            }),
            quick_backoff(3),
        );
        let events = all_events_until_stopped(&handle);
        handle.stop_and_join();

        assert_eq!(*attempts.lock().unwrap(), 3);
        let shown = events
            .iter()
            .find_map(|e| match e {
                VoiceEvent::Error(message) => Some(message.clone()),
                _ => None,
            })
            .expect("the session said why it gave up");
        assert!(
            shown.contains("no route") && shown.contains("gave up"),
            "{shown}"
        );
        assert_eq!(events.last(), Some(&VoiceEvent::Stopped));
    }

    /// A stop while the session waits to reconnect ends it at once, without another attempt. An
    /// implementation that sleeps through the backoff, or looks at commands only between attempts,
    /// keeps a person who typed `/voice off` waiting and then connects anyway.
    #[test]
    fn a_stop_while_waiting_to_reconnect_ends_the_session_without_another_attempt() {
        let attempts = Arc::new(Mutex::new(0_usize));
        let counted = Arc::clone(&attempts);
        let mut handle = VoiceHandle::start_with_reconnect(
            Box::new(EndingProvider {
                events: VecDeque::new(),
                end: Some(VoiceError::Dropped),
                sent: Arc::default(),
            }),
            Box::new(NullAudio::default()),
            "gpt-realtime".to_string(),
            "alloy".to_string(),
            NullSink,
            Box::new(move || {
                *counted.lock().unwrap() += 1;
                Err(VoiceError::Connect("no route".to_string()))
            }),
            Backoff {
                delays: vec![Duration::from_secs(60)],
                stable_after: Duration::from_secs(60),
            },
        );
        drain_until(&handle, |e| matches!(e, VoiceEvent::Reconnecting { .. }));
        let asked = std::time::Instant::now();
        handle.stop_and_join();
        assert!(
            asked.elapsed() < Duration::from_secs(5),
            "the stop waited {:?} behind the backoff",
            asked.elapsed()
        );
        assert_eq!(*attempts.lock().unwrap(), 0);
    }

    /// The attempts are counted afresh once a connection has stayed up, so a long conversation
    /// that is dropped twice a day is not ended by a budget it spent in the morning; a connection
    /// that is dropped at once is still limited. Rejects a counter that is never reset.
    #[test]
    fn the_attempt_count_starts_again_after_a_connection_stays_up() {
        let opened = Arc::new(Mutex::new(0_usize));
        let counted = Arc::clone(&opened);
        let mut handle = VoiceHandle::start_with_reconnect(
            Box::new(EndingProvider {
                events: VecDeque::new(),
                end: Some(VoiceError::Dropped),
                sent: Arc::default(),
            }),
            Box::new(NullAudio::default()),
            "gpt-realtime".to_string(),
            "alloy".to_string(),
            NullSink,
            Box::new(move || {
                let n = {
                    let mut opened = counted.lock().unwrap();
                    *opened += 1;
                    *opened
                };
                // Each replacement lives for a moment and then drops, three times in all.
                Ok(Box::new(EndingProvider {
                    events: VecDeque::new(),
                    end: (n < 3).then_some(VoiceError::Dropped),
                    sent: Arc::default(),
                }) as Box<dyn VoiceProvider>)
            }),
            Backoff {
                delays: vec![Duration::from_millis(10)],
                stable_after: Duration::ZERO,
            },
        );
        let mut reconnections = 0;
        let seen = drain_until(&handle, |e| {
            reconnections += usize::from(matches!(e, VoiceEvent::Reconnected));
            reconnections == 3
        });
        let reconnected = seen
            .iter()
            .filter(|e| matches!(e, VoiceEvent::Reconnected))
            .count();
        handle.stop_and_join();
        assert_eq!(
            reconnected, 3,
            "one attempt per drop was allowed, and it was not counted across them: {seen:?}"
        );
    }

    /// A connection that drops again before it stayed up is not given a fresh budget, so a server
    /// that accepts and closes at once is tried a bounded number of times. Rejects a counter that
    /// is reset on every successful connect.
    #[test]
    fn a_connection_that_drops_at_once_each_time_is_still_limited() {
        let opened = Arc::new(Mutex::new(0_usize));
        let counted = Arc::clone(&opened);
        let mut handle = VoiceHandle::start_with_reconnect(
            Box::new(EndingProvider {
                events: VecDeque::new(),
                end: Some(VoiceError::Dropped),
                sent: Arc::default(),
            }),
            Box::new(NullAudio::default()),
            "gpt-realtime".to_string(),
            "alloy".to_string(),
            NullSink,
            Box::new(move || {
                *counted.lock().unwrap() += 1;
                Ok(Box::new(EndingProvider {
                    events: VecDeque::new(),
                    end: Some(VoiceError::Dropped),
                    sent: Arc::default(),
                }) as Box<dyn VoiceProvider>)
            }),
            quick_backoff(2),
        );
        let events = all_events_until_stopped(&handle);
        handle.stop_and_join();
        assert_eq!(events.last(), Some(&VoiceEvent::Stopped), "{events:?}");
        assert_eq!(*opened.lock().unwrap(), 2);
    }

    /// Which closes are worth another connection. A policy violation, a payload the server will
    /// not take and an application code are refused again by the next connection, and a restart,
    /// a going-away and an abnormal end are not. Rejects a table that retries everything and one
    /// that retries nothing.
    #[test]
    fn only_closes_that_a_new_connection_may_fix_are_recoverable() {
        let closed = |code| VoiceError::ServerClosed {
            code,
            reason: String::new(),
        };
        for code in [
            Some(1000),
            Some(1001),
            Some(1006),
            Some(1011),
            Some(1012),
            Some(1013),
            None,
        ] {
            assert!(closed(code).is_recoverable(), "{code:?}");
        }
        for code in [1002, 1003, 1007, 1008, 1009, 1010, 1015, 3000, 4001, 4999] {
            assert!(!closed(Some(code)).is_recoverable(), "{code}");
        }
        for error in [
            VoiceError::Dropped,
            VoiceError::Unresponsive,
            VoiceError::SessionExpired,
            VoiceError::Network(String::new()),
        ] {
            assert!(error.is_recoverable(), "{error:?}");
        }
        for error in [
            VoiceError::Connect(String::new()),
            VoiceError::Protocol(String::new()),
            VoiceError::Closed,
        ] {
            assert!(!error.is_recoverable(), "{error:?}");
        }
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
