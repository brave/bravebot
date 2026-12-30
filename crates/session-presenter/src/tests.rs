// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

use bravebot_view_wire::{Pending, Row, RowKind};
use serde_json::{Value, json};

use crate::questions::{self, Asked, Change, Intent, Question};
use crate::rows::{self, Said, Shows};
use crate::text::{self, Layout, Segment};

/// The question waiting in a view, with `supported` set as the view sets it: for the four kinds a
/// client of a view may answer.
fn pending(kind: &str, data: Value) -> Pending {
    Pending {
        row: 4,
        request: 1,
        kind: kind.into(),
        supported: matches!(kind, "confirm" | "run" | "fetch" | "ask"),
        data,
    }
}

/// The card a payload of `kind` reads to, as a transcript row keeps the question.
fn card(kind: &str, data: &Value) -> Option<Question> {
    match questions::asked(kind, data) {
        Asked::Card(question) => Some(*question),
        _ => None,
    }
}

fn without(value: &Value, key: &str) -> Value {
    let mut copy = value.clone();
    if let Some(object) = copy.as_object_mut() {
        object.remove(key);
    }
    copy
}

fn with(value: &Value, key: &str, field: Value) -> Value {
    let mut copy = value.clone();
    copy[key] = field;
    copy
}

fn axes() -> Value {
    json!({"integrity": "untrusted", "confidentiality": "public"})
}

fn vetting() -> Value {
    json!({"verdict": "inconclusive", "reason": null, "label": null, "labelAxes": null, "detail": "no checker"})
}

/// A write as the bridge sends one, with every field.
fn changelog() -> Value {
    json!({
        "request": 1,
        "path": "CHANGELOG.md",
        "shownPath": "CHANGELOG.md",
        "intent": "edit",
        "untrusted": false,
        "remark": null,
        "credentials": [],
        "writtenSinceCheckout": false,
        "lineEndings": null,
        "hidden": 0,
        "hiddenNote": null,
        "outgoing": null,
        "existing": true,
        "added": 3,
        "removed": 0,
        "exact": true,
        "changes": [
            {"kind": "kept", "text": "# Changelog"},
            {"kind": "added", "text": "## 2.4.1"},
            {"kind": "elided", "lines": 209},
        ],
    })
}

fn hostile_write() -> Value {
    let mut write = changelog();
    write["untrusted"] = json!(true);
    write["intent"] = json!("create");
    write["existing"] = json!(false);
    write["credentials"] = json!(["AWS access key id, masked AKIA…0000, line 3"]);
    write["lineEndings"] = json!("Keeps the file as LF");
    write["remark"] = json!({
        "preview": ["This text was returned by an isolated reader of the forum page."],
        "lines": 1, "label": "(U,pub)", "labelAxes": axes(),
    });
    write
}

fn run_tests() -> Value {
    json!({
        "request": 1,
        "stages": [{
            "program": "npm",
            "resolved": "/opt/homebrew/bin/npm",
            "binary": "/opt/homebrew/Cellar/node/24.1.0/bin/node",
            "shownBinary": "/opt/homebrew/Cellar/node/24.1.0/bin/node",
            "startedAs": "/opt/homebrew/bin/npm",
            "args": ["test", "--", "--runInBand"],
            "display": "npm test -- --runInBand",
        }],
        "directory": "/work/storefront",
        "shownDirectory": "/work/storefront",
        "line": "npm test -- --runInBand",
        "plan": "npm test -- --runInBand",
        "writes": [],
        "shownWrites": [],
        "protected": false,
        "stdin": null,
        "releasesPrivate": false,
        "privateValue": false,
        "requestedScopes": [],
        "canBeRemembered": true,
        "ambient": [],
        "vouches": [{"program": "/opt/homebrew/bin/npm", "args": ["test"], "display": "npm test"}],
        "confinement": {
            "heading": "Limited to",
            "directories": ["/work/storefront"],
            "shownDirectories": ["/work/storefront"],
            "sentences": ["Cannot reach the network.", "Can write only inside the project."],
        },
        "notSandboxed": null,
        "unconfined": false,
        "unconfinedNote": null,
        "notRememberedNote": null,
        "summary": "Run the project tests",
    })
}

fn fetch_notes() -> Value {
    json!({
        "request": 1,
        "url": "https://docs.example.dev@releases.example.net/2.4",
        "host": "releases.example.net",
        "redirectedFrom": null,
        "maySession": true,
        "privateValue": false,
        "ambient": [],
        "summary": "Fetch one page to summarize it",
    })
}

fn pick_branch() -> Value {
    json!({
        "request": 1,
        "prompts": [
            {
                "header": "Branch",
                "question": "Which branch should the fix go on?",
                "multiple": false,
                "key": "branch",
                "place": "Question 1 of 2",
                "last": false,
                "rows": [
                    {"index": 0, "label": "main", "detail": "Commit straight to the default branch"},
                    {"index": 1, "label": "fix/checkout-rounding", "detail": null},
                ],
            },
            {
                "header": "Message", "question": "Anything to add?", "multiple": false,
                "key": "message", "place": "Question 2 of 2", "last": true, "rows": [],
            },
        ],
    })
}

/// One payload of each kind a question may be, as the bridge sends it.
fn every_kind() -> Vec<(&'static str, Value)> {
    vec![
        ("confirm", changelog()),
        ("run", run_tests()),
        ("fetch", fetch_notes()),
        ("ask", pick_branch()),
        (
            "output",
            json!({
                "request": 1, "command": "cat log", "reference": "output-1", "lines": 2, "hidden": 0,
                "hiddenNote": null, "output": "a\nb", "label": "(U,pri)", "labelAxes": axes(),
                "vetting": vetting(), "summary": "Read the log",
            }),
        ),
        (
            "vouch",
            json!({
                "request": 1, "path": "notes.md", "shownPath": "notes.md", "rule": "notes.md",
                "shownRule": "notes.md", "preview": "# Notes", "label": "(U,pub)", "labelAxes": axes(),
                "truncated": false, "hidden": 0, "hiddenNote": null, "vetting": vetting(),
            }),
        ),
        (
            "vet",
            json!({
                "request": 1, "origin": "https://example.net", "expects": "a summary", "summary": "Use it",
                "content": "text", "label": "(U,pub)", "labelAxes": axes(), "lines": 1, "hidden": 0,
                "hiddenNote": null, "picture": null, "vetting": vetting(),
            }),
        ),
        (
            "server",
            json!({
                "request": 1, "language": "rust", "program": "/usr/bin/rust-analyzer", "args": [],
                "argumentsLine": "", "workspace": "/work", "runsBuildTooling": true, "declared": false,
                "summary": "Start rust-analyzer",
            }),
        ),
        (
            "exposure",
            json!({
                "request": 1, "path": ".env", "shownPath": ".env", "credentials": ["API key, line 1"],
                "summary": "Read .env",
            }),
        ),
        (
            "host",
            json!({"request": 1, "hosts": ["registry.npmjs.org"]}),
        ),
        (
            "manifest",
            json!({"request": 1, "task": "tidy", "title": "tidy", "steps": ["1. read"]}),
        ),
        (
            "mcp-server",
            json!({
                "request": 1, "alias": "docs", "transport": "stdio", "command": ["npx", "docs"],
                "url": null, "program": "/usr/bin/npx",
                "variables": [{"name": "TOKEN", "stored": true}], "reads": [], "directory": null,
                "digest": "abc123", "requestedBy": ".mcp.json", "changed": false, "lines": ["Runs npx"],
                "fetching": [],
            }),
        ),
        (
            "mcp-tools",
            json!({
                "request": 1, "alias": "docs",
                "tools": [{
                    "name": "docs:search", "arguments": [{"text": "query: text", "choices": []}],
                    "description": "Search", "read_only": true,
                }],
                "refused": 0, "withheld": 0, "vetting": vetting(),
            }),
        ),
        (
            "mcp-call",
            json!({
                "request": 1, "alias": "docs", "tool": "search", "name": "docs:search",
                "arguments": [{"name": "query", "value": "\"rounding\""}], "description": null,
                "mayStand": true, "askedForPrivateArguments": false, "askedByAClass": false, "also": [],
            }),
        ),
        (
            "mcp-move",
            json!({
                "request": 1, "alias": "docs", "declared": "https://a.example", "destination": "https://b.example",
                "authority": "b.example:443", "mayRecord": true,
            }),
        ),
        (
            "plugin-hook",
            json!({
                "request": 1, "plugin": "lint", "moment": "after a write", "argv": ["lint", "--fix"],
                "records": true, "hidden": 0, "hiddenNote": null,
            }),
        ),
    ]
}

/// Every kind of question reads completely, as the kind the view names.
#[test]
fn every_kind_of_question_reads_completely() {
    for (kind, data) in every_kind() {
        assert!(card(kind, &data).is_some(), "{kind} did not read");
    }
    assert!(matches!(
        card("confirm", &hostile_write()),
        Some(Question::Write(write)) if write.untrusted
            && write.intent == Intent::Create
            && write.remark.as_ref().is_some_and(|remark| remark.label == "(U,pub)")
    ));
    assert!(matches!(
        card("run", &run_tests()),
        Some(Question::Run(run)) if run.stages[0].display == "npm test -- --runInBand"
    ));
    assert!(matches!(
        card("fetch", &fetch_notes()),
        Some(Question::Fetch(fetch)) if fetch.host == "releases.example.net"
    ));
    assert!(matches!(
        card("ask", &pick_branch()),
        Some(Question::Ask(ask)) if ask.prompts.len() == 2
    ));
}

/// A payload missing a field the bridge always sends, or holding one of another type, is not
/// read in part: its card is offered no answer.
#[test]
fn a_missing_or_mistyped_field_leaves_the_question_unanswerable() {
    for key in [
        "request",
        "shownPath",
        "intent",
        "untrusted",
        "existing",
        "added",
        "removed",
        "exact",
        "changes",
        "credentials",
        "writtenSinceCheckout",
        "hidden",
        "outgoing",
    ] {
        assert!(
            card("confirm", &without(&changelog(), key)).is_none(),
            "confirm without {key}"
        );
    }
    for key in [
        "line",
        "plan",
        "stages",
        "shownDirectory",
        "shownWrites",
        "requestedScopes",
        "ambient",
        "vouches",
        "releasesPrivate",
        "privateValue",
        "canBeRemembered",
        "protected",
        "summary",
    ] {
        assert!(
            card("run", &without(&run_tests(), key)).is_none(),
            "run without {key}"
        );
    }
    assert!(card("fetch", &without(&fetch_notes(), "ambient")).is_none());
    assert!(card("fetch", &without(&fetch_notes(), "privateValue")).is_none());
    assert!(card("confirm", &with(&changelog(), "intent", json!("delete"))).is_none());
    assert!(
        card(
            "confirm",
            &with(&changelog(), "changes", json!([{"kind": "added"}]))
        )
        .is_none()
    );
    assert!(card("confirm", &with(&changelog(), "credentials", json!("AKIA"))).is_none());
    assert!(
        card(
            "confirm",
            &with(&changelog(), "writtenSinceCheckout", json!("yes"))
        )
        .is_none()
    );
    assert!(card("confirm", &with(&changelog(), "added", json!(-1))).is_none());
    let bad_remark =
        json!({"preview": [], "lines": "one", "label": "(U,pub)", "labelAxes": axes()});
    assert!(card("confirm", &with(&changelog(), "remark", bad_remark)).is_none());
    assert!(
        card(
            "run",
            &with(&run_tests(), "stages", json!([{"program": "npm"}]))
        )
        .is_none()
    );
    assert!(
        card(
            "run",
            &with(&run_tests(), "ambient", json!([{"authority": "ssh"}]))
        )
        .is_none()
    );
    assert!(card("fetch", &with(&fetch_notes(), "host", json!(3))).is_none());
    assert!(
        card(
            "ask",
            &with(&pick_branch(), "prompts", json!([{"header": "x"}]))
        )
        .is_none()
    );
    assert!(card("confirm", &Value::Null).is_none());
    assert!(card("confirm", &json!([])).is_none());
}

/// The place of a field in a payload: each object key and each array index on the way to it.
#[derive(Debug, Clone)]
enum Step {
    Key(String),
    At(usize),
}

/// Every field in `value`, at every depth, by its place. An array's first item stands for the rest.
fn fields(value: &Value) -> Vec<Vec<Step>> {
    let mut found = Vec::new();
    match value {
        Value::Object(object) => {
            for (key, inner) in object {
                found.push(vec![Step::Key(key.clone())]);
                for mut below in fields(inner) {
                    below.insert(0, Step::Key(key.clone()));
                    found.push(below);
                }
            }
        }
        Value::Array(items) => {
            if let Some(first) = items.first() {
                for mut below in fields(first) {
                    below.insert(0, Step::At(0));
                    found.push(below);
                }
            }
        }
        _ => {}
    }
    found
}

/// `value` with the field at `place` taken out.
fn taken_out(value: &Value, place: &[Step]) -> Value {
    let mut copy = value.clone();
    let mut at = &mut copy;
    for step in &place[..place.len() - 1] {
        at = match step {
            Step::Key(key) => &mut at[key.as_str()],
            Step::At(index) => &mut at[*index],
        };
    }
    if let (Some(Step::Key(key)), Some(object)) = (place.last(), at.as_object_mut()) {
        object.remove(key);
    }
    copy
}

/// The payloads to take fields out of: one of each kind, a write with its remark, and a command
/// that nothing confines. The confined command's `notSandboxed` is `null` and the unconfined one's
/// `confinement` is, so taking either out is caught by the field being missing and not by the
/// command no longer saying how it is confined.
fn every_kind_with_every_field() -> Vec<(&'static str, Value)> {
    let mut kinds = every_kind();
    kinds.push(("confirm", hostile_write()));
    kinds.push(("run", unconfined()));
    kinds
}

/// A command nothing confines, with the sentence saying so.
fn unconfined() -> Value {
    with(
        &with(&run_tests(), "confinement", Value::Null),
        "notSandboxed",
        json!("Nothing confines this command."),
    )
}

/// The startup question as the bridge sends it to a client that may keep a yes.
fn trust_question() -> Value {
    json!({
        "directory": "/work", "shownDirectory": "/work", "keeping": "/state/k.jsonl",
        "shownKeeping": "/state/k.jsonl", "confinedLines": "A yes also runs confined lines unasked.",
    })
}

/// The startup question as the host sends it to a device, which keeps no yes (HOST-16).
fn device_trust_question() -> Value {
    json!({
        "directory": "/work", "shownDirectory": "/work", "keeping": null, "shownKeeping": null,
        "confinedLines": null,
    })
}

/// The rows the phone reads strictly, by their kind and event, as the bridge sends them.
fn strict_rows() -> Vec<(RowKind, &'static str, Value)> {
    vec![
        (
            RowKind::Activity,
            "tool.finished",
            json!({
                "call": 3, "verb": "Edit", "target": "src/lib.rs", "shownTarget": "src/lib.rs",
                "shownFile": "src/lib.rs", "tool": "edit_file", "namesAFile": true,
                "why": "", "note": "1 line", "failed": false,
                "untrusted": false, "changes": [{"kind": "added", "text": "x"}], "waitedSeconds": null,
            }),
        ),
        (
            RowKind::Quarantined,
            "quarantined",
            json!({
                "origin": "https://forum.example", "reach": "not_the_planner", "label": "(U,pub)",
                "labelAxes": axes(), "preview": ["a"], "lines": 40,
            }),
        ),
        (
            RowKind::Prompt,
            "turn.started",
            json!({
                "kind": "session_message", "direction": "from", "heading": "From reviewer",
                "kept": null, "session": "s2", "name": "reviewer", "label": "(U,pri)", "text": "hi",
            }),
        ),
        (
            RowKind::Prompt,
            "turn.started",
            json!({"kind": "watch", "number": 7, "path": "/etc/hosts"}),
        ),
        (
            RowKind::Prompt,
            "turn.started",
            json!({"kind": "vetted", "reference": "v1", "media": "image/png"}),
        ),
    ]
}

/// Every field the bridge sends is there in what the phone reads, at every depth and one that may
/// be `null` among them, so a payload from a bridge that leaves one out is not read as if it had
/// sent `null`. The same holds for the trust question and for the rows the phone reads strictly.
#[test]
fn a_payload_without_any_one_of_its_fields_is_unanswerable() {
    for (kind, data) in every_kind_with_every_field() {
        for place in fields(&data) {
            assert!(
                card(kind, &taken_out(&data, &place)).is_none(),
                "{kind} read without {place:?}"
            );
        }
    }
    // The question a device is sent has neither the record nor its spelling, so taking either out
    // is caught by the field being missing and not by the two no longer being there together.
    for question in [trust_question(), device_trust_question()] {
        for place in fields(&question) {
            assert!(
                questions::trust(&taken_out(&question, &place)).is_none(),
                "the trust question read without {place:?}"
            );
        }
    }
    for (kind, event, data) in strict_rows() {
        for place in fields(&data) {
            let read = rows::shows(&row(kind, event, taken_out(&data, &place)));
            assert_eq!(read, Shows::Unreadable, "{event} read without {place:?}");
        }
    }
}

/// A field the bridge comes to send that no reader draws or names as left out makes the payload
/// unreadable, so a card is never offered without something the person decides on.
#[test]
fn a_field_no_reader_accounts_for_leaves_the_question_unanswerable() {
    for (kind, data) in every_kind() {
        assert!(
            card(kind, &with(&data, "grantsMore", json!(true))).is_none(),
            "{kind} read with a field nobody accounted for"
        );
    }
    let stage = with(&run_tests()["stages"][0], "env", json!({}));
    assert!(card("run", &with(&run_tests(), "stages", json!([stage]))).is_none());
}

/// A field the card draws from its spelling for a person is left out, so its own value is not
/// read; only the spelling's is.
#[test]
fn a_field_drawn_by_its_spelling_is_left_out() {
    let stage = json!({
        "program": "npm", "resolved": 5, "binary": {"path": "/bin/node"}, "startedAs": null,
        "shownBinary": "npm", "args": [], "display": "npm",
    });
    assert!(card("run", &with(&run_tests(), "stages", json!([stage]))).is_some());
    let stage = without(&run_tests()["stages"][0], "shownBinary");
    assert!(card("run", &with(&run_tests(), "stages", json!([stage]))).is_none());
    let confinement = without(&run_tests()["confinement"], "shownDirectories");
    assert!(card("run", &with(&run_tests(), "confinement", confinement)).is_none());
}

/// A command is either confined or carries the sentence saying it is not. One with neither, or with
/// both, which would be a card that says two things about it, is unanswerable.
#[test]
fn a_command_confined_and_said_not_to_be_or_neither_is_unanswerable() {
    assert!(card("run", &run_tests()).is_some());
    assert!(card("run", &unconfined()).is_some());
    let neither = with(&run_tests(), "confinement", Value::Null);
    assert!(card("run", &neither).is_none());
    let both = with(
        &run_tests(),
        "notSandboxed",
        json!("Nothing confines this command."),
    );
    assert!(card("run", &both).is_none());
}

/// A command the planner asked to run with no sandbox comes with the sentence saying so, or it does
/// not read.
#[test]
fn an_unconfined_command_without_its_sentence_is_unanswerable() {
    let unconfined = with(&run_tests(), "unconfined", json!(true));
    assert!(card("run", &unconfined).is_none());
    let said = with(
        &unconfined,
        "unconfinedNote",
        json!("This command runs with no sandbox."),
    );
    assert!(card("run", &said).is_some());
}

/// The view's request decides where an answer goes. A payload that names another request is
/// unanswerable, and so is a kind this client does not know.
#[test]
fn a_payload_naming_another_request_or_an_unknown_kind_is_unanswerable() {
    assert_eq!(
        questions::waiting(&pending("confirm", with(&changelog(), "request", json!(2)))),
        Asked::Unanswerable
    );
    assert_eq!(
        questions::waiting(&pending("teleport", changelog())),
        Asked::Unanswerable
    );
    assert!(matches!(
        questions::waiting(&pending("confirm", changelog())),
        Asked::Card(question) if question.request() == 1
    ));
}

/// A question waiting in a view is answerable only where the view says a client of a view may
/// answer its kind, however completely its payload reads.
#[test]
fn a_question_the_view_does_not_support_is_unanswerable() {
    for (kind, data) in every_kind() {
        let waiting = questions::waiting(&pending(kind, data));
        let supported = matches!(kind, "confirm" | "run" | "fetch" | "ask");
        assert_eq!(matches!(waiting, Asked::Card(_)), supported, "{kind}");
    }
    let mut unsupported = pending("confirm", changelog());
    unsupported.supported = false;
    assert_eq!(questions::waiting(&unsupported), Asked::Unanswerable);
}

/// A question the host does not send a device arrives as a placeholder, and is shown as
/// answered on the computer, not as a question this client cannot read.
#[test]
fn a_withheld_question_is_answered_elsewhere() {
    let placeholder = json!({"withheld": true, "answer": "on the computer"});
    assert_eq!(
        questions::waiting(&pending("output", placeholder.clone())),
        Asked::AnsweredElsewhere
    );
    assert_eq!(
        questions::waiting(&pending("teleport", placeholder.clone())),
        Asked::AnsweredElsewhere
    );
    assert_eq!(
        questions::waiting(&pending("output", json!({"withheld": false}))),
        Asked::Unanswerable
    );
    let row = Row {
        id: 4,
        turn: 1,
        kind: RowKind::Approval,
        event: Some("output.request".into()),
        data: placeholder,
        resolved: true,
    };
    assert_eq!(rows::shows(&row), Shows::Approval(Asked::AnsweredElsewhere));
}

fn row(kind: RowKind, event: &str, data: Value) -> Row {
    Row {
        id: 7,
        turn: 1,
        kind,
        event: Some(event.into()),
        data,
        resolved: false,
    }
}

/// Each kind of row reads as what it shows, and a row the host sends as a placeholder is shown as
/// content this device is not sent, in its place.
#[test]
fn every_kind_of_row_reads_and_a_placeholder_keeps_its_place() {
    let prompt = row(
        RowKind::Prompt,
        "turn.started",
        json!({"kind": "user", "text": "fix it"}),
    );
    assert!(
        matches!(rows::shows(&prompt), Shows::Prompt(Said::User { text, address: None }) if text == "fix it")
    );
    let addressed = row(
        RowKind::Prompt,
        "turn.started",
        json!({
            "kind": "user", "text": "fix it", "address": {"definition": "reviewer", "standing": false},
        }),
    );
    assert!(matches!(
        rows::shows(&addressed),
        Shows::Prompt(Said::User {
            address: Some(_),
            ..
        })
    ));
    let attached = row(
        RowKind::Prompt,
        "turn.started",
        json!({"kind": "attached", "path": "a.png"}),
    );
    assert!(matches!(
        rows::shows(&attached),
        Shows::Prompt(Said::Attached { .. })
    ));
    let narration = row(
        RowKind::Narration,
        "narration",
        json!({"text": "Reading the tests", "command": null}),
    );
    assert!(matches!(rows::shows(&narration), Shows::Narration(_)));
    let shown = row(
        RowKind::Quarantined,
        "quarantined",
        json!({
            "origin": "https://forum.example", "reach": "not_the_planner", "label": "(U,pub)",
            "labelAxes": axes(), "preview": ["a"], "lines": 40,
        }),
    );
    assert!(matches!(rows::shows(&shown), Shows::Quarantined(shown) if shown.lines == 40));
    let elsewhere = row(
        RowKind::Quarantined,
        "quarantined",
        json!({
            "origin": "o", "reach": "elsewhere", "label": "(U,pub)", "labelAxes": axes(), "preview": [], "lines": 0,
        }),
    );
    assert_eq!(rows::shows(&elsewhere), Shows::Unreadable);
    let reply = row(
        RowKind::Reply,
        "turn.done",
        json!({"turn": 1, "reply": "Done.", "steps": 3}),
    );
    assert!(matches!(rows::shows(&reply), Shows::Reply(reply) if reply.reply == "Done."));
    let failed = row(
        RowKind::Error,
        "turn.error",
        json!({
            "kind": "backend", "message": "transport", "failureMessage": "The request did not get through.",
            "failureCodes": [], "accountMessage": null, "accountCommand": null,
        }),
    );
    assert!(
        matches!(rows::shows(&failed), Shows::Error(failure) if failure.failure_message.is_some())
    );
    let activity = row(
        RowKind::Activity,
        "tool.finished",
        json!({
            "call": 3, "verb": "Read", "target": "src/lib.rs", "shownTarget": "src/lib.rs",
            "shownFile": "src/lib.rs", "tool": "read_file", "namesAFile": true,
            "why": "", "note": "120 lines", "failed": false,
            "untrusted": false, "changes": [], "waitedSeconds": null,
        }),
    );
    assert!(matches!(rows::shows(&activity), Shows::Activity(activity) if activity.note.is_some()));
    let approval = row(RowKind::Approval, "confirm.request", changelog());
    assert!(matches!(
        rows::shows(&approval),
        Shows::Approval(Asked::Card(question)) if matches!(*question, Question::Write(_))
    ));

    for kind in [RowKind::Quarantined, RowKind::Activity, RowKind::Prompt] {
        let placeholder = row(kind, "quarantined", json!({"withheld": true}));
        assert_eq!(rows::shows(&placeholder), Shows::Withheld, "{kind:?}");
    }
    assert_eq!(
        rows::shows(&row(RowKind::Narration, "narration", json!({"text": 3}))),
        Shows::Unreadable
    );
}

/// A reply and an error read the fields their rows show and must have each of them, and the rest of
/// their payload, the session's accounting, is not read.
#[test]
fn a_reply_or_an_error_needs_the_fields_it_shows_and_not_the_accounting() {
    let failed = json!({
        "kind": "backend", "message": "transport", "failureMessage": "The request did not get through.",
        "failureCodes": [], "accountMessage": null, "accountCommand": null, "attempts": 3, "turn": 2,
    });
    assert!(matches!(
        rows::shows(&row(RowKind::Error, "turn.error", failed.clone())),
        Shows::Error(_)
    ));
    for key in [
        "kind",
        "failureMessage",
        "failureCodes",
        "accountMessage",
        "accountCommand",
    ] {
        assert_eq!(
            rows::shows(&row(RowKind::Error, "turn.error", without(&failed, key))),
            Shows::Unreadable,
            "an error read without {key}"
        );
    }
    let reply = json!({"turn": 1, "reply": "Done.", "steps": 3, "tokens": 120});
    assert!(matches!(
        rows::shows(&row(RowKind::Reply, "turn.done", reply.clone())),
        Shows::Reply(_)
    ));
    assert_eq!(
        rows::shows(&row(RowKind::Reply, "turn.done", without(&reply, "reply"))),
        Shows::Unreadable
    );
}

/// The startup question reads with its spelled directory, and its record and the record's
/// spelling are there together or not at all.
#[test]
fn the_trust_question_reads_with_its_record_and_spelling_together() {
    let question = trust_question();
    assert!(questions::trust(&question).is_some());
    assert!(questions::trust(&with(&question, "keeping", Value::Null)).is_none());
    assert!(questions::trust(&with(&question, "shownKeeping", json!(5))).is_none());
    assert!(questions::trust(&without(&question, "shownDirectory")).is_none());
    let device = json!({
        "directory": "/work", "shownDirectory": "/work", "keeping": null, "shownKeeping": null,
        "confinedLines": null,
    });
    assert!(questions::trust(&device).is_some());
}

/// A change that is not one of the four kinds does not read.
#[test]
fn a_change_reads_only_as_one_of_its_four_kinds() {
    assert!(matches!(
        card("confirm", &changelog()),
        Some(Question::Write(write)) if write.changes[2] == Change::Elided { lines: 209 }
    ));
    assert!(
        card(
            "confirm",
            &with(
                &changelog(),
                "changes",
                json!([{"kind": "moved", "text": "x"}])
            )
        )
        .is_none()
    );
    assert!(
        card(
            "confirm",
            &with(
                &changelog(),
                "changes",
                json!([{"kind": "kept", "text": "x", "colour": 1}])
            )
        )
        .is_none()
    );
}

fn marks(text: &str, layout: Layout) -> Vec<String> {
    text::segments(text, layout)
        .into_iter()
        .filter(|run| run.escaped)
        .map(|run| run.text)
        .collect()
}

/// A line break and a tab are kept in lines, and drawn as their marks in one line.
#[test]
fn a_line_break_and_a_tab_are_kept_in_lines_and_marked_in_one_line() {
    assert_eq!(
        text::joined(&text::segments("a\nb\tc", Layout::Lines)),
        "a\nb\tc"
    );
    assert_eq!(
        text::joined(&text::segments("a\nb\tc", Layout::OneLine)),
        "a\u{240A}b\u{2409}c"
    );
}

/// An override that would reverse a file name is written out, as a mark of its own.
#[test]
fn an_override_in_a_file_name_is_written_out_as_a_mark() {
    assert_eq!(
        text::segments("invoice\u{202E}txt.exe", Layout::OneLine),
        vec![
            Segment {
                text: "invoice".into(),
                escaped: false
            },
            Segment {
                text: "\u{2039}U+202E\u{203A}".into(),
                escaped: true
            },
            Segment {
                text: "txt.exe".into(),
                escaped: false
            },
        ]
    );
}

/// A zero-width character, a bell, a carriage return and a tag character are each marked, the
/// controls by their pictures as the terminal draws them.
#[test]
fn hidden_characters_and_controls_are_marked_as_the_terminal_marks_them() {
    assert_eq!(
        marks("ad\u{200B}min\u{7}\r\u{E0041}\u{85}\u{7F}", Layout::OneLine),
        [
            "\u{2039}U+200B\u{203A}",
            "\u{2407}",
            "\u{240D}",
            "\u{2039}U+E0041 A\u{203A}",
            "\u{2039}U+0085\u{203A}",
            "\u{2421}"
        ]
    );
}

/// Right-to-left letters and emoji are drawn as they are, and the joiner and the variation
/// selector inside an emoji are written out, because they can hide text too.
#[test]
fn letters_and_emoji_are_drawn_and_an_emojis_joiner_and_selector_are_written_out() {
    assert!(marks("שלום 123 \u{1F600}", Layout::OneLine).is_empty());
    assert_eq!(
        marks(
            "\u{2764}\u{FE0F} \u{1F468}\u{200D}\u{1F469}",
            Layout::OneLine
        ),
        ["\u{2039}U+FE0F\u{203A}", "\u{2039}U+200D\u{203A}"]
    );
}

/// Every character that sets or ends a text direction is a mark and never stays in a run of text, so
/// content cannot close the isolate an app puts around it or reorder the words around it.
#[test]
fn every_text_direction_control_is_a_mark_and_none_stays_in_text() {
    let controls = ('\u{202A}'..='\u{202E}')
        .chain('\u{2066}'..='\u{2069}')
        .chain(['\u{061C}', '\u{200E}', '\u{200F}']);
    for control in controls {
        let runs = text::segments(&format!("a{control}b"), Layout::OneLine);
        assert!(
            runs.iter()
                .all(|run| run.escaped || !run.text.contains(control)),
            "U+{:04X} stays in text: {runs:?}",
            u32::from(control)
        );
        assert_eq!(
            marks(&format!("a{control}b"), Layout::OneLine),
            [format!("\u{2039}U+{:04X}\u{203A}", u32::from(control))]
        );
    }
}

/// Text that spells a mark is drawn as text, so content cannot pass for one.
#[test]
fn text_that_spells_a_mark_is_not_one() {
    assert_eq!(
        text::segments("\u{2039}U+202E\u{203A} \u{2421}", Layout::OneLine),
        vec![Segment {
            text: "\u{2039}U+202E\u{203A} \u{2421}".into(),
            escaped: false
        }]
    );
}

/// A Windows line ending is one line break, and a lone carriage return is still marked.
#[test]
fn a_windows_line_ending_is_one_break_and_a_lone_carriage_return_is_marked() {
    assert_eq!(
        text::joined(&text::segments("a\r\nb", Layout::Lines)),
        "a\nb"
    );
    assert_eq!(marks("a\rb", Layout::Lines), ["\u{240D}"]);
}

/// A snippet for one line has its breaks and tabs as spaces, and is cut to a bound before
/// anything reads it.
#[test]
fn a_snippet_for_one_line_has_spaces_for_breaks_and_is_cut() {
    assert_eq!(
        text::one_line("fix this\nand\r\nthat\tnow"),
        "fix this and that now"
    );
    assert!(marks(&text::one_line("fix this\nand that"), Layout::OneLine).is_empty());
    assert_eq!(
        text::one_line(&"a".repeat(5000)).chars().count(),
        text::ONE_LINE_CHARACTERS
    );
    let cut = text::one_line(&format!("{}{}", "a".repeat(199), "\u{1F600}".repeat(10)));
    assert_eq!(cut.chars().last(), Some('\u{1F600}'));
}

/// A list of characters to mark, taken from Unicode's format, line separator and paragraph
/// separator categories with the other characters that draw as nothing or as a blank, by
/// inclusive ranges of code points. Every control character is on it besides.
const CATEGORY_LIST: &[(u32, u32)] = &[
    (0x00AD, 0x00AD),
    (0x034F, 0x034F),
    (0x0600, 0x0605),
    (0x061C, 0x061C),
    (0x06DD, 0x06DD),
    (0x070F, 0x070F),
    (0x0890, 0x0891),
    (0x08E2, 0x08E2),
    (0x115F, 0x1160),
    (0x17B4, 0x17B5),
    (0x180B, 0x180F),
    (0x200B, 0x200F),
    (0x2028, 0x202E),
    (0x2060, 0x2064),
    (0x2066, 0x206F),
    (0x2800, 0x2800),
    (0x3164, 0x3164),
    (0xFE00, 0xFE0F),
    (0xFEFF, 0xFEFF),
    (0xFFA0, 0xFFA0),
    (0xFFF9, 0xFFFB),
    (0x110BD, 0x110BD),
    (0x110CD, 0x110CD),
    (0x13430, 0x1343F),
    (0x1BCA0, 0x1BCA3),
    (0x1D173, 0x1D17A),
    (0xE0001, 0xE0001),
    (0xE0020, 0xE007F),
    (0xE0100, 0xE01EF),
];

fn on_the_category_list(code: u32) -> bool {
    code <= 0x1F
        || (0x7F..=0x9F).contains(&code)
        || CATEGORY_LIST
            .iter()
            .any(|(first, last)| (*first..=*last).contains(&code))
}

/// The phone marks the characters the terminal marks (LAYER-3), and differs from a list taken from
/// Unicode's categories at exactly these code points. It draws the Arabic and Syriac number and
/// verse marks, the Kaithi and Egyptian hieroglyph controls and the blank braille pattern, which
/// draw as a glyph or a blank cell, as the terminal does. It marks the default-ignorable code
/// points the list leaves out: U+2065, U+FFF0 to U+FFF8, and the code points of U+E0000 to
/// U+E0FFF that are neither on the list nor a variation selector. A character added to or dropped
/// from the core's list fails here.
#[test]
fn the_phone_marks_what_the_terminal_marks_and_differs_from_the_category_list_only_here() {
    let mut drawn_now = Vec::new();
    let mut marked_now = Vec::new();
    for c in (0..=0x10FFFF).filter_map(char::from_u32) {
        let code = c as u32;
        let now = text::segments(&c.to_string(), Layout::OneLine)
            .iter()
            .any(|run| run.escaped);
        match (on_the_category_list(code), now) {
            (true, false) => drawn_now.push(code),
            (false, true) => marked_now.push(code),
            _ => {}
        }
    }
    let mut expected_drawn: Vec<u32> = vec![
        0x0600, 0x0601, 0x0602, 0x0603, 0x0604, 0x0605, 0x06DD, 0x070F, 0x0890, 0x0891, 0x08E2,
        0x2800, 0x110BD, 0x110CD,
    ];
    expected_drawn.extend(0x13430..=0x1343F);
    assert_eq!(drawn_now, expected_drawn);
    let mut expected_marked: Vec<u32> = vec![0x2065];
    expected_marked.extend(0xFFF0..=0xFFF8);
    expected_marked.push(0xE0000);
    expected_marked.extend(0xE0002..=0xE001F);
    expected_marked.extend(0xE0080..=0xE00FF);
    expected_marked.extend(0xE01F0..=0xE0FFF);
    assert_eq!(marked_now, expected_marked);
}
