//! BOT-13 and BOT-14, as the panes and the helper decide them.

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
    state.set_session_trust(Some(trust));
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
    let mut trust = TrustStore::new(folder);
    trust.trust(".");
    trust
}

/// BOT-13. A memory a run left untrusted is inside the margin, and one whose standing is Kept
/// is not. The bytes are the same in both, so the margin is the standing's.
#[test]
fn a_memory_left_untrusted_is_inside_the_margin_and_a_kept_one_is_not() {
    let scratch = tempfile::tempdir().unwrap();
    let folder = scratch.path().join("work");
    std::fs::create_dir_all(&folder).unwrap();
    let bytes = "notes the run wrote\nwith a bell \u{7}";
    let home = scratch.path().join("state");
    std::fs::create_dir_all(&home).unwrap();
    let workspace = bravebot_agent::Workspace::new(&folder).unwrap();
    let key = format!(
        "{}/.bravebot/memory/keeper.md",
        bravebot_agent::workspace::key_of(workspace.root())
    );
    memory::Record::new(&home, &bravebot_agent::workspace::key_of(workspace.root()))
        .keep(&key)
        .unwrap();

    let mut trusting = trust_everything(&folder);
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
    let _ = home;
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
    state.set_session_trust(None);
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

fn undo_memory(
    workspace: &bravebot_agent::Workspace,
    memory: &Path,
    home: Option<&Path>,
    target_trusts: bool,
) -> Vec<std::path::PathBuf> {
    let mut current = TrustStore::new(workspace.root());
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
