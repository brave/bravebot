//! What each tick of a loop did, and a report of where a loop stopped getting anywhere (LOOP-19).
//!
//! Measurement only. Nothing here ends a loop, delays one or chooses a tick's line: stopping stays
//! with the person (`/loop stop`) and with a turn's own `schedule_next` verdict
//! ([SCHED-4](../../../docs/specs/tools/schedule-next.md#SCHED-4)). The figures are the driver's own
//! counters for a finished turn: the tokens it spent and the calls it made, never a byte a model or
//! a program wrote. So the evidence is trusted, and a report written from it by a processor is
//! quarantined text that goes to a screen and no further.

use crate::outcome::Work;
use crate::processor::{self, Chat, ProcessorError};
use bravebot_aichat::protocol::Usage;
use bravebot_core::event::{Event, Sink};
use bravebot_core::label::Label;
use bravebot_core::policy::Policy;
use bravebot_core::slot::{SlotId, SlotStore};
use bravebot_core::value::Labelled;
use std::fmt;

/// How the last program a tick ran ended, as the driver saw it.
///
/// Read from the exit status the driver already keeps ([`Work::last_command_failed`]) and never from
/// what the program printed. A program of any kind counts, since the driver does not know which of
/// them was a test. A line left running in the background has no exit status where its call ends.
/// The driver may learn one later in the tick, but the record does not take it, so the line is
/// [`Check::NotEnded`] and never [`Check::Passed`] ([`Work::last_command_not_ended`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Check {
    /// The tick ran no program.
    NotRun,
    /// The last program the tick ran exited with status 0.
    Passed,
    /// The last program the tick ran ended badly (OPEN-1).
    Failed,
    /// The last program the tick ran was started in the background, or moved to it, and had no
    /// exit status where its call ended. The record does not take a status learned later.
    NotEnded,
}

impl fmt::Display for Check {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::NotRun => "no program run",
            Self::Passed => "last program passed",
            Self::Failed => "last program failed",
            Self::NotEnded => "last program not ended",
        })
    }
}

/// What one tick of one loop did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TickEvidence {
    /// The loop this tick belongs to, as `/loop` numbers it.
    pub loop_number: usize,
    /// Which tick of that loop this was, the first being 1.
    pub tick: usize,
    /// Every token the tick's turn spent, as the services counted them.
    pub tokens: u64,
    /// Calls in the turn that changed a file and were allowed to.
    pub accepted_edits: usize,
    /// How the last program the turn ran ended.
    pub check: Check,
}

impl TickEvidence {
    /// The evidence of a finished turn from the counters the driver kept for it.
    pub fn of_turn(loop_number: usize, tick: usize, tokens: u64, work: Work) -> Self {
        let check = if work.commands == 0 {
            Check::NotRun
        } else if work.last_command_not_ended {
            Check::NotEnded
        } else if work.last_command_failed {
            Check::Failed
        } else {
            Check::Passed
        };
        Self {
            loop_number,
            tick,
            tokens,
            accepted_edits: work.writes,
            check,
        }
    }
}

/// Figures added over a run of ticks. A tick is one turn, so `ticks` is also the turn count.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Tally {
    /// Ticks, which is turns.
    pub ticks: usize,
    /// Tokens spent.
    pub tokens: u64,
    /// Accepted edits.
    pub accepted_edits: usize,
    /// Ticks whose last program passed.
    pub passed: usize,
    /// Ticks whose last program failed.
    pub failed: usize,
    /// Ticks that ran no program.
    pub not_run: usize,
    /// Ticks whose last program had not ended, because it was left running in the background.
    pub not_ended: usize,
}

impl Tally {
    fn add(&mut self, tick: &TickEvidence) {
        self.ticks = self.ticks.saturating_add(1);
        self.tokens = self.tokens.saturating_add(tick.tokens);
        self.accepted_edits = self.accepted_edits.saturating_add(tick.accepted_edits);
        let kind = match tick.check {
            Check::Passed => &mut self.passed,
            Check::Failed => &mut self.failed,
            Check::NotRun => &mut self.not_run,
            Check::NotEnded => &mut self.not_ended,
        };
        *kind = kind.saturating_add(1);
    }
}

/// The whole of a loop's evidence, and the part of it after a ceiling.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Summary {
    /// The last tick that was known to be able to improve anything.
    pub ceiling: usize,
    /// Every tick recorded.
    pub whole: Tally,
    /// The ticks after the ceiling: the work a loop did past the point where it could gain.
    pub after_ceiling: Tally,
}

impl Summary {
    /// The figures as lines of text, which is all a report is written from.
    pub fn describe(&self) -> String {
        let line = |name: &str, tally: &Tally| {
            format!(
                "{name}: {} ticks, {} tokens, {} accepted edits, {} ticks whose last program passed, \
                 {} failed, {} that ran none, {} whose last program had not ended",
                tally.ticks,
                tally.tokens,
                tally.accepted_edits,
                tally.passed,
                tally.failed,
                tally.not_run,
                tally.not_ended
            )
        };
        format!(
            "Improvement ceiling: tick {}\n{}\n{}",
            self.ceiling,
            line("All ticks", &self.whole),
            line("Ticks after the ceiling", &self.after_ceiling)
        )
    }
}

/// The evidence of a loop's ticks, in the order they ended.
#[derive(Debug, Clone, Default)]
pub struct Ledger {
    ticks: Vec<TickEvidence>,
}

impl Ledger {
    /// Keep one tick's evidence and put it in the trail.
    ///
    /// Takes nothing back out of the sink and returns nothing a caller could branch on.
    pub fn record<S: Sink>(&mut self, sink: &mut S, evidence: TickEvidence) {
        sink.emit(Event::GatePassed {
            gate: "loop_evidence",
            detail: format!(
                "loop {} tick {}: {} tokens, {} accepted edits, {}, labelled {}",
                evidence.loop_number,
                evidence.tick,
                evidence.tokens,
                evidence.accepted_edits,
                evidence.check,
                Label::trusted_public()
            ),
        });
        self.ticks.push(evidence);
    }

    /// The evidence kept, oldest first.
    pub fn ticks(&self) -> &[TickEvidence] {
        &self.ticks
    }

    /// The figures over every tick, and over those numbered after `ceiling`.
    pub fn summary(&self, ceiling: usize) -> Summary {
        let mut summary = Summary {
            ceiling,
            ..Summary::default()
        };
        for tick in &self.ticks {
            summary.whole.add(tick);
            if tick.tick > ceiling {
                summary.after_ceiling.add(tick);
            }
        }
        summary
    }
}

/// What the person is asked to read the figures as.
const INSTRUCTION: &str = "The document lists, for one repeating prompt, how many ticks ran, \
how many tokens they spent, how many edits were accepted and how the last program of each tick \
ended, in total and for the ticks after the improvement ceiling. In three sentences or fewer, say \
whether the loop kept spending after the ceiling and how much. Do not recommend stopping.";

/// Why a report was not made.
#[derive(Debug)]
pub enum ReportError {
    /// The figures could not be put in a slot.
    Slot(String),
    /// The processor was refused or failed.
    Processor(ProcessorError),
}

impl fmt::Display for ReportError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Slot(why) => write!(f, "{why}"),
            Self::Processor(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for ReportError {}

/// A report a processor wrote, still quarantined.
pub struct Reported {
    /// What the processor said, labelled as a processor's output is. `None` where it said nothing.
    pub text: Option<Labelled<String>>,
    /// What the request cost.
    pub usage: Usage,
}

impl Reported {
    /// The report as text for a screen. Released for display alone: the caller has nowhere to send
    /// it, and nothing in the driver reads it.
    pub fn for_display<S: Sink>(self, policy: &mut Policy<'_, S>) -> Option<String> {
        let text = self.text?;
        let proof =
            policy.authorise_display_release("a loop saturation report shown to the person");
        Some(text.declassify(&proof))
    }
}

/// Ask a processor to write the figures up. One request, no tools, no memory of the session.
///
/// The request is the only cost of the report, and it is made only where this is called.
pub fn report<S: Sink>(
    policy: &mut Policy<'_, S>,
    chat: &mut Chat<'_>,
    summary: &Summary,
) -> Result<Reported, ReportError> {
    let mut slots = SlotStore::new();
    let figures = SlotId::new("loop_evidence");
    slots
        .writer_for(figures.clone(), Label::trusted_public())
        .and_then(|writer| writer.write(summary.describe()))
        .map_err(|e| ReportError::Slot(e.to_string()))?;
    let words = Labelled::trusted(INSTRUCTION.to_string());
    let spec = policy
        .before_processor(
            "a loop saturation report",
            std::slice::from_ref(&figures),
            &words,
            None,
            &slots,
        )
        .map_err(|denial| ReportError::Processor(denial.into()))?;
    let done = processor::run(policy, chat, &slots, &spec).map_err(ReportError::Processor)?;
    Ok(Reported {
        text: done.document.or(done.note),
        usage: done.usage,
    })
}
