// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

//! The sessions drawer, as the platform is told it.
//!
//! The drawer object asks the host for its sessions, opens and makes them, and holds which list
//! is shown and which session is on screen while those requests finish in any order. A session it
//! opened is listed as its live view says, and the platform is told the drawer again when one of
//! the facts the list shows of it changes.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};

use bravebot_session_client as core;
use bravebot_session_presenter::drawer::{Arrival, Drawer};
use bravebot_session_presenter::local::{Ended, Problem};
use bravebot_session_presenter::screens::{self, Listed, Listing, Summary};

use super::presenter::{Telling, ended, view_of, waiting_of};
use super::{Connection, SessionHandle};
use crate::ffi::{SessionsScreen, sessions_of};

/// Told the sessions drawer each time it changes, one at a time and in order. It may call back
/// into the presenter: a drawer that makes is told after this one.
#[uniffi::export(with_foreign)]
pub trait SessionsListener: Send + Sync {
    fn on_sessions(&self, screen: SessionsScreen);
}

/// A session the drawer opened, and what the list last showed of it.
struct Watched {
    session: Arc<SessionHandle>,
    subscription: u64,
    listed: Option<Listed>,
}

/// The sessions drawer of one connection.
#[derive(uniffi::Object)]
pub struct SessionsPresenter {
    connection: Arc<Connection>,
    listener: Arc<dyn SessionsListener>,
    workspaces: Vec<String>,
    answers: Vec<String>,
    drawer: Mutex<Drawer>,
    watched: Mutex<BTreeMap<String, Watched>>,
    /// The drawers worked out and not yet told, in the order they were made.
    telling: Mutex<Telling<SessionsScreen>>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn problem_of<T>(result: &Result<T, core::ClientError>) -> Problem {
    match ended(result) {
        Ended::Refused(problem) | Ended::Unknown(problem) => problem,
        Ended::Done => Problem::Failed,
    }
}

/// The host's sessions as the list starts from them, before what the phone's own views say.
fn summaries(info: &core::InstanceInfo) -> Vec<Summary> {
    info.sessions
        .iter()
        .map(|held| Summary {
            id: held.session.clone(),
            first_prompt: None,
            workspace: None,
            status: if held.working {
                core::Status::Running
            } else {
                core::Status::Idle
            },
            waiting: false,
            ended: held.state != "open",
        })
        .collect()
}

impl SessionsPresenter {
    fn tell(&self) {
        let mut telling = lock(&self.telling);
        let screen = {
            let drawer = lock(&self.drawer);
            let watched = lock(&self.watched);
            let follow = |list: &mut Vec<Summary>| {
                for summary in list {
                    let Some(view) = watched
                        .get(&summary.id)
                        .and_then(|held| held.session.session.view())
                    else {
                        continue;
                    };
                    let pending = waiting_of(&view);
                    summary.follow(&view_of(&view, pending.as_ref()));
                }
            };
            let mut listing = drawer.listing();
            match &mut listing {
                Listing::Listed(list) | Listing::Failed(Some(list)) => follow(list),
                _ => {}
            }
            screens::sessions(
                &listing,
                drawer.current(),
                drawer.problem(),
                &self.workspaces,
                &self.answers,
            )
        };
        if !telling.queue(sessions_of(screen)) {
            return;
        }
        drop(telling);
        loop {
            let Some(screen) = lock(&self.telling).next() else {
                return;
            };
            // UniFFI makes a throw in the platform's listener a panic. That drawer is lost, and
            // the next is told whole.
            let _told = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                self.listener.on_sessions(screen);
            }));
        }
    }

    /// Tell the drawer again when one of the facts the list shows of `session` changes.
    fn watch(self: &Arc<Self>, session: &Arc<SessionHandle>) {
        let weak: Weak<Self> = Arc::downgrade(self);
        let id = session.session.id().to_owned();
        let watching = id.clone();
        let subscription = session.session.subscribe(move |view| {
            let Some(drawer) = weak.upgrade() else {
                return;
            };
            let pending = waiting_of(view);
            let now = screens::listed(&view_of(view, pending.as_ref()));
            let changed = {
                let mut watched = lock(&drawer.watched);
                match watched.get_mut(&watching) {
                    Some(held) if held.listed.as_ref() != Some(&now) => {
                        held.listed = Some(now);
                        true
                    }
                    _ => false,
                }
            };
            if changed {
                drawer.tell();
            }
        });
        let replaced = lock(&self.watched).insert(
            id,
            Watched {
                session: session.clone(),
                subscription,
                listed: None,
            },
        );
        if let Some(old) = replaced {
            old.session.session.unsubscribe(old.subscription);
        }
    }

    fn arrive(
        self: &Arc<Self>,
        ticket: u64,
        result: Result<core::Session, core::ClientError>,
    ) -> Option<Arc<SessionHandle>> {
        let arrival = lock(&self.drawer).arrived(
            ticket,
            result
                .as_ref()
                .map(|session| session.id().to_owned())
                .map_err(|_| problem_of(&result)),
        );
        let shown = match (arrival, result) {
            (Arrival::Shown, Ok(session)) => {
                let session = SessionHandle::wrap(session);
                self.watch(&session);
                Some(session)
            }
            _ => None,
        };
        self.tell();
        shown
    }
}

#[uniffi::export]
impl SessionsPresenter {
    /// The sessions drawer of `connection`, told to `listener` now and each time it changes, with
    /// `current` the session on screen, which it watches from the start as it watches each it
    /// opens. `answers` are the kinds the connection may answer, empty for a `read` grant, which
    /// is offered no new session.
    #[uniffi::constructor]
    pub fn new(
        connection: Arc<Connection>,
        workspaces: Vec<String>,
        answers: Vec<String>,
        current: Option<Arc<SessionHandle>>,
        listener: Arc<dyn SessionsListener>,
    ) -> Arc<Self> {
        let drawer = Arc::new(Self {
            connection,
            listener,
            workspaces,
            answers,
            drawer: Mutex::new(Drawer::new(current.as_ref().map(|session| session.id()))),
            watched: Mutex::new(BTreeMap::new()),
            telling: Mutex::new(Telling::default()),
        });
        if let Some(session) = &current {
            drawer.watch(session);
        }
        drawer.tell();
        drawer
    }

    /// Ask the host for its sessions. An answer older than the list shown is not shown.
    pub async fn refresh(&self) {
        let ticket = lock(&self.drawer).ask();
        self.tell();
        let result = self.connection.client.instance().await;
        lock(&self.drawer).listed(
            ticket,
            result
                .as_ref()
                .map(|info| Some(summaries(info)))
                .map_err(|_| ()),
        );
        self.tell();
    }

    /// The drawer was opened, so what it said went wrong before goes.
    pub fn opened(&self) {
        lock(&self.drawer).opened();
        self.tell();
    }

    /// Open `session`, which the person picked. None where it is the session on screen, which the
    /// drawer only closes on, where a later pick replaced it, or where it could not be opened,
    /// which the drawer then says.
    pub async fn pick(self: Arc<Self>, session: String) -> Option<Arc<SessionHandle>> {
        let ticket = lock(&self.drawer).pick(&session);
        self.tell();
        let ticket = ticket?;
        let result = self.connection.client.attach(&session).await;
        self.arrive(ticket, result)
    }

    /// Make a new session in `workspace`, which the person asked for. `fresh` is whether the
    /// session on screen has nothing in it yet and is in that workspace, which the drawer only
    /// closes on. None there, where a later pick replaced it, or where it could not be made.
    pub async fn new_session(
        self: Arc<Self>,
        workspace: String,
        fresh: bool,
    ) -> Option<Arc<SessionHandle>> {
        let ticket = lock(&self.drawer).new_session(fresh);
        self.tell();
        let ticket = ticket?;
        let result = self.connection.client.create_session(&workspace).await;
        self.arrive(ticket, result)
    }
}

impl Drop for SessionsPresenter {
    fn drop(&mut self) {
        for (_, held) in std::mem::take(&mut *lock(&self.watched)) {
            held.session.session.unsubscribe(held.subscription);
        }
    }
}
