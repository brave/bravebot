//! Linux native audio I/O via runtime `dlopen("libasound.so.2")` ALSA PCM at 24 kHz mono PCM16.
//!
//! Loading `libasound.so.2` dynamically at runtime avoids any build-time `libasound2-dev` or
//! `pkg-config` dependency, keeping Linux cross-builds and minimal CI containers working while
//! supporting ALSA, PipeWire-ALSA, and PulseAudio-ALSA at runtime.
//!
//! The streams are opened on the `default` PCM with `soft_resample` set, so ALSA converts between
//! the device's format and 24 kHz mono PCM16. A result from `snd_pcm_readi` or `snd_pcm_writei`
//! that is an error is read by [`judge`]: a buffer overrun, a suspend or a signal is recovered with
//! `snd_pcm_recover`, and a device that is gone, or that does not recover, ends the stream and is
//! reported through [`AudioIO::failure`].

use crate::audio::{
    AudioDevices, AudioError, AudioIO, MAX_CAPTURE_SAMPLES, SAMPLE_RATE, is_function_pointer_sized,
    record_failure,
};
use crate::devices::alsa_pcm_name;
use crate::playback::PlaybackQueue;
use std::collections::VecDeque;
use std::ffi::{CStr, c_char, c_int, c_uint, c_ulong, c_void};
use std::ptr;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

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
type FnRecover = unsafe extern "C" fn(*mut SndPcmT, c_int, c_int) -> c_int;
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
    recover: FnRecover,
    close: FnClose,
}

/// Look up the symbol `name` in the library `handle` and read its address as a `T`.
///
/// # Safety
///
/// `handle` must be a handle returned by `dlopen` that has not been passed to `dlclose`, and the
/// result must not be used after it is. `T` must be an `unsafe extern "C" fn` pointer type with the
/// signature the library gives `name`. Nothing here can check the signature, so a mismatch is a
/// call through a pointer of the wrong type. A `T` that is not as wide as a function pointer is
/// refused with [`AudioError::Config`] before the symbol is looked up.
unsafe fn load_sym<T>(handle: *mut c_void, name: &CStr) -> Result<T, AudioError> {
    if !is_function_pointer_sized::<T>() {
        return Err(AudioError::Config(format!(
            "ALSA symbol {} is read as a {}-byte type, not a function pointer",
            name.to_string_lossy(),
            std::mem::size_of::<T>()
        )));
    }
    // SAFETY: `handle` is a live `dlopen` handle by this function's contract and `name` is a
    // NUL-terminated C string.
    let ptr = unsafe { libc::dlsym(handle, name.as_ptr()) };
    if ptr.is_null() {
        return Err(AudioError::Config(format!(
            "missing ALSA symbol {}",
            name.to_string_lossy()
        )));
    }
    // SAFETY: `ptr` is the non-null address of the symbol, and `T` is a function pointer type that
    // matches the symbol, by this function's contract. `transmute_copy` reads `size_of::<T>()`
    // bytes from `&ptr`, and the check above made `T` as wide as a function pointer, which is as
    // wide as `ptr`.
    Ok(unsafe { std::mem::transmute_copy(&ptr) })
}

impl AlsaFns {
    fn load(library: &CStr) -> Result<Self, AudioError> {
        // SAFETY: `library` is a NUL-terminated string valid for the call.
        // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
        let handle = unsafe { libc::dlopen(library.as_ptr(), libc::RTLD_LAZY) };
        if handle.is_null() {
            return Err(AudioError::LibraryUnavailable(loader_reason()));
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
        // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
        let prepare = unsafe { load_sym(handle, c"snd_pcm_prepare") }?;
        // SAFETY: Same valid `libasound.so.2` handle and matching C ABI signature.
        // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
        let recover = unsafe { load_sym(handle, c"snd_pcm_recover") }?;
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
            recover,
            close,
        })
    }
}

/// Why the last `dlopen` failed, in the loader's own words.
fn loader_reason() -> String {
    // SAFETY: `dlerror` returns null or a NUL-terminated string that stays valid until the next
    // `dl*` call on this thread, and it is copied before any such call.
    // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
    let message = unsafe { libc::dlerror() };
    if message.is_null() {
        return "dlopen of libasound.so.2 failed".to_string();
    }
    // SAFETY: `message` is non-null and NUL-terminated, as above.
    // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
    unsafe { CStr::from_ptr(message) }
        .to_string_lossy()
        .into_owned()
}

/// How many results in a row `snd_pcm_recover` may fail to repair before a stream counts as lost.
const MAX_RECOVERY_FAILURES: u32 = 10;

/// Consecutive recoveries that did not bring a stream back.
#[derive(Default)]
struct Recovery {
    failed: u32,
}

/// What one result of `snd_pcm_readi` or `snd_pcm_writei` means for the loop.
#[derive(Debug, PartialEq, Eq)]
enum Judged {
    /// This many frames were transferred.
    Frames(usize),
    /// Nothing moved and nothing is wrong: the device buffer is full or empty, or the stream was
    /// recovered. The loop sleeps and asks again.
    Idle,
    /// The stream cannot continue.
    Lost(AudioError),
}

/// The errors a stream comes back from.
fn recoverable(errno: c_int) -> bool {
    matches!(
        errno,
        libc::EAGAIN | libc::EPIPE | libc::ESTRPIPE | libc::EINTR
    )
}

/// Read `result`, the frame count or negated errno a `snd_pcm_*i` call returned for `stream`.
///
/// `recover` is `snd_pcm_recover` for that stream, called with the negated errno when the error
/// is one a stream comes back from: an overrun or underrun (`EPIPE`), a system suspend
/// (`ESTRPIPE`) or a signal (`EINTR`). `EAGAIN` means the non-blocking device has no room or no
/// data yet. Any other error, `ENODEV` when a device is unplugged among them, cannot be repaired
/// by asking again, so it ends the stream at once, as does a recovery that fails
/// [`MAX_RECOVERY_FAILURES`] times in a row.
fn judge(
    stream: &str,
    result: isize,
    recovery: &mut Recovery,
    recover: impl FnOnce(c_int) -> c_int,
) -> Judged {
    if let Ok(count) = usize::try_from(result) {
        if count == 0 {
            return Judged::Idle;
        }
        recovery.failed = 0;
        return Judged::Frames(count);
    }
    let errno = result
        .checked_neg()
        .and_then(|n| c_int::try_from(n).ok())
        .unwrap_or(c_int::MAX);
    let lost = |errno: c_int| {
        Judged::Lost(AudioError::DeviceLost(format!(
            "ALSA {stream} failed: {}",
            std::io::Error::from_raw_os_error(errno)
        )))
    };
    match errno {
        libc::EAGAIN => Judged::Idle,
        libc::EPIPE | libc::ESTRPIPE | libc::EINTR => {
            let recovered = recover(-errno);
            if recovered >= 0 {
                recovery.failed = 0;
                return Judged::Idle;
            }
            recovery.failed += 1;
            let cause = recovered.checked_neg().unwrap_or(c_int::MAX);
            if recovery.failed >= MAX_RECOVERY_FAILURES || !recoverable(cause) {
                lost(cause)
            } else {
                Judged::Idle
            }
        }
        other => lost(other),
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
    playback: Arc<Mutex<PlaybackQueue>>,
    /// Samples the worker holds past the software queue: its current chunk and what the device
    /// has buffered. Updated by the worker on every pass.
    device_pending: Arc<AtomicUsize>,
    /// Set by `clear_playback`; the worker drops the device's buffered audio when it sees it.
    flush: Arc<AtomicBool>,
    muted: Arc<AtomicBool>,
    stop: Arc<AtomicBool>,
    /// Set by the audio thread when a stream is lost, and taken by [`AudioIO::failure`].
    failure: Arc<Mutex<Option<AudioError>>>,
    worker: Option<JoinHandle<()>>,
}

/// The state the ALSA worker thread shares with [`LinuxAudio`].
struct Shared {
    capture: Arc<Mutex<VecDeque<i16>>>,
    playback: Arc<Mutex<PlaybackQueue>>,
    device_pending: Arc<AtomicUsize>,
    flush: Arc<AtomicBool>,
    muted: Arc<AtomicBool>,
    stop: Arc<AtomicBool>,
    failure: Arc<Mutex<Option<AudioError>>>,
}

impl LinuxAudio {
    pub(crate) fn open(devices: &AudioDevices) -> Result<Self, AudioError> {
        let capture_pcm = alsa_pcm_name(devices.input.as_deref())?;
        let playback_pcm = alsa_pcm_name(devices.output.as_deref())?;
        let capture = Arc::new(Mutex::new(VecDeque::with_capacity(SAMPLE_RATE as usize)));
        let playback = Arc::new(Mutex::new(PlaybackQueue::new()));
        let device_pending = Arc::new(AtomicUsize::new(0));
        let flush = Arc::new(AtomicBool::new(false));
        let muted = Arc::new(AtomicBool::new(false));
        let stop = Arc::new(AtomicBool::new(false));
        let failure = Arc::new(Mutex::new(None));

        let (ready_tx, ready_rx) = std::sync::mpsc::channel::<Result<(), AudioError>>();
        let shared = Shared {
            capture: Arc::clone(&capture),
            playback: Arc::clone(&playback),
            device_pending: Arc::clone(&device_pending),
            flush: Arc::clone(&flush),
            muted: Arc::clone(&muted),
            stop: Arc::clone(&stop),
            failure: Arc::clone(&failure),
        };

        let worker = thread::Builder::new()
            .name("bravebot-audio-alsa".to_string())
            .spawn(move || {
                run_alsa_loop(&shared, &ready_tx, &capture_pcm, &playback_pcm);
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
            failure,
            worker: Some(worker),
        })
    }
}

fn open_alsa_streams(
    alsa: &AlsaFns,
    capture_pcm: &CStr,
    playback_pcm: &CStr,
) -> Result<(*mut SndPcmT, *mut SndPcmT), AudioError> {
    let mut cap_pcm: *mut SndPcmT = ptr::null_mut();
    // SAFETY: `cap_pcm` is a valid out-pointer and `capture_pcm` is a NUL-terminated C string.
    let cap_err = unsafe {
        (alsa.open)(
            &mut cap_pcm,
            capture_pcm.as_ptr(),
            SND_PCM_STREAM_CAPTURE,
            SND_PCM_NONBLOCK,
        )
    };
    if cap_err < 0 || cap_pcm.is_null() {
        return Err(refused_open(
            AudioError::NoInputDevice,
            capture_pcm,
            "microphone",
            cap_err,
        ));
    }

    let mut play_pcm: *mut SndPcmT = ptr::null_mut();
    // SAFETY: `play_pcm` is a valid out-pointer and `playback_pcm` is a NUL-terminated C string.
    let play_err = unsafe {
        (alsa.open)(
            &mut play_pcm,
            playback_pcm.as_ptr(),
            SND_PCM_STREAM_PLAYBACK,
            SND_PCM_NONBLOCK,
        )
    };
    if play_err < 0 || play_pcm.is_null() {
        // SAFETY: `cap_pcm` was opened by `snd_pcm_open` above and is not used afterwards.
        unsafe {
            (alsa.close)(cap_pcm);
        }
        return Err(refused_open(
            AudioError::NoOutputDevice,
            playback_pcm,
            "speaker",
            play_err,
        ));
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

/// The error for a PCM that `snd_pcm_open` refused. The default PCM that is missing is a missing
/// device, and a PCM the person named is a refused name that says which and the ALSA code.
fn refused_open(missing: AudioError, pcm: &CStr, what: &str, code: c_int) -> AudioError {
    if pcm == c"default" {
        missing
    } else {
        AudioError::ChosenDevice(format!(
            "ALSA could not open the {what} `{}` (error {code}); `aplay -L` lists the names",
            pcm.to_string_lossy()
        ))
    }
}

#[expect(
    clippy::too_many_lines,
    reason = "one loop over one capture and playback pair"
)]
fn run_alsa_loop(
    shared: &Shared,
    ready_tx: &std::sync::mpsc::Sender<Result<(), AudioError>>,
    capture_pcm: &CStr,
    playback_pcm: &CStr,
) {
    let Shared {
        capture,
        playback,
        device_pending,
        flush,
        muted,
        stop,
        failure,
    } = shared;
    let alsa = match AlsaFns::load(c"libasound.so.2") {
        Ok(fns) => fns,
        Err(err) => {
            drop(ready_tx.send(Err(err)));
            return;
        }
    };
    let (cap_pcm, play_pcm) = match open_alsa_streams(&alsa, capture_pcm, playback_pcm) {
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
    let mut capture_recovery = Recovery::default();
    let mut playback_recovery = Recovery::default();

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
        // SAFETY: `cap_pcm` is an open ALSA capture stream, recovered after an overrun or a suspend.
        // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
        let judged = judge("capture", read_n, &mut capture_recovery, |err| unsafe {
            (alsa.recover)(cap_pcm, err, 1)
        });
        match judged {
            Judged::Frames(count) => {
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
            }
            Judged::Idle => {}
            Judged::Lost(err) => {
                record_failure(failure, err);
                break;
            }
        }

        if out_offset >= out_buf.len() {
            out_buf.clear();
            out_offset = 0;
            if let Ok(mut q) = playback.lock() {
                q.take_into(&mut out_buf, CHUNK_SAMPLES, Instant::now());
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
            // SAFETY: `play_pcm` is an open ALSA playback stream, recovered after an underrun or a suspend.
            // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
            let judged = judge("playback", written, &mut playback_recovery, |err| unsafe {
                (alsa.recover)(play_pcm, err, 1)
            });
            match judged {
                Judged::Frames(count) => {
                    did_work = true;
                    out_offset = (out_offset + count).min(out_buf.len());
                }
                // On -EAGAIN (device buffer full), keep `out_buf[out_offset..]` for the next pass
                // and let the loop sleep instead of spinning or dropping samples.
                Judged::Idle => {}
                Judged::Lost(err) => {
                    record_failure(failure, err);
                    break;
                }
            }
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

    fn failure(&mut self) -> Option<AudioError> {
        self.failure.lock().ok().and_then(|mut held| held.take())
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    /// `/dev/null` cannot contain a library, even on a machine with ALSA installed.
    /// A failed load must not send the person looking for a missing microphone.
    #[test]
    fn a_failed_dlopen_reports_an_unavailable_library() {
        assert!(matches!(
            AlsaFns::load(c"/dev/null/libasound.so.2"),
            Err(AudioError::LibraryUnavailable(_))
        ));
    }

    /// `getpid` is in the process's own symbol table, so no ALSA is needed to look it up.
    fn process_handle() -> *mut c_void {
        // SAFETY: a null name asks for the handle of the running program, which stays valid.
        // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
        unsafe { libc::dlopen(ptr::null(), libc::RTLD_LAZY) }
    }

    /// A symbol read into a type of another width is refused with a configuration error that
    /// names the symbol, and a function pointer type is read.
    ///
    /// Rejects: a `load_sym` with no size check, which copies the address into a `u8` and returns
    /// `Ok`.
    #[test]
    fn a_symbol_is_not_read_into_a_type_that_is_not_a_function_pointer_wide() {
        let handle = process_handle();
        assert!(!handle.is_null());
        // SAFETY: `handle` is the live handle of the running program and `u8` is refused before
        // the symbol is read.
        // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
        let refused = unsafe { load_sym::<u8>(handle, c"getpid") };
        let Err(AudioError::Config(message)) = refused else {
            unreachable!("a one-byte type was accepted: {refused:?}");
        };
        assert!(message.contains("getpid"), "{message}");
        // SAFETY: `handle` is the live handle of the running program and `getpid` is
        // `extern "C" fn() -> c_int`.
        // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
        let read = unsafe { load_sym::<unsafe extern "C" fn() -> c_int>(handle, c"getpid") };
        assert!(read.is_ok());
    }

    fn errno(code: c_int) -> isize {
        -(code as isize)
    }

    /// A device that was unplugged answers `ENODEV` for ever, so asking ALSA to recover it only
    /// repeats the answer. The stream is lost on the first result, without a recovery call, and
    /// the message names the stream and the cause.
    ///
    /// Rejects: a loop that ignores errors other than `EPIPE`, which spins on its sleep and never
    /// reports the device gone.
    #[test]
    fn a_device_that_is_gone_is_lost_at_once_without_asking_alsa_to_recover() {
        let asked = Cell::new(0);
        let mut recovery = Recovery::default();
        let judged = judge("capture", errno(libc::ENODEV), &mut recovery, |_| {
            asked.set(asked.get() + 1);
            0
        });
        let Judged::Lost(AudioError::DeviceLost(message)) = judged else {
            unreachable!("ENODEV was judged as {judged:?}");
        };
        assert!(message.contains("capture"), "{message}");
        assert!(message.contains("No such device"), "{message}");
        assert_eq!(asked.get(), 0);
    }

    /// An overrun, a suspend and a signal are recovered with the error that was reported, and the
    /// loop carries on.
    ///
    /// Rejects: an `ESTRPIPE` that is treated as fatal, or recovered with the wrong error.
    #[test]
    fn an_overrun_a_suspend_and_a_signal_are_recovered_with_the_reported_error() {
        for code in [libc::EPIPE, libc::ESTRPIPE, libc::EINTR] {
            let seen = Cell::new(0);
            let judged = judge("playback", errno(code), &mut Recovery::default(), |err| {
                seen.set(err);
                0
            });
            assert_eq!(judged, Judged::Idle, "errno {code}");
            assert_eq!(seen.get(), -code, "errno {code}");
        }
    }

    /// A full device buffer is retried on the next pass and is not recovered or counted.
    #[test]
    fn a_full_device_buffer_is_retried_without_a_recovery() {
        let asked = Cell::new(false);
        let judged = judge(
            "playback",
            errno(libc::EAGAIN),
            &mut Recovery::default(),
            |_| {
                asked.set(true);
                0
            },
        );
        assert_eq!(judged, Judged::Idle);
        assert!(!asked.get());
    }

    /// A recovery that keeps failing ends the stream on the tenth failure, and not before, so a
    /// stream that cannot come back does not spin for ever and one that is slow to come back is
    /// given a chance.
    ///
    /// Rejects: a loop that recovers without limit, and one that gives up on the first failure.
    #[test]
    fn a_recovery_that_keeps_failing_ends_the_stream_on_the_tenth_failure() {
        let mut recovery = Recovery::default();
        for attempt in 1..MAX_RECOVERY_FAILURES {
            let judged = judge("capture", errno(libc::EPIPE), &mut recovery, |_| {
                -libc::EPIPE
            });
            assert_eq!(judged, Judged::Idle, "failure {attempt}");
        }
        let judged = judge("capture", errno(libc::EPIPE), &mut recovery, |_| {
            -libc::EPIPE
        });
        assert!(matches!(judged, Judged::Lost(_)), "{judged:?}");
    }

    /// A recovery that finds the device gone ends the stream without waiting for ten failures.
    #[test]
    fn a_recovery_that_finds_the_device_gone_ends_the_stream_at_once() {
        let judged = judge(
            "capture",
            errno(libc::EPIPE),
            &mut Recovery::default(),
            |_| -libc::ENODEV,
        );
        assert!(matches!(judged, Judged::Lost(_)), "{judged:?}");
    }

    /// Frames that arrive between failures reset the count, so ten failures spread over a long
    /// session do not end it.
    ///
    /// Rejects: a counter that is never reset.
    #[test]
    fn frames_between_failures_reset_the_count() {
        let mut recovery = Recovery::default();
        for _ in 0..2 {
            for _ in 1..MAX_RECOVERY_FAILURES {
                let judged = judge("capture", errno(libc::EPIPE), &mut recovery, |_| {
                    -libc::EPIPE
                });
                assert_eq!(judged, Judged::Idle);
            }
            assert_eq!(
                judge("capture", 960, &mut recovery, |_| 0),
                Judged::Frames(960)
            );
        }
    }

    /// An error ALSA has no recovery for ends the stream, whichever it is.
    #[test]
    fn an_unrecognised_error_ends_the_stream() {
        let judged = judge(
            "playback",
            errno(libc::EIO),
            &mut Recovery::default(),
            |_| 0,
        );
        assert!(matches!(judged, Judged::Lost(_)), "{judged:?}");
    }

    /// The first failure is the one kept, since a later one is a consequence of it.
    #[test]
    fn the_first_recorded_failure_is_the_one_reported() {
        let slot = Mutex::new(None);
        record_failure(&slot, AudioError::DeviceLost("first".to_string()));
        record_failure(&slot, AudioError::DeviceLost("second".to_string()));
        assert_eq!(
            slot.lock().unwrap().take(),
            Some(AudioError::DeviceLost("first".to_string()))
        );
    }

    /// An open of the default PCM that fails keeps the error of a missing device. An open of a PCM
    /// the person named says which name failed, what it was for and the ALSA code.
    ///
    /// Rejects: an open that blames the default device for a named one, one that drops the name or
    /// the code, and one that reports a missing default as a refused name.
    #[test]
    fn a_failed_open_says_whether_the_default_or_a_named_pcm_was_asked_for() {
        assert_eq!(
            refused_open(AudioError::NoInputDevice, c"default", "microphone", -2),
            AudioError::NoInputDevice
        );
        assert_eq!(
            refused_open(AudioError::NoOutputDevice, c"default", "speaker", -16),
            AudioError::NoOutputDevice
        );
        let AudioError::ChosenDevice(said) = refused_open(
            AudioError::NoInputDevice,
            c"plughw:CARD=USB,DEV=0",
            "microphone",
            -16,
        ) else {
            unreachable!("a named PCM was reported as the default");
        };
        assert!(said.contains("plughw:CARD=USB,DEV=0"), "{said}");
        assert!(said.contains("microphone"), "{said}");
        assert!(said.contains("-16"), "{said}");
    }
}
