//! Voice-to-voice realtime session support for bravebot.
//!
//! Keeps voice conversation separate from bravebot's tool-calling planner: the voice model
//! handles live audio and natural dialogue, emits user and assistant transcripts for display, and
//! delegates actual workspace/tool work to bravebot's existing turn loop via a single `run_task`
//! handoff tool.

#![forbid(unsafe_code)]

pub mod audio;
pub mod config;
pub mod openai;
pub mod provider;
pub mod session;

pub use audio::{AudioError, AudioIO, CpalAudio, NullAudio, SAMPLE_RATE};
pub use config::{VoiceConfig, VoiceProviderKind, resolve_voice_config};
pub use openai::OpenAiRealtime;
pub use provider::{ClientCommand, ProviderEvent, VoiceError, VoiceProvider};
pub use session::{VoiceCommand, VoiceEvent, VoiceHandle, VoiceState};
