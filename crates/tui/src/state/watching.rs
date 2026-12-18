//! Watching a delegate or a job, and the rows that list them.

use super::*;

/// Retain the original handle, not a row number which might later name somebody else.
#[derive(Debug, Clone)]
pub(crate) struct GuidanceDraft {
    pub target: bravebot_core::cancel::DelegateStop,
    pub line: bravebot_core::cancel::GuidanceLine,
    pub warning: Option<String>,
}

/// A question asked beside a running turn, while its worker is out (CMD-8).
///
/// Held by the session so the turn's own loop can drain it each frame: the loop that waits for a
/// question asked between turns takes the terminal, and this one must not. A turn that ends by
/// itself leaves it here, and the loop that waits for the person drains it from then.
#[derive(Debug)]
pub struct AsideFlight {
    /// What the row will say was asked.
    pub asked: String,
    /// The stop for this question alone; the turn's own token is not shared with it.
    pub cancel: bravebot_core::cancel::Cancel,
    /// What the worker sends while it works.
    pub from_worker: std::sync::mpsc::Receiver<crate::remote_confirm::ToMain>,
    /// The worker, joined once its sender is dropped.
    pub worker: std::thread::JoinHandle<AsideDone>,
}

pub type AsideDone = Result<bravebot_agent::aside::Answered, String>;

/// The delegate view, while it is open.
///
/// Two levels rather than one, because a turn has one delegate or nine. The list is the way in
/// where there are several, and one delegate's own lines are what somebody came to read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Watching {
    /// Which list the view is over.
    pub scope: WatchScope,
    /// Which row this is about, by its place in the list of `scope`: for agents, the asides and
    /// then the delegates in the order they were spawned; for outputs, the commands in the order
    /// they ran.
    ///
    /// A position rather than a name, because it is also where the highlight sits in the list, and
    /// the two must not be able to disagree. What that costs is that a row arriving ahead of this
    /// one moves it, so whatever inserts the row moves this with it: a position left where it was
    /// is a different row from the one somebody opened. A row that arrives in the other scope's
    /// list is not in this one and moves nothing.
    pub at: usize,
    /// Whether the list is what is on the screen, rather than the row at `at`.
    pub listing: bool,
    /// Whether the list's highlight is on the session rather than on one of the rows.
    ///
    /// Kept beside `at` rather than folded into it so that `at` stays the row somebody was last
    /// reading: coming back into the list puts the highlight where they left it, and the way out
    /// is a row rather than a position nothing else can name.
    pub on_session: bool,
    /// Whether the row on the screen was opened from the list, which is then where the way back
    /// leads. A row the view opened straight onto, for an answer or a click on a delegate's block,
    /// was reached without the list, and the way back from it leaves the mode.
    pub from_list: bool,
}

/// Which of the two lists the view is over.
///
/// Kept apart because they are different things to look at: an agent is work somebody delegated
/// or asked for, and an output is what a program printed. One mode implementation serves both, so
/// the keys inside it are the same whichever list it was opened on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WatchScope {
    /// The asides and the delegates, opened by the watch key.
    Agents,
    /// What commands printed, background jobs included, opened by `/outputs`.
    Outputs,
}

impl Session {
    /// Whose work the reports that follow are, as the driver said.
    ///
    /// The one thing that decides where a line lands. Delegates work alongside the turn and
    /// alongside each other, so the lines arrive interleaved: nothing here reads a line to work
    /// out whose it was, because a line is prose a model had a hand in.
    pub fn reporting_for(&mut self, delegate: Option<bravebot_agent::report::DelegateId>) {
        self.attributed_to = delegate;
    }

    /// Where a report lands: under the delegate whose work it is, or in the turn's transcript.
    ///
    /// A slice rather than the vector, so nothing can add a line here. A delegate's lines are
    /// bounded, and the bound is enforced where a line enters rather than by every caller
    /// remembering: [`Session::hold`] is that entrance.
    pub(super) fn working_lines(&mut self) -> &mut [Entry] {
        match self.attributed_at() {
            Some(at) => &mut self.delegate_mut(at).lines,
            None => &mut self.transcript,
        }
    }

    /// Where the delegate the current report is attributed to has its block, if there is one.
    pub(super) fn attributed_at(&self) -> Option<usize> {
        self.attributed_to.and_then(|id| self.at(id))
    }

    /// The delegate held by the transcript entry at `at`, a position [`Session::at`] returned.
    ///
    /// Takes a position rather than returning an option, because a caller that falls back to the
    /// transcript in the `None` arm cannot hold the borrow this would return.
    pub(super) fn delegate_mut(&mut self, at: usize) -> &mut Delegate {
        self.transcript[at]
            .delegate
            .as_mut()
            .expect("a delegate entry holds its delegate")
    }

    /// The last tool call of the current block that satisfies `keep`.
    ///
    /// Looks only through the trailing run of delegate and tool entries, so a call from before the
    /// latest thing the person or the session said is never the one a report lands on.
    pub(super) fn call_where(&mut self, keep: impl Fn(&Entry) -> bool) -> Option<&mut Entry> {
        self.working_lines()
            .iter_mut()
            .rev()
            .take_while(|entry| {
                entry.speaker == Speaker::Delegate || entry.speaker == Speaker::Tool
            })
            .find(|entry| entry.speaker == Speaker::Tool && keep(entry))
    }

    /// Hold a line that is not a call: under the delegate whose work it is, to the same bound its
    /// calls are held to, or in the turn's transcript.
    ///
    /// Not [`Session::working_lines`] and a push, which reaches the delegate's lines around the
    /// only thing that bounds them.
    pub(super) fn hold(&mut self, entry: Entry) {
        match self.attributed_at() {
            Some(at) => self.delegate_mut(at).hold(entry),
            None => self.transcript.push(entry),
        }
    }

    /// Where a delegate's block is, by the number the driver gave it.
    ///
    /// Searched from the end, because the one being reported on is almost always the one most
    /// recently started.
    pub(super) fn at(&self, id: bravebot_agent::report::DelegateId) -> Option<usize> {
        self.transcript
            .iter()
            .rposition(|entry| entry.delegate.as_ref().is_some_and(|held| held.id == id))
    }

    /// A delegate has begun, drawn where the call that started it happened.
    ///
    /// Nothing about the view moves for it. A delegate is a row of the agents list only, so a
    /// view over the outputs list has no place to move. Where the agents list is open, a place at
    /// or after the new delegate's moves with it, which keeps the row somebody is reading.
    pub fn delegate_started(&mut self, delegation: bravebot_agent::report::Delegation) {
        let inserted = self.asides.len() + self.delegates().len();
        if let Some(watching) = &mut self.watching
            && watching.scope == WatchScope::Agents
            && watching.at >= inserted
        {
            watching.at += 1;
        }
        self.roster.start(
            delegation.id,
            delegation.kind.clone(),
            delegation.task.clone(),
        );
        self.transcript.push(Entry::delegate(Delegate {
            id: delegation.id,
            kind: delegation.kind,
            task: delegation.task,
            lines: Vec::new(),
            calls: 0,
            note: None,
            reported: None,
            state: bravebot_agent::roster::AgentState::Working,
            stop: delegation.stop,
            unread_guidance: Vec::new(),
        }));
    }

    /// Copy where each agent stands, as the roster has it, onto the delegate entries.
    ///
    /// The roster holds the rules and the entries are what is drawn, so this is the one place the
    /// two meet. They are in the same order.
    pub(super) fn sync_delegates(&mut self) {
        let delegates = self
            .transcript
            .iter_mut()
            .filter_map(|entry| entry.delegate.as_mut());
        for (delegate, agent) in delegates.zip(self.roster.agents()) {
            delegate.state = agent.state;
        }
    }

    /// The roster follows the transcript when part of it is dropped: an agent started in a turn
    /// that was rewound is gone with the turn.
    pub(crate) fn drop_agents_beyond_transcript(&mut self) {
        let kept = self.delegates().len();
        self.roster.truncate(kept);
    }

    /// One delegate has finished, with what the turn was told about it and what it reported.
    ///
    /// Its block collapses to those two: what it did is behind it, and what it concluded is the
    /// whole of what anybody acts on. Named rather than taken to be whichever was working,
    /// because the one that finishes is not the one that started last.
    pub fn delegate_finished(
        &mut self,
        id: bravebot_agent::report::DelegateId,
        note: String,
        failed: bool,
        reported: Option<Reported>,
    ) {
        if self.attributed_to == Some(id) {
            self.attributed_to = None;
        }
        self.waiting_on.retain(|waiting| *waiting != id);
        // The roster says which delegate this ends: the latest with that number still working.
        if let Some(place) = self.roster.finish(id, failed) {
            self.sync_delegates();
            if let Some(delegate) = self
                .transcript
                .iter_mut()
                .filter_map(|entry| entry.delegate.as_mut())
                .nth(place)
            {
                delegate.note = Some(note);
                delegate.reported = reported;
                delegate.stop.finish_guidance();
                delegate.unread_guidance = delegate.stop.returned_guidance();
            }
        }
    }

    /// Every delegate this session has started, oldest first.
    pub fn delegates(&self) -> Vec<&Delegate> {
        self.transcript
            .iter()
            .filter_map(|entry| entry.delegate.as_ref())
            .collect()
    }

    /// A background job started, ended, or is being stopped with its turn (RUN-26).
    ///
    /// Its row is made when it starts, with nothing printed yet, and every later event changes that
    /// row. Whose job it is comes from the driver's attribution, never from anything in the event.
    pub fn job(&mut self, event: bravebot_agent::report::JobEvent) {
        use bravebot_agent::report::JobEvent;
        match event {
            JobEvent::Started {
                name,
                line,
                moved_after,
                stop,
            } => self.outputs.push(Output {
                command: line,
                lines: Vec::new(),
                total: 0,
                // True so the first look's standing is the row's: looks are merged with `&=`.
                read_by_the_planner: true,
                outcome: bravebot_agent::report::Outcome::Running {
                    ran_for: moved_after.unwrap_or_default(),
                    waited: None,
                },
                job: Some(JobView {
                    name,
                    delegate: self.attributed_to,
                    since: Instant::now(),
                    moved_after,
                    state: JobState::Running,
                    stop,
                }),
                live: Vec::new(),
                live_total: 0,
            }),
            JobEvent::Ended { name, outcome } => {
                if let Some(row) = self.job_row(&name) {
                    row.outcome = outcome;
                    if let Some(job) = row.job.as_mut() {
                        job.state = JobState::Ended;
                    }
                }
            }
            // Replaces what the last event held rather than adding to it: each is the newest of
            // everything unread, so appending would draw the same lines twice (WATCH-24).
            JobEvent::Printed { name, lines, total } => {
                if let Some(row) = self.job_row(&name) {
                    row.live = lines;
                    row.live_total = total;
                }
            }
            JobEvent::Dropped { name } => {
                if let Some(job) = self.job_row(&name).and_then(|row| row.job.as_mut()) {
                    job.state = JobState::EndedWithTurn;
                }
            }
        }
    }

    /// The newest row of the job by this name that belongs to whoever the driver last said the
    /// reports are from.
    ///
    /// The newest, because a job's start makes its row before anything else is said about it.
    /// Searched from the first row and not from where the list of jobs starts: a kept job the person
    /// stopped between turns is out of the next turn's list when that turn reports its finish.
    pub(super) fn job_row(&mut self, name: &str) -> Option<&mut Output> {
        let whose = self.attributed_to;
        self.outputs.iter_mut().rev().find(|row| {
            row.job
                .as_ref()
                .is_some_and(|job| job.name == name && job.delegate == whose)
        })
    }

    /// Every command this session ran, oldest first.
    pub fn outputs(&self) -> &[Output] {
        &self.outputs
    }

    /// The background jobs of the turn in flight, or of the last one, in the order they started.
    pub fn jobs(&self) -> impl Iterator<Item = (&Output, &JobView)> {
        self.outputs[self.jobs_from..]
            .iter()
            .filter_map(|row| row.job.as_ref().map(|job| (row, job)))
    }

    /// How many background jobs are running now, for the hint line.
    pub fn jobs_running(&self) -> usize {
        self.jobs().filter(|(_, job)| job.is_running()).count()
    }

    /// The names of the background jobs running now, in the order they started.
    pub fn running_job_names(&self) -> Vec<String> {
        self.jobs()
            .filter(|(_, job)| job.is_running())
            .map(|(_, job)| job.name.clone())
            .collect()
    }

    /// Keep a question asked beside the work, and open the view on it.
    ///
    /// Opened rather than left behind a key, because the person asked a question and an answer
    /// they are not shown is not an answer. Nothing moves under a reader doing it: the press that
    /// asked came from the input box, which this mode does not draw.
    ///
    /// The answer arrives out of a wait loop that answers keys, so a mode a person opened while
    /// they waited is standing over the session when it lands. Each is put away rather than
    /// opened around: the scroller is drawn in front of this view, so an answer under one is on
    /// no screen at all, and a search left open below would take the letters that walk this list.
    ///
    /// The row is not opened from the list, so the way back leaves the mode for where the person
    /// was, and does not show them a list they did not ask for.
    ///
    /// The turn's own view is remembered only where this view was not already open, the way
    /// [`Session::back_to_the_tail`] guards on the same question: while it is open `scroll` is an
    /// offset into a watched row's lines, and the offset the transcript comes back on is the one
    /// already held.
    pub fn asked_aside(&mut self, aside: Aside) {
        self.asides.push(aside);
        let at = self.asides.len() - 1;
        self.close_scroller();
        self.close_history_search();
        if self.watching.is_none() {
            self.held_view = Some(self.scroll);
        }
        self.scroll = 0;
        self.guidance = None;
        self.watching = Some(Watching {
            scope: WatchScope::Agents,
            at,
            listing: false,
            on_session: false,
            from_list: false,
        });
    }

    pub fn set_fork(&mut self, fork: bravebot_agent::aside::Fork) {
        self.fork = Some(fork);
    }

    pub fn fork(&self) -> Option<&bravebot_agent::aside::Fork> {
        self.fork.as_ref()
    }

    pub fn set_turn_files(&mut self, files: Option<bravebot_core::file_authority::FileAuthority>) {
        self.turn_files = files;
    }

    pub fn turn_files(&self) -> Option<&bravebot_core::file_authority::FileAuthority> {
        self.turn_files.as_ref()
    }

    pub fn aside_in_flight(&self) -> bool {
        self.aside_flight.is_some()
    }

    pub fn begin_aside_beside_a_turn(&mut self, flight: AsideFlight) {
        self.aside_flight = Some(flight);
    }

    pub fn take_aside_flight(&mut self) -> Option<AsideFlight> {
        self.aside_flight.take()
    }

    pub fn stop_aside_beside_a_turn(&mut self) {
        if let Some(flight) = &self.aside_flight {
            flight.cancel.cancel();
        }
    }

    /// Keep a question answered beside a turn as a row of the agents list, without opening the view.
    ///
    /// [`Session::asked_aside`] opens the view on the answer, which between turns is the only thing
    /// on the screen. Beside a turn it would take the screen from a person reading the turn, so the
    /// row is added and the hint line names the key that opens it (WATCH-19). The agents list is
    /// the asides and then the delegates, so a view open on a delegate moves down with it.
    pub fn kept_aside_beside_a_turn(&mut self, aside: Aside) {
        let ahead = self.asides.len();
        self.asides.push(aside);
        if let Some(watching) = &mut self.watching
            && watching.scope == WatchScope::Agents
            && watching.at >= ahead
        {
            watching.at += 1;
        }
    }

    /// Charge what a question answered beside the turn cost to the turn it interrupted, with how it
    /// divides into what was read and what was written (SESSION-11). The status line and the clock
    /// are the turn's and are left alone.
    pub fn charge_aside_beside_a_turn(
        &mut self,
        purpose: bravebot_agent::outcome::Purpose,
        usage: bravebot_aichat::protocol::Usage,
    ) {
        self.charge(usage.total());
        self.charged_split(bravebot_session::sessions::Split::of_usage(purpose, usage));
    }

    /// A row put ahead of every delegate in the list, with the place of the row the view is on moved
    /// with it, as whatever inserts a row ahead of it must do. For a test of what the view keeps
    /// when the place of what it shows changes and what it shows does not.
    #[cfg(test)]
    pub(crate) fn put_an_aside_ahead_of_the_watched_row(&mut self) {
        self.asides.insert(
            0,
            Aside {
                question: "put ahead".to_string(),
                answer: None,
                kept: false,
            },
        );
        if let Some(watching) = &mut self.watching {
            watching.at += 1;
        }
    }

    /// Put back the asides a resumed session had, oldest first.
    ///
    /// The one thing the view holds that outlives the session that produced it. A delegate's
    /// lines and what a command printed are not written down at all, so a resume brings back
    /// these and nothing else.
    pub fn restore_asides(&mut self, asides: Vec<Aside>) {
        self.asides = asides;
    }

    /// Every question asked beside the work, oldest first.
    pub fn asides(&self) -> &[Aside] {
        &self.asides
    }

    /// The aside the view is on, where the row it is on is one.
    pub fn watched_aside(&self) -> Option<&Aside> {
        match self.watched() {
            Some(Watched::Aside(aside)) => Some(aside),
            _ => None,
        }
    }

    /// The list the view is over now: the one it is open on, or the agents where it is closed.
    pub fn watch_scope(&self) -> WatchScope {
        self.watching
            .map_or(WatchScope::Agents, |watching| watching.scope)
    }

    /// Everything the view can open in the list it is over, in the order the list draws it.
    ///
    /// Every place that indexes the list asks this, so a position always means a row of the list
    /// on the screen.
    pub fn watchable(&self) -> Vec<Watched<'_>> {
        self.watchable_in(self.watch_scope())
    }

    /// The rows of one list, in the order it draws them.
    ///
    /// The agents are the asides and then the delegates, grouped by kind rather than ordered by
    /// when each happened, so a row's place does not move when the next thing of the other kind
    /// arrives. The asides come first because they are the only rows that survive a resume. The
    /// outputs are every command the session ran, background jobs included, oldest first. Which
    /// list a row belongs to is decided by the kind of row the driver made, never by what it holds.
    pub fn watchable_in(&self, scope: WatchScope) -> Vec<Watched<'_>> {
        match scope {
            WatchScope::Agents => self
                .asides
                .iter()
                .map(Watched::Aside)
                .chain(self.delegates().into_iter().map(Watched::Delegate))
                .collect(),
            WatchScope::Outputs => self.outputs.iter().map(Watched::Output).collect(),
        }
    }

    /// Open the view over the agents: on the list where there are several rows, and on the one
    /// where there is one.
    ///
    /// `false` where there is nothing to look at, which leaves the key doing nothing at all. A
    /// mode that opened on an empty screen would be worse than a key that did not answer. Commands
    /// that printed something are not agents, so a session that ran only commands has nothing here.
    pub fn watch(&mut self) -> bool {
        self.open_watching(WatchScope::Agents)
    }

    /// Open the view over what commands printed, on the list where there are several and on the
    /// row where there is one. `false` where no command has run.
    pub fn watch_outputs(&mut self) -> bool {
        self.open_watching(WatchScope::Outputs)
    }

    fn open_watching(&mut self, scope: WatchScope) -> bool {
        let rows = self.watchable_in(scope);
        let Some(last) = rows.len().checked_sub(1) else {
            return false;
        };
        // The delegate working, or the most recent row where none is. Somebody pressing the key
        // while something is happening means that one, and there is nothing else it could mean
        // when nothing is.
        let at = rows
            .iter()
            .rposition(|row| matches!(row, Watched::Delegate(delegate) if delegate.is_running()))
            .unwrap_or(last);
        let listing = last > 0;
        if self.watching.is_none() {
            self.held_view = Some(self.scroll);
        }
        self.scroll = 0;
        self.guidance = None;
        self.watching = Some(Watching {
            scope,
            at,
            listing,
            on_session: false,
            from_list: false,
        });
        true
    }

    /// Close it, putting the turn's own view back where it was left.
    ///
    /// `false` where it was not open, so a key can tell whether it was the one that closed
    /// something from whether it has still to be answered by the ladder below.
    pub fn stop_watching(&mut self) -> bool {
        self.guidance = None;
        if self.watching.take().is_none() {
            return false;
        }
        self.scroll = self.held_view.take().unwrap_or(0);
        true
    }

    /// The delegate view, while it is open.
    pub fn watching(&self) -> Option<Watching> {
        self.watching
    }

    /// Whether one row's own lines are what is on the screen.
    pub fn watching_a_delegate(&self) -> bool {
        self.watching.is_some_and(|watching| !watching.listing)
    }

    /// Whether the list is what is on the screen.
    pub fn listing_delegates(&self) -> bool {
        self.watching.is_some_and(|watching| watching.listing)
    }

    /// The row the view is on, whether it is open or highlighted in the list.
    ///
    /// `None` where the list's highlight is on the session, which is a row and not one of these.
    pub fn watched(&self) -> Option<Watched<'_>> {
        let watching = self.watching.filter(|watching| !watching.on_session)?;
        self.watchable().get(watching.at).copied()
    }

    /// The delegate the view is on, where the row it is on is a delegate.
    pub fn watched_delegate(&self) -> Option<&Delegate> {
        match self.watched() {
            Some(Watched::Delegate(delegate)) => Some(delegate),
            _ => None,
        }
    }

    /// Ask the delegate the view is on to stop, leaving the turn and every other delegate going.
    ///
    /// Does nothing where the row is not a delegate, or where it has finished or been asked
    /// already. Returns whether a stop was asked for.
    pub fn stop_watched_delegate(&mut self) -> bool {
        match self.watched_delegate() {
            Some(delegate) if delegate.is_running() && !delegate.is_stopping() => {
                delegate.stop.request();
                true
            }
            _ => false,
        }
    }

    /// What a command printed, where the row the view is on is a command.
    pub fn watched_output(&self) -> Option<&Output> {
        match self.watched() {
            Some(Watched::Output(output)) => Some(output),
            _ => None,
        }
    }

    /// Whether the list's highlight is on the session rather than on one of the delegates.
    pub fn listing_on_the_session(&self) -> bool {
        self.watching
            .is_some_and(|watching| watching.listing && watching.on_session)
    }

    /// Where the highlight sits among the list's rows, the session being the first of them.
    pub fn list_highlight(&self) -> usize {
        match self.watching {
            Some(watching) if !watching.on_session => watching.at + 1,
            _ => 0,
        }
    }

    /// Open the delegate the list is on.
    pub fn open_watched(&mut self) {
        if let Some(watching) = &mut self.watching {
            watching.listing = false;
            watching.from_list = true;
            self.scroll = 0;
        }
    }

    /// Go back to the list from one row's lines.
    ///
    /// `false` where there is no list behind it: there is only one row, or the row was not opened
    /// from the list. The key that would have gone back is then the key that closes.
    pub fn list_delegates(&mut self) -> bool {
        if self.watchable().len() < 2 {
            return false;
        }
        match &mut self.watching {
            Some(watching) if !watching.listing && watching.from_list => {
                watching.listing = true;
                watching.on_session = false;
                self.scroll = 0;
                true
            }
            _ => false,
        }
    }

    /// Move to the next delegate, or to the previous one, in the order they were spawned.
    ///
    /// Each stops at its end rather than wrapping: somebody stepping through wants to arrive at
    /// the last one and know that it is the last.
    ///
    /// The session is one of the rows in the list, above the first delegate, so moving up from
    /// that one reaches it. It is not one of the steps in a delegate's own view: what `n` and `p`
    /// are for there is comparing two runs, and a key that stepped out of the mode partway
    /// through would be a different key wearing the same name.
    pub fn watch_next(&mut self) {
        let last = self.watchable().len().saturating_sub(1);
        let Some(watching) = &mut self.watching else {
            return;
        };
        if watching.on_session {
            watching.on_session = false;
            watching.at = 0;
            self.scroll = 0;
        } else if watching.at < last {
            watching.at += 1;
            self.scroll = 0;
        }
    }

    pub fn watch_previous(&mut self) {
        let Some(watching) = &mut self.watching else {
            return;
        };
        if watching.on_session {
            return;
        }
        if watching.at > 0 {
            watching.at -= 1;
            self.scroll = 0;
        } else if watching.listing {
            watching.on_session = true;
            self.scroll = 0;
        }
    }

    /// The entries the screen is drawn from: one delegate's own, or the turn's.
    ///
    /// The single place the two views part company, so everything that lays out a transcript does
    /// it the same way for both and neither can drift from the other.
    pub fn viewed(&self) -> &[Entry] {
        if self.watching.is_none_or(|watching| watching.listing) {
            return &self.transcript;
        }
        // Through the list rather than into the delegates, because a position is a place in the
        // list and the list holds asides as well as delegates, or only outputs. Indexing the
        // delegates with it would draw one delegate's lines under another row every time the rows
        // before it were not delegates.
        match self.watched() {
            Some(Watched::Delegate(delegate)) => &delegate.lines,
            _ => &self.transcript,
        }
    }
}
