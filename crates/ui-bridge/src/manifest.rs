//! Running one task as a manifest: plan everything, ask once, then walk the plan.
//!
//! The desktop side of MANIFEST-11 in `docs/specs/manifest.md`. A run is started from a session
//! and is not one of its turns:
//!
//! - The conversation is not sent to the planner and nothing is added to it.
//! - The run is saved as its own record, by the function the terminal and the command line use.
//! - The session's record is written again once the run ends, however it ends, so the decisions the
//!   run left in the trust map survive a close and a resume. A session with no record yet has
//!   nothing to update and gets none.
//!
//! The worker reports through the same events a turn uses for progress and questions. It ends
//! with `manifest.done` or `manifest.error`, and both carry what the run produced (MANIFEST-3).

use crate::bridge::{failure_fields, merge, rules_json, save};
use crate::emit::Emitter;
use crate::protocol::{ErrorCode, Event, Failure, Request};
use crate::running::State;
use crate::turn::{BridgeConfirmer, BridgeReporter, BridgeSink};
use bravebot_agent::manifest::Attempt;
use bravebot_agent::turn::{Task, TurnError};
use bravebot_agent::{Confining, LiveMode, Workspace};
use bravebot_config::Config;
use bravebot_core::cancel::Cancel;
use bravebot_net::Egress;
use serde_json::{Value, json};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};

/// Everything a run needs, handed to its worker thread.
pub(crate) struct Walk {
    pub emitter: Emitter,
    pub session: String,
    pub project: std::path::PathBuf,
    pub state: Arc<Mutex<State>>,
    pub config: Config,
    pub attribution: bravebot_config::Attribution,
    /// The effort level the run asks for, resolved as a turn resolves it.
    pub effort: Option<bravebot_session::store::Effort>,
    pub output_cap: Option<usize>,
    pub deadlines: bravebot_agent::exec::Deadlines,
    pub sandbox: bravebot_sandbox::SandboxMode,
    pub model: Option<String>,
    /// The session's own handle. Plan mode refuses a plan that writes (MODE-3), and a change made
    /// while the run walks applies to the rest of it (MODE-8).
    pub permission_mode: LiveMode,
    /// Each MCP server the settings request, with the file that requested it. Started by the run
    /// where no turn has started them (SERVERS-9, MANIFEST-15).
    pub mcp_requested: Vec<(std::path::PathBuf, String)>,
    pub workspace: Workspace,
    pub task: String,
    /// The pictures and PDFs dropped onto the task, each checked as `turn.send` checks one
    /// (DROP-10). The agent's runner reads them before the planner's policy exists (DROP-4).
    pub attachments: Vec<bravebot_agent::turn::Attachment>,
    /// The marker each attachment stands for in the task, in the same order: `[Image #1]` for the
    /// first picture dropped. Empty where the client sent none, and the title keeps the markers.
    pub markers: Vec<String>,
    pub run: usize,
    pub cancel: Cancel,
    pub pending: crate::turn::Pending,
    pub answerers: crate::answerers::Answerers,
    pub answers: mpsc::Receiver<crate::turn::Reply>,
    pub finished: Arc<AtomicBool>,
}

/// What a run produced, as a front end reads it: the goal, the proposal, the plan and the steps.
///
/// All of it is released text. It came from a planner that was shown the task and nothing else,
/// or from the driver's own account of what it did.
fn attempt_json(attempt: &Attempt) -> Value {
    json!({
        "goal": attempt.shape,
        "proposed": attempt.proposed,
        "plan": attempt.plan,
        "steps": attempt.steps,
    })
}

/// The words a run is titled by, on its plan question and its record: the task, with the marker of
/// each picture and PDF dropped onto it, such as `[Image #1]`, replaced by that file's name.
///
/// `markers` pairs with `attachments` by position, as the window sends them, so each file names
/// only the marker it was staged under, and a bracket that is no drop's marker stays as typed. The
/// planner is still shown the task with its markers, each of which answers a `Dropped file:` part
/// (DROP-11).
pub(crate) fn titled(
    task: &str,
    markers: &[String],
    attachments: &[bravebot_agent::turn::Attachment],
) -> String {
    markers
        .iter()
        .zip(attachments)
        .fold(task.to_string(), |title, (marker, dropped)| {
            let name = std::path::Path::new(&dropped.path).file_name().map_or_else(
                || dropped.path.clone(),
                |name| name.to_string_lossy().into_owned(),
            );
            title.replace(marker.as_str(), &name)
        })
}

/// Run one task as a manifest to its end, record it, and say what happened.
pub(crate) fn walk(walk: Walk) {
    let Walk {
        emitter,
        session,
        project,
        state,
        config,
        attribution,
        effort,
        output_cap,
        deadlines,
        sandbox,
        model,
        permission_mode,
        mcp_requested,
        workspace,
        task: asked,
        attachments,
        markers,
        run,
        cancel,
        pending,
        answerers,
        answers,
        finished,
    } = walk;
    let title = titled(&asked, &markers, &attachments);

    // Held for the length of the run, as a turn holds it. The session refuses a turn and a
    // second run while one is in flight, so nothing else contends for it.
    let Ok(mut state) = state.lock() else {
        finished.store(true, Ordering::Release);
        return;
    };

    let mut reporter =
        BridgeReporter::new(emitter.clone(), &session).sharing(Arc::clone(&state.roster));
    let mut asking = BridgeConfirmer::new(
        emitter.clone(),
        &session,
        pending,
        answers,
        Arc::clone(&state.question_ids),
        cancel.clone(),
    )
    .answerable_by(answerers)
    .titling_plans(title.clone());

    // The servers the session started, so a plan may call a tool of a list that was vouched for.
    // Started here when no turn has, by the function the first turn starts them with, so the
    // questions about them reach the window through this run and a server nobody approved is not
    // started. The run puts the lists nobody has been asked about to the person before it plans
    // (MANIFEST-15).
    let mcp = crate::bridge::session_servers(
        &mut state,
        &emitter,
        &session,
        &project,
        &mcp_requested,
        &permission_mode,
        &mut asking,
        &cancel,
    );

    // No project files and no conversation: the planner is shown the task and the pictures and
    // PDFs dropped onto it, and nothing else (MANIFEST-1, DROP-4). The runner reads each drop under
    // a policy holding only that read, before the planner's policy exists. No auto-vetting either,
    // since nothing the plan could look at is read before the plan is fixed.
    let task = Task::new(&asked)
        .with_home(bravebot_agent::home::directory())
        .with_cache(bravebot_agent::home::cache())
        .with_model(model)
        .with_effort(effort)
        .in_account_session(state.account.clone())
        .with_attribution(attribution)
        .with_output_cap(output_cap)
        .with_deadlines(deadlines)
        .with_confined_runs(true)
        .with_sandbox_mode(sandbox)
        // The rules the session opened under, as the terminal passes them. The agent's manifest
        // runner reads the ones about a server's tool and no others (MANIFEST-15). A front end
        // names the rest on the plan it puts to the person.
        .with_permissions(state.answers.rules.permissions.clone())
        .with_permission_mode(permission_mode.clone())
        // The session's own value, as a turn gives it (nothing is read here, so it changes nothing
        // about what the planner is shown).
        .with_quarantine_off(state.quarantine_off)
        .with_mcp(mcp);
    let task = attachments.into_iter().fold(task, |task, dropped| {
        task.with_attachment(dropped.path, dropped.media)
    });

    // Screening off the task, which asks for none: nothing fills in a verdict before the plan is
    // fixed, so a confirmer told to screen would refuse on a word nobody made.
    let mut confirmer = Confining::new(&mut asking, permission_mode, task.auto_vetting);
    let mut sink = BridgeSink::for_run(emitter.clone(), &session, run);
    let egress = Egress::new();

    #[cfg(test)]
    crate::running::built_in::record("manifest", task.account_session().identifier());
    #[cfg(test)]
    crate::running::built_in::record_level("manifest", task.effort);
    let outcome = bravebot_agent::manifest::run_recording(
        &config,
        &egress,
        &workspace,
        &task,
        &mut confirmer,
        &mut reporter,
        &mut sink,
        &mut state.answers.trust,
        &cancel,
    );

    // Read off the token and not off the error. A stop pressed at the plan question arrives as
    // a declined plan, and one pressed a step later arrives as a cancellation. Both are the
    // person stopping the run (MANIFEST-11).
    let stopped = outcome.is_err() && cancel.is_cancelled();

    // A run the person stopped is not written, as the terminal does not write one.
    let recorded = match stopped {
        true => None,
        false => bravebot_session::sessions::record_manifest_run(
            &project,
            &title,
            &outcome,
            reporter.spent(),
            crate::FRONT,
            crate::agent_build(),
        ),
    };

    // The run's decisions are in `state.trust` whichever way it ended, and the session's record
    // still holds the map from before it. Written here, not left for the next turn, because a
    // session closed first would resume without them (MANIFEST-11).
    if state
        .handle
        .as_ref()
        .is_some_and(|handle| handle.resumable().is_some())
    {
        let turns = state.turns;
        save(
            &project,
            &mut state,
            turns,
            &bravebot_session::audit::Trail::default(),
        );
    }

    let event = match &outcome {
        Ok(done) => Event::new(
            "manifest.done",
            &session,
            json!({
                "run": run,
                // The released reply, as on `turn.done`. Never `reply`, which is labelled.
                "reply": done.reply_for_display(),
                "model": done.model,
                "steps": done.steps,
                "clean": done.clean,
                "tokens": done.tokens,
                "outputTokens": done.output_tokens,
                "notices": done.notices,
                "attempt": done.attempt.as_ref().map(attempt_json),
                "record": recorded,
                "trust": { "rules": rules_json(&state.answers.trust) },
            }),
        ),
        Err(error) => {
            let resolved;
            let chosen = match task.model.as_deref() {
                Some(named) => named,
                None => {
                    resolved = config.default_model_now();
                    resolved.as_str()
                }
            };
            // The cause is what failed. The wrapper only says that a run is what it failed in.
            let (cause, attempt) = match error {
                TurnError::Manifest { attempt, cause } => (cause.as_ref(), Some(attempt.as_ref())),
                other => (other, None),
            };
            let mut data = failure_fields(cause, &config, chosen);
            // The driver's own sentence about why, where the driver wrote it. A failure of the
            // model service is reported by its category, since its text is the service's.
            let problem = match cause {
                TurnError::Precommit(_) | TurnError::Workspace(_) | TurnError::Named { .. } => {
                    Some(cause.to_string())
                }
                _ => None,
            };
            merge(
                &mut data,
                json!({
                    "run": run,
                    "stopped": stopped,
                    // Sent as a flag so a front end does not read the sentence below to find out.
                    "declined": !stopped && asking.declined_a_plan(),
                    "problem": problem,
                    "attempt": attempt.map(attempt_json),
                    "record": recorded,
                    "notices": reporter.notices(),
                    "trust": { "rules": rules_json(&state.answers.trust) },
                }),
            );
            Event::new("manifest.error", &session, data)
        }
    };

    // An agent does not outlive its run (DELEGATE-17), whichever way the run ended. Said before
    // the event that ends it, so the window has the list it is to draw when it hears the end
    // (VIEW-35).
    reporter.turn_ended();
    drop(state);
    finished.store(true, Ordering::Release);
    emitter.send(event);
}

/// Read a saved manifest run back, for a front end to show.
///
/// Takes `directory` and `id`, as `session.open` does. It opens no session: a run has no
/// conversation, so there is nothing to resume, no trust question to ask and nothing to close.
///
/// `manifest` holds what the run produced, in the fields `manifest.done` and `manifest.error`
/// send as `attempt`, and `failure`, the agent's sentence about why the run stopped, which is
/// null for a run that finished.
pub(crate) fn read(request: &Request) -> Result<Value, Failure> {
    let directory = std::path::PathBuf::from(request.string("directory")?);
    let id = request.string("id")?;
    let record = crate::store::load(&directory, &id).ok_or_else(|| {
        Failure::new(
            ErrorCode::NoSuchSession,
            format!("no session `{id}` in {}", directory.display()),
        )
    })?;
    let Some(run) = &record.manifest else {
        return Err(Failure::bad_request(format!(
            "`{id}` is a session and not a manifest run. Open it with session.open"
        )));
    };
    Ok(json!({
        "record": {
            "id": record.id,
            "directory": record.directory,
            "branch": record.branch,
            "title": record.title,
            "started": record.started,
            "updated": record.updated,
            "turns": record.turns,
            "tokens": record.tokens,
            "build": record.build,
            "front": record.front,
        },
        "model": record.model,
        "manifest": {
            "goal": run.shape,
            "proposed": run.proposed,
            "plan": run.plan,
            "steps": run.steps,
            "failure": run.failure,
        },
    }))
}

#[cfg(test)]
mod title_tests {
    use super::titled;
    use bravebot_agent::turn::Attachment;

    fn dropped(path: &str, media: &str) -> Attachment {
        Attachment {
            path: path.to_string(),
            media: media.to_string(),
        }
    }

    fn markers(markers: &[&str]) -> Vec<String> {
        markers.iter().map(|marker| (*marker).to_string()).collect()
    }

    #[test]
    fn each_marker_takes_its_own_files_name_wherever_it_stands() {
        let attachments = [
            dropped("/d/a.png", "image/png"),
            dropped("/d/b.pdf", "application/pdf"),
        ];
        assert_eq!(
            titled(
                "compare [PDF #3] with [Image #1] [x]",
                &markers(&["[Image #1]", "[PDF #3]"]),
                &attachments
            ),
            "compare b.pdf with a.png [x]"
        );
    }

    #[test]
    fn a_bracket_that_is_no_drops_marker_stays_as_typed() {
        assert_eq!(
            titled(
                "do [Step #1] from [Image #2] and [Image #3]",
                &markers(&["[Image #2]"]),
                &[dropped("/d/sketch.png", "image/png")]
            ),
            "do [Step #1] from sketch.png and [Image #3]"
        );
    }
}
