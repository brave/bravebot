//! Voice-to-voice realtime session support for bravebot.
//!
//! Keeps voice conversation separate from bravebot's tool-calling planner: the voice model
//! handles live audio and natural dialogue, emits user and assistant transcripts for display, and
//! delegates actual workspace/tool work to bravebot's existing turn loop via a single `run_task`
//! handoff tool.

#![deny(unsafe_code)]

pub mod audio;
#[cfg(target_os = "linux")]
#[expect(
    clippy::allow_attributes,
    reason = "unsafe_code policy test requires #[allow(unsafe_code, ...)] for crate-root deny exemptions"
)]
#[allow(
    unsafe_code,
    reason = "Linux runtime dlopen of libasound.so.2 for native microphone capture and speaker playback"
)]
mod audio_linux;
#[cfg(target_os = "macos")]
#[expect(
    clippy::allow_attributes,
    reason = "unsafe_code policy test requires #[allow(unsafe_code, ...)] for crate-root deny exemptions"
)]
#[allow(
    unsafe_code,
    reason = "macOS AudioToolbox AudioQueue C FFI for native microphone capture and speaker playback"
)]
mod audio_macos;
#[cfg(target_os = "windows")]
#[expect(
    clippy::allow_attributes,
    reason = "unsafe_code policy test requires #[allow(unsafe_code, ...)] for crate-root deny exemptions"
)]
#[allow(
    unsafe_code,
    reason = "Windows winmm waveIn/waveOut C FFI for native microphone capture and speaker playback"
)]
mod audio_windows;
pub mod config;
mod devices;
#[cfg(any(target_os = "macos", test))]
mod health;
mod heard;
pub mod openai;
pub(crate) mod playback;
pub mod provider;
pub(crate) mod queue;
mod reply;
#[cfg(any(target_os = "macos", test))]
mod ring;
pub mod session;
#[cfg(any(target_os = "windows", test))]
mod wave_buffer;

pub use audio::{
    AudioDevices, AudioError, AudioIO, CpalAudio, NativeAudio, NullAudio, SAMPLE_RATE,
};
pub use config::{
    VoiceConfig, VoiceConfigError, VoiceProviderKind, provider_in, resolve_voice_config,
    resolve_voice_config_in,
};
pub use heard::{HEARD_MAX_CHARS, Said};
pub use openai::OpenAiRealtime;
pub use provider::{
    ClientCommand, ContextItem, ContextRole, ProviderEvent, VoiceError, VoiceProvider,
};
pub use session::{
    Backoff, Reconnect, TASK_RESULT_LOST, VoiceCommand, VoiceEvent, VoiceHandle, VoiceState,
};
