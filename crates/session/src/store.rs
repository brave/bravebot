//! Where global state lives on disk.
//!
//! `~/.bravebot` holds anything that should outlive a session: prompt history, the model the user
//! chose, the theme they paint the interface in, and how they edit text. The directory rather than a
//! per-project file, for the same reason in each case: a question worth asking again is usually worth
//! asking in another checkout too, and which model to think with, which theme to draw in and which
//! keys move the caret are not properties of a checkout.
//!
//! Every operation here degrades to doing nothing. A missing home directory, a read-only disk, a
//! corrupt file: none of that is worth refusing to start over, because the session works without
//! any of it, falling back to the configured default.
//!
//! An incognito session is the same shape deliberately rather than by accident: [`writable`]
//! answers `None`, and every write below takes the branch it already had for a machine with no
//! home. Reads are untouched, so the session still opens with the model and theme the user chose.
//!
//! [`load_vetting`] is the one read resolved through [`writable`] as well, so a session that adds
//! nothing here inherits nothing from that file either. The model and the theme decide what a
//! session looks like; that one decides whether somebody is asked before content nobody vouched
//! for reaches the planner, and a private session is the wrong place to inherit an answer to it.
//!
//! # What comes back is not trusted
//!
//! A history file can be edited, and on a shared machine it can be edited by someone else. So a
//! recalled prompt is not fed to a turn: it is placed in the input box, where the user reads it
//! and presses Enter. That keystroke is what makes it trusted, exactly as typing it would have.
//!
//! The model file is a name, not an instruction, and it lands in a request's routing field. What
//! makes that safe is not the file: it is that the whole directory is the user's own configuration
//! surface, on the footing [`bravebot_core::policy::Policy::label_user_configuration`] describes, and
//! that a name the server does not recognise is refused or reset by it rather than obeyed.

/// Re-exported so a caller can hold what [`effort`] answered with.
///
/// The level is a field of the protocol that carries it, and the crates that resolve one do not all
/// speak that protocol: `bravebot-cli` reaches a model through `bravebot-agent` and names nothing of
/// the wire format ([layering](../../../docs/specs/layering.md)). It already takes this type from
/// here and hands it back; naming it through the same door is what lets it keep one.
pub use bravebot_aichat::protocol::Effort;
use std::io::Write;
use std::path::{Path, PathBuf};

/// One prompt as it was sent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    /// What was typed, newlines and all.
    pub prompt: String,
    /// When it was sent, in seconds since the epoch.
    ///
    /// `None` for an entry stored before times were kept. Read as "no age to show" rather than as
    /// the epoch, which would date every old prompt to 1970.
    pub at: Option<u64>,
    /// The workspace it was sent from.
    ///
    /// `None` for an entry stored before that was kept, and for one sent from nowhere in
    /// particular. Such an entry belongs to no project and so is never what a narrowed search
    /// answers with, but it is still there under the wider one.
    pub project: Option<String>,
}

impl Entry {
    /// A prompt sent now, from `project`.
    pub fn sent(prompt: impl Into<String>, project: Option<String>) -> Self {
        Self {
            prompt: prompt.into(),
            at: Some(now()),
            project,
        }
    }

    /// A prompt read back from a file that stored nothing else about it.
    pub fn recalled(prompt: impl Into<String>) -> Self {
        Self {
            prompt: prompt.into(),
            at: None,
            project: None,
        }
    }

    /// The first line, which is what a one-row list can show of a paragraph.
    pub fn opening(&self) -> &str {
        self.prompt.lines().next().unwrap_or("")
    }

    /// How many lines the prompt runs to.
    pub fn lines(&self) -> usize {
        self.prompt.lines().count().max(1)
    }
}

/// Seconds since the epoch, or zero on a clock that cannot say.
///
/// Zero rather than a failure: a prompt is still worth storing on a machine whose clock is wrong,
/// and an age nobody can compute is a missing column rather than a reason to lose the prompt.
fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|since| since.as_secs())
        .unwrap_or(0)
}

/// The history file inside the global state directory.
const HISTORY_FILE: &str = "history";

/// Held while the history file is appended to or replaced.
const HISTORY_LOCK_FILE: &str = "history.lock";

/// The chosen model, one line, inside the global state directory.
const MODEL_FILE: &str = "model";

/// Per-project chosen models, one file per project inside the global state directory, named by the
/// readable name of the project followed by a digest of its path.
const PROJECT_MODEL_DIR: &str = "project-model";

/// The chosen theme, one line, inside the global state directory.
const THEME_FILE: &str = "theme";

/// The chosen effort level, one line, inside the global state directory.
const EFFORT_FILE: &str = "effort";

/// Per-project chosen effort levels, one file per project inside the global state directory, named
/// as the project models are.
const PROJECT_EFFORT_DIR: &str = "project-effort";

/// The chosen style of editing, one line, inside the global state directory.
///
/// Named for the setting a file spells rather than for the type here, so somebody looking at both
/// sees one name.
const EDITING_FILE: &str = "editor-mode";

/// The language the person chose with `/language`, one locale tag, inside the global state
/// directory.
///
/// Named for the settings key rather than for the command, as the editing style's file is, so
/// somebody looking at the file and at `language` in a settings file sees one name.
const LANGUAGE_FILE: &str = "language";

/// The standing answer about auto-vetting, one word, inside the global state directory.
///
/// Named for the setting rather than for the type, as the editing style's file is, so somebody
/// looking at the file and at `vetting.auto` in a settings file sees one name.
const VETTING_FILE: &str = "vetting";

/// What the person last chose with the usage-ping switch, one word, inside the global state
/// directory.
///
/// Named for the setting rather than the type, as the vetting file is, so somebody looking at the
/// file and at `usagePing` in a settings file sees one name.
const USAGE_PING_FILE: &str = "usage-ping";

/// Present once a front end has told the person what the usage ping sends, inside the global state
/// directory.
const USAGE_PING_NOTICE_FILE: &str = "usage-ping-notice";

/// Whether the info panel was last left open, one word, inside the global state directory.
const PANEL_FILE: &str = "panel";

/// How many columns the info panel was last dragged to, a number, inside the global state
/// directory.
const PANEL_WIDTH_FILE: &str = "panel-width";

/// The sections of the info panel the person turned off, one word on each line, inside the global
/// state directory. Named for the command that chooses them, as the panel's file is.
const SIDEBAR_FILE: &str = "sidebar";

/// Whether the person has read what `/caffeinate` does and turned it on, one word, inside the
/// global state directory.
const CAFFEINATE_FILE: &str = "caffeinate";

/// The embeddings endpoint the person was told retrieval sends to when they turned it on, one
/// line, inside the global state directory (RETRIEVE-25).
const RETRIEVAL_DISCLOSED_FILE: &str = "retrieval-disclosed";

/// The longest model name worth reading back.
///
/// A name goes into a request field, and one this long is not a name the endpoint listed. Bounded
/// so a corrupt or overwritten file cannot turn into an absurd request.
const MAX_MODEL_BYTES: usize = 128;

/// The longest theme name worth reading back.
///
/// A name is only looked up in the built-in set and in `~/.bravebot/themes`. Bounded so a corrupt
/// file cannot turn into an absurd lookup.
const MAX_THEME_BYTES: usize = 128;

/// The longest language tag worth reading back.
///
/// The tag is only matched against the catalogs that shipped, so what is bounded here is a file
/// anybody with the account can edit being handed on at any length.
const MAX_LANGUAGE_BYTES: usize = 128;

/// The longest sidebar file worth reading back.
///
/// The file holds at most the ten section ids, about 150 bytes, so one past this is not a file the
/// program wrote and is read as absent rather than split into lines.
const MAX_SIDEBAR_BYTES: usize = 1024;

/// The longest style of editing worth reading back.
///
/// The word is only matched against the styles the interface knows, and it used to come back as one
/// of them: the type made the bound. What crosses this boundary now is a word, so the bound is
/// stated here instead, and a caller that does something other than match it is not handed an
/// arbitrary file.
const MAX_EDITING_BYTES: usize = 128;

/// Prompts kept on disk.
///
/// Bounded so the file cannot grow without limit on a machine that is used for years. The oldest
/// entries are dropped, since recall walks backwards from the newest.
const MAX_ENTRIES: usize = 1_000;

/// The longest prompt worth storing.
///
/// A pasted file would otherwise sit in history forever, and recalling it is not useful: it is far
/// past what the input box can show at once.
const MAX_ENTRY_BYTES: usize = 4_096;

/// The longest stored line worth reading back.
///
/// A line holds the prompt and the two facts recorded beside it, so it is the prompt's cap plus
/// room for a stamp and a path rather than the cap itself.
const MAX_LINE_BYTES: usize = MAX_ENTRY_BYTES + 1_024;

/// What separates the fields of a stored line.
///
/// A tab because a path may hold spaces, and because a prompt that holds tabs is stored with them
/// escaped, so nothing inside a field can be read as the end of it.
const FIELD: char = '\t';

/// The global state directory, or `None` when there is no home to put it in.
///
/// Delegated rather than computed again here: the agent reads standing instructions and skills
/// from the same directory, and two definitions of where it is would eventually disagree.
pub fn directory() -> Option<PathBuf> {
    bravebot_agent::home::directory()
}

/// The global state directory when it may be written to, or `None` when it may not.
///
/// Every function below that writes resolves the directory through this rather than through
/// [`directory`], so an incognito session finds no directory to write into and takes the path each
/// of them already had for a machine with no home. Reading is unchanged: a private session still
/// recalls the model and theme the user chose, it simply adds nothing to them.
fn writable() -> Option<PathBuf> {
    bravebot_agent::home::writable()
}

/// The global state directory once it exists and is readable only by its owner, or `None` where it
/// may not be written or could not be made so.
///
/// Resolved through [`writable`], so an incognito session gets `None` here and every choice below
/// writes nothing. The directory is created, or an existing one narrowed, before anything is
/// written into it ([STATE-1](../../../docs/specs/state-directory.md#STATE-1)).
fn ready() -> Option<PathBuf> {
    let dir = writable()?;
    bravebot_agent::home::create_directory(&dir).ok()?;
    Some(dir)
}

/// Write `contents` as `file` in the global state directory, and say whether it was kept.
///
/// Written to a temporary file and renamed, so an interrupted write leaves the previous choice
/// rather than half of the new one. Most callers drop the answer: a choice that could not be saved
/// still applies to the session that made it.
fn keep(file: &str, contents: &[u8]) -> bool {
    ready().is_some_and(|dir| bravebot_agent::home::replace(&dir.join(file), contents).is_ok())
}

/// Remove `file` from the global state directory, and say whether it is gone.
///
/// A file that was not there is already gone, so that counts as done.
fn forget(file: &str) -> bool {
    let Some(dir) = ready() else {
        return false;
    };
    match std::fs::remove_file(dir.join(file)) {
        Ok(()) => true,
        Err(error) => error.kind() == std::io::ErrorKind::NotFound,
    }
}

/// The path of a per-project record under `subdir` in the global state directory.
///
/// Filed under [`bravebot_agent::home::exact_key_for`], which ends in a digest of the path, so two
/// directories whose names reduce to one readable name have two records.
fn project_file(subdir: &str, project: &Path) -> Option<PathBuf> {
    Some(directory()?.join(subdir).join(project_key(project)))
}

/// The key a record of `project` is filed under: [`bravebot_agent::home::exact_key_for`] of the
/// directory as the file system resolves it, so a directory reached through a link, a relative
/// path or the terminal's canonical workspace root has one record. A directory that cannot be
/// resolved, as one that is gone, is keyed as it was spelled.
fn project_key(project: &Path) -> String {
    let resolved = project
        .canonicalize()
        .unwrap_or_else(|_| project.to_path_buf());
    bravebot_agent::home::exact_key_for(&resolved)
}

/// Write `contents` for `project` under `subdir` in the global state directory, and say whether
/// it was kept.
fn keep_for_project(subdir: &str, project: &Path, contents: &[u8]) -> bool {
    let Some(dir) = ready() else {
        return false;
    };
    let parent = dir.join(subdir);
    if bravebot_agent::home::create_directory(&parent).is_err() {
        return false;
    }
    bravebot_agent::home::replace(&parent.join(project_key(project)), contents).is_ok()
}

/// What removing a record came to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Forgotten {
    /// The record was there and is deleted.
    Removed,
    /// There was no record to delete.
    Absent,
    /// The record is there and removing it failed for a reason other than its absence.
    Failed,
    /// The state directory may not be written, as in an incognito session or with no home, so
    /// nothing was removed and a record may still be there. A directory that policy allows but
    /// that could not be prepared is [`Forgotten::Failed`].
    Unwritable,
}

/// Remove the record for `project` under `subdir` in the global state directory, and say what
/// came of it.
fn forget_for_project(subdir: &str, project: &Path) -> Forgotten {
    let Some(state) = writable() else {
        return Forgotten::Unwritable;
    };
    // Preparing the directory can fail for a reason that has nothing to do with policy: the record
    // may still be there, so that is a failure to remove it and not a directory that may not be written.
    if bravebot_agent::home::create_directory(&state).is_err() {
        return Forgotten::Failed;
    }
    let path = state.join(subdir).join(project_key(project));
    match std::fs::remove_file(path) {
        Ok(()) => Forgotten::Removed,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Forgotten::Absent,
        Err(_) => Forgotten::Failed,
    }
}

/// Read stored prompts, oldest first.
///
/// Returns an empty list when there is nothing to read, or when what is there cannot be parsed.
/// Lines are trimmed of the newline they are stored with; blank lines are skipped so a
/// hand-edited file cannot inject empty entries.
pub fn load_history() -> Vec<Entry> {
    let Some(path) = directory().map(|dir| dir.join(HISTORY_FILE)) else {
        return Vec::new();
    };
    let Ok(contents) = std::fs::read_to_string(path) else {
        return Vec::new();
    };
    parse_history(&contents)
}

/// Turn a file's contents into entries.
///
/// Separate from the I/O so the decoding is testable, and because the rules matter: a prompt
/// containing a newline was stored escaped, and an over-long line is dropped rather than truncated
/// to half a question.
pub fn parse_history(contents: &str) -> Vec<Entry> {
    let mut entries: Vec<Entry> = contents
        .lines()
        .filter(|line| !line.trim().is_empty())
        // The line first, which bounds the work, and then the prompt inside it, which is what the
        // cap is about: a pasted file is not worth storing and would not be worth recalling.
        .filter(|line| line.len() <= MAX_LINE_BYTES)
        .map(parse_entry)
        .filter(|entry| entry.prompt.len() <= MAX_ENTRY_BYTES)
        .collect();

    // A file longer than the cap is read from its end: those are the entries recall reaches first.
    if entries.len() > MAX_ENTRIES {
        entries.drain(..entries.len() - MAX_ENTRIES);
    }
    entries
}

/// One stored line as an entry.
///
/// Two shapes are read. The one written here is three fields: when it was sent, where from, and
/// the prompt. A line that is not that shape is a prompt on its own, which is what every line of a
/// file written before those two facts were kept looks like. Read rather than discarded, because
/// somebody's history is the one file here whose loss they would notice.
///
/// The prompt is last so that a tab inside it needs no thought: only the first two are split on.
fn parse_entry(line: &str) -> Entry {
    let mut fields = line.splitn(3, FIELD);
    let (Some(at), Some(project), Some(prompt)) = (fields.next(), fields.next(), fields.next())
    else {
        return Entry::recalled(unescape(line));
    };
    let Ok(at) = at.parse::<u64>() else {
        // A first field that is not a number is not a stamp, so the line is a prompt that happens
        // to hold tabs rather than a record written by this program.
        return Entry::recalled(unescape(line));
    };

    let project = unescape(project);
    Entry {
        prompt: unescape(prompt),
        at: Some(at),
        project: (!project.is_empty()).then_some(project),
    }
}

/// One entry as a line, without its newline.
fn encode(entry: &Entry) -> String {
    match entry.at {
        // Written back the way it was read, since inventing a time for it would date a prompt to
        // whenever the file was next rewritten.
        None => escape(&entry.prompt),
        Some(at) => format!(
            "{at}{FIELD}{}{FIELD}{}",
            escape(entry.project.as_deref().unwrap_or_default()),
            escape(&entry.prompt)
        ),
    }
}

/// Append one prompt to the history file.
///
/// Best-effort by design: a failure here must not interrupt a session, so nothing is reported.
/// Appending rather than rewriting keeps the cost independent of how much history exists.
pub fn append_history(entry: &Entry) {
    if entry.prompt.trim().is_empty() || entry.prompt.len() > MAX_ENTRY_BYTES {
        return;
    }
    let Some(dir) = writable() else {
        return;
    };
    if bravebot_agent::home::create_directory(&dir).is_err() {
        return;
    }

    let line = format!("{}\n", encode(entry));
    // Held so a removal that is rewriting the file cannot rename over this line. An append that
    // cannot take the lock is still written, since losing one prompt here is worse than racing.
    let _lock = lock_history(&dir);
    let _ = bravebot_agent::home::append_to_file(&dir.join(HISTORY_FILE))
        .and_then(|mut file| file.write_all(line.as_bytes()));
}

/// Hold the history file's lock until the returned handle is dropped.
fn lock_history(dir: &std::path::Path) -> Option<std::fs::File> {
    let file = bravebot_agent::home::append_to_file(&dir.join(HISTORY_LOCK_FILE)).ok()?;
    file.lock().ok()?;
    Some(file)
}

/// Remove the one stored line that is `entry`, leaving every other stored prompt in place.
///
/// For a cancelled prompt. The stored file is read again under the lock rather than replaced with
/// this session's list, because other sessions have appended to it since this one loaded it. The
/// newest matching line is the one removed, which is the one this session wrote. Nothing is
/// written when no line matches.
pub fn remove_history_entry(entry: &Entry) {
    let Some(dir) = writable() else {
        return;
    };
    let Some(_lock) = lock_history(&dir) else {
        return;
    };
    let path = dir.join(HISTORY_FILE);
    let Ok(contents) = std::fs::read_to_string(&path) else {
        return;
    };
    let mut entries = parse_history(&contents);
    let Some(at) = entries.iter().rposition(|stored| stored == entry) else {
        return;
    };
    entries.remove(at);
    write_history(&dir, &entries);
}

/// Rewrite the file with exactly these entries.
///
/// Replaces whatever is stored, so a caller that holds only what it loaded at the start would take
/// away what other sessions added since. A cancelled prompt is removed with
/// [`remove_history_entry`]. Written to a temporary file and renamed so an interrupted write
/// cannot leave a half-truncated history.
pub fn save_history(entries: &[Entry]) {
    let Some(dir) = writable() else {
        return;
    };
    let _lock = lock_history(&dir);
    write_history(&dir, entries);
}

/// Write the entries within the cap. The caller holds the lock.
fn write_history(dir: &std::path::Path, entries: &[Entry]) {
    if bravebot_agent::home::create_directory(dir).is_err() {
        return;
    }

    let start = entries.len().saturating_sub(MAX_ENTRIES);
    let body: String = entries[start..]
        .iter()
        .filter(|entry| !entry.prompt.trim().is_empty() && entry.prompt.len() <= MAX_ENTRY_BYTES)
        .map(|entry| format!("{}\n", encode(entry)))
        .collect();

    let _ = bravebot_agent::home::replace(&dir.join(HISTORY_FILE), body.as_bytes());
}

/// The model the user chose, or `None` if they never have.
///
/// Global rather than per-directory: a preference about which model to think with is not a
/// property of a checkout, and answering it once per project is answering it repeatedly.
pub fn load_model() -> Option<String> {
    let path = directory()?.join(MODEL_FILE);
    parse_model(&std::fs::read_to_string(path).ok()?)
}

/// Read the model out of the file's contents.
///
/// Separate from the I/O so the rules are testable. A blank or over-long file is no choice at all
/// rather than a choice of nothing: the caller then falls back to the configured default, which is
/// what a user who has never picked one gets.
pub fn parse_model(contents: &str) -> Option<String> {
    let name = contents.lines().next()?.trim();
    if name.is_empty() || name.len() > MAX_MODEL_BYTES {
        return None;
    }
    Some(normalize_saved_model(name))
}

/// Rewrite a retired automatic routing name to the default model.
fn normalize_saved_model(name: &str) -> String {
    bravebot_config::normalize_model(name).to_string()
}

/// Record the model the user chose.
///
/// Best-effort like everything else here: a choice that could not be saved still applies to the
/// session that made it.
pub fn save_model(model: &str) {
    keep(MODEL_FILE, format!("{model}\n").as_bytes());
}

/// Record the model the user chose, as `config` says it is to be recorded: the tier word where a tier
/// variable named the model, so the record follows the variable when an inference-profile ARN is
/// replaced ([BACKEND-47](../../../docs/specs/backends.md#BACKEND-47)).
///
/// The one way a pick is written, for the picker and for the start that asks which model to use.
pub fn record_model(config: &bravebot_config::Config, model: &str) {
    save_model(config.name_to_record(model));
}

/// The model the user chose for `project`, or `None` if they never have.
///
/// Stored under `~/.bravebot/project-model/<key>` rather than inside the checkout, so a cloned
/// repository cannot pick a model ([BACKEND-11](../../../docs/specs/backends.md#BACKEND-11)). The
/// key is the readable name of the directory followed by a digest of its path, so two directories
/// whose names reduce to one readable name have two records.
pub fn load_project_model(project: &Path) -> Option<String> {
    let path = project_file(PROJECT_MODEL_DIR, project)?;
    parse_model(&std::fs::read_to_string(path).ok()?)
}

/// Record the model the user chose for `project`.
///
/// Best-effort like everything else here: nothing is written in an incognito session.
pub fn save_project_model(project: &Path, model: &str) {
    keep_for_project(PROJECT_MODEL_DIR, project, format!("{model}\n").as_bytes());
}

/// Record the model the user chose for `project`, as `config` says it is to be recorded
/// ([BACKEND-47](../../../docs/specs/backends.md#BACKEND-47)).
pub fn record_project_model(project: &Path, config: &bravebot_config::Config, model: &str) {
    save_project_model(project, config.name_to_record(model));
}

/// Record `model` as the pick that decides a start in `project`: the project's own where its
/// record is in force over `settings`, and the global one otherwise. A start that reads the pick
/// back then reads the one just written.
///
/// Answers the project whose record was written, or `None` where the global record was, so a caller
/// that reads the pick back reads the record this chose and does not decide it again.
pub fn record_model_where_it_decides<'a>(
    config: &bravebot_config::Config,
    project: Option<&'a Path>,
    settings: &bravebot_config::Settings,
    model: &str,
) -> Option<&'a Path> {
    let project_decides = project
        .and_then(|project| self::model(load_project_model(project), settings).map(|_| project));
    match project_decides {
        Some(project) => record_project_model(project, config, model),
        None => record_model(config, model),
    }
    project_decides
}

/// Remove the recorded model for `project`, and say what came of it.
pub fn clear_project_model(project: &Path) -> Forgotten {
    forget_for_project(PROJECT_MODEL_DIR, project)
}

/// The theme the user chose, or `None` if they never have.
///
/// Global rather than per-directory: which inks the interface draws in is not a property of a
/// checkout.
pub fn load_theme() -> Option<String> {
    let path = directory()?.join(THEME_FILE);
    parse_theme(&std::fs::read_to_string(path).ok()?)
}

/// Read the theme out of the file's contents.
///
/// Separate from the I/O so the rules are testable. A blank or over-long file is no choice at all
/// rather than a choice of nothing: the caller then falls back to `brave`.
pub fn parse_theme(contents: &str) -> Option<String> {
    let name = contents.lines().next()?.trim();
    if name.is_empty() || name.len() > MAX_THEME_BYTES {
        return None;
    }
    Some(name.to_string())
}

/// Record the theme the user chose.
///
/// Best-effort like everything else here.
pub fn save_theme(theme: &str) {
    keep(THEME_FILE, format!("{theme}\n").as_bytes());
}

/// The effort level the user chose, or `None` if they never have.
///
/// Global rather than per-directory: how hard to think is a preference about the work, not a
/// property of a checkout, and answering it once per project is answering it repeatedly.
pub fn load_effort() -> Option<Effort> {
    let path = directory()?.join(EFFORT_FILE);
    parse_effort(&std::fs::read_to_string(path).ok()?)
}

/// Read the level out of the file's contents.
///
/// Separate from the I/O so the rules are testable. A blank file, or one naming something that is
/// not a level, is no choice at all rather than a choice of nothing: the caller then sends no
/// level and the service applies its own default. A word this program does not know must never
/// reach a request field, so nothing here passes an unrecognised one through.
pub fn parse_effort(contents: &str) -> Option<Effort> {
    Effort::named(contents.lines().next()?)
}

/// The saved model pick, where it is in force over the settings.
///
/// The pick ranks as the person's own settings file does: above what that file names, below what a
/// checkout's file or the one `--settings` named does
/// ([BACKEND-11](../../../docs/specs/backends.md#BACKEND-11)). A pick recorded once per person
/// cannot tell two checkouts apart, so a checkout that names a model is the one that knows.
///
/// Both answers are arguments rather than read here, so nothing about the rule depends on what is on
/// the machine running the test.
pub fn model(recorded: Option<String>, settings: &bravebot_config::Settings) -> Option<String> {
    recorded.filter(|_| !settings.model_outranks_a_pick())
}

/// The saved model picks in force, a project's and the global one, each already put through
/// [`bravebot_agent::backend::pick`] against `config`.
///
/// Both layers are kept so a caller can say which one was set aside, while [`ModelPicks::deciding`]
/// answers which one decides the model.
#[derive(Debug, PartialEq, Eq)]
pub struct ModelPicks {
    /// The project's pick, or `None` where the project has no record or `settings` outrank a pick.
    pub project: Option<bravebot_agent::backend::Pick>,
    /// The global pick, `Absent` where nothing was recorded or `settings` outrank a pick.
    pub global: bravebot_agent::backend::Pick,
}

impl ModelPicks {
    /// The pick that decides the model: the project's where it has one, even one that was set aside
    /// or refused, so the configured model answers then and the global pick does not
    /// ([BACKEND-47](../../../docs/specs/backends.md#BACKEND-47)); the global pick otherwise.
    pub fn deciding(&self) -> &bravebot_agent::backend::Pick {
        self.project.as_ref().unwrap_or(&self.global)
    }

    /// [`ModelPicks::deciding`], by value.
    pub fn into_deciding(self) -> bravebot_agent::backend::Pick {
        self.project.unwrap_or(self.global)
    }
}

/// The saved model picks for a project, where they are in force over the settings.
///
/// A project-level pick outranks a global pick, and both yield when `settings` outrank a pick
/// ([BACKEND-11](../../../docs/specs/backends.md#BACKEND-11)). The project's pick is resolved
/// against `config` on its own, so a project pick nothing serves is set aside for the configured
/// model and does not fall back to the global pick.
pub fn model_picks(
    config: &bravebot_config::Config,
    project_recorded: Option<String>,
    recorded: Option<String>,
    settings: &bravebot_config::Settings,
) -> ModelPicks {
    ModelPicks {
        project: model(project_recorded, settings)
            .map(|recorded| bravebot_agent::backend::pick(config, Some(recorded))),
        global: bravebot_agent::backend::pick(config, model(recorded, settings)),
    }
}

/// The global recorded pick, ranked against `settings` by [`model`] and checked against what
/// `config` serves, as [`model_picks`] ranks it for the terminal, so no front end ranks it
/// differently ([BACKEND-11](../../../docs/specs/backends.md#BACKEND-11)). A front end that knows
/// the project reads [`model_picks`], where the project's own pick decides over this one.
pub fn pick_in_force(
    config: &bravebot_config::Config,
    settings: &bravebot_config::Settings,
) -> bravebot_agent::backend::Pick {
    pick_of(config, settings, load_model())
}

/// [`pick_in_force`] for a pick already read, so a caller that also reports the recorded name ranks
/// the same reading it reports, rather than one a concurrent write may have changed.
pub fn pick_of(
    config: &bravebot_config::Config,
    settings: &bravebot_config::Settings,
    recorded: Option<String>,
) -> bravebot_agent::backend::Pick {
    model_picks(config, None, recorded, settings).into_deciding()
}

/// The sentence saying a recorded pick was set aside or refused, or `None` where it is absent or in
/// force ([BACKEND-11](../../../docs/specs/backends.md#BACKEND-11),
/// [BACKEND-47](../../../docs/specs/backends.md#BACKEND-47)).
///
/// The one choice of sentence and arguments every front end gives. The recorded name and the reason
/// come from a file and a configuration, so each front end passes how it draws them where it shows
/// them: `name` for the name, `reason` for the reason, which may run over several lines.
pub fn pick_said(
    pick: &bravebot_agent::backend::Pick,
    name: impl Fn(&str) -> String,
    reason: impl Fn(&str) -> String,
) -> Option<String> {
    use bravebot_agent::backend::Pick;
    match pick {
        Pick::SetAside(recorded) => Some(bravebot_i18n::t!(
            session_model_pick_set_aside,
            model = name(recorded)
        )),
        Pick::Refused {
            recorded,
            reason: why,
        } => Some(bravebot_i18n::t!(
            session_model_pick_refused,
            model = name(recorded),
            reason = reason(why)
        )),
        Pick::Absent | Pick::InForce(_) => None,
    }
}

/// The level in force, given the pick that was recorded and the settings in force.
///
/// Ranked as [`model`] is: a checkout's file, or the one `--settings` named, answers over the pick,
/// and the pick answers over the person's own file. Where neither says anything the request carries
/// no level at all ([BACKEND-43](../../../docs/specs/backends.md#BACKEND-43)).
///
/// A word neither this program nor the protocol defines is no choice at all, whichever of the two
/// spelled it: both come out of a file somebody may have edited by hand, so both are read by the one
/// rule here rather than each being trusted where it came from. A checkout's file naming nonsense
/// therefore leaves the request carrying nothing, rather than putting a word a service has never
/// heard of into a request field or handing the question back to the pick it outranks.
pub fn effort(recorded: Option<Effort>, settings: &bravebot_config::Settings) -> Option<Effort> {
    let configured = || Effort::named(settings.effort()?);
    match settings.effort_outranks_a_pick() {
        true => configured(),
        false => recorded.or_else(configured),
    }
}

/// Whether a project's effort record decides the level over the global record: it exists, and
/// the settings in force do not outrank a pick. The one place the rule is written, so
/// [`effort_for_project`] and a front end that reports which layer decided cannot differ.
pub fn project_effort_decides(
    project_recorded: Option<Option<Effort>>,
    settings: &bravebot_config::Settings,
) -> bool {
    project_recorded.is_some() && !settings.effort_outranks_a_pick()
}

/// The effort level in force for a project, given the project pick, the global pick, and the
/// settings in force.
///
/// A project-level pick outranks a global pick, and both yield when `settings` outranks a pick
/// ([BACKEND-43](../../../docs/specs/backends.md#BACKEND-43)). A project pick of no level
/// (`Some(None)`) is a choice: the level in force is none, not the global one.
pub fn effort_for_project(
    project_recorded: Option<Option<Effort>>,
    recorded: Option<Effort>,
    settings: &bravebot_config::Settings,
) -> Option<Effort> {
    match project_recorded {
        Some(level) if project_effort_decides(project_recorded, settings) => level,
        _ => effort(recorded, settings),
    }
}

/// Record the effort level the user chose, or forget the choice where they asked for none.
///
/// Best-effort like everything else here.
pub fn save_effort(effort: Option<Effort>) {
    match effort {
        // Removed rather than written empty. A person asking for no level is asking for the state
        // they were in before they ever chose, and an empty file read back is the same answer
        // either way.
        None => forget(EFFORT_FILE),
        Some(effort) => keep(EFFORT_FILE, format!("{}\n", effort.as_str()).as_bytes()),
    };
}

/// The word a project record holds where the person chose no level for the project.
const PROJECT_NO_LEVEL: &str = "none";

/// The effort choice the user made for `project`: `None` if they never made one, `Some(None)` if
/// they chose no level for the project, and `Some(Some(level))` for a level.
///
/// No level is a choice of its own, so it is kept as a record and not as the absence of one: an
/// absent record leaves the question to the global level.
pub fn load_project_effort(project: &Path) -> Option<Option<Effort>> {
    let path = project_file(PROJECT_EFFORT_DIR, project)?;
    parse_project_effort(&std::fs::read_to_string(path).ok()?)
}

/// Read a project's choice out of the file's contents. A blank file, or one naming neither a level
/// nor the no-level word, is no choice at all.
pub fn parse_project_effort(contents: &str) -> Option<Option<Effort>> {
    let word = contents.lines().next()?.trim();
    if word.eq_ignore_ascii_case(PROJECT_NO_LEVEL) {
        return Some(None);
    }
    Effort::named(word).map(Some)
}

/// Record the effort choice the user made for `project`: a level, or no level.
pub fn save_project_effort(project: &Path, effort: Option<Effort>) {
    let word = effort.map_or(PROJECT_NO_LEVEL, Effort::as_str);
    keep_for_project(PROJECT_EFFORT_DIR, project, format!("{word}\n").as_bytes());
}

/// Remove the recorded effort level for `project`, and say what came of it.
pub fn clear_project_effort(project: &Path) -> Forgotten {
    forget_for_project(PROJECT_EFFORT_DIR, project)
}

/// The word naming the style of editing the user chose, or `None` if they never chose one.
///
/// Global rather than per-directory, on the same footing as the effort level: how somebody edits text
/// is a habit of theirs, not a property of a checkout.
///
/// A word rather than a style, as the model and the theme are: which words name a style is a fact
/// about the box being typed into, and a record on disk outlives the set of boxes there are. The
/// caller resolves the word, so a file and a settings file are read by one set of rules.
pub fn load_editing() -> Option<String> {
    let path = directory()?.join(EDITING_FILE);
    parse_editing(&std::fs::read_to_string(path).ok()?)
}

/// Read the word out of the file's contents.
///
/// Separate from the I/O so the rules are testable. A blank or over-long file is no choice at all:
/// the caller then falls back to what the settings say and to the ordinary box. A word this program
/// does not know is no choice either, which is the caller's rule to apply rather than this one's.
pub fn parse_editing(contents: &str) -> Option<String> {
    let word = contents.lines().next()?.trim();
    if word.is_empty() || word.len() > MAX_EDITING_BYTES {
        return None;
    }
    Some(word.to_string())
}

/// Record the style of editing the user chose.
///
/// Best-effort like everything else here.
///
/// The ordinary style is written rather than removing the file, unlike the effort level: there the
/// absent file and the chosen absence are the same request, and here they are not. Somebody who turns
/// vi editing off has made a choice that has to outlast the session, and removing the file would let a
/// settings file turn it back on for them tomorrow.
pub fn save_editing(word: &str) {
    keep(EDITING_FILE, format!("{word}\n").as_bytes());
}

/// The language tag the person chose with `/language`, or `None` if they never have.
///
/// Global rather than per-directory: which language somebody reads is not a property of a
/// checkout. Read for every session, an incognito one included, since it decides what the
/// interface says and nothing about what the session keeps.
///
/// Read ahead of the command line, for every command, so a file that is not a regular file or that
/// has grown past what a tag can be is no choice rather than something every start waits on.
pub fn load_language() -> Option<String> {
    use std::io::Read;
    let path = directory()?.join(LANGUAGE_FILE);
    // Asked before the open, which a pipe would block.
    if !std::fs::metadata(&path).ok()?.is_file() {
        return None;
    }
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .ok()?
        .take(MAX_LANGUAGE_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    parse_language(&String::from_utf8_lossy(&bytes))
}

/// Read the tag out of the file's contents.
///
/// Separate from the I/O so the rules are testable. A blank or over-long file is no choice at all,
/// which leaves the settings file and the environment to answer. Whether the tag names a catalog is
/// the caller's to decide: a tag nobody translated is read as the reference, as it is from the
/// environment.
pub fn parse_language(contents: &str) -> Option<String> {
    let tag = contents.lines().next()?.trim();
    if tag.is_empty() || tag.len() > MAX_LANGUAGE_BYTES {
        return None;
    }
    Some(tag.to_string())
}

/// Record the language tag the person chose, or forget the choice where they asked for none, and
/// say whether that was done.
///
/// Unlike its neighbours this answers whether the write happened, because a language applies from
/// the next start and nothing in this session changes with it: a choice that could not be kept has
/// no other effect for the person to notice.
pub fn save_language(tag: Option<&str>) -> bool {
    match tag {
        // Removed rather than written empty, as the effort level is: asking for no choice is asking
        // for the state before there was one. A file that is not there is already that state.
        None => forget(LANGUAGE_FILE),
        Some(tag) => keep(LANGUAGE_FILE, format!("{tag}\n").as_bytes()),
    }
}

/// The standing answer about auto-vetting, or `None` where nobody has recorded one.
///
/// Resolved through [`writable`] rather than [`directory`], which is the one read here that is,
/// and the reason is what this answer decides: a session that records nothing must not pick up a
/// developer's standing answer to whether content is promoted with nobody asked. The model and the
/// theme are read in such a session because they decide what it looks like; this decides whether
/// somebody is asked.
pub fn load_vetting() -> Option<bool> {
    let path = writable()?.join(VETTING_FILE);
    parse_vetting(&std::fs::read_to_string(path).ok()?)
}

/// Whether a check that finds nothing may promote a slot without anybody being asked, for a
/// session that reads the three routes itself: the command line's `--vet`, the recorded choice and
/// the `vetting.auto` key in `settings`.
///
/// The one place the terminal and one-shot paths gather those inputs, so the notice printed on
/// entering bypass and the session's setting cannot be resolved from different ones. The rule is
/// [`bravebot_core::vetting::auto`].
pub fn auto_vetting(settings: &bravebot_config::Settings) -> bool {
    bravebot_core::vetting::auto(
        bravebot_core::vetting::asked_for(),
        load_vetting(),
        settings.auto_vetting(),
    )
}

/// Whether a session runs with quarantine off, decided in one place for every front end.
///
/// A new session takes the home-layer setting of the day (`setting`, from
/// `Settings::quarantine_off`). A resumed or forked session takes the value stored with it
/// (`stored`, from `Handle::quarantine_off` or `Record::quarantine_off`) and ignores the setting:
/// somebody who turns the key off today must not change what an older session already meant, and
/// somebody who turns it back on must not leave an old session running without the check it was
/// opened under. The result is what a front end passes to `Handle::with_quarantine_off` for a new
/// session and to `Task::with_quarantine_off` for every turn.
pub fn quarantine_off_for(is_resume: bool, stored: bool, setting: bool) -> bool {
    if is_resume { stored } else { setting }
}

/// Read the answer out of the file's contents.
///
/// Separate from the I/O so the rules are testable. Exactly the two words, after trimming: a blank
/// file, a corrupt one, and one holding a word this program does not know are all no answer at
/// all, which leaves the settings file's answer standing and the asking in place. Nothing here
/// guesses, because guessing wrong in one direction stops a person being asked.
pub fn parse_vetting(contents: &str) -> Option<bool> {
    match contents.lines().next()?.trim() {
        "on" => Some(true),
        "off" => Some(false),
        _ => None,
    }
}

/// Record the answer about auto-vetting the person gave.
///
/// Best-effort like everything else here.
///
/// Off is written rather than the file removed, for the reason the editing style is: the absent
/// file and the chosen absence are not the same request here. Somebody who turned auto-vetting off
/// has made a decision that has to outlast the session, and removing the file would let a settings
/// file turn it back on for them tomorrow.
pub fn save_vetting(auto: bool) {
    let word = match auto {
        true => "on",
        false => "off",
    };
    keep(VETTING_FILE, format!("{word}\n").as_bytes());
}

/// The lines of the file naming the info panel sections turned off, or `None` where there is no
/// file, it is not a regular file, it is longer than [`MAX_SIDEBAR_BYTES`] or it cannot be read
/// (PANEL-17).
///
/// Global as the open/closed choice is: it is about their screen and not about a checkout. The
/// lines are text the store only splits; the interface reads each against its own fixed list of
/// section names and never draws one.
pub fn load_sidebar() -> Option<Vec<String>> {
    use std::io::Read;
    let path = directory()?.join(SIDEBAR_FILE);
    // Asked before the open, which a pipe would block.
    if !std::fs::metadata(&path).ok()?.is_file() {
        return None;
    }
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .ok()?
        .take(MAX_SIDEBAR_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    if bytes.len() > MAX_SIDEBAR_BYTES {
        return None;
    }
    Some(parse_sidebar(&String::from_utf8(bytes).ok()?))
}

/// The lines of the file's contents, each trimmed, with the blank ones skipped.
///
/// A file with no line is an empty list, which the interface reads as every section drawn.
pub fn parse_sidebar(contents: &str) -> Vec<String> {
    contents
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(str::to_owned)
        .collect()
}

/// Record the sections of the info panel that are turned off, one on each line.
///
/// With none, the file is written empty rather than removed, so a choice made earlier is replaced.
/// Best-effort, as [`save_panel`] is.
pub fn save_sidebar(hidden: &[&str]) {
    let mut contents = String::new();
    for id in hidden {
        contents.push_str(id);
        contents.push('\n');
    }
    keep(SIDEBAR_FILE, contents.as_bytes());
}

/// What the person last chose with the usage-ping switch, or `None` where they never used it.
///
/// Resolved through [`writable`], as [`load_vetting`] is. An incognito session pings nothing, so
/// what the switch says there decides nothing either.
pub fn load_usage_ping() -> Option<bool> {
    let path = writable()?.join(USAGE_PING_FILE);
    parse_usage_ping(&std::fs::read_to_string(path).ok()?)
}

/// Read the choice out of the file's contents.
///
/// Exactly the two words, after trimming, as [`parse_vetting`] reads its own. A file holding
/// anything else is no choice, which leaves the ping as the other switches say.
pub fn parse_usage_ping(contents: &str) -> Option<bool> {
    match contents.lines().next()?.trim() {
        "on" => Some(true),
        "off" => Some(false),
        _ => None,
    }
}

/// Record what the person chose with the usage-ping switch.
///
/// Off is written rather than the file removed, for the reason [`save_vetting`] gives. Written by
/// rename, so an interrupted write leaves the previous choice. Nothing is written in an incognito
/// session.
pub fn save_usage_ping(on: bool) {
    let Some(dir) = writable() else {
        return;
    };
    if bravebot_agent::home::create_directory(&dir).is_err() {
        return;
    }

    let word = match on {
        true => "on",
        false => "off",
    };
    #[expect(
        clippy::let_underscore_must_use,
        reason = "a switch that cannot be written stays as it was, which the toggle reads back"
    )]
    let _ =
        bravebot_agent::home::replace(&dir.join(USAGE_PING_FILE), format!("{word}\n").as_bytes());
}

/// Whether the daily usage ping is on, and what turned it off if it is not.
///
/// The one place every caller gathers the switches: the managed file, the two variables, the
/// person's own settings file and the switch's file, plus whether the session records anything.
/// The rule over them is [`bravebot_config::usage_ping::resolve`]. Read fresh on every call, so a
/// switch changed in one window is seen by the next ask in another.
pub fn usage_ping() -> bravebot_config::usage_ping::UsagePing {
    use bravebot_config::env_var;
    // Lossy rather than dropped, so a value that is not text is still set: for `DO_NOT_TRACK` that
    // is off, and for the other it is not `0`, which is all PING-2 reads it for.
    let usage_ping_variable =
        std::env::var_os(env_var::USAGE_PING).map(|value| value.to_string_lossy().into_owned());
    let do_not_track =
        std::env::var_os(env_var::DO_NOT_TRACK).map(|value| value.to_string_lossy().into_owned());
    bravebot_config::usage_ping::resolve(bravebot_config::usage_ping::Inputs {
        incognito: writable().is_none(),
        managed_off: bravebot_config::Managed::load().usage_ping_off(),
        usage_ping_variable: usage_ping_variable.as_deref(),
        do_not_track: do_not_track.as_deref(),
        setting: bravebot_config::Settings::written_usage_ping(),
        switch: load_usage_ping(),
    })
}

/// Whether a front end has told the person what the usage ping sends.
///
/// One marker for every front end, so somebody told in the terminal is not told again by the
/// desktop. The ping is not sent before this is true. Resolved through [`writable`], so an
/// incognito session reads it as not shown and writes nothing.
pub fn usage_ping_notice_shown() -> bool {
    writable().is_some_and(|dir| dir.join(USAGE_PING_NOTICE_FILE).exists())
}

/// Record that the person was told what the usage ping sends.
///
/// Nothing is written in an incognito session.
pub fn mark_usage_ping_notice_shown() {
    let Some(dir) = writable() else {
        return;
    };
    if bravebot_agent::home::create_directory(&dir).is_err() {
        return;
    }
    #[expect(
        clippy::let_underscore_must_use,
        reason = "a marker that cannot be written leaves the notice due, so it is shown again"
    )]
    let _ = bravebot_agent::home::replace(&dir.join(USAGE_PING_NOTICE_FILE), b"shown\n");
}

/// Whether a front end should show the usage-ping notice now: the ping is on and nobody has
/// shown the notice yet.
///
/// A person who turned the ping off is not told about a ping that will not be sent. If they
/// turn it on later, the next start tells them before the first ping.
pub fn usage_ping_notice_due() -> bool {
    usage_ping().is_on() && !usage_ping_notice_shown()
}

/// The line that says what the usage ping sends, where it is due, recorded as shown before it is
/// returned.
///
/// The terminal's startup screen and the runs without one (`-p`, `--plain`, ACP) all take the line
/// here, so each says it once and the first to say it stops the others. Recorded first, so a
/// front end that fails to show it does not say it on every launch.
pub fn take_usage_ping_notice() -> Option<String> {
    if !usage_ping_notice_due() {
        return None;
    }
    mark_usage_ping_notice_shown();
    Some(bravebot_i18n::t!(usage_ping_notice).to_string())
}

/// Whether the person last left the info panel open, or `None` where they never pressed its key.
///
/// Global rather than per-directory, as the theme is: whether somebody wants the panel beside the
/// transcript is about their screen and not about a checkout.
pub fn load_panel() -> Option<bool> {
    let path = directory()?.join(PANEL_FILE);
    parse_panel(&std::fs::read_to_string(path).ok()?)
}

/// Read the choice out of the file's contents.
///
/// Exactly the two words, after trimming. Anything else is no choice, and the caller then leaves
/// the panel closed, which is what a person who never pressed the key sees.
pub fn parse_panel(contents: &str) -> Option<bool> {
    match contents.lines().next()?.trim() {
        "open" => Some(true),
        "closed" => Some(false),
        _ => None,
    }
}

/// Record whether the person left the info panel open.
///
/// Best-effort like everything else here.
pub fn save_panel(open: bool) {
    let word = match open {
        true => "open",
        false => "closed",
    };
    keep(PANEL_FILE, format!("{word}\n").as_bytes());
}

/// The width the person last dragged the info panel to, or `None` where they never did.
///
/// Global as the open/closed choice is: it is about their screen and not about a checkout.
pub fn load_panel_width() -> Option<u16> {
    let path = directory()?.join(PANEL_WIDTH_FILE);
    parse_panel_width(&std::fs::read_to_string(path).ok()?)
}

/// Read the width out of the file's contents.
///
/// A single whole number, after trimming. Anything else is no choice and the panel keeps its
/// default. How far the number may reach is the interface's to decide, since it depends on the
/// terminal; a number that cannot be a width at all is refused here.
pub fn parse_panel_width(contents: &str) -> Option<u16> {
    contents
        .lines()
        .next()?
        .trim()
        .parse::<u16>()
        .ok()
        .filter(|width| *width > 0)
}

/// Record the width the person dragged the info panel to.
///
/// Best-effort, as [`save_panel`] is.
pub fn save_panel_width(width: u16) {
    keep(PANEL_WIDTH_FILE, format!("{width}\n").as_bytes());
}

/// Whether the person has agreed to `/caffeinate` before, so it turns on without the explanation.
///
/// Read through [`writable`], as [`load_vetting`] is: the answer is to a warning about leaving a
/// machine running unlocked, and a private session is the wrong place to inherit one.
pub fn load_caffeinate_confirmed() -> bool {
    writable()
        .and_then(|dir| std::fs::read_to_string(dir.join(CAFFEINATE_FILE)).ok())
        .is_some_and(|contents| parse_caffeinate(&contents))
}

/// Read the answer out of the file's contents: the one word, after trimming, and nothing else.
pub fn parse_caffeinate(contents: &str) -> bool {
    contents
        .lines()
        .next()
        .is_some_and(|line| line.trim() == "confirmed")
}

/// Record that the person read what `/caffeinate` does and turned it on.
///
/// Best-effort, as the panel's choice is.
pub fn save_caffeinate_confirmed() {
    keep(CAFFEINATE_FILE, b"confirmed\n");
}

/// The embeddings endpoint the person was told about before turning retrieval on, if they were.
///
/// Read through [`writable`], as [`load_caffeinate_confirmed`] is.
pub fn load_retrieval_disclosed() -> Option<String> {
    writable()
        .and_then(|dir| std::fs::read_to_string(dir.join(RETRIEVAL_DISCLOSED_FILE)).ok())
        .and_then(|contents| parse_retrieval_disclosed(&contents))
}

/// The endpoint out of the file's contents: the first line, trimmed, where it is not blank.
pub fn parse_retrieval_disclosed(contents: &str) -> Option<String> {
    let line = contents.lines().next()?.trim();
    (!line.is_empty()).then(|| line.to_string())
}

/// Record that the person was told retrieval sends to `endpoint`, and say whether it was kept.
pub fn save_retrieval_disclosed(endpoint: &str) -> bool {
    keep(
        RETRIEVAL_DISCLOSED_FILE,
        format!("{}\n", endpoint.trim()).as_bytes(),
    )
}

/// Encode a prompt as one line.
///
/// A prompt may contain newlines, which would otherwise become several entries on the way back
/// in. Backslash is escaped first so the encoding round-trips.
fn escape(prompt: &str) -> String {
    prompt
        .replace('\\', "\\\\")
        .replace('\n', "\\n")
        // A tab ends a field, so one inside a prompt has to stop looking like the end of it.
        .replace('\t', "\\t")
}

/// Decode one stored line.
///
/// A trailing lone backslash and an unknown escape are both passed through rather than dropped: a
/// hand-edited file should come back as close to what it says as possible.
fn unescape(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut chars = line.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('n') => out.push('\n'),
            Some('t') => out.push('\t'),
            Some('\\') => out.push('\\'),
            Some(other) => {
                out.push('\\');
                out.push(other);
            }
            None => out.push('\\'),
        }
    }
    out
}

#[cfg(test)]
#[expect(
    dead_code,
    reason = "`aliases.rs` is shared with the agent's tests, and the store tests call only its `held_names`"
)]
#[expect(
    clippy::expect_used,
    reason = "the shared table of names makes files in a test and fails by panicking"
)]
#[path = "../../agent/test-support/aliases.rs"]
mod aliases;

#[cfg(test)]
mod tests {
    use super::*;
    use bravebot_agent::backend::Pick;

    /// The prompts of what was parsed, for the tests that are about the prompt surviving rather
    /// than about what is recorded beside it.
    fn prompts(entries: &[Entry]) -> Vec<&str> {
        entries.iter().map(|entry| entry.prompt.as_str()).collect()
    }

    /// One line as this program writes it.
    fn stored(entry: &Entry) -> String {
        format!("{}\n", encode(entry))
    }

    #[test]
    fn entries_round_trip_through_the_file_format() {
        let entries = vec![
            Entry::sent("first", Some("/work/here".to_string())),
            Entry::sent("second", None),
        ];
        let encoded: String = entries.iter().map(stored).collect();
        assert_eq!(parse_history(&encoded), entries);
    }

    /// When a prompt was sent and where from are what the search shows beside it, so both have to
    /// survive the file: an age read back as nothing is a column of blanks.
    #[test]
    fn when_and_where_a_prompt_was_sent_survive_a_round_trip() {
        let entry = Entry {
            prompt: "why is this slow?".to_string(),
            at: Some(1_700_000_000),
            project: Some("/Users/somebody/projects/thing".to_string()),
        };
        let read = parse_history(&stored(&entry));
        assert_eq!(read, vec![entry]);
    }

    /// Every line of a history written before those two facts were kept is a bare prompt, and
    /// somebody's history is the one file here whose loss they would notice.
    #[test]
    fn a_line_from_an_older_history_is_still_a_prompt() {
        let read = parse_history(
            "what does this do?
and this?
",
        );
        assert_eq!(prompts(&read), ["what does this do?", "and this?"]);
        assert_eq!(read[0].at, None, "an age was invented for it");
        assert_eq!(read[0].project, None, "a project was invented for it");
    }

    /// A prompt is written back the way it was read, so a rewrite for any other reason does not
    /// date every old prompt to whenever that happened.
    #[test]
    fn a_prompt_with_no_stamp_is_not_given_one_on_the_way_out() {
        let read = parse_history(&stored(&Entry::recalled("from before")));
        assert_eq!(read, vec![Entry::recalled("from before")]);
    }

    /// A tab ends a field, so one inside a prompt has to stop looking like the end of it. A line
    /// of a hand-written file whose first field is not a stamp is a prompt, tabs and all.
    #[test]
    fn a_prompt_holding_tabs_is_still_one_prompt() {
        let prompt = "fix this:\n\tif (x) {\n\t\treturn;";
        let read = parse_history(&stored(&Entry::sent(prompt, None)));
        assert_eq!(prompts(&read), [prompt]);

        let hand_written = parse_history("a\tb\tc\n");
        assert_eq!(prompts(&hand_written), ["a\tb\tc"]);
    }

    /// A prompt with a newline must come back as one entry, not two.
    #[test]
    fn a_multiline_prompt_stays_one_entry() {
        let prompt = "explain this:\nfn main() {}";
        let encoded = stored(&Entry::sent(prompt, None));
        assert_eq!(prompts(&parse_history(&encoded)), [prompt]);
    }

    /// The escape itself must survive, or a prompt about backslashes would corrupt on reload.
    #[test]
    fn backslashes_round_trip() {
        for prompt in [r"a\b", r"trailing\", r"\n literal", r"\\"] {
            let encoded = stored(&Entry::sent(prompt, None));
            assert_eq!(
                prompts(&parse_history(&encoded)),
                [prompt],
                "{prompt:?} did not round-trip"
            );
        }
    }

    /// A hand-edited file must not produce empty entries, which would look like broken recall.
    #[test]
    fn blank_lines_are_skipped() {
        assert_eq!(prompts(&parse_history("one\n\n   \ntwo\n")), ["one", "two"]);
    }

    /// An unreadable or absent file is not an error: the session works without history.
    #[test]
    fn nothing_to_read_is_an_empty_history() {
        assert!(parse_history("").is_empty());
        assert!(parse_history("\n\n").is_empty());
    }

    /// The file cannot grow without bound on a machine used for years.
    #[test]
    fn the_entry_count_is_capped_on_read() {
        let contents: String = (0..MAX_ENTRIES + 500)
            .map(|n| format!("prompt {n}\n"))
            .collect();
        let entries = parse_history(&contents);
        assert_eq!(entries.len(), MAX_ENTRIES);
        // Kept from the end, since recall walks backwards from the newest.
        assert_eq!(
            entries.last().unwrap().prompt,
            format!("prompt {}", MAX_ENTRIES + 499)
        );
    }

    /// A pasted file is not worth storing, and recalling it would not be useful either.
    #[test]
    fn over_long_entries_are_dropped_on_read() {
        let huge = "x".repeat(MAX_ENTRY_BYTES + 1);
        let contents = format!("keep\n{huge}\nkeep too\n");
        assert_eq!(prompts(&parse_history(&contents)), ["keep", "keep too"]);
    }

    /// A prompt exactly at the limit is kept, so the boundary is not off by one.
    #[test]
    fn an_entry_at_the_limit_is_kept() {
        let exact = "x".repeat(MAX_ENTRY_BYTES);
        assert_eq!(prompts(&parse_history(&format!("{exact}\n"))), [&exact]);
    }

    #[test]
    fn a_stored_model_is_read_back_without_its_newline() {
        assert_eq!(
            parse_model("claude-3-sonnet\n").as_deref(),
            Some("claude-3-sonnet")
        );
    }

    /// A retired automatic routing name is rewritten to the default model.
    #[test]
    fn the_legacy_automatic_name_is_rewritten_on_read() {
        for retired in ["automatic\n", "automatic-bravebot\n"] {
            assert_eq!(
                parse_model(retired).as_deref(),
                Some(bravebot_config::DEFAULT_MODEL),
                "{retired:?}"
            );
        }
    }

    /// Nothing recorded means no choice, and the caller falls back to the configured default. An
    /// empty file must not become a request for a model named "".
    #[test]
    fn an_empty_file_is_not_a_choice() {
        for contents in ["", "\n", "   \n"] {
            assert_eq!(parse_model(contents), None, "{contents:?} became a choice");
        }
    }

    /// The file is one line. A second one is not a second choice, and taking the last would let
    /// anything appended to the file decide what gets requested.
    #[test]
    fn only_the_first_line_is_read() {
        assert_eq!(parse_model("first\nsecond\n").as_deref(), Some("first"));
    }

    /// The name goes into a request field, so a corrupt file must not turn into an absurd request.
    #[test]
    fn an_over_long_name_is_not_a_choice() {
        let huge = "x".repeat(MAX_MODEL_BYTES + 1);
        assert_eq!(parse_model(&huge), None);
        let exact = "x".repeat(MAX_MODEL_BYTES);
        assert_eq!(parse_model(&exact).as_deref(), Some(exact.as_str()));
    }

    #[test]
    fn a_stored_effort_is_read_back_without_its_newline() {
        assert_eq!(parse_effort("xhigh\n"), Some(Effort::Xhigh));
    }

    /// A word this program does not know must not reach a request field, so an edited or corrupt
    /// file is no choice rather than a level nobody defined.
    #[test]
    fn a_file_naming_no_level_is_not_a_choice() {
        for contents in ["", "\n", "   \n", "highest\n", "9\n"] {
            assert_eq!(parse_effort(contents), None, "{contents:?} became a choice");
        }
    }

    #[test]
    fn only_the_first_effort_line_is_read() {
        assert_eq!(parse_effort("low\nmax\n"), Some(Effort::Low));
    }

    /// Settings read from a scratch home and checkout, the person's own file saying `home` and the
    /// checkout's saying `project`, for the rules that turn on which of the two named a key.
    fn layered(name: &str, home: &str, project: &str) -> bravebot_config::Settings {
        let root = crate::testutil::scratch_dir(&format!("bravebot-store-{name}"));
        let _ = std::fs::remove_dir_all(&root);
        let checkout = root.join("cwd").join(".bravebot");
        std::fs::create_dir_all(&checkout).expect("scratch checkout");
        std::fs::create_dir_all(root.join("home")).expect("scratch home");
        std::fs::write(root.join("home").join("settings.json"), home).expect("home layer");
        std::fs::write(checkout.join("settings.json"), project).expect("project layer");
        bravebot_config::Settings::layered(Some(root.join("home")), Some(&root.join("cwd")), None)
    }

    /// BACKEND-11. A checkout cannot pick a model, so the pick, which is recorded once per person
    /// and cannot tell two checkouts apart, answers over one; the person's own file does not
    /// outrank the pick either, the pick being the later thing they said there.
    #[test]
    fn a_checkouts_model_cannot_displace_the_saved_pick_and_the_home_file_does_not() {
        let picked = || Some("picked".to_string());
        let checkout = layered(
            "model-checkout",
            r#"{"model": "mine"}"#,
            r#"{"model": "its"}"#,
        );
        assert_eq!(
            model(picked(), &checkout).as_deref(),
            Some("picked"),
            "a checkout displaced the pick"
        );
        assert_eq!(
            checkout.model(),
            Some("mine"),
            "the merged settings do not hold the home file's key"
        );
        assert_eq!(
            checkout
                .not_obeyed_all()
                .filter(|(key, _)| *key == "model")
                .count(),
            1,
            "the checkout's key is not what is reported as ignored"
        );

        let own = layered("model-own", r#"{"model": "mine"}"#, "{}");
        assert_eq!(model(picked(), &own).as_deref(), Some("picked"));

        let blank = layered("model-blank", "{}", r#"{"model": "  "}"#);
        assert_eq!(
            model(picked(), &blank).as_deref(),
            Some("picked"),
            "a blank key displaced the pick"
        );
        assert_eq!(
            blank.model(),
            None,
            "a blank key named a model in the merged settings"
        );
    }

    /// BACKEND-11: the recorded pick is in force where the settings do not outrank it, and absent
    /// where the file `--settings` named names a model. Recorded as the configured default, so what serves it
    /// is the same whatever the machine running the test has configured.
    ///
    /// The fault it rejects: a pick read without ranking it against the settings, or not read.
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    #[expect(
        clippy::let_underscore_must_use,
        reason = "a scratch directory left by no earlier run needs no cleaning"
    )]
    #[test]
    fn pick_in_force_is_the_record_unless_the_settings_outrank_it() {
        if !crate::test_profile::in_isolated_profile() {
            return;
        }
        let config = bravebot_config::Config::from_lookup(|key| {
            match key {
                bravebot_config::env_var::SIGNING_KEY => Some("test-signing-key"),
                bravebot_config::env_var::KEY_ID => Some("test-key-id"),
                bravebot_config::env_var::ENDPOINT => Some("https://ai-chat.bsg.brave.com"),
                _ => None,
            }
            .map(str::to_string)
        })
        .expect("configured");
        save_model(&config.default_model);

        let own = layered("pick-in-force-own", r#"{"model": "mine"}"#, "{}");
        assert_eq!(
            pick_in_force(&config, &own),
            bravebot_agent::backend::Pick::InForce(config.model_named(&config.default_model)),
            "the person's own file outranked the pick"
        );

        // The file `--settings` named is the one layer whose model outranks the pick, a checkout's
        // being refused the key. Read with no writable roots, so it is never withheld.
        let root = crate::testutil::scratch_dir("bravebot-store-pick-in-force-named");
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("home")).expect("scratch home");
        std::fs::write(root.join("named.json"), r#"{"model": "its"}"#).expect("named layer");
        let named = bravebot_config::Settings::layered_reaching(
            Some(root.join("home")),
            None,
            Some(&root.join("named.json")),
            &[],
            true,
        );
        assert!(
            named.model_outranks_a_pick(),
            "the named file's model was not read"
        );
        assert_eq!(
            pick_in_force(&config, &named),
            bravebot_agent::backend::Pick::Absent,
            "the pick outranked the named file's model"
        );
    }

    /// BACKEND-43, on BACKEND-11's footing: a checkout's level outranks the pick, the pick outranks
    /// the person's own file, and with nothing recorded the file answers, which on a machine where
    /// nobody opens the interface is every run.
    #[test]
    fn a_checkouts_level_outranks_the_saved_pick_and_the_home_file_does_not() {
        let checkout = layered(
            "effort-checkout",
            r#"{"effort": "low"}"#,
            r#"{"effort": "max"}"#,
        );
        assert_eq!(
            effort(Some(Effort::Low), &checkout),
            Some(Effort::Max),
            "the pick outranked a checkout"
        );

        let own = layered("effort-own", r#"{"effort": "max"}"#, "{}");
        assert_eq!(
            effort(Some(Effort::Low), &own),
            Some(Effort::Low),
            "the person's own file outranked their pick"
        );
        assert_eq!(effort(None, &own), Some(Effort::Max));
        assert_eq!(effort(None, &bravebot_config::Settings::default()), None);

        let blank = layered("effort-blank", r#"{"effort": "max"}"#, r#"{"effort": ""}"#);
        assert_eq!(
            effort(Some(Effort::Low), &blank),
            Some(Effort::Low),
            "a blank key outranked the pick"
        );
    }

    /// A word the protocol does not define must not reach a request field, wherever it was spelled.
    /// A settings file gets the reading a hand-edited record gets, because both are a file somebody
    /// may have typed into. A checkout naming one still outranks the pick: the closest layer that
    /// named the key answers, and its answer is no level.
    #[test]
    fn a_settings_file_naming_no_level_asks_for_none() {
        for word in ["highest", "9", "MAXIMUM"] {
            let own = bravebot_config::Settings::parse(&format!(r#"{{"effort": "{word}"}}"#));
            assert_eq!(effort(None, &own), None, "{word:?} became a choice");
            let checkout = layered(
                "effort-nonsense",
                "{}",
                &format!(r#"{{"effort": "{word}"}}"#),
            );
            assert_eq!(
                effort(Some(Effort::Low), &checkout),
                None,
                "{word:?} handed the question back to the pick"
            );
        }
        let capitals = bravebot_config::Settings::parse(r#"{"effort": "HIGH"}"#);
        assert_eq!(
            effort(None, &capitals),
            Some(Effort::High),
            "a level spelled in capitals is the same request"
        );
    }

    /// A new session takes the home-layer setting of the day, in both directions. Rejects a front
    /// end that ignores the setting for a new session (always on, or always off).
    #[test]
    fn a_new_session_reads_the_home_setting_and_stores_it() {
        // `stored` is the default of a handle that has not been given a value; it is not read.
        for stored in [false, true] {
            assert!(quarantine_off_for(false, stored, true));
            assert!(!quarantine_off_for(false, stored, false));
        }
    }

    /// QUARANTINE-7: a process that was given the flag still lets a resumed session keep what it
    /// started with, in both directions, since a resume passes `is_resume` and so never reads the
    /// setting (which is where the flag is read), and a new session started with the flag is stored
    /// as off. Rejects: a resume of an ON session that the flag turns off, and a resume of an OFF
    /// session that anything turns on.
    #[test]
    fn the_flag_reaches_a_new_session_only_and_a_resume_keeps_its_stored_value() {
        // The flag is part of the `setting` argument: `Settings::quarantine_off` is true under it.
        let flag_given = true;
        assert!(
            quarantine_off_for(false, false, flag_given),
            "a new session"
        );
        assert!(
            !quarantine_off_for(true, false, flag_given),
            "a resumed ON session"
        );
        assert!(
            quarantine_off_for(true, true, !flag_given),
            "a resumed OFF session"
        );
    }

    /// A resumed or forked session takes the stored value and ignores the setting of the day.
    /// Rejects a resume that reads the setting: a key turned off today would take the check away
    /// from an older session, and a key turned back on would put it on one opened without it.
    #[test]
    fn a_resumed_session_ignores_the_setting_of_the_day() {
        for setting in [false, true] {
            assert!(quarantine_off_for(true, true, setting));
            assert!(!quarantine_off_for(true, false, setting));
        }
    }

    /// Both answers round-trip, and off is an answer rather than absence: somebody who turned
    /// auto-vetting off has to stay turned off against a settings file that asks for it.
    #[test]
    fn a_recorded_answer_about_vetting_is_read_back_both_ways() {
        assert_eq!(parse_vetting("on\n"), Some(true));
        assert_eq!(parse_vetting("off\n"), Some(false));
    }

    /// A corrupt or hand-edited file must leave the asking in place. Read as `on`, a word this
    /// program does not know would stop a person being asked before content nobody vouched for
    /// reached the planner, and the typo that caused it is the one thing they cannot see.
    #[test]
    fn a_file_naming_no_answer_about_vetting_is_not_a_choice() {
        for contents in ["", "\n", "   \n", "true\n", "yes\n", "auto\n", "1\n"] {
            assert_eq!(
                parse_vetting(contents),
                None,
                "{contents:?} became a choice"
            );
        }
    }

    /// An empty or corrupt file has to leave the panel closed, which is the state of somebody
    /// who never pressed the key, rather than opening it on a word nobody wrote.
    #[test]
    fn only_the_two_panel_words_are_a_choice() {
        assert_eq!(parse_panel("open\n"), Some(true));
        assert_eq!(parse_panel("closed\n"), Some(false));
        for contents in ["", "\n", "   \n", "on\n", "true\n", "opened\n"] {
            assert_eq!(parse_panel(contents), None, "{contents:?} became a choice");
        }
    }

    /// The file is one section name on each line. Surrounding space and blank lines are dropped,
    /// and nothing is looked up here: a line that names no section is the interface's to refuse.
    #[test]
    fn the_sidebar_file_is_its_trimmed_nonblank_lines_and_nothing_else() {
        assert_eq!(
            parse_sidebar("plan\n  files \n\n\t\nmcp-servers"),
            ["plan", "files", "mcp-servers"]
        );
        assert_eq!(parse_sidebar("a b\r\n"), ["a b"]);
        for contents in ["", "\n", "  \n\n"] {
            assert!(parse_sidebar(contents).is_empty(), "{contents:?}");
        }
    }

    /// A sidebar file grown past what the program writes is no choice, which leaves every section
    /// on, and one at the bound or an ordinary one still answers with its lines.
    ///
    /// The fault it rejects: a read that takes a file of any size into lines.
    #[test]
    fn an_oversize_sidebar_file_is_no_choice_and_one_at_the_bound_is_read() {
        if !crate::test_profile::in_isolated_profile() {
            return;
        }
        save_sidebar(&["plan", "files"]);
        assert_eq!(load_sidebar(), Some(vec!["plan".into(), "files".into()]));
        let path = directory().expect("a state directory").join(SIDEBAR_FILE);

        let exact = "x\n".repeat(MAX_SIDEBAR_BYTES / 2);
        assert_eq!(exact.len(), MAX_SIDEBAR_BYTES);
        std::fs::write(&path, &exact).expect("a file at the bound");
        assert_eq!(load_sidebar().map(|lines| lines.len()), Some(512));
        std::fs::write(&path, format!("{exact}x")).expect("a file past the bound");
        assert_eq!(load_sidebar(), None);
        std::fs::write(&path, "plan\n".repeat(1 << 20)).expect("a large file");
        assert_eq!(load_sidebar(), None);
    }

    /// The sidebar is read at every start, so a pipe where the file should be must not block the
    /// open: it is no choice, which leaves every section on.
    ///
    /// The fault it rejects: a read that opens before asking what the path is, which holds up
    /// every start of the program.
    #[cfg(unix)]
    #[test]
    fn a_pipe_where_the_sidebar_file_should_be_is_no_choice_and_holds_nothing_up() {
        if !crate::test_profile::in_isolated_profile() {
            return;
        }
        save_sidebar(&["plan"]);
        let path = directory().expect("a state directory").join(SIDEBAR_FILE);
        std::fs::remove_file(&path).expect("the saved file");
        let made = std::process::Command::new("mkfifo").arg(&path).status();
        if !made.is_ok_and(|status| status.success()) {
            eprintln!("mkfifo is not installed, so a pipe is not tried");
            return;
        }
        let (sent, received) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = sent.send(load_sidebar());
        });
        assert_eq!(
            received
                .recv_timeout(std::time::Duration::from_secs(10))
                .expect("the read waited on the pipe"),
            None
        );
    }

    /// A file that does not hold a plain positive number is no width, so the panel keeps its 36
    /// columns rather than taking whatever a half-written or hand-edited file made of it.
    #[test]
    fn only_a_positive_whole_number_is_a_panel_width() {
        assert_eq!(parse_panel_width("40\n"), Some(40));
        assert_eq!(parse_panel_width("  52  \n"), Some(52));
        for contents in ["", "\n", "0\n", "-3\n", "wide\n", "40.5\n", "99999999\n"] {
            assert_eq!(
                parse_panel_width(contents),
                None,
                "{contents:?} became a width"
            );
        }
    }

    /// RETRIEVE-25: the endpoint a person was told about is the first line, and a blank file names
    /// none, so an empty or half-written file does not count as the disclosure having been read.
    #[test]
    fn the_disclosed_endpoint_is_the_first_line_and_a_blank_one_is_none() {
        let url = "ai-chat-backend-dev.bsg.brave.software/v1/embeddings";
        assert_eq!(
            parse_retrieval_disclosed(&format!("{url}\n")).as_deref(),
            Some(url)
        );
        assert_eq!(
            parse_retrieval_disclosed(&format!("  {url} \nmore")).as_deref(),
            Some(url)
        );
        for contents in ["", "\n", "   \n", "\nexample.invalid\n"] {
            assert_eq!(parse_retrieval_disclosed(contents), None, "{contents:?}");
        }
    }

    /// Only the word the interface writes is an agreement, so a stray or half-written file does not
    /// turn `/caffeinate` on without the warning being read.
    #[test]
    fn only_the_confirmed_word_is_an_agreement_to_caffeinate() {
        assert!(parse_caffeinate("confirmed\n"));
        assert!(parse_caffeinate("  confirmed  \n"));
        for contents in [
            "",
            "\n",
            "yes\n",
            "confirmed-not\n",
            "true\n",
            "\nconfirmed\n",
        ] {
            assert!(
                !parse_caffeinate(contents),
                "{contents:?} became an agreement"
            );
        }
    }

    /// Off has to read back as off rather than as no answer, or a person who turned the ping off
    /// would have it turned back on by the default.
    #[test]
    fn the_usage_ping_switch_is_read_back_both_ways_and_nothing_else_is_a_choice() {
        assert_eq!(parse_usage_ping("on\n"), Some(true));
        assert_eq!(parse_usage_ping("off\n"), Some(false));
        assert_eq!(parse_usage_ping("  off  \n"), Some(false));
        assert_eq!(parse_usage_ping("off\non\n"), Some(false));
        for contents in ["", "\n", "true\n", "0\n", "On\n", "of\n"] {
            assert_eq!(parse_usage_ping(contents), None, "{contents:?}");
        }
    }

    #[test]
    fn only_the_first_vetting_line_is_read() {
        assert_eq!(parse_vetting("off\non\n"), Some(false));
    }

    #[test]
    fn a_stored_style_of_editing_is_read_back_without_its_newline() {
        assert_eq!(parse_editing("vim\n").as_deref(), Some("vim"));
        assert_eq!(parse_editing("  emacs  \n").as_deref(), Some("emacs"));
    }

    /// A corrupt or hand-edited file must leave the box everybody has. An empty word read back as a
    /// choice would be looked up as a style and found to be none, which works, but it would also be
    /// written back as the choice on the next save, so the file has to stop being one here. Which
    /// words name a style is checked where the styles are, by `vim::Editing::named`.
    #[test]
    fn a_file_naming_no_style_of_editing_is_not_a_choice() {
        for contents in ["", "\n", "   \n", "\nvim\n"] {
            assert_eq!(
                parse_editing(contents),
                None,
                "{contents:?} became a choice"
            );
        }
    }

    /// The word used to come back as a style, so its length was the type's business. It comes back
    /// as a word now, and a word crossing a crate boundary from a file anybody with the account can
    /// edit is bounded here rather than wherever it ends up.
    #[test]
    fn an_over_long_style_of_editing_is_not_a_choice() {
        let huge = "x".repeat(MAX_EDITING_BYTES + 1);
        assert_eq!(parse_editing(&huge), None);
        let exact = "x".repeat(MAX_EDITING_BYTES);
        assert_eq!(parse_editing(&exact).as_deref(), Some(exact.as_str()));
    }

    #[test]
    fn a_stored_theme_is_read_back_without_its_newline() {
        assert_eq!(parse_theme("nord\n").as_deref(), Some("nord"));
    }

    #[test]
    fn an_empty_theme_file_is_not_a_choice() {
        for contents in ["", "\n", "   \n"] {
            assert_eq!(parse_theme(contents), None, "{contents:?} became a choice");
        }
    }

    #[test]
    fn only_the_first_theme_line_is_read() {
        assert_eq!(parse_theme("nord\ndracula\n").as_deref(), Some("nord"));
    }

    #[test]
    fn an_over_long_theme_name_is_not_a_choice() {
        let huge = "x".repeat(MAX_THEME_BYTES + 1);
        assert_eq!(parse_theme(&huge), None);
        let exact = "x".repeat(MAX_THEME_BYTES);
        assert_eq!(parse_theme(&exact).as_deref(), Some(exact.as_str()));
    }

    #[test]
    fn a_stored_language_is_read_back_without_its_newline() {
        assert_eq!(parse_language("fr\n").as_deref(), Some("fr"));
    }

    #[test]
    fn an_empty_language_file_is_not_a_choice() {
        for contents in ["", "\n", "   \n"] {
            assert_eq!(
                parse_language(contents),
                None,
                "{contents:?} became a choice"
            );
        }
    }

    #[test]
    fn only_the_first_language_line_is_read() {
        assert_eq!(parse_language("fr\nja\n").as_deref(), Some("fr"));
    }

    #[test]
    fn an_over_long_language_tag_is_not_a_choice() {
        let huge = "x".repeat(MAX_LANGUAGE_BYTES + 1);
        assert_eq!(parse_language(&huge), None);
        let exact = "x".repeat(MAX_LANGUAGE_BYTES);
        assert_eq!(parse_language(&exact).as_deref(), Some(exact.as_str()));
    }

    /// The language is read before the command line is, for every command. A pipe where the file
    /// should be blocks the open, so a read that did not ask what the path is would hold up every
    /// start of the program.
    #[cfg(unix)]
    #[test]
    fn a_pipe_where_the_language_file_should_be_is_no_choice_and_holds_nothing_up() {
        if !crate::test_profile::in_isolated_profile() {
            return;
        }
        assert!(save_language(Some("fr")));
        let path = directory().expect("a state directory").join(LANGUAGE_FILE);
        std::fs::remove_file(&path).expect("the saved file");
        let made = std::process::Command::new("mkfifo").arg(&path).status();
        if !made.is_ok_and(|status| status.success()) {
            eprintln!("mkfifo is not installed, so a pipe is not tried");
            return;
        }

        let (sent, received) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = sent.send(load_language());
        });

        assert_eq!(
            received
                .recv_timeout(std::time::Duration::from_secs(10))
                .expect("the read waited on the pipe"),
            None
        );
    }

    /// Only the first line is a tag, so a file grown past the bound still answers with it. A read
    /// that refused a file for its size, or stopped short of the first line, would drop a choice
    /// the person made.
    #[test]
    fn a_language_file_grown_large_still_answers_with_its_first_line() {
        if !crate::test_profile::in_isolated_profile() {
            return;
        }
        assert!(save_language(Some("fr")));
        let path = directory().expect("a state directory").join(LANGUAGE_FILE);
        std::fs::write(&path, format!("fr\n{}", "x".repeat(1 << 20))).expect("a large file");

        assert_eq!(load_language().as_deref(), Some("fr"));
    }

    /// A choice that was written is the one read back, a second replaces the first, and asking for
    /// none leaves nothing to read, whether or not there was one. A save that reported success
    /// without writing, or a clear that left the file, answers differently from one of these.
    #[test]
    fn a_saved_language_is_read_back_replaced_and_forgotten() {
        if !crate::test_profile::in_isolated_profile() {
            return;
        }
        assert_eq!(load_language(), None);
        assert!(save_language(None), "forgetting nothing is done already");

        assert!(save_language(Some("fr")));
        assert_eq!(load_language().as_deref(), Some("fr"));
        assert!(save_language(Some("en-US")));
        assert_eq!(load_language().as_deref(), Some("en-US"));

        assert!(save_language(None));
        assert_eq!(load_language(), None);
    }

    /// Project-level model and effort picks round-trip per project, stay isolated between
    /// projects, and are removed when cleared.
    #[test]
    fn project_model_and_effort_round_trip_isolate_and_clear() {
        if !crate::test_profile::in_isolated_profile() {
            return;
        }
        let project_a = Path::new("/tmp/bravebot-project-store-a");
        let project_b = Path::new("/tmp/bravebot-project-store-b");
        clear_project_model(project_a);
        clear_project_model(project_b);
        clear_project_effort(project_a);
        clear_project_effort(project_b);

        assert_eq!(load_project_model(project_a), None);
        assert_eq!(load_project_effort(project_a), None);

        save_project_model(project_a, "claude-opus-4-6");
        save_project_effort(project_a, Some(Effort::High));

        assert_eq!(
            load_project_model(project_a).as_deref(),
            Some("claude-opus-4-6")
        );
        assert_eq!(load_project_model(project_b), None);
        assert_eq!(load_project_effort(project_a), Some(Some(Effort::High)));
        assert_eq!(load_project_effort(project_b), None);

        save_project_model(project_b, "claude-haiku-4-5");
        assert_eq!(
            load_project_model(project_a).as_deref(),
            Some("claude-opus-4-6")
        );
        assert_eq!(
            load_project_model(project_b).as_deref(),
            Some("claude-haiku-4-5")
        );

        clear_project_model(project_a);
        clear_project_effort(project_a);
        assert_eq!(load_project_model(project_a), None);
        assert_eq!(load_project_effort(project_a), None);
        assert_eq!(
            load_project_model(project_b).as_deref(),
            Some("claude-haiku-4-5")
        );
        clear_project_model(project_b);
    }

    /// BACKEND-11, BACKEND-43: a project pick outranks a global pick, and both yield when
    /// settings outrank a pick.
    #[test]
    fn project_pick_outranks_global_pick_and_yields_to_outranking_settings() {
        let own = layered("project-own", r#"{"model": "mine", "effort": "low"}"#, "{}");
        let config = a_config_serving_two_picks_and_a_default();
        let in_force = |name: &str| Pick::InForce(name.to_string());
        assert_eq!(
            model_picks(
                &config,
                Some("proj-served".into()),
                Some("global-pick".into()),
                &own
            )
            .into_deciding(),
            in_force("proj-served")
        );
        assert_eq!(
            model_picks(&config, None, Some("global-pick".into()), &own).into_deciding(),
            in_force("global-pick")
        );
        assert_eq!(
            effort_for_project(Some(Some(Effort::Max)), Some(Effort::Medium), &own),
            Some(Effort::Max)
        );
        assert_eq!(
            effort_for_project(None, Some(Effort::Medium), &own),
            Some(Effort::Medium)
        );
        assert_eq!(effort_for_project(None, None, &own), Some(Effort::Low));

        let checkout = layered(
            "project-checkout-effort",
            r#"{"effort": "low"}"#,
            r#"{"effort": "xhigh"}"#,
        );
        assert_eq!(
            effort_for_project(Some(Some(Effort::Max)), Some(Effort::Medium), &checkout),
            Some(Effort::Xhigh)
        );
    }

    /// A configuration whose gateway serves `global-pick`, `proj-served` and `configured-default`,
    /// with `configured-default` as the model a run asks for when no pick is in force. No premium
    /// host is set, so asking what serves a name opens no credential store. `proj-pick` is named by
    /// nothing, so nothing serves it.
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_config_serving_two_picks_and_a_default() -> bravebot_config::Config {
        let mut config = bravebot_config::Config::from_lookup(|key| {
            match key {
                bravebot_config::env_var::SIGNING_KEY => Some("test-signing-key"),
                bravebot_config::env_var::KEY_ID => Some("test-key-id"),
                bravebot_config::env_var::ENDPOINT => Some("https://ai-chat.bsg.brave.com"),
                _ => None,
            }
            .map(str::to_string)
        })
        .expect("configured");
        let root: serde_json::Map<String, serde_json::Value> = serde_json::from_str(
            r#"{"provider": {"gateway": {
                "env": ["A_TOKEN_VARIABLE"],
                "options": {"baseURL": "https://gateway.example.invalid/v1"},
                "models": {"global-pick": {}, "proj-served": {}, "configured-default": {}}
            }}}"#,
        )
        .expect("json");
        config.providers = bravebot_config::provider::Provider::all(&root);
        config.default_model = "configured-default".to_string();
        config
    }

    /// BACKEND-47: a project pick nothing serves is set aside and the configured model answers. The
    /// global pick is not consulted in its place, and is still resolved on its own so a caller that
    /// reports layers can name it.
    ///
    /// Rejects: a resolver that falls back to the global pick when the project's is set aside, and
    /// one that drops the global layer.
    #[test]
    fn a_project_pick_that_is_set_aside_leaves_the_configured_model_answering() {
        let config = a_config_serving_two_picks_and_a_default();
        let picks = model_picks(
            &config,
            Some("proj-pick".into()),
            Some("global-pick".into()),
            &bravebot_config::Settings::default(),
        );

        assert_eq!(picks.deciding(), &Pick::SetAside("proj-pick".into()));
        assert_eq!(picks.global, Pick::InForce("global-pick".into()));
        assert_eq!(picks.into_deciding().into_model(), None);
    }

    /// A project pick that is served wins over the global one, and with no project record the global
    /// pick decides.
    #[test]
    fn a_served_project_pick_wins_and_no_project_record_leaves_the_global_pick() {
        let config = a_config_serving_two_picks_and_a_default();
        let settings = bravebot_config::Settings::default();
        let served = model_picks(
            &config,
            Some("proj-served".into()),
            Some("global-pick".into()),
            &settings,
        );
        assert_eq!(served.deciding(), &Pick::InForce("proj-served".into()));
        assert_eq!(served.global, Pick::InForce("global-pick".into()));

        let none = model_picks(&config, None, Some("global-pick".into()), &settings);
        assert_eq!(none.project, None);
        assert_eq!(none.into_deciding(), Pick::InForce("global-pick".into()));

        let nothing = model_picks(&config, None, None, &settings);
        assert_eq!(nothing.deciding(), &Pick::Absent);
    }

    /// BACKEND-11: settings that outrank a pick leave neither pick in force, so a project pick that
    /// would have been set aside is not consulted either.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn settings_that_outrank_a_pick_leave_neither_layer_in_force() {
        let config = a_config_serving_two_picks_and_a_default();
        let root = crate::testutil::scratch_dir("bravebot-store-picks-outranked");
        std::fs::remove_dir_all(&root).ok();
        std::fs::create_dir_all(&root).expect("scratch");
        let named = root.join("named.json");
        std::fs::write(&named, r#"{"model": "configured-default"}"#).expect("named file");
        let outranking = bravebot_config::Settings::layered(None, None, Some(&named));
        assert!(
            outranking.model_outranks_a_pick(),
            "the fixture needs settings that outrank a pick"
        );
        let picks = model_picks(
            &config,
            Some("proj-pick".into()),
            Some("global-pick".into()),
            &outranking,
        );

        assert_eq!(picks.project, None);
        assert_eq!(picks.global, Pick::Absent);
        assert_eq!(picks.into_deciding(), Pick::Absent);
    }

    /// Directories whose names reduce to one readable name each keep a model and an effort of their
    /// own, read back independently, and clearing one leaves the others. Names a volume holds
    /// apart and `key_for` joins are the case: `a/b`, `a-b` and `a b`.
    ///
    /// Rejects: records filed under the lossy readable name alone, which share one file between the
    /// three, so a pick made in one shows in the others and clearing one deletes theirs.
    #[test]
    fn directories_whose_names_reduce_to_one_name_keep_separate_records() {
        if !crate::test_profile::in_isolated_profile() {
            return;
        }
        let projects = [
            Path::new("/tmp/bravebot-collide/a/b"),
            Path::new("/tmp/bravebot-collide/a-b"),
            Path::new("/tmp/bravebot-collide/a b"),
        ];
        let levels = [Effort::Low, Effort::High, Effort::Max];
        for (index, project) in projects.iter().enumerate() {
            save_project_model(project, &format!("model-{index}"));
            save_project_effort(project, Some(levels[index]));
        }

        for (index, project) in projects.iter().enumerate() {
            assert_eq!(
                load_project_model(project).as_deref(),
                Some(format!("model-{index}").as_str()),
                "{project:?}"
            );
            assert_eq!(
                load_project_effort(project),
                Some(Some(levels[index])),
                "{project:?}"
            );
        }

        assert_eq!(clear_project_model(projects[0]), Forgotten::Removed);
        assert_eq!(clear_project_effort(projects[0]), Forgotten::Removed);
        assert_eq!(load_project_model(projects[0]), None);
        assert_eq!(load_project_effort(projects[0]), None);
        for index in [1, 2] {
            assert_eq!(
                load_project_model(projects[index]).as_deref(),
                Some(format!("model-{index}").as_str()),
                "clearing one directory removed the record of {:?}",
                projects[index]
            );
            assert_eq!(
                load_project_effort(projects[index]),
                Some(Some(levels[index]))
            );
        }
    }

    /// A directory named by each of the awkward names has a record of its own: the readable name
    /// of two of them can be one, and what a volume holds apart has two records (PATH-007).
    ///
    /// Each name is made as a directory first and asked of the volume: a name the volume opens as an
    /// earlier one is the same directory and shares its record, and every other name is a directory
    /// of its own, so its key and record are asked to differ from every other one's.
    ///
    /// Rejects: a key that reduces names to a lossy readable name alone, and a resolving step that
    /// joins two directories the volume holds apart, either of which files two of them under one
    /// record.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn every_awkward_directory_name_has_a_record_of_its_own() {
        if !crate::test_profile::in_isolated_profile() {
            return;
        }
        let root = crate::testutil::scratch_dir("bravebot-store-awkward");
        std::fs::create_dir_all(&root).expect("the scratch directory");
        let mut made: Vec<(&str, PathBuf, PathBuf)> = Vec::new();
        for (name, _) in aliases::held_names() {
            let directory = root.join(name);
            if std::fs::create_dir_all(&directory).is_err() {
                continue;
            }
            let Ok(resolved) = directory.canonicalize() else {
                continue;
            };
            if made.iter().any(|(_, _, held)| *held == resolved) {
                continue;
            }
            made.push((name, directory, resolved));
        }
        assert!(
            made.len() > 1,
            "the volume held fewer than two of the names"
        );
        for (index, (name, directory, _)) in made.iter().enumerate() {
            for (other, other_directory, _) in &made[index + 1..] {
                assert_ne!(
                    project_key(directory),
                    project_key(other_directory),
                    "{name:?} and {other:?} are two directories and have one key"
                );
            }
        }
        for (index, (_, directory, _)) in made.iter().enumerate() {
            save_project_model(directory, &format!("model-{index}"));
        }
        for (index, (name, directory, _)) in made.iter().enumerate() {
            assert_eq!(
                load_project_model(directory).as_deref(),
                Some(format!("model-{index}").as_str()),
                "{name:?} read another directory's record"
            );
        }
        let (cleared, first, _) = &made[0];
        assert_eq!(clear_project_model(first), Forgotten::Removed);
        for (index, (name, directory, _)) in made.iter().enumerate().skip(1) {
            assert_eq!(
                load_project_model(directory).as_deref(),
                Some(format!("model-{index}").as_str()),
                "clearing {cleared:?} removed the record of {name:?}"
            );
        }
    }

    /// A removal says what happened: the record is `Removed` once and `Absent` the second time.
    ///
    /// Rejects: a result that reports `Removed` for a record that was never there.
    #[test]
    fn clearing_a_record_says_removed_then_absent() {
        if !crate::test_profile::in_isolated_profile() {
            return;
        }
        let project = Path::new("/tmp/bravebot-forgotten-removed");
        assert_eq!(clear_project_model(project), Forgotten::Absent);
        save_project_model(project, "a-model");
        save_project_effort(project, Some(Effort::Low));

        assert_eq!(clear_project_model(project), Forgotten::Removed);
        assert_eq!(clear_project_model(project), Forgotten::Absent);
        assert_eq!(clear_project_effort(project), Forgotten::Removed);
        assert_eq!(clear_project_effort(project), Forgotten::Absent);
    }

    /// A record that cannot be removed for a reason other than its absence is `Failed`, not
    /// `Absent` and not `Removed`. A non-empty directory stands where the record's file would, so
    /// removing it as a file fails with an error that is not `NotFound`.
    ///
    /// Rejects: a result that reads every error as the record being gone.
    #[cfg(unix)]
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_record_that_cannot_be_removed_is_reported_as_failed() {
        if !crate::test_profile::in_isolated_profile() {
            return;
        }
        let project = Path::new("/tmp/bravebot-forgotten-failed");
        let path = project_file(PROJECT_MODEL_DIR, project).expect("a state directory");
        std::fs::create_dir_all(path.join("inside")).expect("a directory at the record");

        assert_eq!(clear_project_model(project), Forgotten::Failed);
        assert!(path.join("inside").exists(), "the directory was removed");
    }

    /// Where nothing may be written, as in an incognito session, a removal is `Unwritable` and the
    /// record stays.
    ///
    /// Rejects: a result of `Absent` or `Failed` for a state directory that may not be written.
    #[test]
    fn clearing_a_record_where_nothing_may_be_written_is_reported_as_unwritable() {
        if !crate::test_profile::in_isolated_profile() {
            return;
        }
        let project = Path::new("/tmp/bravebot-forgotten-incognito");
        save_project_model(project, "a-model");
        save_project_effort(project, Some(Effort::Low));
        bravebot_core::incognito::engage();

        assert_eq!(clear_project_model(project), Forgotten::Unwritable);
        assert_eq!(clear_project_effort(project), Forgotten::Unwritable);
        assert_eq!(load_project_model(project).as_deref(), Some("a-model"));
        assert_eq!(load_project_effort(project), Some(Some(Effort::Low)));
    }

    /// BACKEND-11: a directory reached through a symbolic link has the record its target has, so the
    /// terminal, which keys a session by the canonical workspace root, and the window, which keys it
    /// by the path it was given, read and write one record.
    ///
    /// Rejects: a key built from the spelling of the path, which files the record of the same
    /// directory twice.
    #[cfg(unix)]
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_project_reached_through_a_link_has_the_record_of_its_target() {
        if !crate::test_profile::in_isolated_profile() {
            return;
        }
        let real = crate::test_profile::project("record-through-a-link-real");
        std::fs::create_dir_all(&real).expect("the directory");
        let link = crate::test_profile::project("record-through-a-link-link");
        std::os::unix::fs::symlink(&real, &link).expect("a link");

        save_project_effort(&real, Some(Effort::High));
        save_project_model(&link, "a-model");

        assert_eq!(load_project_effort(&link), Some(Some(Effort::High)));
        assert_eq!(load_project_model(&real).as_deref(), Some("a-model"));
        assert_eq!(clear_project_model(&real), Forgotten::Removed);
        assert_eq!(load_project_model(&link), None);
        assert_eq!(clear_project_effort(&link), Forgotten::Removed);
        assert_eq!(load_project_effort(&real), None);
    }

    /// BACKEND-11, PATH-003: a project whose name is not UTF-8 and the project its replacement
    /// character spells have two keys, so a lossy rendering between the resolved path and the key
    /// would join their records. The names are built in memory, so this runs where the file system
    /// cannot hold the first.
    ///
    /// Rejects: a key built from the lossy text of the resolved path.
    #[cfg(unix)]
    #[test]
    fn a_project_that_is_not_text_and_its_lossy_lookalike_have_two_keys() {
        use std::os::unix::ffi::OsStrExt;

        let invalid = Path::new(std::ffi::OsStr::from_bytes(b"/bravebot-key-\xff"));
        let lookalike = Path::new("/bravebot-key-\u{FFFD}");

        assert_ne!(project_key(invalid), project_key(lookalike));
    }

    /// BACKEND-11, PATH-003: the two directories of that pair keep two records. A file system that
    /// holds a name that is not UTF-8 is needed to make the first, which macOS's does not.
    ///
    /// Rejects: a record of one directory that is read back as the other's.
    #[cfg(target_os = "linux")]
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_project_that_is_not_text_and_its_lossy_lookalike_keep_two_records() {
        use std::os::unix::ffi::OsStrExt;

        if !crate::test_profile::in_isolated_profile() {
            return;
        }
        let base = crate::test_profile::project("record-lossy-lookalike");
        let invalid = base.join(std::ffi::OsStr::from_bytes(b"dir-\xff"));
        let lookalike = base.join("dir-\u{FFFD}");
        std::fs::create_dir_all(&invalid).expect("the directory that is not text");
        std::fs::create_dir_all(&lookalike).expect("the directory its lookalike names");

        save_project_model(&invalid, "model-of-the-bytes");
        assert_eq!(load_project_model(&lookalike), None);
        save_project_model(&lookalike, "model-of-the-text");

        assert_eq!(
            load_project_model(&invalid).as_deref(),
            Some("model-of-the-bytes")
        );
        assert_eq!(
            load_project_model(&lookalike).as_deref(),
            Some("model-of-the-text")
        );
    }

    /// BACKEND-39: the choice a start that asks which model to use records is written where the start
    /// reads it back: the project's record where one exists, the global one otherwise.
    ///
    /// Rejects: a write that always goes to the global record and so sits under a project's record
    /// that nothing serves.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_choice_made_at_start_is_recorded_where_the_start_reads_it() {
        if !crate::test_profile::in_isolated_profile() {
            return;
        }
        let config = a_config_serving_two_picks_and_a_default();
        let settings = bravebot_config::Settings::default();
        let with_a_record = crate::test_profile::project("choice-at-start-with-a-record");
        let without = crate::test_profile::project("choice-at-start-without-a-record");
        save_project_model(&with_a_record, "proj-pick");

        assert_eq!(
            record_model_where_it_decides(&config, Some(&with_a_record), &settings, "global-pick"),
            Some(with_a_record.as_path()),
            "the answer must name the project whose record was written"
        );
        assert_eq!(
            load_project_model(&with_a_record).as_deref(),
            Some("global-pick")
        );
        assert_eq!(load_model(), None, "the global record must stay unwritten");

        assert_eq!(
            record_model_where_it_decides(&config, Some(&without), &settings, "proj-served"),
            None,
            "the answer must say the global record was written"
        );
        assert_eq!(load_project_model(&without), None);
        assert_eq!(load_model().as_deref(), Some("proj-served"));

        // Settings that outrank a pick leave the project's record out of force, so the choice goes
        // to the global record and the project's record is left as it was.
        let root = crate::testutil::scratch_dir("bravebot-store-choice-outranked");
        std::fs::remove_dir_all(&root).ok();
        std::fs::create_dir_all(&root).expect("scratch");
        let named = root.join("named.json");
        std::fs::write(&named, r#"{"model": "configured-default"}"#).expect("named file");
        let outranking = bravebot_config::Settings::layered(None, None, Some(&named));
        assert!(
            outranking.model_outranks_a_pick(),
            "the fixture needs settings that outrank a pick"
        );
        save_project_model(&with_a_record, "proj-pick");
        assert_eq!(
            record_model_where_it_decides(
                &config,
                Some(&with_a_record),
                &outranking,
                "configured-default",
            ),
            None
        );
        assert_eq!(
            load_project_model(&with_a_record).as_deref(),
            Some("proj-pick"),
            "the project's record was rewritten under settings that outrank a pick"
        );
        assert_eq!(load_model().as_deref(), Some("configured-default"));
    }

    /// BACKEND-43: a project's effort record decides the level over the global one, including a
    /// record of no level, unless the settings in force outrank a pick, and one function answers it
    /// for the level in force and for a front end that reports which layer decided.
    ///
    /// Rejects: a predicate that ignores the outranking settings, and one that treats a project's
    /// choice of no level as an absent record.
    #[test]
    fn the_project_effort_record_decides_unless_settings_outrank_a_pick() {
        let own = layered("project-decides-own", r#"{"effort": "low"}"#, "{}");
        assert!(project_effort_decides(Some(Some(Effort::Max)), &own));
        assert!(project_effort_decides(Some(None), &own));
        assert!(!project_effort_decides(None, &own));
        let checkout = layered(
            "project-decides-checkout",
            r#"{"effort": "low"}"#,
            r#"{"effort": "xhigh"}"#,
        );
        assert!(!project_effort_decides(Some(Some(Effort::Max)), &checkout));
        assert_eq!(
            effort_for_project(Some(Some(Effort::Max)), Some(Effort::Medium), &checkout),
            Some(Effort::Xhigh)
        );
    }

    /// BACKEND-43: a project choice of no level is a choice. The level in force is none while the
    /// global level is set, the choice survives a round trip through the file as no level and not
    /// as an absent record, and a setting that outranks a pick still answers over it.
    ///
    /// Rejects: a save of no level that deletes the record, which lets the global level answer, and
    /// a project choice of no level that outranks settings the way a level does not.
    #[test]
    fn a_project_choice_of_no_level_is_kept_and_outranks_the_global_level() {
        if !crate::test_profile::in_isolated_profile() {
            return;
        }
        let project = Path::new("/tmp/bravebot-project-store-no-level");
        clear_project_effort(project);
        assert_eq!(load_project_effort(project), None);

        save_project_effort(project, None);
        assert_eq!(load_project_effort(project), Some(None));
        save_project_effort(project, Some(Effort::Low));
        assert_eq!(load_project_effort(project), Some(Some(Effort::Low)));
        save_project_effort(project, None);

        let own = layered("project-no-level", r#"{"effort": "high"}"#, "{}");
        assert_eq!(
            effort_for_project(load_project_effort(project), Some(Effort::Medium), &own),
            None,
            "the global level answered over the project's no level"
        );
        let checkout = layered(
            "project-no-level-checkout",
            r#"{"effort": "low"}"#,
            r#"{"effort": "xhigh"}"#,
        );
        assert_eq!(
            effort_for_project(Some(None), Some(Effort::Medium), &checkout),
            Some(Effort::Xhigh)
        );
        assert_eq!(parse_project_effort("none\n"), Some(None));
        assert_eq!(parse_project_effort("nonsense\n"), None);
        clear_project_effort(project);
    }
}
