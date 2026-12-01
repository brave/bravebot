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
struct CountsQuestions {
    asked: usize,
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
