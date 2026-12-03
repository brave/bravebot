// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

//! How much of the host a connection may use before it has said who it is.
//!
//! The limits are global and not per address: loopback is one address however many programs use
//! it, and each device on a tailnet has an address of its own, so a per-address count would stop
//! nothing it was meant to. A program that fills them can keep a device from connecting, which the
//! person finds when pairing fails. It cannot be taken for a device.

use std::time::Duration;

/// What a listener holds a connection to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    /// Connections open at once, whoever they are. A connection past this is closed as it arrives.
    pub connections: usize,
    /// Connections that have not finished the handshake. One past this is closed as it arrives.
    pub handshakes: usize,
    /// How long a handshake may take from the moment the connection is accepted, and how long the
    /// first line of a device that is not paired may take after it, taken together.
    pub handshake: Duration,
    /// The longest line read from a connection, newline excluded. A line that reaches it without
    /// ending ends the connection.
    pub line: usize,
    /// The longest first line a device that is not paired may send, newline excluded. It is read
    /// within the time of the handshake.
    pub first_line: usize,
    /// The longest a write to a device may wait before the connection is given up.
    pub write: Duration,
    /// How long the host writes nothing to a paired device before it sends it a heartbeat.
    pub heartbeat: Duration,
    /// How long a paired device may send nothing before its connection is ended. A device answers a
    /// heartbeat with a line, which may be blank, so one that answers is never this quiet.
    pub silence: Duration,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            connections: 16,
            handshakes: 4,
            handshake: Duration::from_secs(10),
            line: 8 * 1024 * 1024,
            first_line: 4096,
            write: Duration::from_secs(5),
            heartbeat: Duration::from_secs(15),
            silence: Duration::from_secs(45),
        }
    }
}

/// The variable a test build reads a shorter silence from, in milliseconds.
#[cfg(feature = "test-limits")]
pub const TEST_SILENCE: &str = "BRAVEBOT_TEST_DEVICE_SILENCE_MS";

impl Limits {
    /// The limits a host listens with. In a build with the `test-limits` feature, which only the
    /// host's own tests turn on, `BRAVEBOT_TEST_DEVICE_SILENCE_MS` sets the silence, and the
    /// heartbeat to a third of it, as the defaults are, so a test sees a quiet device ended in
    /// seconds. `SILENCE,HEARTBEAT` sets both, so a test can have the host send no heartbeat before
    /// the silence is up. A build without the feature holds no code that reads it.
    pub fn for_this_build() -> Self {
        #[cfg(feature = "test-limits")]
        if let Some(limits) = Self::with_test_silence(std::env::var(TEST_SILENCE).ok().as_deref()) {
            return limits;
        }
        Self::default()
    }

    /// The defaults with the silence `milliseconds` gives, and a heartbeat a third of it or the
    /// one given after a comma, or `None` for a value that is not one or two whole numbers, the
    /// silence above 2 and a heartbeat above 0.
    #[cfg(any(test, feature = "test-limits"))]
    fn with_test_silence(milliseconds: Option<&str>) -> Option<Self> {
        let (silence, heartbeat) = match milliseconds?.split_once(',') {
            Some((silence, heartbeat)) => (silence, Some(heartbeat)),
            None => (milliseconds?, None),
        };
        let silence = silence.parse::<u64>().ok().filter(|ms| *ms >= 3)?;
        let heartbeat = match heartbeat {
            Some(heartbeat) => heartbeat.parse::<u64>().ok().filter(|ms| *ms >= 1)?,
            None => silence / 3,
        };
        Some(Self {
            heartbeat: Duration::from_millis(heartbeat),
            silence: Duration::from_millis(silence),
            ..Self::default()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A test build reads the silence it is given and a heartbeat a third of it, and keeps the
    /// defaults for a value it cannot use.
    #[test]
    fn a_test_build_reads_a_silence_and_a_heartbeat_a_third_of_it() {
        let limits = Limits::with_test_silence(Some("900")).unwrap();
        assert_eq!(
            (limits.heartbeat, limits.silence),
            (Duration::from_millis(300), Duration::from_millis(900))
        );
        assert_eq!(limits.connections, Limits::default().connections);
        let quiet = Limits::with_test_silence(Some("900,5000")).unwrap();
        assert_eq!(
            (quiet.heartbeat, quiet.silence),
            (Duration::from_millis(5000), Duration::from_millis(900))
        );
        for unusable in [
            None,
            Some(""),
            Some("soon"),
            Some("2"),
            Some("-5"),
            Some("900,"),
            Some("900,0"),
            Some("900,x"),
        ] {
            assert_eq!(Limits::with_test_silence(unusable), None, "{unusable:?}");
        }
    }
}
