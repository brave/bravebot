//! A session started as a bot. The layout addresses every turn to the row's definition and writes
//! that name into no record (BOT-10).

use super::{Unusable, definition_named};
use crate::state::{ConversationAt, Session};
use bravebot_agent::Workspace;
use bravebot_agent::bots;
use bravebot_core::permissions::Permissions;
use bravebot_core::trust::TrustStore;
use bravebot_i18n::t;
use bravebot_session::audit::Trail;
use bravebot_session::sessions::{self, Record};
use std::path::{Path, PathBuf};

pub(super) struct Opened {
    pub slug: String,
    pub definition: Option<String>,
    pub needs_migration: bool,
    pub resume: Option<Box<Record>>,
    pub map: Option<TrustStore>,
    pub folder: String,
    pub moved: bool,
    /// The workspace from before the move into the bot's folder, when this start moved.
    pub before_move: Option<Workspace>,
}

pub(super) enum Departure {
    Bot {
        slug: String,
        conversation: Option<crate::state::ConversationAt>,
        workspace: Workspace,
        sandbox: crate::sandbox_command::Sandboxed,
    },
    List {
        workspace: Workspace,
        sandbox: crate::sandbox_command::Sandboxed,
        notice: Option<String>,
    },
}

pub(super) fn open(
    workspace: &mut Workspace,
    slug: &str,
    conversation: Option<&ConversationAt>,
) -> Result<Opened, String> {
    if bravebot_core::incognito::engaged() {
        return Err(t!(bots_incognito).to_string());
    }
    let Some(data) = data_folder() else {
        return Err(t!(bots_no_data_folder).to_string());
    };
    let listing = bots::list(&data);
    let Some(row) = listing.rows.into_iter().find(|row| row.slug == slug) else {
        return Err(t!(bots_no_such_bot, slug = slug).to_string());
    };
    let folder = match conversation {
        Some(chosen) => {
            let Some(found) = row
                .conversations
                .iter()
                .find(|each| each.id == chosen.id && each.directory == chosen.directory)
            else {
                return Err(t!(bots_conversation_gone).to_string());
            };
            found.directory.clone()
        }
        None => row.home.clone(),
    };
    if folder == row.home
        && let Err(refused) = bots::ensure_home(&data, slug)
    {
        return Err(refused.to_string());
    }
    let needs_migration = row.definition.is_none();
    let resume = match conversation {
        Some(chosen) => {
            let folder_path = Path::new(&folder);
            let canonical =
                std::fs::canonicalize(folder_path).unwrap_or_else(|_| folder_path.to_path_buf());
            let Some(record) = sessions::load(&canonical, &chosen.id) else {
                return Err(t!(bots_conversation_unreadable).to_string());
            };
            Some(record)
        }
        None => None,
    };
    let map = resume
        .as_ref()
        .and_then(|record| record.trust_map(Path::new(&folder)));
    let before_move = workspace.clone();
    let moved = move_to(workspace, &folder)?;
    Ok(Opened {
        slug: row.slug,
        definition: row.definition,
        needs_migration,
        resume: resume.map(Box::new),
        map,
        folder,
        moved,
        before_move: moved.then_some(before_move),
    })
}

/// Whether the open folder is the one the old notes were recorded under.
///
/// Read before [`migrate_now`], which replaces the missing definition and would then answer false.
pub(super) fn owes_carry_over(slug: &str, folder: &str) -> Result<bool, String> {
    let Some(data) = data_folder() else {
        return Err(t!(bots_no_data_folder).to_string());
    };
    bots::owes_carry_over(&data, slug, folder).map_err(|refused| refused.to_string())
}

/// Migrate a bot that still has no definition, after the startup question was accepted.
pub(super) fn migrate_now(slug: &str) -> Result<Option<String>, String> {
    let Some(data) = data_folder() else {
        return Err(t!(bots_no_data_folder).to_string());
    };
    bots::migrate(&data, slug)
        .map(|row| row.definition)
        .map_err(|refused| refused.to_string())
}

fn move_to(workspace: &mut Workspace, folder: &str) -> Result<bool, String> {
    let target = Path::new(folder);
    let same = std::fs::canonicalize(target)
        .ok()
        .is_some_and(|canonical| canonical == workspace.root());
    if same {
        return Ok(false);
    }
    match workspace.change_root(folder) {
        Ok(_) => Ok(true),
        Err(error) => Err(t!(
            bots_folder_unusable,
            directory = crate::render::printable(folder),
            problem = crate::render::printable(&error.to_string())
        )),
    }
}

/// Put the definition's model in force, or clear it to the configured default.
///
/// A definition that names no model, and never has during this session, leaves the session model
/// alone. That is what lets `/model` stick. Clearing applies only while the definition's model is
/// still the one in force, so a later pick is not replaced on the next turn.
pub(super) fn settle_model_for_the_turn(session: &mut Session, named: Option<&str>) {
    let before = session.model().map(str::to_string);
    if let Some(named) = named {
        session.use_model(Some(named.to_string()));
        session.note_model_from_the_definition(named.to_string());
        return;
    }
    if session.model_from_the_definition().is_some()
        && session.model_from_the_definition().as_deref() == before.as_deref()
    {
        session.use_model(None);
        session.clear_model_from_the_definition();
    }
}

pub(super) fn address_the_row(
    session: &mut Session,
    config: &mut bravebot_config::Config,
    workspace: &Workspace,
    trust: &TrustStore,
    permissions: &Permissions,
    name: &str,
) -> Result<(), String> {
    let addressed = definition_named(
        config,
        &bravebot_agent::agents::resolved(
            workspace,
            bravebot_agent::home::directory().as_deref(),
            trust.clone(),
            permissions.clone(),
            &mut Trail::new(),
        ),
        name,
    )
    .map_err(Unusable::into_message)?;
    let named_model = addressed.model.clone();
    let before = session.model().map(str::to_string);
    settle_model_for_the_turn(session, named_model.as_deref());
    let same = session
        .standing_definition()
        .is_some_and(|standing| standing.name == name);
    session.work_under(addressed);
    if session.model() != before.as_deref() {
        super::ask_for_the_budget_of_the_model_in_force(session, config);
    }
    if !same {
        session.note(t!(session_working_under, definition = name));
    }
    Ok(())
}

/// What a bot's turn may do. [`Ready`](TurnGate::Ready) carries the row's definition name.
pub(super) enum TurnGate {
    NotABot,
    Ready(String),
    Refused(String),
}

/// Whether the turn about to start may be sent, and under which definition.
pub(super) fn gate_turn(session: &mut Session, workspace: &Workspace) -> TurnGate {
    let Some(slug) = session.bot_slug().map(str::to_string) else {
        return TurnGate::NotABot;
    };
    let Some(data) = data_folder() else {
        return TurnGate::Refused(t!(bots_no_data_folder).to_string());
    };
    let Some(row) = bots::list(&data)
        .rows
        .into_iter()
        .find(|row| row.slug == slug)
    else {
        return TurnGate::Refused(t!(bots_no_such_bot, slug = slug.as_str()).to_string());
    };
    let Some(name) = row.definition.clone() else {
        return TurnGate::Refused(
            t!(bots_definition_missing, definition = row.slug.as_str()).to_string(),
        );
    };
    if blocks_the_definition(workspace, bravebot_agent::home::directory().as_deref()) {
        return TurnGate::Refused(t!(bots_home_held, definition = name.as_str()).to_string());
    }
    let directory = workspace.root();
    let Some(text) = directory.to_str() else {
        return TurnGate::Refused(t!(bots_folder_not_text).to_string());
    };
    let check = directory_to_record(directory, &row);
    let allowed =
        bots::works_in(&data, &slug, &check, &session.confirmed_directories()).unwrap_or(false);
    if !allowed {
        return TurnGate::Refused(t!(bots_folder_refused, directory = text).to_string());
    }
    TurnGate::Ready(name)
}

/// The row's spelling of `root`, when that spelling is the same directory and is not a
/// trailing slash or a dot segment. `works_in` compares the text it is given with the row.
pub(super) fn spelling_of_this_directory(root: &Path, recorded: &str) -> Option<String> {
    if !is_clean_absolute(recorded) {
        return None;
    }
    if root.to_str() == Some(recorded) {
        return Some(recorded.to_string());
    }
    let canonical = std::fs::canonicalize(recorded).ok()?;
    let root = std::fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
    (canonical == root).then(|| recorded.to_string())
}

/// The text a finished turn records, and the text `works_in` is given.
///
/// The row's spelling when that spelling is this directory, so `lastHome` and the conversation
/// entry match the row. Otherwise the workspace root in the spelling a bot's row can hold:
/// `canonicalize` prefixes a Windows path with `\\?\`, and [`bots::is_absolute_path`] rejects that
/// prefix, so the turn would be refused and the record would not be written.
pub(super) fn directory_to_record(root: &Path, row: &bots::Row) -> PathBuf {
    recorded_directory(root, row).unwrap_or_else(|| ordinary_drive_path(root))
}

fn ordinary_drive_path(root: &Path) -> PathBuf {
    crate::state::spelling_a_bot_records(root.to_path_buf())
}

fn recorded_directory(root: &Path, row: &bots::Row) -> Option<PathBuf> {
    std::iter::once(row.home.as_str())
        .chain(row.conversations.iter().map(|each| each.directory.as_str()))
        .find_map(|recorded| spelling_of_this_directory(root, recorded))
        .map(PathBuf::from)
}

fn is_clean_absolute(path: &str) -> bool {
    let separates = |character: char| {
        character == '/' || (bravebot_agent::workspace::BACKSLASH_SEPARATES && character == '\\')
    };
    if !bots::is_absolute_path(path) || path.ends_with(separates) {
        return false;
    }
    path.split(separates)
        .all(|part| part != "." && part != "..")
}

pub(super) fn prompt_ordinal(
    conversation: &bravebot_agent::conversation::Conversation,
    sent: &str,
) -> Option<u64> {
    let recounted = conversation.recounted();
    let prompts: Vec<&str> = recounted
        .iter()
        .filter_map(|entry| match entry {
            bravebot_agent::conversation::Said::User(text, _) => Some(text.as_str()),
            _ => None,
        })
        .collect();
    let index = prompts.iter().rposition(|text| *text == sent)?;
    u64::try_from(index).ok()
}

/// The archive length after this turn, recorded when the bots module says it rose.
///
/// Whether it rose is `Noted.wrote`, decided under the file lock. A session that is not a bot
/// writes nothing.
pub(super) fn note_archive(session: &mut Session, archived: usize) -> bool {
    let Some(slug) = session.bot_slug().map(str::to_string) else {
        return false;
    };
    let Some(data) = data_folder() else {
        return false;
    };
    let length = u64::try_from(archived).unwrap_or(u64::MAX);
    #[expect(
        clippy::cast_precision_loss,
        reason = "the row stores the length as the number the file holds"
    )]
    let length = length as f64;
    match bots::record_archived(&data, &slug, length) {
        Ok(noted) if noted.wrote => {
            session.bots_mut().reread();
            true
        }
        Ok(_) => false,
        Err(refused) => {
            session.note(refused.to_string());
            false
        }
    }
}

pub(super) fn record_finished_turn(
    session: &mut Session,
    id: &str,
    directory: &Path,
    failed: bool,
    prompt: Option<u64>,
) {
    let Some(slug) = session.bot_slug().map(str::to_string) else {
        return;
    };
    let Some(data) = data_folder() else {
        return;
    };
    let spelled = bots::list(&data)
        .rows
        .into_iter()
        .find(|row| row.slug == slug)
        .map(|row| directory_to_record(directory, &row));
    let Some(directory) = spelled.as_deref().unwrap_or(directory).to_str() else {
        return;
    };
    let prompt = (!failed).then_some(prompt).flatten();
    if let Err(refused) = bots::record_conversation(&data, &slug, id, directory, prompt) {
        session.note(refused.to_string());
    } else {
        session.bots_mut().reread();
    }
}

pub(super) fn blocks_the_definition(workspace: &Workspace, home: Option<&Path>) -> bool {
    let Some(home) = home else {
        return false;
    };
    let home = std::fs::canonicalize(home).unwrap_or_else(|_| home.to_path_buf());
    let holds = |directory: &Path| directory != home && home.starts_with(directory);
    if holds(workspace.root()) {
        return true;
    }
    workspace
        .added_directories()
        .iter()
        .any(|directory| directory.as_path() == home || holds(directory))
}

pub(super) fn data_folder_of() -> Option<PathBuf> {
    data_folder()
}

fn data_folder() -> Option<PathBuf> {
    bots::data_folder(bots::System::current(), |name| std::env::var_os(name))
}

#[cfg(test)]
mod tests {
    #![expect(clippy::expect_used, reason = "a test fails by panicking")]
    #![expect(clippy::panic, reason = "a test fails by panicking")]
    #![expect(clippy::let_underscore_must_use, reason = "a test fails by panicking")]

    use super::{
        TurnGate, blocks_the_definition, directory_to_record, gate_turn, prompt_ordinal,
        settle_model_for_the_turn,
    };
    use bravebot_agent::Workspace;

    #[test]
    fn a_folder_that_holds_the_home_blocks_the_definition_and_the_home_itself_does_not() {
        let root = crate::testutil::scratch_dir("bot-holds-home");
        let project = root.join("project");
        let home = root.join("state");
        std::fs::create_dir_all(&project).expect("project");
        std::fs::create_dir_all(&home).expect("home");
        let ancestor = Workspace::new(&root).expect("ancestor");
        assert!(blocks_the_definition(&ancestor, Some(&home)));
        let at_home = Workspace::new(&home).expect("home workspace");
        assert!(!blocks_the_definition(&at_home, Some(&home)));
        let mut beside = Workspace::new(&project).expect("project");
        beside
            .add_directory(home.to_str().expect("utf-8"))
            .expect("opened");
        assert!(blocks_the_definition(&beside, Some(&home)));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[cfg(unix)]
    #[test]
    fn a_symlink_spelling_of_the_same_directory_is_kept_and_a_slash_or_a_dot_is_not() {
        let root = crate::testutil::scratch_dir("bot-spelling");
        let _ = std::fs::remove_dir_all(&root);
        let real = root.join("real");
        let link = root.join("link");
        std::fs::create_dir_all(&real).expect("real");
        std::os::unix::fs::symlink(&real, &link).expect("link");
        let canonical = std::fs::canonicalize(&link).expect("canonical");
        let linked = link.to_str().expect("utf-8");
        assert_eq!(
            super::spelling_of_this_directory(&canonical, linked).as_deref(),
            Some(linked)
        );
        assert_eq!(
            super::spelling_of_this_directory(&canonical, canonical.to_str().expect("utf-8"))
                .as_deref(),
            Some(canonical.to_str().expect("utf-8"))
        );
        let slashed = format!("{linked}/");
        assert_eq!(
            super::spelling_of_this_directory(&canonical, &slashed),
            None
        );
        let dotted = root.join("link").join(".").join("..").join("real");
        let dotted = dotted.to_str().expect("utf-8");
        assert_eq!(super::spelling_of_this_directory(&canonical, dotted), None);
        let names = ["link\\name", "trail\\", "foo\\.."];
        let dropped: Vec<&str> = names
            .into_iter()
            .filter(|name| {
                let path = root.join(name);
                std::os::unix::fs::symlink(&real, &path).expect("symlink");
                let spelling = path.to_str().expect("utf-8");
                super::spelling_of_this_directory(&canonical, spelling).as_deref() != Some(spelling)
            })
            .collect();
        assert_eq!(dropped, Vec::<&str>::new());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn the_ordinal_is_the_last_user_message_whose_text_is_the_prompt() {
        let mut conversation = bravebot_agent::conversation::Conversation::new();
        conversation.push(bravebot_aichat::protocol::Message::user("first"));
        conversation.push(bravebot_aichat::protocol::Message::assistant("ok"));
        conversation.push(bravebot_aichat::protocol::Message::user("second"));
        assert_eq!(prompt_ordinal(&conversation, "second"), Some(1));
        assert_eq!(prompt_ordinal(&conversation, "first"), Some(0));
        conversation.push(bravebot_aichat::protocol::Message::user("first"));
        assert_eq!(prompt_ordinal(&conversation, "first"), Some(2));
        conversation.push_composed(
            bravebot_aichat::protocol::Message::user("carry on"),
            bravebot_agent::conversation::Composed::Written,
        );
        assert_eq!(prompt_ordinal(&conversation, "carry on"), None);
        assert_eq!(prompt_ordinal(&conversation, "second"), Some(1));
    }

    #[test]
    fn a_longer_archive_is_recorded_and_a_failed_consolidation_sends_nothing_more() {
        if !crate::test_profile::in_isolated_profile() {
            return;
        }
        let home = bravebot_agent::home::directory().expect("a state directory");
        let data =
            bravebot_agent::bots::data_folder(bravebot_agent::bots::System::current(), |name| {
                std::env::var_os(name)
            })
            .expect("the data folder");
        std::fs::create_dir_all(&home).expect("the state directory");
        std::fs::create_dir_all(&data).expect("the data folder");
        let row = serde_json::json!({
            "slug": "keeper", "name": "Keeper", "purpose": "keeps notes", "avatar": "k",
            "home": "/work", "definition": "keeper", "archived": 0, "retired": 0,
            "created": 1, "updated": 1, "conversations": []
        });
        std::fs::write(
            bravebot_agent::bots::bots_file(&home),
            serde_json::json!({ "bots": [row] }).to_string(),
        )
        .expect("the bots file");
        let mut session = crate::state::Session::new("none");
        session.as_bot("keeper".to_string());
        assert!(super::note_archive(&mut session, 4));
        session.owe_consolidation();
        let next = crate::app::turns::next_after_a_turn(&mut session, |_| Ok(None)).expect("next");
        let (prompt, wrote) = next.expect("choosing the consolidation began no turn");
        assert_eq!(wrote, crate::app::turns::Wrote::Consolidation);
        assert!(session.a_turn_is_running(), "{prompt}");
        session.complete("ok", Vec::new(), 0);
        assert!(!session.a_turn_is_running());
        assert_eq!(
            bravebot_agent::bots::list(&data)
                .rows
                .iter()
                .find(|row| row.slug == "keeper")
                .map(|row| row.archived),
            Some(4)
        );
        assert!(!super::note_archive(&mut session, 4));
        session.owe_consolidation();
        session.status = crate::state::Status::Working;
        session.set_input("typed while it ran");
        assert!(
            session.queue(),
            "the line typed during the turn was not queued"
        );
        let next = crate::app::turns::next_after_a_turn(&mut session, |_| Ok(None)).expect("next");
        let (prompt, wrote) = next.expect("the consolidation went out before the queued line");
        assert!(prompt.contains(".bravebot/memory/keeper.md"), "{prompt}");
        assert_eq!(wrote, crate::app::turns::Wrote::Consolidation);
        assert!(
            !session.consolidating_now(),
            "the flag is raised when the turn is built, not when the prompt is chosen"
        );
        session.complete("ok", Vec::new(), 0);
        assert_eq!(
            session.send_queued().as_deref(),
            Some("typed while it ran"),
            "the queued line did not wait behind the consolidation"
        );
        let again = crate::app::turns::next_after_a_turn(&mut session, |_| Ok(None)).expect("next");
        assert!(
            again.is_none(),
            "one compaction sent something further: {again:?}"
        );

        session.owe_carry_over();
        session.begin_consolidation();
        session.skip_carry_over();
        assert!(session.end_consolidation());
        let during =
            crate::app::turns::next_after_a_turn(&mut session, |_| Ok(None)).expect("next");
        assert!(
            during.is_none(),
            "the round after a consolidation sent the carry-over: {during:?}"
        );
        assert!(
            session.carry_over_is_owed(),
            "skipping the round cleared the carry-over"
        );
        let after = crate::app::turns::next_after_a_turn(&mut session, |_| Ok(None)).expect("next");
        let (carry, carry_wrote) =
            after.expect("the carry-over waited for a turn that did not compact");
        assert!(carry.contains(".bravebot-ui/bots/keeper.md"), "{carry}");
        assert_eq!(carry_wrote, crate::app::turns::Wrote::Consolidation);

        session.begin_consolidation();
        session.unwind_a_refused_bot_turn(&carry, "the folder was refused");
        assert!(
            !session.consolidating_now(),
            "a refused consolidation left the next typed turn tagged as one"
        );
    }

    /// BOT-15, BOT-16, MEMORY-15. Where the definition's memory is withdrawn for the folder, the
    /// consolidation is not sent and the carry-over stays owed, and once the memory is restored
    /// the carry-over goes out.
    ///
    /// Rejects: a consolidation or carry-over turn sent for a withdrawn memory, and a carry-over
    /// that is dropped instead of left owed.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_withdrawn_memory_is_sent_no_consolidation_and_keeps_its_carry_over_owed() {
        if !crate::test_profile::in_isolated_profile() {
            return;
        }
        let home = bravebot_agent::home::directory().expect("a state directory");
        let data =
            bravebot_agent::bots::data_folder(bravebot_agent::bots::System::current(), |name| {
                std::env::var_os(name)
            })
            .expect("the data folder");
        let work = home.join("withdrawn-work");
        std::fs::create_dir_all(&work).expect("the folder");
        std::fs::create_dir_all(&data).expect("the data folder");
        let row = serde_json::json!({
            "slug": "keeper", "name": "Keeper", "purpose": "keeps notes", "avatar": "k",
            "home": "/work", "definition": "keeper", "archived": 0, "retired": 0,
            "created": 1, "updated": 1, "conversations": []
        });
        std::fs::write(
            bravebot_agent::bots::bots_file(&home),
            serde_json::json!({ "bots": [row] }).to_string(),
        )
        .expect("the bots file");
        let workspace = bravebot_agent::Workspace::new(&work).expect("a workspace");
        bravebot_agent::memory::withdraw(&workspace, &home, "keeper").expect("withdrawn");
        let mut session = crate::state::Session::new("none").in_workspace(&work);
        session.as_bot("keeper".to_string());
        session.owe_consolidation();
        session.owe_carry_over();
        let next = crate::app::turns::next_after_a_turn(&mut session, |_| Ok(None)).expect("next");
        assert!(
            next.is_none(),
            "a turn was sent for a withdrawn memory: {next:?}"
        );
        assert!(
            session.carry_over_is_owed(),
            "the carry-over was dropped and not left owed"
        );
        assert!(!session.a_turn_is_running());

        bravebot_agent::memory::restore(&workspace, &home, "keeper").expect("restored");
        let after = crate::app::turns::next_after_a_turn(&mut session, |_| Ok(None)).expect("next");
        let (carry, wrote) = after.expect("the carry-over was not sent after the restore");
        assert!(carry.contains(".bravebot-ui/bots/keeper.md"), "{carry}");
        assert_eq!(wrote, crate::app::turns::Wrote::Consolidation);
    }

    #[test]
    fn a_consolidation_task_is_tagged_and_raises_the_flag_and_a_refused_one_clears_it() {
        let root = crate::testutil::scratch_dir("bot-composed");
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).expect("the directory");
        let mut session = crate::state::Session::new("none");
        session.as_bot("keeper".to_string());
        let workspace = Workspace::new(&root).expect("workspace");
        let stored = bravebot_session::sessions::Handle::begin(
            &root,
            bravebot_session::sessions::Front::Terminal,
            bravebot_stamp::BUILD,
        );
        let run = crate::app::RunSettings::from_settings(&bravebot_config::Settings::default());
        let authority = bravebot_core::file_authority::FileAuthority::new(
            bravebot_agent::workspace::trust_store(&root),
        );
        let task = crate::app::turns::the_turn_task(
            &run,
            &mut session,
            &bravebot_core::permissions::Permissions::new(),
            &workspace,
            &stored,
            &bravebot_core::credentials::Exposed::new(),
            &authority,
            "bring the memory up to date",
            crate::app::turns::Wrote::Consolidation,
            None,
        )
        .into_task();
        assert_eq!(
            task.composed,
            Some(bravebot_agent::conversation::Composed::Consolidation)
        );
        assert!(session.consolidating_now());
        session.unwind_a_refused_bot_turn("bring the memory up to date", "refused");
        assert!(!session.consolidating_now());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn leaving_keeps_a_confirmed_directory_and_restores_the_one_from_before() {
        let root = crate::testutil::scratch_dir("bot-leave");
        let _ = std::fs::remove_dir_all(&root);
        let home = root.join("home");
        let project = root.join("project");
        std::fs::create_dir_all(&home).expect("home");
        std::fs::create_dir_all(&project).expect("project");
        let before = Workspace::new(&project).expect("project");
        let moved = Workspace::new(&home).expect("home");
        let mut session = crate::state::Session::new("none");
        session.remember_workspace_before_the_bot(before.clone());
        assert_eq!(
            session.workspace_to_leave_with(moved.clone()).root(),
            before.root()
        );
        session.note_confirmed_directory(moved.root().to_path_buf());
        assert_eq!(
            session.workspace_to_leave_with(moved.clone()).root(),
            moved.root()
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    /// INSTR-18: the question is asked in the workspace moved into the bot's folder, and leaving
    /// hands back the one from before the move. Rejects a hand-back that drops the answer, after
    /// which the person is asked again in the session that follows.
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    #[test]
    fn leaving_a_bot_keeps_what_was_answered_about_the_shared_skill_directories() {
        use bravebot_agent::opening::{self, Whence};
        let root = crate::testutil::scratch_dir("bot-leave-shared-skills");
        let _ = std::fs::remove_dir_all(&root);
        let home = root.join("home");
        let state = home.join(".bravebot");
        let folder = root.join("folder");
        let project = root.join("project");
        for directory in [".agents/skills", ".claude/skills"] {
            std::fs::create_dir_all(home.join(directory)).expect("a shared directory");
        }
        std::fs::create_dir_all(&folder).expect("folder");
        std::fs::create_dir_all(&project).expect("project");
        let opened = |at: &std::path::Path| {
            Workspace::new(at)
                .expect("a workspace")
                .with_home(Some(home.clone()))
                .with_shared_skills(None, Some(&state))
        };
        let mut before = opened(&project);
        // Held by the clone set aside, as one made in the middle of a session holds it, and ended
        // with that session since.
        opening::answer_shared_skills(&mut before, "~/.agents/skills", true, None);
        let left = {
            let mut session = crate::state::Session::new("none");
            session.remember_workspace_before_the_bot(before.clone());
            session.workspace_to_leave_with(opened(&folder))
        };
        assert_eq!(
            opening::shared_skills_to_ask(Whence::Asked, &left),
            ["~/.agents/skills", "~/.claude/skills"],
            "an answer from an ended session came back"
        );

        let before = opened(&project);
        let mut moved = opened(&folder);
        // One written to the record and one that could not be.
        opening::answer_shared_skills(&mut moved, "~/.agents/skills", true, Some(&state));
        opening::answer_shared_skills(&mut moved, "~/.claude/skills", true, None);
        assert_eq!(
            opening::shared_skills_to_ask(Whence::Asked, &before),
            ["~/.agents/skills", "~/.claude/skills"]
        );

        let mut session = crate::state::Session::new("none");
        session.remember_workspace_before_the_bot(before.clone());
        let left = session.workspace_to_leave_with(moved);

        assert_eq!(left.root(), before.root());
        assert!(opening::shared_skills_to_ask(Whence::Asked, &left).is_empty());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[cfg(unix)]
    #[test]
    fn a_turn_in_a_symlinked_home_is_recorded_under_the_rows_spelling() {
        let root = crate::testutil::scratch_dir("bot-record-spelling");
        let _ = std::fs::remove_dir_all(&root);
        let state = root.join("state");
        let real = root.join("real-data");
        let link = root.join("link-data");
        std::fs::create_dir_all(&state).expect("state");
        std::fs::create_dir_all(&real).expect("data");
        std::os::unix::fs::symlink(&real, &link).expect("link");
        let saved = bravebot_agent::bots::make_in(
            &state,
            &link,
            bravebot_agent::bots::NewBot {
                name: "Keeper".to_string(),
                purpose: "Keeps notes.".to_string(),
                model: None,
                avatar: None,
            },
            1.0,
            std::time::Duration::from_secs(1),
        )
        .expect("a bot");
        let canonical = std::fs::canonicalize(&saved.row.home).expect("home exists");
        let recorded = directory_to_record(&canonical, &saved.row);
        assert_eq!(recorded.to_str(), Some(saved.row.home.as_str()));
        let noted = bravebot_agent::bots::record_conversation_in(
            &state,
            &link,
            &saved.row.slug,
            "s-1",
            recorded.to_str().expect("utf-8"),
            Some(2),
            2.0,
            std::time::Duration::from_secs(1),
        )
        .expect("recorded");
        let row = noted.row.expect("a row");
        assert_eq!(row.last_home.as_ref().map(|home| home.prompt), Some(2));
        assert_eq!(row.conversations.len(), 1);
        assert_eq!(row.conversations[0].directory, saved.row.home);
        let canonical_text = canonical.to_str().expect("utf-8");
        let again = bravebot_agent::bots::record_conversation_in(
            &state,
            &link,
            &saved.row.slug,
            "s-2",
            canonical_text,
            Some(0),
            3.0,
            std::time::Duration::from_secs(1),
        )
        .expect("recorded the canonical text");
        let row = again.row.expect("a row");
        assert_eq!(row.last_home.as_ref().map(|home| home.prompt), Some(2));
        assert_eq!(row.conversations.len(), 2);
        assert_ne!(row.conversations[1].directory, saved.row.home);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_definition_model_is_put_back_once_and_a_later_pick_stays() {
        let mut session = crate::state::Session::new("none");
        session.use_model(Some("opening".to_string()));
        settle_model_for_the_turn(&mut session, None);
        assert_eq!(session.model(), Some("opening"));

        session.use_model(Some("picked".to_string()));
        settle_model_for_the_turn(&mut session, None);
        assert_eq!(session.model(), Some("picked"));

        settle_model_for_the_turn(&mut session, Some("defined"));
        assert_eq!(session.model(), Some("defined"));
        settle_model_for_the_turn(&mut session, None);
        assert_eq!(session.model(), None);

        session.use_model(Some("again".to_string()));
        settle_model_for_the_turn(&mut session, None);
        assert_eq!(session.model(), Some("again"));

        session.use_model(None);
        settle_model_for_the_turn(&mut session, Some("defined"));
        settle_model_for_the_turn(&mut session, None);
        assert_eq!(session.model(), None);
    }

    #[test]
    #[expect(clippy::too_many_lines, reason = "a test fails by panicking")]
    fn a_verbatim_drive_root_is_given_as_the_ordinary_spelling() {
        let row = bravebot_agent::bots::Row {
            slug: "keeper".to_string(),
            name: "Keeper".to_string(),
            purpose: "Keeps notes.".to_string(),
            avatar: "keeper".to_string(),
            model: None,
            home: "/bot/home".to_string(),
            definition: Some("keeper".to_string()),
            session: None,
            conversations: Vec::new(),
            last_home: None,
            archived: 0,
            retired: 0.0,
            created: 1.0,
            updated: 1.0,
        };
        let verbatim = std::path::PathBuf::from(r"\\?\C:\work");
        let recorded = directory_to_record(&verbatim, &row);
        assert_eq!(recorded, std::path::PathBuf::from(r"C:\work"));
        assert!(bravebot_agent::bots::is_absolute_path(
            recorded.to_str().expect("utf-8")
        ));
        assert!(!bravebot_agent::bots::is_absolute_path(
            verbatim.to_str().expect("utf-8")
        ));

        let session = crate::state::Session::new("none");
        session.note_confirmed_directory(verbatim.clone());
        assert_eq!(
            session.confirmed_directories(),
            vec![std::path::PathBuf::from(r"C:\work")]
        );
        assert!(session.root_was_confirmed(&verbatim));
        assert!(session.root_was_confirmed(std::path::Path::new(r"C:\work")));
        assert!(!session.root_was_confirmed(std::path::Path::new(r"C:\other")));

        let share = std::path::PathBuf::from(r"\\?\UNC\files\share\work");
        let recorded = directory_to_record(&share, &row);
        assert_eq!(recorded, std::path::PathBuf::from(r"\\files\share\work"));
        assert!(bravebot_agent::bots::is_absolute_path(
            recorded.to_str().expect("utf-8")
        ));
        session.note_confirmed_directory(share.clone());
        assert!(session.root_was_confirmed(&share));
        assert!(session.root_was_confirmed(std::path::Path::new(r"\\files\share\work")));

        let long_body = "a".repeat(257);
        let long = std::path::PathBuf::from(format!(r"\\?\C:\{long_body}"));
        let ordinary = format!(r"C:\{long_body}");
        let recorded = directory_to_record(&long, &row);
        assert_eq!(recorded, std::path::PathBuf::from(&ordinary));
        assert!(bravebot_agent::bots::is_absolute_path(
            recorded.to_str().expect("utf-8")
        ));
        assert!(!recorded.to_str().expect("utf-8").starts_with(r"\\?\"));
        session.note_confirmed_directory(long.clone());
        assert!(session.root_was_confirmed(&long));
        assert!(session.root_was_confirmed(std::path::Path::new(&ordinary)));

        let root = crate::testutil::scratch_dir("bot-verbatim");
        let _ = std::fs::remove_dir_all(&root);
        let state = root.join("state");
        let data = root.join("data");
        std::fs::create_dir_all(&state).expect("state");
        std::fs::create_dir_all(&data).expect("data");
        let saved = bravebot_agent::bots::make_in(
            &state,
            &data,
            bravebot_agent::bots::NewBot {
                name: "Keeper".to_string(),
                purpose: "Keeps notes.".to_string(),
                model: None,
                avatar: None,
            },
            1.0,
            std::time::Duration::from_secs(1),
        )
        .expect("a bot");
        let ordinary = std::path::Path::new(r"C:\work");
        let noted = bravebot_agent::bots::record_conversation_in(
            &state,
            &data,
            &saved.row.slug,
            "s-1",
            ordinary.to_str().expect("utf-8"),
            Some(1),
            2.0,
            std::time::Duration::from_secs(1),
        )
        .expect("recorded");
        let noted = noted.row.expect("a row");
        assert_eq!(noted.conversations[0].directory, r"C:\work");
        assert!(noted.last_home.is_none());
        let refused = bravebot_agent::bots::record_conversation_in(
            &state,
            &data,
            &saved.row.slug,
            "s-2",
            verbatim.to_str().expect("utf-8"),
            Some(1),
            3.0,
            std::time::Duration::from_secs(1),
        );
        assert!(matches!(
            refused,
            Err(bravebot_agent::bots::Refused::Conversation)
        ));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_turn_is_refused_when_the_row_is_gone_the_definition_is_missing_the_folder_holds_the_home_or_the_folder_is_not_one_of_the_three()
     {
        if !crate::test_profile::in_isolated_profile() {
            return;
        }
        let profile = bravebot_agent::home::profile().expect("a profile");
        let bot_home = profile.join("keeper-home");
        std::fs::create_dir_all(&bot_home).expect("the bot home");
        let home_text = bot_home.to_str().expect("a utf-8 home");
        let scratch = crate::testutil::scratch_dir("bot-gate");
        let _ = std::fs::remove_dir_all(&scratch);
        std::fs::create_dir_all(&scratch).expect("a scratch directory");
        let elsewhere = Workspace::new(&scratch).expect("a workspace");
        let mut session = crate::state::Session::new("none");
        session.as_bot("missing".to_string());
        write_bots(&serde_json::json!([]));
        refused(gate_turn(&mut session, &elsewhere), "no bot named");

        write_bots(&serde_json::json!([{
            "slug": "keeper",
            "name": "Keeper",
            "purpose": "Keeps notes.",
            "home": home_text,
            "definition": "keeper",
        }]));
        session.as_bot("keeper".to_string());
        let home = Workspace::new(&bot_home).expect("the home");
        match gate_turn(&mut session, &home) {
            TurnGate::Ready(name) => assert_eq!(name, "keeper"),
            TurnGate::Refused(why) => panic!("the home was refused: {why}"),
            TurnGate::NotABot => panic!("the session was not a bot"),
        }

        write_bots(&serde_json::json!([{
            "slug": "keeper",
            "name": "Keeper",
            "purpose": "Keeps notes.",
            "home": home_text,
        }]));
        refused(gate_turn(&mut session, &home), "does not resolve");

        write_bots(&serde_json::json!([{
            "slug": "keeper",
            "name": "Keeper",
            "purpose": "Keeps notes.",
            "home": home_text,
            "definition": "keeper",
        }]));
        let state = bravebot_agent::home::directory().expect("the state directory");
        std::fs::create_dir_all(&state).expect("the state directory");
        let state = std::fs::canonicalize(&state).expect("the state directory");
        let holding = Workspace::new(state.parent().expect("a parent")).expect("the parent");
        refused(
            gate_turn(&mut session, &holding),
            "holds the home directory",
        );
        refused(gate_turn(&mut session, &elsewhere), "has not been given");

        // macOS rejects the directory name before the gate can refuse it.
        #[cfg(target_os = "linux")]
        {
            use std::os::unix::ffi::OsStringExt;
            let mut bytes = scratch.join("odd").into_os_string().into_vec();
            bytes.push(0xff);
            let path = std::path::PathBuf::from(std::ffi::OsString::from_vec(bytes));
            std::fs::create_dir(&path).expect("a directory whose name is not text");
            let unnamed = Workspace::new(&path).expect("that directory");
            refused(gate_turn(&mut session, &unnamed), "not text");
            let _ = std::fs::remove_dir(&path);
        }
        let _ = std::fs::remove_dir_all(&scratch);
    }

    /// The same id can be recorded in two directories, and opening one uses the directory that was chosen.
    #[test]
    fn opening_the_chosen_directory_when_two_conversations_share_an_id() {
        if !crate::test_profile::in_isolated_profile() {
            return;
        }
        let root = crate::testutil::scratch_dir("bot-open-pair");
        let _ = std::fs::remove_dir_all(&root);
        let first = root.join("first");
        let second = root.join("second");
        let home = root.join("home");
        let elsewhere = root.join("elsewhere");
        for path in [&first, &second, &home, &elsewhere] {
            std::fs::create_dir_all(path).expect("a directory");
        }
        let text = |path: &std::path::Path| path.to_str().expect("utf-8").to_string();
        let first_text = text(&first);
        let second_text = text(&second);
        write_record(&first, "same");
        write_record(&second, "same");
        write_bots(&serde_json::json!([{
            "slug": "keeper",
            "name": "Keeper",
            "purpose": "Keeps notes.",
            "home": text(&home),
            "conversations": [
                {"id": "same", "directory": first_text},
                {"id": "same", "directory": second_text},
            ],
        }]));
        let at = |directory: &str| crate::state::ConversationAt {
            id: "same".to_string(),
            directory: directory.to_string(),
        };

        let mut workspace = Workspace::new(&elsewhere).expect("a workspace");
        let opened =
            super::open(&mut workspace, "keeper", Some(&at(&second_text))).expect("the second");
        assert_eq!(opened.folder, second_text);

        let mut workspace = Workspace::new(&elsewhere).expect("a workspace");
        let opened =
            super::open(&mut workspace, "keeper", Some(&at(&first_text))).expect("the first");
        assert_eq!(opened.folder, first_text);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// A chosen pair the row no longer lists does not start the session in the bot's home.
    #[test]
    fn a_conversation_missing_from_the_row_does_not_open_the_home() {
        if !crate::test_profile::in_isolated_profile() {
            return;
        }
        let root = crate::testutil::scratch_dir("bot-open-gone");
        let _ = std::fs::remove_dir_all(&root);
        let first = root.join("first");
        let second = root.join("second");
        let home = root.join("home");
        let elsewhere = root.join("elsewhere");
        for path in [&first, &second, &home, &elsewhere] {
            std::fs::create_dir_all(path).expect("a directory");
        }
        let text = |path: &std::path::Path| path.to_str().expect("utf-8").to_string();
        write_bots(&serde_json::json!([{
            "slug": "keeper",
            "name": "Keeper",
            "purpose": "Keeps notes.",
            "home": text(&home),
            "conversations": [
                {"id": "same", "directory": text(&first)},
                {"id": "same", "directory": text(&second)},
            ],
        }]));
        let chosen = crate::state::ConversationAt {
            id: "same".to_string(),
            directory: text(&root.join("neither")),
        };
        let mut workspace = Workspace::new(&elsewhere).expect("a workspace");
        let before = workspace.root().to_path_buf();
        let refused = match super::open(&mut workspace, "keeper", Some(&chosen)) {
            Err(refused) => refused,
            Ok(opened) => panic!("opened {} instead of refusing", opened.folder),
        };
        assert!(
            refused
                .to_lowercase()
                .contains("no longer in this bot's list"),
            "{refused}"
        );
        assert_eq!(workspace.root(), before);
        assert_ne!(
            workspace.root(),
            std::fs::canonicalize(&home).expect("the home")
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    /// Enter on the second conversation carries that directory, not the first row with the same id.
    #[test]
    fn the_conversations_list_carries_the_selected_directory() {
        use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

        let conversations = [("/bots/first", "same"), ("/bots/second", "same")]
            .into_iter()
            .map(|(directory, id)| bravebot_agent::bots::Conversation {
                id: id.to_string(),
                directory: directory.to_string(),
            })
            .collect();
        let row = bravebot_agent::bots::Row {
            slug: "keeper".to_string(),
            name: "Keeper".to_string(),
            purpose: "Keeps notes.".to_string(),
            avatar: "keeper".to_string(),
            model: None,
            home: "/bots/home".to_string(),
            definition: None,
            session: None,
            conversations,
            last_home: None,
            archived: 0,
            retired: 0.0,
            created: 1.0,
            updated: 1.0,
        };
        let mut session = crate::state::Session::new("none")
            .in_layout(crate::layout::Layout::Bots)
            .with_bots(crate::bots_pane::State::listing(
                bravebot_agent::bots::Listing {
                    rows: vec![row],
                    ..bravebot_agent::bots::Listing::default()
                },
                None,
            ));
        session.laid.columns = 120;
        session.bots_mut().set_focus(crate::bots_pane::Focus::Panes);
        let key = |code| KeyEvent::new(code, KeyModifiers::NONE);
        crate::app::handle_key(&mut session, key(KeyCode::Tab));
        assert!(session.bots().list_is_conversations());
        crate::app::handle_key(&mut session, key(KeyCode::Down));
        crate::app::handle_key(&mut session, key(KeyCode::Enter));
        let open = session
            .take_bot_open()
            .expect("Enter begins the conversation");
        let chosen = open.conversation.expect("the selected conversation");
        assert_eq!(chosen.id, "same");
        assert_eq!(chosen.directory, "/bots/second");
    }

    fn write_record(directory: &std::path::Path, id: &str) {
        use bravebot_session::sessions::{Front, Handle, Standing};
        let canonical = std::fs::canonicalize(directory).expect("canonical");
        let mut stored = Handle::begin_as(
            id.to_string(),
            &canonical,
            Front::Terminal,
            bravebot_stamp::BUILD,
        );
        let session = crate::state::Session::new("none");
        let conversation = bravebot_agent::conversation::Conversation::new();
        let trust = bravebot_core::trust::TrustStore::new(&canonical);
        let programs = bravebot_core::programs::TrustedPrograms::new();
        let snapshot = conversation.snapshot();
        let history = session.turn_history();
        let spend = session.spend_by_turn();
        let timing = session.timing_by_turn();
        let todos = session.todos_by_turn();
        let rewind = session.rewind.points();
        stored.save(
            "kept",
            Standing {
                history: Some(history),
                conversation: &snapshot,
                turns: session.turns,
                tokens: session.tokens,
                split: session.split(),
                spend,
                timing,
                model: None,
                todos: &todos,
                asides: &[],
                trust: &trust,
                programs: &programs,
                directories: &[],
                manifest: None,
                rewind,
                checkouts: &[],
                touched: None,
                answered_by_mode: false,
            },
        );
    }

    #[test]
    fn a_chosen_conversation_whose_record_cannot_be_read_does_not_start() {
        if !crate::test_profile::in_isolated_profile() {
            return;
        }
        let root = crate::testutil::scratch_dir("bot-open-unreadable");
        let _ = std::fs::remove_dir_all(&root);
        let folder = root.join("folder");
        let home = root.join("home");
        let elsewhere = root.join("elsewhere");
        for path in [&folder, &home, &elsewhere] {
            std::fs::create_dir_all(path).expect("a directory");
        }
        let text = |path: &std::path::Path| path.to_str().expect("utf-8").to_string();
        let folder_text = text(&folder);
        write_bots(&serde_json::json!([{
            "slug": "keeper",
            "name": "Keeper",
            "purpose": "Keeps notes.",
            "home": text(&home),
            "conversations": [{"id": "kept", "directory": folder_text}],
        }]));
        let chosen = crate::state::ConversationAt {
            id: "kept".to_string(),
            directory: folder_text.clone(),
        };
        let mut workspace = Workspace::new(&elsewhere).expect("a workspace");
        let before = workspace.root().to_path_buf();
        let refused = match super::open(&mut workspace, "keeper", Some(&chosen)) {
            Err(refused) => refused,
            Ok(opened) => panic!(
                "opened {} instead of refusing an unreadable conversation",
                opened.folder
            ),
        };
        assert!(
            refused.to_lowercase().contains("could not be read"),
            "{refused}"
        );
        assert_eq!(workspace.root(), before);

        write_record(&folder, "kept");
        let canonical = std::fs::canonicalize(&folder).expect("canonical");
        let store = bravebot_session::sessions::project_directory(&canonical).expect("the store");
        std::fs::write(store.join("kept.json"), "{").expect("an unreadable record");
        let mut workspace = Workspace::new(&elsewhere).expect("a workspace");
        let refused = match super::open(&mut workspace, "keeper", Some(&chosen)) {
            Err(refused) => refused,
            Ok(opened) => panic!("opened {} from a record that does not parse", opened.folder),
        };
        assert!(
            refused.to_lowercase().contains("could not be read"),
            "{refused}"
        );

        let mut workspace = Workspace::new(&elsewhere).expect("a workspace");
        let opened = super::open(&mut workspace, "keeper", None).expect("the home");
        assert_eq!(opened.folder, text(&home));
        assert!(opened.resume.is_none());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[cfg(unix)]
    #[test]
    fn a_conversation_reached_through_a_symlink_loads_the_record_of_the_canonical_directory() {
        if !crate::test_profile::in_isolated_profile() {
            return;
        }
        let root = crate::testutil::scratch_dir("bot-open-link");
        let _ = std::fs::remove_dir_all(&root);
        let real = root.join("real");
        let home = root.join("home");
        let elsewhere = root.join("elsewhere");
        for path in [&real, &home, &elsewhere] {
            std::fs::create_dir_all(path).expect("a directory");
        }
        let link = root.join("link");
        std::os::unix::fs::symlink(&real, &link).expect("a symlink");
        write_record(&real, "kept");
        let text = |path: &std::path::Path| path.to_str().expect("utf-8").to_string();
        let link_text = text(&link);
        write_bots(&serde_json::json!([{
            "slug": "keeper",
            "name": "Keeper",
            "purpose": "Keeps notes.",
            "home": text(&home),
            "conversations": [{"id": "kept", "directory": link_text}],
        }]));
        let chosen = crate::state::ConversationAt {
            id: "kept".to_string(),
            directory: link_text.clone(),
        };
        let mut workspace = Workspace::new(&elsewhere).expect("a workspace");
        let opened =
            super::open(&mut workspace, "keeper", Some(&chosen)).expect("the linked folder");
        assert_eq!(opened.folder, link_text);
        assert!(
            opened.resume.is_some(),
            "the record saved at the canonical directory was not loaded"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    /// BOT-11. The pane lists a conversation the moment the turn records it. Archive, edit and
    /// leaving are not what puts it on the list.
    #[test]
    fn a_finished_turn_is_listed_in_the_pane_without_archive_edit_or_leaving() {
        if !crate::test_profile::in_isolated_profile() {
            return;
        }
        write_bots(&serde_json::json!([{
            "slug": "keeper",
            "name": "Keeper",
            "purpose": "Keeps notes.",
            "home": "/bots/keeper",
        }]));
        let mut session =
            crate::state::Session::new("none").with_bots(crate::bots_pane::State::read());
        session.as_bot("keeper".to_string());
        session
            .bots_mut()
            .press(ratatui::crossterm::event::KeyEvent::new(
                ratatui::crossterm::event::KeyCode::Tab,
                ratatui::crossterm::event::KeyModifiers::NONE,
            ));
        assert!(session.bots().list_is_conversations());
        let before = pane_text(session.bots());
        assert!(
            !before.contains("/talk/one"),
            "the conversation was listed before the turn:\n{before}"
        );

        super::record_finished_turn(
            &mut session,
            "sess-1",
            std::path::Path::new("/talk/one"),
            false,
            None,
        );
        let stored = bravebot_agent::home::directory().expect("the state directory");
        let file = std::fs::read_to_string(bravebot_agent::bots::bots_file(&stored))
            .expect("the bots file");
        assert!(
            file.contains("sess-1") && file.contains("/talk/one"),
            "the turn was not recorded:\n{file}"
        );

        let after = pane_text(session.bots());
        assert!(
            after.contains("/talk/one"),
            "the recorded conversation was not listed:\n{after}"
        );
        assert!(session.bots().message().is_none(), "{after}");
    }

    fn pane_text(state: &crate::bots_pane::State) -> String {
        let width = 48;
        let height = 8;
        let area = ratatui::layout::Rect::new(0, 0, width, height);
        let mut terminal =
            ratatui::Terminal::new(ratatui::backend::TestBackend::new(width, height))
                .expect("terminal");
        terminal
            .draw(|frame| crate::bots_pane::draw(frame.buffer_mut(), area, state, true))
            .expect("draw");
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

    fn write_bots(entries: &serde_json::Value) {
        let home = bravebot_agent::home::directory().expect("the state directory");
        std::fs::create_dir_all(&home).expect("the state directory");
        std::fs::write(
            bravebot_agent::bots::bots_file(&home),
            serde_json::json!({"bots": entries}).to_string(),
        )
        .expect("the bots file");
    }

    fn refused(gate: TurnGate, needle: &str) {
        match gate {
            TurnGate::Refused(why) => {
                assert!(why.to_lowercase().contains(needle), "the refusal was {why}")
            }
            TurnGate::Ready(name) => panic!("the turn was ready under {name}"),
            TurnGate::NotABot => panic!("the session was not a bot"),
        }
    }
}
