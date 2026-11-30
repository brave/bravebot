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

    // At dispatch: the refusal is the driver's, the denial is on the trail, nothing is written
    // and the confirmer that would approve a write is never reached.
    let scratch = Scratch::new("delegate-refusal");
    let workspace = Workspace::new(&scratch.path).expect("workspace");
    let held: &'static CapabilitySet = Box::leak(Box::new(reader));
    let call: ToolCall = serde_json::from_value(serde_json::json!({
        "id": "a",
        "function": {
            "name": "propose_plan",
            "arguments": serde_json::json!({
                "steps": [],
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
            &mut crate::confirm::ApproveWrites,
            &mut crate::report::IgnoreReports,
            &call,
        )
    });
    let said = told(&mut policy, &output.text);
    drop(policy);
    assert_eq!(
        said,
        "error: the reader delegate may not call propose_plan; it can call the other tools it was \
         given."
    );
    assert!(!scratch.path.join("note.txt").exists());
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
