//! BOT-13 and BOT-14, as the panes and the helper decide them.

#![expect(clippy::unwrap_used, reason = "a test fails by panicking")]

use bravebot_agent::bots::{Conversation, Listing, Row};
use bravebot_agent::memory::{self, Standing};
use bravebot_core::trust::TrustStore;
use bravebot_tui::bots_pane::{self, Focus, State};
use bravebot_tui::memory_view::{self, Shown};
use bravebot_tui::render::QUARANTINE_BAR;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::layout::Rect;
use std::path::Path;

fn row(definition: Option<&str>, home: &str, conversations: Vec<Conversation>) -> Row {
    Row {
        slug: "keeper".into(),
        name: "Keeper".into(),
        purpose: "keeps notes".into(),
        avatar: "keeper".into(),
        model: None,
        home: home.into(),
        definition: definition.map(str::to_string),
        session: None,
        conversations,
        last_home: None,
        archived: 0,
        retired: 0.0,
        created: 1.0,
        updated: 1.0,
    }
}

fn state_for(folder: &Path, definition: &str, text: &str, trust: TrustStore) -> State {
    std::fs::create_dir_all(folder.join(".bravebot/memory")).unwrap();
    std::fs::write(
        folder.join(format!(".bravebot/memory/{definition}.md")),
        text,
    )
    .unwrap();
    let mut state = State::listing(
        Listing {
            rows: vec![row(
                Some(definition),
                folder.to_str().unwrap(),
                vec![Conversation {
                    id: "11111111-1111-4111-8111-111111111111".into(),
                    directory: folder.to_str().unwrap().into(),
                }],
            )],
            ..Listing::default()
        },
        None,
    );
    state.set_focus(Focus::Panes);
    state.press(key(KeyCode::Tab));
    state.press(key(KeyCode::Tab));
    let folder_text = folder.to_str().unwrap().to_string();
    state.set_session_trust(Some(folder_text.into()), Some("keeper".into()), Some(trust));
    state
}

fn key(code: KeyCode) -> KeyEvent {
    KeyEvent::new(code, KeyModifiers::NONE)
}

fn drawn(state: &State) -> String {
    let width = 60u16;
    let height = 12u16;
    let mut terminal =
        ratatui::Terminal::new(ratatui::backend::TestBackend::new(width, height)).unwrap();
    terminal
        .draw(|frame| {
            bots_pane::draw(
                frame.buffer_mut(),
                Rect::new(0, 0, width, height),
                state,
                true,
            )
        })
        .unwrap();
    let buffer = terminal.backend().buffer();
    (0..buffer.area.height)
        .map(|row| {
            (0..buffer.area.width)
                .map(|column| buffer[(column, row)].symbol())
                .collect::<String>()
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn trust_everything(folder: &Path) -> TrustStore {
    let mut trust = bravebot_agent::workspace::trust_store(folder);
    trust.trust(".");
    trust
}

/// BOT-13. A memory the map does not trust is inside the margin, and one the map trusts is not.
/// The bytes are the same in both, so the margin is the map's.
#[test]
fn a_memory_left_untrusted_is_inside_the_margin_and_a_kept_one_is_not() {
    let scratch = tempfile::tempdir().unwrap();
    let folder = scratch.path().join("work");
    std::fs::create_dir_all(&folder).unwrap();
    let bytes = "notes the run wrote\nwith a bell \u{7}";
    let workspace = bravebot_agent::Workspace::new(&folder).unwrap();
    let key = format!(
        "{}/.bravebot/memory/keeper.md",
        bravebot_agent::workspace::key_of(workspace.root())
    );

    let mut trusting = trust_everything(workspace.root());
    let kept = state_for(&folder, "keeper", bytes, trusting.clone());
    let kept_screen = drawn(&kept);
    assert!(
        !kept_screen.contains(QUARANTINE_BAR),
        "a kept memory was drawn inside the margin:\n{kept_screen}"
    );
    assert!(kept_screen.contains("notes the run wrote"), "{kept_screen}");
    assert!(
        !kept_screen.contains('\u{7}'),
        "a control character was drawn as itself:\n{kept_screen}"
    );

    trusting.distrust(&key);
    let untrusted = state_for(&folder, "keeper", bytes, trusting);
    let screen = drawn(&untrusted);
    assert!(
        screen.contains(QUARANTINE_BAR),
        "an untrusted memory was drawn without the margin:\n{screen}"
    );
    assert!(screen.contains("notes the run wrote"), "{screen}");
}

/// BOT-13. With no session the map trusts nothing, so every memory is inside the margin.
#[test]
fn the_layout_with_no_session_draws_every_memory_inside_the_margin() {
    let scratch = tempfile::tempdir().unwrap();
    let folder = scratch.path().join("work");
    std::fs::create_dir_all(&folder).unwrap();
    let mut state = state_for(
        &folder,
        "keeper",
        "kept looking notes",
        TrustStore::new(&folder),
    );
    state.set_session_trust(None, None, None);
    let screen = drawn(&state);
    assert!(
        screen.contains(QUARANTINE_BAR),
        "a memory with no session was drawn without the margin:\n{screen}"
    );
}

/// BOT-13. A save from the view writes the memory and does not write a session record.
#[test]
fn a_save_from_the_view_leaves_the_session_record_as_it_was() {
    let scratch = tempfile::tempdir().unwrap();
    let folder = scratch.path().join("work");
    std::fs::create_dir_all(folder.join(".bravebot/memory")).unwrap();
    let memory = folder.join(".bravebot/memory/keeper.md");
    std::fs::write(&memory, "before").unwrap();
    let record = folder.join("session.json");
    std::fs::write(&record, "{\"front\":\"terminal\"}").unwrap();
    let before = std::fs::read(&record).unwrap();
    let shown = Shown {
        folder: folder.to_str().unwrap().into(),
        path: ".bravebot/memory/keeper.md".into(),
        text: "before".into(),
        standing: Standing::Kept,
        missing: false,
    };
    memory_view::save_from_editor(&shown, false, |_| Ok("after".into())).unwrap();
    assert_eq!(std::fs::read_to_string(&memory).unwrap(), "after");
    assert_eq!(std::fs::read(&record).unwrap(), before);

    let home = scratch.path().join("state");
    let workspace = bravebot_agent::Workspace::new(&folder).unwrap();
    let key = format!(
        "{}/.bravebot/memory/keeper.md",
        bravebot_agent::workspace::key_of(workspace.root())
    );
    let untrusted =
        memory::Record::new(&home, &bravebot_agent::workspace::key_of(workspace.root()));
    untrusted.keep(&key).unwrap();
    let named = untrusted.paths();
    let withheld = Shown {
        standing: Standing::Withheld,
        text: "after".into(),
        ..shown
    };
    memory_view::save_from_editor(&withheld, false, |_| Ok("still after".into())).unwrap();
    assert_eq!(
        untrusted.paths(),
        named,
        "the save rewrote the untrusted record"
    );
    let trusting = trust_everything(workspace.root());
    let loaded = |home: Option<&Path>| {
        memory_view::load(
            &row(Some("keeper"), folder.to_str().unwrap(), Vec::new()),
            &folder,
            &trusting,
            home,
        )
        .unwrap()
        .standing
    };
    assert_eq!(
        loaded(Some(&home)),
        Standing::Withheld,
        "a record that names the path was read as kept"
    );
    assert_eq!(
        loaded(None),
        Standing::Kept,
        "withholding did not come from the record"
    );
}

/// BOT-13, MEMORY-15. A memory the person withdrew is shown as withdrawn and inside the margin,
/// though the map trusts it, and goes back to kept and outside the margin once restored.
#[test]
fn a_withdrawn_memory_is_shown_as_withdrawn_inside_the_margin() {
    let scratch = tempfile::tempdir().unwrap();
    let folder = scratch.path().join("work");
    std::fs::create_dir_all(folder.join(".bravebot/memory")).unwrap();
    std::fs::write(folder.join(".bravebot/memory/keeper.md"), "kept notes").unwrap();
    let home = scratch.path().join("state");
    std::fs::create_dir_all(&home).unwrap();
    let workspace = bravebot_agent::Workspace::new(&folder).unwrap();
    let trusting = trust_everything(workspace.root());
    let row = row(Some("keeper"), folder.to_str().unwrap(), Vec::new());
    let margin_of = |shown: &Shown| {
        memory_view::lines(shown, 40).iter().any(|line| {
            line.spans
                .iter()
                .any(|span| span.content.contains(QUARANTINE_BAR))
        })
    };

    memory::withdraw(&workspace, &home, "keeper").unwrap();
    let withdrawn = memory_view::load(&row, &folder, &trusting, Some(&home)).unwrap();
    assert_eq!(withdrawn.standing, Standing::Withdrawn);
    assert!(
        margin_of(&withdrawn),
        "a withdrawn memory was drawn outside the margin"
    );

    memory::restore(&workspace, &home, "keeper").unwrap();
    let restored = memory_view::load(&row, &folder, &trusting, Some(&home)).unwrap();
    assert_eq!(restored.standing, Standing::Kept);
    assert!(
        !margin_of(&restored),
        "a restored memory was drawn inside the margin"
    );
}

/// BOT-13. A save while a turn of the bot runs is refused and writes nothing.
#[test]
fn a_save_while_a_turn_runs_is_refused() {
    let scratch = tempfile::tempdir().unwrap();
    let folder = scratch.path().join("work");
    std::fs::create_dir_all(folder.join(".bravebot/memory")).unwrap();
    let memory = folder.join(".bravebot/memory/keeper.md");
    std::fs::write(&memory, "before").unwrap();
    let shown = Shown {
        folder: folder.to_str().unwrap().into(),
        path: ".bravebot/memory/keeper.md".into(),
        text: "before".into(),
        standing: Standing::Kept,
        missing: false,
    };
    let refused = memory_view::save_from_editor(&shown, true, |_| Ok("after".into())).unwrap_err();
    assert!(refused.contains("in progress"), "{refused}");
    assert_eq!(std::fs::read_to_string(&memory).unwrap(), "before");
}

/// BOT-13. The size, the null and a file that moved are refused by the helper, from the path the
/// terminal calls and from the path the graphical front end calls.
#[test]
fn a_save_that_breaks_a_check_is_refused_by_the_helper() {
    let scratch = tempfile::tempdir().unwrap();
    let root = scratch.path();
    let path = ".bravebot/memory/keeper.md";
    std::fs::create_dir_all(root.join(".bravebot/memory")).unwrap();
    std::fs::write(root.join(path), "before").unwrap();
    let root = root.to_str().unwrap();

    let over = "x".repeat(65_537);
    assert!(bravebot_ui_files::replace_memory(root, path, &over, Some("before")).is_err());
    assert!(bravebot_ui_files::replace_memory(root, path, "has\0null", Some("before")).is_err());
    assert!(bravebot_ui_files::replace_memory(root, path, "after", Some("stale")).is_err());
    assert_eq!(
        std::fs::read_to_string(root.to_string() + "/" + path).unwrap(),
        "before"
    );

    let shown = Shown {
        folder: root.into(),
        path: path.into(),
        text: "before".into(),
        standing: Standing::Withheld,
        missing: false,
    };
    assert!(memory_view::save_from_editor(&shown, false, |_| Ok(over)).is_err());
    assert!(memory_view::save_from_editor(&shown, false, |_| Ok("has\0null".into())).is_err());
    std::fs::write(format!("{root}/{path}"), "moved").unwrap();
    assert!(memory_view::save_from_editor(&shown, false, |_| Ok("after".into())).is_err());
    assert_eq!(
        std::fs::read_to_string(format!("{root}/{path}")).unwrap(),
        "moved"
    );
}

/// BOT-13. A memory that is not there yet is created from the editor. A definition that is
/// missing, or that is not a slug, has no memory path and is not read.
#[test]
fn a_missing_memory_is_created_and_a_definition_that_is_not_a_slug_is_not_read() {
    let scratch = tempfile::tempdir().unwrap();
    let folder = scratch.path().join("work");
    std::fs::create_dir_all(&folder).unwrap();
    let home = folder.to_str().unwrap();
    let shown = Shown {
        folder: home.into(),
        path: ".bravebot/memory/keeper.md".into(),
        text: String::new(),
        standing: Standing::Empty,
        missing: true,
    };
    memory_view::save_from_editor(&shown, false, |_| Ok("first notes".into())).unwrap();
    assert_eq!(
        std::fs::read_to_string(folder.join(".bravebot/memory/keeper.md")).unwrap(),
        "first notes"
    );

    for definition in [None, Some("../x")] {
        let row = row(definition, home, Vec::new());
        assert!(memory_view::relative_path(&row).is_none(), "{definition:?}");
        assert!(
            memory_view::load(&row, &folder, &TrustStore::new(&folder), None).is_none(),
            "{definition:?}"
        );
    }
}

/// BOT-13. A refused save stays on screen when the memory is taller than the pane.
#[test]
fn a_refused_save_stays_on_screen_when_the_memory_fills_the_pane() {
    let scratch = tempfile::tempdir().unwrap();
    let folder = scratch.path().join("work");
    let text = "line\n".repeat(40);
    let mut state = state_for(&folder, "keeper", &text, TrustStore::new(&folder));
    state.say("the save was refused".into());
    let screen = drawn(&state);
    assert!(
        screen.contains("the save was refused"),
        "the refusal was cut off:\n{screen}"
    );
}

/// BOT-13. The open session's map covers that bot in that folder. Another folder, and another
/// bot in the same folder, take a map that trusts nothing.
#[test]
fn another_bots_memory_does_not_take_the_open_sessions_map() {
    let scratch = tempfile::tempdir().unwrap();
    let open = scratch.path().join("open");
    let other = scratch.path().join("other");
    std::fs::create_dir_all(open.join(".bravebot/memory")).unwrap();
    std::fs::create_dir_all(other.join(".bravebot/memory")).unwrap();
    std::fs::write(open.join(".bravebot/memory/keeper.md"), "keeper notes").unwrap();
    std::fs::write(open.join(".bravebot/memory/scout.md"), "scout notes").unwrap();
    std::fs::write(other.join(".bravebot/memory/keeper.md"), "other notes").unwrap();
    let mut scout = row(Some("scout"), open.to_str().unwrap(), Vec::new());
    scout.slug = "scout".into();
    scout.name = "Scout".into();
    let mut state = State::listing(
        Listing {
            rows: vec![
                row(Some("keeper"), open.to_str().unwrap(), Vec::new()),
                scout,
                row(Some("keeper"), other.to_str().unwrap(), Vec::new()),
            ],
            ..Listing::default()
        },
        None,
    );
    state.set_focus(Focus::Panes);
    state.press(key(KeyCode::Tab));
    state.press(key(KeyCode::Tab));
    state.set_session_trust(
        Some(open.clone()),
        Some("keeper".into()),
        Some(trust_everything(&other)),
    );

    let own = drawn(&state);
    assert!(
        !own.contains(QUARANTINE_BAR),
        "the open bot's own memory did not take the session map:\n{own}"
    );
    assert!(own.contains("keeper notes"), "{own}");

    state.press(key(KeyCode::Down));
    let same_folder = drawn(&state);
    assert!(
        same_folder.contains(QUARANTINE_BAR),
        "another bot in the same folder took the open session's map:\n{same_folder}"
    );
    assert!(same_folder.contains("scout notes"), "{same_folder}");

    state.press(key(KeyCode::Down));
    let elsewhere = drawn(&state);
    assert!(
        elsewhere.contains(QUARANTINE_BAR),
        "the other folder used the open session's map:\n{elsewhere}"
    );
    assert!(elsewhere.contains("other notes"), "{elsewhere}");
}

fn undo_memory(
    workspace: &bravebot_agent::Workspace,
    memory: &Path,
    home: Option<&Path>,
    target_trusts: bool,
) -> Vec<std::path::PathBuf> {
    let mut current = bravebot_agent::workspace::trust_store(workspace.root());
    current.trust(".");
    let mut target = current.clone();
    if !target_trusts {
        let key = format!(
            "{}/.bravebot/memory/keeper.md",
            bravebot_agent::workspace::key_of(workspace.root())
        );
        target.distrust(&key);
    }
    bravebot_agent::rewind::restore(
        workspace,
        vec![bravebot_agent::workspace::Backup {
            mode: None,
            kept: false,
            path: memory.to_path_buf(),
            was: bravebot_agent::workspace::Before::Bytes(b"old untrusted notes".to_vec()),
            captured_trust: bravebot_core::label::Integrity::Untrusted,
        }],
        &mut current,
        &target,
        &mut None,
        home,
        &mut bravebot_agent::confirm::ApproveWrites,
    )
}

/// BOT-14. `/undo` puts a memory file back through the same restore a write is recorded by.
/// Bytes the map will not trust are not put back when nothing can record them. Where a state
/// directory can record them, they go back and the record names the memory, so the next session
/// does not read them as trusted.
#[test]
fn an_undo_over_the_memory_file_does_not_put_back_bytes_the_map_would_not_trust() {
    let scratch = tempfile::tempdir().unwrap();
    let folder = scratch.path().join("work");
    std::fs::create_dir_all(folder.join(".bravebot/memory")).unwrap();
    let memory = folder.join(".bravebot/memory/keeper.md");
    std::fs::write(&memory, "now").unwrap();
    let workspace = bravebot_agent::Workspace::new(&folder).unwrap();

    let refused = undo_memory(&workspace, &memory, None, true);
    assert_eq!(refused, vec![memory.clone()]);
    assert_eq!(
        std::fs::read(&memory).unwrap(),
        b"now",
        "untrusted bytes were put back with nowhere to record them"
    );

    let home = scratch.path().join("state");
    std::fs::create_dir_all(&home).unwrap();
    let refused = undo_memory(&workspace, &memory, Some(&home), false);
    assert!(
        refused.is_empty(),
        "bytes a record can hold were refused: {refused:?}"
    );
    assert_eq!(std::fs::read(&memory).unwrap(), b"old untrusted notes");
    let key = format!(
        "{}/.bravebot/memory/keeper.md",
        bravebot_agent::workspace::key_of(workspace.root())
    );
    assert_eq!(
        memory::Record::new(&home, &bravebot_agent::workspace::key_of(workspace.root())).paths(),
        [key],
        "bytes the map does not trust went back without a record"
    );
}
