// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

//! The JavaScript functions the client calls, kept by number, and how the client's failures cross.
//!
//! The client asks for a `Transport` and a `Timer` that are `Send + Sync`, and a JavaScript
//! function is neither. Each function JavaScript hands over is kept in a table that belongs to the
//! thread, and what the client holds is its number, so no `unsafe` code is needed to say it can be
//! shared. WebAssembly here has one thread, so the table is the only place a function lives.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::time::Duration;

use bravebot_session_client::{ClientError, RefusalReason, Timer, Transport};
use js_sys::{Error, Function, Object, Reflect};
use wasm_bindgen::prelude::*;

/// A function with the value it is called on.
type Kept = (Function, JsValue);

thread_local! {
    /// The functions JavaScript has handed over and not yet taken back, by number.
    static FUNCTIONS: RefCell<HashMap<u32, Kept>> = RefCell::new(HashMap::new());
    /// The deadlines the client has asked for and JavaScript has not yet fired or cancelled, by
    /// number. JavaScript keeps the matching timer.
    static WAITING: RefCell<HashMap<u32, Box<dyn FnOnce()>>> = RefCell::new(HashMap::new());
    static NEXT: Cell<u32> = const { Cell::new(0) };
}

/// A number no other function or deadline has.
pub(crate) fn next() -> u32 {
    NEXT.with(|next| {
        let number = next.get().wrapping_add(1);
        next.set(number);
        number
    })
}

/// Keeps `function`, which is called on `this`, and gives its number.
pub(crate) fn keep(function: Function, this: JsValue) -> u32 {
    let number = next();
    FUNCTIONS.with(|table| table.borrow_mut().insert(number, (function, this)));
    number
}

/// Lets go of the function with this number. Whatever is running it goes on, since a call takes
/// its own copy first.
pub(crate) fn forget(number: u32) {
    FUNCTIONS.with(|table| table.borrow_mut().remove(&number));
}

/// Calls the kept function with up to two arguments. It is copied out of the table first, so the
/// function may keep or forget functions itself. A throw comes back as an error.
pub(crate) fn call(number: u32, arguments: &[JsValue]) -> Result<JsValue, JsValue> {
    let Some((function, this)) = FUNCTIONS.with(|table| table.borrow().get(&number).cloned())
    else {
        return Err(JsValue::from_str("the function was let go of"));
    };
    match arguments {
        [] => function.call0(&this),
        [first] => function.call1(&this, first),
        [first, second] => function.call2(&this, first, second),
        _ => Err(JsValue::from_str("a call has at most two arguments")),
    }
}

/// The connection the client writes its lines to: two functions JavaScript gave, `write(line)`,
/// which may throw, and `close()`.
pub(crate) struct JsTransport {
    pub(crate) write: u32,
    pub(crate) close: u32,
}

impl Transport for JsTransport {
    fn write_line(&self, line: &str) -> Result<(), String> {
        call(self.write, &[JsValue::from_str(line)])
            .map(|_| ())
            .map_err(|error| {
                error
                    .as_string()
                    .or_else(|| Error::from(error).message().as_string())
                    .unwrap_or_else(|| "the write failed".to_owned())
            })
    }

    fn close(&self) {
        // A close of a connection that has ended is fine, and a throw from it has no one to tell.
        drop(call(self.close, &[]));
    }
}

/// The timers the client asks for: `schedule(milliseconds, number)` starts one, and JavaScript
/// calls [`fire`] with the number when it is due. `cancel(number)` stops it, so JavaScript keeps no
/// timer for a deadline the client has taken back.
pub(crate) struct JsTimer {
    pub(crate) schedule: u32,
    pub(crate) cancel: u32,
}

impl Timer for JsTimer {
    fn schedule(
        &self,
        after: Duration,
        fire: Box<dyn FnOnce() + Send>,
    ) -> Box<dyn FnOnce() + Send> {
        let number = next();
        WAITING.with(|waiting| waiting.borrow_mut().insert(number, fire));
        let milliseconds = JsValue::from_f64(after.as_secs_f64() * 1000.0);
        if call(self.schedule, &[milliseconds, JsValue::from(number)]).is_err() {
            // No timer was started, so the deadline can never come, and the request would wait
            // with nothing to end it. It is failed as a deadline fails, a turn later, since the
            // client is in the middle of a call now.
            if let Some(fire) = WAITING.with(|waiting| waiting.borrow_mut().remove(&number)) {
                wasm_bindgen_futures::spawn_local(async move { fire() });
            }
        }
        let cancel = self.cancel;
        Box::new(move || {
            if WAITING
                .with(|waiting| waiting.borrow_mut().remove(&number))
                .is_some()
            {
                drop(call(cancel, &[JsValue::from(number)]));
            }
        })
    }
}

/// Runs the deadline with this number, once, as JavaScript's timer for it comes due. A number that
/// was cancelled or already run does nothing.
#[wasm_bindgen]
pub fn fire(number: u32) {
    // The deadline is taken out before it runs, since it may write a line and ask for another.
    let due = WAITING.with(|waiting| waiting.borrow_mut().remove(&number));
    if let Some(due) = due {
        due();
    }
}

/// How many deadlines are scheduled and neither fired nor cancelled. A diagnostic: a client that
/// has answered every request and ended its connection has none.
#[wasm_bindgen(js_name = waitingDeadlines)]
#[must_use]
pub fn waiting_deadlines() -> u32 {
    WAITING.with(|waiting| u32::try_from(waiting.borrow().len()).unwrap_or(u32::MAX))
}

fn set(object: &Object, key: &str, value: &JsValue) {
    // Setting a property on a plain error cannot fail, and a failure leaves the property off.
    drop(Reflect::set(object, &JsValue::from_str(key), value));
}

/// The word the host gives for a refusal's reason, which a client reads and the message it writes
/// for a person it does not.
fn reason_word(reason: RefusalReason) -> &'static str {
    match reason {
        RefusalReason::PastCeiling => "past_ceiling",
        RefusalReason::OneTurnGrant => "one_turn_grant",
    }
}

/// A failure as a JavaScript `Error`: named for the kind of failure, with the bridge's own message
/// and without the client's wording around it, and with the code, the outcome, the reason's word
/// and the message id as properties where the failure has them.
pub(crate) fn failure(error: &ClientError) -> JsValue {
    let message = match error {
        ClientError::Rpc { message, .. }
        | ClientError::JoinRefused { message, .. }
        | ClientError::UnknownSend { message, .. } => message,
        ClientError::ConnectionLost { detail } => detail,
        ClientError::Capability(text)
        | ClientError::Protocol(text)
        | ClientError::Unsupported(text)
        | ClientError::StaleAction(text)
        | ClientError::Storage(text) => text,
    };
    let thrown = Error::new(message);
    thrown.set_name(error.name());
    let object: &Object = thrown.as_ref();
    if let Some(code) = error.code() {
        set(object, "code", &JsValue::from_str(code));
    }
    if let Some(outcome) = error.outcome() {
        set(object, "outcome", &JsValue::from_str(outcome.as_str()));
    }
    if let Some(reason) = error.refusal_reason() {
        set(object, "reason", &JsValue::from_str(reason_word(reason)));
    }
    if let ClientError::UnknownSend { message_id, .. } = error {
        set(object, "messageId", &JsValue::from_str(message_id));
    }
    thrown.into()
}

/// A failure of the call itself, before the client was asked: an argument that is not what the
/// call takes.
pub(crate) fn bad_argument(text: &str) -> JsValue {
    failure(&ClientError::Unsupported(text.to_owned()))
}
