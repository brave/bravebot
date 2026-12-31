//! BACKEND-83: the sign-in a turn runs says why it is run, shows what the AWS CLI writes as it
//! arrives, and ends on a stop key.

use super::*;
use crate::app::turns::{follow_sign_in, sign_in_beside_a_turn};
use bravebot_agent::backend::{AwsCredentialError, AwsStopped};
use std::sync::mpsc;
use std::time::{Duration, Instant};

/// Whether `said` is on the transcript.
fn says(session: &Session, said: &str) -> bool {
    session.transcript.iter().any(|entry| entry.text == said)
}

/// The URL and the code have to be on screen while the CLI is still waiting on them: the stand-in
/// here finishes only once a drawn frame has seen its line. Nothing is asked first, so the reason
/// and the command are what tell the person why a browser opened.
#[test]
fn a_line_of_the_sign_in_is_shown_before_it_ends_under_why_it_runs() {
    let mut session = a_turn_running_on("first");
    let cancel = Cancel::new();
    let (shown, seen) = mpsc::channel::<()>();
    let began = Instant::now();

    let finished = follow_sign_in(
        &mut session,
        &cancel,
        "aws sso login --profile work",
        move |say, _| {
            say("open https://device.example and enter ABCD-EFGH".to_string());
            seen.recv_timeout(Duration::from_secs(20))
                .map_err(|_| AwsStopped::Cancelled)
        },
        |session| {
            if says(session, "open https://device.example and enter ABCD-EFGH") {
                #[expect(
                    clippy::let_underscore_must_use,
                    reason = "the stand-in drops its receiver when it ends, and a later frame still sees the line"
                )]
                let _ = shown.send(());
            }
            assert!(began.elapsed() < Duration::from_secs(30), "never ended");
            std::thread::sleep(Duration::from_millis(5));
            Ok(())
        },
    );

    assert!(finished);
    assert!(says(&session, t!(sign_in_again_explained)));
    assert!(says(&session, "  aws sso login --profile work"));
    assert!(says(&session, t!(session_signing_in)));
}

/// A stop key is the only way out of a sign-in the browser was closed on, since the terminal is raw
/// and the CLI is in a process group of its own, so no signal reaches it.
#[test]
fn a_stop_key_ends_the_sign_in() {
    let mut session = a_turn_running_on("first");
    let cancel = Cancel::new();

    let finished = follow_sign_in(
        &mut session,
        &cancel,
        "aws sso login",
        |_, stop| {
            let began = Instant::now();
            while !stop.stopped() {
                if began.elapsed() > Duration::from_secs(10) {
                    // A sign-in nobody stopped would end signed in, which the assertion below shows.
                    return Ok(());
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            Err(AwsStopped::Cancelled)
        },
        |_| {
            cancel.cancel();
            Ok(())
        },
    );

    assert!(!finished);
}

/// A sign-in holds a turn, so what is typed during it does what it does during the turn: a command
/// is carried out, and Ctrl-Enter queues the line and stops the turn.
#[test]
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn a_command_and_a_send_now_typed_during_the_sign_in_are_carried_out() {
    if !crate::test_profile::in_isolated_profile() {
        return;
    }
    the_profiles_state_directory();
    let mut session = a_turn_running_on("first");
    let cancel = Cancel::new();
    let mut terminal = Terminal::with_options(
        CrosstermBackend::new(io::stdout()),
        ratatui::TerminalOptions {
            viewport: ratatui::Viewport::Fixed(ratatui::layout::Rect::new(0, 0, 60, 12)),
        },
    )
    .expect("a terminal");
    let mut typed: Vec<_> = "/status"
        .chars()
        .map(|c| TermEvent::Key(key(KeyCode::Char(c))))
        .collect();
    typed.push(TermEvent::Key(key(KeyCode::Enter)));
    typed.extend(
        "second"
            .chars()
            .map(|c| TermEvent::Key(key(KeyCode::Char(c)))),
    );
    typed.push(TermEvent::Key(KeyEvent::new(
        KeyCode::Enter,
        KeyModifiers::CONTROL,
    )));
    // The read after the last key fails, which ends a sign-in that no key has stopped.
    let _held = crate::input::script::hold(typed);
    let reports_before = session.transcript.len();

    let finished = nothing_beside(|beside| {
        sign_in_beside_a_turn(
            &mut terminal,
            &mut session,
            &cancel,
            beside,
            "aws sso login",
            |_, stop| {
                let began = Instant::now();
                while !stop.stopped() && began.elapsed() < Duration::from_secs(10) {
                    std::thread::sleep(Duration::from_millis(5));
                }
                Err(AwsStopped::Cancelled)
            },
        )
    });

    assert!(!finished);
    assert!(cancel.is_cancelled(), "Ctrl-Enter did not stop the turn");
    assert!(
        session.transcript[reports_before..]
            .iter()
            .any(|entry| entry.text.starts_with("Session id")),
        "/status reported nothing: {:?}",
        said_in_the_transcript(&session)
    );
}

/// Without the reason a person cannot tell why the sign-in did not work or what to fix.
#[test]
fn a_failed_sign_in_says_why_and_does_not_finish() {
    let mut session = a_turn_running_on("first");
    let failure = AwsCredentialError::Refused {
        detail: "no such profile".to_string(),
    };
    let said = failure.to_string();

    let finished = follow_sign_in(
        &mut session,
        &Cancel::new(),
        "aws sso login",
        move |_, _| Err(AwsStopped::Failed(failure)),
        |_| {
            std::thread::sleep(Duration::from_millis(5));
            Ok(())
        },
    );

    assert!(!finished);
    assert!(says(&session, &said), "{said} was not said");
}
