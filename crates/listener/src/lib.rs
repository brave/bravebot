// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

//! The host's authenticated network listener.
//!
//! [`identity`] makes the keys and names a key by its hash, [`registry`] holds the devices the
//! person paired, and [`server`] accepts connections over TLS 1.3 and serves each device the
//! registry allows through a [`server::Service`]. This crate depends on nothing that opens a
//! session, so what a device is answered is what the caller of [`server::Listener::start`] gives it.

#![forbid(unsafe_code)]

// The `test-limits` feature shortens how long a quiet device is kept, for the host's tests. It is
// refused where debug assertions are off or a panic aborts, as in a release build, so a release
// holds no code that reads its variable.
#[cfg(all(feature = "test-limits", any(not(debug_assertions), panic = "abort")))]
compile_error!(
    "the test-limits feature is for tests: it is refused where debug assertions are off or a panic aborts, as in a release build"
);

mod der;
pub mod identity;
pub mod invitation;
pub mod limits;
pub mod pairing;
#[cfg(test)]
mod pairing_tests;
#[cfg(any(test, feature = "testing"))]
pub mod phone;
pub mod registry;
#[cfg(test)]
mod revocation_tests;
pub mod server;
#[cfg(test)]
mod serving_tests;
mod tls;
