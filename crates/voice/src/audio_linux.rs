//! Linux native audio I/O via runtime `dlopen("libasound.so.2")` ALSA PCM at 24 kHz mono PCM16.
//!
//! Loading `libasound.so.2` dynamically at runtime avoids any build-time `libasound2-dev` or
//! `pkg-config` dependency, keeping Linux cross-builds and minimal CI containers working while
//! supporting ALSA, PipeWire-ALSA, and PulseAudio-ALSA at runtime.

use crate::audio::{AudioError, AudioIO, MAX_CAPTURE_SAMPLES, MAX_PLAYBACK_SAMPLES, SAMPLE_RATE};
use std::collections::VecDeque;
use std::ffi::{CStr, c_char, c_int, c_uint, c_ulong, c_void};
use std::ptr;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

type SndPcmT = c_void;
type SndPcmUframesT = c_ulong;
type SndPcmSframesT = isize;

const SND_PCM_STREAM_PLAYBACK: c_int = 0;
const SND_PCM_STREAM_CAPTURE: c_int = 1;
const SND_PCM_FORMAT_S16_LE: c_int = 2;
const SND_PCM_ACCESS_RW_INTERLEAVED: c_int = 3;
const SND_PCM_NONBLOCK: c_int = 0x0001;
const LATENCY_US: c_uint = 50_000;
const CHUNK_SAMPLES: usize = (SAMPLE_RATE as usize) / 25; // 40 ms

type FnOpen = unsafe extern "C" fn(*mut *mut SndPcmT, *const c_char, c_int, c_int) -> c_int;
type FnSetParams =
    unsafe extern "C" fn(*mut SndPcmT, c_int, c_int, c_uint, c_uint, c_int, c_uint) -> c_int;
type FnReadi = unsafe extern "C" fn(*mut SndPcmT, *mut c_void, SndPcmUframesT) -> SndPcmSframesT;
type FnWritei = unsafe extern "C" fn(*mut SndPcmT, *const c_void, SndPcmUframesT) -> SndPcmSframesT;
type FnPrepare = unsafe extern "C" fn(*mut SndPcmT) -> c_int;
type FnDrop = unsafe extern "C" fn(*mut SndPcmT) -> c_int;
type FnDelay = unsafe extern "C" fn(*mut SndPcmT, *mut SndPcmSframesT) -> c_int;
type FnClose = unsafe extern "C" fn(*mut SndPcmT) -> c_int;

struct AlsaFns {
    handle: *mut c_void,
    open: FnOpen,
    set_params: FnSetParams,
    readi: FnReadi,
    writei: FnWritei,
    prepare: FnPrepare,
    drop_pending: FnDrop,
    delay: FnDelay,
    close: FnClose,
}

unsafe fn load_sym<T>(handle: *mut c_void, name: &CStr) -> Result<T, AudioError> {
    // SAFETY: `handle` is a valid `dlopen` handle and `name` is a NUL-terminated C string.
    let ptr = unsafe { libc::dlsym(handle, name.as_ptr()) };
    if ptr.is_null() {
        return Err(AudioError::Config(format!(
            "missing ALSA symbol {}",
            name.to_string_lossy()
        )));
    }
    // SAFETY: POSIX guarantees `dlsym` returns a function pointer convertible to `T` for matching C ABI symbols.
    Ok(unsafe { std::mem::transmute_copy(&ptr) })
}

impl AlsaFns {
    fn load() -> Result<Self, AudioError> {
        // SAFETY: `"libasound.so.2"` is a valid NUL-terminated static C string.
        let handle = unsafe { libc::dlopen(c"libasound.so.2".as_ptr(), libc::RTLD_LAZY) };
        if handle.is_null() {
            return Err(AudioError::NoInputDevice);
        }
        // SAFETY: `handle` is non-null and each symbol matches its `Fn*` C ABI signature in `libasound.so.2`.
        let open = unsafe { load_sym(handle, c"snd_pcm_open") }?;
        // SAFETY: Same valid `libasound.so.2` handle and matching C ABI signature.
        let set_params = unsafe { load_sym(handle, c"snd_pcm_set_params") }?;
        // SAFETY: Same valid `libasound.so.2` handle and matching C ABI signature.
        let readi = unsafe { load_sym(handle, c"snd_pcm_readi") }?;
        // SAFETY: Same valid `libasound.so.2` handle and matching C ABI signature.
        let writei = unsafe { load_sym(handle, c"snd_pcm_writei") }?;
        // SAFETY: Same valid `libasound.so.2` handle and matching C ABI signature.
        let prepare = unsafe { load_sym(handle, c"snd_pcm_prepare") }?;
        // SAFETY: Same valid `libasound.so.2` handle and matching C ABI signature.
        // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
        let drop_pending = unsafe { load_sym(handle, c"snd_pcm_drop") }?;
        // SAFETY: Same valid `libasound.so.2` handle and matching C ABI signature.
        // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
        let delay = unsafe { load_sym(handle, c"snd_pcm_delay") }?;
        // SAFETY: Same valid `libasound.so.2` handle and matching C ABI signature.
        let close = unsafe { load_sym(handle, c"snd_pcm_close") }?;
        Ok(Self {
            handle,
            open,
            set_params,
            readi,
            writei,
            prepare,
            drop_pending,
            delay,
            close,
        })
    }
}

impl Drop for AlsaFns {
    fn drop(&mut self) {
        if !self.handle.is_null() {
            // SAFETY: `self.handle` was returned by `dlopen` and is closed once on drop.
            unsafe {
                libc::dlclose(self.handle);
            }
        }
    }
}

pub(crate) struct LinuxAudio {
    capture: Arc<Mutex<VecDeque<i16>>>,
    playback: Arc<Mutex<VecDeque<i16>>>,
    /// Samples the worker holds past the software queue: its current chunk and what the device
    /// has buffered. Updated by the worker on every pass.
    device_pending: Arc<AtomicUsize>,
    /// Set by `clear_playback`; the worker drops the device's buffered audio when it sees it.
    flush: Arc<AtomicBool>,
    muted: Arc<AtomicBool>,
    stop: Arc<AtomicBool>,
    worker: Option<JoinHandle<()>>,
}

/// The state the ALSA worker thread shares with [`LinuxAudio`].
struct Shared {
    capture: Arc<Mutex<VecDeque<i16>>>,
    playback: Arc<Mutex<VecDeque<i16>>>,
    device_pending: Arc<AtomicUsize>,
    flush: Arc<AtomicBool>,
    muted: Arc<AtomicBool>,
    stop: Arc<AtomicBool>,
}

impl LinuxAudio {
    pub(crate) fn open() -> Result<Self, AudioError> {
        let capture = Arc::new(Mutex::new(VecDeque::with_capacity(SAMPLE_RATE as usize)));
        let playback = Arc::new(Mutex::new(VecDeque::with_capacity(SAMPLE_RATE as usize)));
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
            .name("bravebot-audio-alsa".to_string())
            .spawn(move || {
                run_alsa_loop(&shared, &ready_tx);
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

fn open_alsa_streams(alsa: &AlsaFns) -> Result<(*mut SndPcmT, *mut SndPcmT), AudioError> {
    let mut cap_pcm: *mut SndPcmT = ptr::null_mut();
    // SAFETY: `cap_pcm` is a valid out-pointer and `"default"` is a NUL-terminated C string.
    let cap_err = unsafe {
        (alsa.open)(
            &mut cap_pcm,
            c"default".as_ptr(),
            SND_PCM_STREAM_CAPTURE,
            SND_PCM_NONBLOCK,
        )
    };
    if cap_err < 0 || cap_pcm.is_null() {
        return Err(AudioError::NoInputDevice);
    }

    let mut play_pcm: *mut SndPcmT = ptr::null_mut();
    // SAFETY: `play_pcm` is a valid out-pointer and `"default"` is a NUL-terminated C string.
    let play_err = unsafe {
        (alsa.open)(
            &mut play_pcm,
            c"default".as_ptr(),
            SND_PCM_STREAM_PLAYBACK,
            SND_PCM_NONBLOCK,
        )
    };
    if play_err < 0 || play_pcm.is_null() {
        // SAFETY: `cap_pcm` was opened by `snd_pcm_open` above and is not used afterwards.
        unsafe {
            (alsa.close)(cap_pcm);
        }
        return Err(AudioError::NoOutputDevice);
    }

    // SAFETY: `cap_pcm` is an open ALSA capture stream.
    let cap_cfg = unsafe {
        (alsa.set_params)(
            cap_pcm,
            SND_PCM_FORMAT_S16_LE,
            SND_PCM_ACCESS_RW_INTERLEAVED,
            1,
            SAMPLE_RATE,
            1,
            LATENCY_US,
        )
    };
    // SAFETY: `play_pcm` is an open ALSA playback stream.
    let play_cfg = unsafe {
        (alsa.set_params)(
            play_pcm,
            SND_PCM_FORMAT_S16_LE,
            SND_PCM_ACCESS_RW_INTERLEAVED,
            1,
            SAMPLE_RATE,
            1,
            LATENCY_US,
        )
    };
    if cap_cfg < 0 || play_cfg < 0 {
        // SAFETY: `play_pcm` was opened above and is not used afterwards.
        unsafe {
            (alsa.close)(play_pcm);
        }
        // SAFETY: `cap_pcm` was opened above and is not used afterwards.
        unsafe {
            (alsa.close)(cap_pcm);
        }
        return Err(AudioError::Config(format!(
            "ALSA snd_pcm_set_params failed (cap={cap_cfg}, play={play_cfg})"
        )));
    }
    Ok((cap_pcm, play_pcm))
}

#[expect(
    clippy::too_many_lines,
    reason = "one loop over one capture and playback pair"
)]
fn run_alsa_loop(shared: &Shared, ready_tx: &std::sync::mpsc::Sender<Result<(), AudioError>>) {
    let Shared {
        capture,
        playback,
        device_pending,
        flush,
        muted,
        stop,
    } = shared;
    let alsa = match AlsaFns::load() {
        Ok(fns) => fns,
        Err(err) => {
            drop(ready_tx.send(Err(err)));
            return;
        }
    };
    let (cap_pcm, play_pcm) = match open_alsa_streams(&alsa) {
        Ok(streams) => streams,
        Err(err) => {
            drop(ready_tx.send(Err(err)));
            return;
        }
    };

    drop(ready_tx.send(Ok(())));

    let mut in_buf = vec![0i16; CHUNK_SAMPLES];
    let mut out_buf: Vec<i16> = Vec::with_capacity(CHUNK_SAMPLES);
    let mut out_offset: usize = 0;

    while !stop.load(Ordering::Relaxed) {
        let mut did_work = false;
        if flush.swap(false, Ordering::AcqRel) {
            // Barge-in: drop what the device holds and the chunk being written, so nothing handed
            // to the device keeps playing.
            out_buf.clear();
            out_offset = 0;
            // SAFETY: `play_pcm` is an open ALSA playback stream; `snd_pcm_drop` stops it at once
            // and discards its frames.
            // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
            unsafe {
                let _ = (alsa.drop_pending)(play_pcm);
            }
            // SAFETY: `play_pcm` is the same open stream, and `snd_pcm_prepare` makes it ready for
            // the next write.
            // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
            unsafe {
                let _ = (alsa.prepare)(play_pcm);
            }
        }
        // SAFETY: `cap_pcm` is open and `in_buf` has capacity for `CHUNK_SAMPLES` mono `i16` frames.
        let read_n = unsafe {
            (alsa.readi)(
                cap_pcm,
                in_buf.as_mut_ptr() as *mut c_void,
                CHUNK_SAMPLES as SndPcmUframesT,
            )
        };
        if let Ok(count) = usize::try_from(read_n)
            && count > 0
        {
            did_work = true;
            if !muted.load(Ordering::Relaxed)
                && let Ok(mut q) = capture.lock()
            {
                let slice = &in_buf[..count.min(CHUNK_SAMPLES)];
                if q.len() + slice.len() > MAX_CAPTURE_SAMPLES {
                    let drop_n = (q.len() + slice.len())
                        .saturating_sub(MAX_CAPTURE_SAMPLES)
                        .min(q.len());
                    q.drain(..drop_n);
                }
                q.extend(slice);
            }
        } else if read_n == -(libc::EPIPE as isize) {
            // SAFETY: `cap_pcm` is an open ALSA capture stream recovering from overrun.
            unsafe {
                let _ = (alsa.prepare)(cap_pcm);
            }
        }

        if out_offset >= out_buf.len() {
            out_buf.clear();
            out_offset = 0;
            if let Ok(mut q) = playback.lock() {
                let take = q.len().min(CHUNK_SAMPLES);
                out_buf.extend(q.drain(..take));
            }
        }
        if out_offset < out_buf.len() {
            let remaining = &out_buf[out_offset..];
            // SAFETY: `play_pcm` is open and `remaining` points to `remaining.len()` valid `i16` frames.
            let written = unsafe {
                (alsa.writei)(
                    play_pcm,
                    remaining.as_ptr() as *const c_void,
                    remaining.len() as SndPcmUframesT,
                )
            };
            if let Ok(count) = usize::try_from(written)
                && count > 0
            {
                did_work = true;
                out_offset = (out_offset + count).min(out_buf.len());
            } else if written == -(libc::EPIPE as isize) {
                // SAFETY: `play_pcm` is an open ALSA playback stream recovering from underrun.
                unsafe {
                    let _ = (alsa.prepare)(play_pcm);
                }
            }
            // On -EAGAIN (device buffer full), keep `out_buf[out_offset..]` for the next pass
            // and let the loop sleep instead of spinning or dropping samples.
        }

        let mut delayed: SndPcmSframesT = 0;
        // SAFETY: `play_pcm` is an open ALSA playback stream and `delayed` is a valid out-pointer.
        // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
        let delay_err = unsafe { (alsa.delay)(play_pcm, &mut delayed) };
        let in_device = if delay_err < 0 {
            0
        } else {
            usize::try_from(delayed).unwrap_or(0)
        };
        device_pending.store(
            out_buf.len().saturating_sub(out_offset) + in_device,
            Ordering::Release,
        );

        if !did_work {
            thread::sleep(Duration::from_millis(5));
        }
    }

    // SAFETY: `play_pcm` was opened above and is closed once when the loop exits.
    unsafe {
        (alsa.close)(play_pcm);
    }
    // SAFETY: `cap_pcm` was opened above and is closed once when the loop exits.
    unsafe {
        (alsa.close)(cap_pcm);
    }
}

impl AudioIO for LinuxAudio {
    fn drain_mic(&mut self, out: &mut Vec<i16>) {
        if let Ok(mut q) = self.capture.lock() {
            out.extend(q.drain(..));
        }
    }

    fn queue_playback(&mut self, samples: &[i16]) {
        if samples.is_empty() {
            return;
        }
        if let Ok(mut q) = self.playback.lock() {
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

impl Drop for LinuxAudio {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(handle) = self.worker.take() {
            drop(handle.join());
        }
    }
}
