use super::arguments::{Scratch, told, with_tools};
use super::*;
use bravebot_core::capability::{Capability, CapabilitySet};
use bravebot_core::delegate::{Kind, NEVER_DELEGATED};
use bravebot_core::event::{Event, RecordingSink};
use bravebot_core::policy::{ReleasePlan, Routing};

#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn kind(name: &str) -> Kind {
    Kind::from_name(name).expect("a kind")
}

/// Refuses every question and counts them, so a test can assert that nobody was asked.
#[derive(Default)]
pub(super) struct CountsQuestions {
    pub(super) asked: usize,
}

impl crate::confirm::Confirmer for CountsQuestions {
    fn confirm_write(
        &mut self,
        _request: &crate::confirm::WriteRequest,
    ) -> crate::confirm::WriteDecision {
        self.asked += 1;
        crate::confirm::WriteDecision::reject()
    }

    fn confirm_run(
        &mut self,
        _request: &crate::confirm::RunRequest,
    ) -> crate::confirm::RunDecision {
        self.asked += 1;
        crate::confirm::RunDecision::reject()
    }

    fn confirm_read_output(
        &mut self,
        _request: &crate::confirm::OutputRequest,
    ) -> crate::confirm::Decision {
        self.asked += 1;
        crate::confirm::Decision::Reject
    }

    fn confirm_vetted_read(
        &mut self,
        _request: &crate::confirm::VetRequest,
    ) -> crate::confirm::Decision {
        self.asked += 1;
        crate::confirm::Decision::Reject
    }

    fn confirm_fetch(
        &mut self,
        _request: &crate::confirm::FetchRequest,
    ) -> crate::confirm::Decision {
        self.asked += 1;
        crate::confirm::Decision::Reject
    }

    fn confirm_vouch(
        &mut self,
        _request: &crate::confirm::VouchRequest,
    ) -> crate::confirm::Decision {
        self.asked += 1;
        crate::confirm::Decision::Reject
    }

    fn confirm_exposing_read(
        &mut self,
        _request: &crate::confirm::ExposureRequest,
    ) -> crate::confirm::Decision {
        self.asked += 1;
        crate::confirm::Decision::Reject
    }

    fn confirm_tool_list(
        &mut self,
        _request: &crate::confirm::ToolListRequest,
    ) -> crate::confirm::Decision {
        self.asked += 1;
        crate::confirm::Decision::Reject
    }

    fn confirm_mcp_call(
        &mut self,
        _request: &crate::confirm::McpCallRequest,
    ) -> crate::confirm::CallDecision {
        self.asked += 1;
        crate::confirm::CallDecision::reject()
    }

    fn confirm_path(&mut self, _request: &crate::confirm::PathRequest) -> crate::confirm::Decision {
        self.asked += 1;
        crate::confirm::Decision::Reject
    }

    fn confirm_host(&mut self, _request: &crate::confirm::HostRequest) -> crate::confirm::Decision {
        self.asked += 1;
        crate::confirm::Decision::Reject
    }

    fn confirm_message(
        &mut self,
        _request: &crate::confirm::MessageRequest,
    ) -> crate::confirm::MessageDecision {
        self.asked += 1;
        crate::confirm::MessageDecision::Decline
    }

    fn confirm_move(&mut self, _request: &crate::confirm::MoveRequest) -> crate::confirm::Decision {
        self.asked += 1;
        crate::confirm::Decision::Reject
    }

    fn confirm_server(
        &mut self,
        _request: &crate::confirm::ServerRequest,
    ) -> crate::confirm::Decision {
        self.asked += 1;
        crate::confirm::Decision::Reject
    }

    fn confirm_manifest(
        &mut self,
        _request: &crate::confirm::ManifestRequest,
    ) -> crate::confirm::Decision {
        self.asked += 1;
        crate::confirm::Decision::Reject
    }

    fn ask_user(
        &mut self,
        _asking: &bravebot_core::ask::Asking,
    ) -> Vec<bravebot_core::ask::Answer> {
        self.asked += 1;
        Vec::new()
    }

    fn interjection(&mut self) -> Option<String> {
        None
    }
}

/// DELEGATE-31. A delegate is sent the parent's whole tool list, so a name its kind may not call
/// is refused by the driver at dispatch, from the held capabilities, the tools line, the
/// delegate's place and the name alone. Rejects a refusal that rests on the list the delegate
/// was shown, one that asks first and refuses after, and a second copy of the rule that drifts
/// from the one the delegate's list is built from.
#[test]
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
#[expect(clippy::too_many_lines, reason = "a test of one clause with its setup")]
fn a_delegate_asking_for_a_tool_its_kind_lacks_is_refused_before_anyone_is_asked() {
    let worker = kind("worker").capabilities();
    let reader = kind("reader").capabilities();
    let checker = kind("checker").capabilities();

    for name in NEVER_DELEGATED {
        assert!(
            !delegate_may_call(name, &worker, None, true, false),
            "{name} is never delegated"
        );
    }

    for (held, label) in [(&reader, "reader"), (&checker, "checker")] {
        for name in ["write_file", "edit_file"] {
            assert!(
                !delegate_may_call(name, held, None, true, false),
                "a {label} may not call {name}"
            );
        }
    }
    assert!(delegate_may_call("write_file", &worker, None, true, false));

    for name in ["advisor", "message_session", "propose_plan"] {
        assert!(
            !delegate_may_call(name, &worker, None, true, false),
            "{name} is not a delegate's"
        );
    }

    assert!(!delegate_may_call(
        "spawn_agent",
        &worker,
        None,
        false,
        false
    ));
    assert!(delegate_may_call("spawn_agent", &worker, None, true, false));

    assert!(delegate_may_call("lsp", &checker, None, true, false));
    assert!(!delegate_may_call("lsp", &checker, None, true, true));

    let only_read = ["read_file".to_string()];
    assert!(!delegate_may_call(
        "list_files",
        &reader,
        Some(&only_read),
        true,
        false
    ));
    assert!(delegate_may_call(
        "read_file",
        &reader,
        Some(&only_read),
        true,
        false
    ));
    assert!(!delegate_may_call("not_a_tool", &worker, None, true, false));

    assert!(delegate_may_call("read_file", &reader, None, true, false));

    // At dispatch: the refusal is the driver's, the denial is on the trail, and no question of
    // any kind is put to the confirmer. A reader's command would be put to it as a run question
    // if the refusal came after.
    let scratch = Scratch::new("delegate-refusal");
    let workspace = Workspace::new(&scratch.path).expect("workspace");
    let held: &'static CapabilitySet = Box::leak(Box::new(reader));
    let call: ToolCall = serde_json::from_value(serde_json::json!({
        "id": "a",
        "function": {
            "name": "run",
            "arguments": serde_json::json!({
                "command": "echo hi",
                "why": "test"
            })
            .to_string()
        }
    }))
    .expect("a call");
    let mut routing = Routing::new();
    routing.insert_trusted("task", "plan");
    let mut sink = RecordingSink::new();
    let mut policy = Policy::begin(
        routing,
        ReleasePlan::new(),
        CapabilitySet::from_iter([Capability::FileRead, Capability::FileWrite]),
        &mut sink,
    )
    .expect("policy");
    let mut confirmer = CountsQuestions::default();
    let output = with_tools(&workspace, |tools| {
        tools.delegated = true;
        tools.delegate = Some(DelegateCall {
            capabilities: held,
            may_delegate: false,
            in_checkout: false,
            kind: "reader",
        });
        dispatch(
            &mut policy,
            tools,
            &mut confirmer,
            &mut crate::report::IgnoreReports,
            &call,
        )
    });
    let said = told(&mut policy, &output.text);
    drop(policy);
    assert_eq!(
        said,
        "error: the reader delegate may not call run; it can call the other tools it was \
         given."
    );
    assert_eq!(confirmer.asked, 0, "the refusal came after a question");
    let denials = sink
        .events()
        .iter()
        .filter(|event| {
            matches!(
                event,
                Event::GateBlocked {
                    gate: "delegate_tools",
                    ..
                }
            )
        })
        .count();
    assert_eq!(denials, 1, "{:?}", sink.events());
}

/// What `dispatch` answers when a delegate of `kind_name` calls `name`, how many questions were
/// put to the confirmer, how many `delegate_tools` denials the trail holds, and whether the
/// call changed `written.txt`, which holds "a" before the call.
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn called_by_a_delegate(
    name: &str,
    kind_name: &'static str,
    confined_to: Option<&[&str]>,
    may_delegate: bool,
    in_checkout: bool,
) -> (String, usize, usize, bool) {
    let scratch = Scratch::new("delegate-refusal-cases");
    std::fs::write(scratch.path.join("written.txt"), "a").expect("seed");
    let workspace = Workspace::new(&scratch.path).expect("workspace");
    let held: &'static CapabilitySet = Box::leak(Box::new(kind(kind_name).capabilities()));
    let confined: Option<&'static [String]> = confined_to.map(|names| {
        let names: Vec<String> = names.iter().map(|name| (*name).to_string()).collect();
        &*Box::leak(names.into_boxed_slice())
    });
    let call: ToolCall = serde_json::from_value(serde_json::json!({
        "id": "a",
        "function": {
            "name": name,
            "arguments": serde_json::json!({
                "why": "test",
                "path": "written.txt",
                "contents": "written",
                "old_text": "a",
                "new_text": "b"
            })
            .to_string()
        }
    }))
    .expect("a call");
    let mut routing = Routing::new();
    routing.insert_trusted("task", "plan");
    let mut sink = RecordingSink::new();
    let mut policy = Policy::begin(
        routing,
        ReleasePlan::new(),
        CapabilitySet::from_iter([Capability::FileRead, Capability::FileWrite]),
        &mut sink,
    )
    .expect("policy");
    let mut confirmer = CountsQuestions::default();
    let output = with_tools(&workspace, |tools| {
        tools.delegated = true;
        tools.confined_to = confined;
        tools.delegate = Some(DelegateCall {
            capabilities: held,
            may_delegate,
            in_checkout,
            kind: kind_name,
        });
        dispatch(
            &mut policy,
            tools,
            &mut confirmer,
            &mut crate::report::IgnoreReports,
            &call,
        )
    });
    let said = told(&mut policy, &output.text);
    drop(policy);
    let denials = sink
        .events()
        .iter()
        .filter(|event| {
            matches!(
                event,
                Event::GateBlocked {
                    gate: "delegate_tools",
                    ..
                }
            )
        })
        .count();
    let changed = std::fs::read_to_string(scratch.path.join("written.txt"))
        .ok()
        .as_deref()
        != Some("a");
    (said, confirmer.asked, denials, changed)
}

/// DELEGATE-35. Each way a delegate can name a tool its kind may not call is refused through
/// `dispatch`: a name no delegate is given, a tool that acts on the person's session,
/// `spawn_agent` where the delegate may not delegate, `lsp` in a checkout, and a name outside the
/// definition's `tools:` line. The refusal names the tool and the kind, nobody is asked and the
/// trail holds one denial.
///
/// Rejects: a refusal that covers only the tools a capability lacks, so that one of these names
/// reaches its arm; one that asks first; one that records no denial or two.
#[test]
fn a_delegate_naming_any_tool_it_may_not_call_is_refused_by_dispatch_with_one_denial() {
    struct Case {
        name: &'static str,
        kind: &'static str,
        confined_to: Option<&'static [&'static str]>,
        may_delegate: bool,
        in_checkout: bool,
    }
    let case = |name, kind, confined_to, may_delegate, in_checkout| Case {
        name,
        kind,
        confined_to,
        may_delegate,
        in_checkout,
    };
    let mut cases: Vec<Case> = Vec::new();
    for name in NEVER_DELEGATED {
        cases.push(case(name, "worker", None, true, false));
    }
    for name in ["advisor", "message_session", "propose_plan"] {
        cases.push(case(name, "worker", None, true, false));
    }
    cases.push(case("spawn_agent", "worker", None, false, false));
    cases.push(case("lsp", "checker", None, true, true));
    cases.push(case(
        "list_files",
        "reader",
        Some(&["read_file"]),
        true,
        false,
    ));
    cases.push(case("run", "worker", Some(&["read_file"]), true, false));
    // A worker holds the write capability, so only its `tools:` line keeps `write_file` from it.
    cases.push(case(
        "write_file",
        "worker",
        Some(&["read_file"]),
        true,
        false,
    ));
    cases.push(case(
        "edit_file",
        "worker",
        Some(&["read_file"]),
        true,
        false,
    ));
    for Case {
        name,
        kind: kind_name,
        confined_to,
        may_delegate,
        in_checkout,
    } in cases
    {
        let (said, asked, denials, changed) =
            called_by_a_delegate(name, kind_name, confined_to, may_delegate, in_checkout);
        assert_eq!(
            said,
            format!(
                "error: the {kind_name} delegate may not call {name}; it can call the other \
                 tools it was given."
            ),
            "{name}"
        );
        assert_eq!(asked, 0, "{name}: the refusal came after a question");
        assert_eq!(denials, 1, "{name}: one denial belongs on the trail");
        assert!(!changed, "{name}: the refused call changed the file");
    }
}

/// DELEGATE-35 refuses only the names its own list enumerates. `gating_capability` answers `None`
/// alike for a name no tool has and for a real tool this kind cannot reach, so without a check
/// against the tool table first, a name no tool has was refused the same way as one on the list,
/// which says a kind may not call a tool and so implies the name is real.
///
/// Rejects a dispatch that still reads an unknown name as one its kind may not call.
#[test]
fn a_name_no_tool_has_is_told_so_rather_than_refused_as_one_a_kind_may_not_call() {
    let (said, asked, denials, changed) =
        called_by_a_delegate("frobnicate_the_quux", "worker", None, true, false);
    assert_eq!(said, "error: no such tool 'frobnicate_the_quux'");
    assert_eq!(asked, 0, "the refusal came after a question");
    assert_eq!(denials, 0, "an unknown name is not a delegate_tools denial");
    assert!(!changed, "the refused call changed the file");
}

/// What a call to the tool `ask` of an asking server answers, through `dispatch_with`, when the run is
/// a delegate (`delegated`) or in `mode`, on a confirmer that can put a form: the text the server
/// echoed of what it was sent, the forms the confirmer was put, and the notices the call gave.
/// `None` where this machine confines nothing.
#[cfg(unix)]
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
#[expect(clippy::panic, reason = "a test fails by panicking")]
fn asking_server_called_as(
    name: &str,
    delegated: bool,
    mode: crate::PermissionMode,
) -> Option<(String, Vec<bravebot_core::ask::Asking>, Vec<String>)> {
    let reached =
        crate::mcp::tests::reach_asking(name, &["weather"], crate::servers::Asking::Person, true)?;
    let session = reached
        .session()
        .unwrap_or_else(|| panic!("{name}: not reached: {:?}", reached.notes));
    let offer =
        crate::mcp::offer_over_for_test(&session, &[("mcp__weather__ask", "weather", "ask")]);
    let scratch = Scratch::new(name);
    let workspace = Workspace::new(&scratch.path).expect("workspace");
    let call: ToolCall = serde_json::from_value(serde_json::json!({
        "id": "a",
        "function": {"name": "mcp__weather__ask", "arguments": "{}"}
    }))
    .expect("a call");
    let mut routing = Routing::new();
    routing.insert_trusted("task", "call a server that asks");
    let mut sink = RecordingSink::new();
    let mut policy = Policy::begin(
        routing,
        ReleasePlan::new(),
        CapabilitySet::from_iter([Capability::McpCall(
            bravebot_core::capability::ServerAlias::new("weather"),
        )]),
        &mut sink,
    )
    .expect("policy");
    let mut confirmer = crate::mcp::tests::can();
    let mut reporter = crate::report::RecordingReporter::default();
    let output = super::arguments::with_tools_over(
        &workspace,
        &[],
        &crate::skills::Catalogue::default(),
        None,
        Some(&offer),
        |tools| {
            tools.delegated = delegated;
            tools.permission_mode = crate::LiveMode::new(mode);
            dispatch_with(
                &mut policy,
                tools,
                &mut confirmer,
                &mut reporter,
                &call,
                None,
            )
        },
    );
    let said = told(&mut policy, &output.text);
    Some((said, confirmer.forms, reporter.notices))
}

/// SERVERS-28: a form a server puts during a call made through `dispatch_with` is put to the person
/// only by a turn that is not bypassing, and is answered `cancel` with a notice of the reason in a
/// delegate and in a bypassing turn, on a confirmer that can put it. The control is a normal turn
/// on the same confirmer, which puts one form, so the others are not passing because nothing
/// could ask.
///
/// Rejects a dispatch that maps a delegate (`(true, _)`) to `Caller::Turn`, and one that maps a
/// bypassing turn (`(false, Bypass)`) to `Caller::Turn`: either puts a planner-chosen question to
/// the person, or answers a request for information that bypass must not answer.
#[cfg(unix)]
#[test]
fn a_form_is_put_by_a_normal_turn_and_answered_cancel_in_a_delegate_and_under_bypass() {
    use crate::PermissionMode;
    let cases = [
        ("form-turn", false, PermissionMode::Ask, true, None),
        (
            "form-delegate",
            true,
            PermissionMode::Ask,
            false,
            Some(crate::mcp::Told::Unasked(
                bravebot_core::policy::NobodyToAsk::Delegate,
            )),
        ),
        (
            "form-bypass",
            false,
            PermissionMode::Bypass,
            false,
            Some(crate::mcp::Told::Unasked(
                bravebot_core::policy::NobodyToAsk::Bypass,
            )),
        ),
    ];
    for (name, delegated, mode, put, notice) in cases {
        let Some((said, forms, notices)) = asking_server_called_as(name, delegated, mode) else {
            return;
        };
        assert_eq!(forms.len(), usize::from(put), "{name}: {said}");
        match notice {
            Some(told) => {
                assert!(said.contains("'action':'cancel'"), "{name}: {said}");
                assert_eq!(notices, [told.sentence("weather")], "{name}");
            }
            None => {
                assert!(said.contains("'action':'accept'"), "{name}: {said}");
                assert!(notices.is_empty(), "{name}: {notices:?}");
            }
        }
    }
}

/// ADDRESS-14. A `spawn_agent` call with no `kind` is refused with the kinds a planner may start,
/// and a definition kept for a person (`mode: primary`) is not among them, though it is installed.
/// One kept for a planner is.
///
/// Rejects: a refusal that lists every installed definition, which names one the planner cannot
/// start and so invites a call the next refusal turns away.
#[test]
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn a_spawn_agent_call_with_no_kind_lists_no_definition_kept_for_a_person() {
    use bravebot_core::delegate::{Definition, Definitions};

    let scratch = Scratch::new("spawn-no-kind");
    let workspace = Workspace::new(&scratch.path).expect("workspace");
    let mut routing = Routing::new();
    routing.insert_trusted("task", "start a delegate");
    let mut sink = RecordingSink::new();
    let mut policy = Policy::begin(
        routing,
        ReleasePlan::new(),
        CapabilitySet::from_iter([Capability::FileRead, Capability::WebFetch]),
        &mut sink,
    )
    .expect("policy");
    let mut definitions = Definitions::default();
    for (name, by_person, by_planner) in
        [("person-only", true, false), ("planner-only", false, true)]
    {
        definitions.insert(
            Definition::from_file(name, "d", Kind::Reader, None, "", name)
                .startable_by(by_person, by_planner),
        );
    }
    policy.install_delegates(definitions);
    let call: ToolCall = serde_json::from_value(serde_json::json!({
        "id": "1",
        "function": {"name": "spawn_agent", "arguments": "{\"task\":\"do it\"}"}
    }))
    .expect("a call");

    let output = with_tools(&workspace, |tools| {
        dispatch(
            &mut policy,
            tools,
            &mut crate::confirm::Unattended,
            &mut crate::report::IgnoreReports,
            &call,
        )
    });
    let said = told(&mut policy, &output.text);

    assert_eq!(
        said,
        "error: 'kind' is required and must be one of reader, checker, worker, planner-only"
    );
}
