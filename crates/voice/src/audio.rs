//! Native cross-platform audio capture and playback (`cpal`) behind a testable [`AudioIO`] trait.
//!
//! All audio crossing [`AudioIO`] is 24 kHz mono PCM16 (`i16`), matching OpenAI Realtime's native
//! `pcm16` format. Hardware devices with different sample rates or channel counts are downmixed to
//! mono and linearly resampled at the boundary.

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{SampleFormat, SampleRate, Stream, StreamConfig};
use std::collections::VecDeque;
use std::fmt;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

/// Target sample rate for voice-to-voice PCM16 streams (24 kHz mono).
pub const SAMPLE_RATE: u32 = 24_000;

/// Cap on buffered captured audio (4 seconds at 24 kHz) to bound memory if the network stalls.
const MAX_CAPTURE_SAMPLES: usize = (SAMPLE_RATE as usize) * 4;

/// Cap on buffered playback audio (30 seconds at 24 kHz) to bound memory.
const MAX_PLAYBACK_SAMPLES: usize = (SAMPLE_RATE as usize) * 30;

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
    fn clear_playback(&mut self);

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
        (clamped * 32767.0).round() as i16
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

    let ratio = (from_rate as f64) / (to_rate as f64);
    let out_len = (((frame_count as f64) / ratio).round() as usize).max(1);
    let mut out = Vec::with_capacity(out_len);
    for idx in 0..out_len {
        let src_pos = (idx as f64) * ratio;
        let i0 = (src_pos.floor() as usize).min(frame_count - 1);
        let i1 = (i0 + 1).min(frame_count - 1);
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

    let ratio = (from_rate as f64) / (to_rate as f64);
    let out_len = (((samples.len() as f64) / ratio).round() as usize).max(1);
    let mut out = Vec::with_capacity(out_len);
    for idx in 0..out_len {
        let src_pos = (idx as f64) * ratio;
        let i0 = (src_pos.floor() as usize).min(samples.len() - 1);
        let i1 = (i0 + 1).min(samples.len() - 1);
        let frac = (src_pos - (i0 as f64)) as f32;
        let s0 = pcm16_to_f32(samples[i0]);
        let s1 = pcm16_to_f32(samples[i1]);
        out.push(s0 * (1.0 - frac) + s1 * frac);
    }
    out
}

/// Native `cpal` audio backend.
///
/// Note: `cpal::Stream` is `!Send` on some platforms (e.g. CoreAudio/WASAPI handles), so
/// `CpalAudio` opens and holds the streams on a dedicated owner thread and communicates with the
/// voice session via lock-free/mutex ring buffers.
pub struct CpalAudio {
    capture_buf: Arc<Mutex<VecDeque<i16>>>,
    playback_buf: Arc<Mutex<VecDeque<f32>>>,
    muted: Arc<AtomicBool>,
    output_rate: u32,
    stop_tx: Option<std::sync::mpsc::Sender<()>>,
    owner_thread: Option<std::thread::JoinHandle<()>>,
}

impl CpalAudio {
    /// Open the system default microphone and speaker streams.
    pub fn open() -> Result<Self, AudioError> {
        let capture_buf = Arc::new(Mutex::new(VecDeque::with_capacity(SAMPLE_RATE as usize)));
        let playback_buf = Arc::new(Mutex::new(VecDeque::with_capacity(SAMPLE_RATE as usize)));
        let muted = Arc::new(AtomicBool::new(false));

        let (ready_tx, ready_rx) = std::sync::mpsc::channel::<Result<u32, AudioError>>();
        let (stop_tx, stop_rx) = std::sync::mpsc::channel::<()>();

        let cap = Arc::clone(&capture_buf);
        let play = Arc::clone(&playback_buf);
        let muted_flag = Arc::clone(&muted);

        let owner_thread = std::thread::Builder::new()
            .name("bravebot-audio".to_string())
            .spawn(move || {
                match start_cpal_streams(cap, play, muted_flag) {
                    Ok((_in_stream, _out_stream, out_rate)) => {
                        let _ = ready_tx.send(Ok(out_rate));
                        // Keep streams alive until the owner asks to stop.
                        let _ = stop_rx.recv();
                    }
                    Err(err) => {
                        let _ = ready_tx.send(Err(err));
                    }
                }
            })
            .map_err(|err| AudioError::Stream(err.to_string()))?;

        let output_rate = ready_rx
            .recv()
            .map_err(|_| AudioError::Stream("audio thread exited prematurely".to_string()))??;

        Ok(Self {
            capture_buf,
            playback_buf,
            muted,
            output_rate,
            stop_tx: Some(stop_tx),
            owner_thread: Some(owner_thread),
        })
    }
}

impl AudioIO for CpalAudio {
    fn drain_mic(&mut self, out: &mut Vec<i16>) {
        if let Ok(mut buf) = self.capture_buf.lock() {
            out.extend(buf.drain(..));
        }
    }

    fn queue_playback(&mut self, samples: &[i16]) {
        if samples.is_empty() {
            return;
        }
        let resampled = resample_pcm16_to_f32(samples, SAMPLE_RATE, self.output_rate);
        if let Ok(mut buf) = self.playback_buf.lock() {
            let max_len = (MAX_PLAYBACK_SAMPLES * self.output_rate as usize) / SAMPLE_RATE as usize;
            if buf.len() + resampled.len() > max_len {
                let drop_count = (buf.len() + resampled.len()).saturating_sub(max_len);
                let to_drop = drop_count.min(buf.len());
                buf.drain(..to_drop);
            }
            buf.extend(resampled);
        }
    }

    fn clear_playback(&mut self) {
        if let Ok(mut buf) = self.playback_buf.lock() {
            buf.clear();
        }
    }

    fn set_muted(&mut self, muted: bool) {
        self.muted.store(muted, Ordering::Relaxed);
        if muted && let Ok(mut buf) = self.capture_buf.lock() {
            buf.clear();
        }
    }
}

impl Drop for CpalAudio {
    fn drop(&mut self) {
        if let Some(tx) = self.stop_tx.take() {
            let _ = tx.send(());
        }
        if let Some(handle) = self.owner_thread.take() {
            let _ = handle.join();
        }
    }
}

fn start_cpal_streams(
    capture_buf: Arc<Mutex<VecDeque<i16>>>,
    playback_buf: Arc<Mutex<VecDeque<f32>>>,
    muted: Arc<AtomicBool>,
) -> Result<(Stream, Stream, u32), AudioError> {
    let host = cpal::default_host();
    let input_device = host
        .default_input_device()
        .ok_or(AudioError::NoInputDevice)?;
    let output_device = host
        .default_output_device()
        .ok_or(AudioError::NoOutputDevice)?;

    let in_supported = input_device
        .default_input_config()
        .map_err(|err| AudioError::Config(err.to_string()))?;
    let in_format = in_supported.sample_format();
    let in_config: StreamConfig = in_supported.into();
    let in_channels = usize::from(in_config.channels);
    let in_rate = in_config.sample_rate.0;

    let out_supported = output_device
        .default_output_config()
        .map_err(|err| AudioError::Config(err.to_string()))?;
    let out_format = out_supported.sample_format();
    let out_config: StreamConfig = out_supported.into();
    let out_channels = usize::from(out_config.channels);
    let out_rate = out_config.sample_rate.0;

    let in_stream = build_input_stream(
        &input_device,
        &in_config,
        in_format,
        in_channels,
        in_rate,
        capture_buf,
        muted,
    )?;
    let out_stream = build_output_stream(
        &output_device,
        &out_config,
        out_format,
        out_channels,
        playback_buf,
    )?;

    in_stream
        .play()
        .map_err(|err| AudioError::Stream(err.to_string()))?;
    out_stream
        .play()
        .map_err(|err| AudioError::Stream(err.to_string()))?;

    let _ = SampleRate(SAMPLE_RATE);
    Ok((in_stream, out_stream, out_rate))
}

fn push_captured(
    capture_buf: &Arc<Mutex<VecDeque<i16>>>,
    muted: &Arc<AtomicBool>,
    interleaved_f32: &[f32],
    channels: usize,
    from_rate: u32,
) {
    if muted.load(Ordering::Relaxed) {
        return;
    }
    let pcm = downmix_and_resample_to_pcm16(interleaved_f32, channels, from_rate, SAMPLE_RATE);
    if pcm.is_empty() {
        return;
    }
    if let Ok(mut buf) = capture_buf.lock() {
        if buf.len() + pcm.len() > MAX_CAPTURE_SAMPLES {
            let drop_count = (buf.len() + pcm.len()).saturating_sub(MAX_CAPTURE_SAMPLES);
            let to_drop = drop_count.min(buf.len());
            buf.drain(..to_drop);
        }
        buf.extend(pcm);
    }
}

fn build_input_stream(
    device: &cpal::Device,
    config: &StreamConfig,
    format: SampleFormat,
    channels: usize,
    from_rate: u32,
    capture_buf: Arc<Mutex<VecDeque<i16>>>,
    muted: Arc<AtomicBool>,
) -> Result<Stream, AudioError> {
    let err_fn = |_err| {};
    match format {
        SampleFormat::F32 => device.build_input_stream(
            config,
            move |data: &[f32], _| {
                push_captured(&capture_buf, &muted, data, channels, from_rate);
            },
            err_fn,
            None,
        ),
        SampleFormat::I16 => device.build_input_stream(
            config,
            move |data: &[i16], _| {
                let floats: Vec<f32> = data.iter().copied().map(pcm16_to_f32).collect();
                push_captured(&capture_buf, &muted, &floats, channels, from_rate);
            },
            err_fn,
            None,
        ),
        SampleFormat::U16 => device.build_input_stream(
            config,
            move |data: &[u16], _| {
                let floats: Vec<f32> = data
                    .iter()
                    .map(|&s| (f32::from(s) - 32768.0) / 32768.0)
                    .collect();
                push_captured(&capture_buf, &muted, &floats, channels, from_rate);
            },
            err_fn,
            None,
        ),
        other => {
            return Err(AudioError::Config(format!(
                "unsupported input sample format: {other:?}"
            )));
        }
    }
    .map_err(|err| AudioError::Stream(err.to_string()))
}

fn build_output_stream(
    device: &cpal::Device,
    config: &StreamConfig,
    format: SampleFormat,
    channels: usize,
    playback_buf: Arc<Mutex<VecDeque<f32>>>,
) -> Result<Stream, AudioError> {
    let err_fn = |_err| {};
    match format {
        SampleFormat::F32 => device.build_output_stream(
            config,
            move |data: &mut [f32], _| {
                let mut guard = playback_buf.lock().ok();
                for frame in data.chunks_exact_mut(channels.max(1)) {
                    let sample = guard
                        .as_mut()
                        .and_then(|buf| buf.pop_front())
                        .unwrap_or(0.0);
                    frame.fill(sample);
                }
            },
            err_fn,
            None,
        ),
        SampleFormat::I16 => device.build_output_stream(
            config,
            move |data: &mut [i16], _| {
                let mut guard = playback_buf.lock().ok();
                for frame in data.chunks_exact_mut(channels.max(1)) {
                    let sample = guard
                        .as_mut()
                        .and_then(|buf| buf.pop_front())
                        .map(f32_to_pcm16)
                        .unwrap_or(0);
                    frame.fill(sample);
                }
            },
            err_fn,
            None,
        ),
        SampleFormat::U16 => device.build_output_stream(
            config,
            move |data: &mut [u16], _| {
                let mut guard = playback_buf.lock().ok();
                for frame in data.chunks_exact_mut(channels.max(1)) {
                    let sample = guard
                        .as_mut()
                        .and_then(|buf| buf.pop_front())
                        .map(|f| ((f.clamp(-1.0, 1.0) * 32767.0) + 32768.0).round() as u16)
                        .unwrap_or(32768);
                    frame.fill(sample);
                }
            },
            err_fn,
            None,
        ),
        other => {
            return Err(AudioError::Config(format!(
                "unsupported output sample format: {other:?}"
            )));
        }
    }
    .map_err(|err| AudioError::Stream(err.to_string()))
}

/// Headless in-memory [`AudioIO`] implementation for unit and integration tests.
#[derive(Debug, Default)]
pub struct NullAudio {
    pub mic_queue: VecDeque<i16>,
    pub played: Vec<i16>,
    pub clear_count: usize,
    pub muted: bool,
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
    }

    fn clear_playback(&mut self) {
        self.clear_count += 1;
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
        audio.clear_playback();
        assert_eq!(audio.clear_count, 1);
    }
}
