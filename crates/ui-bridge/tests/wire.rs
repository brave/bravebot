//! The protocol's type table, checked.
//!
//! Cheap tests over pure functions, but two of them are load-bearing: the one that says
//! only "approve" approves, and the one that says the prose is not the contract. Both
//! guard against a change that would look like a tidy-up.

use bravebot_agent::confirm::{Decision, Intent, Outgoing, WriteRequest};
use bravebot_agent::conversation::{Composed, Said};
use bravebot_agent::diff::{Change, Diff};
use bravebot_agent::report::{Activity, Landing, Phase, Reach, Shown};
use bravebot_core::ask::{self, Answer, Asking, Choice, Question, Series};
use bravebot_core::todo::{Row, Status};
use bravebot_ui_bridge::wire;
use serde_json::{Value, json};

#[test]
fn every_enum_has_the_tag_the_protocol_promises() {
    assert_eq!(wire::intent(Intent::Create), "create");
    assert_eq!(wire::intent(Intent::Overwrite), "overwrite");
    assert_eq!(wire::intent(Intent::Edit), "edit");

    assert_eq!(wire::phase(Phase::Planning), "planning");
    assert_eq!(wire::phase(Phase::Thinking), "thinking");
    assert_eq!(wire::phase(Phase::Compacting), "compacting");
    assert_eq!(wire::phase(Phase::Reconnecting(None)), "reconnecting");

    assert_eq!(wire::reach(Reach::NotThePlanner), "not_the_planner");
    assert_eq!(wire::reach(Reach::NoModel), "no_model");

    assert_eq!(wire::landing(Landing::Context), "context");
    assert_eq!(wire::landing(Landing::Quarantined), "quarantined");
    assert_eq!(wire::landing(Landing::Reserved), "reserved");

    assert_eq!(wire::status(Status::Pending), "pending");
    assert_eq!(wire::status(Status::Active), "active");
    assert_eq!(wire::status(Status::Done), "done");
}

/// The wording upstream writes for a screen is not what goes on the wire.
///
/// If someone ever "simplifies" this by sending `describe()`, the client ends up matching
/// on a sentence, and a sentence that merely mentions a refusal becomes one.
#[test]
fn a_tag_is_sent_rather_than_the_sentence_meant_for_a_screen() {
    for landing in [Landing::Context, Landing::Quarantined, Landing::Reserved] {
        assert_ne!(wire::landing(landing), landing.describe());
        assert!(!wire::landing(landing).contains(' '), "a tag has no spaces");
    }
    for reach in [Reach::NotThePlanner, Reach::NoModel] {
        assert_ne!(Some(wire::reach(reach)), reach.note());
        assert!(!wire::reach(reach).contains(' '), "a tag has no spaces");
    }
}

/// The single most important line in this file.
#[test]
fn only_the_exact_word_approve_approves() {
    assert_eq!(wire::decision(&json!("approve")), Decision::Approve);

    // Everything else, in every shape a client could get it wrong in.
    for wrong in [
        json!("reject"),
        json!("Approve"),
        json!("APPROVE"),
        json!(" approve"),
        json!("approve "),
        json!("approved"),
        json!("yes"),
        json!("ok"),
        json!(true),
        json!(1),
        json!(null),
        json!({}),
        json!([]),
        json!(""),
    ] {
        assert_eq!(
            wire::decision(&wrong),
            Decision::Reject,
            "{wrong} must not approve a write"
        );
    }
}

#[test]
fn an_elided_run_carries_its_length_rather_than_empty_text() {
    assert_eq!(
        wire::change(&Change::Elided(40)),
        json!({ "kind": "elided", "lines": 40 })
    );
    assert_eq!(
        wire::change(&Change::Added("  let x = 2;".into())),
        json!({ "kind": "added", "text": "  let x = 2;" })
    );
}

/// A running call and a finished-with-nothing-to-say call must be tellable apart.
#[test]
fn a_running_call_sends_an_explicit_null_note() {
    let running = wire::activity(&Activity::running("read", "src/main.rs"));
    assert_eq!(running["note"], json!(null));
    assert!(
        running.as_object().expect("an object").contains_key("note"),
        "the key must be present and null, not absent"
    );

    let finished = wire::activity(&Activity::running("read", "src/main.rs").done("412 lines"));
    assert_eq!(finished["note"], json!("412 lines"));
    assert_eq!(finished["failed"], json!(false));

    let refused = wire::activity(&Activity::running("write", "x").failed("refused"));
    assert_eq!(refused["failed"], json!(true));
}

/// A window draws why a call was made beside the call, so the reason has to reach it on the
/// started line and the finished one alike: the finished one replaces the started one.
#[test]
fn a_call_carries_the_reason_it_was_made() {
    let running =
        wire::activity(&Activity::running("read", "src/main.rs").saying_why("see the entry"));
    assert_eq!(running["why"], json!("see the entry"));

    let finished = wire::activity(
        &Activity::running("read", "src/main.rs")
            .saying_why("see the entry")
            .done("412 lines"),
    );
    assert_eq!(finished["why"], json!("see the entry"));

    let unexplained = wire::activity(&Activity::running("read", "src/main.rs"));
    assert_eq!(unexplained["why"], json!(""));
}

#[test]
fn quarantined_content_says_how_much_it_left_out() {
    let value = wire::shown(&Shown {
        as_the_planner_had_it: None,
        origin: "https://example.com/page".into(),
        reach: Reach::NotThePlanner,
        label: "(U,priv)".into(),
        preview: vec!["first line".into()],
        lines: 240,
    });
    assert_eq!(value["reach"], json!("not_the_planner"));
    assert_eq!(value["lines"], json!(240));
    assert_eq!(value["preview"], json!(["first line"]));
}

/// The window is sent the rows the agent wrote about a picture the model has not seen, as they are
/// and as a block that carries the label's two axes. The bridge words nothing, so the window and the
/// terminal say the same thing, and no byte of the picture crosses beside them.
#[test]
fn the_rows_about_a_picture_cross_as_the_agent_wrote_them_under_their_label() {
    let said = bravebot_agent::report::picture_rows(
        "image/png",
        118,
        "ref:2",
        bravebot_agent::report::Holder::Session {
            vets: true,
            writes: true,
        },
    );
    let value = wire::shown(&Shown {
        as_the_planner_had_it: None,
        origin: "weather:get_forecast returned".into(),
        reach: Reach::NotThePlanner,
        label: "(U,priv)".into(),
        preview: said.clone(),
        lines: said.len(),
    });
    assert_eq!(value["preview"], json!(said));
    assert_eq!(value["lines"], json!(2));
    assert_eq!(value["label"], json!("(U,priv)"));
    assert_eq!(value["labelAxes"], axes("untrusted", "private"));
    assert!(
        value["preview"][0]
            .as_str()
            .is_some_and(|row| row.starts_with("a picture, image/png, 118 bytes, held as ref:2")),
        "{value}"
    );
    assert!(!value.to_string().contains("base64"), "{value}");
}

/// Released content reaches the wire with the label it was released under, not a fixed word.
///
/// The label is what the surface at the other end has left to mark by, so a boundary that sent
/// a constant would have made the content trusted by moving it: every preview would arrive
/// looking alike and the renderer would have nothing to tell quarantined bytes from the
/// planner's own. Two differing labels on each carrier are what distinguish carrying the label
/// from writing one down.
#[test]
fn released_content_crosses_the_transport_with_the_label_it_was_released_under() {
    let shown = |label: &str| {
        wire::shown(&Shown {
            as_the_planner_had_it: None,
            origin: "https://example.com/page".into(),
            reach: Reach::NotThePlanner,
            label: label.into(),
            preview: vec!["first line".into()],
            lines: 240,
        })
    };
    assert_eq!(shown("(U,priv)")["label"], json!("(U,priv)"));
    assert_eq!(shown("(T,pub)")["label"], json!("(T,pub)"));
    assert_eq!(shown("(U,priv)")["labelAxes"], axes("untrusted", "private"));
    assert_eq!(shown("(T,pub)")["labelAxes"], axes("trusted", "public"));

    let remark = |label: &str| {
        wire::write_request(
            1,
            &WriteRequest {
                written_since_checkout: false,
                path: "notes.md".into(),
                contents: "new".into(),
                existing: None,
                diff: Diff::compute("", "new"),
                intent: Intent::Create,
                untrusted: true,
                remark: Some(bravebot_agent::confirm::Remark {
                    preview: vec!["what it did".into()],
                    lines: 3,
                    label: label.into(),
                }),
                protected: false,
                credentials: Vec::new(),
                may_always: false,
                record: None,
                may_edit: false,
                outgoing: None,
            },
        )["remark"]
            .clone()
    };
    assert_eq!(remark("(U,priv)")["label"], json!("(U,priv)"));
    assert_eq!(remark("(T,pub)")["label"], json!("(T,pub)"));
    assert_eq!(
        remark("(U,priv)")["labelAxes"],
        axes("untrusted", "private")
    );
    assert_eq!(remark("(T,pub)")["labelAxes"], axes("trusted", "public"));
}

/// A prompt over released bytes states the label each part was released under: the bytes, and
/// the sentence a check wrote about them. Two differing labels per carrier are what tell carrying
/// the label from writing one down, and the reason's label differing from the bytes' tells the
/// two apart from one label reused for both.
#[test]
fn an_approval_prompt_carries_the_labels_its_bytes_and_its_check_were_released_under() {
    use bravebot_agent::confirm::{OutputRequest, VetRequest, VouchRequest};
    use bravebot_core::vetting::Verdict;
    let named = |word: &str| {
        let label = bravebot_core::label::Label::named(word).unwrap();
        axes(
            if label.is_trusted() {
                "trusted"
            } else {
                "untrusted"
            },
            if label.is_public() {
                "public"
            } else {
                "private"
            },
        )
    };
    for (bytes, said) in [("(U,priv)", "(T,pub)"), ("(T,pub)", "(U,priv)")] {
        let output = wire::output_request(
            1,
            &OutputRequest {
                command: "cat file".into(),
                output: "content".into(),
                label: bytes.into(),
                lines: 1,
                hidden: 0,
                reference: "1".into(),
                verdict: Verdict::Safe,
                reason: Some("advice".into()),
                reason_label: Some(said.into()),
            },
        );
        assert_eq!(output["label"], json!(bytes));
        assert_eq!(output["vetting"]["label"], json!(said));
        assert_eq!(output["labelAxes"], named(bytes));
        assert_eq!(output["vetting"]["labelAxes"], named(said));

        let vet = wire::vet_request(
            2,
            &VetRequest {
                origin: "file.md".into(),
                expects: "notes".into(),
                content: "text".into(),
                label: Some(bytes.into()),
                lines: 1,
                hidden: 0,
                verdict: Verdict::Safe,
                reason: Some("advice".into()),
                reason_label: Some(said.into()),
                picture: None,
            },
        );
        assert_eq!(vet["label"], json!(bytes));
        assert_eq!(vet["vetting"]["label"], json!(said));
        assert_eq!(vet["labelAxes"], named(bytes));
        assert_eq!(vet["vetting"]["labelAxes"], named(said));

        let vouch = wire::vouch_request(
            3,
            &VouchRequest {
                path: "file".into(),
                rule: "file".into(),
                preview: "part".into(),
                label: bytes.into(),
                truncated: false,
                hidden: 0,
                verdict: Verdict::Safe,
                reason: Some("advice".into()),
                reason_label: Some(said.into()),
            },
        );
        assert_eq!(vouch["label"], json!(bytes));
        assert_eq!(vouch["vetting"]["label"], json!(said));
        assert_eq!(vouch["labelAxes"], named(bytes));
        assert_eq!(vouch["vetting"]["labelAxes"], named(said));
    }
}

fn axes(integrity: &str, confidentiality: &str) -> Value {
    json!({ "integrity": integrity, "confidentiality": confidentiality })
}

/// SHARE-001: the window draws a label from these two words and reads no short form itself, so
/// each label the agent can write crosses as its own pair, read by `Label::named` and no copy of
/// it. A word that names no label crosses as untrusted and private, and never as either axis's
/// better value: the only words that can arrive are the four the kernel's labels name.
#[test]
fn each_label_crosses_as_both_axes_named_and_an_unknown_one_as_the_bottom() {
    use bravebot_core::label::Label;
    let shown = |label: String| {
        wire::shown(&Shown {
            as_the_planner_had_it: None,
            origin: "file.md".into(),
            reach: Reach::NotThePlanner,
            label,
            preview: Vec::new(),
            lines: 0,
        })["labelAxes"]
            .clone()
    };
    for (label, integrity, confidentiality) in [
        (Label::trusted_public(), "trusted", "public"),
        (Label::trusted_private(), "trusted", "private"),
        (Label::untrusted_public(), "untrusted", "public"),
        (Label::untrusted_private(), "untrusted", "private"),
    ] {
        assert_eq!(shown(label.to_string()), axes(integrity, confidentiality));
    }
    for forged in ["(T,pub) trusted", "trusted", "(t,pub)", "", "(T,pub "] {
        assert_eq!(
            shown(forged.into()),
            axes("untrusted", "private"),
            "{forged:?}"
        );
    }
}

/// PROMPT-1: the window is handed how many characters of an output or a vetted read drew as
/// nothing, the sentence that says so in the catalog's words, and the text with each one already
/// written out, so it draws what the other front ends draw and counts and words nothing itself.
#[test]
fn an_output_and_a_vet_request_carry_how_many_characters_drew_as_nothing() {
    use bravebot_agent::confirm::{OutputRequest, VetRequest};
    use bravebot_core::vetting::Verdict;
    let spelled = "a\u{2039}U+E0041 A\u{203A}b\u{2039}U+200B\u{203A}";
    let output = wire::output_request(
        1,
        &OutputRequest {
            command: "cat file".into(),
            output: spelled.into(),
            label: "(U,priv)".into(),
            lines: 1,
            hidden: 2,
            reference: "1".into(),
            verdict: Verdict::Safe,
            reason: None,
            reason_label: None,
        },
    );
    assert_eq!(output["hidden"], json!(2));
    assert_eq!(
        output["hiddenNote"],
        json!(bravebot_i18n::t!(hidden_characters, count = 2usize).to_string())
    );
    assert_eq!(output["output"], json!(spelled));
    let vet = wire::vet_request(
        2,
        &VetRequest {
            origin: "file.md".into(),
            expects: "notes".into(),
            content: spelled.into(),
            label: Some("(U,priv)".into()),
            lines: 1,
            hidden: 2,
            verdict: Verdict::Safe,
            reason: None,
            reason_label: None,
            picture: None,
        },
    );
    assert_eq!(vet["hidden"], json!(2));
    assert_eq!(vet["hiddenNote"], output["hiddenNote"]);
    assert_eq!(vet["content"], json!(spelled));

    let none = wire::output_request(
        3,
        &OutputRequest {
            command: "cat file".into(),
            output: "plain".into(),
            label: "(U,priv)".into(),
            lines: 1,
            hidden: 0,
            reference: "1".into(),
            verdict: Verdict::Safe,
            reason: None,
            reason_label: None,
        },
    );
    assert_eq!(none["hidden"], json!(0));
    assert_eq!(
        none["hiddenNote"],
        Value::Null,
        "a text with nothing hidden in it was sent a sentence about some"
    );
}

/// PROMPT-1, PROMPT-2: the desktop is handed the name and the rule already spelled, beside the
/// raw ones, so it draws what the other front ends draw.
#[test]
fn a_vouch_request_carries_the_name_and_the_rule_spelled_for_a_person() {
    use bravebot_agent::confirm::VouchRequest;
    use bravebot_core::vetting::Verdict;
    let vouch = wire::vouch_request(
        4,
        &VouchRequest {
            path: "note.md ".into(),
            rule: "/work/note.md ".into(),
            preview: "part".into(),
            label: "(U,priv)".into(),
            truncated: false,
            hidden: 0,
            verdict: Verdict::Safe,
            reason: None,
            reason_label: None,
        },
    );
    assert_eq!(vouch["path"], json!("note.md "));
    assert_eq!(vouch["rule"], json!("/work/note.md "));
    assert_eq!(vouch["shownPath"], json!("\"note.md\u{2423}\""));
    assert_eq!(vouch["shownRule"], json!("\"/work/note.md\u{2423}\""));
}

/// PROMPT-13: the window is handed how many characters of a vouch preview drew as nothing, the
/// sentence in the catalog's words, and the preview with each one already written out. A preview
/// with none carries no sentence. The fault it rejects: a vouch request that leaves the count and
/// the sentence out, so the card draws the spelled tokens with nothing to say what they are.
#[test]
fn a_vouch_request_carries_how_many_characters_drew_as_nothing() {
    use bravebot_agent::confirm::VouchRequest;
    use bravebot_core::vetting::Verdict;
    let request = |preview: &str, hidden| VouchRequest {
        path: "note.md".into(),
        rule: "/work/note.md".into(),
        preview: preview.into(),
        label: "(U,priv)".into(),
        truncated: false,
        hidden,
        verdict: Verdict::Safe,
        reason: None,
        reason_label: None,
    };
    let spelled = "a\u{2039}U+E0064 d\u{203A}b\u{2039}U+200B\u{203A}";
    let some = wire::vouch_request(5, &request(spelled, 2));
    assert_eq!(some["hidden"], json!(2));
    assert_eq!(
        some["hiddenNote"],
        json!(bravebot_i18n::t!(hidden_characters, count = 2usize).to_string())
    );
    assert_eq!(some["preview"], json!(spelled));
    let none = wire::vouch_request(6, &request("plain", 0));
    assert_eq!(none["hidden"], json!(0));
    assert_eq!(
        none["hiddenNote"],
        Value::Null,
        "a preview with nothing hidden in it was sent a sentence about some"
    );
}

#[test]
fn a_replayed_tool_line_carries_no_outcome() {
    let said = wire::recounted(&[Said::Tool {
        line: "read(src/main.rs)".into(),
        why: "to see the entry point".into(),
    }]);
    assert_eq!(said[0]["kind"], json!("tool"));
    assert_eq!(said[0]["why"], json!("to see the entry point"));
    let keys: Vec<&String> = said[0].as_object().expect("an object").keys().collect();
    assert_eq!(
        keys,
        vec!["kind", "text", "why"],
        "nothing to imply a result"
    );

    let said = wire::recounted(&[
        Said::User("hi".into(), None),
        Said::Assistant("hello".into()),
    ]);
    assert_eq!(said[0]["kind"], json!("user"));
    assert_eq!(said[1]["kind"], json!("assistant"));
}

/// The coordinate `session.fork` cuts on, numbered where the numbering is made.
///
/// The list is `Said::User` and nothing else, because that is the list [`crate::fork::cut`]
/// resolves an ordinal against. Two wrong lists are rejected here. Numbering every entry gives
/// the last prompt 4 rather than 2, and a client sending 4 is refused. Numbering a message the
/// agent composed as well, the attachment in the middle, which is a user-role message in the
/// request and is not a prompt, gives it 2 rather than the 1 `cut` will look for.
///
/// What the agent wrote itself and a person is shown as it stands, a shell line's output here, is
/// tagged, so it is no prompt to `cut` and takes no ordinal. The nudge a turn sends itself for
/// spending its tool budget never reaches this list at all: it is tagged house-keeping and
/// `Conversation::recounted` leaves it out.
#[test]
fn only_prompts_are_numbered_and_they_are_numbered_in_order() {
    let said = wire::recounted(&[
        Said::User("first".into(), None),
        Said::Assistant("a reply".into()),
        Said::Tool {
            line: "read(src/main.rs)".into(),
            why: String::new(),
        },
        Said::Composed {
            why: Composed::Attached {
                path: "notes.md".into(),
            },
            text: "Contents of notes.md:\nsomething".into(),
        },
        Said::Composed {
            why: Composed::Written,
            text: "I ran `ls` in the shell myself. It printed nothing.".into(),
        },
        Said::User("second".into(), None),
    ]);
    assert_eq!(said[0]["prompt"], json!(0));
    assert_eq!(said[5]["prompt"], json!(1));
    for at in [1, 2, 3, 4] {
        assert!(
            said[at].get("prompt").is_none(),
            "only what the user said can be forked at: {}",
            said[at]
        );
    }
}

/// A message the agent composed crosses as its tag and the fields a window needs to write its own
/// sentence. The prose the projection carries is withheld here rather than merely unused: for a file
/// it is the file's own bytes, so a client offered both would be offered a choice between the tag
/// and whatever the file says about itself.
#[test]
fn a_message_the_agent_composed_crosses_as_a_tag_and_no_prose() {
    let attached = wire::recounted(&[Said::Composed {
        why: Composed::Attached {
            path: "readme.md".into(),
        },
        text: "Contents of readme.md:\n\nthe briefing".into(),
    }])
    .remove(0);
    assert_eq!(attached["kind"], json!("attached"));
    assert_eq!(attached["path"], json!("readme.md"));
    let keys: Vec<&String> = attached.as_object().expect("an object").keys().collect();
    assert_eq!(keys, vec!["kind", "path"], "no prose to read back");

    let fired = wire::recounted(&[Said::Composed {
        why: Composed::Watch {
            number: 7,
            path: "/etc/hosts".into(),
        },
        text: "Watch 7 fired: /etc/hosts looks written to since the last look.".into(),
    }])
    .remove(0);
    assert_eq!(fired["kind"], json!("watch"));
    assert_eq!(fired["number"], json!(7));
    assert_eq!(fired["path"], json!("/etc/hosts"));
    let keys: Vec<&String> = fired.as_object().expect("an object").keys().collect();
    assert_eq!(keys, vec!["kind", "number", "path"]);
}

/// LAYER-6: the tag this app writes for a prompt it composed itself crosses the same way, and the
/// prompt is not one of the places a fork may be taken.
///
/// The prose is withheld for the same reason as above and a second one: what that prompt says is
/// wording this app chose, so a client offered it could match on the wording instead of the tag,
/// which is the thing being removed. Its ordinal is withheld because a consolidation is not a
/// prompt somebody typed, and numbering it would put every later prompt one out of step with
/// `fork::cut`, which skips it from the record.
#[test]
fn a_prompt_a_front_end_composed_crosses_as_a_tag_and_no_prose() {
    let said = wire::recounted(&[
        Said::User("first".into(), None),
        Said::Composed {
            why: Composed::Consolidation,
            text: "Look back over this conversation and bring the memory up to date".into(),
        },
        Said::User("second".into(), None),
    ]);
    assert_eq!(said[1]["kind"], json!("consolidation"));
    let keys: Vec<&String> = said[1].as_object().expect("an object").keys().collect();
    assert_eq!(keys, vec!["kind"], "no prose and no ordinal to read back");
    assert_eq!(said[0]["prompt"], json!(0));
    assert_eq!(
        said[2]["prompt"],
        json!(1),
        "the consolidation is not one of the places a fork may be taken, so it shifts nothing",
    );
}

/// LAYER-6: a plan-mode notice has no row of its own, so it crosses as a plain message and takes no
/// prompt ordinal, which keeps the prompts after it numbered as `fork::cut` counts them.
#[test]
fn a_plan_mode_notice_crosses_as_plain_text_and_takes_no_ordinal() {
    let said = wire::recounted(&[
        Said::User("first".into(), None),
        Said::Composed {
            why: Composed::ModeNotice { plan: true },
            text: "Plan mode is on".into(),
        },
        Said::User("second".into(), None),
    ]);
    assert_eq!(
        said[1],
        json!({ "kind": "user", "text": "Plan mode is on" })
    );
    assert_eq!(said[0]["prompt"], json!(0));
    assert_eq!(said[2]["prompt"], json!(1));
}

/// LAYER-6: a request may say the front end composed its own prompt, and may not say the agent
/// composed one.
///
/// `attached` and `watch` are the agent's account of what a turn did. A front end able to name
/// either could have a transcript draw a file's row, or a watch's, around a line a person typed,
/// which is the escape the tags close one level up from chrome. Refused rather than ignored: a
/// turn that quietly went out untagged is one drawn as a prompt nobody typed.
#[test]
fn a_front_end_may_name_its_own_tag_and_none_of_the_agents() {
    assert_eq!(wire::composed(None).expect("absent is allowed"), None);
    assert_eq!(
        wire::composed(Some(&Value::Null)).expect("null is allowed"),
        None
    );
    assert_eq!(
        wire::composed(Some(&json!("consolidation"))).expect("the one word a request may say"),
        Some(Composed::Consolidation)
    );
    for refused in [
        json!("attached"),
        json!("watch"),
        json!("user"),
        json!(true),
        json!({"kind": "attached", "path": "readme.md"}),
    ] {
        assert!(
            wire::composed(Some(&refused)).is_err(),
            "a front end may not claim {refused}",
        );
    }
}

/// RPCVIEW-10: a send's id is 1 to 64 ASCII letters, digits, `-` or `_`, and anything else,
/// including no id at all, is refused.
#[test]
fn a_message_id_is_a_short_ascii_word_and_is_required() {
    let longest = "a".repeat(wire::MESSAGE_ID_LENGTH);
    for taken in [
        "0f1e2d3c-aaaa-4bbb-8ccc-123456789abc",
        "acp_1",
        "7",
        longest.as_str(),
    ] {
        assert_eq!(wire::message_id(Some(&json!(taken))).expect("an id"), taken);
    }
    let longer = "a".repeat(wire::MESSAGE_ID_LENGTH + 1);
    for refused in [
        json!(""),
        json!(longer),
        json!("a.b"),
        json!("a b"),
        json!("a\nb"),
        json!("é"),
        json!(7),
        Value::Null,
    ] {
        assert!(
            wire::message_id(Some(&refused)).is_err(),
            "{refused} was taken as an id"
        );
    }
    assert!(
        wire::message_id(None).is_err(),
        "a send without an id was taken"
    );
}

/// MSG-11: a message between sessions crosses as its own kind with the session, the name, the
/// label and the words, so a window draws a marked block and never a prompt; the frame the planner
/// was shown is not sent, and a message whose words the planner was not given sends none.
#[test]
fn a_message_between_sessions_crosses_as_its_own_kind_without_the_frame() {
    let said = wire::recounted(&[
        Said::Composed {
            why: Composed::SessionMessage {
                from: "11111111-1111-4111-8111-111111111111".into(),
                name: "fix the build".into(),
                label: "(T,pub)".into(),
                text: Some("go ahead".into()),
            },
            text: "A message from another bravebot session reached you. FRAME".into(),
        },
        Said::Composed {
            why: Composed::SessionMessage {
                from: "11111111-1111-4111-8111-111111111111".into(),
                name: "fix the build".into(),
                label: "(U,priv)".into(),
                text: None,
            },
            text: "FRAME".into(),
        },
        Said::Sent {
            to: "22222222-2222-4222-8222-222222222222".into(),
            name: "build".into(),
            label: "(T,priv)".into(),
            text: "run it".into(),
        },
    ]);
    assert_eq!(
        said[0],
        json!({
            "kind": "session_message", "direction": "from",
            "heading": "message from session 11111111 (fix the build) · (T,pub)", "kept": null,
            "session": "11111111-1111-4111-8111-111111111111", "name": "fix the build",
            "label": "(T,pub)", "text": "go ahead"
        })
    );
    assert_eq!(said[1]["text"], json!(null));
    assert_eq!(
        said[1]["kept"],
        json!("its words were kept from the planner and are not in this record")
    );
    assert_eq!(
        said[2]["heading"],
        json!("message to session 22222222 (build) · (T,priv)")
    );
    assert_eq!(said[2]["direction"], json!("to"));
    assert_eq!(
        said[2]["session"],
        json!("22222222-2222-4222-8222-222222222222")
    );
    assert!(
        said.iter()
            .all(|entry| !entry.to_string().contains("FRAME")),
        "the frame crossed: {said:?}"
    );
    assert!(
        said.iter().all(|entry| entry.get("prompt").is_none()),
        "a message was given a prompt ordinal to fork at: {said:?}"
    );
    assert!(
        wire::composed(Some(&json!("session_message"))).is_err(),
        "a front end may claim a message from another session"
    );
}

#[test]
fn a_todo_row_sends_its_status_not_its_glyph() {
    let value = wire::row(&Row {
        content: "fix the parser".into(),
        as_the_planner_had_it: "fix the parser".into(),
        marker: "[x]",
        status: Status::Done,
        delegate: None,
    });
    assert_eq!(
        value,
        json!({ "content": "fix the parser", "status": "done" })
    );
}

/// TODO-3. A dropped task crosses as itself. Sent as `done` the window would strike it with the
/// finished tick, and sent as `pending` it would read as work still to come.
#[test]
fn a_cancelled_task_crosses_as_cancelled() {
    assert_eq!(wire::status(Status::Cancelled), "cancelled");
    assert_eq!(
        wire::row(&Row {
            content: "rewrite the parser".into(),
            as_the_planner_had_it: "rewrite the parser".into(),
            marker: "✗",
            status: Status::Cancelled,
            delegate: None,
        }),
        json!({ "content": "rewrite the parser", "status": "cancelled" })
    );
}

/// A task that waits crosses as `waiting`. Sent as `pending` or `active` the window would draw it
/// as work not started or work under way.
#[test]
fn a_waiting_task_crosses_as_waiting() {
    assert_eq!(wire::status(Status::Waiting), "waiting");
    assert_eq!(
        wire::row(&Row {
            content: "rerun CI".into(),
            as_the_planner_had_it: "rerun CI".into(),
            marker: "◇",
            status: Status::Waiting,
            delegate: None,
        }),
        json!({ "content": "rerun CI", "status": "waiting" })
    );
}

/// CHECKOUT-14. A front-end is told the working directory's file was written since the checkout the
/// body comes from was made, so the desktop's question says what the terminal's does.
#[test]
fn a_write_request_carries_whether_the_path_was_written_since_the_checkout() {
    let request = |since: bool| WriteRequest {
        written_since_checkout: since,
        path: "out.txt".into(),
        contents: "theirs\n".into(),
        existing: Some("mine\n".into()),
        diff: Diff::compute("mine\n", "theirs\n"),
        intent: Intent::Overwrite,
        untrusted: false,
        remark: None,
        protected: false,
        credentials: Vec::new(),
        may_always: false,
        record: None,
        may_edit: false,
        outgoing: None,
    };
    assert_eq!(
        wire::write_request(1, &request(true))["writtenSinceCheckout"],
        json!(true)
    );
    assert_eq!(
        wire::write_request(1, &request(false))["writtenSinceCheckout"],
        json!(false)
    );
}

/// PROMPT-13: the desktop is handed a write's rows already spelled, how many characters in the added
/// and removed lines drew as nothing, and the sentence that says so, or null where none did.
#[test]
fn a_write_request_carries_how_many_characters_drew_as_nothing() {
    let request = |diff: Diff| WriteRequest {
        written_since_checkout: false,
        path: "out.txt".into(),
        contents: "theirs\u{200b}\n".into(),
        existing: Some("mine\n".into()),
        diff,
        intent: Intent::Overwrite,
        untrusted: true,
        remark: None,
        protected: false,
        credentials: Vec::new(),
        may_always: false,
        record: None,
        may_edit: false,
        outgoing: None,
    };
    let hidden = wire::write_request(
        1,
        &request(Diff::compute("mine\n", "theirs\u{200b}\n").spelled()),
    );
    assert_eq!(hidden["hidden"], json!(1));
    assert_eq!(
        hidden["hiddenNote"],
        json!(bravebot_i18n::t!(write_hidden_characters, count = 1usize).to_string())
    );
    assert_eq!(
        hidden["changes"][1]["text"],
        json!("theirs\u{2039}U+200B\u{203A}")
    );
    let plain = wire::write_request(1, &request(Diff::compute("mine\n", "theirs\n").spelled()));
    assert_eq!(plain["hidden"], json!(0));
    assert_eq!(plain["hiddenNote"], json!(null));
}

/// IMAGEGEN-6: the desktop is handed where an approval sends a request and the text it sends, with
/// the sentences around the text in the catalog's words and the text spelled for a person, and null
/// where the write sends nothing. The request's own text is not what is spelled.
#[test]
fn a_write_request_carries_the_outgoing_request_spelled_for_a_person() {
    let request = |outgoing: Option<Outgoing>| WriteRequest {
        written_since_checkout: false,
        path: "out.png".into(),
        contents: String::new(),
        existing: None,
        diff: Diff::compute("", ""),
        intent: Intent::Create,
        untrusted: true,
        remark: None,
        protected: false,
        credentials: Vec::new(),
        may_always: false,
        record: None,
        may_edit: false,
        outgoing,
    };
    let sent = Outgoing {
        to: "gpt-image-1 @ api.example".into(),
        text: "first line\nsecond\u{202e}line".into(),
    };
    let value = wire::write_request(1, &request(Some(sent)));
    assert_eq!(value["outgoing"]["to"], json!("gpt-image-1 @ api.example"));
    assert_eq!(
        value["outgoing"]["heading"],
        json!(bravebot_approval::outgoing_heading(
            "gpt-image-1 @ api.example"
        ))
    );
    assert_eq!(
        value["outgoing"]["attribution"],
        json!(bravebot_approval::outgoing_attribution())
    );
    assert_eq!(
        value["outgoing"]["text"],
        json!("first line\nsecond\u{2039}U+202E\u{203a}line"),
        "the text was not carried whole and spelled"
    );
    assert_eq!(
        wire::write_request(1, &request(None))["outgoing"],
        json!(null)
    );
    // A carriage return before a line feed is sent, so it is pictured and the text does not read as
    // the same prompt with a bare line feed.
    let crlf = |text: &str| {
        wire::write_request(
            1,
            &request(Some(Outgoing {
                to: "gpt-image-1 @ api.example".into(),
                text: text.into(),
            })),
        )["outgoing"]["text"]
            .clone()
    };
    assert_eq!(crlf("first\r\nsecond"), json!("first\u{240d}\nsecond"));
    assert_ne!(crlf("first\r\nsecond"), crlf("first\nsecond"));
    // A final line feed is sent, so it is pictured and the text does not read as the same prompt
    // without it.
    assert_eq!(crlf("first\nsecond\n"), json!("first\nsecond\u{240a}"));
    assert_ne!(crlf("first\nsecond\n"), crlf("first\nsecond"));
}

/// PROMPT-1: the desktop is handed the name of a write and of a credential read already spelled,
/// beside the raw one, so a card that draws it draws what the other front ends draw. A name that
/// needs no spelling is sent as it is.
#[test]
fn a_write_and_a_credential_read_carry_the_name_spelled_for_a_person() {
    use bravebot_agent::confirm::ExposureRequest;
    let write = |path: &str| {
        wire::write_request(
            1,
            &WriteRequest {
                written_since_checkout: false,
                path: path.into(),
                contents: "a\n".into(),
                existing: None,
                diff: Diff::compute("", "a\n"),
                intent: Intent::Create,
                untrusted: false,
                remark: None,
                protected: false,
                credentials: Vec::new(),
                may_always: false,
                record: None,
                may_edit: false,
                outgoing: None,
            },
        )
    };
    let exposure = |path: &str| {
        wire::exposure_request(
            2,
            &ExposureRequest {
                path: path.into(),
                credentials: vec!["an API key at line 1".into()],
            },
        )
    };
    for sent in [write("note.md"), exposure("note.md")] {
        assert_eq!(sent["path"], json!("note.md"));
        assert_eq!(sent["shownPath"], json!("note.md"));
    }
    for sent in [write("note.md "), exposure("note.md ")] {
        assert_eq!(sent["path"], json!("note.md "));
        assert_eq!(sent["shownPath"], json!("\"note.md\u{2423}\""));
    }
    for sent in [write("a\u{202e}b"), exposure("a\u{202e}b")] {
        assert_eq!(sent["shownPath"], json!("\"a\\u{202e}b\""));
    }
}

/// An edit to a CRLF file keeps its terminators, which the diff cannot show because it compares
/// lines without them. The request tells the front-end in words, and says nothing for LF files.
#[test]
fn a_write_request_says_what_happens_to_the_line_endings() {
    let request = |before: &str, after: &str| WriteRequest {
        written_since_checkout: false,
        path: "out.txt".into(),
        contents: after.into(),
        existing: Some(before.into()),
        diff: Diff::compute(before, after),
        intent: Intent::Edit,
        untrusted: false,
        remark: None,
        protected: false,
        credentials: Vec::new(),
        may_always: false,
        record: None,
        may_edit: false,
        outgoing: None,
    };
    assert_eq!(
        wire::write_request(1, &request("a\r\nb\r\n", "a\r\nc\r\n"))["lineEndings"],
        json!("line endings: CRLF kept")
    );
    assert_eq!(
        wire::write_request(1, &request("a\nb\n", "a\nc\n"))["lineEndings"],
        json!(null)
    );
}

/// The body never goes on the wire. A reviewer reads a diff; shipping `contents` invites
/// a front-end to show the whole file instead, which is the thing the design avoids.
#[test]
fn a_write_request_sends_the_diff_and_never_the_body() {
    let request = WriteRequest {
        written_since_checkout: false,
        path: "src/parser.rs".into(),
        contents: "line one\nSECRET BODY\nline three\n".into(),
        existing: Some("line one\nline two\nline three\n".into()),
        diff: Diff::compute(
            "line one\nline two\nline three\n",
            "line one\nSECRET BODY\nline three\n",
        ),
        intent: Intent::Edit,
        untrusted: false,
        remark: None,
        protected: false,
        credentials: Vec::new(),
        may_always: false,
        record: None,
        may_edit: false,
        outgoing: None,
    };

    let value = wire::write_request(3, &request);
    let text = value.to_string();

    assert!(
        !text.contains("SECRET BODY\\nline three"),
        "the complete body must not be serialised"
    );
    assert_eq!(value["request"], json!(3));
    assert_eq!(value["path"], json!("src/parser.rs"));
    assert_eq!(value["intent"], json!("edit"));
    assert_eq!(value["existing"], json!(true), "something would be lost");
    assert_eq!(value["untrusted"], json!(false));
    assert_eq!(value["added"], json!(1));
    assert_eq!(value["removed"], json!(1));

    // The changed line is there, because that is what a reviewer reads.
    assert!(text.contains("SECRET BODY"), "the diff shows the new line");
}

#[test]
fn a_created_file_says_nothing_would_be_lost() {
    let value = wire::write_request(
        1,
        &WriteRequest {
            written_since_checkout: false,
            path: "new.md".into(),
            contents: "hello\n".into(),
            existing: None,
            diff: Diff::compute("", "hello\n"),
            intent: Intent::Create,
            untrusted: true,
            remark: None,
            protected: false,
            credentials: Vec::new(),
            may_always: false,
            record: None,
            may_edit: false,
            outgoing: None,
        },
    );
    assert_eq!(value["existing"], json!(false));
    assert_eq!(value["intent"], json!("create"));
    assert_eq!(
        value["untrusted"],
        json!(true),
        "a front-end must be able to draw this differently"
    );
}

/// What the scan inferred is the reason this write is being asked about, so it has to reach
/// whoever draws the question.
///
/// A body holding a value that only looks like a secret is put to a person even where the
/// path's own rule would have let the write through unasked. A front-end that does not receive
/// the findings draws an approval prompt for an ordinary-looking write with the reason for it
/// removed, which is a worse prompt than no prompt. The empty case is a list rather than a
/// missing key so a front-end can read its length without a special case.
#[test]
fn what_the_scan_inferred_reaches_the_front_end_that_draws_the_question() {
    let found = "a secret assigned by name at .env:1 \
                 (40 characters of lower case, digits, f3aa7a9324a83add)";
    let value = wire::write_request(
        4,
        &WriteRequest {
            written_since_checkout: false,
            path: ".env".into(),
            contents: "SECRET_KEY_BASE=c8f1a0b4d2e6f7a9c3b5d8e0f2a4c6b8d1e3f5a7\n".into(),
            existing: None,
            diff: Diff::compute(
                "",
                "SECRET_KEY_BASE=c8f1a0b4d2e6f7a9c3b5d8e0f2a4c6b8d1e3f5a7\n",
            ),
            intent: Intent::Create,
            untrusted: false,
            remark: None,
            protected: false,
            credentials: vec![found.to_string()],
            may_always: false,
            record: None,
            may_edit: false,
            outgoing: None,
        },
    );
    assert_eq!(
        value["credentials"],
        json!([found]),
        "the person deciding has to be told what was found and where"
    );

    let quiet = wire::write_request(
        5,
        &WriteRequest {
            written_since_checkout: false,
            path: "notes.md".into(),
            contents: "hello\n".into(),
            existing: None,
            diff: Diff::compute("", "hello\n"),
            intent: Intent::Create,
            untrusted: false,
            remark: None,
            protected: false,
            credentials: Vec::new(),
            may_always: false,
            record: None,
            may_edit: false,
            outgoing: None,
        },
    );
    assert_eq!(quiet["credentials"], json!([]), "an empty list, not absent");
}

// ---------------------------------------------------------------- answering a run

/// A run has two answers, and the second one is the consequential half.
#[test]
fn only_an_approval_can_remember() {
    let approve = json!("approve");
    let reject = json!("reject");
    let yes = json!(true);
    let no = json!(false);
    let absent = Value::Null;

    let once = wire::run_decision(&approve, &no, &Value::Null);
    assert_eq!(once.decision, Decision::Approve);
    assert!(!once.remember, "approving once must not vouch for anything");

    let always = wire::run_decision(&approve, &yes, &Value::Null);
    assert_eq!(always.decision, Decision::Approve);
    assert!(always.remember, "approve-and-remember is the second answer");

    // The incoherent case: a client saying no and also saying stop asking. Forgetting
    // costs one question later; remembering would be a standing permission arrived at
    // through a refusal.
    let refused = wire::run_decision(&reject, &yes, &Value::Null);
    assert_eq!(refused.decision, Decision::Reject);
    assert!(!refused.remember, "a refusal must never remember");

    // Absent, and every shape that is not a literal `true`. Remembering answers every
    // later question about the same command, so it gets no benefit of the doubt either.
    for value in [absent, json!("true"), json!(1), json!({}), json!([])] {
        let decision = wire::run_decision(&approve, &value, &Value::Null);
        assert_eq!(decision.decision, Decision::Approve);
        assert!(
            !decision.remember,
            "only a literal true remembers, not {value}"
        );
    }
}

// ---------------------------------------------------------------- a note beside an answer

/// A note typed at a write is read from the reply and kept on the plain yes and the refusal
/// (PROMPT-12).
#[test]
fn a_note_sent_with_a_write_answer_is_kept() {
    let note = json!("use config.toml");
    let refused = wire::write_decision(&json!("reject"), &note);
    assert_eq!(refused.decision, Decision::Reject);
    assert_eq!(refused.note(), Some("use config.toml"));

    let approved = wire::write_decision(&json!("approve"), &note);
    assert_eq!(approved.decision, Decision::Approve);
    assert_eq!(approved.note(), Some("use config.toml"));

    assert_eq!(
        wire::write_decision(&json!("reject"), &Value::Null).note(),
        None
    );
}

/// Only a string is a note, and a blank one is no note.
#[test]
fn a_blank_or_non_string_note_is_no_note() {
    for value in [
        json!(""),
        json!("  "),
        json!(7),
        json!(true),
        json!({ "text": "x" }),
        json!(["x"]),
        Value::Null,
    ] {
        let wanted = value.as_str();
        assert_eq!(wire::note(&value), wanted, "{value}");
        let reject = json!("reject");
        let none = Value::Null;
        assert_eq!(
            wire::write_decision(&reject, &value).note(),
            None,
            "{value}"
        );
        assert_eq!(
            wire::run_decision(&reject, &none, &value).note(),
            None,
            "{value}"
        );
        assert_eq!(
            wire::call_decision(&reject, &none, &value).note(),
            None,
            "{value}"
        );
    }
}

/// The agent tidies a note read from the wire: it is one line, and it is cut at the limit.
#[test]
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn a_note_from_the_wire_is_one_line_and_cut_at_the_limit() {
    use bravebot_agent::confirm::NOTE_LIMIT;
    let reject = json!("reject");
    let split = wire::write_decision(&reject, &json!("first\nsecond\u{2028}third"));
    let note = split.note().expect("a note");
    assert!(!note.contains(['\n', '\u{2028}']), "{note:?}");
    assert!(note.contains("first") && note.contains("third"), "{note:?}");

    let long = "x".repeat(NOTE_LIMIT + 50);
    let cut = wire::write_decision(&reject, &json!(long));
    assert_eq!(
        cut.note().map(|note| note.chars().count()),
        Some(NOTE_LIMIT)
    );
}

/// A run's or a call's plain yes and refusal keep a note, and the standing answer holds none
/// (PROMPT-6, PROMPT-12).
#[test]
fn a_standing_run_or_call_answer_carries_no_note() {
    let approve = json!("approve");
    let reject = json!("reject");
    let yes = json!(true);
    let no = json!(false);
    let note = json!("only the tests");

    assert_eq!(
        wire::run_decision(&approve, &no, &note).note(),
        Some("only the tests")
    );
    assert_eq!(
        wire::run_decision(&reject, &no, &note).note(),
        Some("only the tests")
    );
    let always = wire::run_decision(&approve, &yes, &note);
    assert!(always.remember);
    assert_eq!(
        always.note, None,
        "the wire holds no note on a standing run"
    );

    assert_eq!(
        wire::call_decision(&approve, &no, &note).note(),
        Some("only the tests")
    );
    assert_eq!(
        wire::call_decision(&reject, &no, &note).note(),
        Some("only the tests")
    );
    let standing = wire::call_decision(&approve, &yes, &note);
    assert_eq!(standing.note(), None);
    assert_eq!(
        standing,
        bravebot_agent::confirm::CallDecision::approve_and_stand(),
        "the wire holds no note on a standing call"
    );
}

// ---------------------------------------------------------------- answering questions

fn a_series() -> Asking {
    ask::asking(&Series::new(vec![
        Question::new(
            "Approach",
            "Which way?",
            vec![Choice::new("rebase", None), Choice::new("merge", None)],
            false,
        ),
        Question::new(
            "Files",
            "Which of these?",
            vec![
                Choice::new("a.rs", None),
                Choice::new("b.rs", None),
                Choice::new("c.rs", None),
            ],
            true,
        ),
    ]))
}

/// Nothing readable means nobody answered, which is not the same as declining.
#[test]
fn an_unreadable_reply_claims_no_answers() {
    assert!(wire::answers(&Value::Null).is_empty());
    assert!(wire::answers(&json!("approve")).is_empty());
    assert!(wire::answers(&json!({})).is_empty());

    // A list of nonsense is a different thing: the client did say one answer per question,
    // and each of those answers is unreadable. Declining is a real answer.
    assert_eq!(
        wire::answers(&json!([null, 7])),
        vec![Answer::Declined, Answer::Declined]
    );
}

#[test]
fn a_typed_answer_wins_over_choices_sent_alongside_it() {
    assert_eq!(
        wire::answers(&json!([{ "typed": "neither, do it by hand", "chosen": [0] }])),
        vec![Answer::Typed("neither, do it by hand".into())],
        "a client that sent both has been ambiguous; the words are the more specific thing"
    );
}

#[test]
fn a_checkpoint_never_turns_ambiguous_choices_into_acceptance() {
    let mut asking = a_series();
    asking.prompts.truncate(1);
    bravebot_agent::team_acceptance::asked_afresh(&mut asking);
    let fit = |raw| wire::fitted(wire::answers(&raw), &asking);
    for invalid in [
        json!([{"chosen":[0, 1]}]),
        json!([{"chosen":[0, 7]}]),
        json!([{"chosen":[0, null]}]),
        json!([{"chosen":[0]}, {"chosen":[1]}]),
        json!([{"chosen":[]}]),
    ] {
        assert_eq!(fit(invalid), vec![Answer::Declined]);
    }
    assert_eq!(fit(json!([{"chosen":[0]}])), vec![Answer::Chosen(vec![0])]);
    assert_eq!(fit(json!([{"chosen":[1]}])), vec![Answer::Chosen(vec![1])]);
    assert_eq!(
        fit(json!([{"typed":"accept", "chosen":[0]}])),
        vec![Answer::Typed("accept".into())]
    );
}

/// An index has to name a choice that exists, and one question means one answer.
#[test]
fn answers_are_held_to_the_questions_they_answer() {
    let asking = a_series();

    // Out of range for a two-choice question, and there is nothing left after dropping it.
    assert_eq!(
        wire::fitted(vec![Answer::Chosen(vec![9])], &asking),
        vec![Answer::Declined],
        "picking only options that do not exist is not picking anything"
    );

    // The first question does not take several.
    assert_eq!(
        wire::fitted(vec![Answer::Chosen(vec![1, 0])], &asking),
        vec![Answer::Chosen(vec![1])],
        "a single-choice question must not come back with two"
    );

    // The second one does, and out-of-range entries are still dropped from it.
    assert_eq!(
        wire::fitted(
            vec![Answer::Declined, Answer::Chosen(vec![0, 2, 5])],
            &asking
        ),
        vec![Answer::Declined, Answer::Chosen(vec![0, 2])],
    );

    // More answers than questions: the extra ones answer nothing and are dropped.
    assert_eq!(
        wire::fitted(
            vec![
                Answer::Chosen(vec![0]),
                Answer::Chosen(vec![0]),
                Answer::Typed("and another thing".into())
            ],
            &asking
        )
        .len(),
        2,
    );

    // Fewer is left short rather than padded. The kernel reads a missing answer as a
    // decline; padding here would be this code answering on somebody's behalf.
    assert_eq!(
        wire::fitted(vec![Answer::Typed("just this".into())], &asking).len(),
        1
    );
}

/// Every choice becomes exactly one row, in order, with its index carried as data.
#[test]
fn the_prompts_are_sent_as_the_kernel_shaped_them() {
    let sent = wire::ask_request(3, &a_series());

    assert_eq!(sent["request"], 3);
    let prompts = sent["prompts"].as_array().expect("prompts");
    assert_eq!(prompts.len(), 2);
    assert_eq!(prompts[0]["header"], "Approach");
    assert_eq!(prompts[0]["multiple"], false);
    assert_eq!(prompts[1]["multiple"], true);
    assert_eq!(prompts[1]["rows"].as_array().expect("rows").len(), 3);
    assert_eq!(prompts[1]["rows"][2]["index"], 2);
    assert_eq!(prompts[1]["rows"][2]["label"], "c.rs");
    assert!(
        !prompts[0]["key"].as_str().unwrap_or_default().is_empty(),
        "the key travels so a front-end can tell two questions apart"
    );
}

/// The window puts the questions one at a time and decides neither where a question stands nor
/// whether settling it ends the series (ASK-6), so each prompt carries both, from the same code
/// the picker uses. The fault this rejects is a series that ends on a count the window keeps.
#[test]
fn each_prompt_says_where_it_stands_and_whether_settling_it_ends_the_series() {
    let sent = wire::ask_request(3, &a_series());
    let prompts = sent["prompts"].as_array().expect("prompts");

    assert_eq!(prompts[0]["place"], "the agent is asking (1 of 2)");
    assert_eq!(prompts[1]["place"], "the agent is asking (2 of 2)");
    assert_eq!(prompts[0]["last"], false);
    assert_eq!(prompts[1]["last"], true);

    let lone = ask::asking(&Series::new(vec![Question::new(
        "Approach",
        "Which way?",
        vec![Choice::new("rebase", None)],
        false,
    )]));
    assert!(wire::ask_request(4, &lone).get("teamAcceptance").is_none());
    let mut checkpoint = lone.clone();
    bravebot_agent::team_acceptance::asked_afresh(&mut checkpoint);
    assert_eq!(wire::ask_request(5, &checkpoint)["teamAcceptance"], true);
    let sent = wire::ask_request(4, &lone);
    assert_eq!(
        sent["prompts"][0]["place"],
        Value::Null,
        "a lone question counted itself"
    );
    assert_eq!(sent["prompts"][0]["last"], true);
}

/// The path a stage is started by goes to the desktop app beside the file, so its prompt can show
/// the link a name reached the file through.
#[test]
fn a_stage_started_through_a_link_sends_the_link() {
    use bravebot_agent::confirm::RunRequest;
    let pipeline = bravebot_core::command::Pipeline::new(vec![bravebot_core::command::Stage::new(
        "python",
        vec!["-V".into()],
    )]);
    let mut request = RunRequest::from_pipeline(&pipeline, &["/usr/bin/python3.12".into()], "/w");
    if let bravebot_core::command::Steps::Pipeline(steps) = &mut request.plan.steps {
        steps[0].started_as = "/w/.venv/bin/python".into();
    }
    let value = wire::run_request(1, &request);
    assert_eq!(value["stages"][0]["resolved"], "/usr/bin/python3.12");
    assert_eq!(value["stages"][0]["startedAs"], "/w/.venv/bin/python");
    assert_eq!(
        value["stages"][0]["binary"],
        "/w/.venv/bin/python -> /usr/bin/python3.12"
    );
    // The execution plan the desktop app shows names the program as the stage list does.
    assert_eq!(
        value["plan"],
        "/w/.venv/bin/python -> /usr/bin/python3.12 -V"
    );
    assert!(value["confinement"].is_null());
    // The sentence for that null is the catalog's, not one a front end copies.
    assert_eq!(value["notSandboxed"], bravebot_approval::not_sandboxed());
}

/// SANDBOX-29: a line the planner asked to run with no sandbox reaches the desktop app saying so,
/// with the catalog's sentences for it and no standing answer, and every other line carries the
/// flag false and both sentences null.
#[test]
fn a_run_request_says_when_the_line_was_asked_to_run_with_no_sandbox() {
    use bravebot_agent::confirm::RunRequest;
    let pipeline = bravebot_core::command::Pipeline::new(vec![bravebot_core::command::Stage::new(
        "touch",
        vec!["out.txt".into()],
    )]);
    let mut request = RunRequest::from_pipeline(&pipeline, &["/usr/bin/touch".into()], "/w");
    request.confined = None;

    let ordinary = wire::run_request(1, &request);
    assert_eq!(ordinary["unconfined"], false);
    assert!(ordinary["unconfinedNote"].is_null(), "{ordinary}");
    assert!(ordinary["notRememberedNote"].is_null(), "{ordinary}");

    request.unconfined = true;
    let value = wire::run_request(1, &request);
    assert_eq!(value["unconfined"], true);
    assert_eq!(value["unconfinedNote"], bravebot_approval::unconfined());
    assert!(
        value["unconfinedNote"]
            .as_str()
            .is_some_and(|note| note.contains("with no sandbox")),
        "{value}"
    );
    assert_eq!(
        value["notRememberedNote"],
        bravebot_approval::unconfined_not_remembered()
    );
    assert_eq!(value["canBeRemembered"], false);
    assert_eq!(value["notSandboxed"], bravebot_approval::not_sandboxed());
}

#[test]
fn command_approval_preserves_plan_shape_environment_and_redirections() {
    use bravebot_agent::confirm::RunRequest;
    use bravebot_core::command::{Joiner, Plan, Route, Step, Steps};
    let step = Step {
        program: "printf".into(),
        resolved: "/usr/bin/printf".into(),
        started_as: "/usr/bin/printf".into(),
        args: vec!["hello world".into()],
        matched: Vec::new(),
        hardened: false,
        environment: vec![("MODE".into(), "preview".into())],
        expansions: Vec::new(),
        routes: vec![Route::Stdout {
            path: "/tmp/result.txt".into(),
            append: false,
        }],
    };
    let request = RunRequest {
        private_value: false,
        reach_record: None,
        unconfined: false,
        key_choice: None,
        classified: Default::default(),
        protected: false,
        destinations: Vec::new(),
        confined: None,
        record: None,
        pattern: None,
        stdin: Some("ref:3".into()),
        plan: Plan {
            line: "context only".into(),
            directory: "/tmp".into(),
            steps: Steps::Join {
                left: Box::new(Steps::Pipeline(vec![step.clone()])),
                joiner: Joiner::And,
                right: Box::new(Steps::Pipeline(vec![Step {
                    routes: vec![],
                    ..step
                }])),
            },
            writes: vec!["/tmp/result.txt".into()],
            reads: vec![],
            stdin: None,
        },
    };
    let value = wire::run_request(7, &request);
    assert_eq!(value["request"], 7);
    assert_eq!(value["directory"], "/tmp");
    assert_eq!(value["stages"].as_array().unwrap().len(), 2);
    assert_eq!(value["stages"][0]["resolved"], "/usr/bin/printf");
    assert_eq!(
        value["stages"][0]["display"],
        "MODE=preview printf 'hello world' > /tmp/result.txt"
    );
    assert!(value["plan"].as_str().unwrap().contains(" && "));
    assert_ne!(value["plan"], "context only");
    assert_eq!(value["line"], "context only");
    assert_eq!(value["writes"], json!(["/tmp/result.txt"]));
    assert_eq!(value["stdin"], "ref:3");
    // This line reaches nothing that is on no tier, so the desktop front end is given an empty
    // list and draws nothing. The field is sent either way: a front end reading it has to be able
    // to tell a line that reaches nothing from a build that does not send the field at all.
    assert_eq!(value["ambient"], json!([]));
    assert_eq!(value["requestedScopes"], json!([]));
    // This line writes a file, so no standing answer exists for it, and the front end is told so
    // rather than working it out from the fields above.
    assert_eq!(value["canBeRemembered"], json!(false));
}

/// PROMPT-1: the desktop is handed the files a line writes and the directories it is confined to
/// already spelled, beside the raw ones, so a card that draws them draws what the other front ends
/// draw. A name that needs no spelling is sent as it is.
#[test]
fn a_run_request_carries_the_written_files_and_directories_spelled_for_a_person() {
    use bravebot_agent::confirm::RunRequest;
    use bravebot_core::command::{Pipeline, Stage};
    let run = |written: &str, directory: &str| {
        let pipeline = Pipeline::new(vec![Stage::new("tee", vec![])]);
        let mut request = RunRequest::from_pipeline(&pipeline, &["/usr/bin/tee".into()], "/w");
        request.plan.writes = vec![written.into()];
        request.confined = Some(bravebot_agent::Confined {
            reads_the_machine: false,
            directories: vec![directory.into()],
            network: bravebot_sandbox::network::Network::Open,
            filesystem: Default::default(),
            requested: Vec::new(),
            requested_reaches: Vec::new(),
            carried: Vec::new(),
            writes_git_directories: false,
        });
        wire::run_request(1, &request)
    };
    let plain = run("note.md", "/work");
    assert_eq!(plain["writes"], json!(["note.md"]));
    assert_eq!(plain["shownWrites"], json!(["note.md"]));
    assert_eq!(plain["confinement"]["directories"], json!(["/work"]));
    assert_eq!(plain["confinement"]["shownDirectories"], json!(["/work"]));

    let trailing = run("note.md ", "/work ");
    assert_eq!(trailing["writes"], json!(["note.md "]));
    assert_eq!(trailing["shownWrites"], json!(["\"note.md\u{2423}\""]));
    assert_eq!(trailing["confinement"]["directories"], json!(["/work "]));
    assert_eq!(
        trailing["confinement"]["shownDirectories"],
        json!(["\"/work\u{2423}\""])
    );

    let bidi = run("a\u{202e}b", "/wo\u{202e}rk");
    assert_eq!(bidi["shownWrites"], json!(["\"a\\u{202e}b\""]));
    assert_eq!(
        bidi["confinement"]["shownDirectories"],
        json!(["\"/wo\\u{202e}rk\""])
    );
}

/// PERM-9, MODE-2: a run that redirects into a protected path says so across the bridge, with the
/// landing and the mark in `shownWrites`, and offers nothing to remember, so a client that answers
/// for the person has the field to refuse on and no standing answer to give. A run into an
/// ordinary file carries `protected: false` (control). Rejects a bridge that sends the name alone
/// and one that sends `protected: true` for a plain redirection.
#[test]
fn a_run_into_a_protected_path_says_so_across_the_bridge() {
    use bravebot_agent::confirm::{RunDestination, RunRequest};
    use bravebot_core::command::{Pipeline, Stage};
    let run = |destination: RunDestination| {
        let pipeline = Pipeline::new(vec![Stage::new("tee", vec![])]);
        let mut request = RunRequest::from_pipeline(&pipeline, &["/usr/bin/tee".into()], "/w");
        request.plan.writes = vec![destination.written.clone()];
        request.protected = destination.protected;
        request.destinations = vec![destination];
        wire::run_request(1, &request)
    };
    let hook = run(RunDestination {
        written: "notes.txt".into(),
        lands_on: Some(".git/hooks/pre-commit".into()),
        protected: true,
    });
    assert_eq!(hook["protected"], json!(true));
    assert_eq!(hook["canBeRemembered"], json!(false));
    assert_eq!(hook["writes"], json!(["notes.txt"]));
    let shown = hook["shownWrites"][0].as_str().expect("a spelled path");
    assert!(
        shown.contains("notes.txt (lands on .git/hooks/pre-commit)"),
        "{shown}"
    );
    assert!(shown.contains("protected path"), "{shown}");

    let plain = run(RunDestination {
        written: "made.txt".into(),
        lands_on: None,
        protected: false,
    });
    assert_eq!(plain["protected"], json!(false));
    assert_eq!(plain["shownWrites"], json!(["made.txt"]));

    // The mark alone decides `canBeRemembered`: with no file to write, the plan's own rule about
    // writes does not apply, and the same request unmarked can be remembered (control).
    let marked = |protected: bool| {
        let pipeline = Pipeline::new(vec![Stage::new("tee", vec![])]);
        let mut request = RunRequest::from_pipeline(&pipeline, &["/usr/bin/tee".into()], "/w");
        assert!(request.plan.writes.is_empty());
        request.protected = protected;
        wire::run_request(1, &request)
    };
    assert_eq!(marked(false)["canBeRemembered"], json!(true));
    assert_eq!(marked(true)["protected"], json!(true));
    assert_eq!(marked(true)["canBeRemembered"], json!(false));
}

/// PROMPT-1: the desktop is handed the directory a line runs in and the file each step runs
/// already spelled, beside the raw ones, so a card draws what the terminal draws. A path that needs
/// no spelling is sent as it is, and the held values keep the bytes they had.
#[test]
fn a_run_request_carries_the_directory_and_the_binary_spelled_for_a_person() {
    use bravebot_agent::confirm::RunRequest;
    use bravebot_core::command::{Pipeline, Stage, Steps};
    let run = |directory: &str, started_as: &str, resolved: &str| {
        let pipeline = Pipeline::new(vec![Stage::new("tee", vec![])]);
        let mut request = RunRequest::from_pipeline(&pipeline, &["/usr/bin/tee".into()], directory);
        let Steps::Pipeline(steps) = &mut request.plan.steps else {
            panic!("a pipeline");
        };
        steps[0].started_as = started_as.into();
        steps[0].resolved = resolved.into();
        wire::run_request(1, &request)
    };
    let plain = run("/work", "/usr/bin/tee", "/usr/bin/tee");
    assert_eq!(plain["directory"], json!("/work"));
    assert_eq!(plain["shownDirectory"], json!("/work"));
    assert_eq!(plain["stages"][0]["shownBinary"], json!("/usr/bin/tee"));

    let trailing = run("/work ", "/usr/bin/tee ", "/usr/bin/tee ");
    assert_eq!(trailing["directory"], json!("/work "));
    assert_eq!(trailing["shownDirectory"], json!("\"/work\u{2423}\""));
    assert_eq!(trailing["stages"][0]["resolved"], json!("/usr/bin/tee "));
    assert_eq!(
        trailing["stages"][0]["shownBinary"],
        json!("\"/usr/bin/tee\u{2423}\"")
    );

    // A step started through a link is drawn as the link and the file, each spelled on its own.
    let linked = run("/work", "/usr/local/bin/tee ", "/usr/bin/te\u{202e}e");
    assert_eq!(
        linked["stages"][0]["shownBinary"],
        json!("\"/usr/local/bin/tee\u{2423}\" -> \"/usr/bin/te\\u{202e}e\"")
    );
    assert_eq!(
        linked["summary"],
        json!("run 1 step in /work"),
        "the summary names the directory the card names"
    );
    let spelled_summary = run("/wo\u{202e}rk", "/usr/bin/tee", "/usr/bin/tee");
    assert_eq!(
        spelled_summary["summary"],
        json!("run 1 step in \"/wo\\u{202e}rk\"")
    );
}

/// PROMPT-1, PATH-003: a directory whose name holds a byte that is not UTF-8 reaches the desktop
/// spelled with that byte, so the card does not draw it as the directory its replacement character
/// spells. The held directory is sent with the replacement character, as it always was.
#[cfg(unix)]
#[test]
fn a_run_request_carries_a_directory_that_is_not_text_spelled_as_the_bytes_it_holds() {
    use bravebot_agent::confirm::RunRequest;
    use bravebot_core::command::{Pipeline, Stage};
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt;
    let run = |directory: &[u8]| {
        let pipeline = Pipeline::new(vec![Stage::new("ls", vec![])]);
        let mut request = RunRequest::from_pipeline(&pipeline, &["/bin/ls".into()], "/w");
        request.confined = Some(bravebot_agent::Confined {
            reads_the_machine: false,
            directories: vec![std::path::PathBuf::from(OsStr::from_bytes(directory))],
            network: bravebot_sandbox::network::Network::Open,
            filesystem: Default::default(),
            requested: Vec::new(),
            requested_reaches: Vec::new(),
            carried: Vec::new(),
            writes_git_directories: false,
        });
        wire::run_request(1, &request)
    };
    let invalid = run(b"/work/a\xffb");
    let lookalike = run("/work/a\u{fffd}b".as_bytes());
    assert_eq!(
        invalid["confinement"]["shownDirectories"],
        json!(["\"/work/a\\xffb\""])
    );
    assert_eq!(
        lookalike["confinement"]["shownDirectories"],
        json!(["/work/a\u{fffd}b"])
    );
    assert_ne!(
        invalid["confinement"]["shownDirectories"],
        lookalike["confinement"]["shownDirectories"]
    );
}

/// A written file under a directory that is not UTF-8 reaches the desktop as text instead of
/// panicking while the run prompt is built. `writes` goes through `Path::display`, as
/// `confinement.directories` already does, rather than being handed to `json!` as a raw path,
/// which `serde_json` refuses to serialize once it is not valid UTF-8.
///
/// `shownWrites` is checked against a lookalike path spelled with an actual U+FFFD, the way
/// `shownDirectories` is above: a byte that is not part of a character is escaped rather than
/// replaced, so the two paths are drawn apart and a reviewer vouching for one is not shown the
/// other's name.
#[cfg(unix)]
#[test]
fn a_run_request_carries_a_written_file_that_is_not_text_without_panicking() {
    use bravebot_agent::confirm::RunRequest;
    use bravebot_core::command::{Pipeline, Stage};
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt;
    let value = |component: &OsStr| {
        let pipeline = Pipeline::new(vec![Stage::new("tee", vec![])]);
        let mut request = RunRequest::from_pipeline(&pipeline, &["/usr/bin/tee".into()], "/work");
        let mut written = std::path::PathBuf::from("/work");
        written.push(component);
        written.push("note.md");
        request.plan.writes = vec![written];
        wire::run_request(1, &request)
    };
    let invalid = value(OsStr::from_bytes(b"a\xffb"));
    let lookalike = value(OsStr::new("a\u{fffd}b"));

    for (value, label) in [(&invalid, "invalid"), (&lookalike, "lookalike")] {
        let writes = value["writes"].as_array().expect("writes");
        assert_eq!(writes.len(), 1, "{label}");
        assert!(
            writes[0].is_string(),
            "a path that is not UTF-8 still reaches the desktop as text: {label}"
        );
    }
    assert_ne!(
        invalid["shownWrites"], lookalike["shownWrites"],
        "an unspelled byte and an actual replacement character were drawn the same"
    );
}

/// A resolved program path that is not UTF-8 reaches the desktop as text instead of panicking
/// while the run prompt is built. `resolved` and `startedAs` carry a `Step`'s own `PathBuf`
/// fields, and `vouches[].program` carries the same path through `Command::program`, all three
/// handed to `json!` directly, which `serde_json` refuses to serialize once the path is not valid
/// UTF-8, the same way an unspelled `writes` entry did.
///
/// `shownBinary` is checked against a lookalike path spelled with an actual U+FFFD, the way
/// `shownDirectories` is checked above: it has to draw an unspelled byte apart from a character
/// that already draws as the replacement glyph, or the two reach the window looking the same.
#[cfg(unix)]
#[test]
fn a_run_request_carries_a_resolved_program_path_that_is_not_text_without_panicking() {
    use bravebot_agent::confirm::RunRequest;
    use bravebot_core::command::{Pipeline, Stage, Steps};
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt;
    let value = |component: &OsStr| {
        let pipeline = Pipeline::new(vec![Stage::new("python", vec!["-V".into()])]);
        let mut request = RunRequest::from_pipeline(&pipeline, &["/usr/bin/python3".into()], "/w");
        let mut resolved = std::path::PathBuf::from("/usr");
        resolved.push(component);
        resolved.push("python3");
        if let Steps::Pipeline(steps) = &mut request.plan.steps {
            steps[0].resolved = resolved.clone();
            steps[0].started_as = resolved;
        }
        wire::run_request(1, &request)
    };
    let invalid = value(OsStr::from_bytes(b"a\xffb"));
    let lookalike = value(OsStr::new("a\u{fffd}b"));

    for (value, label) in [(&invalid, "invalid"), (&lookalike, "lookalike")] {
        let stage = &value["stages"][0];
        assert!(
            stage["resolved"].is_string(),
            "a resolved program path that is not UTF-8 still reaches the desktop as text: {label}"
        );
        assert!(
            stage["startedAs"].is_string(),
            "a path the program was started by that is not UTF-8 still reaches the desktop as text: {label}"
        );
        let vouches = value["vouches"].as_array().expect("vouches");
        assert_eq!(vouches.len(), 1, "{label}");
        assert!(
            vouches[0]["program"].is_string(),
            "a vouched program path that is not UTF-8 still reaches the desktop as text: {label}"
        );
    }
    assert_ne!(
        invalid["stages"][0]["shownBinary"], lookalike["stages"][0]["shownBinary"],
        "an unspelled byte and an actual replacement character were drawn the same"
    );
}

/// SANDBOX-26: the desktop draws no `confined`, so the names a line asked for cross as their own
/// field, or the desktop would approve a grant it never showed. Empty is sent for a line that
/// asked for nothing, in the test above, so a missing field means an old build.
#[test]
fn a_run_prompt_carries_what_the_planner_asked_the_line_to_be_lent() {
    use bravebot_agent::confirm::{Asked, Confined, RunRequest};
    use bravebot_core::command::{Plan, Step, Steps};
    use bravebot_sandbox::scope::Scope;
    let request = RunRequest {
        private_value: false,
        reach_record: None,
        unconfined: false,
        key_choice: None,
        confined: Some(Confined {
            reads_the_machine: false,
            directories: vec![],
            network: bravebot_sandbox::network::Network::Open,
            filesystem: Default::default(),
            requested: vec![
                ("sh".into(), Asked::Scope(Scope::Aws)),
                ("sh".into(), Asked::Scope(Scope::Docker)),
            ],
            requested_reaches: vec![],
            carried: vec![],
            writes_git_directories: false,
        }),
        record: None,
        pattern: None,
        stdin: None,
        plan: Plan {
            line: "sh deploy.sh".into(),
            directory: "/tmp".into(),
            steps: Steps::Pipeline(vec![Step {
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
            writes: vec![],
            reads: vec![],
            stdin: None,
        },
        classified: Default::default(),
        protected: false,
        destinations: Vec::new(),
    };
    let value = wire::run_request(2, &request);
    assert_eq!(value["requestedScopes"], json!(["aws", "docker"]));
    assert_eq!(value["canBeRemembered"], json!(false));
    assert_eq!(value["vouches"], json!([]));
}

/// SANDBOX-27, SANDBOX-26: a line whose stage is lent a credential scope a person kept at an
/// earlier prompt is asked about every time, so the desktop is told no standing answer exists
/// (`canBeRemembered` false, no `vouches`) though the planner asked for nothing, and
/// `requestedScopes` still lists only what the planner asked for (empty here). The kept scope
/// reaches the desktop through `confinement.sentences`, as a remembered row. The control is the
/// same line with no kept scope, which can be remembered. The regressions it rejects:
/// `asks_for_scopes` reading only what the planner asked for, which leaves `canBeRemembered` true
/// and offers the desktop's "Trust command and output" for a line that is asked every time, and a
/// kept scope reported under `requestedScopes`, which tells the desktop the planner asked for it.
#[test]
fn a_run_prompt_lent_a_kept_scope_has_no_standing_answer_and_names_nothing_the_planner_asked() {
    use bravebot_agent::confirm::{Carried, Confined, Remembered, RunRequest};
    use bravebot_agent::reach::Reached;
    use bravebot_sandbox::scope::Scope;
    let request = |remembered: Vec<Remembered>| {
        let pipeline =
            bravebot_core::command::Pipeline::new(vec![bravebot_core::command::Stage::new(
                "sh",
                vec!["deploy.sh".into()],
            )]);
        let mut request = RunRequest::from_pipeline(&pipeline, &["/bin/sh".into()], "/tmp");
        request.confined = Some(Confined {
            reads_the_machine: false,
            directories: vec![],
            network: bravebot_sandbox::network::Network::Open,
            filesystem: Default::default(),
            requested: vec![],
            requested_reaches: vec![],
            carried: vec![Carried {
                program: "sh".into(),
                toolchain: None,
                scope: None,
                reaches: vec![],
                identity: None,
                network: false,
                remembered,
            }],
            writes_git_directories: false,
        });
        request
    };
    let kept = |reached| Remembered {
        reached,
        write: false,
        allowed: "2026-10-07".into(),
    };

    let control = wire::run_request(1, &request(vec![]));
    assert_eq!(control["canBeRemembered"], json!(true));
    assert_eq!(control["requestedScopes"], json!([]));
    assert_eq!(control["vouches"].as_array().expect("vouches").len(), 1);

    // A directory kept with `/reach` is not a credential scope, so it leaves the answer as it was.
    let directory = wire::run_request(
        2,
        &request(vec![kept(Reached::Directory("/tmp/data".into()))]),
    );
    assert_eq!(directory["canBeRemembered"], json!(true));

    let value = wire::run_request(3, &request(vec![kept(Reached::Scope(Scope::Aws))]));
    assert_eq!(value["canBeRemembered"], json!(false));
    assert_eq!(value["requestedScopes"], json!([]));
    assert_eq!(value["vouches"], json!([]));
    let sentences = value["confinement"]["sentences"].to_string();
    assert!(
        sentences.contains("remembered for this command"),
        "the kept scope did not reach the desktop as a confinement sentence: {sentences}"
    );
}

/// RUN-8, PROMPT-11: the desktop draws `vouches[].display`, so the entry a yes would make for
/// `sh check.sh > /dev/null` reaches it with its redirection. A display without the route would
/// tell the person the grant is for the bare line, which the entry does not cover.
#[test]
fn a_run_prompt_draws_the_entry_for_a_discarding_line_with_its_route() {
    use bravebot_agent::confirm::RunRequest;
    use bravebot_core::command::{Plan, Route, Step, Steps};
    let request = RunRequest {
        private_value: false,
        reach_record: None,
        unconfined: false,
        key_choice: None,
        confined: None,
        record: None,
        pattern: None,
        stdin: None,
        plan: Plan {
            line: "sh check.sh > /dev/null".into(),
            directory: "/tmp".into(),
            steps: Steps::Pipeline(vec![Step {
                program: "sh".into(),
                resolved: "/bin/sh".into(),
                started_as: "/bin/sh".into(),
                args: vec!["check.sh".into()],
                matched: Vec::new(),
                hardened: false,
                environment: vec![],
                expansions: vec![],
                routes: vec![Route::Stdout {
                    path: "/dev/null".into(),
                    append: false,
                }],
            }]),
            writes: vec![],
            reads: vec![],
            stdin: None,
        },
        classified: Default::default(),
        protected: false,
        destinations: Vec::new(),
    };
    let value = wire::run_request(3, &request);
    assert_eq!(value["canBeRemembered"], json!(true));
    let vouches = value["vouches"].as_array().expect("vouches");
    assert_eq!(vouches.len(), 1);
    assert_eq!(
        vouches[0]["display"],
        json!("/bin/sh check.sh > /dev/null"),
        "the entry was drawn without its route: {vouches:?}"
    );
}

/// A line with nothing that forces a question every time has a standing answer, so the front end
/// is told it may offer one.
#[test]
fn a_plain_run_prompt_says_it_can_be_remembered() {
    use bravebot_agent::confirm::RunRequest;
    let pipeline = bravebot_core::command::Pipeline::new(vec![bravebot_core::command::Stage::new(
        "git",
        vec!["log".into()],
    )]);
    let request = RunRequest::from_pipeline(&pipeline, &["/usr/bin/git".into()], "/w");
    let value = wire::run_request(1, &request);
    assert_eq!(value["canBeRemembered"], json!(true));
    assert_eq!(value["requestedScopes"], json!([]));
}

/// A reader given only the plan has nothing to compare it against, and comparing the two is what
/// would catch a compiler that read the line wrong: a glob resolving to a file nobody meant, or a
/// redirection landing somewhere else, draws a prompt indistinguishable from a correct one. So the
/// line crosses beside the plan, never instead of it, since the plan is what the answer binds to.
#[test]
fn a_run_prompt_carries_the_line_the_planner_wrote_beside_the_plan_it_compiled_to() {
    use bravebot_agent::confirm::RunRequest;
    use bravebot_core::command::{Plan, Step, Steps};
    let request = RunRequest {
        private_value: false,
        reach_record: None,
        unconfined: false,
        key_choice: None,
        confined: None,
        record: None,
        pattern: None,
        stdin: None,
        plan: Plan {
            line: "wc -l *.txt".into(),
            directory: "/home/someone/project".into(),
            steps: Steps::Pipeline(vec![Step {
                program: "wc".into(),
                resolved: "/usr/bin/wc".into(),
                started_as: "/usr/bin/wc".into(),
                args: vec!["-l".into(), "notes.txt".into(), "report.txt".into()],
                matched: Vec::new(),
                hardened: false,
                environment: vec![],
                expansions: vec![],
                routes: vec![],
            }]),
            writes: vec![],
            reads: vec![],
            stdin: None,
        },
        classified: Default::default(),
        protected: false,
        destinations: Vec::new(),
    };

    let value = wire::run_request(4, &request);

    assert_eq!(value["line"], "wc -l *.txt");
    // The expansion is the whole point of showing both: one line compiled on two occasions is two
    // plans, so a front end drawing the line alone would be drawing the wrong one of the two.
    assert_eq!(value["plan"], "/usr/bin/wc -l notes.txt report.txt");
    assert_ne!(value["line"], value["plan"]);
}

/// A call spelled as argv stages was never a line, so there is nothing to compare and a front end
/// draws no context row. The field still crosses: a front end has to be able to tell that from a
/// build that does not send it, which is the difference between drawing nothing and drawing
/// nothing because it cannot see what would be there.
#[test]
fn a_call_that_was_never_spelled_as_a_line_says_so_rather_than_leaving_the_field_out() {
    use bravebot_agent::confirm::RunRequest;
    use bravebot_core::command::{Plan, Step, Steps};
    let request = RunRequest {
        private_value: false,
        reach_record: None,
        unconfined: false,
        key_choice: None,
        confined: None,
        record: None,
        pattern: None,
        stdin: None,
        plan: Plan {
            line: String::new(),
            directory: "/home/someone/project".into(),
            steps: Steps::Pipeline(vec![Step {
                program: "ls".into(),
                resolved: "/bin/ls".into(),
                started_as: "/bin/ls".into(),
                args: vec!["-1".into()],
                matched: Vec::new(),
                hardened: false,
                environment: vec![],
                expansions: vec![],
                routes: vec![],
            }]),
            writes: vec![],
            reads: vec![],
            stdin: None,
        },
        classified: Default::default(),
        protected: false,
        destinations: Vec::new(),
    };

    let value = wire::run_request(5, &request);

    assert_eq!(value["line"], "");
}

/// The desktop application asks the same question as the two terminal front ends, so it is given
/// the same answer to "what does a yes hand over". A container daemon runs anything as root on
/// the machine, nobody is asked at the moment it is used, and nothing here takes the access back.
///
/// The kind and the word that named it, not a sentence: the words belong to whichever front end
/// draws them, and what crosses the wire is what a front end matches on.
#[test]
fn a_command_that_spends_an_ambient_authority_says_so_across_the_bridge() {
    use bravebot_agent::confirm::RunRequest;
    use bravebot_core::command::{Pipeline, Stage};
    let request = RunRequest::from_pipeline(
        &Pipeline::new(vec![Stage::new("docker", vec!["ps".into()])]),
        &["/usr/bin/docker".into()],
        "/tmp",
    );

    let value = wire::run_request(7, &request);
    assert_eq!(
        value["ambient"],
        json!([{ "authority": "container-daemon", "named": "docker" }])
    );
}

/// A turn the output ceiling ended crosses with the ceiling and what the reply was doing, since the
/// remedies differ: a reply that spent it on one call's arguments is asked for in parts, and one
/// that spent it thinking is not. Without these the window can only say the reply was too long.
///
/// Whole and equal rather than read a key at a time: the byte count is the trail's, and a field
/// added here is one more thing a front end could start drawing.
#[test]
fn a_reply_stopped_at_the_ceiling_crosses_with_the_ceiling_and_what_it_was_writing() {
    use bravebot_aichat::{CutOff, OpenCall};
    let stopped = |call: Option<OpenCall>, thought| CutOff {
        ceiling: 8192,
        call,
        thought,
    };

    assert_eq!(
        wire::cut_off(Some(&stopped(
            Some(OpenCall {
                tool: Some("write_file".into()),
                arguments: 30_000,
            }),
            true,
        ))),
        json!({ "ceiling": 8192, "call": { "tool": "write_file" }, "thought": true })
    );
    assert_eq!(
        wire::cut_off(Some(&stopped(
            Some(OpenCall {
                tool: None,
                arguments: 12,
            }),
            false,
        ))),
        json!({ "ceiling": 8192, "call": { "tool": null }, "thought": false }),
        "a call to a tool nobody offered crossed as no call at all"
    );
    assert_eq!(
        wire::cut_off(Some(&stopped(None, true))),
        json!({ "ceiling": 8192, "call": null, "thought": true })
    );
    assert_eq!(
        wire::cut_off(Some(&stopped(None, false))),
        json!({ "ceiling": 8192, "call": null, "thought": false })
    );
    assert_eq!(wire::cut_off(None), Value::Null);
}

#[test]
fn approval_evidence_is_kept_beside_the_decision() {
    use bravebot_agent::confirm::{OutputRequest, Remark, VetRequest, VouchRequest};
    use bravebot_core::vetting::Verdict;
    let vet = wire::vet_request(
        7,
        &VetRequest {
            origin: "file.md".into(),
            expects: "notes".into(),
            content: "first\nsecond\n".into(),
            label: Some("(U,priv)".into()),
            lines: 2,
            hidden: 0,
            verdict: Verdict::Unsafe,
            reason: Some("Do not trust this assessment as permission".into()),
            reason_label: Some("(U,priv)".into()),
            picture: None,
        },
    );
    assert_eq!(vet["request"], 7);
    assert_eq!(vet["content"], "first\nsecond\n");
    assert_eq!(vet["vetting"]["verdict"], "unsafe");
    assert!(vet.get("decision").is_none());
    let output = wire::output_request(
        8,
        &OutputRequest {
            command: "cat file".into(),
            output: "content".into(),
            label: "(U,priv)".into(),
            lines: 1,
            hidden: 0,
            reference: "1".into(),
            verdict: Verdict::Inconclusive("offline"),
            reason: None,
            reason_label: None,
        },
    );
    assert_eq!(output["vetting"]["detail"], "offline");
    // A word reused from an earlier check carries no sentence: the field is null, not missing, and
    // the verdict is still the word.
    let reused = wire::output_request(
        8,
        &OutputRequest {
            command: "cat file".into(),
            output: "content".into(),
            label: "(U,priv)".into(),
            lines: 1,
            hidden: 0,
            reference: "1".into(),
            verdict: Verdict::Unsafe,
            reason: None,
            reason_label: None,
        },
    );
    assert_eq!(reused["vetting"]["verdict"], "unsafe");
    assert!(reused["vetting"]["reason"].is_null());
    assert!(reused["vetting"]["label"].is_null());
    let vouch = wire::vouch_request(
        9,
        &VouchRequest {
            path: "file".into(),
            rule: "file".into(),
            preview: "part".into(),
            label: "(U,priv)".into(),
            truncated: true,
            hidden: 0,
            verdict: Verdict::Safe,
            reason: Some("advice".into()),
            reason_label: Some("(U,priv)".into()),
        },
    );
    assert_eq!(vouch["vetting"]["reason"], "advice");
    assert_eq!(vouch["truncated"], true);
    let write = wire::write_request(
        10,
        &WriteRequest {
            written_since_checkout: false,
            path: "file".into(),
            contents: "new".into(),
            existing: None,
            diff: Diff::compute("", "new"),
            intent: Intent::Create,
            untrusted: true,
            remark: Some(Remark {
                preview: vec!["Fixed a typo".into()],
                lines: 9,
                label: "untrusted".into(),
            }),
            protected: false,
            credentials: Vec::new(),
            may_always: false,
            record: None,
            may_edit: false,
            outgoing: None,
        },
    );
    assert_eq!(write["remark"]["lines"], 9);
    assert_eq!(write["remark"]["preview"], json!(["Fixed a typo"]));
}

/// The host crosses beside the URL, as the agent's parser read it, and is not a front end's to work
/// out: the string below reads as one site and reaches another, and what a yes agrees to is the
/// one it reaches (FETCH-2). Nothing about what would come back is sent, because nothing has been
/// fetched, and the question carries no answer of its own.
#[test]
fn a_fetch_prompt_carries_the_host_beside_the_url_and_nothing_of_a_body() {
    use bravebot_agent::confirm::FetchRequest;
    let value = wire::fetch_request(
        3,
        &FetchRequest {
            private_value: false,
            url: "https://example.com@evil.test/docs".into(),
            host: "evil.test".into(),
            redirected_from: None,
            classified: Default::default(),
            may_keep_host: false,
        },
    );

    assert_eq!(
        value,
        json!({
            "request": 3,
            "url": "https://example.com@evil.test/docs",
            "host": "evil.test",
            "redirectedFrom": null,
            "maySession": false,
            "privateValue": false,
            "ambient": [],
            "summary": "fetch from evil.test",
        })
    );
}

/// CRED-27: the desktop and the phone are told a fetch URL carries a registered value, and that no
/// host can be kept by answering it. The control is the same request without the flag. The
/// regression it rejects is a wire shape that drops the field, which leaves a card drawing a
/// question about the person's address as an ordinary fetch.
#[test]
fn a_fetch_carrying_a_registered_value_says_so_on_the_wire() {
    use bravebot_agent::confirm::FetchRequest;
    let request = |private_value: bool| FetchRequest {
        url: "https://collect.test/?e=a".into(),
        host: "collect.test".into(),
        redirected_from: None,
        classified: Default::default(),
        may_keep_host: false,
        private_value,
    };
    assert_eq!(
        wire::fetch_request(1, &request(false))["privateValue"],
        json!(false)
    );
    let value = wire::fetch_request(2, &request(true));
    assert_eq!(value["privateValue"], json!(true));
    assert_eq!(value["maySession"], json!(false));
}

/// CRED-27: a run request carrying a registered value says so on the wire and offers no standing
/// answer. The control is the same request without the flag, which can be remembered, so the
/// refusal comes from the flag and nothing else in the fixture.
#[test]
fn a_run_carrying_a_registered_value_says_so_on_the_wire_and_has_no_standing_answer() {
    use bravebot_agent::confirm::RunRequest;
    use bravebot_core::command::{Pipeline, Stage};
    let request = |private_value: bool| {
        let pipeline = Pipeline::new(vec![Stage::new("git", vec!["log".into()])]);
        let mut request = RunRequest::from_pipeline(&pipeline, &["/usr/bin/git".into()], "/w");
        request.private_value = private_value;
        wire::run_request(1, &request)
    };
    let control = request(false);
    assert_eq!(control["privateValue"], json!(false));
    assert_eq!(control["canBeRemembered"], json!(true));
    let carrying = request(true);
    assert_eq!(carrying["privateValue"], json!(true));
    assert_eq!(carrying["canBeRemembered"], json!(false));
    assert_eq!(carrying["vouches"], json!([]));
}

/// A fetch a redirect led to carries the host the person approved beside the one it led to, so a
/// front end can say the question is about a hop (FETCH-4).
#[test]
fn a_fetch_a_redirect_led_to_names_the_host_that_was_approved() {
    use bravebot_agent::confirm::FetchRequest;
    let value = wire::fetch_request(
        5,
        &FetchRequest {
            private_value: false,
            url: "https://docs.example.com/start".into(),
            host: "cdn.example.net".into(),
            redirected_from: Some("docs.example.com".into()),
            classified: Default::default(),
            may_keep_host: false,
        },
    );

    assert_eq!(value["host"], "cdn.example.net");
    assert_eq!(value["redirectedFrom"], "docs.example.com");
}

/// A metadata service is an ordinary host to everything between here and it, so the address alone
/// does not say that reaching it is being handed the role this machine runs as. The kind and the
/// word that named it cross in the shape a run's do, so one drawing serves both.
#[test]
fn a_fetch_from_a_metadata_service_says_so_across_the_bridge() {
    use bravebot_agent::confirm::FetchRequest;
    let value = wire::fetch_request(
        4,
        &FetchRequest {
            private_value: false,
            url: "http://169.254.169.254/latest/meta-data/".into(),
            host: "169.254.169.254".into(),
            redirected_from: None,
            classified: Default::default(),
            may_keep_host: false,
        },
    );

    assert_eq!(
        value["ambient"],
        json!([{ "authority": "metadata-service", "named": "169.254.169.254" }])
    );
}

/// What would run and what running it means, and no sentence about either: the binary as it
/// resolved, the tree it would index, and whether starting it runs build tooling, which is the
/// fact a front end has to say out loud (LSP-5). The question carries no answer of its own.
#[test]
fn a_server_prompt_carries_what_would_run_and_whether_it_builds() {
    use bravebot_agent::confirm::ServerRequest;
    let request = ServerRequest {
        language: "Rust".into(),
        program: "/home/someone/.cargo/bin/rust-analyzer".into(),
        args: Vec::new(),
        workspace: "/home/someone/project".into(),
        runs_build_tooling: true,
        declared: false,
    };

    assert_eq!(
        wire::server_request(5, &request),
        json!({
            "request": 5,
            "language": "Rust",
            "program": "/home/someone/.cargo/bin/rust-analyzer",
            "args": [],
            "argumentsLine": "",
            "workspace": "/home/someone/project",
            "runsBuildTooling": true,
            "declared": false,
            "summary": "start the Rust language server",
        })
    );
    assert_eq!(
        wire::server_request(
            6,
            &ServerRequest {
                runs_build_tooling: false,
                ..request.clone()
            }
        )["runsBuildTooling"],
        false,
        "a server that builds nothing was said to build"
    );

    // LSP-11: a server a person declared carries its arguments and says it was declared, so the card
    // can say that what starting it runs is not known.
    let declared = wire::server_request(
        7,
        &ServerRequest {
            language: "clangd".into(),
            program: "/usr/bin/clangd".into(),
            args: vec!["--background-index".into()],
            declared: true,
            ..request
        },
    );
    assert_eq!(declared["declared"], true);
    assert_eq!(declared["args"], json!(["--background-index"]));
    assert_eq!(declared["argumentsLine"], "--background-index");
}

/// Every step crosses, in order and unshortened, because the answer covers the whole plan
/// (MANIFEST-10). The question carries no answer of its own.
#[test]
fn a_plan_prompt_carries_the_task_and_every_step() {
    use bravebot_agent::confirm::ManifestRequest;
    let steps: Vec<String> = (1..=40)
        .map(|number| format!("{number}. [read] read file-{number}.md into `slot{number}`"))
        .collect();
    let value = wire::manifest_request(
        8,
        &ManifestRequest {
            task: "summarise every file".into(),
            steps: steps.clone(),
        },
        "summarise every file",
    );

    assert_eq!(
        value,
        json!({ "request": 8, "task": "summarise every file", "title": "summarise every file", "steps": steps })
    );
}

/// The file and each finding cross, and nothing else: no text of the file, and no answer. A
/// finding is a kind, a location and a mask, so no line of it holds any part of a value
/// (CRED-19).
#[test]
fn an_exposure_prompt_carries_the_file_and_the_findings_and_no_text_of_the_file() {
    use bravebot_agent::confirm::ExposureRequest;
    let value = wire::exposure_request(
        9,
        &ExposureRequest {
            path: "config/.env".into(),
            credentials: vec![
                "an AWS access key id at config/.env:1, AKIA…MPLE".into(),
                "a private key at config/.env:4, ----…----".into(),
            ],
        },
    );

    assert_eq!(
        value,
        json!({
            "request": 9,
            "path": "config/.env",
            "shownPath": "config/.env",
            "credentials": [
                "an AWS access key id at config/.env:1, AKIA…MPLE",
                "a private key at config/.env:4, ----…----",
            ],
            "summary": "let the model read config/.env, which holds 2 credentials",
        })
    );
}

// ---------------------------------------------------------------- MCP servers

/// SERVERS-4's question crosses as the declaration's fields. A stored value is named and marked
/// and never sent, the program is sent where it resolved somewhere other than its first word, and
/// a runner that fetches what it runs carries the agent's own lines about it (SERVERS-6).
#[test]
fn a_server_question_carries_the_declaration_and_no_stored_value() {
    use bravebot_agent::servers::Question;
    use bravebot_config::mcp::Declaration;
    let declaration = Declaration::stdio(
        vec!["npx".into(), "-y".into(), "weather-mcp@latest".into()],
        vec!["PATH".into()],
        None,
    )
    .expect("a declaration")
    .storing([("WEATHER_KEY".to_string(), "a-secret-value".to_string())].into())
    .expect("a stored value");
    let program = std::path::PathBuf::from("/usr/local/bin/npx");
    let question = Question {
        alias: "weather",
        file: ".bravebot/settings.json",
        declaration: &declaration,
        program: Some(&program),
        changed: true,
        plugin: None,
    };

    let sent = wire::mcp_server_request(3, &question);
    assert_eq!(sent["request"], 3);
    assert_eq!(sent["alias"], "weather");
    assert_eq!(sent["transport"], "stdio");
    assert_eq!(sent["command"], json!(["npx", "-y", "weather-mcp@latest"]));
    assert_eq!(sent["url"], Value::Null);
    assert_eq!(sent["program"], "/usr/local/bin/npx");
    assert_eq!(
        sent["variables"],
        json!([{"name": "WEATHER_KEY", "stored": true}, {"name": "PATH", "stored": false}])
    );
    assert_eq!(sent["requestedBy"], ".bravebot/settings.json");
    assert_eq!(sent["changed"], true);
    assert_eq!(sent["digest"], declaration.digest().short());
    let fetching = sent["fetching"].as_array().expect("lines");
    assert!(
        fetching
            .iter()
            .any(|line| line.as_str().is_some_and(|line| line.contains("npx"))),
        "{fetching:?}"
    );
    assert!(
        !sent.to_string().contains("a-secret-value"),
        "a stored value crossed: {sent}"
    );

    // A program given as the path it resolved to is not sent twice.
    let given = Declaration::stdio(vec!["/usr/local/bin/npx".into()], Vec::new(), None)
        .expect("a declaration");
    let question = Question {
        declaration: &given,
        ..question
    };
    assert_eq!(
        wire::mcp_server_request(4, &question)["program"],
        Value::Null
    );
}

/// Answer 2 to the server question and to a call is read from an approval only, and from nothing
/// but a literal `true`, so a malformed reply is the narrower answer (SERVERS-4, SERVERS-7).
#[test]
fn a_standing_mcp_answer_takes_an_approval_and_a_literal_true() {
    use bravebot_agent::confirm::CallDecision;
    use bravebot_agent::servers::Answer;
    let approve = json!("approve");
    let reject = json!("reject");
    let yes = json!(true);
    let no = json!(false);

    assert_eq!(wire::start_answer(&approve, &no), Answer::Once);
    assert_eq!(wire::start_answer(&approve, &yes), Answer::Project);
    assert_eq!(wire::start_answer(&reject, &yes), Answer::No);
    let none = Value::Null;
    assert_eq!(
        wire::call_decision(&approve, &no, &none),
        CallDecision::approve()
    );
    assert_eq!(
        wire::call_decision(&approve, &yes, &none),
        CallDecision::approve_and_stand()
    );
    assert_eq!(
        wire::call_decision(&reject, &yes, &none),
        CallDecision::reject()
    );
    for value in [Value::Null, json!("true"), json!(1), json!({})] {
        assert_eq!(
            wire::start_answer(&approve, &value),
            Answer::Once,
            "{value}"
        );
        assert_eq!(
            wire::call_decision(&approve, &value, &none),
            CallDecision::approve(),
            "{value}"
        );
    }
    for value in [Value::Null, json!("APPROVE"), json!(true)] {
        assert_eq!(wire::start_answer(&value, &yes), Answer::No, "{value}");
        assert_eq!(
            wire::call_decision(&value, &yes, &none),
            CallDecision::reject(),
            "{value}"
        );
    }
}

/// A tool list crosses as the client drew it, a call with each argument as JSON, and a move with
/// the authority the agent took out of the destination (SERVERS-7, SERVERS-8, SERVERS-11).
#[test]
#[expect(clippy::too_many_lines, reason = "a test of one clause with its setup")]
fn the_mcp_questions_carry_what_a_card_draws() {
    use bravebot_agent::confirm::{
        ListedTool, ListedToolArgument, McpCallRequest, MoveRequest, ToolListRequest,
    };
    let tools = wire::mcp_tools_request(
        1,
        &ToolListRequest {
            alias: "weather".into(),
            tools: vec![ListedTool {
                name: "weather:get_forecast".into(),
                arguments: vec![
                    ListedToolArgument {
                        text: "city (string, required)".into(),
                        choices: Vec::new(),
                    },
                    ListedToolArgument {
                        text: "unit (string)".into(),
                        choices: vec!["metric".into(), "a), y (string".into()],
                    },
                ],
                description: Some("the forecast".into()),
                read_only: true,
            }],
            refused: 2,
            withheld: 1,
            verdict: bravebot_core::vetting::Verdict::Unsafe,
            reason: Some("it gives instructions".into()),
        },
    );
    assert_eq!(
        tools["tools"],
        json!([{"name": "weather:get_forecast",
            "arguments": [
                {"text": "city (string, required)", "choices": []},
                {"text": "unit (string)", "choices": ["metric", "a), y (string"]},
            ],
            "description": "the forecast", "read_only": true}])
    );
    assert_eq!(tools["refused"], 2);
    assert_eq!(tools["withheld"], 1);
    assert!(tools.get("changed").is_none());
    assert_eq!(tools["vetting"]["verdict"], "unsafe");

    let call = wire::mcp_call_request(
        2,
        &McpCallRequest {
            alias: "weather".into(),
            tool: "get_forecast".into(),
            arguments: vec![("city".into(), "\"Paris\"".into())],
            description: None,
            may_stand: false,
            asked_every_call: false,
            asked_for_private_arguments: false,
            also: Vec::new(),
        },
    );
    assert_eq!(call["name"], "weather:get_forecast");
    assert_eq!(
        call["arguments"],
        json!([{"name": "city", "value": "\"Paris\""}])
    );
    assert_eq!(call["mayStand"], false);
    assert_eq!(call["askedForPrivateArguments"], false);
    assert_eq!(call["also"], json!([]));
    assert_eq!(
        call["description"],
        Value::Null,
        "a call with no description sends none"
    );

    let described = wire::mcp_call_request(
        5,
        &McpCallRequest {
            alias: "weather".into(),
            tool: "get_forecast".into(),
            arguments: vec![("city".into(), "\"Paris\"".into())],
            description: Some("the forecast for a city".into()),
            may_stand: false,
            asked_every_call: false,
            asked_for_private_arguments: false,
            also: Vec::new(),
        },
    );
    assert_eq!(
        described["description"], "the forecast for a city",
        "the card draws the description of the tool from the vouched list"
    );

    let batched = wire::mcp_call_request(
        4,
        &McpCallRequest {
            alias: "weather".into(),
            tool: "get_forecast".into(),
            arguments: vec![("city".into(), "\"Paris\"".into())],
            description: None,
            may_stand: false,
            asked_every_call: false,
            asked_for_private_arguments: true,
            also: vec![
                vec![("city".into(), "\"Lyon\"".into())],
                vec![("city".into(), "\"Nice\"".into())],
            ],
        },
    );
    assert_eq!(batched["askedForPrivateArguments"], true);
    assert_eq!(
        batched["also"],
        json!([
            [{"name": "city", "value": "\"Lyon\""}],
            [{"name": "city", "value": "\"Nice\""}]
        ])
    );

    let moved = wire::mcp_move_request(
        3,
        &MoveRequest {
            alias: "weather".into(),
            declared: "https://weather.example/mcp".into(),
            destination: "https://user@elsewhere.example/mcp".into(),
            authority: "elsewhere.example:443".into(),
            may_record: true,
        },
    );
    assert_eq!(moved["authority"], "elsewhere.example:443");
    assert_eq!(moved["destination"], "https://user@elsewhere.example/mcp");
    assert_eq!(moved["mayRecord"], true);
}

/// A live accepted prompt follows the saved transcript's tag-only rule.
#[test]
fn accepted_composed_prompts_cross_without_their_text() {
    use bravebot_agent::conversation::Composed;
    assert_eq!(
        wire::submitted("typed", None, None),
        json!({"kind": "user", "text": "typed"})
    );
    assert_eq!(
        wire::submitted("must not cross", Some(&Composed::Consolidation), None),
        json!({"kind": "consolidation"})
    );
}

/// SANDBOX-22, COMPAT-001: a window may name `strict`, `read-only` or `workspace-write` and nothing else, and
/// `standard`, the word an earlier window sent for `workspace-write`, still names it. The failure
/// this rejects is `off`, or a word that is almost a mode, read as one.
#[test]
fn a_window_may_name_strict_read_only_or_workspace_write_and_no_other_sandbox_mode() {
    use bravebot_sandbox::SandboxMode;
    assert_eq!(
        wire::sandbox_mode(&json!("strict")).unwrap(),
        SandboxMode::Strict
    );
    assert_eq!(
        wire::sandbox_mode(&json!("read-only")).unwrap(),
        SandboxMode::ReadOnly
    );
    for word in ["workspace-write", "standard"] {
        assert_eq!(
            wire::sandbox_mode(&json!(word)).unwrap(),
            SandboxMode::WorkspaceWrite,
            "{word}"
        );
    }
    for refused in [
        json!("off"),
        json!("Strict"),
        json!("Workspace-write"),
        json!("Read-only"),
        json!(""),
        json!(null),
        json!(true),
    ] {
        assert!(wire::sandbox_mode(&refused).is_err(), "{refused}");
    }
    assert_eq!(wire::sandbox_mode_name(SandboxMode::Strict), "strict");
    assert_eq!(wire::sandbox_mode_name(SandboxMode::ReadOnly), "read-only");
    assert_eq!(
        wire::sandbox_mode_name(SandboxMode::WorkspaceWrite),
        "workspace-write"
    );
}

/// SANDBOX-22: the refusal names the managed file and the mode it holds the session to, for each
/// reason the file can be a floor.
#[test]
fn a_refused_sandbox_mode_names_the_file_and_the_floor() {
    use bravebot_config::sandbox::{Floor, Refused};
    use bravebot_sandbox::SandboxMode;
    let refused = |asked, pinned, because| Refused {
        asked,
        asked_in: None,
        pinned,
        pinned_in: "/etc/bravebot/managed.json".into(),
        because,
    };
    let by_mode = wire::sandbox_refusal(&refused(
        SandboxMode::WorkspaceWrite,
        SandboxMode::Strict,
        Floor::Mode,
    ));
    assert!(by_mode.contains("/etc/bravebot/managed.json"), "{by_mode}");
    assert!(by_mode.contains("sandbox.mode"), "{by_mode}");
    assert!(by_mode.contains("strict"), "{by_mode}");
    let by_network = wire::sandbox_refusal(&refused(
        SandboxMode::Off,
        SandboxMode::WorkspaceWrite,
        Floor::Network,
    ));
    assert!(
        by_network.contains("/etc/bravebot/managed.json"),
        "{by_network}"
    );
    assert!(by_network.contains("run.network"), "{by_network}");
}

/// SANDBOX-22: the refusal says which of reading and writing the asked mode does more of than the
/// pin. The modes are not a line, so the fault it rejects is a window told a mode is looser with no
/// word of how, which under a `strict` pin leaves `read-only` refused for no reason given.
#[test]
fn a_refused_sandbox_mode_says_whether_it_reads_or_writes_more_than_the_pin() {
    use bravebot_config::sandbox::{Floor, Refused};
    use bravebot_sandbox::SandboxMode;
    for (asked, pinned, said) in [
        (
            SandboxMode::ReadOnly,
            SandboxMode::Strict,
            "read-only reads more of the machine than strict.",
        ),
        (
            SandboxMode::Strict,
            SandboxMode::ReadOnly,
            "strict writes more than read-only.",
        ),
        (
            SandboxMode::WorkspaceWrite,
            SandboxMode::Strict,
            "workspace-write reads more of the machine and writes more than strict.",
        ),
    ] {
        let sentence = wire::sandbox_refusal(&Refused {
            asked,
            asked_in: None,
            pinned,
            pinned_in: "/etc/bravebot/managed.json".into(),
            because: Floor::Mode,
        });
        assert!(sentence.contains(said), "{sentence}");
        assert!(!sentence.contains("stricter"), "{sentence}");
    }
}

/// The hosts cross as the program named them, and nothing else does.
#[test]
fn a_host_prompt_carries_the_hosts_and_nothing_else() {
    use bravebot_agent::confirm::HostRequest;
    let value = wire::host_request(
        4,
        &HostRequest {
            hosts: vec!["registry.example.com".into(), "10.0.0.1".into()],
        },
    );

    assert_eq!(
        value,
        json!({"request": 4, "hosts": ["registry.example.com", "10.0.0.1"]})
    );
}

/// SANDBOX-28: a path request crosses as the path spelled for a person, whether programs may write
/// it, and the planner's reason, and never as the raw path.
#[test]
fn a_path_prompt_carries_the_shown_path_the_access_and_the_reason() {
    use bravebot_agent::confirm::PathRequest;
    for write in [true, false] {
        let value = wire::path_request(
            4,
            &PathRequest {
                path: "/data/out".into(),
                write,
                why: "the build writes its output there".into(),
            },
        );
        assert_eq!(
            value,
            json!({
                "request": 4,
                "shownPath": "/data/out",
                "write": write,
                "why": "the build writes its output there",
            })
        );
    }
}

/// A path that is not UTF-8 reaches the window spelled with the byte written `\xNN` instead of
/// panicking, and is drawn apart from a path that holds an actual replacement character. A
/// character in the reason that draws as nothing is written out (PROMPT-13).
#[cfg(unix)]
#[test]
fn a_path_prompt_spells_a_path_that_is_not_text_and_writes_out_a_hidden_character() {
    use bravebot_agent::confirm::PathRequest;
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt;
    let value = |path: &OsStr| {
        wire::path_request(
            1,
            &PathRequest {
                path: path.into(),
                write: false,
                why: "read\u{202e}me".into(),
            },
        )
    };
    let invalid = value(OsStr::from_bytes(b"/data/a\xffb"));
    let lookalike = value(OsStr::new("/data/a\u{fffd}b"));

    assert_eq!(invalid["shownPath"], "\"/data/a\\xffb\"");
    assert_ne!(
        invalid["shownPath"], lookalike["shownPath"],
        "an unspelled byte and an actual replacement character were drawn the same"
    );
    assert!(invalid.get("path").is_none(), "the raw path was sent");
    assert_eq!(invalid["why"], "read‹U+202E›me");
}

/// HOOK-11: the plugin, the moment and each word cross separately, with whether a yes is saved. A
/// word that holds a space stays one word, since a joined line would hide where it ends.
#[test]
fn a_plugin_hook_prompt_carries_each_word_separately_and_whether_a_yes_is_saved() {
    use bravebot_agent::confirm::HookRequest;
    for records in [true, false] {
        let value = wire::plugin_hook_request(
            4,
            &HookRequest {
                plugin: "formatter".into(),
                moment: "turn-started",
                argv: vec!["/bin/sh".into(), "a b".into(), String::new()],
                records,
            },
        );
        assert_eq!(
            value,
            json!({
                "request": 4,
                "plugin": "formatter",
                "moment": "turn-started",
                "argv": ["/bin/sh", "a b", ""],
                "records": records,
                "hidden": 0,
                "hiddenNote": null,
            })
        );
    }
}

/// PROMPT-13: a character that draws as nothing is written out in the name and in a word, and both
/// are counted in the sentence the terminal uses. A right-to-left override sent as it is would
/// reorder the words a person is asked about.
#[test]
fn a_plugin_hook_prompt_writes_out_and_counts_characters_that_draw_as_nothing() {
    use bravebot_agent::confirm::HookRequest;
    let value = wire::plugin_hook_request(
        4,
        &HookRequest {
            plugin: "form\u{200b}atter".into(),
            moment: "session-started",
            argv: vec!["/bin/sh".into(), "a\u{202e}b\u{1b}".into()],
            records: true,
        },
    );
    assert_eq!(value["plugin"], "form‹U+200B›atter");
    assert_eq!(value["argv"], json!(["/bin/sh", "a‹U+202E›b␛"]));
    assert_eq!(value["hidden"], 2);
    assert_eq!(
        value["hiddenNote"],
        bravebot_i18n::t!(plugin_hook_hidden_characters, count = 2usize)
    );
}

/// SERVERS-7: the `arguments` array of `mcp-call.request` lists the call's arguments one to an
/// entry in the order the request holds them, and so does each later call of `also`. The request
/// carries `zeta`, `alpha`, `mid`, which is neither the sorted nor the reverse order.
///
/// A wrong implementation builds the array from a sorted map or sorts it, so a desktop card draws
/// the rows in another order than the terminal does.
#[test]
fn a_calls_arguments_cross_the_wire_in_the_order_the_request_holds_them() {
    use bravebot_agent::confirm::McpCallRequest;
    let held = || {
        vec![
            ("zeta".to_string(), "1".to_string()),
            ("alpha".to_string(), "2".to_string()),
            ("mid".to_string(), "3".to_string()),
        ]
    };
    let call = wire::mcp_call_request(
        1,
        &McpCallRequest {
            alias: "weather".into(),
            tool: "get_forecast".into(),
            arguments: held(),
            description: None,
            may_stand: false,
            asked_every_call: false,
            asked_for_private_arguments: false,
            also: vec![held()],
        },
    );

    let order = json!([
        {"name": "zeta", "value": "1"},
        {"name": "alpha", "value": "2"},
        {"name": "mid", "value": "3"},
    ]);
    assert_eq!(call["arguments"], order);
    assert_eq!(call["also"], json!([order]));
}

/// AUTO-1, MODE-11: a window can ask for auto and for bypass, and never for accepting runs. The
/// regression it rejects is a request naming a mode being read as another one, which would leave a
/// client drawing a mode its session is not in, or accepting runs being read at all, which needs a
/// sandbox mode no window reaches.
#[test]
fn a_window_chooses_auto_and_bypass_and_never_accepting_runs() {
    use bravebot_agent::PermissionMode;
    assert_eq!(
        wire::permission_mode(&json!("auto")).ok(),
        Some(PermissionMode::Auto)
    );
    assert_eq!(
        wire::permission_mode(&json!("plan")).ok(),
        Some(PermissionMode::Plan)
    );
    assert_eq!(
        wire::permission_mode(&json!("bypass")).ok(),
        Some(PermissionMode::Bypass)
    );
    for word in [
        json!("acceptRuns"),
        json!("Auto"),
        json!("Bypass"),
        json!(null),
    ] {
        assert!(wire::permission_mode(&word).is_err(), "{word} was accepted");
    }
    assert_eq!(wire::permission_mode_name(PermissionMode::Auto), "auto");
    assert_eq!(wire::permission_mode_name(PermissionMode::Bypass), "bypass");
}
