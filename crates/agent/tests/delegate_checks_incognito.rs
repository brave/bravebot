//! DELEGATE-79, INCOG-3: an incognito session runs a delegate's check and writes no record of it.
//!
//! A binary of its own because engaging incognito lasts for the life of the process.
#![cfg(unix)]

#[path = "../test-support/checks.rs"]
mod checks;
use checks::{Fixture, writes};

/// Rejects: a record written by an incognito session, which would outlast it.
#[test]
fn an_incognito_session_checks_a_delegate_and_records_nothing() {
    bravebot_core::incognito::engage();
    let fixture = Fixture::new("checks-incognito");

    let ran = fixture.turn(writes());
    assert!(ran.planner_read("The check the person set for it passed"));
    assert!(!fixture.home.path.join("delegate-outcomes").exists());
}
