// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

//! Desktop board controls. Only the open session holds the driver's Target and Retry.
//! The renderer can refer to a snapshot but cannot supply a prompt or a task definition.
use super::{
    Bridge, BridgeReporter, Config, Event, Failure, Open, Reporter, Request, Settings, State, Task,
    Wrote,
};
use crate::board::Live;
use crate::protocol::ErrorCode;
use bravebot_agent::conversation::Composed;
use bravebot_core::board::{MOST_TASKS, Retry};
use bravebot_core::delegate::DEFAULT_MAX_RUNNING_DELEGATES;
use bravebot_i18n::t;
use serde_json::{Value, json};
use std::sync::MutexGuard;
use std::sync::atomic::{AtomicU64, Ordering};

#[derive(Default)]
pub(super) struct Controls {
    pub(super) worker: Live,
    preview: Option<Preview>,
}

struct Preview {
    key: String,
    retry: Retry,
}

impl Live {
    pub(super) fn begin(&self, reporter: &mut BridgeReporter, state: &State, config: &Config) {
        reporter.board_live = self.clone();
        reporter.board_swarm = config.swarm;
        reporter.board_limit = config
            .max_running_delegates
            .unwrap_or(DEFAULT_MAX_RUNNING_DELEGATES);
        let observed = self.current();
        if !observed.is_null()
            && (observed["swarm"] != config.swarm || observed["limit"] != reporter.board_limit)
        {
            reporter.board_changed(state.conversation.board().snapshot());
        }
    }

    pub(super) fn finish(&self, reporter: &mut BridgeReporter, state: &State) {
        self.set_running(false);
        if !state.conversation.board().is_empty() || !self.current().is_null() {
            reporter.board_changed(state.conversation.board().snapshot());
        }
    }

    fn edit_live(&self, edit: &Edit) -> Result<Value, Failure> {
        self.set_target(&edit.board_id, edit.sequence, edit.target, true)
            .ok_or_else(stale)
    }
}

impl Controls {
    pub(super) fn restore(&self, state: &State, settings: &Settings) -> Value {
        self.worker.observe(
            state.conversation.board().snapshot(),
            settings.swarm(),
            settings
                .max_running_delegates()
                .unwrap_or(DEFAULT_MAX_RUNNING_DELEGATES),
        )
    }

    pub(super) fn dismiss(&mut self) {
        self.preview = None;
    }

    fn selection(&mut self, request: &Request) -> Result<Retry, Failure> {
        let key = request.string("preview")?;
        self.preview
            .take_if(|preview| preview.key == key)
            .map(|preview| preview.retry)
            .ok_or_else(stale)
    }
}

fn stale() -> Failure {
    Failure::new(
        ErrorCode::BoardStale,
        "The board changed or cannot run this action. Check the current board and try again.",
    )
}

#[cfg(test)]
#[path = "board_controls_tests.rs"]
mod tests;

fn idle(open: &Open) -> Result<MutexGuard<'_, State>, Failure> {
    if !open.answered_trust || open.questions.reply_method().is_some() {
        return Err(Failure::new(
            ErrorCode::BoardQuestionPending,
            "Answer the project's trust and settings questions first.",
        ));
    }
    open.ready_for_work()?;
    open.state.try_lock().map_err(|_| stale())
}

pub(super) struct Edit {
    board_id: String,
    sequence: u64,
    target: usize,
    run_ready: bool,
}

impl Edit {
    fn read(request: &Request) -> Result<Self, Failure> {
        Ok(Self {
            board_id: request.string("boardId")?,
            sequence: request.number("sequence")?,
            target: usize::try_from(request.number("target")?)
                .ok()
                .filter(|&count| count <= MOST_TASKS)
                .ok_or_else(|| Failure::bad_request("Choose a target from 0 to 64."))?,
            run_ready: request
                .param("runReady")
                .as_bool()
                .ok_or_else(|| Failure::bad_request("runReady must be a boolean"))?,
        })
    }

    fn validate(&self, open: &Open, state: &State) -> Result<(), Failure> {
        let board = state.conversation.board();
        let same = open
            .board
            .worker
            .target(&self.board_id, self.sequence)
            .is_some_and(|target| target.same_board(&board.control()));
        if !same || self.run_ready != (self.target > 0 && board.next_ready().is_some()) {
            return Err(stale());
        }
        Ok(())
    }

    fn save(&self, open: &Open) -> Result<(Value, bool), Failure> {
        let mut state = idle(open)?;
        self.validate(open, &state)?;
        let view = open
            .board
            .worker
            .set_target(&self.board_id, self.sequence, self.target, false)
            .ok_or_else(stale)?;
        let saved = state.conversation.stored_board();
        let persisted = state.handle_or_begin(&open.project).save_board(saved);
        Ok((view, persisted))
    }
}

/// Chosen here and never decoded from turn.send.
pub(super) enum Action {
    Release(Edit),
    Retry(Retry),
}

impl Action {
    fn origin(&self) -> Composed {
        Composed::BoardAction {
            retry: match self {
                Self::Release(_) => None,
                Self::Retry(retry) => Some(retry.id().to_string()),
            },
        }
    }

    fn prompt(&self) -> String {
        match self {
            Self::Release(_) => t!(board_release_report).to_string(),
            Self::Retry(retry) => t!(board_retry_report, id = retry.id()).to_string(),
        }
    }

    pub(super) fn check_start(
        &self,
        open: &Open,
        config: &Config,
    ) -> Result<Option<(Value, bool)>, Failure> {
        if !config.swarm {
            return Err(disabled());
        }
        match self {
            Self::Release(edit) => edit.save(open).map(Some),
            Self::Retry(retry) => {
                idle(open)?
                    .conversation
                    .board()
                    .retry_index(retry)
                    .ok_or_else(stale)?;
                Ok(None)
            }
        }
    }

    pub(super) fn apply(self, task: Task) -> Task {
        match self {
            Self::Release(_) => task.release_board(),
            Self::Retry(retry) => task.retry_board_task(retry),
        }
    }
}

fn preview(open: &mut Open, request: &Request) -> Result<Value, Failure> {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    let target = open
        .board
        .worker
        .target(&request.string("boardId")?, request.number("sequence")?)
        .ok_or_else(stale)?;
    let id = request.string("id")?;
    let snapshot = idle(open)?.conversation.board().snapshot();
    if !target.same_board(&snapshot.target) {
        return Err(stale());
    }
    let retry = snapshot
        .retries()
        .find(|candidate| candidate.id() == id)
        .ok_or_else(stale)?;
    let task = snapshot
        .groups
        .iter()
        .flat_map(|group| &group.tasks)
        .find(|task| task.id == id)
        .ok_or_else(stale)?;
    let previous: Vec<_> = task.previous.iter().map(|status| status.as_str()).collect();
    let key = NEXT.fetch_add(1, Ordering::Relaxed).to_string();
    let result = json!({
        "preview": key,
        "id": id,
        "status": retry.status().as_str(),
        "previous": previous,
        "affected": snapshot.affected(&retry),
    });
    open.board.preview = Some(Preview { key, retry });
    Ok(result)
}

fn disabled() -> Failure {
    Failure::new(ErrorCode::BoardDisabled, "Swarm mode is off in this chat.")
}

/// The main process addresses a normal send from the bot's row. Its definition is
/// deliberately absent from the saved session, so restore it from the same authority
/// for a board action that may be the first turn after reopening.
fn operator_request(open: &Open, request: &Request, action: &Action) -> Result<Request, Failure> {
    let mut model = crate::models::selection(request.params.get("model"))?;
    let mut definition = None;
    let id = idle(open)?
        .handle
        .as_ref()
        .map(|record| record.id().to_string());
    if let Some(row) = crate::bots::board_bot(&open.project, id.as_deref(), &open.standing)? {
        model = row.model.or(model);
        definition = row.definition;
    }
    Ok(Request {
        id: request.id,
        method: "turn.send".into(),
        params: json!({"session":request.string("session")?,"prompt":action.prompt(),
                       "recall":false,"model":model,"definition":definition}),
    })
}

impl Bridge {
    pub(super) fn board_request(&mut self, request: &Request) -> Result<Value, Failure> {
        if self.acting.is_some() || self.front_end != bravebot_agent::FrontEnd::Desktop {
            return Err(Failure::bad_request(
                "Board controls are local to the desktop.",
            ));
        }
        let handle = request.string("session")?;
        self.reap(&handle);
        let open = self
            .open
            .get_mut(&handle)
            .ok_or_else(Failure::no_such_session)?;
        let live = open.board.worker.clone();

        if request.method == "board.cancelRetry" {
            open.board.selection(request)?;
            return Ok(json!({"started":false}));
        }
        if open.running.is_none() && open.compacting.is_none() {
            // A selected settings file may have changed since the turn ended.
            let settings = crate::settings::layers(Some(&open.project), self.settings.as_deref());
            let current = live.current();
            if !current.is_null()
                && (current["swarm"] != settings.swarm()
                    || current["limit"]
                        != settings
                            .max_running_delegates()
                            .unwrap_or(DEFAULT_MAX_RUNNING_DELEGATES))
            {
                open.board.dismiss();
                let state = open.state.try_lock().map_err(|_| stale())?;
                let view = open.board.restore(&state, &settings);
                drop(state);
                self.emitter.send(Event::new("board", &handle, view));
            }
            if !settings.swarm() && request.method != "board.get" {
                return Err(disabled());
            }
        }

        let action = match request.method.as_str() {
            "board.get" => return Ok(json!({"board":live.current()})),
            "board.setTarget" => {
                let edit = Edit::read(request)?;
                if !edit.run_ready {
                    let (view, persisted) = if open.running.is_some() {
                        (open.board.worker.edit_live(&edit)?, None)
                    } else {
                        let (view, persisted) = edit.save(open)?;
                        (view, Some(persisted))
                    };
                    open.board.dismiss();
                    self.emitter
                        .send(Event::new("board", &handle, view.clone()));
                    return Ok(json!({"board":view,"started":false,"persisted":persisted}));
                }
                edit.validate(open, &*idle(open)?)?;
                Action::Release(edit)
            }
            "board.previewRetry" => return preview(open, request),
            "board.confirmRetry" => {
                let retry = open.board.selection(request)?;
                idle(open)?
                    .conversation
                    .board()
                    .retry_index(&retry)
                    .ok_or_else(stale)?;
                Action::Retry(retry)
            }
            _ => return Err(Failure::bad_request("Unknown board action.")),
        };
        // Create a fresh request so no caller-controlled attachments, bot names or prompts
        // become part of a driver turn. The regular start path checks trust and scope.
        let internal = operator_request(open, request, &action)?;
        let started = self.start_turn(&internal, Some(action.origin()), Wrote::Board(action))?;
        let mut response = json!({"board":live.current(),"started":true});
        if let Some(persisted) = started.get("persisted") {
            response["persisted"] = persisted.clone();
        }
        Ok(response)
    }
}
