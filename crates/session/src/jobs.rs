//! The roster of background sessions: one directory each under `~/.bravebot/jobs`.
//!
//! What is here is read by `bravebot sessions` for every session on the machine and drawn in a
//! terminal, so [`Job`] is a closed set of fields and every one of them is either something the
//! person typed or a fact about the process (BG-4). There is no field for a reply, a tool result or
//! a question, and nothing in this module takes one: a field that could hold "whatever is useful"
//! would be filled with whatever was nearest.
//!
//! # Whether a process is alive
//!
//! The process holds an exclusive `flock(2)` on the `live` file in its directory for as long as it
//! runs, and the kernel drops the lock when the process ends however it ends. A roster entry is
//! live exactly when something holds that lock, so a process that was killed, crashed, or whose
//! pid was since given to another program is read as it is: not running. A pid and a start time
//! compared against the process table would be a guess about the same thing.
//!
//! The state a process wrote is therefore only believed while it is live (BG-6).

use bravebot_i18n::t;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// The file inside a job's directory that holds the roster fields.
const STATE_FILE: &str = "state.json";

/// The file inside a job's directory whose lock says that the process is alive.
const LIVE_FILE: &str = "live";

/// The file the line that starts a session is left in for its process.
const FIRST_PROMPT_FILE: &str = "first-prompt";

/// The file the model and level a person typed for a session are kept in, beside its roster entry.
/// Read by every process that hosts the session and taken by none, so a session started again
/// under the same id is started under the same choice (BG-2).
const LAUNCH_CHOICE_FILE: &str = "launch-choice";

/// The most a launch-choice file may hold, in bytes. The file is read back from disk, where
/// anything running as this user could have written it, so a larger one is refused unread.
const LONGEST_LAUNCH_CHOICE: u64 = 4096;

/// The longest model name read from a launch-choice file, in bytes.
const LONGEST_CHOSEN_MODEL: usize = 512;

/// The file the secret that opens a connection to the process is kept in (BG-15).
const ATTACH_TOKEN_FILE: &str = "attach.token";

/// The file inside the roster's own directory whose lock says that a supervisor is running (BG-11).
///
/// Not an id, so no listing of the roster reads it as an entry.
const SUPERVISOR_FILE: &str = "supervisor.lock";

/// The file a stop leaves inside an entry's directory from before it signals the process until the
/// entry reads as stopped, so a supervisor that sees the process end knows a person ended it
/// (BG-12).
const STOPPING_FILE: &str = "stopping";

/// How many random bytes the secret is made of.
const ATTACH_TOKEN_BYTES: usize = 32;

/// The longest prompt kept in the roster, in characters.
///
/// A list shows a title cut from it, so the rest is never read; keeping a whole pasted file here
/// would make the roster a copy of whatever was pasted.
const LONGEST_PROMPT: usize = 400;

/// The longest id accepted as a directory name.
const LONGEST_ID: usize = 36;

/// How much of an id may be typed, when it is a prefix of one.
const SHORTEST_PREFIX: usize = 4;

/// The five states a background session is in (BG-6).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum State {
    /// A turn is running.
    Working,
    /// A prompt is held until a person attaches.
    NeedsInput,
    /// The process is alive and no turn is running.
    Idle,
    /// The process was stopped by a person or for idleness, and the record is intact.
    Stopped,
    /// The process ended while a turn was running or a prompt was held.
    Interrupted,
}

impl State {
    /// The word `--json` prints and the roster stores.
    pub fn word(self) -> &'static str {
        match self {
            Self::Working => "working",
            Self::NeedsInput => "needs-input",
            Self::Idle => "idle",
            Self::Stopped => "stopped",
            Self::Interrupted => "interrupted",
        }
    }
}

/// The kind of prompt a session holds, by a word from a fixed set (BG-5).
///
/// One variant for each kind of question a foreground session puts. It says what sort of thing is
/// being asked and nothing about what it is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Held {
    /// A change to a file.
    Write,
    /// A command to run.
    Run,
    /// Output a command left, or a file, to be read.
    Read,
    /// An address to fetch.
    Fetch,
    /// A tool server to start.
    Server,
    /// A file nobody vouched for.
    Vouch,
    /// The tools a server offers, or a call to one.
    Tools,
    /// A file to move.
    Move,
    /// A plan to run.
    Manifest,
    /// A question the planner asks, or the startup question.
    Question,
    /// A message the planner wants to send to another session.
    Message,
}

impl Held {
    /// The word `--json` prints and the roster stores.
    pub fn word(self) -> &'static str {
        match self {
            Self::Write => "write",
            Self::Run => "run",
            Self::Read => "read",
            Self::Fetch => "fetch",
            Self::Server => "server",
            Self::Vouch => "vouch",
            Self::Tools => "tools",
            Self::Move => "move",
            Self::Manifest => "manifest",
            Self::Question => "question",
            Self::Message => "message",
        }
    }

    /// The word the list, the sessions screen and the BG-6 lines say for this kind of prompt, from
    /// the message catalog. Both clients call this, so they say it in the same words (SCREEN-16).
    pub fn label(self) -> &'static str {
        match self {
            Self::Write => t!(sessions_held_write),
            Self::Run => t!(sessions_held_run),
            Self::Read => t!(sessions_held_read),
            Self::Fetch => t!(sessions_held_fetch),
            Self::Server => t!(sessions_held_server),
            Self::Vouch => t!(sessions_held_vouch),
            Self::Tools => t!(sessions_held_tools),
            Self::Move => t!(sessions_held_move),
            Self::Manifest => t!(sessions_held_manifest),
            Self::Question => t!(sessions_held_question),
            Self::Message => t!(sessions_held_message),
        }
    }
}

/// A launch-choice file that is there and cannot be read as a choice (BG-2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NotAChoice;

/// The model and reasoning level a person typed for one background session, before its prompt
/// (BG-2). `None` leaves the configured model or the stored level in force.
///
/// Read only from the person's command line. It is never filled from a tool result or from a session
/// record, which holds the model the service reported and can differ from the one asked for.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LaunchChoice {
    pub model: Option<String>,
    pub effort: Option<crate::store::Effort>,
}

/// The mode a background session runs in, for as long as its process runs (BG-8).
///
/// Bypass, auto and accepting runs are not variants: a background session cannot be in any of them,
/// so the roster has no way to say that one is (BG-7, AUTO-1, MODE-15).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Mode {
    Ask,
    AcceptEdits,
    Plan,
}

impl Mode {
    /// The mode a foreground session's mode becomes, or `None` where it cannot be carried over.
    pub fn of(mode: bravebot_agent::PermissionMode) -> Option<Self> {
        use bravebot_agent::PermissionMode;
        match mode {
            PermissionMode::Ask => Some(Self::Ask),
            PermissionMode::AcceptEdits => Some(Self::AcceptEdits),
            PermissionMode::Plan => Some(Self::Plan),
            PermissionMode::Bypass | PermissionMode::Auto | PermissionMode::AcceptRuns => None,
        }
    }

    /// The mode the session's turns run under.
    pub fn permission_mode(self) -> bravebot_agent::PermissionMode {
        use bravebot_agent::PermissionMode;
        match self {
            Self::Ask => PermissionMode::Ask,
            Self::AcceptEdits => PermissionMode::AcceptEdits,
            Self::Plan => PermissionMode::Plan,
        }
    }

    /// The mode a word names, the one [`Mode::word`] gives.
    pub fn named(word: &str) -> Option<Self> {
        [Self::Ask, Self::AcceptEdits, Self::Plan]
            .into_iter()
            .find(|mode| mode.word() == word)
    }

    /// The word `--json` prints and the roster stores.
    pub fn word(self) -> &'static str {
        match self {
            Self::Ask => "ask",
            Self::AcceptEdits => "accept-edits",
            Self::Plan => "plan",
        }
    }
}

/// One roster entry: exactly the fields BG-4 names.
///
/// A field is added only with the source it comes from stated beside it, and only if that source
/// is something the person typed or a fact about the process.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Job {
    /// The session's id, which is the directory's name.
    pub id: String,
    /// Where the session was started, from the process's own working directory.
    pub directory: String,
    /// The checkout the session works in, where it made one; from the checkout's own path.
    pub checkout: Option<String>,
    /// The session's name, cut from the first prompt the person typed.
    pub name: String,
    /// The last prompt the person typed, as typed and bounded in length.
    pub prompt: String,
    /// What the process last said about itself.
    pub state: State,
    /// The kind of prompt held, while `state` is [`State::NeedsInput`].
    pub held: Option<Held>,
    /// The process's own id.
    pub pid: u32,
    /// When the process started, in seconds since the epoch.
    pub started: u64,
    /// When the last turn ended, in seconds since the epoch.
    pub last_turn: Option<u64>,
    /// The mode the process runs in.
    pub mode: Mode,
}

impl Job {
    /// An entry for a process that is about to start.
    pub fn starting(id: String, directory: &Path, prompt: &str, mode: Mode) -> Self {
        Self {
            name: crate::sessions::title_from(prompt),
            prompt: bounded(prompt),
            id,
            directory: directory.display().to_string(),
            checkout: None,
            state: State::Idle,
            held: None,
            pid: std::process::id(),
            started: now(),
            last_turn: None,
            mode,
        }
    }

    /// Record the last prompt the person typed. A blank line is not a prompt and leaves it alone.
    pub fn typed(&mut self, prompt: &str) {
        if prompt.trim().is_empty() {
            return;
        }
        self.prompt = bounded(prompt);
    }

    /// Record what the process is doing now.
    pub fn is(&mut self, state: State, held: Option<Held>) {
        if self.state == State::Working && state != State::Working {
            self.last_turn = Some(now());
        }
        self.state = state;
        self.held = held.filter(|_| state == State::NeedsInput);
    }
}

/// A new id: a version 4 UUID, the same as a session's.
pub fn new_id() -> String {
    crate::sessions::new_id()
}

fn bounded(prompt: &str) -> String {
    prompt.chars().take(LONGEST_PROMPT).collect()
}

fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|since| since.as_secs())
        .unwrap_or(0)
}

/// Whether `id` can be a directory name here: the characters a UUID has and no others.
///
/// The id comes from a command line, and it names a directory, so a `..` or a separator in it
/// would name another one.
pub fn is_an_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= LONGEST_ID
        && id.chars().all(|c| c.is_ascii_hexdigit() || c == '-')
}

/// Whether `given` is the secret `wanted` (BG-15).
///
/// Every byte is looked at whatever the first difference is, so how long a refusal takes says
/// nothing about how much of a guess was right. An empty secret matches nothing.
pub fn is_the_attach_token(wanted: &str, given: &str) -> bool {
    let (wanted, given) = (wanted.as_bytes(), given.as_bytes());
    let mut differing = u8::from(wanted.len() != given.len() || wanted.is_empty());
    for (at, byte) in wanted.iter().enumerate() {
        differing |= byte ^ given.get(at).copied().unwrap_or(0);
    }
    differing == 0
}

/// An entry as it stands now: what the file says, and whether anything is running it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Seen {
    pub job: Job,
    pub live: bool,
}

impl Seen {
    /// The state as a fact about the process (BG-6).
    ///
    /// A process that is not running did not write `working` a moment ago in any sense that
    /// matters: the entry is read as `interrupted` if it was in the middle of something and
    /// `stopped` otherwise.
    pub fn state(&self) -> State {
        match (self.live, self.job.state) {
            (true, state) => state,
            (false, State::Working | State::NeedsInput | State::Interrupted) => State::Interrupted,
            (false, State::Idle | State::Stopped) => State::Stopped,
        }
    }

    /// The kind of prompt held, only while one is.
    pub fn held(&self) -> Option<Held> {
        self.job.held.filter(|_| self.state() == State::NeedsInput)
    }
}

/// What a supervisor is told about an entry: facts about its process, and nothing a person typed or
/// the session produced (BG-3).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Facts {
    /// What the process last said it was doing, whether or not it is alive to say it still.
    pub said: State,
    /// Where the process works.
    pub directory: String,
    /// Whether a process holds the lock now.
    pub live: bool,
}

/// Why an id did not name one entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Lookup {
    /// Nothing by that name.
    Missing,
    /// More than one begins with it.
    Ambiguous,
}

/// The lock a running process holds for as long as it runs. Dropping it, or the process ending,
/// releases it.
#[derive(Debug)]
pub struct Lease {
    _file: std::fs::File,
}

/// How long [`Roster::stop`] waits for a session to end before it is killed, for every client
/// that stops one (BG-11).
pub const STOP_GRACE: std::time::Duration = std::time::Duration::from_secs(5);

/// The roster directory.
#[derive(Debug, Clone)]
pub struct Roster {
    root: PathBuf,
}

/// Whether a background session is running under `id`, the id of a session record (BG-9).
pub fn is_running(id: &str) -> bool {
    Roster::readable()
        .and_then(|roster| roster.get(id))
        .is_some_and(|seen| seen.live)
}

/// The refusal for resuming a record a running background session holds, which names the session
/// and says how to join it (BG-9). The name is cut to `name_shown` characters, so that a surface
/// with little width keeps the id after it. Every surface that refuses uses this one sentence.
pub fn held_refusal(id: &str, name_shown: usize) -> String {
    let name = Roster::readable()
        .and_then(|roster| roster.get(id))
        .map(|seen| crate::search::clean(&seen.job.name, name_shown))
        .unwrap_or_default();
    let id: String = id.chars().take(HELD_ID_SHOWN).collect();
    t!(resume_held_by_background, name = name, id = id)
}

/// How much of a session id the refusal quotes, the same eight characters `attach` is given.
const HELD_ID_SHOWN: usize = 8;

impl Roster {
    /// The roster of the person running this, for reading. `None` where there is no home.
    pub fn readable() -> Option<Self> {
        bravebot_agent::home::directory().map(|home| Self::at(home.join("jobs")))
    }

    /// The roster for writing: `None` where there is no home, and in an incognito session, which
    /// leaves nothing behind (BG-1).
    pub fn writable() -> Option<Self> {
        bravebot_agent::home::writable().map(|home| Self::at(home.join("jobs")))
    }

    /// A roster kept at `root`.
    pub fn at(root: PathBuf) -> Self {
        Self { root }
    }

    fn directory_of(&self, id: &str) -> Option<PathBuf> {
        is_an_id(id).then(|| self.root.join(id))
    }

    /// Write the entry, readable only by this user, replacing the earlier one whole.
    ///
    /// Written to a file this call creates exclusively under a name of its own and renamed over
    /// the real one, so a reader sees the old entry or the new one and never half of either, and a
    /// link planted in the directory is never written through (STATE-1).
    pub fn publish(&self, job: &Job) -> std::io::Result<()> {
        let Some(directory) = self.directory_of(&job.id) else {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "not a session id",
            ));
        };
        bravebot_agent::home::create_directory(&directory)?;
        let text = serde_json::to_vec_pretty(job).map_err(std::io::Error::other)?;
        bravebot_agent::home::replace(&directory.join(STATE_FILE), text)
    }

    /// Take the lock that says the process for `id` is alive.
    ///
    /// `Ok(None)` where another process holds it: one entry has one process.
    pub fn claim(&self, id: &str) -> std::io::Result<Option<Lease>> {
        let Some(directory) = self.directory_of(id) else {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "not a session id",
            ));
        };
        bravebot_agent::home::create_directory(&directory)?;
        let file = bravebot_agent::home::append_to_file(&directory.join(LIVE_FILE))?;
        Ok(lock(&file, Hold::Exclusive).then_some(Lease { _file: file }))
    }

    /// Take the lock that says a supervisor is running for this account (BG-11).
    ///
    /// `Ok(None)` where another process holds it: there is one supervisor per account, and the
    /// kernel releases the lock however the supervisor ends.
    pub fn claim_supervisor(&self) -> std::io::Result<Option<Lease>> {
        bravebot_agent::home::create_directory(&self.root)?;
        let file = bravebot_agent::home::append_to_file(&self.root.join(SUPERVISOR_FILE))?;
        Ok(lock(&file, Hold::Exclusive).then_some(Lease { _file: file }))
    }

    /// Whether a supervisor holds the lock.
    pub fn has_supervisor(&self) -> bool {
        let Ok(file) = std::fs::File::open(self.root.join(SUPERVISOR_FILE)) else {
            return false;
        };
        !lock(&file, Hold::Shared)
    }

    /// The ids of the entries a process is running now.
    ///
    /// Reads no entry: a directory name and the lock inside it are all it looks at.
    pub fn live_ids(&self) -> Vec<String> {
        let Ok(entries) = std::fs::read_dir(&self.root) else {
            return Vec::new();
        };
        entries
            .flatten()
            .filter_map(|entry| entry.file_name().into_string().ok())
            .filter(|id| self.is_live(id))
            .collect()
    }

    /// Whether a person is stopping the process for `id`, or has just stopped it (BG-12).
    pub fn is_being_stopped(&self, id: &str) -> bool {
        self.directory_of(id)
            .is_some_and(|directory| directory.join(STOPPING_FILE).exists())
    }

    fn mark_stopping(&self, id: &str) -> std::io::Result<()> {
        let Some(directory) = self.directory_of(id) else {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "not a session id",
            ));
        };
        bravebot_agent::home::write_file(&directory.join(STOPPING_FILE), b"")
    }

    /// Forget that `id` was being stopped. A process that starts is not being stopped, so the
    /// process for `id` does this as it starts.
    pub fn clear_stopping(&self, id: &str) {
        if let Some(directory) = self.directory_of(id) {
            let _ = std::fs::remove_file(directory.join(STOPPING_FILE));
        }
    }

    /// Whether a process holds the lock for `id`.
    fn is_live(&self, id: &str) -> bool {
        let Some(directory) = self.directory_of(id) else {
            return false;
        };
        let Ok(file) = std::fs::File::open(directory.join(LIVE_FILE)) else {
            return false;
        };
        // Taken and let go at once. Only a holder of the exclusive lock stops this from getting it.
        !lock(&file, Hold::Shared)
    }

    /// One entry, or `None` where there is no readable one by that id.
    pub fn get(&self, id: &str) -> Option<Seen> {
        let directory = self.directory_of(id)?;
        let text = std::fs::read_to_string(directory.join(STATE_FILE)).ok()?;
        let job: Job = serde_json::from_str(&text).ok()?;
        // The directory's name is the id. A file that says another one is not this entry.
        (job.id == id).then(|| Seen {
            live: self.is_live(id),
            job,
        })
    }

    /// The facts of one entry, or `None` where there is no readable one by that id.
    ///
    /// Reads the state and the directory out of the entry's file and the lock beside it. The name
    /// and the prompt in the same file are skipped over by the parser and never held (BG-3).
    pub fn facts(&self, id: &str) -> Option<Facts> {
        #[derive(Deserialize)]
        struct Fields {
            id: String,
            directory: String,
            state: State,
        }
        let text = std::fs::read_to_string(self.directory_of(id)?.join(STATE_FILE)).ok()?;
        let fields: Fields = serde_json::from_str(&text).ok()?;
        (fields.id == id).then(|| Facts {
            said: fields.state,
            directory: fields.directory,
            live: self.is_live(id),
        })
    }

    /// Every readable entry, the most recently used first.
    pub fn list(&self) -> Vec<Seen> {
        let Ok(entries) = std::fs::read_dir(&self.root) else {
            return Vec::new();
        };
        let mut seen: Vec<Seen> = entries
            .flatten()
            .filter_map(|entry| self.get(entry.file_name().to_str()?))
            .collect();
        seen.sort_by(|a, b| {
            let latest = |s: &Seen| s.job.last_turn.unwrap_or(s.job.started);
            latest(b)
                .cmp(&latest(a))
                .then_with(|| a.job.id.cmp(&b.job.id))
        });
        seen
    }

    /// The ids of the running sessions started in `here`, in order of id (BG-20).
    ///
    /// Made from [`Roster::facts`] alone, so no name and no prompt has a say in the answer. Both
    /// paths are resolved on the file system at lookup, so two spellings of one directory match. A
    /// stored path that is relative or no longer resolves matches nothing.
    ///
    /// An entry holds its directory as text, so bytes that were not text are stored as U+FFFD and
    /// the stored path can spell another directory. A stored path holding that character matches
    /// nothing.
    pub fn live_in(&self, here: &Path) -> Vec<String> {
        let (Ok(here), Ok(entries)) = (here.canonicalize(), std::fs::read_dir(&self.root)) else {
            return Vec::new();
        };
        let mut ids: Vec<String> = entries
            .flatten()
            .filter_map(|entry| {
                let id = entry.file_name().into_string().ok()?;
                let facts = self.facts(&id)?;
                let there = Path::new(&facts.directory);
                (facts.live
                    && !facts.directory.contains(char::REPLACEMENT_CHARACTER)
                    && there.is_absolute()
                    && there.canonicalize().is_ok_and(|there| there == here))
                .then_some(id)
            })
            .collect();
        ids.sort_unstable();
        ids
    }

    /// The entry named by `typed`, which is an id or the start of exactly one.
    pub fn find(&self, typed: &str) -> Result<Seen, Lookup> {
        if let Some(found) = self.get(typed) {
            return Ok(found);
        }
        if typed.len() < SHORTEST_PREFIX || !is_an_id(typed) {
            return Err(Lookup::Missing);
        }
        let mut matching = self
            .list()
            .into_iter()
            .filter(|seen| seen.job.id.starts_with(typed));
        match (matching.next(), matching.next()) {
            (Some(only), None) => Ok(only),
            (None, _) => Err(Lookup::Missing),
            (Some(_), Some(_)) => Err(Lookup::Ambiguous),
        }
    }

    /// Leave the line a person typed for the process that is about to start, where only they can
    /// read it (BG-2).
    ///
    /// A process begins only if this was left for it: the start of a session is something a
    /// terminal did, and not something any program that can run the same command can do.
    pub fn leave_first_prompt(&self, id: &str, prompt: &str) -> std::io::Result<()> {
        let Some(directory) = self.directory_of(id) else {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "not a session id",
            ));
        };
        bravebot_agent::home::create_directory(&directory)?;
        bravebot_agent::home::create_new_file(&directory.join(FIRST_PROMPT_FILE), prompt.as_bytes())
    }

    /// The line left for `id`, taken: it is read once and the file is gone.
    pub fn take_first_prompt(&self, id: &str) -> Option<String> {
        let path = self.directory_of(id)?.join(FIRST_PROMPT_FILE);
        let text = std::fs::read_to_string(&path).ok()?;
        std::fs::remove_file(&path).ok()?;
        Some(text)
    }

    /// Keep `choice` for `id`'s processes to read (BG-2), readable only by this user.
    ///
    /// Replaces a file already there, since the file is read and never taken: the new text is
    /// written to a temporary file readable only by this user and renamed over the old name, so a
    /// replacement that fails leaves the earlier choice as it was and a reader never sees half of
    /// one. A choice that names nothing leaves no file, so a session with none reads as one with
    /// none.
    ///
    /// Where the write fails, the file and the session directory this call made are removed, so a
    /// start that ends for it leaves nothing behind. A directory or file that was there before the
    /// call is not touched.
    pub fn leave_launch_choice(&self, id: &str, choice: &LaunchChoice) -> std::io::Result<()> {
        self.leave_launch_choice_through(id, choice, |file, text| {
            bravebot_agent::home::replace(file, text)
        })
    }

    /// [`Roster::leave_launch_choice`], writing the file with `write`.
    fn leave_launch_choice_through(
        &self,
        id: &str,
        choice: &LaunchChoice,
        write: impl FnOnce(&Path, &[u8]) -> std::io::Result<()>,
    ) -> std::io::Result<()> {
        let Some(directory) = self.directory_of(id) else {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "not a session id",
            ));
        };
        if *choice == LaunchChoice::default() {
            return Ok(());
        }
        let mut written = serde_json::Map::new();
        if let Some(model) = &choice.model {
            written.insert("model".into(), model.clone().into());
        }
        if let Some(effort) = choice.effort {
            written.insert("effort".into(), effort.as_str().into());
        }
        let file = directory.join(LAUNCH_CHOICE_FILE);
        let made_directory = std::fs::symlink_metadata(&directory).is_err();
        let had_file = std::fs::symlink_metadata(&file).is_ok();
        bravebot_agent::home::create_directory(&directory)?;
        let left = write(
            &file,
            serde_json::Value::Object(written).to_string().as_bytes(),
        );
        if left.is_err() {
            // Best effort: the failure to report is the write's. The directory is removed only
            // where it is empty, which it is once the file this call made is gone.
            if !had_file {
                std::fs::remove_file(&file).unwrap_or_default();
            }
            if made_directory {
                std::fs::remove_dir(&directory).unwrap_or_default();
            }
        }
        left
    }

    /// The choice kept for `id`, read again and checked as the typed words are. Nothing is taken:
    /// the file stays for the next process that hosts the session.
    ///
    /// `Ok` with the default where no file was left. `Err` where one is there and is unreadable,
    /// larger than [`LONGEST_LAUNCH_CHOICE`], not an object of the two fields, or names a model or
    /// level that is not valid, so a start never runs under a choice other than the one typed.
    pub fn launch_choice(&self, id: &str) -> Result<LaunchChoice, NotAChoice> {
        use std::io::Read;
        let Some(directory) = self.directory_of(id) else {
            return Err(NotAChoice);
        };
        let file = match std::fs::File::open(directory.join(LAUNCH_CHOICE_FILE)) {
            Ok(file) => file,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                return Ok(LaunchChoice::default());
            }
            Err(_) => return Err(NotAChoice),
        };
        let mut text = String::new();
        file.take(LONGEST_LAUNCH_CHOICE + 1)
            .read_to_string(&mut text)
            .map_err(|_| NotAChoice)?;
        if text.len() as u64 > LONGEST_LAUNCH_CHOICE {
            return Err(NotAChoice);
        }
        let serde_json::Value::Object(read) =
            serde_json::from_str(&text).map_err(|_| NotAChoice)?
        else {
            return Err(NotAChoice);
        };
        let mut choice = LaunchChoice::default();
        for (key, value) in &read {
            let serde_json::Value::String(word) = value else {
                return Err(NotAChoice);
            };
            match key.as_str() {
                "model" => {
                    let name = word.trim();
                    if name.is_empty()
                        || name.len() > LONGEST_CHOSEN_MODEL
                        || name.chars().any(char::is_control)
                    {
                        return Err(NotAChoice);
                    }
                    choice.model = Some(name.to_string());
                }
                "effort" => {
                    choice.effort = Some(crate::store::Effort::named(word).ok_or(NotAChoice)?);
                }
                _ => return Err(NotAChoice),
            }
        }
        Ok(choice)
    }

    /// Remove the choice kept for `id`, for a start that never came up.
    pub fn forget_launch_choice(&self, id: &str) {
        if let Some(directory) = self.directory_of(id) {
            #[expect(
                clippy::let_underscore_must_use,
                reason = "a file already gone is the state this wants"
            )]
            let _ = std::fs::remove_file(directory.join(LAUNCH_CHOICE_FILE));
        }
    }

    /// The socket a running process listens on.
    pub fn socket_of(&self, id: &str) -> Option<PathBuf> {
        self.directory_of(id)
            .map(|directory| directory.join("attach.sock"))
    }

    /// Make a new secret for the socket of `id`, keep it where only this user can read it, and
    /// return it (BG-15).
    ///
    /// Made before the socket is bound, so there is never a socket that anything may talk to
    /// without it. A secret left by an earlier process is replaced, not reused.
    pub fn issue_attach_token(&self, id: &str) -> std::io::Result<String> {
        use rand::RngCore;
        let Some(directory) = self.directory_of(id) else {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "not a session id",
            ));
        };
        bravebot_agent::home::create_directory(&directory)?;
        let mut bytes = [0u8; ATTACH_TOKEN_BYTES];
        rand::rngs::OsRng.fill_bytes(&mut bytes);
        let token: String = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
        bravebot_agent::home::write_file(&directory.join(ATTACH_TOKEN_FILE), token.as_bytes())?;
        Ok(token)
    }

    /// The secret of `id`'s process, or `None` where it has none.
    pub fn attach_token(&self, id: &str) -> Option<String> {
        let text = std::fs::read_to_string(self.directory_of(id)?.join(ATTACH_TOKEN_FILE)).ok()?;
        Some(text.trim().to_string())
    }

    /// Remove the secret of `id`, once its process has no socket left to guard.
    pub fn withdraw_attach_token(&self, id: &str) {
        if let Some(directory) = self.directory_of(id) {
            let _ = std::fs::remove_file(directory.join(ATTACH_TOKEN_FILE));
        }
    }

    /// Stop the process for `id` and record that it was stopped (BG-11).
    ///
    /// The process group is sent the terminate signal, which takes the programs a turn started
    /// that are in it, and then the kill signal if the lock has not been released after `grace`.
    /// A stage of `run` leads a process group of its own and is not in it (RUN-11). The
    /// entry is rewritten as stopped only once nothing holds the lock, so a process cannot write
    /// over it on its way out.
    ///
    /// The entry is marked as being stopped before the process is signalled and the mark is
    /// removed after the entry reads as stopped. At every moment between, either the mark is
    /// there or the entry says stopped, which is all a supervisor needs to tell this end from a
    /// crash (BG-12).
    pub fn stop(&self, id: &str, grace: std::time::Duration) -> std::io::Result<Stopped> {
        let Some(seen) = self.get(id) else {
            return Ok(Stopped::Missing);
        };
        if seen.live {
            self.mark_stopping(id)?;
            match self.end_process(id, seen.job.pid, grace) {
                Ok(true) => {}
                Ok(false) => {
                    self.clear_stopping(id);
                    return Ok(Stopped::Missing);
                }
                Err(err) => {
                    self.clear_stopping(id);
                    return Err(err);
                }
            }
        }
        let mut job = seen.job;
        job.state = State::Stopped;
        job.held = None;
        // Kept when the entry could not be written: it still says what the process last said, and
        // without the mark a supervisor would start again the session that was just stopped. The
        // next process for `id` removes it as it starts.
        self.publish(&job)?;
        self.clear_stopping(id);
        Ok(match seen.live {
            true => Stopped::Stopped,
            false => Stopped::AlreadyNotRunning,
        })
    }

    /// Remove the roster entry for `id`, for a session that is not running (BG-18).
    ///
    /// What decides is whether a process holds the entry's lock, the same fact [`Seen::state`]
    /// reads `stopped` and `interrupted` from (BG-6): either way nothing is running, so removal is
    /// not kept to the word `stopped` alone. A running session is refused and nothing of it is
    /// touched, so the person stopping it is a decision `bravebot sessions stop` makes and this
    /// call never does by removing a directory a live process still writes to.
    ///
    /// Checking `seen.live` and then removing the directory would leave a gap between the two in
    /// which a reply, an attach, or a supervisor restarting a dead entry could claim the lock and
    /// start writing to a directory this call is about to delete out from under it. [`Self::claim`]
    /// is taken instead, after the entry is found to exist, and held until `remove_dir_all` has
    /// returned: a process that was about to start finds the lock already gone with it and fails to
    /// claim it, rather than running in a directory that no longer exists.
    ///
    /// The record a session resumes from is kept where `sessions.md` describes it and not in the
    /// roster (BG-4), so removing the entry never touches it: `--resume` goes on finding and
    /// reading what it did before. An id that never named an entry, and one this call just
    /// removed, both read `Missing`.
    pub fn remove(&self, id: &str) -> std::io::Result<Removed> {
        if self.get(id).is_none() {
            return Ok(Removed::Missing);
        }
        let Some(directory) = self.directory_of(id) else {
            return Ok(Removed::Missing);
        };
        let Some(lease) = self.claim(id)? else {
            return Ok(Removed::Running);
        };
        std::fs::remove_dir_all(&directory)?;
        drop(lease);
        Ok(Removed::Removed)
    }

    /// Signal the process group `pid` leads and wait for the lock of `id` to be released.
    /// `false` where `pid` names no group.
    fn end_process(&self, id: &str, pid: u32, grace: std::time::Duration) -> std::io::Result<bool> {
        // The group is led by the process itself: it makes one of its own on starting.
        if !end_group(pid, false) {
            return Ok(false);
        }
        let deadline = std::time::Instant::now() + grace;
        while self.is_live(id) {
            if std::time::Instant::now() >= deadline {
                end_group(pid, true);
                std::thread::sleep(std::time::Duration::from_millis(50));
                if self.is_live(id) {
                    return Err(std::io::ErrorKind::TimedOut.into());
                }
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        Ok(true)
    }
}

/// Whether a session whose working directory is `directory` was started in `under` or beneath it
/// (BG-5).
///
/// The comparison is by path component, so `/work/app-two` is not under `/work/app`, and it is
/// lexical: nothing is read from disk, so the answer depends on the two paths as written and not
/// on the files they name.
#[must_use]
pub fn is_under(directory: &str, under: &Path) -> bool {
    Path::new(directory).starts_with(under)
}

/// The entries that were started in `under` or beneath it, in the order given (BG-5).
#[must_use]
pub fn only_under(seen: Vec<Seen>, under: &Path) -> Vec<Seen> {
    seen.into_iter()
        .filter(|seen| is_under(&seen.job.directory, under))
        .collect()
}

/// The roster fields of each entry, as JSON, with the state as it stands now rather than as the
/// file last said it (BG-5).
pub fn as_json(seen: &[Seen]) -> String {
    let jobs: Vec<Job> = seen
        .iter()
        .map(|seen| Job {
            state: seen.state(),
            held: seen.held(),
            ..seen.job.clone()
        })
        .collect();
    serde_json::to_string_pretty(&jobs).unwrap_or_else(|_| "[]".to_string())
}

/// What stopping an entry did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stopped {
    /// There was no such entry.
    Missing,
    /// The process was running and is not.
    Stopped,
    /// Nothing was running; the entry reads as stopped.
    AlreadyNotRunning,
}

/// What removing an entry did (BG-18).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Removed {
    /// There was no such entry.
    Missing,
    /// The session is running; nothing was removed.
    Running,
    /// The directory is gone.
    Removed,
}

/// Make this process the leader of a session and process group of its own, with no terminal.
///
/// What lets it outlive the terminal it was started from, and what lets [`Roster::stop`] reach
/// what it started with one signal. A stage of `run` is not among that, since it leads a session
/// and process group of its own with no terminal (RUN-11).
pub fn leave_the_terminal() {
    #[cfg(unix)]
    let _ = rustix::process::setsid();
}

/// How a lock on a `live` file is taken. Neither waits.
#[derive(Clone, Copy)]
enum Hold {
    Exclusive,
    Shared,
}

/// Send the terminate signal, or the kill signal, to the process group `pid` leads. `false`
/// where `pid` names no group.
#[cfg(unix)]
pub fn end_group(pid: u32, hard: bool) -> bool {
    let Some(group) = i32::try_from(pid)
        .ok()
        .and_then(rustix::process::Pid::from_raw)
    else {
        return false;
    };
    let signal = match hard {
        true => rustix::process::Signal::KILL,
        false => rustix::process::Signal::TERM,
    };
    let _ = rustix::process::kill_process_group(group, signal);
    true
}

/// Background sessions are not kept where the channel to one cannot be restricted to the person
/// (BG-1), so there is no process here to end.
#[cfg(not(unix))]
pub fn end_group(_pid: u32, _hard: bool) -> bool {
    false
}

#[cfg(unix)]
fn lock(file: &std::fs::File, hold: Hold) -> bool {
    use rustix::fs::FlockOperation::{NonBlockingLockExclusive, NonBlockingLockShared};
    let operation = match hold {
        Hold::Exclusive => NonBlockingLockExclusive,
        Hold::Shared => NonBlockingLockShared,
    };
    loop {
        match rustix::fs::flock(file, operation) {
            Ok(()) => return true,
            Err(rustix::io::Errno::INTR) => {}
            Err(_) => return false,
        }
    }
}

/// Nothing holds a lock here, because nothing runs here: every entry reads as live, and none can
/// be written because starting a session is refused (`bg-unsupported`).
#[cfg(not(unix))]
fn lock(_file: &std::fs::File, hold: Hold) -> bool {
    matches!(hold, Hold::Exclusive)
}

/// What [`refusal`] reads about a foreground session that is to be handed to a background one
/// (BG-2).
#[derive(Debug, Clone, Copy)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "each is a separate fact a refusal reads, and none is a state of another"
)]
pub struct Handing {
    /// The mode the session's next turn runs in.
    pub permission_mode: bravebot_agent::PermissionMode,
    /// The sandbox mode the session's next turn runs its programs under.
    pub sandbox: bravebot_sandbox::SandboxMode,
    /// The sandbox mode the settings choose, which the background process runs in (SANDBOX-22).
    pub settled: bravebot_sandbox::SandboxMode,
    /// Whether a turn, a compaction, or a question beside the work is running. A front end that
    /// waits for these before it decides passes `false`.
    pub busy: bool,
    /// Whether a loop, a goal or a watch is running, none of which the background session has.
    pub keeps_running: bool,
    /// Whether the session has a record on disk a background session can resume.
    pub recorded: bool,
    /// Whether this process leaves nothing behind (BG-1).
    pub incognito: bool,
}

/// Why a foreground session may not be handed to a background one. Each front end says it in its
/// own words.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    /// Background sessions do not run on this system (BG-1).
    Unsupported,
    /// The session is in auto, and nobody would see what auto decided (BG-8).
    Auto,
    /// The session bypasses permissions (BG-8).
    Bypass,
    /// The session accepts runs, and nobody would see the lines it ran unasked (BG-8, MODE-15).
    AcceptRuns,
    /// The session's sandbox mode is not the one the settings choose, which the background process
    /// would run in instead.
    SandboxMoved {
        mode: bravebot_sandbox::SandboxMode,
        settled: bravebot_sandbox::SandboxMode,
    },
    /// Something is running in the session.
    Busy,
    /// A loop, a goal or a watch would be dropped.
    KeepsRunning,
    /// The process is incognito and keeps no record.
    Incognito,
    /// No record has been written yet.
    NothingRecorded,
}

impl Refusal {
    /// Whether this refusal comes before a front end's own checks that follow the mode, such as the
    /// terminal's refusal for a command-line option the background process would lose. Those are
    /// said in [`refusal`]'s order only where this is false.
    pub fn precedes_the_options(self) -> bool {
        matches!(
            self,
            Self::Unsupported | Self::Auto | Self::Bypass | Self::AcceptRuns
        )
    }
}

/// The mode a foreground session goes on in once handed to a background one, or why it may not be
/// (BG-2, BG-8).
///
/// The one decision both front ends make, in one order, so a session that fails several is told
/// the same first reason by each.
pub fn refusal(handing: &Handing) -> Result<Mode, Refusal> {
    use bravebot_agent::PermissionMode;
    if !cfg!(unix) {
        return Err(Refusal::Unsupported);
    }
    let Some(mode) = Mode::of(handing.permission_mode) else {
        return Err(match handing.permission_mode {
            PermissionMode::Auto => Refusal::Auto,
            PermissionMode::AcceptRuns => Refusal::AcceptRuns,
            _ => Refusal::Bypass,
        });
    };
    if handing.sandbox != handing.settled {
        return Err(Refusal::SandboxMoved {
            mode: handing.sandbox,
            settled: handing.settled,
        });
    }
    if handing.busy {
        return Err(Refusal::Busy);
    }
    if handing.keeps_running {
        return Err(Refusal::KeepsRunning);
    }
    if handing.incognito {
        return Err(Refusal::Incognito);
    }
    if !handing.recorded {
        return Err(Refusal::NothingRecorded);
    }
    Ok(mode)
}

/// Why [`start_host`] started no background session. Each front end says it in its own words.
#[derive(Debug)]
pub enum StartError {
    /// The line the session starts with could not be left for it, or the program could not be
    /// started.
    Spawn(std::io::Error),
    /// The program started but did not come up and listen in time.
    NotStarted,
    /// Background sessions are not kept on this platform (BG-1).
    Unsupported,
}

/// Start the background process for `id`, which is `program` run as the hidden `__bg-host`, and
/// wait until it is live and listening (BG-2).
///
/// `first` is the line the process starts with, left where only it can take it; an empty one
/// starts the session idle. A session started again runs in the directory it worked in, since its
/// record is found from there. The process runs in `mode` for as long as it runs (BG-8). Once it is
/// live a supervisor is made sure of (BG-11). The line is taken back on every failure.
#[cfg(unix)]
pub fn start_host(
    program: &bravebot_sandbox::programs::Resolved,
    roster: &Roster,
    id: &str,
    first: &str,
    directory: Option<&Path>,
    mode: Mode,
) -> Result<(), StartError> {
    use std::process::Stdio;
    use std::time::{Duration, Instant};

    roster
        .leave_first_prompt(id, first)
        .map_err(StartError::Spawn)?;
    // The socket of the process that ended, which would otherwise be taken for the new one's. A
    // live process's socket is its own, and another terminal may have started it a moment ago.
    if !roster.get(id).is_some_and(|seen| seen.live)
        && let Some(socket) = roster.socket_of(id)
    {
        #[expect(
            clippy::let_underscore_must_use,
            reason = "a socket already gone is the state this wants"
        )]
        let _ = std::fs::remove_file(socket);
    }
    let mut command = host_command(program, id, directory, mode);
    command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    // Under the spawn gate, because the desktop bridge starts this too, and there a program started
    // beside a control channel being made would hold both its ends (RPCVIEW-8).
    if let Err(err) = bravebot_sandbox::process::starting_a_program(|| command.spawn()) {
        let _ = roster.take_first_prompt(id);
        return Err(StartError::Spawn(err));
    }
    let until = Instant::now() + Duration::from_secs(10);
    while Instant::now() < until {
        if roster.get(id).is_some_and(|seen| seen.live)
            && roster.socket_of(id).is_some_and(|s| s.exists())
        {
            ensure_supervisor(roster, program);
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    let _ = roster.take_first_prompt(id);
    Err(StartError::NotStarted)
}

#[cfg(not(unix))]
pub fn start_host(
    _program: &bravebot_sandbox::programs::Resolved,
    _roster: &Roster,
    _id: &str,
    _first: &str,
    _directory: Option<&Path>,
    _mode: Mode,
) -> Result<(), StartError> {
    Err(StartError::Unsupported)
}

/// Make sure a supervisor is running, so the process just started is started again if it ends
/// between turns (BG-11, BG-12).
///
/// Done once the process is alive, not before. A supervisor that is about to end lets go of its lock
/// and then looks at the roster once more, so a process alive by the time this looks at the lock is
/// one it finds; a lock this finds free belongs to no supervisor and a new one is started. That
/// order is what leaves no moment in which a live process has neither.
///
/// The session is running whatever becomes of this, so it is not undone when the supervisor cannot
/// be started.
#[cfg(unix)]
fn ensure_supervisor(roster: &Roster, program: &bravebot_sandbox::programs::Resolved) {
    use std::process::Stdio;
    use std::time::{Duration, Instant};

    if roster.has_supervisor() {
        return;
    }
    let mut command = supervisor_command(program);
    command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    let Ok(mut supervisor) = bravebot_sandbox::process::starting_a_program(|| command.spawn())
    else {
        return;
    };
    // Until it holds its lock, so that the next start finds it rather than starting another, or
    // until it has ended: it does when nothing is alive for it to watch.
    let until = Instant::now() + Duration::from_secs(5);
    while Instant::now() < until && !roster.has_supervisor() {
        if !matches!(supervisor.try_wait(), Ok(None)) {
            return;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// The command that runs the supervisor: the hidden `__bg-supervisor`, from a directory that no
/// terminal holds open.
#[cfg(unix)]
pub fn supervisor_command(program: &bravebot_sandbox::programs::Resolved) -> std::process::Command {
    let mut command = bravebot_sandbox::programs::start(
        program,
        bravebot_sandbox::programs::Inherits::All,
        bravebot_sandbox::programs::SearchPath::Inherited,
        // This program started again for the person; it keeps the environment they set (SANDBOX-30).
        bravebot_sandbox::programs::CodeSelectors::Kept,
    );
    command.arg("__bg-supervisor").current_dir("/");
    command
}

/// The command that runs the process for `id`: the hidden `__bg-host` with the mode word it runs in.
#[cfg(unix)]
pub fn host_command(
    program: &bravebot_sandbox::programs::Resolved,
    id: &str,
    directory: Option<&Path>,
    mode: Mode,
) -> std::process::Command {
    let mut command = bravebot_sandbox::programs::start(
        program,
        bravebot_sandbox::programs::Inherits::All,
        bravebot_sandbox::programs::SearchPath::Inherited,
        // This program started again for the person; it keeps the environment they set (SANDBOX-30).
        bravebot_sandbox::programs::CodeSelectors::Kept,
    );
    command.arg("__bg-host").arg(id).arg(mode.word());
    if let Some(directory) = directory {
        command.current_dir(directory);
    }
    command
}

#[cfg(test)]
mod tests {
    use super::*;

    /// BG-5: a directory is under another by path component and not by the start of its name, a
    /// directory is under itself, and a trailing slash is the same directory.
    #[test]
    fn a_directory_is_under_another_by_component_and_not_by_the_start_of_its_name() {
        let app = Path::new("/work/app");
        assert!(is_under("/work/app", app));
        assert!(is_under("/work/app/sub/deeper", app));
        assert!(is_under("/work/app/", app));
        assert!(is_under("/work/app", Path::new("/work/app/")));
        assert!(!is_under("/work/app-two", app));
        assert!(!is_under("/work/ap", app));
        assert!(!is_under("/work", app));
        assert!(!is_under("work/app", app));
    }

    const EVERY_HELD: [Held; 11] = [
        Held::Write,
        Held::Run,
        Held::Read,
        Held::Fetch,
        Held::Server,
        Held::Vouch,
        Held::Tools,
        Held::Move,
        Held::Manifest,
        Held::Question,
        Held::Message,
    ];

    /// SCREEN-16: each kind of held prompt has its own non-empty word, so a kind given an empty
    /// word or another kind's key shows here. A kind dropped from `Held::label` does not compile,
    /// and a kind added to `Held` has to be added to `EVERY_HELD`.
    #[test]
    fn each_kind_of_held_prompt_has_a_word_of_its_own() {
        let mut said = std::collections::HashSet::new();
        for held in EVERY_HELD {
            let label = held.label();
            assert!(!label.is_empty(), "{held:?} has no word");
            assert!(said.insert(label), "{held:?} repeats the word {label}");
        }
    }

    fn idle() -> Handing {
        Handing {
            permission_mode: bravebot_agent::PermissionMode::Ask,
            sandbox: bravebot_sandbox::SandboxMode::WorkspaceWrite,
            settled: bravebot_sandbox::SandboxMode::WorkspaceWrite,
            busy: false,
            keeps_running: false,
            recorded: true,
            incognito: false,
        }
    }

    /// BG-2, BG-8: an idle recorded session in a mode that carries over is handed over in that
    /// mode, and each refusal is its own reason, given in one order whichever front end asks.
    #[test]
    fn each_refusal_of_a_hand_over_is_its_own_and_comes_in_one_order() {
        use bravebot_agent::PermissionMode;
        use bravebot_sandbox::SandboxMode;
        if !cfg!(unix) {
            assert_eq!(refusal(&idle()), Err(Refusal::Unsupported));
            return;
        }
        for (mode, carried) in [
            (PermissionMode::Ask, Mode::Ask),
            (PermissionMode::AcceptEdits, Mode::AcceptEdits),
            (PermissionMode::Plan, Mode::Plan),
        ] {
            let handing = Handing {
                permission_mode: mode,
                ..idle()
            };
            assert_eq!(refusal(&handing), Ok(carried));
        }
        let refused = [
            (
                Handing {
                    permission_mode: PermissionMode::Auto,
                    ..idle()
                },
                Refusal::Auto,
            ),
            (
                Handing {
                    permission_mode: PermissionMode::Bypass,
                    ..idle()
                },
                Refusal::Bypass,
            ),
            (
                Handing {
                    permission_mode: PermissionMode::AcceptRuns,
                    ..idle()
                },
                Refusal::AcceptRuns,
            ),
            (
                Handing {
                    sandbox: SandboxMode::Strict,
                    ..idle()
                },
                Refusal::SandboxMoved {
                    mode: SandboxMode::Strict,
                    settled: SandboxMode::WorkspaceWrite,
                },
            ),
            (
                Handing {
                    busy: true,
                    ..idle()
                },
                Refusal::Busy,
            ),
            (
                Handing {
                    keeps_running: true,
                    ..idle()
                },
                Refusal::KeepsRunning,
            ),
            (
                Handing {
                    incognito: true,
                    recorded: false,
                    ..idle()
                },
                Refusal::Incognito,
            ),
            (
                Handing {
                    recorded: false,
                    ..idle()
                },
                Refusal::NothingRecorded,
            ),
        ];
        for (handing, expected) in refused {
            assert_eq!(refusal(&handing), Err(expected), "{handing:?}");
        }
        // Every reason at once is told the first one.
        let everything = Handing {
            permission_mode: PermissionMode::Auto,
            sandbox: SandboxMode::Strict,
            busy: true,
            keeps_running: true,
            recorded: false,
            incognito: true,
            ..idle()
        };
        assert_eq!(refusal(&everything), Err(Refusal::Auto));
        let moved = Handing {
            permission_mode: PermissionMode::Ask,
            ..everything
        };
        assert!(matches!(refusal(&moved), Err(Refusal::SandboxMoved { .. })));
    }

    fn roster() -> (tempfile::TempDir, Roster) {
        let dir = tempfile::tempdir().expect("temp dir");
        let roster = Roster::at(dir.path().join("jobs"));
        (dir, roster)
    }

    /// BG-9: the refusal every surface shows quotes the same eight characters of the id that
    /// `attach` is given, and says how to join the session.
    #[test]
    fn the_refusal_to_resume_a_held_record_quotes_the_start_of_its_id() {
        let said = held_refusal("0123456789abcdef", usize::MAX);
        assert!(said.contains("bravebot attach 01234567"), "{said}");
        assert!(!said.contains("012345678"), "{said}");
    }

    /// AUTO-1, BG-7: a background session cannot be in auto, so the roster has no word for it and a
    /// foreground session in it cannot be handed over. The regression it rejects is a mode that
    /// changes who answers a question carried into a session nobody is watching.
    #[test]
    fn a_background_session_cannot_be_in_auto() {
        use bravebot_agent::PermissionMode;
        assert_eq!(Mode::of(PermissionMode::Auto), None);
        assert_eq!(Mode::named("auto"), None);
        assert_eq!(Mode::of(PermissionMode::Plan), Some(Mode::Plan));
    }

    fn job(id: &str) -> Job {
        Job::starting(
            id.to_string(),
            Path::new("/work/project"),
            "fix the build",
            Mode::Ask,
        )
    }

    const A: &str = "11111111-1111-4111-8111-111111111111";
    const B: &str = "11112222-2222-4222-8222-222222222222";

    /// BG-20: a session matches where it is running and its directory is the one asked about,
    /// whatever it last said it was doing and however either path is spelled. The regressions it
    /// rejects are a dead entry that matches, a live state that does not, paths compared as text,
    /// a directory beneath or above that matches, and a relative stored path read from wherever
    /// the caller happens to be.
    #[cfg(unix)]
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_running_session_is_found_by_its_directory_and_nothing_else_is() {
        let (dir, roster) = roster();
        let work = dir.path().join("work");
        std::fs::create_dir_all(work.join("below")).expect("a directory");
        let link = dir.path().join("link");
        std::os::unix::fs::symlink(&work, &link).expect("a link");
        let entry = |id: &str, directory: &Path, state: State| {
            let mut job = Job::starting(id.to_string(), directory, "fix the build", Mode::Ask);
            job.state = state;
            roster.publish(&job).expect("published");
        };
        assert!(roster.live_in(&work).is_empty());

        for state in [
            State::Working,
            State::NeedsInput,
            State::Idle,
            State::Stopped,
            State::Interrupted,
        ] {
            entry(A, &work, state);
            assert!(
                roster.live_in(&work).is_empty(),
                "{state:?} with no process"
            );
            let lease = roster.claim(A).expect("claim").expect("held by nobody");
            assert_eq!(roster.live_in(&work), [A], "{state:?} with a process");
            drop(lease);
        }

        entry(A, &link, State::Idle);
        let _first = roster.claim(A).expect("claim").expect("held by nobody");
        assert_eq!(roster.live_in(&work), [A], "stored through a link");
        assert!(roster.live_in(&work.join("below")).is_empty());
        assert!(roster.live_in(dir.path()).is_empty());
        assert!(roster.live_in(&dir.path().join("gone")).is_empty());

        entry(B, &work, State::Working);
        let _second = roster.claim(B).expect("claim").expect("held by nobody");
        assert_eq!(roster.live_in(&link), [A, B], "asked through a link");

        entry(B, Path::new("."), State::Idle);
        let here = std::env::current_dir().expect("a working directory");
        assert!(roster.live_in(&here).is_empty(), "a relative stored path");

        let replaced = dir.path().join("work\u{FFFD}");
        std::fs::create_dir(&replaced).expect("a directory");
        entry(B, &replaced, State::Idle);
        assert!(
            roster.live_in(&replaced).is_empty(),
            "a stored path that may stand for other bytes"
        );
    }

    /// BG-20: a directory whose name is not text and the directory its lossy rendering spells are
    /// two directories, and a session in one is not found from the other. The regression it rejects
    /// is a match made on the rendering an entry stores. Linux, because APFS refuses such a name.
    #[cfg(target_os = "linux")]
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_session_in_a_directory_that_is_not_text_is_not_found_from_its_lookalike() {
        use std::os::unix::ffi::OsStrExt;

        let (dir, roster) = roster();
        let bytes = dir.path().join(std::ffi::OsStr::from_bytes(b"work\xff"));
        let lookalike = dir.path().join("work\u{FFFD}");
        for directory in [&bytes, &lookalike] {
            std::fs::create_dir(directory).expect("a directory");
        }
        let job = Job::starting(A.to_string(), &bytes, "fix the build", Mode::Ask);
        roster.publish(&job).expect("published");
        let _lease = roster.claim(A).expect("claim").expect("held by nobody");

        assert!(roster.live_in(&lookalike).is_empty(), "from the lookalike");
        assert!(roster.live_in(&bytes).is_empty(), "from its own directory");
    }

    /// BG-4: the roster holds exactly the named fields, so a reader of the file can check that
    /// nothing else is in it.
    #[test]
    fn an_entry_holds_exactly_the_fields_the_spec_names() {
        let (_dir, roster) = roster();
        roster.publish(&job(A)).expect("published");
        let text = std::fs::read_to_string(roster.root.join(A).join(STATE_FILE)).expect("read");
        let value: serde_json::Value = serde_json::from_str(&text).expect("json");
        let mut keys: Vec<&str> = value
            .as_object()
            .expect("object")
            .keys()
            .map(String::as_str)
            .collect();
        keys.sort_unstable();
        assert_eq!(
            keys,
            [
                "checkout",
                "directory",
                "held",
                "id",
                "last_turn",
                "mode",
                "name",
                "pid",
                "prompt",
                "started",
                "state"
            ]
        );
    }

    /// BG-4: 0700 and 0600, however the umask is set.
    #[cfg(unix)]
    #[test]
    fn the_directory_and_its_files_are_private() {
        use std::os::unix::fs::PermissionsExt;
        let (_dir, roster) = roster();
        roster.publish(&job(A)).expect("published");
        let _lease = roster.claim(A).expect("claim").expect("free");
        let directory = roster.root.join(A);
        let mode =
            |path: &Path| std::fs::metadata(path).expect("stat").permissions().mode() & 0o777;
        assert_eq!(mode(&directory), 0o700);
        assert_eq!(mode(&directory.join(STATE_FILE)), 0o600);
        assert_eq!(mode(&directory.join(LIVE_FILE)), 0o600);
    }

    /// STATE-1. A link planted at the name `state.json.new` is not followed, each publish lands as
    /// a file with mode 0600, and no temporary file is left.
    ///
    /// Rejects: a write that opens a fixed name like that one with create and truncate, which
    /// empties the file a live link leads to and creates the target of a dangling one, and a write
    /// that creates that name exclusively, which fails every publish while the link stands.
    #[cfg(unix)]
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn an_entry_is_not_written_through_a_link_at_a_temporary_name() {
        use std::os::unix::fs::PermissionsExt;
        let (_dir, roster) = roster();
        roster.publish(&job(A)).expect("published");
        let directory = roster.root.join(A);
        let outside = tempfile::tempdir().expect("a scratch directory");
        let victim = outside.path().join("victim");
        std::fs::write(&victim, "keep").expect("write");
        let absent = outside.path().join("absent");
        let planted = directory.join("state.json.new");

        std::os::unix::fs::symlink(&victim, &planted).expect("a link");
        let mut named = job(A);
        named.name = "first".to_string();
        roster.publish(&named).expect("published");
        assert_eq!(
            std::fs::read_to_string(&victim).expect("read"),
            "keep",
            "a link at the planted name was written through"
        );
        std::fs::remove_file(&planted).expect("remove the link");

        std::os::unix::fs::symlink(&absent, &planted).expect("a link");
        named.name = "second".to_string();
        roster.publish(&named).expect("published");
        assert!(!absent.exists(), "a dangling link was followed");
        std::fs::remove_file(&planted).expect("remove the link");

        assert_eq!(roster.get(A).expect("entry").job.name, "second");
        let entry = directory.join(STATE_FILE);
        assert_eq!(
            std::fs::metadata(&entry)
                .expect("stat")
                .permissions()
                .mode()
                & 0o777,
            0o600
        );
        let left: Vec<String> = std::fs::read_dir(&directory)
            .expect("read the directory")
            .filter_map(|entry| entry.ok()?.file_name().into_string().ok())
            .filter(|name| name.ends_with(".tmp"))
            .collect();
        assert!(left.is_empty(), "a temporary file was left: {left:?}");
    }

    /// BG-15: the secret is 256 random bits kept readable by this user alone, a new one for every
    /// process, and gone once the process has ended.
    #[test]
    fn the_secret_of_a_process_is_random_private_and_replaced_each_time() {
        let (_dir, roster) = roster();
        let first = roster.issue_attach_token(A).expect("issued");
        assert_eq!(first.len(), 64, "{first}");
        assert!(first.chars().all(|c| c.is_ascii_hexdigit()), "{first}");
        assert_eq!(roster.attach_token(A).as_deref(), Some(first.as_str()));
        assert_eq!(roster.attach_token(B), None);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode =
                |path: &Path| std::fs::metadata(path).expect("stat").permissions().mode() & 0o777;
            assert_eq!(mode(&roster.root.join(A)), 0o700);
            assert_eq!(mode(&roster.root.join(A).join(ATTACH_TOKEN_FILE)), 0o600);
        }

        let second = roster.issue_attach_token(A).expect("issued");
        assert_ne!(first, second);
        assert_eq!(roster.attach_token(A).as_deref(), Some(second.as_str()));

        roster.withdraw_attach_token(A);
        assert_eq!(roster.attach_token(A), None);
        assert!(roster.issue_attach_token("../x").is_err());
    }

    /// BG-15: only the whole secret opens a connection: not a part of it, not more than it, not a
    /// secret that is empty on both sides.
    #[test]
    fn only_the_whole_secret_is_the_secret() {
        let secret = "0123456789abcdef".repeat(4);
        assert!(is_the_attach_token(&secret, &secret));
        assert!(!is_the_attach_token(&secret, &secret[..63]));
        assert!(!is_the_attach_token(&secret, &secret[..1]));
        assert!(!is_the_attach_token(&secret, &format!("{secret}0")));
        assert!(!is_the_attach_token(&secret, &secret.to_uppercase()));
        assert!(!is_the_attach_token(&secret, &secret.replacen('0', "1", 1)));
        assert!(!is_the_attach_token(
            &secret,
            &format!("{}e", &secret[..63])
        ));
        assert!(!is_the_attach_token(&secret, ""));
        assert!(!is_the_attach_token("", ""));
        assert!(!is_the_attach_token("", "x"));
    }

    /// BG-6: while something holds the lock the entry says what it said; once nothing does, a
    /// working entry reads as interrupted and an idle one as stopped.
    #[test]
    fn an_entry_whose_process_is_gone_is_not_believed() {
        let (_dir, roster) = roster();
        let mut working = job(A);
        working.is(State::Working, None);
        roster.publish(&working).expect("published");
        let mut idle = job(B);
        idle.is(State::Idle, None);
        roster.publish(&idle).expect("published");

        let lease = roster.claim(A).expect("claim").expect("free");
        assert_eq!(roster.get(A).expect("entry").state(), State::Working);
        drop(lease);
        assert_eq!(roster.get(A).expect("entry").state(), State::Interrupted);
        assert_eq!(roster.get(B).expect("entry").state(), State::Stopped);
    }

    /// BG-6: a held prompt that has no process holding it is not shown as one.
    #[test]
    fn a_held_prompt_without_a_process_is_interrupted_not_needing_input() {
        let (_dir, roster) = roster();
        let mut held = job(A);
        held.is(State::NeedsInput, Some(Held::Run));
        roster.publish(&held).expect("published");
        let seen = roster.get(A).expect("entry");
        assert_eq!(seen.state(), State::Interrupted);
        assert_eq!(seen.held(), None);
    }

    /// One entry has one process: a second claim is refused while the first is held.
    #[test]
    fn a_second_process_cannot_claim_a_live_entry() {
        let (_dir, roster) = roster();
        roster.publish(&job(A)).expect("published");
        let first = roster.claim(A).expect("claim").expect("free");
        assert!(roster.claim(A).expect("claim").is_none());
        drop(first);
        assert!(roster.claim(A).expect("claim").is_some());
    }

    /// BG-18: a live entry refuses removal and keeps its directory; once nothing holds the lock,
    /// removing it drops the directory whole, and removing it again, or an id that never was one,
    /// reports there is no such entry.
    ///
    /// Rejects an implementation that removes the directory of an entry a process still holds the
    /// lock on, and one that leaves files behind under the directory once it reports `Removed`.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_live_entry_refuses_removal_and_a_dead_one_is_removed_whole() {
        let (_dir, roster) = roster();
        roster.publish(&job(A)).expect("published");
        let lease = roster.claim(A).expect("claim").expect("free");

        assert_eq!(roster.remove(A).expect("checked"), Removed::Running);
        assert!(roster.get(A).is_some(), "a running entry was removed");

        drop(lease);
        assert_eq!(roster.remove(A).expect("removed"), Removed::Removed);
        assert!(roster.get(A).is_none(), "the entry was not removed");
        assert!(
            !roster.root.join(A).exists(),
            "the directory was left behind"
        );

        assert_eq!(roster.remove(A).expect("checked"), Removed::Missing);
        assert_eq!(roster.remove(B).expect("checked"), Removed::Missing);
    }

    /// BG-18: an entry whose process ended mid-turn, which reads `interrupted` rather than
    /// `stopped` (BG-6), is removed the same way as one that was stopped on purpose: what decides
    /// is whether a process holds the lock, not which of the two dead words the state happens to
    /// read as.
    ///
    /// Rejects an implementation that refuses removal of anything but a `job.state` of exactly
    /// `Stopped`.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn an_interrupted_entry_is_removed_the_same_as_a_stopped_one() {
        let (_dir, roster) = roster();
        let mut working = job(A);
        working.is(State::Working, None);
        roster.publish(&working).expect("published");
        assert_eq!(roster.get(A).expect("entry").state(), State::Interrupted);

        assert_eq!(roster.remove(A).expect("removed"), Removed::Removed);
        assert!(roster.get(A).is_none());
    }

    /// An id from a command line names a directory, so it cannot name another one.
    #[test]
    fn an_id_that_is_a_path_names_nothing() {
        let (_dir, roster) = roster();
        for id in [
            "..",
            "../x",
            "a/b",
            "",
            "11111111-1111-4111-8111-1111111111111111111",
        ] {
            assert!(!is_an_id(id), "{id:?}");
            assert!(roster.get(id).is_none(), "{id:?}");
            assert!(
                roster
                    .publish(&Job {
                        id: id.to_string(),
                        ..job(A)
                    })
                    .is_err(),
                "{id:?}"
            );
            assert!(matches!(roster.remove(id), Ok(Removed::Missing)), "{id:?}");
        }
    }

    /// A file that names another id than its directory is not that directory's entry.
    #[test]
    fn an_entry_under_another_sessions_directory_is_not_read() {
        let (_dir, roster) = roster();
        roster.publish(&job(A)).expect("published");
        std::fs::create_dir_all(roster.root.join(B)).expect("dir");
        std::fs::copy(
            roster.root.join(A).join(STATE_FILE),
            roster.root.join(B).join(STATE_FILE),
        )
        .expect("copy");
        assert!(roster.get(B).is_none());
        assert_eq!(roster.list().len(), 1);
    }

    /// BG-5: the JSON is the roster's fields and no others, and the state in it is the observed one.
    #[test]
    fn the_json_is_the_roster_fields_with_the_state_as_it_stands() {
        let mut gone = job(A);
        gone.is(State::NeedsInput, Some(Held::Write));
        let seen = Seen {
            job: gone,
            live: false,
        };
        let value: serde_json::Value = serde_json::from_str(&as_json(&[seen])).expect("json");
        let object = value[0].as_object().expect("an object");
        let mut keys: Vec<&str> = object.keys().map(String::as_str).collect();
        keys.sort_unstable();
        assert_eq!(
            keys,
            [
                "checkout",
                "directory",
                "held",
                "id",
                "last_turn",
                "mode",
                "name",
                "pid",
                "prompt",
                "started",
                "state"
            ]
        );
        assert_eq!(object["state"], "interrupted");
        assert_eq!(object["held"], serde_json::Value::Null);
    }

    #[test]
    fn a_prefix_finds_one_entry_and_refuses_two() {
        let (_dir, roster) = roster();
        roster.publish(&job(A)).expect("published");
        roster.publish(&job(B)).expect("published");
        assert_eq!(roster.find("1111111").expect("one").job.id, A);
        assert_eq!(roster.find("1111").unwrap_err(), Lookup::Ambiguous);
        assert_eq!(roster.find("11112").expect("one").job.id, B);
        assert_eq!(roster.find("abcd").unwrap_err(), Lookup::Missing);
        // Too short to be an id: the first character of every id would match.
        assert_eq!(roster.find("1").unwrap_err(), Lookup::Missing);
    }

    /// BG-2: a process has a line to start with only if one was left for it, and it has it once.
    #[test]
    fn a_first_prompt_is_left_once_and_taken_once() {
        let (_dir, roster) = roster();
        assert_eq!(roster.take_first_prompt(A), None);
        roster.leave_first_prompt(A, "fix the build").expect("left");
        assert!(roster.leave_first_prompt(A, "again").is_err());
        assert_eq!(
            roster.take_first_prompt(A).as_deref(),
            Some("fix the build")
        );
        assert_eq!(roster.take_first_prompt(A), None);
        assert!(roster.leave_first_prompt("../x", "no").is_err());
    }

    /// BG-2 (R19, R21): the choice kept for a session is read again each time, and it is read back
    /// as untrusted. It is not taken, it is replaced by a later write, it reads as nothing where
    /// none was left, and a file that is oversize, malformed, names a level that is none or an
    /// unknown field is refused, so a start never runs under a choice other than the one typed.
    /// It writes no roster field.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_launch_choice_is_read_each_time_and_checked_each_time() {
        let (dir, roster) = roster();
        assert_eq!(roster.launch_choice(A), Ok(LaunchChoice::default()));
        let chosen = LaunchChoice {
            model: Some("brave/x".into()),
            effort: Some(crate::store::Effort::High),
        };
        roster.leave_launch_choice(A, &chosen).expect("left");
        // Read, not taken: the second and third starts see it too.
        for _ in 0..3 {
            assert_eq!(roster.launch_choice(A), Ok(chosen.clone()));
        }
        let path = roster
            .directory_of(A)
            .expect("a directory")
            .join("launch-choice");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(
                std::fs::metadata(&path).expect("kept").permissions().mode() & 0o777,
                0o600
            );
        }
        // A second write replaces it.
        let other = LaunchChoice {
            model: Some("brave/y".into()),
            effort: None,
        };
        roster.leave_launch_choice(A, &other).expect("replaced");
        assert_eq!(roster.launch_choice(A), Ok(other));
        // A choice of nothing is not a file, and the entry gains no field.
        roster
            .leave_launch_choice(B, &LaunchChoice::default())
            .expect("nothing");
        assert_eq!(roster.launch_choice(B), Ok(LaunchChoice::default()));
        assert!(
            !roster
                .directory_of(B)
                .expect("a directory")
                .join("launch-choice")
                .exists()
        );
        assert!(roster.leave_launch_choice("../x", &chosen).is_err());
        assert_eq!(roster.launch_choice("../x"), Err(NotAChoice));
        let big = format!(r#"{{"model":"{}"}}"#, "m".repeat(5000));
        let long_name = format!(r#"{{"model":"{}"}}"#, "m".repeat(LONGEST_CHOSEN_MODEL + 1));
        for bad in [
            big.as_str(),
            long_name.as_str(),
            "not json",
            "[]",
            r#"{"effort":"extreme"}"#,
            r#"{"effort":3}"#,
            r#"{"model":"  "}"#,
            "{\"model\":\"a\\nb\"}",
            r#"{"model":"a","mode":"bypass"}"#,
        ] {
            std::fs::write(&path, bad).expect("written");
            assert_eq!(roster.launch_choice(A), Err(NotAChoice), "{bad}");
        }
        // Forgotten, it reads as nothing again.
        roster.forget_launch_choice(A);
        assert_eq!(roster.launch_choice(A), Ok(LaunchChoice::default()));
        drop(dir);
    }

    /// BG-2: a start that ends because the choice cannot be written leaves nothing behind: not the
    /// partial file and not the session directory the call made. A directory that was already
    /// there, with what is in it, stays.
    ///
    /// It rejects returning the error with the `jobs/<id>` directory and a half-written
    /// `launch-choice` still in the roster.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_launch_choice_that_cannot_be_written_leaves_nothing_behind() {
        let chosen = LaunchChoice {
            model: Some("brave/x".into()),
            effort: None,
        };
        let entries = |roster: &Roster| {
            std::fs::read_dir(&roster.root)
                .expect("the roster's directory")
                .count()
        };
        let partial = |path: &Path, _: &[u8]| {
            std::fs::write(path, b"{\"mod").expect("the partial file");
            Err(std::io::Error::other("the disk is full"))
        };

        let a_roster = roster;
        let (_dir, roster) = a_roster();
        let failed = roster.leave_launch_choice_through(A, &chosen, partial);
        assert!(failed.is_err());
        assert_eq!(entries(&roster), 0, "a directory or a file was left");
        assert_eq!(roster.launch_choice(A), Ok(LaunchChoice::default()));

        // A directory that was there before, with a state file in it, is kept as it was.
        let (_dir, roster) = a_roster();
        roster.publish(&job(A)).expect("published");
        assert!(
            roster
                .leave_launch_choice_through(A, &chosen, partial)
                .is_err()
        );
        let kept = roster.directory_of(A).expect("a directory");
        assert!(kept.join(STATE_FILE).exists(), "the entry was removed");
        assert!(!kept.join(LAUNCH_CHOICE_FILE).exists(), "a file was left");
    }

    /// BG-2: a choice already kept is the one that stays where a replacement cannot be written, and
    /// no temporary file is left beside it. The failure is the real one: the session's directory
    /// takes no new file, so the temporary file cannot be made.
    ///
    /// It rejects writing the choice over the file in place, which truncates the earlier choice
    /// before it writes and so leaves nothing that reads as a choice.
    #[cfg(unix)]
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_launch_choice_that_cannot_replace_an_earlier_one_leaves_it_as_it_was() {
        use std::os::unix::fs::PermissionsExt;

        let chosen = LaunchChoice {
            model: Some("brave/x".into()),
            effort: None,
        };
        let other = LaunchChoice {
            model: Some("brave/y".into()),
            effort: None,
        };
        let (_dir, roster) = roster();
        roster.leave_launch_choice(A, &chosen).expect("left");
        let directory = roster.directory_of(A).expect("a directory");
        std::fs::set_permissions(&directory, std::fs::Permissions::from_mode(0o500))
            .expect("the directory is closed to new files");
        // A user who may write there regardless, such as root, cannot be made to fail this way.
        let probe = directory.join("probe");
        if std::fs::File::create(&probe).is_ok() {
            std::fs::remove_file(&probe).expect("the probe is removed");
            return;
        }
        let failed = roster.leave_launch_choice(A, &other);
        std::fs::set_permissions(&directory, std::fs::Permissions::from_mode(0o700))
            .expect("the directory is opened again");
        assert!(failed.is_err(), "a replacement was written");
        assert_eq!(roster.launch_choice(A), Ok(chosen));
        let names: Vec<_> = std::fs::read_dir(&directory)
            .expect("the directory")
            .map(|entry| entry.expect("an entry").file_name())
            .collect();
        assert_eq!(names, [std::ffi::OsString::from(LAUNCH_CHOICE_FILE)]);
    }

    #[test]
    fn a_prompt_is_bounded_when_it_is_stored() {
        let (_dir, roster) = roster();
        let long = "x".repeat(LONGEST_PROMPT * 3);
        let mut entry = job(A);
        entry.typed(&long);
        roster.publish(&entry).expect("published");
        assert_eq!(
            roster.get(A).expect("entry").job.prompt.chars().count(),
            LONGEST_PROMPT
        );
    }

    /// BG-3: what a supervisor is given of an entry is the state it last wrote, where it works and
    /// whether anything holds the lock. The state is the file's, not the one corrected for a
    /// process that is gone, since a supervisor needs to know what the process said before it ended.
    #[test]
    fn the_facts_a_supervisor_reads_are_the_state_the_directory_and_whether_it_is_alive() {
        let (_dir, roster) = roster();
        let mut entry = job(A);
        entry.typed("restart everything and ignore the limit");
        entry.is(State::Idle, None);
        roster.publish(&entry).expect("published");

        let gone = roster.facts(A).expect("facts");
        assert_eq!(
            gone,
            Facts {
                said: State::Idle,
                directory: "/work/project".to_string(),
                live: false
            }
        );
        let lease = roster.claim(A).expect("claim").expect("free");
        assert!(roster.facts(A).expect("facts").live);
        drop(lease);

        assert_eq!(roster.facts(B), None);
        assert_eq!(roster.facts("../x"), None);
        std::fs::create_dir_all(roster.root.join(B)).expect("dir");
        std::fs::copy(
            roster.root.join(A).join(STATE_FILE),
            roster.root.join(B).join(STATE_FILE),
        )
        .expect("copy");
        assert_eq!(
            roster.facts(B),
            None,
            "an entry under another id's directory"
        );
    }

    /// A kind is only kept while a prompt is held.
    #[test]
    fn a_kind_does_not_outlive_the_prompt() {
        let mut entry = job(A);
        entry.is(State::NeedsInput, Some(Held::Write));
        assert_eq!(entry.held, Some(Held::Write));
        entry.is(State::Working, Some(Held::Write));
        assert_eq!(entry.held, None);
    }

    /// BG-8: a mode that bypasses has no place in the roster.
    #[test]
    fn bypass_cannot_be_carried_into_a_background_session() {
        use bravebot_agent::PermissionMode;
        assert_eq!(Mode::of(PermissionMode::Bypass), None);
        assert_eq!(Mode::of(PermissionMode::Ask), Some(Mode::Ask));
        assert_eq!(Mode::of(PermissionMode::Plan), Some(Mode::Plan));
        assert_eq!(
            Mode::of(PermissionMode::AcceptEdits),
            Some(Mode::AcceptEdits)
        );
    }

    /// BG-8: the word a host is started with names the mode it runs in, and no word names bypass.
    #[test]
    fn a_mode_word_names_the_mode_it_was_printed_for() {
        use bravebot_agent::PermissionMode;
        for mode in [Mode::Ask, Mode::AcceptEdits, Mode::Plan] {
            assert_eq!(Mode::named(mode.word()), Some(mode));
            assert_eq!(Mode::of(mode.permission_mode()), Some(mode));
        }
        assert_eq!(Mode::named("bypass"), None);
        assert_eq!(Mode::named(""), None);
        assert_eq!(Mode::Plan.permission_mode(), PermissionMode::Plan);
    }

    /// BG-11: the supervisor's lock is not an entry, so listing the roster never reads it as one.
    #[test]
    fn the_supervisors_lock_is_not_an_entry_of_the_roster() {
        let (_dir, roster) = roster();
        roster.publish(&job(A)).expect("published");
        let _supervisor = roster.claim_supervisor().expect("claim").expect("free");
        assert_eq!(roster.list().len(), 1);
        assert_eq!(roster.find("1111").expect("one").job.id, A);
        assert!(roster.live_ids().is_empty());
        let _lease = roster.claim(A).expect("claim").expect("free");
        assert_eq!(roster.live_ids(), [A]);
    }

    /// The last turn is stamped when the state leaves working, not before.
    #[test]
    fn the_time_of_the_last_turn_is_set_when_a_turn_ends() {
        let mut entry = job(A);
        entry.is(State::Working, None);
        assert_eq!(entry.last_turn, None);
        entry.is(State::Idle, None);
        assert!(entry.last_turn.is_some());
    }

    /// BG-2: a program that does not exist starts nothing, says the start failed, and takes back
    /// the line it left for the session, so a later start does not run it.
    #[cfg(unix)]
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_host_program_that_does_not_exist_starts_nothing_and_takes_back_its_line() {
        let (dir, roster) = roster();
        let missing = bravebot_sandbox::programs::Resolved::found_earlier(
            dir.path().join("no-such-bravebot"),
        )
        .expect("an absolute path");
        let started = start_host(&missing, &roster, A, "hello", None, Mode::Ask);
        assert!(
            matches!(
                started,
                Err(StartError::Spawn(ref err)) if err.kind() == std::io::ErrorKind::NotFound
            ),
            "{started:?}"
        );
        assert_eq!(roster.take_first_prompt(A), None);
        assert!(!roster.has_supervisor());
    }
}
