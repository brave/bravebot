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

/// A remove from the Plugins page reaches the answers of each session the bridge has open, and an
/// enable and a disable leave them.
///
/// Rejects: a dispatch that does not pass the open sessions on, which keeps a no for a plugin that
/// is installed again; one that passes only the newest session; and an enable or a disable that
/// drops what was answered.
#[test]
fn the_plugins_page_drops_every_open_sessions_answers_on_a_remove_and_keeps_them_on_a_flag_change()
{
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
        assert_eq!(asked(&home, &bridge, handle), 0, "a flag change");
    }

    dispatch(&mut bridge, "plugins.remove", json!({"name": "demo"}));
    bravebot_agent::plugins::install(&source_in(scratch.path()), &home).expect("installed again");
    for handle in &handles {
        assert_eq!(asked(&home, &bridge, handle), 1, "after a remove");
    }
}

fn dispatch(bridge: &mut Bridge, method: &str, params: Value) -> Value {
    let line = json!({"id": 1, "method": method, "params": params}).to_string();
    bridge
        .dispatch(&Request::parse(&line).expect("a request"))
        .unwrap_or_else(|failure| panic!("{method}: {}", failure.message))
}
