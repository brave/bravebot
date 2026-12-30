//! A one-shot run given `--idempotency-key` (CLI-47): claiming the key before anything is sent,
//! keeping what the run ended with, and saying it again to a later run that asks for the same.

use crate::exit::Ending;
use crate::finish::{say_the_result, stopped_before_the_turn};
use bravebot_i18n::t;
use bravebot_session::idempotency::{self, Claim, Claimed, Outcome, Request};
use std::io::Write;
use std::process::ExitCode;
use std::time::SystemTime;

/// Hold `key` for the run this process is about to make, or return what it is to exit with: the
/// status of the earlier run whose result has been said again, or of a refusal.
///
/// The request is the working directory and the words of the command line, which the person typed.
/// Nothing a file, a tool or a pipe holds is read for it (LABEL-5).
pub(crate) fn claim(key: &str, as_json: bool, draw_the_reply: bool) -> Result<Claim, ExitCode> {
    let refused =
        |ending, message: String| Err(stopped_before_the_turn(as_json, ending, message.as_str()));
    let Some(state) = bravebot_agent::home::writable() else {
        return refused(Ending::Failed, t!(cli_idempotency_key_no_state).to_string());
    };
    let problem = |problem: std::io::Error| {
        t!(cli_idempotency_key_record_problem, problem = problem).to_string()
    };
    let directory = match std::env::current_dir() {
        Ok(directory) => directory,
        Err(err) => return refused(Ending::Failed, problem(err)),
    };
    let arguments: Vec<_> = std::env::args_os().skip(1).collect();
    let request = Request::new(&directory, &arguments);
    let waiting = || eprintln!("{}", t!(cli_idempotency_key_waiting));
    match idempotency::claim(&state, key, &request, expired_before(), waiting) {
        Ok(Claimed::Owner { claim, took_over }) => {
            if took_over {
                eprintln!("{}", t!(cli_idempotency_key_taken_over));
            }
            Ok(claim)
        }
        Ok(Claimed::Replay(outcome)) => Err(replay(&outcome, as_json, draw_the_reply)),
        Ok(Claimed::Conflict) => refused(
            Ending::Conflict,
            t!(cli_idempotency_key_conflict).to_string(),
        ),
        Err(err) => refused(Ending::Failed, problem(err)),
    }
}

/// When a record must have been written since to still hold its key, which the person's retention
/// period says (STATE-4). `None` where the period cannot be determined, so nothing expires.
///
/// Asked here as well as by the sweep, which a run that is answered from a record never starts.
fn expired_before() -> Option<SystemTime> {
    match bravebot_config::Settings::load().retention() {
        bravebot_config::Retention::Days(days) => {
            bravebot_session::retention::cutoff(days, SystemTime::now())
        }
        bravebot_config::Retention::Paused => None,
    }
}

/// Keep what a run ended with, before it is written out, so a caller that stops reading still finds
/// it under its key.
pub(crate) fn keep(claim: &Claim, ending: Ending, replied: bool, result: &str) {
    let outcome = Outcome {
        status: ending.status(),
        result: result.to_string(),
        replied,
    };
    if let Err(problem) = claim.complete(&outcome) {
        eprintln!("{}", t!(cli_idempotency_key_not_kept, problem = problem));
    }
}

/// Say an earlier run's result again and exit as it did, without running anything.
fn replay(outcome: &Outcome, as_json: bool, draw_the_reply: bool) -> ExitCode {
    eprintln!("{}", t!(cli_idempotency_key_replayed));
    if as_json {
        say_the_result(&outcome.result);
    } else {
        say_plainly(
            &mut std::io::stdout().lock(),
            &mut std::io::stderr().lock(),
            outcome,
            draw_the_reply,
        );
    }
    ExitCode::from(outcome.status)
}

/// What a run without `--json` is told of a kept result: the reply on `reply`, and on `beside` why
/// the run did not succeed, under the identifier of its status.
#[expect(
    clippy::let_underscore_must_use,
    reason = "a closed stream is a caller that stopped reading, as it is for a reply"
)]
fn say_plainly(
    reply: &mut impl Write,
    beside: &mut impl Write,
    outcome: &Outcome,
    draw_the_reply: bool,
) {
    let done = outcome.status == Ending::Done.status();
    // Nothing of a reply that is off its schema goes where a pipe would take it for the shape it
    // asked for, and a run that failed before any reply wrote nothing there either.
    let withheld = outcome.status == Ending::Schema.status() || !outcome.replied;
    if !withheld {
        let text = outcome.text("reply").unwrap_or_default();
        if draw_the_reply {
            let _ = writeln!(reply, "{}", crate::progress::printable_lines(&text));
        } else {
            let _ = writeln!(reply, "{text}");
        }
    }
    if let (Some(identifier), Some(message)) = (
        outcome.text("identifier"),
        outcome.text("message").filter(|_| !done),
    ) {
        let message = crate::progress::printable_lines(&message);
        let _ = writeln!(beside, "{identifier}: {message}");
    }
}

#[cfg(test)]
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
mod tests {
    use super::*;

    fn said(ending: Ending, replied: bool, result: &str) -> (String, String) {
        let outcome = Outcome {
            status: ending.status(),
            result: result.to_string(),
            replied,
        };
        let (mut reply, mut beside) = (Vec::new(), Vec::new());
        say_plainly(&mut reply, &mut beside, &outcome, false);
        (
            String::from_utf8(reply).expect("utf-8"),
            String::from_utf8(beside).expect("utf-8"),
        )
    }

    /// A retry whose output differed from the first run's would be read as another outcome.
    #[test]
    fn a_kept_reply_is_said_again_and_a_failure_says_why() {
        assert_eq!(
            said(
                Ending::Done,
                true,
                r#"{"reply":"all done","identifier":null,"message":null}"#
            ),
            ("all done\n".to_string(), String::new())
        );
        assert_eq!(
            said(
                Ending::Refused,
                true,
                r#"{"reply":"partly","identifier":"BB1004","message":"a write was refused"}"#
            ),
            (
                "partly\n".to_string(),
                "BB1004: a write was refused\n".to_string()
            )
        );
        assert_eq!(
            said(
                Ending::Failed,
                false,
                r#"{"reply":"","identifier":"BB1001","message":"it broke"}"#
            ),
            (String::new(), "BB1001: it broke\n".to_string())
        );
    }

    /// A manifest answer is a slot released as it came, so a terminal would act on what is in it.
    #[test]
    fn a_reply_said_again_to_a_terminal_writes_no_control_character_raw() {
        let outcome = Outcome {
            status: Ending::Refused.status(),
            result: r#"{"reply":"a\u001b[2J\nb","identifier":"BB1004","message":"c\u001b]0;d"}"#
                .to_string(),
            replied: true,
        };
        let (mut reply, mut beside) = (Vec::new(), Vec::new());
        say_plainly(&mut reply, &mut beside, &outcome, true);
        assert!(!reply.contains(&0x1b) && !beside.contains(&0x1b));
        assert_eq!(reply.iter().filter(|&&byte| byte == b'\n').count(), 2);
    }

    /// A script would otherwise be handed on retry the reply the first run withheld from it.
    #[test]
    fn a_reply_off_its_schema_stays_off_stdout_when_said_again() {
        let (reply, _) = said(
            Ending::Schema,
            true,
            r#"{"reply":"not the shape","identifier":"BB1006","message":"off"}"#,
        );
        assert_eq!(reply, "");
    }
}
