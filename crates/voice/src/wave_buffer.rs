//! The decision the Windows wave loop makes about each buffer the driver may hold: whether the
//! driver has returned it, and how many samples a returned capture buffer holds.
//!
//! The loop is in `audio_windows`, which only compiles on Windows. This module has no Windows
//! types, so its tests run on every host.

use std::sync::atomic::{AtomicU32, Ordering};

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
