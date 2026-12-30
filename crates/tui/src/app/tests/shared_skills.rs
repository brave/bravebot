//! The question about another agent's skill directories, as a terminal session puts it (INSTR-18).

use super::*;

use std::path::PathBuf;

/// A workspace whose home holds one skill under `~/.agents/skills` and whose settings do not name
/// it, so that there is one question to put.
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn asking_about_one(name: &str) -> (Workspace, PathBuf) {
    let project = crate::test_profile::project(name);
    std::fs::create_dir_all(&project).expect("a project");
    let home = bravebot_agent::home::profile().expect("a profile");
    let skill = home.join(".agents/skills/borrowed");
    std::fs::create_dir_all(&skill).expect("a skill directory");
    std::fs::write(
        skill.join("SKILL.md"),
        "---\nname: borrowed\ndescription: d\n---\n\nbody\n",
    )
    .expect("a skill");
    let state = bravebot_agent::home::directory().expect("a state directory");
    let workspace = Workspace::new(&project)
        .expect("a workspace")
        .with_home(Some(home))
        .with_shared_skills(None, Some(&state));
    (workspace, state.join("shared-skills.jsonl"))
}

fn offered(workspace: &Workspace) -> bool {
    crate::skills::resolved(
        workspace,
        TrustStore::new(workspace.root()),
        Permissions::new(),
    )
    .iter()
    .any(|skill| skill.name == "borrowed")
}

fn a_record(workspace: &Workspace) -> bravebot_session::sessions::Handle {
    bravebot_session::sessions::Handle::begin(
        workspace.root(),
        bravebot_session::sessions::Front::Terminal,
        bravebot_stamp::BUILD,
    )
}

/// `/clear` begins a new session, so it puts the question the way a start does. The two keys are
/// read by `/clear` itself: a no to trusting the directory, then a no to the skills. Rejects a
/// clear that begins the session without asking.
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
#[test]
fn clear_puts_the_shared_skills_question_to_the_new_session() {
    use ratatui::crossterm::event::Event as TermEvent;

    if !crate::test_profile::in_isolated_profile() {
        return;
    }
    let (mut workspace, record) = asking_about_one("bravebot-app-shared-clear");
    let root = workspace.root().to_path_buf();
    let (_, mut session, mut stored, mut conversation, mut answers) = a_session_to_branch(&root);
    let mut scratch = None;
    let settings = bravebot_config::Settings::default();
    let run_settings = RunSettings::from_settings(&settings);
    let mut terminal = ratatui::Terminal::with_options(
        ratatui::backend::CrosstermBackend::new(std::io::stdout()),
        ratatui::TerminalOptions {
            viewport: ratatui::Viewport::Fixed(ratatui::layout::Rect::new(0, 0, 20, 5)),
        },
    )
    .expect("a terminal");
    let no = TermEvent::Key(key(KeyCode::Char('n')));
    let _held = crate::input::script::hold([no.clone(), no]);

    let ended = Held {
        session: &mut session,
        conversation: &mut conversation,
        stored: &mut stored,
        answers: &mut answers,
        workspace: &mut workspace,
        scratch: &mut scratch,
        settings: &settings,
        run_settings: &run_settings,
    }
    .clear(&mut terminal, None);

    assert!(ended.is_none(), "the clear ended the session: {ended:?}");
    assert_eq!(crate::input::script::unread(), 0, "a question was not put");
    let kept = std::fs::read_to_string(&record).expect("no answer was kept");
    assert!(
        kept.contains(".agents/skills") && kept.contains("\"read\":false"),
        "{kept}"
    );
}

/// Leaving at the question ends the session before it begins, and writes and reads nothing. Rejects
/// a leave taken as a no, which would be kept, or as a yes.
#[test]
fn leaving_at_the_shared_skills_question_starts_no_session_and_keeps_nothing() {
    if !crate::test_profile::in_isolated_profile() {
        return;
    }
    let (mut workspace, record) = asking_about_one("bravebot-app-shared-leave");
    let stored = a_record(&workspace);
    let mut session = Session::new("none");

    let ended = ask_about_shared_skills(
        &mut session,
        &mut workspace,
        Whence::Asked,
        &stored,
        |_, _, _| None,
    );

    assert!(matches!(ended, Err(Ended::Left(_))));
    assert!(!record.exists(), "leaving was written down as an answer");
    assert!(!offered(&workspace));
}

/// A yes is taken in the workspace the session goes on with and written to the record the question
/// named. Rejects an answer applied to a copy, or kept and not applied.
#[test]
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn a_yes_at_the_shared_skills_question_offers_the_skills_of_this_session() {
    if !crate::test_profile::in_isolated_profile() {
        return;
    }
    let (mut workspace, record) = asking_about_one("bravebot-app-shared-yes");
    let stored = a_record(&workspace);
    let mut session = Session::new("none");
    assert!(!offered(&workspace), "read before anybody answered");

    let mut asked = Vec::new();
    ask_about_shared_skills(
        &mut session,
        &mut workspace,
        Whence::Asked,
        &stored,
        |directory, keeping, _| {
            asked.push((directory.to_string(), keeping.map(Path::to_path_buf)));
            Some(true)
        },
    )
    .expect("the session goes on");

    assert_eq!(
        asked,
        [("~/.agents/skills".to_string(), Some(record.clone()))]
    );
    assert!(record.is_file());
    assert!(offered(&workspace));
    assert!(notes_of(&session).is_empty(), "{:?}", notes_of(&session));
}

/// An answer that could not be written is said, and holds for this session. Rejects a write failure
/// passed over in silence.
#[test]
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn a_shared_skills_answer_that_cannot_be_written_is_said() {
    if !crate::test_profile::in_isolated_profile() {
        return;
    }
    let (mut workspace, record) = asking_about_one("bravebot-app-shared-unwritten");
    let stored = a_record(&workspace);
    let mut session = Session::new("none");
    // A directory where the record goes, so the write fails.
    std::fs::create_dir_all(&record).expect("a directory in the way");

    ask_about_shared_skills(
        &mut session,
        &mut workspace,
        Whence::Asked,
        &stored,
        |_, _, _| Some(true),
    )
    .expect("the session goes on");

    let notes = notes_of(&session);
    assert!(
        notes
            .iter()
            .any(|note| note.contains("could not be written")),
        "{notes:?}"
    );
    assert!(offered(&workspace));
}
