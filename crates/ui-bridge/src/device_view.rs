// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

//! What a paired device is shown of a session (decision 19 in
//! `docs/design/mobile/decisions-and-tradeoffs.md`).
//!
//! A device is sent only the events named in [`EVENTS`], and its copy of the view has every row the
//! bridge marked as coming from somewhere nobody vouched for replaced by a placeholder that keeps
//! the row's place. A question that holds such content is not offered to it, and is answered on the
//! computer, and so is a question of a kind a device does not answer.
//!
//! What decides is the bridge's own: an event's name, a row's kind, the `untrusted` flag the agent
//! sets from a value's label, and whether a field that only ever holds such content is there. No
//! text of a row is read.

use crate::turn::Kind;
use crate::view::{Row, RowKind, Update};
use serde_json::{Value, json};
use std::sync::Arc;

/// Whether a connection that is not a device can answer a question of the kind given, in the
/// session named. A question a device is not offered is put only where one can, and is otherwise
/// refused when it is asked, as one nobody can answer is.
pub type Locally = Arc<dyn Fn(&str, Kind) -> bool + Send + Sync>;

/// The events a device is sent. Any other is not: it either repeats what the view holds, or is a
/// window's alone. A name added to the bridge reaches no device until it is named here.
pub const EVENTS: &[&str] = &[
    "agent.ready",
    "session.view.initial",
    "session.view.update",
    "session.view.snapshot",
    "session.suspended",
    "session.closed",
    "trust.request",
];

/// The events that carry a view, which a device is sent its own copy of.
pub const VIEWS: &[&str] = &[
    "session.view.initial",
    "session.view.update",
    "session.view.snapshot",
];

/// Whether the bridge marked `data` as holding what came from somewhere nobody vouched for. Only
/// the flag is read: it is the agent's word, set from the value's label.
fn untrusted(data: &Value) -> bool {
    data.get("untrusted").and_then(Value::as_bool) == Some(true)
}

/// The kinds of question a device can be offered, which are the ones a client of the host can
/// answer. Any other, such as reading a command's output or vouching for a file, holds content
/// nobody vouched for by what it is, and is answered on the computer.
const OFFERED: &[&str] = &["confirm", "run", "fetch", "ask"];

/// Whether a device is not offered the question of `kind` that `data` describes: one of a kind it is
/// not offered, one the agent marked `untrusted`, a write with the remark an isolated processor
/// wrote, which is always untrusted, and a fetch a redirect led to, whose address a remote server
/// chose. Only the kind, the flag and whether those fields are there are read.
pub fn question_withheld(kind: &str, data: &Value) -> bool {
    let present = |field: &str| data.get(field).is_some_and(|value| !value.is_null());
    !OFFERED.contains(&kind) || untrusted(data) || present("remark") || present("redirectedFrom")
}

/// Whether a device is shown `row` only as a placeholder: a quarantined preview, an activity whose
/// output lines the agent marked as content nobody vouched for, and a question it is not offered.
fn withheld(row: &Row) -> bool {
    match row.kind {
        RowKind::Quarantined => true,
        RowKind::Activity => untrusted(&row.data),
        // A row with no question's name is no question a device can be offered.
        RowKind::Approval => row
            .event
            .as_deref()
            .and_then(|event| event.strip_suffix(".request"))
            .is_none_or(|kind| question_withheld(kind, &row.data)),
        RowKind::Prompt | RowKind::Narration | RowKind::Reply | RowKind::Error => false,
    }
}

/// The startup question as a device is asked it (decision 17). A device's yes holds for the session
/// alone and is never kept, so the question offers it no record to keep the yes in. A device cannot
/// say it was shown that confined lines would run unasked, so it is not told that a yes grants it.
pub fn trust_question_for_a_device(data: &mut Value) {
    if let Some(question) = data.as_object_mut() {
        for field in ["keeping", "shownKeeping", "confinedLines"] {
            if question.contains_key(field) {
                question.insert(field.to_string(), Value::Null);
            }
        }
    }
}

/// What a device is told of a session it opened (`session.new`'s answer), with nothing about keeping a
/// yes to the startup question: a device's yes is never kept (decision 17), so it is offered no record
/// and not told a yes runs confined lines unasked, and it is not told where a kept yes is written. That
/// a kept yes answered for the session, and where it reaches, are kept.
pub fn opening_for_a_device(opened: &mut Value) {
    trust_question_for_a_device(opened);
    if let Some(remembered) = opened.get_mut("remembered").and_then(Value::as_object_mut) {
        remembered.remove("path");
        remembered.remove("shownPath");
    }
}

/// The placeholder a withheld row is shown as: its place and kind, and none of its content. A
/// question's says it is answered on the computer.
fn placeholder(row: &Row) -> Value {
    match row.kind {
        RowKind::Approval => json!({"withheld": true, "answer": "on the computer"}),
        _ => json!({"withheld": true}),
    }
}

/// The view as a device is shown it: each withheld row's content replaced by a placeholder with
/// the same id, turn, kind, event and resolution, and a question it is not offered left out of what
/// waits on it. Returns the number of that question, which the device may not answer.
pub fn for_a_device(update: &mut Update) -> Option<u64> {
    for row in update.rows.iter_mut().filter(|row| withheld(row)) {
        row.data = placeholder(row);
    }
    let question = update
        .pending
        .as_ref()
        .filter(|pending| question_withheld(&pending.kind, &pending.data))
        .map(|pending| pending.request);
    if question.is_some() {
        update.pending = None;
    }
    question
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::view::{Pending, Status};

    const SENTINEL: &str = "SENTINEL-the-device-must-not-see-this";

    fn row(id: u64, kind: RowKind, data: Value) -> Row {
        Row {
            id,
            turn: 1,
            kind,
            event: Some("an.event".into()),
            data,
            resolved: false,
        }
    }

    fn an_update(rows: Vec<Row>, pending: Option<Pending>) -> Update {
        Update {
            sequence: 7,
            turn: 1,
            target: 1,
            status: Status::Running,
            pending,
            rows,
            omitted: 0,
            actor: None,
        }
    }

    /// A quarantined preview, an untrusted activity and an untrusted question reach a device as
    /// placeholders that keep their place, and the text marked with a sentinel is nowhere in what
    /// it is sent. Rows nothing marked are sent whole.
    #[test]
    fn what_nobody_vouched_for_reaches_a_device_as_a_placeholder_in_its_place() {
        let labelled = json!({"label": "(U,pub)", "preview": [SENTINEL], "lines": 1});
        let mut update = an_update(
            vec![
                row(1, RowKind::Prompt, json!({"prompt": "look"})),
                row(2, RowKind::Quarantined, labelled),
                row(
                    3,
                    RowKind::Activity,
                    json!({"target": SENTINEL, "untrusted": true}),
                ),
                row(
                    4,
                    RowKind::Activity,
                    json!({"target": "src/lib.rs", "untrusted": false}),
                ),
                row(
                    5,
                    RowKind::Approval,
                    json!({"request": 9, "path": SENTINEL, "untrusted": true}),
                ),
                row(6, RowKind::Narration, json!({"text": "reading"})),
            ],
            Some(Pending {
                row: 5,
                request: 9,
                kind: "confirm".into(),
                supported: true,
                data: json!({"request": 9, "path": SENTINEL, "untrusted": true}),
            }),
        );
        // A question kind a device is offered, so only the flag withholds it.
        update.rows[4].event = Some("confirm.request".into());
        let kept: Vec<(u64, u64, RowKind, Option<String>, bool)> = update
            .rows
            .iter()
            .map(|row| (row.id, row.turn, row.kind, row.event.clone(), row.resolved))
            .collect();

        assert_eq!(for_a_device(&mut update), Some(9));

        let sent = serde_json::to_string(&update).unwrap();
        assert!(!sent.contains(SENTINEL), "{sent}");
        assert_eq!(
            update
                .rows
                .iter()
                .map(|row| (row.id, row.turn, row.kind, row.event.clone(), row.resolved))
                .collect::<Vec<_>>(),
            kept
        );
        assert_eq!(update.rows[1].data, json!({"withheld": true}));
        assert_eq!(update.rows[2].data, json!({"withheld": true}));
        assert_eq!(
            update.rows[4].data,
            json!({"withheld": true, "answer": "on the computer"})
        );
        assert_eq!(update.rows[0].data, json!({"prompt": "look"}));
        assert_eq!(update.rows[3].data["target"], "src/lib.rs");
        assert_eq!(update.rows[5].data["text"], "reading");
        assert!(update.pending.is_none());
        assert_eq!(update.sequence, 7);
    }

    /// A question nothing marked stays waiting for the device, and no number is withheld.
    #[test]
    fn a_question_nothing_marked_is_offered_to_a_device() {
        let pending = Pending {
            row: 1,
            request: 4,
            kind: "run".into(),
            supported: true,
            data: json!({"request": 4, "line": "git status"}),
        };
        let mut update = an_update(
            vec![row(1, RowKind::Approval, pending.data.clone())],
            Some(pending),
        );
        update.rows[0].event = Some("run.request".into());
        assert_eq!(for_a_device(&mut update), None);
        assert_eq!(
            update.pending.as_ref().map(|pending| pending.request),
            Some(4)
        );
        assert_eq!(update.rows[0].data["line"], "git status");
    }

    /// Only a flag set to true withholds: a missing flag, a false one, and one that is not a
    /// boolean, such as the string "true", leave the row whole, since none is the agent's mark.
    #[test]
    fn only_the_flag_the_agent_sets_withholds_a_row() {
        for (data, withholds) in [
            (json!({"untrusted": true}), true),
            (json!({"untrusted": false}), false),
            (json!({}), false),
            (json!({"untrusted": "true"}), false),
        ] {
            assert_eq!(
                withheld(&row(1, RowKind::Activity, data.clone())),
                withholds,
                "{data}"
            );
        }
    }

    /// The events a device is sent are these and no others, and each that carries a view is among
    /// them. A name added here sends a device something new, so it is a change a reviewer sees.
    #[test]
    fn a_device_is_sent_only_these_events() {
        assert_eq!(
            EVENTS,
            [
                "agent.ready",
                "session.view.initial",
                "session.view.update",
                "session.view.snapshot",
                "session.suspended",
                "session.closed",
                "trust.request",
            ]
        );
        for view in VIEWS {
            assert!(EVENTS.contains(view), "{view}");
        }
    }

    /// A question a device is not offered is withheld whole, as a row and from what waits: one of a
    /// kind a client of the host does not answer, which holds untrusted content by what it is; a
    /// write with an isolated processor's remark; and a fetch a redirect led to. A question nothing
    /// marks, of a kind a device answers, is offered.
    #[test]
    fn each_question_a_device_is_not_offered_is_withheld() {
        for (event, data, withholds) in [
            (
                "output.request",
                json!({"request": 1, "output": SENTINEL}),
                true,
            ),
            (
                "vouch.request",
                json!({"request": 1, "preview": [SENTINEL]}),
                true,
            ),
            (
                "vet.request",
                json!({"request": 1, "content": SENTINEL}),
                true,
            ),
            (
                "plugin-hook.request",
                json!({"request": 1, "plugin": SENTINEL, "argv": [SENTINEL]}),
                true,
            ),
            (
                "confirm.request",
                json!({"request": 1, "untrusted": false, "remark": {"preview": [SENTINEL]}}),
                true,
            ),
            (
                "fetch.request",
                json!({"request": 1, "url": SENTINEL, "redirectedFrom": "example.com"}),
                true,
            ),
            (
                "fetch.request",
                json!({"request": 1, "url": "https://a.example/", "redirectedFrom": null}),
                false,
            ),
            (
                "confirm.request",
                json!({"request": 1, "untrusted": false, "remark": null}),
                false,
            ),
            (
                "run.request",
                json!({"request": 1, "line": "git status"}),
                false,
            ),
        ] {
            let kind = event.trim_end_matches(".request");
            let mut update = an_update(
                vec![row(1, RowKind::Approval, data.clone())],
                Some(Pending {
                    row: 1,
                    request: 1,
                    kind: kind.into(),
                    supported: true,
                    data: data.clone(),
                }),
            );
            update.rows[0].event = Some(event.into());
            let question = for_a_device(&mut update);
            assert_eq!(question.is_some(), withholds, "{event} {data}");
            assert_eq!(update.pending.is_none(), withholds, "{event} {data}");
            let sent = serde_json::to_string(&update).unwrap();
            assert!(!sent.contains(SENTINEL), "{event}: {sent}");
            let placeholder = json!({"withheld": true, "answer": "on the computer"});
            assert_eq!(
                update.rows[0].data,
                if withholds { placeholder } else { data },
                "{event}"
            );
        }
    }

    /// A device is asked the startup question with no record to keep a yes in and without the
    /// sentence about confined lines, which its yes does not grant, and is shown the directory as
    /// any client is. A field the question does not hold is not added.
    #[test]
    fn a_device_is_asked_about_trust_with_nothing_to_keep_the_yes_in() {
        let mut question = json!({
            "directory": "/work",
            "shownDirectory": "/work",
            "keeping": "/home/.bravebot/trusted/work.jsonl",
            "shownKeeping": "~/.bravebot/trusted/work.jsonl",
            "confinedLines": "a yes also runs confined lines unasked",
        });
        trust_question_for_a_device(&mut question);
        assert_eq!(
            question,
            json!({
                "directory": "/work",
                "shownDirectory": "/work",
                "keeping": null,
                "shownKeeping": null,
                "confinedLines": null,
            })
        );
        let mut bare = json!({"directory": "/work"});
        trust_question_for_a_device(&mut bare);
        assert_eq!(bare, json!({"directory": "/work"}));
    }

    /// What a device is told of a session it opened offers it no record to keep a yes in, does not
    /// say a yes runs confined lines unasked, and does not say where a kept yes was written, while
    /// it still says a kept yes answered for the session and where that yes reaches.
    #[test]
    fn a_device_is_told_of_a_session_it_opened_with_nothing_about_keeping_a_yes() {
        let mut opened = json!({
            "session": "s1",
            "keeping": "/home/.bravebot/trusted/work.jsonl",
            "shownKeeping": "~/.bravebot/trusted/work.jsonl",
            "confinedLines": "a yes also runs confined lines unasked",
            "remembered": {"at": 1, "path": "/home/.bravebot/trusted/work.jsonl",
                "shownPath": "~/.bravebot/trusted/work.jsonl", "root": "/work", "shownRoot": "/work"},
        });
        opening_for_a_device(&mut opened);
        assert_eq!(
            opened,
            json!({
                "session": "s1",
                "keeping": null,
                "shownKeeping": null,
                "confinedLines": null,
                "remembered": {"at": 1, "root": "/work", "shownRoot": "/work"},
            })
        );
    }
}
