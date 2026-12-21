//! Provider trait for voice-to-voice realtime backends.
//!
//! Abstracting the realtime protocol behind [`VoiceProvider`] allows OpenAI Realtime to ship
//! first while Gemini Live or other realtime APIs can plug into the same session controller and
//! TUI integration.

use std::fmt;

/// Commands sent from the voice session controller to the realtime provider.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClientCommand {
    /// Append 24 kHz mono PCM16 microphone audio to the provider's input buffer.
    SendAudio(Vec<i16>),
    /// Commit buffered audio (used when manual turn-taking is active).
    CommitAudio,
    /// Clear buffered input audio.
    ClearAudio,
    /// Cancel the active assistant response (barge-in). Sent only while a response is active.
    CancelResponse,
    /// Tell the provider how much of an assistant audio item the person heard, so the
    /// conversation it keeps holds the audio they heard and not the audio generated (barge-in).
    TruncateItem { item_id: String, audio_end_ms: u64 },
    /// Return the result of a delegated `run_task` call so the voice model can speak it.
    SendToolResult { call_id: String, output: String },
}

/// Events received from the realtime voice provider.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProviderEvent {
    /// The remote realtime session is established and configured.
    SessionReady { session_id: String },
    /// Server-side VAD detected the user started speaking.
    UserSpeechStarted,
    /// Server-side VAD detected the user stopped speaking.
    UserSpeechStopped,
    /// Final transcript of what the user said.
    UserTranscript { item_id: String, text: String },
    /// Streaming text delta of what the assistant is saying aloud.
    AssistantTextDelta { response_id: String, delta: String },
    /// Completed transcript of what the assistant said aloud.
    AssistantTextDone { response_id: String, text: String },
    /// A model response started. Its audio and text carry this id until it is done or cancelled.
    ResponseCreated { response_id: String },
    /// 24 kHz mono PCM16 audio chunk of one conversation item of a response, for playback.
    AssistantAudioDelta {
        response_id: String,
        item_id: String,
        samples: Vec<i16>,
    },
    /// Assistant finished sending audio for the current response.
    AssistantAudioDone,
    /// The voice model requested that bravebot's planner run a task.
    TaskRequested { call_id: String, task: String },
    /// A model response ended: it finished, or it was cancelled.
    ResponseDone { response_id: String },
    /// A protocol or server-reported error.
    Error(String),
}

/// Errors returned by a [`VoiceProvider`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VoiceError {
    Connect(String),
    Protocol(String),
    Closed,
}

impl fmt::Display for VoiceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Connect(msg) => write!(f, "voice connection failed: {msg}"),
            Self::Protocol(msg) => write!(f, "voice protocol error: {msg}"),
            Self::Closed => f.write_str("voice connection closed"),
        }
    }
}

impl std::error::Error for VoiceError {}

/// A live bidirectional voice-to-voice provider.
pub trait VoiceProvider: Send {
    /// Send a command to the remote provider.
    fn send(&mut self, cmd: ClientCommand) -> Result<(), VoiceError>;

    /// Non-blocking / short-timeout poll for the next provider event.
    ///
    /// Returns `Ok(None)` when no event is ready yet.
    fn poll(&mut self) -> Result<Option<ProviderEvent>, VoiceError>;

    /// Gracefully close the provider connection.
    fn close(&mut self);
}
