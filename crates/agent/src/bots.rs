use serde::de::{Deserialize, Deserializer, IgnoredAny, MapAccess, SeqAccess, Visitor};
use serde_json::{Map, Number, Value, json};
use std::collections::HashSet;
use std::ffi::OsString;
use std::fmt;
use std::fs::{File, OpenOptions, TryLockError};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

mod operations;

pub use operations::{
    AFTER_COMPACTION, Changes, NewBot, Noted, Saved, archive, archive_in, carry_over_turn,
    consolidation_turn, delete, delete_in, edit, edit_in, ensure_home, ensure_home_in,
    forget_conversation, forget_conversation_in, make, make_in, migrate, owes_carry_over,
    record_archived, record_archived_in, record_conversation, record_conversation_in,
    release_session, release_session_in, restore, restore_in, set_model, set_model_in, works_in,
};

pub const CEILING: usize = 100;

pub const APPLICATION_FOLDER: &str = "bravebot-ui";

const BOTS_FILE: &str = "bots.json";
const LOCK_FILE: &str = "bots.json.lock";
const OLD_FILE: &str = "bravebot-ui.json";
const LOCK_WAIT: Duration = Duration::from_secs(5);
const LOCK_POLL: Duration = Duration::from_millis(20);
const MODEL_MAX: usize = 512;
const AVATAR_MAX: usize = 128;
const SLUG_MAX: usize = 64;
const MAX_SAFE_INTEGER: f64 = 9_007_199_254_740_991.0;

#[derive(Debug, Clone, PartialEq)]
pub struct Conversation {
    pub id: String,
    pub directory: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct LastHome {
    pub id: String,
    pub prompt: u64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    pub slug: String,
    pub name: String,
    pub purpose: String,
    pub avatar: String,
    pub model: Option<String>,
    pub home: String,
    pub definition: Option<String>,
    pub session: Option<String>,
    pub conversations: Vec<Conversation>,
    pub last_home: Option<LastHome>,
    pub archived: u64,
    pub retired: f64,
    pub created: f64,
    pub updated: f64,
}

impl Row {
    pub fn to_value(&self) -> Value {
        let mut fields = Map::new();
        fields.insert("slug".into(), json!(self.slug));
        fields.insert("name".into(), json!(self.name));
        fields.insert("purpose".into(), json!(self.purpose));
        fields.insert("avatar".into(), json!(self.avatar));
        fields.insert("model".into(), json!(self.model));
        fields.insert("home".into(), json!(self.home));
        fields.insert("definition".into(), json!(self.definition));
        fields.insert("session".into(), json!(self.session));
        fields.insert(
            "conversations".into(),
            Value::Array(
                self.conversations
                    .iter()
                    .map(|each| json!({"id": each.id, "directory": each.directory}))
                    .collect(),
            ),
        );
        fields.insert(
            "lastHome".into(),
            match &self.last_home {
                None => Value::Null,
                Some(last) => json!({"id": last.id, "prompt": last.prompt}),
            },
        );
        fields.insert("archived".into(), Value::from(self.archived));
        fields.insert("retired".into(), number(self.retired));
        fields.insert("created".into(), number(self.created));
        fields.insert("updated".into(), number(self.updated));
        Value::Object(fields)
    }
}

fn number(value: f64) -> Value {
    if let Some(whole) = signed_whole(value) {
        Value::from(whole)
    } else {
        Number::from_f64(value).map_or(Value::Null, Value::Number)
    }
}

fn signed_whole(value: f64) -> Option<i64> {
    if value.fract() != 0.0 || value.abs() > MAX_SAFE_INTEGER {
        return None;
    }
    #[expect(
        clippy::cast_possible_truncation,
        reason = "a whole number inside the JSON safe integer range"
    )]
    Some(value as i64)
}

fn counted_whole(value: f64) -> Option<u64> {
    if value.fract() != 0.0 || !(0.0..=MAX_SAFE_INTEGER).contains(&value) {
        return None;
    }
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "a non-negative whole number inside the JSON safe integer range"
    )]
    Some(value as u64)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reason {
    NotAnObject,
    BadSlug,
    RepeatedSlug,
    BlankNameOrPurpose,
    NoHome,
    BadSession,
    BadCreated,
    BadUpdated,
    PastCeiling,
}

impl fmt::Display for Reason {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        out.write_str(match self {
            Self::NotAnObject => "it is not an object",
            Self::BadSlug => {
                "its slug is not lowercase letters and digits joined by single hyphens"
            }
            Self::RepeatedSlug => "its slug repeats the slug of an earlier bot",
            Self::BlankNameOrPurpose => "its name or purpose is blank or holds a null character",
            Self::NoHome => "it has no home folder and none can be made from the data folder",
            Self::BadSession => "its session is not an identifier",
            Self::BadCreated => "its created time is not a number",
            Self::BadUpdated => "its updated time is not a number",
            Self::PastCeiling => "it is past the 100th bot kept",
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Dropped {
    pub index: usize,
    pub slug: Option<String>,
    pub reason: Reason,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Problem {
    pub path: PathBuf,
    pub reason: String,
}

impl Problem {
    fn new(path: &Path, reason: impl fmt::Display) -> Self {
        Self {
            path: path.to_path_buf(),
            reason: reason.to_string(),
        }
    }
}

impl fmt::Display for Problem {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(out, "{}: {}", self.path.display(), self.reason)
    }
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Listing {
    pub rows: Vec<Row>,
    pub dropped: Vec<Dropped>,
    pub unreadable: Option<Problem>,
    pub old_rows_waiting: bool,
}

impl Listing {
    fn unreadable(problem: Problem) -> Self {
        Self {
            unreadable: Some(problem),
            ..Self::default()
        }
    }
}

#[derive(Debug)]
pub enum Refused {
    Incognito,
    NoFolder,
    Ceiling,
    Entry {
        index: usize,
        slug: Option<String>,
        reason: Reason,
    },
    Unreadable(Problem),
    OldFile(Problem),
    Locked(PathBuf),
    Io(Problem),
    History(Problem),
    Name,
    Purpose,
    Model,
    Avatar,
    NoSuchBot(String),
    DataFolder(PathBuf),
    Definition(String),
    DefinitionIo(Problem),
    Conversation,
}

impl Refused {
    pub fn problem(&self) -> Option<Problem> {
        match self {
            Self::Unreadable(problem)
            | Self::OldFile(problem)
            | Self::Io(problem)
            | Self::History(problem)
            | Self::DefinitionIo(problem) => Some(problem.clone()),
            Self::Locked(path) => Some(Problem::new(path, self)),
            _ => None,
        }
    }
}

impl fmt::Display for Refused {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Incognito => {
                out.write_str("an incognito run keeps no bots, so nothing was saved")
            }
            Self::NoFolder => {
                out.write_str("this machine names no state directory to keep bots in")
            }
            Self::Ceiling => write!(
                out,
                "at most {CEILING} bots are kept, archived ones included"
            ),
            Self::Entry {
                index,
                slug,
                reason,
            } => match slug {
                Some(slug) => write!(out, "bot {slug} (entry {index}) was refused: {reason}"),
                None => write!(out, "entry {index} was refused: {reason}"),
            },
            Self::Unreadable(problem) => write!(
                out,
                "the bots file was left as it is, since it cannot be read as bots ({problem})"
            ),
            Self::OldFile(problem) => write!(
                out,
                "the bots in the old settings file cannot be moved until it is repaired or removed ({problem})"
            ),
            Self::Locked(path) => write!(
                out,
                "another program holds {} and did not release it in time",
                path.display()
            ),
            Self::Io(problem) => write!(out, "the bots could not be saved ({problem})"),
            Self::History(problem) => {
                write!(
                    out,
                    "the bot's history folder could not be removed ({problem})"
                )
            }
            Self::Name => out.write_str("the name is blank or holds a null character"),
            Self::Purpose => out.write_str("the purpose is blank or holds a null character"),
            Self::Model => write!(
                out,
                "the model must be one line of at most {MODEL_MAX} characters with no space around it, and not `inherit`"
            ),
            Self::Avatar => write!(
                out,
                "the avatar is blank, holds a null character or is longer than {AVATAR_MAX} characters"
            ),
            Self::NoSuchBot(slug) => write!(out, "there is no bot {slug}"),
            Self::DataFolder(path) => write!(
                out,
                "the data folder {} is not an absolute path that can be written into a row as text",
                path.display()
            ),
            Self::Definition(reason) => {
                write!(
                    out,
                    "the bot's definition was refused, so nothing was saved ({reason})"
                )
            }
            Self::DefinitionIo(problem) => write!(
                out,
                "the bot's definition could not be written, so nothing was saved ({problem})"
            ),
            Self::Conversation => out.write_str(
                "the conversation was not recorded: the session is not an identifier, or the directory is not an absolute path",
            ),
        }
    }
}

impl std::error::Error for Refused {}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum System {
    Linux,
    MacOs,
    Windows,
}

impl System {
    pub const fn current() -> Self {
        if cfg!(target_os = "macos") {
            Self::MacOs
        } else if cfg!(windows) {
            Self::Windows
        } else {
            Self::Linux
        }
    }
}

pub fn data_folder(
    system: System,
    environment: impl Fn(&str) -> Option<OsString>,
) -> Option<PathBuf> {
    let named = |variable: &str| environment(variable).filter(|value| !value.is_empty());
    let (base, separator, below) = match system {
        System::Linux => match named("XDG_CONFIG_HOME").filter(|value| {
            let bytes = value.as_encoded_bytes();
            bytes.first() == Some(&b'/') && !bytes.contains(&0)
        }) {
            Some(config) => (config, '/', None),
            None => (named("HOME")?, '/', Some(".config")),
        },
        System::MacOs => (named("HOME")?, '/', Some("Library/Application Support")),
        System::Windows => (named("APPDATA")?, '\\', None),
    };
    let mut folder = base;
    if let Some(below) = below {
        folder.push(format!("{separator}{below}"));
    }
    folder.push(format!("{separator}{APPLICATION_FOLDER}"));
    Some(PathBuf::from(folder))
}

pub fn bots_file(home: &Path) -> PathBuf {
    home.join(BOTS_FILE)
}

pub fn is_absolute_path(value: &str) -> bool {
    if value.contains('\0') {
        return false;
    }
    if value.starts_with('/') {
        return true;
    }
    let bytes = value.as_bytes();
    let drive = bytes.len() >= 3
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && matches!(bytes[2], b'\\' | b'/');
    let share = is_share(value);
    (drive || share) && value.get(2..).is_some_and(|rest| !rest.contains(':'))
}

fn is_share(value: &str) -> bool {
    let Some(rest) = value.strip_prefix("\\\\") else {
        return false;
    };
    let is_separator = |character: char| matches!(character, '\\' | '/' | ':');
    let Some(first) = rest.chars().next() else {
        return false;
    };
    if is_separator(first) || matches!(first, '?' | '.') {
        return false;
    }
    let Some((server, share)) = rest.split_once('\\') else {
        return false;
    };
    !server.contains(is_separator) && share.chars().next().is_some_and(|c| !is_separator(c))
}

pub fn is_slug(value: &str) -> bool {
    let bytes = value.as_bytes();
    !bytes.is_empty()
        && bytes.len() <= SLUG_MAX
        && bytes
            .iter()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || *byte == b'-')
        && bytes[0] != b'-'
        && bytes[bytes.len() - 1] != b'-'
        && !value.contains("--")
}

pub fn is_identifier(value: &str) -> bool {
    !value.is_empty() && !value.contains(['/', '\0'])
}

fn is_text(value: &str) -> bool {
    !is_blank_text(value) && !value.contains('\0')
}

pub fn is_blank_text(value: &str) -> bool {
    value.trim_matches(is_blank).is_empty()
}

fn is_blank(character: char) -> bool {
    matches!(
        character,
        '\u{9}'..='\u{d}'
            | '\u{20}'
            | '\u{a0}'
            | '\u{1680}'
            | '\u{2000}'..='\u{200a}'
            | '\u{2028}'
            | '\u{2029}'
            | '\u{202f}'
            | '\u{205f}'
            | '\u{3000}'
            | '\u{feff}'
    )
}

pub fn is_model(value: &str) -> bool {
    is_text(value)
        && value.chars().count() <= MODEL_MAX
        && !value.contains(['\n', '\r'])
        && value == value.trim_matches(is_blank)
        && !value.eq_ignore_ascii_case("inherit")
}

struct Reading<'a> {
    data_folder: &'a Path,
    now: f64,
}

struct Parsed {
    rows: Vec<Row>,
    dropped: Vec<Dropped>,
}

fn slug_of(entry: &Value) -> Option<String> {
    entry.get("slug")?.as_str().map(str::to_string)
}

fn parse_entries(entries: &[Value], reading: &Reading) -> Parsed {
    let mut rows: Vec<Row> = Vec::new();
    let mut dropped = Vec::new();
    let mut seen = HashSet::new();
    for (index, entry) in entries.iter().enumerate() {
        if rows.len() == CEILING {
            dropped.push(Dropped {
                index,
                slug: slug_of(entry),
                reason: Reason::PastCeiling,
            });
            continue;
        }
        match read_entry(entry, reading, &seen) {
            Ok(row) => {
                seen.insert(row.slug.clone());
                rows.push(row);
            }
            Err(reason) => dropped.push(Dropped {
                index,
                slug: slug_of(entry),
                reason,
            }),
        }
    }
    Parsed { rows, dropped }
}

fn composed_home(data_folder: &Path, slug: &str) -> Option<String> {
    data_folder
        .join("bot-homes")
        .join(slug)
        .to_str()
        .filter(|composed| is_absolute_path(composed))
        .map(str::to_string)
}

fn read_entry(entry: &Value, reading: &Reading, seen: &HashSet<String>) -> Result<Row, Reason> {
    let fields = entry.as_object().ok_or(Reason::NotAnObject)?;
    let text_of = |name: &str| fields.get(name).and_then(Value::as_str);

    let slug = text_of("slug")
        .filter(|slug| is_slug(slug))
        .ok_or(Reason::BadSlug)?;
    if seen.contains(slug) {
        return Err(Reason::RepeatedSlug);
    }
    let (Some(name), Some(purpose)) = (
        text_of("name").filter(|name| is_text(name)),
        text_of("purpose").filter(|purpose| is_text(purpose)),
    ) else {
        return Err(Reason::BlankNameOrPurpose);
    };
    let home = match text_of("home").filter(|home| is_absolute_path(home)) {
        Some(home) => home.to_string(),
        None => composed_home(reading.data_folder, slug).ok_or(Reason::NoHome)?,
    };
    let legacy_directory = text_of("directory").filter(|directory| is_absolute_path(directory));
    let session = match fields.get("session") {
        None | Some(Value::Null) => None,
        Some(Value::String(session)) if is_identifier(session) => Some(session.clone()),
        Some(_) => return Err(Reason::BadSession),
    };
    let created =
        number_when_present(fields.get("created")).map_err(|NotANumber| Reason::BadCreated)?;
    let updated =
        number_when_present(fields.get("updated")).map_err(|NotANumber| Reason::BadUpdated)?;

    let created = created.unwrap_or(reading.now);
    let fallback = legacy_directory.unwrap_or(&home);
    Ok(Row {
        slug: slug.to_string(),
        name: name.to_string(),
        purpose: purpose.to_string(),
        avatar: text_of("avatar")
            .filter(|avatar| is_text(avatar))
            .unwrap_or(slug)
            .to_string(),
        model: text_of("model")
            .filter(|model| is_model(model))
            .map(str::to_string),
        conversations: conversations(fields.get("conversations"), session.as_deref(), fallback),
        home,
        definition: text_of("definition")
            .filter(|definition| is_slug(definition))
            .map(str::to_string),
        session,
        last_home: read_last_home(fields.get("lastHome")),
        archived: fields
            .get("archived")
            .and_then(Value::as_f64)
            .and_then(counted_whole)
            .unwrap_or(0),
        retired: fields
            .get("retired")
            .and_then(Value::as_f64)
            .filter(|retired| retired.is_finite() && *retired >= 0.0)
            .unwrap_or(0.0),
        created,
        updated: updated.unwrap_or(created),
    })
}

fn number_when_present(value: Option<&Value>) -> Result<Option<f64>, NotANumber> {
    match value {
        None => Ok(None),
        Some(Value::Number(number)) => number
            .as_f64()
            .filter(|n| n.is_finite())
            .map(Some)
            .ok_or(NotANumber),
        Some(_) => Err(NotANumber),
    }
}

struct NotANumber;

fn read_last_home(value: Option<&Value>) -> Option<LastHome> {
    let fields = value?.as_object()?;
    let id = fields
        .get("id")
        .and_then(Value::as_str)
        .filter(|id| is_identifier(id))?;
    let prompt = fields
        .get("prompt")
        .and_then(Value::as_f64)
        .and_then(counted_whole)?;
    Some(LastHome {
        id: id.to_string(),
        prompt,
    })
}

fn conversations(
    value: Option<&Value>,
    session: Option<&str>,
    fallback: &str,
) -> Vec<Conversation> {
    let mut kept = Vec::new();
    for entry in value.and_then(Value::as_array).into_iter().flatten() {
        match entry {
            Value::String(id) => add_conversation(&mut kept, Some(id), Some(fallback)),
            Value::Object(pair) => add_conversation(
                &mut kept,
                pair.get("id").and_then(Value::as_str),
                pair.get("directory").and_then(Value::as_str),
            ),
            _ => {}
        }
    }
    if let Some(session) = session
        && !kept.iter().any(|each| each.id == session)
    {
        add_conversation(&mut kept, Some(session), Some(fallback));
    }
    kept
}

fn add_conversation(kept: &mut Vec<Conversation>, id: Option<&str>, directory: Option<&str>) {
    let (Some(id), Some(directory)) = (
        id.filter(|id| is_identifier(id)),
        directory.filter(|directory| is_absolute_path(directory)),
    ) else {
        return;
    };
    if !kept
        .iter()
        .any(|each| each.id == id && each.directory == directory)
    {
        kept.push(Conversation {
            id: id.to_string(),
            directory: directory.to_string(),
        });
    }
}

fn entries_of(text: &str) -> Result<Vec<Value>, String> {
    let value: Value = serde_json::from_str(text).map_err(|error| error.to_string())?;
    match value.get("bots") {
        Some(Value::Array(entries)) => Ok(entries.clone()),
        _ => Err("it holds no `bots` array".to_string()),
    }
}

fn now() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0.0, |elapsed| elapsed.as_millis() as f64)
}

pub fn list(data_folder: &Path) -> Listing {
    let Some(home) = crate::home::directory() else {
        return Listing {
            old_rows_waiting: old_rows_waiting(None, data_folder),
            ..Listing::default()
        };
    };
    list_in(&home, crate::home::writable().is_some(), data_folder, now())
}

pub fn list_in(home: &Path, may_move: bool, data_folder: &Path, now: f64) -> Listing {
    list_waiting(home, may_move, data_folder, now, LOCK_WAIT)
}

fn list_waiting(
    home: &Path,
    may_move: bool,
    data_folder: &Path,
    now: f64,
    wait: Duration,
) -> Listing {
    let mut listing = read_after_move(home, may_move, data_folder, now, wait);
    listing.old_rows_waiting = old_rows_waiting(Some(home), data_folder);
    listing
}

fn read_after_move(
    home: &Path,
    may_move: bool,
    data_folder: &Path,
    now: f64,
    wait: Duration,
) -> Listing {
    if may_move && let Err(refused) = move_with(home, data_folder, wait, || {}) {
        return match refused.problem() {
            Some(problem) => Listing::unreadable(problem),
            None => Listing::default(),
        };
    }
    let path = bots_file(home);
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Listing::default(),
        Err(error) => return Listing::unreadable(Problem::new(&path, error)),
    };
    match entries_of(&text) {
        Ok(entries) => {
            let Parsed { rows, dropped } = parse_entries(&entries, &Reading { data_folder, now });
            Listing {
                rows,
                dropped,
                unreadable: None,
                ..Listing::default()
            }
        }
        Err(reason) => Listing::unreadable(Problem::new(&path, reason)),
    }
}

pub fn replace(data_folder: &Path, entries: &[Value]) -> Result<Vec<Row>, Refused> {
    if bravebot_core::incognito::engaged() {
        return Err(Refused::Incognito);
    }
    let home = crate::home::writable().ok_or(Refused::NoFolder)?;
    replace_in(&home, data_folder, entries, now(), LOCK_WAIT)
}

pub fn replace_in(
    home: &Path,
    data_folder: &Path,
    entries: &[Value],
    now: f64,
    wait: Duration,
) -> Result<Vec<Row>, Refused> {
    if entries.len() > CEILING {
        return Err(Refused::Ceiling);
    }
    let Parsed { mut rows, dropped } = parse_entries(entries, &Reading { data_folder, now });
    if let Some(first) = dropped.into_iter().next() {
        return Err(Refused::Entry {
            index: first.index,
            slug: first.slug,
            reason: first.reason,
        });
    }
    move_old_rows(home, data_folder)?;
    make_state_directory(home)?;
    let _held = lock(home, wait)?;
    let path = bots_file(home);
    match std::fs::read_to_string(&path) {
        Ok(text) => {
            entries_of(&text).map_err(|reason| Refused::Unreadable(Problem::new(&path, reason)))?;
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(Refused::Unreadable(Problem::new(&path, error))),
    }
    rows.sort_by(|a, b| a.slug.cmp(&b.slug));
    let entries: Vec<Value> = rows.iter().map(Row::to_value).collect();
    write_entries(&path, &entries)?;
    Ok(rows)
}

fn make_state_directory(home: &Path) -> Result<(), Refused> {
    crate::home::create_directory(home).map_err(|error| Refused::Io(Problem::new(home, error)))
}

fn write_entries(path: &Path, entries: &[Value]) -> Result<(), Refused> {
    let mut text = serde_json::to_string_pretty(&json!({ "bots": entries }))
        .map_err(|error| Refused::Io(Problem::new(path, error)))?;
    text.push('\n');
    crate::home::replace(path, text).map_err(|error| Refused::Io(Problem::new(path, error)))
}

// The lock is on a file of its own because the rename replaces bots.json and a lock held on it would be lost.
fn lock(home: &Path, wait: Duration) -> Result<File, Refused> {
    let path = home.join(LOCK_FILE);
    let mut options = OpenOptions::new();
    options.create(true).read(true).write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let file = options
        .open(&path)
        .map_err(|error| Refused::Io(Problem::new(&path, error)))?;
    let deadline = Instant::now() + wait;
    loop {
        match file.try_lock() {
            Ok(()) => return Ok(file),
            Err(TryLockError::WouldBlock) if Instant::now() < deadline => {
                std::thread::sleep(LOCK_POLL);
            }
            Err(TryLockError::WouldBlock) => return Err(Refused::Locked(path)),
            Err(TryLockError::Error(error)) => {
                return Err(Refused::Io(Problem::new(&path, error)));
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Moved {
    Nothing,
    Entries(usize),
}

enum OldRows {
    Nothing,
    Entries(Vec<Value>),
    Unconvertible(Problem),
}

pub fn old_file(data_folder: &Path) -> PathBuf {
    data_folder.join(OLD_FILE)
}

fn old_rows(data_folder: &Path) -> OldRows {
    let path = old_file(data_folder);
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return OldRows::Nothing,
        Err(error) => return OldRows::Unconvertible(Problem::new(&path, error)),
    };
    let bots = match serde_json::from_str::<BotsKey>(&text) {
        Ok(BotsKey(bots)) => bots,
        Err(error) => return OldRows::Unconvertible(Problem::new(&path, error)),
    };
    match bots {
        None => OldRows::Nothing,
        Some(Value::Array(entries)) if entries.is_empty() => OldRows::Nothing,
        Some(Value::Array(entries)) => OldRows::Entries(entries),
        Some(_) => OldRows::Unconvertible(Problem::new(&path, "its `bots` key is not an array")),
    }
}

// The other keys are skipped without decoding their text. The GUI writes a summoned reply cut to
// 4000 UTF-16 units, which can end in half of a surrogate pair, and serde_json refuses that escape
// where JavaScript reads it back. A file that is not an object has no `bots` key.
struct BotsKey(Option<Value>);

impl<'de> Deserialize<'de> for BotsKey {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_any(BotsKeyVisitor).map(Self)
    }
}

struct BotsKeyVisitor;

impl<'de> Visitor<'de> for BotsKeyVisitor {
    type Value = Option<Value>;

    fn expecting(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        out.write_str("a JSON value")
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
        let mut bots = None;
        while let Some(key) = map.next_key::<String>()? {
            if key == "bots" {
                bots = Some(map.next_value()?);
            } else {
                map.next_value::<IgnoredAny>()?;
            }
        }
        Ok(bots)
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
        while seq.next_element::<IgnoredAny>()?.is_some() {}
        Ok(None)
    }

    fn visit_unit<E: serde::de::Error>(self) -> Result<Self::Value, E> {
        Ok(None)
    }

    fn visit_bool<E: serde::de::Error>(self, _: bool) -> Result<Self::Value, E> {
        Ok(None)
    }

    fn visit_i64<E: serde::de::Error>(self, _: i64) -> Result<Self::Value, E> {
        Ok(None)
    }

    fn visit_u64<E: serde::de::Error>(self, _: u64) -> Result<Self::Value, E> {
        Ok(None)
    }

    fn visit_f64<E: serde::de::Error>(self, _: f64) -> Result<Self::Value, E> {
        Ok(None)
    }

    fn visit_str<E: serde::de::Error>(self, _: &str) -> Result<Self::Value, E> {
        Ok(None)
    }
}

fn old_rows_waiting(home: Option<&Path>, data_folder: &Path) -> bool {
    if home.is_some_and(|home| bots_file(home).exists()) {
        return false;
    }
    !matches!(old_rows(data_folder), OldRows::Nothing)
}

pub fn move_old_rows(home: &Path, data_folder: &Path) -> Result<Moved, Refused> {
    move_with(home, data_folder, LOCK_WAIT, || {})
}

fn move_with(
    home: &Path,
    data_folder: &Path,
    wait: Duration,
    before_lock: impl FnOnce(),
) -> Result<Moved, Refused> {
    let target = bots_file(home);
    if target.exists() {
        return Ok(Moved::Nothing);
    }
    match old_rows(data_folder) {
        OldRows::Nothing => return Ok(Moved::Nothing),
        OldRows::Unconvertible(problem) => return Err(Refused::OldFile(problem)),
        OldRows::Entries(_) => {}
    }
    make_state_directory(home)?;
    before_lock();
    let _held = lock(home, wait)?;
    if target.exists() {
        return Ok(Moved::Nothing);
    }
    match old_rows(data_folder) {
        OldRows::Nothing => Ok(Moved::Nothing),
        OldRows::Unconvertible(problem) => Err(Refused::OldFile(problem)),
        OldRows::Entries(entries) => {
            let moved = entries.len();
            write_entries(&target, &entries)?;
            Ok(Moved::Entries(moved))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Scratch(PathBuf);

    impl Scratch {
        fn new(name: &str) -> Self {
            let path = crate::testutil::scratch_dir(&format!("bots-{name}"));
            let _ = std::fs::remove_dir_all(&path);
            std::fs::create_dir_all(&path).expect("a scratch directory");
            Self(path)
        }

        fn home(&self) -> PathBuf {
            self.0.join("state")
        }

        fn data(&self) -> PathBuf {
            self.0.join("gui")
        }

        fn made(name: &str) -> Self {
            let scratch = Self::new(name);
            std::fs::create_dir_all(scratch.home()).expect("a state directory");
            std::fs::create_dir_all(scratch.data()).expect("a data folder");
            scratch
        }

        fn write_bots(&self, entries: &Value) {
            std::fs::create_dir_all(self.home()).expect("a state directory");
            std::fs::write(
                self.home().join("bots.json"),
                json!({ "bots": entries }).to_string(),
            )
            .expect("a bots file");
        }

        fn write_old(&self, text: &str) -> Vec<u8> {
            std::fs::create_dir_all(self.data()).expect("a data folder");
            std::fs::write(self.data().join("bravebot-ui.json"), text).expect("an old file");
            text.as_bytes().to_vec()
        }

        fn bots_text(&self) -> Option<String> {
            std::fs::read_to_string(self.home().join("bots.json")).ok()
        }

        fn stored(&self) -> Vec<Value> {
            let text = self.bots_text().expect("a bots file");
            entries_of(&text).expect("a bots array")
        }

        fn list(&self) -> Listing {
            list_in(&self.home(), true, &self.data(), 1_000.0)
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn bot(slug: &str) -> Value {
        json!({
            "slug": slug, "name": slug.to_uppercase(), "purpose": "Does a thing.",
            "avatar": slug, "model": null, "home": format!("/gui/bot-homes/{slug}"),
            "definition": slug, "session": null, "conversations": [],
            "archived": 0, "retired": 0, "created": 5, "updated": 6,
        })
    }

    fn slugs(listing: &Listing) -> Vec<&str> {
        listing.rows.iter().map(|row| row.slug.as_str()).collect()
    }

    fn environment<'a>(pairs: &'a [(&'a str, &'a str)]) -> impl Fn(&str) -> Option<OsString> + 'a {
        move |name| {
            pairs
                .iter()
                .find(|(key, _)| *key == name)
                .map(|(_, value)| OsString::from(value))
        }
    }

    #[test]
    fn linux_uses_the_xdg_config_home_when_it_is_absolute() {
        let found = data_folder(
            System::Linux,
            environment(&[("XDG_CONFIG_HOME", "/cfg"), ("HOME", "/home/p")]),
        );
        assert_eq!(found, Some(PathBuf::from("/cfg/bravebot-ui")));
    }

    #[cfg(unix)]
    #[test]
    fn linux_keeps_an_absolute_xdg_config_home_that_is_not_text() {
        use std::os::unix::ffi::OsStrExt;

        let raw = std::ffi::OsStr::from_bytes(b"/cfg\xff");
        let text = std::ffi::OsStr::new("/cfg\u{FFFD}");
        let home = OsString::from("/home/p");
        let folder = |xdg: &std::ffi::OsStr| {
            let xdg = xdg.to_os_string();
            data_folder(System::Linux, |name| match name {
                "XDG_CONFIG_HOME" => Some(xdg.clone()),
                "HOME" => Some(home.clone()),
                _ => None,
            })
        };
        let mut raw_folder = PathBuf::from(raw);
        raw_folder.push("bravebot-ui");
        let mut text_folder = PathBuf::from(text);
        text_folder.push("bravebot-ui");

        assert_ne!(raw.as_encoded_bytes(), text.as_encoded_bytes());
        assert_eq!(folder(raw), Some(raw_folder));
        assert_eq!(folder(text), Some(text_folder));
    }

    #[test]
    fn linux_falls_back_to_dot_config_under_home() {
        for xdg in [None, Some(""), Some("relative/cfg")] {
            let mut pairs = vec![("HOME", "/home/p")];
            if let Some(xdg) = xdg {
                pairs.push(("XDG_CONFIG_HOME", xdg));
            }
            assert_eq!(
                data_folder(System::Linux, environment(&pairs)),
                Some(PathBuf::from("/home/p/.config/bravebot-ui")),
                "{xdg:?}"
            );
        }
    }

    #[test]
    fn macos_uses_application_support_under_home() {
        assert_eq!(
            data_folder(
                System::MacOs,
                environment(&[("HOME", "/Users/p"), ("XDG_CONFIG_HOME", "/cfg")])
            ),
            Some(PathBuf::from(
                "/Users/p/Library/Application Support/bravebot-ui"
            ))
        );
    }

    #[test]
    fn windows_uses_appdata() {
        assert_eq!(
            data_folder(
                System::Windows,
                environment(&[
                    ("APPDATA", "C:\\Users\\p\\AppData\\Roaming"),
                    ("HOME", "/h")
                ])
            ),
            Some(PathBuf::from("C:\\Users\\p\\AppData\\Roaming\\bravebot-ui"))
        );
    }

    #[test]
    fn a_missing_variable_names_no_data_folder() {
        assert_eq!(data_folder(System::Linux, environment(&[])), None);
        assert_eq!(
            data_folder(System::MacOs, environment(&[("HOME", "")])),
            None
        );
        assert_eq!(
            data_folder(System::Windows, environment(&[("HOME", "/h")])),
            None
        );
    }

    #[test]
    fn an_absolute_path_is_either_spelling_and_never_a_device_or_stream() {
        for accepted in [
            "/home/p",
            "C:\\work",
            "C:/work",
            "z:\\",
            "\\\\server\\share",
            "\\\\server\\share\\dir",
        ] {
            assert!(is_absolute_path(accepted), "{accepted}");
        }
        for refused in [
            "",
            "relative/dir",
            "C:work",
            "C:",
            "\\\\?\\C:\\work",
            "\\\\.\\pipe\\x",
            "\\\\server",
            "\\\\server\\",
            "\\\\:server\\share",
            "C:\\dir:stream",
            "\\\\server\\share:stream",
            "/with\0null",
        ] {
            assert!(!is_absolute_path(refused), "{refused:?}");
        }
    }

    #[test]
    fn a_slug_is_runs_of_lowercase_letters_and_digits_joined_by_single_hyphens() {
        for accepted in ["a", "web-dev", "a1-b2-c3", "9"] {
            assert!(is_slug(accepted), "{accepted}");
        }
        let longest = "a".repeat(64);
        assert!(is_slug(&longest));
        for refused in [
            "",
            "-a",
            "a-",
            "a--b",
            "A",
            "a_b",
            "a.b",
            "..",
            "a/b",
            "é",
            "a b",
            &"a".repeat(65),
        ] {
            assert!(!is_slug(refused), "{refused:?}");
        }
    }

    #[test]
    fn a_model_is_one_bounded_line_that_is_not_inherit() {
        assert!(is_model("provider/model-a"));
        assert!(is_model(&"m".repeat(512)));
        for refused in [
            "",
            "  ",
            " m",
            "m ",
            "m\nn",
            "m\rn",
            "m\0",
            "inherit",
            "Inherit",
            &"m".repeat(513),
        ] {
            assert!(!is_model(refused), "{refused:?}");
        }
    }

    #[test]
    fn a_bots_file_lists_each_bot_the_way_the_gui_read_it() {
        let scratch = Scratch::made("lists");
        let mut archived = bot("zeta");
        archived["retired"] = json!(900);
        let mut homeless = bot("mid");
        homeless.as_object_mut().unwrap().remove("home");
        let mut legacy = bot("old");
        legacy["conversations"] = json!(["conv-1"]);
        legacy["session"] = json!("conv-2");
        legacy["directory"] = json!("/projects/p");
        legacy["remembered"] = json!(7);
        legacy["quiet"] = json!(3);
        scratch.write_bots(&json!([
            archived,
            bot("Bad_Slug"),
            homeless,
            legacy,
            bot("alpha")
        ]));

        let listing = scratch.list();

        assert_eq!(slugs(&listing), ["zeta", "mid", "old", "alpha"]);
        assert_eq!(listing.rows[0].retired, 900.0);
        assert_eq!(
            listing.rows[1].home,
            scratch.data().join("bot-homes/mid").to_str().unwrap()
        );
        assert_eq!(
            listing.rows[2].conversations,
            vec![
                Conversation {
                    id: "conv-1".into(),
                    directory: "/projects/p".into()
                },
                Conversation {
                    id: "conv-2".into(),
                    directory: "/projects/p".into()
                },
            ]
        );
        assert_eq!(
            listing.dropped,
            vec![Dropped {
                index: 1,
                slug: Some("Bad_Slug".into()),
                reason: Reason::BadSlug
            }]
        );
        assert_eq!(listing.unreadable, None);
    }

    #[test]
    fn a_row_with_a_repairable_field_is_listed_repaired() {
        let scratch = Scratch::made("repairs");
        let mut row = bot("fix");
        row["avatar"] = json!("  ");
        row["model"] = json!("inherit");
        row["definition"] = json!("Not A Slug");
        row["archived"] = json!(-4);
        row["retired"] = json!("soon");
        let object = row.as_object_mut().unwrap();
        object.remove("created");
        object.remove("updated");
        scratch.write_bots(&json!([row]));

        let listing = scratch.list();

        let row = &listing.rows[0];
        assert_eq!(row.avatar, "fix");
        assert_eq!(row.model, None);
        assert_eq!(row.definition, None);
        assert_eq!(row.archived, 0);
        assert_eq!(row.retired, 0.0);
        assert_eq!(row.created, 1_000.0);
        assert_eq!(row.updated, 1_000.0);
        assert!(listing.dropped.is_empty());
    }

    #[test]
    fn a_home_in_the_windows_spelling_is_kept_and_a_relative_one_is_replaced() {
        let scratch = Scratch::made("spelling");
        let mut windows = bot("win");
        windows["home"] = json!("C:\\Users\\p\\bots\\win");
        let mut relative = bot("rel");
        relative["home"] = json!("bots/rel");
        scratch.write_bots(&json!([windows, relative]));

        let listing = scratch.list();

        assert_eq!(listing.rows[0].home, "C:\\Users\\p\\bots\\win");
        assert_eq!(
            listing.rows[1].home,
            scratch.data().join("bot-homes/rel").to_str().unwrap()
        );
    }

    #[test]
    fn every_entry_the_rules_drop_is_reported_with_its_reason() {
        let scratch = Scratch::made("drops");
        let with = |field: &str, value: Value| {
            let mut row = bot("x");
            row[field] = value;
            row
        };
        let mut named = bot("blank");
        named["name"] = json!(" \t");
        let mut one = bot("one");
        one["purpose"] = json!("has \u{0} inside");
        scratch.write_bots(&json!([
            "not an object",
            bot("dup"),
            bot("dup"),
            named,
            one,
            with("session", json!("a/b")),
            with("session", json!(7)),
            with("created", json!("yesterday")),
            with("created", Value::Null),
            with("updated", json!([1])),
            bot("kept"),
        ]));

        let listing = scratch.list();

        assert_eq!(slugs(&listing), ["dup", "kept"]);
        let reported: Vec<_> = listing
            .dropped
            .iter()
            .map(|each| (each.index, each.slug.as_deref(), each.reason))
            .collect();
        assert_eq!(
            reported,
            vec![
                (0, None, Reason::NotAnObject),
                (2, Some("dup"), Reason::RepeatedSlug),
                (3, Some("blank"), Reason::BlankNameOrPurpose),
                (4, Some("one"), Reason::BlankNameOrPurpose),
                (5, Some("x"), Reason::BadSession),
                (6, Some("x"), Reason::BadSession),
                (7, Some("x"), Reason::BadCreated),
                (8, Some("x"), Reason::BadCreated),
                (9, Some("x"), Reason::BadUpdated),
            ]
        );
    }

    #[test]
    fn rows_past_the_hundredth_are_reported_with_their_slugs() {
        let scratch = Scratch::made("ceiling-read");
        let mut entries: Vec<Value> = (0..100).map(|n| bot(&format!("b{n:03}"))).collect();
        entries.insert(10, bot("Bad_Slug"));
        entries.push(bot("extra-one"));
        entries.push(json!(5));
        entries.push(bot("Bad_Late"));
        scratch.write_bots(&Value::Array(entries));

        let listing = scratch.list();

        assert_eq!(listing.rows.len(), 100);
        assert_eq!(listing.rows[99].slug, "b099");
        let reported: Vec<_> = listing
            .dropped
            .iter()
            .map(|each| (each.index, each.slug.as_deref(), each.reason))
            .collect();
        assert_eq!(
            reported,
            vec![
                (10, Some("Bad_Slug"), Reason::BadSlug),
                (101, Some("extra-one"), Reason::PastCeiling),
                (102, None, Reason::PastCeiling),
                (103, Some("Bad_Late"), Reason::PastCeiling),
            ]
        );
    }

    #[test]
    fn a_missing_bots_file_gives_no_rows_and_makes_no_file() {
        let scratch = Scratch::new("missing");
        std::fs::create_dir_all(scratch.data()).unwrap();

        let listing = scratch.list();

        assert_eq!(listing, Listing::default());
        assert!(!scratch.home().exists());
    }

    #[test]
    fn a_file_that_does_not_parse_is_reported_and_never_overwritten() {
        for (name, text) in [
            ("truncated", "{\"bots\": [{\"slug\": \"a\""),
            ("empty", ""),
            ("not-bots", "{\"bots\": 4}"),
            ("a-list", "[]"),
        ] {
            let scratch = Scratch::made(&format!("unparsed-{name}"));
            std::fs::write(scratch.home().join("bots.json"), text).unwrap();

            let listing = scratch.list();
            let refused = replace_in(
                &scratch.home(),
                &scratch.data(),
                &[bot("a")],
                1.0,
                Duration::from_millis(50),
            )
            .unwrap_err();

            assert!(listing.rows.is_empty(), "{name}");
            assert_eq!(
                listing.unreadable.as_ref().map(|each| each.path.clone()),
                Some(scratch.home().join("bots.json")),
                "{name}"
            );
            assert!(
                matches!(refused, Refused::Unreadable(_)),
                "{name}: {refused}"
            );
            assert_eq!(scratch.bots_text().as_deref(), Some(text), "{name}");
        }
    }

    #[test]
    fn rows_are_written_in_the_byte_order_of_the_slug() {
        let scratch = Scratch::made("order");
        let given: Vec<Value> = ["b", "a2", "a-1", "10", "a"].map(bot).to_vec();

        let written = replace_in(&scratch.home(), &scratch.data(), &given, 1.0, LOCK_WAIT).unwrap();

        let order: Vec<_> = written.iter().map(|row| row.slug.as_str()).collect();
        assert_eq!(order, ["10", "a", "a-1", "a2", "b"]);
        let stored: Vec<_> = scratch
            .stored()
            .iter()
            .map(|entry| entry["slug"].as_str().unwrap().to_string())
            .collect();
        assert_eq!(stored, order);
    }

    #[test]
    fn a_written_row_reads_back_without_the_fields_the_row_no_longer_has() {
        let scratch = Scratch::made("roundtrip");
        let mut row = bot("keep");
        row["model"] = json!("provider/m");
        row["session"] = json!("s-1");
        row["conversations"] = json!([{"id": "s-1", "directory": "/p"}]);
        row["archived"] = json!(3);
        row["retired"] = json!(1_700_000_000_000_i64);
        row["remembered"] = json!(9);
        row["quiet"] = json!(2);
        row["extra"] = json!("unknown");

        replace_in(&scratch.home(), &scratch.data(), &[row], 1.0, LOCK_WAIT).unwrap();

        let stored = scratch.stored();
        let fields = stored[0].as_object().unwrap();
        assert!(!fields.contains_key("remembered"));
        assert!(!fields.contains_key("quiet"));
        assert!(!fields.contains_key("extra"));
        assert_eq!(fields["retired"], json!(1_700_000_000_000_i64));
        let listing = scratch.list();
        assert_eq!(listing.rows.len(), 1);
        assert_eq!(listing.rows[0].to_value(), stored[0]);
        assert_eq!(listing.rows[0].model.as_deref(), Some("provider/m"));
        assert_eq!(listing.rows[0].archived, 3);
    }

    #[test]
    fn a_last_home_round_trips_including_prompt_zero_and_an_id_that_is_not_a_conversation() {
        let scratch = Scratch::made("last-home-roundtrip");
        let mut row = bot("keep");
        row["conversations"] = json!([]);
        row["lastHome"] = json!({"id": "not-listed", "prompt": 0});

        let written = replace_in(&scratch.home(), &scratch.data(), &[row], 1.0, LOCK_WAIT).unwrap();

        let pair = json!({"id": "not-listed", "prompt": 0});
        assert_eq!(written[0].to_value()["lastHome"], pair);
        assert_eq!(scratch.stored()[0]["lastHome"], pair);
        assert!(
            written[0]
                .conversations
                .iter()
                .all(|each| each.id != "not-listed")
        );
    }

    #[test]
    fn a_last_home_that_is_not_a_pair_is_none_and_the_row_is_kept() {
        let cases = [
            ("absent", None),
            ("null", Some(json!(null))),
            ("not-an-object", Some(json!("nope"))),
            ("empty-id", Some(json!({"id": "", "prompt": 1}))),
            ("slash", Some(json!({"id": "a/b", "prompt": 1}))),
            (
                "null-character",
                Some(json!({"id": "a\u{0}b", "prompt": 1})),
            ),
            ("missing-prompt", Some(json!({"id": "conv"}))),
            ("string-prompt", Some(json!({"id": "conv", "prompt": "1"}))),
            ("negative", Some(json!({"id": "conv", "prompt": -1}))),
            ("fraction", Some(json!({"id": "conv", "prompt": 1.5}))),
        ];
        for (name, last_home) in cases {
            let scratch = Scratch::made(&format!("last-home-{name}"));
            let mut row = bot("keep");
            match &last_home {
                None => {
                    row.as_object_mut().unwrap().remove("lastHome");
                }
                Some(value) => row["lastHome"] = value.clone(),
            }
            scratch.write_bots(&json!([row.clone()]));

            let listing = scratch.list();

            assert_eq!(slugs(&listing), ["keep"], "{name}");
            assert!(listing.dropped.is_empty(), "{name}");
            assert_eq!(
                listing.rows[0].to_value()["lastHome"],
                Value::Null,
                "{name}"
            );
            replace_in(&scratch.home(), &scratch.data(), &[row], 1.0, LOCK_WAIT)
                .unwrap_or_else(|error| panic!("{name}: {error}"));
            assert_eq!(scratch.stored()[0]["lastHome"], Value::Null, "{name}");
        }
    }

    #[test]
    fn a_hundred_and_first_row_is_refused_and_every_row_is_kept() {
        let scratch = Scratch::made("ceiling-write");
        let mut hundred: Vec<Value> = (0..100).map(|n| bot(&format!("b{n:03}"))).collect();
        hundred[0]["retired"] = json!(5);

        replace_in(&scratch.home(), &scratch.data(), &hundred, 1.0, LOCK_WAIT).unwrap();
        let before = scratch.bots_text();
        hundred.push(bot("one-too-many"));
        let refused =
            replace_in(&scratch.home(), &scratch.data(), &hundred, 1.0, LOCK_WAIT).unwrap_err();

        assert!(matches!(refused, Refused::Ceiling), "{refused}");
        assert_eq!(scratch.bots_text(), before);
        assert_eq!(scratch.list().rows.len(), 100);
    }

    #[test]
    fn a_list_with_an_entry_the_rules_drop_writes_nothing() {
        let scratch = Scratch::made("refused-entry");
        for entries in [
            vec![bot("fine"), bot("Bad_Slug")],
            vec![bot("same"), bot("same")],
            vec![json!(null)],
        ] {
            let refused =
                replace_in(&scratch.home(), &scratch.data(), &entries, 1.0, LOCK_WAIT).unwrap_err();
            assert!(matches!(refused, Refused::Entry { .. }), "{refused}");
        }
        assert_eq!(scratch.bots_text(), None);
    }

    #[cfg(unix)]
    #[test]
    fn the_first_write_makes_a_private_directory_and_file() {
        use std::os::unix::fs::PermissionsExt;
        let scratch = Scratch::new("private");
        std::fs::create_dir_all(scratch.data()).unwrap();

        replace_in(
            &scratch.home(),
            &scratch.data(),
            &[bot("a")],
            1.0,
            LOCK_WAIT,
        )
        .unwrap();

        let mode = |path: PathBuf| std::fs::metadata(path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(scratch.home()), 0o700);
        assert_eq!(mode(scratch.home().join("bots.json")), 0o600);
        assert_eq!(mode(scratch.home().join("bots.json.lock")), 0o600);
    }

    #[test]
    fn a_write_that_waits_past_the_limit_for_the_lock_is_refused_naming_it() {
        let scratch = Scratch::made("held");
        scratch.write_bots(&json!([bot("old")]));
        let before = scratch.bots_text();
        let held = lock(&scratch.home(), Duration::from_secs(1)).unwrap();

        let refused = replace_in(
            &scratch.home(),
            &scratch.data(),
            &[bot("new")],
            1.0,
            Duration::from_millis(100),
        )
        .unwrap_err();
        drop(held);

        match refused {
            Refused::Locked(path) => assert_eq!(path, scratch.home().join("bots.json.lock")),
            other => panic!("not refused for the lock: {other}"),
        }
        assert_eq!(scratch.bots_text(), before);
        replace_in(
            &scratch.home(),
            &scratch.data(),
            &[bot("new")],
            1.0,
            Duration::from_millis(100),
        )
        .expect("the lock was released with the handle");
    }

    #[test]
    fn a_read_that_cannot_take_the_lock_for_the_move_is_not_reported_as_a_failed_save() {
        let scratch = Scratch::made("held-read");
        scratch.write_old(&json!({ "bots": [bot("old")] }).to_string());
        let held = lock(&scratch.home(), Duration::from_secs(1)).unwrap();

        let refused = move_with(
            &scratch.home(),
            &scratch.data(),
            Duration::from_millis(100),
            || {},
        )
        .unwrap_err();
        drop(held);

        let problem = refused.problem().expect("the lock file is named");
        assert_eq!(problem.path, scratch.home().join("bots.json.lock"));
        assert!(
            !problem.reason.contains("saved"),
            "a read was reported as a save: {}",
            problem.reason
        );
    }

    #[test]
    fn a_name_or_purpose_is_blank_exactly_when_javascript_trim_leaves_nothing() {
        let scratch = Scratch::made("blank-set");
        let blank_to_javascript: Vec<char> = [
            '\u{9}', '\u{a}', '\u{b}', '\u{c}', '\u{d}', '\u{20}', '\u{a0}', '\u{1680}',
            '\u{2028}', '\u{2029}', '\u{202f}', '\u{205f}', '\u{3000}', '\u{feff}',
        ]
        .into_iter()
        .chain('\u{2000}'..='\u{200a}')
        .collect();
        let mut rows: Vec<Value> = Vec::new();
        for (index, space) in blank_to_javascript.iter().enumerate() {
            let mut named = bot(&format!("name-{index}"));
            named["name"] = json!(format!("{space}{space}"));
            rows.push(named);
            let mut purposed = bot(&format!("purpose-{index}"));
            purposed["purpose"] = json!(format!("{space}"));
            rows.push(purposed);
        }
        let mut next_line_name = bot("next-line-name");
        next_line_name["name"] = json!("\u{85}");
        let mut next_line_purpose = bot("next-line-purpose");
        next_line_purpose["purpose"] = json!("\u{85}");
        rows.push(next_line_name);
        rows.push(next_line_purpose);
        scratch.write_bots(&Value::Array(rows));

        let listing = scratch.list();

        assert_eq!(slugs(&listing), ["next-line-name", "next-line-purpose"]);
        assert_eq!(listing.dropped.len(), blank_to_javascript.len() * 2);
        assert!(
            listing
                .dropped
                .iter()
                .all(|each| each.reason == Reason::BlankNameOrPurpose)
        );
        assert!(is_model("\u{85}"), "U+0085 is text to JavaScript");
        assert!(!is_model("\u{a0}"), "U+00A0 is blank to JavaScript");
        assert!(!is_model("a\u{feff}"), "U+FEFF at the edge is a space");
    }

    #[cfg(unix)]
    #[test]
    fn a_write_that_fails_before_the_rename_leaves_the_file_as_it_was() {
        use std::os::unix::fs::PermissionsExt;
        let scratch = Scratch::made("interrupted");
        replace_in(
            &scratch.home(),
            &scratch.data(),
            &[bot("old")],
            1.0,
            LOCK_WAIT,
        )
        .unwrap();
        let before = scratch.bots_text();
        let readonly = std::fs::Permissions::from_mode(0o500);
        std::fs::set_permissions(scratch.home(), readonly).unwrap();
        let probe = scratch.home().join("probe");
        if std::fs::write(&probe, "").is_ok() {
            std::fs::set_permissions(scratch.home(), std::fs::Permissions::from_mode(0o700))
                .unwrap();
            eprintln!("SKIPPED (permissions do not bind this user)");
            return;
        }

        let refused = replace_in(
            &scratch.home(),
            &scratch.data(),
            &[bot("new")],
            1.0,
            LOCK_WAIT,
        );
        std::fs::set_permissions(scratch.home(), std::fs::Permissions::from_mode(0o700)).unwrap();

        assert!(matches!(refused, Err(Refused::Io(_))), "{refused:?}");
        assert_eq!(scratch.bots_text(), before);
        let leftovers: Vec<_> = std::fs::read_dir(scratch.home())
            .unwrap()
            .flatten()
            .map(|entry| entry.file_name().to_string_lossy().to_string())
            .filter(|name| name.ends_with(".tmp"))
            .collect();
        assert!(leftovers.is_empty(), "{leftovers:?}");
    }

    fn old_forms() -> Vec<Value> {
        let mut bare = bot("bare");
        bare.as_object_mut().unwrap().remove("home");
        bare.as_object_mut().unwrap().remove("avatar");
        bare.as_object_mut().unwrap().remove("retired");
        bare["conversations"] = json!(["c-1"]);
        bare["session"] = json!("c-1");
        bare["directory"] = json!("/projects/old");
        bare["remembered"] = json!(12);
        bare["quiet"] = json!(1);
        bare["unknown"] = json!({"kept": [1, 2]});
        let mut entries = vec![bare, bot("Bad_Slug"), json!("junk"), bot("fine")];
        entries.extend((0..100).map(|n| bot(&format!("filler{n:03}"))));
        entries
    }

    #[test]
    fn the_rows_in_the_old_file_move_unchanged_and_the_old_file_is_untouched() {
        let scratch = Scratch::made("move");
        let entries = old_forms();
        let old = scratch.write_old(&json!({"layout": null, "bots": entries}).to_string());

        let listing = scratch.list();

        assert_eq!(scratch.stored(), entries);
        assert_eq!(
            std::fs::read(scratch.data().join("bravebot-ui.json")).unwrap(),
            old
        );
        assert_eq!(listing.rows.len(), 100);
        assert_eq!(listing.rows[0].slug, "bare");
        assert_eq!(listing.rows[0].avatar, "bare");
        assert_eq!(
            listing.rows[0].conversations,
            vec![Conversation {
                id: "c-1".into(),
                directory: "/projects/old".into()
            }]
        );
        let reasons: Vec<_> = listing.dropped.iter().map(|each| each.reason).collect();
        assert_eq!(
            reasons,
            vec![
                Reason::BadSlug,
                Reason::NotAnObject,
                Reason::PastCeiling,
                Reason::PastCeiling
            ]
        );
        assert_eq!(listing.dropped[2].slug.as_deref(), Some("filler098"));
    }

    /// The GUI keeps a summoned reply cut to 4000 UTF-16 units in the same file, and a cut inside a
    /// surrogate pair is written as an escape that JavaScript reads back and serde_json refuses.
    #[test]
    fn rows_move_when_another_key_of_the_old_file_holds_half_of_a_surrogate_pair() {
        let scratch = Scratch::made("move-half-pair");
        let entries = vec![bot("kept")];
        let old = scratch.write_old(&format!(
            r#"{{"summons": [{{"reply": "cut at \ud83d"}}], "bots": {}, "recents": ["\udc00"]}}"#,
            Value::Array(entries.clone())
        ));

        let listing = scratch.list();

        assert_eq!(slugs(&listing), ["kept"]);
        assert_eq!(listing.unreadable, None);
        assert!(!listing.old_rows_waiting);
        assert_eq!(scratch.stored(), entries);
        assert_eq!(
            std::fs::read(scratch.data().join("bravebot-ui.json")).unwrap(),
            old
        );
    }

    #[test]
    fn a_second_start_does_not_read_the_old_key_again() {
        let first = Scratch::made("move-first");
        let second = Scratch::made("move-second");
        let entries = old_forms();
        let old = json!({"bots": entries}).to_string();
        first.write_old(&old);
        second.write_old(&old);

        let by_a_read = first.list();
        assert_eq!(
            move_old_rows(&second.home(), &second.data()).unwrap(),
            Moved::Entries(entries.len())
        );
        let after_a_move = second.list();
        assert_eq!(first.stored(), second.stored());
        assert_eq!(slugs(&by_a_read), slugs(&after_a_move));
        assert_eq!(by_a_read.dropped, after_a_move.dropped);

        first.write_old(&json!({"bots": [bot("later")]}).to_string());
        assert_eq!(first.list(), by_a_read);
        assert_eq!(first.stored(), second.stored());
        assert_eq!(
            move_old_rows(&first.home(), &first.data()).unwrap(),
            Moved::Nothing
        );
    }

    #[test]
    fn an_existing_bots_file_is_not_moved_over() {
        let scratch = Scratch::made("move-exists");
        scratch.write_old(&json!({"bots": [bot("old")]}).to_string());
        scratch.write_bots(&json!([bot("new")]));

        assert_eq!(slugs(&scratch.list()), ["new"]);
    }

    #[test]
    fn a_move_that_waited_for_the_lock_finds_the_file_another_program_wrote() {
        let scratch = Scratch::made("move-race");
        scratch.write_old(&json!({"bots": [bot("old")]}).to_string());

        let moved = move_with(&scratch.home(), &scratch.data(), LOCK_WAIT, || {
            scratch.write_bots(&json!([bot("written-meanwhile")]));
        })
        .unwrap();

        assert_eq!(moved, Moved::Nothing);
        assert_eq!(slugs(&scratch.list()), ["written-meanwhile"]);
    }

    #[test]
    fn nothing_to_move_leaves_no_bots_file() {
        for (name, old) in [
            ("absent", None),
            ("no-key", Some("{\"layout\": null}")),
            ("empty", Some("{\"bots\": []}")),
            (
                "nested",
                Some("{\"layout\": {\"bots\": [{\"slug\": \"a\"}]}}"),
            ),
            ("an-array", Some("[{\"bots\": [{\"slug\": \"a\"}]}]")),
            ("a-string", Some("\"bots\"")),
        ] {
            let scratch = Scratch::new(&format!("move-none-{name}"));
            std::fs::create_dir_all(scratch.data()).unwrap();
            if let Some(old) = old {
                scratch.write_old(old);
            }

            let listing = scratch.list();

            assert_eq!(listing, Listing::default(), "{name}");
            assert!(!scratch.home().exists(), "{name}");
        }
    }

    #[test]
    fn an_old_file_that_cannot_be_converted_is_named_and_nothing_is_written() {
        for (name, text) in [
            ("truncated", "{\"bots\": [{"),
            ("an-object", "{\"bots\": {\"a\": 1}}"),
            ("null", "{\"bots\": null}"),
        ] {
            let scratch = Scratch::made(&format!("move-bad-{name}"));
            let old = scratch.write_old(text);

            let listing = scratch.list();
            let refused = replace_in(
                &scratch.home(),
                &scratch.data(),
                &[bot("a")],
                1.0,
                LOCK_WAIT,
            )
            .unwrap_err();

            assert!(listing.rows.is_empty(), "{name}");
            assert_eq!(
                listing.unreadable.map(|each| each.path),
                Some(scratch.data().join("bravebot-ui.json")),
                "{name}"
            );
            assert!(matches!(refused, Refused::OldFile(_)), "{name}: {refused}");
            assert_eq!(scratch.bots_text(), None, "{name}");
            assert_eq!(
                std::fs::read(scratch.data().join("bravebot-ui.json")).unwrap(),
                old
            );
        }
    }

    #[test]
    fn nothing_is_moved_where_nothing_may_be_written() {
        let scratch = Scratch::made("move-incognito");
        scratch.write_old(&json!({"bots": [bot("old")]}).to_string());

        let listing = list_in(&scratch.home(), false, &scratch.data(), 1.0);

        assert!(listing.rows.is_empty());
        assert_eq!(listing.unreadable, None);
        assert_eq!(scratch.bots_text(), None);
    }

    fn waiting(scratch: &Scratch) -> bool {
        scratch.list().old_rows_waiting
    }

    #[test]
    fn nothing_waits_when_a_bots_file_exists_whether_or_not_it_parses() {
        for (name, bots_file) in [
            ("parses", json!({"bots": [bot("kept")]}).to_string()),
            ("corrupt", "{\"bots\": [".to_string()),
        ] {
            let scratch = Scratch::made(&format!("waiting-exists-{name}"));
            scratch.write_old(&json!({"bots": [bot("old")]}).to_string());
            std::fs::write(scratch.home().join("bots.json"), bots_file).unwrap();

            assert!(!waiting(&scratch), "{name}");
        }
        let scratch = Scratch::made("waiting-corrupt-no-old");
        std::fs::write(scratch.home().join("bots.json"), "not json").unwrap();
        assert!(!waiting(&scratch), "corrupt with no old file");
    }

    #[test]
    fn nothing_waits_when_the_old_file_has_no_rows() {
        for (name, old) in [
            ("absent", None),
            ("no-key", Some("{\"layout\": null}")),
            ("empty", Some("{\"bots\": []}")),
        ] {
            let scratch = Scratch::made(&format!("waiting-none-{name}"));
            if let Some(old) = old {
                scratch.write_old(old);
            }

            assert!(!waiting(&scratch), "{name}");
        }
    }

    #[test]
    fn nothing_waits_once_the_rows_have_moved() {
        let scratch = Scratch::made("waiting-moved");
        scratch.write_old(&json!({"bots": [bot("old")]}).to_string());

        let listing = scratch.list();

        assert_eq!(slugs(&listing), ["old"]);
        assert!(!listing.old_rows_waiting);
    }

    #[test]
    fn rows_wait_when_the_lock_is_held_past_the_limit() {
        let scratch = Scratch::made("waiting-held");
        scratch.write_old(&json!({"bots": [bot("old")]}).to_string());
        let held = lock(&scratch.home(), Duration::from_secs(1)).unwrap();

        let listing = list_waiting(
            &scratch.home(),
            true,
            &scratch.data(),
            1.0,
            Duration::from_millis(100),
        );
        drop(held);

        assert!(listing.unreadable.is_some());
        assert!(listing.old_rows_waiting);
    }

    #[test]
    fn rows_wait_when_the_state_directory_cannot_be_made() {
        let scratch = Scratch::new("waiting-unwritable");
        scratch.write_old(&json!({"bots": [bot("old")]}).to_string());
        std::fs::write(scratch.home(), "a file where the directory belongs").unwrap();

        let listing = scratch.list();

        assert!(listing.unreadable.is_some());
        assert!(listing.old_rows_waiting);
    }

    #[test]
    fn rows_wait_where_nothing_may_be_written() {
        let scratch = Scratch::made("waiting-private");
        scratch.write_old(&json!({"bots": [bot("old")]}).to_string());

        let listing = list_in(&scratch.home(), false, &scratch.data(), 1.0);

        assert!(listing.old_rows_waiting);
        let without = Scratch::made("waiting-private-none");
        assert!(!list_in(&without.home(), false, &without.data(), 1.0).old_rows_waiting);
    }

    #[test]
    fn rows_wait_when_the_old_file_cannot_be_used() {
        for (name, text) in [
            ("truncated", Some("{\"bots\": [{")),
            ("an-object", Some("{\"bots\": {\"a\": 1}}")),
            ("null", Some("{\"bots\": null}")),
            ("a-directory", None),
        ] {
            let scratch = Scratch::made(&format!("waiting-bad-{name}"));
            match text {
                Some(text) => {
                    scratch.write_old(text);
                }
                None => std::fs::create_dir_all(scratch.data().join("bravebot-ui.json")).unwrap(),
            }

            assert!(waiting(&scratch), "{name}");
        }
    }

    #[test]
    fn a_machine_with_no_state_directory_decides_from_the_old_file_alone() {
        let scratch = Scratch::new("waiting-no-home");
        std::fs::create_dir_all(scratch.data()).unwrap();
        assert!(!old_rows_waiting(None, &scratch.data()));
        scratch.write_old("{\"bots\": []}");
        assert!(!old_rows_waiting(None, &scratch.data()));
        scratch.write_old(&json!({"bots": [bot("old")]}).to_string());
        assert!(old_rows_waiting(None, &scratch.data()));
        scratch.write_old("{\"bots\": ");
        assert!(old_rows_waiting(None, &scratch.data()));
    }
}
