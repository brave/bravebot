//! Native cross-platform audio capture and playback behind a testable [`AudioIO`] trait.
//!
//! All audio crossing [`AudioIO`] is 24 kHz mono PCM16 (`i16`), matching OpenAI Realtime's native
//! `pcm16` format. Each platform uses its built-in OS audio API with zero third-party audio crate
//! dependencies:
//! - macOS: CoreAudio `AudioToolbox` (`AudioQueueNewInput` / `AudioQueueNewOutput`)
//! - Windows: Win32 `winmm` (`waveInOpen` / `waveOutOpen`)
//! - Linux: runtime `dlopen("libasound.so.2")` ALSA PCM (no build-time `libasound2-dev`)
//!
//! The operating system converts between the device's own format and 24 kHz mono PCM16: AudioQueue
//! converts for the format it is opened with, winmm's `WAVE_MAPPER` routes through the audio
//! compression manager, and ALSA's `default` PCM is opened with `soft_resample` set. Those
//! converters filter, which a linear interpolation written here would not, so this crate holds no
//! conversion code. A device that cannot be opened at that format fails the open with an
//! [`AudioError`], and the session ends through [`crate::VoiceEvent::AudioUnavailable`] instead of
//! pretending to listen. A device that stops working after the open is reported through
//! [`AudioIO::failure`]. The system default microphone and speaker are used unless the person
//! names others with `voice.inputDevice` and `voice.outputDevice` ([`AudioDevices`], matched by
//! [`crate::devices`]).
//!
//! Assistant audio goes through a [`crate::playback::PlaybackQueue`] that holds back the start of
//! each stretch of audio until 100 ms of it is queued, so network jitter does not reach the
//! speaker as gaps.

use std::collections::VecDeque;
use std::fmt;

/// Target sample rate for voice-to-voice PCM16 streams (24 kHz mono).
pub const SAMPLE_RATE: u32 = 24_000;

/// Cap on buffered captured audio (4 seconds at 24 kHz) to bound memory if the network stalls.
pub(crate) const MAX_CAPTURE_SAMPLES: usize = (SAMPLE_RATE as usize) * 4;

/// Cap on buffered playback audio (5 minutes at 24 kHz) to bound memory. A reply that reaches it
/// keeps its start and loses its end ([`crate::playback::PlaybackQueue`]).
pub(crate) const MAX_PLAYBACK_SAMPLES: usize = (SAMPLE_RATE as usize) * 300;

/// Errors initializing native audio devices.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AudioError {
    NoInputDevice,
    NoOutputDevice,
    /// The system audio library could not be loaded, so no device was looked for. Holds the
    /// library's name and the loader's reason.
    LibraryUnavailable(String),
    /// A device that was open was removed, or kept failing.
    DeviceLost(String),
    /// The system does not allow this program to use the microphone. Holds what the person can do.
    PermissionDenied(String),
    /// Native audio is not implemented for this operating system.
    Unsupported,
    Config(String),
    Stream(String),
    /// The microphone or speaker the person named in the voice settings cannot be used: no device
    /// has that name, or several do. Holds what to change.
    ChosenDevice(String),
}

impl fmt::Display for AudioError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoInputDevice => f.write_str("no default microphone device found"),
            Self::NoOutputDevice => f.write_str("no default speaker device found"),
            Self::LibraryUnavailable(msg) => {
                write!(f, "the system audio library could not be loaded: {msg}")
            }
            Self::DeviceLost(msg) => write!(f, "the audio device stopped working: {msg}"),
            Self::PermissionDenied(msg) => {
                write!(f, "microphone access is not allowed: {msg}")
            }
            Self::Unsupported => f.write_str("native audio is not available on this platform"),
            Self::Config(msg) => write!(f, "audio device configuration failed: {msg}"),
            Self::Stream(msg) => write!(f, "audio stream failed: {msg}"),
            Self::ChosenDevice(msg) => {
                write!(
                    f,
                    "the device named in the voice settings cannot be used: {msg}"
                )
            }
        }
    }
}

impl std::error::Error for AudioError {}

/// Whether `T` is as wide as the `*mut c_void` that `dlsym` returns, which is what the ALSA loader
/// copies into it. A type of another width is refused before the address is copied.
///
/// The Linux loader calls this. It is here, and not in `audio_linux`, so that a test on any host
/// runs it.
#[cfg(any(target_os = "linux", test))]
pub(crate) const fn is_function_pointer_sized<T>() -> bool {
    std::mem::size_of::<T>() == std::mem::size_of::<*mut std::ffi::c_void>()
}

/// Keep the first failure for [`AudioIO::failure`].
#[cfg(any(target_os = "linux", target_os = "windows"))]
pub(crate) fn record_failure(slot: &std::sync::Mutex<Option<AudioError>>, error: AudioError) {
    if let Ok(mut held) = slot.lock() {
        held.get_or_insert(error);
    }
}

/// The devices a person asked for in the voice settings. A side left `None` uses the system
/// default device, which is also what a name that is blank is read as.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AudioDevices {
    /// `voice.inputDevice`: the microphone.
    pub input: Option<String>,
    /// `voice.outputDevice`: the speaker.
    pub output: Option<String>,
}

/// Narrow interface for microphone input and speaker output at 24 kHz mono PCM16.
pub trait AudioIO: Send {
    /// Drain any newly captured microphone samples into `out`.
    fn drain_mic(&mut self, out: &mut Vec<i16>);

    /// Queue assistant audio samples for speaker playback.
    fn queue_playback(&mut self, samples: &[i16]);

    /// Immediately discard queued playback audio (used on barge-in when the user interrupts).
    ///
    /// Discards what the device holds as well as the software queue, so nothing already handed to
    /// the device keeps playing.
    fn clear_playback(&mut self);

    /// How many samples handed to [`AudioIO::queue_playback`] the speaker has not played yet: the
    /// software queue and what the device still holds. A barge-in reads it before clearing to
    /// learn how much of the reply the person heard.
    fn pending_playback(&self) -> usize;

    /// Mute or unmute microphone capture.
    fn set_muted(&mut self, muted: bool);

    /// The failure that stopped the device, if one did.
    ///
    /// A device that is gone, or keeps failing, captures nothing and plays nothing, which a caller
    /// polling [`AudioIO::drain_mic`] cannot tell from silence. The session asks on every pass and
    /// ends when this answers.
    fn failure(&mut self) -> Option<AudioError> {
        None
    }
}

/// Native OS audio backend (CoreAudio on macOS, winmm on Windows, ALSA via dlopen on Linux).
pub struct NativeAudio {
    inner: Backend,
}

#[cfg(target_os = "macos")]
type Backend = crate::audio_macos::MacOsAudio;
#[cfg(target_os = "windows")]
type Backend = crate::audio_windows::WindowsAudio;
#[cfg(target_os = "linux")]
type Backend = crate::audio_linux::LinuxAudio;
#[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
type Backend = Unsupported;

/// The backend of an operating system with none, so the crate builds there and every open fails
/// with [`AudioError::Unsupported`]. It cannot be constructed.
#[cfg(any(
    test,
    not(any(target_os = "macos", target_os = "windows", target_os = "linux"))
))]
struct Unsupported(std::convert::Infallible);

#[cfg(any(
    test,
    not(any(target_os = "macos", target_os = "windows", target_os = "linux"))
))]
impl Unsupported {
    fn open(_devices: &AudioDevices) -> Result<Self, AudioError> {
        Err(AudioError::Unsupported)
    }
}

#[cfg(any(
    test,
    not(any(target_os = "macos", target_os = "windows", target_os = "linux"))
))]
impl AudioIO for Unsupported {
    fn drain_mic(&mut self, _out: &mut Vec<i16>) {
        match self.0 {}
    }

    fn queue_playback(&mut self, _samples: &[i16]) {
        match self.0 {}
    }

    fn clear_playback(&mut self) {
        match self.0 {}
    }

    fn pending_playback(&self) -> usize {
        match self.0 {}
    }

    fn set_muted(&mut self, _muted: bool) {
        match self.0 {}
    }
}

/// Alias preserved for callers naming the native audio backend.
pub type CpalAudio = NativeAudio;

impl NativeAudio {
    /// Open the system default microphone and speaker streams at 24 kHz mono PCM16.
    pub fn open() -> Result<Self, AudioError> {
        Self::open_with(&AudioDevices::default())
    }

    /// Open the microphone and speaker `devices` names, or the system default for a side it does
    /// not name, at 24 kHz mono PCM16. A name no device has, or several have, is refused with
    /// [`AudioError::ChosenDevice`] and the default device is not used in its place.
    pub fn open_with(devices: &AudioDevices) -> Result<Self, AudioError> {
        Ok(Self {
            inner: Backend::open(devices)?,
        })
    }
}

impl AudioIO for NativeAudio {
    fn drain_mic(&mut self, out: &mut Vec<i16>) {
        self.inner.drain_mic(out);
    }

    fn queue_playback(&mut self, samples: &[i16]) {
        self.inner.queue_playback(samples);
    }

    fn clear_playback(&mut self) {
        self.inner.clear_playback();
    }

    fn pending_playback(&self) -> usize {
        self.inner.pending_playback()
    }

    fn set_muted(&mut self, muted: bool) {
        self.inner.set_muted(muted);
    }

    fn failure(&mut self) -> Option<AudioError> {
        self.inner.failure()
    }
}

/// Headless in-memory [`AudioIO`] implementation for unit and integration tests. Its speaker
/// plays nothing, so every sample queued since the last clear is still pending.
#[derive(Debug, Default)]
pub struct NullAudio {
    pub mic_queue: VecDeque<i16>,
    pub played: Vec<i16>,
    pub clear_count: usize,
    pub muted: bool,
    pub pending: usize,
}

impl AudioIO for NullAudio {
    fn drain_mic(&mut self, out: &mut Vec<i16>) {
        if self.muted {
            self.mic_queue.clear();
            return;
        }
        out.extend(self.mic_queue.drain(..));
    }

    fn queue_playback(&mut self, samples: &[i16]) {
        self.played.extend_from_slice(samples);
        self.pending += samples.len();
    }

    fn clear_playback(&mut self) {
        self.clear_count += 1;
        self.pending = 0;
    }

    fn pending_playback(&self) -> usize {
        self.pending
    }

    fn set_muted(&mut self, muted: bool) {
        self.muted = muted;
        if muted {
            self.mic_queue.clear();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A missing library is not reported as missing hardware: the message names the library and
    /// does not send the person to look for a microphone.
    ///
    /// Rejects: a message that hides the loader's reason or blames the microphone.
    #[test]
    fn a_missing_audio_library_is_not_described_as_a_missing_microphone() {
        let missing = AudioError::LibraryUnavailable("libasound.so.2: not found".to_string());
        let message = missing.to_string();
        assert!(message.contains("libasound.so.2: not found"), "{message}");
        assert!(!message.contains("microphone"), "{message}");
        assert_ne!(message, AudioError::NoInputDevice.to_string());
    }

    /// A target with no backend answers an open with `Unsupported`, not with a device error.
    ///
    /// Rejects: an unsupported target that reports a missing device.
    #[test]
    fn a_target_with_no_backend_refuses_the_open_as_unsupported() {
        assert!(matches!(
            Unsupported::open(&AudioDevices::default()),
            Err(AudioError::Unsupported)
        ));
        assert!(
            AudioError::Unsupported
                .to_string()
                .contains("not available on this platform")
        );
    }

    /// The loader copies a symbol's address into `T` only where `T` is as wide as a function
    /// pointer, so a narrower or a wider type is refused instead of read past its end or half
    /// filled.
    ///
    /// Rejects: a check that is always true, one that accepts any `T` no wider than a pointer
    /// (`u8`), and one that accepts any `T` no narrower than a pointer (two words).
    #[test]
    fn only_a_type_as_wide_as_a_function_pointer_may_hold_a_symbol_address() {
        assert!(is_function_pointer_sized::<unsafe extern "C" fn()>());
        assert!(is_function_pointer_sized::<
            unsafe extern "C" fn(*mut u8, i32) -> i32,
        >());
        assert!(is_function_pointer_sized::<*mut std::ffi::c_void>());
        assert!(!is_function_pointer_sized::<u8>());
        assert!(!is_function_pointer_sized::<[usize; 2]>());
    }

    /// A device that does not override the hook never reports a failure.
    #[test]
    fn a_device_reports_no_failure_unless_it_overrides_the_hook() {
        assert_eq!(NullAudio::default().failure(), None);
    }

    #[test]
    fn null_audio_respects_mute_and_clear() {
        let mut audio = NullAudio::default();
        audio.mic_queue.extend([100, 200, 300]);
        audio.set_muted(true);
        let mut out = Vec::new();
        audio.drain_mic(&mut out);
        assert!(out.is_empty());

        audio.queue_playback(&[1, 2, 3]);
        assert_eq!(audio.played, vec![1, 2, 3]);
        assert_eq!(audio.pending_playback(), 3);
        audio.clear_playback();
        assert_eq!(audio.clear_count, 1);
        assert_eq!(audio.pending_playback(), 0);
    }
}
