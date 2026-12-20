//! One session's live state, and the turn that may be running in it.
//!
//! The turn engine is synchronous: it blocks on the model, and it blocks on a person when
//! it wants to write. So a turn runs on its own thread and the dispatch thread stays free
//! to answer, to cancel, and to serve other sessions.
//!
//! What the two threads share is deliberately small. The worker takes the session's state
//! for the duration of the turn and hands it back by releasing the lock; the dispatch
//! thread holds only what it needs to answer a question or stop the work.

use crate::turn::Reply;
use bravebot_agent::Conversation;
use bravebot_agent::answers::Answers;
use bravebot_agent::conversation::Snapshot;
use bravebot_core::cancel::Cancel;
use bravebot_core::programs::TrustedPrograms;
use bravebot_core::todo::Row;
use bravebot_core::trust::TrustStore;
use bravebot_session::sessions::Handle;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};

/// Everything a session carries between turns.
///
/// Held behind a mutex the worker takes for the length of a turn. The dispatch thread does
/// not contend for it, because a session with a turn in flight refuses another one anyway.
pub struct State {
    /// The exchange so far, which is what resuming restores.
    pub conversation: Conversation,
    /// What this session's user has agreed to, kept past the prompt that asked.
    ///
    /// The map is carried forward turn to turn rather than re-derived: a turn that writes
    /// untrusted data into a trusted path records that path as untrusted, and losing that would
    /// let the next turn read the same data back as trusted. The programs are a vouch, a
    /// standing answer about a command, read back off the record when a session resumes, so
    /// re-asking about one already answered, or forgetting one, would both be wrong. The prompts
    /// drawn and the files agreed to be shown are live only and in no record. Opening, forking,
    /// undoing and the end of a turn each take it apart with no `..` in [`Answers`].
    ///
    /// The rules are the permission rules this session opened under (PERM-12): empty until the
    /// session is opened, and for a session no settings file wrote a rule for. Read once and
    /// kept, so a settings file edited while the session is open changes nothing about it. Not
    /// saved: a reopened session reads the files again.
    ///
    /// The language servers are the ones this session has started (LSP-8): `None` until a turn
    /// builds the set. The session holds the set so that an approved server answers later turns.
    /// A set owned by a turn would stop at the end of it, and the next turn would ask about the
    /// same language and index the same tree again. Each turn takes the set and puts it back. The
    /// set is not saved to the record: a reopened or forked session starts with none and asks
    /// before starting a server. Dropping this state stops the servers, which happens when the
    /// session closes or the process ends.
    pub answers: Answers<crate::rules::SettingsRules>,
    /// Which directories beyond the project this session has open, canonical.
    ///
    /// This front-end opens none: there is no `/add-dir` in the protocol, so a session begun
    /// here is a session over one directory. It is still carried, because a session begun in
    /// the terminal may have opened others and this is the half of that grant a trust rule
    /// cannot express — an absolute path is refused unless its directory is open, whatever the
    /// map says. Held so a turn taken here restores the reach beside the rules it inherited,
    /// and so saving writes the grant back rather than dropping it on the session's behalf.
    ///
    /// Each is the directory it was when it was opened, added or restored from a record, and
    /// not what its name leads to now: the record is written from these and a turn reopens each
    /// by its identity, so a name that is replaced while the window is open is never taken for
    /// the folder (SANDBOX-18).
    pub directories: Vec<bravebot_agent::ScratchDirectory>,
    /// Bypass was on at some point while this session ran, so the map and the directories above
    /// may hold what the mode answered, and the record says so (MODE-4).
    pub answered_by_mode: bool,
    /// Whether quarantine is off for this session. Settled once when the session opens: a new
    /// session takes the home setting of the day, and a resumed or forked one the value stored with
    /// the record it came from (`bravebot_session::store::quarantine_off_for`). Stored with a new
    /// session's handle when it is created, and given to every turn's task.
    pub quarantine_off: bool,
    /// The checkouts the session's delegates were given and it keeps, which each turn's workspace
    /// is given because it is dropped when the turn ends (CHECKOUT-16). `None` until the first
    /// turn, or until a record that lists checkouts is opened.
    pub kept: Option<bravebot_agent::workspace::KeptBetweenTurns>,
    /// How the session is written down.
    ///
    /// `None` for a fresh session until its first turn creates it, so a window somebody
    /// opened and abandoned leaves nothing behind. A resumed one has this from the start:
    /// it already has a record, and the point of resuming is to write back to it.
    pub handle: Option<Handle>,
    /// The id a fresh session's record will be written under, taken before there is a record
    /// because something written elsewhere already named the session: a grant of the rules a
    /// checkout proposed, which names the session the yes was given in as the terminal's does
    /// (PERM-15). `None` once the handle exists, or where nothing has named the session yet.
    pub named: Option<String>,
    /// The id of the record this session was handed off from (SESSION-34), given to the handle
    /// the first turn makes. Taken by the bridge from a chat it holds open, never from text the
    /// window sent. `None` once the handle exists, or for a session nobody handed work to.
    pub handed_off_from: Option<String>,
    pub turns: usize,
    /// Where each turn began and ended, and what came of it (SESSION-23).
    ///
    /// `None` for a session whose record has none: a record from before turn boundaries were kept
    /// is read as the legacy shape, and a history started halfway through it would claim
    /// boundaries for turns nobody recorded. `Some` is carried forward from the record on resume
    /// and extended by every turn taken here, so a save writes back the history it was given.
    pub history: Option<Vec<bravebot_session::sessions::StoredTurn>>,
    pub tokens: u64,
    /// The most the session may spend before a turn asks the person whether to go on (TURN-8).
    ///
    /// Shared with each turn, so a figure given at the question is the session's afterwards. Not
    /// saved: a session opened, resumed or forked here reads it from the `limit` setting, as the
    /// terminal does.
    pub spend_limit: bravebot_agent::SpendLimit,
    /// How many of `tokens` the model read and how many it wrote, for the turns that reported it.
    pub split: bravebot_session::sessions::Split,
    /// What each turn cost, by turn number.
    ///
    /// The total says what the session cost; this says which turn cost it, which is the question
    /// when one turn spent most of it. Written down beside the total so a record this front-end
    /// wrote reads the same in the terminal, where the breakdown is what the transcript shows.
    pub spend: BTreeMap<usize, u64>,
    /// The agent's per-turn timing, preserved when a terminal session resumes here.
    pub timing: BTreeMap<usize, bravebot_agent::timing::Timing>,
    /// Each completed planner request attributed to the service and model it was sent to
    /// (SESSION-42), oldest first.
    pub served: Vec<bravebot_agent::outcome::Served>,
    /// The model the server reported answering with, as of the last turn.
    ///
    /// What answered rather than what was asked for: an endpoint may serve something other than
    /// the name it was given. `None` until a turn has reached a server.
    pub model: Option<String>,
    /// The backend that answered the last turn that reached one, for the record to name beside the
    /// model. `None` until a turn here has reached one; a resumed record's word is kept by its
    /// handle.
    pub service: Option<bravebot_agent::BackendKind>,
    /// The definition the session's record names, written with each save (ADDRESS-3). Loaded on
    /// resume, carried into a fork from the parent, and cleared once the name no longer resolves
    /// or a bot's turn takes the session. A bot's definition is never held here.
    pub agent: Option<String>,
    pub todos: BTreeMap<usize, Vec<Row>>,
    /// What every turn of the session did, summed: the writes and commands an open loop is worked
    /// out from (OPEN-1). Seeded from the record on resume, carried into a fork from the parent,
    /// and saved with the record (OPEN-6).
    pub work: bravebot_agent::Work,
    /// The files the session's successful writes landed on, each once and in the order first
    /// written. Seeded from the record on resume, carried into a fork from the parent, and saved
    /// with the record (OPEN-6).
    pub written: Vec<PathBuf>,
    /// The open loops the last turn ended with and the ones the planner was last told of, so a
    /// turn tells the planner only of a set that changed (OPEN-4). Not saved: a resumed session
    /// works its loops out again from the record (OPEN-6).
    pub open_loops: bravebot_agent::open_loops::Told,
    /// Preserve terminal side conversations when continuing a session in the UI.
    pub asides: Vec<bravebot_session::sessions::Aside>,
    /// Imported terminal checkpoints stay available with a desktop coverage warning after execution.
    pub rewind: bravebot_session::rewind::RewindStack,
    /// The first thing the user asked, which is what a list calls the session.
    pub first_prompt: Option<String>,
    /// A name given while a turn held this state, or before the session had a record, which the
    /// next `save` gives the record (SESSION-19). Shared with the bridge, so a rename typed while
    /// a worker holds the state is kept. A later name replaces an earlier one. Not saved.
    pub renaming: Arc<Mutex<Option<String>>>,
    /// How many manifest runs this open session has started. Numbers the runs in events.
    ///
    /// Not saved: a run is written as its own record (MANIFEST-11), and the session's record
    /// holds nothing about it.
    pub runs: usize,
    /// The MCP servers this session started, once its first turn or first plan run has started them
    /// (SERVERS-9, MANIFEST-15).
    pub mcp: Mcp,
    /// The plugin servers a turn or plan run dropped because their plugin was replaced, and has not
    /// yet reached again, with the notes to give the window once it has (PLUGIN-9). Held apart from
    /// `mcp` so that a turn stopped while the question waits leaves them for the next one, which
    /// asks again. Not saved.
    pub mcp_settling: Settling,
    /// The directory of its own outside the project, made as the session opened (TRUST-14).
    ///
    /// Held here so it lasts as long as the session's state does: the directory is removed when
    /// this is dropped, which happens once the session is closed and no turn still holds the state.
    pub scratch: Scratch,
    /// The last question number this session has put to a person, shared by every turn and run in
    /// it. A number is never reused, so an answer meant for one question cannot match a later one
    /// that happens to carry the same number (RPCVIEW-6).
    pub question_ids: Arc<AtomicU64>,
    /// What the person answered to the planner's questions in this session, shared by every turn
    /// in it so a question the planner puts again is not put to them again (ASK-8). Not saved: a
    /// session opened from a record, and a fork, start with none, as `--resume` does in the
    /// terminal.
    pub question_answers: Arc<Mutex<bravebot_core::ask::AnswerMemo>>,
    /// The session moments (HOOK-10): `None` until the session's first turn begins it, which reads
    /// the hooks once, and the same ones fire when the session is closed. Held with the rest of the
    /// state so that the end waits for the turn that is running, which holds the state for as long as
    /// it runs. Not saved: a reopened session and a fork begin their own.
    pub moments: Option<bravebot_agent::hooks::SessionMoments>,
    /// The session's `file-changed` entries, looked at on a thread of their own from the first
    /// turn until the session ends (HOOK-2). `None` where no entry is kept and before `looked`.
    /// Dropped before `session-ended` fires, which stops and joins the thread. Not saved.
    pub(crate) looking: Option<crate::looking::Looking>,
    /// Whether the hooks were read for `looking`, so they are read once per session and a session
    /// with no `file-changed` entry does not read them again each turn.
    pub(crate) looked: bool,
    /// The agents this session has started and where each stands. The reporter of every turn and
    /// run reports into it, so the list lasts across them, and the window is sent the whole of it
    /// each time it changes (VIEW-35). Not saved: a reopened session and a fork start with none.
    pub roster: Arc<Mutex<bravebot_agent::roster::Roster>>,
    /// What this session carries into its requests to the ChatGPT account: the identifier they carry
    /// ([CHATGPT-10](../../../docs/specs/chatgpt-sign-in.md#CHATGPT-10)).
    ///
    /// Begun with the state, so a session opened, one resumed from a record and a fork each have an
    /// identifier of their own, and a second session in the process never shares the first's. Held
    /// here so that every turn and run of the session is built with the same one. Not saved: the
    /// record holds nothing about which requests the account tied together.
    pub account: bravebot_agent::chatgpt::AccountSession,
}

/// The session's own directory outside the project, or why it has none.
pub enum Scratch {
    /// Made, and removed when this is dropped.
    Held(bravebot_agent::SessionScratch),
    /// Could not be made. The session runs without one and says so, with the reason the system
    /// gave.
    Unavailable(String),
}

impl Scratch {
    /// Make one, as the terminal does as a session opens.
    pub fn open() -> Self {
        match bravebot_agent::SessionScratch::create() {
            Ok(held) => Self::Held(held),
            Err(problem) => Self::Unavailable(problem.to_string()),
        }
    }

    /// The directory as the session made it, where the session has one.
    pub fn directory(&self) -> Option<bravebot_agent::ScratchDirectory> {
        match self {
            Self::Held(held) => held.directory(),
            Self::Unavailable(_) => None,
        }
    }

    /// What the session tells the window about it: the path, or that there is none and why.
    pub fn report(&self) -> serde_json::Value {
        match self {
            Self::Held(held) => serde_json::json!({
                "directory": held.path().display().to_string(),
                "unavailable": null,
            }),
            Self::Unavailable(problem) => serde_json::json!({
                "directory": null,
                "unavailable": problem,
            }),
        }
    }
}

/// The servers of a replaced plugin a session still has to reach again, and what to tell the window
/// about the plugin servers it dropped.
#[derive(Default)]
pub struct Settling {
    /// The aliases the installed, enabled plugins still carry, to be reached again by the road a
    /// start takes.
    pub again: Vec<String>,
    /// The notes for servers that are gone, given with the next `mcp.started`.
    pub notes: Vec<String>,
}

impl Settling {
    /// Whether nothing is left to reach or to say.
    pub fn is_empty(&self) -> bool {
        self.again.is_empty() && self.notes.is_empty()
    }
}

/// Where a session stands with the MCP servers its project requests.
///
/// Started once, by the first turn or plan run that runs to the end of starting them, and held
/// until the session closes, since dropping one stops its server. Not saved to the record, so a
/// reopened or forked session starts its own.
#[derive(Default)]
pub enum Mcp {
    /// No turn or plan run has started them yet.
    #[default]
    Unstarted,
    /// Started, where any was, with the lines saying why each other request was not.
    Started(Option<bravebot_agent::mcp::Session>),
}

/// A handle for a fresh session in `project`, under the id it was `named` by already if it was
/// ([`State::named`]), linked to the session it was `handed_off_from` if it was
/// ([`State::handed_off_from`]).
pub fn begin_named(
    named: Option<String>,
    handed_off_from: Option<String>,
    project: &Path,
    quarantine_off: bool,
) -> Handle {
    let handle = match named {
        Some(id) => Handle::begin_as(id, project, crate::FRONT, crate::agent_build()),
        None => Handle::begin(project, crate::FRONT, crate::agent_build()),
    };
    let mut handle = handle.with_quarantine_off(quarantine_off);
    if let Some(source) = handed_off_from {
        handle.hand_off_from(&source);
    }
    handle
}

impl State {
    /// The names of the folders open beside the project, for a reader that needs only where they
    /// are. The identity each was opened with is in [`State::directories`].
    pub fn directory_paths(&self) -> Vec<PathBuf> {
        self.directories
            .iter()
            .map(|directory| directory.path().to_path_buf())
            .collect()
    }

    /// The id the session's record is written under, named now where it has none yet. Writes
    /// nothing: the handle made later, by the first turn, takes this id.
    pub fn id(&mut self, project: &Path) -> String {
        if let Some(handle) = &self.handle {
            return handle.id().to_string();
        }
        self.named
            .get_or_insert_with(|| {
                Handle::begin(project, crate::FRONT, crate::agent_build())
                    .id()
                    .to_string()
            })
            .clone()
    }

    /// How the session is written down, begun now if it has not been, under the id it was named
    /// by already if it was.
    pub fn handle_or_begin(&mut self, project: &Path) -> &mut Handle {
        let named = self.named.take();
        let handed_off_from = self.handed_off_from.take();
        let quarantine_off = self.quarantine_off;
        self.handle
            .get_or_insert_with(|| begin_named(named, handed_off_from, project, quarantine_off))
    }

    pub fn fresh(trust: TrustStore) -> Self {
        Self::blank(
            Conversation::new(),
            Answers::opening(trust, TrustedPrograms::new(), Default::default()),
        )
    }

    /// A state holding the exchange and the answers it opens with, and nothing else.
    ///
    /// The fields no record holds (`kept`, `runs`, `mcp`, `scratch`, `question_ids`,
    /// `question_answers`, `moments`, `roster`, `account` and `answered_by_mode`) are written here
    /// and nowhere else, so a session opened, one resumed and a fork start them alike. The scratch
    /// directory and the account session are made once per call, so each state has its own.
    fn blank(conversation: Conversation, answers: Answers<crate::rules::SettingsRules>) -> Self {
        Self {
            conversation,
            answers,
            directories: Vec::new(),
            answered_by_mode: false,
            // A new session's value is set by the bridge from the home setting when it opens.
            quarantine_off: false,
            kept: None,
            handle: None,
            named: None,
            handed_off_from: None,
            turns: 0,
            history: Some(Vec::new()),
            tokens: 0,
            // The bridge replaces this with the project's `limit` setting when it opens the
            // session.
            spend_limit: Default::default(),
            split: Default::default(),
            spend: BTreeMap::new(),
            timing: BTreeMap::new(),
            served: Vec::new(),
            model: None,
            service: None,
            agent: None,
            todos: BTreeMap::new(),
            work: Default::default(),
            written: Vec::new(),
            open_loops: Default::default(),
            asides: Vec::new(),
            rewind: Default::default(),
            first_prompt: None,
            renaming: Arc::default(),
            runs: 0,
            mcp: Mcp::Unstarted,
            mcp_settling: Settling::default(),
            scratch: Scratch::open(),
            question_ids: Arc::new(AtomicU64::new(0)),
            question_answers: Arc::default(),
            moments: None,
            looking: None,
            looked: false,
            roster: Arc::default(),
            // The ChatGPT account is sent one level for the whole of a session (BACKEND-22). The
            // bridge replaces this with the level the session's project settles on when it opens
            // the session, since a project's settings can outrank the pick. A level picked later
            // applies to the next session the account sees.
            account: bravebot_agent::chatgpt::AccountSession::begin_with(
                bravebot_session::store::load_effort(),
            ),
        }
    }

    /// The state a stored session resumes with.
    ///
    /// The handle is built here rather than left for `save` to mint, because the two ways
    /// of making one are not interchangeable: `Handle::begin` takes a new id and would
    /// write the continued session to a second record, leaving the one the user opened
    /// frozen at the point they opened it. `Handle::resuming` keeps the record's id, which
    /// is what makes a turn taken here land in the session it was taken in — and what
    /// `bravebot --resume` needs in order to pick the same session back up. The terminal does
    /// the same at `crates/tui/src/app.rs`.
    ///
    /// `Err` is a record another process holds, which the window is not given (SESSION-38).
    pub fn resumed(
        project: &Path,
        record: &bravebot_session::sessions::Record,
        trust: TrustStore,
    ) -> Result<Self, bravebot_session::sessions::Held> {
        let handle = Handle::resuming(project, record, crate::FRONT, crate::agent_build())?;
        let mut state = Self {
            // None where the record's sitting had bypass on: `Record::trust_map` took the rules
            // back, and a directory with no rule would be reachable and vouched for by nothing.
            directories: record
                .restorable_directories()
                .iter()
                .filter_map(bravebot_session::sessions::RecordedDirectory::found)
                .collect(),
            handle: Some(handle),
            quarantine_off: record.quarantine_off,
            turns: record.turns,
            history: record.history.clone(),
            tokens: record.tokens,
            split: record.split,
            spend: record.spend.clone(),
            timing: record.timing.clone(),
            served: record.served.clone(),
            model: record.model.clone(),
            agent: record.agent.clone(),
            todos: record.todo_rows(),
            work: record.work,
            written: record
                .written
                .iter()
                .filter_map(bravebot_session::sessions::StoredPath::to_path)
                .collect(),
            asides: bravebot_session::sessions::recall(project, record).asides,
            rewind: bravebot_session::rewind::RewindStack::of(record.rewind_points(project)),
            first_prompt: Some(record.title.clone()),
            ..Self::blank(
                Conversation::restored(record.conversation.clone()),
                Answers::opening(trust, record.trusted_programs(project), Default::default()),
            )
        };
        // What the record left open, taken as the set the last turn ended with, so the first turn
        // here tells the planner of it (OPEN-6) and says the line only if it changes (OPEN-3). The
        // checkouts the record lists are not placed yet: `take_back_checkouts` counts them again
        // once they are.
        if let Ok(workspace) = bravebot_agent::Workspace::new(project) {
            // A goal is never recorded (GOAL-12), so a resumed chat has none.
            let loops = crate::open_loops::of(&state, &workspace, false);
            state.open_loops.ended_with(loops);
        }
        Ok(state)
    }

    /// The state a fork begins with: part of another session's conversation, and an id of its
    /// own.
    ///
    /// The handle is `Handle::begin` where [`State::resumed`] deliberately uses
    /// `Handle::resuming`, and that one line is the whole difference between a fork and a
    /// resume. Resuming keeps the record's id so a turn lands back in the session it was taken
    /// in; forking takes a new one so the session it came from is left exactly as it was. Get
    /// this backwards and the parent is silently rewritten with a shorter history — which is
    /// what `tests/interop.rs` pins from both directions.
    ///
    /// The handle is made by the caller rather than here, because making one that is safe to
    /// use is a question about every *other* session — see `Bridge::begin_unique`. It is made at
    /// all, rather than left for `save` to mint, so the caller can say what the fork's durable
    /// id is at once. It still writes nothing: like a session started fresh, a fork opened and
    /// abandoned leaves no record.
    ///
    /// `directories` comes from the parent for the reason `trust` does: the child inherits the
    /// rules, and a rule about a directory nothing can open is the half-grant upstream keeps both
    /// halves of. The parent is left as it was either way — opening a directory is reach, not a
    /// change to it.
    ///
    /// `turns` and `todos` come from the parent, cut to the same place the conversation was, so
    /// the turn numbering the transcript shows carries on rather than restarting under a history
    /// that already has some. `tokens` starts at nothing: the figure answers "what has this
    /// session cost me", and this one has not run yet.
    #[expect(
        clippy::too_many_arguments,
        reason = "each argument is parent session state the fork inherits, with one caller in bridge.rs and one test"
    )]
    pub fn forked(
        handle: Handle,
        before: Snapshot,
        trust: TrustStore,
        programs: TrustedPrograms,
        directories: Vec<bravebot_agent::ScratchDirectory>,
        turns: usize,
        todos: BTreeMap<usize, Vec<Row>>,
        first_prompt: Option<String>,
    ) -> Self {
        Self {
            directories,
            handle: Some(handle),
            turns,
            // The parent's boundaries are offsets into a conversation this one has cut, so none
            // are carried: the fork reads as the legacy shape, as it did before.
            history: None,
            tokens: 0,
            split: Default::default(),
            spend: BTreeMap::new(),
            timing: BTreeMap::new(),
            served: Vec::new(),
            model: None,
            todos,
            asides: Vec::new(),
            rewind: Default::default(),
            first_prompt,
            ..Self::blank(
                Conversation::restored(before),
                Answers::opening(trust, programs, Default::default()),
            )
        }
    }
}

/// What a person typed while a turn ran, for the turn to read at its next round boundary
/// (INPUT-10). The buffer is the one in `bravebot_agent`, which the terminal also uses.
pub use bravebot_agent::interjections::Interjections;

/// A turn in flight, from the dispatch thread's point of view.
///
/// It cannot see the work. It can stop it, and it can answer the one question the work is
/// allowed to ask.
pub struct Running {
    /// Fresh for every turn. Reusing one could cancel a turn before it started.
    pub cancel: Cancel,
    /// Where an approval goes. Dropping this end is what turns a departed front-end into
    /// a refusal, so it must not outlive the session.
    pub answers: Sender<Reply>,
    /// Which question is waiting, if any.
    pub pending: crate::turn::Pending,
    /// What a cancel names to stop this turn or run and nothing else (RPCVIEW-6). Never reused,
    /// unlike a turn number, which repeats after `session.rewind` and which a manifest run does
    /// not have.
    pub target: u64,
    /// Set by the worker on its way out.
    ///
    /// The dispatch thread needs to know a turn has ended without joining on it, and it
    /// must not learn this by probing the answer channel: sending anything down that to
    /// see whether it is still connected would deliver a real decision to a real write.
    pub finished: Arc<AtomicBool>,
    /// Lines typed into this turn, taken by the worker at a round boundary. A manifest run has
    /// none, because it plans before anything is read and never asks between rounds (MANIFEST-9).
    pub interjections: Option<Interjections>,
    /// What the turn's trail is told about the host clients that act on it (TRACE-7).
    pub actors: crate::turn::ActorNotes,
}

/// The next number for a turn or run to be stopped by. It counts across sessions, which is
/// harmless and keeps one source of numbers that nothing resets.
pub fn next_target() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    NEXT.fetch_add(1, Ordering::SeqCst) + 1
}

/// A [`Running`] together with the halves of it the worker thread keeps.
pub struct Started {
    /// What the session holds while the work runs.
    pub running: Running,
    /// The worker's end of the stop.
    pub cancel: Cancel,
    /// The worker's view of the question slot.
    pub pending: crate::turn::Pending,
    /// Where the worker receives answers.
    pub answers: Receiver<Reply>,
    /// The flag the worker sets on its way out.
    pub finished: Arc<AtomicBool>,
    /// What a cancel names to stop this work, the same number [`Running::target`] holds.
    pub target: u64,
    /// The worker's end of [`Running::interjections`].
    pub interjections: Interjections,
    /// The same notes [`Running::actors`] holds.
    pub actors: crate::turn::ActorNotes,
}

/// Who sent an answer: a connection that is not a device, or a device, which may not answer a
/// question a device is not offered ([`crate::device_view`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Replier {
    #[default]
    Local,
    Device,
}

/// What became of an answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Answered {
    Applied,
    /// The question is unknown, already answered, or of another kind.
    NotWaiting,
    /// A device answered a question it is not offered, which stays waiting.
    NotOffered,
}

impl Running {
    /// A turn or run beginning: a fresh stop, answer channel, question slot, finished flag and
    /// target. Nothing is reused from earlier work, since a reused stop could cancel work before
    /// it started and a reused channel could deliver yesterday's answer to today's question.
    pub fn start() -> Started {
        let cancel = Cancel::new();
        let (answers_tx, answers_rx) = mpsc::channel();
        let pending: crate::turn::Pending = Arc::new(Mutex::new(None));
        let finished = Arc::new(AtomicBool::new(false));
        let target = next_target();
        let interjections = Interjections::default();
        let actors = crate::turn::ActorNotes::default();
        let running = Running {
            cancel: cancel.clone(),
            answers: answers_tx,
            pending: Arc::clone(&pending),
            target,
            finished: Arc::clone(&finished),
            interjections: Some(interjections.clone()),
            actors: actors.clone(),
        };
        Started {
            running,
            cancel,
            pending,
            answers: answers_rx,
            finished,
            target,
            interjections,
            actors,
        }
    }

    /// Hand the turn a line the person typed while it runs, and say whether it will be read.
    ///
    /// `false` for work that has ended, work that is being stopped, and work that never asks
    /// between rounds. The caller then has a turn of its own to make of the line, which is what
    /// INPUT-10 says becomes of one the turn does not take. A `true` is not a promise: a turn that
    /// answers without another round ends with the line unread, and the `turn.interjected` event is
    /// what says it was.
    pub fn interject(&self, said: String) -> bool {
        let reading = !self.is_finished() && !self.cancel.is_cancelled();
        self.interjections
            .as_ref()
            .is_some_and(|waiting| waiting.offer(reading, said).is_ok())
    }

    /// Answer the question that is waiting, if this is an answer to that question.
    ///
    /// Both halves have to match. The id makes an approval single-use, and the kind makes
    /// it an approval of the thing that was actually shown: a front-end answering a write
    /// while a run is outstanding would otherwise have its yes applied to the run, since
    /// the ids agree and nothing else is looking.
    ///
    /// Returns whether the answer was applied. A `false` is not a retryable failure: the
    /// question is unknown, already answered, or of another kind entirely.
    pub fn answer(&self, request: u64, reply: Reply) -> bool {
        self.answer_with(request, reply, || {})
    }

    /// Publish the consumed question before waking the worker that can ask the next one.
    pub fn answer_with(&self, request: u64, reply: Reply, consumed: impl FnOnce()) -> bool {
        self.answer_from(request, reply, Replier::Local, consumed) == Answered::Applied
    }

    /// As [`Running::answer_with`], from `replier`. A device's answer to a
    /// question only a connection that is not a device may answer is refused, under the lock that
    /// registers the question, so it cannot land before the host has recorded the question as one
    /// the device was not offered.
    pub fn answer_from(
        &self,
        request: u64,
        reply: Reply,
        replier: Replier,
        consumed: impl FnOnce(),
    ) -> Answered {
        let Ok(mut pending) = self.pending.lock() else {
            return Answered::NotWaiting;
        };
        let Some(question) = *pending else {
            return Answered::NotWaiting;
        };
        if question.id != request || question.kind != reply.kind() {
            return Answered::NotWaiting;
        }
        if question.local_only && replier == Replier::Device {
            return Answered::NotOffered;
        }
        // Cleared here as well as in the confirmer, so a second reply racing the first
        // finds nothing to answer whichever of them gets the lock first.
        *pending = None;
        drop(pending);
        consumed();
        if self.answers.send(reply).is_ok() {
            Answered::Applied
        } else {
            Answered::NotWaiting
        }
    }

    /// Whether the work has ended.
    pub fn is_finished(&self) -> bool {
        self.finished.load(Ordering::Acquire)
    }

    /// Refuse whatever is waiting, because nobody is going to answer it.
    ///
    /// Called when a session closes or the process ends. Dropping the sender would have
    /// the same effect, since the confirmer treats a closed channel as a refusal, but
    /// saying it outright does not depend on when a drop happens to run.
    pub fn refuse_pending(&self) {
        self.refuse_pending_with(|_| {});
    }

    /// As [`Self::refuse_pending`], and publish the refused question's number before waking the
    /// worker, as an answer does ([`Self::answer_with`]).
    pub fn refuse_pending_with(&self, refused: impl FnOnce(u64)) {
        self.refuse_pending_unless(&[], refused);
    }

    /// As [`Self::refuse_pending_with`], leaving waiting a question whose kind is among `kinds`.
    pub fn refuse_pending_unless(&self, kinds: &[crate::turn::Kind], refused: impl FnOnce(u64)) {
        let Ok(mut pending) = self.pending.lock() else {
            return;
        };
        let Some(question) = pending.take_if(|question| !kinds.contains(&question.kind)) else {
            return;
        };
        // The lock is held through the refusal, so the worker cannot leave its wait and register
        // another question that this refusal would then answer. Publishing under it takes the
        // update lock in the order `ask` does.
        refused(question.id);
        // Refused in the shape of the question that was asked, so the worker's own
        // match arm accepts it. A `Write` sent at a waiting run would be discarded as
        // a mismatch and the turn would block until the channel dropped instead.
        let _ = self.answers.send(question.kind.refusal());
    }
}

impl Running {
    /// Refuse the question waiting where only a connection that is not a device may answer it and
    /// its kind is not among `local`, the kinds such connections can still answer, with its number
    /// published first as [`Running::refuse_pending_unless`] does. Any other question stays waiting.
    pub fn refuse_local_only_unless(&self, local: &[crate::turn::Kind], refused: impl FnOnce(u64)) {
        let Ok(mut pending) = self.pending.lock() else {
            return;
        };
        let Some(question) =
            pending.take_if(|question| question.local_only && !local.contains(&question.kind))
        else {
            return;
        };
        refused(question.id);
        self.answers.send(question.kind.refusal()).ok();
    }
}

/// From now on only `kinds` can be answered, and the question `running` waits on is refused if
/// its kind is not among them, with its number published first as [`Running::refuse_pending_with`]
/// does. A question whose kind is still answerable stays waiting.
pub fn narrow(
    answerers: &crate::answerers::Answerers,
    running: Option<&Running>,
    kinds: &[crate::turn::Kind],
    refused: impl FnOnce(u64),
) {
    // First, so that a question registered from here on is refused when it is asked, and one
    // registered just before is where the refusal below finds it. Where the set cannot be written
    // no question is answerable either, so the waiting one is refused whatever its kind.
    let kinds = match answerers.only(kinds) {
        Ok(()) => kinds,
        Err(_) => &[],
    };
    if let Some(running) = running {
        running.refuse_pending_unless(kinds, refused);
    }
}

/// What the tests of the desktop's account sessions read: the identifier of the session each turn
/// and each manifest run was built in, in the order they began.
///
/// Recorded by [`crate::bridge`]'s worker and [`crate::manifest`]'s walk at the point they hand the
/// task they built to the agent, so a task built outside the session says so here. The agent sends
/// the identifier to a host that is a constant, which no test of this crate can stand a server in
/// for. A test that reads it runs in a process of its own (`in_isolated_profile`), so what it reads
/// is what that test did.
#[cfg(test)]
pub(crate) mod built_in {
    use std::sync::Mutex;

    static SEEN: Mutex<Vec<(&'static str, String)>> = Mutex::new(Vec::new());
    static LEVELS: Mutex<Vec<(&'static str, Option<&'static str>)>> = Mutex::new(Vec::new());

    /// Note the effort level a `kind` of work was built asking for.
    pub(crate) fn record_level(kind: &'static str, level: Option<bravebot_session::store::Effort>) {
        if let Ok(mut levels) = LEVELS.lock() {
            levels.push((kind, level.map(bravebot_session::store::Effort::as_str)));
        }
    }

    /// Every level recorded so far.
    pub(crate) fn levels() -> Vec<(&'static str, Option<&'static str>)> {
        LEVELS
            .lock()
            .map(|levels| levels.clone())
            .unwrap_or_default()
    }

    /// Note that a `kind` of work, `"turn"` or `"manifest"`, was built in the session `identifier`.
    pub(crate) fn record(kind: &'static str, identifier: &str) {
        if let Ok(mut seen) = SEEN.lock() {
            seen.push((kind, identifier.to_string()));
        }
    }

    /// Everything recorded so far.
    pub(crate) fn seen() -> Vec<(&'static str, String)> {
        SEEN.lock().map(|seen| seen.clone()).unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// CHATGPT-10: two sessions open in one process are two sessions to the account, so neither
    /// takes the other's share of the service's cache. The regression it rejects is an identifier
    /// for the process, which is what every session carried before it had one of its own.
    #[test]
    fn two_sessions_open_in_one_process_carry_identifiers_of_their_own() {
        let first = State::fresh(TrustStore::new("/work"));
        let second = State::fresh(TrustStore::new("/work"));

        assert_ne!(first.account.identifier(), second.account.identifier());
    }

    /// OPEN-6: a session resumed on the desktop carries on the work record and the written files
    /// its record kept, so the next save writes them back rather than a record that did nothing.
    /// The regression it rejects is a resume that starts both empty, as `blank` does.
    #[test]
    fn a_resumed_session_carries_the_work_and_the_files_its_record_kept() {
        if !crate::bridge::test_profile::in_isolated_profile() {
            return;
        }
        let project = crate::bridge::test_profile::project("resumed-work");
        std::fs::create_dir_all(&project).unwrap();
        let written = project.join("notes.md");
        let mut conversation = Conversation::new();
        conversation.push(bravebot_aichat::protocol::Message::user("work"));
        let record: bravebot_session::sessions::Record =
            serde_json::from_value(serde_json::json!({
                "id": "resumed-work", "directory": project, "title": "work",
                "started": 1, "updated": 1,
                "conversation": conversation.snapshot(),
                "work": { "writes": 2, "commands": 0 },
                "written": [written],
            }))
            .unwrap();

        let state = State::resumed(&project, &record, TrustStore::new(&project)).unwrap();

        assert_eq!(state.work, record.work);
        assert_eq!(state.work.writes, 2);
        assert_eq!(state.written, vec![written]);
    }

    /// OPEN-3: a resumed session takes the set its record leaves open as already shown, so its
    /// first desktop turn does not repeat a set that turn did not change. The regression it rejects
    /// is a resume that leaves the set the last turn ended with empty, which says the unbuilt
    /// changes again.
    #[test]
    fn a_resumed_session_starts_with_the_loops_its_record_left_as_shown() {
        if !crate::bridge::test_profile::in_isolated_profile() {
            return;
        }
        let project = crate::bridge::test_profile::project("resumed-loops");
        std::fs::create_dir_all(&project).unwrap();
        let mut conversation = Conversation::new();
        conversation.push(bravebot_aichat::protocol::Message::user("work"));
        let record: bravebot_session::sessions::Record =
            serde_json::from_value(serde_json::json!({
                "id": "resumed-loops", "directory": project, "title": "work",
                "started": 1, "updated": 1,
                "conversation": conversation.snapshot(),
                "work": { "writes": 1, "commands": 0 },
            }))
            .unwrap();

        let mut state = State::resumed(&project, &record, TrustStore::new(&project)).unwrap();

        let changed = state
            .open_loops
            .ended_with(bravebot_agent::open_loops::Loops {
                unbuilt_changes: true,
                ..Default::default()
            });
        assert!(
            !changed,
            "the resume did not take the record's set as shown"
        );
    }
}
