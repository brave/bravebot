// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

//! The chat screen in each state its card and its composer can be in, worked out by the presenter
//! from views made up for the purpose, for both apps' screenshot tests to draw.
//!
//! Each is a screen state, not a session: nothing here reaches a host, and the views hold
//! synthetic text only.

use std::sync::Arc;

use bravebot_view_wire::{Pending, Row, RowKind, Status};
use serde_json::{Value, json};

use crate::local::{Decision, Ended, Local, Problem};
use crate::screens::{self, Chat, Context, EndReason, View};

/// One screen state, by a name the screenshot tests file it under.
#[derive(Debug, Clone, PartialEq)]
pub struct Fixture {
    pub name: &'static str,
    pub chat: Chat,
}

const ANSWERS: [&str; 5] = ["confirm", "run", "fetch", "ask", "trust"];

fn row(id: u64, kind: RowKind, event: &str, data: Value, resolved: bool) -> Arc<Row> {
    Arc::new(Row {
        id,
        turn: 1,
        kind,
        event: Some(event.into()),
        data,
        resolved,
    })
}

fn prompt() -> Arc<Row> {
    row(
        1,
        RowKind::Prompt,
        "turn.started",
        json!({"kind": "user", "text": "Fix the rounding error in the checkout total"}),
        false,
    )
}

fn axes(integrity: &str, confidentiality: &str) -> Value {
    json!({"integrity": integrity, "confidentiality": confidentiality})
}

fn write(untrusted: bool) -> Value {
    json!({
        "request": 1, "path": "src/cart.ts", "shownPath": "src/cart.ts", "intent": "edit",
        "untrusted": untrusted,
        "remark": untrusted.then(|| json!({
            "preview": ["Rounds each line before the total."], "lines": 1, "label": "(U,pub)",
            "labelAxes": axes("untrusted", "public"),
        })),
        "credentials": if untrusted { json!(["An API key at line 3, masked sk-…0000"]) } else { json!([]) },
        "writtenSinceCheckout": false, "lineEndings": null, "hidden": 0, "hiddenNote": null, "outgoing": null,
        "existing": true, "added": 2, "removed": 1, "exact": true,
        "changes": [
            {"kind": "kept", "text": "export function total(lines: Line[]) {"},
            {"kind": "removed", "text": "  return lines.reduce((sum, line) => sum + line.price, 0)"},
            {"kind": "added", "text": "  const cents = lines.reduce((sum, line) => sum + line.cents, 0)"},
            {"kind": "added", "text": "  return cents / 100"},
            {"kind": "elided", "lines": 12},
        ],
    })
}

fn run(confined: bool) -> Value {
    json!({
        "request": 1,
        "stages": [{
            "program": "npm", "resolved": "/usr/local/bin/npm", "binary": "/usr/local/bin/node",
            "shownBinary": "/usr/local/bin/node", "startedAs": "/usr/local/bin/npm",
            "args": ["test"], "display": "npm test",
        }],
        "directory": "/work/storefront", "shownDirectory": "/work/storefront",
        "line": "npm test", "plan": "npm test", "writes": [], "shownWrites": [],
        "protected": false, "stdin": null, "releasesPrivate": false, "privateValue": false, "requestedScopes": [],
        "canBeRemembered": true, "ambient": [], "vouches": [],
        "confinement": confined.then(|| json!({
            "heading": "Limited to", "directories": ["/work/storefront"],
            "shownDirectories": ["/work/storefront"],
            "sentences": ["Cannot reach the network.", "Can write only inside the project."],
        })),
        "notSandboxed": (!confined).then_some("Nothing confines this command: it runs with your access."),
        "unconfined": false, "unconfinedNote": null, "notRememberedNote": null,
        "summary": "Run the project's tests",
    })
}

fn fetch() -> Value {
    json!({
        "request": 1, "url": "https://docs.example.dev@releases.example.net/2.4",
        "host": "releases.example.net", "redirectedFrom": null, "maySession": true, "privateValue": false, "ambient": [],
        "summary": "Fetch the release notes",
    })
}

fn ask(multiple: bool) -> Value {
    json!({"request": 1, "prompts": [{
        "header": "Branch", "question": "Which branch should the fix go on?", "multiple": multiple,
        "key": "branch", "place": null, "last": true,
        "rows": [
            {"index": 0, "label": "main", "detail": "Commit straight to the default branch"},
            {"index": 1, "label": "fix/checkout-rounding", "detail": null},
        ],
    }]})
}

fn trust(kept: bool) -> Value {
    let keeping = kept.then_some("/Users/someone/.bravebot/trust.jsonl");
    json!({
        "directory": "/work/storefront", "shownDirectory": "/work/storefront",
        "keeping": keeping, "shownKeeping": keeping,
        "confinedLines": kept.then_some("A yes also lets the agent run confined commands without asking."),
    })
}

/// What a fixture's screen is made from.
struct Scene {
    status: Status,
    pending: Option<(&'static str, Value)>,
    rows: Vec<Arc<Row>>,
    omitted: u64,
    ended: Option<EndReason>,
    trust: Option<Value>,
    local: Local,
    answers: Vec<String>,
    /// What went past, in the host's words, where the host stopped the phone.
    stopped: Option<Vec<String>>,
}

impl Scene {
    fn new(status: Status) -> Self {
        Self {
            status,
            pending: None,
            rows: vec![prompt()],
            omitted: 0,
            ended: None,
            trust: None,
            local: Local::new(),
            answers: ANSWERS.iter().map(|kind| (*kind).to_owned()).collect(),
            stopped: None,
        }
    }

    fn waiting(kind: &'static str, data: Value) -> Self {
        let mut scene = Self::new(Status::Waiting);
        scene.rows.push(row(
            2,
            RowKind::Approval,
            &format!("{kind}.request"),
            data.clone(),
            false,
        ));
        scene.pending = Some((kind, data));
        scene
    }

    fn chat(&self) -> Chat {
        let pending = self.pending.as_ref().map(|(kind, data)| Pending {
            row: 2,
            request: 1,
            kind: (*kind).to_owned(),
            supported: matches!(*kind, "confirm" | "run" | "fetch" | "ask"),
            data: data.clone(),
        });
        let view = View {
            status: self.status,
            pending: pending.as_ref(),
            rows: &self.rows,
            omitted: self.omitted,
            actor: Some("desktop"),
            ended: self.ended,
            stopped: self.stopped.as_deref(),
        };
        let context = Context {
            answers: &self.answers,
            trust: self.trust.as_ref(),
            first_prompt: None,
            workspace: Some("storefront"),
            session: Some("s1"),
        };
        screens::chat(&view, &self.local, &context)
    }
}

fn fixture(name: &'static str, scene: &Scene) -> Fixture {
    Fixture {
        name,
        chat: scene.chat(),
    }
}

/// The chat screen in each state its card and its composer can be in.
pub fn fixtures() -> Vec<Fixture> {
    let mut list = Vec::new();
    let mut add = |name, scene: Scene| list.push(fixture(name, &scene));

    add("card-write", Scene::waiting("confirm", write(false)));
    let mut read = Scene::waiting("confirm", write(false));
    read.local.read_to_end(1);
    add("card-write-read-to-the-end", read);
    add(
        "card-write-untrusted",
        Scene::waiting("confirm", write(true)),
    );
    add("card-run-confined", Scene::waiting("run", run(true)));
    add("card-run-not-confined", Scene::waiting("run", run(false)));
    add("card-fetch", Scene::waiting("fetch", fetch()));
    add("card-ask-one-choice", Scene::waiting("ask", ask(false)));
    add("card-ask-several-choices", Scene::waiting("ask", ask(true)));
    let mut chosen = Scene::waiting("ask", ask(false));
    chosen.local.choose(1, 1, 0, 1, false);
    add("card-ask-chosen", chosen);
    let mut typed = Scene::waiting("ask", ask(false));
    typed
        .local
        .type_answer(1, 1, 0, "Put it on a branch of its own".into());
    add("card-ask-typed", typed);
    let mut replying = Scene::waiting("confirm", write(false));
    replying
        .local
        .start_reply(Some(2), Some(Decision::Approved));
    add("card-answer-in-flight", replying);
    let mut away = Scene::waiting("confirm", write(false));
    away.local.set_foreground(false);
    add("card-in-the-background", away);
    let mut broken = write(false);
    broken["request"] = json!(9);
    add(
        "card-not-here-unreadable",
        Scene::waiting("confirm", broken),
    );
    add(
        "card-not-here-on-the-computer",
        Scene::waiting(
            "confirm",
            json!({"withheld": true, "answer": "on the computer"}),
        ),
    );
    let mut elsewhere = Scene::waiting("ask", ask(false));
    elsewhere.answers = vec!["confirm".into()];
    add("card-not-here-another-device", elsewhere);
    for (name, kept) in [("card-trust-kept", true), ("card-trust-not-kept", false)] {
        let mut asking = Scene::new(Status::AwaitingTrust);
        asking.rows.clear();
        asking.trust = Some(trust(kept));
        add(name, asking);
    }
    let mut unreadable = Scene::new(Status::AwaitingTrust);
    unreadable.rows.clear();
    unreadable.trust = Some(json!({"directory": "/work/storefront"}));
    add("card-trust-unreadable", unreadable);

    list.extend(composer_fixtures());
    list
}

/// The chat screen in each state its composer can be in.
fn composer_fixtures() -> Vec<Fixture> {
    let mut list = Vec::new();
    let mut add = |name, scene: Scene| list.push(fixture(name, &scene));
    let mut empty = Scene::new(Status::Idle);
    empty.rows.clear();
    add("composer-empty-session", empty);
    add("composer-idle", Scene::new(Status::Completed));
    let mut sending = Scene::new(Status::Idle);
    sending.local.start_send();
    add("composer-sending", sending);
    add("composer-running", Scene::new(Status::Running));
    let mut elsewhere_trust = Scene::new(Status::AwaitingTrust);
    elsewhere_trust.rows.clear();
    add("composer-trust-on-the-computer", elsewhere_trust);
    add("composer-closed", Scene::new(Status::Detached));
    for (name, reason) in [
        ("composer-ended-closed", EndReason::Detached),
        ("composer-ended-connection-lost", EndReason::ConnectionLost),
        ("composer-ended-sequence-gap", EndReason::SequenceGap),
        ("composer-ended-protocol-error", EndReason::ProtocolError),
    ] {
        let mut ended = Scene::new(Status::Running);
        ended.ended = Some(reason);
        add(name, ended);
    }
    for (name, problem) in [
        ("composer-problem-not-waiting", Problem::NotWaiting),
        ("composer-problem-turn-running", Problem::TurnRunning),
        ("composer-problem-refused", Problem::refused("not_allowed")),
        (
            "composer-problem-not-sent",
            Problem::not_sent("the answers are not a JSON array"),
        ),
        ("composer-problem-nothing-stopped", Problem::NothingStopped),
        ("composer-problem-failed", Problem::Failed),
    ] {
        let mut troubled = Scene::new(Status::Completed);
        troubled.local.start_send();
        troubled.local.end_send(Ended::Refused(problem));
        add(name, troubled);
    }
    let mut watching = Scene::waiting("confirm", write(false));
    watching.answers.clear();
    add("composer-watch-only", watching);
    let mut trimmed = Scene::new(Status::Completed);
    trimmed.omitted = 40;
    add("composer-earlier-rows-left-out", trimmed);
    list.extend(stopped_fixtures());
    list
}

/// The chat screen of a session the host stopped this phone for, and the problems that say so.
fn stopped_fixtures() -> Vec<Fixture> {
    let mut list = Vec::new();
    let mut add = |name, scene: Scene| list.push(fixture(name, &scene));
    let mut one = Scene::waiting("confirm", write(false));
    one.stopped = Some(vec!["the trusted paths".to_owned()]);
    add("stopped-one-thing", one);
    let mut many = Scene::new(Status::Running);
    many.stopped = Some(
        [
            "the trusted paths",
            "the sandbox mode",
            "the permission mode",
            "the tools no longer asked about",
            "a field a later host adds",
        ]
        .map(str::to_owned)
        .to_vec(),
    );
    add("stopped-many-things", many);
    for (name, problem) in [
        ("composer-problem-stopped", Problem::stopped("s1")),
        ("composer-problem-kept-out", Problem::KeptOut),
        (
            "composer-problem-past-ceiling-at-start",
            Problem::PastCeilingAtStart,
        ),
    ] {
        let mut troubled = Scene::new(Status::Completed);
        troubled.local.report(problem);
        add(name, troubled);
    }
    list
}
