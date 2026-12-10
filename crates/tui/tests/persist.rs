//! History must survive a restart, which is the whole point of storing it.
//!
//! Uses a temporary HOME so the developer's own history is never read or written.

use bravebot_session::store;
use bravebot_session::store::Entry;
use std::sync::Mutex;

/// The prompts of what was read back, which is what these tests are about.
///
/// When each was sent and where from are stored beside them and checked where that is the point;
/// everywhere else they are noise around the question of whether the prompt survived.
fn prompts(entries: &[Entry]) -> Vec<&str> {
    entries.iter().map(|entry| entry.prompt.as_str()).collect()
}

/// A prompt sent now from nowhere in particular.
fn sent(prompt: &str) -> Entry {
    Entry::sent(prompt, None)
}

/// One lock for the whole file, not one per test.
///
/// `HOME` is process-wide, so every test here contends for the same thing. A mutex declared
/// inside each function would be a different mutex, and two tests would then be free to run at
/// once and see each other's HOME.
static HOME_LOCK: Mutex<()> = Mutex::new(());

/// A listener standing in for the proxy `HTTPS_PROXY` names, so a request this process makes shows
/// up as a connection without a network.
///
/// The transport reads the variable once for the process, so every test that takes the home sets
/// it first: one that ran earlier without it would fix the transport on the real network.
/// `127.0.0.1` is spelled out because `localhost` does not resolve on every host these run on.
fn proxy_listener() -> &'static std::net::TcpListener {
    static LISTENER: std::sync::OnceLock<std::net::TcpListener> = std::sync::OnceLock::new();
    LISTENER.get_or_init(|| {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind a listener");
        listener.set_nonblocking(true).expect("a polling listener");
        let port = listener.local_addr().expect("an address").port();
        // SAFETY: this runs once, under the lock `with_temp_home` holds, before any request.
        unsafe { std::env::set_var("HTTPS_PROXY", format!("http://127.0.0.1:{port}")) };
        listener
    })
}

/// Whether a connection reaches the listener within `wait`.
fn connected_within(listener: &std::net::TcpListener, wait: std::time::Duration) -> bool {
    let deadline = std::time::Instant::now() + wait;
    while std::time::Instant::now() < deadline {
        if listener.accept().is_ok() {
            return true;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    false
}

/// Point HOME at a scratch directory for the duration of the closure.
fn with_temp_home<T>(name: &str, body: impl FnOnce() -> T) -> T {
    let _guard = HOME_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    proxy_listener();

    let dir = std::env::temp_dir().join(format!("bravebot-home-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("scratch home");

    let previous = std::env::var_os("HOME");
    // SAFETY: single-threaded within the lock, and restored before returning.
    unsafe { std::env::set_var("HOME", &dir) };
    unsafe { std::env::remove_var("BRAVEBOT_HOME") };

    let result = body();

    match previous {
        Some(value) => unsafe { std::env::set_var("HOME", value) },
        None => unsafe { std::env::remove_var("HOME") },
    }
    let _ = std::fs::remove_dir_all(&dir);
    result
}

#[test]
fn an_appended_prompt_is_read_back_next_session() {
    with_temp_home("append", || {
        assert!(store::load_history().is_empty(), "started with history");

        store::append_history(&sent("what does this do?"));
        store::append_history(&sent("and this?"));

        // A fresh load is what the next session does.
        assert_eq!(
            prompts(&store::load_history()),
            ["what does this do?", "and this?"]
        );
    });
}

/// The directory is created on demand, so a first run works with no setup.
#[test]
fn the_directory_is_created_on_first_write() {
    with_temp_home("mkdir", || {
        let dir = store::directory().expect("a home");
        assert!(!dir.exists(), "the directory existed already");

        store::append_history(&sent("first ever prompt"));
        assert!(dir.exists(), "the directory was not created");
        assert_eq!(prompts(&store::load_history()), ["first ever prompt"]);
    });
}

/// A multi-line prompt is the case a line-based file gets wrong, so it is checked through the
/// filesystem rather than only through the encoder.
#[test]
fn a_multiline_prompt_survives_a_round_trip_on_disk() {
    with_temp_home("multiline", || {
        let prompt = "explain this:\n\nfn main() {\n    println!(\"hi\");\n}";
        store::append_history(&sent(prompt));
        assert_eq!(prompts(&store::load_history()), [prompt]);
    });
}

/// Saving replaces the file, which is how a cancelled prompt is dropped.
#[test]
fn saving_replaces_what_was_stored() {
    with_temp_home("save", || {
        store::append_history(&sent("one"));
        store::append_history(&sent("two"));
        store::append_history(&sent("three"));

        store::save_history(&[sent("one"), sent("two")]);
        assert_eq!(prompts(&store::load_history()), ["one", "two"]);
    });
}

/// The file cannot grow without bound, and the newest entries are the ones kept.
#[test]
fn the_stored_history_is_capped() {
    with_temp_home("cap", || {
        let entries: Vec<Entry> = (0..1_500)
            .map(|n| Entry::sent(format!("prompt {n}"), None))
            .collect();
        store::save_history(&entries);

        let loaded = store::load_history();
        assert_eq!(loaded.len(), 1_000);
        assert_eq!(loaded.last().unwrap().prompt, "prompt 1499");
        assert_eq!(loaded.first().unwrap().prompt, "prompt 500");
    });
}

/// Appending never rewrites the file, so a history that grew one prompt at a time is longer than
/// the cap on disk and is cut when it is read.
#[test]
fn a_history_grown_by_appending_is_capped_when_read() {
    with_temp_home("cap-append", || {
        for n in 0..1_200 {
            store::append_history(&sent(&format!("prompt {n}")));
        }

        let loaded = store::load_history();
        assert_eq!(loaded.len(), 1_000);
        assert_eq!(loaded.first().unwrap().prompt, "prompt 200");
        assert_eq!(loaded.last().unwrap().prompt, "prompt 1199");
    });
}

/// A hand-edited or corrupt file must not stop a session starting.
#[test]
fn a_corrupt_file_reads_as_no_history() {
    with_temp_home("corrupt", || {
        let dir = store::directory().expect("a home");
        std::fs::create_dir_all(&dir).expect("dir");
        // Invalid UTF-8, which `read_to_string` refuses.
        std::fs::write(dir.join("history"), [0xff, 0xfe, 0x00]).expect("write");

        assert!(
            store::load_history().is_empty(),
            "a corrupt file was parsed"
        );
    });
}

/// With nowhere to store anything, every operation is a no-op rather than a failure.
///
/// Every variable the platform states a profile directory in is cleared, not `HOME` alone: one left
/// set would answer, and this would be writing the developer's own history file while asking what
/// happens when there is nowhere to write.
#[test]
fn no_home_directory_is_not_an_error() {
    let _guard = HOME_LOCK.lock().unwrap_or_else(|e| e.into_inner());

    let previous: Vec<_> = bravebot_agent::home::PROFILE_VARIABLES
        .iter()
        .map(|variable| (variable, std::env::var_os(variable)))
        .collect();
    for (variable, _) in &previous {
        unsafe { std::env::remove_var(variable) };
    }

    assert!(store::directory().is_none());
    assert!(store::load_history().is_empty());
    // Must not panic.
    store::append_history(&sent("nowhere to go"));
    store::save_history(&[sent("nor here")]);

    for (variable, value) in previous {
        if let Some(value) = value {
            unsafe { std::env::set_var(variable, value) };
        }
    }
}

/// The session reads what an earlier one wrote, which is the feature end to end.
#[test]
fn a_session_recalls_a_prompt_stored_by_an_earlier_session() {
    with_temp_home("session", || {
        // An earlier session left this behind.
        store::append_history(&sent("a question from before"));

        let mut session = bravebot_tui::state::Session::new("test").with_stored_history();
        // Up in a session that has sent nothing walks what earlier sessions stored.
        session.recall_older();

        assert_eq!(session.input(), "a question from before");
        assert_eq!(session.history.position(), Some((1, 1)));
        assert_eq!(session.history.next_scope(), None);
    });
}

/// And what this session sends is there for the next one.
#[test]
fn a_prompt_sent_now_is_stored_for_next_time() {
    with_temp_home("session-write", || {
        let mut session = bravebot_tui::state::Session::new("test").with_stored_history();
        for c in "asked now".chars() {
            session.type_char(c);
        }
        session.submit().expect("submitted");

        assert_eq!(prompts(&store::load_history()), ["asked now"]);
    });
}

/// The search shows an age beside every prompt and narrows to one workspace, and neither survives
/// a restart unless the file holds them.
#[test]
fn when_and_where_a_prompt_was_sent_outlive_the_session() {
    with_temp_home("session-recorded", || {
        let mut session = bravebot_tui::state::Session::new("test")
            .in_workspace("/work/here")
            .with_stored_history();
        for c in "asked here".chars() {
            session.type_char(c);
        }
        session.submit().expect("submitted");

        let stored = store::load_history();
        assert_eq!(prompts(&stored), ["asked here"]);
        assert_eq!(stored[0].project.as_deref(), Some("/work/here"));
        assert!(stored[0].at.is_some(), "no time was stored");
    });
}

/// A history written before either was kept is still somebody's history, and it is the one file
/// here whose loss they would notice.
#[test]
fn a_history_from_an_older_version_is_still_read() {
    with_temp_home("session-older", || {
        let dir = store::directory().expect("a home");
        std::fs::create_dir_all(&dir).expect("dir");
        std::fs::write(
            dir.join("history"),
            "a question from before
",
        )
        .expect("write");

        let mut session = bravebot_tui::state::Session::new("test").with_stored_history();
        session.recall_older();
        assert_eq!(session.input(), "a question from before");
    });
}

/// A cancelled prompt must not be left on disk: it went back into the input box.
#[test]
fn a_cancelled_prompt_is_removed_from_the_stored_history() {
    with_temp_home("session-cancel", || {
        let mut session = bravebot_tui::state::Session::new("test").with_stored_history();
        for c in "abandoned".chars() {
            session.type_char(c);
        }
        let prompt = session.submit().expect("submitted");
        assert_eq!(prompts(&store::load_history()), ["abandoned"]);

        session.restore(prompt);
        assert!(
            store::load_history().is_empty(),
            "the cancelled prompt stayed on disk"
        );
    });
}

/// History, session records, and the user's skills all live in one directory. Two definitions of
/// where that is would drift, and the interface would write its state somewhere the agent never
/// looks.
#[test]
fn the_interface_and_the_agent_agree_on_where_home_is() {
    with_temp_home("agreement", || {
        assert_eq!(store::directory(), bravebot_agent::home::directory());
        assert!(store::directory().is_some(), "no home was found at all");
    });
}

/// The theme choice outlives the session that made it, the same way the model choice does.
#[test]
fn a_chosen_theme_is_read_back_next_session() {
    with_temp_home("theme", || {
        assert_eq!(store::load_theme(), None, "started with a theme");
        store::save_theme("nord");
        assert_eq!(store::load_theme().as_deref(), Some("nord"));
    });
}

/// Whether the panel was left open outlives the session, so somebody who keeps it open is not
/// pressing its key at every start, and closing it is a choice that stays made.
#[test]
fn whether_the_panel_was_left_open_is_read_back_next_session() {
    with_temp_home("panel", || {
        assert_eq!(store::load_panel(), None, "started with a choice");
        store::save_panel(true);
        assert_eq!(store::load_panel(), Some(true));
        store::save_panel(false);
        assert_eq!(store::load_panel(), Some(false));
    });
}

/// The press is what writes the choice, and a file that says neither word is no choice: a panel
/// opened by a file somebody edited by hand would take 36 columns nobody asked to give up.
#[test]
fn a_press_opens_the_next_session_too_and_a_corrupt_choice_leaves_it_closed() {
    with_temp_home("panel-press", || {
        let wide = bravebot_tui::state::Laid {
            columns: 120,
            ..bravebot_tui::state::Laid::default()
        };
        let mut session = bravebot_tui::state::Session::new("test").with_stored_history();
        session.adopt_panel();
        assert!(
            !session.panel_open(),
            "the panel was open with nothing chosen"
        );
        session.note_layout(wide);
        session.toggle_panel();

        let mut next = bravebot_tui::state::Session::new("test").with_stored_history();
        next.adopt_panel();
        assert!(
            next.panel_open(),
            "the press was not read back next session"
        );

        let file = store::directory().expect("a home").join("panel");
        std::fs::write(&file, "opened\n").expect("write the choice");
        let mut corrupt = bravebot_tui::state::Session::new("test").with_stored_history();
        corrupt.adopt_panel();
        assert!(!corrupt.panel_open(), "a corrupt choice opened the panel");
    });
}

/// A press that closes the panel is written too, so a person who closed one the last session left
/// open finds it closed at the next start. Only the opening press writing the choice would leave the
/// file saying `open` for good.
#[test]
fn a_press_that_closes_the_panel_is_read_back_next_session() {
    with_temp_home("panel-close-press", || {
        let wide = bravebot_tui::state::Laid {
            columns: 120,
            ..bravebot_tui::state::Laid::default()
        };
        let mut session = bravebot_tui::state::Session::new("test").with_stored_history();
        session.note_layout(wide);
        session.toggle_panel();
        assert!(session.panel_open(), "the first press did not open it");
        session.toggle_panel();
        assert!(!session.panel_open(), "the second press did not close it");

        let mut next = bravebot_tui::state::Session::new("test").with_stored_history();
        next.adopt_panel();
        assert!(
            !next.panel_open(),
            "the press that closed the panel was not read back next session"
        );
        assert_eq!(store::load_panel(), Some(false));
    });
}

/// A session that persists is what keeps the sections of the panel that were turned off, and the
/// next one reads them. A session that does not persist writes nothing, so a test or a private
/// run leaves the person's own choice alone. The panel's own file is the press's and not this one's.
/// Turning the last one back on replaces the choice with none rather than leaving it standing.
#[test]
fn the_sections_turned_off_are_read_back_next_session_and_turning_them_on_replaces_them() {
    use bravebot_tui::panel::{Section, Sections};
    with_temp_home("sidebar", || {
        let adopted = || {
            let mut next = bravebot_tui::state::Session::new("test").with_stored_history();
            next.adopt_panel();
            next.panel_sections()
        };
        assert_eq!(store::load_sidebar(), None, "started with a choice");

        let mut unsaved = bravebot_tui::state::Session::new("test");
        unsaved.set_panel_sections(Sections::default().toggled(Section::Plan));
        assert_eq!(
            store::load_sidebar(),
            None,
            "a session that does not persist wrote"
        );

        let mut session = bravebot_tui::state::Session::new("test").with_stored_history();
        session.adopt_panel();
        let two = Sections::default()
            .toggled(Section::Plan)
            .toggled(Section::McpServers);
        session.set_panel_sections(two);
        assert_eq!(
            store::load_sidebar(),
            Some(vec!["mcp-servers".to_string(), "plan".to_string()])
        );
        assert_eq!(adopted(), two, "the choice was not read back next session");
        let mut unsaved_next = bravebot_tui::state::Session::new("test");
        unsaved_next.adopt_panel();
        assert_eq!(
            unsaved_next.panel_sections(),
            Sections::default(),
            "a session that does not persist read the person's choice"
        );
        assert_eq!(
            store::load_panel(),
            None,
            "a toggle wrote the panel's own file"
        );

        session.set_panel_sections(Sections::default().toggled(Section::Files));
        assert_eq!(adopted(), Sections::default().toggled(Section::Files));

        session.set_panel_sections(Sections::default());
        assert_eq!(store::load_sidebar(), Some(Vec::new()));
        assert_eq!(
            adopted(),
            Sections::default(),
            "an earlier choice outlived the last toggle"
        );
    });
}

/// The Worktree section turned off is kept under the id `worktree` and read back next session, and
/// a file written before the section existed, which does not name it, leaves it drawn.
///
/// Rejects: an id other than `worktree` (a heading or a variant name), a choice that is not read
/// back, a file without the id that turns the section off, and a flag that turns off another.
#[test]
fn the_worktree_section_turned_off_is_kept_by_its_id_and_an_older_file_leaves_it_on() {
    use bravebot_tui::panel::{Section, Sections};
    with_temp_home("sidebar-worktree", || {
        let adopted = || {
            let mut next = bravebot_tui::state::Session::new("test").with_stored_history();
            next.adopt_panel();
            next.panel_sections()
        };
        let mut session = bravebot_tui::state::Session::new("test").with_stored_history();
        session.adopt_panel();
        session.set_panel_sections(Sections::default().toggled(Section::Worktree));
        assert_eq!(store::load_sidebar(), Some(vec!["worktree".to_string()]));
        let back = adopted();
        assert!(!back.shows(Section::Worktree));
        assert!(back.shows(Section::Session));
        assert!(back.shows(Section::Model));

        store::save_sidebar(&["goal", "plan"]);
        assert!(adopted().shows(Section::Worktree), "an older file hid it");
    });
}

/// The Sandbox section turned off is kept under the id `sandbox` and read back next session, and a
/// file written before the section existed, which does not name it, leaves it drawn.
///
/// Rejects: an id other than `sandbox` (a heading or a variant name), a choice that is not read
/// back, and a file without the id that turns the section off.
#[test]
fn the_sandbox_section_turned_off_is_kept_by_its_id_and_an_older_file_leaves_it_on() {
    use bravebot_tui::panel::{Section, Sections};
    with_temp_home("sidebar-sandbox", || {
        let adopted = || {
            let mut next = bravebot_tui::state::Session::new("test").with_stored_history();
            next.adopt_panel();
            next.panel_sections()
        };
        let mut session = bravebot_tui::state::Session::new("test").with_stored_history();
        session.adopt_panel();
        session.set_panel_sections(Sections::default().toggled(Section::Sandbox));
        assert_eq!(store::load_sidebar(), Some(vec!["sandbox".to_string()]));
        let back = adopted();
        assert!(!back.shows(Section::Sandbox));
        assert!(back.shows(Section::Model));

        store::save_sidebar(&["goal", "plan"]);
        assert!(adopted().shows(Section::Sandbox), "an older file hid it");
    });
}

/// A file somebody edited, or one half written, is no choice: every section is drawn, for no
/// file, an unreadable one, a name that is no section anywhere in it, and a heading as the panel
/// draws it. A section the file does not name, as one added later is not, is drawn.
#[test]
fn a_sidebar_file_that_does_not_read_cleanly_leaves_every_section_on() {
    use bravebot_tui::panel::{Section, Sections};
    with_temp_home("sidebar-corrupt", || {
        let file = store::directory().expect("a home").join("sidebar");
        std::fs::create_dir_all(file.parent().expect("the state directory")).expect("directory");
        let adopted = || {
            let mut session = bravebot_tui::state::Session::new("test").with_stored_history();
            session.adopt_panel();
            session.panel_sections()
        };
        assert_eq!(
            adopted(),
            Sections::default(),
            "no file turned a section off"
        );

        for contents in [
            "plan\nnonsense\n",
            "nonsense\nplan\n",
            "Plan\n",
            "pull requests\n",
            "plan files\n",
            "plan\n\u{1b}[2J\n",
            "plan\0\n",
        ] {
            std::fs::write(&file, contents).expect("write the choice");
            assert_eq!(
                adopted(),
                Sections::default(),
                "{contents:?} turned one off"
            );
        }
        std::fs::write(&file, [b'p', b'l', b'a', b'n', b'\n', 0xff, 0xfe]).expect("write bytes");
        assert_eq!(
            adopted(),
            Sections::default(),
            "bytes that are no text turned one off"
        );
        std::fs::remove_file(&file).expect("remove");
        std::fs::create_dir(&file).expect("a directory where the file is");
        assert_eq!(
            adopted(),
            Sections::default(),
            "an unreadable file turned one off"
        );
        std::fs::remove_dir(&file).expect("remove");

        std::fs::write(&file, "").expect("write the choice");
        assert_eq!(
            adopted(),
            Sections::default(),
            "an empty file turned one off"
        );
        std::fs::write(&file, "  plan \r\n\n\tfiles\n").expect("write the choice");
        assert_eq!(
            adopted(),
            Sections::default()
                .toggled(Section::Plan)
                .toggled(Section::Files),
            "space and blank lines in a clean file refused it"
        );
        std::fs::write(&file, "plan\n").expect("write the choice");
        assert_eq!(
            adopted(),
            Sections::default().toggled(Section::Plan),
            "a section the file does not name was turned off"
        );
    });
}

/// The editing choice outlives the session that made it, and the word it is stored as is resolved by
/// the same rule as the word in a settings file. The choice outranks the file, because somebody who
/// picked a box during a session picked it knowing what their settings said. A record somebody edited
/// by hand must not be able to hand the next session a box whose letters do things nobody asked for,
/// and a corrupt one must not stand in the way of the settings file either.
#[test]
fn a_recorded_style_of_editing_is_read_back_and_a_word_naming_none_is_not() {
    with_temp_home("editing", || {
        store::save_editing("vim");
        assert_eq!(adopted(None), bravebot_tui::vim::Editing::Vi);

        store::save_editing("emacs");
        assert_eq!(
            adopted(Some("vim")),
            bravebot_tui::vim::Editing::Ordinary,
            "a settings file outranked the choice somebody made"
        );

        store::save_editing("modal");
        assert_eq!(
            adopted(None),
            bravebot_tui::vim::Editing::Ordinary,
            "a recorded word naming no style became a choice"
        );
        assert_eq!(
            adopted(Some("vim")),
            bravebot_tui::vim::Editing::Vi,
            "a corrupt record stopped the settings file from answering"
        );
    });
}

/// What a session that persists settles on, given what a settings file said.
fn adopted(configured: Option<&str>) -> bravebot_tui::vim::Editing {
    let mut session = bravebot_tui::state::Session::new("test").with_stored_history();
    session.adopt_editing(configured);
    session.editing()
}

/// Settings with the person's own file saying `home` and a checkout's saying `checkout`, laid out
/// under the scratch home the enclosing test runs in.
fn settings(home: &str, checkout: &str) -> bravebot_config::Settings {
    let own = store::directory().expect("a home");
    let project = own.parent().expect("the scratch home").join("checkout");
    std::fs::create_dir_all(&own).expect("home layer directory");
    std::fs::create_dir_all(project.join(".bravebot")).expect("checkout layer directory");
    std::fs::write(own.join("settings.json"), home).expect("home layer");
    std::fs::write(project.join(".bravebot").join("settings.json"), checkout)
        .expect("checkout layer");
    bravebot_config::Settings::layered(Some(own), Some(&project), None)
}

/// BACKEND-43: the pick ranks as the person's own file does, so it outranks what that file named,
/// being the later of the two things they said there, and is outranked by what a checkout's file
/// named, since a pick recorded once per person cannot tell two checkouts apart. With nothing
/// recorded the file is what the session opens on, which is the whole reason the key exists. A
/// word neither file defines is no level at all, which
/// `bravebot_session::store::a_settings_file_naming_no_level_asks_for_none` pins for both.
#[test]
fn a_recorded_level_answers_between_a_checkouts_file_and_the_persons_own() {
    use bravebot_aichat::protocol::Effort;
    with_temp_home("effort-adopted", || {
        assert_eq!(
            level(&settings(r#"{"effort": "high"}"#, "{}")),
            Some(Effort::High),
            "a settings file answered for nobody"
        );

        store::save_effort(Some(Effort::Low));
        assert_eq!(level(&settings("{}", "{}")), Some(Effort::Low));
        assert_eq!(
            level(&settings(r#"{"effort": "max"}"#, "{}")),
            Some(Effort::Low),
            "the person's own file outranked the choice they made"
        );
        assert_eq!(
            level(&settings(r#"{"effort": "low"}"#, r#"{"effort": "max"}"#)),
            Some(Effort::Max),
            "the choice outranked a checkout's file"
        );

        // Asking for no level removes the record (SESSION-15), which puts somebody back where they
        // were before they ever chose: with a file naming one, that is the file answering again.
        store::save_effort(None);
        assert_eq!(level(&settings("{}", "{}")), None);
        assert_eq!(
            level(&settings(r#"{"effort": "max"}"#, "{}")),
            Some(Effort::Max)
        );
    });
}

/// What a session that persists asks for, given the settings in force.
fn level(settings: &bravebot_config::Settings) -> Option<bravebot_aichat::protocol::Effort> {
    let mut session = bravebot_tui::state::Session::new("test").with_stored_history();
    session.adopt_effort(settings);
    session.effort()
}

/// BACKEND-11, the model's half of the same rule. A checkout cannot pick a model, and a pick
/// outranks the person's own file, being the later thing they said there.
#[test]
fn a_recorded_model_answers_over_a_checkouts_file_and_the_persons_own() {
    with_temp_home("model-adopted", || {
        store::save_model("picked");
        assert_eq!(
            opened_on(&settings(r#"{"model": "mine"}"#, "{}")).as_deref(),
            Some("picked"),
            "the person's own file outranked the choice they made"
        );
        assert_eq!(
            opened_on(&settings(r#"{"model": "mine"}"#, r#"{"model": "its"}"#)).as_deref(),
            Some("picked"),
            "a checkout's file outranked the choice they made"
        );

        // A session that does not persist is handed nobody's pick, for the reason it is handed no
        // recorded level.
        let mut session = bravebot_tui::state::Session::new("test");
        session.adopt_model(&settings("{}", "{}"), &a_config(|_| None));
        assert_eq!(session.model(), None);
    });
}

/// The model a session that persists opens on, given the settings in force.
fn opened_on(settings: &bravebot_config::Settings) -> Option<String> {
    let mut session = bravebot_tui::state::Session::new("test").with_stored_history();
    session.adopt_model(settings, &a_config(|_| None));
    session.model().map(str::to_string)
}

/// A configuration signed for an endpoint that is not Brave's unless `lookup` names one, with
/// whatever else `lookup` answers.
fn a_config(lookup: impl Fn(&str) -> Option<&'static str>) -> bravebot_config::Config {
    bravebot_config::Config::from_lookup(|key| {
        lookup(key)
            .or(match key {
                "SERVICES_KEY_AICHAT" => Some("a-signing-key"),
                "BRAVE_SERVICES_KEY_ID" => Some("a-key-id"),
                "BRAVE_AI_CHAT_ENDPOINT" => Some("https://example.invalid"),
                _ => None,
            })
            .map(str::to_string)
    })
    .expect("config")
}

/// An AWS account whose Sonnet tier is `arn`.
fn sonnet_is(arn: &'static str) -> bravebot_config::Config {
    a_config(move |key| match key {
        "BRAVEBOT_USE_BEDROCK" => Some("1"),
        "AWS_REGION" => Some("us-west-2"),
        "ANTHROPIC_DEFAULT_SONNET_MODEL" => Some(arn),
        _ => None,
    })
}

/// BACKEND-47. Picking a tier's model records the tier word, so the next session opens on whatever
/// the variable names by then. A model no tier named is recorded as it is.
#[test]
fn a_picked_tier_is_recorded_as_its_word_and_follows_the_variable() {
    with_temp_home("model-tier", || {
        let mut session = bravebot_tui::state::Session::new("test").with_stored_history();
        session.choose_model("sonnet-arn-1", &sonnet_is("sonnet-arn-1"));
        assert_eq!(session.model(), Some("sonnet-arn-1"));
        assert_eq!(store::load_model().as_deref(), Some("sonnet"));

        let mut next = bravebot_tui::state::Session::new("test").with_stored_history();
        next.adopt_model(&settings("{}", "{}"), &sonnet_is("sonnet-arn-2"));
        assert_eq!(next.model(), Some("sonnet-arn-2"));

        session.choose_model("claude-3-haiku", &sonnet_is("sonnet-arn-1"));
        assert_eq!(store::load_model().as_deref(), Some("claude-3-haiku"));
    });
}

/// BACKEND-47. A recorded pick nothing configured serves is set aside for the default where the
/// default is served, the transcript says which pick that was, and the record is left as it is.
#[test]
fn a_pick_nothing_serves_is_set_aside_and_named() {
    with_temp_home("model-set-aside", || {
        let serde_json::Value::Object(block) = serde_json::json!({"provider": {"openrouter": {
            "env": ["A_TOKEN_VARIABLE"],
            "options": {"baseURL": "https://openrouter.example.invalid/api/v1"},
            "models": {"z-ai/glm-4.6": {}}
        }}}) else {
            panic!("not an object");
        };
        // Brave's endpoint and no premium host, so nothing reads a credential store.
        let mut config = a_config(|key| match key {
            "BRAVE_AI_CHAT_ENDPOINT" => Some("https://ai-chat.bsg.brave.com"),
            _ => None,
        });
        config.providers = bravebot_config::provider::Provider::all(&block);
        config.default_model = "z-ai/glm-4.6".to_string();
        store::save_model("an-arn-nothing-offers");

        let mut session = bravebot_tui::state::Session::new("test").with_stored_history();
        session.adopt_model(&settings("{}", "{}"), &config);

        assert_eq!(session.model(), None);
        let said = session.transcript.last().map(|entry| entry.text.as_str());
        assert!(
            said.is_some_and(|text| text.contains("an-arn-nothing-offers")),
            "{said:?}"
        );
        assert_eq!(
            store::load_model().as_deref(),
            Some("an-arn-nothing-offers")
        );
    });
}

/// BACKEND-48. A recorded pick the machine's managed layer refuses is set aside for the configured
/// model, the transcript says which pick and names the file that refused it, and the record is left
/// as it is.
///
/// The session rather than `pick` alone, because what a person in this case sees is the transcript
/// line at the top of a session they did not expect to be on another model, and the sentence has to
/// say an administrator's file refused it rather than that nothing serves it. The sibling test above
/// pins the other reason a pick is set aside, and the two must not come to say the same thing.
#[test]
fn a_pick_the_managed_layer_refuses_is_set_aside_and_names_the_file() {
    with_temp_home("model-refused", || {
        // A gateway serving the configured model, so there is something for the pick to be set aside
        // for: a default nothing serves is the other clause's case and would leave the pick in force.
        let serde_json::Value::Object(block) = serde_json::json!({"provider": {"openrouter": {
            "env": ["A_TOKEN_VARIABLE"],
            "options": {"baseURL": "https://openrouter.example.invalid/api/v1"},
            "models": {"an-allowed-model": {}}
        }}}) else {
            panic!("not an object");
        };
        let mut config = a_config(|key| match key {
            "BRAVE_AI_CHAT_ENDPOINT" => Some("https://ai-chat.bsg.brave.com"),
            _ => None,
        });
        config.providers = bravebot_config::provider::Provider::all(&block);
        config.default_model = "an-allowed-model".to_string();

        // Through the layer that parses one, so the test cannot agree with the implementation about
        // a shape the file never had.
        let managed_file = store::directory()
            .expect("a home")
            .parent()
            .expect("the scratch home")
            .join("managed.json");
        std::fs::write(
            &managed_file,
            r#"{"models": {"deny": ["an-expensive-arn"]}}"#,
        )
        .expect("a managed file");
        config.models = bravebot_config::Managed::at(&managed_file).models().clone();

        store::save_model("an-expensive-arn");
        let mut session = bravebot_tui::state::Session::new("test").with_stored_history();
        session.adopt_model(&settings("{}", "{}"), &config);

        assert_eq!(session.model(), None, "the refused pick stayed in force");
        let said = session
            .transcript
            .last()
            .map(|entry| entry.text.clone())
            .expect("a line about the pick");
        assert!(
            said.contains("an-expensive-arn") && said.contains(&managed_file.display().to_string()),
            "the line named neither the pick nor the file that refused it: {said}"
        );
        assert!(
            !said.contains("no configured service"),
            "the refusal was reported as nothing serving the model: {said}"
        );
        assert_eq!(store::load_model().as_deref(), Some("an-expensive-arn"));
    });
}

/// BACKEND-11, BACKEND-47. A project pick nothing serves is set aside for the configured model and
/// the global pick does not answer in its place; the global pick still answers in a project that
/// has no record, and a servable project pick answers over the global one. Both records are left as
/// they are, and the transcript names the pick set aside.
///
/// Rejects: a session that falls through to the global pick when the project's is set aside, which
/// the one-shot run does not do, and a clear that drops the mark where the record could not be
/// removed, which lets the global pick answer for the rest of a session that reads the record again
/// at its next start.
#[test]
#[expect(clippy::panic, reason = "a test fails by panicking")]
fn a_project_pick_nothing_serves_is_set_aside_for_the_configured_model_not_the_global_pick() {
    with_temp_home("model-project-set-aside", || {
        let serde_json::Value::Object(block) = serde_json::json!({"provider": {"openrouter": {
            "env": ["A_TOKEN_VARIABLE"],
            "options": {"baseURL": "https://openrouter.example.invalid/api/v1"},
            "models": {"configured-default": {}, "global-pick": {}, "served-project-pick": {}}
        }}}) else {
            panic!("not an object");
        };
        let mut config = a_config(|key| match key {
            "BRAVE_AI_CHAT_ENDPOINT" => Some("https://ai-chat.bsg.brave.com"),
            _ => None,
        });
        config.providers = bravebot_config::provider::Provider::all(&block);
        config.default_model = "configured-default".to_string();
        let project = std::env::temp_dir().join(format!(
            "bravebot-persist-project-set-aside-{}",
            std::process::id()
        ));
        let other = std::env::temp_dir().join(format!(
            "bravebot-persist-project-without-a-record-{}",
            std::process::id()
        ));
        store::save_model("openrouter/global-pick");
        store::save_project_model(&project, "a-project-pick-nothing-offers");
        let opened_in = |directory: &std::path::Path| {
            let mut session = bravebot_tui::state::Session::new("test")
                .in_workspace(directory)
                .with_stored_history();
            session.adopt_model(&settings("{}", "{}"), &config);
            session
        };

        let set_aside = opened_in(&project);
        assert_eq!(
            set_aside.model(),
            None,
            "the global pick answered where the project's was set aside"
        );
        let said = set_aside.transcript.last().map(|entry| entry.text.as_str());
        assert!(
            said.is_some_and(|text| text.contains("a-project-pick-nothing-offers")),
            "{said:?}"
        );
        assert_eq!(
            store::load_project_model(&project).as_deref(),
            Some("a-project-pick-nothing-offers")
        );

        assert_eq!(
            opened_in(&other).model(),
            Some("openrouter/global-pick"),
            "a project with no record is answered by the global pick"
        );

        // Clearing the set-aside project pick removes its record and lets the global pick answer.
        let mut clearing = opened_in(&project);
        assert_eq!(clearing.model(), None);
        clearing.clear_model_for_this_project();
        assert_eq!(store::load_project_model(&project), None);
        assert_eq!(
            clearing.model(),
            Some("openrouter/global-pick"),
            "the global pick stayed hidden after the set-aside project pick was cleared"
        );

        store::save_project_model(&project, "openrouter/served-project-pick");
        assert_eq!(
            opened_in(&project).model(),
            Some("openrouter/served-project-pick")
        );

        // A record that cannot be removed is read again at the next start, so the session keeps
        // the mark and the global pick stays hidden. A non-empty directory stands where the record
        // is, after the open, since a directory at that path is not read at start.
        let stuck = std::env::temp_dir().join(format!(
            "bravebot-persist-project-set-aside-unremovable-{}",
            std::process::id()
        ));
        let Ok(()) = std::fs::create_dir_all(&stuck) else {
            panic!("a project directory");
        };
        store::save_project_model(&stuck, "a-project-pick-nothing-offers");
        let mut kept = opened_in(&stuck);
        assert_eq!(kept.model(), None);
        let Some(state) = store::directory() else {
            panic!("a state directory");
        };
        let record = state
            .join("project-model")
            .join(bravebot_agent::home::exact_key_for(
                &stuck.canonicalize().unwrap_or(stuck.clone()),
            ));
        let Ok(()) = std::fs::remove_file(&record) else {
            panic!("the record to replace");
        };
        let Ok(()) = std::fs::create_dir_all(record.join("inside")) else {
            panic!("a directory at the record");
        };
        assert_eq!(
            kept.clear_model_for_this_project(),
            bravebot_tui::state::ProjectClear::SavedRecordKept
        );
        assert_eq!(
            kept.model(),
            None,
            "the global pick answered while the record that sets the project's aside is still saved"
        );
    });
}

/// CLI-31. A model and a level the command line named are in force over a recorded pick and both
/// files, and record nothing: the next session opens on the pick it would have without that line.
/// A session that went through `choose_model` or `choose_effort` would put the line's choice where
/// the person's own picks go.
#[test]
fn a_model_and_a_level_the_command_line_named_are_recorded_nowhere() {
    use bravebot_aichat::protocol::Effort;
    with_temp_home("named-on-the-line", || {
        store::save_model("picked");
        store::save_effort(Some(Effort::Low));
        let settings = settings(r#"{"model": "mine", "effort": "max"}"#, "{}");

        let mut session = bravebot_tui::state::Session::new("test").with_stored_history();
        session.adopt_model(&settings, &a_config(|_| None));
        session.adopt_effort(&settings);
        assert_eq!(session.model(), Some("picked"));
        assert_eq!(session.effort(), Some(Effort::Low));

        session.name_model("named".to_string());
        session.name_effort(Effort::High);
        assert_eq!(
            session.model(),
            Some("named"),
            "a recorded pick outranked the line"
        );
        assert_eq!(
            session.effort(),
            Some(Effort::High),
            "a recorded pick outranked the line"
        );

        assert_eq!(
            store::load_model().as_deref(),
            Some("picked"),
            "the line rewrote the pick"
        );
        assert_eq!(
            store::load_effort(),
            Some(Effort::Low),
            "the line rewrote the level"
        );
    });
}

/// A level chosen with `/effort session` is in force over a recorded level, a settings file's key
/// and the command line's level, and writes nothing: the effort file keeps the recorded level, is
/// not created where nothing was recorded, and is not removed by choosing no level. The next
/// session opens on the level it would have had. A session that went through `choose_effort`
/// would put the level where the person's own picks go, and one that removed the file for "no
/// level" would forget the recorded pick.
#[test]
fn a_level_chosen_for_this_session_is_recorded_nowhere_and_the_next_session_ignores_it() {
    use bravebot_aichat::protocol::Effort;
    with_temp_home("effort-session-only", || {
        let file = store::directory().expect("a home").join("effort");
        let settings = settings(r#"{"effort": "medium"}"#, "{}");

        let mut session = bravebot_tui::state::Session::new("test").with_stored_history();
        session.adopt_effort(&settings);
        session.name_effort(Effort::High);
        session.choose_effort_for_this_session(Some(Effort::Max));
        assert_eq!(
            session.effort(),
            Some(Effort::Max),
            "the line's level outranked the session's own choice"
        );
        assert!(session.effort_is_for_this_session());
        assert!(!file.exists(), "a level was recorded where none was");
        assert_eq!(store::load_effort(), None);

        store::save_effort(Some(Effort::Low));
        session.choose_effort_for_this_session(Some(Effort::Xhigh));
        session.choose_effort_for_this_session(None);
        assert_eq!(session.effort(), None);
        assert_eq!(
            store::load_effort(),
            Some(Effort::Low),
            "the session-only choice rewrote or removed the recorded level"
        );

        let mut next = bravebot_tui::state::Session::new("test").with_stored_history();
        next.adopt_effort(&settings);
        assert_eq!(
            next.effort(),
            Some(Effort::Low),
            "the next session did not open on the recorded level"
        );
        assert!(!next.effort_is_for_this_session());
    });
}

/// The effort choice outlives the session that made it, the same way the model choice does.
#[test]
fn a_chosen_effort_is_read_back_next_session() {
    with_temp_home("effort", || {
        assert_eq!(store::load_effort(), None, "started with a level");
        store::save_effort(Some(bravebot_aichat::protocol::Effort::Xhigh));
        assert_eq!(
            store::load_effort(),
            Some(bravebot_aichat::protocol::Effort::Xhigh)
        );
    });
}

/// Asking for no level puts somebody back where they started, so a first pick is not permanent
/// and the next session sends no level at all.
#[test]
fn asking_for_no_effort_is_read_back_as_no_choice() {
    with_temp_home("effort-cleared", || {
        store::save_effort(Some(bravebot_aichat::protocol::Effort::Max));
        store::save_effort(None);
        assert_eq!(store::load_effort(), None);
    });
}

/// CHECK-11: the standing answer about auto-vetting outlives the session that gave it, which is
/// the whole of what the key at a vetting prompt offers: somebody who pressed it once is not asked
/// again tomorrow. Turning it back off is written rather than the file being removed, because the
/// absent file and the chosen absence are not the same request here: a settings file may say `on`,
/// and removing the record would let it answer for somebody who decided otherwise.
#[test]
fn a_recorded_answer_about_vetting_outlives_the_session_that_gave_it() {
    with_temp_home("vetting", || {
        assert_eq!(store::load_vetting(), None, "started with an answer");

        store::save_vetting(true);
        assert_eq!(store::load_vetting(), Some(true), "on was not read back");

        store::save_vetting(false);
        assert_eq!(
            store::load_vetting(),
            Some(false),
            "off was read back as no answer at all"
        );
    });
}

/// The usage-ping switch outlives the session that set it, and off is read back as off: read as
/// no answer, the default would turn the ping back on for somebody who turned it off.
#[test]
fn the_usage_ping_switch_outlives_the_session_that_set_it() {
    with_temp_home("usage-ping-switch", || {
        assert_eq!(store::load_usage_ping(), None, "started with a choice");

        store::save_usage_ping(false);
        assert_eq!(
            store::load_usage_ping(),
            Some(false),
            "off was not read back"
        );

        store::save_usage_ping(true);
        assert_eq!(store::load_usage_ping(), Some(true), "on was not read back");
    });
}

/// The answer every caller asks is gathered from the person's own settings file, the switch's file
/// and the variables, so a front end cannot leave one of them out.
#[test]
fn the_usage_ping_answer_gathers_the_settings_file_the_switch_and_the_variables() {
    use bravebot_config::env_var;
    use bravebot_config::usage_ping::UsagePing;
    with_temp_home("usage-ping-answer", || {
        let saved: Vec<_> = [env_var::USAGE_PING, env_var::DO_NOT_TRACK]
            .map(|name| (name, std::env::var_os(name)))
            .into();
        // SAFETY: single-threaded within the home lock, and restored before returning.
        for (name, _) in &saved {
            unsafe { std::env::remove_var(name) };
        }
        let home =
            std::path::PathBuf::from(std::env::var_os("HOME").expect("a home")).join(".bravebot");
        std::fs::create_dir_all(&home).expect("the state directory");

        assert_eq!(
            store::usage_ping(),
            UsagePing::On,
            "nothing said, and still off"
        );

        store::save_usage_ping(false);
        assert_eq!(store::usage_ping(), UsagePing::OffByUser);

        store::save_usage_ping(true);
        std::fs::write(home.join("settings.json"), r#"{"usagePing": false}"#)
            .expect("a settings file");
        assert_eq!(
            store::usage_ping(),
            UsagePing::OffBySetting,
            "the switch turned the ping back on over the settings file"
        );

        unsafe { std::env::set_var(env_var::DO_NOT_TRACK, "1") };
        assert_eq!(
            store::usage_ping(),
            UsagePing::OffByEnvironment(env_var::DO_NOT_TRACK)
        );

        unsafe { std::env::set_var(env_var::USAGE_PING, "0") };
        assert_eq!(
            store::usage_ping(),
            UsagePing::OffByEnvironment(env_var::USAGE_PING)
        );

        for (name, value) in saved {
            match value {
                Some(value) => unsafe { std::env::set_var(name, value) },
                None => unsafe { std::env::remove_var(name) },
            }
        }
    });
}

/// The usage-ping row in `/config` writes the switch's file, and the answer read fresh afterwards is
/// the one picked: a switch that wrote nothing, or wrote what the next read does not understand,
/// would leave the ping going for somebody who turned it off.
#[test]
fn turning_the_usage_ping_off_in_config_is_read_back_by_the_next_answer() {
    use bravebot_config::env_var;
    use bravebot_config::usage_ping::UsagePing;
    with_temp_home("usage-ping-config", || {
        let saved: Vec<_> = [env_var::USAGE_PING, env_var::DO_NOT_TRACK]
            .map(|name| (name, std::env::var_os(name)))
            .into();
        // SAFETY: single-threaded within the home lock, and restored before returning.
        for (name, _) in &saved {
            unsafe { std::env::remove_var(name) };
        }
        let file = std::path::PathBuf::from(std::env::var_os("HOME").expect("a home"))
            .join(".bravebot")
            .join("usage-ping");

        let mut session = bravebot_tui::state::Session::new("test").with_stored_history();
        assert_eq!(session.usage_ping(), UsagePing::On);

        session.choose_usage_ping(false);
        assert_eq!(
            std::fs::read_to_string(&file)
                .map(|s| s.trim().to_string())
                .ok(),
            Some("off".to_string()),
            "the switch's file was not written"
        );
        assert_eq!(store::usage_ping(), UsagePing::OffByUser);
        let next = bravebot_tui::state::Session::new("test").with_stored_history();
        assert_eq!(next.usage_ping(), UsagePing::OffByUser);

        session.choose_usage_ping(true);
        assert_eq!(store::usage_ping(), UsagePing::On);

        for (name, value) in saved {
            match value {
                Some(value) => unsafe { std::env::set_var(name, value) },
                None => unsafe { std::env::remove_var(name) },
            }
        }
    });
}

/// A session that does not persist neither writes the switch nor reads it, so a test cannot turn
/// off the developer's own ping, and its panel shows the switch as locked.
#[test]
fn a_session_that_does_not_persist_leaves_the_usage_ping_switch_alone() {
    use bravebot_config::usage_ping::UsagePing;
    with_temp_home("usage-ping-unpersisted", || {
        let mut session = bravebot_tui::state::Session::new("test");
        assert_eq!(session.usage_ping(), UsagePing::Incognito);
        session.choose_usage_ping(false);
        assert_eq!(store::load_usage_ping(), None, "the switch was written");
    });
}

/// UPDATE-11: with the check off, an ordinary session neither asks nor writes the record.
///
/// The seeded stamp is old enough that a session with the check on would stamp it again before
/// asking, so an untouched file is what the setting did and not what the clock allowed. Incognito
/// never writes it either way, which is why this is not in `incognito.rs`.
#[test]
fn a_check_turned_off_leaves_the_record_as_it_was() {
    with_temp_home("update-off", || {
        let directory = store::directory().expect("a home");
        std::fs::create_dir_all(&directory).expect("the directory");
        let running = std::env::current_exe().expect("the test binary");
        let record = directory.join("update-check");
        let seeded = "1700000000\treleases\t99.0.0\n";
        std::fs::write(
            directory.join("installed-by"),
            format!("{}\n", running.display()),
        )
        .expect("seed the installation");
        std::fs::write(&record, seeded).expect("seed the record");

        assert!(bravebot_update::at_startup(Some(false)).is_none());

        // The stamp is written by a spawned thread, so give one that was wrongly started time to land.
        std::thread::sleep(std::time::Duration::from_millis(500));
        assert_eq!(
            std::fs::read_to_string(&record).expect("the record"),
            seeded,
            "a session with the check off rewrote the record"
        );
    });
}

/// UPDATE-8, the ordinary half: a session that may write asks the registry when the record is old.
///
/// The request is seen by a listener standing in for the proxy. This is what makes the silence in
/// `incognito.rs` mean something: the same call, the same stale record, and here the connection
/// arrives.
#[test]
fn a_session_that_records_asks_for_a_newer_version_when_the_record_is_old() {
    with_temp_home("update-asks", || {
        let directory = store::directory().expect("a home");
        std::fs::create_dir_all(&directory).expect("the directory");
        let running = std::env::current_exe().expect("the test binary");
        std::fs::write(
            directory.join("installed-by"),
            format!("{}\n", running.display()),
        )
        .expect("seed the installation");
        std::fs::write(
            directory.join("update-check"),
            "1700000000\treleases\t99.0.0\n",
        )
        .expect("seed the record");
        let listener = proxy_listener();

        assert!(bravebot_update::at_startup(None).is_some());

        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        let mut connected = false;
        while !connected && std::time::Instant::now() < deadline {
            connected = listener.accept().is_ok();
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert!(
            connected,
            "an ordinary session with an old record did not ask"
        );
    });
}

/// UPDATE-6: a launch whose stamp cannot be written does not ask the registry.
///
/// The stamp is what holds the next launch back for the hour, so a request made without one is
/// made again by every launch after it. A directory holds the record's name, so the rename onto it
/// fails whoever runs the test, where a read-only directory is made writable again by its owner and
/// stops nothing run as root. The same home asks once the name is free, so the silence while it is
/// held is not a listener nothing reaches. The wait for the silence is fixed, since the launch
/// reports nothing when its stamp is refused.
#[test]
fn a_launch_whose_stamp_cannot_be_written_does_not_ask() {
    with_temp_home("update-unstamped", || {
        let directory = store::directory().expect("a home");
        let record = directory.join("update-check");
        std::fs::create_dir_all(&record).expect("take the record's name");
        let running = std::env::current_exe().expect("the test binary");
        std::fs::write(
            directory.join("installed-by"),
            format!("{}\n", running.display()),
        )
        .expect("seed the installation");
        let listener = proxy_listener();
        while listener.accept().is_ok() {}

        bravebot_update::at_startup(None);
        // This waits for a request that must not come, so no event ends the wait. A launch that
        // stops at a refused stamp sends nothing, leaves no temporary file and reports no result,
        // and its update thread is not joined. A launch that asked without a stamp would connect
        // well inside this time; a thread that has not run by its end passes here as a correct
        // launch does.
        assert!(
            !connected_within(listener, std::time::Duration::from_millis(1500)),
            "the registry was asked though the stamp could not be written"
        );

        std::fs::remove_dir(&record).expect("free the record's name");
        bravebot_update::at_startup(None);
        assert!(
            connected_within(listener, std::time::Duration::from_secs(10)),
            "with the name free the same launch did not ask, so the silence above proves nothing"
        );
    });
}

/// The width the border was dragged to outlives the session, and a file that is no width leaves
/// the panel at 36 columns rather than at whatever it made of the text.
#[test]
fn the_dragged_width_is_read_back_next_session_and_a_corrupt_one_leaves_36() {
    use ratatui::layout::Rect;
    with_temp_home("panel-width", || {
        let wide = bravebot_tui::state::Laid {
            columns: 120,
            panes: vec![(bravebot_tui::select::Pane::Panel, Rect::new(84, 0, 36, 20))],
            ..bravebot_tui::state::Laid::default()
        };
        let mut session = bravebot_tui::state::Session::new("test").with_stored_history();
        session.adopt_panel();
        assert_eq!(session.panel_columns(120), 36, "started with a width");
        session.note_layout(wide);
        assert!(session.begin_panel_drag(3, 84));
        session.drag_panel_to(70);
        session.end_panel_drag();

        let mut next = bravebot_tui::state::Session::new("test").with_stored_history();
        next.adopt_panel();
        assert_eq!(next.panel_columns(120), 50, "the width was not read back");

        let file = store::directory().expect("a home").join("panel-width");
        std::fs::write(&file, "wide\n").expect("write the width");
        let mut corrupt = bravebot_tui::state::Session::new("test").with_stored_history();
        corrupt.adopt_panel();
        assert_eq!(corrupt.panel_columns(120), 36, "a corrupt width was used");
    });
}

/// What the last note in the transcript says, which is how `/caffeinate` answers.
fn last_note(session: &bravebot_tui::state::Session) -> String {
    session.transcript.last().expect("a note").text.clone()
}

/// CMD-12: the second `/caffeinate` writes the agreement, and the next session that reads it turns
/// on at its first press. The first press writes nothing, since nothing has been agreed to yet.
#[test]
fn the_second_caffeinate_is_read_back_and_the_next_session_turns_on_at_once() {
    with_temp_home("caffeinate-agreement", || {
        let file = store::directory().expect("a home").join("caffeinate");

        let mut session = bravebot_tui::state::Session::new("test").with_stored_history();
        session.adopt_caffeinate();
        session.toggle_caffeinate();
        assert_eq!(last_note(&session), bravebot_i18n::t!(caffeinate_explained));
        assert!(!file.exists(), "the explaining press wrote the agreement");
        session.toggle_caffeinate();
        assert_eq!(last_note(&session), bravebot_i18n::t!(caffeinate_on));
        assert_eq!(
            std::fs::read_to_string(&file).expect("the agreement"),
            "confirmed\n",
            "the second press did not record the agreement"
        );

        let mut next = bravebot_tui::state::Session::new("test").with_stored_history();
        next.adopt_caffeinate();
        next.toggle_caffeinate();
        assert_eq!(
            last_note(&next),
            bravebot_i18n::t!(caffeinate_on),
            "the next session explained again"
        );
    });
}

/// A session that does not persist neither writes the agreement nor reads one, so a test or a
/// private run is not handed the developer's own answer.
#[test]
fn a_session_that_does_not_persist_neither_writes_nor_reads_the_caffeinate_agreement() {
    with_temp_home("caffeinate-no-persist", || {
        let file = store::directory().expect("a home").join("caffeinate");

        let mut session = bravebot_tui::state::Session::new("test");
        session.toggle_caffeinate();
        session.toggle_caffeinate();
        assert_eq!(last_note(&session), bravebot_i18n::t!(caffeinate_on));
        assert!(!file.exists(), "a session that does not persist wrote it");

        std::fs::create_dir_all(file.parent().expect("a directory")).expect("the directory");
        std::fs::write(&file, "confirmed\n").expect("seed the agreement");
        let mut next = bravebot_tui::state::Session::new("test");
        next.adopt_caffeinate();
        next.toggle_caffeinate();
        assert_eq!(
            last_note(&next),
            bravebot_i18n::t!(caffeinate_explained),
            "a session that does not persist read the agreement"
        );
    });
}

/// Only the word `confirmed` on the first line is an agreement: a file somebody edited, or an old
/// one in another shape, explains again.
#[test]
fn a_caffeinate_file_that_does_not_say_confirmed_still_explains() {
    with_temp_home("caffeinate-corrupt", || {
        let file = store::directory().expect("a home").join("caffeinate");
        std::fs::create_dir_all(file.parent().expect("a directory")).expect("the directory");
        for contents in ["", "yes\n", "\nconfirmed\n", "unconfirmed\n"] {
            std::fs::write(&file, contents).expect("seed the file");
            let mut session = bravebot_tui::state::Session::new("test").with_stored_history();
            session.adopt_caffeinate();
            session.toggle_caffeinate();
            assert_eq!(
                last_note(&session),
                bravebot_i18n::t!(caffeinate_explained),
                "{contents:?} counted as an agreement"
            );
        }
    });
}

/// What the opening screen draws for `session`, as one string.
fn opening_screen(session: &bravebot_tui::state::Session) -> String {
    let mut terminal = ratatui::Terminal::new(ratatui::backend::TestBackend::new(90, 32))
        .expect("a test terminal");
    terminal
        .draw(|frame| {
            bravebot_tui::render::draw(frame, session);
        })
        .expect("a drawn frame");
    terminal
        .backend()
        .buffer()
        .content()
        .iter()
        .map(|cell| cell.symbol())
        .collect()
}

/// INPUT-55: `/config` Tip of the Day on a session that persists writes `tipOfTheDay` to the
/// person's settings file, says the choice was kept, and the opening screen follows it.
#[test]
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn picking_tip_of_the_day_in_config_writes_the_settings_file() {
    with_temp_home("tip-of-the-day-saved", || {
        let file = bravebot_config::user_settings_file(&store::directory().expect("a home"));

        let mut session = bravebot_tui::state::Session::new("test").with_stored_history();
        assert!(session.tip_of_the_day());
        bravebot_tui::app::config_picked(
            &mut session,
            bravebot_tui::config_prompt::Row::TipOfTheDay(false),
        );

        assert!(!session.tip_of_the_day());
        assert_eq!(
            last_note(&session),
            bravebot_i18n::t!(session_tip_of_the_day_off)
        );
        let written = std::fs::read_to_string(&file).expect("a settings file");
        assert!(
            written.contains("\"tipOfTheDay\": false"),
            "settings file does not hold the choice: {written}"
        );
        assert!(!opening_screen(&session).contains(bravebot_i18n::t!(opening_tip_of_the_day)));
    });
}

/// INPUT-55: when the settings file cannot be replaced, `/config` still applies the choice to this
/// session, hides or shows the tip on the opening screen to match, and says the choice was not
/// kept. The failure comes from the file system under `save_tip_of_the_day`, so the error the
/// production setter returns is the one the handler turns into the note.
#[test]
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn picking_tip_of_the_day_when_the_settings_file_cannot_be_written_applies_to_this_session_only() {
    with_temp_home("tip-of-the-day-unwritable", || {
        let file = bravebot_config::user_settings_file(&store::directory().expect("a home"));
        // A directory where the file belongs: opening it as the settings file fails.
        std::fs::create_dir_all(&file).expect("a directory in place of the file");

        let mut session = bravebot_tui::state::Session::new("test").with_stored_history();
        assert!(session.tip_of_the_day());
        assert!(opening_screen(&session).contains(bravebot_i18n::t!(opening_tip_of_the_day)));

        bravebot_tui::app::config_picked(
            &mut session,
            bravebot_tui::config_prompt::Row::TipOfTheDay(false),
        );
        assert!(
            !session.tip_of_the_day(),
            "the choice was not applied to the session"
        );
        assert_eq!(
            last_note(&session),
            bravebot_i18n::t!(session_tip_of_the_day_unsaved_off)
        );
        let screen = opening_screen(&session);
        assert!(
            !screen.contains(bravebot_i18n::t!(opening_tip_of_the_day)),
            "tip heading still drawn after the choice: {screen}"
        );
        assert!(file.is_dir(), "the failed save replaced the file");

        bravebot_tui::app::config_picked(
            &mut session,
            bravebot_tui::config_prompt::Row::TipOfTheDay(true),
        );
        assert!(session.tip_of_the_day());
        assert_eq!(
            last_note(&session),
            bravebot_i18n::t!(session_tip_of_the_day_unsaved_on)
        );
        assert!(opening_screen(&session).contains(bravebot_i18n::t!(opening_tip_of_the_day)));
    });
}
