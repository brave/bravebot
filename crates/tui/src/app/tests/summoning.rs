//! ADDRESS-2 and MEMORY-14 in the terminal: an `@` offers the definitions a message may be
//! addressed to ahead of the files, a pick leaves a marker in the line and addresses the message the
//! way `/agent` does, and taking the marker out takes the pick away.

use super::*;

fn rows() -> Vec<bravebot_mentions::Entry> {
    vec![
        bravebot_mentions::definition_entry("lantern", "Keeps the lights."),
        bravebot_mentions::definition_entry("reviewer", "Reviews a diff."),
    ]
}

/// A session over a directory holding one file, with the definitions held as the loop holds them
/// once a reference is being typed, and `typed` in the box.
fn typing(name: &str, typed: &str) -> (Session, std::path::PathBuf) {
    let root = crate::testutil::scratch_dir(&format!("bravebot-summoning-{name}"));
    std::fs::create_dir_all(&root).expect("scratch");
    std::fs::write(root.join("lantern-notes.md"), "text").expect("a file");
    let mut session = Session::new("none").in_workspace(&root);
    type_line(&mut session, typed);
    session.settle_definitions(rows);
    (session, root)
}

/// The screen the session draws, one string per row.
fn screen(session: &mut Session) -> Vec<String> {
    let buffer = drawn(session);
    let area = buffer.area;
    (area.top()..area.bottom())
        .map(|y| {
            (area.left()..area.right())
                .map(|x| buffer[(x, y)].symbol())
                .collect::<String>()
        })
        .collect()
}

/// ADDRESS-2. Rejects: the definitions left out of the list, listed after the files, or drawn
/// without what each is for.
#[test]
fn the_definitions_are_listed_ahead_of_the_files_with_what_each_is_for() {
    let (mut session, root) = typing("the_definitions_are_listed_ahead_of_the_", "ask @l");
    let rows = screen(&mut session);
    let at = |needle: &str| rows.iter().position(|row| row.contains(needle));
    let definition = at("Keeps the lights.").expect("the definition is not drawn");
    assert!(rows[definition].contains("lantern"), "{rows:?}");
    let file = at("lantern-notes.md")
        .unwrap_or_else(|| panic!("the file is not drawn: {rows:#?} {:?}", session.offered()));
    assert!(definition < file, "the file is listed first: {rows:?}");
    std::fs::remove_dir_all(&root).ok();
}

/// ADDRESS-2. Rejects: a word that holds no definition's name offering one.
#[test]
fn a_word_holding_no_name_offers_no_definition() {
    let (session, root) = typing("a_word_holding_no_name_offers_no_definit", "ask @zzz");
    assert!(matches!(session.offered(), crate::state::Offered::Nothing));
    std::fs::remove_dir_all(&root).ok();
}

/// MEMORY-14. Rejects: a pick naming the definition in the line as a file, or leaving the word
/// half typed, or sending on the first Enter.
#[test]
fn picking_a_definition_writes_its_marker_and_names_no_file() {
    let (mut session, root) = typing("picking_a_definition_writes_its_marker_a", "@l");
    assert_eq!(
        handle_key(&mut session, key(KeyCode::Enter)),
        Action::Redraw,
        "Enter on a row picks it and sends nothing"
    );
    assert_eq!(session.input(), "[@lantern] ");
    assert!(session.pick_stands());
    assert!(
        bravebot_mentions::referenced(session.input()).is_empty(),
        "the marker names a file"
    );
    std::fs::remove_dir_all(&root).ok();
}

/// ADDRESS-2: the line takes the road `/agent <name> <task>` takes, with the marker taken out of
/// the task. Rejects: the marker reaching the task, or the box keeping the line.
#[test]
fn a_picked_definition_addresses_the_line_as_the_agent_command_does() {
    let (mut session, root) = typing("a_picked_definition_addresses_the_line_a", "@l");
    handle_key(&mut session, key(KeyCode::Enter));
    type_line(&mut session, "what changed?");

    assert_eq!(
        handle_key(&mut session, key(KeyCode::Enter)),
        Action::Address(
            "lantern what changed?".to_string(),
            Vec::new(),
            Vec::new(),
            crate::state::NamesFrom::the_line_in_a_test("[@lantern] what changed?")
        )
    );
    assert!(session.input().is_empty());
    assert!(!session.pick_stands(), "the pick outlived the line");
    std::fs::remove_dir_all(&root).ok();
}

/// A marker typed or pasted after the line it belonged to was sent is words, as a dropped file's
/// is (DROP-6). Rejects: a pick that outlives its line addressing the next one.
#[test]
fn a_marker_typed_after_the_line_was_sent_addresses_nothing() {
    let (mut session, root) = typing("a_marker_typed_after_the_line_was_sent_a", "@l");
    handle_key(&mut session, key(KeyCode::Enter));
    type_line(&mut session, "first");
    handle_key(&mut session, key(KeyCode::Enter));

    type_line(&mut session, "[@lantern] again");
    assert!(!session.pick_stands());
    assert_eq!(
        handle_key(&mut session, key(KeyCode::Enter)),
        Action::Submit("[@lantern] again".to_string())
    );
    std::fs::remove_dir_all(&root).ok();
}

/// MEMORY-14. Rejects: a line whose marker was deleted still addressing the definition: the marker
/// is what says the pick stands.
#[test]
fn taking_the_marker_out_sends_an_ordinary_prompt() {
    let (mut session, root) = typing("taking_the_marker_out_sends_an_ordinary_", "@l");
    handle_key(&mut session, key(KeyCode::Enter));
    type_line(&mut session, "what changed?");
    handle_key(&mut session, key(KeyCode::Home));
    for _ in 0.."[@lantern] ".len() {
        handle_key(&mut session, key(KeyCode::Delete));
    }
    assert_eq!(session.input(), "what changed?");

    assert!(!session.pick_stands());
    assert_eq!(
        handle_key(&mut session, key(KeyCode::Enter)),
        Action::Submit("what changed?".to_string())
    );
    std::fs::remove_dir_all(&root).ok();
}

/// A pick staged at rest and sent while a turn runs waits as the `/agent` line it is, and
/// addresses the definition when the turn ends, not the turn running. Rejects: the marker queued as
/// a prompt, or the running turn addressed.
#[test]
fn a_picked_line_waits_as_an_agent_command_and_addresses_the_turn_after() {
    let (mut session, root) = typing("a_picked_line_waits_as_an_agent_command_", "@l");
    handle_key(&mut session, key(KeyCode::Enter));
    type_line(&mut session, "check it");
    session.status = crate::state::Status::Working;

    handle_key_while_working(&mut session, key(KeyCode::Enter));
    assert!(session.input().is_empty(), "the line was not taken");
    assert!(
        session.take_addressing().is_none(),
        "the turn already running was addressed"
    );

    session.complete("answered", Vec::new(), 0);
    assert_eq!(
        queued_next(&mut session),
        Some(Action::Address(
            "lantern check it".to_string(),
            Vec::new(),
            Vec::new(),
            crate::state::NamesFrom::the_line_in_a_test("/agent lantern check it")
        ))
    );
    std::fs::remove_dir_all(&root).ok();
}

/// A line holds one pick, so taking a second replaces the first. Rejects: the first marker staying
/// in the line, or Enter sending the first name.
#[test]
fn a_second_definition_picked_replaces_the_first_and_only_it_is_sent() {
    let (mut session, root) = typing(
        "a_second_definition_picked_replaces_the_",
        "review the diff @l",
    );
    handle_key(&mut session, key(KeyCode::Enter));
    assert_eq!(session.input(), "review the diff [@lantern] ");

    type_line(&mut session, "@rev");
    session.settle_definitions(rows);
    assert_eq!(
        handle_key(&mut session, key(KeyCode::Enter)),
        Action::Redraw,
        "Enter on the second row sent the line the first pick stood for"
    );
    assert_eq!(session.input(), "review the diff [@reviewer] ");

    assert_eq!(
        handle_key(&mut session, key(KeyCode::Enter)),
        Action::Address(
            "reviewer review the diff".to_string(),
            Vec::new(),
            Vec::new(),
            crate::state::NamesFrom::the_line_in_a_test("review the diff [@reviewer] ")
        )
    );
    std::fs::remove_dir_all(&root).ok();
}

/// NAME-14. A definition is offered for the `@` word written in front of text already in the box,
/// and picking it replaces that word, keeps the text after it, and leaves the caret after the
/// marker's space. Rejects: nothing offered while text follows the caret, the pick replacing the
/// last word of the line (`this`), or the text after the caret dropped.
#[test]
fn a_definition_is_offered_and_picked_in_front_of_text() {
    let (mut session, root) = typing("a_definition_is_picked_before_text", "explain this");
    handle_key(&mut session, key(KeyCode::Home));
    type_line(&mut session, "@l");
    session.settle_definitions(rows);

    let offered = session.offered();
    assert!(
        matches!(&offered, crate::state::Offered::Files(entries)
            if entries.first().is_some_and(|entry| entry.path == "lantern")),
        "{offered:?}"
    );

    assert_eq!(
        handle_key(&mut session, key(KeyCode::Enter)),
        Action::Redraw,
        "Enter on the row picks it and sends nothing"
    );
    assert_eq!(session.input(), "[@lantern] explain this");
    assert_eq!(session.caret(), "[@lantern] ".len());
    assert!(session.pick_stands());
    std::fs::remove_dir_all(&root).ok();
}

/// NAME-14. A second pick takes the first one's marker out of the line wherever it is: from the
/// text before the word, and from the text after the caret. Rejects: the first marker staying in
/// the line beside the second, or the text around it lost with it.
#[test]
fn a_second_pick_removes_the_first_marker_from_the_text_before_or_after_the_caret() {
    // The marker is in the text before the word, and text follows the caret.
    let (mut session, root) = typing("a_second_pick_removes_a_marker_before", "@l");
    handle_key(&mut session, key(KeyCode::Enter));
    type_line(&mut session, "ask @rev now");
    for _ in 0.." now".len() {
        handle_key(&mut session, key(KeyCode::Left));
    }
    session.settle_definitions(rows);
    assert_eq!(
        handle_key(&mut session, key(KeyCode::Enter)),
        Action::Redraw
    );
    assert_eq!(session.input(), "ask [@reviewer] now");
    assert_eq!(session.caret(), "ask [@reviewer] ".len());
    assert!(session.pick_stands());
    std::fs::remove_dir_all(&root).ok();

    // The marker is in the text after the caret.
    let (mut session, root) = typing("a_second_pick_removes_a_marker_after", "@l");
    handle_key(&mut session, key(KeyCode::Enter));
    type_line(&mut session, "review the diff");
    handle_key(&mut session, key(KeyCode::Home));
    type_line(&mut session, "@rev");
    session.settle_definitions(rows);
    assert_eq!(session.input(), "@rev[@lantern] review the diff");
    assert_eq!(
        handle_key(&mut session, key(KeyCode::Enter)),
        Action::Redraw
    );
    assert_eq!(session.input(), "[@reviewer] review the diff");
    assert_eq!(session.caret(), "[@reviewer] ".len());
    assert_eq!(
        handle_key(&mut session, key(KeyCode::Enter)),
        Action::Address(
            "reviewer review the diff".to_string(),
            Vec::new(),
            Vec::new(),
            crate::state::NamesFrom::the_line_in_a_test("[@reviewer] review the diff")
        )
    );
    std::fs::remove_dir_all(&root).ok();
}

/// Shift-Enter starts a line, so with a pick staged it leaves the box as typed, marker and all, and
/// keeps the pick, while a turn is idle or running. Rejects: Shift-Enter sending the line as the
/// `/agent` line it stands for.
#[test]
fn shift_enter_on_a_picked_definition_starts_a_line_and_keeps_the_pick() {
    let shift_enter = || KeyEvent::new(KeyCode::Enter, KeyModifiers::SHIFT);
    for working in [false, true] {
        let (mut session, root) = typing("shift_enter_on_a_picked_definition_star", "@l");
        handle_key(&mut session, key(KeyCode::Enter));
        type_line(&mut session, "check it");

        if working {
            session.status = crate::state::Status::Working;
            handle_key_while_working(&mut session, shift_enter());
        } else {
            handle_key(&mut session, shift_enter());
        }
        assert_eq!(
            session.input(),
            "[@lantern] check it\n",
            "working: {working}"
        );
        assert!(session.pick_stands(), "working: {working}");

        session.status = crate::state::Status::Idle;
        assert_eq!(
            handle_key(&mut session, key(KeyCode::Enter)),
            Action::Address(
                "lantern check it".to_string(),
                Vec::new(),
                Vec::new(),
                crate::state::NamesFrom::the_line_in_a_test("[@lantern] check it\n")
            ),
            "working: {working}"
        );
        std::fs::remove_dir_all(&root).ok();
    }
}

/// A pick sent at rest is remembered as the `/agent` line it addresses, the form a pick queued
/// mid-turn is remembered as, so Up brings back a command and not the marker. Rejects: the marker
/// in the history, or the pick left out of it.
#[test]
fn a_picked_definition_is_remembered_as_the_agent_line_it_addresses() {
    let (mut session, root) = typing("a_picked_definition_is_remembered_as_the", "@l");
    handle_key(&mut session, key(KeyCode::Enter));
    type_line(&mut session, "what changed?");
    handle_key(&mut session, key(KeyCode::Enter));

    let remembered: Vec<&str> = session
        .history
        .entries()
        .iter()
        .map(|entry| entry.prompt.as_str())
        .collect();
    assert_eq!(remembered, ["/agent lantern what changed?"]);
    std::fs::remove_dir_all(&root).ok();
}
