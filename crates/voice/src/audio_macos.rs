//! macOS native audio I/O via CoreAudio `AudioToolbox` (`AudioQueueNewInput` /
//! `AudioQueueNewOutput`) natively at 24 kHz mono PCM16.
//!
//! The two callbacks run on a thread CoreAudio owns and gives a deadline, so they take no lock and
//! allocate nothing: audio crosses between them and the session thread through two
//! [`SampleRing`]s built at the open, and the pre-roll of the speaker is [`AtomicPreRoll`]. Each
//! callback counts itself in `input_beats` or `output_beats`, and [`MacOsAudio::failure`] reads the
//! counts and the system's microphone status through [`DeviceMonitor`], so a device that went away
//! or a microphone the system withholds ends the session and does not run on a dead stream.

use crate::audio::{
    AudioDevices, AudioError, AudioIO, MAX_CAPTURE_SAMPLES, MAX_PLAYBACK_SAMPLES, SAMPLE_RATE,
};
use crate::devices::{Direction, select};
use crate::health::{DeviceMonitor, microphone_access};
use crate::playback::AtomicPreRoll;
use crate::ring::SampleRing;
use std::ffi::{CString, c_char, c_void};
use std::mem::size_of;
use std::ptr;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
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
    fn AudioQueueSetProperty(
        in_aq: AudioQueueRef,
        in_id: u32,
        in_data: *const c_void,
        in_data_size: u32,
    ) -> OsStatus;
}

type AudioObjectId = u32;

/// `AudioObjectPropertyAddress`.
#[repr(C)]
struct AudioObjectPropertyAddress {
    selector: u32,
    scope: u32,
    element: u32,
}

const K_AUDIO_OBJECT_SYSTEM_OBJECT: AudioObjectId = 1;
const K_AUDIO_HARDWARE_PROPERTY_DEVICES: u32 = 0x6465_7623; // 'dev#'
const K_AUDIO_DEVICE_PROPERTY_STREAMS: u32 = 0x73746D23; // 'stm#'
const K_AUDIO_DEVICE_PROPERTY_DEVICE_UID: u32 = 0x7569_6420; // 'uid '
const K_AUDIO_OBJECT_PROPERTY_NAME: u32 = 0x6C6E_616D; // 'lnam'
const K_AUDIO_OBJECT_PROPERTY_SCOPE_GLOBAL: u32 = 0x676C_6F62; // 'glob'
const K_AUDIO_DEVICE_PROPERTY_SCOPE_INPUT: u32 = 0x696E_7074; // 'inpt'
const K_AUDIO_DEVICE_PROPERTY_SCOPE_OUTPUT: u32 = 0x6F75_7470; // 'outp'
const K_AUDIO_OBJECT_PROPERTY_ELEMENT_MAIN: u32 = 0;
const K_AUDIO_QUEUE_PROPERTY_CURRENT_DEVICE: u32 = 0x6171_6364; // 'aqcd'
const K_CF_STRING_ENCODING_UTF8: u32 = 0x0800_0100;

// SAFETY: Each declaration gives the argument and return types of the function of the same name in
// `CoreAudio/AudioHardware.h` and `CoreFoundation/CFString.h`: `OSStatus` is `i32`, `AudioObjectID`
// and `UInt32` are `u32`, `CFIndex` is `isize`, `Boolean` is `u8`, and the reference types are
// pointers. `AudioObjectPropertyAddress` is `repr(C)` with the fields of the Apple struct in order.
#[link(name = "CoreAudio", kind = "framework")]
unsafe extern "C" {
    fn AudioObjectGetPropertyDataSize(
        in_object_id: AudioObjectId,
        in_address: *const AudioObjectPropertyAddress,
        in_qualifier_data_size: u32,
        in_qualifier_data: *const c_void,
        out_data_size: *mut u32,
    ) -> OsStatus;
    fn AudioObjectGetPropertyData(
        in_object_id: AudioObjectId,
        in_address: *const AudioObjectPropertyAddress,
        in_qualifier_data_size: u32,
        in_qualifier_data: *const c_void,
        io_data_size: *mut u32,
        out_data: *mut c_void,
    ) -> OsStatus;
}

// SAFETY: Each declaration gives the argument and return types of the function of the same name in
// `CoreFoundation/CFString.h`: `Boolean` is `u8`, `CFIndex` is `isize`, `CFStringEncoding` is
// `u32`, and the reference types are pointers.
#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFStringGetCString(
        the_string: CfStringRef,
        buffer: *mut c_char,
        buffer_size: isize,
        encoding: u32,
    ) -> u8;
    fn CFStringCreateWithCString(
        alloc: *const c_void,
        c_str: *const c_char,
        encoding: u32,
    ) -> CfStringRef;
    fn CFRelease(cf: *const c_void);
}

/// One device of the machine that has a stream in the direction asked for.
struct Device {
    name: String,
    uid: String,
}

/// The address of `selector` for the whole device or for its input or output side.
const fn address(selector: u32, scope: u32) -> AudioObjectPropertyAddress {
    AudioObjectPropertyAddress {
        selector,
        scope,
        element: K_AUDIO_OBJECT_PROPERTY_ELEMENT_MAIN,
    }
}

/// The ids of every audio device, or `None` where the system does not answer.
fn all_device_ids() -> Option<Vec<AudioObjectId>> {
    let at = address(
        K_AUDIO_HARDWARE_PROPERTY_DEVICES,
        K_AUDIO_OBJECT_PROPERTY_SCOPE_GLOBAL,
    );
    let mut size: u32 = 0;
    // SAFETY: `at` and `size` are valid for the call, which reads the first and writes the second.
    // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
    let status = unsafe {
        AudioObjectGetPropertyDataSize(K_AUDIO_OBJECT_SYSTEM_OBJECT, &at, 0, ptr::null(), &mut size)
    };
    if status != 0 {
        return None;
    }
    let mut ids = vec![0 as AudioObjectId; size as usize / size_of::<AudioObjectId>()];
    let mut written = u32::try_from(ids.len() * size_of::<AudioObjectId>()).ok()?;
    // SAFETY: `ids` holds `written` bytes, which the call is told, and it writes at most that many.
    // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
    let status = unsafe {
        AudioObjectGetPropertyData(
            K_AUDIO_OBJECT_SYSTEM_OBJECT,
            &at,
            0,
            ptr::null(),
            &mut written,
            ids.as_mut_ptr().cast(),
        )
    };
    if status != 0 {
        return None;
    }
    ids.truncate(written as usize / size_of::<AudioObjectId>());
    Some(ids)
}

/// Whether `id` has a stream in `scope`, which is what makes it a microphone or a speaker.
fn has_streams(id: AudioObjectId, scope: u32) -> bool {
    let at = address(K_AUDIO_DEVICE_PROPERTY_STREAMS, scope);
    let mut size: u32 = 0;
    // SAFETY: `at` and `size` are valid for the call, which reads the first and writes the second.
    // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
    let status = unsafe { AudioObjectGetPropertyDataSize(id, &at, 0, ptr::null(), &mut size) };
    status == 0 && size > 0
}

/// A string property of device `id` (`CFStringRef`, which the caller owns and the call releases).
fn string_property(id: AudioObjectId, selector: u32) -> Option<String> {
    let at = address(selector, K_AUDIO_OBJECT_PROPERTY_SCOPE_GLOBAL);
    let mut string: CfStringRef = ptr::null();
    let mut size = u32::try_from(size_of::<CfStringRef>()).ok()?;
    // SAFETY: `string` is a pointer-sized out-value and `size` says so. A successful call stores a
    // `CFStringRef` this function owns and releases below.
    // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
    let status = unsafe {
        AudioObjectGetPropertyData(
            id,
            &at,
            0,
            ptr::null(),
            &mut size,
            ptr::from_mut(&mut string).cast(),
        )
    };
    if status != 0 || string.is_null() {
        return None;
    }
    let mut buffer = vec![0_u8; 1024];
    // SAFETY: `string` is a live `CFStringRef`, and `buffer` is `buffer.len()` writable bytes. A
    // string that does not fit makes the call return false and is dropped.
    // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
    let copied = unsafe {
        CFStringGetCString(
            string,
            buffer.as_mut_ptr().cast(),
            buffer.len() as isize,
            K_CF_STRING_ENCODING_UTF8,
        )
    };
    // SAFETY: `string` was returned retained by the call above and is not used again.
    // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
    unsafe { CFRelease(string) };
    if copied == 0 {
        return None;
    }
    let end = buffer.iter().position(|&b| b == 0)?;
    String::from_utf8(buffer[..end].to_vec()).ok()
}

/// The devices of the machine that have a stream in `direction`, in the system's order.
fn devices_for(direction: Direction) -> Vec<Device> {
    let scope = match direction {
        Direction::Input => K_AUDIO_DEVICE_PROPERTY_SCOPE_INPUT,
        Direction::Output => K_AUDIO_DEVICE_PROPERTY_SCOPE_OUTPUT,
    };
    all_device_ids()
        .unwrap_or_default()
        .into_iter()
        .filter(|&id| has_streams(id, scope))
        .filter_map(|id| {
            Some(Device {
                name: string_property(id, K_AUDIO_OBJECT_PROPERTY_NAME)?,
                uid: string_property(id, K_AUDIO_DEVICE_PROPERTY_DEVICE_UID)?,
            })
        })
        .collect()
}

/// The UID of the device `wanted` names, or `None` for the system default where nothing is named.
fn chosen_uid(direction: Direction, wanted: Option<&str>) -> Result<Option<CString>, AudioError> {
    let Some(wanted) = wanted.filter(|name| !name.trim().is_empty()) else {
        return Ok(None);
    };
    let devices = devices_for(direction);
    let names: Vec<String> = devices.iter().map(|device| device.name.clone()).collect();
    let at = select(direction, wanted, &names)?;
    CString::new(devices[at].uid.as_str())
        .map(Some)
        .map_err(|_| AudioError::ChosenDevice("the device's identifier is not usable".to_string()))
}

/// Point `queue` at the device with `uid`, which is done before the queue starts.
fn use_device(queue: AudioQueueRef, uid: &CString) -> Result<(), AudioError> {
    let size = u32::try_from(size_of::<CfStringRef>()).map_err(|_| {
        AudioError::ChosenDevice("the device's identifier is not usable".to_string())
    })?;
    let utf8 = K_CF_STRING_ENCODING_UTF8;
    // SAFETY: `uid` is a NUL-terminated string for the call, and a null allocator is the default.
    // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
    let string = unsafe { CFStringCreateWithCString(ptr::null(), uid.as_ptr(), utf8) };
    if string.is_null() {
        return Err(AudioError::ChosenDevice(
            "the device's identifier is not usable".to_string(),
        ));
    }
    // SAFETY: `queue` is an open queue that has not started, and the property takes a `CFStringRef`,
    // which is read through a pointer to the local that holds it, with the size of one.
    // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
    let status = unsafe {
        AudioQueueSetProperty(
            queue,
            K_AUDIO_QUEUE_PROPERTY_CURRENT_DEVICE,
            ptr::from_ref(&string).cast(),
            size,
        )
    };
    // SAFETY: `string` is the non-null string created above and is not used after this call. The
    // property call retained what it needs.
    // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
    unsafe { CFRelease(string) };
    if status == 0 {
        Ok(())
    } else {
        Err(AudioError::ChosenDevice(format!(
            "the system refused the device (OSStatus {status})"
        )))
    }
}

struct SharedState {
    /// Microphone audio, written by the input callback and read by the session thread.
    capture: SampleRing,
    /// Assistant audio, written by the session thread and read by the output callback.
    playback: SampleRing,
    /// The pre-roll of the speaker, advanced by the output callback.
    gate: AtomicPreRoll,
    /// Samples of real audio in the output buffers the device holds. Each buffer's count is kept
    /// in its `user_data` until the device returns it.
    in_flight: AtomicUsize,
    /// Times the input callback ran.
    input_beats: AtomicU64,
    /// Times the output callback ran.
    output_beats: AtomicU64,
    muted: AtomicBool,
    stopping: AtomicBool,
}

impl SharedState {
    /// The state `open` shares with the two callbacks: empty rings, a gate that has not started,
    /// and no beats counted.
    fn new() -> Self {
        Self {
            capture: SampleRing::new(MAX_CAPTURE_SAMPLES),
            playback: SampleRing::new(MAX_PLAYBACK_SAMPLES),
            gate: AtomicPreRoll::new(Instant::now()),
            in_flight: AtomicUsize::new(0),
            input_beats: AtomicU64::new(0),
            output_beats: AtomicU64::new(0),
            muted: AtomicBool::new(false),
            stopping: AtomicBool::new(false),
        }
    }
}

/// Queue `samples` the input callback received, unless capture is muted. A callback counts whether
/// or not it queues, so a muted microphone is not mistaken for a lost one. When the session thread
/// has fallen behind by the whole ring, the newest audio replaces what was waiting.
fn on_input(state: &SharedState, samples: &[i16]) {
    state.input_beats.fetch_add(1, Ordering::Relaxed);
    if !state.muted.load(Ordering::Relaxed) {
        state.capture.push_newest(samples);
    }
}

/// Fill `out`, the buffer the output callback must return, with the audio the speaker may have at
/// `now` and silence after it. Returns how many samples are audio.
fn on_output(state: &SharedState, out: &mut [i16], now: Instant) -> usize {
    state.output_beats.fetch_add(1, Ordering::Relaxed);
    if state.playback.apply_discard() {
        // A barge-in cleared the queue, so the next audio waits for its pre-roll.
        state.gate.reset();
    }
    let ready = state.gate.ready(state.playback.len(), now).min(out.len());
    let real = state.playback.pop_into(&mut out[..ready]);
    out[real..].fill(0);
    real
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
    // reference only, and `SharedState` holds only rings and atomics.
    let state = unsafe { &*(user_data as *const SharedState) };
    if state.stopping.load(Ordering::Relaxed) {
        return;
    }
    // SAFETY: `in_buffer` is a valid non-null `AudioQueueBuffer` provided by CoreAudio for this callback.
    // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
    let buf = unsafe { &*in_buffer };
    let sample_count = (buf.audio_data_byte_size as usize) / 2;
    if sample_count > 0 && !buf.audio_data.is_null() {
        let data = buf.audio_data as *const i16;
        // SAFETY: CoreAudio guarantees `audio_data` holds `audio_data_byte_size` initialized PCM16 bytes.
        // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
        let samples = unsafe { std::slice::from_raw_parts(data, sample_count) };
        on_input(state, samples);
    } else {
        on_input(state, &[]);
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
    // reference only, and `SharedState` holds only rings and atomics.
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
        let real = on_output(state, out, Instant::now());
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
    monitor: DeviceMonitor,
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
// `SharedState`, which is `Send` and `Sync` (rings and atomics); it is only passed to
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

// SAFETY: `AVMediaTypeAudio` is declared as the pointer-sized `NSString *` constant of the same
// name in `AVFoundation/AVMediaFormat.h`. It is only read.
#[link(name = "AVFoundation", kind = "framework")]
unsafe extern "C" {
    /// The `AVMediaType` string of audio (`"soun"`).
    static AVMediaTypeAudio: *const c_void;
}

// SAFETY: `objc_getClass` and `sel_registerName` are declared with the types of the functions of
// the same name in `objc/runtime.h`: each takes a NUL-terminated name and returns a pointer.
// `objc_msgSend` is declared with no signature and is only called through a transmuted pointer.
#[link(name = "objc")]
unsafe extern "C" {
    fn objc_getClass(name: *const c_char) -> *mut c_void;
    fn sel_registerName(name: *const c_char) -> *mut c_void;
    /// Declared without a signature, since each call site needs its own. It is called only through
    /// [`microphone_status`], which gives it the signature of the message it sends.
    fn objc_msgSend();
}

/// The system's `AVAuthorizationStatus` for the microphone: 0 not determined, 1 restricted, 2
/// denied, 3 authorized. A value outside those, which is also what a missing class gives, is read
/// by [`microphone_access`] as allowed. Reading it does not ask the person.
fn microphone_status() -> isize {
    // SAFETY: `AVCaptureDevice` is looked up by name, and a null class is refused before it is used.
    // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
    let class = unsafe { objc_getClass(c"AVCaptureDevice".as_ptr()) };
    if class.is_null() {
        return -1;
    }
    // SAFETY: the argument is a NUL-terminated selector name.
    // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
    let selector = unsafe { sel_registerName(c"authorizationStatusForMediaType:".as_ptr()) };
    // SAFETY: `authorizationStatusForMediaType:` is a class method of `AVCaptureDevice` that takes
    // one object and returns an `NSInteger`, which is `isize`. `objc_msgSend` is called through a
    // pointer of exactly that signature: receiver, selector, one object argument, integer result.
    // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
    let send = unsafe {
        std::mem::transmute::<
            unsafe extern "C" fn(),
            unsafe extern "C" fn(*mut c_void, *mut c_void, *const c_void) -> isize,
        >(objc_msgSend)
    };
    // SAFETY: `class` is non-null and `selector` was registered above. `AVMediaTypeAudio` is a
    // constant of the AVFoundation framework this crate links, and `send` has the signature above.
    // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
    unsafe { send(class, selector, AVMediaTypeAudio) }
}

impl MacOsAudio {
    pub(crate) fn open(devices: &AudioDevices) -> Result<Self, AudioError> {
        // Refused before a queue exists, so a microphone the person or a policy has turned off ends
        // voice here and not after the screen has said "listening" to a stream of silence.
        microphone_access(microphone_status())?;
        // A name that no device has is refused here, before a queue exists, so the default device is
        // never used in place of the one the person asked for.
        let input_uid = chosen_uid(Direction::Input, devices.input.as_deref())?;
        let output_uid = chosen_uid(Direction::Output, devices.output.as_deref())?;
        let state = Arc::new(SharedState::new());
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

        if let Some(uid) = &input_uid
            && let Err(err) = use_device(in_queue, uid)
        {
            dispose_queue_and_state(Some(in_queue), None, state_ptr);
            return Err(err);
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

        if let Some(uid) = &output_uid
            && let Err(err) = use_device(out_queue, uid)
        {
            dispose_queue_and_state(Some(in_queue), Some(out_queue), state_ptr);
            return Err(err);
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
            monitor: DeviceMonitor::new(Instant::now()),
            in_queue,
            out_queue,
            state_ptr,
        })
    }
}

impl AudioIO for MacOsAudio {
    fn drain_mic(&mut self, out: &mut Vec<i16>) {
        self.state.capture.drain_into(out);
    }

    fn queue_playback(&mut self, samples: &[i16]) {
        self.state.playback.push(samples);
    }

    fn clear_playback(&mut self) {
        // The output callback skips what the ring held when this was called, and holds the next
        // audio back for its pre-roll.
        self.state.playback.clear();
        // Discard what the device holds. The reset flushes every enqueued buffer; the output
        // callback is the only thing that enqueues a buffer, and it refills each one from the
        // ring that was just cleared, so the speaker carries on with silence.
        // SAFETY: `out_queue` is an open output queue, reset from a thread that is not its callback.
        // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
        unsafe {
            let _ = AudioQueueReset(self.out_queue);
        }
    }

    fn pending_playback(&self) -> usize {
        self.state.playback.len() + self.state.in_flight.load(Ordering::Acquire)
    }

    fn set_muted(&mut self, muted: bool) {
        self.state.muted.store(muted, Ordering::Relaxed);
        if muted {
            self.state.capture.skip_all();
        }
    }

    fn failure(&mut self) -> Option<AudioError> {
        self.monitor.check(
            self.state.input_beats.load(Ordering::Relaxed),
            self.state.output_beats.load(Ordering::Relaxed),
            Instant::now(),
            microphone_status,
        )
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::playback::PRE_ROLL_SAMPLES;

    const CHUNK: usize = 960;

    /// A callback of a muted microphone queues nothing, and still counts itself, so the health
    /// check sees a microphone that is running and not one that has stopped.
    ///
    /// Rejects: a count made inside the unmuted branch, which stops counting when the person mutes
    /// and ends the session as a lost microphone after three seconds, and a muted callback that
    /// queues the audio.
    #[test]
    fn a_muted_input_callback_queues_nothing_and_still_counts_a_beat() {
        let state = SharedState::new();
        on_input(&state, &[1; 480]);
        assert_eq!(state.capture.len(), 480);
        assert_eq!(state.input_beats.load(Ordering::Relaxed), 1);

        state.capture.skip_all();
        state.muted.store(true, Ordering::Relaxed);
        on_input(&state, &[1; 480]);
        on_input(&state, &[1; 480]);

        assert_eq!(state.capture.len(), 0, "a muted microphone queued audio");
        assert_eq!(
            state.input_beats.load(Ordering::Relaxed),
            3,
            "a muted callback was not counted"
        );
    }

    /// A barge-in clears the playback ring, and the next audio the output callback sees waits for
    /// its pre-roll again, as it did before the first reply started.
    ///
    /// Rejects: an output callback that applies the discard and leaves the gate started, which
    /// plays the first samples of the next reply with no jitter buffer.
    #[test]
    fn audio_queued_after_a_clear_waits_for_its_pre_roll_again() {
        let state = SharedState::new();
        let now = Instant::now();
        state.playback.push(&vec![1; PRE_ROLL_SAMPLES * 2]);
        let mut out = [0; CHUNK];
        assert_eq!(
            on_output(&state, &mut out, now),
            CHUNK,
            "the reply did not start"
        );

        state.playback.clear();
        state.playback.push(&[2; 100]);
        let real = on_output(&state, &mut out, now);

        assert_eq!(real, 0, "played with no pre-roll after a clear");
        assert!(out.iter().all(|s| *s == 0));
        assert_eq!(state.playback.len(), 100, "the new audio was discarded");
        assert_eq!(state.output_beats.load(Ordering::Relaxed), 2);
    }
}
