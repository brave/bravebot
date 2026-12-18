//! macOS native audio I/O via CoreAudio `AudioToolbox` (`AudioQueueNewInput` /
//! `AudioQueueNewOutput`) natively at 24 kHz mono PCM16.

use crate::audio::{AudioError, AudioIO, MAX_CAPTURE_SAMPLES, MAX_PLAYBACK_SAMPLES, SAMPLE_RATE};
use std::collections::VecDeque;
use std::ffi::c_void;
use std::ptr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

type OsStatus = i32;
type AudioQueueRef = *mut c_void;
type CfRunLoopRef = *const c_void;
type CfStringRef = *const c_void;

const K_AUDIO_FORMAT_LINEAR_PCM: u32 = 0x6C70_636D; // 'lpcm'
const K_LINEAR_PCM_FORMAT_FLAG_IS_SIGNED_INTEGER: u32 = 1 << 2;
const K_LINEAR_PCM_FORMAT_FLAG_IS_PACKED: u32 = 1 << 3;
const NUM_BUFFERS: usize = 3;
/// 40 ms buffer at 24 kHz mono PCM16 (960 samples = 1920 bytes).
const BUFFER_SAMPLES: usize = (SAMPLE_RATE as usize) / 25;
const BUFFER_BYTES: u32 = (BUFFER_SAMPLES * 2) as u32;

#[repr(C)]
#[derive(Clone, Copy)]
struct AudioStreamBasicDescription {
    sample_rate: f64,
    format_id: u32,
    format_flags: u32,
    bytes_per_packet: u32,
    frames_per_packet: u32,
    bytes_per_frame: u32,
    channels_per_frame: u32,
    bits_per_channel: u32,
    reserved: u32,
}

#[repr(C)]
struct AudioQueueBuffer {
    audio_data_bytes_capacity: u32,
    audio_data: *mut c_void,
    audio_data_byte_size: u32,
    user_data: *mut c_void,
    packet_description_capacity: u32,
    packet_descriptions: *mut c_void,
    packet_description_count: u32,
}

type AudioQueueInputCallback = unsafe extern "C" fn(
    user_data: *mut c_void,
    in_aq: AudioQueueRef,
    in_buffer: *mut AudioQueueBuffer,
    in_start_time: *const c_void,
    in_number_packet_descriptions: u32,
    in_packet_descs: *const c_void,
);

type AudioQueueOutputCallback = unsafe extern "C" fn(
    user_data: *mut c_void,
    in_aq: AudioQueueRef,
    in_buffer: *mut AudioQueueBuffer,
);

#[link(name = "AudioToolbox", kind = "framework")]
unsafe extern "C" {
    fn AudioQueueNewInput(
        in_format: *const AudioStreamBasicDescription,
        in_callback_proc: AudioQueueInputCallback,
        in_user_data: *mut c_void,
        in_callback_run_loop: CfRunLoopRef,
        in_callback_run_loop_mode: CfStringRef,
        in_flags: u32,
        out_aq: *mut AudioQueueRef,
    ) -> OsStatus;

    fn AudioQueueNewOutput(
        in_format: *const AudioStreamBasicDescription,
        in_callback_proc: AudioQueueOutputCallback,
        in_user_data: *mut c_void,
        in_callback_run_loop: CfRunLoopRef,
        in_callback_run_loop_mode: CfStringRef,
        in_flags: u32,
        out_aq: *mut AudioQueueRef,
    ) -> OsStatus;

    fn AudioQueueAllocateBuffer(
        in_aq: AudioQueueRef,
        in_buffer_byte_size: u32,
        out_buffer: *mut *mut AudioQueueBuffer,
    ) -> OsStatus;

    fn AudioQueueEnqueueBuffer(
        in_aq: AudioQueueRef,
        in_buffer: *mut AudioQueueBuffer,
        in_num_packet_descs: u32,
        in_packet_descs: *const c_void,
    ) -> OsStatus;

    fn AudioQueueStart(in_aq: AudioQueueRef, in_start_time: *const c_void) -> OsStatus;
    fn AudioQueueStop(in_aq: AudioQueueRef, in_immediate: u8) -> OsStatus;
    fn AudioQueueDispose(in_aq: AudioQueueRef, in_immediate: u8) -> OsStatus;
}

struct SharedState {
    capture: Mutex<VecDeque<i16>>,
    playback: Mutex<VecDeque<i16>>,
    muted: AtomicBool,
    stopping: AtomicBool,
}

unsafe extern "C" fn input_callback(
    user_data: *mut c_void,
    in_aq: AudioQueueRef,
    in_buffer: *mut AudioQueueBuffer,
    _in_start_time: *const c_void,
    _in_num_packets: u32,
    _in_packet_descs: *const c_void,
) {
    if user_data.is_null() || in_buffer.is_null() {
        return;
    }
    let state = unsafe { &*(user_data as *const SharedState) };
    if state.stopping.load(Ordering::Relaxed) {
        return;
    }
    if !state.muted.load(Ordering::Relaxed) {
        let buf = unsafe { &*in_buffer };
        let sample_count = (buf.audio_data_byte_size as usize) / 2;
        if sample_count > 0 && !buf.audio_data.is_null() {
            let samples =
                unsafe { std::slice::from_raw_parts(buf.audio_data as *const i16, sample_count) };
            if let Ok(mut q) = state.capture.lock() {
                if q.len() + samples.len() > MAX_CAPTURE_SAMPLES {
                    let drop_n = (q.len() + samples.len())
                        .saturating_sub(MAX_CAPTURE_SAMPLES)
                        .min(q.len());
                    q.drain(..drop_n);
                }
                q.extend(samples);
            }
        }
    }
    unsafe {
        let _ = AudioQueueEnqueueBuffer(in_aq, in_buffer, 0, ptr::null());
    }
}

unsafe extern "C" fn output_callback(
    user_data: *mut c_void,
    in_aq: AudioQueueRef,
    in_buffer: *mut AudioQueueBuffer,
) {
    if user_data.is_null() || in_buffer.is_null() {
        return;
    }
    let state = unsafe { &*(user_data as *const SharedState) };
    if state.stopping.load(Ordering::Relaxed) {
        return;
    }
    let buf = unsafe { &mut *in_buffer };
    let cap_samples = (buf.audio_data_bytes_capacity as usize) / 2;
    if cap_samples > 0 && !buf.audio_data.is_null() {
        let out =
            unsafe { std::slice::from_raw_parts_mut(buf.audio_data as *mut i16, cap_samples) };
        if let Ok(mut q) = state.playback.lock() {
            for slot in out.iter_mut() {
                *slot = q.pop_front().unwrap_or(0);
            }
        } else {
            out.fill(0);
        }
        buf.audio_data_byte_size = (cap_samples * 2) as u32;
    }
    unsafe {
        let _ = AudioQueueEnqueueBuffer(in_aq, in_buffer, 0, ptr::null());
    }
}

fn pcm16_24k_mono_format() -> AudioStreamBasicDescription {
    AudioStreamBasicDescription {
        sample_rate: f64::from(SAMPLE_RATE),
        format_id: K_AUDIO_FORMAT_LINEAR_PCM,
        format_flags: K_LINEAR_PCM_FORMAT_FLAG_IS_SIGNED_INTEGER
            | K_LINEAR_PCM_FORMAT_FLAG_IS_PACKED,
        bytes_per_packet: 2,
        frames_per_packet: 1,
        bytes_per_frame: 2,
        channels_per_frame: 1,
        bits_per_channel: 16,
        reserved: 0,
    }
}

pub(crate) struct MacOsAudio {
    state: Arc<SharedState>,
    in_queue: AudioQueueRef,
    out_queue: AudioQueueRef,
    /// Raw pointer kept alive until both queues are disposed in `Drop`.
    state_ptr: *const SharedState,
}

// AudioQueueRef handles are thread-safe Apple opaque pointers managed exclusively by MacOsAudio.
unsafe impl Send for MacOsAudio {}

impl MacOsAudio {
    pub(crate) fn open() -> Result<Self, AudioError> {
        let state = Arc::new(SharedState {
            capture: Mutex::new(VecDeque::with_capacity(SAMPLE_RATE as usize)),
            playback: Mutex::new(VecDeque::with_capacity(SAMPLE_RATE as usize)),
            muted: AtomicBool::new(false),
            stopping: AtomicBool::new(false),
        });
        let state_ptr = Arc::into_raw(Arc::clone(&state));
        let fmt = pcm16_24k_mono_format();

        let mut in_queue: AudioQueueRef = ptr::null_mut();
        let status = unsafe {
            AudioQueueNewInput(
                &fmt,
                input_callback,
                state_ptr as *mut c_void,
                ptr::null(),
                ptr::null(),
                0,
                &mut in_queue,
            )
        };
        if status != 0 || in_queue.is_null() {
            unsafe {
                drop(Arc::from_raw(state_ptr));
            }
            return Err(AudioError::Stream(format!(
                "AudioQueueNewInput failed with OSStatus {status}"
            )));
        }

        for _ in 0..NUM_BUFFERS {
            let mut buf: *mut AudioQueueBuffer = ptr::null_mut();
            let alloc_status =
                unsafe { AudioQueueAllocateBuffer(in_queue, BUFFER_BYTES, &mut buf) };
            if alloc_status != 0 || buf.is_null() {
                unsafe {
                    AudioQueueDispose(in_queue, 1);
                    drop(Arc::from_raw(state_ptr));
                }
                return Err(AudioError::Stream(format!(
                    "AudioQueueAllocateBuffer (input) failed with OSStatus {alloc_status}"
                )));
            }
            let _ = unsafe { AudioQueueEnqueueBuffer(in_queue, buf, 0, ptr::null()) };
        }

        let mut out_queue: AudioQueueRef = ptr::null_mut();
        let out_status = unsafe {
            AudioQueueNewOutput(
                &fmt,
                output_callback,
                state_ptr as *mut c_void,
                ptr::null(),
                ptr::null(),
                0,
                &mut out_queue,
            )
        };
        if out_status != 0 || out_queue.is_null() {
            unsafe {
                AudioQueueDispose(in_queue, 1);
                drop(Arc::from_raw(state_ptr));
            }
            return Err(AudioError::Stream(format!(
                "AudioQueueNewOutput failed with OSStatus {out_status}"
            )));
        }

        for _ in 0..NUM_BUFFERS {
            let mut buf: *mut AudioQueueBuffer = ptr::null_mut();
            let alloc_status =
                unsafe { AudioQueueAllocateBuffer(out_queue, BUFFER_BYTES, &mut buf) };
            if alloc_status != 0 || buf.is_null() {
                unsafe {
                    AudioQueueDispose(out_queue, 1);
                    AudioQueueDispose(in_queue, 1);
                    drop(Arc::from_raw(state_ptr));
                }
                return Err(AudioError::Stream(format!(
                    "AudioQueueAllocateBuffer (output) failed with OSStatus {alloc_status}"
                )));
            }
            unsafe {
                let b = &mut *buf;
                if !b.audio_data.is_null() {
                    ptr::write_bytes(b.audio_data as *mut u8, 0, BUFFER_BYTES as usize);
                }
                b.audio_data_byte_size = BUFFER_BYTES;
                let _ = AudioQueueEnqueueBuffer(out_queue, buf, 0, ptr::null());
            }
        }

        let start_in = unsafe { AudioQueueStart(in_queue, ptr::null()) };
        let start_out = unsafe { AudioQueueStart(out_queue, ptr::null()) };
        if start_in != 0 || start_out != 0 {
            unsafe {
                AudioQueueStop(in_queue, 1);
                AudioQueueStop(out_queue, 1);
                AudioQueueDispose(out_queue, 1);
                AudioQueueDispose(in_queue, 1);
                drop(Arc::from_raw(state_ptr));
            }
            return Err(AudioError::Stream(format!(
                "AudioQueueStart failed (in={start_in}, out={start_out})"
            )));
        }

        Ok(Self {
            state,
            in_queue,
            out_queue,
            state_ptr,
        })
    }
}

impl AudioIO for MacOsAudio {
    fn drain_mic(&mut self, out: &mut Vec<i16>) {
        if let Ok(mut q) = self.state.capture.lock() {
            out.extend(q.drain(..));
        }
    }

    fn queue_playback(&mut self, samples: &[i16]) {
        if samples.is_empty() {
            return;
        }
        if let Ok(mut q) = self.state.playback.lock() {
            if q.len() + samples.len() > MAX_PLAYBACK_SAMPLES {
                let drop_n = (q.len() + samples.len())
                    .saturating_sub(MAX_PLAYBACK_SAMPLES)
                    .min(q.len());
                q.drain(..drop_n);
            }
            q.extend(samples);
        }
    }

    fn clear_playback(&mut self) {
        if let Ok(mut q) = self.state.playback.lock() {
            q.clear();
        }
    }

    fn set_muted(&mut self, muted: bool) {
        self.state.muted.store(muted, Ordering::Relaxed);
        if muted && let Ok(mut q) = self.state.capture.lock() {
            q.clear();
        }
    }
}

impl Drop for MacOsAudio {
    fn drop(&mut self) {
        self.state.stopping.store(true, Ordering::Relaxed);
        unsafe {
            let _ = AudioQueueStop(self.in_queue, 1);
            let _ = AudioQueueStop(self.out_queue, 1);
            let _ = AudioQueueDispose(self.in_queue, 1);
            let _ = AudioQueueDispose(self.out_queue, 1);
            drop(Arc::from_raw(self.state_ptr));
        }
    }
}
