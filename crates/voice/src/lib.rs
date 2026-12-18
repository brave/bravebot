//! Voice-to-voice realtime session support for bravebot.
//!
//! Keeps voice conversation separate from bravebot's tool-calling planner: the voice model
//! handles live audio and natural dialogue, emits user and assistant transcripts for display, and
//! delegates actual workspace/tool work to bravebot's existing turn loop via a single `run_task`
//! handoff tool.

#![deny(unsafe_code)]

pub mod audio;
#[cfg(target_os = "linux")]
#[allow(
    unsafe_code,
    reason = "Linux runtime dlopen of libasound.so.2 for native microphone capture and speaker playback"
)]
mod audio_linux;
#[cfg(target_os = "macos")]
#[allow(
    unsafe_code,
    reason = "macOS AudioToolbox AudioQueue C FFI for native microphone capture and speaker playback"
)]
mod audio_macos;
#[cfg(target_os = "windows")]
#[allow(
    unsafe_code,
    reason = "Windows winmm waveIn/waveOut C FFI for native microphone capture and speaker playback"
)]
mod audio_windows;
pub mod config;
pub mod openai;
pub mod provider;
pub mod session;

pub use audio::{AudioError, AudioIO, CpalAudio, NativeAudio, NullAudio, SAMPLE_RATE};
pub use config::{VoiceConfig, VoiceProviderKind, resolve_voice_config};
pub use openai::OpenAiRealtime;
pub use provider::{ClientCommand, ProviderEvent, VoiceError, VoiceProvider};
pub use session::{VoiceCommand, VoiceEvent, VoiceHandle, VoiceState};
