// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

//! What each of the phone's screens shows, read from a session's view ([session-presenter.md]).
//!
//! A presentation crate under LAYER-3: it reads the content of a session on purpose, to show it
//! to the person holding the phone, and nothing it returns reaches an effect, the driver or the
//! planner. Its readers turn the bridge's payloads into what a row or a question's card shows,
//! and its text segments mark each character that could hide, reorder or forge what is shown.
//! The view's own fields, which the bridge writes, decide where an answer goes: a payload never
//! does.
//!
//! [session-presenter.md]: https://github.com/brave/bravebot/blob/main/docs/specs/session-presenter.md

#![forbid(unsafe_code)]

pub mod cards;
pub mod drawer;
pub mod fixtures;
pub mod local;
pub mod messages;
pub mod pairing;
pub mod questions;
pub mod rows;
pub mod screens;
pub mod stopped;
pub mod text;

#[cfg(test)]
mod screen_tests;
#[cfg(test)]
mod tests;
