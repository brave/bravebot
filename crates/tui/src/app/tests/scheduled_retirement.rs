//! BACKEND-80: the terminal says, once at the top of the transcript, when the model a turn would
//! ask for has a row in the shipped retirement schedule.

#![expect(clippy::expect_used, reason = "a test fails by panicking")]

use super::*;

/// A configuration naming an `openai` block that offers `gpt-4o`, the table's own compiled
/// default: a session with no other pick in force resolves to it.
fn a_config_with_a_scheduled_model() -> Config {
    let mut config = a_config_needing_no_sign_in();
    let settings = bravebot_config::Settings::parse(
        r#"{"provider": {"openai": {
            "env": ["OPENAI_API_KEY"],
            "models": {"gpt-4o": {}}
        }}}"#,
    );
    config.providers = settings.providers().to_vec();
    config.default_model = "openai/gpt-4o".to_string();
    config
}

/// Begin a session against `config`, bypassing every permission so no question is put to the
/// terminal, addressed to `named` where it names a definition.
#[expect(clippy::panic, reason = "a test fails by panicking")]
fn begun_with(config: &mut Config, workspace: &Workspace, named: Option<&str>) -> Begun {
    let mut terminal = a_fixed_viewport_terminal();
    let mut servers = crate::state::Servers::default();
    begin_session(
        &mut terminal,
        config,
        workspace,
        &mut servers,
        Startup {
            confinement: String::new(),
            sockets_with_a_path_reachable: false,
            sandbox: crate::sandbox_command::Sandboxed::at_start(),
            layout: crate::layout::Layout::Default,
            start: Start::Fresh,
            named: named.map(str::to_string),
            links: Links::default(),
            skip_permissions: true,
            asked_for_auto: false,
            prompts: bravebot_agent::turn::SystemPrompts::default(),
            confirmed_cd: std::rc::Rc::new(std::cell::RefCell::new(Vec::new())),
        },
    )
    .unwrap_or_else(|ended| panic!("the session did not begin: {ended:?}"))
}

/// A definition `rule-reviewer`, naming `model`, written under the isolated profile's home so
/// `begun_with` can be given its name.
fn write_a_definition_naming_a_model(model: &str) {
    let home = bravebot_agent::home::directory().expect("an isolated profile's home");
    std::fs::create_dir_all(home.join("agents")).expect("scratch");
    std::fs::write(
        home.join("agents").join("rule-reviewer.md"),
        format!(
            "---\nname: rule-reviewer\ndescription: Checks a diff.\nkind: reader\nmodel: {model}\n---\n\nREVIEW\n"
        ),
    )
    .expect("write the definition");
}

/// Rejects: no notice, a notice said twice, and a notice naming a date other than the table's own.
#[test]
fn a_session_whose_model_is_in_the_schedule_says_so_once_at_the_top_of_the_transcript() {
    if !crate::test_profile::in_isolated_profile() {
        return;
    }
    let root = crate::test_profile::project("bravebot-app-scheduled-retirement-notice");
    std::fs::create_dir_all(&root).expect("create");
    let workspace = Workspace::new(&root).expect("a workspace");
    let mut config = a_config_with_a_scheduled_model();

    let row = bravebot_config::retirement::retirement_for("openai", "gpt-4o")
        .expect("the table's own row");
    let said = bravebot_agent::report::scheduled_retirement_notice(&row);

    let begun = begun_with(&mut config, &workspace, None);
    let places: Vec<usize> = begun
        .session
        .transcript
        .iter()
        .enumerate()
        .filter(|(_, entry)| entry.text == said)
        .map(|(at, _)| at)
        .collect();
    assert_eq!(places.len(), 1, "the notice was not said exactly once");
    assert_eq!(begun.session.turns, 0, "a turn ran before the notice");
}

/// ADDRESS-3: a standing definition's own model outranks the saved pick in `Session::sync_model`,
/// so the notice has to be read for the model its turns actually ask for. Rejects an
/// implementation that reads the schedule before `settle_under` runs, which would read it for the
/// saved pick the definition replaces: here that pick is not in the table, so such an
/// implementation says nothing, and the definition's own model is.
#[test]
fn a_definitions_own_model_is_what_the_notice_is_read_for_not_the_saved_pick_it_replaces() {
    if !crate::test_profile::in_isolated_profile() {
        return;
    }
    let root = crate::test_profile::project("bravebot-app-scheduled-retirement-under-definition");
    std::fs::create_dir_all(&root).expect("create");
    let workspace = Workspace::new(&root).expect("a workspace");
    let mut config = a_config_needing_no_sign_in();
    let settings = bravebot_config::Settings::parse(
        r#"{"provider": {"openai": {
            "env": ["OPENAI_API_KEY"],
            "models": {"gpt-4o": {}, "gpt-5": {}}
        }}}"#,
    );
    config.providers = settings.providers().to_vec();
    // The saved pick, which the table holds no row for.
    config.default_model = "openai/gpt-5".to_string();
    write_a_definition_naming_a_model("openai/gpt-4o");

    let row = bravebot_config::retirement::retirement_for("openai", "gpt-4o")
        .expect("the table's own row");
    let said = bravebot_agent::report::scheduled_retirement_notice(&row);

    let begun = begun_with(&mut config, &workspace, Some("rule-reviewer"));
    let places: Vec<usize> = begun
        .session
        .transcript
        .iter()
        .enumerate()
        .filter(|(_, entry)| entry.text == said)
        .map(|(at, _)| at)
        .collect();
    assert_eq!(
        places.len(),
        1,
        "the definition's own scheduled model was not said exactly once"
    );
}

/// Rejects an implementation that warns about every configured model: a session whose model is not
/// in the table says nothing about one.
#[test]
fn a_session_whose_model_is_not_in_the_schedule_says_nothing_about_one() {
    if !crate::test_profile::in_isolated_profile() {
        return;
    }
    let root = crate::test_profile::project("bravebot-app-no-scheduled-retirement-notice");
    std::fs::create_dir_all(&root).expect("create");
    let workspace = Workspace::new(&root).expect("a workspace");
    let mut config = a_config_needing_no_sign_in();
    let settings = bravebot_config::Settings::parse(
        r#"{"provider": {"openai": {
            "env": ["OPENAI_API_KEY"],
            "models": {"gpt-4o": {}, "gpt-5": {}}
        }}}"#,
    );
    config.providers = settings.providers().to_vec();
    // The table holds no row for this one.
    config.default_model = "openai/gpt-5".to_string();

    let begun = begun_with(&mut config, &workspace, None);
    assert!(
        begun
            .session
            .transcript
            .iter()
            .all(|entry| !entry.text.contains("is scheduled to retire on")),
        "a session whose model is not in the table said a retirement notice anyway"
    );
}
