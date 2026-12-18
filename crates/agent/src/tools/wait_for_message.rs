//! `wait_for_message`: a peer of a shared-goal board waits, for a bounded time, for a message from
//! another peer (DELEGATE-55).
//!
//! The wait sleeps on the team's mailbox under its own lock and is woken by the condition variable
//! a delivery signals, so nothing polls the inbox. It ends in one of three ways, and says which:
//! `message`, `timeout` or `cancelled`. It takes nothing out of the inbox: a message that ends the
//! wait is given to the delegate once, with its next request, as any other is, and one still held
//! when the delegate is cancelled stays held. It runs no tool, starts no task and widens nothing,
//! so what it reads is a number the driver bounds and nothing a peer wrote.

use super::{Produced, Tools};
use bravebot_core::message::{DEFAULT_WAIT_SECONDS, MOST_WAIT_SECONDS};
use serde_json::Value;
use std::time::Duration;

/// How long one second of a wait is. A test sets it small, on its own thread, so a wait that ends in
/// a timeout does not hold the suite for seconds.
#[cfg(not(test))]
fn one_second() -> Duration {
    Duration::from_secs(1)
}

#[cfg(test)]
thread_local! {
    pub(crate) static ONE_SECOND: std::cell::Cell<Duration> =
        const { std::cell::Cell::new(Duration::from_secs(1)) };
}

#[cfg(test)]
fn one_second() -> Duration {
    ONE_SECOND.with(std::cell::Cell::get)
}

/// Wait for a message to this delegate's task and say how the wait ended.
///
/// A call from a delegate that is not a task of a team is answered as an unknown name is, at the
/// dispatch arm. `timeout_seconds` is a whole number from 1 to [`MOST_WAIT_SECONDS`], and left out
/// it is [`DEFAULT_WAIT_SECONDS`]; one outside that is refused, not clamped, so the planner is told
/// what the bound is. A message that is already held ends the wait at once.
pub(super) fn wait_for_message(tools: &mut Tools<'_>, arguments: &Value) -> Produced {
    let Some(team) = tools.team.as_ref() else {
        return Produced::problem("error: no such tool 'wait_for_message'");
    };
    let seconds = match arguments.get("timeout_seconds") {
        None | Some(Value::Null) => DEFAULT_WAIT_SECONDS,
        Some(value) => match value
            .as_u64()
            .filter(|n| (1..=MOST_WAIT_SECONDS).contains(n))
        {
            Some(seconds) => seconds,
            None => {
                return Produced::problem(format!(
                    "error: 'timeout_seconds' must be a whole number from 1 to {MOST_WAIT_SECONDS}"
                ));
            }
        },
    };
    let own = team.own.clone();
    let mail = std::sync::Arc::clone(&team.mail);
    let stop = team.stop.clone();
    let cancel = tools.cancel;
    let ended = mail.wait_for_message(
        &own,
        one_second().saturating_mul(u32::try_from(seconds).unwrap_or(u32::MAX)),
        || cancel.is_cancelled() || stop.as_ref().is_some_and(|stop| stop.is_requested()),
    );
    let said = match ended {
        crate::messages::Waited::Message => {
            "message: a message from another task is held for you and arrives with your next \
             request. It is not repeated."
        }
        crate::messages::Waited::Timeout => {
            "timeout: no message arrived in the time you gave. Nothing was delivered."
        }
        crate::messages::Waited::Cancelled => {
            "cancelled: you were asked to stop, so the wait ended at once. Any message held for \
             you stays held."
        }
    };
    Produced::new(
        bravebot_core::value::Labelled::trusted(said.to_string()),
        "the wait",
        format!("wait ended: {}", ended.word()),
    )
}
