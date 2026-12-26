//! A fixed-capacity ring of PCM16 samples between two threads, with no lock and no allocation after
//! it is built.
//!
//! The CoreAudio callbacks run on a thread the system owns and gives a deadline. A lock the session
//! thread holds, or an allocation, can make a callback miss it, and the person hears a gap. Each
//! ring has one side that writes ([`SampleRing::push`]) and one side that reads
//! ([`SampleRing::pop_into`]), each from a single thread at a time. Every slot is an atomic, so the
//! code is safe Rust, and the indices order the slots: the writer publishes a slot with a release
//! store of `tail` after storing it, and the reader gives a slot back with a release store of `head`
//! after loading it.
//!
//! The writer can also discard what is queued ([`SampleRing::clear`]), as a barge-in does. It cannot
//! move `head`, which belongs to the reader, so it records where the reader is to skip to
//! (`discard_to`), and the reader applies that before its next read ([`SampleRing::apply_discard`]).
//! Audio pushed after the clear is past that point and is kept.
//!
//! A writer that clears a full ring and pushes over it can overwrite slots the reader is copying at
//! that moment, so the reader may read a few samples of the new audio in place of the old. That is
//! a stretch of audio that was already being discarded, and it is not a memory error, since every
//! slot is an atomic.
//!
//! Indices count samples since the ring was built and are reduced modulo the capacity only to pick
//! a slot, so comparing two of them is a comparison of wrapping distances.

use std::sync::atomic::{AtomicI16, AtomicUsize, Ordering};

/// Whether index `a` is strictly after index `b`, for indices that may have wrapped.
fn after(a: usize, b: usize) -> bool {
    a != b && a.wrapping_sub(b) <= usize::MAX / 2
}

pub(crate) struct SampleRing {
    slots: Box<[AtomicI16]>,
    /// The next index to read. Stored by the reader only.
    head: AtomicUsize,
    /// The next index to write. Stored by the writer only.
    tail: AtomicUsize,
    /// The reader skips to this index before it reads. Stored by the writer only, and never ahead
    /// of `tail`.
    discard_to: AtomicUsize,
}

impl SampleRing {
    /// A ring that holds `capacity` samples. `capacity` is at least one.
    pub(crate) fn new(capacity: usize) -> Self {
        let slots = (0..capacity.max(1)).map(|_| AtomicI16::new(0)).collect();
        Self {
            slots,
            head: AtomicUsize::new(0),
            tail: AtomicUsize::new(0),
            discard_to: AtomicUsize::new(0),
        }
    }

    pub(crate) fn capacity(&self) -> usize {
        self.slots.len()
    }

    /// Where the reader reads next: `head`, or `discard_to` where that is further on.
    fn start(&self) -> usize {
        let head = self.head.load(Ordering::Acquire);
        let discard = self.discard_to.load(Ordering::Acquire);
        if after(discard, head) { discard } else { head }
    }

    /// Samples queued, which the reader has not read and the writer has not discarded.
    pub(crate) fn len(&self) -> usize {
        let start = self.start();
        self.tail
            .load(Ordering::Acquire)
            .wrapping_sub(start)
            .min(self.capacity())
    }

    /// Queue as many of `samples` as fit, in order, and return how many were queued. What does not
    /// fit is not queued, so audio already in the ring is never overwritten. Called from the
    /// writing thread only.
    pub(crate) fn push(&self, samples: &[i16]) -> usize {
        let tail = self.tail.load(Ordering::Relaxed);
        let used = tail.wrapping_sub(self.start()).min(self.capacity());
        let count = samples.len().min(self.capacity() - used);
        for (offset, sample) in samples.iter().take(count).enumerate() {
            let slot = tail.wrapping_add(offset) % self.capacity();
            if let Some(cell) = self.slots.get(slot) {
                cell.store(*sample, Ordering::Relaxed);
            }
        }
        self.tail.store(tail.wrapping_add(count), Ordering::Release);
        count
    }

    /// Queue `samples`, and where they do not all fit, discard what is queued first and queue them
    /// in place of it, keeping the end of `samples` if it is longer than the ring. A microphone
    /// reader that has fallen behind by the whole ring is hearing audio too old to matter, so the
    /// newest audio is what is kept. Called from the writing thread only.
    pub(crate) fn push_newest(&self, samples: &[i16]) {
        if samples.len() > self.capacity() - self.len() {
            self.clear();
        }
        let keep = samples.len().saturating_sub(self.capacity());
        self.push(samples.get(keep..).unwrap_or_default());
    }

    /// Discard everything queued now. Audio pushed afterwards is kept. Called from the writing
    /// thread only.
    pub(crate) fn clear(&self) {
        let tail = self.tail.load(Ordering::Relaxed);
        self.discard_to.store(tail, Ordering::Release);
    }

    /// Skip what [`SampleRing::clear`] discarded. Returns whether anything was skipped. Called from
    /// the reading thread only.
    pub(crate) fn apply_discard(&self) -> bool {
        let head = self.head.load(Ordering::Relaxed);
        let discard = self.discard_to.load(Ordering::Acquire);
        if after(discard, head) {
            self.head.store(discard, Ordering::Release);
            return true;
        }
        false
    }

    /// Read up to `out.len()` queued samples into the front of `out`, oldest first, and return how
    /// many were read. Called from the reading thread only.
    pub(crate) fn pop_into(&self, out: &mut [i16]) -> usize {
        self.apply_discard();
        let head = self.head.load(Ordering::Relaxed);
        let queued = self
            .tail
            .load(Ordering::Acquire)
            .wrapping_sub(head)
            .min(self.capacity());
        let count = queued.min(out.len());
        for (offset, slot) in out.iter_mut().take(count).enumerate() {
            let index = head.wrapping_add(offset) % self.capacity();
            if let Some(cell) = self.slots.get(index) {
                *slot = cell.load(Ordering::Relaxed);
            }
        }
        self.head.store(head.wrapping_add(count), Ordering::Release);
        count
    }

    /// Append everything queued to `out`. Called from the reading thread only, and allocates, so
    /// not from an audio callback.
    pub(crate) fn drain_into(&self, out: &mut Vec<i16>) {
        self.apply_discard();
        let head = self.head.load(Ordering::Relaxed);
        let queued = self
            .tail
            .load(Ordering::Acquire)
            .wrapping_sub(head)
            .min(self.capacity());
        out.reserve(queued);
        for offset in 0..queued {
            let index = head.wrapping_add(offset) % self.capacity();
            if let Some(cell) = self.slots.get(index) {
                out.push(cell.load(Ordering::Relaxed));
            }
        }
        self.head
            .store(head.wrapping_add(queued), Ordering::Release);
    }

    /// Drop everything queued, from the reading thread, which owns `head`.
    pub(crate) fn skip_all(&self) {
        let tail = self.tail.load(Ordering::Acquire);
        self.head.store(tail, Ordering::Release);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::sync::atomic::AtomicBool;
    use std::thread;
    use std::time::{Duration, Instant};

    fn read_all(ring: &SampleRing) -> Vec<i16> {
        let mut out = Vec::new();
        ring.drain_into(&mut out);
        out
    }

    /// Samples come out in the order they went in, across the end of the slots.
    ///
    /// Rejects: a ring that reads from the newest end, and an index that is not reduced by the
    /// capacity, which reads past the slots or repeats one.
    #[test]
    fn samples_come_out_in_order_across_the_end_of_the_slots() {
        let ring = SampleRing::new(5);
        assert_eq!(ring.push(&[1, 2, 3, 4]), 4);
        let mut out = [0; 3];
        assert_eq!(ring.pop_into(&mut out), 3);
        assert_eq!(out, [1, 2, 3]);
        assert_eq!(ring.push(&[5, 6, 7]), 3);
        assert_eq!(ring.len(), 4);
        assert_eq!(read_all(&ring), [4, 5, 6, 7]);
        assert_eq!(ring.len(), 0);
    }

    /// A push that does not fit queues the part that does and keeps what is already queued, so a
    /// long reply keeps its start.
    ///
    /// Rejects: a ring that overwrites its oldest samples, and a push that reports more than it
    /// queued.
    #[test]
    fn a_push_that_does_not_fit_keeps_the_start_and_reports_what_it_queued() {
        let ring = SampleRing::new(4);
        assert_eq!(ring.push(&[1, 2, 3]), 3);
        assert_eq!(ring.push(&[4, 5, 6]), 1);
        assert_eq!(ring.push(&[7]), 0);
        assert_eq!(read_all(&ring), [1, 2, 3, 4]);
    }

    /// A clear discards what was queued when it was called and keeps what is pushed after it,
    /// including when the reader had not yet looked at the ring in between.
    ///
    /// Rejects: a clear that leaves the old audio to play, and a discard that is applied late and
    /// takes the new audio with it.
    #[test]
    fn a_clear_discards_what_was_queued_and_keeps_what_is_pushed_after_it() {
        let ring = SampleRing::new(16);
        ring.push(&[1, 2, 3]);
        ring.clear();
        ring.push(&[8, 9]);
        assert_eq!(ring.len(), 2);
        assert!(ring.apply_discard());
        assert!(!ring.apply_discard(), "the discard applies once");
        assert_eq!(read_all(&ring), [8, 9]);
    }

    /// A writer that finds the ring too full for a push replaces the backlog with the newest audio,
    /// and keeps the end of a push longer than the ring.
    ///
    /// Rejects: a capture ring that stops accepting audio when the reader stalls (the newest
    /// audio is lost and the old is delivered late), and one that keeps the start of a long push.
    #[test]
    fn a_writer_ahead_of_a_stalled_reader_replaces_the_backlog_with_the_newest_audio() {
        let ring = SampleRing::new(4);
        ring.push_newest(&[1, 2, 3]);
        ring.push_newest(&[4]);
        assert_eq!(ring.len(), 4);
        ring.push_newest(&[5, 6]);
        assert_eq!(read_all(&ring), [5, 6]);
        ring.push_newest(&[1, 2, 3, 4, 5, 6]);
        assert_eq!(read_all(&ring), [3, 4, 5, 6]);
    }

    /// A clear makes room: a full ring that is cleared takes a new push in full, which is how a
    /// capture ring keeps the newest audio when the reader has stalled.
    ///
    /// Rejects: a push that counts the discarded samples as still queued and refuses the new audio.
    #[test]
    fn a_clear_makes_room_for_the_next_push() {
        let ring = SampleRing::new(4);
        assert_eq!(ring.push(&[1, 2, 3, 4]), 4);
        assert_eq!(ring.push(&[5]), 0);
        ring.clear();
        assert_eq!(ring.push(&[6, 7]), 2);
        assert_eq!(read_all(&ring), [6, 7]);
    }

    /// A clear of an empty ring skips nothing, so a reader does not reset its pre-roll for it.
    #[test]
    fn a_clear_of_an_empty_ring_skips_nothing() {
        let ring = SampleRing::new(4);
        ring.clear();
        assert!(!ring.apply_discard());
    }

    /// The reader drops what is queued with `skip_all`, and what comes after is read.
    ///
    /// Rejects: a skip that leaves the samples queued, and one that loses the next push.
    #[test]
    fn skipping_all_drops_the_queue_and_keeps_the_next_push() {
        let ring = SampleRing::new(8);
        ring.push(&[1, 2, 3]);
        ring.skip_all();
        assert_eq!(ring.len(), 0);
        ring.push(&[4]);
        assert_eq!(read_all(&ring), [4]);
    }

    /// An index that has wrapped past the end of `usize` still orders correctly.
    ///
    /// Rejects: a comparison of the raw indices, which reads a wrapped `tail` as behind `head`.
    #[test]
    fn indices_that_wrapped_still_order() {
        let ring = SampleRing::new(4);
        for index in [&ring.head, &ring.tail, &ring.discard_to] {
            index.store(usize::MAX - 1, Ordering::Relaxed);
        }
        assert_eq!(ring.push(&[1, 2, 3]), 3);
        assert_eq!(ring.len(), 3);
        ring.clear();
        ring.push(&[4]);
        assert!(ring.apply_discard());
        assert_eq!(read_all(&ring), [4]);
    }

    /// One thread writes while another reads, and every sample arrives once, in order.
    ///
    /// Rejects: a writer that publishes `tail` before the slot is stored, which hands the reader a
    /// stale slot, and a reader that gives a slot back before it has loaded it.
    #[test]
    fn a_writer_and_a_reader_on_two_threads_lose_and_repeat_nothing() {
        const TOTAL: usize = 200_000;
        let limit = Duration::from_secs(10);
        let ring = Arc::new(SampleRing::new(64));
        let stop = Arc::new(AtomicBool::new(false));
        let writer = {
            let ring = Arc::clone(&ring);
            let stop = Arc::clone(&stop);
            thread::spawn(move || {
                let deadline = Instant::now() + limit;
                let mut next = 0usize;
                while next < TOTAL {
                    if stop.load(Ordering::Relaxed) {
                        return;
                    }
                    assert!(
                        Instant::now() < deadline,
                        "the writer stopped at {next} of {TOTAL} samples after {limit:?}"
                    );
                    let end = (next + 7).min(TOTAL);
                    let chunk: Vec<i16> = (next..end)
                        .map(|n| i16::try_from(n % 30_000).unwrap_or(0))
                        .collect();
                    next += ring.push(&chunk);
                    thread::yield_now();
                }
            })
        };
        let deadline = Instant::now() + limit;
        let mut seen = 0usize;
        let mut out = [0i16; 5];
        while seen < TOTAL && Instant::now() < deadline {
            let count = ring.pop_into(&mut out);
            for sample in &out[..count] {
                assert_eq!(*sample, i16::try_from(seen % 30_000).unwrap_or(0), "{seen}");
                seen += 1;
            }
            thread::yield_now();
        }
        stop.store(true, Ordering::Relaxed);
        writer.join().unwrap();
        assert_eq!(
            seen, TOTAL,
            "the reader saw {seen} of {TOTAL} samples after {limit:?}"
        );
        assert_eq!(ring.len(), 0);
    }
}
