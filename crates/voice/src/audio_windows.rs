//! Windows native audio I/O via Win32 `winmm` (`waveInOpen` / `waveOutOpen`) natively at 24 kHz
//! mono PCM16, with zero external crate dependencies.

use crate::audio::{AudioError, AudioIO, MAX_CAPTURE_SAMPLES, SAMPLE_RATE};
use crate::playback::PlaybackQueue;
use crate::wave_buffer::{is_done, recorded_when_done};
use std::collections::VecDeque;
use std::ffi::c_void;
use std::mem::size_of;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

type MmResult = u32;
type HWaveIn = *mut c_void;
type HWaveOut = *mut c_void;

const MMSYSERR_NOERROR: MmResult = 0;
const WAVE_MAPPER: u32 = u32::MAX;
const WAVE_FORMAT_PCM: u16 = 1;
const BUFFER_SAMPLES: usize = (SAMPLE_RATE as usize) / 25; // 40 ms
const NUM_BUFFERS: usize = 3;

#[repr(C)]
struct WaveFormatEx {
    w_format_tag: u16,
    n_channels: u16,
    n_samples_per_sec: u32,
    n_avg_bytes_per_sec: u32,
    n_block_align: u16,
    w_bits_per_sample: u16,
    cb_size: u16,
}

/// `WAVEHDR`. The driver writes `dwFlags` (and `dwBytesRecorded`) from its own thread while the
/// header is queued, so `dw_flags` is an atomic: `AtomicU32` has the size and alignment of `u32`
/// (checked below), so the layout is the one the driver expects. Nothing else is written by the
/// driver, and nothing is read from a header or its buffer until `dw_flags` shows `WHDR_DONE`.
#[repr(C)]
struct WaveHdr {
    lp_data: *mut i8,
    dw_buffer_length: u32,
    dw_bytes_recorded: u32,
    dw_user: usize,
    dw_flags: AtomicU32,
    dw_loops: u32,
    lp_next: *mut WaveHdr,
    reserved: usize,
}

const _: () = assert!(
    size_of::<AtomicU32>() == size_of::<u32>()
        && std::mem::align_of::<AtomicU32>() == std::mem::align_of::<u32>()
);

/// A header with no flags set and `lp_data` at the start of `buf`.
fn new_header(buf: &mut [i16]) -> WaveHdr {
    WaveHdr {
        lp_data: buf.as_mut_ptr().cast::<i8>(),
        dw_buffer_length: (BUFFER_SAMPLES * 2) as u32,
        dw_bytes_recorded: 0,
        dw_user: 0,
        dw_flags: AtomicU32::new(0),
        dw_loops: 0,
        lp_next: std::ptr::null_mut(),
        reserved: 0,
    }
}

/// Pointers to the headers, taken once. The device calls and the loop go through these and not
/// through a fresh `&mut` to the vector element each time, so no Rust reference to a header exists
/// while the driver may write it.
fn header_ptrs(hdrs: &mut [WaveHdr]) -> Vec<*mut WaveHdr> {
    hdrs.iter_mut().map(std::ptr::from_mut).collect()
}

/// The flags of the header at `hdr`, to read with [`is_done`].
///
/// # Safety
///
/// `hdr` must point to a `WaveHdr` that is alive for `'a`. The reference is to the atomic field
/// alone, so the driver writing the header's flags is not a conflicting access.
unsafe fn flags_of<'a>(hdr: *mut WaveHdr) -> &'a AtomicU32 {
    // SAFETY: `hdr` points to a live header by this function's contract, and the place is an
    // `AtomicU32`, which is read and written through shared references.
    // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
    unsafe { &(*hdr).dw_flags }
}

// SAFETY: Each declaration gives the argument and return types of the function of the same name
// in winmm.dll (`mmeapi.h`): `u32` for `UINT`, `DWORD` and `MMRESULT`, `usize` for `DWORD_PTR`, and
// a raw pointer for each handle and pointer parameter. `WaveFormatEx` and `WaveHdr` are `repr(C)`
// with the fields of `WAVEFORMATEX` and `WAVEHDR` in order. `run_winmm_loop` makes every call and
// states what each one relies on.
#[link(name = "winmm")]
unsafe extern "system" {
    fn waveInOpen(
        phwi: *mut HWaveIn,
        u_device_id: u32,
        pwfx: *const WaveFormatEx,
        dw_callback: usize,
        dw_instance: usize,
        fdw_open: u32,
    ) -> MmResult;
    fn waveInPrepareHeader(hwi: HWaveIn, pwh: *mut WaveHdr, cbwh: u32) -> MmResult;
    fn waveInUnprepareHeader(hwi: HWaveIn, pwh: *mut WaveHdr, cbwh: u32) -> MmResult;
    fn waveInAddBuffer(hwi: HWaveIn, pwh: *mut WaveHdr, cbwh: u32) -> MmResult;
    fn waveInStart(hwi: HWaveIn) -> MmResult;
    fn waveInReset(hwi: HWaveIn) -> MmResult;
    fn waveInClose(hwi: HWaveIn) -> MmResult;

    fn waveOutOpen(
        phwo: *mut HWaveOut,
        u_device_id: u32,
        pwfx: *const WaveFormatEx,
        dw_callback: usize,
        dw_instance: usize,
        fdw_open: u32,
    ) -> MmResult;
    fn waveOutPrepareHeader(hwo: HWaveOut, pwh: *mut WaveHdr, cbwh: u32) -> MmResult;
    fn waveOutUnprepareHeader(hwo: HWaveOut, pwh: *mut WaveHdr, cbwh: u32) -> MmResult;
    fn waveOutWrite(hwo: HWaveOut, pwh: *mut WaveHdr, cbwh: u32) -> MmResult;
    fn waveOutReset(hwo: HWaveOut) -> MmResult;
    fn waveOutClose(hwo: HWaveOut) -> MmResult;
}

fn pcm16_format() -> WaveFormatEx {
    WaveFormatEx {
        w_format_tag: WAVE_FORMAT_PCM,
        n_channels: 1,
        n_samples_per_sec: SAMPLE_RATE,
        n_avg_bytes_per_sec: SAMPLE_RATE * 2,
        n_block_align: 2,
        w_bits_per_sample: 16,
        cb_size: 0,
    }
}

pub(crate) struct WindowsAudio {
    capture: Arc<Mutex<VecDeque<i16>>>,
    playback: Arc<Mutex<PlaybackQueue>>,
    /// Samples of real audio in the output buffers the device holds. Updated by the worker.
    device_pending: Arc<AtomicUsize>,
    /// Set by `clear_playback`; the worker calls `waveOutReset` when it sees it.
    flush: Arc<AtomicBool>,
    muted: Arc<AtomicBool>,
    stop: Arc<AtomicBool>,
    worker: Option<JoinHandle<()>>,
}

/// The state the winmm worker thread shares with [`WindowsAudio`].
struct Shared {
    capture: Arc<Mutex<VecDeque<i16>>>,
    playback: Arc<Mutex<PlaybackQueue>>,
    device_pending: Arc<AtomicUsize>,
    flush: Arc<AtomicBool>,
    muted: Arc<AtomicBool>,
    stop: Arc<AtomicBool>,
}

impl WindowsAudio {
    pub(crate) fn open() -> Result<Self, AudioError> {
        let capture = Arc::new(Mutex::new(VecDeque::with_capacity(SAMPLE_RATE as usize)));
        let playback = Arc::new(Mutex::new(PlaybackQueue::new()));
        let device_pending = Arc::new(AtomicUsize::new(0));
        let flush = Arc::new(AtomicBool::new(false));
        let muted = Arc::new(AtomicBool::new(false));
        let stop = Arc::new(AtomicBool::new(false));

        let (ready_tx, ready_rx) = std::sync::mpsc::channel::<Result<(), AudioError>>();
        let shared = Shared {
            capture: Arc::clone(&capture),
            playback: Arc::clone(&playback),
            device_pending: Arc::clone(&device_pending),
            flush: Arc::clone(&flush),
            muted: Arc::clone(&muted),
            stop: Arc::clone(&stop),
        };

        let worker = thread::Builder::new()
            .name("bravebot-audio-win".to_string())
            .spawn(move || {
                run_winmm_loop(&shared, &ready_tx);
            })
            .map_err(|err| AudioError::Stream(err.to_string()))?;

        ready_rx
            .recv()
            .map_err(|_| AudioError::Stream("audio thread exited prematurely".to_string()))??;

        Ok(Self {
            capture,
            playback,
            device_pending,
            flush,
            muted,
            stop,
            worker: Some(worker),
        })
    }
}

fn run_winmm_loop(shared: &Shared, ready_tx: &std::sync::mpsc::Sender<Result<(), AudioError>>) {
    let Shared {
        capture,
        playback,
        device_pending,
        flush,
        muted,
        stop,
    } = shared;
    let fmt = pcm16_format();
    let hdr_size = size_of::<WaveHdr>() as u32;
    let mut hwi: HWaveIn = std::ptr::null_mut();
    let mut hwo: HWaveOut = std::ptr::null_mut();

    // SAFETY: `hwi` is a valid out-pointer and `fmt` is a valid `WaveFormatEx` for the call, which
    // reads it and keeps no reference to it. The callback and instance are 0 and `fdw_open` is 0,
    // which is `CALLBACK_NULL`, so winmm keeps no callback into this process.
    let in_res = unsafe { waveInOpen(&mut hwi, WAVE_MAPPER, &fmt, 0, 0, 0) };
    if in_res != MMSYSERR_NOERROR || hwi.is_null() {
        let _ = ready_tx.send(Err(AudioError::NoInputDevice));
        return;
    }
    // SAFETY: Same as `waveInOpen` above, with `hwo` as the out-pointer.
    let out_res = unsafe { waveOutOpen(&mut hwo, WAVE_MAPPER, &fmt, 0, 0, 0) };
    if out_res != MMSYSERR_NOERROR || hwo.is_null() {
        // SAFETY: `hwi` is the non-null handle `waveInOpen` returned, no header has been prepared
        // for it, and it is not used after this call.
        unsafe {
            let _ = waveInClose(hwi);
        }
        let _ = ready_tx.send(Err(AudioError::NoOutputDevice));
        return;
    }

    let mut in_bufs: Vec<Vec<i16>> = (0..NUM_BUFFERS)
        .map(|_| vec![0i16; BUFFER_SAMPLES])
        .collect();
    let mut in_hdrs: Vec<WaveHdr> = in_bufs.iter_mut().map(|buf| new_header(buf)).collect();

    let mut out_bufs: Vec<Vec<i16>> = (0..NUM_BUFFERS)
        .map(|_| vec![0i16; BUFFER_SAMPLES])
        .collect();
    let mut out_hdrs: Vec<WaveHdr> = out_bufs.iter_mut().map(|buf| new_header(buf)).collect();

    // From here the headers and buffers are reached only through these pointers and each header's
    // `lp_data`. The vectors are not touched again, so no reference to a header or a buffer exists
    // while the driver may write it. They stay in scope, and are not resized, until the function
    // returns.
    let in_ptrs = header_ptrs(&mut in_hdrs);
    let out_ptrs = header_ptrs(&mut out_hdrs);

    let mut out_real = vec![0_usize; NUM_BUFFERS];
    for &hdr in &in_ptrs {
        // SAFETY: `hwi` is open. `hdr` points to a `WaveHdr` in `in_hdrs`, and its `lp_data` is the
        // start of the matching buffer in `in_bufs`, which holds `dw_buffer_length` bytes. Neither
        // vector is resized, so header and buffer stay where they are until the unprepare calls at
        // the end of this function, and `hdr_size` is the size of `WaveHdr`.
        unsafe {
            let _ = waveInPrepareHeader(hwi, hdr, hdr_size);
            let _ = waveInAddBuffer(hwi, hdr, hdr_size);
        }
    }
    for &hdr in &out_ptrs {
        // SAFETY: `hwo` is open. `hdr` points to a `WaveHdr` in `out_hdrs`, and its `lp_data` is the
        // start of the matching zeroed buffer in `out_bufs`, which holds `dw_buffer_length` bytes.
        // Neither vector is resized, so header and buffer stay where they are until the unprepare
        // calls at the end of this function, and `hdr_size` is the size of `WaveHdr`.
        unsafe {
            let _ = waveOutPrepareHeader(hwo, hdr, hdr_size);
            let _ = waveOutWrite(hwo, hdr, hdr_size);
        }
    }
    // SAFETY: `hwi` is open and has the buffers added above.
    unsafe {
        let _ = waveInStart(hwi);
    }
    let _ = ready_tx.send(Ok(()));

    while !stop.load(Ordering::Relaxed) {
        let mut did_work = false;
        if flush.swap(false, Ordering::AcqRel) {
            // Barge-in: `waveOutReset` stops playback and returns every queued buffer as done,
            // so the loop below refills each from the (cleared) software queue and nothing
            // already handed to the device keeps playing.
            // SAFETY: `hwo` is an open wave-out device handle owned by this thread.
            // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
            unsafe {
                let _ = waveOutReset(hwo);
            }
            out_real.fill(0);
        }
        for &hdr in &in_ptrs {
            // SAFETY: `hdr` is in `in_ptrs`, so it points to a header of `in_hdrs`, which is alive
            // until the function returns.
            // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
            let flags = unsafe { flags_of(hdr) };
            // The closure runs only after `recorded_when_done` has seen `WHDR_DONE` with `Acquire`.
            let recorded = recorded_when_done(
                flags,
                // SAFETY: the driver has returned the header, so it no longer writes it. `hdr` is
                // alive as above, and the read goes through the raw pointer.
                // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
                || unsafe { (*hdr).dw_bytes_recorded },
                BUFFER_SAMPLES,
            );
            if let Some(samples_recorded) = recorded {
                did_work = true;
                if !muted.load(Ordering::Relaxed) && samples_recorded > 0 {
                    // SAFETY: the buffer was seen done above, so the driver no longer writes it and
                    // nothing else holds it. `lp_data` is the start of the `i16` buffer of
                    // `BUFFER_SAMPLES` samples that `new_header` was given, and `samples_recorded`
                    // is at most `BUFFER_SAMPLES`. The slice is dropped before the buffer is added
                    // again below.
                    // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
                    let slice = unsafe {
                        std::slice::from_raw_parts((*hdr).lp_data.cast::<i16>(), samples_recorded)
                    };
                    if let Ok(mut q) = capture.lock() {
                        if q.len() + slice.len() > MAX_CAPTURE_SAMPLES {
                            let drop_n = (q.len() + slice.len())
                                .saturating_sub(MAX_CAPTURE_SAMPLES)
                                .min(q.len());
                            q.drain(..drop_n);
                        }
                        q.extend(slice);
                    }
                }
                // SAFETY: `hwi` is open and `hdr` is a prepared header of `in_hdrs`. The driver
                // reported it done, so it no longer holds the header, and the samples were copied
                // out before the header is added again.
                unsafe {
                    let _ = waveInAddBuffer(hwi, hdr, hdr_size);
                }
            }
        }

        for (idx, &hdr) in out_ptrs.iter().enumerate() {
            // SAFETY: `hdr` is in `out_ptrs`, so it points to a header of `out_hdrs`, which is
            // alive until the function returns.
            // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
            if is_done(unsafe { flags_of(hdr) }) {
                did_work = true;
                // SAFETY: the buffer was seen done above, so the driver no longer holds it. `lp_data`
                // is the start of the `i16` buffer of `BUFFER_SAMPLES` samples that `new_header` was
                // given, and this slice is the only reference to it until the header is written
                // again below.
                // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
                let buf = unsafe {
                    std::slice::from_raw_parts_mut((*hdr).lp_data.cast::<i16>(), BUFFER_SAMPLES)
                };
                let mut real = 0;
                if let Ok(mut q) = playback.lock() {
                    real = q.fill(buf, Instant::now());
                } else {
                    buf.fill(0);
                }
                out_real[idx] = real;
                // SAFETY: `hwo` is open and `hdr` is a prepared header of `out_hdrs`. The driver
                // reported it done, so it no longer holds the header, and its buffer was refilled
                // before the header is written again.
                unsafe {
                    let _ = waveOutWrite(hwo, hdr, hdr_size);
                }
            }
        }
        // What the device has still to play: the real samples of every buffer not yet done.
        let held: usize = out_ptrs
            .iter()
            .zip(&out_real)
            // SAFETY: each pointer is in `out_ptrs`, so it points to a live header of `out_hdrs`.
            // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
            .filter(|(hdr, _)| !is_done(unsafe { flags_of(**hdr) }))
            .map(|(_, real)| *real)
            .sum();
        device_pending.store(held, Ordering::Release);

        if !did_work {
            thread::sleep(Duration::from_millis(5));
        }
    }

    // SAFETY: `hwi` and `hwo` are the handles opened above and are not used after this block.
    // `waveInReset` and `waveOutReset` mark every queued buffer done and return it to this thread,
    // so the driver holds none of the headers when each is unprepared. Headers and buffers stay in
    // scope until the function returns, after the handles are closed.
    unsafe {
        let _ = waveInReset(hwi);
        let _ = waveOutReset(hwo);
        for &hdr in &in_ptrs {
            let _ = waveInUnprepareHeader(hwi, hdr, hdr_size);
        }
        for &hdr in &out_ptrs {
            let _ = waveOutUnprepareHeader(hwo, hdr, hdr_size);
        }
        let _ = waveInClose(hwi);
        let _ = waveOutClose(hwo);
    }
}

impl AudioIO for WindowsAudio {
    fn drain_mic(&mut self, out: &mut Vec<i16>) {
        if let Ok(mut q) = self.capture.lock() {
            out.extend(q.drain(..));
        }
    }

    fn queue_playback(&mut self, samples: &[i16]) {
        if let Ok(mut q) = self.playback.lock() {
            q.push(samples);
        }
    }

    fn clear_playback(&mut self) {
        if let Ok(mut q) = self.playback.lock() {
            q.clear();
        }
        self.device_pending.store(0, Ordering::Release);
        self.flush.store(true, Ordering::Release);
    }

    fn pending_playback(&self) -> usize {
        let queued = self.playback.lock().map_or(0, |q| q.len());
        queued + self.device_pending.load(Ordering::Acquire)
    }

    fn set_muted(&mut self, muted: bool) {
        self.muted.store(muted, Ordering::Relaxed);
        if muted && let Ok(mut q) = self.capture.lock() {
            q.clear();
        }
    }
}

impl Drop for WindowsAudio {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(handle) = self.worker.take() {
            let _ = handle.join();
        }
    }
}
