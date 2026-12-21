//! Native cross-platform audio capture and playback behind a testable [`AudioIO`] trait.
//!
//! All audio crossing [`AudioIO`] is 24 kHz mono PCM16 (`i16`), matching OpenAI Realtime's native
//! `pcm16` format. Each platform uses its built-in OS audio API with zero third-party audio crate
//! dependencies:
//! - macOS: CoreAudio `AudioToolbox` (`AudioQueueNewInput` / `AudioQueueNewOutput`)
//! - Windows: Win32 `winmm` (`waveInOpen` / `waveOutOpen`)
//! - Linux: runtime `dlopen("libasound.so.2")` ALSA PCM (no build-time `libasound2-dev`)

use std::collections::VecDeque;
use std::fmt;

/// Target sample rate for voice-to-voice PCM16 streams (24 kHz mono).
pub const SAMPLE_RATE: u32 = 24_000;

/// Cap on buffered captured audio (4 seconds at 24 kHz) to bound memory if the network stalls.
pub(crate) const MAX_CAPTURE_SAMPLES: usize = (SAMPLE_RATE as usize) * 4;

/// Cap on buffered playback audio (30 seconds at 24 kHz) to bound memory.
pub(crate) const MAX_PLAYBACK_SAMPLES: usize = (SAMPLE_RATE as usize) * 30;

/// Errors initializing native audio devices.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AudioError {
    NoInputDevice,
    NoOutputDevice,
    Config(String),
    Stream(String),
}

impl fmt::Display for AudioError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoInputDevice => f.write_str("no default microphone device found"),
            Self::NoOutputDevice => f.write_str("no default speaker device found"),
            Self::Config(msg) => write!(f, "audio device configuration failed: {msg}"),
            Self::Stream(msg) => write!(f, "audio stream failed: {msg}"),
        }
    }
}

impl std::error::Error for AudioError {}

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
}

/// Convert `f32` samples in `[-1.0, 1.0]` to `i16` PCM.
pub fn f32_to_pcm16(sample: f32) -> i16 {
    let clamped = sample.clamp(-1.0, 1.0);
    if clamped >= 1.0 {
        i16::MAX
    } else if clamped <= -1.0 {
        i16::MIN
    } else {
        #[expect(
            clippy::cast_possible_truncation,
            reason = "clamped is strictly in (-1.0, 1.0), so clamped * 32767.0 fits in i16"
        )]
        {
            (clamped * 32767.0).round() as i16
        }
    }
}

/// Convert an `i16` PCM sample to `f32` in `[-1.0, 1.0]`.
pub fn pcm16_to_f32(sample: i16) -> f32 {
    f32::from(sample) / 32768.0
}

/// Downmix interleaved multi-channel `f32` frames to mono and linearly resample from `from_rate` to
/// `to_rate`, returning `i16` PCM samples.
pub fn downmix_and_resample_to_pcm16(
    interleaved: &[f32],
    channels: usize,
    from_rate: u32,
    to_rate: u32,
) -> Vec<i16> {
    if interleaved.is_empty() || channels == 0 || from_rate == 0 || to_rate == 0 {
        return Vec::new();
    }
    let frame_count = interleaved.len() / channels;
    if frame_count == 0 {
        return Vec::new();
    }

    let mut mono = Vec::with_capacity(frame_count);
    let inv_ch = 1.0 / (channels as f32);
    for frame in interleaved.chunks_exact(channels) {
        let sum: f32 = frame.iter().copied().sum();
        mono.push(sum * inv_ch);
    }

    if from_rate == to_rate {
        return mono.into_iter().map(f32_to_pcm16).collect();
    }

    let ratio = f64::from(from_rate) / f64::from(to_rate);
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "frame_count and ratio are positive, and resampled index bounds are clamped to frame_count - 1"
    )]
    let out_len = (((frame_count as f64) / ratio).round() as usize).max(1);
    let mut out = Vec::with_capacity(out_len);
    for idx in 0..out_len {
        let src_pos = (idx as f64) * ratio;
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "src_pos is non-negative and i0 is clamped to frame_count - 1"
        )]
        let i0 = (src_pos.floor() as usize).min(frame_count - 1);
        let i1 = (i0 + 1).min(frame_count - 1);
        #[expect(
            clippy::cast_possible_truncation,
            reason = "interpolation fraction is in [0.0, 1.0)"
        )]
        let frac = (src_pos - (i0 as f64)) as f32;
        let sample = mono[i0] * (1.0 - frac) + mono[i1] * frac;
        out.push(f32_to_pcm16(sample));
    }
    out
}

/// Linearly resample mono `i16` samples from `from_rate` to `to_rate`, returning `f32` mono.
pub fn resample_pcm16_to_f32(samples: &[i16], from_rate: u32, to_rate: u32) -> Vec<f32> {
    if samples.is_empty() || from_rate == 0 || to_rate == 0 {
        return Vec::new();
    }
    if from_rate == to_rate {
        return samples.iter().copied().map(pcm16_to_f32).collect();
    }

    let ratio = f64::from(from_rate) / f64::from(to_rate);
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "samples.len() and ratio are positive, and resampled index bounds are clamped to samples.len() - 1"
    )]
    let out_len = (((samples.len() as f64) / ratio).round() as usize).max(1);
    let mut out = Vec::with_capacity(out_len);
    for idx in 0..out_len {
        let src_pos = (idx as f64) * ratio;
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "src_pos is non-negative and i0 is clamped to samples.len() - 1"
        )]
        let i0 = (src_pos.floor() as usize).min(samples.len() - 1);
        let i1 = (i0 + 1).min(samples.len() - 1);
        #[expect(
            clippy::cast_possible_truncation,
            reason = "interpolation fraction is in [0.0, 1.0)"
        )]
        let frac = (src_pos - (i0 as f64)) as f32;
        let s0 = pcm16_to_f32(samples[i0]);
        let s1 = pcm16_to_f32(samples[i1]);
        out.push(s0 * (1.0 - frac) + s1 * frac);
    }
    out
}

/// Native OS audio backend (CoreAudio on macOS, winmm on Windows, ALSA via dlopen on Linux).
pub struct NativeAudio {
    #[cfg(target_os = "macos")]
    inner: crate::audio_macos::MacOsAudio,
    #[cfg(target_os = "windows")]
    inner: crate::audio_windows::WindowsAudio,
    #[cfg(target_os = "linux")]
    inner: crate::audio_linux::LinuxAudio,
}

/// Alias preserved for callers naming the native audio backend.
pub type CpalAudio = NativeAudio;

impl NativeAudio {
    /// Open the system default microphone and speaker streams at 24 kHz mono PCM16.
    pub fn open() -> Result<Self, AudioError> {
        #[cfg(target_os = "macos")]
        {
            Ok(Self {
                inner: crate::audio_macos::MacOsAudio::open()?,
            })
        }
        #[cfg(target_os = "windows")]
        {
            Ok(Self {
                inner: crate::audio_windows::WindowsAudio::open()?,
            })
        }
        #[cfg(target_os = "linux")]
        {
            Ok(Self {
                inner: crate::audio_linux::LinuxAudio::open()?,
            })
        }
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

    #[test]
    fn downmix_and_resample_48k_stereo_to_24k_mono() {
        // 4 stereo frames at 48 kHz -> 2 mono frames at 24 kHz.
        let stereo = [0.5_f32, 0.5, 0.5, 0.5, -0.5, -0.5, -0.5, -0.5];
        let pcm = downmix_and_resample_to_pcm16(&stereo, 2, 48_000, 24_000);
        assert_eq!(pcm.len(), 2);
        assert!(pcm[0] > 10_000);
        assert!(pcm[1] < -10_000);
    }

    #[test]
    fn resample_24k_to_48k_doubles_length() {
        let pcm = [0_i16, 16384, 32767, 0];
        let resampled = resample_pcm16_to_f32(&pcm, 24_000, 48_000);
        assert_eq!(resampled.len(), 8);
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
