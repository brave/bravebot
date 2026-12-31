//! DELEGATE-83, INCOG-3: an incognito run held to an organization writes no swarm record.
//!
//! A binary of its own because engaging incognito lasts for the life of the process, and because
//! it moves the state directory by an environment variable.
#![cfg(unix)]

#[path = "../test-support/checks.rs"]
mod checks;
use checks::{Fixture, reply_with, say};

/// Rejects: a record written by an incognito run, which would outlast it.
#[test]
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn an_incognito_run_held_to_an_organization_writes_no_record() {
    bravebot_core::incognito::engage();
    let state = checks::mock_model::Scratch::new("organization-incognito-state");
    // SAFETY: this binary holds one test, and no other thread has started.
    unsafe {
        std::env::set_var(bravebot_agent::home::STATE_VARIABLE, &state.path);
    }
    let mut fixture = Fixture::new("organization-incognito");
    // A workspace reads the state directory as it is made.
    fixture.workspace =
        bravebot_agent::Workspace::new(&fixture.work.path).expect("the workspace again");
    fixture.check = None;
    fixture.organization = Some(bravebot_config::Organization {
        name: "fixers".to_string(),
        agents: vec!["fixer".to_string()],
        max_running: None,
    });

    let ran = fixture.turn(|_| say(reply_with("finished")));
    assert_eq!(ran.models(), ["small"], "the delegate ran");
    assert!(!state.path.join("swarm-runs").exists());
}
