//! Voice session controller: coordinates audio I/O, the realtime provider, barge-in, transcript
//! events, and delegated task handoffs to bravebot's planner.

use crate::audio::{AudioIO, CpalAudio, SAMPLE_RATE};
use crate::config::VoiceConfig;
use crate::openai::OpenAiRealtime;
use crate::provider::{ClientCommand, ProviderEvent, VoiceError, VoiceProvider};
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::thread::{self, JoinHandle};
use std::time::Duration;

/// Chunk size for outgoing microphone audio (~100 ms at 24 kHz).
const MIC_CHUNK_SAMPLES: usize = (SAMPLE_RATE as usize) / 10;

/// Small sleep when neither audio nor provider had work, to avoid spinning a core.
const IDLE_SLEEP: Duration = Duration::from_millis(5);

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
    RunTask { call_id: String, task: String },
    Error(String),
    Stopped,
}

/// Commands sent from the UI to the running voice session thread.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VoiceCommand {
    SetMuted(bool),
    TaskCompleted { call_id: String, summary: String },
    Stop,
}

/// Handle to a running background voice-to-voice session.
pub struct VoiceHandle {
    model: String,
    voice: String,
    cmd_tx: Sender<VoiceCommand>,
    event_rx: Receiver<VoiceEvent>,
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
    /// audio failures are delivered as [`VoiceEvent::Error`] followed by [`VoiceEvent::Stopped`].
    pub fn start_live(config: VoiceConfig) -> Self {
        let model = config.model.clone();
        let voice = config.voice.clone();
        let (cmd_tx, cmd_rx) = mpsc::channel();
        let (event_tx, event_rx) = mpsc::channel();

        let worker = thread::Builder::new()
            .name("bravebot-voice".to_string())
            .spawn(move || {
                drop(event_tx.send(VoiceEvent::StateChanged(VoiceState::Connecting)));
                let audio = match CpalAudio::open() {
                    Ok(audio) => audio,
                    Err(err) => {
                        drop(event_tx.send(VoiceEvent::Error(err.to_string())));
                        drop(event_tx.send(VoiceEvent::StateChanged(VoiceState::Off)));
                        drop(event_tx.send(VoiceEvent::Stopped));
                        return;
                    }
                };
                if matches!(
                    cmd_rx.try_recv(),
                    Ok(VoiceCommand::Stop) | Err(TryRecvError::Disconnected)
                ) {
                    drop(event_tx.send(VoiceEvent::StateChanged(VoiceState::Off)));
                    drop(event_tx.send(VoiceEvent::Stopped));
                    return;
                }
                let provider = match OpenAiRealtime::connect(&config) {
                    Ok(provider) => provider,
                    Err(err) => {
                        drop(event_tx.send(VoiceEvent::Error(err.to_string())));
                        drop(event_tx.send(VoiceEvent::StateChanged(VoiceState::Off)));
                        drop(event_tx.send(VoiceEvent::Stopped));
                        return;
                    }
                };
                run_voice_loop(Box::new(provider), Box::new(audio), &cmd_rx, &event_tx);
            })
            .ok();

        Self {
            model,
            voice,
            cmd_tx,
            event_rx,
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
        let (cmd_tx, cmd_rx) = mpsc::channel();
        let (event_tx, event_rx) = mpsc::channel();

        let worker = thread::Builder::new()
            .name("bravebot-voice".to_string())
            .spawn(move || {
                run_voice_loop(provider, audio, &cmd_rx, &event_tx);
            })
            .ok();

        Self {
            model,
            voice,
            cmd_tx,
            event_rx,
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
        self.event_rx.try_recv().ok()
    }

    /// Mute or unmute microphone capture.
    pub fn set_muted(&self, muted: bool) {
        drop(self.cmd_tx.send(VoiceCommand::SetMuted(muted)));
    }

    /// Deliver the planner's completed answer for a delegated `run_task` call.
    pub fn complete_task(&self, call_id: String, summary: String) {
        drop(
            self.cmd_tx
                .send(VoiceCommand::TaskCompleted { call_id, summary }),
        );
    }

    /// Signal the voice session to stop without blocking the caller's thread.
    ///
    /// Detaches the worker handle so stopping while connecting never stalls a UI event loop; the
    /// worker observes `Stop` (or channel disconnect) as soon as connect returns, closes the
    /// provider/audio, and exits.
    pub fn stop(&mut self) {
        drop(self.cmd_tx.send(VoiceCommand::Stop));
        drop(self.worker.take());
    }

    /// Signal the voice session to stop and wait for its worker thread to exit.
    ///
    /// Intended for tests that inspect mock provider state after shutdown.
    pub fn stop_and_join(&mut self) {
        drop(self.cmd_tx.send(VoiceCommand::Stop));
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

fn emit_state(event_tx: &Sender<VoiceEvent>, current: &mut VoiceState, next: VoiceState) {
    if *current != next {
        *current = next;
        drop(event_tx.send(VoiceEvent::StateChanged(next)));
    }
}

fn handle_provider_event(
    event: ProviderEvent,
    provider: &mut dyn VoiceProvider,
    audio: &mut dyn AudioIO,
    event_tx: &Sender<VoiceEvent>,
    state: &mut VoiceState,
    muted: bool,
    waiting_for_task: &mut bool,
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
            // Barge-in: immediately stop assistant playback and cancel in-flight audio.
            audio.clear_playback();
            if *state == VoiceState::Speaking {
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
            drop(event_tx.send(VoiceEvent::UserSaid(text)));
        }
        ProviderEvent::AssistantTextDelta { delta, .. } => {
            drop(event_tx.send(VoiceEvent::AssistantDelta(delta)));
        }
        ProviderEvent::AssistantTextDone { text, .. } => {
            drop(event_tx.send(VoiceEvent::AssistantSaid(text)));
        }
        ProviderEvent::AssistantAudioDelta(samples) => {
            audio.queue_playback(&samples);
            if !*waiting_for_task {
                emit_state(event_tx, state, VoiceState::Speaking);
            }
        }
        ProviderEvent::AssistantAudioDone | ProviderEvent::ResponseDone => {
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
            drop(event_tx.send(VoiceEvent::RunTask { call_id, task }));
        }
        ProviderEvent::Error(message) => {
            drop(event_tx.send(VoiceEvent::Error(message)));
        }
    }
}

fn run_voice_loop(
    mut provider: Box<dyn VoiceProvider>,
    mut audio: Box<dyn AudioIO>,
    cmd_rx: &Receiver<VoiceCommand>,
    event_tx: &Sender<VoiceEvent>,
) {
    let mut state = VoiceState::Connecting;
    drop(event_tx.send(VoiceEvent::StateChanged(state)));

    let mut muted = false;
    let mut waiting_for_task = false;
    let mut mic_buf: Vec<i16> = Vec::with_capacity(MIC_CHUNK_SAMPLES * 2);

    loop {
        // 1. Drain UI commands.
        let mut should_stop = false;
        loop {
            match cmd_rx.try_recv() {
                Ok(VoiceCommand::Stop) | Err(TryRecvError::Disconnected) => {
                    should_stop = true;
                    break;
                }
                Ok(VoiceCommand::SetMuted(next_muted)) => {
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
                Ok(VoiceCommand::TaskCompleted { call_id, summary }) => {
                    waiting_for_task = false;
                    emit_state(event_tx, &mut state, VoiceState::Thinking);
                    if let Err(err) = provider.send(ClientCommand::SendToolResult {
                        call_id,
                        output: summary,
                    }) {
                        drop(event_tx.send(VoiceEvent::Error(err.to_string())));
                        should_stop = true;
                        break;
                    }
                }
                Err(TryRecvError::Empty) => break,
            }
        }
        if should_stop {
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
                        drop(event_tx.send(VoiceEvent::Error(err.to_string())));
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
                );
            }
            Ok(None) => {}
            Err(VoiceError::Closed) => break,
            Err(err) => {
                drop(event_tx.send(VoiceEvent::Error(err.to_string())));
                break;
            }
        }

        if !did_work {
            thread::sleep(IDLE_SLEEP);
        }
    }

    audio.clear_playback();
    provider.close();
    drop(event_tx.send(VoiceEvent::StateChanged(VoiceState::Off)));
    drop(event_tx.send(VoiceEvent::Stopped));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio::NullAudio;
    use std::collections::VecDeque;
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

    #[test]
    fn barge_in_cancels_assistant_response_and_clears_playback() {
        let sent = Arc::new(Mutex::new(Vec::new()));
        let provider = MockProvider {
            incoming: VecDeque::from([
                ProviderEvent::SessionReady {
                    session_id: "sess_2".to_string(),
                },
                ProviderEvent::AssistantAudioDelta(vec![100, 200, 300]),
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
