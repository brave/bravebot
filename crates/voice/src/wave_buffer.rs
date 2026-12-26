//! The decisions the Windows wave loop makes: whether the driver has returned a buffer, how many
//! samples a returned capture buffer holds, and what a failed winmm call means.
//!
//! The loop is in `audio_windows`, which only compiles on Windows. This module has no Windows
//! types, so its tests run on every host.

use crate::audio::AudioError;
use std::sync::atomic::{AtomicU32, Ordering};

/// `MMSYSERR_NOERROR`.
const MMSYSERR_NOERROR: u32 = 0;
const MMSYSERR_BADDEVICEID: u32 = 2;
const MMSYSERR_NOTENABLED: u32 = 3;
const MMSYSERR_ALLOCATED: u32 = 4;
const MMSYSERR_INVALHANDLE: u32 = 5;
const MMSYSERR_NODRIVER: u32 = 6;
const MMSYSERR_NOMEM: u32 = 7;
const MMSYSERR_INVALPARAM: u32 = 11;
const WAVERR_BADFORMAT: u32 = 32;
const WAVERR_STILLPLAYING: u32 = 33;
const WAVERR_UNPREPARED: u32 = 34;

/// The words for an `MMRESULT`, so a person reading the failure is not left with a number alone.
fn mm_words(code: u32) -> &'static str {
    match code {
        MMSYSERR_BADDEVICEID => "the device id is out of range",
        MMSYSERR_NOTENABLED => "the driver is not enabled",
        MMSYSERR_ALLOCATED => "the device is already in use",
        MMSYSERR_INVALHANDLE => "the device handle is no longer valid",
        MMSYSERR_NODRIVER => "there is no driver, the device was removed",
        MMSYSERR_NOMEM => "out of memory",
        MMSYSERR_INVALPARAM => "an invalid parameter",
        WAVERR_BADFORMAT => "the device does not take this audio format",
        WAVERR_STILLPLAYING => "a buffer is still in the queue",
        WAVERR_UNPREPARED => "the buffer is not prepared",
        _ => "unknown error",
    }
}

/// Whether `code` says the device is gone or its handle is dead, so no later call can work.
fn device_is_gone(code: u32) -> bool {
    matches!(
        code,
        MMSYSERR_BADDEVICEID | MMSYSERR_NOTENABLED | MMSYSERR_INVALHANDLE | MMSYSERR_NODRIVER
    )
}

/// The result of the winmm call `call` (`code`) as a value: `Ok` for `MMSYSERR_NOERROR`, the device
/// being lost where the code says the device or its handle is gone, and a stream failure for the
/// other codes. Both name the call and the code, so the failure is not mistaken for silence.
pub(crate) fn mm_check(call: &str, code: u32) -> Result<(), AudioError> {
    if code == MMSYSERR_NOERROR {
        return Ok(());
    }
    let said = format!("{call} failed: {} (MMRESULT {code})", mm_words(code));
    if device_is_gone(code) {
        Err(AudioError::DeviceLost(said))
    } else {
        Err(AudioError::Stream(said))
    }
}

/// The error for a `waveInOpen` or `waveOutOpen` that failed with `code`. With no device chosen the
/// default device could not be opened, which is `missing`. With one chosen the person is told which
/// call failed for it.
pub(crate) fn open_failure(
    missing: AudioError,
    chosen: Option<&str>,
    call: &str,
    code: u32,
) -> AudioError {
    match chosen {
        None => missing,
        Some(name) => AudioError::ChosenDevice(format!(
            "{call} could not open `{name}`: {} (MMRESULT {code})",
            mm_words(code)
        )),
    }
}

/// A device name is held by winmm in 32 UTF-16 units with the NUL, so it is cut at 31. A name a
/// person copied from elsewhere is cut the same way before it is compared, or it would never match
/// the device it was copied from.
pub(crate) fn winmm_name_limit(name: &str) -> String {
    const UNITS: usize = 31;
    let mut kept = String::new();
    let mut used = 0;
    for character in name.chars() {
        used += character.len_utf16();
        if used > UNITS {
            break;
        }
        kept.push(character);
    }
    kept
}

/// `WHDR_DONE`: the driver has finished with the buffer and returned it.
pub(crate) const WHDR_DONE: u32 = 0x0000_0001;

/// Whether the driver has returned the buffer whose `dwFlags` is `flags`.
///
/// The flag is read with `Acquire`, so everything the driver wrote to the buffer and the header
/// before it set the flag is visible to the thread that sees it. A buffer is read or written only
/// after this answers `true`. The other flag bits (`WHDR_PREPARED`, `WHDR_INQUEUE`) are ignored.
pub(crate) fn is_done(flags: &AtomicU32) -> bool {
    flags.load(Ordering::Acquire) & WHDR_DONE != 0
}

/// The number of samples to take from a capture buffer, or `None` while the driver holds it.
///
/// `read_bytes_recorded` reads `dwBytesRecorded`, which the driver writes before it sets
/// `WHDR_DONE`. It is called only after the buffer is seen done, so the field is never read while
/// the driver may still write it. The count is whole samples (a trailing odd byte is dropped) and
/// at most `capacity_samples`, so a header that claims more than the buffer holds cannot make a
/// slice longer than the buffer.
pub(crate) fn recorded_when_done(
    flags: &AtomicU32,
    read_bytes_recorded: impl FnOnce() -> u32,
    capacity_samples: usize,
) -> Option<usize> {
    if !is_done(flags) {
        return None;
    }
    Some(((read_bytes_recorded() as usize) / 2).min(capacity_samples))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    const WHDR_PREPARED: u32 = 0x0000_0002;
    const WHDR_INQUEUE: u32 = 0x0000_0010;

    /// A zero result is success and any other is a failure that names the call and the code, so a
    /// call that failed is never taken for one that worked.
    ///
    /// Rejects: a mapping that treats every code as success (the `let _ =` this replaces), one that
    /// fails on zero, and a message with no call name or code.
    #[test]
    fn a_winmm_result_is_ok_only_for_zero_and_a_failure_names_the_call() {
        assert_eq!(mm_check("waveInAddBuffer", 0), Ok(()));
        for code in [2, 3, 4, 5, 6, 7, 11, 32, 33, 34, 99] {
            let Err(error) = mm_check("waveOutWrite", code) else {
                unreachable!("code {code} was taken for success");
            };
            let said = error.to_string();
            assert!(said.contains("waveOutWrite"), "{said}");
            assert!(said.contains(&format!("MMRESULT {code}")), "{said}");
        }
    }

    /// A removed device or a dead handle is the device being lost, and other failures are a stream
    /// failure, so the session reports both, and the removal is not described as a bad format.
    ///
    /// Rejects: a mapping that gives every failure the same variant, and one that reads a removed
    /// device as a retryable error.
    #[test]
    fn a_removed_device_is_lost_and_other_failures_are_stream_failures() {
        for code in [2, 3, 5, 6] {
            assert!(
                matches!(
                    mm_check("waveInAddBuffer", code),
                    Err(AudioError::DeviceLost(_))
                ),
                "code {code}"
            );
        }
        for code in [4, 7, 11, 32, 33, 34, 99] {
            assert!(
                matches!(
                    mm_check("waveInPrepareHeader", code),
                    Err(AudioError::Stream(_))
                ),
                "code {code}"
            );
        }
    }

    /// An open of the default device that fails keeps the error of a missing device. An open of a
    /// device the person named says which name failed, with the call and the code.
    ///
    /// Rejects: an open that blames the default device for a named one, and one that drops the
    /// name.
    #[test]
    fn a_failed_open_says_whether_the_default_or_a_named_device_was_asked_for() {
        assert_eq!(
            open_failure(AudioError::NoInputDevice, None, "waveInOpen", 2),
            AudioError::NoInputDevice
        );
        let AudioError::ChosenDevice(said) =
            open_failure(AudioError::NoInputDevice, Some("USB Mic"), "waveInOpen", 4)
        else {
            unreachable!("a named device was reported as the default");
        };
        assert!(
            said.contains("USB Mic") && said.contains("waveInOpen"),
            "{said}"
        );
        assert!(said.contains("already in use"), "{said}");
    }

    /// A name is cut at 31 UTF-16 units, the length winmm keeps, and a character is never split.
    ///
    /// Rejects: no cut (a long name never matches), a cut at 32 or 30, a cut by bytes that splits a
    /// character, and a cut counting `char`s where a character takes two units.
    #[test]
    fn a_name_is_cut_where_winmm_cuts_a_device_name() {
        let long = "Microphone Array (Realtek High Definition Audio)";
        let cut = winmm_name_limit(long);
        assert_eq!(cut, "Microphone Array (Realtek High ");
        assert_eq!(cut.encode_utf16().count(), 31);
        assert_eq!(winmm_name_limit("USB Mic"), "USB Mic");
        let astral = "\u{1F3A4}".repeat(20);
        assert_eq!(winmm_name_limit(&astral).encode_utf16().count(), 30);
    }

    /// The driver leaves `WHDR_PREPARED` set on a returned header, so a returned buffer reads as
    /// `PREPARED | DONE`, and a queued one as `PREPARED | INQUEUE`.
    ///
    /// Rejects: a check of `flags != 0`, which takes a prepared buffer the driver still holds as
    /// done, and a check of `flags == WHDR_DONE`, which never takes a buffer the driver returned.
    #[test]
    fn a_buffer_is_done_only_when_the_done_bit_is_set_among_the_other_bits() {
        let done = |bits: u32| is_done(&AtomicU32::new(bits));
        assert!(!done(0));
        assert!(!done(WHDR_PREPARED));
        assert!(!done(WHDR_PREPARED | WHDR_INQUEUE));
        assert!(done(WHDR_DONE));
        assert!(done(WHDR_PREPARED | WHDR_DONE));
    }

    /// A buffer the driver holds is not read. The field the driver writes is read only after the
    /// done flag is seen.
    ///
    /// Rejects: a loop that reads `dwBytesRecorded` before it checks the flag, and one that takes
    /// samples from a buffer that is not done.
    #[test]
    fn a_buffer_the_driver_holds_is_not_read() {
        let reads = Cell::new(0);
        let held = AtomicU32::new(WHDR_PREPARED | WHDR_INQUEUE);
        let taken = recorded_when_done(
            &held,
            || {
                reads.set(reads.get() + 1);
                480
            },
            960,
        );
        assert_eq!(taken, None);
        assert_eq!(reads.get(), 0);
    }

    /// A returned buffer gives whole samples, never more than the buffer holds.
    ///
    /// Rejects: a count in bytes (480 bytes taken as 480 samples), a rounding up of an odd byte
    /// count, and a count past the capacity when the header claims more than was allocated.
    #[test]
    fn a_returned_buffer_gives_whole_samples_within_its_capacity() {
        let done = AtomicU32::new(WHDR_PREPARED | WHDR_DONE);
        assert_eq!(recorded_when_done(&done, || 480, 960), Some(240));
        assert_eq!(recorded_when_done(&done, || 481, 960), Some(240));
        assert_eq!(recorded_when_done(&done, || 0, 960), Some(0));
        assert_eq!(recorded_when_done(&done, || 4_000, 960), Some(960));
        assert_eq!(recorded_when_done(&done, || u32::MAX, 960), Some(960));
    }
}
