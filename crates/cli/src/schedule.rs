//! `bravebot schedule`: the terminal's side of the command (CLI-42).
//!
//! The entries, the scheduler's files and the record of each firing are `bravebot-schedule`, which
//! returns the lines a subcommand says and how it ended. This file reads what only the command
//! line knows (the permission flags the line carried, whether a person is at a terminal, the
//! current directory), prints the lines, and maps the ending to a status.

use crate::exit::{Ending, fail};
use bravebot_schedule::{Context, Mode, Outcome, Reply, TypedLine, ignored};
use std::io::{IsTerminal, Write};
use std::process::ExitCode;

/// The permission flags the command line carried. `main` takes them out of every command line
/// before dispatching, so `add` reads them here and every other word refuses them.
pub(crate) struct Typed {
    /// The flag that answers every question, as it was spelled, where one was typed.
    pub(crate) bypass: Option<&'static str>,
    pub(crate) starts_in: Option<bravebot_agent::PermissionMode>,
}

impl Typed {
    /// The mode an entry holds, or `None` where the flags cannot be one: `--auto` needs a
    /// classifier a recurring run has no way to be watched through, and the combined flag also
    /// switches off the sandbox, which the entry has no way to say.
    fn mode(&self) -> Option<Mode> {
        match (self.bypass, self.starts_in) {
            (None, None) => Some(Mode::Read),
            (None, Some(bravebot_agent::PermissionMode::AcceptEdits)) => Some(Mode::AcceptEdits),
            (Some(flag), None) if flag == crate::flags::SKIP_PERMISSIONS => Some(Mode::Bypass),
            _ => None,
        }
    }
}

/// `bravebot schedule ...`, after `schedule`.
pub(crate) fn command(args: &[String], typed: &Typed) -> ExitCode {
    // A person at a terminal wrote this line. A run's tool has no terminal, so nothing a turn runs
    // can add an entry (CLI-42).
    let at_a_terminal = std::io::stdin().is_terminal() && std::io::stderr().is_terminal();
    let context = Context {
        typed: at_a_terminal.then(TypedLine::of_a_person),
        mode: typed.mode(),
        flags_typed: typed.bypass.is_some() || typed.starts_in.is_some(),
        project: std::env::current_dir().ok(),
    };
    finish(bravebot_schedule::command(args, &context))
}

/// The stored entry the running process was fired for (SCHEDULE-2).
pub(crate) fn firing() -> Option<String> {
    bravebot_schedule::fired_for(std::env::var(bravebot_schedule::firing::FIRING_VARIABLE).ok())
}

/// Whether this scheduled firing opted into `--quiet` marker evaluation (SCHEDULE-9).
pub(crate) fn quiet_firing(fired: Option<&str>) -> bool {
    let quiet_env = std::env::var(bravebot_schedule::firing::QUIET_VARIABLE).ok();
    bravebot_schedule::is_quiet_firing(fired, quiet_env.as_deref())
}

/// What a capped entry's firing may spend, which `run-now` put in the child's environment, or
/// `None` for a run that is not a firing or whose entry has no cap (SCHEDULE-14).
pub(crate) fn allowance(fired: Option<&str>) -> Option<bravebot_config::limit::Limit> {
    fired?;
    let value = std::env::var(bravebot_schedule::firing::ALLOWANCE_VARIABLE).ok()?;
    bravebot_schedule::allowance::granted(&value)
}

/// `task` held to what a capped entry's firing was given (SCHEDULE-14). A token allowance lowers
/// the run's token limit to it, or leaves the person's own `--max-tokens` where that is lower. A
/// credit allowance is a session spend limit, which a run with nobody to ask is stopped by (TURN-8).
pub(crate) fn held_to(
    mut task: bravebot_agent::turn::Task,
    granted: bravebot_config::limit::Limit,
) -> bravebot_agent::turn::Task {
    match granted.unit {
        bravebot_config::limit::Unit::Tokens => {
            task.limits.tokens = Some(
                task.limits
                    .tokens
                    .map_or(granted.figure, |own| own.min(granted.figure)),
            );
            task
        }
        bravebot_config::limit::Unit::Credits => task.with_spend_limit(
            bravebot_agent::spend_limit::SpendLimit::new(Some(granted)),
            0,
        ),
    }
}

/// Write what this firing spent to the file `run-now` named, as two numbers and nothing else, so
/// the driver settles the entry's ledger from counts and never from what the run printed
/// (SCHEDULE-14). A firing with no such file has nothing to write.
pub(crate) fn write_usage(fired: Option<&str>, tokens: u64, credits: u64) {
    if fired.is_none() {
        return;
    }
    let Some(path) = std::env::var_os(bravebot_schedule::firing::USAGE_VARIABLE) else {
        return;
    };
    if let Err(error) = bravebot_agent::home::replace(
        std::path::Path::new(&path),
        bravebot_schedule::allowance::usage_text(tokens, credits),
    ) {
        eprintln!("{error}");
    }
}

/// Keep the question a firing of `id` stopped at, where it stopped at one, and say so on stderr.
pub(crate) fn record_firing(id: &str, asked: Option<&bravebot_core::ask::Asking>) {
    if let Some(sentence) = bravebot_schedule::record_firing(id, asked) {
        eprintln!("{sentence}");
    }
}

/// Print what a subcommand said and return the status it ended with.
fn finish(reply: Reply) -> ExitCode {
    let mut out = std::io::stdout().lock();
    for text in &reply.out {
        ignored(writeln!(out, "{text}"));
    }
    drop(out);
    // A delivery that did not complete is said here and changes nothing below (SCHEDULE-7).
    if let Some(notice) = &reply.notice {
        eprintln!("{notice}");
    }
    let ending = match reply.outcome {
        Outcome::Done => return ExitCode::SUCCESS,
        Outcome::Argument => Ending::Argument,
        Outcome::Refused => Ending::Refused,
        Outcome::Failed => Ending::Failed,
    };
    match reply.err {
        Some(message) => fail(ending, message),
        None => ending.code(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_allowance_a_firing_was_given_lowers_what_the_run_may_spend_and_never_raises_it() {
        use bravebot_agent::turn::Task;
        use bravebot_config::limit::Limit;
        let tokens = |task: &Task| task.limits.tokens;
        let held = held_to(Task::new("p"), Limit::tokens(900));
        assert_eq!(tokens(&held), Some(900));
        let mut lower = Task::new("p");
        lower.limits.tokens = Some(400);
        assert_eq!(tokens(&held_to(lower, Limit::tokens(900))), Some(400));
        let mut higher = Task::new("p");
        higher.limits.tokens = Some(5000);
        assert_eq!(tokens(&held_to(higher, Limit::tokens(900))), Some(900));
        let credits = held_to(Task::new("p"), Limit::credits(3));
        assert_eq!(credits.spend_limit.limit(), Some(Limit::credits(3)));
        assert_eq!(tokens(&credits), None);
        assert_eq!(held.spend_limit.limit(), None);
    }

    #[test]
    fn the_mode_is_read_only_unless_a_flag_was_typed() {
        use bravebot_agent::PermissionMode;
        let typed = |bypass, starts_in| Typed { bypass, starts_in }.mode();
        assert_eq!(typed(None, None), Some(Mode::Read));
        assert_eq!(
            typed(None, Some(PermissionMode::AcceptEdits)),
            Some(Mode::AcceptEdits)
        );
        assert_eq!(
            typed(Some(crate::flags::SKIP_PERMISSIONS), None),
            Some(Mode::Bypass)
        );
        // The combined flag unconfines the sandbox as well, which an entry cannot say, and the
        // auto mode has no classifier to answer a run nobody starts by hand.
        assert_eq!(
            typed(Some(crate::flags::BYPASS_APPROVALS_AND_SANDBOX), None),
            None
        );
        assert_eq!(typed(None, Some(PermissionMode::Auto)), None);
    }

    #[test]
    fn the_flags_an_entry_stores_are_the_ones_the_command_line_spells() {
        assert_eq!(Mode::Read.flag(), None);
        assert_eq!(Mode::AcceptEdits.flag(), Some(crate::flags::ACCEPT_EDITS));
        assert_eq!(Mode::Bypass.flag(), Some(crate::flags::SKIP_PERMISSIONS));
    }

    #[test]
    fn an_outcome_maps_to_the_exit_status() {
        let said = |outcome, err: Option<&str>| {
            finish(Reply {
                outcome,
                out: Vec::new(),
                err: err.map(str::to_string),
                notice: None,
            })
        };
        assert_eq!(said(Outcome::Done, None), ExitCode::SUCCESS);
        assert_eq!(said(Outcome::Failed, None), ExitCode::FAILURE);
        assert_eq!(said(Outcome::Argument, Some("x")), Ending::Argument.code());
        assert_eq!(said(Outcome::Refused, Some("x")), Ending::Refused.code());
        assert_eq!(said(Outcome::Failed, Some("x")), Ending::Failed.code());
    }
}
