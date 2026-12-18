//! Linux native audio I/O via runtime `dlopen("libasound.so.2")` ALSA PCM at 24 kHz mono PCM16.
//!
//! Loading `libasound.so.2` dynamically at runtime avoids any build-time `libasound2-dev` or
//! `pkg-config` dependency, keeping Linux cross-builds and minimal CI containers working while
//! supporting ALSA, PipeWire-ALSA, and PulseAudio-ALSA at runtime.

use crate::audio::{AudioError, AudioIO, MAX_CAPTURE_SAMPLES, MAX_PLAYBACK_SAMPLES, SAMPLE_RATE};
use std::collections::VecDeque;
use std::ffi::{CStr, c_char, c_int, c_uint, c_ulong, c_void};
use std::ptr;
use std::sync::atomic::{AtomicBool, Ordering};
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
type FnClose = unsafe extern "C" fn(*mut SndPcmT) -> c_int;

struct AlsaFns {
    handle: *mut c_void,
    open: FnOpen,
    set_params: FnSetParams,
    readi: FnReadi,
    writei: FnWritei,
    prepare: FnPrepare,
    close: FnClose,
}

unsafe fn load_sym<T>(handle: *mut c_void, name: &CStr) -> Result<T, AudioError> {
    let ptr = unsafe { libc::dlsym(handle, name.as_ptr()) };
    if ptr.is_null() {
        return Err(AudioError::Config(format!(
            "missing ALSA symbol {}",
            name.to_string_lossy()
        )));
    }
    Ok(unsafe { std::mem::transmute_copy(&ptr) })
}

impl AlsaFns {
    fn load() -> Result<Self, AudioError> {
        let handle = unsafe { libc::dlopen(c"libasound.so.2".as_ptr(), libc::RTLD_LAZY) };
        if handle.is_null() {
            return Err(AudioError::NoInputDevice);
        }
        let open = unsafe { load_sym(handle, c"snd_pcm_open") }?;
        let set_params = unsafe { load_sym(handle, c"snd_pcm_set_params") }?;
        let readi = unsafe { load_sym(handle, c"snd_pcm_readi") }?;
        let writei = unsafe { load_sym(handle, c"snd_pcm_writei") }?;
        let prepare = unsafe { load_sym(handle, c"snd_pcm_prepare") }?;
        let close = unsafe { load_sym(handle, c"snd_pcm_close") }?;
        Ok(Self {
            handle,
            open,
            set_params,
            readi,
            writei,
            prepare,
            close,
        })
    }
}

impl Drop for AlsaFns {
    fn drop(&mut self) {
        if !self.handle.is_null() {
            unsafe {
                libc::dlclose(self.handle);
            }
        }
    }
}

pub(crate) struct LinuxAudio {
    capture: Arc<Mutex<VecDeque<i16>>>,
    playback: Arc<Mutex<VecDeque<i16>>>,
    muted: Arc<AtomicBool>,
    stop: Arc<AtomicBool>,
    worker: Option<JoinHandle<()>>,
}

impl LinuxAudio {
    pub(crate) fn open() -> Result<Self, AudioError> {
        let capture = Arc::new(Mutex::new(VecDeque::with_capacity(SAMPLE_RATE as usize)));
        let playback = Arc::new(Mutex::new(VecDeque::with_capacity(SAMPLE_RATE as usize)));
        let muted = Arc::new(AtomicBool::new(false));
        let stop = Arc::new(AtomicBool::new(false));

        let (ready_tx, ready_rx) = std::sync::mpsc::channel::<Result<(), AudioError>>();
        let cap = Arc::clone(&capture);
        let play = Arc::clone(&playback);
        let muted_flag = Arc::clone(&muted);
        let stop_flag = Arc::clone(&stop);

        let worker = thread::Builder::new()
            .name("bravebot-audio-alsa".to_string())
            .spawn(move || {
                run_alsa_loop(cap, play, muted_flag, stop_flag, ready_tx);
            })
            .map_err(|err| AudioError::Stream(err.to_string()))?;

        ready_rx
            .recv()
            .map_err(|_| AudioError::Stream("audio thread exited prematurely".to_string()))??;

        Ok(Self {
            capture,
            playback,
            muted,
            stop,
            worker: Some(worker),
        })
    }
}

fn run_alsa_loop(
    capture: Arc<Mutex<VecDeque<i16>>>,
    playback: Arc<Mutex<VecDeque<i16>>>,
    muted: Arc<AtomicBool>,
    stop: Arc<AtomicBool>,
    ready_tx: std::sync::mpsc::Sender<Result<(), AudioError>>,
) {
    let alsa = match AlsaFns::load() {
        Ok(fns) => fns,
        Err(err) => {
            let _ = ready_tx.send(Err(err));
            return;
        }
    };

    let mut cap_pcm: *mut SndPcmT = ptr::null_mut();
    let cap_err = unsafe {
        (alsa.open)(
            &mut cap_pcm,
            c"default".as_ptr(),
            SND_PCM_STREAM_CAPTURE,
            SND_PCM_NONBLOCK,
        )
    };
    if cap_err < 0 || cap_pcm.is_null() {
        let _ = ready_tx.send(Err(AudioError::NoInputDevice));
        return;
    }

    let mut play_pcm: *mut SndPcmT = ptr::null_mut();
    let play_err = unsafe {
        (alsa.open)(
            &mut play_pcm,
            c"default".as_ptr(),
            SND_PCM_STREAM_PLAYBACK,
            SND_PCM_NONBLOCK,
        )
    };
    if play_err < 0 || play_pcm.is_null() {
        unsafe {
            (alsa.close)(cap_pcm);
        }
        let _ = ready_tx.send(Err(AudioError::NoOutputDevice));
        return;
    }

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
        unsafe {
            (alsa.close)(play_pcm);
            (alsa.close)(cap_pcm);
        }
        let _ = ready_tx.send(Err(AudioError::Config(format!(
            "ALSA snd_pcm_set_params failed (cap={cap_cfg}, play={play_cfg})"
        ))));
        return;
    }

    let _ = ready_tx.send(Ok(()));

    let mut in_buf = vec![0i16; CHUNK_SAMPLES];
    let mut out_buf: Vec<i16> = Vec::with_capacity(CHUNK_SAMPLES);
    let mut out_offset: usize = 0;

    while !stop.load(Ordering::Relaxed) {
        let mut did_work = false;
        let read_n = unsafe {
            (alsa.readi)(
                cap_pcm,
                in_buf.as_mut_ptr() as *mut c_void,
                CHUNK_SAMPLES as SndPcmUframesT,
            )
        };
        if read_n > 0 {
            did_work = true;
            if !muted.load(Ordering::Relaxed)
                && let Ok(mut q) = capture.lock()
            {
                let slice = &in_buf[..(read_n as usize).min(CHUNK_SAMPLES)];
                if q.len() + slice.len() > MAX_CAPTURE_SAMPLES {
                    let drop_n = (q.len() + slice.len())
                        .saturating_sub(MAX_CAPTURE_SAMPLES)
                        .min(q.len());
                    q.drain(..drop_n);
                }
                q.extend(slice);
            }
        } else if read_n == -(libc::EPIPE as isize) {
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
            let written = unsafe {
                (alsa.writei)(
                    play_pcm,
                    remaining.as_ptr() as *const c_void,
                    remaining.len() as SndPcmUframesT,
                )
            };
            if written > 0 {
                did_work = true;
                out_offset = (out_offset + (written as usize)).min(out_buf.len());
            } else if written == -(libc::EPIPE as isize) {
                unsafe {
                    let _ = (alsa.prepare)(play_pcm);
                }
            }
            // On -EAGAIN (device buffer full), keep `out_buf[out_offset..]` for the next pass
            // and let the loop sleep instead of spinning or dropping samples.
        }

        if !did_work {
            thread::sleep(Duration::from_millis(5));
        }
    }

    unsafe {
        (alsa.close)(play_pcm);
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
            let _ = handle.join();
        }
    }
}
