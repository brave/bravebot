//! What a session has spent and how full its context is.

use super::*;
use std::sync::mpsc;

/// How the context currently stands in a session.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Occupancy {
    /// No request has been measured yet.
    Unmeasured,
    /// Compaction shortened the conversation and the next turn has not measured yet.
    ///
    /// `won_back` is what the compaction gave back, in tokens, and `budget` the budget it was
    /// compacted at. The pair outlives a budget adopted later, because what a compaction won back
    /// is a fact about the exchange it shortened rather than about the window in force now. Zero
    /// where there is no figure to state.
    Compacted { won_back: u64, budget: u64 },
    /// Measured token count against the budget, and whether the budget was guessed.
    Measured {
        used: u64,
        budget: u64,
        guessed: bool,
    },
}

/// What the lookup of one model's row answers: the rows of the service that answers it, or why they
/// could not be had.
pub type ListingAnswer = Result<Vec<bravebot_aichat::models::Model>, String>;

/// The lookup that settles the budget of a model, still on its way.
///
/// The model is kept with it because a pick made meanwhile has a window of its own, and the answer
/// to a lookup about the one before it is not about that.
#[derive(Debug)]
pub struct AwaitedListing {
    model: String,
    arrival: mpsc::Receiver<ListingAnswer>,
    /// Whether a turn has already waited for it for the whole of its bound.
    waited_out: bool,
}

impl Occupancy {
    /// How full the context is, as a percentage, or `None` where nothing has been measured.
    pub fn percent(&self) -> Option<u64> {
        match *self {
            Occupancy::Measured { used, budget, .. } if used > 0 && budget > 0 => {
                Some((used.saturating_mul(100) / budget).min(100))
            }
            _ => None,
        }
    }

    /// How much room a compaction won back, as a percentage of the budget, or `None` where there
    /// is no figure to state.
    pub fn won_back(&self) -> Option<u64> {
        match *self {
            Occupancy::Compacted { won_back, budget } if won_back > 0 && budget > 0 => {
                Some((won_back.saturating_mul(100) / budget).min(100))
            }
            _ => None,
        }
    }
}

impl Session {
    /// Take on what an earlier session spent.
    ///
    /// The counter answers "what has this cost me", and that answer does not become smaller
    /// because the process restarted. Set rather than added to: this is a session being picked
    /// up, not a second one being merged into it.
    ///
    /// The split of the tokens counted before is dropped with them, so a caller that restores the
    /// total and not [`Session::restore_split`] leaves the split at none rather than at one that
    /// describes tokens no longer in the total.
    pub fn restore_spend(&mut self, tokens: u64, by_turn: std::collections::BTreeMap<usize, u64>) {
        self.tokens = tokens;
        self.split = Default::default();
        self.spend = by_turn;
    }

    /// Keep a completed planner request's attribution under the turn running now (SESSION-42).
    pub fn request_served(&mut self, mut served: bravebot_agent::outcome::Served) {
        served.turn = self.turns;
        self.attributed.push(served);
        bravebot_agent::outcome::Served::keep_latest(&mut self.attributed);
    }

    /// The attributed requests of this session so far, oldest first (SESSION-42).
    pub fn attributed(&self) -> &[bravebot_agent::outcome::Served] {
        &self.attributed
    }

    /// Put the attribution back to the turns up to `turns`, as an undo puts the spend back
    /// (SESSION-42): an entry of a later turn belongs to a prompt that is no longer sent.
    pub fn truncate_attributed(&mut self, turns: usize) {
        self.attributed.retain(|served| served.turn <= turns);
    }

    /// Take on the attribution a record kept, which a record written before it was leaves empty.
    pub fn restore_attributed(&mut self, served: Vec<bravebot_agent::outcome::Served>) {
        self.attributed = served;
    }

    /// Take on how many of the restored tokens the model read and how many it wrote, which the
    /// record keeps beside the total and a record written before it was kept leaves at zero.
    /// Called after [`Session::restore_spend`], which clears it.
    pub fn restore_split(&mut self, split: bravebot_session::sessions::Split) {
        self.split = split;
    }

    /// Take on the model an earlier session's record says answered.
    ///
    /// Separate from [`Session::served`] because that records a request made in this process, with
    /// the tier it ran on, and nothing has been asked yet.
    pub fn restore_model(&mut self, model: Option<String>) {
        self.recorded_model = model;
    }

    /// Take on what a record says about what answered and what it cost: the spend, the timing and
    /// the model, which are the figures a save writes back whole.
    pub fn restore_accounts(&mut self, record: &bravebot_session::sessions::Record) {
        self.restore_spend(record.tokens, record.spend.clone());
        self.restore_split(record.split);
        self.restore_timing(record.timing.clone());
        self.restore_attributed(record.served.clone());
        self.restore_model(record.model.clone());
    }

    /// Take on how an earlier session's turns spent their time.
    ///
    /// Separate from [`Session::restore_spend`] because a record written before timing was kept has
    /// the one and not the other, and a resume must not have to choose between restoring both or
    /// neither.
    pub fn restore_timing(
        &mut self,
        by_turn: std::collections::BTreeMap<usize, bravebot_agent::timing::Timing>,
    ) {
        self.timing = by_turn;
    }

    /// How many of the session's tokens the model read and how many it wrote, for the charges that
    /// said, for writing the session down.
    pub fn split(&self) -> bravebot_session::sessions::Split {
        self.split
    }

    /// Record how a charge divides: of the tokens already added to the total, how many the model
    /// read and wrote, and how many of those read the service's cache served or was written.
    ///
    /// Apart from the charge because most of the places that charge a session know a total and no
    /// more. A charge nobody reports the split for stays in the total alone, which is what the
    /// split's readers expect of it ([`bravebot_session::sessions::Split`]).
    pub fn charged_split(&mut self, split: bravebot_session::sessions::Split) {
        self.split.add(split);
    }

    /// What each turn cost, by turn number.
    ///
    /// Read for writing the session down, for the per-turn block an export carries, and for what
    /// [`Session::report_spend`] draws.
    pub fn spend_by_turn(&self) -> &std::collections::BTreeMap<usize, u64> {
        &self.spend
    }

    /// Where each turn's wall clock went, by turn number, for writing the session down.
    pub fn timing_by_turn(
        &self,
    ) -> &std::collections::BTreeMap<usize, bravebot_agent::timing::Timing> {
        &self.timing
    }

    /// Every turn's timing added together.
    pub fn timing_total(&self) -> bravebot_agent::timing::Timing {
        let mut total = bravebot_agent::timing::Timing::default();
        for timing in self.timing.values() {
            total.add(*timing);
        }
        total
    }

    /// Record how the turn just finished divided its time up.
    ///
    /// Beside [`Session::complete`] rather than inside it, in the same way the context measurement
    /// is: both are facts the worker brings back about the turn, and neither is knowable from the
    /// transcript. The wall figure is not taken from here, because this side has the better one.
    ///
    /// Added to rather than set, for the reason the token breakdown is: a turn that compacted part
    /// way through has already charged that wait to the same number.
    pub fn spent_time(&mut self, timing: bravebot_agent::timing::Timing) {
        self.timing
            .entry(self.turns)
            .or_default()
            .add_measured(timing);
    }

    /// Cumulative usage from the worker, retained until this turn ends.
    pub fn progressed(&mut self, spent: bravebot_agent::Spent) {
        self.progress = spent;
    }

    pub(super) fn charge_progress(&mut self) -> u64 {
        let spent = std::mem::take(&mut self.progress);
        self.charge(spent.tokens);
        self.charged_split(bravebot_session::sessions::Split::of_spent(spent));
        self.spent_time(spent.timing);
        // A turn that ended before any request completed reports nothing (BACKEND-31), which is
        // neither a zero drawn over the session's figures nor the turn before it left on the panel.
        if spent.tokens > 0 {
            self.served_from_cache(
                spent.cached,
                spent.tokens.saturating_sub(spent.output_tokens),
            );
        } else {
            self.restore_cache(None, None);
        }
        spent.tokens
    }

    /// Record how full the context is, against the budget it is compacted at.
    pub fn measured(&mut self, used: u64, budget: u64, guessed: bool) {
        if used == 0 {
            self.occupancy = Occupancy::Unmeasured;
        } else {
            self.occupancy = Occupancy::Measured {
                used,
                budget,
                guessed,
            };
        }
    }

    /// Record that compaction shortened the conversation underneath the session, and by how much.
    ///
    /// `won_back` is in tokens, against the budget the conversation is compacted at. Zero stands
    /// for no figure rather than for a compaction that gave nothing back: a summary that saved
    /// nothing is worth no more to a reader than a server that reported nothing.
    pub fn compacted(&mut self, won_back: u64, budget: u64) {
        self.occupancy = Occupancy::Compacted { won_back, budget };
    }

    /// The occupancy state of the session context.
    pub fn occupancy(&self) -> Occupancy {
        self.occupancy
    }

    /// Update the context budget and guessed status against which occupancy is calculated,
    /// preserving the measured token count.
    pub fn update_budget(&mut self, budget: u64, guessed: bool) {
        if let Occupancy::Measured { used, .. } = self.occupancy {
            self.occupancy = Occupancy::Measured {
                used,
                budget,
                guessed,
            };
        }
    }

    /// Hold the answer to the lookup of `model`, which a thread is making, until it is taken
    /// ([BACKEND-64](../../../../docs/specs/backends.md#BACKEND-64)).
    ///
    /// A lookup already awaited is dropped: it was about a model this one replaces.
    pub fn await_listing(&mut self, model: String, arrival: mpsc::Receiver<ListingAnswer>) {
        self.awaited_listing = Some(AwaitedListing {
            model,
            arrival,
            waited_out: false,
        });
    }

    /// Whether a lookup is awaited that is about `model`. One about any other model is dropped
    /// here, before anything waits on it: the pick that replaced that model brought a window of
    /// its own, so its answer can no longer be adopted.
    pub fn awaiting_listing_of(&mut self, model: &str) -> bool {
        if self
            .awaited_listing
            .as_ref()
            .is_some_and(|awaited| awaited.model != model)
        {
            self.awaited_listing = None;
        }
        self.awaited_listing.is_some()
    }

    /// Take the answer to the awaited lookup, if it has come.
    ///
    /// `wait` is how long to wait for it: `None` takes it only if it is there now, as the loop does
    /// on each pass, and a duration is for the start of a turn, which must not be sized against a
    /// window nobody has looked up. A turn waits for a lookup once. One that was not answered in
    /// that time stays awaited for the loop to take, and no later turn waits for it again. A lookup
    /// whose thread ended without answering is dropped.
    pub fn take_awaited_listing(
        &mut self,
        wait: Option<std::time::Duration>,
    ) -> Option<ListingAnswer> {
        let awaited = self.awaited_listing.as_ref()?;
        let wait = wait.filter(|_| !awaited.waited_out);
        let arrived = match wait {
            None => awaited.arrival.try_recv().map_err(|error| match error {
                mpsc::TryRecvError::Empty => mpsc::RecvTimeoutError::Timeout,
                mpsc::TryRecvError::Disconnected => mpsc::RecvTimeoutError::Disconnected,
            }),
            Some(wait) => awaited.arrival.recv_timeout(wait),
        };
        match arrived {
            Ok(answer) => {
                self.awaited_listing = None;
                Some(answer)
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {
                if let Some(awaited) = self.awaited_listing.as_mut() {
                    awaited.waited_out |= wait.is_some();
                }
                None
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                self.awaited_listing = None;
                None
            }
        }
    }

    /// Record what the last turn asked for, what the server answered with, and which tier it ran on.
    ///
    /// `comparable` says whether the two names are drawn from one roster, and so whether a difference
    /// between them means anything. The caller knows which backend answered; this cannot tell.
    pub fn served(
        &mut self,
        requested: impl Into<String>,
        served: impl Into<String>,
        premium: bool,
        comparable: bool,
    ) {
        self.served = Some((requested.into(), served.into()));
        self.premium = Some(premium);
        self.served_names_are_comparable = comparable;
    }

    /// Whether the last turn presented the premium key, or `None` before one has run.
    pub fn premium(&self) -> Option<bool> {
        self.premium
    }

    /// Record how much of the turn just finished the backend did not have to read.
    pub fn served_from_cache(
        &mut self,
        cached: bravebot_aichat::protocol::Cached,
        prompt_tokens: u64,
    ) {
        self.cached = Some(cached);
        self.cached_prompt_tokens = Some(prompt_tokens);
    }

    /// Put back what an earlier turn read, or forget the figure with `None`.
    ///
    /// The figure is the last turn's, so anything that changes which turn that is has to say so:
    /// undoing a turn puts back the one before it.
    pub fn restore_cache(
        &mut self,
        cached: Option<bravebot_aichat::protocol::Cached>,
        prompt_tokens: Option<u64>,
    ) {
        self.cached = cached;
        self.cached_prompt_tokens = prompt_tokens;
    }

    /// What the last turn read out of the cache and wrote into it, or `None` before one has run.
    pub fn cached(&self) -> Option<bravebot_aichat::protocol::Cached> {
        self.cached
    }

    /// Prompt tokens behind the last turn's cache figures.
    pub fn cached_prompt_tokens(&self) -> Option<u64> {
        self.cached_prompt_tokens
    }

    /// The model the server last reported using, or `None` before any turn has run.
    ///
    /// In a resumed session that has not yet had a turn, the model its record names.
    pub fn served_model(&self) -> Option<&str> {
        match &self.served {
            Some((_, served)) => Some(served.as_str()),
            None => self.recorded_model.as_deref(),
        }
    }

    /// The model the last turn asked for, where the server answered with something else.
    ///
    /// A turn always asks for a name: the one picked with `/model` where there is one, and the
    /// configured default otherwise, which is why the recorded half is not optional. Making it so
    /// left every session running its configuration's model unable to report a substitution at all.
    ///
    /// `None` where they agree, so a caller has nothing to report on the ordinary path. Compared
    /// exactly, which works because both names come from the same roster: what was asked for is a
    /// name off a list the endpoint gave, and what answered is a name from the same list.
    ///
    /// Also `None` where the two were never comparable. A request may name an opaque handle instead
    /// of a model, and a handle standing for a different name is the indirection working rather than a
    /// substitution, so comparing them would put a warning on every turn. Whether they are comparable
    /// is recorded by whoever knew which backend answered, rather than guessed at from the spelling.
    pub fn substituted_model(&self) -> Option<&str> {
        let (requested, served) = self.served.as_ref()?;
        if !self.served_names_are_comparable {
            return None;
        }
        (requested != served).then_some(requested.as_str())
    }

    /// How full the context is, as a percentage, or `None` where nothing has been measured.
    ///
    /// Capped at a hundred rather than allowed past it. The budget is a guess at a window nobody
    /// reports, so a request larger than it is a session that will be compacted next round, not a
    /// context that is a hundred and forty per cent full.
    pub fn fullness(&self) -> Option<u64> {
        self.occupancy.percent()
    }

    /// How much room the last compaction won back, as a percentage of the budget, or `None`
    /// where there is no figure to state.
    pub fn won_back(&self) -> Option<u64> {
        self.occupancy.won_back()
    }

    /// Tokens the turn in flight has spent so far, which are charged to the session when it ends.
    pub fn running_tokens(&self) -> u64 {
        if self.a_turn_is_running() {
            self.progress.tokens
        } else {
            0
        }
    }

    /// Tokens the session has spent, the figure `/cost` opens with: what earlier turns were charged
    /// and what the turn in flight has spent so far.
    pub fn spent_tokens(&self) -> u64 {
        self.tokens.saturating_add(self.running_tokens())
    }

    /// Put what each turn has spent in the transcript.
    ///
    /// What `/cost` answers, and the question the session total cannot: a total tells twenty even
    /// turns and one turn that ran away apart not at all, and those want different fixes. The
    /// share is beside each figure because that is the comparison a reader would otherwise do in
    /// their head, one row at a time.
    ///
    /// Tokens rather than money, because nothing here knows what a token is charged at. No model
    /// listing carries a price, and a prompt the service answered out of its own cache is billed
    /// at a fraction of a fresh one while the record keeps no cache split per turn, so a figure in
    /// money would be composed here rather than measured.
    pub fn report_spend(&mut self) {
        // A turn still running is charged when it ends, so what it has spent so far is in the
        // breakdown: asked mid-turn (CMD-8), the count of turns already includes it.
        let bravebot_agent::breakdown::Spend {
            total,
            rows: spend,
            unattributed,
        } = bravebot_agent::breakdown::Spend::of(
            self.tokens,
            &self.spend,
            self.turns,
            self.running_tokens(),
        );
        let mut lines = vec![crate::status::Line::new(
            t!(status_this_session),
            if total == 0 && spend.is_empty() {
                t!(cost_nothing_spent).to_string()
            } else {
                format!(
                    "{} · {}",
                    t!(count_turns, count = self.turns),
                    crate::status::tokens(total)
                )
            },
        )];

        for (turn, spent) in &spend {
            let label = match turn {
                0 => t!(cost_before_the_first_turn).to_string(),
                number => t!(cost_turn, number = number),
            };
            let line = crate::status::Line::new(&label, crate::status::tokens(*spent));
            lines.push(match total {
                0 => line,
                total => line.with_note(t!(
                    cost_share,
                    percent = bravebot_agent::breakdown::share(*spent, total)
                )),
            });
        }

        // What the total holds that the rows do not account for. A record written before turns
        // were charged separately keeps the whole of it here, and a session resumed from one keeps
        // the part it spent before the resume, so an empty breakdown is the far end of this case
        // rather than a case of its own. Left out, the rows would read as an account of the total
        // that quietly does not add up to it.
        if unattributed > 0 {
            lines.push(
                crate::status::Line::new("", crate::status::tokens(unattributed))
                    .with_note(t!(cost_unattributed)),
            );
        }

        // The planner's requests by the service and model each was sent to, with the names the
        // person configured, after the turn rows and apart from them: the rows and the total above
        // are not taken from these (SESSION-42).
        for row in bravebot_agent::breakdown::served_rows(&self.attributed) {
            lines.push(
                crate::status::Line::new(
                    &t!(
                        cost_served_label,
                        provider = crate::render::printable(&row.provider),
                        model = crate::render::printable(&row.model)
                    ),
                    crate::status::tokens(row.tokens),
                )
                .with_note(format!(
                    "{} · {}",
                    t!(cost_served_requests, count = row.requests),
                    t!(
                        cost_served_split,
                        input = crate::status::tokens(row.input_tokens),
                        output = crate::status::tokens(row.output_tokens)
                    )
                )),
            );
        }

        // What the tokens of the turns that have ended were spent on, after the turn rows and apart
        // from them (SESSION-43). A session with no purpose recorded draws none of these rows, and
        // the tokens a record does not split are one row that says so.
        let purposes =
            bravebot_agent::breakdown::PurposeRows::of(self.tokens, &self.split.purposes);
        if !purposes.is_empty() {
            for (purpose, tokens) in &purposes.rows {
                lines.push(crate::status::Line::new(
                    &bravebot_session::stats::purpose_word(*purpose),
                    crate::status::tokens(*tokens),
                ));
            }
            if purposes.unsplit > 0 {
                lines.push(
                    crate::status::Line::new("", crate::status::tokens(purposes.unsplit))
                        .with_note(t!(cost_purpose_unsplit)),
                );
            }
        }

        // What the services said the requests cost, where they said (SESSION-43). Display only.
        if let Some(sentence) = bravebot_session::stats::reported_cost_sentence(self.split.cost) {
            lines.push(crate::status::Line::new(t!(cost_reported), sentence));
        }

        // The cache misses whose cause no driver-owned fact explains, when the session has any
        // misses (SESSION-41). Counted per request, so a running turn's requests join it once the
        // turn is charged, like the rows above.
        if let Some(sentence) =
            bravebot_session::stats::unexplained_sentence(self.split.cache_misses)
        {
            lines.push(crate::status::Line::new(t!(cost_cache_misses), sentence));
        }

        self.report(crate::status::Report { lines });
    }

    /// Say which language servers the session has started, as `/lsp` does (CMD-29).
    ///
    /// Read from the list the panel reads, which holds the programs the person approved and not
    /// anything a server said, so what is said has no word of a server's in it. What each is said to
    /// do is what approving one meant (LSP-5) and how long it lasts (LSP-8), which is true of all of
    /// them.
    pub fn report_started_language_servers(&mut self) {
        let programs = self.language_servers.programs();
        if programs.is_empty() {
            self.note(t!(lsp_none_started));
            return;
        }
        self.note(t!(lsp_started, count = programs.len()));
        for program in programs {
            self.note(t!(
                lsp_server_running,
                program = crate::render::printable(&program)
            ));
        }
    }

    /// Put what the last request was made of in the transcript, by category (`/context`).
    ///
    /// Read from the view of the request the driver built and the count the server reported for
    /// it, and never from the transcript. Each section is a length in bytes of something the
    /// driver composed or carried, scaled to the measured total, so no row is chosen by reading
    /// what a result says and the section names are fixed words.
    pub fn report_context(&mut self) {
        use bravebot_agent::breakdown::ContextReading;
        use bravebot_agent::request_view::Section;
        let measured = match self.occupancy {
            Occupancy::Measured { used, budget, .. } => Some((used, budget)),
            _ => None,
        };
        let compacted = matches!(self.occupancy, Occupancy::Compacted { .. });
        let (used, rows) = match ContextReading::of(measured, compacted, self.last_request.as_ref())
        {
            ContextReading::NotMeasured => {
                self.note(t!(context_not_measured));
                return;
            }
            ContextReading::Compacted => {
                self.note(t!(context_compacted));
                return;
            }
            ContextReading::NoRequest { .. } => {
                self.note(t!(context_no_request));
                return;
            }
            ContextReading::Measured { used, sections, .. } => (used, sections),
        };

        let mut lines = vec![crate::status::Line::new(
            t!(context_total),
            format!(
                "{} · {}",
                crate::status::tokens(used),
                crate::render::context_reading(self)
            ),
        )];
        for (section, share) in rows {
            let name = match section {
                Section::System => t!(context_section_system),
                Section::Instructions => t!(context_section_instructions),
                Section::Skills => t!(context_section_skills),
                Section::Tools => t!(context_section_tools),
                Section::Typed => t!(context_section_typed),
                Section::Planner => t!(context_section_planner),
                Section::Results => t!(context_section_results),
                Section::Other => t!(context_section_other),
            };
            lines.push(
                crate::status::Line::new(name, crate::status::tokens(share)).with_note(t!(
                    cost_share,
                    percent = bravebot_agent::breakdown::share(share, used)
                )),
            );
        }
        self.report(crate::status::Report { lines });
        self.note(t!(context_approximate));
    }
}
