// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

//! The sessions drawer: which list it shows and which session is on screen, while the requests
//! for them finish in any order.
//!
//! Each request to list the sessions, and each pick of a session to open or a new one to make, is
//! numbered when it is made. A list answer older than the one shown is not shown, and a failure
//! newer than it marks it as stale. Only the newest pick puts a session on screen: one that
//! arrives after the person picked another is not shown, and it stays open on the host, where the
//! sessions list still holds it, since the phone closes a session only when the person asks.

use std::collections::BTreeSet;

use crate::local::Problem;
use crate::screens::{Listing, Summary};

/// What the drawer last had from the host about its sessions.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Had {
    Nothing,
    NotKept,
    Listed(Vec<Summary>),
}

/// What to do with a session that has been opened or made.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Arrival {
    /// It is the newest pick: it goes on screen.
    Shown,
    /// The person picked another since, so it is not shown. It stays open on the host.
    Dropped,
    /// It could not be opened or made, which the drawer says. The session on screen stays.
    Failed,
}

/// The sessions drawer's own state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Drawer {
    asked: u64,
    shown: u64,
    failed: u64,
    had: Had,
    picks: u64,
    current: Option<String>,
    problem: Option<Problem>,
    /// The sessions a join was refused for as ones this phone is stopped in, until one is joined.
    stopped: BTreeSet<String>,
}

impl Drawer {
    /// A drawer with `current` on screen and no list asked for yet.
    pub fn new(current: Option<String>) -> Self {
        Self {
            asked: 0,
            shown: 0,
            failed: 0,
            had: Had::Nothing,
            picks: 0,
            current,
            problem: None,
            stopped: BTreeSet::new(),
        }
    }

    /// The session on screen.
    pub fn current(&self) -> Option<&str> {
        self.current.as_deref()
    }

    /// What the drawer says went wrong with the last pick.
    pub fn problem(&self) -> Option<&Problem> {
        self.problem.as_ref()
    }

    /// A request for the list goes, by the number it is answered with.
    pub fn ask(&mut self) -> u64 {
        self.asked += 1;
        self.asked
    }

    /// The request numbered `ticket` was answered: with the sessions, with none where the host
    /// keeps no list, or not at all. An answer older than the list shown is not shown.
    pub fn listed(&mut self, ticket: u64, answer: Result<Option<Vec<Summary>>, ()>) {
        match answer {
            Ok(_) if ticket <= self.shown => {}
            Ok(list) => {
                self.shown = ticket;
                self.had = list.map_or(Had::NotKept, Had::Listed);
            }
            Err(()) => self.failed = self.failed.max(ticket),
        }
    }

    /// What the list shows: the last answer shown, and whether a newer request failed since.
    pub fn listing(&self) -> Listing {
        let stale = self.failed > self.shown;
        let marked = |list: &Vec<Summary>| {
            let mut list = list.clone();
            for summary in &mut list {
                summary.stopped = summary.stopped || self.stopped.contains(&summary.id);
            }
            list
        };
        match &self.had {
            Had::Nothing if stale => Listing::Failed(None),
            Had::Nothing => Listing::Asking,
            Had::NotKept if stale => Listing::Failed(None),
            Had::NotKept => Listing::NotKept,
            Had::Listed(list) if stale => Listing::Failed(Some(marked(list))),
            Had::Listed(list) => Listing::Listed(marked(list)),
        }
    }

    /// The host refused a join of `session` as one this phone is stopped for.
    pub fn stopped_in(&mut self, session: &str) {
        self.stopped.insert(session.to_owned());
    }

    /// The drawer was opened, so what it said went wrong before goes.
    pub fn opened(&mut self) {
        self.problem = None;
    }

    /// The person picked `session`. None where it is the session on screen, which the drawer only
    /// closes on, and which keeps it on screen over any pick still opening. Otherwise the number of
    /// the open to make.
    pub fn pick(&mut self, session: &str) -> Option<u64> {
        self.picks += 1;
        self.problem = None;
        (self.current.as_deref() != Some(session)).then_some(self.picks)
    }

    /// The person asked for a new session. None where the session on screen is fresh, which the
    /// drawer only closes on. Otherwise the number of the session to make.
    pub fn new_session(&mut self, fresh: bool) -> Option<u64> {
        self.picks += 1;
        self.problem = None;
        (!fresh).then_some(self.picks)
    }

    /// The open or the make numbered `ticket` ended, with the session's id or the problem.
    pub fn arrived(&mut self, ticket: u64, result: Result<String, Problem>) -> Arrival {
        if ticket != self.picks {
            return Arrival::Dropped;
        }
        match result {
            Ok(session) => {
                self.stopped.remove(&session);
                self.current = Some(session);
                Arrival::Shown
            }
            Err(problem) => {
                self.problem = Some(problem);
                Arrival::Failed
            }
        }
    }
}
