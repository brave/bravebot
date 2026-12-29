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
    /// Ask for a response to the audio committed so far (used when manual turn-taking is active).
    RequestResponse,
    /// Tell the provider how much of an assistant audio item the person heard, so the
    /// conversation it keeps holds the audio they heard and not the audio generated (barge-in).
    TruncateItem { item_id: String, audio_end_ms: u64 },
    /// Return the result of a delegated `run_task` call so the voice model can speak it.
    SendToolResult { call_id: String, output: String },
    /// Answer a `remain_silent` call. The call gets its output and no reply is requested, so the
    /// voice model says nothing until the person speaks or a later request asks for a reply.
    AnswerSilently { call_id: String },
    /// Put what was already said into a new realtime session, so the conversation goes on after a
    /// reconnect. Sends no request for a reply.
    ReplayContext(Vec<ContextItem>),
    /// Give the voice model a status sentence the program wrote and have it said aloud. The text
    /// is never derived from content a task read.
    Announce(String),
    /// Give the voice model a line the person typed, as a user message, and have it answer.
    TypedText(String),
}

/// Who said a line of the conversation that is replayed into a new session.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ContextRole {
    User,
    Assistant,
}

/// One line of what was said, as the provider reported it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContextItem {
    pub role: ContextRole,
    pub text: String,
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
    /// The voice model asked to stop the running task, with the `cancel_task` tool.
    CancelRequested { call_id: String },
    /// The voice model asked to say nothing, with the `remain_silent` tool: what it heard needs no
    /// spoken reply, for instance its own voice picked up by the microphone.
    SilenceRequested { call_id: String },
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
    /// The connection was closed on this side: the session is ending on purpose.
    Closed,
    /// The server sent a close frame. `code` and `reason` are what it sent, with the reason cut
    /// and cleaned of control characters; neither is read for anything but display and `code`'s
    /// place in [`VoiceError::is_recoverable`].
    ServerClosed {
        code: Option<u16>,
        reason: String,
    },
    /// The connection ended with no close frame: the server or the network dropped it.
    Dropped,
    /// Reading or writing the connection failed.
    Network(String),
    /// The server did not answer keepalive pings, so it is taken to be gone.
    Unresponsive,
    /// The server reported that the realtime session reached its limit.
    SessionExpired,
}

impl VoiceError {
    /// Whether opening a new session may succeed where this one ended. A network drop, a silent
    /// server, an expired session and a close with a code that means a restart or a normal end do.
    /// A close that says the request was wrong (a protocol error, an unsupported or invalid
    /// payload, a policy violation, a message too large, a missing extension) or a code from the
    /// registered or private ranges (3000 to 4999, where servers put authorization and application
    /// refusals) would be refused again, so it does not.
    pub const fn is_recoverable(&self) -> bool {
        match self {
            Self::Network(_) | Self::Dropped | Self::Unresponsive | Self::SessionExpired => true,
            Self::ServerClosed { code, .. } => !matches!(
                code,
                Some(1002 | 1003 | 1007 | 1008 | 1009 | 1010 | 1015 | 3000..=4999)
            ),
            Self::Connect(_) | Self::Protocol(_) | Self::Closed => false,
        }
    }
}

impl fmt::Display for VoiceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Connect(msg) => write!(f, "voice connection failed: {msg}"),
            Self::Protocol(msg) => write!(f, "voice protocol error: {msg}"),
            Self::Closed => f.write_str("voice connection closed"),
            Self::ServerClosed { code, reason } => {
                f.write_str("the server closed the voice connection")?;
                match (code, reason.is_empty()) {
                    (Some(code), true) => write!(f, " (code {code})"),
                    (Some(code), false) => write!(f, " (code {code}: {reason})"),
                    (None, true) => f.write_str(" with no status code"),
                    (None, false) => write!(f, " with no status code ({reason})"),
                }
            }
            Self::Dropped => f.write_str(
                "the voice connection ended with no close message from the server (the server or the network dropped it)",
            ),
            Self::Network(msg) => write!(f, "voice network error: {msg}"),
            Self::Unresponsive => f.write_str("the voice server stopped answering keepalive pings"),
            Self::SessionExpired => f.write_str("the realtime session reached its time limit"),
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
