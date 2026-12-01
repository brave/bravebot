//! PLUGIN-7, PLUGIN-9, PLUGIN-11, HOOK-2 through the full-screen interface's `/plugin` step. The
//! loop needs a real terminal, so these drive [`plugin_command`], the step the loop takes for the
//! command, with the watcher the loop holds and the session's answers handed in.
//!
//! The watcher cannot be asked what it watches, so a test reads it by whether one exists: it is
//! built only where an enabled plugin has a `file-changed` hook, so a plugin that gains or loses
//! that hook, or is added, removed, enabled or disabled, changes whether `watch_files` answers one.
#![expect(clippy::expect_used, reason = "a test fails by panicking")]

use super::*;
use bravebot_agent::confirm::{AnswersHooks, Decision};
use bravebot_agent::plugin_hooks::PluginHooks;
use bravebot_agent::plugins::{Asker, Before, Installed, Staged};
use bravebot_config::hooks::Moment;
use std::path::{Path, PathBuf};

/// An asker that says yes to an install and to an update, and has no host to ask about.
struct Yes;

impl Asker for Yes {
    fn anybody_there(&self) -> bool {
        true
    }

    fn confirm_fetch_host(&mut self, _request: &bravebot_agent::confirm::FetchRequest) -> bool {
        false
    }

    fn confirm_install(&mut self, _staged: &Staged) -> bool {
        true
    }

    fn confirm_update(
        &mut self,
        _staged: &Staged,
        _installed: &Installed,
        _before: &Before,
    ) -> bool {
        true
    }
}

/// A scratch directory, new, holding the plugin sources and the state directory `state`.
fn a_scratch(name: &str) -> (PathBuf, PathBuf) {
    let root = crate::testutil::scratch_dir(name);
    std::fs::remove_dir_all(&root).ok();
    let state = root.join("state");
    std::fs::create_dir_all(&state).expect("a state directory");
    (root, state)
}

/// Write the plugin `demo` into `<root>/src-demo`: a `turn-started` hook and, where `watching`, a
/// `file-changed` hook on the file `watched`, both running `hook.sh`, whose text is `script`.
fn demo_source(root: &Path, watching: bool, script: &str) {
    use std::os::unix::fs::PermissionsExt;
    let source = root.join("src-demo");
    std::fs::create_dir_all(&source).expect("source");
    std::fs::write(
        source.join("plugin.toml"),
        "name = \"demo\"\nversion = \"1.0.0\"\ndescription = \"A demo\"\nhooks = \"hooks.json\"\n",
    )
    .expect("manifest");
    let watch = if watching {
        r#",{"on":"file-changed","path":"watched","run":["${PLUGIN_ROOT}/hook.sh"]}"#
    } else {
        ""
    };
    std::fs::write(
        source.join("hooks.json"),
        format!(
            r#"{{"hooks":[{{"on":"turn-started","run":["${{PLUGIN_ROOT}}/hook.sh"]}}{watch}]}}"#
        ),
    )
    .expect("hooks");
    let hook = source.join("hook.sh");
    std::fs::write(&hook, format!("#!/bin/sh\n{script}\n")).expect("script");
    std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).expect("executable");
}

/// A checkout with the plugin `demo` installed from it, and the state directory.
fn installed(name: &str, watching: bool) -> (PathBuf, PathBuf) {
    let (root, state) = a_scratch(name);
    demo_source(&root, watching, "echo one");
    bravebot_agent::plugins::install(&root.join("src-demo"), &state).expect("install");
    (root, state)
}

/// Run `/plugin <argument>` as the loop does.
fn typed(
    session: &mut Session,
    root: &Path,
    state: &Path,
    watching: &mut Option<bravebot_agent::hooks::Watching>,
    argument: &str,
) {
    plugin_command(
        session,
        Some(state),
        root,
        root,
        argument,
        &mut Yes,
        watching,
    );
}

/// How many questions the session's `turn-started` hook of `demo` puts, to a person who says no.
/// A no is kept by the session only and written nowhere, so a call asks nothing while the answer
/// for these files is kept and asks again once it is dropped.
fn questions_put(session: &Session, state: &Path) -> usize {
    let mut person = AnswersHooks::new(Decision::Reject);
    PluginHooks::read(Some(state)).firing(
        Moment::TurnStarted,
        None,
        session.account_session().plugin_hook_answers(),
        &mut person,
    );
    person.asked.len()
}

/// How many questions the session's `turn-started` hook of `demo` puts to a person who answers
/// `decision`, which the session then keeps.
fn questions_put_to(session: &Session, state: &Path, decision: Decision) -> usize {
    let mut person = AnswersHooks::new(decision);
    PluginHooks::read(Some(state)).firing(
        Moment::TurnStarted,
        None,
        session.account_session().plugin_hook_answers(),
        &mut person,
    );
    person.asked.len()
}

/// R11, R12, PLUGIN-11: `/plugin disable` and `/plugin enable` keep what the session answered
/// about the plugin's hooks, so enabling asks nothing new where the files are the ones answered for.
/// A yes that nothing recorded (an incognito session writes none, so the file is removed here to
/// stand for it) and a no are held by the session alone, so only the session's answers can keep
/// them from being asked again.
///
/// Rejects: a disable or an enable that drops the session's answers, which would ask again about
/// files whose digest equals the one answered for.
#[test]
fn disable_and_enable_keep_the_answers_the_session_gave() {
    let (root, state) = installed("plugin-watch-enabled-answers", false);
    let mut watching = None;

    let mut said_yes = Session::new("none");
    assert_eq!(questions_put_to(&said_yes, &state, Decision::Approve), 1);
    std::fs::remove_file(bravebot_config::hooks_approved::approvals_file(&state))
        .expect("the recorded yes");
    typed(&mut said_yes, &root, &state, &mut watching, "disable demo");
    typed(&mut said_yes, &root, &state, &mut watching, "enable demo");
    assert_eq!(
        questions_put_to(&said_yes, &state, Decision::Approve),
        0,
        "a yes held by the session was asked again after enable"
    );

    // The yes above was recorded for every session, so a no needs a state with no such line.
    std::fs::remove_file(bravebot_config::hooks_approved::approvals_file(&state)).ok();
    let mut said_no = Session::new("none");
    assert_eq!(questions_put_to(&said_no, &state, Decision::Reject), 1);
    typed(&mut said_no, &root, &state, &mut watching, "disable demo");
    typed(&mut said_no, &root, &state, &mut watching, "enable demo");
    assert_eq!(
        questions_put_to(&said_no, &state, Decision::Reject),
        0,
        "a no held by the session was asked again after enable"
    );
}

/// R3: `/plugin add` of a plugin with a `file-changed` hook builds the watcher the loop holds.
///
/// Rejects: an add that leaves the watcher built before it, which watches nothing of the new
/// plugin until the next start.
#[test]
fn add_builds_the_watcher_for_the_new_plugin() {
    let (root, state) = a_scratch("plugin-watch-add");
    demo_source(&root, true, "echo one");
    let mut session = Session::new("none");
    let mut watching = watch_files(Some(&state), &root, session.account_session());
    assert!(watching.is_none(), "nothing is installed yet");

    typed(&mut session, &root, &state, &mut watching, "add src-demo");

    assert!(watching.is_some(), "the new plugin's hook is not watched");
}

/// R5: `/plugin remove` builds the watcher again, so the removed plugin's file is not watched.
///
/// Rejects: a remove that keeps the watcher, which would carry a hook of a plugin that is gone.
#[test]
fn remove_builds_the_watcher_without_the_plugin() {
    let (root, state) = installed("plugin-watch-remove", true);
    let mut session = Session::new("none");
    let mut watching = watch_files(Some(&state), &root, session.account_session());
    assert!(watching.is_some());

    typed(&mut session, &root, &state, &mut watching, "remove demo");

    assert!(watching.is_none(), "the removed plugin is still watched");
}

/// R4: `/plugin update` that replaces the plugin builds the watcher from the new plugin, which
/// here no longer has a `file-changed` hook.
///
/// Rejects: an update that keeps the watcher read from the old version.
#[test]
fn update_builds_the_watcher_from_the_new_version() {
    let (root, state) = installed("plugin-watch-update", true);
    let mut session = Session::new("none");
    let mut watching = watch_files(Some(&state), &root, session.account_session());
    assert!(watching.is_some());
    demo_source(&root, false, "echo two");

    typed(&mut session, &root, &state, &mut watching, "update demo");

    assert!(
        watching.is_none(),
        "the old version's hook is still watched"
    );
}

/// R7, R6: `/plugin disable` stops the plugin's file being watched and `/plugin enable` watches it
/// again.
///
/// Rejects: a disable or an enable that keeps the watcher built before it.
#[test]
fn disable_and_enable_build_the_watcher_again() {
    let (root, state) = installed("plugin-watch-enabled", true);
    let mut session = Session::new("none");
    let mut watching = watch_files(Some(&state), &root, session.account_session());
    assert!(watching.is_some());

    typed(&mut session, &root, &state, &mut watching, "disable demo");
    assert!(watching.is_none(), "a disabled plugin is still watched");

    typed(&mut session, &root, &state, &mut watching, "enable demo");
    assert!(watching.is_some(), "an enabled plugin is not watched");
}

/// R10: `/plugin remove` drops what the session answered about the plugin's hooks.
///
/// Rejects: a remove that keeps the answers, so a plugin added again with the same files is not
/// asked about again.
#[test]
fn remove_drops_the_answers_about_the_plugin() {
    let (root, state) = installed("plugin-watch-remove-answers", false);
    let mut session = Session::new("none");
    let mut watching = None;
    assert_eq!(questions_put(&session, &state), 1);
    assert_eq!(questions_put(&session, &state), 0, "a no was asked again");

    typed(&mut session, &root, &state, &mut watching, "remove demo");
    bravebot_agent::plugins::install(&root.join("src-demo"), &state).expect("install again");

    assert_eq!(questions_put(&session, &state), 1, "the answer was kept");
}

/// R8: `/plugin add` drops what the session answered about a plugin of that name.
///
/// Rejects: an add that keeps the answers of the plugin's earlier files, which a plugin whose
/// files come back unchanged would be run by.
#[test]
fn add_drops_the_answers_about_the_plugin() {
    let (root, state) = installed("plugin-watch-add-answers", false);
    let mut session = Session::new("none");
    let mut watching = None;
    assert_eq!(questions_put(&session, &state), 1);
    // Removed with no command, so the session still holds its answer.
    bravebot_agent::plugins::remove(&state, "demo").expect("remove");
    assert_eq!(
        questions_put(&session, &state),
        0,
        "a removed plugin has no hook"
    );

    typed(&mut session, &root, &state, &mut watching, "add src-demo");

    assert_eq!(questions_put(&session, &state), 1, "the answer was kept");
}

/// R9: `/plugin update` that replaces the plugin drops what the session answered about it.
///
/// Rejects: an update that keeps the answers, so a plugin updated to version two and back to the
/// files it had is not asked about again.
#[test]
fn update_drops_the_answers_about_the_plugin() {
    let (root, state) = installed("plugin-watch-update-answers", false);
    let mut session = Session::new("none");
    let mut watching = None;
    assert_eq!(questions_put(&session, &state), 1);
    demo_source(&root, false, "echo two");
    typed(&mut session, &root, &state, &mut watching, "update demo");
    assert_eq!(
        questions_put(&session, &state),
        1,
        "version two was not asked"
    );
    // Back to the files the first answer was about: only a drop at the update asks again.
    demo_source(&root, false, "echo one");
    typed(&mut session, &root, &state, &mut watching, "update demo");

    assert_eq!(questions_put(&session, &state), 1, "the answer was kept");
}

/// A command that changed nothing leaves the watcher and the answers as they were.
///
/// Rejects: a rebuild or a drop after a refused remove, a list and a usage line, which would make
/// the person asked again for nothing they did.
#[test]
fn a_command_that_changed_nothing_leaves_the_watcher_and_the_answers() {
    let (root, state) = installed("plugin-watch-nothing", true);
    let mut session = Session::new("none");
    // Held as `None` although a plugin with a hook is installed, so a rebuild shows as `Some`.
    let mut watching = None;
    assert_eq!(questions_put(&session, &state), 1);

    for argument in [
        "remove nosuch",
        "enable nosuch",
        "update nosuch",
        "list",
        "bogus words",
    ] {
        typed(&mut session, &root, &state, &mut watching, argument);
        assert!(watching.is_none(), "{argument:?} built the watcher");
        assert_eq!(
            questions_put(&session, &state),
            0,
            "{argument:?} dropped answers"
        );
    }
}

/// HOOK-2: a relative `file-changed` path of a plugin is read against the directory the session
/// opened in, also for the watcher a `/plugin` command builds again after `/cd` moved the root.
/// The session opened in `opened` and the command runs with `moved` as the current root. Both hold a
/// file `watched` and both change, so the directory the hook runs in says which of them was watched.
///
/// Rejects: a rebuild that reads the entries against the current root, which watches
/// `moved/watched` and runs the hook there.
#[test]
fn a_rebuild_after_the_root_moved_watches_the_directory_the_session_opened_in() {
    let (root, state) = a_scratch("plugin-watch-opened-in");
    let (opened, moved) = (root.join("opened"), root.join("moved"));
    let marker = root.join("ran");
    demo_source(&root, true, &format!("pwd -P >> '{}'", marker.display()));
    bravebot_agent::plugins::install(&root.join("src-demo"), &state).expect("install");
    for directory in [&opened, &moved] {
        std::fs::create_dir_all(directory).expect("a directory");
        std::fs::write(directory.join("watched"), "a").expect("the file");
    }
    let mut session = Session::new("none");
    let mut watching = None;

    // The root is `moved`, as after a `/cd`; the session opened in `opened`.
    for argument in ["disable demo", "enable demo"] {
        plugin_command(
            &mut session,
            Some(&state),
            &moved,
            &opened,
            argument,
            &mut Yes,
            &mut watching,
        );
    }
    let watching = watching.expect("the plugin's entry is watched again");
    for directory in [&opened, &moved] {
        std::fs::write(directory.join("watched"), "changed").expect("a change");
    }

    // The first look after a build is 5 seconds on, so this waits for it.
    let mut person = AnswersHooks::new(Decision::Approve);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
    while std::fs::read_to_string(&marker)
        .unwrap_or_default()
        .is_empty()
        && std::time::Instant::now() < deadline
    {
        watching.serve(&mut person);
        std::thread::sleep(std::time::Duration::from_millis(50));
    }

    let ran_in = std::fs::read_to_string(&marker).unwrap_or_default();
    let expected = opened.canonicalize().expect("the opening directory");
    assert_eq!(
        ran_in.trim_end(),
        expected.display().to_string(),
        "the hook did not run in the directory the session opened in (the watcher said {:?})",
        watching.said()
    );
}
