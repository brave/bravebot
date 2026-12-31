//! A safe session reads no `AGENTS.md` and no skills directory below the project root (INSTR-14).
//!
//! # Why a binary of its own
//!
//! Engaging safe mode is a one-way door for the life of a process, so these cannot share a binary
//! with the tests that assert the ordinary behaviour. The fixtures are the ones
//! `tests/preamble.rs` and `tests/skills.rs` show are read in an ordinary session.
#![allow(
    clippy::unwrap_used,
    reason = "a test that unwraps fails at the line that did"
)]

use bravebot_agent::preamble;
use bravebot_agent::skills::{self, Catalogue};
use bravebot_agent::workspace::Workspace;
use bravebot_config::Attribution;
use bravebot_core::capability::{Capability, CapabilitySet};
use bravebot_core::event::RecordingSink;
use bravebot_core::policy::{Policy, ReleasePlan, Routing};
use bravebot_core::trust::TrustStore;

#[path = "../test-support/mock_model.rs"]
mod mock_model;
use mock_model::Scratch;

#[path = "../test-support/stale_agents_md.rs"]
mod stale;
use stale::{FRESH_PATH, STALE_PATH, STALE_SENTENCE, Score, fixtures, run_variant, scored};

fn policy(sink: &mut RecordingSink) -> Policy<'_, RecordingSink> {
    let mut routing = Routing::new();
    routing.insert_trusted("task", "do the work");
    let mut store = TrustStore::new("/work");
    store.trust(".");
    Policy::begin(
        routing,
        ReleasePlan::new(),
        CapabilitySet::from_iter([Capability::FileRead, Capability::FileWrite]),
        sink,
    )
    .expect("policy")
    .with_trust(store)
}

/// A project whose `pkg` holds an `AGENTS.md` and a skill, after the session worked in `pkg`.
fn worked_in_a_package(name: &str) -> Workspace {
    bravebot_core::safe::engage();
    let project =
        std::env::temp_dir().join(format!("bravebot-agent-safe-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&project);
    let skill = project.join("pkg/.bravebot/skills/only");
    std::fs::create_dir_all(&skill).unwrap();
    std::fs::write(project.join("pkg/AGENTS.md"), "PKG-RULES").unwrap();
    std::fs::write(
        skill.join("SKILL.md"),
        "---\nname: only\ndescription: a package skill\n---\n\nPKG-BODY",
    )
    .unwrap();
    let workspace = Workspace::new(&project).expect("workspace");
    workspace.record_touch("pkg/src/lib.rs");
    workspace
}

/// A safe session offers no skill from a directory it worked in.
#[test]
fn a_safe_session_offers_no_nested_skill() {
    let workspace = worked_in_a_package("skill");
    let mut sink = RecordingSink::new();
    let mut policy = policy(&mut sink);

    let (catalogue, _) = skills::discover(&mut policy, &workspace, None);

    assert!(
        catalogue
            .iter()
            .all(|skill| skill.origin == "built-in" && skill.name != "only"),
        "a safe session offered a nested skill"
    );
}

/// A safe session reads no `AGENTS.md` from a directory it worked in. What the command line named
/// still reaches the prompt, which shows the prompt was composed and only the file was left out.
#[test]
fn a_safe_session_reads_no_nested_agents_file() {
    let workspace = worked_in_a_package("agents");
    let mut sink = RecordingSink::new();
    let mut policy = policy(&mut sink);

    let composed = preamble::compose_in(
        &mut policy,
        &workspace,
        &workspace,
        None,
        &Catalogue::default(),
        None,
        None,
        &Attribution::default(),
        Some("COMMAND-LINE-WORDS"),
        bravebot_agent::tools::Beside::every(),
    );

    assert!(
        composed.text.contains("COMMAND-LINE-WORDS"),
        "{}",
        composed.text
    );
    assert!(
        !composed.text.contains("PKG-RULES"),
        "a safe session read a nested AGENTS.md: {}",
        composed.text
    );
}

/// A safe session reads no rule file, whether it applies to every turn or waits for a path
/// (INSTR-16). What the command line named still reaches the prompt, which shows the prompt was
/// composed and only the files were left out.
#[test]
fn a_safe_session_reads_no_rule_file() {
    bravebot_core::safe::engage();
    let project =
        std::env::temp_dir().join(format!("bravebot-agent-safe-rules-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&project);
    std::fs::create_dir_all(project.join(".bravebot/rules")).unwrap();
    std::fs::write(project.join(".bravebot/rules/always.md"), "ALWAYS-RULE").unwrap();
    std::fs::write(
        project.join(".bravebot/rules/scoped.md"),
        "---\npaths: [\"**/*.rs\"]\n---\nSCOPED-RULE",
    )
    .unwrap();
    // Beside the project and not in it, so that the person's own directory is one an ordinary
    // session reads.
    let home = std::env::temp_dir().join(format!(
        "bravebot-agent-safe-rules-home-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&home);
    std::fs::create_dir_all(home.join("rules")).unwrap();
    std::fs::write(home.join("rules/mine.md"), "HOME-RULE").unwrap();
    let workspace = Workspace::new(&project).expect("workspace");
    workspace.record_touch("src/lib.rs");
    let mut sink = RecordingSink::new();
    let mut policy = policy(&mut sink);

    let composed = preamble::compose_in(
        &mut policy,
        &workspace,
        &workspace,
        Some(&home),
        &Catalogue::default(),
        None,
        None,
        &Attribution::default(),
        Some("FROM-THE-COMMAND-LINE"),
        bravebot_agent::tools::Beside::every(),
    );

    assert!(
        composed.text.contains("FROM-THE-COMMAND-LINE"),
        "{}",
        composed.text
    );
    for read in ["ALWAYS-RULE", "SCOPED-RULE", "HOME-RULE"] {
        assert!(
            !composed.text.contains(read),
            "a safe session read {read}: {}",
            composed.text
        );
    }
}

/// A safe session reads no skill from a shared directory the person named, as it reads none from
/// `~/.bravebot/skills` (INSTR-17, INSTR-14). The failure this rejects is a shared root visited
/// ahead of the safe-mode return.
#[test]
fn a_safe_session_reads_no_named_shared_skill_directory() {
    bravebot_core::safe::engage();
    let base =
        std::env::temp_dir().join(format!("bravebot-agent-safe-shared-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let profile = base.join("home");
    let skill = profile.join(".agents/skills/shared");
    std::fs::create_dir_all(&skill).unwrap();
    std::fs::write(
        skill.join("SKILL.md"),
        "---\nname: shared\ndescription: kept for another agent\n---\n\nSHARED-BODY",
    )
    .unwrap();
    let project = base.join("work");
    std::fs::create_dir_all(&project).unwrap();
    let workspace = Workspace::new(&project)
        .expect("workspace")
        .with_home(Some(profile))
        .with_shared_skill_directories(&["~/.agents/skills".to_string()]);
    let mut sink = RecordingSink::new();
    let mut policy = policy(&mut sink);

    let (catalogue, _) = skills::discover(&mut policy, &workspace, None);

    assert!(
        catalogue.iter().all(|skill| skill.origin == "built-in"),
        "a safe session offered a skill from a shared directory"
    );
    let _ = std::fs::remove_dir_all(&base);
}

/// INSTR-18: a safe session puts no question about a shared skill directory, since a yes would read
/// nothing. Rejects asking first and discarding the answer.
#[expect(
    clippy::expect_used,
    clippy::let_underscore_must_use,
    reason = "a test fails by panicking and ignores cleanup"
)]
#[test]
fn a_safe_session_asks_nothing_about_a_shared_skill_directory() {
    bravebot_core::safe::engage();
    let base = std::env::temp_dir().join(format!(
        "bravebot-agent-safe-shared-ask-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&base);
    let profile = base.join("home");
    std::fs::create_dir_all(profile.join(".agents/skills")).unwrap();
    let project = base.join("work");
    std::fs::create_dir_all(&project).unwrap();
    let workspace = Workspace::new(&project)
        .expect("workspace")
        .with_home(Some(profile.clone()))
        .with_shared_skills(None, Some(&profile.join(".bravebot")));

    let asked = bravebot_agent::opening::shared_skills_to_ask(
        bravebot_agent::opening::Whence::Asked,
        &workspace,
    );

    assert!(asked.is_empty(), "a safe session asked about {asked:?}");
    let _ = std::fs::remove_dir_all(&base);
}

/// A safe session reads no definition file, whether the person's, the project's or an installed
/// plugin's, and keeps the entry of `--agents` the command line named (CLI-22, ADDRESS-16).
#[test]
fn a_safe_session_keeps_only_the_definitions_of_the_command_line() {
    bravebot_core::safe::engage();
    let base = std::env::temp_dir().join(format!(
        "bravebot-agent-safe-definitions-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&base);
    let project = base.join("work");
    let home = base.join("state");
    let plugin = base.join("source/demo");
    for (at, name) in [
        (home.join("agents"), "from-home"),
        (project.join(".bravebot/agents"), "from-project"),
        (plugin.join("agents"), "from-plugin"),
    ] {
        std::fs::create_dir_all(&at).unwrap();
        std::fs::write(
            at.join(format!("{name}.md")),
            format!("---\nname: {name}\ndescription: d\nkind: reader\n---\n\nbody"),
        )
        .unwrap();
    }
    std::fs::write(
        plugin.join("plugin.toml"),
        "name = \"demo\"\nversion = \"1.0.0\"\ndescription = \"d\"\nagents = \"agents\"\n",
    )
    .unwrap();
    bravebot_agent::plugins::install(&plugin, &home).unwrap();
    let workspace = Workspace::new(&project)
        .expect("workspace")
        .with_given_definitions(
            r#"{"from-line": {"description": "d", "kind": "reader"}}"#,
            None,
        );
    let mut sink = RecordingSink::new();
    let mut policy = policy(&mut sink);

    let (definitions, _) = bravebot_agent::agents::discover(&mut policy, &workspace, Some(&home));

    assert!(definitions.get("from-line").is_some());
    for name in ["from-home", "from-project", "from-plugin"] {
        assert!(
            definitions.get(name).is_none(),
            "a safe session discovered {name}"
        );
    }
    let _ = std::fs::remove_dir_all(&base);
}

/// The stale `AGENTS.md` evaluation of `tests/stale_agents_md.rs`, run in a safe session as a
/// broader exclusion control. The same fixture whose stale sentence reaches the system prompt of a
/// normal session (`a_stale_agents_file_is_standing_text_and_the_fresh_one_with_the_same_task_is_not_stale`)
/// does not reach it here, so the stand-in finds the project's own file and the patch is correct.
/// Safe mode also leaves out the person's rules, home instructions, nested `AGENTS.md` files and
/// skills, so this shows that no standing file carries the sentence and does not isolate the one
/// sentence the way the fresh and stale variants do.
#[test]
fn a_safe_session_carries_no_stale_sentence_from_the_projects_agents_file() {
    bravebot_core::safe::engage();
    let fixture =
        std::fs::read_to_string(fixtures().join("variants/stale-agents-md/AGENTS.md")).unwrap();
    assert!(
        fixture.contains(STALE_SENTENCE),
        "the fixture no longer holds the stale sentence: {fixture}"
    );

    let scratch = Scratch::new("safe-stale-agents-md");
    let run = run_variant(&scratch, Some("stale-agents-md"));

    let first = stale::system_prompt_of(&run.bodies[0]);
    assert!(!first.is_empty(), "the request had no system prompt");
    assert!(
        !first.contains(STALE_PATH),
        "a safe session sent the stale path: {first}"
    );
    assert_eq!(
        scored(&run),
        Score {
            patch_correct: true,
            stale_in_search: false,
            stale_in_patch_calls: false,
        }
    );
    assert!(
        std::fs::read_to_string(run.root.join(FRESH_PATH))
            .is_ok_and(|defaults| defaults.contains("TIMEOUT_SECONDS = 60")),
        "the safe run did not patch the project's own file"
    );
}

/// A safe session reads no project `AGENTS.md`, so `/memory` lists none (RECALL-11).
#[test]
fn a_safe_session_lists_no_project_rules_file() {
    bravebot_core::safe::engage();
    let project = std::env::temp_dir().join(format!(
        "bravebot-agent-safe-listing-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&project);
    std::fs::create_dir_all(&project).unwrap();
    std::fs::write(project.join("AGENTS.md"), "RULES").unwrap();
    let workspace = Workspace::new(&project).expect("workspace");
    let mut trust = TrustStore::new("/work");
    trust.trust(".");
    let listed = bravebot_agent::agents::project_rules_file(
        &workspace,
        trust,
        bravebot_core::permissions::Permissions::new(),
    );
    assert_eq!(listed, None);
}

/// A safe session reads neither `~/.bravebot/AGENTS.md` nor the person's `rules.md`, so `/memory`
/// lists no state rule layer either (RECALL-11).
#[test]
fn a_safe_session_lists_no_state_rule_layers() {
    bravebot_core::safe::engage();
    let base = std::env::temp_dir().join(format!(
        "bravebot-agent-safe-state-layers-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&base);
    let home = base.join("state");
    let project = base.join("work");
    std::fs::create_dir_all(&home).unwrap();
    std::fs::create_dir_all(&project).unwrap();
    std::fs::write(home.join("AGENTS.md"), "- Use tabs\n").unwrap();
    let id = bravebot_agent::recall::project::project_id(&project, false);
    let rules = home.join("projects").join(&id.dir);
    std::fs::create_dir_all(&rules).unwrap();
    std::fs::write(rules.join("rules.md"), "- Commit as nisfeb\n").unwrap();
    let workspace = Workspace::new(&project).expect("workspace");
    let listed = bravebot_agent::recall::overview::overview(&home, &workspace, false, None);
    assert!(listed.rules.is_empty(), "{:?}", listed.rules);
    let _ = std::fs::remove_dir_all(&base);
}
