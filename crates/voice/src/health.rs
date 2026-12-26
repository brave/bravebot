//! Checks that tell a person's audio is not arriving, for a backend whose own API says nothing when
//! a device goes away or the system withholds the microphone.
//!
//! The functions here take the facts they judge (a count of callbacks, a time, the system's status
//! for microphone access) and own no device, so a test on any host runs them.

use crate::audio::AudioError;
use std::time::{Duration, Instant};

/// How long a stream may deliver nothing before it counts as lost. A queue that is running calls
/// back every 40 ms, so three seconds is a stream that is not running, and not a slow one.
pub(crate) const STALL_LIMIT: Duration = Duration::from_secs(3);

/// How often the system is asked whether the microphone is still allowed.
pub(crate) const PERMISSION_POLL: Duration = Duration::from_secs(1);

/// Whether a stream is still delivering, judged from a count that its callback adds one to each
/// time it runs.
#[derive(Debug)]
pub(crate) struct StallWatch {
    what: &'static str,
    seen: u64,
    since: Instant,
    last_checked: Instant,
}

impl StallWatch {
    /// A watch of the stream called `what` ("microphone" or "speaker"), started at `now` with
    /// `beats` callbacks counted so far.
    pub(crate) fn new(what: &'static str, beats: u64, now: Instant) -> Self {
        Self {
            what,
            seen: beats,
            since: now,
            last_checked: now,
        }
    }

    /// Start the wait again from `now`, with `beats` callbacks counted.
    pub(crate) fn restart(&mut self, beats: u64, now: Instant) {
        self.seen = beats;
        self.since = now;
        self.last_checked = now;
    }

    /// The failure of a stream whose count has not moved from `beats` for [`STALL_LIMIT`], at
    /// `now`. A count that moved restarts the wait. So does a gap of the limit or more since the
    /// last check, since the thread that asks was not running either (the Mac was asleep) and the
    /// stream has not had its turn to call back.
    pub(crate) fn check(&mut self, beats: u64, now: Instant) -> Option<AudioError> {
        let gap = now.saturating_duration_since(self.last_checked);
        self.last_checked = now;
        if beats != self.seen || gap >= STALL_LIMIT {
            self.seen = beats;
            self.since = now;
            return None;
        }
        if now.saturating_duration_since(self.since) < STALL_LIMIT {
            return None;
        }
        Some(AudioError::DeviceLost(format!(
            "the {} delivered no audio for {} seconds",
            self.what,
            STALL_LIMIT.as_secs()
        )))
    }
}

/// `AVAuthorizationStatusNotDetermined`: the person has not been asked yet.
const AUTHORIZATION_NOT_DETERMINED: isize = 0;
/// `AVAuthorizationStatusRestricted`: a policy of the system forbids it.
const AUTHORIZATION_RESTRICTED: isize = 1;
/// `AVAuthorizationStatusDenied`: the person said no.
const AUTHORIZATION_DENIED: isize = 2;

/// Read `status`, the `AVAuthorizationStatus` of the microphone, as an error where capture is not
/// allowed.
///
/// A status of "not determined" is not an error: the system asks the person when capture starts,
/// and the answer is read on a later check. A status this code does not know is not an error
/// either, since refusing a microphone the system may allow would end voice for nothing.
pub(crate) fn microphone_access(status: isize) -> Result<(), AudioError> {
    match status {
        AUTHORIZATION_RESTRICTED => Err(AudioError::PermissionDenied(
            "a system policy restricts the microphone on this Mac".to_string(),
        )),
        AUTHORIZATION_DENIED => Err(AudioError::PermissionDenied(
            "turn it on for this terminal under System Settings > Privacy & Security > Microphone"
                .to_string(),
        )),
        AUTHORIZATION_NOT_DETERMINED => Ok(()),
        _ => Ok(()),
    }
}

/// What a running macOS backend checks on each pass of the session.
#[derive(Debug)]
pub(crate) struct DeviceMonitor {
    input: StallWatch,
    output: StallWatch,
    next_permission_check: Instant,
}

impl DeviceMonitor {
    pub(crate) fn new(now: Instant) -> Self {
        Self {
            input: StallWatch::new("microphone", 0, now),
            output: StallWatch::new("speaker", 0, now),
            next_permission_check: now + PERMISSION_POLL,
        }
    }

    /// The failure that ended the device, if one did, given the callbacks counted so far on each
    /// queue. `status` reads the system's microphone status and is called at most once per
    /// [`PERMISSION_POLL`], so a pass of the session does not call into the system each time.
    pub(crate) fn check(
        &mut self,
        input_beats: u64,
        output_beats: u64,
        now: Instant,
        status: impl FnOnce() -> isize,
    ) -> Option<AudioError> {
        if now >= self.next_permission_check {
            self.next_permission_check = now + PERMISSION_POLL;
            let status = status();
            if let Err(error) = microphone_access(status) {
                return Some(error);
            }
            if status == AUTHORIZATION_NOT_DETERMINED {
                // The system's prompt is on screen and the microphone delivers nothing until the
                // person answers it, so the wait for a callback starts again.
                self.input.restart(input_beats, now);
            }
        }
        self.input
            .check(input_beats, now)
            .or_else(|| self.output.check(output_beats, now))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    fn after(start: Instant, millis: u64) -> Instant {
        start + Duration::from_millis(millis)
    }

    /// A stream whose callbacks stopped is lost on the third second and not before, and the
    /// message names the stream, so a person is not told to look at the speaker for a microphone.
    ///
    /// Rejects: a watch that never fails (a dead stream looks like silence), one that fails at
    /// once, and one that does not say which stream.
    #[test]
    fn a_stream_that_stopped_calling_back_is_lost_after_the_limit() {
        let start = Instant::now();
        let mut watch = StallWatch::new("microphone", 5, start);
        assert_eq!(watch.check(5, after(start, 2_999)), None);
        let lost = watch.check(5, after(start, 3_000));
        let Some(AudioError::DeviceLost(message)) = lost else {
            unreachable!("a stalled stream was judged {lost:?}");
        };
        assert!(message.contains("microphone"), "{message}");
        assert!(message.contains("3 seconds"), "{message}");
    }

    /// Each callback restarts the wait, so a stream that keeps calling back is never lost, however
    /// long it runs.
    ///
    /// Rejects: a limit measured from the open and not from the last callback.
    #[test]
    fn a_stream_that_keeps_calling_back_is_never_lost() {
        let start = Instant::now();
        let mut watch = StallWatch::new("speaker", 0, start);
        for beat in 1..=20_u64 {
            assert_eq!(watch.check(beat, after(start, beat * 1_000)), None);
        }
        assert_eq!(watch.check(20, after(start, 22_999)), None);
        assert!(watch.check(20, after(start, 23_000)).is_some());
    }

    /// `AVAuthorizationStatus` values map to the answer the person needs: refused where the person
    /// said no or a policy forbids it, allowed where they have not been asked, and allowed for a
    /// value this code does not know.
    ///
    /// Rejects: a denied status read as allowed (the screen says listening while the microphone
    /// delivers silence), an undetermined status read as denied (voice never gets to ask), and
    /// restricted and denied given the same advice.
    #[test]
    fn a_denied_or_restricted_microphone_is_refused_and_an_unasked_one_is_not() {
        let Err(AudioError::PermissionDenied(denied)) = microphone_access(2) else {
            unreachable!("denied was allowed");
        };
        assert!(denied.contains("System Settings"), "{denied}");
        let Err(AudioError::PermissionDenied(restricted)) = microphone_access(1) else {
            unreachable!("restricted was allowed");
        };
        assert!(restricted.contains("policy"), "{restricted}");
        assert_ne!(denied, restricted);
        assert_eq!(microphone_access(0), Ok(()));
        assert_eq!(microphone_access(3), Ok(()));
        assert_eq!(microphone_access(99), Ok(()));
    }

    /// The refusal says what is not allowed and where to change it, and does not blame hardware.
    ///
    /// Rejects: a refusal reported as a missing device.
    #[test]
    fn a_refused_microphone_is_described_as_not_allowed_and_not_as_missing() {
        let message = microphone_access(2).unwrap_err().to_string();
        assert!(message.contains("not allowed"), "{message}");
        assert!(!message.contains("no default"), "{message}");
    }

    /// The system is asked for the microphone status once a second, and the first answer comes a
    /// second after the open, so the open's own check is the only one before that.
    ///
    /// Rejects: a monitor that reads the status on every pass (a call into the system from the
    /// session loop each few milliseconds), and one that never reads it again after the open.
    #[test]
    fn the_status_is_read_once_a_second() {
        let start = Instant::now();
        let mut monitor = DeviceMonitor::new(start);
        let asked = Cell::new(0);
        let mut pass = |millis: u64| {
            monitor.check(millis, millis, after(start, millis), || {
                asked.set(asked.get() + 1);
                3
            })
        };
        assert_eq!(pass(10), None);
        assert_eq!(pass(999), None);
        assert_eq!(asked.get(), 0);
        assert_eq!(pass(1_000), None);
        assert_eq!(pass(1_500), None);
        assert_eq!(asked.get(), 1);
        assert_eq!(pass(2_000), None);
        assert_eq!(asked.get(), 2);
    }

    /// A person who answers "Don't Allow" to the system's prompt after the open ends voice on the
    /// next check, with the refusal and not a stall.
    ///
    /// Rejects: a monitor that checks permission only at the open, which goes on listening to
    /// silence after a refusal at the prompt.
    #[test]
    fn a_refusal_given_after_the_open_ends_the_session() {
        let start = Instant::now();
        let mut monitor = DeviceMonitor::new(start);
        assert_eq!(monitor.check(1, 1, after(start, 1_000), || 0), None);
        let ended = monitor.check(2, 2, after(start, 2_000), || 2);
        assert!(
            matches!(ended, Some(AudioError::PermissionDenied(_))),
            "{ended:?}"
        );
    }

    /// While the system's prompt for the microphone is unanswered, the microphone delivers nothing
    /// and is not lost. The speaker is judged as always.
    ///
    /// Rejects: a monitor that ends voice three seconds after the open while the person is still
    /// reading the system's prompt.
    #[test]
    fn an_unanswered_microphone_prompt_is_not_a_stalled_microphone() {
        let start = Instant::now();
        let mut monitor = DeviceMonitor::new(start);
        for second in 1..=10_u64 {
            let beats = second;
            assert_eq!(
                monitor.check(0, beats, after(start, second * 1_000), || 0),
                None,
                "second {second}"
            );
        }
        // The person answered "Allow" and the microphone still delivers nothing.
        let mut ended = None;
        for step in 1..=8_u64 {
            let now = after(start, 10_000 + step * 500);
            ended = ended.or(monitor.check(0, 10 + step, now, || 3));
        }
        assert!(
            matches!(ended, Some(AudioError::DeviceLost(_))),
            "{ended:?}"
        );
    }

    /// Either queue stalling ends the device, and the failure names the queue that stalled.
    ///
    /// Rejects: a monitor that watches only the microphone, which keeps the session running when
    /// the speaker is gone, and one that watches only the speaker.
    #[test]
    fn either_queue_stalling_ends_the_device_and_names_it() {
        let start = Instant::now();
        let late = after(start, 3_000);
        let mut speaker_alive = DeviceMonitor::new(start);
        assert_eq!(speaker_alive.check(0, 6, after(start, 1_500), || 3), None);
        let mic = speaker_alive.check(0, 7, late, || 3);
        let Some(AudioError::DeviceLost(message)) = mic else {
            unreachable!("a dead microphone was judged {mic:?}");
        };
        assert!(message.contains("microphone"), "{message}");

        let mut mic_alive = DeviceMonitor::new(start);
        assert_eq!(mic_alive.check(6, 0, after(start, 1_500), || 3), None);
        let speaker = mic_alive.check(7, 0, late, || 3);
        let Some(AudioError::DeviceLost(message)) = speaker else {
            unreachable!("a dead speaker was judged {speaker:?}");
        };
        assert!(message.contains("speaker"), "{message}");
    }
}
