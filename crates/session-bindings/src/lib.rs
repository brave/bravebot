// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

//! The phone's session client as the Kotlin and Swift apps call it, through UniFFI
//! ([session-bindings.md]).
//!
//! Each exported object wraps the core's own from `bravebot-session-client`, and each interface
//! the platform implements meets the core's through a bridge, so the rules of the client and the
//! link stay the core's. The values the platform sees are declared here and converted from the
//! core's, so UniFFI's derives, and the `unsafe` code they write, stay in this crate. A row's
//! payload and a question's payload cross as the JSON value the bridge sent, whole.
//!
//! [session-bindings.md]: https://github.com/brave/bravebot/blob/main/docs/specs/session-bindings.md

#![deny(unsafe_code)]

/// UniFFI's scaffolding: the library's version contract, its checksums and the buffers each call
/// crosses with, as extern functions.
#[expect(
    clippy::allow_attributes,
    reason = "LAYER-4's test of unsafe code reads an allow, not an expect, as the site that names it"
)]
#[allow(
    unsafe_code,
    reason = "UniFFI's scaffolding is extern functions that read and write the buffers a call crosses with"
)]
mod setup {
    uniffi::setup_scaffolding!();
}

pub use setup::UniFfiTag;

mod bridge;
#[expect(
    clippy::allow_attributes,
    reason = "LAYER-4's test of unsafe code reads an allow, not an expect, as the site that names it"
)]
#[allow(
    unsafe_code,
    reason = "UniFFI's derives write an unsafe impl of its FFI traits for each value the platform sees"
)]
mod ffi;
#[expect(
    clippy::allow_attributes,
    reason = "LAYER-4's test of unsafe code reads an allow, not an expect, as the site that names it"
)]
#[allow(
    unsafe_code,
    reason = "UniFFI's derives and exports write extern functions and unsafe impls for each object and interface"
)]
mod objects;

#[cfg(test)]
mod tests;

pub use ffi::*;
pub use objects::*;
