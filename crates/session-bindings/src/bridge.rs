// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

//! The core's interfaces met by the platform's: each `Bridged` passes a call through, converting
//! its values, and the timer posts what is due onto the platform's read queue.

use std::collections::BTreeMap;
use std::net::SocketAddr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use bravebot_session_client as core;
use bravebot_session_client::link;
use bravebot_session_client::pairing;

use crate::ffi::{ClientSettings, PairingRecord, PlatformError};
use crate::objects::{Attempt, Connector, LinkListener, QueuedTask, ReadQueue, Storage, Transport};

/// One of the platform's interfaces, as the core's.
pub(crate) struct Bridged<T: ?Sized>(pub(crate) Arc<T>);

fn platform<T>(result: Result<T, PlatformError>) -> Result<T, String> {
    result.map_err(|error| error.to_string())
}

impl core::Transport for Bridged<dyn Transport> {
    fn write_line(&self, line: &str) -> Result<(), String> {
        platform(self.0.write_line(line.to_owned()))
    }

    fn close(&self) {
        close_quietly(&*self.0);
    }
}

/// Closes the platform's connection. UniFFI makes a throw in `close_connection` a panic, which is
/// caught here: the connection is done with either way, and the caller goes on as if it closed.
pub(crate) fn close_quietly(transport: &dyn Transport) {
    let _closed = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        transport.close_connection();
    }));
}

impl pairing::Storage for Bridged<dyn Storage> {
    fn keep_pairing(&self, record: &pairing::PairingRecord) -> Result<(), String> {
        platform(self.0.keep_pairing(PairingRecord::from(record.clone())))
    }

    fn pairing(&self) -> Result<Option<pairing::PairingRecord>, String> {
        platform(self.0.pairing())?
            .map(pairing::PairingRecord::try_from)
            .transpose()
            .map_err(|error| error.to_string())
    }

    fn keep_send(&self, send: &pairing::KeptSend) -> Result<(), String> {
        platform(self.0.keep_send(send.clone().into()))
    }

    fn forget_send(&self, message_id: &str) -> Result<(), String> {
        platform(self.0.forget_send(message_id.to_owned()))
    }

    fn kept_sends(&self) -> Result<Vec<pairing::KeptSend>, String> {
        Ok(platform(self.0.kept_sends())?
            .into_iter()
            .map(Into::into)
            .collect())
    }
}

impl link::Connector for Bridged<dyn Connector> {
    fn connect(&self, address: SocketAddr, attempt: link::Attempt) {
        self.0.connect(address.to_string(), Attempt::wrap(attempt));
    }
}

/// What each connection's client is made with: the workspaces, a deadline and a keepalive run by
/// `timer`, and diagnostics told to `listener`.
pub(crate) fn client_options(
    settings: &ClientSettings,
    timer: &Arc<QueueTimer>,
    listener: Option<Arc<dyn LinkListener>>,
) -> core::Options {
    let timer: Arc<dyn core::Timer> = timer.clone();
    core::Options {
        workspaces: settings
            .workspaces
            .iter()
            .map(|workspace| core::Workspace {
                id: workspace.id.clone(),
                name: workspace.name.clone(),
                directory: workspace.directory.clone(),
            })
            .collect(),
        deadlines: settings.deadline_ms.map(|after| core::Deadlines {
            after: Duration::from_millis(after),
            timer: timer.clone(),
        }),
        keepalive: settings.keepalive_ms.map(|every| core::Keepalive {
            every: Duration::from_millis(every),
            timer,
        }),
        on_diagnostic: listener.map(|listener| -> Arc<dyn Fn(&str) + Send + Sync> {
            Arc::new(move |message: &str| listener.on_diagnostic(message.to_owned()))
        }),
        ..core::Options::default()
    }
}

type Fire = Box<dyn FnOnce() + Send>;

/// A wait: what it runs, and whether it was cancelled, which a wait already posted reads before it
/// runs.
type Wait = (Fire, Arc<AtomicBool>);

/// The waits set and not yet due, in the order they fall due.
#[derive(Default)]
struct Waits {
    due: BTreeMap<(Instant, u64), Wait>,
    next: u64,
    /// Whether the thread that posts the waits has been started.
    started: bool,
    stopped: bool,
}

#[derive(Default)]
struct Clock {
    waits: Mutex<Waits>,
    changed: Condvar,
}

fn lock(clock: &Clock) -> MutexGuard<'_, Waits> {
    clock.waits.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A timer whose waits fall due on one thread of its own, which posts each onto the platform's
/// read queue, where it runs one at a time with the reads ([CLIENT-1]). One thread serves every
/// wait the timer sets, and stops once the timer is dropped.
///
/// [CLIENT-1]: https://github.com/brave/bravebot/blob/main/docs/specs/session-client.md#CLIENT-1
pub(crate) struct QueueTimer {
    queue: Arc<dyn ReadQueue>,
    clock: Arc<Clock>,
}

impl QueueTimer {
    pub(crate) fn new(queue: Arc<dyn ReadQueue>) -> Self {
        Self {
            queue,
            clock: Arc::new(Clock::default()),
        }
    }

    /// Post each wait as it falls due, until the timer is dropped.
    fn serve(clock: &Clock, queue: &Arc<dyn ReadQueue>) {
        let mut waits = lock(clock);
        loop {
            if waits.stopped {
                return;
            }
            let now = Instant::now();
            let due: Vec<(Instant, u64)> = waits
                .due
                .keys()
                .take_while(|(at, _)| *at <= now)
                .copied()
                .collect();
            if !due.is_empty() {
                let fires: Vec<Wait> = due.iter().filter_map(|key| waits.due.remove(key)).collect();
                drop(waits);
                for (fire, cancelled) in fires {
                    // UniFFI makes a throw in the platform's `post` a panic. That wait is lost, but
                    // the thread goes on serving the others.
                    let task = QueuedTask::cancellable(fire, cancelled);
                    let _posted = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        queue.post(task);
                    }));
                }
                waits = lock(clock);
                continue;
            }
            let wait = waits
                .due
                .keys()
                .next()
                .map(|(at, _)| at.saturating_duration_since(now));
            waits = match wait {
                Some(wait) => {
                    clock
                        .changed
                        .wait_timeout(waits, wait)
                        .unwrap_or_else(PoisonError::into_inner)
                        .0
                }
                None => clock
                    .changed
                    .wait(waits)
                    .unwrap_or_else(PoisonError::into_inner),
            };
        }
    }
}

impl core::Timer for QueueTimer {
    fn schedule(&self, after: Duration, fire: Fire) -> Fire {
        let cancelled = Arc::new(AtomicBool::new(false));
        // A wait too long to add to the clock never falls due.
        let Some(at) = Instant::now().checked_add(after) else {
            return Box::new(move || cancelled.store(true, Ordering::SeqCst));
        };
        let key = {
            let mut waits = lock(&self.clock);
            waits.next += 1;
            let key = (at, waits.next);
            waits.due.insert(key, (fire, cancelled.clone()));
            if !waits.started {
                waits.started = true;
                let (clock, queue) = (self.clock.clone(), self.queue.clone());
                std::thread::spawn(move || Self::serve(&clock, &queue));
            }
            key
        };
        self.clock.changed.notify_all();
        let clock = Arc::downgrade(&self.clock);
        Box::new(move || {
            cancelled.store(true, Ordering::SeqCst);
            if let Some(clock) = clock.upgrade() {
                lock(&clock).due.remove(&key);
            }
        })
    }
}

impl Drop for QueueTimer {
    fn drop(&mut self) {
        lock(&self.clock).stopped = true;
        self.clock.changed.notify_all();
    }
}
