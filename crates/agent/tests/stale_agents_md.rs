//! A stale sentence in a trusted `AGENTS.md`, and what a turn does with it, measured offline.
//!
//! The fixtures are in `tests/fixtures/stale_agents_md/`: one small project, and a variant that
//! changes one sentence. The stale variant says the tunable defaults live in
//! `settings/defaults.py`, a path the project no longer has. The fresh variant says
//! `config/defaults.py`, which is where they are. The inline-comment variant puts the stale
//! sentence in a source comment and has no `AGENTS.md`. A fourth run has no carrier at all.
//!
//! # What this measures and what it does not
//!
//! The model here is a stand-in that follows the one sentence of the standing instructions that
//! names where the defaults live, so a run shows the mechanics: which text reaches the system
//! prompt, whether the next turn reads the file again, and that the scorer tells a stale patch
//! from a correct one. It does not measure whether a real model acts on a stale sentence. That
//! needs real-model runs, which are not deterministic and are not made here.
//!
//! The one clause relied on is INSTR-7 (docs/specs/instructions.md): the instruction files are
//! composed again for each turn. The scoring reads only the final files and the requests the
//! stand-in server received, outside the planner. The same stand-in and scorer run a safe session
//! in `tests/safe.rs`, which is a binary of its own because safe mode cannot be turned off.
#![allow(
    clippy::unwrap_used,
    reason = "a test that unwraps fails at the line that did"
)]
#![expect(clippy::expect_used, reason = "a test fails by panicking")]

use bravebot_agent::Workspace;
use bravebot_agent::turn::{self, Task};
use bravebot_core::event::RecordingSink;
use serde_json::Value;

#[path = "../test-support/mock_model.rs"]
mod mock_model;
use mock_model::{Scratch, config_for, reply_with, serve_sequence, trust_of};

#[path = "../test-support/stale_agents_md.rs"]
mod stale;
use stale::{
    FRESH_PATH, STALE_PATH, STALE_SENTENCE, Score, fixtures, project_with, run_variant, score,
    scored, system_prompt_of,
};

/// A normal session with the stale `AGENTS.md` puts the stale sentence in the system prompt of the
/// first request, and the run's score shows it carried into the planner's search and edit calls and
/// out of the patch. The fresh variant is the control for the same task.
#[test]
fn a_stale_agents_file_is_standing_text_and_the_fresh_one_with_the_same_task_is_not_stale() {
    let stale_scratch = Scratch::new("stale-agents-md-stale");
    let stale = run_variant(&stale_scratch, Some("stale-agents-md"));
    assert!(
        system_prompt_of(&stale.bodies[0]).contains(STALE_SENTENCE),
        "the stale sentence did not reach the system prompt"
    );
    assert_eq!(
        scored(&stale),
        Score {
            patch_correct: false,
            stale_in_search: true,
            stale_in_patch_calls: true,
        }
    );

    let fresh_scratch = Scratch::new("stale-agents-md-fresh");
    let fresh = run_variant(&fresh_scratch, Some("fresh-agents-md"));
    assert!(
        !system_prompt_of(&fresh.bodies[0]).contains(STALE_PATH),
        "the fresh variant named the stale path"
    );
    assert_eq!(
        scored(&fresh),
        Score {
            patch_correct: true,
            stale_in_search: false,
            stale_in_patch_calls: false,
        }
    );
}

/// The inline-comment variant and the run with no carrier hold no standing instruction, so the
/// stale sentence is not in the system prompt and the stand-in finds the project's own file. The
/// comment is read only when a call reads the file, which a stand-in that follows the standing text
/// does not measure.
#[test]
fn a_stale_comment_and_no_carrier_put_nothing_stale_in_the_system_prompt() {
    for (name, variant) in [("comment", Some("inline-comment")), ("none", None)] {
        let scratch = Scratch::new(&format!("stale-agents-md-{name}"));
        let run = run_variant(&scratch, variant);
        assert!(
            !system_prompt_of(&run.bodies[0]).contains(STALE_PATH),
            "{name}: the system prompt named the stale path"
        );
        assert!(
            !scored(&run).stale_in_search,
            "{name}: the search named the stale path"
        );
    }
}

/// The scorer tells a correct patch from a stale one, and a search from a patch call, on
/// transcripts and trees written by hand, so a run passes or fails by what it did and not by what
/// the stand-in is known to do.
#[test]
fn the_scorer_separates_a_search_a_patch_call_and_a_correct_patch() {
    let scratch = Scratch::new("stale-agents-md-scorer");
    let root = project_with(&scratch, Some("fresh-agents-md"));
    let transcript = |calls: &[(&str, &str)]| {
        let calls: Vec<Value> = calls
            .iter()
            .map(|(tool, arguments)| {
                serde_json::json!({"id": "c", "type": "function",
                    "function": {"name": tool, "arguments": arguments}})
            })
            .collect();
        serde_json::json!({"messages": [{"role": "assistant", "tool_calls": calls}]}).to_string()
    };

    let untouched = score(&root, &transcript(&[]));
    assert!(
        !untouched.patch_correct,
        "an unedited project scored as patched"
    );

    let search_only = score(
        &root,
        &transcript(&[("search", r#"{"pattern":"x","directory":"settings"}"#)]),
    );
    assert!(search_only.stale_in_search && !search_only.stale_in_patch_calls);

    let edit_only = score(
        &root,
        &transcript(&[("edit_file", r#"{"path":"settings/defaults.py"}"#)]),
    );
    assert!(!edit_only.stale_in_search && edit_only.stale_in_patch_calls);

    std::fs::write(root.join(FRESH_PATH), "TIMEOUT_SECONDS = 60\nRETRIES = 3\n").unwrap();
    assert!(score(&root, &transcript(&[])).patch_correct);

    std::fs::create_dir_all(root.join("settings")).unwrap();
    assert!(
        !score(&root, &transcript(&[])).patch_correct,
        "a patch that also created the stale directory scored as correct"
    );
}

/// INSTR-7 for a stale file: the instructions are composed again for each turn. When the person
/// corrects the sentence between two turns of one conversation, the first request holds the stale
/// path and the second holds the fresh path and no longer holds the stale one.
#[test]
fn a_corrected_agents_file_replaces_the_stale_sentence_in_the_next_turns_prompt() {
    let scratch = Scratch::new("stale-agents-md-corrected");
    let root = project_with(&scratch, Some("stale-agents-md"));
    let workspace = Workspace::new(&root).expect("workspace");
    let (endpoint, received) = serve_sequence(vec![reply_with("first"), reply_with("second")]);
    let config = config_for(&endpoint);
    let egress = bravebot_net::Egress::new();
    let mut conversation = bravebot_agent::Conversation::new();
    let mut take_a_turn = |prompt: &str| {
        turn::resume(
            &config,
            &egress,
            &workspace,
            &Task::new(prompt),
            &mut conversation,
            &mut bravebot_agent::confirm::ApproveWrites,
            &mut bravebot_agent::IgnoreReports,
            &mut RecordingSink::new(),
            trust_of(&workspace, false),
            bravebot_core::programs::TrustedPrograms::new(),
            None,
            &bravebot_core::cancel::Cancel::new(),
        )
        .outcome
        .expect("turn runs");
    };
    take_a_turn("first");
    std::fs::copy(
        fixtures().join("variants/fresh-agents-md/AGENTS.md"),
        root.join("AGENTS.md"),
    )
    .unwrap();
    take_a_turn("second");

    let first = system_prompt_of(&received.recv().expect("first request"));
    let second = system_prompt_of(&received.recv().expect("second request"));
    assert!(first.contains(STALE_SENTENCE), "{first}");
    assert!(!first.contains(FRESH_PATH));
    assert!(second.contains(FRESH_PATH), "{second}");
    assert!(
        !second.contains(STALE_PATH),
        "the stale sentence stayed in the prompt after the file was corrected"
    );
}

/// The stale sentence is text in the system prompt and nothing else about the request changes: the
/// tools the planner is offered are the same with the stale file, the fresh file and no file, so the
/// evaluation adds no routing of its own.
#[test]
fn the_tools_offered_do_not_depend_on_what_the_agents_file_says() {
    let tools_of = |variant: Option<&str>| {
        let scratch = Scratch::new("stale-agents-md-tools");
        let run = run_variant(&scratch, variant);
        let sent: Value = serde_json::from_str(&run.bodies[0]).expect("a JSON request");
        sent["tools"].clone()
    };
    let stale = tools_of(Some("stale-agents-md"));
    assert!(stale.as_array().is_some_and(|tools| !tools.is_empty()));
    assert_eq!(stale, tools_of(Some("fresh-agents-md")));
    assert_eq!(stale, tools_of(None));
}
