//! What a line from the editor is, read from its structure before any handler sees it (ACP-25).
//!
//! A line is a request, a notification or an answer only if it has that shape in JSON-RPC 2.0, and
//! a request or a notification only if its method is a row of the table for its class and its
//! `params` hold what the row names. Only the names and JSON types of members are looked at here,
//! and `jsonrpc` for its one value. What a parameter's value may be is the handler's to check.

use serde_json::{Map, Value};

const INVALID_REQUEST: i64 = -32600;
const METHOD_NOT_FOUND: i64 = -32601;
const INVALID_PARAMS: i64 = -32602;

/// A request the editor may make. The handler is chosen by a match over this with no default arm.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Call {
    Initialize,
    Authenticate,
    AuthStatus,
    NewSession,
    ForkSession,
    SetMode,
    SetConfigOption,
    Prompt,
}

/// A notification the editor may send.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Notice {
    Cancel,
    CancelRequest,
}

/// The JSON type a parameter has.
#[derive(Clone, Copy)]
enum Kind {
    Text,
    Integer,
    List,
    Object,
    /// A request id, as [`is_id`] has it.
    Id,
}

impl Kind {
    fn holds(self, value: &Value) -> bool {
        match self {
            Self::Text => value.is_string(),
            Self::Integer => value.is_i64() || value.is_u64(),
            Self::List => value.is_array(),
            Self::Object => value.is_object(),
            Self::Id => is_id(value),
        }
    }

    fn named(self) -> &'static str {
        match self {
            Self::Text => "a string",
            Self::Integer => "an integer",
            Self::List => "a list",
            Self::Object => "an object",
            Self::Id => "a string, an integer or null",
        }
    }
}

/// One parameter of a method. A member no row names is passed on unread.
struct Param {
    name: &'static str,
    kind: Kind,
    required: bool,
}

/// A parameter the method cannot be read without.
const fn required(name: &'static str, kind: Kind) -> Param {
    Param {
        name,
        kind,
        required: true,
    }
}

/// A parameter that may be left out or be null.
const fn optional(name: &'static str, kind: Kind) -> Param {
    Param {
        name,
        kind,
        required: false,
    }
}

const REQUESTS: &[(&str, Call, &[Param])] = &[
    (
        "initialize",
        Call::Initialize,
        &[
            required("protocolVersion", Kind::Integer),
            optional("clientCapabilities", Kind::Object),
        ],
    ),
    (
        "authenticate",
        Call::Authenticate,
        &[required("methodId", Kind::Text)],
    ),
    ("auth/status", Call::AuthStatus, &[]),
    (
        "session/new",
        Call::NewSession,
        &[
            required("cwd", Kind::Text),
            optional("mcpServers", Kind::List),
            optional("additionalDirectories", Kind::List),
        ],
    ),
    (
        "session/fork",
        Call::ForkSession,
        &[
            required("sessionId", Kind::Text),
            required("cwd", Kind::Text),
            optional("mcpServers", Kind::List),
            optional("additionalDirectories", Kind::List),
        ],
    ),
    (
        "session/set_mode",
        Call::SetMode,
        &[
            required("sessionId", Kind::Text),
            required("modeId", Kind::Text),
        ],
    ),
    (
        "session/set_config_option",
        Call::SetConfigOption,
        &[
            required("sessionId", Kind::Text),
            required("configId", Kind::Text),
            required("value", Kind::Text),
        ],
    ),
    (
        "session/prompt",
        Call::Prompt,
        &[
            required("sessionId", Kind::Text),
            required("prompt", Kind::List),
        ],
    ),
];

const NOTIFICATIONS: &[(&str, Notice, &[Param])] = &[
    (
        "session/cancel",
        Notice::Cancel,
        &[required("sessionId", Kind::Text)],
    ),
    (
        "$/cancel_request",
        Notice::CancelRequest,
        &[required("requestId", Kind::Id)],
    ),
];

/// What one line from the editor is.
#[derive(Debug, PartialEq)]
pub(crate) enum Line {
    /// A request of [`REQUESTS`], to be answered under `id`.
    Request {
        id: Value,
        call: Call,
        params: Value,
    },
    /// A notification of [`NOTIFICATIONS`].
    Notification { notice: Notice, params: Value },
    /// An answer to a question this side put: it has an `id` and a `result` or an `error`.
    Answer,
    /// To be answered with an error. `id` is the line's own where that is a request id, else null.
    Refused {
        id: Value,
        code: i64,
        message: String,
    },
    /// A notification or an answer that is not one: no reply and no effect.
    Ignored,
}

/// Whether `value` is a request id: a string, an integer or null.
fn is_id(value: &Value) -> bool {
    value.is_string() || value.is_i64() || value.is_u64() || value.is_null()
}

fn refused(id: Value, code: i64, message: impl Into<String>) -> Line {
    Line::Refused {
        id,
        code,
        message: message.into(),
    }
}

/// Read what `message` is.
///
/// A `method` member, of any type, makes a line a request where it has an `id` member and a
/// notification where it has none, so no line that names a method is taken for an answer. A line
/// with no `method` and any of `id`, `result` and `error` is an answer or nothing: it is never
/// replied to, since an error under its `id` would be read as the answer to the editor's own request
/// of that number.
pub(crate) fn read(message: &Value) -> Line {
    let Some(members) = message.as_object() else {
        return refused(Value::Null, INVALID_REQUEST, "not a JSON object");
    };
    let id = members.get("id");
    if members.contains_key("method") {
        return match id {
            Some(id) => request(members, id),
            None => notification(members),
        };
    }
    let outcome = members.contains_key("result") || members.contains_key("error");
    match id {
        Some(id) if outcome && versioned(members) && is_id(id) => Line::Answer,
        None if !outcome => refused(Value::Null, INVALID_REQUEST, "a message names a `method`"),
        _ => Line::Ignored,
    }
}

fn versioned(members: &Map<String, Value>) -> bool {
    members.get("jsonrpc").and_then(Value::as_str) == Some("2.0")
}

/// The method a line names and its `params`, where its envelope is that of a request or a
/// notification.
fn envelope(members: &Map<String, Value>) -> Result<(&str, Option<&Value>), &'static str> {
    if !versioned(members) {
        return Err("`jsonrpc` must be \"2.0\"");
    }
    let Some(method) = members.get("method").and_then(Value::as_str) else {
        return Err("`method` must be a string");
    };
    if members.contains_key("result") || members.contains_key("error") {
        return Err("a message with a `method` carries no `result` or `error`");
    }
    match members.get("params") {
        None | Some(Value::Null) => Ok((method, None)),
        Some(params @ (Value::Object(_) | Value::Array(_))) => Ok((method, Some(params))),
        Some(_) => Err("`params` must be an object"),
    }
}

fn request(members: &Map<String, Value>, id: &Value) -> Line {
    if !is_id(id) {
        return refused(
            Value::Null,
            INVALID_REQUEST,
            "`id` must be a string, an integer or null",
        );
    }
    let (method, params) = match envelope(members) {
        Ok(read) => read,
        Err(problem) => return refused(id.clone(), INVALID_REQUEST, problem),
    };
    let Some((_, call, schema)) = REQUESTS.iter().find(|(name, ..)| *name == method) else {
        return refused(
            id.clone(),
            METHOD_NOT_FOUND,
            format!("unknown method `{method}`"),
        );
    };
    match checked(schema, params) {
        Ok(params) => Line::Request {
            id: id.clone(),
            call: *call,
            params,
        },
        Err(problem) => refused(id.clone(), INVALID_PARAMS, problem),
    }
}

fn notification(members: &Map<String, Value>) -> Line {
    let Ok((method, params)) = envelope(members) else {
        return Line::Ignored;
    };
    let Some((_, notice, schema)) = NOTIFICATIONS.iter().find(|(name, ..)| *name == method) else {
        return Line::Ignored;
    };
    match checked(schema, params) {
        Ok(params) => Line::Notification {
            notice: *notice,
            params,
        },
        Err(_) => Line::Ignored,
    }
}

/// `params` as an object that holds what `schema` names. Absent and null read as `{}`.
fn checked(schema: &[Param], params: Option<&Value>) -> Result<Value, String> {
    let members = match params {
        None => Map::new(),
        Some(Value::Object(members)) => members.clone(),
        Some(_) => return Err("`params` must be an object".to_string()),
    };
    for param in schema {
        match members.get(param.name) {
            None if param.required => return Err(format!("`{}` is required", param.name)),
            Some(Value::Null) if !param.required => {}
            Some(value) if !param.kind.holds(value) => {
                return Err(format!("`{}` must be {}", param.name, param.kind.named()));
            }
            _ => {}
        }
    }
    Ok(Value::Object(members))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[expect(clippy::panic, reason = "a test fails by panicking")]
    fn code_and_id(line: &Value) -> (i64, Value) {
        match read(line) {
            Line::Refused { id, code, .. } => (code, id),
            other => panic!("{line} was read as {other:?}"),
        }
    }

    /// A value of each JSON type but the ones a test says are accepted.
    fn values_but(accepted: &[Value]) -> Vec<Value> {
        [
            json!(null),
            json!(true),
            json!(2),
            json!(1.5),
            json!("2.0"),
            json!([]),
            json!({}),
        ]
        .into_iter()
        .filter(|value| !accepted.contains(value))
        .collect()
    }

    /// ACP-25: a batch, a scalar and an object that names nothing are each an invalid request with
    /// a null id. Rejects: any of them dropped, or a batch read element by element.
    #[test]
    fn a_line_that_is_no_object_or_names_nothing_is_an_invalid_request() {
        for line in [
            json!([{"jsonrpc": "2.0", "id": 1, "method": "initialize",
                "params": {"protocolVersion": 1}}]),
            json!([]),
            json!(42),
            json!("initialize"),
            json!(true),
            json!(null),
            json!({}),
            json!({"jsonrpc": "2.0"}),
            json!({"jsonrpc": "2.0", "params": {}}),
        ] {
            assert_eq!(code_and_id(&line), (INVALID_REQUEST, Value::Null), "{line}");
        }
    }

    /// ACP-25: a request's envelope is checked member by member, and the error is under the line's
    /// id only where that id is one. Rejects: a missing or other version let through, an id of
    /// another type echoed, a non-string method or scalar `params` reaching a handler, and a line
    /// holding both a method and an outcome being dispatched.
    #[test]
    fn a_request_with_a_bad_envelope_is_refused_under_its_own_id_where_that_id_is_one() {
        let good = json!({"jsonrpc": "2.0", "id": 7, "method": "initialize",
            "params": {"protocolVersion": 1}});
        assert!(matches!(read(&good), Line::Request { .. }), "{good}");
        let mut unversioned = good.clone();
        unversioned.as_object_mut().unwrap().remove("jsonrpc");
        assert_eq!(code_and_id(&unversioned), (INVALID_REQUEST, json!(7)));
        let mut bad = Vec::new();
        for version in
            values_but(&[json!("2.0")])
                .into_iter()
                .chain([json!("1.0"), json!("2"), json!("2.0 ")])
        {
            bad.push(("jsonrpc", version));
        }
        for method in values_but(&[json!("2.0")]) {
            bad.push(("method", method));
        }
        for params in values_but(&[json!(null), json!([]), json!({})]) {
            bad.push(("params", params));
        }
        bad.push(("result", json!({})));
        bad.push(("result", json!(null)));
        bad.push(("error", json!({"code": 1, "message": "no"})));
        for (member, value) in bad {
            let mut line = good.clone();
            line[member] = value;
            assert_eq!(code_and_id(&line), (INVALID_REQUEST, json!(7)), "{line}");
        }
        for id in [
            json!(true),
            json!(1.5),
            json!(7.0),
            json!([7]),
            json!({"a": 1}),
        ] {
            let mut line = good.clone();
            line["id"] = id;
            assert_eq!(code_and_id(&line), (INVALID_REQUEST, Value::Null), "{line}");
        }
    }

    /// ACP-25: a string, an integer of either sign and null are ids, and each is kept as it was
    /// sent. Rejects: only numbers, or only positive ones, and null taken for no id.
    #[expect(clippy::panic, reason = "a test fails by panicking")]
    #[test]
    fn a_string_an_integer_and_null_are_ids() {
        for id in [
            json!("a"),
            json!(""),
            json!(0),
            json!(-3),
            json!(u64::MAX),
            json!(null),
        ] {
            let mut line = json!({"jsonrpc": "2.0", "method": "initialize",
                "params": {"protocolVersion": 1}});
            line["id"] = id.clone();
            match read(&line) {
                Line::Request { id: kept, .. } => assert_eq!(kept, id, "{line}"),
                other => panic!("{line} was read as {other:?}"),
            }
        }
    }

    /// ACP-25: a notification that is not one is dropped without a reply. Rejects: a cancel
    /// without the version or with params of another shape being carried out, and a reply to it.
    #[test]
    fn a_notification_with_a_bad_envelope_is_ignored() {
        for line in [
            json!({"method": "session/cancel", "params": {"sessionId": "s"}}),
            json!({"jsonrpc": "1.0", "method": "session/cancel", "params": {"sessionId": "s"}}),
            json!({"jsonrpc": "2.0", "method": 7, "params": {"sessionId": "s"}}),
            json!({"jsonrpc": "2.0", "method": "session/cancel", "params": 7}),
            json!({"jsonrpc": "2.0", "method": "session/cancel", "params": ["s"]}),
            json!({"jsonrpc": "2.0", "method": "session/cancel", "params": {}}),
            json!({"jsonrpc": "2.0", "method": "session/cancel", "params": {"sessionId": 7}}),
            json!({"jsonrpc": "2.0", "method": "session/cancel", "params": {"sessionId": "s"},
                "result": {}}),
            json!({"jsonrpc": "2.0", "method": "$/cancel_request", "params": {}}),
            json!({"jsonrpc": "2.0", "method": "$/cancel_request",
                "params": {"requestId": {}}}),
            json!({"jsonrpc": "2.0", "method": "no/such"}),
        ] {
            assert_eq!(read(&line), Line::Ignored, "{line}");
        }
    }

    /// ACP-25: a request method sent as a notification does nothing, and a notification method
    /// sent as a request is a method this side does not have. Rejects: one table for both classes.
    #[test]
    fn a_method_of_the_wrong_class_is_unknown() {
        for (method, params) in [
            ("session/cancel", json!({"sessionId": "s"})),
            ("$/cancel_request", json!({"requestId": 1})),
            ("session/update", json!({})),
            ("session/request_permission", json!({})),
            ("elicitation/create", json!({})),
            ("no/such", json!({})),
            ("no/such", json!([])),
        ] {
            let line = json!({"jsonrpc": "2.0", "id": 4, "method": method, "params": params});
            assert_eq!(code_and_id(&line), (METHOD_NOT_FOUND, json!(4)), "{line}");
        }
        for (method, ..) in REQUESTS {
            let line = json!({"jsonrpc": "2.0", "method": method,
                "params": {"protocolVersion": 1, "sessionId": "s", "prompt": []}});
            assert_eq!(read(&line), Line::Ignored, "{line}");
        }
    }

    /// ACP-25: each row's parameters are required with their types, and nothing else is looked at.
    /// Rejects: a parameter left to the handler to miss, an optional one read when null, and an
    /// unknown member such as `_meta` refused.
    #[expect(clippy::panic, reason = "a test fails by panicking")]
    #[test]
    fn each_method_takes_the_params_its_row_names() {
        let prompt = json!({"type": "text", "text": "hi"});
        let valid = [
            (
                "initialize",
                json!({"protocolVersion": 1, "clientCapabilities": {}}),
            ),
            ("authenticate", json!({"methodId": "brave"})),
            ("auth/status", json!({})),
            (
                "session/new",
                json!({"cwd": "/p", "mcpServers": [], "additionalDirectories": []}),
            ),
            (
                "session/fork",
                json!({
                    "sessionId": "s1",
                    "cwd": "/p",
                    "mcpServers": [],
                    "additionalDirectories": [],
                }),
            ),
            (
                "session/set_mode",
                json!({"sessionId": "s", "modeId": "ask"}),
            ),
            (
                "session/set_config_option",
                json!({"sessionId": "s", "configId": "mode", "value": "ask"}),
            ),
            (
                "session/prompt",
                json!({"sessionId": "s", "prompt": [prompt]}),
            ),
        ];
        assert_eq!(valid.len(), REQUESTS.len(), "a row has no case here");
        for (method, params) in &valid {
            let mut extended = params.clone();
            extended["_meta"] = json!({"key": "v"});
            extended["extra"] = json!(7);
            let line = json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": extended,
                "extra": true});
            let Line::Request { params: kept, .. } = read(&line) else {
                panic!("{line} was refused: {:?}", read(&line));
            };
            assert_eq!(kept, extended, "{line}");
            let (_, _, schema) = REQUESTS.iter().find(|(name, ..)| name == method).unwrap();
            for param in *schema {
                let refuses = |value: Option<Value>| {
                    let mut params = params.clone();
                    match value {
                        Some(value) => params[param.name] = value,
                        None => drop(params.as_object_mut().unwrap().remove(param.name)),
                    }
                    let line = json!({"jsonrpc": "2.0", "id": 1, "method": method,
                        "params": params});
                    match read(&line) {
                        Line::Refused { code, .. } => {
                            assert_eq!(code, INVALID_PARAMS, "{line}");
                            true
                        }
                        _ => false,
                    }
                };
                assert!(refuses(Some(json!(1.5))), "{method} {}", param.name);
                assert!(refuses(Some(json!(true))), "{method} {}", param.name);
                assert_eq!(refuses(None), param.required, "{method} {}", param.name);
                assert_eq!(
                    refuses(Some(Value::Null)),
                    param.required,
                    "{method} {}",
                    param.name
                );
            }
            let listed = json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": [params]});
            assert_eq!(code_and_id(&listed).0, INVALID_PARAMS, "{listed}");
        }
    }

    /// ACP-25: absent and null `params` are `{}`, so a method with a required parameter is
    /// refused for the parameter and not for the envelope.
    #[test]
    fn absent_and_null_params_are_an_empty_object() {
        for line in [
            json!({"jsonrpc": "2.0", "id": 1, "method": "initialize"}),
            json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": null}),
        ] {
            assert_eq!(code_and_id(&line), (INVALID_PARAMS, json!(1)), "{line}");
        }
    }

    /// ACP-25: the two notifications, with a null `requestId` read as the id it is.
    #[expect(clippy::panic, reason = "a test fails by panicking")]
    #[test]
    fn the_listed_notifications_are_read() {
        for (line, expected) in [
            (
                json!({"jsonrpc": "2.0", "method": "session/cancel",
                    "params": {"sessionId": "s"}}),
                Notice::Cancel,
            ),
            (
                json!({"jsonrpc": "2.0", "method": "$/cancel_request",
                    "params": {"requestId": 3}}),
                Notice::CancelRequest,
            ),
            (
                json!({"jsonrpc": "2.0", "method": "$/cancel_request",
                    "params": {"requestId": null}}),
                Notice::CancelRequest,
            ),
        ] {
            match read(&line) {
                Line::Notification { notice, .. } => assert_eq!(notice, expected, "{line}"),
                other => panic!("{line} was read as {other:?}"),
            }
        }
    }

    /// ACP-25: an answer has the version, an id and a `result` or an `error`, and no `method`.
    /// Rejects: an unversioned approval taken, a line with neither outcome consuming a question,
    /// and a line naming a method read as an answer.
    #[test]
    fn only_a_versioned_line_with_an_id_and_an_outcome_is_an_answer() {
        for line in [
            json!({"jsonrpc": "2.0", "id": 1, "result": {}}),
            json!({"jsonrpc": "2.0", "id": 1, "result": null}),
            json!({"jsonrpc": "2.0", "id": 1, "error": {"code": 1, "message": "no"}}),
            json!({"jsonrpc": "2.0", "id": 1, "result": {}, "error": {}}),
        ] {
            assert_eq!(read(&line), Line::Answer, "{line}");
        }
        for line in [
            json!({"id": 1, "result": {}}),
            json!({"jsonrpc": "1.0", "id": 1, "result": {}}),
            json!({"jsonrpc": 2.0, "id": 1, "result": {}}),
            json!({"jsonrpc": "2.0", "result": {}}),
            json!({"jsonrpc": "2.0", "id": true, "result": {}}),
            json!({"jsonrpc": "2.0", "id": 1.5, "error": {}}),
            json!({"jsonrpc": "2.0", "id": 1}),
            json!({"jsonrpc": "2.0", "id": 1, "params": {}}),
            json!({"error": {}}),
        ] {
            assert_eq!(read(&line), Line::Ignored, "{line}");
        }
        for method in [json!(7), json!(null), json!("session/request_permission")] {
            let mut line = json!({"jsonrpc": "2.0", "id": 1, "result": {}});
            line["method"] = method;
            assert_ne!(read(&line), Line::Answer, "{line}");
            assert_ne!(read(&line), Line::Ignored, "{line}");
        }
    }
}
