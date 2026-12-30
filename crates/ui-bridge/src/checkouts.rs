//! The checkouts a session keeps, for the window: list them, show what bringing one back would
//! ask, and bring one back (CHECKOUT-24).
//!
//! Every decision is the agent's. The listing is the driver's record, the questions are the ones
//! `bravebot_agent::turn::apply_checkout_asked_for` puts, and the writes are its writes.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};

use bravebot_agent::turn::{self, Task};
use bravebot_agent::workspace::SessionCheckout;
use bravebot_agent::{Confining, LiveMode, Workspace};
use bravebot_config::Config;
use bravebot_core::cancel::Cancel;
use bravebot_net::Egress;
use serde_json::{Value, json};

use crate::emit::Emitter;
use crate::protocol::Event;
use crate::running::State;
use crate::turn::{BridgeConfirmer, BridgeSink};

/// How many of the files a delegate wrote a row names, the rest being counted.
const NAMED_A_ROW: usize = 20;

/// One kept checkout as the window lists it.
pub(crate) fn row(checkout: &SessionCheckout) -> Value {
    let named = &checkout.candidates.named;
    json!({
        "id": checkout.id,
        "path": checkout.path.display().to_string(),
        "commit": checkout.commit,
        "workedIn": checkout.worked_in,
        "written": named
            .iter()
            .take(NAMED_A_ROW)
            .map(|name| bravebot_agent::confirm::shown_name(name))
            .collect::<Vec<_>>(),
        "writtenMore": named.len().saturating_sub(NAMED_A_ROW),
        "referenced": checkout.candidates.referenced,
        "sizeBytes": checkout.size.map(|size| size.bytes),
        "sizeWhole": checkout.size.is_some_and(|size| size.whole),
        "applied": checkout.applied,
    })
}

/// The task an apply or a look runs under: the line the person would have typed in the terminal,
/// with the session's own settings.
pub(crate) fn task(
    state: &State,
    id: &str,
    permission_mode: LiveMode,
    auto_vetting: bool,
    deadlines: bravebot_agent::exec::Deadlines,
) -> Task {
    Task::new(format!("/checkouts apply {id}"))
        .with_home(bravebot_agent::home::directory())
        .with_cache(bravebot_agent::home::cache())
        .in_account_session(state.account.clone())
        .remembering(state.handle.as_ref().map(|handle| handle.id().to_string()))
        .with_permissions(state.answers.rules.permissions.clone())
        .with_permission_mode(permission_mode)
        .with_auto_vetting(auto_vetting)
        .with_quarantine_off(state.quarantine_off)
        .with_deadlines(deadlines)
}

/// Everything an apply needs, handed to its worker thread.
pub(crate) struct Apply {
    pub emitter: Emitter,
    pub session: String,
    pub project: PathBuf,
    pub state: Arc<Mutex<State>>,
    pub config: Config,
    pub workspace: Workspace,
    pub id: String,
    pub paths: Vec<String>,
    pub permission_mode: LiveMode,
    pub auto_vetting: bool,
    pub deadlines: bravebot_agent::exec::Deadlines,
    pub cancel: Cancel,
    pub pending: crate::turn::Pending,
    pub answerers: crate::answerers::Answerers,
    pub answers: mpsc::Receiver<crate::turn::Reply>,
    pub finished: Arc<AtomicBool>,
}

/// Bring one checkout back, asking about each file, then record it and say what happened.
pub(crate) fn apply(apply: Apply) {
    let Apply {
        emitter,
        session,
        project,
        state,
        config,
        workspace,
        id,
        paths,
        permission_mode,
        auto_vetting,
        deadlines,
        cancel,
        pending,
        answerers,
        answers,
        finished,
    } = apply;

    // Held for the length of the apply, as a turn holds it.
    let Ok(mut state) = state.lock() else {
        finished.store(true, Ordering::Release);
        return;
    };

    let task = task(
        &state,
        &id,
        permission_mode.clone(),
        auto_vetting,
        deadlines,
    );
    let mut asking = BridgeConfirmer::new(
        emitter.clone(),
        &session,
        pending,
        answers,
        Arc::clone(&state.question_ids),
        cancel.clone(),
    )
    .answerable_by(answerers);
    let mut confirmer = Confining::new(&mut asking, permission_mode, task.auto_vetting);
    let turns = state.turns;
    let mut sink = BridgeSink::for_run(emitter.clone(), &session, turns);
    // A turn discards these before it opens its point, and the journal keeps only the first copy
    // of a path, so anything left over would stand in for what this apply replaces.
    let _ = workspace.take_backups();
    let outcome = turn::apply_checkout_asked_for(
        &config,
        &Egress::new(),
        &workspace,
        &task,
        &id,
        &paths,
        &mut confirmer,
        &mut sink,
        state.answers.trust.clone(),
        &cancel,
    );
    // The writes join the last turn's rewind point (CHECKOUT-17). Taken whether or not the apply
    // ended well, since a write that landed has a copy either way.
    let backups = workspace.take_backups();
    let rewindable = backups.is_empty() || state.rewind.add_backups(backups);

    let (name, data) = match outcome {
        Ok(done) => {
            state.answers.trust = done.trust;
            (
                "checkouts.done",
                json!({
                    "id": id,
                    "applied": done.applied,
                    "text": done.text,
                    "rewindable": rewindable,
                }),
            )
        }
        // The driver's own sentence: which checkout or path it could not offer.
        Err(message) => ("checkouts.error", json!({ "id": id, "message": message })),
    };
    let mut data = data;
    data["trust"] = json!({ "rules": crate::bridge::rules_json(&state.answers.trust) });
    // The writes joined the newest point, so the points the window holds name too few files.
    data["rewind"] = json!(crate::bridge::rewind_json(&state, &project));

    // The record holds the map, the rewind point and the checkout's applied mark, each of which
    // this may have changed.
    if state
        .handle
        .as_ref()
        .is_some_and(|handle| handle.resumable().is_some())
    {
        crate::bridge::save(&project, &mut state, turns, sink.trail());
    }
    drop(state);
    finished.store(true, Ordering::Release);
    emitter.send(Event::new(name, &session, data));
}
