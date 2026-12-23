//! Windows native audio I/O via Win32 `winmm` (`waveInOpen` / `waveOutOpen`) natively at 24 kHz
//! mono PCM16, with zero external crate dependencies.

use crate::audio::{AudioError, AudioIO, MAX_CAPTURE_SAMPLES, SAMPLE_RATE};
use crate::playback::PlaybackQueue;
use std::collections::VecDeque;
use std::ffi::c_void;
use std::mem::size_of;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

type MmResult = u32;
type HWaveIn = *mut c_void;
type HWaveOut = *mut c_void;

const MMSYSERR_NOERROR: MmResult = 0;
const WAVE_MAPPER: u32 = u32::MAX;
const WAVE_FORMAT_PCM: u16 = 1;
const WHDR_DONE: u32 = 0x0000_0001;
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

#[repr(C)]
struct WaveHdr {
    lp_data: *mut i8,
    dw_buffer_length: u32,
    dw_bytes_recorded: u32,
    dw_user: usize,
    dw_flags: u32,
    dw_loops: u32,
    lp_next: *mut WaveHdr,
    reserved: usize,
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
    let mut in_hdrs: Vec<WaveHdr> = in_bufs
        .iter_mut()
        .map(|buf| WaveHdr {
            lp_data: buf.as_mut_ptr() as *mut i8,
            dw_buffer_length: (BUFFER_SAMPLES * 2) as u32,
            dw_bytes_recorded: 0,
            dw_user: 0,
            dw_flags: 0,
            dw_loops: 0,
            lp_next: std::ptr::null_mut(),
            reserved: 0,
        })
        .collect();

    let mut out_bufs: Vec<Vec<i16>> = (0..NUM_BUFFERS)
        .map(|_| vec![0i16; BUFFER_SAMPLES])
        .collect();
    let mut out_hdrs: Vec<WaveHdr> = out_bufs
        .iter_mut()
        .map(|buf| WaveHdr {
            lp_data: buf.as_mut_ptr() as *mut i8,
            dw_buffer_length: (BUFFER_SAMPLES * 2) as u32,
            dw_bytes_recorded: 0,
            dw_user: 0,
            dw_flags: 0,
            dw_loops: 0,
            lp_next: std::ptr::null_mut(),
            reserved: 0,
        })
        .collect();

    let mut out_real = vec![0_usize; NUM_BUFFERS];
    for hdr in &mut in_hdrs {
        // SAFETY: `hwi` is open. `hdr` is a `WaveHdr` in `in_hdrs`, and its `lp_data` is the start of
        // the matching buffer in `in_bufs`, which holds `dw_buffer_length` bytes. Neither vector is
        // resized, so header and buffer stay where they are until the unprepare calls at the end of
        // this function, and `hdr_size` is the size of `WaveHdr`.
        unsafe {
            let _ = waveInPrepareHeader(hwi, hdr, hdr_size);
            let _ = waveInAddBuffer(hwi, hdr, hdr_size);
        }
    }
    for hdr in &mut out_hdrs {
        // SAFETY: `hwo` is open. `hdr` is a `WaveHdr` in `out_hdrs`, and its `lp_data` is the start
        // of the matching zeroed buffer in `out_bufs`, which holds `dw_buffer_length` bytes. Neither
        // vector is resized, so header and buffer stay where they are until the unprepare calls at
        // the end of this function, and `hdr_size` is the size of `WaveHdr`.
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
        for (idx, hdr) in in_hdrs.iter_mut().enumerate() {
            if (hdr.dw_flags & WHDR_DONE) != 0 {
                did_work = true;
                let samples_recorded = (hdr.dw_bytes_recorded as usize) / 2;
                if !muted.load(Ordering::Relaxed) && samples_recorded > 0 {
                    let slice = &in_bufs[idx][..samples_recorded.min(BUFFER_SAMPLES)];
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

        for (idx, hdr) in out_hdrs.iter_mut().enumerate() {
            if (hdr.dw_flags & WHDR_DONE) != 0 {
                did_work = true;
                let mut real = 0;
                if let Ok(mut q) = playback.lock() {
                    real = q.fill(&mut out_bufs[idx], Instant::now());
                } else {
                    out_bufs[idx].fill(0);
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
        let held: usize = out_hdrs
            .iter()
            .zip(&out_real)
            .filter(|(hdr, _)| (hdr.dw_flags & WHDR_DONE) == 0)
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
        for hdr in &mut in_hdrs {
            let _ = waveInUnprepareHeader(hwi, hdr, hdr_size);
        }
        for hdr in &mut out_hdrs {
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
