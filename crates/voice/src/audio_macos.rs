//! macOS native audio I/O via CoreAudio `AudioToolbox` (`AudioQueueNewInput` /
//! `AudioQueueNewOutput`) natively at 24 kHz mono PCM16.

use crate::audio::{AudioError, AudioIO, MAX_CAPTURE_SAMPLES, SAMPLE_RATE};
use crate::playback::PlaybackQueue;
use std::collections::VecDeque;
use std::ffi::c_void;
use std::ptr;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

type OsStatus = i32;
type AudioQueueRef = *mut c_void;
type CfRunLoopRef = *const c_void;
type CfStringRef = *const c_void;

const K_AUDIO_FORMAT_LINEAR_PCM: u32 = 0x6C70_636D; // 'lpcm'
const K_LINEAR_PCM_FORMAT_FLAG_IS_SIGNED_INTEGER: u32 = 1 << 2;
const K_LINEAR_PCM_FORMAT_FLAG_IS_PACKED: u32 = 1 << 3;
const NUM_BUFFERS: usize = 3;
/// 40 ms buffer at 24 kHz mono PCM16 (960 samples = 1920 bytes).
const BUFFER_BYTES: u32 = (SAMPLE_RATE / 25) * 2;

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

// SAFETY: Each declaration gives the argument and return types of the function of the same name
// in `AudioToolbox/AudioQueue.h`: `OSStatus` is `i32`, `UInt32` is `u32`, `Boolean` is `u8`, and the
// reference types are pointers. `AudioStreamBasicDescription` and `AudioQueueBuffer` are `repr(C)`
// with the fields of the Apple structs in order. The callers state what each call relies on.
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
    fn AudioQueueReset(in_aq: AudioQueueRef) -> OsStatus;
    fn AudioQueueStop(in_aq: AudioQueueRef, in_immediate: u8) -> OsStatus;
    fn AudioQueueDispose(in_aq: AudioQueueRef, in_immediate: u8) -> OsStatus;
}

struct SharedState {
    capture: Mutex<VecDeque<i16>>,
    playback: Mutex<PlaybackQueue>,
    /// Samples of real audio in the output buffers the device holds. Each buffer's count is kept
    /// in its `user_data` until the device returns it.
    in_flight: AtomicUsize,
    muted: AtomicBool,
    stopping: AtomicBool,
}

/// Take `count` samples out of `in_flight`, never below zero.
// A compare-and-swap loop: `fetch_update` is deprecated for `try_update` in current Rust, which
// the minimum supported version does not have.
fn release_in_flight(in_flight: &AtomicUsize, count: usize) {
    let mut held = in_flight.load(Ordering::Acquire);
    loop {
        let left = held.saturating_sub(count);
        match in_flight.compare_exchange_weak(held, left, Ordering::AcqRel, Ordering::Acquire) {
            Ok(_) => return,
            Err(seen) => held = seen,
        }
    }
}

/// The input queue's callback, which CoreAudio calls on its own thread for each filled buffer.
///
/// # Safety
///
/// CoreAudio calls it, and nothing else may. `user_data` must be null or the pointer
/// `MacOsAudio::open` passed to `AudioQueueNewInput`, which is the `Arc::into_raw` pointer of a
/// `SharedState`, and must stay valid until `AudioQueueDispose` returns for the queue (see
/// `dispose_queue_and_state`). `in_buffer` must be null or a buffer allocated for `in_aq` that
/// CoreAudio hands to this call, whose `audio_data` holds `audio_data_byte_size` bytes.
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
    // SAFETY: `user_data` is the non-null `Arc::into_raw` pointer of a `SharedState`, which this
    // function's contract keeps valid until `AudioQueueDispose` returns. It is read as a shared
    // reference only, and `SharedState` holds only a `Mutex` and atomics.
    let state = unsafe { &*(user_data as *const SharedState) };
    if state.stopping.load(Ordering::Relaxed) {
        return;
    }
    if !state.muted.load(Ordering::Relaxed) {
        // SAFETY: `in_buffer` is a valid non-null `AudioQueueBuffer` provided by CoreAudio for this callback.
        let buf = unsafe { &*in_buffer };
        let sample_count = (buf.audio_data_byte_size as usize) / 2;
        if sample_count > 0 && !buf.audio_data.is_null() {
            // SAFETY: CoreAudio guarantees `audio_data` holds `audio_data_byte_size` initialized PCM16 bytes.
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
    // SAFETY: `in_aq` and `in_buffer` are the active queue and buffer delivered to this callback.
    unsafe {
        let _ = AudioQueueEnqueueBuffer(in_aq, in_buffer, 0, ptr::null());
    }
}

/// The output queue's callback, which CoreAudio calls on its own thread each time it returns a
/// played buffer.
///
/// # Safety
///
/// CoreAudio calls it, and nothing else may. `user_data` must be null or the pointer
/// `MacOsAudio::open` passed to `AudioQueueNewOutput`, which is the `Arc::into_raw` pointer of a
/// `SharedState`, and must stay valid until `AudioQueueDispose` returns for the queue (see
/// `dispose_queue_and_state`). `in_buffer` must be null or a buffer allocated for `in_aq` that
/// CoreAudio hands to this call and does not touch until it is enqueued again, with `audio_data`
/// writable for `audio_data_bytes_capacity` bytes.
unsafe extern "C" fn output_callback(
    user_data: *mut c_void,
    in_aq: AudioQueueRef,
    in_buffer: *mut AudioQueueBuffer,
) {
    if user_data.is_null() || in_buffer.is_null() {
        return;
    }
    // SAFETY: `user_data` is the non-null `Arc::into_raw` pointer of a `SharedState`, which this
    // function's contract keeps valid until `AudioQueueDispose` returns. It is read as a shared
    // reference only, and `SharedState` holds only a `Mutex` and atomics.
    let state = unsafe { &*(user_data as *const SharedState) };
    if state.stopping.load(Ordering::Relaxed) {
        return;
    }
    // SAFETY: `in_buffer` is a valid non-null `AudioQueueBuffer` exclusively owned by this callback until enqueued.
    let buf = unsafe { &mut *in_buffer };
    // The device has played this buffer, so its real samples are no longer pending.
    release_in_flight(&state.in_flight, buf.user_data as usize);
    buf.user_data = ptr::null_mut();
    let cap_samples = (buf.audio_data_bytes_capacity as usize) / 2;
    if cap_samples > 0 && !buf.audio_data.is_null() {
        // SAFETY: CoreAudio allocated `audio_data` with `audio_data_bytes_capacity` writable bytes.
        let out =
            unsafe { std::slice::from_raw_parts_mut(buf.audio_data as *mut i16, cap_samples) };
        let mut real = 0;
        if let Ok(mut q) = state.playback.lock() {
            real = q.fill(out, Instant::now());
        } else {
            out.fill(0);
        }
        state.in_flight.fetch_add(real, Ordering::AcqRel);
        buf.user_data = real as *mut c_void;
        buf.audio_data_byte_size =
            u32::try_from(cap_samples * 2).unwrap_or(buf.audio_data_bytes_capacity);
    }
    // SAFETY: `in_aq` and `in_buffer` are the active queue and buffer delivered to this callback.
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
    /// The `Arc::into_raw` pointer of a second reference to `state`, which the two queues' callbacks
    /// read. It is released once, by `dispose_queue_and_state` in `Drop`, after both queues are
    /// disposed.
    state_ptr: *const SharedState,
}

// SAFETY: The raw pointers are the only fields that are not `Send` already. `in_queue` and
// `out_queue` are opaque `AudioQueueRef` handles, which Audio Queue Services accepts from any
// thread, and only the owner of the `MacOsAudio` uses them (`clear_playback` through `&mut self` and
// `Drop`), so no two threads use one at once. `state_ptr` is the `Arc::into_raw` pointer of a
// `SharedState`, which is `Send` and `Sync` (a `Mutex` and atomics); it is only passed to
// `Arc::from_raw` once, in `Drop`. `MacOsAudio` is not `Sync`.
unsafe impl Send for MacOsAudio {}

/// Dispose the queues that exist, then release the reference to the state that `open` leaked with
/// `Arc::into_raw`.
///
/// Every `Arc::into_raw` in `open` is matched by exactly one call of this function. `open` calls it
/// on each of its failure paths and then returns an error, so no `MacOsAudio` exists and its `Drop`
/// never runs. On success `open` returns a `MacOsAudio`, whose `Drop` calls it once and which no
/// other code calls. The queues are disposed first, synchronously, so the callbacks that read
/// `state_ptr` have returned and cannot start again by the time the reference is released.
fn dispose_queue_and_state(
    in_queue: Option<AudioQueueRef>,
    out_queue: Option<AudioQueueRef>,
    state_ptr: *const SharedState,
) {
    if let Some(q) = out_queue {
        // SAFETY: `q` is a valid `AudioQueueRef` owned by this setup or drop path.
        unsafe {
            let _ = AudioQueueStop(q, 1);
        }
        // SAFETY: `q` is stopped and disposed once.
        unsafe {
            let _ = AudioQueueDispose(q, 1);
        }
    }
    if let Some(q) = in_queue {
        // SAFETY: `q` is a valid `AudioQueueRef` owned by this setup or drop path.
        unsafe {
            let _ = AudioQueueStop(q, 1);
        }
        // SAFETY: `q` is stopped and disposed once.
        unsafe {
            let _ = AudioQueueDispose(q, 1);
        }
    }
    // SAFETY: `state_ptr` came from `Arc::into_raw` in `open` and this function is the only caller
    // that releases it, once per `open` (see above). Both queues have been disposed synchronously,
    // so no callback can dereference `state_ptr` afterwards. A queue that `open` never created is
    // `None` and has no callback.
    let arc = unsafe { Arc::from_raw(state_ptr) };
    drop(arc);
}

fn enqueue_input_buffers(in_queue: AudioQueueRef) -> Result<(), AudioError> {
    for _ in 0..NUM_BUFFERS {
        let mut buf: *mut AudioQueueBuffer = ptr::null_mut();
        // SAFETY: `in_queue` is an open input queue and `buf` is a valid out-pointer.
        let alloc_status = unsafe { AudioQueueAllocateBuffer(in_queue, BUFFER_BYTES, &mut buf) };
        if alloc_status != 0 || buf.is_null() {
            return Err(AudioError::Stream(format!(
                "AudioQueueAllocateBuffer (input) failed with OSStatus {alloc_status}"
            )));
        }
        // SAFETY: `buf` was just allocated for `in_queue`.
        let _ = unsafe { AudioQueueEnqueueBuffer(in_queue, buf, 0, ptr::null()) };
    }
    Ok(())
}

fn enqueue_output_buffers(out_queue: AudioQueueRef) -> Result<(), AudioError> {
    for _ in 0..NUM_BUFFERS {
        let mut buf: *mut AudioQueueBuffer = ptr::null_mut();
        // SAFETY: `out_queue` is an open output queue and `buf` is a valid out-pointer.
        let alloc_status = unsafe { AudioQueueAllocateBuffer(out_queue, BUFFER_BYTES, &mut buf) };
        if alloc_status != 0 || buf.is_null() {
            return Err(AudioError::Stream(format!(
                "AudioQueueAllocateBuffer (output) failed with OSStatus {alloc_status}"
            )));
        }
        // SAFETY: `buf` is non-null and exclusively owned until enqueued.
        let b = unsafe { &mut *buf };
        if !b.audio_data.is_null() {
            // SAFETY: CoreAudio allocated `audio_data` with at least `BUFFER_BYTES` writable bytes.
            unsafe {
                ptr::write_bytes(b.audio_data as *mut u8, 0, BUFFER_BYTES as usize);
            }
        }
        b.audio_data_byte_size = BUFFER_BYTES;
        b.user_data = ptr::null_mut();
        // SAFETY: `buf` was allocated for `out_queue` and initialized with `BUFFER_BYTES` of silence.
        let _ = unsafe { AudioQueueEnqueueBuffer(out_queue, buf, 0, ptr::null()) };
    }
    Ok(())
}

impl MacOsAudio {
    pub(crate) fn open() -> Result<Self, AudioError> {
        let state = Arc::new(SharedState {
            capture: Mutex::new(VecDeque::with_capacity(SAMPLE_RATE as usize)),
            playback: Mutex::new(PlaybackQueue::new()),
            in_flight: AtomicUsize::new(0),
            muted: AtomicBool::new(false),
            stopping: AtomicBool::new(false),
        });
        let state_ptr = Arc::into_raw(Arc::clone(&state));
        let fmt = pcm16_24k_mono_format();

        let mut in_queue: AudioQueueRef = ptr::null_mut();
        // SAFETY: `fmt` and `in_queue` are valid pointers; `state_ptr` stays alive until queue disposal.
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
            dispose_queue_and_state(None, None, state_ptr);
            return Err(AudioError::Stream(format!(
                "AudioQueueNewInput failed with OSStatus {status}"
            )));
        }

        if let Err(err) = enqueue_input_buffers(in_queue) {
            dispose_queue_and_state(Some(in_queue), None, state_ptr);
            return Err(err);
        }

        let mut out_queue: AudioQueueRef = ptr::null_mut();
        // SAFETY: `fmt` and `out_queue` are valid pointers; `state_ptr` stays alive until queue disposal.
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
            dispose_queue_and_state(Some(in_queue), None, state_ptr);
            return Err(AudioError::Stream(format!(
                "AudioQueueNewOutput failed with OSStatus {out_status}"
            )));
        }

        if let Err(err) = enqueue_output_buffers(out_queue) {
            dispose_queue_and_state(Some(in_queue), Some(out_queue), state_ptr);
            return Err(err);
        }

        // SAFETY: `in_queue` is open with buffers enqueued.
        let start_in = unsafe { AudioQueueStart(in_queue, ptr::null()) };
        // SAFETY: `out_queue` is open with buffers enqueued.
        let start_out = unsafe { AudioQueueStart(out_queue, ptr::null()) };
        if start_in != 0 || start_out != 0 {
            dispose_queue_and_state(Some(in_queue), Some(out_queue), state_ptr);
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
        if let Ok(mut q) = self.state.playback.lock() {
            q.push(samples);
        }
    }

    fn clear_playback(&mut self) {
        if let Ok(mut q) = self.state.playback.lock() {
            q.clear();
        }
        // Discard what the device holds. The reset flushes every enqueued buffer; the output
        // callback is the only thing that enqueues a buffer, and it refills each one from the
        // software queue that was just cleared, so the speaker carries on with silence.
        // SAFETY: `out_queue` is an open output queue, reset from a thread that is not its callback.
        // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
        unsafe {
            let _ = AudioQueueReset(self.out_queue);
        }
    }

    fn pending_playback(&self) -> usize {
        let queued = self.state.playback.lock().map_or(0, |q| q.len());
        queued + self.state.in_flight.load(Ordering::Acquire)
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
        // `stopping` makes a callback that is already running return early. Disposing both queues
        // then waits for it, and releases `state_ptr` once. Only a `MacOsAudio` that `open`
        // returned reaches this, and `open` has released `state_ptr` itself on every path that
        // returns an error.
        self.state.stopping.store(true, Ordering::Relaxed);
        dispose_queue_and_state(Some(self.in_queue), Some(self.out_queue), self.state_ptr);
    }
}
