// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

//! A paired device's connection served by the host, as a connection held to the ceiling the person
//! approved at pairing (decision 18 in `docs/design/mobile/decisions-and-tradeoffs.md`).
//!
//! The listener reads the device's lines and asks the registry, for each, whether the device's
//! grant covers it. A line it allows is answered here by [`Host::answer_line`] while the registry
//! still holds its lock, so a line the person's revoking comes after is never run. What the host
//! writes to the connection, its answers and the session's events, is read from the host's end of a
//! socket pair on a thread of the connection's own and sent through the listener's [`Outbox`].
//!
//! Nothing here reads what a line asks beyond the method its request names, which says whether it
//! reads or controls ([`allowlist::access_of`]). Everything else about a line is the host's to
//! decide, under the rules it holds every client to.

use crate::allowlist::{self, Access, Answer};
use crate::device_link::{Approval, Devices};
use crate::host::{Approved, Host};
use crate::protocol::Request;
use bravebot_core::device::Grant;
use bravebot_listener::registry::Device;
use bravebot_listener::server::{Outbox, Prepared, Service, Serving};
use std::collections::HashMap;
use std::io::{BufRead, BufReader};
use std::net::Shutdown;
use std::os::unix::net::UnixStream;
use std::sync::{Arc, Mutex, PoisonError};

/// The answers a device's grant lets it give. A `read` device gives none (decision 16). A `control`
/// device gives every answer the host offers a client, and its answer to the startup question holds
/// for that session alone and is never kept (decision 17).
pub fn answers_for(grant: Grant) -> Vec<Answer> {
    match grant {
        Grant::Read => Vec::new(),
        Grant::Control => Answer::ALL.to_vec(),
    }
}

/// Serves each paired device's connection on the host.
pub struct Hosted {
    host: Arc<Host>,
    /// Each connected device's connection on the host, by the device's name.
    live: Mutex<HashMap<String, u64>>,
}

impl Hosted {
    pub fn new(host: Arc<Host>) -> Self {
        Self {
            host,
            live: Mutex::new(HashMap::new()),
        }
    }

    fn live(&self) -> std::sync::MutexGuard<'_, HashMap<String, u64>> {
        // Each change is one insert or remove, so a list a panic left is still whole.
        self.live.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn connection_of(&self, device: &str) -> Option<u64> {
        self.live().get(device).copied()
    }
}

impl Service for Hosted {
    fn open(&self, device: &Device, outbox: Outbox) -> Option<Box<dyn Serving + '_>> {
        // Made under the gate every start of a program takes, since macOS marks a socket pair
        // close-on-exec in a second step, and a program started between the two would hold it.
        let (host_end, ours) =
            bravebot_sandbox::process::creating_a_channel(UnixStream::pair).ok()?;
        let reading = ours.try_clone().ok()?;
        let answers = answers_for(device.grant);
        let connection = self
            .host
            .open_connection(
                &host_end,
                &device.name,
                &answers,
                Some(device.ceiling.clone()),
            )
            .ok()?;
        // The host writes to its own clone of `host_end`, so this one is not needed.
        drop(host_end);
        let pumping = std::thread::Builder::new()
            .name("device-output".into())
            .spawn(move || {
                for line in BufReader::new(reading).lines() {
                    let Ok(line) = line else { break };
                    if outbox.send(&line).is_err() {
                        break;
                    }
                }
                // The host stopped writing, which it does when it gives up on the connection.
                outbox.end();
            });
        if pumping.is_err() {
            // A host that serves no more has nothing to end.
            self.host.end_connection(connection).ok();
            return None;
        }
        self.live().insert(device.name.clone(), connection);
        Some(Box::new(Connected {
            hosted: self,
            name: device.name.clone(),
            connection,
            answers,
            ours,
        }))
    }
}

impl Devices for Hosted {
    fn approve(&self, device: &str, session: &str) -> Result<Approval, String> {
        let connection = self
            .connection_of(device)
            .ok_or_else(|| format!("{device} is not connected"))?;
        match self.host.approve(connection, session) {
            Ok(Approved::SentAgain) => Ok(Approval::SentAgain),
            Ok(Approved::MayJoin) => Ok(Approval::MayJoin),
            Err(failure) => Err(failure.message),
        }
    }

    fn kept_out_of(&self, device: &str) -> Vec<String> {
        self.connection_of(device)
            .map(|connection| self.host.kept_out_of(connection))
            .unwrap_or_default()
    }

    fn stopped_in(&self, device: &str) -> Vec<String> {
        self.connection_of(device)
            .map(|connection| self.host.stopped_in(connection))
            .unwrap_or_default()
    }
}

/// One device's connection on the host.
struct Connected<'h> {
    hosted: &'h Hosted,
    name: String,
    connection: u64,
    answers: Vec<Answer>,
    /// The listener's end of the socket the host writes to, shut to end the connection.
    ours: UnixStream,
}

/// Whether `line` asks to read or to control: as the host's allowlist says for the method it names,
/// and to control where it is not a request the host can read, whatever method it names, so a
/// `read` device is let through only with a request the allowlist says reads.
pub fn access_of_line(line: &str) -> Access {
    Request::parse(line).map_or(Access::Control, |request| {
        allowlist::access_of(&request.method)
    })
}

impl Serving for Connected<'_> {
    fn prepare<'a>(&'a self, line: &'a str) -> Prepared<'a> {
        Prepared::new(access_of_line(line), move |_device| {
            let served = self
                .hosted
                .host
                .answer_line(self.connection, &self.answers, line);
            if !matches!(served, Ok(true)) {
                // The host gave up on writing to the connection, or serves no more.
                self.ours.shutdown(Shutdown::Both).ok();
            }
            // The answer is written by the host, after any event it comes after.
            Vec::new()
        })
    }
}

impl Drop for Connected<'_> {
    fn drop(&mut self) {
        {
            let mut live = self.hosted.live();
            if live.get(&self.name) == Some(&self.connection) {
                live.remove(&self.name);
            }
        }
        // A host that serves no more has nothing to end.
        self.hosted.host.end_connection(self.connection).ok();
        self.ours.shutdown(Shutdown::Both).ok();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// Each request asks the gate for the access the host's allowlist gives its method, so a control
    /// is asked of the gate as a control. A method the host does not offer controls, and so does a
    /// line the host cannot read as a request, whatever method it names, so a line with a control's
    /// name and no number to answer under is not let through as a read.
    #[test]
    fn each_line_asks_the_gate_for_the_access_its_method_has() {
        for operation in allowlist::OFFERED {
            let line = json!({"id": 1, "method": operation.method, "params": {}}).to_string();
            assert_eq!(
                access_of_line(&line),
                operation.access,
                "{}",
                operation.method
            );
        }
        for method in ["session.list", "pair.begin", "anything-else"] {
            let line = json!({"id": 1, "method": method, "params": {}}).to_string();
            assert_eq!(access_of_line(&line), Access::Control, "{method}");
        }
        for line in [
            "not json",
            r#"{"id":3}"#,
            r#"{"method":"instance.info","params":{}}"#,
            r#"{"id":-1,"method":"instance.info"}"#,
        ] {
            assert_eq!(access_of_line(line), Access::Control, "{line}");
        }
    }

    /// A `read` grant gives no answer, so a question is never put to a `read` device, and a `control`
    /// grant gives each answer the host offers a client.
    #[test]
    fn a_read_grant_gives_no_answer_and_a_control_grant_gives_each() {
        assert!(answers_for(Grant::Read).is_empty());
        assert_eq!(answers_for(Grant::Control), Answer::ALL.to_vec());
    }
}
