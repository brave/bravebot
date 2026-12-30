// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

//! The objects JavaScript calls the client through.
//!
//! A call that asks the client for something gives a `Promise` that settles when the client does.
//! A result crosses as the JSON text the client's own value writes, and a view as the JSON of the
//! view it holds, whole. A failure crosses as an `Error` named for its kind (see
//! [`crate::functions::failure`]). Nothing here reads a row.

use std::cell::RefCell;
use std::collections::HashMap;
use std::future::Future;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use bravebot_session_client::{
    AskAnswer, Client, ClientError, Deadlines, Decision, Options, Session, Workspace,
};
use js_sys::{Function, Promise, Reflect};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::future_to_promise;

use crate::functions::{JsTimer, JsTransport, bad_argument, call, failure, forget, keep};

/// The numbers of the functions one client keeps, which `release` lets go of.
type Kept = Rc<RefCell<Vec<u32>>>;

/// A function the client may call, as the client's hook for an event.
type Hook = Arc<dyn Fn(&str) + Send + Sync>;

/// A workspace the host test client may open, as JavaScript writes it.
#[derive(Deserialize)]
struct WorkspaceArgument {
    id: String,
    name: String,
    directory: String,
}

/// Keeps `function`, called on `host`, and notes its number.
fn remember(kept: &Kept, host: &JsValue, function: Function) -> u32 {
    let number = keep(function, host.clone());
    kept.borrow_mut().push(number);
    number
}

/// The property `name` of `host`, as a function.
fn function_of(host: &JsValue, name: &str) -> Result<Function, JsValue> {
    Reflect::get(host, &JsValue::from_str(name))?
        .dyn_into::<Function>()
        .map_err(|_| bad_argument(&format!("{name} is a function")))
}

/// The property `name` of `host` as a function, or none where it is not given.
fn optional_function_of(host: &JsValue, name: &str) -> Result<Option<Function>, JsValue> {
    let value = Reflect::get(host, &JsValue::from_str(name))?;
    if value.is_undefined() || value.is_null() {
        return Ok(None);
    }
    value
        .dyn_into::<Function>()
        .map(Some)
        .map_err(|_| bad_argument(&format!("{name} is a function when it is given")))
}

/// The hook `name` of `host`, which gets the detail of the event, or none.
fn hook_of(kept: &Kept, host: &JsValue, name: &str) -> Result<Option<Hook>, JsValue> {
    let Some(function) = optional_function_of(host, name)? else {
        return Ok(None);
    };
    let number = remember(kept, host, function);
    Ok(Some(Arc::new(move |detail: &str| {
        // A hook that throws has no one to tell: the client already reports its own failures.
        drop(call(number, &[JsValue::from_str(detail)]));
    })))
}

fn json<T: Serialize>(value: &T) -> Result<JsValue, JsValue> {
    serde_json::to_string(value)
        .map(|text| JsValue::from_str(&text))
        .map_err(|error| failure(&ClientError::Protocol(error.to_string())))
}

/// A promise for a call whose result is its JSON.
fn promise<F, T>(future: F) -> Promise
where
    F: Future<Output = Result<T, ClientError>> + 'static,
    T: Serialize,
{
    future_to_promise(async move {
        match future.await {
            Ok(value) => json(&value),
            Err(error) => Err(failure(&error)),
        }
    })
}

/// A promise for a call that gives nothing.
fn finished<F>(future: F) -> Promise
where
    F: Future<Output = Result<(), ClientError>> + 'static,
{
    future_to_promise(async move {
        match future.await {
            Ok(()) => Ok(JsValue::UNDEFINED),
            Err(error) => Err(failure(&error)),
        }
    })
}

/// A request number, which is a whole number JavaScript can hold exactly.
fn request_number(value: f64) -> Result<u64, JsValue> {
    const LARGEST: f64 = 9_007_199_254_740_991.0;
    if !value.is_finite() || value < 0.0 || value.fract() != 0.0 || value > LARGEST {
        return Err(bad_argument("a request number is a whole number"));
    }
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "checked above to be a whole, non-negative number below 2^53"
    )]
    let number = value as u64;
    Ok(number)
}

/// The names of devices, from the JSON array JavaScript wrote.
fn names(text: &str) -> Result<Vec<String>, JsValue> {
    serde_json::from_str(text).map_err(|_| bad_argument("devices are a list of names"))
}

/// The client of one connection to a host or a bridge.
#[wasm_bindgen]
pub struct WasmClient {
    client: Client,
    kept: Kept,
}

#[wasm_bindgen]
impl WasmClient {
    /// Makes a client over the connection `host` describes. `host` has `write(line)`, which may
    /// throw, `close()`, `schedule(milliseconds, number)` and `cancel(number)`, and may have
    /// `onClosed(detail)` and `onDiagnostic(detail)`. `workspaces` is a JSON array of
    /// `{id, name, directory}`. `request_milliseconds` is the longest a request waits for its
    /// answer, or none for no limit.
    ///
    /// # Errors
    ///
    /// An `Error` named `UnsupportedError` where an argument is not what is described.
    #[wasm_bindgen(constructor)]
    pub fn new(
        host: &JsValue,
        workspaces: &str,
        request_milliseconds: Option<f64>,
    ) -> Result<WasmClient, JsValue> {
        let kept = Kept::default();
        let built = Self::build(host, workspaces, request_milliseconds, &kept);
        if built.is_err() {
            // What was kept before the argument that was wrong is let go of.
            for number in kept.borrow_mut().drain(..) {
                forget(number);
            }
        }
        built
    }

    fn build(
        host: &JsValue,
        workspaces: &str,
        request_milliseconds: Option<f64>,
        kept: &Kept,
    ) -> Result<WasmClient, JsValue> {
        let write = remember(kept, host, function_of(host, "write")?);
        let close = remember(kept, host, function_of(host, "close")?);
        let schedule = remember(kept, host, function_of(host, "schedule")?);
        let cancel = remember(kept, host, function_of(host, "cancel")?);
        let workspaces: Vec<WorkspaceArgument> = serde_json::from_str(workspaces)
            .map_err(|_| bad_argument("workspaces are a list of id, name and directory"))?;
        let deadlines = request_milliseconds
            .map(|milliseconds| {
                Duration::try_from_secs_f64(milliseconds / 1000.0)
                    .map(|after| Deadlines {
                        after,
                        timer: Arc::new(JsTimer { schedule, cancel }),
                    })
                    .map_err(|_| bad_argument("a request deadline is a number of milliseconds"))
            })
            .transpose()?;
        let options = Options {
            workspaces: workspaces
                .into_iter()
                .map(|workspace| Workspace {
                    id: workspace.id,
                    name: workspace.name,
                    directory: workspace.directory,
                })
                .collect(),
            deadlines,
            on_closed: hook_of(kept, host, "onClosed")?,
            on_diagnostic: hook_of(kept, host, "onDiagnostic")?,
            ..Options::default()
        };
        let client = Client::new(Arc::new(JsTransport { write, close }), options);
        Ok(WasmClient {
            client,
            kept: kept.clone(),
        })
    }

    /// Gives the client the bytes read from the connection.
    pub fn receive(&self, chunk: &[u8]) {
        self.client.receive(chunk);
    }

    /// Tells the client the connection ended, and why.
    #[wasm_bindgen(js_name = transportClosed)]
    pub fn transport_closed(&self, detail: &str) {
        self.client.transport_closed(detail);
    }

    /// Asks the connection to close. The end reaches the client through `transportClosed`.
    pub fn disconnect(&self) {
        self.client.disconnect();
    }

    /// Lets go of every function this client and its sessions kept. Call it once the connection
    /// has ended, and not from inside a callback of this client.
    pub fn release(&self) {
        for number in self.kept.borrow_mut().drain(..) {
            forget(number);
        }
    }

    /// Whether the connection has ended.
    #[must_use]
    pub fn closed(&self) -> bool {
        self.client.closed()
    }

    /// Whether the client ended the connection itself, as for a request past its deadline.
    #[wasm_bindgen(js_name = endedItself)]
    #[must_use]
    pub fn ended_itself(&self) -> bool {
        self.client.ended_itself()
    }

    /// The sessions the client held with a view when the connection ended, as a JSON array.
    ///
    /// # Errors
    ///
    /// An `Error` named `ProtocolError` where the list cannot be written.
    #[wasm_bindgen(js_name = heldWhenEnded)]
    pub fn held_when_ended(&self) -> Result<JsValue, JsValue> {
        json(&self.client.held_when_ended())
    }

    /// The workspaces the client may open, by id and name, as a JSON array.
    ///
    /// # Errors
    ///
    /// An `Error` named `ProtocolError` where the list cannot be written.
    pub fn workspaces(&self) -> Result<JsValue, JsValue> {
        json(&self.client.workspaces())
    }

    /// Describes the runtime, as JSON.
    pub fn describe(&self) -> Promise {
        let client = self.client.clone();
        promise(async move { client.describe().await })
    }

    /// Describes the host's instance, as JSON.
    pub fn instance(&self) -> Promise {
        let client = self.client.clone();
        promise(async move { client.instance().await })
    }

    /// Starts a session in the workspace with this id. The promise gives a [`WasmSession`].
    #[wasm_bindgen(js_name = createSession)]
    pub fn create_session(&self, workspace: String) -> Promise {
        let (client, kept) = (self.client.clone(), self.kept.clone());
        future_to_promise(async move {
            match client.create_session(&workspace).await {
                Ok(session) => Ok(JsValue::from(WasmSession::of(session, &kept))),
                Err(error) => Err(failure(&error)),
            }
        })
    }

    /// Joins the session with this id. The promise gives a [`WasmSession`].
    pub fn attach(&self, id: String) -> Promise {
        let (client, kept) = (self.client.clone(), self.kept.clone());
        future_to_promise(async move {
            match client.attach(&id).await {
                Ok(session) => Ok(JsValue::from(WasmSession::of(session, &kept))),
                Err(error) => Err(failure(&error)),
            }
        })
    }

    /// Sends a request of any method and gives the answer's JSON. For tests and diagnosis: the
    /// host refuses a method it does not offer, so this does no more than the calls above.
    /// The package that uses this object does not hand it to the code that uses the client.
    pub fn raw(&self, method: String, params: &str) -> Promise {
        let client = self.client.clone();
        let params: Value = match serde_json::from_str(params) {
            Ok(value) => value,
            Err(_) => return Promise::reject(&bad_argument("parameters are a JSON value")),
        };
        promise(async move { client.raw(&method, params).await })
    }
}

/// One session of a client.
#[wasm_bindgen]
pub struct WasmSession {
    session: Session,
    kept: Kept,
    /// The function of each subscription, by the number the client gave it.
    listeners: RefCell<HashMap<u32, u32>>,
}

impl WasmSession {
    fn of(session: Session, kept: &Kept) -> Self {
        Self {
            session,
            kept: kept.clone(),
            listeners: RefCell::default(),
        }
    }
}

#[wasm_bindgen]
impl WasmSession {
    /// The session's id.
    #[must_use]
    pub fn id(&self) -> String {
        self.session.id().to_owned()
    }

    /// The whole view as JSON, or none before the view starts.
    ///
    /// # Errors
    ///
    /// An `Error` named `ProtocolError` where the view cannot be written.
    pub fn view(&self) -> Result<JsValue, JsValue> {
        self.session
            .view()
            .map_or(Ok(JsValue::NULL), |view| json(&*view))
    }

    /// Whether the view has ended, so no more changes will come. It reads no more than that, so the
    /// adapter can let go of a session nobody listens to without reading its view.
    pub fn ended(&self) -> bool {
        self.session.view().is_some_and(|view| view.ended.is_some())
    }

    /// The startup trust question, as JSON, or none.
    ///
    /// # Errors
    ///
    /// An `Error` named `ProtocolError` where the question cannot be written.
    #[wasm_bindgen(js_name = startupTrust)]
    pub fn startup_trust(&self) -> Result<JsValue, JsValue> {
        self.session
            .startup_trust()
            .map_or(Ok(JsValue::NULL), |question| json(&question))
    }

    /// The devices watching the session, as a JSON array.
    ///
    /// # Errors
    ///
    /// An `Error` named `ProtocolError` where the list cannot be written.
    pub fn devices(&self) -> Result<JsValue, JsValue> {
        json(&self.session.devices())
    }

    /// Calls `listener()` with no argument whenever the view changes. The listener reads the view
    /// with `view()` if it wants it, so nothing of the view is copied for a change nobody reads.
    /// Gives the number to pass to `unsubscribe`.
    pub fn subscribe(&self, listener: Function) -> u32 {
        let function = keep(listener, JsValue::NULL);
        self.kept.borrow_mut().push(function);
        let number = self.session.subscribe(move |_| {
            // A listener that throws is the caller's to handle in its own function.
            drop(call(function, &[]));
        });
        let number = u32::try_from(number).unwrap_or(u32::MAX);
        self.listeners.borrow_mut().insert(number, function);
        number
    }

    /// Stops the listener with this number and lets go of its function.
    pub fn unsubscribe(&self, number: u32) {
        self.session.unsubscribe(u64::from(number));
        if let Some(function) = self.listeners.borrow_mut().remove(&number) {
            self.kept.borrow_mut().retain(|kept| *kept != function);
            forget(function);
        }
    }

    /// Sends a message, as JSON of the result.
    pub fn send(&self, text: String) -> Promise {
        let session = self.session.clone();
        promise(async move { session.send(&text).await })
    }

    /// Sends the message again under the id it first went out under, as JSON of the result.
    pub fn resend(&self, message_id: String, text: String) -> Promise {
        let session = self.session.clone();
        promise(async move { session.resend(&message_id, &text).await })
    }

    /// Asks the host what became of a message, as JSON.
    #[wasm_bindgen(js_name = messageStatus)]
    pub fn message_status(&self, message_id: String) -> Promise {
        let session = self.session.clone();
        promise(async move { session.message_status(&message_id).await })
    }

    /// Answers the startup trust question. `devices` is a JSON array of device names.
    #[wasm_bindgen(js_name = answerTrust)]
    pub fn answer_trust(&self, trusted: bool, devices: &str) -> Promise {
        let devices = match names(devices) {
            Ok(devices) => devices,
            Err(error) => return Promise::reject(&error),
        };
        let session = self.session.clone();
        finished(async move { session.answer_trust(trusted, &devices).await })
    }

    /// Answers the question on screen with an approve or a reject. `decision` is the client's word
    /// for it, and `devices` a JSON array of device names.
    pub fn decide(&self, request: f64, decision: &str, devices: &str) -> Promise {
        let prepared = request_number(request).and_then(|request| {
            let decision = Decision::from_word(decision).map_err(|error| failure(&error))?;
            Ok((request, decision, names(devices)?))
        });
        let (request, decision, devices) = match prepared {
            Ok(prepared) => prepared,
            Err(error) => return Promise::reject(&error),
        };
        let session = self.session.clone();
        finished(async move { session.decide(request, decision, &devices).await })
    }

    /// Answers the agent's question on screen. `answers` is a JSON array of answers.
    pub fn answer(&self, request: f64, answers: &str) -> Promise {
        let prepared = request_number(request).and_then(|request| {
            let values: Vec<Value> = serde_json::from_str(answers)
                .map_err(|_| bad_argument("answers are a list of answers"))?;
            let answers = values
                .iter()
                .map(AskAnswer::from_json)
                .collect::<Result<Vec<_>, _>>()
                .map_err(|error| failure(&error))?;
            Ok((request, answers))
        });
        let (request, answers) = match prepared {
            Ok(prepared) => prepared,
            Err(error) => return Promise::reject(&error),
        };
        let session = self.session.clone();
        finished(async move { session.answer(request, &answers).await })
    }

    /// Cancels the turn, or the one the target names, as JSON of the result.
    pub fn cancel(&self, target: Option<f64>) -> Promise {
        let target = match target.map(request_number).transpose() {
            Ok(target) => target,
            Err(error) => return Promise::reject(&error),
        };
        let session = self.session.clone();
        promise(async move { session.cancel(target).await })
    }

    /// Closes the session on the host, as JSON of the result.
    pub fn close(&self) -> Promise {
        let session = self.session.clone();
        promise(async move { session.close().await })
    }
}
