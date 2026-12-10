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

/// R11, R12, PLUGIN-11: `/plugin disable` and `/plugin enable` each drop what the session
/// answered about the plugin's hooks, so the hooks are asked about again. A yes that nothing
/// recorded (an incognito session writes none, so the file is removed here to stand for it) and a
/// no are held by the session alone, so only dropping the session's answers asks about them again.
///
/// Rejects: a disable or an enable that keeps the session's answers, which would run a hook on a
/// yes, or stay silent on a no, that was given before the plugin was turned off.
#[test]
fn disable_and_enable_drop_the_answers_the_session_gave() {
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
        1,
        "a yes held by the session was not asked again after enable"
    );

    // The yes above was recorded for every session, so a no needs a state with no such line.
    std::fs::remove_file(bravebot_config::hooks_approved::approvals_file(&state)).ok();
    let mut said_no = Session::new("none");
    assert_eq!(questions_put_to(&said_no, &state, Decision::Reject), 1);
    typed(&mut said_no, &root, &state, &mut watching, "disable demo");
    typed(&mut said_no, &root, &state, &mut watching, "enable demo");
    assert_eq!(
        questions_put_to(&said_no, &state, Decision::Reject),
        1,
        "a no held by the session was not asked again after enable"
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

/// An asker for the question a start puts: answers `Once` to each and counts them.
struct Asked {
    asked: usize,
}

impl bravebot_agent::servers::Asker for Asked {
    fn anybody_there(&self) -> bool {
        true
    }

    fn ask_to_start(
        &mut self,
        _question: &bravebot_agent::servers::Question<'_>,
    ) -> bravebot_agent::servers::Answer {
        self.asked += 1;
        bravebot_agent::servers::Answer::Once
    }

    fn ask_to_move(&mut self, _request: &bravebot_agent::confirm::MoveRequest) -> bool {
        false
    }
}

/// The plugin `demo` carrying the one server `weather` at `url`, written to `<root>/src-demo`.
fn server_source(root: &Path, url: &str) {
    let source = root.join("src-demo");
    std::fs::create_dir_all(&source).expect("source");
    std::fs::write(
        source.join("plugin.toml"),
        "name = \"demo\"\nversion = \"1.0.0\"\ndescription = \"A demo\"\nservers = \"servers.json\"\n",
    )
    .expect("manifest");
    std::fs::write(
        source.join("servers.json"),
        format!(r#"{{"servers":{{"weather":{{"transport":"http","url":"{url}/mcp"}}}}}}"#),
    )
    .expect("servers");
}

/// A session holding the server `demo_weather` of the installed plugin `demo`, reached as a session
/// reaches it, with the person saying yes to the question; and the machine it was reached on.
fn holding_the_plugins_server(
    name: &str,
) -> (Session, PathBuf, PathBuf, bravebot_agent::servers::Machine) {
    let (root, state) = a_scratch(name);
    std::fs::create_dir_all(root.join("project")).expect("project");
    server_source(&root, &crate::mcp_command::tests::serve("weather"));
    bravebot_agent::plugins::install(&root.join("src-demo"), &state).expect("install");
    let machine = bravebot_agent::servers::Machine {
        home: bravebot_agent::servers::Home {
            directory: Some(state.clone()),
            writable: true,
        },
        managed: bravebot_config::Managed::default(),
    };
    let reached = bravebot_agent::servers::reach_plugin_servers_on(
        &machine,
        &root.join("project"),
        &["demo_weather".to_string()],
        bravebot_agent::servers::Asking::Person,
        &mut Asked { asked: 0 },
        bravebot_sandbox::Stream::Null,
    );
    let mut session = Session::new("none");
    assert!(
        reached.session().is_some(),
        "the plugin's server was not reached: {:?}",
        reached.notes
    );
    session.servers.session = reached.session();
    crate::mcp_command::refresh(&mut session.servers);
    assert_eq!(session.servers.started, ["demo_weather"], "control");
    (session, root, state, machine)
}

/// What the session said, one note after another.
fn said(session: &Session) -> Vec<String> {
    session
        .transcript
        .iter()
        .filter(|entry| entry.speaker == crate::state::Speaker::System)
        .map(|entry| entry.text.clone())
        .collect()
}

/// PLUGIN-7, PLUGIN-9: `/plugin update` that replaces a plugin drops the plugin's server from the
/// session that reached it before, says so, and what `/status` and the panel read says the session
/// holds none. Nothing is asked and nothing is started by the command; the server is reached again
/// by the road a session takes, which puts the question for the tree as it is now.
///
/// Rejects: a plugin command step that leaves the session's servers as they were, which keeps the
/// connection the person approved the earlier tree for, and one that drops the server and leaves
/// `started` naming it.
#[test]
fn update_drops_the_plugins_server_from_the_session_and_says_so() {
    let (mut session, root, state, machine) =
        holding_the_plugins_server("plugin-watch-update-server");
    let mut watching = None;
    std::fs::write(
        root.join("src-demo").join("server.sh"),
        "#!/bin/sh\necho two\n",
    )
    .expect("edit the source");

    typed(&mut session, &root, &state, &mut watching, "update demo");

    assert!(
        session.servers.session.is_none(),
        "the server of the updated plugin is still held"
    );
    assert!(
        session.servers.started.is_empty(),
        "{:?}",
        session.servers.started
    );
    assert!(
        said(&session).contains(&t!(plugin_servers_stopped, aliases = "demo_weather").to_string()),
        "{:?}",
        said(&session)
    );
    let mut asker = Asked { asked: 0 };
    let again = bravebot_agent::servers::reach_plugin_servers_on(
        &machine,
        &root.join("project"),
        &["demo_weather".to_string()],
        bravebot_agent::servers::Asking::Person,
        &mut asker,
        bravebot_sandbox::Stream::Null,
    );
    assert!(again.session().is_some(), "{:?}", again.notes);
    assert_eq!(
        asker.asked, 1,
        "the server is asked about again after the update"
    );
}

/// PLUGIN-7, PLUGIN-9, PLUGIN-11: a plugin that is turned off and then updated drops its server from
/// the session, and the note for it says to turn the plugin on first, since `/mcp reconnect` cannot
/// start a server of a plugin that is turned off. It does not say that `/mcp reconnect` starts it.
///
/// Rejects: one note for every alias dropped that points to `/mcp reconnect`, which sends the person
/// to a command that answers that nothing is requested.
#[test]
fn update_of_a_turned_off_plugin_says_to_turn_it_on_before_reconnecting() {
    let (mut session, root, state, _machine) =
        holding_the_plugins_server("plugin-watch-update-off-server");
    let mut watching = None;
    typed(&mut session, &root, &state, &mut watching, "disable demo");
    std::fs::write(
        root.join("src-demo").join("server.sh"),
        "#!/bin/sh\necho two\n",
    )
    .expect("edit the source");

    typed(&mut session, &root, &state, &mut watching, "update demo");

    let said = said(&session);
    assert!(
        said.contains(&t!(plugin_servers_stopped_off, aliases = "demo_weather").to_string()),
        "{said:?}"
    );
    assert!(
        !said.contains(&t!(plugin_servers_stopped, aliases = "demo_weather").to_string()),
        "{said:?}"
    );
}

/// PLUGIN-7, SERVERS-27: a plugin updated where this session did not see it (another terminal) leaves
/// the session holding the server it reached, stopped. The notice for that names `/mcp disable` and
/// then `/mcp reconnect`, so these are the commands that are typed: `/mcp reconnect` alone answers that
/// the server is already running, and after the disable it puts the question again for the tree as it
/// is now and joins the new server into the session.
///
/// Rejects: a reconnect that does not ask again after the update, one that leaves the session with the
/// server it reached before the update, and a disable that keeps the stopped server so that the
/// reconnect still answers `already running`.
#[test]
fn mcp_disable_then_reconnect_after_an_update_asks_again_and_restores_the_alias() {
    let (mut session, root, state, machine) =
        holding_the_plugins_server("plugin-watch-reconnect-after-update");
    let stale = session.servers.session.clone().expect("the server held");
    std::fs::write(
        root.join("src-demo").join("server.sh"),
        "#!/bin/sh\necho two\n",
    )
    .expect("edit the source");
    assert_eq!(
        bravebot_agent::plugins::update_typed("demo", &state, &mut Yes),
        Ok(bravebot_agent::plugins::Updated::Replaced),
        "the update was made where this session did not see it"
    );
    let settings = bravebot_config::Settings::layered(None, Some(&root.join("project")), None);
    let mut asker = Asked { asked: 0 };
    let on = |session: &mut Session, argument: &str, asker: &mut Asked| {
        crate::mcp_command::run_on(
            session,
            &settings,
            &root.join("project"),
            argument,
            bravebot_agent::servers::Asking::Person,
            asker,
            &machine,
        );
    };

    on(&mut session, "reconnect demo_weather", &mut asker);
    assert_eq!(
        asker.asked, 0,
        "control: a held server is not asked about by reconnect alone"
    );
    assert_eq!(
        said(&session),
        [t!(mcp_command_already_running, alias = "demo_weather").to_string()]
    );

    on(&mut session, "disable demo_weather", &mut asker);
    on(&mut session, "reconnect demo_weather", &mut asker);

    assert_eq!(asker.asked, 1, "the server was not asked about again");
    assert_eq!(session.servers.started, ["demo_weather"]);
    let now = session.servers.session.clone().expect("the alias is back");
    assert!(now != stale, "the session still holds the earlier server");
    assert!(
        said(&session).contains(&t!(mcp_command_reconnected, alias = "demo_weather").to_string()),
        "{:?}",
        said(&session)
    );
}

/// PLUGIN-7, SERVERS-27: where the update made in another terminal removed the only server the
/// session held from the plugin, `/mcp disable` and then `/mcp reconnect` end with `not requested`
/// and ask nothing. This is why the sentence for a stopped server promises a question only for a
/// server the plugin still carries.
///
/// Rejects: a sentence or a command that treats a server the update removed as one that can be asked
/// about again.
#[test]
fn mcp_disable_then_reconnect_of_a_server_the_update_removed_asks_nothing() {
    let (mut session, root, state, machine) =
        holding_the_plugins_server("plugin-watch-reconnect-removed");
    std::fs::write(
        root.join("src-demo").join("servers.json"),
        r#"{"servers":{"other":{"transport":"http","url":"http://127.0.0.1:1/mcp"}}}"#,
    )
    .expect("another servers file");
    assert_eq!(
        bravebot_agent::plugins::update_typed("demo", &state, &mut Yes),
        Ok(bravebot_agent::plugins::Updated::Replaced)
    );
    let settings = bravebot_config::Settings::layered(None, Some(&root.join("project")), None);
    let mut asker = Asked { asked: 0 };
    for argument in ["disable demo_weather", "reconnect demo_weather"] {
        crate::mcp_command::run_on(
            &mut session,
            &settings,
            &root.join("project"),
            argument,
            bravebot_agent::servers::Asking::Person,
            &mut asker,
            &machine,
        );
    }

    assert_eq!(asker.asked, 0, "a removed server was asked about");
    assert!(session.servers.session.is_none());
    assert_eq!(
        said(&session).last(),
        Some(&t!(mcp_command_not_requested, alias = "demo_weather").to_string())
    );
}

/// PLUGIN-9, SERVERS-27: after `/plugin update` dropped the plugin's server, `/mcp reconnect` with
/// the alias asks about the server against the tree as it is now, and a yes puts the alias back in
/// the same session, so `/status` and the panel read it as running.
///
/// Rejects: a reconnect that does not find the plugin's server after an update, one that starts it
/// without asking, and one that reaches it and leaves it out of the session's servers.
#[test]
fn mcp_reconnect_after_a_plugin_update_asks_again_and_restores_the_alias() {
    let (mut session, root, state, machine) =
        holding_the_plugins_server("plugin-watch-update-reconnect");
    let mut watching = None;
    std::fs::write(
        root.join("src-demo").join("server.sh"),
        "#!/bin/sh\necho two\n",
    )
    .expect("edit the source");
    typed(&mut session, &root, &state, &mut watching, "update demo");
    assert!(session.servers.started.is_empty(), "control: dropped");
    let (settings, project) = (
        bravebot_config::Settings::layered(None, None, None),
        root.join("project"),
    );
    let mut asker = Asked { asked: 0 };

    crate::mcp_command::run_on(
        &mut session,
        &settings,
        &project,
        "reconnect demo_weather",
        bravebot_agent::servers::Asking::Person,
        &mut asker,
        &machine,
    );

    assert_eq!(asker.asked, 1, "the server was not asked about again");
    assert_eq!(session.servers.started, ["demo_weather"]);
    assert!(session.servers.session.is_some());
    assert!(
        said(&session).contains(&t!(mcp_command_reconnected, alias = "demo_weather").to_string()),
        "{:?}",
        said(&session)
    );
}

/// PLUGIN-9: `/plugin remove` drops the plugin's server from the session in words that say the
/// plugin no longer carries it.
///
/// Rejects: a remove that keeps the connection of a plugin that is gone.
#[test]
fn remove_drops_the_plugins_server_from_the_session_and_says_so() {
    let (mut session, root, state, _machine) =
        holding_the_plugins_server("plugin-watch-remove-server");
    let mut watching = None;

    typed(&mut session, &root, &state, &mut watching, "remove demo");

    assert!(session.servers.session.is_none());
    assert!(session.servers.started.is_empty());
    assert!(
        said(&session).contains(&t!(plugin_servers_gone, aliases = "demo_weather").to_string()),
        "{:?}",
        said(&session)
    );
}

/// PLUGIN-11: `/plugin disable` and `/plugin enable` keep the plugin's server in the session and
/// say nothing about it. The record and its digest stay, so the approval is still the one that
/// decides, and each call refuses a server of a plugin that is off.
///
/// Rejects: a replacement keyed on the kind of command, which drops the server of a plugin that is
/// turned off and on again.
#[test]
fn disable_and_enable_keep_the_plugins_server_in_the_session() {
    let (mut session, root, state, _machine) =
        holding_the_plugins_server("plugin-watch-disable-server");
    let mut watching = None;

    typed(&mut session, &root, &state, &mut watching, "disable demo");
    typed(&mut session, &root, &state, &mut watching, "enable demo");

    assert_eq!(session.servers.started, ["demo_weather"]);
    assert!(session.servers.session.is_some());
    assert!(
        said(&session)
            .iter()
            .all(|note| !note.contains("Stopped in this session")),
        "{:?}",
        said(&session)
    );
}

/// A command that changed nothing leaves the session's servers as they were.
///
/// Rejects: a drop after a refused remove, which would stop a server the person did not touch.
#[test]
fn a_command_that_changed_nothing_keeps_the_plugins_server_in_the_session() {
    let (mut session, root, state, _machine) =
        holding_the_plugins_server("plugin-watch-nothing-server");
    let mut watching = None;

    for argument in ["remove nosuch", "update nosuch", "list"] {
        typed(&mut session, &root, &state, &mut watching, argument);
        assert_eq!(session.servers.started, ["demo_weather"], "{argument:?}");
    }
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
