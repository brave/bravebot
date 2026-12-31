//! What an open desktop session answered about a plugin's hooks, when the Plugins page changes the
//! plugin ([PLUGIN-9](../../../docs/specs/plugins.md#PLUGIN-9),
//! [PLUGIN-11](../../../docs/specs/plugins.md#PLUGIN-11)).
//!
//! Driven through `Bridge::dispatch`, so the accounts the methods pass on are the ones the bridge
//! holds for its open sessions.

#![expect(
    clippy::expect_used,
    clippy::panic,
    clippy::needless_pass_by_value,
    reason = "a test fails by panicking, and takes the request's params as the other bridge tests do"
)]

use super::test_profile as profile;
use super::*;
use bravebot_agent::confirm::{AnswersHooks, Decision};
use bravebot_agent::plugin_hooks::PluginHooks;

/// A source named `demo` with one `turn-started` hook.
fn source_in(scratch: &Path) -> PathBuf {
    let source = scratch.join("source");
    std::fs::create_dir_all(&source).unwrap();
    std::fs::write(
        source.join("plugin.toml"),
        "name = \"demo\"\nversion = \"1.0.0\"\ndescription = \"A demo\"\nhooks = \"hooks.json\"\n",
    )
    .unwrap();
    std::fs::write(
        source.join("hooks.json"),
        r#"{"hooks":[{"on":"turn-started","run":["${PLUGIN_ROOT}/hook.sh"]}]}"#,
    )
    .unwrap();
    std::fs::write(source.join("hook.sh"), "#!/bin/sh\n").unwrap();
    source
}

/// How many times a turn of `session` has to ask about `demo`'s hook, which is answered no.
fn asked(home: &Path, bridge: &Bridge, handle: &str) -> usize {
    let mut person = AnswersHooks::new(Decision::Reject);
    PluginHooks::read(Some(home)).firing(
        bravebot_config::hooks::Moment::TurnStarted,
        None,
        bridge.open[handle].account.plugin_hook_answers(),
        &mut person,
    );
    person.asked.len()
}

/// A remove, an enable and a disable from the Plugins page each reach the answers of each session
/// the bridge has open.
///
/// Rejects: a dispatch that does not pass the open sessions on, which keeps a no for a plugin that
/// is installed again; one that passes only the newest session; and an enable or a disable that
/// keeps what was answered.
#[test]
fn the_plugins_page_drops_every_open_sessions_answers_on_a_remove_an_enable_and_a_disable() {
    if !profile::in_isolated_profile() {
        return;
    }
    let directory = tempfile::tempdir().expect("a project directory");
    let scratch = tempfile::tempdir().expect("a scratch directory");
    let home = bravebot_agent::home::directory().expect("the isolated state directory");
    bravebot_agent::plugins::install(&source_in(scratch.path()), &home).expect("installed");
    let mut bridge = Bridge::new(Box::new(|_| {}));
    let handles: Vec<String> = (0..2)
        .map(|_| {
            dispatch(
                &mut bridge,
                "session.new",
                json!({"directory": directory.path()}),
            )["session"]
                .as_str()
                .unwrap()
                .to_string()
        })
        .collect();
    for handle in &handles {
        assert_eq!(asked(&home, &bridge, handle), 1);
        assert_eq!(asked(&home, &bridge, handle), 0, "the no is held");
    }

    dispatch(&mut bridge, "plugins.disable", json!({"name": "demo"}));
    dispatch(&mut bridge, "plugins.enable", json!({"name": "demo"}));
    for handle in &handles {
        assert_eq!(
            asked(&home, &bridge, handle),
            1,
            "after a disable and an enable"
        );
        assert_eq!(asked(&home, &bridge, handle), 0, "the no is held");
    }

    dispatch(&mut bridge, "plugins.remove", json!({"name": "demo"}));
    bravebot_agent::plugins::install(&source_in(scratch.path()), &home).expect("installed again");
    for handle in &handles {
        assert_eq!(asked(&home, &bridge, handle), 1, "after a remove");
    }
}

/// Dispatch `method`, which starts an add or update job, answer each `plugins.question` it puts
/// with a `plugins.reply` yes, and return the outcome `plugins.ended` carries. Each wait has a
/// deadline, so a job that never asks or never ends fails the test.
pub(super) fn run_job(
    bridge: &mut Bridge,
    events: &mpsc::Receiver<Event>,
    method: &str,
    params: Value,
) -> String {
    let job = dispatch(bridge, method, params)["job"]
        .as_str()
        .expect("a job")
        .to_string();
    let deadline = std::time::Instant::now() + Duration::from_secs(60);
    loop {
        let remaining = deadline.saturating_duration_since(std::time::Instant::now());
        let event = events
            .recv_timeout(remaining)
            .unwrap_or_else(|_| panic!("{method}: plugins.ended did not arrive"));
        if event.data["job"] != json!(job) {
            continue;
        }
        match event.name {
            "plugins.question" => {
                dispatch(
                    bridge,
                    "plugins.reply",
                    json!({"job": job, "question": event.data["question"], "yes": true}),
                );
            }
            "plugins.ended" => {
                return event.data["outcome"]
                    .as_str()
                    .expect("an outcome")
                    .to_string();
            }
            _ => {}
        }
    }
}

/// An add and an update from the Plugins page reach the answers of each session the bridge has
/// open.
///
/// Rejects: an add arm or an update arm of `Bridge::dispatch` that hands the job no sessions,
/// which keeps a no for a plugin whose files are installed again.
#[test]
fn the_plugins_page_drops_every_open_sessions_answers_on_an_add_and_on_a_replacing_update() {
    if !profile::in_isolated_profile() {
        return;
    }
    let directory = tempfile::tempdir().expect("a project directory");
    let scratch = tempfile::tempdir().expect("a scratch directory");
    let home = bravebot_agent::home::directory().expect("the isolated state directory");
    let source = source_in(scratch.path());
    let notes = |text: &str| std::fs::write(source.join("notes.txt"), text).expect("notes");
    notes("one");
    bravebot_agent::plugins::install(&source, &home).expect("installed");
    let (sender, events) = mpsc::channel();
    let mut bridge = Bridge::new(Box::new(move |event| {
        sender.send(event).ok();
    }));
    let handles: Vec<String> = (0..2)
        .map(|_| {
            dispatch(
                &mut bridge,
                "session.new",
                json!({"directory": directory.path()}),
            )["session"]
                .as_str()
                .unwrap()
                .to_string()
        })
        .collect();
    for handle in &handles {
        assert_eq!(asked(&home, &bridge, handle), 1);
        assert_eq!(asked(&home, &bridge, handle), 0, "the no is held");
    }

    // Replaced by another tree, then by the first tree again: the first tree's no is asked about
    // again only if the replacing update dropped it.
    notes("two");
    let outcome = run_job(
        &mut bridge,
        &events,
        "plugins.update",
        json!({"name": "demo"}),
    );
    assert_eq!(outcome, "updated");
    notes("one");
    let outcome = run_job(
        &mut bridge,
        &events,
        "plugins.update",
        json!({"name": "demo"}),
    );
    assert_eq!(outcome, "updated");
    for handle in &handles {
        assert_eq!(asked(&home, &bridge, handle), 1, "after an update");
        assert_eq!(asked(&home, &bridge, handle), 0, "the no is held again");
    }

    // The same tree installed again under the name: the add drops the no. The remove tells no
    // session, so the answers are still held when the add runs.
    bravebot_agent::plugins::remove(&home, "demo").expect("removed with no session told");
    let outcome = run_job(
        &mut bridge,
        &events,
        "plugins.add",
        json!({"source": source.display().to_string()}),
    );
    assert_eq!(outcome, "installed");
    for handle in &handles {
        assert_eq!(asked(&home, &bridge, handle), 1, "after an add");
    }
}

/// PLUGIN-12, INSTR-18: the settings file the bridge was started with reaches the install and the
/// update question, which mark a plugin skill that a shared directory it names would shadow.
///
/// Rejects: an add arm or an update arm of `Bridge::dispatch`, or a job, that drops the settings
/// file.
#[test]
fn the_plugins_page_questions_follow_the_settings_file_the_bridge_was_started_with() {
    if !profile::in_isolated_profile() {
        return;
    }
    let person = bravebot_agent::home::profile().expect("a profile directory");
    let shared = person.join(".agents/skills/borrowed");
    std::fs::create_dir_all(&shared).unwrap();
    std::fs::write(
        shared.join("SKILL.md"),
        "---\nname: borrowed\ndescription: Theirs.\n---\n\nBody.\n",
    )
    .unwrap();
    let settings = person.join("named-settings.json");
    std::fs::write(
        &settings,
        r#"{"sharedSkillDirectories": ["~/.agents/skills"]}"#,
    )
    .unwrap();
    let scratch = tempfile::tempdir().expect("a scratch directory");
    let source = scratch.path().join("source");
    std::fs::create_dir_all(source.join("skills/borrowed")).unwrap();
    std::fs::write(
        source.join("plugin.toml"),
        "name = \"demo\"\nversion = \"1.0.0\"\ndescription = \"A demo\"\nskills = \"skills\"\n",
    )
    .unwrap();
    let skill = |description: &str| {
        std::fs::write(
            source.join("skills/borrowed/SKILL.md"),
            format!("---\nname: borrowed\ndescription: {description}\n---\n\nBody.\n"),
        )
        .expect("the plugin's skill");
    };
    skill("Ours.");
    let (sender, events) = mpsc::channel();
    let mut bridge = Bridge::new(Box::new(move |event| {
        sender.send(event).ok();
    }))
    .with_settings(Some(settings));
    let mut question = |method: &str, params: Value| {
        dispatch(&mut bridge, method, params);
        let asked = loop {
            let event = events
                .recv_timeout(Duration::from_secs(60))
                .expect("a question");
            if event.name == "plugins.question" {
                break event.data;
            }
        };
        dispatch(
            &mut bridge,
            "plugins.reply",
            json!({"job": asked["job"], "question": asked["question"], "yes": true}),
        );
        while events
            .recv_timeout(Duration::from_secs(60))
            .expect("the job's end")
            .name
            != "plugins.ended"
        {}
        asked["listing"].clone()
    };

    let added = question(
        "plugins.add",
        json!({"source": source.display().to_string()}),
    );
    assert!(added["skills"][0]["shadowedBy"].is_string(), "{added}");

    skill("Ours, changed.");
    let updated = question("plugins.update", json!({"name": "demo"}));
    assert!(
        updated["skills"][0]["now"]["shadowedBy"].is_string(),
        "{updated}"
    );
}

pub(super) fn dispatch(bridge: &mut Bridge, method: &str, params: Value) -> Value {
    let line = json!({"id": 1, "method": method, "params": params}).to_string();
    bridge
        .dispatch(&Request::parse(&line).expect("a request"))
        .unwrap_or_else(|failure| panic!("{method}: {}", failure.message))
}
