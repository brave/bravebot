//! `bravebot stats confirm [<record>] --task <word> --milestone <word> --revision <word> --outcome
//! <finished|failed|stopped> [--at <seconds>]`: the person's confirmation of what a swarm run
//! reached, written beside its record (CLI-44).
//!
//! The record of a swarm run is written by the run alone (DELEGATE-64) and holds no outcome, no
//! milestone and no confirmation. This command writes the person's own typed values to a second
//! file next to it, `<run>.confirm.json`, and nothing else: no value is read from the record
//! except to check that it is one, and no model text reaches the file. A word that holds anything
//! a terminal would act on, is empty or is past 60 characters is refused and not cleaned, so what
//! is stored is what was typed.

use crate::exit::{Ending, fail};
use bravebot_i18n::t;
use bravebot_session::compare::Outcome;
use bravebot_session::recorded::{
    Confirmation, confirmation_path, is_a_record, latest_record, resolved,
};
use std::io::Write;
use std::path::Path;
use std::process::ExitCode;

/// What was asked for, once the words are read.
#[derive(Debug, PartialEq, Eq)]
struct Request {
    /// The record's path, or a run's id as it is named in the swarm-runs directory. None names the
    /// latest record in that directory.
    record: Option<String>,
    task: String,
    milestone: String,
    revision: String,
    outcome: Outcome,
    /// Seconds from the start of the run to the moment the person confirmed the milestone.
    at_seconds: Option<u64>,
}

/// `bravebot stats confirm ...`, after `confirm`.
pub(crate) fn command(args: &[String]) -> ExitCode {
    let Some(request) = read(args) else {
        return fail(Ending::Argument, t!(confirm_usage));
    };
    let Some(typed) = Confirmation::typed(
        &request.task,
        &request.milestone,
        &request.revision,
        request.outcome,
        request
            .at_seconds
            .and_then(|seconds| seconds.checked_mul(1000)),
    ) else {
        return fail(Ending::Argument, t!(confirm_word_refused));
    };
    let (path, named_by_latest) = match &request.record {
        Some(record) => (resolved(Path::new(record)), false),
        None => {
            let Some(latest) = latest_record() else {
                return fail(Ending::Argument, t!(confirm_no_record));
            };
            (latest, true)
        }
    };
    let Some(text) = crate::compare::read_file(&path) else {
        return fail(Ending::Argument, t!(confirm_record_unreadable));
    };
    if !is_a_record(&text) {
        return fail(Ending::Argument, t!(confirm_not_a_record));
    }
    let sidecar = confirmation_path(&path);
    if bravebot_agent::home::replace(&sidecar, typed.text()).is_err() {
        return fail(Ending::Failed, t!(confirm_not_written));
    }
    let line = match typed.confirmed_ms {
        Some(ms) => t!(
            confirm_done_at,
            task = typed.task,
            milestone = typed.milestone,
            revision = typed.revision,
            outcome = outcome_word(typed.outcome),
            seconds = ms / 1000
        ),
        None => t!(
            confirm_done,
            task = typed.task,
            milestone = typed.milestone,
            revision = typed.revision,
            outcome = outcome_word(typed.outcome)
        ),
    };
    // A closed stdout is a caller that stopped reading, as it is for the comparison.
    let mut out = std::io::stdout().lock();
    if named_by_latest {
        let id = path
            .file_stem()
            .map(|stem| stem.to_string_lossy().into_owned())
            .unwrap_or_default();
        #[expect(
            clippy::let_underscore_must_use,
            reason = "a caller that stopped reading is not a failure of the confirmation, which is written"
        )]
        let _ = writeln!(out, "{}", t!(confirm_latest, id = id));
    }
    #[expect(
        clippy::let_underscore_must_use,
        reason = "a caller that stopped reading is not a failure of the confirmation, which is written"
    )]
    let _ = writeln!(out, "{line}");
    ExitCode::SUCCESS
}

/// The command-line word of an outcome, as the person typed it.
fn outcome_word(outcome: Outcome) -> &'static str {
    match outcome {
        Outcome::Finished => "finished",
        Outcome::Failed => "failed",
        Outcome::Stopped => "stopped",
    }
}

/// The record, which may be left out, and each flag once, in any order. A repeated flag, a missing
/// part, a word that opens with `-` where a value belongs, an outcome that is not one of the three
/// words, a time that is not
/// a whole number of seconds above zero whose milliseconds fit in a number, and a `finished`
/// outcome with no time are refused.
fn read(words: &[String]) -> Option<Request> {
    let mut record = None;
    let mut task = None;
    let mut milestone = None;
    let mut revision = None;
    let mut outcome = None;
    let mut at_seconds = None;
    let mut rest = words.iter();
    while let Some(word) = rest.next() {
        let mut value = |slot: &mut Option<String>| -> Option<()> {
            let next = rest.next()?;
            if slot.is_some() || next.starts_with('-') {
                return None;
            }
            *slot = Some(next.clone());
            Some(())
        };
        match word.as_str() {
            "--task" => value(&mut task)?,
            "--milestone" => value(&mut milestone)?,
            "--revision" => value(&mut revision)?,
            "--outcome" => {
                let mut said = None;
                value(&mut said)?;
                if outcome.is_some() {
                    return None;
                }
                outcome = Some(match said?.as_str() {
                    "finished" => Outcome::Finished,
                    "failed" => Outcome::Failed,
                    "stopped" => Outcome::Stopped,
                    _ => return None,
                });
            }
            "--at" => {
                let mut said = None;
                value(&mut said)?;
                if at_seconds.is_some() {
                    return None;
                }
                let seconds: u64 = said?.parse().ok()?;
                seconds.checked_mul(1000)?;
                at_seconds = Some(seconds).filter(|seconds| *seconds > 0);
                at_seconds?;
            }
            named if !named.starts_with('-') && !named.is_empty() && record.is_none() => {
                record = Some(named.to_string());
            }
            _ => return None,
        }
    }
    let outcome = outcome?;
    if outcome == Outcome::Finished && at_seconds.is_none() {
        return None;
    }
    Some(Request {
        record,
        task: task?,
        milestone: milestone?,
        revision: revision?,
        outcome,
        at_seconds,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(line: &str) -> Vec<String> {
        line.split_whitespace().map(str::to_string).collect()
    }

    /// Each part is required once, in any order; `finished` needs the time, and `failed` and
    /// `stopped` may do without it.
    ///
    /// Rejects: a reader that takes a flag twice and keeps the last, a `finished` with no time (a
    /// confirmation of nothing), an outcome word it does not know, a zero or negative or fractional
    /// time, and a value that is the next flag.
    #[test]
    fn each_part_is_read_once_and_a_finished_run_needs_its_time() {
        let expected = Some(Request {
            record: Some("r.jsonl".to_string()),
            task: "fix".to_string(),
            milestone: "green".to_string(),
            revision: "abc".to_string(),
            outcome: Outcome::Finished,
            at_seconds: Some(90),
        });
        assert_eq!(
            read(&words(
                "r.jsonl --task fix --milestone green --revision abc --outcome finished --at 90"
            )),
            expected
        );
        assert_eq!(
            read(&words(
                "--at 90 --outcome finished --revision abc --milestone green --task fix r.jsonl"
            )),
            expected
        );
        assert!(
            read(&words(
                "r.jsonl --task fix --milestone green --revision abc --outcome failed"
            ))
            .is_some_and(|request| request.at_seconds.is_none())
        );
        assert!(
            read(&words(
                "--task fix --milestone green --revision abc --outcome failed"
            ))
            .is_some_and(|request| request.record.is_none())
        );
        for muddled in [
            "r.jsonl --task fix --milestone green --revision abc --outcome finished",
            "r.jsonl --task fix --task fix --milestone green --revision abc --outcome failed",
            "r.jsonl --task fix --milestone green --revision abc --outcome done --at 9",
            "r.jsonl --task fix --milestone green --revision abc --outcome finished --at 0",
            "r.jsonl --task fix --milestone green --revision abc --outcome finished --at -3",
            "r.jsonl --task fix --milestone green --revision abc --outcome finished --at 1.5",
            "r.jsonl --task fix --milestone green --revision abc --outcome finished --at 18446744073709552",
            "r.jsonl --task --milestone green --revision abc --outcome failed",
            "r.jsonl --task fix --milestone green --outcome failed",
            "a b --task fix --milestone green --revision abc --outcome failed",
        ] {
            assert_eq!(read(&words(muddled)), None, "{muddled}");
        }
    }
}
