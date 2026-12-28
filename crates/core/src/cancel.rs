//! Asking a turn to stop.
//!
//! A turn can spend a long time waiting on a model, and a user who has changed their mind should
//! not have to wait it out. So a turn carries a token it checks between steps, and setting the
//! token asks it to stop at the next check.
//!
//! Cooperative rather than pre-emptive, and deliberately so. Killing a turn mid-effect could
//! leave a file half written, so cancellation happens only at points where nothing is in
//! progress: between rounds, before each tool call, and between the chunks of a streamed reply.
//!
//! A streamed reply is the exception that proves the rule rather than a hole in it. Reading a
//! response body applies nothing and writes nothing, so stopping part way leaves nothing part
//! done, and the reply was going to be discarded whatever happened. Read to the end regardless,
//! stopping a turn took exactly as long as not stopping it, which is the case a person reaches
//! for the key in. A request that is not streamed still runs to completion.
//!
//! The flag only ever goes from unset to set. Reusing a token for a second turn would risk
//! cancelling it before it began, so each turn gets a fresh one.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicUsize, Ordering};

/// A one-way flag asking a turn to stop.
///
/// Cheap to clone: every clone refers to the same flag, which is how the interface signals a turn
/// running on another thread.
#[derive(Debug, Clone, Default)]
pub struct Cancel {
    flag: Arc<AtomicBool>,
    /// The token this one answers to, which is how a request that may be cut short on its own
    /// still stops when the whole turn does.
    parent: Option<Box<Cancel>>,
}

impl Cancel {
    /// A token that has not been cancelled.
    pub fn new() -> Self {
        Self::default()
    }

    /// A token of its own that also reads as cancelled once `self` is.
    ///
    /// Cancelling the child leaves `self` alone. That is what a step that can be stopped without
    /// ending the turn needs: the step holds the child and the turn holds the parent, and a check
    /// of the child answers for both while a check of the parent answers for the turn alone.
    #[must_use]
    pub fn within(&self) -> Self {
        Self {
            flag: Arc::default(),
            parent: Some(Box::new(self.clone())),
        }
    }

    /// Ask the turn to stop at its next check.
    ///
    /// Safe to call more than once, and from any thread. `Release` pairs with the `Acquire` in
    /// [`Cancel::is_cancelled`] so a turn that sees the flag also sees everything written before
    /// it was set.
    pub fn cancel(&self) {
        self.flag.store(true, Ordering::Release);
    }

    /// Whether a stop has been requested, of this token or of the one it answers to.
    pub fn is_cancelled(&self) -> bool {
        self.flag.load(Ordering::Acquire)
            || self
                .parent
                .as_ref()
                .is_some_and(|parent| parent.is_cancelled())
    }

    /// Whether this token was cancelled itself, whatever its parent says.
    ///
    /// What tells a step that was cut short from a turn that was stopped, once both read as
    /// cancelled.
    pub fn was_cancelled_itself(&self) -> bool {
        self.flag.load(Ordering::Acquire)
    }
}

/// A one-way flag asking a waited-for command to go on running in the background.
///
/// The same shape as [`Cancel`], for the same reason: the person presses the key on the interface
/// thread and the run reading it is on the turn's. Each run gets a fresh one, so a press meant for
/// one command can never reach the next.
#[derive(Debug, Clone, Default)]
pub struct Handoff {
    flag: Arc<AtomicBool>,
}

impl Handoff {
    /// A token nobody has pressed.
    pub fn new() -> Self {
        Self::default()
    }

    /// Ask the run to stop waiting and keep the command as a job.
    pub fn request(&self) {
        self.flag.store(true, Ordering::Release);
    }

    /// Whether the move has been asked for.
    pub fn is_requested(&self) -> bool {
        self.flag.load(Ordering::Acquire)
    }
}

/// A one-way flag asking one background job to stop.
///
/// The same shape as [`Handoff`]: the person asks on the interface thread, and the turn holding the
/// job reads it on its own and stops the job itself. Each job gets a fresh one, so asking about one
/// job reaches no other.
///
/// Equal only to its own clones, because what two handles have to agree on is which job they reach.
#[derive(Debug, Clone, Default)]
pub struct JobStop {
    flag: Arc<AtomicBool>,
}

impl JobStop {
    /// A token nobody has asked with.
    pub fn new() -> Self {
        Self::default()
    }

    /// Ask the turn to stop the job at its next step.
    pub fn request(&self) {
        self.flag.store(true, Ordering::Release);
    }

    /// Whether the stop has been asked for.
    pub fn is_requested(&self) -> bool {
        self.flag.load(Ordering::Acquire)
    }
}

impl PartialEq for JobStop {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.flag, &other.flag)
    }
}

impl Eq for JobStop {}

/// A one-way flag asking one delegate to stop, leaving the turn and every other delegate going.
///
/// The same shape as [`JobStop`]: the person asks on the interface thread, and the delegate reads
/// it at its own next round. Each delegate gets a fresh one, so asking about one reaches no other.
///
/// It also records whether the delegate acted on the ask. A press that arrives after the delegate
/// has answered changes nothing about how it ended, and the sentence the turn is told about the
/// delegate has to say what happened and not what was asked.
///
/// Equal only to its own clones, because what two handles have to agree on is which delegate they
/// reach.
#[derive(Debug, Clone, Default)]
pub struct DelegateStop {
    /// Who asked first: [`NOBODY`], [`THE_PERSON`] or [`THE_PLANNER`] (DELEGATE-67). One value,
    /// so a delegate that reads the ask reads whose it was with it.
    asked: Arc<AtomicU8>,
    honoured: Arc<AtomicBool>,
    guidance: Arc<std::sync::Mutex<GuidanceInbox>>,
    progress: Arc<Progress>,
}

const NOBODY: u8 = 0;
const THE_PERSON: u8 = 1;
const THE_PLANNER: u8 = 2;

/// The counts the driver keeps of one running delegate, written by the delegate's own turn and read
/// by the turn that started it (DELEGATE-67).
///
/// Every field is a count, a clock reading or one of the driver's own tool names. None is a byte a
/// delegate read or wrote, so the planner that is shown them is shown nothing a delegate chose
/// beyond how far it has got.
#[derive(Debug)]
struct Progress {
    started: std::time::Instant,
    rounds: AtomicUsize,
    commands: AtomicUsize,
    writes: AtomicUsize,
    tool: std::sync::Mutex<Option<&'static str>>,
}

impl Default for Progress {
    fn default() -> Self {
        Self {
            started: std::time::Instant::now(),
            rounds: AtomicUsize::new(0),
            commands: AtomicUsize::new(0),
            writes: AtomicUsize::new(0),
            tool: std::sync::Mutex::new(None),
        }
    }
}

/// How far a running delegate has got, as the driver counted it (DELEGATE-67).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DelegateProgress {
    /// How long it has run, on the monotonic clock.
    pub running: std::time::Duration,
    /// The rounds of tool calls it has begun, the figure its round limit counts.
    pub rounds: usize,
    /// The calls that ran a program.
    pub commands: usize,
    /// The calls that changed a file.
    pub writes: usize,
    /// The built-in tool a call is inside right now, where one is.
    pub tool: Option<&'static str>,
}

/// Text entered one key at a time. No attachment, reference or routing fields.
#[derive(Default, Clone)]
pub struct GuidanceLine(Vec<char>);

impl GuidanceLine {
    /// Refuse another key once the draft holds 4,000 characters.
    pub fn type_char(&mut self, key: char) -> bool {
        if self.0.len() >= 4_000 {
            return false;
        }
        self.0.push(key);
        true
    }

    pub fn backspace(&mut self) {
        self.0.pop();
    }

    pub fn characters(&self) -> usize {
        self.0.len()
    }

    pub fn text(&self) -> String {
        self.0.iter().collect()
    }
}

impl std::fmt::Debug for GuidanceLine {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("GuidanceLine(..)")
    }
}

#[derive(Default, Debug)]
struct GuidanceInbox {
    waiting: Vec<GuidanceLine>,
    returned: Option<Vec<GuidanceLine>>,
}

impl DelegateStop {
    fn inbox(&self) -> std::sync::MutexGuard<'_, GuidanceInbox> {
        self.guidance
            .lock()
            .unwrap_or_else(|error| error.into_inner())
    }

    /// Only the interface submits a line. A full or closed inbox returns the draft intact.
    pub fn guide(&self, line: GuidanceLine) -> Result<(), GuidanceLine> {
        let mut inbox = self.inbox();
        if inbox.returned.is_some() || inbox.waiting.len() >= 8 {
            return Err(line);
        }
        inbox.waiting.push(line);
        Ok(())
    }

    /// Take exactly the lines waiting at this boundary, in the order they arrived.
    pub fn take_guidance(&self) -> Vec<GuidanceLine> {
        std::mem::take(&mut self.inbox().waiting)
    }

    /// Close under the send lock. The audit trail takes lengths once, while the interface
    /// takes the lines when it receives the report, which may be much later.
    pub fn finish_guidance(&self) -> Vec<usize> {
        let mut inbox = self.inbox();
        if inbox.returned.is_some() {
            return Vec::new();
        }
        let unread = std::mem::take(&mut inbox.waiting);
        let lengths = unread.iter().map(GuidanceLine::characters).collect();
        inbox.returned = Some(unread);
        lengths
    }

    pub fn guidance_ended(&self) -> bool {
        self.inbox().returned.is_some()
    }

    pub fn returned_guidance(&self) -> Vec<GuidanceLine> {
        self.inbox()
            .returned
            .as_mut()
            .map(std::mem::take)
            .unwrap_or_default()
    }
}

impl DelegateStop {
    /// A token nobody has asked with.
    pub fn new() -> Self {
        Self::default()
    }

    /// Ask the delegate to stop at its next round, for the person.
    pub fn request(&self) {
        self.ask_as(THE_PERSON);
    }

    /// Whether the stop has been asked for.
    pub fn is_requested(&self) -> bool {
        self.asked.load(Ordering::Acquire) != NOBODY
    }

    /// Record the ask unless somebody already made one, and say whether this one was recorded.
    fn ask_as(&self, who: u8) -> bool {
        self.asked
            .compare_exchange(NOBODY, who, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
    }

    /// Record that the delegate took its tools away because it was asked to.
    pub fn honour(&self) {
        self.honoured.store(true, Ordering::Release);
    }

    /// Whether the delegate stopped because it was asked, by a person or by the planner.
    pub fn was_honoured(&self) -> bool {
        self.honoured.load(Ordering::Acquire)
    }

    /// Ask the delegate to stop at its next round on behalf of the planner that started it.
    ///
    /// Returns whether this call made the ask. A delegate already asked to stop, by a person or by
    /// an earlier call, is left as it was, so a person who asked first is still the one the report
    /// names (DELEGATE-67).
    pub fn request_by_planner(&self) -> bool {
        self.ask_as(THE_PLANNER)
    }

    /// Whether the ask that stopped the delegate came from the planner and not from a person.
    pub fn was_asked_by_planner(&self) -> bool {
        self.asked.load(Ordering::Acquire) == THE_PLANNER
    }

    /// Record that the delegate has begun `rounds` rounds of tool calls.
    pub fn note_rounds(&self, rounds: usize) {
        self.progress.rounds.store(rounds, Ordering::Release);
    }

    /// Record how many calls have run a program and how many have changed a file.
    pub fn note_work(&self, commands: usize, writes: usize) {
        self.progress.commands.store(commands, Ordering::Release);
        self.progress.writes.store(writes, Ordering::Release);
    }

    /// Record the built-in tool a call is inside, or `None` once the call is over. The name is one
    /// of the driver's own constants.
    pub fn note_tool(&self, tool: Option<&'static str>) {
        *self
            .progress
            .tool
            .lock()
            .unwrap_or_else(|error| error.into_inner()) = tool;
    }

    /// How far the delegate has got, read now.
    pub fn progress(&self) -> DelegateProgress {
        DelegateProgress {
            running: self.progress.started.elapsed(),
            rounds: self.progress.rounds.load(Ordering::Acquire),
            commands: self.progress.commands.load(Ordering::Acquire),
            writes: self.progress.writes.load(Ordering::Acquire),
            tool: *self
                .progress
                .tool
                .lock()
                .unwrap_or_else(|error| error.into_inner()),
        }
    }
}

impl PartialEq for DelegateStop {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.asked, &other.asked)
    }
}

impl Eq for DelegateStop {}

#[cfg(test)]
mod tests {
    use super::*;
    use std::thread;

    #[test]
    fn a_fresh_token_is_not_cancelled() {
        assert!(!Cancel::new().is_cancelled());
    }

    #[test]
    fn cancelling_is_observable() {
        let cancel = Cancel::new();
        cancel.cancel();
        assert!(cancel.is_cancelled());
    }

    /// The point of the type: one side sets the flag and the other sees it.
    #[test]
    fn a_clone_shares_the_flag() {
        let cancel = Cancel::new();
        let remote = cancel.clone();
        assert!(!remote.is_cancelled());
        cancel.cancel();
        assert!(remote.is_cancelled(), "the clone did not see the request");
    }

    /// A child answers for its parent: stopping the turn stops whatever was started under it.
    #[test]
    fn a_child_reads_as_cancelled_once_its_parent_is() {
        let turn = Cancel::new();
        let request = turn.within();
        assert!(!request.is_cancelled());
        turn.cancel();
        assert!(request.is_cancelled(), "the stop never reached the request");
        assert!(
            !request.was_cancelled_itself(),
            "the child claimed a cancel that was its parent's"
        );
    }

    /// The other direction does not hold, which is the point of having a child: cutting one request
    /// short leaves the turn that made it running.
    #[test]
    fn cancelling_a_child_leaves_its_parent_alone() {
        let turn = Cancel::new();
        let request = turn.within();
        request.cancel();
        assert!(request.is_cancelled());
        assert!(request.was_cancelled_itself());
        assert!(
            !turn.is_cancelled(),
            "cutting a request short stopped the turn"
        );
    }

    /// Cancellation crosses a thread boundary, which is the only way it is ever used.
    #[test]
    fn cancelling_crosses_threads() {
        let cancel = Cancel::new();
        let worker = cancel.clone();

        let handle = thread::spawn(move || {
            while !worker.is_cancelled() {
                std::hint::spin_loop();
            }
            "stopped"
        });

        cancel.cancel();
        assert_eq!(handle.join().expect("worker finished"), "stopped");
    }

    /// Asking twice is not an error: a user may press the key more than once.
    #[test]
    fn cancelling_twice_is_harmless() {
        let cancel = Cancel::new();
        cancel.cancel();
        cancel.cancel();
        assert!(cancel.is_cancelled());
    }

    /// The flag never clears, so a turn cannot be told to stop and then quietly continue.
    #[test]
    fn cancellation_does_not_reset() {
        let cancel = Cancel::new();
        cancel.cancel();
        for _ in 0..10 {
            assert!(cancel.is_cancelled());
        }
    }

    #[test]
    fn a_fresh_handoff_is_not_requested() {
        assert!(!Handoff::new().is_requested());
    }

    /// The interface holds one clone and the run reads another, so the press has to cross. The
    /// wait is bounded so a press that never arrives fails here instead of spinning forever.
    #[test]
    fn a_handoff_requested_on_one_thread_is_seen_on_another() {
        let handoff = Handoff::new();
        let run = handoff.clone();

        let handle = thread::spawn(move || {
            let until = std::time::Instant::now() + std::time::Duration::from_secs(10);
            while !run.is_requested() {
                if std::time::Instant::now() >= until {
                    return false;
                }
                std::hint::spin_loop();
            }
            true
        });

        handoff.request();
        assert!(
            handle.join().expect("run finished"),
            "the press never reached the other thread"
        );
    }

    /// The interface holds one clone and the turn reads another, so the request has to cross, and
    /// it reaches only the job whose token it is.
    #[test]
    fn a_job_stop_reaches_the_turn_and_no_other_job() {
        let asked = JobStop::new();
        let other = JobStop::new();
        let turn = asked.clone();
        let other_in_the_turn = other.clone();

        let handle = thread::spawn(move || {
            let until = std::time::Instant::now() + std::time::Duration::from_secs(10);
            while !turn.is_requested() {
                if std::time::Instant::now() >= until {
                    return (false, other_in_the_turn.is_requested());
                }
                std::hint::spin_loop();
            }
            (true, other_in_the_turn.is_requested())
        });

        asked.request();
        let (seen, other_seen) = handle.join().expect("turn finished");
        assert!(seen, "the request never reached the other thread");
        assert!(!other_seen, "asking to stop one job asked to stop another");
        assert_eq!(asked, asked.clone());
        assert_ne!(asked, other, "two jobs' tokens compare equal");
    }

    /// A rejected correction stays with the sender without displacing earlier lines.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn guidance_is_bounded_and_refused_whole_when_full() {
        let handle = DelegateStop::new();
        let mut long = GuidanceLine::default();
        for _ in 0..4_000 {
            assert!(long.type_char('é'));
        }
        assert!(!long.type_char('!'));
        for key in 'a'..='h' {
            let mut line = GuidanceLine::default();
            assert!(line.type_char(key));
            assert!(handle.guide(line).is_ok());
        }
        let refused = handle
            .guide(long)
            .expect_err("eight unread lines fill this inbox");
        assert_eq!(refused.text(), "é".repeat(4_000));
        let lines: Vec<_> = handle
            .take_guidance()
            .iter()
            .map(GuidanceLine::text)
            .collect();
        assert_eq!(lines, ["a", "b", "c", "d", "e", "f", "g", "h"]);
        assert!(handle.guide(refused).is_ok());
    }

    #[test]
    fn asking_one_delegate_to_stop_reaches_no_other() {
        let one = DelegateStop::new();
        let other = DelegateStop::new();
        one.request();
        assert!(one.is_requested());
        assert!(!other.is_requested());
        assert_ne!(one, other);
    }

    #[test]
    fn a_clone_of_a_delegates_stop_reaches_the_same_delegate() {
        let stop = DelegateStop::new();
        let remote = stop.clone();
        remote.request();
        assert!(stop.is_requested());
        assert!(!stop.was_honoured());
        stop.honour();
        assert!(remote.was_honoured());
        assert_eq!(stop, remote);
    }

    /// DELEGATE-67. A planner's ask is recorded as the planner's, a person's ask that came first is
    /// not taken over by a later planner's, and a planner's ask on a delegate nobody asked is the
    /// one that sets it.
    ///
    /// Rejects a planner's ask that never sets the flag the delegate reads, one that overwrites a
    /// person's earlier ask, and a person's ask that reads as the planner's.
    #[test]
    fn a_stop_names_whoever_asked_first() {
        let by_person = DelegateStop::new();
        by_person.request();
        assert!(
            !by_person.request_by_planner(),
            "a second ask took the first's place"
        );
        assert!(by_person.is_requested());
        assert!(!by_person.was_asked_by_planner());

        let by_planner = DelegateStop::new();
        assert!(by_planner.request_by_planner());
        assert!(by_planner.is_requested());
        assert!(by_planner.was_asked_by_planner());
        assert!(
            !by_planner.request_by_planner(),
            "the same ask was taken twice"
        );
        by_planner.request();
        assert!(
            by_planner.was_asked_by_planner(),
            "a person's later ask took the planner's place"
        );
    }

    /// DELEGATE-67. What the delegate's turn notes is what the planner's turn reads, through a clone,
    /// and a second delegate's token shares none of it.
    ///
    /// Rejects counts kept per handle instead of per delegate, and counts shared between delegates.
    #[test]
    fn the_counts_a_delegate_notes_reach_a_clone_and_no_other_delegate() {
        let stop = DelegateStop::new();
        let other = DelegateStop::new();
        let planners_view = stop.clone();
        stop.note_rounds(3);
        stop.note_work(2, 1);
        stop.note_tool(Some("run"));
        let seen = planners_view.progress();
        assert_eq!((seen.rounds, seen.commands, seen.writes), (3, 2, 1));
        assert_eq!(seen.tool, Some("run"));
        stop.note_tool(None);
        assert_eq!(planners_view.progress().tool, None);
        let untouched = other.progress();
        assert_eq!(
            (
                untouched.rounds,
                untouched.commands,
                untouched.writes,
                untouched.tool
            ),
            (0, 0, 0, None)
        );
    }
}
