//! Quarantine off for a session: decided from the home setting when a new session is created,
//! stored in its record, and read back from the record on a resume or a fork (QUARANTINE-1).

#![expect(clippy::expect_used, reason = "a test fails by panicking")]

use super::*;

/// What the home layer says, written where `Settings::load` reads it from in the isolated profile.
fn the_home_setting(text: Option<&str>) {
    let file = bravebot_agent::home::directory()
        .expect("a state directory")
        .join("settings.json");
    std::fs::create_dir_all(file.parent().expect("a parent")).expect("create");
    match text {
        Some(text) => std::fs::write(&file, text).expect("write the settings"),
        None => {
            if let Err(error) = std::fs::remove_file(&file) {
                assert_eq!(error.kind(), std::io::ErrorKind::NotFound, "{error}");
            }
        }
    }
}

const OFF: &str = r#"{"quarantine": {"enabled": false}}"#;

/// Begin a session the way the loop's caller does, bypassing every permission so no question is
/// put to the terminal.
#[expect(clippy::panic, reason = "a test fails by panicking")]
fn begun_from(workspace: &Workspace, start: Start) -> Begun {
    let mut terminal = a_fixed_viewport_terminal();
    let mut config = a_config_needing_no_sign_in();
    let mut servers = crate::state::Servers::default();
    begin_session(
        &mut terminal,
        &mut config,
        workspace,
        &mut servers,
        Startup {
            confinement: String::new(),
            sockets_with_a_path_reachable: false,
            sandbox: crate::sandbox_command::Sandboxed::at_start(),
            layout: crate::layout::Layout::Default,
            start,
            named: None,
            links: Links::default(),
            skip_permissions: true,
            asked_for_auto: false,
            prompts: bravebot_agent::turn::SystemPrompts::default(),
            confirmed_cd: std::rc::Rc::new(std::cell::RefCell::new(Vec::new())),
        },
    )
    .unwrap_or_else(|ended| panic!("the session did not begin: {ended:?}"))
}

/// The task a turn of this session is built from.
fn the_task_of(begun: &Begun) -> Task {
    begun.run_settings.task(
        "hello",
        &begun.session,
        &bravebot_core::permissions::Permissions::default(),
    )
}

fn the_report_of(begun: &Begun, root: &std::path::Path) -> String {
    let config = a_config_needing_no_sign_in();
    status_report(
        &begun.session,
        &begun.stored,
        &begun.workspace,
        None,
        &config,
        None,
    )
    .lines
    .into_iter()
    .map(|line| format!("{} {} {}", line.label, line.value, line.note))
    .chain(std::iter::once(root.display().to_string()))
    .collect::<Vec<_>>()
    .join("\n")
}

/// A stored session whose record says `off`, and a copy of it made by `/fork`.
fn a_stored_session(
    root: &std::path::Path,
    off: bool,
) -> (
    Workspace,
    bravebot_session::sessions::Record,
    bravebot_session::sessions::Record,
) {
    let (workspace, _session, stored, _conversation, _answers) = a_session_to_branch(root);
    change_stored_session(root, stored.id(), |record| record.quarantine_off = off);
    let record = bravebot_session::sessions::load(root, stored.id()).expect("the record");
    let forked = bravebot_session::sessions::fork(root, stored.id()).expect("the session forks");
    drop(stored);
    (workspace, record, forked)
}

/// QUARANTINE-1: a new session reads the home setting once, puts it on every task and on its own
/// handle, and `/clear` keeps the value. Rejects: a `Task` built without the value (quarantine
/// stays on for a session that asked for it off), a handle that stores nothing (the next resume
/// reads the setting of the day), and a setting that is read but not acted on.
#[test]
fn a_new_tui_session_with_the_home_setting_off_has_quarantine_off_in_its_task_and_handle() {
    if !crate::test_profile::in_isolated_profile() {
        return;
    }
    let root = crate::test_profile::project("bravebot-app-quarantine-new");
    std::fs::create_dir_all(&root).expect("create");
    let workspace = Workspace::new(&root).expect("a workspace");

    the_home_setting(Some(OFF));
    let mut begun = begun_from(&workspace, Start::Fresh);
    assert!(begun.session.quarantine_off(), "the session was not told");
    assert!(
        begun.stored.quarantine_off(),
        "a new session did not store it, so a resume could not read it back"
    );
    assert!(
        the_task_of(&begun).quarantine_off,
        "a turn's task was built without the value"
    );
    // The record on disk holds it too: that is what a resume reads.
    let mut workspace = begun.workspace.clone();
    let (_, cleared) = clear_session(&mut begun.session, &mut workspace, None);
    assert!(cleared.quarantine_off(), "/clear dropped the value");
    drop(begun);

    the_home_setting(None);
    let begun = begun_from(&workspace, Start::Fresh);
    assert!(!begun.session.quarantine_off());
    assert!(!begun.stored.quarantine_off());
    assert!(!the_task_of(&begun).quarantine_off);
}

/// QUARANTINE-1: a resumed or forked session uses the value its record holds, whatever the settings say
/// today, in both directions. Rejects: a resume that reads the setting (either direction), and a
/// fork that loses the value.
#[test]
fn a_resumed_tui_session_keeps_its_stored_value_whatever_the_setting_says() {
    if !crate::test_profile::in_isolated_profile() {
        return;
    }
    let root = crate::test_profile::project("bravebot-app-quarantine-resumed");
    std::fs::create_dir_all(&root).expect("create");

    for (stored_off, setting, setting_off) in [(true, None, false), (false, Some(OFF), true)] {
        the_home_setting(setting);
        let (workspace, record, forked) = a_stored_session(&root, stored_off);
        for (how, record) in [("resumed", record), ("forked", forked)] {
            let begun = begun_from(&workspace, Start::Resuming(Box::new(record)));
            let said = format!("{how}: stored {stored_off}, setting off {setting_off}");
            assert_eq!(begun.session.quarantine_off(), stored_off, "{said}");
            assert_eq!(begun.stored.quarantine_off(), stored_off, "{said}");
            assert_eq!(the_task_of(&begun).quarantine_off, stored_off, "{said}");
        }
    }
}

/// QUARANTINE-1: a session with quarantine off says so in the transcript, once, before the first slot
/// can reach it. Rejects: no notice, a notice said twice, and a notice that is added after the
/// session opened and so after a first prompt could be sent.
#[test]
fn a_session_with_quarantine_off_says_so_at_the_top_of_the_transcript() {
    if !crate::test_profile::in_isolated_profile() {
        return;
    }
    let root = crate::test_profile::project("bravebot-app-quarantine-notice");
    std::fs::create_dir_all(&root).expect("create");
    let workspace = Workspace::new(&root).expect("a workspace");
    let said = bravebot_agent::report::quarantine_off_notice();

    the_home_setting(Some(OFF));
    let begun = begun_from(&workspace, Start::Fresh);
    let places: Vec<usize> = begun
        .session
        .transcript
        .iter()
        .enumerate()
        .filter(|(_, entry)| entry.text == said)
        .map(|(at, _)| at)
        .collect();
    assert_eq!(places.len(), 1, "the notice was not said exactly once");
    assert!(
        begun.session.transcript.len() <= places[0] + 4,
        "the notice came after the session had begun something else"
    );
    assert_eq!(begun.session.turns, 0, "a turn ran before the notice");
}

/// QUARANTINE-1: `/status` reports it for the rest of the session. Rejects: a report built without the
/// session's value, which leaves the notice at the top of a long transcript as the only record.
#[test]
fn status_reports_quarantine_off() {
    if !crate::test_profile::in_isolated_profile() {
        return;
    }
    let root = crate::test_profile::project("bravebot-app-quarantine-status");
    std::fs::create_dir_all(&root).expect("create");
    let workspace = Workspace::new(&root).expect("a workspace");

    the_home_setting(Some(OFF));
    let begun = begun_from(&workspace, Start::Fresh);
    let shown = the_report_of(&begun, &root);
    assert!(
        shown.contains("nothing is vetted") && shown.contains("quarantine.enabled"),
        "/status did not say quarantine is off, or where: {shown}"
    );
}

/// QUARANTINE-1: a session with quarantine on says nothing, in the transcript or in `/status`. Rejects:
/// a notice on every session, which people learn to skim.
#[test]
fn an_ordinary_session_says_nothing_about_quarantine() {
    if !crate::test_profile::in_isolated_profile() {
        return;
    }
    let root = crate::test_profile::project("bravebot-app-quarantine-ordinary");
    std::fs::create_dir_all(&root).expect("create");
    let workspace = Workspace::new(&root).expect("a workspace");

    for setting in [None, Some(r#"{"quarantine": {"enabled": true}}"#)] {
        the_home_setting(setting);
        let begun = begun_from(&workspace, Start::Fresh);
        assert!(!begun.session.quarantine_off());
        assert!(
            begun
                .session
                .transcript
                .iter()
                .all(|entry| !entry.text.contains("Quarantine is off")),
            "an ordinary session said something about quarantine"
        );
        let shown = the_report_of(&begun, &root);
        assert!(
            !shown.contains("nothing is vetted") && !shown.contains("quarantine.enabled"),
            "/status said something about quarantine: {shown}"
        );
    }
}
