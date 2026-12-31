// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

//! The phone's readers read every payload this bridge writes.
//!
//! The presenter states each payload's shape a second time, so that a phone can read it without
//! linking the bridge. These tests build each payload with the bridge's own functions and read it
//! with the presenter's, so a field the bridge adds, renames or retypes fails here before a phone
//! shows a question it cannot answer.

use bravebot_agent::confirm::{
    ExposureRequest, FetchRequest, HookRequest, HostRequest, Intent, ListedTool,
    ListedToolArgument, ManifestRequest, McpCallRequest, MoveRequest, OutputRequest, Remark,
    RunRequest, ServerRequest, ToolListRequest, VetRequest, VouchRequest, WriteRequest,
};
use bravebot_agent::conversation::Composed;
use bravebot_agent::diff::Diff;
use bravebot_agent::report::{Activity, Reach, Shown};
use bravebot_core::ask::{self, Choice, Question, Series};
use bravebot_core::vetting::Verdict;
use bravebot_session_presenter::questions::{self, Asked};
use bravebot_session_presenter::rows::{self, Said, Shows};
use bravebot_ui_bridge::wire;
use bravebot_view_wire::{Row, RowKind};
use serde_json::Value;

fn reads(kind: &str, data: &Value) {
    assert!(
        matches!(questions::asked(kind, data), Asked::Card(_)),
        "the phone could not read the {kind} question the bridge wrote: {data}"
    );
}

fn write(remark: Option<Remark>) -> WriteRequest {
    WriteRequest {
        written_since_checkout: false,
        path: "notes/summary.md".into(),
        contents: "theirs\n".into(),
        existing: Some("mine\n".into()),
        diff: Diff::compute("mine\n", "theirs\n"),
        intent: Intent::Overwrite,
        untrusted: remark.is_some(),
        remark,
        protected: false,
        credentials: vec!["an API key at line 1".into()],
        may_always: false,
        record: None,
        may_edit: false,
        outgoing: None,
    }
}

/// CHECKOUT-14. The question before a checkout's deletion reaches the phone as a removal, with the
/// lines that would go. Rejects a presenter that reads the intent as any write, or not at all.
#[test]
#[expect(clippy::panic, reason = "a test fails by panicking")]
fn a_removal_reads_on_the_phone_as_a_removal() {
    let removal = WriteRequest {
        contents: String::new(),
        diff: Diff::compute("mine\n", ""),
        intent: Intent::Remove,
        credentials: Vec::new(),
        ..write(None)
    };
    let data = wire::write_request(1, &removal);
    assert_eq!(data["intent"], "remove");
    let Asked::Card(question) = questions::asked("confirm", &data) else {
        panic!("the phone could not read the removal: {data}");
    };
    let questions::Question::Write(write) = *question else {
        panic!("the removal did not read as a write question: {data}");
    };
    assert_eq!(write.intent, questions::Intent::Remove);
    assert_eq!((write.added, write.removed), (0, 1));
}

/// The writes, commands, fetches and questions of the agent, the four kinds a device may be
/// offered, as the bridge writes them, read completely on the phone, with the remark and the
/// redirect a device is never offered among them.
#[test]
fn the_writes_commands_fetches_and_questions_read_on_the_phone() {
    reads("confirm", &wire::write_request(1, &write(None)));
    let remark = Remark {
        preview: vec!["Fixed a typo".into()],
        lines: 9,
        label: "(U,pub)".into(),
    };
    reads("confirm", &wire::write_request(1, &write(Some(remark))));

    let pipeline = bravebot_core::command::Pipeline::new(vec![bravebot_core::command::Stage::new(
        "git",
        vec!["log".into()],
    )]);
    reads(
        "run",
        &wire::run_request(
            1,
            &RunRequest::from_pipeline(&pipeline, &["/usr/bin/git".into()], "/w"),
        ),
    );

    let confined = RunRequest {
        private_value: false,
        reach_record: None,
        unconfined: false,
        key_choice: None,
        confined: Some(bravebot_agent::confirm::Confined {
            reads_the_machine: false,
            directories: vec!["/w".into()],
            network: bravebot_sandbox::network::Network::Open,
            filesystem: Default::default(),
            requested: vec![],
            requested_reaches: vec![],
            carried: vec![],
            writes_git_directories: false,
        }),
        record: None,
        pattern: None,
        stdin: Some("input".into()),
        plan: bravebot_core::command::Plan {
            line: "sh deploy.sh".into(),
            directory: "/w".into(),
            steps: bravebot_core::command::Steps::Pipeline(vec![bravebot_core::command::Step {
                program: "sh".into(),
                resolved: "/bin/sh".into(),
                started_as: "/bin/sh".into(),
                args: vec!["deploy.sh".into()],
                matched: Vec::new(),
                hardened: false,
                environment: vec![],
                expansions: vec![],
                routes: vec![],
            }]),
            writes: vec!["/w/out".into()],
            reads: vec![],
            stdin: None,
        },
        classified: Default::default(),
        protected: false,
        destinations: Vec::new(),
    };
    let sent = wire::run_request(1, &confined);
    assert!(
        sent["confinement"].is_object(),
        "the command was not confined: {sent}"
    );
    reads("run", &sent);

    reads(
        "fetch",
        &wire::fetch_request(
            1,
            &FetchRequest {
                private_value: false,
                url: "https://example.com@evil.test/docs".into(),
                host: "evil.test".into(),
                redirected_from: Some("https://example.com/".into()),
                classified: Default::default(),
                may_keep_host: false,
            },
        ),
    );

    let series = ask::asking(&Series::new(vec![
        Question::new(
            "Approach",
            "Which way?",
            vec![
                Choice::new("rebase", None),
                Choice::new("merge", Some("keeps history".into())),
            ],
            false,
        ),
        Question::new(
            "Files",
            "Which of these?",
            vec![Choice::new("a.rs", None)],
            true,
        ),
    ]));
    reads("ask", &wire::ask_request(1, &series));
}

/// The questions about content nobody vouched for read on the phone, once a device is offered them.
#[test]
fn the_questions_about_content_read_on_the_phone() {
    reads(
        "output",
        &wire::output_request(
            1,
            &OutputRequest {
                command: "cat file".into(),
                output: "plain".into(),
                label: "(U,pri)".into(),
                lines: 1,
                hidden: 0,
                reference: "1".into(),
                verdict: Verdict::Safe,
                reason: None,
                reason_label: None,
            },
        ),
    );
    reads(
        "vouch",
        &wire::vouch_request(
            1,
            &VouchRequest {
                path: "file".into(),
                rule: "file".into(),
                preview: "part".into(),
                label: "(U,pub)".into(),
                truncated: true,
                hidden: 0,
                verdict: Verdict::Unsafe,
                reason: Some("advice".into()),
                reason_label: Some("(U,pub)".into()),
            },
        ),
    );
    let vet = |picture| VetRequest {
        origin: "file.md".into(),
        expects: "notes".into(),
        content: "text".into(),
        label: Some("(U,pri)".into()),
        lines: 1,
        hidden: 0,
        verdict: Verdict::Inconclusive("no checker"),
        reason: None,
        reason_label: None,
        picture,
    };
    reads("vet", &wire::vet_request(1, &vet(None)));
    reads(
        "vet",
        &wire::vet_request(
            1,
            &vet(Some(bravebot_agent::confirm::PictureShown {
                path: "/tmp/copy.png".into(),
                media: "image/png".into(),
                bytes: 2048,
            })),
        ),
    );
}

/// The questions about what a turn starts or reaches read on the phone, once a device is offered them.
#[test]
fn the_questions_about_what_runs_read_on_the_phone() {
    reads(
        "server",
        &wire::server_request(
            1,
            &ServerRequest {
                language: "Rust".into(),
                program: "/home/someone/.cargo/bin/rust-analyzer".into(),
                args: vec!["--log".into()],
                workspace: "/home/someone/project".into(),
                runs_build_tooling: true,
                declared: false,
            },
        ),
    );
    reads(
        "exposure",
        &wire::exposure_request(
            1,
            &ExposureRequest {
                path: "config/.env".into(),
                credentials: vec!["an AWS access key id at config/.env:1, AKIA…MPLE".into()],
            },
        ),
    );
    reads(
        "host",
        &wire::host_request(
            1,
            &HostRequest {
                hosts: vec!["registry.example.com".into()],
            },
        ),
    );
    reads(
        "manifest",
        &wire::manifest_request(
            1,
            &ManifestRequest {
                task: "summarise every file".into(),
                steps: vec!["1. read".into()],
            },
            "summarise every file",
        ),
    );

    reads(
        "plugin-hook",
        &wire::plugin_hook_request(
            1,
            &HookRequest {
                plugin: "formatter".into(),
                moment: "turn-started",
                argv: vec!["/bin/sh".into(), "a b".into()],
                records: false,
            },
        ),
    );
}

/// The questions about an MCP server read on the phone, once a device is offered them.
#[expect(
    clippy::expect_used,
    reason = "a declaration the test writes is one the parser takes"
)]
#[test]
fn the_questions_about_mcp_servers_read_on_the_phone() {
    let declaration = bravebot_config::mcp::Declaration::stdio(
        vec!["npx".into(), "-y".into(), "weather-mcp@latest".into()],
        vec!["PATH".into()],
        None,
    )
    .expect("a declaration")
    .storing([("WEATHER_KEY".to_string(), "a-secret-value".to_string())].into())
    .expect("a stored value");
    let program = std::path::PathBuf::from("/usr/local/bin/npx");
    reads(
        "mcp-server",
        &wire::mcp_server_request(
            1,
            &bravebot_agent::servers::Question {
                alias: "weather",
                file: ".bravebot/settings.json",
                declaration: &declaration,
                program: Some(&program),
                changed: true,
                plugin: None,
            },
        ),
    );
    reads(
        "mcp-tools",
        &wire::mcp_tools_request(
            1,
            &ToolListRequest {
                alias: "weather".into(),
                tools: vec![ListedTool {
                    name: "weather:get_forecast".into(),
                    arguments: vec![ListedToolArgument {
                        text: "unit (string)".into(),
                        choices: vec!["metric".into()],
                    }],
                    description: Some("the forecast".into()),
                    read_only: true,
                }],
                refused: 2,
                withheld: 1,
                verdict: Verdict::Unsafe,
                reason: Some("it gives instructions".into()),
            },
        ),
    );
    reads(
        "mcp-call",
        &wire::mcp_call_request(
            1,
            &McpCallRequest {
                alias: "weather".into(),
                tool: "get_forecast".into(),
                arguments: vec![("city".into(), "\"Paris\"".into())],
                description: None,
                may_stand: false,
                asked_every_call: false,
                asked_for_private_arguments: true,
                asked_by_a_class: false,
                also: vec![vec![("city".into(), "\"Lyon\"".into())]],
            },
        ),
    );
    reads(
        "mcp-move",
        &wire::mcp_move_request(
            1,
            &MoveRequest {
                alias: "weather".into(),
                declared: "https://weather.example/mcp".into(),
                destination: "https://user@elsewhere.example/mcp".into(),
                authority: "elsewhere.example:443".into(),
                may_record: true,
            },
        ),
    );
}

/// CRED-27: a run and a fetch the bridge marked as carrying a registered value read on the phone
/// as cards that keep the mark, and the same requests unmarked read as cards that do not. The
/// regression it rejects is a presenter that drops the field or reads it as false, which shows the
/// phone a question about the person's address with no mention of it.
#[test]
fn a_marked_run_and_fetch_keep_the_mark_on_the_phone() {
    use bravebot_session_presenter::questions::Question;

    let pipeline = bravebot_core::command::Pipeline::new(vec![bravebot_core::command::Stage::new(
        "git",
        vec!["log".into()],
    )]);
    let run = |private_value: bool| {
        let mut request = RunRequest::from_pipeline(&pipeline, &["/usr/bin/git".into()], "/w");
        request.private_value = private_value;
        match questions::asked("run", &wire::run_request(1, &request)) {
            Asked::Card(question) => match *question {
                Question::Run(card) => Some(card.private_value),
                _ => None,
            },
            _ => None,
        }
    };
    assert_eq!(
        run(true),
        Some(true),
        "a marked run lost the mark on the phone"
    );
    assert_eq!(
        run(false),
        Some(false),
        "an unmarked run gained the mark on the phone, or did not read as a run card"
    );

    let fetch = |private_value: bool| {
        let request = FetchRequest {
            private_value,
            url: "https://example.com/?e=a%40b.test".into(),
            host: "example.com".into(),
            redirected_from: None,
            classified: Default::default(),
            may_keep_host: false,
        };
        match questions::asked("fetch", &wire::fetch_request(1, &request)) {
            Asked::Card(question) => match *question {
                Question::Fetch(card) => Some(card.private_value),
                _ => None,
            },
            _ => None,
        }
    };
    assert_eq!(
        fetch(true),
        Some(true),
        "a marked fetch lost the mark on the phone"
    );
    assert_eq!(
        fetch(false),
        Some(false),
        "an unmarked fetch gained the mark on the phone, or did not read as a fetch card"
    );
}

fn row(kind: RowKind, event: &str, data: Value) -> Shows {
    rows::shows(&Row {
        id: 1,
        turn: 1,
        kind,
        event: Some(event.into()),
        data,
        resolved: false,
    })
}

/// The rows of a transcript the bridge writes with its own functions read on the phone: a call
/// running and finished, quarantined content, and each kind of prompt.
#[test]
fn every_row_the_bridge_writes_reads_on_the_phone() {
    let running =
        wire::activity(&Activity::running("read", "src/main.rs").saying_why("see the entry"));
    assert!(matches!(
        row(RowKind::Activity, "tool.started", running),
        Shows::Activity(_)
    ));
    let finished = wire::activity(&Activity::running("read", "src/main.rs").done("412 lines"));
    assert!(matches!(
        row(RowKind::Activity, "tool.finished", finished),
        Shows::Activity(_)
    ));

    let shown = wire::shown(&Shown {
        as_the_planner_had_it: None,
        origin: "https://example.com/page".into(),
        reach: Reach::NotThePlanner,
        label: "(U,pri)".into(),
        preview: vec!["first line".into()],
        lines: 240,
    });
    assert!(matches!(
        row(RowKind::Quarantined, "quarantined", shown),
        Shows::Quarantined(_)
    ));

    for composed in [
        None,
        Some(Composed::Watch {
            number: 7,
            path: "/etc/hosts".into(),
        }),
        Some(Composed::Vetted {
            reference: "vetted-1".into(),
            media: "image/png".into(),
        }),
        Some(Composed::SessionMessage {
            from: "s2".into(),
            name: "reviewer".into(),
            label: "(U,pri)".into(),
            text: None,
        }),
        Some(Composed::Consolidation),
        Some(Composed::Attached {
            path: "a.png".into(),
        }),
    ] {
        let prompt = wire::submitted("typed", composed.as_ref(), None);
        assert!(
            matches!(
                row(RowKind::Prompt, "turn.started", prompt.clone()),
                Shows::Prompt(_)
            ),
            "{prompt}"
        );
    }
    let address = bravebot_agent::conversation::Address {
        definition: "reviewer".into(),
        standing: false,
        at: Some(1_700_000_000),
    };
    let addressed = wire::submitted("typed", None, Some(&address));
    assert!(matches!(
        row(RowKind::Prompt, "turn.started", addressed),
        Shows::Prompt(Said::User {
            address: Some(_),
            ..
        })
    ));
}

/// A delegate's call, as `BridgeReporter` writes it to a session's view, reads on the phone running
/// and finished, though its event carries the delegate an editor is sent (ACP-23). Rejects: either
/// arm of the view keeping the `delegate` key in the row.
#[test]
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn a_delegates_call_reads_on_the_phone_as_the_view_writes_it() {
    use bravebot_agent::report::{CallId, Delegation, Reporter};
    use bravebot_core::delegate::{DelegateId, Kind};
    use bravebot_ui_bridge::emit::Emitter;
    use bravebot_ui_bridge::turn::BridgeReporter;
    use bravebot_ui_bridge::view::{Acting, Update};
    use std::sync::{Arc, Mutex};

    let updates = Arc::new(Mutex::new(Vec::new()));
    let sink = Arc::clone(&updates);
    let emitter = Emitter::new(Box::new(move |event| {
        if event.name == "session.view.update" {
            sink.lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .push(event.data);
        }
    }));
    emitter.start_view("s1", true).expect("the view starts");
    emitter.view_started(
        "s1",
        1,
        1,
        serde_json::json!({"text": "go"}),
        Acting::Nobody,
    );
    let mut reporter = BridgeReporter::new(emitter, "s1");
    reporter.delegate_started(Delegation {
        id: DelegateId::nth(1),
        kind: "my-definition".into(),
        holds: Kind::Checker,
        spawned_by: Some(CallId::next()),
        task: "look".into(),
        stop: bravebot_core::cancel::DelegateStop::new(),
    });
    let call = CallId::next();
    reporter.reporting_for(Some(DelegateId::nth(1)));
    reporter.tool_started(Activity::running("read", "src/main.rs").for_call(call));
    reporter.tool_finished(
        Activity::running("read", "src/main.rs")
            .for_call(call)
            .done("412 lines"),
    );
    reporter.reporting_for(None);

    let updates = updates
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let rows: Vec<Row> = updates
        .iter()
        .map(|data| serde_json::from_value::<Update>(data.clone()).expect("an update"))
        .flat_map(|update| update.rows)
        .filter(|row| row.kind == RowKind::Activity)
        .collect();
    let events: Vec<Option<&str>> = rows.iter().map(|row| row.event.as_deref()).collect();
    assert_eq!(events, [Some("tool.started"), Some("tool.finished")]);
    for written in &rows {
        assert!(
            matches!(rows::shows(written), Shows::Activity(_)),
            "the phone could not read a delegate's row: {}",
            written.data
        );
    }
}
