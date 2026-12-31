//! `/procedures`: the person lists, reads, approves, rejects and revokes procedure records
//! (PROCMEM-5). Every line is shown to the person and none reaches the planner.

use bravebot_agent::procedures::{self, Store};
use bravebot_agent::workspace::Workspace;
use bravebot_i18n::t;
use std::path::Path;

/// What to show for `argument`. `state` is the state directory, `writable` whether the session may
/// write under it, and `trusted` whether the working directory is vouched for, which chooses the
/// project the same way a turn does.
pub fn run(
    on: bool,
    state: Option<&Path>,
    writable: bool,
    workspace: &Workspace,
    trusted: bool,
    argument: &str,
) -> Vec<String> {
    if !on {
        return vec![t!(procedures_off).to_string()];
    }
    let store = state.map(|state| Store::of(state, workspace.root(), trusted));
    procedures::command(store.as_ref(), writable, argument)
}

#[cfg(test)]
mod tests {
    #![expect(clippy::expect_used, reason = "a test fails by panicking")]

    use super::*;

    /// PROCMEM-5. With the setting off the command says so and decides nothing. With it on, what
    /// the person typed is carried out for the project of the working directory.
    #[test]
    fn the_command_decides_only_with_the_setting_on() {
        let root =
            std::env::temp_dir().join(format!("bravebot-tui-procedures-{}", std::process::id()));
        let state = root.join("state");
        std::fs::create_dir_all(root.join("work")).expect("work");
        std::fs::create_dir_all(state.join(procedures::DIRECTORY)).expect("state");
        std::fs::write(
            state.join(procedures::DIRECTORY).join("schema.md"),
            "---\ncheck: make test\n---\nRegenerate the schema.\n",
        )
        .expect("record");
        let workspace = Workspace::new(root.join("work")).expect("workspace");
        let approve = |on| run(on, Some(&state), true, &workspace, true, "approve schema");
        let store = Store::of(&state, workspace.root(), true);

        assert_eq!(approve(false), [t!(procedures_off).to_string()]);
        assert!(store.decisions().is_empty());
        approve(true);
        assert!(store.found("make test").is_some());
        std::fs::remove_dir_all(&root).expect("clean");
    }
}
