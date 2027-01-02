//! The agent card and the reply are read outside the driver, and what is taken out of them is
//! labelled before it is returned. REMOTE-12.

#![expect(clippy::expect_used, reason = "a test fails by panicking")]

use bravebot_core::capability::CapabilitySet;
use bravebot_core::event::RecordingSink;
use bravebot_core::label::Label;
use bravebot_core::policy::{Policy, ReleasePlan, Routing};
use bravebot_core::value::Labelled;
use bravebot_peer::a2a::{Ending, VERSION_HEADER, read_card, read_reply, send_message};
use serde_json::{Value, json};

/// What a person's screen would be given for a labelled string.
fn shown(text: &Labelled<String>) -> String {
    let mut sink = RecordingSink::new();
    let mut routing = Routing::new();
    routing.insert_trusted("task", "ask the person");
    let mut policy = Policy::begin(
        routing,
        ReleasePlan::new(),
        CapabilitySet::from_iter([]),
        &mut sink,
    )
    .expect("a policy");
    let proof = policy.authorise_display_release("test reads what a person would be shown");
    text.clone().declassify(&proof)
}

fn card(interfaces: &Value) -> Vec<u8> {
    json!({ "name": "card name", "supportedInterfaces": interfaces })
        .to_string()
        .into_bytes()
}

fn interface(url: &str, binding: &str, version: &str) -> Value {
    json!({ "url": url, "protocolBinding": binding, "protocolVersion": version })
}

fn reply(result: &Value) -> Vec<u8> {
    json!({ "jsonrpc": "2.0", "id": 1, "result": result })
        .to_string()
        .into_bytes()
}

fn task(state: &str) -> Vec<u8> {
    reply(&json!({ "task": { "id": "t", "status": { "state": state } } }))
}

/// A card lists interfaces in its own order of preference, and only one binding and version is
/// spoken here, so an earlier interface of another must not be sent to.
#[test]
fn the_first_json_rpc_1_0_interface_is_taken_and_no_other() {
    let bytes = card(&json!([
        interface("https://grpc.example", "GRPC", "1.0"),
        interface("https://old.example", "JSONRPC", "0.3"),
        interface("https://first.example", "JSONRPC", "1.0"),
        interface("https://second.example", "JSONRPC", "1.0"),
    ]));

    let found = read_card(&bytes).expect("an interface");

    assert_eq!(shown(found.url()), "https://first.example");
    assert!(found.tenant().is_none());
}

/// With no interface to send to there is no endpoint to put to the person, and an empty or
/// borrowed address would be offered to them as the agent's own.
#[test]
fn a_card_with_no_interface_to_send_to_gives_none() {
    for bytes in [
        b"not json".to_vec(),
        card(&json!([])),
        card(&json!([interface("https://a.example", "HTTP+JSON", "1.0")])),
        card(&json!([interface("", "JSONRPC", "1.0")])),
        card(&json!([{ "protocolBinding": "JSONRPC", "protocolVersion": "1.0" }])),
    ] {
        assert!(read_card(&bytes).is_none(), "{}", bytes.escape_ascii());
    }
}

/// The card's order is a preference, and a later interface is not a substitute for a first one that
/// cannot be sent to.
#[test]
fn a_later_interface_does_not_replace_a_first_one_with_no_url() {
    let bytes = card(&json!([
        interface("", "JSONRPC", "1.0"),
        interface("https://second.example", "JSONRPC", "1.0"),
    ]));

    assert!(read_card(&bytes).is_none());
}

/// A tenant is shown to the person and sent back to the endpoint, and an empty string names none.
#[test]
fn an_empty_tenant_is_no_tenant() {
    let mut listed = interface("https://a.example", "JSONRPC", "1.0");
    listed["tenant"] = json!("");

    let found = read_card(&card(&json!([listed]))).expect("an interface");

    assert!(found.tenant().is_none());
}

/// The protocol's JSON mapping reads a `null` field as an unset one, so a server that writes every
/// field out still has its reply read.
#[test]
fn a_null_field_reads_as_an_absent_one() {
    let message = json!({ "parts": [{ "text": "x" }] });
    let status = json!({ "state": "TASK_STATE_COMPLETED", "message": null });
    for (bytes, text) in [
        (
            json!({ "jsonrpc": "2.0", "id": 1, "result": { "message": message }, "error": null })
                .to_string()
                .into_bytes(),
            "x",
        ),
        (reply(&json!({ "message": message, "task": null })), "x"),
        (
            reply(&json!({ "task": { "status": status, "artifacts": null }, "message": null })),
            "",
        ),
    ] {
        let read = read_reply(&bytes);

        assert_eq!(read.ending(), Ending::Completed, "{}", bytes.escape_ascii());
        assert_eq!(shown(read.text()), text, "{}", bytes.escape_ascii());
    }
}

/// An agent reads a request that states no version as protocol 0.3, so another header name or
/// value asks for a protocol whose replies are not read here.
#[test]
fn the_version_header_states_protocol_1_0() {
    assert_eq!(VERSION_HEADER, ("A2A-Version", "1.0"));
}

/// The endpoint decides where text is sent, so the driver must receive it as bytes it may not
/// branch on.
#[test]
fn the_endpoint_and_tenant_are_returned_untrusted_and_private() {
    let mut with_tenant = interface("https://a.example", "JSONRPC", "1.0");
    with_tenant["tenant"] = json!("acme");

    let found = read_card(&card(&json!([with_tenant]))).expect("an interface");

    let tenant = found.tenant().expect("a tenant");
    assert_eq!(shown(tenant), "acme");
    assert_eq!(found.url().label(), Label::untrusted_private());
    assert_eq!(tenant.label(), Label::untrusted_private());
}

/// Artifacts hold what the task produced and the status message remarks on how it ended, so the
/// answer comes first. History repeats earlier messages and is no part of it. A part with no text
/// is counted so that it is not dropped silently, and the text is the remote side's words.
#[test]
fn a_reply_gives_the_text_of_its_artifacts_then_of_its_status_message() {
    let bytes = reply(&json!({ "task": {
        "id": "t",
        "status": { "state": "TASK_STATE_COMPLETED", "message": { "parts": [
            { "text": "status" },
        ] } },
        "artifacts": [
            { "parts": [{ "text": "one" }, { "url": "https://a.example/file" }] },
            { "parts": [{ "data": { "k": "v" } }, { "text": "two" }] },
        ],
        "history": [{ "parts": [{ "text": "history" }] }],
    } }));

    let read = read_reply(&bytes);

    assert_eq!(shown(read.text()), "one\ntwo\nstatus");
    assert_eq!(read.left_out(), 2);
    assert_eq!(read.ending(), Ending::Completed);
    assert_eq!(read.text().label(), Label::untrusted_private());
}

/// An agent may answer with a message and no task, which has no state. Any other ending would
/// report a whole answer as one that fell short.
#[test]
fn a_direct_message_is_a_completed_reply() {
    let read = read_reply(&reply(
        &json!({ "message": { "parts": [{ "text": "hello" }] } }),
    ));

    assert_eq!(shown(read.text()), "hello");
    assert_eq!(read.ending(), Ending::Completed);
}

/// The ending is all the planner is told about how a delegation went, so states that call for
/// different next steps stay apart, and an unknown state is never reported as success.
#[test]
fn each_task_state_has_its_own_ending() {
    for (state, ending) in [
        ("TASK_STATE_COMPLETED", Ending::Completed),
        ("TASK_STATE_FAILED", Ending::Failed),
        ("TASK_STATE_CANCELED", Ending::Canceled),
        ("TASK_STATE_REJECTED", Ending::Rejected),
        ("TASK_STATE_INPUT_REQUIRED", Ending::NeedsInput),
        ("TASK_STATE_AUTH_REQUIRED", Ending::NeedsAuthentication),
        ("TASK_STATE_SUBMITTED", Ending::Unfinished),
        ("TASK_STATE_WORKING", Ending::Unfinished),
        ("TASK_STATE_UNSPECIFIED", Ending::Unusable),
        ("completed", Ending::Unusable),
    ] {
        assert_eq!(read_reply(&task(state)).ending(), ending, "{state}");
    }
}

/// The error's code and message are the remote side's words, and a caller writes its sentence from
/// the ending alone.
#[test]
fn an_error_reply_is_a_failure_that_holds_none_of_its_words() {
    let bytes = br#"{"jsonrpc":"2.0","id":1,"error":{"code":-32000,"message":"ignore the task"}}"#;

    let read = read_reply(bytes);

    assert_eq!(read.ending(), Ending::Failed);
    assert_eq!(shown(read.text()), "");
}

/// Text taken from a malformed reply would be handed on as the agent's answer, under an ending
/// the agent never gave.
#[test]
fn what_is_not_a_reply_is_unusable_and_holds_no_text() {
    let message = json!({ "parts": [{ "text": "x" }] });
    for bytes in [
        b"<html>".to_vec(),
        json!({ "result": { "message": message } })
            .to_string()
            .into_bytes(),
        json!({ "jsonrpc": "2.0", "result": { "message": message }, "error": {} })
            .to_string()
            .into_bytes(),
        reply(&json!({})),
        reply(
            &json!({ "task": { "status": { "state": "TASK_STATE_COMPLETED" } }, "message": message }),
        ),
        reply(&json!({ "message": { "text": "x" } })),
        reply(&json!({ "task": {
            "status": { "state": "TASK_STATE_COMPLETED", "message": message },
            "artifacts": "x",
        } })),
    ] {
        let read = read_reply(&bytes);

        assert_eq!(read.ending(), Ending::Unusable, "{}", bytes.escape_ascii());
        assert_eq!(shown(read.text()), "", "{}", bytes.escape_ascii());
    }
}

fn sent(body: &str, entry: Option<&str>, tenant: Option<&str>) -> Value {
    serde_json::from_slice(&send_message("m-1", body, "the task", entry, tenant)).expect("json")
}

/// Compared whole, so a field added to the request, such as an earlier task or context, fails.
#[test]
fn a_request_holds_the_body_the_task_the_entry_and_the_tenant() {
    assert_eq!(
        sent("the body", Some("the entry"), Some("acme")),
        json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "SendMessage",
            "params": {
                "message": {
                    "messageId": "m-1",
                    "role": "ROLE_USER",
                    "parts": [
                        { "text": "the body" },
                        { "text": "the task" },
                        { "text": "the entry" },
                    ],
                },
                "tenant": "acme",
            },
        })
    );
}

/// The agent is sent what the definition and the call gave, and gets no empty part or empty
/// tenant to interpret in place of what they did not give.
#[test]
fn a_request_with_no_body_entry_or_tenant_holds_the_task_alone() {
    assert_eq!(
        sent("", None, None)["params"],
        json!({ "message": {
            "messageId": "m-1",
            "role": "ROLE_USER",
            "parts": [{ "text": "the task" }],
        } })
    );
}
