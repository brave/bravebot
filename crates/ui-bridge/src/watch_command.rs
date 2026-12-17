//! `/watch` typed in the window (FSWATCH-13).
//!
//! The argument is read by [`bravebot_agent::watch::parse_typed`], the function the terminal's
//! `/watch` reads it with, and a watch is armed into the same [`Watches`] a turn's watches live in.
//! Only a line a person typed into the composer reaches [`command`] (CMD-1): the window sends it as
//! `watch.command`, which the host's allowlist does not offer.
//!
//! Arming refuses in the order the terminal's does: a session that cannot take the line yet, a
//! path already watched, a directory, a loop or a goal, then the first look and the registry's
//! own refusals. The lines an answer carries are drawn in the transcript and never sent to the
//! model. The path is typed text, so each line is pictured with
//! [`bravebot_agent::confirm::printable`] before it is answered. Beside the lines go the commands
//! they name, in the order they stand, so the window draws each as code without reading a line.

use crate::protocol::Failure;
use bravebot_agent::watch::{self, Refused, Typed, Watches};
use bravebot_agent::workspace::Workspace;
use bravebot_i18n::t;
use serde_json::{Value, json};
use std::time::Instant;

/// The commands the answers name, as they stand in the sentences.
const LIST: &str = "/watch";
const ARM: &str = "/watch <path>";
const STOP: &str = "/watch stop <number>";
const LOOP_STOP: &str = "/loop stop";
const GOAL_CLEAR: &str = "/goal clear";

/// What arming a watch needs from the session, gathered only once the line asks to arm one.
pub struct Arming {
    /// The workspace a turn would have, with the session's added directories open, so the first
    /// look is the one every later pass takes (FSWATCH-7).
    pub workspace: Workspace,
    /// The session's live permission mode.
    pub mode: bravebot_agent::LiveMode,
    /// The session's trust map.
    pub trust: bravebot_core::trust::TrustStore,
    /// Whether a loop is live in the session.
    pub looping: bool,
    /// Whether a goal is set, paused or not.
    pub goal_set: bool,
}

/// Carry out `/watch <argument>` against a session's watches.
///
/// The bare form and `stop` are answered at once, while a turn runs too (FSWATCH-13). Arming
/// first asks `ready`, which is the session's refusal where it cannot take the line yet: an
/// unanswered question, or `TurnInFlight` while a turn, a goal's check or compaction runs, so the
/// window holds the line until it ends (CMD-8). Only then is `arming` asked for what the look
/// needs, so a turn's hold on the trust map is never waited on.
pub fn command(
    argument: &str,
    watches: &mut Watches,
    ready: Result<(), Failure>,
    arming: impl FnOnce() -> Result<Arming, Failure>,
    now: Instant,
) -> Result<Value, Failure> {
    match watch::parse_typed(argument) {
        Typed::List => Ok(list(watches, now)),
        Typed::Stop(number) => Ok(match watches.stop(number) {
            true => said(&[t!(desktop_watch_stopped, number = number)], &[], false),
            false => said(&[t!(desktop_watch_no_such, number = number)], &[LIST], true),
        }),
        Typed::Unreadable => Ok(said(
            &[t!(desktop_watch_command_takes).to_string()],
            &[LIST, ARM, STOP],
            true,
        )),
        Typed::Arm(path) => {
            ready?;
            let arming = arming()?;
            Ok(arm(watches, &path, &arming, now))
        }
    }
}

/// Arm a watch on `path` for the person, or say why none is armed.
fn arm(watches: &mut Watches, path: &str, arming: &Arming, now: Instant) -> Value {
    let workspace = &arming.workspace;
    // A `~` spelled out, so a later look from a moved working directory reads the same path.
    let path = workspace.expanded(path);
    // A path already watched under any spelling arms nothing new, and takes no second look.
    if let Some(number) = watches.watching(workspace, &path) {
        return said(
            &[t!(
                desktop_watch_already,
                number = number,
                path = path.as_str()
            )],
            &[],
            false,
        );
    }
    if workspace.names_something_else(&path) {
        return said(
            &[t!(desktop_watch_refused_directory, path = path.as_str())],
            &[],
            true,
        );
    }
    // The person's own loop or goal is left for them to end (FSWATCH-13).
    if arming.looping {
        return said(
            &[t!(desktop_watch_refused_under_a_loop).to_string()],
            &[LOOP_STOP],
            true,
        );
    }
    if arming.goal_set {
        return said(
            &[t!(desktop_watch_refused_under_a_goal).to_string()],
            &[GOAL_CLEAR],
            true,
        );
    }
    let looked = bravebot_agent::tools::look_at_a_watch(
        workspace,
        &arming.mode,
        &arming.trust,
        &path,
        workspace.root(),
    );
    match watches.arm(
        path.clone(),
        workspace.root().to_path_buf(),
        watch::BY_THE_PERSON,
        looked,
        now,
    ) {
        Ok(number) => {
            let stop = format!("/watch stop {number}");
            let mut answer = said(
                &[t!(
                    desktop_watch_armed,
                    number = number,
                    path = path.as_str()
                )],
                &[LIST, stop.as_str()],
                false,
            );
            answer["number"] = json!(number);
            answer
        }
        Err(Refused::Full) => said(
            &[t!(desktop_watch_full, count = watch::MAX_LIVE)],
            &[STOP],
            true,
        ),
        Err(Refused::NothingToLookAt) => said(
            &[t!(desktop_watch_refused_unreachable, path = path.as_str())],
            &[],
            true,
        ),
    }
}

/// The bare `/watch`: each live watch under its number, with who armed it and the time it has
/// left, or that nothing is watched (FSWATCH-10).
fn list(watches: &Watches, now: Instant) -> Value {
    let lines: Vec<String> = watches
        .live()
        .iter()
        .map(|watch| {
            let left = bravebot_agent::repeat::spell(watch.left(now));
            match watch.armed_by_the_person() {
                true => t!(
                    desktop_watch_listed_by_you,
                    number = watch.number(),
                    path = watch.path(),
                    left = left.as_str()
                ),
                false => t!(
                    desktop_watch_listed,
                    number = watch.number(),
                    path = watch.path(),
                    turn = watch.armed_by(),
                    left = left.as_str()
                ),
            }
        })
        .collect();
    match lines.is_empty() {
        true => said(&[t!(desktop_watch_none).to_string()], &[ARM, STOP], false),
        false => said(&lines, &[], false),
    }
}

/// An answer of `lines`, with `codes` the commands they name in the order they stand.
fn said(lines: &[String], codes: &[&str], refused: bool) -> Value {
    let pictured: Vec<String> = lines
        .iter()
        .map(|line| bravebot_agent::confirm::printable(line))
        .collect();
    json!({ "lines": pictured, "codes": codes, "refused": refused, "number": null })
}
