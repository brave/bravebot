//! The queue between the session and a native speaker backend.
//!
//! The model sends a reply as a stream of audio chunks, and the network delivers them unevenly. A
//! backend that plays each sample the moment it arrives runs dry between chunks and the person
//! hears gaps. [`PlaybackQueue`] holds back a new stretch of audio until [`PRE_ROLL_SAMPLES`] are
//! queued, so the speaker has that much in hand when it starts, and starts anyway once the first
//! sample has waited [`PRE_ROLL_PATIENCE`], so a reply shorter than the pre-roll is still played.
//! After the speaker has played everything queued, the next audio is held the same way.
//!
//! The queue holds at most [`MAX_PLAYBACK_SAMPLES`]. Audio past that is not queued, so the start
//! of a reply, which is what the person is hearing, is never the part that is lost.

use crate::audio::{MAX_PLAYBACK_SAMPLES, SAMPLE_RATE};
use std::collections::VecDeque;
use std::time::{Duration, Instant};

/// Audio that must be queued before the speaker starts (100 ms at 24 kHz).
pub(crate) const PRE_ROLL_SAMPLES: usize = (SAMPLE_RATE as usize) / 10;

/// How long the first queued sample waits for the pre-roll before the speaker starts without it.
pub(crate) const PRE_ROLL_PATIENCE: Duration = Duration::from_millis(150);

/// Assistant audio waiting for the speaker.
#[derive(Debug, Default)]
pub(crate) struct PlaybackQueue {
    samples: VecDeque<i16>,
    /// The speaker is being fed. False until the pre-roll is met, and again after the queue runs
    /// empty or is cleared.
    started: bool,
    /// When the first sample of the stretch being held back was seen by [`PlaybackQueue::fill`].
    waiting_since: Option<Instant>,
}

impl PlaybackQueue {
    pub(crate) fn new() -> Self {
        Self {
            samples: VecDeque::with_capacity(SAMPLE_RATE as usize),
            started: false,
            waiting_since: None,
        }
    }

    /// Samples queued, whether or not the speaker may take them yet.
    pub(crate) fn len(&self) -> usize {
        self.samples.len()
    }

    /// Queue `samples`, keeping what is already queued. Samples that would take the queue past
    /// [`MAX_PLAYBACK_SAMPLES`] are not queued.
    pub(crate) fn push(&mut self, samples: &[i16]) {
        let room = MAX_PLAYBACK_SAMPLES.saturating_sub(self.samples.len());
        self.samples.extend(&samples[..samples.len().min(room)]);
    }

    /// Discard everything queued. The next audio waits for its pre-roll.
    pub(crate) fn clear(&mut self) {
        self.samples.clear();
        self.started = false;
        self.waiting_since = None;
    }

    /// Append to `out` up to `max` of the queued samples the speaker may have at `now`. Appends
    /// nothing while the pre-roll is being waited for.
    #[cfg(any(test, target_os = "linux"))]
    pub(crate) fn take_into(&mut self, out: &mut Vec<i16>, max: usize, now: Instant) {
        let ready = self.ready(now).min(max);
        out.extend(self.samples.drain(..ready));
    }

    /// Move the queued samples the speaker may have at `now` to the front of `out` and fill the
    /// rest of `out` with silence. Returns how many samples of audio were moved. The Linux backend
    /// writes only audio and uses [`PlaybackQueue::take_into`].
    #[cfg(any(test, target_os = "macos", target_os = "windows"))]
    pub(crate) fn fill(&mut self, out: &mut [i16], now: Instant) -> usize {
        let ready = self.ready(now).min(out.len());
        for (slot, sample) in out.iter_mut().zip(self.samples.drain(..ready)) {
            *slot = sample;
        }
        out[ready..].fill(0);
        ready
    }

    /// How many queued samples the speaker may take at `now`.
    fn ready(&mut self, now: Instant) -> usize {
        if self.samples.is_empty() {
            self.started = false;
            self.waiting_since = None;
            return 0;
        }
        if !self.started {
            let since = *self.waiting_since.get_or_insert(now);
            let waited = now.saturating_duration_since(since);
            if self.samples.len() < PRE_ROLL_SAMPLES && waited < PRE_ROLL_PATIENCE {
                return 0;
            }
            self.started = true;
            self.waiting_since = None;
        }
        self.samples.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CHUNK: usize = 960;

    fn taken(queue: &mut PlaybackQueue, now: Instant) -> usize {
        queue.fill(&mut [0; CHUNK], now)
    }

    /// The ALSA loop passes `CHUNK_SAMPLES` as `max` and writes the chunk to the device in order,
    /// so a chunk that held more than its size would overrun the buffer, and one taken from the
    /// back would play the audio out of order.
    ///
    /// Rejects: a take that ignores `max`, or that takes from the back.
    #[test]
    fn a_worker_chunk_never_holds_more_than_its_size_or_reorders_audio() {
        let start = Instant::now();
        let mut queue = PlaybackQueue::new();
        let audio: Vec<i16> = (0..i16::try_from(PRE_ROLL_SAMPLES).unwrap()).collect();
        queue.push(&audio);
        let mut out = Vec::new();

        queue.take_into(&mut out, 5, start);

        assert_eq!(out, [0, 1, 2, 3, 4]);
        assert_eq!(queue.len(), PRE_ROLL_SAMPLES - 5);
    }

    /// A stretch of audio shorter than the pre-roll is held back until its first sample has waited
    /// the patience, and then played in full.
    ///
    /// Rejects: a queue that hands audio to the speaker at once, which has no jitter buffer, and a
    /// queue that holds a short reply for ever, which never plays it.
    #[test]
    fn audio_shorter_than_the_pre_roll_waits_out_the_patience_and_is_then_played() {
        let start = Instant::now();
        let mut queue = PlaybackQueue::new();
        queue.push(&[5; 100]);

        assert_eq!(taken(&mut queue, start), 0, "played with no pre-roll");
        let almost = start + PRE_ROLL_PATIENCE - Duration::from_millis(1);
        assert_eq!(taken(&mut queue, almost), 0, "played before the patience");
        assert_eq!(taken(&mut queue, start + PRE_ROLL_PATIENCE), 100);
    }

    /// Audio that reaches the pre-roll is played at once, without waiting out the patience.
    ///
    /// Rejects: a queue that always waits the full patience, which adds that delay to every reply.
    #[test]
    fn audio_that_reaches_the_pre_roll_is_played_at_once() {
        let start = Instant::now();
        let mut queue = PlaybackQueue::new();
        queue.push(&[5; PRE_ROLL_SAMPLES - 1]);
        assert_eq!(taken(&mut queue, start), 0);
        queue.push(&[5]);
        assert_eq!(taken(&mut queue, start), CHUNK);
    }

    /// Once the speaker has played everything queued, the next audio is held for its pre-roll
    /// again, so a stall in the network is followed by a short wait and not by a stutter.
    ///
    /// Rejects: a queue that stays started after an underrun.
    #[test]
    fn audio_after_the_queue_ran_dry_waits_for_its_pre_roll() {
        let start = Instant::now();
        let mut queue = PlaybackQueue::new();
        queue.push(&[1; PRE_ROLL_SAMPLES]);
        while taken(&mut queue, start) > 0 {}
        assert_eq!(queue.len(), 0);

        queue.push(&[2; 100]);
        assert_eq!(taken(&mut queue, start), 0, "played with no pre-roll");
    }

    /// A barge-in clears the queue, and the audio of the next reply is held for its pre-roll.
    ///
    /// Rejects: a clear that leaves the queue started.
    #[test]
    fn clearing_the_queue_makes_the_next_audio_wait_for_its_pre_roll() {
        let start = Instant::now();
        let mut queue = PlaybackQueue::new();
        queue.push(&[1; PRE_ROLL_SAMPLES * 2]);
        assert!(taken(&mut queue, start) > 0);

        queue.clear();
        assert_eq!(queue.len(), 0);
        queue.push(&[2; 100]);
        assert_eq!(taken(&mut queue, start), 0, "played with no pre-roll");
    }

    /// The rest of the buffer is silence and the count is only the audio, so the speaker is fed
    /// silence between chunks and the backend does not count silence as audio still to play.
    ///
    /// Rejects: a fill that leaves the old buffer contents in place or counts the padding.
    #[test]
    fn a_short_fill_is_padded_with_silence_and_counts_only_the_audio() {
        let start = Instant::now();
        let mut queue = PlaybackQueue::new();
        queue.push(&[9; PRE_ROLL_SAMPLES]);
        let mut out = vec![7; PRE_ROLL_SAMPLES + 10];

        let real = queue.fill(&mut out, start);

        assert_eq!(real, PRE_ROLL_SAMPLES);
        assert!(out[..real].iter().all(|s| *s == 9));
        assert!(out[real..].iter().all(|s| *s == 0));
    }

    /// A reply that is longer than the queue holds keeps its start. The audio past the cap is not
    /// queued, and nothing already queued is discarded.
    ///
    /// Rejects: a queue that discards its oldest samples to make room, which clips the start of a
    /// long reply.
    #[test]
    fn a_reply_longer_than_the_queue_keeps_its_start() {
        let start = Instant::now();
        let mut queue = PlaybackQueue::new();
        queue.push(&vec![1; MAX_PLAYBACK_SAMPLES - 50]);
        queue.push(&[2; 100]);
        queue.push(&[3; 100]);
        assert_eq!(queue.len(), MAX_PLAYBACK_SAMPLES);

        let mut out = vec![0; MAX_PLAYBACK_SAMPLES];
        assert_eq!(queue.fill(&mut out, start), MAX_PLAYBACK_SAMPLES);
        assert!(out[..MAX_PLAYBACK_SAMPLES - 50].iter().all(|s| *s == 1));
        assert!(out[MAX_PLAYBACK_SAMPLES - 50..].iter().all(|s| *s == 2));
    }

    /// A long spoken reply fits in the queue, so its end is not lost.
    ///
    /// Rejects: a cap under two minutes, which drops the end of a long reply.
    #[test]
    fn the_queue_holds_more_than_a_minute_of_audio() {
        assert!(MAX_PLAYBACK_SAMPLES >= (SAMPLE_RATE as usize) * 60 * 2);
    }
}
