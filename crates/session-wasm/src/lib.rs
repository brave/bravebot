// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

//! The Rust session client as the desktop and the host test client call it, built for WebAssembly.
//!
//! The client of [`bravebot_session_client`] does the client's work: framing, matching answers to
//! requests, applying the session view, joining a session, and the identity of every send. This
//! crate gives JavaScript the objects to call it with, through `wasm-bindgen`, and nothing more.
//! It adds no rule of the client's and reads no row: a view crosses as the JSON the client holds,
//! whole, and a payload in it is never read here.
//!
//! JavaScript owns the connection and the clock. It writes the lines the client asks it to write,
//! passes the bytes it reads to `receive`, and runs the timers the client asks for, then calls
//! `fire` when one is due. Each function it hands over is kept by number, so what the client holds
//! is only a number and the crate has no `unsafe` code.
//!
//! Nothing here is built for any target but `wasm32-unknown-unknown`.

#![forbid(unsafe_code)]
#![cfg(all(target_arch = "wasm32", target_os = "unknown"))]

mod functions;
mod session;

pub use functions::{fire, waiting_deadlines};
pub use session::{WasmClient, WasmSession};
