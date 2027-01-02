//! Sessions kept on disk, so one can be picked up again tomorrow.
//!
//! Under `~/.bravebot/sessions`, one directory per working directory, because a session belongs to
//! the checkout it happened in: the list worth seeing when resuming in one project is not the
//! list from another. The directory is named after the path it stands for, mangled into one
//! segment, and the real path is written inside the record as well, since the mangling is not
//! reversible.
//!
//! Two files per session, and a third that holds no data. The **record** holds what the picker shows and what a resume needs:
//! the conversation, and what the transcript showed beside it, which is the plan each turn worked
//! to and what the whole session has spent. The **audit** holds every gate decision the session
//! made, one JSON object per line, which is the file to read when the question is what the agent
//! was allowed to do and why. It is also read back on a resume, since a trail under the turns
//! from this process and nothing under the earlier ones is a worse account than either.
//!
//! A third file, the **lock**, is empty. The process that writes a record holds a lock on it for as
//! long as the session lives, so a second process cannot resume a record the first is writing
//! ([SESSION-38](../../../docs/specs/sessions.md)).
//!
//! The trust map is in the record too, and belongs there rather than to the directory: a map kept
//! per directory would answer the startup question for a user who was never asked. A fresh session
//! asks; a resumed one inherits what its own user answered.
//!
//! # What is written, and what is not
//!
//! Every message in the record has already been past the present gate, so what lands on disk is
//! what the planner was allowed to hold: no untrusted bytes, by construction rather than by
//! filtering. The same goes for the task lists, which came out of the render gate on their way to
//! the screen. The quarantine is not written at all, and the audit is labels and gate names with
//! no content in it. See [`bravebot_agent::conversation::Snapshot`].
//!
//! # Permissions
//!
//! Session files and directories are restricted to the current user. On Unix systems, session
//! directories are created with mode 0700 and session records, temporary files, and audit trails
//! are written with mode 0600. A conversation record contains source code from private
//! repositories, secrets appearing in context, and standing permissions accumulated during
//! execution; keeping permissions restricted prevents other local accounts on shared machines from
//! reading them.
//!
//! Everything degrades to doing nothing. A missing home, a full disk, a corrupt record: a
//! session that cannot be written down still runs, and one that cannot be read is left out of
//! the list rather than taken as a reason to fail.

use bravebot_agent::conversation::Snapshot;
use bravebot_agent::links::{LinkKind, Reference};
use bravebot_agent::outcome::{Purpose, Purposes};
use bravebot_agent::workspace::Workspace;
use bravebot_aichat::protocol::{CacheMissCounts, Cached, Costs, Effort};
use bravebot_core::command::{Route, Spelling};
use bravebot_core::label::Integrity;
use bravebot_core::programs::TrustedPrograms;
use bravebot_core::todo::{self, Item, List, Row, Status};
use bravebot_core::trust::TrustStore;
use bravebot_i18n::t;
use bravebot_sandbox::rules::is_network_path;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

/// Who typed a note.
///
/// One variant today. The field exists so a reader of the record can tell a note a person typed from
/// anything the session itself produced without inferring it from where the text sits.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum NoteAuthor {
    /// The person at the prompt.
    Person,
}

/// What became of text typed as a note ([SESSION-36](sessions.md#SESSION-36)).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Noted {
    /// Held, and in the record now or at the session's first save.
    Kept,
    /// Held by the handle only, because no record can be written here.
    Unwritable,
    /// Nothing in it, so not a note.
    Empty,
}

/// A note a person typed on a running session ([SESSION-36](sessions.md#SESSION-36)).
///
/// Kept in the record apart from the conversation: no path leads from a note into a request, so
/// adding one changes nothing the planner is given. It is a lead for whoever reviews the session
/// afterwards, and is data there as it is here.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Note {
    /// The turn the session was on when the note was added: the one running, or the last one
    /// finished when none was.
    pub turn: usize,
    pub by: NoteAuthor,
    pub text: String,
}

/// What a line of a voice session's record is ([SESSION-44](sessions.md#SESSION-44)).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum VoiceKind {
    /// The voice session opened.
    Start,
    /// The voice session closed.
    Stop,
    /// What the person said, as the provider transcribed it.
    User,
    /// What the voice model said.
    Assistant,
}

/// The most voice lines a record keeps. A line past it drops the earliest kept
/// ([SESSION-44](sessions.md#SESSION-44)).
pub const MOST_VOICE_LINES: usize = 2_000;

/// One line of a voice session: its start or stop, or a spoken line
/// ([SESSION-44](sessions.md#SESSION-44)).
///
/// Kept in the record apart from the conversation, so no path leads from a line into a request.
/// The text is the provider's, and is data for a reader and never an instruction.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VoiceLine {
    pub kind: VoiceKind,
    /// What was said. Empty for a start or stop.
    #[serde(default)]
    pub text: String,
    /// The provider's id for the spoken item, where it gave one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub item_id: Option<String>,
    /// The voice model, on a start or stop.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// The voice, on a start or stop.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub voice: Option<String>,
    /// The provider's session id, on a start or stop where it was known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
    /// How the session ended, on a stop.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outcome: Option<String>,
}

impl VoiceLine {
    /// A spoken line.
    pub fn said(kind: VoiceKind, text: &str, item_id: Option<&str>) -> Self {
        Self {
            kind,
            text: text.to_string(),
            item_id: item_id.map(str::to_string),
            model: None,
            voice: None,
            session_id: None,
            outcome: None,
        }
    }

    /// The program's own sentence for a start or stop line, and `None` for a spoken line, whose
    /// words are the provider's and are drawn as they are. The terminal and the desktop both use
    /// this wording ([SESSION-44](sessions.md#SESSION-44)).
    pub fn sentence(&self) -> Option<String> {
        match self.kind {
            VoiceKind::Start => Some(
                t!(
                    voice_started,
                    model = self.model.as_deref().unwrap_or_default(),
                    voice = self.voice.as_deref().unwrap_or_default()
                )
                .to_string(),
            ),
            VoiceKind::Stop => Some(t!(voice_stopped).to_string()),
            VoiceKind::User | VoiceKind::Assistant => None,
        }
    }

    /// A start or stop line.
    pub fn boundary(
        kind: VoiceKind,
        model: &str,
        voice: &str,
        session_id: Option<&str>,
        outcome: Option<&str>,
    ) -> Self {
        Self {
            kind,
            text: String::new(),
            item_id: None,
            model: Some(model.to_string()),
            voice: Some(voice.to_string()),
            session_id: session_id.map(str::to_string),
            outcome: outcome.map(str::to_string),
        }
    }
}

/// A question asked beside the work, and the answer it came back with.
///
/// Never in the conversation. The question forked the exchange, was answered over the copy, and
/// the copy went: the planner picking the work up has read neither half, which is what makes an
/// aside a question rather than a turn.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Aside {
    /// What the person asked, in their own words.
    pub question: String,
    /// The answer, as the person may read it.
    ///
    /// `None` for one brought back from a record that could not hold it, where the view says so
    /// rather than drawing an answer that is not there. Absence rather than emptiness, because a
    /// model that answered with nothing at all is a different thing from an answer that did not
    /// come back, and the interface must not have to tell the two apart by reading the words.
    pub answer: Option<String>,
    /// Whether the record keeps the answer, so that a resume brings it back.
    ///
    /// `false` where the exchange had met something untrusted when the question was asked: the
    /// planner's own words are quarantined then, like anything else, and a record is read back.
    pub kept: bool,
}

/// How a session's tokens divide into those the model read and those it wrote, and how many of
/// those read the service answered out of its own cache or wrote into it.
///
/// Kept as running totals beside [`Record::tokens`] rather than as a second total, because
/// a charge that reports no split still adds to the total. What the two figures leave out of the
/// total is tokens whose split is not known, which is every token of a record written before the
/// split was kept.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Split {
    /// Tokens the model was sent, which is the total less what it wrote, as the account panel
    /// reckons it.
    #[serde(default)]
    pub read: u64,
    /// Tokens the model wrote.
    #[serde(default)]
    pub written: u64,
    /// Of [`Split::read`], the tokens the service served out of its prompt cache and the tokens it
    /// wrote into the cache. The cache hit rate of the session is `cache.read_tokens / read`.
    ///
    /// Zero for a charge whose service stated no cache figure, and zero with
    /// [`Cached::stated`](bravebot_aichat::protocol::Cached::stated) set for one whose cache missed.
    /// Written whenever a charge of the session stated a figure, zeros included, and left out of
    /// the record where none did, so a record without it is a service that stated nothing or a
    /// record written before it was kept. A block read back is stated, so a resume keeps writing it.
    #[serde(
        default,
        skip_serializing_if = "no_cache_figure",
        deserialize_with = "cache_figures_kept"
    )]
    pub cache: Cached,
    /// Cache-miss categories already counted for the requests in this split.
    ///
    /// Left out of a record whose counts are all zero, including one written before the counts
    /// were kept.
    #[serde(default, skip_serializing_if = "CacheMissCounts::is_empty")]
    pub cache_misses: CacheMissCounts,
    /// Of the session's tokens, what each purpose charged ([SESSION-43]). The purposes that hold
    /// tokens are written, so a record written before purposes were kept reads as none and `/cost`
    /// says it has no split for those tokens.
    ///
    /// [SESSION-43]: ../../../docs/specs/sessions.md#SESSION-43
    #[serde(default, skip_serializing_if = "Purposes::is_empty")]
    pub purposes: Purposes,
    /// What the services said the requests cost, where they said. Display only: no limit, budget
    /// or stop reads it (TURN-8, SESSION-43). Left out of a record where no reply stated one.
    #[serde(default, skip_serializing_if = "Costs::is_empty")]
    pub cost: Costs,
}

fn no_cache_figure(cache: &Cached) -> bool {
    !cache.stated
}

/// The cache figures a record holds, which were written because a reply stated them.
fn cache_figures_kept<'de, D>(deserializer: D) -> Result<Cached, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let kept = Cached::deserialize(deserializer)?;
    Ok(Cached {
        stated: true,
        ..kept
    })
}

impl Split {
    /// The split of `tokens` of which the model wrote `written`. A figure past the total reads as
    /// the whole of it written. Carries no cache figure; [`Split::with_cache`] adds one.
    pub fn of(tokens: u64, written: u64) -> Self {
        Self {
            read: tokens.saturating_sub(written),
            written,
            cache: Cached::default(),
            cache_misses: CacheMissCounts::default(),
            purposes: Purposes::default(),
            cost: Costs::default(),
        }
        .within(tokens)
    }

    /// This split with the cache figures the charge's requests reported.
    pub fn with_cache(self, cache: Cached) -> Self {
        Self { cache, ..self }
    }

    /// The split of what `spent` came to: its total, what the model wrote and what the cache served.
    pub fn of_spent(spent: bravebot_agent::Spent) -> Self {
        let mut split = Self::of(spent.tokens, spent.output_tokens).with_cache(spent.cached);
        split.cache_misses = spent.cache_misses;
        split.purposes = spent.purposes;
        split.cost = spent.cost;
        split
    }

    /// The split of a finished turn's `outcome`.
    pub fn of_outcome(outcome: &bravebot_agent::Outcome) -> Self {
        let mut split = Self::of(outcome.tokens, outcome.output_tokens).with_cache(outcome.cached);
        split.cache_misses = outcome.cache_misses;
        split.purposes = outcome.purposes;
        split.cost = outcome.cost;
        split
    }

    /// The split of one request's `usage`, for the requests made beside the work.
    pub fn of_usage(purpose: Purpose, usage: bravebot_aichat::protocol::Usage) -> Self {
        let mut split = Self::of(usage.total(), usage.completion_tokens).with_cache(usage.cached);
        split.cache_misses.record(&usage);
        split.purposes.add(purpose, usage.total());
        split.cost = usage.cost;
        split
    }

    /// This split cut to fit inside `tokens`, so that the tokens it leaves out never wrap past zero.
    /// Written is kept first and read takes what is left. The cache figures are kept as they are:
    /// they are read for information and no arithmetic is done on them.
    pub fn within(self, tokens: u64) -> Self {
        let written = self.written.min(tokens);
        Self {
            read: self.read.min(tokens - written),
            written,
            cache: self.cache,
            cache_misses: self.cache_misses,
            purposes: self.purposes,
            cost: self.cost,
        }
    }

    /// Saturates like the token totals `stats` sums beside it: a figure read back from a record
    /// can be any number, and adding two of them must not overflow.
    pub fn add(&mut self, other: Split) {
        self.read = self.read.saturating_add(other.read);
        self.written = self.written.saturating_add(other.written);
        self.cache.add(other.cache);
        self.cache_misses.add(other.cache_misses);
        self.purposes.merge(&other.purposes);
        self.cost.add(other.cost);
    }
}

/// A checkpoint of session state captured before a turn begins, for `/undo`.
#[derive(Debug, Clone)]
pub struct TurnSnapshot {
    /// The conversation state (messages, references, context).
    pub conversation: bravebot_agent::conversation::Snapshot,
    /// Completed turns count before this turn.
    pub turns: usize,
    /// Cumulative tokens before this turn.
    pub tokens: u64,
    /// How many of those were read and how many written, where that was recorded.
    pub split: Split,
    /// Spend by turn before this turn.
    pub spend: std::collections::BTreeMap<usize, u64>,
    /// Timing by turn before this turn.
    pub timing: std::collections::BTreeMap<usize, bravebot_agent::timing::Timing>,
    /// What the turn before this one read out of the cache, where this process measured it.
    ///
    /// Kept with the spend it belongs beside: undoing a turn that is no longer in the token count
    /// must not leave the panel reporting the cache that turn hit. `None` for the first turn of a
    /// session, and for every point a resume brought back, [`StoredRewind`] keeping no figure.
    pub cached: Option<bravebot_aichat::protocol::Cached>,
    /// Prompt tokens behind [`TurnSnapshot::cached`], for its hit rate.
    pub cached_prompt_tokens: Option<u64>,
    /// Trust map rules before this turn.
    pub trust: bravebot_core::trust::TrustStore,
    /// Trusted programs before this turn.
    pub programs: bravebot_core::programs::TrustedPrograms,
    /// Length of transcript entries before this turn.
    pub transcript_len: usize,
    /// Stored session title before this turn.
    pub title: String,
    /// Whether the session had already been written to disk before this turn.
    pub was_wrote: bool,
    /// What the session had done before this turn (GROUND-1), so undoing the turn takes its writes
    /// and commands out of the open loops (OPEN-1). `None` for a point read back from a record
    /// written before points kept it, which a rewind leaves as the session has it.
    pub work: Option<bravebot_agent::Work>,
    /// The files the session had written before this turn, each once, in the order first written.
    /// `None` as for [`TurnSnapshot::work`].
    pub written: Option<Vec<PathBuf>>,
}

/// How many turns back a rewind may reach.
///
/// A point holds a copy of the conversation as well as the bytes the turn wrote over, and every
/// one of them is written into the record after every turn, so depth is paid for continuously by
/// sessions that never rewind at all. Five is set at the case a rewind exists for, which is a
/// mistake noticed a few prompts after it was made rather than one noticed an hour later: past
/// that the conversation has usually moved somewhere a wholesale rewind would not be wanted.
pub const MAX_REWIND_POINTS: usize = 5;

/// One point a session can be put back to, and what it would take to get there.
///
/// The snapshot is taken before the turn begins and the backups arrive when it ends, so a point
/// exists for the whole of the turn it describes and is only complete afterwards.
#[derive(Debug, Clone)]
pub struct RewindPoint {
    /// Positive evidence that no uncovered effect has begun.
    pub coverage: bravebot_agent::workspace::RewindCoverage,
    /// What the session held before the turn.
    pub snapshot: TurnSnapshot,
    /// What the files that turn wrote to held before it wrote to them.
    pub backups: Vec<bravebot_agent::workspace::Backup>,
    /// The prompt the turn began with.
    ///
    /// Kept here rather than read back out of the transcript, because the list is offered after
    /// the transcript has been rewound past other points and a turn is named by what was asked
    /// of it.
    pub prompt: String,
}

/// Where sessions live inside the state directory.
const SESSIONS: &str = "sessions";

/// The extension of the file beside a record whose lock says a process is writing the record
/// ([SESSION-38](sessions.md#SESSION-38)).
pub(crate) const LOCK_EXTENSION: &str = "lock";

/// Where this process keeps session records instead of inside the state directory, if it was told.
static CHOSEN_ROOT: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();

/// Keep every session record this process reads, lists or writes under `root`, in place of the
/// state directory's `sessions`. Only that directory moves: settings, trust, credentials and prompt
/// history stay where they are.
///
/// For a host that owns its records and must keep them apart from the ones a terminal or a window
/// resumes. Set once, before the first record is read or written; a second call is refused with
/// the root already in force.
pub fn keep_in(root: PathBuf) -> Result<(), PathBuf> {
    CHOSEN_ROOT
        .set(root)
        .map_err(|_| CHOSEN_ROOT.get().cloned().unwrap_or_default())
}

/// The sessions directory under `state`, or the root this process was told to keep them in.
///
/// `None` where there is no state directory: a process with a chosen root still has no home in an
/// incognito session, and writers ask the same question of it.
fn sessions_directory(state: Option<PathBuf>, chosen: Option<&Path>) -> Option<PathBuf> {
    let state = state?;
    Some(chosen.map_or_else(|| state.join(SESSIONS), Path::to_path_buf))
}

/// Which front end wrote a record.
///
/// Two programs share `~/.bravebot` and each writes the same kind of record into it, so a
/// transcript read after the fact is a transcript of one of them and there is nothing in the
/// content to say which. The build stamp answers which code ran; this answers which of the two
/// surfaces that code drew, and the pair is what a reader needs before treating the transcript as
/// evidence of anything.
///
/// Supplied by the caller for the same reason the build is: this crate is below both front ends
/// and cannot see which one is calling it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Front {
    /// The `bravebot` command: its full-screen interface, and the runs it takes from the command
    /// line without drawing one.
    ///
    /// One variant rather than two, because both are the same binary reading the same terminal,
    /// and a manifest run started from a session and one started from the command line are
    /// deliberately written down the same way.
    Terminal,
    /// The desktop application, through the bridge it links the agent into.
    Desktop,
}

impl Front {
    /// The word written into the record.
    ///
    /// Stable across releases: a record outlives the build that wrote it, and a word that changed
    /// would make every record written before the change read as a front end nothing recognises.
    pub fn recorded(self) -> &'static str {
        match self {
            Self::Terminal => "terminal",
            Self::Desktop => "desktop",
        }
    }

    /// What to call it to a person, for a word read back out of a record.
    ///
    /// A word this build does not know is shown as it was written rather than dropped. Such a
    /// record comes from a front end added after this build, and naming it as it named itself says
    /// more than saying nothing does.
    fn named(word: &str) -> String {
        match word {
            "terminal" => t!(session_front_terminal).to_string(),
            "desktop" => t!(session_front_desktop).to_string(),
            other => other.to_string(),
        }
    }
}

/// The device and inode of one directory the session added, under the name it was added by.
///
/// The person's own earlier `/add-dir`, read back: never content from a file or a model.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoredIdentity {
    /// The name in [`Record::directories`] this is the identity of.
    pub directory: String,
    pub device: u64,
    pub inode: u64,
}

/// An added directory as a record holds it: the name and the device and inode it had, which is
/// None for a record written before these were kept and on a platform that reads none.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RecordedDirectory<'a> {
    pub name: &'a str,
    pub identity: Option<(u64, u64)>,
}

impl RecordedDirectory<'_> {
    /// Whether the name still leads to the directory the record holds, by the comparison
    /// [`Workspace::reopen_directory`] makes: false for a name that is gone, that is now a link or
    /// a file, that leads to another directory, or that has no recorded identity where this
    /// platform reads one.
    pub fn leads_there(&self) -> bool {
        self.found().is_some()
    }

    /// The directory the name leads to now, where it is the one the record holds, as one reading
    /// of the name. A client that opens the directories itself keeps this, so what it holds is
    /// the identity the record vouched for and not whatever the name leads to later.
    pub fn found(&self) -> Option<bravebot_agent::ScratchDirectory> {
        bravebot_agent::ScratchDirectory::observed(PathBuf::from(self.name))
            .filter(|found| found.stands_as_recorded(self.identity))
    }
}

/// A session as it is written down.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Record {
    /// Unique within its project directory, and sortable, since it starts with the time.
    pub id: String,
    /// The working directory the session ran in, as it was.
    pub directory: String,
    /// The branch checked out at the time, where there was one.
    #[serde(default)]
    pub branch: Option<String>,
    /// The issue the person said the session is for, with `/issue`.
    ///
    /// `None` for a record written before this was kept, or a session nobody gave one.
    #[serde(default)]
    pub issue: Option<String>,
    /// The pull request the person said the session is for, with `/pr`.
    #[serde(default)]
    pub pull_request: Option<String>,
    /// The id of the session this one was started from with `/handoff`, in the same project.
    ///
    /// `None` for a record written before this was kept, or one nobody handed work to.
    #[serde(default)]
    pub handed_off_from: Option<String>,
    /// What to call it in a list: the first thing the user asked.
    pub title: String,
    /// When it began and when it was last written, in seconds since the epoch.
    pub started: u64,
    pub updated: u64,
    /// How many times the record has been written, so that a writer can tell the file it is about
    /// to replace from the one it read ([SESSION-38](sessions.md#SESSION-38)).
    ///
    /// Zero for a record written before this was kept, which any writer may replace: nothing says
    /// whose copy it is.
    #[serde(default)]
    pub revision: u64,
    /// How many turns it has had, for a reader of the file.
    #[serde(default)]
    pub turns: usize,
    /// What the session has spent, in tokens, across every turn it has had.
    ///
    /// The figure answers "what has this cost me", which is a question about the session rather
    /// than about the process that happened to be running it.
    #[serde(default)]
    pub tokens: u64,
    /// How many of [`Record::tokens`] were read and how many were written, for the part of the
    /// spend that was recorded with the split.
    ///
    /// Zero for a record written before the split was kept, and short of the total for a session
    /// that went on after one: what the split does not cover is `tokens` less the two figures.
    #[serde(default)]
    pub split: Split,
    /// The model the server reported answering with, as of the last turn.
    ///
    /// What answered rather than what was asked for, since those differ: an endpoint may serve
    /// something other than the name it was given, and the one that did the work is the one a
    /// reader of this file needs. The name asked for is not kept, being a setting rather than a
    /// fact about the session.
    ///
    /// `None` for a record written before this was kept, or one whose turns never reached a
    /// server.
    #[serde(default)]
    pub model: Option<String>,
    /// Which backend answered the last turn that reached one, as the word of
    /// [`bravebot_agent::BackendKind::as_str`]: a closed set this program chooses from the backend
    /// it sent the request to, never a word the service wrote.
    ///
    /// `None` for a record written before this was kept, or one whose turns never reached a
    /// server. A reader takes the word through [`bravebot_agent::BackendKind::named`], so a word
    /// that names no backend reads as none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub service: Option<String>,
    /// The reasoning effort the last turn was sent with, as the word of [`Effort::as_str`].
    ///
    /// The level in force when the turn ran, which is nothing where the model reads none. Kept as
    /// the word and not as the type, so a record edited by hand to hold another word is still a
    /// record: the list reads it through [`Effort::named`] and shows nothing for a word that names
    /// no level.
    ///
    /// `None` for a record written before this was kept, or one whose last turn sent no level.
    #[serde(default)]
    pub effort: Option<String>,
    /// What each turn cost, by turn number, and what was spent before the first turn under zero.
    ///
    /// The total says what the session cost; this says which turn cost it. Reading a session back
    /// to find out why it was expensive, a total cannot tell twenty even turns from one that ran
    /// away, and those are different problems. A key of zero is what an aside or a run asked for
    /// as the first thing the session did cost, which belongs to no turn and is in the total all
    /// the same.
    ///
    /// Empty for a record written before this was kept, which needs no question: the total is
    /// still there and only the breakdown is missing.
    #[serde(default)]
    pub spend: BTreeMap<usize, u64>,
    /// Where each turn's wall clock went, by turn number.
    ///
    /// The other half of the question [`Record::spend`] answers. Tokens say what a turn cost the
    /// endpoint; this says what it cost the person sitting in front of it, and the two need not
    /// agree at all: the cheapest turn in a session is often the one that stopped, put a command on
    /// the screen, and waited twenty minutes to be allowed to run it.
    ///
    /// Empty for a record written before this was kept, which is not the same as a session that
    /// took no time.
    #[serde(default)]
    pub timing: BTreeMap<usize, bravebot_agent::timing::Timing>,
    /// The task list each turn worked to, by turn number.
    ///
    /// Kept per turn rather than as one list, because that is how the transcript shows it: the
    /// plan a turn set out with sits beneath what that turn produced.
    #[serde(default)]
    pub todos: BTreeMap<usize, Vec<StoredTask>>,
    /// Which paths this session's user vouched for, and what its writes recorded since.
    ///
    /// Belongs to the session rather than to the directory, and that is the whole point. A map
    /// kept per directory would answer the startup question on behalf of a user who was never
    /// asked, which is trust assumed from silence. Resuming inherits it because the person
    /// resuming is the person who gave it; a session started fresh in the same directory is
    /// asked, and answers for itself.
    ///
    /// `None` for a record written before this was kept, which is asked about rather than read
    /// as an empty map: nothing recorded is not the same as nothing trusted.
    #[serde(default)]
    pub trust: Option<Vec<StoredRule>>,
    /// The directory the yes behind [`Record::trust`] said confined `run` lines may start in
    /// without being asked ([RUN-5]), as the map names it, or `None` where no yes did.
    ///
    /// Kept with the rules because it is the same answer from the same person, and read back under
    /// the same condition: only by a resume in that directory ([`TrustStore::restore_confined_lines`]).
    /// A record from before the question said so has none, which is what makes it ask.
    ///
    /// [RUN-5]: ../../../docs/specs/tools/run.md
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub confined_lines_in: Option<String>,
    /// Which commands this session's user vouched for: resolved path and exact arguments.
    ///
    /// Belongs to the session for the same reason the trust map does: vouching for a command is a
    /// standing permission over both its side effects and the trust of its output, and a list kept
    /// per directory would grant that on behalf of a user who was never asked. Resuming inherits
    /// it because the person resuming is the person who gave it.
    ///
    /// Absent, unlike the map, needs no question: an empty list means every run asks and no
    /// output is trusted, which is what a session that recorded nothing should do.
    #[serde(default)]
    pub programs: Vec<StoredCommand>,
    /// Which directories this session opened with `/add-dir`, canonical.
    ///
    /// The trust map carries only half of what `/add-dir` did. The other half is reachability: an
    /// absolute path is refused whatever the map says unless the directory is open, so a record
    /// with the rule and not the directory resumes holding a rule about files nothing can open.
    /// Both halves are written, and both come back together.
    ///
    /// Empty for a record written before this was kept, which needs no question: such a session
    /// resumes with the rules it recorded and nothing open, exactly as it did before.
    #[serde(default)]
    pub directories: Vec<String>,
    /// The device and inode each of `directories` had when the session wrote this record, so a
    /// resume reopens a name only where it still leads to that directory (SANDBOX-18).
    ///
    /// Beside `directories` and not in place of it, so a reader that wants the names reads them as
    /// it did. A name with no entry here has no recorded identity: a record written before these
    /// were kept, or a platform that reads none, as Windows does.
    ///
    /// Empty for a record written before this was kept, which restores no directory on a platform
    /// that reads an identity (see [`Record::reopen_added_directories`]).
    #[serde(default)]
    pub directory_identities: Vec<StoredIdentity>,
    /// Which build wrote this record: the version, the commit, and whether the tree was
    /// modified, as the front end that wrote it stamps itself.
    ///
    /// A transcript is read after the fact, usually because something in it went wrong, and the
    /// first question is whether the code that produced it is the code in front of you. Without
    /// this that has to be inferred from the transcript's own symptoms.
    ///
    /// `None` for a record written before this was kept.
    #[serde(default)]
    pub build: Option<String>,
    /// Which front end wrote this record: the word [`Front::recorded`] gives for it.
    ///
    /// Beside the build rather than folded into it, because the two go stale independently: the
    /// same build ships both surfaces, and the same surface is shipped by every build. A reader
    /// asking why a transcript looks the way it does needs both answers, and a resume in the
    /// other surface is as much a caveat on what is above it as a resume on other code is.
    ///
    /// `None` for a record written before this was kept, which is not read as either surface.
    #[serde(default)]
    pub front: Option<String>,
    /// The conversation, which is what resuming restores.
    pub conversation: Snapshot,
    /// Explicit display history; absent in older records.
    #[serde(default)]
    pub history: Option<Vec<StoredTurn>>,
    /// Questions asked beside the work, and their answers, oldest first.
    ///
    /// Beside the conversation and never in it. A resume puts these back into the view a person
    /// opens with Ctrl-L, and there is no path from here into a conversation: an aside the planner
    /// went on to read would be the digression the whole feature exists to keep out of its
    /// context.
    ///
    /// An answer is written only where the planner could have held it, which is what keeps
    /// SESSION-2 true of this field as much as of the conversation above it. Where it could not,
    /// the question is still recorded and the answer is not.
    ///
    /// Empty for a record written before this was kept.
    #[serde(default)]
    pub asides: Vec<StoredAside>,
    /// Notes a person typed on the session, oldest first ([SESSION-36](sessions.md#SESSION-36)).
    ///
    /// Beside the conversation and never in it, and marked with who typed them, so a reader of
    /// the record can tell a note from a turn or a tool result. Empty for a record written before
    /// notes were kept.
    #[serde(default)]
    pub notes: Vec<Note>,
    /// The voice sessions' starts, stops and spoken lines, oldest first
    /// ([SESSION-44](sessions.md#SESSION-44)).
    ///
    /// Beside the conversation and never in it. Empty for a record written before voice was kept.
    #[serde(default)]
    pub voice: Vec<VoiceLine>,
    /// The keys of the kept facts already put in front of the planner on this session, so a fact
    /// is injected once per session, across resume ([RECALL-9](recall.md#RECALL-9)).
    ///
    /// Empty for a record written before facts were kept.
    #[serde(default)]
    pub injected_facts: std::collections::BTreeSet<String>,
    /// The tools the planner loaded with `load_tool` on this session, in the order it loaded them,
    /// so a later turn and a resume offer them from the first request ([TOOL-8](tools/tool-surface.md#TOOL-8)).
    ///
    /// Empty for a record written before the loads were kept.
    #[serde(default)]
    pub loaded_tools: Vec<String>,
    /// The kind of item a command of the session created that no later call has named yet
    /// (`issue` or `pull_request`), so the first call of any later turn that names one sets the
    /// session's link ([PANEL-18](info-panel.md#PANEL-18)).
    ///
    /// Absent for a record written before it was kept, and for a word this build does not know.
    #[serde(default)]
    pub awaited_link: Option<String>,
    /// What every turn of the session did, added in order, from which a resume works out what was
    /// left open ([OPEN-6](open-loops.md#OPEN-6)). Nothing done in a record that does not say.
    #[serde(default)]
    pub work: bravebot_agent::Work,
    /// The files the session's write calls landed on, in the order first written, so a resume can
    /// ask git which are still uncommitted ([OPEN-6](open-loops.md#OPEN-6)). Empty in a record
    /// that does not say.
    #[serde(default)]
    pub written: Vec<StoredPath>,
    /// What a manifest run produced, where this was one.
    ///
    /// Its presence is what makes a record a manifest run, and its absence a turn session. A
    /// manifest run has no conversation to restore, so [`Record::conversation`] is empty for one
    /// and resuming is refused rather than attempted. What it has instead is this: the goal in
    /// plain words, the manifest the planner proposed, the plan that was frozen, and what each
    /// step did.
    ///
    /// Written whether the run finished or failed, because the run somebody needs to read is the
    /// one that stopped.
    #[serde(default)]
    pub manifest: Option<StoredManifest>,
    /// The turns a rewind can go back to, oldest first.
    ///
    /// Here rather than only in memory because a mistake is often noticed after closing the
    /// program and opening it again, and a resumed session with nothing to undo is a session
    /// whose whole history of what it wrote has been thrown away while the transcript describing
    /// it was kept.
    ///
    /// Empty for a record written before this was kept, and for a session that has had no turn
    /// a rewind may reach.
    #[serde(default)]
    pub rewind: Vec<StoredRewind>,
    /// Server descendants may outlive both their server and the last undo point.
    #[serde(default)]
    pub server_children_may_run: bool,
    /// The sitting that wrote this record had bypass on at some point, so the trust map and the
    /// opened directories may hold answers the mode gave and not a person (MODE-4, TRUST-6).
    ///
    /// A resume without the mode takes neither back, and puts the startup question. Not the mode
    /// itself, which a record does not keep (MODE-10).
    #[serde(default)]
    pub trust_answered_by_mode: bool,
    /// The session began with quarantine turned off by the person's own settings.
    ///
    /// Fixed when the session was created and never read from the settings again: a resume or a
    /// fork keeps what the record says, whatever the settings say that day.
    ///
    /// Stored as the inverse of what the session does by default, so that a record written before
    /// this was kept, which has no such field, reads as quarantine on. Left out of a record that
    /// has quarantine on, so a record of that kind is written as it was before the field existed.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub quarantine_off: bool,
    /// The checkouts the session's delegates were given and it keeps (CHECKOUT-15).
    ///
    /// Beside the trust map, which holds the rules copied for them: a resume brings the checkouts
    /// back with their candidate paths, and a fork brings neither (CHECKOUT-16).
    ///
    /// Empty for a record written before this was kept, and for a session that kept none.
    #[serde(default)]
    pub checkouts: Vec<StoredCheckout>,
    /// The definition the person named with `--agent` when the session began (CLI-17).
    ///
    /// Only the name, written by the driver from the person's own command line. A resume works
    /// under whatever definition that name resolves to then, so an edit to the file is followed
    /// and a deleted one is reported (ADDRESS-3).
    ///
    /// `None` for a record written before this was kept, and for a session started without one.
    #[serde(default)]
    pub agent: Option<String>,
    /// The skill the person put in force with `/mode` and had not left (SKILL-21).
    ///
    /// Only the name, written by the driver from the person's own command. A resume puts the mode
    /// back and each turn reads the skill again, so an edit to the file is followed and a skill
    /// that is gone or no longer trusted is reported rather than applied from this record.
    ///
    /// `None` for a record written before this was kept, and for a session in no mode.
    #[serde(default)]
    pub skill_mode: Option<String>,
    /// The names the session's file tools reached, with the rule files they brought into the
    /// prompt and the ones the person was told of (INSTR-14, INSTR-16).
    ///
    /// Names the driver recorded from what the planner and the person typed, and nothing a file
    /// holds. A resume places each by its spelling under the root again and the text of what they
    /// name is read on the first turn as on any other, so a name that is gone or not vouched for
    /// adds nothing. A fork carries it with the conversation it copies (SESSION-3).
    ///
    /// Empty for a record written before this was kept, and for a session that touched nothing.
    #[serde(default)]
    pub touched: bravebot_agent::workspace::TouchedRecord,
    /// The issues and pull requests the session met, in the order first met, so a resume, a fork
    /// and the next turn's save carry the list `/issues` and `/prs` print (PANEL-16).
    ///
    /// Each is read back through [`Reference::new`] and one that fails is dropped, so an edited
    /// record cannot put a string with an escape in the panel. An entry whose fields do not read
    /// as a [`StoredReference`] is dropped when the record is read, and a list that is not a list
    /// reads as empty, so neither makes the record unreadable. Empty for a record written before
    /// this was kept, and for a session that met nothing.
    #[serde(default, deserialize_with = "read_stored_references")]
    pub references: Vec<StoredReference>,
    /// Each completed planner request, attributed to the service and model it was sent to and the
    /// usage it measured, oldest first ([SESSION-42](sessions.md#SESSION-42)).
    ///
    /// Both names are the configuration the request was selected with, never a word a service
    /// wrote, so this is not [`Record::model`], which is what the server reported. Bounded by
    /// [`bravebot_agent::outcome::Served::KEPT`].
    ///
    /// Empty for a record written before this was kept, which `/cost` then reports as it did.
    #[serde(default)]
    pub served: Vec<bravebot_agent::outcome::Served>,
}

/// The entries of the list that read as a [`StoredReference`], in the order written.
fn read_stored_references<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Vec<StoredReference>, D::Error> {
    Ok(match serde_json::Value::deserialize(deserializer)? {
        serde_json::Value::Array(entries) => entries
            .into_iter()
            .filter_map(|entry| serde_json::from_value(entry).ok())
            .collect(),
        _ => Vec::new(),
    })
}

/// The word a record keeps for the kind of item a session is waiting to learn the number of
/// (PANEL-18), the same word [`StoredReference`] writes for a kind.
fn awaited_word(kind: LinkKind) -> String {
    match kind {
        LinkKind::Issue => "issue",
        LinkKind::PullRequest => "pull_request",
    }
    .to_string()
}

/// The kind a record's word names, or `None` for a word this build does not know.
fn awaited_kind(word: &str) -> Option<LinkKind> {
    match word {
        "issue" => Some(LinkKind::Issue),
        "pull_request" => Some(LinkKind::PullRequest),
        _ => None,
    }
}

/// An issue or pull request the session met, as it is written down.
///
/// Plain strings and a number, written from a [`Reference`], which holds only what GitHub allows in
/// each part. What is read back is checked again, since the file can be edited.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoredReference {
    pub owner: String,
    pub repo: String,
    pub number: u64,
    /// `issue` or `pull_request`. A word this build does not know drops the entry.
    pub kind: String,
    /// Whether the text the reference came from named its kind. Absent reads as not named, and
    /// such an entry is dropped when the record is read.
    #[serde(default)]
    pub kind_named: bool,
}

impl StoredReference {
    /// `reference` as it is written down.
    pub fn of(reference: &Reference) -> Self {
        Self {
            owner: reference.owner().to_string(),
            repo: reference.repo().to_string(),
            number: reference.number(),
            kind: match reference.kind() {
                LinkKind::Issue => "issue",
                LinkKind::PullRequest => "pull_request",
            }
            .to_string(),
            kind_named: reference.kind_named(),
        }
    }

    /// The reference this stands for, or `None` where a part is not one [`Reference::new`] allows,
    /// or where the kind was never named. The only reader that assumes a kind was the loose word
    /// `owner/repo#n`, which is no longer read (PANEL-16), so a record an older build wrote can
    /// hold such an item and a resume drops it.
    pub fn read(&self) -> Option<Reference> {
        let kind = match self.kind.as_str() {
            "issue" => LinkKind::Issue,
            "pull_request" => LinkKind::PullRequest,
            _ => return None,
        };
        let reference = Reference::new(&self.owner, &self.repo, self.number, kind)?;
        self.kind_named.then_some(reference)
    }
}

/// A kept checkout as it is written down.
///
/// What the driver recorded and nothing a checkout's own files say. A resume takes it as a claim
/// to check against the disk, not as an answer ([`Workspace::restore_session_checkouts`]).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StoredCheckout {
    /// Its number, `c1` and on.
    pub id: String,
    pub path: String,
    /// The commit it holds, in full.
    pub commit: String,
    /// The delegate it was made for, as [`bravebot_core::delegate::DelegateId`] spells it.
    pub delegate: String,
    /// Whether the driver recorded a file effect in it or a program started in it.
    pub worked_in: bool,
    /// The names the planner typed for files it wrote there.
    #[serde(default)]
    pub written: Vec<String>,
    /// How many writes there went through a reference.
    #[serde(default)]
    pub referenced: usize,
    /// What it took on disk as its delegate ended, where that was measured.
    #[serde(default)]
    pub size: Option<StoredSize>,
    /// Whether its files were brought back into the working directory (OPEN-1). False in a
    /// record that does not say.
    #[serde(default)]
    pub applied: bool,
    /// The paths the checkout was never given, which are not offered as removals (CHECKOUT-14).
    /// Absent in a record saved before it was kept, which is not the same as empty.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub never_held: Option<Vec<String>>,
}

/// [`bravebot_agent::git::checkout::Size`] as it is written down.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct StoredSize {
    pub bytes: u64,
    pub whole: bool,
}

impl StoredCheckout {
    fn of(checkout: &bravebot_agent::workspace::SessionCheckout) -> Self {
        Self {
            id: checkout.id.clone(),
            path: checkout.path.display().to_string(),
            commit: checkout.commit.clone(),
            delegate: checkout.delegate.to_string(),
            worked_in: checkout.worked_in,
            written: checkout.candidates.named.iter().cloned().collect(),
            referenced: checkout.candidates.referenced,
            size: checkout.size.map(|size| StoredSize {
                bytes: size.bytes,
                whole: size.whole,
            }),
            applied: checkout.applied,
            never_held: checkout
                .never_held
                .as_ref()
                .map(|paths| paths.iter().cloned().collect()),
        }
    }

    /// The checkout this describes, or nothing where its delegate's number is not one.
    fn read(&self, repository: &Path) -> Option<bravebot_agent::workspace::SessionCheckout> {
        Some(bravebot_agent::workspace::SessionCheckout {
            id: self.id.clone(),
            path: PathBuf::from(&self.path),
            commit: self.commit.clone(),
            delegate: bravebot_core::delegate::DelegateId::parse(&self.delegate)?,
            worked_in: self.worked_in,
            candidates: bravebot_agent::workspace::Candidates {
                named: self.written.iter().cloned().collect(),
                referenced: self.referenced,
            },
            repository: repository.join(".git"),
            size: self.size.map(|size| bravebot_agent::git::checkout::Size {
                bytes: size.bytes,
                whole: size.whole,
            }),
            applied: self.applied,
            never_held: self
                .never_held
                .as_ref()
                .map(|paths| paths.iter().cloned().collect()),
        })
    }
}

/// Display-only turn boundaries in the recounted conversation. These never enter planner context.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StoredTurn {
    pub number: usize,
    /// Absent when cancellation returned the prompt to the editor.
    pub prompt: Option<String>,
    /// Inclusive start and exclusive end in `Conversation::recounted`, including its archive.
    /// Messages are kept in the conversation alone, not copied from display-only output.
    pub start: usize,
    pub end: usize,
    /// The submitted prompt's offset in this span, or absent if it never entered the context.
    pub prompt_offset: Option<usize>,
    /// The worker lost its conversation. Earlier ranges belong to the context before this reset.
    #[serde(default)]
    pub reset_context: bool,
    /// Absent when the turn ended with no recorded ending.
    pub outcome: Option<StoredOutcome>,
}

impl StoredTurn {
    /// The boundaries of a turn that completed, from the length of the recounted conversation
    /// before and after it and where the prompt entered it. A conversation that got shorter lost its
    /// context, so the turn starts again at 0.
    pub fn completed(
        number: usize,
        prompt: &str,
        begins: usize,
        ends: usize,
        prompt_at: Option<usize>,
    ) -> Self {
        let reset_context = ends < begins;
        Self {
            number,
            prompt: Some(prompt.to_string()),
            start: if reset_context { 0 } else { begins },
            end: ends,
            reset_context,
            prompt_offset: prompt_at
                .filter(|at| !reset_context && *at >= begins && *at < ends)
                .map(|at| at - begins),
            outcome: Some(StoredOutcome::Completed),
        }
    }
}

/// A recorded ending, with only the safe explanation already composed by the interface.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum StoredOutcome {
    Completed,
    Failed { reason: String },
    Cancelled { reason: String },
}

impl StoredOutcome {
    /// How turn `turn` ended in `error`, in the words the interface uses for it. A turn that ended
    /// on the read of a file the person named says which file and why (NAME-13), as the screen does.
    ///
    /// `model` is the model name the person configured or chose for the turn (see
    /// [`failure_reason_with_model`]).
    pub fn ended_by(turn: usize, error: &bravebot_agent::TurnError, model: Option<&str>) -> Self {
        match (error.ending(), named_failure(error)) {
            (bravebot_agent::Ending::Failed(_), Some(reason)) => Self::Failed { reason },
            (ending, _) => Self::ended(turn, ending, error.cut_off(), model),
        }
    }

    /// How turn `turn` ended, in the words the interface uses for it.
    pub fn ended(
        turn: usize,
        ending: bravebot_agent::Ending,
        cut_off: Option<&bravebot_aichat::CutOff>,
        model: Option<&str>,
    ) -> Self {
        match ending {
            bravebot_agent::Ending::Done => Self::Completed,
            bravebot_agent::Ending::Failed(diagnosis) => Self::Failed {
                reason: failure_reason_with_model(diagnosis, cut_off, model),
            },
            bravebot_agent::Ending::Stopped { .. } => Self::Cancelled {
                reason: t!(turn_cancelled, turn = turn),
            },
        }
    }
}

/// The failure line a turn that ended in `error` shows: the file and the reason where the read of
/// a file the person named ended it (NAME-13), and the sentence for the category otherwise.
///
/// `model` is the model name the person configured or chose for the turn, which a refused request
/// names ([BACKEND-37](../../../docs/specs/backends.md#BACKEND-37)).
pub fn failure_line(
    error: &bravebot_agent::TurnError,
    diagnosis: bravebot_agent::Diagnosis,
    model: Option<&str>,
) -> String {
    named_failure(error)
        .unwrap_or_else(|| failure_reason_with_model(diagnosis, error.cut_off(), model))
}

/// The failure line for a turn that ended on the read of a file the person named with `@`: the
/// name as they typed it and why it could not be read (NAME-13). `None` for every other ending,
/// which is worded by [`failure_reason`] from the category alone.
pub fn named_failure(error: &bravebot_agent::TurnError) -> Option<String> {
    error
        .named_file()
        .map(|(name, why)| bravebot_agent::named::refusal(name, why))
}

/// Compose a localized failure reason from safe fields, without raw backend error text.
///
/// `cut_off` is what a reply the output ceiling stopped was doing, whose one name is a tool the
/// request offered, spelt as it offered it.
pub fn failure_reason(
    diagnosis: bravebot_agent::Diagnosis,
    cut_off: Option<&bravebot_aichat::CutOff>,
) -> String {
    failure_reason_with_model(diagnosis, cut_off, None)
}

/// As [`failure_reason`], for a turn that ran on `model`: the name the person configured or chose,
/// which a refused request names beside the backend that sent it
/// ([BACKEND-37](../../../docs/specs/backends.md#BACKEND-37)).
///
/// A separate argument rather than a field of the diagnosis, because the diagnosis is a small `Copy`
/// value built from a backend's structured error, and the name is the driver's own state that no
/// error holds. It is the name as configured and never one a reply, a header or an address held, and
/// it is spelled safe to draw here ([`model_words`]), since the person's settings file may hold
/// anything and this line is stored, exported and drawn.
pub fn failure_reason_with_model(
    diagnosis: bravebot_agent::Diagnosis,
    cut_off: Option<&bravebot_aichat::CutOff>,
    model: Option<&str>,
) -> String {
    t!(
        session_error,
        problem = failure_words(diagnosis, cut_off, model, Joined::Sentences)
    )
}

/// How the steps a failure line names are joined to what happened.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Joined {
    /// Each step a sentence of its own, as the terminal says it.
    Sentences,
    /// Each step after a semicolon, so the line is one sentence, as the desktop window's error card
    /// says a failure.
    OneSentence,
}

impl Joined {
    fn next(self, what: String, next: &str) -> String {
        match self {
            Self::Sentences => t!(failure_with_next, what = what, next = next),
            Self::OneSentence => {
                let mut chars = next.chars();
                let next = match chars.next() {
                    Some(first) => format!("{}{}", first.to_lowercase(), chars.as_str()),
                    None => String::new(),
                };
                t!(failure_with_next_in_one, what = what, next = next)
            }
        }
    }
}

/// The words of [`failure_reason_with_model`] without the `error:` the terminal puts before them,
/// for a front end that marks a failure in its own way, with the steps joined as `joined` says. The
/// desktop bridge sends them to the window as one sentence
/// ([BACKEND-37](../../../docs/specs/backends.md#BACKEND-37)), so both say one failure in the same
/// words.
#[expect(
    clippy::too_many_lines,
    reason = "one sentence for each category, then the remedy each category ends with"
)]
pub fn failure_words(
    diagnosis: bravebot_agent::Diagnosis,
    cut_off: Option<&bravebot_aichat::CutOff>,
    model: Option<&str>,
    joined: Joined,
) -> String {
    use bravebot_agent::Category;
    // A failure of a ChatGPT account is said in the sentence of its own step (CHATGPT-8), with the
    // status of a refusal that came with one after it, as the one-shot run says it: from the one
    // function both call. No count of tries follows, since the sentence says what to do and the
    // category beside it says only what class the failure was.
    if let Some(account) = diagnosis.account {
        return bravebot_agent::chatgpt::told_of_failure(account);
    }
    let no_endpoint = names_no_endpoint_at_the_gateway(diagnosis);
    let what: std::borrow::Cow<'_, str> = match diagnosis.category {
        Category::Unauthorized => t!(failure_unauthorized).into(),
        Category::Billing => t!(failure_billing).into(),
        // The wait is a bounded number the network layer parsed, said in minutes rounded up so a
        // limit that lifts in seconds is not read as one that has already lifted.
        Category::RateLimited => match diagnosis.retry_after {
            Some(wait) => t!(
                failure_rate_limited_for,
                minutes = bravebot_agent::outcome::minutes_to_wait(wait)
            )
            .into(),
            None => t!(failure_rate_limited).into(),
        },
        Category::Unavailable => t!(failure_unavailable).into(),
        // A gateway that answered a request with a 404 has no endpoint for the model and account,
        // which a wrong model id and an account policy that excludes the model both give. The
        // sentence says both, chosen from the status the network layer parsed and the backend
        // variant that sent the request (BACKEND-37).
        Category::Refused if no_endpoint => t!(failure_gateway_no_endpoint).into(),
        Category::Refused => match diagnosis.in_reply {
            Some(kind) => refusal_in_the_reply_words(kind).into(),
            None => t!(failure_refused).into(),
        },
        Category::Transport => transport_words(diagnosis),
        // A reply that began and then went quiet past the gap says the gap, as a transport
        // failure does, since the gap and its setting are what a person can change (BACKEND-37).
        Category::Incomplete if went_quiet_past_the_gap(diagnosis) => transport_words(diagnosis),
        Category::Incomplete => t!(failure_incomplete).into(),
        Category::Undecodable => t!(failure_undecodable).into(),
        Category::Unrecognised => t!(failure_unrecognised).into(),
        // The one category that says a number. It is this program's own configured ceiling, not
        // anything the service reported, and without it the sentence names no remedy.
        // What the reply was writing is said as well, since a reply that spent the ceiling on one
        // file's worth of argument is asked for in parts, and one that spent it thinking is not.
        Category::TooLong => too_long_words(diagnosis.ceiling, cut_off),
        Category::Unconfigured => t!(failure_unconfigured).into(),
        Category::Blocked => t!(failure_blocked).into(),
        Category::Workspace => t!(failure_workspace).into(),
        Category::Internal => t!(failure_internal).into(),
    };
    let mut said = what.to_string();
    if let Some(status) = diagnosis.status {
        said = t!(failure_with_status, what = said, status = status);
    }
    // The backend a refused request went to, a closed word chosen by this program from the variant
    // that sent it (BACKEND-37). The no-endpoint sentence already says it was a gateway.
    if diagnosis.category == Category::Refused
        && !no_endpoint
        && let Some(backend) = diagnosis.backend
    {
        said = t!(
            failure_with_backend,
            what = said,
            backend = backend_words(backend)
        );
    }
    // The model the turn ran on, as the person configured or chose it. It is the driver's own state
    // and is said whatever the backend, so nothing a service wrote can reach this word.
    if diagnosis.category == Category::Refused
        && let Some(model) = model.filter(|model| !model.is_empty())
    {
        said = t!(failure_with_model, what = said, model = model_words(model));
    }
    said = with_conceded_fields(said, diagnosis);
    // Said only where there was more than one, since "after 1 attempts" is a worse sentence than
    // the silence it replaces, and one attempt is what an unremarkable failure took.
    if let Some(attempts) = diagnosis.attempts.filter(|count| *count > 1) {
        said = t!(failure_with_attempts, what = said, attempts = attempts);
    }
    // A failure this build cannot name has no remedy of its own, so it ends with the step a refused
    // request does: another model, or the endpoint and the log location (BACKEND-37).
    if matches!(
        diagnosis.category,
        Category::Refused | Category::Unrecognised
    ) {
        let next = match (no_endpoint, diagnosis.repeats_an_earlier_turn) {
            (true, _) => t!(failure_gateway_no_endpoint_next),
            (false, true) => t!(failure_refused_repeated_next),
            (false, false) => t!(failure_refused_next),
        };
        said = joined.next(said, next);
    }
    // A rate limit ends with the settings that lengthen the wait or move the turn to another model.
    // Which of the three sentences is chosen by where the backend that sent the request lets a person
    // state `maxRetries` (a `provider` entry, `BRAVEBOT_BEDROCK_MAX_RETRIES`, or nowhere), a fact the
    // driver set from the variant, and nothing the service wrote is in any of them (BACKEND-37). A
    // wait past the longest one the client sits through ends the call on its first request, so no
    // `maxRetries` changes the outcome and only the other two remedies are named (BACKEND-54).
    if diagnosis.category == Category::RateLimited {
        let past_the_ceiling = diagnosis
            .retry_after
            .is_some_and(|wait| wait > bravebot_aichat::LONGEST_WAIT);
        let next = match diagnosis.retry_setting {
            bravebot_agent::RetrySetting::Entry if !past_the_ceiling => {
                t!(failure_rate_limited_entry_next)
            }
            bravebot_agent::RetrySetting::Variable if !past_the_ceiling => {
                t!(failure_rate_limited_variable_next)
            }
            _ => t!(failure_rate_limited_next),
        };
        said = joined.next(said, next);
    }
    // A transport failure ends with the settings that change it, chosen by which part of the
    // request it ended (a kind of error the transport raised) and by where the backend lets a
    // person state them, both facts the driver set. Nothing the service wrote is in any of them
    // (BACKEND-37). A backend with no place for the figures, and a reply that did not begin, which
    // no setting lengthens, name none.
    if (diagnosis.category == Category::Transport || went_quiet_past_the_gap(diagnosis))
        && let Some(next) = transport_next(diagnosis)
    {
        said = joined.next(said, next);
    }
    // Then that a new message continues the turn, since what it did stays in the conversation and
    // nothing carries it on (TURN-13). The prompt is in the conversation before the turn sends a
    // request that can fail this way (`push_from` in `bravebot_agent::turn::one_turn` comes before
    // the first round, and a summary made inside the turn comes after it), and a summary asked for
    // with `/compact` is not a turn and is not said with this line, so a transport failure always
    // leaves something to continue from.
    if diagnosis.category == Category::Transport {
        said = joined.next(said, t!(failure_transport_continue));
    }
    // A reply that reached its output limit ends with what to do about it: ask for less in one
    // reply, or raise the limit where the setting is kept (BACKEND-37). Chosen by the category.
    if diagnosis.category == Category::TooLong {
        said = joined.next(said, t!(failure_too_long_next));
    }
    // After the status and the count, so a refused credential says what was refused first and
    // what to do about it last. The commands are this program's own words, chosen by the category,
    // by whether the request carried the premium key and by whether AWS refused the sign-in the
    // request was signed with, and nothing the service wrote is in them (BACKEND-37). The premium
    // key comes first, since its remedy is the key's whatever the backend.
    if diagnosis.category == Category::Unauthorized {
        let next: std::borrow::Cow<'_, str> = if diagnosis.premium_key {
            t!(failure_premium_key_next).into()
        } else if diagnosis.aws_sign_in {
            t!(
                failure_aws_sign_in_next,
                command = bravebot_agent::SignInWay::Bedrock.login_command()
            )
            .into()
        } else {
            t!(failure_unauthorized_next).into()
        };
        said = joined.next(said, &next);
    }
    // An account with no credit or at its spending limit ends with where that is changed, in
    // general words, and the command that shows the key in use. Chosen by the category alone, and
    // nothing the service wrote is in it (BACKEND-37).
    if diagnosis.category == Category::Billing {
        said = joined.next(said, t!(failure_billing_next));
    }
    said
}

/// The sentence for a refusal the service reported in the body of a reply it had already answered
/// with a success status. Each says that no HTTP status came with it, since the line would otherwise
/// leave the missing status unexplained, and which refusal it was, one of a closed set the client
/// chose by comparing the service's code with a list ([BACKEND-37](../../../docs/specs/backends.md#BACKEND-37)).
fn refusal_in_the_reply_words(kind: bravebot_agent::outcome::RefusalKind) -> &'static str {
    use bravebot_agent::outcome::RefusalKind;
    match kind {
        RefusalKind::InvalidRequest => t!(failure_refused_in_reply_invalid_request),
        RefusalKind::RequestTooLarge => t!(failure_refused_in_reply_too_large),
        RefusalKind::NotFound => t!(failure_refused_in_reply_not_found),
        RefusalKind::Declined => t!(failure_refused_in_reply_declined),
        RefusalKind::ContextFull => t!(failure_refused_in_reply_context_full),
    }
}

/// The request fields the call left out after the service refused the request, in the order it
/// gave them up, so the last is the one the service was refusing when the call ended. Each is a
/// word of this program's, named by the closed set of fields it can leave out, and none of it
/// came from a reply (BACKEND-37).
fn with_conceded_fields(said: String, diagnosis: bravebot_agent::Diagnosis) -> String {
    if diagnosis.category != bravebot_agent::Category::Refused || diagnosis.conceded.is_empty() {
        return said;
    }
    let fields = diagnosis
        .conceded
        .in_order()
        .map(concession_words)
        .collect::<Vec<_>>()
        .join(", ");
    t!(failure_with_conceded, what = said, fields = fields)
}

/// Whether a failure is a configured gateway's 404 for a chat request, which says that the gateway
/// has no endpoint for the model and account ([BACKEND-37](../../../docs/specs/backends.md#BACKEND-37)).
///
/// The inputs are the category, the status the network layer parsed and the variant of the backend
/// that sent the request. No byte of a reply, a header or an address decides it. Every front end
/// asks this one function, so the terminal, the one-shot run and the window say the same words.
pub fn names_no_endpoint_at_the_gateway(diagnosis: bravebot_agent::Diagnosis) -> bool {
    diagnosis.category == bravebot_agent::Category::Refused
        && diagnosis.status == Some(404)
        && diagnosis.backend == Some(bravebot_agent::BackendKind::Gateway)
        && diagnosis.account.is_none()
}

/// Whether an incomplete reply ended because it went quiet past the gap, with the gap in force
/// known. The cause is the kind of error the transport raised and the gap is the person's setting
/// or the default, so nothing the service wrote decides it.
pub fn went_quiet_past_the_gap(diagnosis: bravebot_agent::Diagnosis) -> bool {
    diagnosis.category == bravebot_agent::Category::Incomplete
        && diagnosis.cause == Some(bravebot_agent::outcome::TransportCause::IdleGap)
        && diagnosis.idle_gap.is_some()
}

/// The sentence for a transport failure: which part of the request it ended, with the gap in force
/// where the reply went quiet past it. See [`failure_reason_with_model`].
fn transport_words(diagnosis: bravebot_agent::Diagnosis) -> std::borrow::Cow<'static, str> {
    use bravebot_agent::outcome::{Span, TransportCause, span_of};
    match (diagnosis.cause, diagnosis.idle_gap) {
        (Some(TransportCause::Connection), _) => t!(failure_transport_connection).into(),
        (Some(TransportCause::Begin), _) => t!(failure_transport_begin).into(),
        (Some(TransportCause::IdleGap), Some(gap)) => match span_of(gap) {
            Span::Milliseconds(milliseconds) => t!(
                failure_transport_idle_milliseconds,
                milliseconds = milliseconds
            )
            .into(),
            Span::Seconds(seconds) => t!(failure_transport_idle_seconds, seconds = seconds).into(),
            Span::Minutes(minutes) => t!(failure_transport_idle_minutes, minutes = minutes).into(),
        },
        _ => t!(failure_transport).into(),
    }
}

/// The settings that change a transport failure, where the backend that sent the request has a
/// place for them, as [`bravebot_agent::Diagnosis::transport_remedy`] chooses them for the
/// planner's note too. See [`failure_reason_with_model`].
fn transport_next(diagnosis: bravebot_agent::Diagnosis) -> Option<&'static str> {
    use bravebot_agent::outcome::Remedy;
    Some(match diagnosis.transport_remedy()? {
        Remedy::EntryWindowOrRetries => t!(failure_transport_connection_entry_next),
        Remedy::EntryGapOrRetries => t!(failure_transport_idle_entry_next),
        Remedy::EntryGap => t!(failure_transport_idle_entry_gap_next),
        Remedy::VariableRetries => t!(failure_transport_connection_variable_next),
        Remedy::VariableGapOrRetries => t!(failure_transport_idle_variable_next),
        Remedy::VariableGap => t!(failure_transport_idle_variable_gap_next),
    })
}

/// The sentence for a reply that spent its ceiling, naming the ceiling where it is known and what
/// the reply was writing where the cut-off says. See [`failure_reason_with_model`].
fn too_long_words(
    ceiling: Option<u64>,
    cut_off: Option<&bravebot_aichat::CutOff>,
) -> std::borrow::Cow<'static, str> {
    use bravebot_aichat::OpenCall;
    match (ceiling, cut_off) {
        (None, _) => t!(failure_too_long).into(),
        (Some(tokens), None) => t!(failure_too_long_at, tokens = tokens).into(),
        (Some(tokens), Some(cut_off)) => match (&cut_off.call, cut_off.thought) {
            (
                Some(OpenCall {
                    tool: Some(tool), ..
                }),
                _,
            ) => t!(
                failure_too_long_in_call,
                tokens = tokens,
                tool = tool.as_str()
            )
            .into(),
            (Some(OpenCall { tool: None, .. }), _) => {
                t!(failure_too_long_in_a_call, tokens = tokens).into()
            }
            (None, true) => t!(failure_too_long_thinking, tokens = tokens).into(),
            (None, false) => t!(failure_too_long_at, tokens = tokens).into(),
        },
    }
}

/// A model name as a failure line says it: every character that would draw as nothing or act on a
/// terminal is written out as a visible one.
///
/// The name comes from the person's configuration or from `/model`, so it is not a service's
/// words, but a settings file may hold any characters and the line is drawn in the status area,
/// written to the session record and exported ([VIEW-4](../../../docs/specs/terminal-transcript.md#VIEW-4)).
/// A control character becomes its Unicode picture (U+2400 and after), DEL `␡`, and a C1 control
/// `‹U+XXXX›`, all as [`bravebot_agent::confirm::printable_with_tab_pictured`] draws them; a
/// character that draws as nothing is spelled by [`bravebot_core::invisible::spelled`].
fn model_words(model: &str) -> String {
    bravebot_agent::confirm::printable_with_tab_pictured(
        &bravebot_core::invisible::spelled(model.to_string()).text,
    )
}

/// The words for a backend, as a failure line names it.
fn backend_words(backend: bravebot_agent::BackendKind) -> &'static str {
    use bravebot_agent::BackendKind;
    match backend {
        BackendKind::Aichat => t!(failure_backend_aichat),
        BackendKind::Bedrock => t!(failure_backend_bedrock),
        BackendKind::Gateway => t!(failure_backend_gateway),
        BackendKind::Chatgpt => t!(failure_backend_chatgpt),
        BackendKind::Xai => t!(failure_backend_xai),
    }
}

/// The words for a request field that was left out, with the setting a person changes where one
/// exists.
fn concession_words(concession: bravebot_aichat::call::Concession) -> &'static str {
    use bravebot_aichat::call::Concession;
    match concession {
        Concession::CacheTtl => t!(failure_conceded_cache_ttl),
        Concession::Breakpoints => t!(failure_conceded_breakpoints),
        Concession::Effort => t!(failure_conceded_effort),
        Concession::Ceiling => t!(failure_conceded_ceiling),
        Concession::ArgumentsAsWritten => t!(failure_conceded_arguments),
        Concession::ThinkingShown => t!(failure_conceded_thinking),
        Concession::ServiceTier => t!(failure_conceded_service_tier),
    }
}

/// One point a rewind can go back to, as it is written down.
///
/// Its own type rather than the interface's, for the reason [`StoredAside`] is: a record on disk
/// outlives the shape of a struct in memory. The conversation is the same [`Snapshot`] the record
/// keeps for the session itself, since it is the same thing a turn earlier.
///
/// It holds the counts the point goes back to but not the cache figure [`TurnSnapshot`] carries
/// beside them, which BACKEND-31 keeps out of a record: a figure measured by the process that
/// wrote it says nothing about what this one would pay, so a rewind after a resume reports
/// nothing rather than what a session that is no longer running read.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StoredRewind {
    /// Versioned coverage used for warnings, never for checkpoint eligibility.
    #[serde(default, deserialize_with = "read_coverage")]
    pub coverage: Option<StoredCoverage>,
    /// The exchange as it stood before the turn.
    pub conversation: Snapshot,
    /// Completed turns before the turn.
    pub turns: usize,
    /// Cumulative tokens before the turn.
    pub tokens: u64,
    /// The split of those that was recorded, which a record written before it was kept leaves at
    /// zero.
    #[serde(default)]
    pub split: Split,
    #[serde(default)]
    pub spend: BTreeMap<usize, u64>,
    #[serde(default)]
    pub timing: BTreeMap<usize, bravebot_agent::timing::Timing>,
    /// The trust map before the turn, written the way [`Record::trust`] is.
    ///
    /// `None` reads as a map with nothing in it rather than as a question, unlike the record's
    /// own: a point that recorded no rules is one nothing had been vouched for before, and a
    /// rewind that put back the live map instead would keep a permission the turn granted.
    #[serde(default)]
    pub trust: Option<Vec<StoredRule>>,
    /// The directory the yes said confined lines run without asking in before the turn, written
    /// the way [`Record::confined_lines_in`] is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub confined_lines_in: Option<String>,
    /// The programs vouched for before the turn.
    #[serde(default)]
    pub programs: Vec<StoredCommand>,
    /// The session's name before the turn.
    pub title: String,
    /// Whether a record for this session was on disk before the turn.
    #[serde(default)]
    pub wrote: bool,
    /// What the turn was asked, for the line that lists this point.
    pub prompt: String,
    /// What the files the turn wrote to held before it wrote to them.
    #[serde(default)]
    pub wrote_over: Vec<StoredBackup>,
    /// What the session had done before the turn. `None` in a record written before points kept
    /// it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub work: Option<bravebot_agent::Work>,
    /// The files the session had written before the turn, written the way [`Record::written`] is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub written: Option<Vec<StoredPath>>,
}

/// Required restorations, recorded independently of the backup payloads.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StoredCoverage {
    pub version: u32,
    pub paths: Vec<String>,
    /// Missing evidence differs from an explicitly empty version 2 gap list.
    #[serde(
        default,
        deserialize_with = "read_coverage_gaps",
        skip_serializing_if = "Option::is_none"
    )]
    pub gaps: Option<std::collections::BTreeSet<bravebot_agent::rewind::CoverageGap>>,
}

// Gap formats can evolve without discarding required paths or recognized causes.
fn read_coverage_gaps<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<std::collections::BTreeSet<bravebot_agent::rewind::CoverageGap>>, D::Error> {
    use bravebot_agent::rewind::CoverageGap;
    let value = Option::<serde_json::Value>::deserialize(deserializer)?;
    Ok(value.map(|value| match value {
        serde_json::Value::Array(values) => values
            .into_iter()
            .map(|value| serde_json::from_value(value).unwrap_or(CoverageGap::Unknown))
            .collect(),
        _ => [CoverageGap::Unknown].into(),
    }))
}

// Unknown metadata leaves undo available with an unknown-coverage warning.
fn read_coverage<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<StoredCoverage>, D::Error> {
    let value = serde_json::Value::deserialize(deserializer)?;
    Ok(serde_json::from_value(value).ok())
}

/// What one path held before a turn wrote to it, as it is written down.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StoredBackup {
    /// The file, relative to the project where it is inside it, so a record survives the
    /// checkout being moved the way [`Record::trust`] does.
    pub path: String,
    /// What was there: [`NOTHING`] for a path the turn created, [`BYTES`] for one whose contents
    /// are here, and anything else for one this session did not keep.
    pub before: String,
    /// Capture provenance is independent of coverage. Older records do not establish it.
    #[serde(default)]
    pub captured_trust: Option<String>,
    /// Those contents, base64, where `before` says they are here.
    ///
    /// Only where the map that stood before the turn vouched for the path, which makes SESSION-2
    /// true of this field as much as of the conversation: what a file nobody vouched for held is
    /// bytes the planner was never allowed to see, and this is on disk.
    #[serde(default)]
    pub bytes: Option<String>,
    /// Whether this is a write into the person's fact, rule or record stores (RECALL-5), whose path is
    /// kept whole and whose contents are kept without the project's trust map vouching for them.
    #[serde(default)]
    pub kept: bool,
    /// The permission bits the file had, so a rewind that makes it again keeps it executable.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode: Option<u32>,
}

/// The word for a path the turn created, so a rewind removes it again.
const NOTHING: &str = "nothing";
/// The word for a path whose contents are in the record.
const BYTES: &str = "bytes";
/// The word for a path whose contents this session did not keep, so a rewind says it did not go
/// back.
const NOT_KEPT: &str = "not-kept";

/// A question asked beside the work, as it is written down.
///
/// Its own type rather than the interface's, because a record on disk outlives the shape of a
/// struct in memory, and because the two hold different things: the interface holds the answer it
/// is drawing, and this holds the answer the planner could have held.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StoredAside {
    /// What the person asked, which is their own typed line.
    pub question: String,
    /// The answer, where it was one the planner could have held.
    ///
    /// `None` where the exchange had met something untrusted, so the answer was quarantined like
    /// any other model output over such a context. The question is still here: that it was asked
    /// is worth keeping even where what came back is not.
    #[serde(default)]
    pub answer: Option<String>,
}

impl StoredRewind {
    fn coverage_gaps(&self) -> std::collections::BTreeSet<bravebot_agent::rewind::CoverageGap> {
        match &self.coverage {
            Some(coverage) if matches!(coverage.version, 1 | 2) => {
                let mut gaps = coverage
                    .gaps
                    .clone()
                    .unwrap_or_else(|| [bravebot_agent::rewind::CoverageGap::Unknown].into());
                if coverage.version == 1 {
                    gaps.insert(bravebot_agent::rewind::CoverageGap::Unknown);
                }
                gaps
            }
            _ => [bravebot_agent::rewind::CoverageGap::Unknown].into(),
        }
    }

    /// Write one down, with the paths inside the project kept relative to it.
    fn of(point: &RewindPoint, project: &Path) -> Self {
        Self::of_with_state(point, project, bravebot_agent::home::directory().as_deref())
    }

    /// [`StoredRewind::of`] with the state directory named, so a test does not depend on whose
    /// machine it runs on.
    ///
    /// A backup of the person's stores keeps what it held only where that is configuration read
    /// as public, or a fact labelled public. The session record is a file programs may read, so
    /// the bytes of a private fact, or of one whose label cannot be read, are not written into it:
    /// undoing that save works in this session and not after a resume (RECALL-5, RECALL-8).
    fn of_with_state(point: &RewindPoint, project: &Path, state: Option<&Path>) -> Self {
        use base64::Engine;
        use bravebot_agent::workspace::Before;

        let snapshot = &point.snapshot;
        Self {
            coverage: Some(StoredCoverage {
                version: 2,
                gaps: Some(point.coverage.gaps()),
                paths: point
                    .backups
                    .iter()
                    .map(|backup| {
                        backup
                            .path
                            .strip_prefix(project)
                            .unwrap_or(&backup.path)
                            .display()
                            .to_string()
                    })
                    .collect(),
            }),
            conversation: snapshot.conversation.clone(),
            turns: snapshot.turns,
            tokens: snapshot.tokens,
            split: snapshot.split,
            spend: snapshot.spend.clone(),
            timing: snapshot.timing.clone(),
            trust: Some(stored_rules(&snapshot.trust)),
            confined_lines_in: snapshot.trust.confined_lines_root().map(str::to_string),
            programs: stored_programs(&snapshot.programs, project),
            title: snapshot.title.clone(),
            wrote: snapshot.was_wrote,
            work: snapshot.work,
            written: snapshot
                .written
                .as_ref()
                .map(|written| written.iter().map(|path| StoredPath::of(path)).collect()),
            prompt: point.prompt.clone(),
            wrote_over: point
                .backups
                .iter()
                .map(|backup| {
                    let relative = backup.path.strip_prefix(project).unwrap_or(&backup.path);
                    let path = relative.display().to_string();
                    // Both maps have to vouch for the path. The capture's own trust is asked
                    // first, since a pre-turn snapshot may predate another writer and cannot
                    // label bytes captured afterwards. The map that stood before the turn is
                    // asked as well: the bytes are what the file held before it, so that map is
                    // the one that labelled them, and a path it does not vouch for held bytes the
                    // planner was never allowed to see. What neither vouches for stays in memory
                    // for a rewind in this session and goes no further.
                    let (before, bytes) = match &backup.was {
                        Before::Nothing => (NOTHING, None),
                        Before::Bytes(held)
                            if (backup.kept && may_record_kept(state, &backup.path, held))
                                || (!backup.kept
                                    && backup.captured_trust == Integrity::Trusted
                                    && vouched_for(
                                        &snapshot.trust,
                                        relative,
                                        bravebot_agent::workspace::BACKSLASH_SEPARATES,
                                    )) =>
                        {
                            (
                                BYTES,
                                Some(base64::engine::general_purpose::STANDARD.encode(held)),
                            )
                        }
                        Before::Bytes(_) | Before::NotKept => (NOT_KEPT, None),
                    };
                    StoredBackup {
                        mode: backup.mode,
                        path,
                        before: before.to_string(),
                        captured_trust: Some(
                            if backup.captured_trust == Integrity::Trusted {
                                TRUSTED
                            } else {
                                UNTRUSTED
                            }
                            .into(),
                        ),
                        bytes,
                        kept: backup.kept,
                    }
                })
                .collect(),
        }
    }

    /// Read one back, for a session working in `root`.
    ///
    /// Anything this build cannot read means the path will not go back: a word it does not know,
    /// and base64 it cannot decode, both land there rather than on "the file was never here",
    /// which is the direction that would have a rewind delete work it merely could not hold.
    ///
    /// The place in the transcript is not read from here and is left at nothing. It is an index
    /// into the list one process drew, and the session reading this draws another; the turn
    /// number is the fact that survives, and the session restoring these points finds the index
    /// again from it.
    ///
    /// The cache figure is left at nothing for a reason of its own: a record keeps none, so
    /// rewinding to a point a resume brought back reports nothing about a cache, where rewinding
    /// to one this process made puts back the figure it is still holding in memory.
    fn into_point(self, root: &Path) -> RewindPoint {
        self.into_point_with_state(root, bravebot_agent::home::directory().as_deref())
    }

    /// [`StoredRewind::into_point`] with the state directory named, so a test does not depend on
    /// whose machine it runs on.
    ///
    /// A backup marked as one of the person's stores is put back with no trust map asked, so the
    /// mark is believed only for a path in `<state>/facts` or `<state>/projects`, or for
    /// `<state>/AGENTS.md` itself. Anywhere else, or with no state directory, what it held is not
    /// kept: a record edited by hand, or one from another machine, cannot carry bytes past the
    /// trust map by claiming the mark (RECALL-5).
    fn into_point_with_state(self, root: &Path, state: Option<&Path>) -> RewindPoint {
        use base64::Engine;
        use bravebot_agent::workspace::{Backup, Before};

        let gaps = self.coverage_gaps();
        let mut wrote_over = self.wrote_over;
        if let Some(coverage) = self.coverage {
            for path in coverage.paths {
                if !wrote_over.iter().any(|backup| backup.path == path) {
                    wrote_over.push(StoredBackup {
                        mode: None,
                        path,
                        before: NOT_KEPT.into(),
                        captured_trust: None,
                        bytes: None,
                        kept: false,
                    });
                }
            }
        }
        let mut trust = restored_rules(root, self.trust.as_deref().unwrap_or_default());
        trust.restore_confined_lines(self.confined_lines_in.as_deref());

        RewindPoint {
            coverage: bravebot_agent::rewind::RewindCoverage::restored(gaps),
            snapshot: TurnSnapshot {
                conversation: self.conversation,
                turns: self.turns,
                tokens: self.tokens,
                split: self.split,
                spend: self.spend,
                timing: self.timing,
                cached: None,
                cached_prompt_tokens: None,
                trust,
                programs: restored_programs(&self.programs, root),
                transcript_len: 0,
                title: self.title,
                was_wrote: self.wrote,
                work: self.work,
                written: self
                    .written
                    .map(|written| written.iter().filter_map(StoredPath::to_path).collect()),
            },
            backups: wrote_over
                .into_iter()
                .map(|held| {
                    let was = match held.before.as_str() {
                        NOTHING => Before::Nothing,
                        BYTES => held
                            .bytes
                            .and_then(|encoded| {
                                base64::engine::general_purpose::STANDARD
                                    .decode(encoded)
                                    .ok()
                            })
                            .map_or(Before::NotKept, Before::Bytes),
                        _ => Before::NotKept,
                    };
                    let path = root.join(held.path);
                    let (was, kept) = match held.kept {
                        true if state.is_some_and(|state| in_the_stores(state, &path)) => {
                            (was, true)
                        }
                        true => (Before::NotKept, false),
                        // A path that climbs lands on a file whose trust the spelling does not
                        // name, so what it held is not put back (TRUST-2). A turn records the
                        // path a write resolved to and never one with a `..`.
                        false if climbs(&path) => (Before::NotKept, false),
                        false => (was, false),
                    };
                    Backup {
                        mode: held.mode,
                        captured_trust: if held.captured_trust.as_deref() == Some(TRUSTED) {
                            Integrity::Trusted
                        } else {
                            Integrity::Untrusted
                        },
                        path,
                        was,
                        kept,
                    }
                })
                .collect(),
            prompt: self.prompt,
        }
    }
}

/// Whether the bytes a kept backup of `path` held may go into a session record: a rules file,
/// `<state>/AGENTS.md` or a project's `rules.md`, which is read as public configuration, or the
/// `id` beside it, or a fact or condition record whose own `label` says public. Anything else,
/// including one with no label, is private.
fn may_record_kept(state: Option<&Path>, path: &Path, held: &[u8]) -> bool {
    let is_a_rules_file = state.is_some_and(|state| {
        let mut spellings = vec![state.to_path_buf()];
        spellings.extend(std::fs::canonicalize(state).ok());
        spellings.iter().any(|state| {
            path == state.join("AGENTS.md")
                || (path
                    .file_name()
                    .is_some_and(|name| name == "rules.md" || name == "id")
                    && path
                        .parent()
                        .and_then(Path::parent)
                        .is_some_and(|projects| projects == state.join("projects")))
        })
    });
    is_a_rules_file
        || std::str::from_utf8(held).is_ok_and(|text| {
            bravebot_agent::recall::fact::Fact::parse("", text).label
                == bravebot_core::label::Confidentiality::Public
        })
}

/// Whether `path` has a `..` component, so that the file it names is not the one its spelling
/// reads as.
fn climbs(path: &Path) -> bool {
    path.components()
        .any(|step| matches!(step, std::path::Component::ParentDir))
}

/// Whether `path` is in the person's fact, rule or record stores under `state`, or is
/// `<state>/AGENTS.md`:
/// the places a backup marked as kept may name. Asked of the state directory as spelled and as it
/// resolves, and a path that climbs with `..` is in neither.
fn in_the_stores(state: &Path, path: &Path) -> bool {
    use std::path::Component;
    if path
        .components()
        .any(|step| matches!(step, Component::ParentDir | Component::CurDir))
    {
        return false;
    }
    let mut spellings = vec![state.to_path_buf()];
    spellings.extend(std::fs::canonicalize(state).ok());
    // A home rules file that is a link is backed up where it lands (RECALL-5), so that file is the
    // name a backup of it carries. Only a link listed as `AGENTS.md` is the person's rules
    // (INSTR-1): a volume that folds case answers the name for an `agents.md` link too.
    let linked = bravebot_agent::preamble::lists_entry_named(state, "AGENTS.md")
        && std::fs::symlink_metadata(state.join("AGENTS.md"))
            .is_ok_and(|meta| meta.file_type().is_symlink())
        && std::fs::canonicalize(state.join("AGENTS.md")).is_ok_and(|lands| path == lands);
    linked
        || spellings.iter().any(|state| {
            path == state.join("AGENTS.md")
                || ["facts", "projects", "ctr"].into_iter().any(|store| {
                    path.strip_prefix(state.join(store))
                        .is_ok_and(|rest| rest.components().next().is_some())
                })
        })
}

/// Whether `trust` vouches for `path`, asked of every spelling a rewind's path can arrive in.
///
/// A path inside the project is relative, which is the spelling a rule about it is written in. One
/// outside arrives whole, and a `/`-joined name built from its components is not always the
/// platform's own spelling, which is how one derived from an absolute name reaches it. The two
/// reach one rule where `/` is already the separator, since the leading empty segment an absolute
/// name joins with is dropped on the way to a key. On Windows they do not, where a rule written in
/// one spelling is invisible to a question asked in the other, and what such a question falls back
/// to is the rule about the directory above the file: after somebody vouches for their project,
/// that answer is "trusted". Neither is the key a rule about a file on a drive letter is held
/// under, which is spelled from `/` (TRUST-18), so that key is asked as well: without it a file in
/// a directory opened by name is decided by the answer about the project.
///
/// So the weakest of the answers is the one taken. A rule marking this path untrusted keeps its
/// bytes out of the record whichever spelling recorded it, and a path no rule covers at all is not
/// vouched for either, since nobody has said anything about it. What that costs on Windows is a
/// path somebody did vouch for under another spelling: its bytes stay out of the record, so the
/// session holding them can still put them back and a resumed one cannot, which is the direction
/// that keeps untrusted bytes out rather than the one that hands them to a planner.
///
/// The host's answer is supplied, so the Windows one can be asked for where the tests run.
fn vouched_for(trust: &TrustStore, path: &Path, backslash_separates: bool) -> bool {
    let joined = path
        .components()
        .map(|part| part.as_os_str().to_string_lossy())
        .collect::<Vec<_>>()
        .join("/");
    let whole = path.to_string_lossy();
    trust.is_trusted(&joined)
        && trust.is_trusted(&whole)
        && trust.is_trusted(&bravebot_core::spelling::to_key(
            &whole,
            backslash_separates,
        ))
}

/// A fork carries no checkout and none of the rules copied for them, so no two records list one
/// directory (CHECKOUT-16). A rule that distrusts a path stays, as it does when a checkout is
/// removed.
fn drop_checkouts(record: &mut Record) {
    let kept = std::mem::take(&mut record.checkouts);
    let Some(rules) = record.trust.as_ref().filter(|_| !kept.is_empty()) else {
        return;
    };
    let mut trust = restored_rules(Path::new(&record.directory), rules);
    for checkout in &kept {
        trust.withdraw_beneath(&checkout.path);
    }
    record.trust = Some(stored_rules(&trust));
}

/// Load weaker decisions last so equivalent path spellings cannot hide them.
fn restored_rules(root: &Path, rules: &[StoredRule]) -> TrustStore {
    restored_rules_with(root, rules, bravebot_agent::workspace::BACKSLASH_SEPARATES)
}

/// [`restored_rules`], with the host's answer about what separates supplied, so the Windows one
/// can be asked for where the tests run.
fn restored_rules_with(root: &Path, rules: &[StoredRule], backslash_separates: bool) -> TrustStore {
    let mut trust = bravebot_agent::workspace::trust_store(root);
    for rule in rules.iter().filter(|rule| rule.integrity == TRUSTED) {
        trust.trust(&replayed(&rule.path, backslash_separates));
    }
    // A trust a completed write left stays one the scope leaves out once the record is read back
    // (HOST-15).
    for rule in rules
        .iter()
        .filter(|rule| rule.integrity == TRUSTED_BY_A_WRITE)
    {
        trust.trust_written(&replayed(&rule.path, backslash_separates));
    }
    for rule in rules.iter().filter(|rule| rule.integrity == "undecided") {
        trust.undecide(&replayed(&rule.path, backslash_separates));
    }
    for rule in rules.iter().filter(|rule| {
        rule.integrity != TRUSTED
            && rule.integrity != TRUSTED_BY_A_WRITE
            && rule.integrity != "undecided"
    }) {
        trust.distrust(&replayed(&rule.path, backslash_separates));
    }
    trust
}

/// A trust map as it is written down.
fn stored_rules(trust: &TrustStore) -> Vec<StoredRule> {
    trust
        .rules_with_origin()
        .map(|(path, integrity, written)| StoredRule {
            path: path.to_string(),
            integrity: match integrity {
                Some(Integrity::Trusted) if written => TRUSTED_BY_A_WRITE,
                Some(Integrity::Trusted) => TRUSTED,
                Some(Integrity::Untrusted) => UNTRUSTED,
                None => "undecided",
            }
            .to_string(),
        })
        .collect()
}

/// A list of vouched-for commands as it is written down, with a tree inside the project kept
/// relative to it the way a trust rule's path and a rewind's are.
fn stored_programs(programs: &TrustedPrograms, project: &Path) -> Vec<StoredCommand> {
    programs
        .iter()
        .map(|c| StoredCommand {
            program: StoredPath::of(&c.program),
            started_as: (c.started_as != c.program).then(|| StoredPath::of(&c.started_as)),
            args: c.args.clone(),
            directory: Some(StoredPath::of(
                c.directory.strip_prefix(project).unwrap_or(&c.directory),
            )),
            routes: c.routes.iter().map(StoredRoute::of).collect(),
        })
        .collect()
}

/// A list of vouched-for commands read back, for a session working in `root`.
///
/// The one place a missing tree is filled in, so the reading that predates the field lives here
/// rather than at each caller. A tree that no longer exists is written down as it was and comes
/// back as it was: it matches no run, so every run asks, which is the direction to fail in.
///
/// A tree written down relative is joined to `root`, so it names the checkout being resumed rather
/// than the one the entry was granted in. An absolute one is read as it stands, which is both the
/// tree outside the project this build writes in full and the tree inside it that a record written
/// by the build before this one holds.
///
/// An entry whose spelling of a path names no path is dropped rather than restored: see
/// [`StoredPath`]. It is the same direction a missing list takes, which is that the run asks.
fn restored_programs(programs: &[StoredCommand], root: &Path) -> TrustedPrograms {
    TrustedPrograms::from_iter(programs.iter().filter_map(|c| {
        let directory = match &c.directory {
            None => root.to_path_buf(),
            Some(written) => match written.to_path()? {
                written if written.is_absolute() => written,
                written => root.join(written),
            },
        };
        let program = c.program.to_path()?;
        let started_as = match &c.started_as {
            Some(written) => written.to_path()?,
            None => program.clone(),
        };
        let routes = c
            .routes
            .iter()
            .map(StoredRoute::to_route)
            .collect::<Option<Vec<_>>>()?;
        Some(
            bravebot_core::programs::Command::new(program, c.args.clone(), directory)
                .started_as(started_as)
                .routed(routes),
        )
    }))
}

impl StoredAside {
    /// Write one down, keeping the answer only where the record may hold it.
    fn of(aside: &Aside) -> Self {
        Self {
            question: aside.question.clone(),
            answer: aside.kept.then(|| aside.answer.clone()).flatten(),
        }
    }

    /// Read one back, for the view rather than for any conversation.
    fn into_aside(self) -> Aside {
        Aside {
            kept: self.answer.is_some(),
            answer: self.answer,
            question: self.question,
        }
    }
}

/// A manifest run as it is written down.
///
/// The same fields as `bravebot_agent::manifest::Attempt`, flattened for the file. Kept as its own
/// type rather than serialising the agent's, because a record on disk outlives the shape of a
/// struct in memory and a `#[serde(default)]` field here is cheaper than a migration.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct StoredManifest {
    #[serde(default)]
    pub shape: Option<String>,
    #[serde(default)]
    pub proposed: Option<String>,
    #[serde(default)]
    pub plan: Option<String>,
    #[serde(default)]
    pub steps: Vec<String>,
    /// Why the run stopped, where it did.
    #[serde(default)]
    pub failure: Option<String>,
}

impl StoredManifest {
    /// Write down what a run produced, finished or not.
    pub fn of(attempt: &bravebot_agent::manifest::Attempt, failure: Option<String>) -> Self {
        Self {
            shape: attempt.shape.clone(),
            proposed: attempt.proposed.clone(),
            plan: attempt.plan.clone(),
            steps: attempt.steps.clone(),
            failure,
        }
    }

    /// How the record reads, for `--resume` of a run that cannot be continued.
    ///
    /// The picker only has a footer. Naming the session on the command line is the way to see
    /// what it produced, so this is the same report a failed live run printed, plus why it
    /// stopped where that was kept.
    pub fn describe(&self) -> String {
        let mut out = bravebot_agent::manifest::Attempt {
            shape: self.shape.clone(),
            proposed: self.proposed.clone(),
            plan: self.plan.clone(),
            steps: self.steps.clone(),
        }
        .describe();
        if let Some(failure) = &self.failure {
            if !out.is_empty() {
                out.push('\n');
            }
            out.push_str(failure);
            out.push('\n');
        }
        out
    }
}

/// A finished outcome replaces cumulative progress; an interrupted run keeps the last report.
pub fn manifest_usage(
    outcome: &Result<bravebot_agent::Outcome, bravebot_agent::TurnError>,
    retained: Option<bravebot_agent::Spent>,
) -> Option<bravebot_agent::Spent> {
    outcome
        .as_ref()
        .ok()
        .map(|done| bravebot_agent::Spent {
            tokens: done.tokens,
            purposes: done.purposes,
            cost: done.cost,
            budgeted_tokens: done.budgeted_tokens,
            output_tokens: done.output_tokens,
            context_tokens: done.context_tokens,
            cached: done.cached,
            cache_misses: done.cache_misses,
            requests: done.timing.activity.requests,
            timing: done.timing,
        })
        .or(retained)
}

/// Write a manifest run into the session store, finished or not, and say what it is called.
///
/// One function for both callers, because a run started from a session and a run started from the
/// command line are the same run and have to be written down the same way: a reader opening one
/// with `--resume` should not be able to tell which of the two started it.
///
/// `None` where there is nothing worth writing: a run the person cancelled, or a failure that
/// produced no attempt to look at. Every other outcome is written, because the run somebody needs
/// to read is the one that stopped. The id it returns is how a session names the run it started.
///
/// Best-effort, like everything else under `~/.bravebot`: a run that cannot be written down still
/// ran, and failing the command because the record did not save would be the wrong trade. The id
/// comes back regardless, since there is no reading of the disk here to tell.
pub fn record_manifest_run(
    project: &Path,
    prompt: &str,
    outcome: &Result<bravebot_agent::Outcome, bravebot_agent::TurnError>,
    retained: Option<bravebot_agent::Spent>,
    front: Front,
    build: &str,
) -> Option<String> {
    let (stored, trust) = match outcome {
        Ok(finished) => (
            finished
                .attempt
                .as_ref()
                .map(|attempt| StoredManifest::of(attempt, None)),
            finished.trust.clone(),
        ),
        Err(bravebot_agent::TurnError::Manifest { attempt, cause }) => (
            Some(StoredManifest::of(attempt, Some(cause.to_string()))),
            TrustStore::new(bravebot_agent::workspace::key_of(project)),
        ),
        // Cancelled, or a failure with nothing to show. Nothing worth a record.
        Err(_) => (
            None,
            TrustStore::new(bravebot_agent::workspace::key_of(project)),
        ),
    };

    let stored = stored?;

    let conversation = bravebot_agent::Conversation::new();
    let snapshot = conversation.snapshot();
    let todos = BTreeMap::new();
    let programs = TrustedPrograms::new();
    let usage = manifest_usage(outcome, retained);
    let tokens = usage.map_or(0, |s| s.tokens);
    let split = usage.map_or(Split::default(), Split::of_spent);
    // One turn, so the breakdown and the total say the same thing. Written anyway, because a
    // reader comparing runs should not have to special-case where the figure came from.
    let spend = BTreeMap::from([(1, tokens)]);
    // Where that one turn's time went, on the same footing. A manifest run is the case where this
    // matters most: a run nobody is watching that spent its afternoon blocked on an approval
    // nobody was there to give leaves this as the only trace of it.
    let measured = usage.map(|s| s.timing);
    let timing = measured
        .map(|timing| BTreeMap::from([(1, timing)]))
        .unwrap_or_default();
    let mut handle = Handle::begin(project, front, build);
    if let Some(service) = outcome.as_ref().ok().and_then(|o| o.backend) {
        handle.set_service(service);
    }
    handle.save(
        prompt,
        Standing {
            history: None,
            // Empty, and it has to be: a manifest run has no conversation, which is the same
            // fact that makes it unresumable. Filling this with something conversation-shaped
            // would make the picker offer to continue a run that cannot be continued.
            conversation: &snapshot,
            turns: 1,
            tokens,
            split,
            spend: &spend,
            timing: &timing,
            model: outcome.as_ref().ok().map(|o| o.model.as_str()),
            todos: &todos,
            // None, and there can be none: an aside is a question a person types beside a
            // conversation, and a manifest run has neither.
            asides: &[],
            trust: &trust,
            programs: &programs,
            directories: &[],
            manifest: Some(&stored),
            // None, on the same footing as the asides: a manifest run plans its whole sequence
            // in advance and is not resumed, so there is no session for a rewind to go back in.
            rewind: &[],
            // None: a manifest run starts no delegate in a checkout of its own.
            checkouts: &[],
            touched: None,
            answered_by_mode: false,
        },
    );
    Some(handle.id().to_string())
}

/// One trust rule as it is written down.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StoredRule {
    pub path: String,
    pub integrity: String,
}

/// A recorded rule's path, spelled the way the map is asked about that path today.
///
/// A record keeps the key a write wrote, and a record written before a key was spelled from `/`
/// keeps whatever the host separated with, a drive letter included. Replaying it verbatim leaves
/// the rule keyed under a name nothing asks about, so a file somebody recorded as untrusted comes
/// back decided by the answer given about the project, which is the direction that fails open
/// (TRUST-18).
fn replayed(path: &str, backslash_separates: bool) -> String {
    bravebot_core::spelling::to_key(path, backslash_separates).into_owned()
}

/// The word for a trusted rule. `restored_rules_with` reads `trusted-by-a-write` as trusted too
/// and `undecided` as undecided; any other word reads as untrusted.
const TRUSTED: &str = "trusted";
/// The word for a trust a completed write left. A reader that does not know it reads it as
/// untrusted, which is the safe direction.
const TRUSTED_BY_A_WRITE: &str = "trusted-by-a-write";
const UNTRUSTED: &str = "untrusted";

/// One vouched-for command as it is written down.
///
/// The arguments are kept as a list rather than joined into a line, because they are matched
/// exactly and a rendering that had to be re-split would be a parser deciding what the user
/// vouched for.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StoredCommand {
    /// The resolved binary the vouch was given for, spelled so that two of them cannot share one
    /// entry: see [`StoredPath`].
    pub program: StoredPath,
    /// The path the program is started by, or absent where that is `program` itself.
    ///
    /// A record written before this field existed has none. The build that wrote it started every
    /// program by the file it resolved to, so absent reads as `program`. Written only where the two
    /// paths differ, so an entry started by its own file is spelled as that build spelled it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub started_as: Option<StoredPath>,
    #[serde(default)]
    pub args: Vec<String>,
    /// The tree the vouch was given in, relative to the project where it is inside it and absolute
    /// where it is not, or absent in a record written before entries held one.
    ///
    /// Relative because the project is what the entry was granted against, so a checkout that is
    /// moved or renamed keeps its entries. The empty string is the project root, which is what
    /// `strip_prefix` leaves of it.
    ///
    /// Absent reads as the workspace root, which is what such an entry meant when it was written:
    /// a vouch could only be spent at the root then, so restoring one as root-scoped resumes the
    /// session with exactly the grant it recorded rather than a wider one.
    #[serde(default)]
    pub directory: Option<StoredPath>,
    /// Where the command's streams went, for an entry made at a line that sent one to the null
    /// device or merged its streams. Absent in a record written before entries held routes, which
    /// reads as no routes: the entry such a record held was the line with its streams as they were.
    /// Written only where there are some, so an entry with none is spelled as it was.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub routes: Vec<StoredRoute>,
}

/// One route of a vouched command as it is written down, the paths spelled as [`StoredPath`] does.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum StoredRoute {
    Stdout { path: StoredPath, append: bool },
    Stdin { path: StoredPath },
    Stderr { path: StoredPath, append: bool },
    Both { path: StoredPath },
    StderrToStdout,
}

impl StoredRoute {
    fn of(route: &Route) -> Self {
        match route {
            Route::Stdout { path, append } => Self::Stdout {
                path: StoredPath::of(path),
                append: *append,
            },
            Route::Stdin { path } => Self::Stdin {
                path: StoredPath::of(path),
            },
            Route::Stderr { path, append } => Self::Stderr {
                path: StoredPath::of(path),
                append: *append,
            },
            Route::Both { path } => Self::Both {
                path: StoredPath::of(path),
            },
            Route::StderrToStdout => Self::StderrToStdout,
        }
    }

    /// The route read back, or `None` where a path has no spelling, which drops the whole entry.
    fn to_route(&self) -> Option<Route> {
        Some(match self {
            Self::Stdout { path, append } => Route::Stdout {
                path: path.to_path()?,
                append: *append,
            },
            Self::Stdin { path } => Route::Stdin {
                path: path.to_path()?,
            },
            Self::Stderr { path, append } => Route::Stderr {
                path: path.to_path()?,
                append: *append,
            },
            Self::Both { path } => Route::Both {
                path: path.to_path()?,
            },
            Self::StderrToStdout => Route::StderrToStdout,
        })
    }
}

/// A path as the record spells it.
///
/// A string for a path that has a text spelling, which is every path anybody types and everything
/// any record written before this field could hold; a list of bytes for a path that has none.
/// Untagged, because JSON tells a string from a list itself, so a record from an earlier build reads
/// back as the paths it always named.
///
/// [`Spelling`] is why a rendering will not do: a vouched entry is keyed on
/// the resolved binary, and `to_string_lossy` gives two binaries whose names differ only in bytes
/// that are not valid UTF-8 one spelling. It is also why a string holding a replacement character
/// names no path, which is what makes such an entry, written by an earlier build, restore as nothing
/// rather than as a vouch for whichever binary now renders that way.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(untagged)]
pub enum StoredPath {
    Text(String),
    Bytes(Vec<u8>),
}

impl StoredPath {
    pub(crate) fn of(path: &Path) -> Self {
        match Spelling::of(path) {
            Spelling::Text(text) => Self::Text(text),
            Spelling::Bytes(bytes) => Self::Bytes(bytes),
        }
    }

    pub fn to_path(&self) -> Option<PathBuf> {
        match self {
            Self::Text(text) => Spelling::Text(text.clone()),
            Self::Bytes(bytes) => Spelling::Bytes(bytes.clone()),
        }
        .into_path()
    }
}

/// One task as it is written down.
///
/// The status is a word rather than the row's marker, because the marker is a glyph this build
/// chose and the status is what the model said. Rebuilding the row from the status means a
/// resumed list is drawn by the same code that draws a live one, so the two cannot diverge.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StoredTask {
    pub content: String,
    pub status: String,
    /// The task as the model wrote it, beside `content`, which is the form the person read.
    /// A record written before this field existed has none, and its tasks resume with `content`
    /// as their only form.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub as_the_planner_had_it: Option<String>,
}

impl StoredTask {
    fn of(row: &Row) -> Self {
        Self {
            content: row.content.clone(),
            status: row.status.to_string(),
            as_the_planner_had_it: Some(row.as_the_planner_had_it.clone()),
        }
    }
}

impl Record {
    /// Old records carry this warning only in their checkpoints.
    pub fn server_children_may_run(&self) -> bool {
        self.server_children_may_run
            || self.rewind.iter().any(|point| {
                point
                    .coverage_gaps()
                    .contains(&bravebot_agent::rewind::CoverageGap::LanguageServer)
            })
    }

    /// The trust map this session had, or `None` if it did not record one.
    ///
    /// An integrity this build does not recognise reads as untrusted, the safe direction, as
    /// [`bravebot_agent::conversation::Snapshot`] already does for the context. A hand-edited or
    /// newer-than-this-build record therefore resumes with less trust rather than more.
    ///
    /// Untrusted rules are replayed last, so two recorded spellings of one path resume as
    /// untrusted. Distinct keys are order-independent, and a record carries no decision order to
    /// honour anyway: it is a sorted list, so leaving a collision to it would let the shorter
    /// spelling decide. A record written before every spelling of a path became one rule can hold
    /// both, and the file the session marked untrusted is the one a resume must not read back as
    /// trusted.
    ///
    /// `root` is the directory the resumed session works in, and the rules inside the project come
    /// back under it. The map holds full paths, and a record keeps the ones inside the project
    /// relative, so re-prefixing here is what lets a record survive the checkout being moved or
    /// renamed: the rules still mean the same files. A rule outside the project is recorded in
    /// full and comes back as it was written.
    ///
    /// A rule beneath an added directory that a resume will not reopen is not restored: the name
    /// was moved, is gone, now leads to another directory, or the record holds no identity for it
    /// ([`RecordedDirectory::leads_there`], the comparison [`Record::reopen_added_directories`]
    /// makes). It would vouch for files nothing can open, and for whatever the name leads to if it
    /// were added again later (TRUST-9, SANDBOX-18). A rule that distrusts a path stays, and so
    /// does every rule when the project root is at or beneath the directory, since those are the
    /// project's own.
    ///
    /// None where the sitting had bypass on: the flag answered for it, and a map that outlives the
    /// flag would be a standing trust no person gave (MODE-4, TRUST-6).
    pub fn trust_map(&self, root: impl AsRef<std::path::Path>) -> Option<TrustStore> {
        if self.trust_answered_by_mode {
            return None;
        }
        let rules = self.trust.as_ref()?;
        let mut trust = restored_rules(root.as_ref(), rules);
        for recorded in self.restorable_directories() {
            if !recorded.leads_there() && !root.as_ref().starts_with(recorded.name) {
                trust
                    .withdraw_beneath(&bravebot_agent::workspace::key_of(Path::new(recorded.name)));
            }
        }
        trust.restore_confined_lines(self.confined_lines_in.as_deref());
        Some(trust)
    }

    /// The programs this session's user vouched for.
    ///
    /// An empty list where a record predates this being kept, which is the safe direction: every
    /// run asks, rather than a resumed session inheriting a permission nobody recorded.
    ///
    /// `root` is the directory the resumed session works in, and it stands for the tree of an entry
    /// written before entries held one: see [`StoredCommand::directory`].
    pub fn trusted_programs(&self, root: &Path) -> TrustedPrograms {
        restored_programs(&self.programs, root)
    }

    /// The checkouts this session kept, for the workspace of the session resuming it to take back
    /// (CHECKOUT-16). `root` is the directory it resumes in, whose `.git` made them.
    ///
    /// One whose recorded delegate number is not one is left out, and the workspace names the rest
    /// it cannot take back.
    pub fn kept_checkouts(&self, root: &Path) -> Vec<bravebot_agent::workspace::SessionCheckout> {
        self.checkouts
            .iter()
            .filter_map(|checkout| checkout.read(root))
            .collect()
    }

    /// Take back the checkouts this session kept into the workspace of the one resuming it, and
    /// say which could not be taken back (CHECKOUT-16).
    ///
    /// None in a session that keeps no state directory, which could not have made them: what the
    /// record lists is left on disk and out of the list. `handle` holds what was not taken back
    /// and writes it with the record again, so the next resume that can reach it finds it.
    pub fn restore_checkouts(&self, workspace: &Workspace, handle: &mut Handle) -> Option<String> {
        if self.checkouts.is_empty() {
            return None;
        }
        let kept = self.kept_checkouts(workspace.root());
        let mut unplaced: Vec<String> = self
            .checkouts
            .iter()
            .filter(|stored| !kept.iter().any(|one| one.id == stored.id))
            .map(|stored| stored.id.clone())
            .collect();
        match bravebot_agent::home::directory().filter(|_| !bravebot_core::incognito::engaged()) {
            Some(state) => unplaced.extend(workspace.restore_session_checkouts(&state, &kept)),
            None => unplaced.extend(kept.iter().map(|one| one.id.clone())),
        }
        handle.unplaced = self
            .checkouts
            .iter()
            .filter(|stored| unplaced.contains(&stored.id))
            .cloned()
            .collect();
        (!unplaced.is_empty()).then(|| {
            t!(
                session_checkout_not_restored,
                count = unplaced.len(),
                ids = unplaced.join(", ")
            )
        })
    }

    /// Open again the directories this session added, and say which could not be opened.
    ///
    /// The map is only half of what `/add-dir` granted, and it is the half that is no use alone:
    /// restoring the rule without the directory leaves every path under it refused for escaping
    /// the workspace, with nothing on screen to say why. So the reachability is restored beside
    /// the rule that vouches for it.
    ///
    /// A directory that has since been moved or deleted comes back as a line for the user rather
    /// than as silence, because the rule about it does come back and a rule about files nothing
    /// can open is the failure this exists to rule out.
    pub fn reopen_added_directories(&self, workspace: &mut Workspace) -> Vec<String> {
        self.restorable_directories()
            .iter()
            .filter_map(|recorded| {
                match workspace.reopen_directory(recorded.name, recorded.identity) {
                    Ok(_) => None,
                    Err(error) => Some(t!(
                        session_reopen_failed,
                        directory = recorded.name,
                        problem = error
                    )),
                }
            })
            .collect()
    }

    /// The device and inode the record holds for the added directory `name`, or None where it
    /// holds none (an older record, or a platform that reads no identity).
    pub fn recorded_identity(&self, name: &str) -> Option<(u64, u64)> {
        self.directory_identities
            .iter()
            .find(|stored| stored.directory == name)
            .map(|stored| (stored.device, stored.inode))
    }

    /// The added directories a resume gives back: none where the sitting had bypass on.
    ///
    /// The rule that vouched for them is not restored (see [`Record::trust_map`]), and a
    /// directory opened with none refuses every path under it. Every client takes the list from
    /// here, so the rule is written once.
    ///
    /// Each carries the identity the record holds for it, so a client that opens them itself
    /// (the desktop) keeps only the ones [`RecordedDirectory::leads_there`] and the terminal's
    /// [`Record::reopen_added_directories`] refuses the same ones (SANDBOX-18).
    pub fn restorable_directories(&self) -> Vec<RecordedDirectory<'_>> {
        match self.trust_answered_by_mode {
            true => Vec::new(),
            false => self
                .directories
                .iter()
                .map(|name| RecordedDirectory {
                    name,
                    identity: self.recorded_identity(name),
                })
                .collect(),
        }
    }

    /// The turns a rewind can go back to, oldest first.
    ///
    /// `root` is the directory the resumed session works in, and the paths inside the project
    /// come back under it, as the trust map's rules do: a rewind is about the files this
    /// checkout has, not the ones the machine that wrote the record had.
    pub fn rewind_points(&self, root: impl AsRef<std::path::Path>) -> Vec<RewindPoint> {
        self.rewind
            .iter()
            .cloned()
            .map(|point| point.into_point(root.as_ref()))
            .collect()
    }

    /// The task lists this session kept, shaped for a screen.
    ///
    /// A status this build does not recognise parses as outstanding work, which is
    /// [`Status::parse`]'s own rule: an item nobody can classify is the one reading that cannot
    /// quietly hide something.
    pub fn todo_rows(&self) -> BTreeMap<usize, Vec<Row>> {
        self.todos
            .iter()
            .map(|(turn, tasks)| {
                let items = tasks
                    .iter()
                    .map(|task| Item::new(task.content.clone(), Status::parse(&task.status)))
                    .collect();
                let mut rows = todo::rows(&List::new(items));
                for (row, task) in rows.iter_mut().zip(tasks) {
                    if let Some(planner) = &task.as_the_planner_had_it {
                        row.as_the_planner_had_it = planner.clone();
                    }
                }
                (*turn, rows)
            })
            .collect()
    }
}

/// One line of the list, without the conversation behind it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Summary {
    pub id: String,
    pub title: String,
    /// The working directory the record says the session ran in.
    ///
    /// On the row because the directory a store is found under is not reversible
    /// ([`key_for`]), and two working directories can map to the same one. A caller listing the
    /// sessions of one directory has to tell them apart by the path the record kept
    /// ([SESSION-28](sessions.md#SESSION-28)).
    pub directory: String,
    /// The word for the front end that wrote the record ([SESSION-29](sessions.md#SESSION-29)),
    /// or `None` for a record written before it was kept.
    pub front: Option<String>,
    pub branch: Option<String>,
    /// The issue the person said the session is for ([PANEL-12](info-panel.md#PANEL-12)), which
    /// the picker searches.
    pub issue: Option<String>,
    /// The pull request the person said the session is for, which the picker searches.
    pub pull_request: Option<String>,
    /// The session this one was started from with `/handoff`, which the picker shows.
    pub handed_off_from: Option<String>,
    pub updated: u64,
    /// What the session takes up, record and audit together.
    pub bytes: u64,
    /// Whether this was a manifest run, which can be read but not continued.
    ///
    /// On the summary rather than left to the record, because the picker has to say so on the
    /// row: finding out only after selecting one is finding out too late.
    pub manifest: bool,
}

/// Charge a turn that failed or was stopped for what its completed requests cost, and say whether
/// there was anything to charge (SESSION-11, SESSION-12, TURN-5).
///
/// A turn that completed no request leaves the record as it was. `spent` is the latest cumulative
/// report, so it is added once. The wall time is the caller's own clock, and the report's own wall
/// figure is left out. The terminal and the desktop window both charge through here.
///
/// A completed request can cost no tokens and still state a cache figure of zero, which is a miss
/// (SESSION-41), so the counts are kept even where there is nothing to charge. The tokens, the
/// turn's row and its time are charged only where there are tokens, as before, and the answer is
/// whether anything was charged.
pub fn charge_failed_turn(
    tokens: &mut u64,
    split: &mut Split,
    spend: &mut std::collections::BTreeMap<usize, u64>,
    timing: &mut std::collections::BTreeMap<usize, bravebot_agent::timing::Timing>,
    turn: usize,
    spent: bravebot_agent::Spent,
    took: std::time::Duration,
) -> bool {
    if spent.tokens == 0 {
        split.cache_misses.add(spent.cache_misses);
        return false;
    }
    *tokens = tokens.saturating_add(spent.tokens);
    split.add(Split::of_spent(spent));
    let row = spend.entry(turn).or_insert(0);
    *row = row.saturating_add(spent.tokens);
    let timing = timing.entry(turn).or_default();
    timing.wall_ms += u64::try_from(took.as_millis()).unwrap_or(u64::MAX);
    timing.add_measured(spent.timing);
    true
}

/// What a session amounts to at the moment it is written down.
///
/// A value rather than a row of arguments, because everything a resume needs restored ends up
/// here and the list was growing one parameter at a time.
#[derive(Debug, Clone, Copy)]
pub struct Standing<'a> {
    pub conversation: &'a Snapshot,
    pub history: Option<&'a [StoredTurn]>,
    pub turns: usize,
    pub tokens: u64,
    /// How many of `tokens` were read and how many written, where that was recorded.
    pub split: Split,
    /// What each turn cost, by turn number.
    pub spend: &'a BTreeMap<usize, u64>,
    /// Where each turn's wall clock went, by turn number.
    pub timing: &'a BTreeMap<usize, bravebot_agent::timing::Timing>,
    /// The model the server reported answering with, or `None` before a turn reached one.
    pub model: Option<&'a str>,
    pub todos: &'a BTreeMap<usize, Vec<Row>>,
    /// Questions asked beside the work, oldest first.
    pub asides: &'a [Aside],
    pub trust: &'a TrustStore,
    pub programs: &'a TrustedPrograms,
    /// The directories added with `/add-dir`, each as the directory it was when the session
    /// recorded it, which the record keeps by device and inode (SANDBOX-18). A workspace's
    /// [`Workspace::added_session_directories`] gives them; a client that keeps names itself reads
    /// each with `ScratchDirectory::observed`.
    pub directories: &'a [bravebot_agent::ScratchDirectory],
    /// What a manifest run produced. `None` for a turn session, which is every session the
    /// interactive interface writes.
    pub manifest: Option<&'a StoredManifest>,
    /// The turns a rewind can go back to, oldest first.
    pub rewind: &'a [RewindPoint],
    /// The checkouts the session keeps (CHECKOUT-15).
    pub checkouts: &'a [bravebot_agent::workspace::SessionCheckout],
    /// What the session's file tools reached, for the record to carry (INSTR-14, INSTR-16). `None`
    /// writes none, which is what a front end that keeps no workspace of its own has.
    pub touched: Option<&'a bravebot_agent::workspace::TouchedRecord>,
    /// Bypass was on at some point in this sitting, so `trust` and `directories` may hold what the
    /// mode answered (MODE-4).
    pub answered_by_mode: bool,
}

/// One turn, as it is added to a record that already exists.
#[derive(Debug, Clone, Copy)]
pub struct Continuation<'a> {
    /// The conversation after the turn.
    pub conversation: &'a Snapshot,
    /// The prompt the turn was given.
    pub prompt: &'a str,
    /// What the turn spent.
    pub tokens: u64,
    /// How many of `tokens` the model read and how many it wrote.
    pub split: Split,
    /// The model the server reported answering with.
    pub model: &'a str,
    /// The trust map after the turn.
    pub trust: &'a TrustStore,
    /// The length of the recounted conversation before the turn and after it.
    pub begins: usize,
    pub ends: usize,
    /// Where the prompt entered the recounted conversation, where the turn said.
    pub prompt_at: Option<usize>,
    /// The turns a rewind can go back to once this one is added, oldest first: the record's own
    /// and the one opened before this turn.
    pub rewind: &'a [RewindPoint],
    /// Where this turn's time went, kept under the turn's number (SESSION-12).
    pub timing: bravebot_agent::timing::Timing,
    /// Bypass was on at some point in this sitting, as [`Standing::answered_by_mode`] says.
    pub answered_by_mode: bool,
}

/// A session worth picking up again, and where to pick it up.
///
/// The id alone is half an answer. `--resume` looks an id up under the working directory it is run
/// in, and `/cd` may have left the record somewhere other than where the process started, so the
/// directory travels with the id rather than being assumed by whoever prints it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Resumable {
    pub id: String,
    /// The working directory the session ended in, which is where its record is.
    pub directory: PathBuf,
}

/// Why [`Handle::branch`] copied nothing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unbranched {
    /// No record exists yet, so there is nothing to copy.
    NothingWritten,
    /// Records are not written here, as in an incognito session, so a copy would not outlive it.
    Unwritable,
    /// A manifest run, which cannot be continued or forked (SESSION-10).
    Refused,
}

/// Which of the two links a session keeps.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Link {
    Issue,
    PullRequest,
}

/// The references a record holds that [`Reference::new`] still accepts, in the order written.
fn read_references(stored: &[StoredReference]) -> Vec<Reference> {
    stored.iter().filter_map(StoredReference::read).collect()
}

/// The address of the GitHub issue or pull request `link` names, or `link` as written where it
/// names none.
fn item_or_as_written(link: &str) -> String {
    bravebot_agent::links::item_address(link).unwrap_or_else(|| link.to_string())
}

/// A link the person wrote, once it has been read as one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Url(String);

impl Url {
    /// `text` as a link, or `None` where it is not one `http` or `https` URL with a host. The link
    /// is drawn in the info panel on every frame, so anything but printable ASCII refuses it: a
    /// newline or an escape could act on the terminal there, and a direction override or a
    /// zero-width character could make the row read as another link.
    ///
    /// A GitHub issue or pull request address is kept as the address of the item, without an
    /// anchor, a query or a page after its number (PANEL-12).
    pub fn read(text: &str) -> Option<Self> {
        bravebot_core::url::web_address(text).map(|text| Self(item_or_as_written(text)))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// A live session, holding where to write and what has been written.
#[derive(Debug, Clone)]
pub struct Handle {
    id: String,
    project: PathBuf,
    started: u64,
    branch: Option<String>,
    title: String,
    issue: Option<String>,
    pull_request: Option<String>,
    handed_off_from: Option<String>,
    /// The notes the person has typed on this session, oldest first.
    notes: Vec<Note>,
    /// The voice lines of this session, oldest first.
    voice: Vec<VoiceLine>,
    /// The keys of the kept facts already injected into a prompt on this session (RECALL-9).
    injected_facts: std::collections::BTreeSet<String>,
    /// The tools loaded with `load_tool` on this session, in the order they were loaded (TOOL-8).
    loaded_tools: Vec<String>,
    /// The kind of item a command created that no later call has named yet (PANEL-18).
    awaited_link: Option<LinkKind>,
    /// What every turn of the session did (OPEN-6).
    work: bravebot_agent::Work,
    /// The files the session wrote (OPEN-6).
    written: Vec<StoredPath>,
    /// The definition the person named on the command line, for the record to carry.
    agent: Option<String>,
    /// The skill `/mode` has in force, for the record to carry (SKILL-21).
    skill_mode: Option<String>,
    /// The level the last turn was sent with, for the record to carry.
    effort: Option<Effort>,
    /// The backend that answered the last turn that reached one, for the record to carry.
    service: Option<bravebot_agent::BackendKind>,
    /// What the session's file tools reached as of the last save that gave it, written again by a
    /// save that gives none (INSTR-14, INSTR-16).
    touched: bravebot_agent::workspace::TouchedRecord,
    /// The issues and pull requests the session met, as of the last turn's save (PANEL-16).
    references: Vec<Reference>,
    /// The requests attributed to a service and model, as of the last turn's save (SESSION-42).
    served: Vec<bravebot_agent::outcome::Served>,
    /// Whether a record for this id is on disk yet.
    ///
    /// An id exists from the first moment, but a session that was opened and abandoned leaves
    /// nothing to pick up again, and offering to resume one is offering something that does not
    /// work.
    wrote: bool,
    /// What the program writing these records is: the version, the commit, and whether the tree had
    /// uncommitted changes.
    ///
    /// Stated once when the session opens rather than at each save, because a session is written
    /// down after every turn and the program running it does not change between two of them.
    /// Supplied rather than read here because this crate cannot see the one that knows: the front
    /// ends depend on it, not the other way round.
    build: String,
    /// Which of the two front ends is doing the writing.
    ///
    /// Stated when the session opens, like the build and for the same reason, and required of
    /// every caller rather than defaulted: a surface that forgot to say would be recorded as the
    /// other one, which is worse than a record that says nothing.
    front: Front,
    server_children_may_run: bool,
    /// Quarantine was turned off when this session was created ([`Record::quarantine_off`]).
    ///
    /// Set by [`Handle::with_quarantine_off`] on a new session and copied from the record on a
    /// resume, so no later read of the settings changes it.
    quarantine_off: bool,
    /// Checkouts the record listed that a resume could not take back, written again with every
    /// save so a state directory that is out of reach for one session does not erase them for the
    /// next (CHECKOUT-16).
    unplaced: Vec<StoredCheckout>,
    /// The lock on the record, held for as long as this session writes it ([SESSION-38]).
    ///
    /// Taken when a record is resumed and at the first write of a session that began here. `None`
    /// before that, and where the filesystem keeps no lock, in which case `revision` is what stops
    /// this session replacing a record somebody else wrote.
    ///
    /// [SESSION-38]: ../../../docs/specs/sessions.md
    claim: Option<Claim>,
    /// The revision of the record this session last read or wrote ([`Record::revision`]).
    revision: u64,
}

/// Why a record cannot be resumed here ([SESSION-38]).
///
/// [SESSION-38]: ../../../docs/specs/sessions.md
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Held {
    /// Another process holds the record, so this one must not write it as well.
    Open {
        /// What `--fork` is given to copy the session instead.
        id: String,
    },
    /// Another process wrote the record after this one read it, so what this one read is out of
    /// date. The process that wrote it has ended, since the lock was free.
    Changed { id: String },
}

impl Held {
    /// The id of the session that was refused.
    pub fn id(&self) -> &str {
        match self {
            Self::Open { id } | Self::Changed { id } => id,
        }
    }

    /// What to say to the person who tried to resume the record: why it was not, and what to do.
    pub fn refusal(&self) -> String {
        match self {
            Self::Open { id } => t!(resume_held_by_another_process, id = id.as_str()),
            Self::Changed { id } => t!(resume_changed_while_opening, id = id.as_str()),
        }
    }
}

/// The lock a process holds on a record for as long as it writes it.
///
/// Held on the file `<id>.lock` beside the record, because the record is replaced by a rename and
/// a lock on it would stay with the file that was replaced. Shared by the clones of a handle, so it
/// ends with the last of them. The kernel drops it when the process ends however it ends, so a
/// session that was killed holds nothing.
#[derive(Debug, Clone)]
struct Claim {
    _file: std::sync::Arc<std::fs::File>,
}

/// The file beside a record whose lock says that a process is writing it.
fn lock_path(directory: &Path, id: &str) -> PathBuf {
    directory.join(format!("{id}.{LOCK_EXTENSION}"))
}

/// Take the lock on the record `id` in `directory`.
///
/// `Err` where another process holds it. `Ok(None)` where no lock can be had, because the file
/// cannot be made or the filesystem keeps none: the record is then guarded only by its revision.
fn claim(directory: &Path, id: &str) -> Result<Option<Claim>, Held> {
    let Ok(file) = bravebot_agent::home::append_to_file(&lock_path(directory, id)) else {
        return Ok(None);
    };
    match file.try_lock() {
        Ok(()) => Ok(Some(Claim {
            _file: std::sync::Arc::new(file),
        })),
        Err(std::fs::TryLockError::WouldBlock) => Err(Held::Open { id: id.to_string() }),
        Err(std::fs::TryLockError::Error(_)) => Ok(None),
    }
}

/// Whether a process holds the record `id` of `project`, this one included.
///
/// Asked before a record is picked up so that a refusal can be said where the person chose it. The
/// answer can be out of date by the time the record is resumed, so the resume asks again.
pub fn is_open_elsewhere(project: &Path, id: &str) -> bool {
    let Some(directory) = project_directory(project) else {
        return false;
    };
    is_held_in(&directory, id)
}

/// [`is_open_elsewhere`] for the directory a project's records are in, which the caller has found.
/// `id` is a session's name, which [`is_a_session_name`] settles before it is joined onto a path.
pub fn is_held_in(directory: &Path, id: &str) -> bool {
    let Ok(file) = std::fs::File::open(lock_path(directory, id)) else {
        return false;
    };
    // A lock this takes is dropped with `file`, when the function returns.
    matches!(file.try_lock(), Err(std::fs::TryLockError::WouldBlock))
}

/// Whether the record at `path` was written by a writer that is not the one that last wrote
/// revision `mine`.
///
/// A file that is not there, cannot be read or says no revision is replaceable: nothing says whose
/// copy it is, which is also what a record from before revisions was written as.
fn superseded(path: &Path, mine: u64) -> bool {
    #[derive(Deserialize)]
    struct Stamp {
        #[serde(default)]
        revision: u64,
    }
    let Ok(bytes) = std::fs::read(path) else {
        return false;
    };
    let Ok(stamp) = serde_json::from_slice::<Stamp>(&bytes) else {
        return false;
    };
    stamp.revision != 0 && stamp.revision != mine
}

impl Handle {
    /// Begin a session for work in `project`, written down as recorded by `front` at `build`.
    ///
    /// Nothing is written yet: a session that is opened and abandoned should not leave a record,
    /// or the list fills with launches nobody meant.
    pub fn begin(project: &Path, front: Front, build: &str) -> Self {
        Self::begin_as(new_id(), project, front, build)
    }

    /// Say the session began at `started` rather than now.
    ///
    /// For a run whose record is only written once its turn has ended: the session began when the
    /// turn did, and a record stamped at the end would give a start equal to its last update.
    pub fn began_at(mut self, started: u64) -> Self {
        self.started = started;
        self
    }

    /// Say whether the session began with quarantine turned off.
    ///
    /// Called by the front end on a session it creates, with what the person's settings said then
    /// ([`Settings::quarantine_off`](bravebot_config::Settings::quarantine_off)). Not for a resumed
    /// session, which takes the value from its record, and not later in a session's life: the value
    /// is stored with the first record.
    pub fn with_quarantine_off(mut self, off: bool) -> Self {
        self.quarantine_off = off;
        self
    }

    /// Whether the session began with quarantine turned off, and so keeps it off for as long as it
    /// is resumed or forked.
    pub fn quarantine_off(&self) -> bool {
        self.quarantine_off
    }

    /// Begin a session under an id that was chosen before it, as a background session's is: the
    /// roster names it by the same id, so the record and the entry are found from one another.
    pub fn begin_as(id: String, project: &Path, front: Front, build: &str) -> Self {
        Self {
            id,
            project: project.to_path_buf(),
            started: now(),
            branch: branch_of(project),
            title: String::new(),
            issue: None,
            pull_request: None,
            handed_off_from: None,
            notes: Vec::new(),
            voice: Vec::new(),
            injected_facts: std::collections::BTreeSet::new(),
            loaded_tools: Vec::new(),
            awaited_link: None,
            work: bravebot_agent::Work::default(),
            written: Vec::new(),
            agent: None,
            skill_mode: None,
            effort: None,
            service: None,
            touched: bravebot_agent::workspace::TouchedRecord::default(),
            references: Vec::new(),
            served: Vec::new(),
            wrote: false,
            server_children_may_run: false,
            quarantine_off: false,
            build: build.to_string(),
            front,
            unplaced: Vec::new(),
            claim: None,
            revision: 0,
        }
    }

    /// Continue the session a record came from, writing back to the same files.
    ///
    /// Stamped with the build and the front end now running rather than the ones in the record:
    /// what the rest of this session writes is written by this program, and what wrote the turns
    /// before it is the caveat the record it came from already carries.
    ///
    /// Takes the lock on the record and keeps it for as long as the handle lives, so that one
    /// process writes a record at a time ([SESSION-38](sessions.md#SESSION-38)). `Err` names the
    /// session where another process holds it, and nothing has been read or written.
    ///
    /// A record that is not on disk has nothing to hold yet, so its lock is taken with its first
    /// write. Nor is anything taken in a session that writes no records, which an incognito one
    /// does not.
    pub fn resuming(
        project: &Path,
        record: &Record,
        front: Front,
        build: &str,
    ) -> Result<Self, Held> {
        let on_disk = project_directory(project)
            .is_some_and(|directory| directory.join(format!("{}.json", record.id)).is_file());
        let directory = on_disk
            .then(|| writable_project_directory(project))
            .flatten();
        let claim = match &directory {
            Some(directory) => claim(directory, &record.id)?,
            None => None,
        };
        // Held now, so nothing writes the record from here. One written since it was read, by a
        // process that ended before the lock was free, is not the record this session is made from.
        if let Some(directory) = &directory
            && superseded(
                &directory.join(format!("{}.json", record.id)),
                record.revision,
            )
        {
            return Err(Held::Changed {
                id: record.id.clone(),
            });
        }
        Ok(Self {
            claim,
            revision: record.revision,
            ..Self::resumed_unlocked(project, record, front, build)
        })
    }

    /// The handle [`Handle::resuming`] makes, before it holds the record.
    fn resumed_unlocked(project: &Path, record: &Record, front: Front, build: &str) -> Self {
        Self {
            id: record.id.clone(),
            project: project.to_path_buf(),
            started: record.started,
            branch: branch_of(project),
            // The placeholder a record with no prompt is titled with does not name the session,
            // so the first prompt typed after a resume still does (SESSION-4).
            title: match record.turns == 0 && record.title == title_from("") {
                true => String::new(),
                false => record.title.clone(),
            },
            // A record written before a link was kept as the item's own address may hold one with
            // an anchor, which the panel would draw as written (PANEL-12).
            issue: record.issue.as_deref().map(item_or_as_written),
            pull_request: record.pull_request.as_deref().map(item_or_as_written),
            handed_off_from: record.handed_off_from.clone(),
            notes: record.notes.clone(),
            voice: record.voice.clone(),
            injected_facts: record.injected_facts.clone(),
            loaded_tools: record.loaded_tools.clone(),
            awaited_link: record.awaited_link.as_deref().and_then(awaited_kind),
            work: record.work,
            written: record.written.clone(),
            agent: record.agent.clone(),
            skill_mode: record.skill_mode.clone(),
            effort: record.effort.as_deref().and_then(Effort::named),
            service: record
                .service
                .as_deref()
                .and_then(bravebot_agent::BackendKind::named),
            touched: record.touched.clone(),
            references: read_references(&record.references),
            served: record.served.clone(),
            // The record it came from is the one being written back to.
            wrote: true,
            server_children_may_run: record.server_children_may_run(),
            quarantine_off: record.quarantine_off,
            build: build.to_string(),
            front,
            // Every checkout the record holds is carried through a save until a front end that
            // restores them says which it took back, so one that restores none does not write
            // them away (CHECKOUT-16).
            unplaced: record.checkouts.clone(),
            claim: None,
            revision: record.revision,
        }
    }

    /// Continue this session in `project`, once the working directory has moved there.
    ///
    /// A record lives under the directory it is about, and the map it carries is written in that
    /// directory's terms: a relative rule means a path under it. Leaving the record where the
    /// session began would put the new directory's map into the old directory's list, so resuming
    /// there would inherit a yes that was given for somewhere else. Moving the record keeps the
    /// two together, which is the whole of what makes an inherited map safe to inherit.
    ///
    /// Nothing already written is moved or removed: what happened before the move happened in the
    /// old directory and is still worth resuming there. The session becomes resumable in its new
    /// home only once it is written there, so it is written here rather than at the end of the next
    /// turn: a session that moved and then slept would otherwise be findable only from the
    /// directory it has left.
    ///
    /// A session with nothing written yet writes nothing, since one that was opened and abandoned
    /// should leave no record anywhere. Its destination moves all the same: the move is not
    /// repeated, so a session that stayed where it was until something was worth writing would
    /// write it under the directory it left, and that record would carry a map spelled against the
    /// directory it is now in.
    pub fn move_to(&mut self, project: &Path, standing: Standing<'_>) {
        let written = self.wrote;
        self.project = project.to_path_buf();
        self.branch = branch_of(project);
        self.wrote = false;
        // The record is written under the new directory, where the lock is taken with the write.
        // What was written under the old one is left there and is not held.
        self.claim = None;

        if !written && standing.turns == 0 {
            return;
        }
        let title = self.title.clone();
        self.save(&title, standing);
    }

    /// Copy this session as `--fork` does and carry on in the copy, which is what `/branch` does.
    ///
    /// The copy is read back from the record on disk, so the caller saves first where the session
    /// holds anything the record does not. A `name` becomes the copy's title in place of the
    /// marked one; an empty one keeps the mark. The original's record and trail are not touched,
    /// and what is returned is how to pick it up again (SESSION-8).
    ///
    /// Refused where nothing was written, because there is no record to copy; where the record
    /// cannot be written, which an incognito session never does; and for a manifest run, which
    /// [`fork`] refuses.
    pub fn branch_off(&mut self, name: &str) -> Result<Resumable, Unbranched> {
        let Some(original) = self.to_resume() else {
            return Err(Unbranched::NothingWritten);
        };
        let Some(directory) = self.directory() else {
            return Err(Unbranched::Unwritable);
        };
        let Some(record) = fork(&self.project, &self.id) else {
            return Err(Unbranched::Refused);
        };
        if !directory.join(format!("{}.json", record.id)).is_file() {
            return Err(Unbranched::Unwritable);
        }
        // The copy has an id nobody else has, so the lock is there to be had. The original's is
        // released when `self` is replaced.
        let Ok(copy) = Self::resuming(&self.project, &record, self.front, &self.build) else {
            return Err(Unbranched::Unwritable);
        };
        *self = copy;
        self.rename(name);
        Ok(original)
    }

    pub fn id(&self) -> &str {
        &self.id
    }

    /// The session this one was started from with `/handoff`, if it was.
    pub fn handed_off_from(&self) -> Option<&str> {
        self.handed_off_from.as_deref()
    }

    /// Say which session this one carries on from, so the picker can show where it came from.
    ///
    /// Takes the source's id from a handle the driver holds and never from text a person or the
    /// planner wrote. Written with the first save like the rest of the record; the source's own
    /// record is not read or touched.
    pub fn hand_off_from(&mut self, source: &str) {
        self.handed_off_from = Some(source.to_string());
    }

    /// The id to hand somebody wanting this session back, or `None` if there is nothing to hand.
    ///
    /// A session with no record on disk cannot be resumed, so its id is not worth printing: a
    /// command that would answer "no session by that name" is worse than saying nothing.
    pub fn resumable(&self) -> Option<&str> {
        self.wrote.then_some(self.id.as_str())
    }

    /// The session to hand back as this one ends: its name, and where to ask for it.
    ///
    /// Nothing where [`Handle::resumable`] has nothing, on the same reasoning.
    pub fn to_resume(&self) -> Option<Resumable> {
        self.resumable().map(|id| Resumable {
            id: id.to_string(),
            directory: self.project.clone(),
        })
    }

    pub fn title(&self) -> &str {
        &self.title
    }

    /// The branch checked out where the session runs, as the resume list shows it.
    pub fn branch(&self) -> Option<&str> {
        self.branch.as_deref()
    }

    /// Call the session something the user chose.
    ///
    /// Takes effect at once rather than at the next turn, by rewriting the record where there is
    /// one: a session renamed and then left alone should be findable under its new name, and one
    /// renamed before its first turn has no record to rewrite yet, so the name waits on the handle
    /// and `save` writes it.
    ///
    /// The name is trimmed and cut to the length a derived title gets, since it goes in the same
    /// column of the same list. An empty name is refused, which the caller reports: silently
    /// keeping the old one would look like the rename worked.
    pub fn rename(&mut self, name: &str) -> bool {
        let name = name.trim();
        if name.is_empty() {
            return false;
        }
        self.title = title_from(name);
        // The rewind points are given up with the old name (SESSION-19), so a record being
        // retitled holds points the session itself no longer has, each describing a session that
        // still had the old name. Carried over, a resume would hand them back to `/undo`, which
        // would rewind to a turn the session it resumed had already given up and rename the
        // session back on the way.
        let title = self.title.clone();
        self.rewrite(|record| {
            record.title = title;
            record.rewind.clear();
        });
        true
    }

    /// Record that the person started this session under the definition `name`, from their own
    /// `--agent` (CLI-17). Written with the next save; a session that names none records none.
    pub fn set_agent(&mut self, name: Option<String>) {
        self.agent = name;
    }

    /// The definition the person named when the session began, if they named one.
    pub fn agent(&self) -> Option<&str> {
        self.agent.as_deref()
    }

    /// Record the skill the person put in force with `/mode`, or `None` once they left it
    /// (SKILL-21). Written with the next save.
    pub fn set_skill_mode(&mut self, name: Option<String>) {
        self.skill_mode = name;
    }

    /// Record the level the last turn was sent with, or `None` where it sent none. Written with the
    /// next save, and kept by a resume until a turn replaces it.
    pub fn set_effort(&mut self, effort: Option<Effort>) {
        self.effort = effort;
    }

    /// The level the last turn was sent with.
    pub fn effort(&self) -> Option<Effort> {
        self.effort
    }

    /// Record which backend answered the turn just finished. Written with the next save, and kept
    /// by a resume until a turn that reaches a backend replaces it, as the model is.
    pub fn set_service(&mut self, service: bravebot_agent::BackendKind) {
        self.service = Some(service);
    }

    /// The backend the next save names, or `None` where no turn has reached one.
    pub fn service(&self) -> Option<bravebot_agent::BackendKind> {
        self.service
    }

    /// Record what the session's file tools have reached, for the next save to write when it
    /// gives none of its own (INSTR-14, INSTR-16).
    pub fn set_touched(&mut self, touched: bravebot_agent::workspace::TouchedRecord) {
        self.touched = touched;
    }

    /// Only a name: each turn resolves it again, so it can name a skill that has since gone.
    pub fn skill_mode(&self) -> Option<&str> {
        self.skill_mode.as_deref()
    }

    /// The link of this kind the person gave the session, if they gave one.
    pub fn link(&self, kind: Link) -> Option<&str> {
        match kind {
            Link::Issue => self.issue.as_deref(),
            Link::PullRequest => self.pull_request.as_deref(),
        }
    }

    /// Say which issue or pull request the session is for, or with `None` that it is for none.
    ///
    /// Takes effect at once, as [`Handle::rename`] does and for its reason. The rewind points stay:
    /// none of them holds a link, so a rewind leaves the links as they are.
    pub fn set_link(&mut self, kind: Link, url: Option<Url>) {
        let url = url.map(|url| url.0);
        match kind {
            Link::Issue => self.issue = url,
            Link::PullRequest => self.pull_request = url,
        }
        let (issue, pull_request) = (self.issue.clone(), self.pull_request.clone());
        self.rewrite(|record| {
            record.issue = issue;
            record.pull_request = pull_request;
        });
    }

    /// Keep each link a turn recorded with `set_link`, the later of two of one kind winning.
    ///
    /// Each address is read as a link again by [`Url::read`] before it is kept, so one that fails
    /// the check of `/issue` and `/pr` sets nothing. A link the turn inferred from the commands it
    /// ran (PANEL-18) is kept only where the record holds none of that kind, so it never replaces one
    /// the person gave or `set_link` recorded. Returns whether the record changed or a link was
    /// recorded, so a front end knows to show the links the record now holds.
    pub fn apply_links(&mut self, links: &[bravebot_agent::links::LinkSet]) -> bool {
        use bravebot_agent::links::LinkKind;
        let mut kept = false;
        for set in links {
            let kind = match set.kind {
                LinkKind::Issue => Link::Issue,
                LinkKind::PullRequest => Link::PullRequest,
            };
            if set.inferred && self.link(kind).is_some() {
                continue;
            }
            self.set_link(kind, Url::read(&set.url));
            kept = true;
        }
        kept
    }

    /// The notes a person has typed on this session, oldest first.
    pub fn notes(&self) -> &[Note] {
        &self.notes
    }

    /// The keys of the kept facts already injected into a prompt on this session (RECALL-9).
    pub fn injected_facts(&self) -> &std::collections::BTreeSet<String> {
        &self.injected_facts
    }

    /// Take the set a turn returned. Written with the record at the turn's save.
    pub fn set_injected_facts(&mut self, injected: std::collections::BTreeSet<String>) {
        self.injected_facts = injected;
    }

    /// The tools loaded with `load_tool` on this session, in the order they were loaded (TOOL-8).
    pub fn loaded_tools(&self) -> &[String] {
        &self.loaded_tools
    }

    /// Take the list a turn returned. Written with the record at the turn's save.
    pub fn set_loaded_tools(&mut self, loaded: Vec<String>) {
        self.loaded_tools = loaded;
    }

    /// The kind of item a command created that no later call has named yet, which the next turn
    /// begins by waiting for (PANEL-18).
    pub fn awaited_link(&self) -> Option<LinkKind> {
        self.awaited_link
    }

    /// Take the kind a turn ended still waiting for, or `None` where it ended waiting for none.
    /// Written with the record at the turn's save.
    pub fn set_awaited_link(&mut self, awaited: Option<LinkKind>) {
        self.awaited_link = awaited;
    }

    /// What every turn of the session did (OPEN-6).
    pub fn work(&self) -> bravebot_agent::Work {
        self.work
    }

    /// Take the session's record of what its turns did. Written with the record at the turn's save.
    pub fn set_work(&mut self, work: bravebot_agent::Work) {
        self.work = work;
    }

    /// Take the files the session wrote, written with the record at the turn's save (OPEN-6).
    pub fn set_written(&mut self, written: &[PathBuf]) {
        self.written = written.iter().map(|path| StoredPath::of(path)).collect();
    }

    /// Take the issues and pull requests the session met, written with the record at the turn's
    /// save (PANEL-16). Replaces the list whole.
    pub fn set_references(&mut self, references: &[Reference]) {
        self.references = references.to_vec();
    }

    pub fn references(&self) -> &[Reference] {
        &self.references
    }

    /// Take the requests the session attributed to a service and model, written with the record at
    /// the turn's save (SESSION-42). Replaces the list whole, keeping the latest
    /// [`bravebot_agent::outcome::Served::KEPT`].
    pub fn set_served(&mut self, mut served: Vec<bravebot_agent::outcome::Served>) {
        bravebot_agent::outcome::Served::keep_latest(&mut served);
        self.served = served;
    }

    /// The requests the session attributed to a service and model, oldest first (SESSION-42).
    pub fn served(&self) -> &[bravebot_agent::outcome::Served] {
        &self.served
    }

    /// Add a note a person typed, belonging to `turn`, and write it to the record at once.
    ///
    /// Written at once because a note is typed while a turn runs, and the record is otherwise
    /// written only when the turn ends. A session with no record yet carries the note until its
    /// first save. Text that is empty once trimmed is not a note and is not added.
    ///
    /// Where no record can be written, as in an incognito session, the note is held by the handle
    /// and reaches no record: the answer says so, so that nobody is told it was kept.
    pub fn add_note(&mut self, turn: usize, text: &str) -> Noted {
        let text = text.trim();
        if text.is_empty() {
            return Noted::Empty;
        }
        self.notes.push(Note {
            turn,
            by: NoteAuthor::Person,
            text: text.to_string(),
        });
        let notes = self.notes.clone();
        self.rewrite(|record| record.notes = notes);
        if self.directory().is_some() {
            Noted::Kept
        } else {
            Noted::Unwritable
        }
    }

    /// Add voice lines to this session and write them at once ([SESSION-44](sessions.md#SESSION-44)).
    ///
    /// The lines reach the record and never the conversation. A session with no record yet gets a
    /// first one holding the lines, so a call with no typed turn is kept. Where no record can be
    /// written they are held by the handle only.
    pub fn add_voice(&mut self, lines: Vec<VoiceLine>) {
        if lines.is_empty() {
            return;
        }
        self.voice.extend(lines);
        let past = self.voice.len().saturating_sub(MOST_VOICE_LINES);
        self.voice.drain(..past);
        if !self.wrote {
            self.save_first_record(Vec::new());
            // Nothing was answered for this record, and a trust map with no rules reads on resume
            // as an answer that trusts nothing, so the project's trust question would never be
            // asked. Without the field, a resume asks as it does for a session with no record.
            self.rewrite(|record| record.trust = None);
            return;
        }
        let voice = self.voice.clone();
        self.rewrite(|record| record.voice = voice);
    }

    /// Hold voice lines on a session that has no record yet, as a fork does for its parent's
    /// ([SESSION-44](sessions.md#SESSION-44)). Nothing is written: the first record the session
    /// saves carries them.
    pub fn carry_voice(&mut self, lines: Vec<VoiceLine>) {
        self.voice = lines;
    }

    /// Where the checkouts this session lists but could not place are. A fork is given neither them
    /// nor the rules copied for them (CHECKOUT-16).
    pub fn unplaced_checkouts(&self) -> impl Iterator<Item = &Path> {
        self.unplaced
            .iter()
            .map(|held| Path::new(held.path.as_str()))
    }

    /// The voice lines held for this session, oldest first.
    pub fn voice(&self) -> &[VoiceLine] {
        &self.voice
    }

    /// Amend the record on disk, if the session has one yet.
    ///
    /// Read, amended and written rather than rebuilt, because everything else in the record belongs
    /// to the turns that produced it and this knows none of it.
    fn rewrite(&mut self, amend: impl FnOnce(&mut Record)) {
        let Some(directory) = self.directory() else {
            return;
        };
        let path = directory.join(format!("{}.json", self.id));
        let Some(mut record) = read(&path) else {
            return;
        };
        // A record another writer has replaced is not this session's to amend: what it holds is
        // that writer's, and writing it back under this session's revision would claim it.
        if record.revision != 0 && record.revision != self.revision {
            return;
        }
        amend(&mut record);
        record.updated = now();
        record.revision = self.revision + 1;
        record.server_children_may_run = record.server_children_may_run();

        let Ok(body) = serde_json::to_vec_pretty(&record) else {
            return;
        };
        // Beside and renamed, as `save` does, so an interrupted rename leaves the record it had.
        if replace_record(&directory, &self.id, &path, &body).is_ok() {
            self.revision = record.revision;
        }
    }

    /// Whether a language server this session started may have left processes that still write.
    pub fn server_children_may_run(&self) -> bool {
        self.server_children_may_run
    }

    /// Forks discard checkpoints, but cannot stop server descendants that may still write.
    pub fn inherit_rewind_warnings(&mut self, parent: &Self) {
        self.server_children_may_run |= parent.server_children_may_run;
    }

    /// Preserve warnings whose effects can outlive the point being consumed.
    pub fn retain_rewind_coverage(&mut self, coverage: &bravebot_agent::rewind::RewindCoverage) {
        self.server_children_may_run |= coverage
            .gaps()
            .contains(&bravebot_agent::rewind::CoverageGap::LanguageServer);
    }

    /// Write the session down as it now stands.
    ///
    /// Called after each turn rather than at the end, because the end may never come: a session
    /// that was killed, or whose machine slept and never woke, is exactly the one worth
    /// resuming.
    pub fn save(&mut self, first_prompt: &str, standing: Standing<'_>) {
        for point in standing.rewind {
            self.retain_rewind_coverage(&point.coverage);
        }
        // A prompt with nothing in it titles the record without settling the session's name, so the
        // first prompt that says something still names it (SESSION-4).
        if self.title.is_empty() && !first_prompt.trim().is_empty() {
            self.title = title_from(first_prompt);
        }

        let Some(directory) = self.directory() else {
            return;
        };
        let title = match self.title.is_empty() {
            true => title_from(first_prompt),
            false => self.title.clone(),
        };

        let mut record = Record {
            server_children_may_run: self.server_children_may_run,
            trust_answered_by_mode: standing.answered_by_mode,
            quarantine_off: self.quarantine_off,
            id: self.id.clone(),
            directory: self.project.display().to_string(),
            branch: self.branch.clone(),
            issue: self.issue.clone(),
            pull_request: self.pull_request.clone(),
            handed_off_from: self.handed_off_from.clone(),
            notes: self.notes.clone(),
            voice: self.voice.clone(),
            injected_facts: self.injected_facts.clone(),
            loaded_tools: self.loaded_tools.clone(),
            awaited_link: self.awaited_link.map(awaited_word),
            work: self.work,
            written: self.written.clone(),
            references: self.references.iter().map(StoredReference::of).collect(),
            served: self.served.clone(),
            title,
            started: self.started,
            updated: now(),
            // Counted by `write`, which knows the revision this session last wrote.
            revision: 0,
            turns: standing.turns,
            tokens: standing.tokens,
            split: standing.split,
            model: standing.model.map(str::to_string),
            service: self.service.map(|kind| kind.as_str().to_string()),
            effort: self.effort.map(|level| level.as_str().to_string()),
            spend: standing.spend.clone(),
            timing: standing.timing.clone(),
            todos: standing
                .todos
                .iter()
                .map(|(turn, rows)| (*turn, rows.iter().map(StoredTask::of).collect()))
                .collect(),
            trust: Some(stored_rules(standing.trust)),
            confined_lines_in: standing.trust.confined_lines_root().map(str::to_string),
            programs: stored_programs(standing.programs, &self.project),
            directories: standing
                .directories
                .iter()
                .map(|d| d.path().display().to_string())
                .collect(),
            directory_identities: standing
                .directories
                .iter()
                .filter_map(|d| {
                    d.identity().map(|(device, inode)| StoredIdentity {
                        directory: d.path().display().to_string(),
                        device,
                        inode,
                    })
                })
                .collect(),
            build: Some(self.build.clone()),
            front: Some(self.front.recorded().to_string()),
            conversation: standing.conversation.clone(),
            history: standing.history.map(<[StoredTurn]>::to_vec),
            asides: standing.asides.iter().map(StoredAside::of).collect(),
            manifest: standing.manifest.cloned(),
            rewind: standing
                .rewind
                .iter()
                .map(|point| StoredRewind::of(point, &self.project))
                .collect(),
            checkouts: standing
                .checkouts
                .iter()
                .map(StoredCheckout::of)
                .chain(
                    self.unplaced
                        .iter()
                        .filter(|held| !standing.checkouts.iter().any(|one| one.id == held.id))
                        .cloned(),
                )
                .collect(),
            agent: self.agent.clone(),
            skill_mode: self.skill_mode.clone(),
            touched: match standing.touched {
                Some(touched) => touched.clone(),
                None => self.touched.clone(),
            },
        };

        self.write(&directory, &mut record);
    }

    /// Checkpoint the board without committing an unfinished turn's messages or
    /// approvals. Use the session's lock and revision for every update (DELEGATE-41).
    pub fn save_board(&mut self, board: Vec<bravebot_agent::conversation::StoredTask>) {
        if self.wrote {
            if let Some(directory) = self.directory()
                && let Some(mut record) = load(&self.project, &self.id)
            {
                record.conversation.board = board;
                self.write(&directory, &mut record);
            }
            return;
        }
        self.save_first_record(board);
    }

    /// Write a first record that holds no completed turn, only what the handle holds beside the
    /// conversation: the board given, the notes and the voice lines.
    fn save_first_record(&mut self, board: Vec<bravebot_agent::conversation::StoredTask>) {
        // A first turn has no completed exchange to restore yet.
        let mut snapshot = bravebot_agent::Conversation::new().snapshot();
        snapshot.board = board;
        self.save(
            "",
            Standing {
                history: None,
                conversation: &snapshot,
                turns: 0,
                tokens: 0,
                split: Default::default(),
                spend: &BTreeMap::new(),
                timing: &BTreeMap::new(),
                model: None,
                todos: &BTreeMap::new(),
                asides: &[],
                trust: &TrustStore::new(&self.project),
                programs: &TrustedPrograms::default(),
                directories: &[],
                manifest: None,
                rewind: &[],
                checkouts: &[],
                touched: None,
                answered_by_mode: false,
            },
        );
    }

    /// Write `record` under `directory`, and remember that this session now has one on disk.
    ///
    /// Written only by the process that holds the record ([SESSION-38](sessions.md#SESSION-38)): a
    /// session that began here takes the lock with its first write, and a write is refused where
    /// another process holds the record or has written it since this session last did. Refused is
    /// `false`, which a save treats as it treats a record it cannot write, and the record on disk
    /// is left as it is.
    fn write(&mut self, directory: &Path, record: &mut Record) -> bool {
        if self.claim.is_none() {
            match claim(directory, &self.id) {
                Ok(claim) => self.claim = claim,
                Err(_) => return false,
            }
        }
        let path = directory.join(format!("{}.json", self.id));
        if superseded(&path, self.revision) {
            return false;
        }
        record.revision = self.revision + 1;
        let Ok(body) = serde_json::to_vec_pretty(record) else {
            return false;
        };

        // Written beside and renamed, so a session killed mid-write leaves the last good record
        // rather than half of a new one.
        let written = replace_record(directory, &self.id, &path, &body).is_ok();
        if written {
            self.wrote = true;
            self.revision = record.revision;
        }
        written
    }

    /// Add one turn to the record this session was resumed from, and write it back.
    ///
    /// Everything the turn did not touch is written as it was read: the asides, the task lists, the
    /// timings, the vouched-for programs and the checkouts. A front end that rebuilt the record
    /// from the pieces it holds would have to hold all of them, and a one-shot run holds none, so
    /// rebuilding would erase what an interactive session recorded.
    ///
    /// The rewind points are replaced by `next.rewind` ([SESSION-19](sessions.md#SESSION-19)).
    /// Left as read, the newest would be the one opened before the record's previous turn, and an
    /// undo would take the conversation back past both turns while putting back only the earlier
    /// one's files.
    ///
    /// Whether the turn is entered in the display history follows the record: one that keeps a
    /// history gains the turn, and one that never kept one is not given boundaries now
    /// ([SESSION-25](sessions.md#SESSION-25)).
    ///
    /// `false` where nothing was written, which includes an incognito session.
    pub fn save_continuation(&mut self, mut record: Record, next: Continuation<'_>) -> bool {
        record.trust_answered_by_mode |= next.answered_by_mode;
        let Some(directory) = self.directory() else {
            return false;
        };
        let number = record.turns + 1;
        if let Some(history) = record.history.as_mut() {
            history.push(StoredTurn::completed(
                number,
                next.prompt,
                next.begins,
                next.ends,
                next.prompt_at,
            ));
        }
        record.turns = number;
        record.tokens = record.tokens.saturating_add(next.tokens);
        record.split.add(next.split);
        let row = record.spend.entry(number).or_insert(0);
        *row = row.saturating_add(next.tokens);
        record.timing.insert(number, next.timing);
        record.model = Some(next.model.to_string());
        record.conversation = next.conversation.clone();
        record.trust = Some(stored_rules(next.trust));
        record.confined_lines_in = next.trust.confined_lines_root().map(str::to_string);
        // Read before the points are replaced: an older record carries the warning only in them.
        let warned = record.server_children_may_run();
        record.rewind = next
            .rewind
            .iter()
            .map(|point| StoredRewind::of(point, &self.project))
            .collect();
        record.server_children_may_run = warned || record.server_children_may_run();
        record.updated = now();
        record.branch = self.branch.clone();
        record.build = Some(self.build.clone());
        record.front = Some(self.front.recorded().to_string());
        record.agent = self.agent.clone();
        record.skill_mode = self.skill_mode.clone();
        record.effort = self.effort.map(|level| level.as_str().to_string());
        record.service = self.service.map(|kind| kind.as_str().to_string());
        record.touched = self.touched.clone();
        // The handle holds every note typed on this session, including ones added after the record
        // this continuation was read from.
        record.notes = self.notes.clone();
        record.voice = self.voice.clone();
        record.injected_facts = self.injected_facts.clone();
        record.loaded_tools = self.loaded_tools.clone();
        record.awaited_link = self.awaited_link.map(awaited_word);
        record.work = self.work;
        record.written = self.written.clone();
        record.references = self.references.iter().map(StoredReference::of).collect();
        record.served = self.served.clone();
        self.write(&directory, &mut record)
    }

    /// Append what one turn's gates decided.
    ///
    /// One JSON object per line, so the file can be grown a turn at a time and read with
    /// ordinary tools. What goes in it is gate names, labels and paths: the audit says what was
    /// allowed and why, never what the content was.
    pub fn append_audit(&self, turn: usize, events: &[crate::audit::Stamped]) {
        if let Some(directory) = self.directory() {
            append_audit_in(&directory, &self.id, turn, events);
        }
    }

    /// What keeping this session's vectors caught up with `snapshot`, its record as turn `turn`
    /// saved it, takes. Nothing in an incognito session.
    pub fn index_job(
        &self,
        snapshot: bravebot_agent::conversation::Snapshot,
        turn: usize,
    ) -> Option<crate::indexer::Job> {
        let directory = self.directory()?;
        Some(crate::indexer::Job::new(
            &directory, &self.id, snapshot, turn,
        ))
    }

    /// Drop what the turns from `from_turn` on decided.
    ///
    /// A rewound turn's gates decided about a turn that is no longer in the conversation, and a
    /// trail that still holds them describes a session nobody can read back. A line the file was
    /// not written by this program is kept rather than dropped: an unreadable trail is somebody
    /// else's to explain, and quietly deleting it would be the wrong answer to it.
    pub fn truncate_audit(&self, from_turn: usize) {
        let Some(directory) = self.directory() else {
            return;
        };
        let path = directory.join(format!("{}.audit.jsonl", self.id));
        let Ok(contents) = std::fs::read_to_string(&path) else {
            return;
        };
        let mut kept = String::new();
        for line in contents.lines() {
            if let Ok(entry) = serde_json::from_str::<serde_json::Value>(line)
                && let Some(turn) = entry["turn"].as_u64()
                && turn as usize >= from_turn
            {
                continue;
            }
            kept.push_str(line);
            kept.push('\n');
        }
        let _ = bravebot_agent::home::write_file(&path, kept.as_bytes());
    }

    /// Cut from this session's vectors the rows naming messages a rewind took out of the record,
    /// which now has `record_length` ordinals ([`crate::vectors::record_length`]).
    ///
    /// Without it, the messages the session goes on to add would take the ordinals of the ones
    /// that went, and the rows written for those would name the wrong words.
    pub fn truncate_vectors(&self, record_length: u32) {
        if let Some(directory) = self.directory() {
            let path = crate::vectors::path_of(&directory, &self.id);
            if crate::vectors::truncate(&path, record_length).is_err() {
                crate::vectors::remove(&path).ok();
            }
        }
    }

    /// Remove what this session wrote, for a rewind that went back past its first turn.
    ///
    /// A record of a session with no turns in it is a session nobody can resume into anything,
    /// and leaving one behind would put an empty row in the list for every rewind. The handle
    /// goes back to being unwritten under the title it held before the turn, so a session nobody
    /// named is named by its next prompt, and one `/rename` named keeps that name.
    pub fn discard_unwritten(&mut self, before: &str) {
        if let Some(directory) = self.directory() {
            let _ = std::fs::remove_file(directory.join(format!("{}.json", self.id)));
            let _ = std::fs::remove_file(directory.join(format!("{}.audit.jsonl", self.id)));
            let _ = std::fs::remove_file(directory.join(format!(
                "{}.{}",
                self.id,
                crate::search::INDEX_EXTENSION
            )));
            crate::vectors::remove(&crate::vectors::path_of(&directory, &self.id)).ok();
        }
        self.wrote = false;
        self.title = before.to_string();
    }

    /// This session's own directory, resolved the way every writer resolves one.
    fn directory(&self) -> Option<PathBuf> {
        writable_project_directory(&self.project)
    }

    /// Whether a record of this session can be written, which an incognito session or a session
    /// directory that cannot be made never allows. A caller that would change the session before
    /// a command that needs a record asks this first, so a refusal leaves the session as it was.
    pub fn can_write_record(&self) -> bool {
        self.directory().is_some()
    }
}

/// [`Handle::append_audit`] for session `id` in `directory`, the directory its record is in.
pub(crate) fn append_audit_in(
    directory: &Path,
    id: &str,
    turn: usize,
    events: &[crate::audit::Stamped],
) {
    let mut body = String::new();
    for stamped in events {
        // The event's own time, not this moment. A turn is written down once, at the end, so
        // stamping here made every event in it share a second and left the trail unable to
        // say which came first or how long anything took.
        let line = serde_json::json!({
            "at": stamped.at,
            "turn": turn,
            "event": crate::audit::as_json(&stamped.event, stamped.from),
        });
        body.push_str(&line.to_string());
        body.push('\n');
    }

    let path = directory.join(format!("{id}.audit.jsonl"));
    bravebot_agent::home::append_to_file(&path)
        .and_then(|mut file| file.write_all(body.as_bytes()))
        .ok();
}

/// Sessions for this project, newest first.
///
/// A record that will not parse is left out rather than reported: an unreadable file should cost
/// its own line in the list and nothing more.
pub fn list(project: &Path) -> Vec<Summary> {
    let Some(directory) = project_directory(project) else {
        return Vec::new();
    };
    let Ok(entries) = std::fs::read_dir(&directory) else {
        return Vec::new();
    };

    let mut summaries: Vec<Summary> = entries
        .filter_map(Result::ok)
        .filter(|entry| entry.path().extension().is_some_and(|e| e == "json"))
        .filter_map(|entry| {
            let listed = read_listing(&entry.path())?;
            let audit = directory.join(format!("{}.audit.jsonl", listed.id));
            let bytes = size_of(&entry.path()) + size_of(&audit);
            Some(Summary {
                id: listed.id,
                title: listed.title,
                directory: listed.directory,
                front: listed.front,
                branch: listed.branch,
                issue: listed.issue,
                pull_request: listed.pull_request,
                handed_off_from: listed.handed_off_from.filter(|id| is_session_id(id)),
                updated: listed.updated,
                bytes,
                manifest: listed.manifest.is_some(),
            })
        })
        .collect();

    newest_first(&mut summaries);
    summaries
}

/// Order a list so the most recently written session comes first.
///
/// The picker offers the top entry, so the direction is the behaviour rather than a detail of
/// how the list is built. Named and separate because a reversed comparator is silent: the list
/// still renders, just with the session someone is least likely to want at the top.
fn newest_first(summaries: &mut [Summary]) {
    summaries.sort_by_key(|s| std::cmp::Reverse(s.updated));
}

/// The session to pick up when nobody named one: the most recent one worth continuing.
///
/// A manifest run is passed over rather than refused. It is a session in every other respect, but
/// it holds no conversation, so continuing it is not a thing that exists; the alternative is
/// answering a request to carry on with a complaint about a session the person never asked for.
pub fn most_recent(project: &Path) -> Option<Summary> {
    continuable(list(project))
}

/// The first entry of a newest-first list that can be carried on from.
///
/// Separate from the lookup above so the choice can be tested without a filesystem: which entry
/// of a list is taken is the behaviour, and it is silent when it is wrong.
fn continuable(sessions: Vec<Summary>) -> Option<Summary> {
    sessions.into_iter().find(|session| !session.manifest)
}

/// The ids of every checkout a record of this project's lists (CHECKOUT-16), or `None` where one
/// cannot be told: a record that will not parse might list any of them, so the caller has to
/// assume it does.
pub fn listed_checkouts(project: &Path) -> Option<std::collections::HashSet<String>> {
    let directory = project_directory(project)?;
    let mut listed = std::collections::HashSet::new();
    let entries = match std::fs::read_dir(&directory) {
        Ok(entries) => entries,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Some(listed),
        Err(_) => return None,
    };
    for entry in entries {
        let path = entry.ok()?.path();
        if path.extension().is_none_or(|e| e != "json") {
            continue;
        }
        listed.extend(read(&path)?.checkouts.into_iter().map(|one| one.id));
    }
    Some(listed)
}

/// As a session opens, remove the checkouts under this working directory's key that no record
/// lists and no running session holds, with their `worktrees/<id>` entries (CHECKOUT-16). Off the
/// thread the session opens on, since a leftover can hold a large build tree. Nothing where there
/// is no writable state directory, as in an incognito session, or where a record cannot be read.
pub fn sweep_unlisted_checkouts(workspace: &Workspace) {
    let Some(state) = bravebot_agent::home::writable() else {
        return;
    };
    let workspace = workspace.clone();
    let _ = std::thread::Builder::new()
        .name("checkout sweep".into())
        .spawn(move || sweep_unlisted_checkouts_in(&workspace, &state));
}

/// The sweep [`sweep_unlisted_checkouts`] runs on its thread, taken to completion on the calling
/// one: remove the checkouts under `workspace`'s key in `state` that no record lists and nothing
/// holds. Nothing is removed where a record of the project cannot be read, since that record might
/// list any of them.
pub fn sweep_unlisted_checkouts_in(workspace: &Workspace, state: &Path) {
    if let Some(listed) = listed_checkouts(workspace.root()) {
        workspace.sweep_checkouts(state, &|id| listed.contains(id));
    }
}

/// What `/checkouts` names beside the ones this session keeps: the checkouts no record lists, where
/// nothing removes them (CHECKOUT-16). Empty where the opening sweep removes them.
pub fn unlisted_checkouts(workspace: &Workspace) -> Vec<(String, std::path::PathBuf)> {
    if cfg!(unix) {
        return Vec::new();
    }
    checkouts_no_record_lists(workspace)
}

/// The checkouts under this working directory's key that no record lists and this session does not
/// keep, with their paths. Empty where a record cannot be read, since that record might list any of
/// them.
///
/// Another running session may be using one, which nothing here can tell, so the answer is
/// something to name and not something to remove.
pub fn checkouts_no_record_lists(workspace: &Workspace) -> Vec<(String, std::path::PathBuf)> {
    let Some(state) = bravebot_agent::home::directory() else {
        return Vec::new();
    };
    let Some(listed) = listed_checkouts(workspace.root()) else {
        return Vec::new();
    };
    workspace.unlisted_checkouts(&state, &|id| listed.contains(id))
}

/// Read one session back, by the id the list gave.
pub fn load(project: &Path, id: &str) -> Option<Record> {
    let directory = project_directory(project)?;
    read(&directory.join(format!("{id}.json")))
}

/// A turn of a session in this project that was addressed to a definition for that turn alone
/// ([SESSION-39](../../../docs/specs/sessions.md#SESSION-39)).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AddressedForOneTurn {
    /// The record that holds it.
    pub id: String,
    pub title: String,
    /// The working directory the record says the session ran in.
    pub directory: String,
    /// Where its prompt is among the things the user said, which is the ordinal `session.fork`
    /// cuts on and `session.open` numbers a user row with.
    pub prompt: usize,
    /// When its prompt was said, in seconds since the epoch.
    pub at: u64,
    /// The last thing the assistant said before the next prompt, or `None` where it said nothing.
    pub replied: Option<String>,
}

/// Every turn of a session in this project that was addressed to `definition` for that turn
/// alone, newest first ([SESSION-39](../../../docs/specs/sessions.md#SESSION-39)).
///
/// Read from what the driver recorded on each turn's opening line, so a session deleted, rewound
/// or resent says what it holds now. A fork copies the exchanges before its cut with the times
/// they were said, and an exchange said before its record started is the source's, so a fork
/// lists only its own turns. A line recorded before the time was kept is not listed.
pub fn addressed_for_one_turn(project: &Path, definition: &str) -> Vec<AddressedForOneTurn> {
    let mut found: Vec<AddressedForOneTurn> = list(project)
        .into_iter()
        .filter(|summary| !summary.manifest)
        .filter_map(|summary| load(project, &summary.id))
        .flat_map(|record| addressed_for_one_turn_in(&record, definition))
        .collect();
    found.sort_by_key(|found| std::cmp::Reverse(found.at));
    found
}

fn addressed_for_one_turn_in(record: &Record, definition: &str) -> Vec<AddressedForOneTurn> {
    use bravebot_agent::conversation::Said;
    let recounted = bravebot_agent::Conversation::restored(record.conversation.clone()).recounted();
    recounted
        .iter()
        .enumerate()
        .filter(|(_, said)| matches!(said, Said::User(..)))
        .enumerate()
        .filter_map(|(prompt, (index, said))| match said {
            Said::User(_, Some(address))
                if !address.standing
                    && address.definition == definition
                    && address.at.is_some_and(|at| at >= record.started) =>
            {
                Some(AddressedForOneTurn {
                    id: record.id.clone(),
                    title: record.title.clone(),
                    directory: record.directory.clone(),
                    prompt,
                    at: address.at?,
                    replied: replied_after(&recounted[index + 1..]),
                })
            }
            _ => None,
        })
        .collect()
}

/// The last thing the assistant said in `after` before the next prompt.
fn replied_after(after: &[bravebot_agent::conversation::Said]) -> Option<String> {
    use bravebot_agent::conversation::Said;
    after
        .iter()
        .take_while(|said| !matches!(said, Said::User(..)))
        .filter_map(|said| match said {
            Said::Assistant(text) => Some(text.clone()),
            _ => None,
        })
        .last()
}

/// Why a session was not deleted.
#[derive(Debug)]
pub enum Deletion {
    /// The id is not shaped like a session's name, so it was not looked for.
    Invalid,
    /// No record of that name in that directory's store.
    NotFound,
    /// The record or the trail beside it could not be removed.
    Failed(std::io::Error),
}

/// Whether `id` is a name a session could have been given: one path segment of letters, digits,
/// `-` and `_`, which covers the version 4 UUID of today and the time-and-process-id names of older
/// builds, and nothing that could lead out of the directory it is joined onto.
pub fn is_a_session_name(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// Replace the record `path` of the session `id` with `body`, through a temporary file beside it.
///
/// The temporary file is made by [`bravebot_agent::home::replace_through`] for the stem `<id>`: it
/// is created exclusively, readable only by this user, under `<id>.<32 hex digits>.tmp`, and
/// removed when the write or the rename fails. A link another process planted at a name it could
/// guess is therefore not written through. [`temporary_owner`] recognises the name, so a delete
/// and the retention sweep find a temporary an interrupted write left.
fn replace_record(directory: &Path, id: &str, path: &Path, body: &[u8]) -> std::io::Result<()> {
    bravebot_agent::home::replace_through(&directory.join(id), path, body)
}

/// The session id a file `name` in a project's directory is the temporary file of, where it is one.
///
/// A temporary file is `<id>.<32 lowercase hex digits>.tmp`, or `<id>.tmp` as builds before the
/// name carried a random part wrote it. An id is letters, digits, `-` and `_`, so the last `.`
/// before `.tmp` ends the id. The name is all this reads.
fn temporary_owner(name: &str) -> Option<&str> {
    let stem = name.strip_suffix(".tmp")?;
    let id = match stem.rsplit_once('.') {
        Some((id, random))
            if random.len() == 32
                && random
                    .bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)) =>
        {
            id
        }
        _ => stem,
    };
    is_a_session_name(id).then_some(id)
}

/// Why a stored session was not renamed.
#[derive(Debug)]
pub enum Renaming {
    /// The name is empty once trimmed, or the id is not shaped like a session's name.
    Refused,
    /// No record of that name in that directory's store.
    NotFound,
    /// A process holds the record, so a second writer would fork it (SESSION-38).
    Held,
    /// The record could not be written.
    Failed(std::io::Error),
}

/// Call the stored session `id` of `project` something else, as [`Handle::rename`] calls an open one
/// (SCREEN-9).
///
/// The record is taken as a session takes it, so a process that holds it is refused and a record
/// replaced since it was read is not written back over. Everything else in the record is left as it
/// was written: the name is the one field this knows.
pub fn rename_stored(project: &Path, id: &str, name: &str) -> Result<String, Renaming> {
    if !is_a_session_name(id) || name.trim().is_empty() {
        return Err(Renaming::Refused);
    }
    let directory = project_directory(project).ok_or(Renaming::NotFound)?;
    rename_in(&directory, id, name)
}

/// [`rename_stored`] for the directory a project's records are in, which the caller has found. `id`
/// is a session's name, which [`is_a_session_name`] settles before it is joined onto a path.
pub(crate) fn rename_in(directory: &Path, id: &str, name: &str) -> Result<String, Renaming> {
    let path = directory.join(format!("{id}.json"));
    // Held for the read and the write, so no process begins writing the record between them.
    let _claim = claim(directory, id).map_err(|_| Renaming::Held)?;
    let mut record = read(&path).ok_or(Renaming::NotFound)?;
    let title = title_from(name.trim());
    record.title = title.clone();
    // Given up with the old name, as `Handle::rename` gives them up (SESSION-19).
    record.rewind.clear();
    record.updated = now();
    record.revision += 1;
    let body = serde_json::to_vec_pretty(&record)
        .map_err(|error| Renaming::Failed(std::io::Error::other(error)))?;
    // Beside and renamed, as a save does, so an interrupted rename leaves the record it had.
    replace_record(directory, id, &path, &body).map_err(Renaming::Failed)?;
    Ok(title)
}

/// Remove one session from disk: its record, the trail beside it, the index of what it said and the
/// lock beside it where no process holds it (SESSION-30).
///
/// Keyed on the directory and the id alone. The trail goes first, so a failure part way leaves a
/// record that still opens rather than a trail with nothing to belong to. A link standing where one
/// of the two files should be is removed as a link and never followed, so what it points at is
/// untouched. Forks are copies made whole, which share no file with the session they came from.
pub fn delete(project: &Path, id: &str) -> Result<(), Deletion> {
    if !is_a_session_name(id) {
        return Err(Deletion::Invalid);
    }
    let directory = project_directory(project).ok_or(Deletion::NotFound)?;
    delete_in(&directory, id)
}

/// [`delete`] for the directory a project's records are in, which the caller has found. `id` is a
/// session's name, which [`is_a_session_name`] settles before it is joined onto a path.
pub(crate) fn delete_in(directory: &Path, id: &str) -> Result<(), Deletion> {
    let record = directory.join(format!("{id}.json"));
    if std::fs::symlink_metadata(&record).is_err() {
        return Err(Deletion::NotFound);
    }
    let vectors = crate::vectors::path_of(directory, id);
    for beside in [
        directory.join(format!("{id}.audit.jsonl")),
        directory.join(format!("{id}.{}", crate::search::INDEX_EXTENSION)),
        vectors.clone(),
    ] {
        let removed = if beside == vectors {
            crate::vectors::remove(&beside)
        } else {
            std::fs::remove_file(&beside)
        };
        match removed {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(Deletion::Failed(error)),
        }
    }
    remove_temporaries(directory, id)?;
    remove_lock(directory, id);
    std::fs::remove_file(&record).map_err(Deletion::Failed)
}

/// Remove every temporary file of the session `id` in `directory`, whichever name it was written
/// under ([`temporary_owner`]). A link is removed as a link and never followed.
fn remove_temporaries(directory: &Path, id: &str) -> Result<(), Deletion> {
    let Ok(entries) = std::fs::read_dir(directory) else {
        return Ok(());
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        if name.to_str().and_then(temporary_owner) != Some(id) {
            continue;
        }
        match std::fs::remove_file(entry.path()) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(Deletion::Failed(error)),
        }
    }
    Ok(())
}

/// Remove the lock beside the record `id` of `directory`, unless a process holds it.
///
/// Taken before it is removed, because a lock that is unlinked while a process holds it stays with
/// that process and leaves the next one to lock a new file at the same name, so two processes would
/// hold one record. A lock that is held stays until its process ends.
fn remove_lock(directory: &Path, id: &str) -> bool {
    let path = lock_path(directory, id);
    let Ok(file) = std::fs::File::open(&path) else {
        return false;
    };
    file.try_lock().is_ok() && std::fs::remove_file(&path).is_ok()
}

/// Remove the records under `root` that have not been written since `cutoff`, with the trail, the
/// search index and the lock beside each, returning how many records went (STATE-4). A lock a process
/// holds stays, and a lock with no record goes by its own age.
///
/// `root` is the directory holding one directory per project. A record's age is the modification
/// time of its file and nothing it says, so no byte of a conversation decides whether it is kept,
/// and a time later than the cutoff, a future one included, keeps it. `kept` names the sessions
/// whose files stay at any age: the one this process is in, whose record a rewind reads while the
/// session is live, and any a background process is running ([SESSION-19], [BG-9]).
///
/// A trail or a temporary file with no record beside it is what an interrupted save leaves, and it
/// holds the conversation as the record would, so it goes by its own age. An index with no record
/// is removed by the next search ([SESSION-33]).
///
/// A project's directory is removed once the removal leaves nothing in it, except `kept_directory`,
/// which a session starting in it may be about to write into. A link standing as a project's
/// directory or as a record is stepped over rather than followed, because where it leads is outside
/// what `root` was given. A removal that fails costs that record and nothing more.
///
/// [SESSION-19]: ../../../docs/specs/sessions.md
/// [BG-9]: ../../../docs/specs/background-sessions.md
/// [SESSION-33]: ../../../docs/specs/sessions.md
pub(crate) fn remove_unwritten_since(
    root: &Path,
    cutoff: std::time::SystemTime,
    kept: &dyn Fn(&str) -> bool,
    kept_directory: Option<&Path>,
) -> usize {
    bravebot_agent::home::directories_in(root)
        .iter()
        .map(|project| {
            remove_project_records_unwritten_since(
                project,
                cutoff,
                kept,
                kept_directory != Some(project.as_path()),
            )
        })
        .sum()
}

/// [`remove_unwritten_since`] for one project's directory, which goes too where `may_remove_it` and
/// the removal leaves nothing in it. A directory that still holds anything is not removed, which
/// `remove_dir` guarantees.
fn remove_project_records_unwritten_since(
    directory: &Path,
    cutoff: std::time::SystemTime,
    kept: &dyn Fn(&str) -> bool,
    may_remove_it: bool,
) -> usize {
    let mut removed = 0;
    let mut removed_any = false;
    for entry in bravebot_agent::home::files_unwritten_since(directory, cutoff) {
        let name = entry.file_name();
        let Some(name) = name.to_str() else {
            continue;
        };
        if let Some(id) = name.strip_suffix(".json") {
            if is_a_session_name(id) && !kept(id) && delete_in(directory, id).is_ok() {
                removed += 1;
                removed_any = true;
            }
        } else if let Some(id) = name.strip_suffix(&format!(".{LOCK_EXTENSION}")) {
            // What a record leaves behind when it is removed while its process held it, or a
            // process that was killed left. Held, it stays.
            let no_record = std::fs::symlink_metadata(directory.join(format!("{id}.json")))
                .is_err_and(|error| error.kind() == std::io::ErrorKind::NotFound);
            if is_a_session_name(id) && !kept(id) && no_record {
                removed_any |= remove_lock(directory, id);
            }
        } else if let Some(id) = name
            .strip_suffix(".audit.jsonl")
            .or_else(|| temporary_owner(name))
            .or_else(|| name.strip_suffix(&format!(".{}", crate::vectors::EXTENSION)))
        {
            let no_record = std::fs::symlink_metadata(directory.join(format!("{id}.json")))
                .is_err_and(|error| error.kind() == std::io::ErrorKind::NotFound);
            if is_a_session_name(id) && !kept(id) && no_record {
                removed_any |= std::fs::remove_file(entry.path()).is_ok();
            }
        }
    }
    if removed_any && may_remove_it {
        let _ = std::fs::remove_dir(directory);
    }
    removed
}

/// The directory holding every project's records under `state`, which is where a sweep looks.
///
/// Not the root a process was told to keep its records in ([`keep_in`]): that directory was named by
/// whoever started the process, may hold anything, and belongs to the process that was given it.
pub(crate) fn state_sessions(state: &Path) -> PathBuf {
    state.join(SESSIONS)
}

/// What `purge` would remove from a project, and what it leaves for being held.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Purge {
    /// Ids of the records this project wrote, which `holds` did not name.
    pub delete: Vec<String>,
    /// Ids of the records `holds` named, which are left where they are.
    pub held: Vec<String>,
}

/// The records of `project` a purge would remove (CLI-33), newest first.
///
/// A store is shared by every directory whose name maps to the same segment, so ownership is the
/// path each record kept ([SESSION-28]) and never the directory it sits in. `holds` is asked about
/// each id and names the ones something else is running.
pub fn purge_plan(project: &Path, holds: impl Fn(&str) -> bool) -> Purge {
    let mut plan = Purge::default();
    for session in list(project)
        .into_iter()
        .filter(|session| Path::new(&session.directory) == project)
    {
        if holds(&session.id) {
            plan.held.push(session.id);
        } else {
            plan.delete.push(session.id);
        }
    }
    plan
}

/// Delete every id in `plan.delete` with [`delete`], returning the ids that could not be removed.
///
/// A failure does not stop the rest: a record that cannot be removed should cost itself and
/// nothing more.
pub fn purge(project: &Path, plan: &Purge) -> Vec<String> {
    plan.delete
        .iter()
        .filter(|id| delete(project, id).is_err())
        .cloned()
        .collect()
}

/// What a resumed session shows beneath each turn, by turn number.
///
/// Two files behind one type: the plan comes out of the record and the trail out of the audit
/// beside it. The transcript wants them together, since both hang off the same entry.
#[derive(Debug, Default)]
pub struct Recalled {
    pub history: Option<Vec<StoredTurn>>,
    pub turns: Option<usize>,
    pub trails: BTreeMap<usize, Vec<crate::audit::TrailLine>>,
    pub todos: BTreeMap<usize, Vec<Row>>,
    /// Questions asked beside the work, oldest first, for the view rather than the transcript.
    pub asides: Vec<Aside>,
    /// When the session began, in seconds since the epoch, for telling its prompts from the
    /// identical ones other sessions stored. `None` where there is no record to say.
    pub started: Option<u64>,
    /// The voice lines of the session, oldest first, for the transcript only.
    pub voice: Vec<VoiceLine>,
}

/// Everything a resumed transcript needs beyond the conversation itself.
pub fn recall(project: &Path, record: &Record) -> Recalled {
    Recalled {
        history: record.history.clone(),
        turns: Some(record.turns),
        trails: audit_of(project, &record.id),
        todos: record.todo_rows(),
        asides: record
            .asides
            .iter()
            .cloned()
            .map(StoredAside::into_aside)
            .collect(),
        started: Some(record.started),
        voice: record.voice.clone(),
    }
}

/// What each turn of a stored session left in the audit, by turn number.
///
/// The record holds the conversation and the audit holds what the gates decided, so a resumed
/// session that reads only the record shows a transcript with the trail missing under every turn
/// that happened before the resume. The data was never lost; it was simply never read back.
///
/// Empty for a session with no audit file, which is the ordinary case for one that never ran a
/// turn. A line that will not parse is skipped rather than reported: a trail is read to answer a
/// question about what happened, and one unreadable line should cost its own line and no more.
pub fn audit_of(project: &Path, id: &str) -> BTreeMap<usize, Vec<crate::audit::TrailLine>> {
    let mut trails: BTreeMap<usize, Vec<crate::audit::TrailLine>> = BTreeMap::new();
    let Some(directory) = project_directory(project) else {
        return trails;
    };
    let Ok(contents) = std::fs::read_to_string(directory.join(format!("{id}.audit.jsonl"))) else {
        return trails;
    };

    for line in contents.lines() {
        let Ok(entry) = serde_json::from_str::<serde_json::Value>(line) else {
            continue;
        };
        let Some(turn) = entry["turn"].as_u64() else {
            continue;
        };
        if let Some(recorded) = crate::audit::recalled(&entry["event"]) {
            trails.entry(turn as usize).or_default().push(recorded);
        }
    }
    trails
}

/// Where a project's sessions live.
///
/// The reading answer, which is what the list and the resume picker want: an incognito session can
/// still show and reopen the sessions that came before it. What it will not do is add to them.
pub fn project_directory(project: &Path) -> Option<PathBuf> {
    let root = sessions_root()?;
    bravebot_agent::home::adopt_earlier_key(&root, project, "");
    Some(root.join(key_for(project)))
}

/// The directory holding every project's sessions, for reading.
pub fn sessions_root() -> Option<PathBuf> {
    sessions_directory(
        crate::store::directory(),
        CHOSEN_ROOT.get().map(PathBuf::as_path),
    )
}

/// Where a project's sessions live when one may be written, made and narrowed on the way.
///
/// `None` in an incognito session, `None` on a machine with no home, and `None` when the directory
/// cannot be made, on a full or read-only home. Every writer already treated the first two as "there
/// is nowhere to record this" long before there was a mode that meant it on purpose, and the third
/// is the same answer to the same question: a directory that cannot be made is one nothing can be
/// written into. The mode is asked before the directory is resolved, not after: creating it is
/// itself a write, and an incognito session that left an empty directory behind would have recorded
/// which projects were worked on and when, which is most of what the record was for.
///
/// Narrowing an existing directory belongs here rather than at each writer, because SESSION-16
/// tightens on write and a writer that resolved the location for itself would satisfy the mode on
/// the file it wrote and leave the directory holding it listable by every other account.
pub(crate) fn writable_project_directory(project: &Path) -> Option<PathBuf> {
    let root = sessions_directory(
        bravebot_agent::home::writable(),
        CHOSEN_ROOT.get().map(PathBuf::as_path),
    )?;
    bravebot_agent::home::adopt_earlier_key(&root, project, "");
    let directory = root.join(key_for(project));
    bravebot_agent::home::create_directory(&directory).ok()?;
    Some(directory)
}

/// The single path segment standing for a working directory.
///
/// One definition for every per-directory record under the state directory, which is
/// [`bravebot_agent::home::key_for`]. It is not reversible, which is why the session record holds
/// the real path as well.
pub fn key_for(project: &Path) -> String {
    bravebot_agent::home::key_for(project)
}

/// What to say about a session being picked up somewhere other than where it ran.
///
/// `None` when nothing moved, which is the ordinary case and should cost no line.
///
/// Worth saying at all because the transcript is about to be shown as though the work were still
/// in front of the user, and half of it may no longer be: a session that was editing a feature
/// branch, resumed on main, will be asked to carry on with changes that are not there. The record
/// knew and said nothing, since [`Handle::resuming`] replaces the branch with the current one.
pub fn branch_note(was: Option<&str>, now: Option<&str>) -> Option<String> {
    if was == now {
        return None;
    }
    Some(match (was, now) {
        (Some(was), Some(now)) => t!(session_branch_moved, was = was, now = now),
        (Some(was), None) => t!(session_branch_gone, was = was),
        (None, Some(now)) => t!(session_branch_new, now = now),
        (None, None) => unreachable!("equal cases returned above"),
    })
}

/// The branch checked out in `directory`, where it is a git checkout at all.
///
/// Read out of the files rather than by running git: it is one line, and this is a label on a
/// list entry. A detached head has no branch name, which is reported as none rather than as the
/// commit it happens to be on.
/// What to say when the build that recorded a session is not the one resuming it.
///
/// The same kind of caveat as [`branch_note`], and for the same reason: what the transcript above
/// describes was done by something other than what is about to carry on. Silent for a record
/// with no build written down, which is one from before this was kept and has nothing to compare.
pub fn build_note(was: Option<&str>, now: &str) -> Option<String> {
    let was = was?;
    (was != now).then(|| t!(session_build_differs, was = was, now = now))
}

/// What to say when the front end that recorded a session is not the one resuming it.
///
/// The third caveat of the same kind, beside [`branch_note`] and [`build_note`]: the transcript
/// above was drawn by the other surface, so what a person remembers seeing is not what this one
/// shows, and a detail they are reading as a symptom may be the other surface's rendering.
///
/// Silent for a record with no front end written down, which is one from before this was kept and
/// has nothing to compare. A word this build does not recognise is remarked on rather than passed
/// over: it is a surface this build has never heard of, which is at least as much worth saying as
/// the one it has.
pub fn front_note(was: Option<&str>, now: Front) -> Option<String> {
    let was = was?;
    (was != now.recorded()).then(|| {
        t!(
            session_front_differs,
            was = Front::named(was),
            now = Front::named(now.recorded())
        )
    })
}

pub fn branch_of(directory: &Path) -> Option<String> {
    let git = find_git(directory)?;
    let head = std::fs::read_to_string(git.join("HEAD")).ok()?;
    let reference = head.trim().strip_prefix("ref: ")?;
    let branch = reference.strip_prefix("refs/heads/")?;
    Some(branch.to_string())
}

/// The most of a git file this reads: a configuration is a few lines, so a larger one is not read.
const GIT_FILE_LIMIT: u64 = 1 << 20;

/// What `origin` is set to in the checkout holding `directory`, as its configuration spells it.
///
/// Read out of the file for the reason [`branch_of`] reads `HEAD`: it is one line, and starting
/// git for it would run whatever the repository's own configuration names. A linked worktree
/// keeps no configuration of its own, so it is read from the repository its `commondir` names.
/// `None` where there is no such remote, or where its value is not written plainly: a comment, a
/// quote or an escape in it is left unread rather than interpreted. A configuration larger than
/// [`GIT_FILE_LIMIT`] is not read, and neither is one with an `include` or `includeIf`, since the
/// file it names can set another remote.
///
/// The text is the checkout's own and is workspace content, so it is for choosing what to show
/// the person and for nothing that decides what the agent does.
pub fn origin_of(directory: &Path) -> Option<String> {
    let git = find_git(directory)?;
    let common = match read_git_file(&git.join("commondir")) {
        Some(named) if is_network_path(named.trim()) => return None,
        Some(named) => git.join(named.trim()),
        None => git,
    };
    remote_url(&read_git_file(&common.join("config"))?, "origin")
}

/// A file under a git directory as text, or `None` for one larger than [`GIT_FILE_LIMIT`].
fn read_git_file(path: &Path) -> Option<String> {
    use std::io::Read;
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .ok()?
        .take(GIT_FILE_LIMIT + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    if bytes.len() as u64 > GIT_FILE_LIMIT {
        return None;
    }
    String::from_utf8(bytes).ok()
}

/// The `url` of the remote called `remote` in a git configuration, the last one where several are
/// given, as `git config --get` answers.
///
/// Only the plain spelling is read: `[remote "name"]` on a line of its own and `url = value` with
/// no quote, backslash, `#` or `;` in the value, since each of those changes what git takes the
/// value to be. A line that is not plain, and an `include` section anywhere, make the answer
/// `None`, never a guess.
fn remote_url(config: &str, remote: &str) -> Option<String> {
    let mut inside = false;
    let mut found = None;
    for line in config.lines().map(str::trim) {
        if let Some(header) = line.strip_prefix('[') {
            let section = header.split(|c: char| c == ']' || c == '"' || c.is_whitespace());
            if section.into_iter().next().is_some_and(|name| {
                matches!(name.to_ascii_lowercase().as_str(), "include" | "includeif")
            }) {
                return None;
            }
            inside = header
                .strip_suffix(']')
                .and_then(|header| header.split_once(char::is_whitespace))
                .is_some_and(|(section, name)| {
                    section.eq_ignore_ascii_case("remote") && name.trim() == format!("\"{remote}\"")
                });
        } else if inside
            && let Some((key, value)) = line.split_once('=')
            && key.trim().eq_ignore_ascii_case("url")
        {
            let value = value.trim();
            found = (!value.is_empty() && !value.contains(['"', '\\', '#', ';']))
                .then(|| value.to_string());
        }
    }
    found
}

/// The git directory for a checkout, walking up from `directory`.
///
/// A `gitdir:` value that is a network path ([`is_network_path`]) names no git directory: it is
/// refused from its text before it is joined or any call is made on it, because on Windows a call
/// on one connects to the host the checkout named, and the walk stops there, so a checkout
/// further up is not taken for this one. `git worktree add` writes an absolute path on a local
/// drive, which is followed.
fn find_git(directory: &Path) -> Option<PathBuf> {
    for candidate in directory.ancestors() {
        let git = candidate.join(".git");
        if git.is_dir() {
            return Some(git);
        }
        // A worktree or a submodule has a file pointing at the real directory.
        if git.is_file()
            && let Ok(contents) = std::fs::read_to_string(&git)
            && let Some(path) = contents.trim().strip_prefix("gitdir: ")
        {
            // Only the check reads the value trimmed. The join keeps the value as the file spells
            // it after the prefix, so a relative directory whose name begins with a space leads to
            // that directory.
            if is_network_path(path.trim()) {
                return None;
            }
            return Some(candidate.join(path));
        }
    }
    None
}

/// A title from the first thing the user asked.
///
/// Its first line, shortened. A prompt is what the session was about, and a session named after
/// one is findable in a way that a timestamp is not.
pub fn title_from(prompt: &str) -> String {
    const LONGEST: usize = 60;

    let line = prompt.lines().find(|l| !l.trim().is_empty()).unwrap_or("");
    let line = line.trim();
    if line.is_empty() {
        return "untitled".to_string();
    }

    let mut title: String = line.chars().take(LONGEST).collect();
    if line.chars().count() > LONGEST {
        title.push('…');
    }
    title
}

/// How long ago, in the words a list uses.
///
/// The phrasing is the agent crate's, so a session last touched thirteen minutes ago and a file
/// replaced thirteen minutes ago are described the same way.
pub fn how_long_ago(then: u64) -> String {
    let seconds = now().saturating_sub(then);
    bravebot_agent::report::how_long_ago(std::time::Duration::from_secs(seconds))
}

/// A size in the units a person reads.
pub fn size(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;

    let bytes = bytes as f64;
    if bytes >= MB {
        format!("{:.1}MB", bytes / MB)
    } else if bytes >= KB {
        format!("{:.1}KB", bytes / KB)
    } else {
        format!("{bytes:.0}B")
    }
}

fn read(path: &Path) -> Option<Record> {
    let contents = std::fs::read_to_string(path).ok()?;
    serde_json::from_str(&contents).ok()
}

/// The fields a row of the picker needs or searches, and nothing else.
///
/// Its own shape rather than [`Record`], because a record holds the conversation, what compaction
/// archived out of it, and the turns a rewind can go back to, each of which carries a copy of the
/// conversation and the bytes that turn wrote over. Every one of those would be parsed and
/// allocated to draw one line of a list, once per session in the directory, before the interface
/// has drawn anything at all. As fields nothing here names, they cost the scan over their text.
#[derive(Debug, Clone, Deserialize)]
pub(crate) struct Listed {
    pub(crate) id: String,
    pub(crate) title: String,
    pub(crate) directory: String,
    /// Absent from a record written before the front end was kept.
    #[serde(default)]
    front: Option<String>,
    #[serde(default)]
    pub(crate) branch: Option<String>,
    /// Absent from a record written before the links were kept.
    #[serde(default)]
    pub(crate) issue: Option<String>,
    #[serde(default)]
    pub(crate) pull_request: Option<String>,
    #[serde(default)]
    pub(crate) handed_off_from: Option<String>,
    /// The definition the person named with `--agent`, absent from a record written before it was
    /// kept and from a session started without one.
    #[serde(default)]
    pub(crate) agent: Option<String>,
    pub(crate) updated: u64,
    /// Absent from a record written before it was kept, and then zero.
    #[serde(default)]
    pub(crate) started: u64,
    /// What the server reported answering with, as of the last turn.
    #[serde(default)]
    pub(crate) model: Option<String>,
    /// The word the last turn's reasoning effort was recorded as. Read as a level by the one rule
    /// for the words, so one that names none is no effort.
    #[serde(default)]
    pub(crate) effort: Option<String>,
    /// How many calls changed a file and how many ran a program, and how the last program ended.
    #[serde(default)]
    pub(crate) work: bravebot_agent::Work,
    #[serde(default)]
    pub(crate) turns: usize,
    #[serde(default)]
    pub(crate) tokens: u64,
    #[serde(default)]
    pub(crate) split: Split,
    /// Whether the record has one, which is what makes it a manifest run. What is in it is not
    /// read: the row says only that the session cannot be continued.
    #[serde(default)]
    manifest: Option<serde::de::IgnoredAny>,
}

impl Listed {
    /// Whether this is a manifest run, which can be read but not continued.
    pub(crate) fn is_a_manifest_run(&self) -> bool {
        self.manifest.is_some()
    }
}

pub(crate) fn read_listing(path: &Path) -> Option<Listed> {
    let contents = std::fs::read_to_string(path).ok()?;
    serde_json::from_str(&contents).ok()
}

fn size_of(path: &Path) -> u64 {
    std::fs::metadata(path).map(|m| m.len()).unwrap_or(0)
}

/// Seconds since the epoch, for stamping a record.
pub fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Whether `text` is shaped like an id [`new_id`] makes, which is all the picker draws from a
/// record: a field somebody edited by hand must not put an escape on the screen.
pub(crate) fn is_session_id(text: &str) -> bool {
    text.len() <= 64 && text.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
}

/// A session's name: a version 4 UUID.
///
/// Opaque on purpose. It used to be the time and the process id, which sorted by age and read as
/// two facts about the machine that made it, neither of which is anybody's business once the name
/// is printed on a screen and pasted into a command. Nothing orders sessions by id: the list is
/// sorted on what the record says it was last written.
///
/// Random rather than counted, so two of them cannot collide however many processes are running
/// and whatever the clock does.
pub(crate) fn new_id() -> String {
    use rand::RngCore;

    let mut bytes = [0u8; 16];
    rand::rngs::OsRng.fill_bytes(&mut bytes);
    // The version and variant bits, so what comes out is a well-formed UUID rather than thirty-two
    // hex characters that merely look like one.
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;

    let mut id = String::with_capacity(36);
    for (at, byte) in bytes.iter().enumerate() {
        if matches!(at, 4 | 6 | 8 | 10) {
            id.push('-');
        }
        id.push_str(&format!("{byte:02x}"));
    }
    id
}

/// Write a transcript into the working directory, at `requested_path` or a name of its own.
///
/// Confined the way a workspace write is, and for the same reason: the path is typed on a line
/// that also accepts `/export ../../.ssh/authorized_keys`. `..`, a root and a drive prefix are
/// refused lexically, and then containment is tested against the canonical path of the deepest
/// directory that exists, which is what catches a symlink pointing out of the tree.
///
/// Anything already at the path is refused rather than replaced, a dangling symlink included:
/// following one would write outside the tree past every check above, and a person naming a path
/// that is already taken meant a different path.
///
/// The name is also created exclusively, because a turn can be writing in the same directory while
/// this runs: one that appears after the check above is refused rather than written through or
/// replaced. Only the final name is held this way. A directory on the way that is swapped for a
/// link after the check is not caught.
pub fn export(
    project: &Path,
    session_id: &str,
    requested_path: Option<&str>,
    content: &str,
) -> std::io::Result<PathBuf> {
    let relative = match requested_path.map(str::trim).filter(|s| !s.is_empty()) {
        Some(custom) => {
            let named = Path::new(custom);
            for component in named.components() {
                match component {
                    std::path::Component::ParentDir => {
                        return Err(std::io::Error::new(
                            std::io::ErrorKind::PermissionDenied,
                            "path must not contain '..' components",
                        ));
                    }
                    std::path::Component::Prefix(_) | std::path::Component::RootDir => {
                        return Err(std::io::Error::new(
                            std::io::ErrorKind::PermissionDenied,
                            "path must be relative to the project directory",
                        ));
                    }
                    std::path::Component::CurDir | std::path::Component::Normal(_) => {}
                }
            }
            named.to_path_buf()
        }
        None => PathBuf::from(format!("bravebot-export-{session_id}.md")),
    };

    let target = project.join(&relative);

    // `exists` follows a symlink and so reports nothing for one whose target is missing, which is
    // exactly the case that would escape.
    if target.symlink_metadata().is_ok() {
        return Err(taken(&relative));
    }

    let root = project
        .canonicalize()
        .unwrap_or_else(|_| project.to_path_buf());
    let inside = target
        .ancestors()
        .skip(1)
        .find_map(|ancestor| ancestor.canonicalize().ok())
        .is_some_and(|ancestor| ancestor.starts_with(&root));
    if !inside {
        return Err(std::io::Error::new(
            std::io::ErrorKind::PermissionDenied,
            "path must stay inside the project directory",
        ));
    }

    if let Some(parent) = target.parent() {
        std::fs::create_dir_all(parent)?;
    }

    create_export(&target, &relative, content)?;
    Ok(target)
}

fn taken(relative: &Path) -> std::io::Error {
    std::io::Error::new(
        std::io::ErrorKind::AlreadyExists,
        format!("'{}' already exists", relative.display()),
    )
}

/// Create the export file, refusing a name that is taken, a link included.
fn create_export(target: &Path, relative: &Path, content: &str) -> std::io::Result<()> {
    bravebot_agent::home::create_new_file(target, content.as_bytes()).map_err(|error| {
        if error.kind() == std::io::ErrorKind::AlreadyExists {
            taken(relative)
        } else {
            error
        }
    })
}

/// Fork a session, creating a new session record that starts with the same transcript.
///
/// Inherits the title, branch, conversation and other state, but is given a new UUID
/// and starts tracking a new timestamp. Refuses to fork manifest runs (SESSION-10).
pub fn fork(project: &Path, source_id: &str) -> Option<Record> {
    let mut record = load(project, source_id)?;

    // Manifest runs cannot be continued or forked (SESSION-10).
    if record.manifest.is_some() {
        return None;
    }

    let old_id = record.id.clone();
    record.id = new_id();
    record.started = now();
    record.updated = now();
    record.title = format!("{} (fork)", record.title);
    record.server_children_may_run = record.server_children_may_run();
    record.rewind.clear();
    drop_checkouts(&mut record);

    if let Some(directory) = writable_project_directory(project) {
        let path = directory.join(format!("{}.json", record.id));

        if let Ok(body) = serde_json::to_vec_pretty(&record) {
            let _ = bravebot_agent::home::write_file(&path, &body);
        }

        // The prefix is shared, so what its gates decided is the fork's history too. A fork
        // whose trail began at the fork point would report a conversation arriving from nowhere.
        let old_audit_path = directory.join(format!("{}.audit.jsonl", old_id));
        let new_audit_path = directory.join(format!("{}.audit.jsonl", record.id));
        if let Ok(content) = std::fs::read(&old_audit_path) {
            let _ = bravebot_agent::home::write_file(&new_audit_path, &content);
        }
    }

    Some(record)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_profile::in_isolated_profile;

    /// SESSION-41: a turn that fails after a completed request that cost no tokens but stated a
    /// cache read of zero still keeps that miss, while its tokens, its row and its time are not
    /// charged and the answer is that nothing was.
    ///
    /// The fault this rejects: the early return for zero tokens, which discards the miss.
    #[test]
    fn a_failed_turn_with_no_tokens_keeps_the_misses_its_requests_counted() {
        let (mut tokens, mut split, mut spend, mut timing) = Default::default();
        let mut spent = bravebot_agent::Spent::default();
        spent.add_request(
            bravebot_agent::outcome::Purpose::Planner,
            bravebot_aichat::protocol::Usage {
                usage_stated: true,
                cost: Default::default(),
                prompt_tokens: 0,
                completion_tokens: 0,
                cached: Cached {
                    written_1h_tokens: 0,
                    read_tokens: 0,
                    written_tokens: 0,
                    stated: true,
                },
            },
        );
        assert_eq!(spent.tokens, 0);

        assert!(!charge_failed_turn(
            &mut tokens,
            &mut split,
            &mut spend,
            &mut timing,
            1,
            spent,
            std::time::Duration::from_millis(500)
        ));
        assert_eq!(tokens, 0);
        assert!(spend.is_empty() && timing.is_empty());
        assert_eq!(split.cache_misses.stated_zero, 1, "the miss was dropped");
    }

    /// SESSION-11, SESSION-12, TURN-5: both clients charge a failed turn through one function, so
    /// a turn that completed no request is skipped in both and one that did is charged once, with
    /// the caller's wall clock and the report's measured parts.
    #[test]
    fn a_failed_turn_is_charged_once_and_a_turn_with_no_request_not_at_all() {
        use bravebot_agent::timing::Timing;

        let (mut tokens, mut split, mut spend, mut timing) = Default::default();
        let spent = bravebot_agent::Spent {
            tokens: 107,
            output_tokens: 40,
            cached: Cached {
                written_1h_tokens: 0,
                read_tokens: 60,
                written_tokens: 10,
                stated: true,
            },
            timing: Timing {
                wall_ms: 999_999,
                inference_ms: 11,
                tools_ms: 22,
                stalled_ms: 33,
                file_wait_ms: 0,
                ..Default::default()
            },
            ..Default::default()
        };
        let took = std::time::Duration::from_millis(500);

        assert!(!charge_failed_turn(
            &mut tokens,
            &mut split,
            &mut spend,
            &mut timing,
            1,
            Default::default(),
            took
        ));
        assert_eq!(tokens, 0);
        assert_eq!(split, Split::default());
        assert!(spend.is_empty() && timing.is_empty());

        assert!(charge_failed_turn(
            &mut tokens,
            &mut split,
            &mut spend,
            &mut timing,
            1,
            spent,
            took
        ));
        assert_eq!(tokens, 107);
        assert_eq!(
            split,
            Split {
                read: 67,
                written: 40,
                cache: Cached {
                    written_1h_tokens: 0,
                    read_tokens: 60,
                    written_tokens: 10,
                    stated: true,
                },
                cache_misses: Default::default(),
                ..Default::default()
            },
            "the failed turn's split was not charged with its total and its cache figures"
        );
        assert_eq!(spend.get(&1), Some(&107));
        assert_eq!(
            timing.get(&1),
            Some(&Timing {
                wall_ms: 500,
                inference_ms: 11,
                tools_ms: 22,
                stalled_ms: 33,
                file_wait_ms: 0,
                ..Default::default()
            })
        );
    }

    /// A gateway can state a token figure at the largest number; charging a failed turn on top of
    /// a session already at that number keeps it there and does not panic or wrap.
    #[test]
    fn charging_a_failed_turn_at_the_largest_figure_saturates_the_totals() {
        let (mut split, mut timing) = Default::default();
        let mut tokens = u64::MAX;
        let mut spend = std::collections::BTreeMap::from([(1, u64::MAX)]);
        let spent = bravebot_agent::Spent {
            tokens: 5,
            ..Default::default()
        };
        assert!(charge_failed_turn(
            &mut tokens,
            &mut split,
            &mut spend,
            &mut timing,
            1,
            spent,
            std::time::Duration::ZERO
        ));
        assert_eq!(tokens, u64::MAX);
        assert_eq!(spend.get(&1), Some(&u64::MAX));
    }

    /// A failed or stopped turn keeps no messages of its own, so the counts of what it did before
    /// it ended are in no other place. They are charged with its time, once, and are the same
    /// tokens its split was charged with.
    #[test]
    fn a_failed_turn_keeps_the_counts_of_what_it_did_beside_its_time() {
        use bravebot_agent::timing::{Activity, Timing};

        let (mut tokens, mut split, mut spend, mut timing) = Default::default();
        let activity = Activity {
            requests: 3,
            written_tokens: 40,
            cache_read_tokens: 60,
            cache_written_tokens: 10,
            compactions: 1,
        };
        let spent = bravebot_agent::Spent {
            tokens: 107,
            output_tokens: 40,
            cached: Cached {
                written_1h_tokens: 0,
                read_tokens: 60,
                written_tokens: 10,
                stated: true,
            },
            requests: 3,
            timing: Timing {
                inference_ms: 11,
                activity,
                ..Default::default()
            },
            ..Default::default()
        };

        assert!(charge_failed_turn(
            &mut tokens,
            &mut split,
            &mut spend,
            &mut timing,
            2,
            spent,
            std::time::Duration::from_millis(500)
        ));
        let kept = timing
            .get(&2)
            .expect("the turn has a timing entry")
            .activity;
        assert_eq!(kept, activity, "the failed turn's counts were not kept");
        assert_eq!(
            (kept.written_tokens, kept.cache_read_tokens),
            (split.written, split.cache.read_tokens),
            "the counts and the split are the same tokens"
        );

        // A later charge to the same turn, such as a question asked during it, adds its counts
        // to the turn's and does not replace them.
        let mut again = timing[&2];
        again.add_measured(spent.timing);
        assert_eq!(again.activity.requests, 6);
    }

    /// A record from before the counts were kept has none for a turn, and a turn with none leaves
    /// the key out of the file, so the file of a session that never counted is the file it was.
    #[test]
    fn a_record_keeps_a_turns_counts_and_a_turn_without_them_reads_as_none_counted() {
        let body = serde_json::json!({
            "id": "1-2",
            "directory": "/tmp/x",
            "title": "a session",
            "started": 1,
            "updated": 1,
            "turns": 2,
            "tokens": 3_400,
            "timing": {
                "1": {"wall_ms": 10, "activity": {"requests": 4, "written_tokens": 9, "cache_read_tokens": 30, "cache_written_tokens": 2, "compactions": 1}},
                "2": {"wall_ms": 5}
            },
            "conversation": {
                "messages": [],
                "context": "trusted",
                "references": 0,
                "archive": [],
                "measured": 0,
            },
        });

        let record: Record = serde_json::from_value(body).expect("parses");
        assert_eq!(record.timing[&1].activity.requests, 4);
        assert_eq!(record.timing[&1].activity.compactions, 1);
        assert!(record.timing[&2].activity.is_empty());

        let written = serde_json::to_value(&record).expect("serialises");
        assert_eq!(written["timing"]["1"]["activity"]["cache_read_tokens"], 30);
        assert!(
            written["timing"]["2"].get("activity").is_none(),
            "an empty count was written: {}",
            written["timing"]["2"]
        );
    }

    /// "the model reached its output limit" leaves somebody guessing a budget nothing shows them.
    /// The figure is what names the setting to raise, and it is this program's own configured
    /// number rather than anything the service said, so repeating it gives nothing away.
    #[test]
    fn a_reply_stopped_at_a_ceiling_says_which_ceiling() {
        use bravebot_agent::{Category, Diagnosis};

        let vague = failure_reason(Diagnosis::of(Category::TooLong), None);
        assert!(
            !vague.contains("8192") && !vague.contains("8,192"),
            "a ceiling nobody measured was named anyway: {vague}"
        );
        // With no figure known the setting is still the remedy, so it is named all the same.
        assert!(
            vague.contains(bravebot_config::env_var::OUTPUT_BUDGET),
            "the setting that raises the limit is not in {vague}"
        );

        // Two different ceilings, because a sentence that hard-coded one would pass with either.
        for ceiling in [8_192_u64, 64_000] {
            let said = failure_reason(Diagnosis::of(Category::TooLong).at_ceiling(ceiling), None);
            assert!(
                said.contains(&ceiling.to_string()),
                "the ceiling that stopped the reply is not in {said}"
            );
            assert!(
                said.contains(bravebot_config::env_var::OUTPUT_BUDGET),
                "the setting that raises it is not in {said}"
            );
        }
    }

    /// A person who read a too-long failure as the context window filling up asked why compaction
    /// had not prevented it. Every line of the category, with or without a ceiling and whatever the
    /// reply was writing, says the limit is on one reply and not on the context window, so
    /// compaction does not change it. The fault this rejects is a line that names only the output
    /// limit, or one variant left saying less than the others.
    #[test]
    fn a_too_long_failure_says_the_limit_is_one_replys_and_not_the_context_window() {
        use bravebot_agent::{Category, Diagnosis};
        use bravebot_aichat::{CutOff, OpenCall};

        let stopped = |call: Option<Option<&str>>, thought: bool| CutOff {
            ceiling: 64_000,
            call: call.map(|tool| OpenCall {
                tool: tool.map(str::to_owned),
                arguments: 0,
            }),
            thought,
        };
        let at = Diagnosis::of(Category::TooLong).at_ceiling(64_000);
        let lines = [
            failure_reason(Diagnosis::of(Category::TooLong), None),
            failure_reason(at, None),
            failure_reason(at, Some(&stopped(Some(Some("write_file")), false))),
            failure_reason(at, Some(&stopped(Some(None), false))),
            failure_reason(at, Some(&stopped(None, true))),
        ];
        for said in lines {
            assert!(said.contains("one reply"), "{said}");
            assert!(said.contains("not on the context window"), "{said}");
            assert!(said.contains("compaction does not change it"), "{said}");
            // The terminal ends the line with the next step the desktop window shows.
            assert!(
                said.ends_with(
                    ". Ask for the work in smaller parts, or raise the limit in the env block of \
                     ~/.bravebot/settings.json"
                ),
                "{said}"
            );
            assert!(
                said.contains(bravebot_config::env_var::OUTPUT_BUDGET),
                "{said}"
            );
        }
    }

    /// A limit that lifts later says when, in this program's own words and rounded up so a wait of
    /// seconds is not read as one that has lifted. Without a figure the sentence is the old one.
    #[test]
    fn a_rate_limit_says_how_long_the_service_asked_for() {
        use bravebot_agent::{Category, Diagnosis};
        use std::time::Duration;

        let said = |wait: Option<Duration>| {
            let mut diagnosis = Diagnosis::of(Category::RateLimited).with_status(429);
            if let Some(wait) = wait {
                diagnosis = diagnosis.asking_for_a_wait_of(wait);
            }
            failure_reason(diagnosis, None)
        };

        assert!(said(None).contains("fewer requests"));
        assert!(!said(None).contains("wait of about"), "{}", said(None));
        assert!(said(Some(Duration::from_secs(600))).contains("about 10 minutes"));
        assert!(said(Some(Duration::from_secs(601))).contains("about 11 minutes"));
        assert!(said(Some(Duration::from_secs(121))).contains("about 3 minutes"));
        assert!(said(Some(Duration::from_secs(5))).contains("about 1 minute"));
        assert!(said(Some(Duration::from_secs(5))).contains("(HTTP 429)"));
    }

    /// BACKEND-37: a rate-limited line ends with the next step. A request to a provider entry is
    /// told to raise `maxRetries` in that entry and to set `fallbackModel`; a request to an AWS
    /// account reached through the tier variables is told to raise `BRAVEBOT_BEDROCK_MAX_RETRIES`
    /// and to set `fallbackModel`; a request to any backend with neither is told only
    /// `fallbackModel` and to try later. Other categories do not carry the sentence.
    ///
    /// The faults this rejects: no next step, `maxRetries` named for the Brave endpoint or a
    /// tier-variable account, the variable named for an entry or for the Brave endpoint, and the same
    /// sentence for a rate limit and a refusal.
    #[test]
    fn a_rate_limit_ends_with_the_setting_that_lengthens_the_wait() {
        use bravebot_agent::{Category, Diagnosis, RetrySetting};

        let rate_limited = || {
            Diagnosis::of(Category::RateLimited)
                .with_status(429)
                .after(7)
        };

        let entry = failure_reason(rate_limited().with_retry_setting(RetrySetting::Entry), None);
        assert!(entry.contains("`maxRetries`"), "{entry}");
        assert!(entry.contains("`fallbackModel`"), "{entry}");
        assert!(entry.starts_with("error: "), "{entry}");

        let variable = failure_reason(
            rate_limited().with_retry_setting(RetrySetting::Variable),
            None,
        );
        assert!(
            variable.contains("`BRAVEBOT_BEDROCK_MAX_RETRIES`"),
            "{variable}"
        );
        assert!(!variable.contains("`maxRetries`"), "{variable}");
        assert!(variable.contains("`fallbackModel`"), "{variable}");

        let no_entry = failure_reason(rate_limited(), None);
        assert!(!no_entry.contains("maxRetries"), "{no_entry}");
        assert!(!no_entry.contains("MAX_RETRIES"), "{no_entry}");
        assert!(no_entry.contains("`fallbackModel`"), "{no_entry}");
        assert!(no_entry.contains("try again later"), "{no_entry}");

        let unavailable = failure_reason(
            Diagnosis::of(Category::Unavailable)
                .with_status(503)
                .with_retry_setting(RetrySetting::Entry),
            None,
        );
        assert!(!unavailable.contains("maxRetries"), "{unavailable}");
        let unavailable = failure_reason(
            Diagnosis::of(Category::Unavailable)
                .with_status(503)
                .with_retry_setting(RetrySetting::Variable),
            None,
        );
        assert!(!unavailable.contains("MAX_RETRIES"), "{unavailable}");
    }

    /// BACKEND-37, BACKEND-55: a transport failure says which part of the request it ended. A
    /// connection error names `retryWindowMs` and `maxRetries` and no gap; a reply that went quiet
    /// names the gap in force for the backend, `idleTimeoutMs` and `maxRetries`. A tier-variable AWS
    /// account is told the two variables and no window, and a backend with no place for the figures
    /// is told no setting.
    ///
    /// The faults this rejects: one sentence for every transport failure, the default gap said when
    /// another was in force, `idleTimeoutMs` named for a refused connection, and a setting named for
    /// the Brave endpoint.
    #[test]
    #[expect(clippy::too_many_lines, reason = "a test of one clause with its setup")]
    fn a_transport_failure_says_its_cause_the_gap_in_force_and_the_setting_that_changes_it() {
        use bravebot_agent::outcome::TransportCause;
        use bravebot_agent::{Category, Diagnosis, RetrySetting};
        use std::time::Duration;

        let failed = |cause| {
            Diagnosis::of(Category::Transport)
                .with_cause(cause)
                .after(3)
        };

        let quiet = failure_reason(
            failed(TransportCause::IdleGap)
                .with_idle_gap(Duration::from_secs(300))
                .with_retry_setting(RetrySetting::Entry),
            None,
        );
        assert!(quiet.contains("went quiet"), "{quiet}");
        assert!(quiet.contains("5 minute gap"), "{quiet}");
        assert!(quiet.contains("`idleTimeoutMs`"), "{quiet}");
        assert!(quiet.contains("`maxRetries`"), "{quiet}");
        assert!(!quiet.contains("retryWindowMs"), "{quiet}");
        assert!(quiet.contains("after 3 attempts"), "{quiet}");

        let short = failure_reason(
            failed(TransportCause::IdleGap).with_idle_gap(Duration::from_millis(30_400)),
            None,
        );
        assert!(short.contains("30 second gap"), "{short}");
        // Below a second the gap is said in milliseconds, not rounded to a second.
        let shorter = failure_reason(
            failed(TransportCause::IdleGap).with_idle_gap(Duration::from_millis(300)),
            None,
        );
        assert!(shorter.contains("300 millisecond gap"), "{shorter}");

        // A Bedrock reply that went quiet while the service may have been holding a tool's
        // arguments back is never sent again, so the line names the gap's setting and no count.
        for (setting, gap, count) in [
            (RetrySetting::Entry, "`idleTimeoutMs`", "maxRetries"),
            (
                RetrySetting::Variable,
                "`BRAVEBOT_BEDROCK_IDLE_TIMEOUT_MS`",
                "MAX_RETRIES",
            ),
        ] {
            let stalled = failure_reason(
                Diagnosis::of(Category::Incomplete)
                    .with_cause(TransportCause::IdleGap)
                    .with_idle_gap(Duration::from_secs(300))
                    .with_retry_setting(setting)
                    .not_sent_again()
                    .after(1),
                None,
            );
            assert!(stalled.contains("5 minute gap"), "{stalled}");
            assert!(stalled.contains(gap), "{stalled}");
            assert!(!stalled.contains(count), "{stalled}");
        }
        // A connection that failed in a way no client sends again is told no count either.
        let once = failure_reason(
            failed(TransportCause::Connection)
                .with_retry_setting(RetrySetting::Entry)
                .not_sent_again(),
            None,
        );
        assert!(once.contains("could not connect"), "{once}");
        assert!(
            !once.contains("maxRetries") && !once.contains("retryWindowMs"),
            "{once}"
        );
        // A transport failure with no cause known says no cause and no setting.
        let unknown = failure_reason(
            Diagnosis::of(Category::Transport)
                .with_retry_setting(RetrySetting::Entry)
                .after(1),
            None,
        );
        assert!(unknown.contains("did not get through"), "{unknown}");
        assert!(
            !unknown.contains("connect") && !unknown.contains("maxRetries"),
            "{unknown}"
        );

        let refused = failure_reason(
            failed(TransportCause::Connection)
                .with_idle_gap(Duration::from_secs(300))
                .with_retry_setting(RetrySetting::Entry),
            None,
        );
        assert!(refused.contains("could not connect"), "{refused}");
        assert!(refused.contains("`retryWindowMs`"), "{refused}");
        assert!(refused.contains("`maxRetries`"), "{refused}");
        assert!(!refused.contains("idleTimeoutMs"), "{refused}");
        assert!(!refused.contains("gap"), "{refused}");

        let variable = failure_reason(
            failed(TransportCause::IdleGap)
                .with_idle_gap(Duration::from_secs(120))
                .with_retry_setting(RetrySetting::Variable),
            None,
        );
        assert!(variable.contains("2 minute gap"), "{variable}");
        assert!(
            variable.contains("`BRAVEBOT_BEDROCK_IDLE_TIMEOUT_MS`"),
            "{variable}"
        );
        assert!(
            variable.contains("`BRAVEBOT_BEDROCK_MAX_RETRIES`"),
            "{variable}"
        );
        assert!(!variable.contains("`idleTimeoutMs`"), "{variable}");
        let variable = failure_reason(
            failed(TransportCause::Connection).with_retry_setting(RetrySetting::Variable),
            None,
        );
        assert!(!variable.contains("retryWindowMs"), "{variable}");
        assert!(
            variable.contains("`BRAVEBOT_BEDROCK_MAX_RETRIES`"),
            "{variable}"
        );

        for cause in [TransportCause::IdleGap, TransportCause::Connection] {
            let nowhere =
                failure_reason(failed(cause).with_idle_gap(Duration::from_secs(120)), None);
            for setting in ["idleTimeoutMs", "maxRetries", "retryWindowMs", "BRAVEBOT_"] {
                assert!(!nowhere.contains(setting), "{nowhere}");
            }
        }

        let begin = failure_reason(
            failed(TransportCause::Begin).with_retry_setting(RetrySetting::Entry),
            None,
        );
        assert!(begin.contains("did not begin"), "{begin}");
        assert!(!begin.contains("gap"), "{begin}");

        // A reply that began and then went quiet past the gap is incomplete, and names the gap and
        // its settings as a transport failure does. One that stopped another way names neither.
        let began_then_quiet = failure_reason(
            Diagnosis::of(Category::Incomplete)
                .with_cause(TransportCause::IdleGap)
                .with_idle_gap(Duration::from_secs(300))
                .with_retry_setting(RetrySetting::Entry)
                .after(3),
            None,
        );
        assert!(
            began_then_quiet.contains("went quiet for longer than the 5 minute gap"),
            "{began_then_quiet}"
        );
        assert!(
            began_then_quiet.contains("`idleTimeoutMs`"),
            "{began_then_quiet}"
        );
        assert!(
            !began_then_quiet.contains("continues from"),
            "{began_then_quiet}"
        );
        let stopped = failure_reason(
            Diagnosis::of(Category::Incomplete)
                .with_retry_setting(RetrySetting::Entry)
                .after(3),
            None,
        );
        assert!(
            stopped.contains("stopped before it was finished"),
            "{stopped}"
        );
        assert!(!stopped.contains("idleTimeoutMs"), "{stopped}");
    }

    /// TURN-13, BACKEND-37: a transport failure ends with the sentence that a new message continues
    /// from what was already done, after the settings that change it, whatever its cause and whether
    /// or not the backend has a place for the settings. No other category says it.
    ///
    /// The faults this rejects: the sentence left out, said before the settings, said only for one
    /// cause or one backend, and said for a failure that is not a transport failure.
    #[test]
    fn a_transport_failure_says_last_that_a_new_message_continues_the_turn() {
        use bravebot_agent::outcome::TransportCause;
        use bravebot_agent::{Category, Diagnosis, RetrySetting};
        use std::time::Duration;

        let continues = ". A new message continues from what was already done";
        for cause in [
            None,
            Some(TransportCause::Connection),
            Some(TransportCause::Begin),
            Some(TransportCause::IdleGap),
        ] {
            for setting in [
                RetrySetting::None,
                RetrySetting::Entry,
                RetrySetting::Variable,
            ] {
                let diagnosis = Diagnosis::of(Category::Transport).after(4);
                let diagnosis = match cause {
                    Some(cause) => diagnosis.with_cause(cause),
                    None => diagnosis,
                };
                let said = failure_reason(
                    diagnosis
                        .with_idle_gap(Duration::from_secs(300))
                        .with_retry_setting(setting),
                    None,
                );
                assert!(said.ends_with(continues), "{cause:?} {setting:?}: {said}");
                assert_eq!(
                    said.matches("continues from").count(),
                    1,
                    "{cause:?} {setting:?}: {said}"
                );
            }
        }
        for category in [
            Category::Unauthorized,
            Category::Billing,
            Category::RateLimited,
            Category::Unavailable,
            Category::Refused,
            Category::Incomplete,
            Category::Undecodable,
            Category::Unrecognised,
            Category::TooLong,
            Category::Unconfigured,
            Category::Blocked,
            Category::Workspace,
            Category::Internal,
        ] {
            let said = failure_reason(
                Diagnosis::of(category)
                    .with_cause(TransportCause::Connection)
                    .with_retry_setting(RetrySetting::Entry)
                    .after(4),
                None,
            );
            assert!(!said.contains("continues from"), "{category:?}: {said}");
        }
    }

    /// BACKEND-37, BACKEND-54: a 429 that asked for a wait past the longest one the client sits
    /// through ends the call on its first request, so a rate-limited line for it never tells the
    /// person to raise `maxRetries`, even for a request to a provider entry. A wait the client
    /// would sit through (the ceiling itself included) keeps the sentence that names it.
    ///
    /// The faults this rejects: choosing the sentence from the provider entry alone, which sends a
    /// person to raise a count that has no effect on a call that is never sent again, and the same
    /// choice from the tier variables alone, which names `BRAVEBOT_BEDROCK_MAX_RETRIES` for it.
    #[test]
    fn a_rate_limit_past_the_longest_wait_is_not_told_to_raise_max_retries() {
        use bravebot_agent::{Category, Diagnosis, RetrySetting};
        use bravebot_aichat::LONGEST_WAIT;
        use std::time::Duration;

        let said_for = |wait: Duration, setting: Option<RetrySetting>| {
            let mut diagnosis = Diagnosis::of(Category::RateLimited)
                .with_status(429)
                .asking_for_a_wait_of(wait);
            if let Some(setting) = setting {
                diagnosis = diagnosis.with_retry_setting(setting);
            }
            failure_reason(diagnosis, None)
        };
        let said =
            |wait: Duration, entry: bool| said_for(wait, entry.then_some(RetrySetting::Entry));

        let past = said(LONGEST_WAIT + Duration::from_secs(1), true);
        assert!(!past.contains("maxRetries"), "{past}");
        assert!(past.contains("`fallbackModel`"), "{past}");
        assert!(past.contains("try again later"), "{past}");
        assert!(past.contains("about 3 minutes"), "{past}");

        let at = said(LONGEST_WAIT, true);
        assert!(at.contains("`maxRetries`"), "{at}");
        assert!(at.contains("`fallbackModel`"), "{at}");

        let under = said(Duration::from_secs(5), true);
        assert!(under.contains("`maxRetries`"), "{under}");

        let no_entry = said(LONGEST_WAIT + Duration::from_secs(1), false);
        assert!(!no_entry.contains("maxRetries"), "{no_entry}");
        assert!(no_entry.contains("try again later"), "{no_entry}");

        let variable_past = said_for(
            LONGEST_WAIT + Duration::from_secs(1),
            Some(RetrySetting::Variable),
        );
        assert!(!variable_past.contains("MAX_RETRIES"), "{variable_past}");
        assert!(variable_past.contains("`fallbackModel`"), "{variable_past}");
        assert!(variable_past.contains("try again later"), "{variable_past}");

        let variable_at = said_for(LONGEST_WAIT, Some(RetrySetting::Variable));
        assert!(
            variable_at.contains("`BRAVEBOT_BEDROCK_MAX_RETRIES`"),
            "{variable_at}"
        );
        let variable_under = said_for(Duration::from_secs(5), Some(RetrySetting::Variable));
        assert!(
            variable_under.contains("`BRAVEBOT_BEDROCK_MAX_RETRIES`"),
            "{variable_under}"
        );
    }

    /// A refusal that names the account, with neither a status nor a wait.
    fn refused(
        refusal: bravebot_aichat::responses::protocol::Refusal,
    ) -> bravebot_aichat::AccountFailure {
        bravebot_aichat::AccountFailure::Named {
            refusal,
            status: None,
            retry_after: None,
        }
    }

    /// CHATGPT-8: a failure of a ChatGPT account is said in the sentence of its own step, the one a
    /// one-shot run reports for it, and in no sentence of another. Each of the twelve is a line of
    /// its own, whatever category it belongs to, and none is given the status or the count of tries
    /// that end a line for any other failure.
    ///
    /// The faults this rejects: the line of the category, which says a usage limit, a sign-in that
    /// has ended and a request the service rejected in the same words, and a count of tries tacked
    /// on after a remedy.
    #[test]
    fn a_failure_of_the_account_is_said_in_the_sentence_of_its_own_step() {
        use bravebot_agent::backend::BackendError;
        use bravebot_agent::{Category, Diagnosis};
        use bravebot_aichat::responses::protocol::Refusal;
        use bravebot_aichat::{AccountFailure, ChatError, RenewalFailure, XaiFailure};

        let sentences = [
            (
                AccountFailure::Xai(XaiFailure::NotSignedIn),
                "not signed in to xAI. Run `bravebot auth login xai` to sign in",
            ),
            (
                AccountFailure::Xai(XaiFailure::Ended),
                "the xAI sign-in has ended. Run `bravebot auth login xai` to sign in again",
            ),
            (
                AccountFailure::Xai(XaiFailure::Rejected),
                "xAI refused the xAI sign-in's access token, and a new one as well. Run `bravebot auth login xai` to sign in again",
            ),
            (
                AccountFailure::Xai(XaiFailure::NotPermitted),
                "xAI refused the request for this account, and signing in again will not change that. Check the plan at xAI, or choose another model",
            ),
            (
                AccountFailure::Xai(XaiFailure::Unusable),
                "the stored xAI sign-in could not be read. Run `bravebot auth status xai` to see why",
            ),
            (
                AccountFailure::Xai(XaiFailure::Renewal(RenewalFailure::RateLimited)),
                "the xAI sign-in could not be renewed: xAI is limiting requests; try again later",
            ),
            (
                AccountFailure::NotSignedIn,
                "not signed in to a ChatGPT account. Run `bravebot auth login chatgpt` to sign in",
            ),
            (
                AccountFailure::Ended,
                "the ChatGPT sign-in has ended. Run `bravebot auth login chatgpt` to sign in again",
            ),
            (
                AccountFailure::Refused,
                "OpenAI refused the ChatGPT sign-in's access token. Run `bravebot auth login chatgpt` to sign in again",
            ),
            (
                AccountFailure::Unusable,
                "the stored ChatGPT sign-in could not be read. Run `bravebot auth status chatgpt` to see why",
            ),
            (
                refused(Refusal::UsageLimit),
                "OpenAI says this ChatGPT account has reached its usage limit",
            ),
            (
                refused(Refusal::NotPermitted),
                "OpenAI does not allow this ChatGPT account to be used this way",
            ),
            (
                AccountFailure::ModelNotOffered,
                "OpenAI does not offer that model to this ChatGPT account. Choose another model",
            ),
            (
                AccountFailure::Renewal(RenewalFailure::Refused),
                "the ChatGPT sign-in could not be renewed: the request was refused",
            ),
            (
                AccountFailure::Renewal(RenewalFailure::RateLimited),
                "the ChatGPT sign-in could not be renewed: the request was rate-limited",
            ),
            (
                AccountFailure::Renewal(RenewalFailure::Unavailable),
                "the ChatGPT sign-in could not be renewed: the request was met with an unavailable service",
            ),
            (
                AccountFailure::Renewal(RenewalFailure::Incomplete),
                "the ChatGPT sign-in could not be renewed: the request was answered in a shape that could not be read",
            ),
            (
                AccountFailure::Renewal(RenewalFailure::Transport),
                "the ChatGPT sign-in could not be renewed: the request was not completed",
            ),
        ];
        let mut said = Vec::new();
        for (failure, sentence) in sentences {
            let error = BackendError::from(ChatError::Account(failure));
            // The line a one-shot run reports is the same sentence, so the two places say one thing.
            assert_eq!(error.to_string(), sentence, "{failure:?}");
            let line = failure_reason(error.diagnosis(), None);
            assert_eq!(line, format!("error: {sentence}"), "{failure:?}");
            said.push(line);

            // A status or a count a caller put on the diagnosis is not added to it.
            let counted = Diagnosis::of(Category::Unauthorized)
                .with_status(401)
                .after(3)
                .with_account(failure);
            assert_eq!(
                failure_reason(counted, None),
                format!("error: {sentence}"),
                "{failure:?} with a status and a count"
            );
        }
        said.sort_unstable();
        said.dedup();
        assert_eq!(said.len(), sentences.len(), "two failures share a line");
    }

    /// CHATGPT-8: a usage limit that arrived as a 429 with a wait says the wait in its sentence, and
    /// then the status, as any other refusal says its status. No count of tries follows it. The same
    /// limit reported on a stream came with neither status nor wait and is the sentence alone, and a
    /// wait that came with another status is carried and not said, since only a 429 asks for one.
    ///
    /// The regressions it rejects are a refusal that says only that it was refused, as the category
    /// line of one that named the account did, a wait said for a refusal that did not ask for one,
    /// the count of tries tacked on after a remedy, and the order of the parts.
    #[test]
    fn a_refusal_that_named_the_account_says_its_wait_and_its_status_and_no_count() {
        use bravebot_agent::backend::BackendError;
        use bravebot_aichat::responses::protocol::Refusal;
        use bravebot_aichat::{AccountFailure, ChatError};
        use std::time::Duration;

        let named = |refusal, status, retry_after| AccountFailure::Named {
            refusal,
            status,
            retry_after,
        };
        let said = |failure, attempts| {
            let error = BackendError::Attempted {
                attempts,
                usage: None,
                cache_misses: Default::default(),
                context_tokens: None,
                conceded: Default::default(),
                backend: None,
                retry_setting: bravebot_agent::RetrySetting::None,
                idle_gap: None,
                cause: Box::new(BackendError::from(ChatError::Account(failure))),
            };
            failure_reason(error.diagnosis(), None)
        };

        let limit = named(
            Refusal::UsageLimit,
            Some(429),
            Some(Duration::from_secs(601)),
        );
        assert_eq!(
            said(limit, 3),
            "error: OpenAI says this ChatGPT account has reached its usage limit, and the service \
             asked for a wait of about 11 minutes (HTTP 429)"
        );
        // A few seconds are one minute, in the singular.
        assert_eq!(
            said(
                named(Refusal::UsageLimit, Some(429), Some(Duration::from_secs(5))),
                1
            ),
            "error: OpenAI says this ChatGPT account has reached its usage limit, and the service \
             asked for a wait of about 1 minute (HTTP 429)"
        );
        // The wait is said for either refusal, and only where the refusal came as a 429.
        assert!(
            said(
                named(
                    Refusal::NotPermitted,
                    Some(429),
                    Some(Duration::from_secs(60))
                ),
                1
            )
            .contains("a wait of about 1 minute (HTTP 429)")
        );
        assert_eq!(
            said(
                named(
                    Refusal::NotPermitted,
                    Some(403),
                    Some(Duration::from_secs(600))
                ),
                1
            ),
            "error: OpenAI does not allow this ChatGPT account to be used this way (HTTP 403)"
        );
        // Reported on a stream, which was answered 200: neither.
        assert_eq!(
            said(named(Refusal::UsageLimit, None, None), 1),
            "error: OpenAI says this ChatGPT account has reached its usage limit"
        );
    }

    /// CHATGPT-8: a refusal that names the account says which of the two it was, the usage limit or
    /// the account not being usable this way, and neither is the line of the `refused` category,
    /// which says the service rejected the request. Neither sends the person to sign in again, since
    /// signing in does not change either.
    #[test]
    fn a_refusal_naming_the_account_says_usage_limit_or_not_permitted_and_never_a_rejected_request()
    {
        use bravebot_agent::backend::BackendError;
        use bravebot_agent::{Category, Diagnosis};
        use bravebot_aichat::ChatError;
        use bravebot_aichat::responses::protocol::Refusal;

        let said = |refusal| {
            let error = BackendError::from(ChatError::Account(refused(refusal)));
            let diagnosis = error.diagnosis();
            assert_eq!(diagnosis.category, Category::Refused, "{refusal:?}");
            failure_reason(diagnosis, None)
        };
        let limit = said(Refusal::UsageLimit);
        let not_permitted = said(Refusal::NotPermitted);

        assert!(limit.contains("usage limit"), "{limit}");
        assert!(!not_permitted.contains("usage limit"), "{not_permitted}");
        assert!(not_permitted.contains("does not allow"), "{not_permitted}");
        let rejected = failure_reason(Diagnosis::of(Category::Refused), None);
        assert!(rejected.contains("rejected the request"), "{rejected}");
        for line in [&limit, &not_permitted] {
            assert_ne!(line, &rejected);
            assert!(!line.contains("rejected the request"), "{line}");
            assert!(!line.contains("auth login"), "{line}");
        }
    }

    /// CHATGPT-8: a failure that did not come from the account keeps the line of its category, with
    /// the status and the count of tries after it, so a gateway's refused key is not read as the
    /// sign-in failing.
    #[test]
    fn a_failure_with_no_account_in_it_keeps_its_category_line_its_status_and_its_count() {
        use bravebot_agent::{Category, Diagnosis};

        assert_eq!(
            failure_reason(
                Diagnosis::of(Category::Unauthorized)
                    .with_status(401)
                    .after(3),
                None
            ),
            "error: the service would not accept the credentials (HTTP 401), after 3 attempts. Run \
             `bravebot auth status` to see the sign-in or key in use, and `bravebot doctor` to see \
             the endpoint"
        );
        assert_eq!(
            failure_reason(Diagnosis::of(Category::Refused), None),
            "error: the service rejected the request. Choose another model with `/model`, or run \
             `bravebot doctor` to see the endpoint and where the diagnostic log is kept"
        );
        assert_eq!(
            failure_reason(Diagnosis::of(Category::Transport).after(0), None),
            "error: the request did not get through. A new message continues from what was already \
             done"
        );
    }

    /// BACKEND-37, TURN-19: a refusal the service reported in the body of a reply says which of the
    /// five it was and that no HTTP status came with it, so the missing status is explained, and still
    /// ends with the next step of a refused request. One that came as a status says the status and
    /// not the kind, and a failure that is not a refusal says neither.
    ///
    /// Rejects the one sentence for every refusal (the person cannot tell an invalid request from the
    /// window filling), a line that drops the next step, a kind said for a refusal that has a status,
    /// and a kind said for another category.
    #[test]
    fn a_refusal_reported_in_the_reply_says_which_one_and_that_no_status_came() {
        use bravebot_agent::outcome::RefusalKind;
        use bravebot_agent::{Category, Diagnosis};

        let next = "Choose another model with `/model`, or run `bravebot doctor` to see the endpoint \
                    and where the diagnostic log is kept";
        let mut lines = Vec::new();
        for (kind, said) in [
            (
                RefusalKind::InvalidRequest,
                "the service said in its reply, with no HTTP status, that the request was not valid",
            ),
            (
                RefusalKind::RequestTooLarge,
                "the service said in its reply, with no HTTP status, that the request was too large",
            ),
            (
                RefusalKind::NotFound,
                "the service said in its reply, with no HTTP status, that what the request named was \
                 not found",
            ),
            (
                RefusalKind::Declined,
                "the service declined, in its reply and with no HTTP status, to write the reply",
            ),
            (
                RefusalKind::ContextFull,
                "the conversation filled the model's window while the reply was being written, which \
                 the service said in its reply with no HTTP status",
            ),
        ] {
            let line = failure_reason(Diagnosis::of(Category::Refused).with_refusal(kind), None);
            assert_eq!(line, format!("error: {said}. {next}"), "{kind:?}");
            lines.push(line);
        }
        // Five kinds, five lines.
        lines.sort();
        lines.dedup();
        assert_eq!(lines.len(), 5);

        // The model and the count still follow, as for any refused request.
        let long = failure_reason_with_model(
            Diagnosis::of(Category::Refused)
                .with_refusal(RefusalKind::Declined)
                .after(2),
            None,
            Some("m"),
        );
        assert!(
            long.contains(
                "with no HTTP status, to write the reply, using the model m, after 2 attempts."
            ),
            "{long}"
        );

        // A refusal with a status says the status and none of the kinds.
        let status = failure_reason(Diagnosis::of(Category::Refused).with_status(400), None);
        assert!(
            status.contains("(HTTP 400)") && !status.contains("in its reply"),
            "{status}"
        );
        // Another category says no kind.
        let other = failure_reason(
            Diagnosis::of(Category::Unavailable).with_refusal(RefusalKind::NotFound),
            None,
        );
        assert!(!other.contains("in its reply"), "{other}");
    }

    /// BACKEND-37: a refusal that follows another model's refusal of the same conversation names
    /// `/compact` or a new session, and a refusal that does not keeps the plain next step.
    ///
    /// The regression it rejects: the repeated flag being ignored, so the person is told to choose
    /// another model, which has just been tried, or the flag being applied to every refusal.
    #[test]
    fn a_repeated_refusal_names_compacting_or_a_new_session_and_a_first_refusal_does_not() {
        use bravebot_agent::{Category, Diagnosis};

        let repeated = failure_reason(
            Diagnosis::of(Category::Refused)
                .with_status(400)
                .with_repeated_refusal(),
            None,
        );
        assert!(repeated.contains("/compact"), "{repeated}");
        assert!(repeated.contains("new session"), "{repeated}");
        assert!(repeated.contains("bravebot doctor"), "{repeated}");
        assert!(!repeated.contains("Choose another model"), "{repeated}");

        let first = failure_reason(Diagnosis::of(Category::Refused).with_status(400), None);
        assert!(first.contains("Choose another model"), "{first}");
        assert!(!first.contains("/compact"), "{first}");
    }

    /// BACKEND-37: a refused Bedrock request whose retries left the service tier out names the tier
    /// and its setting. Rejects a line that leaves the tier out, or names it without
    /// `options.serviceTier`.
    #[test]
    fn a_refused_request_names_the_service_tier_the_retries_left_out() {
        use bravebot_agent::{BackendKind, Category, Diagnosis};
        use bravebot_aichat::call::{Conceded, Concession};

        let mut given = Conceded::default();
        given.push(Concession::ServiceTier);
        given.push(Concession::ThinkingShown);
        let refused = Diagnosis::of(Category::Refused)
            .with_status(400)
            .after(3)
            .with_conceded(given)
            .on_backend(BackendKind::Bedrock);
        assert_eq!(
            failure_reason(refused, None),
            "error: the service rejected the request (HTTP 400), sent to AWS Bedrock, with \
             the retries leaving out the service tier (options.serviceTier), shown thinking, after \
             3 attempts. Choose another model with `/model`, or run `bravebot doctor` to see the \
             endpoint and where the diagnostic log is kept"
        );
    }

    /// BACKEND-37: a refused request says which backend it went to and which request fields the
    /// retries left out, in the order they were given up, after the status and before the count, and ends
    /// with the next step. The words are the driver's own.
    ///
    /// The regressions it rejects are the fields printed for a category other than refused, the
    /// fields printed when none was given up, the order reversed, a field named twice, the backend
    /// left out, and the next step placed before the count.
    #[test]
    fn a_refused_request_names_its_backend_and_the_fields_the_retries_left_out() {
        use bravebot_agent::{BackendKind, Category, Diagnosis};
        use bravebot_aichat::call::{Conceded, Concession};

        let mut given = Conceded::default();
        for concession in [
            Concession::ThinkingShown,
            Concession::Effort,
            Concession::Ceiling,
            Concession::Effort,
        ] {
            given.push(concession);
        }
        let refused = Diagnosis::of(Category::Refused)
            .with_status(400)
            .after(4)
            .with_conceded(given)
            .on_backend(BackendKind::Bedrock);
        assert_eq!(
            failure_reason(refused, None),
            "error: the service rejected the request (HTTP 400), sent to AWS Bedrock, with \
             the retries leaving out shown thinking, the effort level (/effort), the assumed reply \
             limit (BRAVEBOT_OUTPUT_BUDGET), after 4 attempts. Choose another model with \
             `/model`, or run `bravebot doctor` to see the endpoint and where the diagnostic log \
             is kept"
        );
        // A refusal that gave up nothing says nothing about fields.
        let plain = failure_reason(
            Diagnosis::of(Category::Refused)
                .with_status(400)
                .after(1)
                .on_backend(BackendKind::Aichat),
            None,
        );
        assert!(!plain.contains("leaving out"), "{plain}");
        assert!(plain.contains("sent to the Brave endpoint"), "{plain}");
        assert!(!plain.contains("attempts"), "{plain}");
        // Only the refused category says them.
        for category in [
            Category::Unavailable,
            Category::Transport,
            Category::Internal,
        ] {
            let line = failure_reason(
                Diagnosis::of(category)
                    .after(2)
                    .with_conceded(given)
                    .on_backend(BackendKind::Bedrock),
                None,
            );
            assert!(!line.contains("leaving out"), "{category:?}: {line}");
            assert!(!line.contains("sent to"), "{category:?}: {line}");
            assert!(!line.contains("/model"), "{category:?}: {line}");
        }
    }

    /// BACKEND-37: an unauthorized failure names the commands that show the credential and the
    /// endpoint, in the driver's own words, after the status and the count of tries. A failure of
    /// any of the categories the test lists below names neither command. A billing failure names
    /// `bravebot auth status` with its own next step, and a refused or unrecognised failure names
    /// `bravebot doctor` with its own, so neither is in that list.
    ///
    /// The regressions it rejects are a remedy added to every category, one dropped when the
    /// status or the count is present, and one placed before the status.
    #[test]
    fn an_unauthorized_failure_names_the_commands_that_show_the_credential_and_the_endpoint() {
        use bravebot_agent::{Category, Diagnosis};

        let remedy = "Run `bravebot auth status` to see the sign-in or key in use, and \
                      `bravebot doctor` to see the endpoint";
        for diagnosis in [
            Diagnosis::of(Category::Unauthorized),
            Diagnosis::of(Category::Unauthorized).with_status(403),
            Diagnosis::of(Category::Unauthorized)
                .with_status(401)
                .after(1),
        ] {
            let line = failure_reason(diagnosis, None);
            assert!(line.ends_with(remedy), "{line}");
        }
        assert_eq!(
            failure_reason(
                Diagnosis::of(Category::Unauthorized)
                    .with_status(403)
                    .after(2),
                None
            ),
            format!(
                "error: the service would not accept the credentials (HTTP 403), after 2 \
                 attempts. {remedy}"
            )
        );
        for category in [
            Category::RateLimited,
            Category::Unavailable,
            Category::Transport,
            Category::Incomplete,
            Category::Undecodable,
            Category::TooLong,
            Category::Unconfigured,
            Category::Blocked,
            Category::Workspace,
            Category::Internal,
        ] {
            let line = failure_reason(Diagnosis::of(category).with_status(401), None);
            assert!(
                !line.contains("bravebot auth status"),
                "{category:?}: {line}"
            );
            assert!(!line.contains("bravebot doctor"), "{category:?}: {line}");
        }
    }

    /// BACKEND-37: where AWS refused the sign-in a request was signed with, the unauthorized line
    /// ends with the command that signs in to the AWS account again and the command that shows the
    /// sign-in, and not with `bravebot doctor`, which shows an endpoint that is not at fault. A
    /// refused request on Bedrock without the mark, which a refused API key is, keeps the generic
    /// pair, and a premium key keeps its own sentence over the mark.
    ///
    /// The regressions it rejects are the sentence chosen from the backend alone (so a refused API
    /// key is told to sign in), the doctor step kept beside the sign-in, the mark taking priority
    /// over the premium key, and the mark adding the sentence to a failure of another category.
    #[test]
    fn a_refused_aws_sign_in_names_the_command_that_signs_in_again() {
        use bravebot_agent::{BackendKind, Category, Diagnosis};

        let line = failure_reason(
            Diagnosis::of(Category::Unauthorized)
                .after(0)
                .on_backend(BackendKind::Bedrock)
                .with_aws_sign_in(),
            None,
        );
        assert_eq!(
            line,
            "error: the service would not accept the credentials. Run `bravebot auth login \
             bedrock` to sign in to the AWS account again, and `bravebot auth status` to see the \
             sign-in in use"
        );
        let signed = failure_reason(
            Diagnosis::of(Category::Unauthorized)
                .with_status(403)
                .after(2)
                .on_backend(BackendKind::Bedrock)
                .with_aws_sign_in(),
            None,
        );
        assert_eq!(
            signed,
            "error: the service would not accept the credentials (HTTP 403), after 2 attempts. \
             Run `bravebot auth login bedrock` to sign in to the AWS account again, and \
             `bravebot auth status` to see the sign-in in use"
        );
        let key = failure_reason(
            Diagnosis::of(Category::Unauthorized)
                .with_status(403)
                .on_backend(BackendKind::Bedrock),
            None,
        );
        assert!(!key.contains("auth login"), "{key}");
        assert!(
            key.ends_with("`bravebot doctor` to see the endpoint"),
            "{key}"
        );
        let premium = failure_reason(
            Diagnosis::of(Category::Unauthorized)
                .with_premium_key()
                .with_aws_sign_in(),
            None,
        );
        assert!(premium.contains("bravebot auth login brave`"), "{premium}");
        assert!(!premium.contains("AWS"), "{premium}");
        let other = failure_reason(
            Diagnosis::of(Category::RateLimited)
                .on_backend(BackendKind::Bedrock)
                .with_aws_sign_in(),
            None,
        );
        assert!(!other.contains("auth login"), "{other}");
    }

    /// BACKEND-37, PREM-10: a refused request that carried the premium key names the commands that
    /// replace the key or send requests to the free endpoint, and not the generic pair.
    ///
    /// The regressions it rejects are the generic sentence for a premium key, the premium sentence
    /// for every unauthorized failure, and one that drops the status or the count.
    #[test]
    fn a_refused_premium_key_names_the_commands_that_replace_or_forget_it() {
        use bravebot_agent::{Category, Diagnosis};

        let line = failure_reason(
            Diagnosis::of(Category::Unauthorized)
                .with_status(401)
                .after(3)
                .with_premium_key(),
            None,
        );
        assert_eq!(
            line,
            "error: the service would not accept the credentials (HTTP 401), after 3 attempts. \
             Run `bravebot auth login brave` to replace the premium key, or `bravebot auth logout \
             brave` to send requests to the free endpoint instead. `bravebot auth status` shows \
             the key in use"
        );
        let generic = failure_reason(
            Diagnosis::of(Category::Unauthorized)
                .with_status(401)
                .after(3),
            None,
        );
        assert!(!generic.contains("auth login brave"), "{generic}");
        // A premium key on a failure of another category adds nothing.
        let other = failure_reason(Diagnosis::of(Category::Transport).with_premium_key(), None);
        assert_eq!(
            other,
            "error: the request did not get through. A new message continues from what was \
             already done"
        );
    }

    /// A reply stopped part way through a call and one stopped while it was thinking want
    /// different remedies, and the failure line is the only thing left on screen that can tell
    /// them apart. The tool is named where the request offered it, and only then.
    #[test]
    fn a_reply_stopped_at_the_ceiling_says_what_it_was_writing() {
        use bravebot_agent::{Category, Diagnosis};
        use bravebot_aichat::{CutOff, OpenCall};

        let diagnosis = Diagnosis::of(Category::TooLong).at_ceiling(64_000);
        let stopped = |call: Option<Option<&str>>, thought: bool| {
            failure_reason(
                diagnosis,
                Some(&CutOff {
                    ceiling: 64_000,
                    call: call.map(|tool| OpenCall {
                        tool: tool.map(str::to_owned),
                        arguments: 0,
                    }),
                    thought,
                }),
            )
        };

        let in_a_call = stopped(Some(Some("write_file")), false);
        assert!(in_a_call.contains("write_file"), "{in_a_call}");
        assert!(in_a_call.contains("64000"), "{in_a_call}");
        assert!(in_a_call.contains("not made"), "{in_a_call}");

        let unnamed = stopped(Some(None), false);
        assert!(unnamed.contains("a tool call"), "{unnamed}");

        let thinking = stopped(None, true);
        assert!(thinking.contains("thinking"), "{thinking}");

        assert_eq!(
            stopped(None, false),
            failure_reason(diagnosis, None),
            "a reply that wrote nothing at all is reported as it always was"
        );
    }

    /// A turn's ending is recorded in the words the interface uses for it: a stop names its own
    /// turn, and a failure is the composed reason, including what a reply cut off at the ceiling
    /// was writing.
    #[test]
    fn an_ending_is_recorded_in_the_interfaces_words() {
        use bravebot_agent::{Category, Diagnosis, Ending};
        use bravebot_aichat::{CutOff, OpenCall};

        assert!(matches!(
            StoredOutcome::ended(1, Ending::Done, None, None),
            StoredOutcome::Completed
        ));
        match StoredOutcome::ended(3, Ending::Stopped { attempts: None }, None, None) {
            StoredOutcome::Cancelled { reason } => assert_eq!(reason, t!(turn_cancelled, turn = 3)),
            other => panic!("a stop was recorded as {other:?}"),
        }
        let diagnosis = Diagnosis::of(Category::TooLong).at_ceiling(64_000);
        let cut_off = CutOff {
            ceiling: 64_000,
            call: Some(OpenCall {
                tool: Some("write_file".to_owned()),
                arguments: 0,
            }),
            thought: false,
        };
        match StoredOutcome::ended(2, Ending::Failed(diagnosis), Some(&cut_off), None) {
            StoredOutcome::Failed { reason } => {
                assert_eq!(reason, failure_reason(diagnosis, Some(&cut_off)));
                assert!(reason.contains("write_file"), "{reason}");
            }
            other => panic!("a failure was recorded as {other:?}"),
        }
    }

    /// BACKEND-37: a failure the service reported and this build cannot name is said in its own
    /// sentence, that the service answered with a failure this build does not recognise, ends with
    /// the step a refused request ends with, and is not the sentence for a reply that stopped.
    ///
    /// The regressions it rejects are the cut-off sentence kept for it, a sentence with no next
    /// step, and one that said the model or the backend of a refused request.
    #[test]
    fn an_unrecognised_failure_is_said_in_its_own_sentence_with_the_refused_next_step() {
        use bravebot_agent::{Category, Diagnosis};

        let said = failure_reason(Diagnosis::of(Category::Unrecognised), None);
        assert_eq!(
            said,
            "error: the service answered with a failure this build does not recognise. Choose \
             another model with `/model`, or run `bravebot doctor` to see the endpoint and where \
             the diagnostic log is kept"
        );
        let cut_off = failure_reason(Diagnosis::of(Category::Incomplete), None);
        assert!(!said.contains("stopped before"), "{said}");
        assert!(!cut_off.contains("recognise"), "{cut_off}");
    }

    /// BACKEND-37: an account with no credit or at its spending limit is said in its own sentence,
    /// with the status where it is known, then the billing page in general words and
    /// `bravebot auth status`, in the terminal's sentences and in the desktop's one sentence. It
    /// names no model and no backend, and keeps neither the refused request's step nor the
    /// unauthorized one.
    ///
    /// The regressions it rejects are the sentence of a refused request or of a refused credential
    /// kept for it, a billing failure the service reported by its code still told as a refused
    /// credential, the status left out, the `/model` or `bravebot doctor` step or the diagnostic
    /// log named after it, the model or the backend named in it, and the next step left out.
    #[test]
    fn an_account_with_no_credit_is_told_where_to_add_it() {
        use bravebot_agent::backend::BackendError;
        use bravebot_agent::{BackendKind, Category, Diagnosis};
        use bravebot_aichat::ChatError;
        use bravebot_aichat::anthropic::protocol::Failure;

        let next = "Add credit or raise the spending limit on the billing or credit page of the \
                    account at the provider, and run `bravebot auth status` to see the key in use";
        let billing = Diagnosis::of(Category::Billing)
            .with_status(402)
            .on_backend(BackendKind::Gateway);
        assert_eq!(
            failure_reason_with_model(billing, None, Some("claude-sonnet-x")),
            format!(
                "error: the account behind the key has no credit or has reached a spending limit \
                 (HTTP 402). {next}"
            )
        );
        let no_status = format!(
            "error: the account behind the key has no credit or has reached a spending limit. \
             {next}"
        );
        assert_eq!(
            failure_reason(Diagnosis::of(Category::Billing), None),
            no_status
        );
        // A billing failure the service reported by its code has no status, and is said in the
        // same sentence.
        let reported = BackendError::from(ChatError::Reported {
            failure: Failure::Billing,
        })
        .diagnosis();
        assert_eq!(failure_reason(reported, None), no_status);
        let one_sentence = failure_words(billing, None, Some("m"), Joined::OneSentence);
        assert_eq!(
            one_sentence,
            "the account behind the key has no credit or has reached a spending limit \
             (HTTP 402); add credit or raise the spending limit on the billing or credit page of \
             the account at the provider, and run `bravebot auth status` to see the key in use"
        );
        for kind in BackendKind::ALL {
            let said = failure_reason_with_model(billing.on_backend(kind), None, Some("m"));
            for wrong in [
                "/model",
                "bravebot doctor",
                "diagnostic log",
                "rejected the request",
                "would not accept",
                "using the model",
                "sent to",
            ] {
                assert!(!said.contains(wrong), "{kind:?} said {wrong}: {said}");
            }
        }
    }

    /// BACKEND-37: a refused request names the model the turn ran on, the name the person
    /// configured or chose, after the backend and before the count. The name is stored in the
    /// record with the rest of the reason, and a control character in it is written out.
    ///
    /// The regressions it rejects are the model left out of the line or of the stored reason, the
    /// model said for a category other than refused, an empty name printed as a gap, and a name
    /// holding an escape or a line break reaching the line unchanged.
    #[test]
    fn a_refused_request_names_the_model_the_turn_ran_on() {
        use bravebot_agent::{BackendKind, Category, Diagnosis, Ending};

        let refused = Diagnosis::of(Category::Refused)
            .with_status(400)
            .after(3)
            .on_backend(BackendKind::Aichat);
        assert_eq!(
            failure_reason_with_model(refused, None, Some("claude-sonnet-x")),
            "error: the service rejected the request (HTTP 400), sent to the Brave endpoint, \
             using the model claude-sonnet-x, after 3 attempts. Choose another model with \
             `/model`, or run `bravebot doctor` to see the endpoint and where the diagnostic log \
             is kept"
        );
        // The stored reason is the same line, and a line that names no model is as it was.
        match StoredOutcome::ended(1, Ending::Failed(refused), None, Some("claude-sonnet-x")) {
            StoredOutcome::Failed { reason } => {
                assert!(
                    reason.contains("using the model claude-sonnet-x"),
                    "{reason}"
                )
            }
            other => panic!("a failure was recorded as {other:?}"),
        }
        assert_eq!(
            failure_reason_with_model(refused, None, None),
            failure_reason(refused, None)
        );
        assert!(!failure_reason(refused, None).contains("using the model"));
        let empty = failure_reason_with_model(refused, None, Some(""));
        assert!(!empty.contains("using the model"), "{empty}");
        // Only the refused category says it.
        let transport =
            failure_reason_with_model(Diagnosis::of(Category::Transport), None, Some("m"));
        assert!(!transport.contains("using the model"), "{transport}");
        // A name from a settings file may hold any characters. None that acts on a terminal or
        // draws as nothing reaches the line.
        let hostile =
            failure_reason_with_model(refused, None, Some("a\u{1b}[2Jb\nc\u{7f}d\u{85}e\u{200b}f"));
        assert!(!hostile.chars().any(char::is_control), "{hostile:?}");
        assert!(!hostile.contains('\u{200b}'), "{hostile:?}");
        assert!(
            hostile.contains("a\u{241b}[2Jb\u{240a}c\u{2421}d\u{2039}U+0085\u{203a}e"),
            "{hostile:?}"
        );
    }

    /// BACKEND-37: a configured gateway's 404 for a chat request is said as the gateway having no
    /// endpoint for the model and account, with the status, both causes to check and the step that
    /// names them, in the terminal's sentences and in the desktop's one sentence. The status 404 from
    /// any other backend, any other status from a gateway, and a diagnosis with no backend keep the
    /// refused request's words.
    ///
    /// The regressions it rejects are the sentence chosen from the status alone (so the Brave
    /// endpoint, Bedrock and the accounts say it), chosen from the backend alone (so a gateway's 400
    /// says it), the status or the model left out of it, the generic next step kept after it, the
    /// backend named a second time, and the one-sentence form that keeps the full stop between the
    /// steps.
    #[test]
    fn a_gateways_404_is_said_as_no_endpoint_for_the_model_and_account() {
        use bravebot_agent::{BackendKind, Category, Diagnosis};

        let gateway_404 = Diagnosis::of(Category::Refused)
            .with_status(404)
            .on_backend(BackendKind::Gateway);
        let causes = "The model id may be wrong, or the data-policy or privacy settings of your \
                      account on the gateway may exclude the model; choose another model with \
                      `/model`, or check the gateway's own account settings for what the account \
                      allows";
        assert_eq!(
            failure_reason(gateway_404, None),
            format!(
                "error: the gateway has no endpoint available for this model and account \
                 (HTTP 404). {causes}"
            )
        );
        assert_eq!(
            failure_reason_with_model(gateway_404.after(2), None, Some("reasons-only")),
            format!(
                "error: the gateway has no endpoint available for this model and account \
                 (HTTP 404), using the model reasons-only, after 2 attempts. {causes}"
            )
        );
        let one_sentence = failure_words(gateway_404, None, Some("m"), Joined::OneSentence);
        assert_eq!(
            one_sentence,
            "the gateway has no endpoint available for this model and account (HTTP 404), using \
             the model m; the model id may be wrong, or the data-policy or privacy settings of \
             your account on the gateway may exclude the model; choose another model with \
             `/model`, or check the gateway's own account settings for what the account allows"
        );
        assert!(!one_sentence.contains("sent to"), "{one_sentence}");
        assert!(!one_sentence.contains("bravebot doctor"), "{one_sentence}");

        // The same status from another backend, another status from the gateway, and a refusal
        // that records no backend are the refused request's own words.
        for kind in [
            BackendKind::Aichat,
            BackendKind::Bedrock,
            BackendKind::Chatgpt,
            BackendKind::Xai,
        ] {
            let said = failure_reason(
                Diagnosis::of(Category::Refused)
                    .with_status(404)
                    .on_backend(kind),
                None,
            );
            assert!(
                said.contains("the service rejected the request (HTTP 404)"),
                "{said}"
            );
            assert!(!said.contains("no endpoint"), "{said}");
        }
        for status in [400, 410, 422] {
            let said = failure_reason(
                Diagnosis::of(Category::Refused)
                    .with_status(status)
                    .on_backend(BackendKind::Gateway),
                None,
            );
            assert!(
                said.contains(&format!(
                    "the service rejected the request (HTTP {status}), sent to a configured gateway"
                )),
                "{said}"
            );
            assert!(said.contains("bravebot doctor"), "{said}");
            assert!(!said.contains("no endpoint"), "{said}");
        }
        let no_backend = failure_reason(Diagnosis::of(Category::Refused).with_status(404), None);
        assert!(!no_backend.contains("no endpoint"), "{no_backend}");
        assert!(names_no_endpoint_at_the_gateway(gateway_404));
        assert!(!names_no_endpoint_at_the_gateway(
            gateway_404.with_status(404).on_backend(BackendKind::Xai)
        ));
    }

    /// The name is printed on the way out and pasted into a command, so it has to be the shape a
    /// person recognises as an id and nothing else. It used to be the time and the process id.
    #[test]
    fn a_session_is_named_by_a_uuid() {
        let id = new_id();

        assert_eq!(id.len(), 36, "{id}");
        let parts: Vec<&str> = id.split('-').collect();
        assert_eq!(
            parts.iter().map(|p| p.len()).collect::<Vec<_>>(),
            vec![8, 4, 4, 4, 12],
            "{id}"
        );
        assert!(
            id.chars().all(|c| c == '-' || c.is_ascii_hexdigit()),
            "{id} is not hexadecimal"
        );
        assert!(parts[2].starts_with('4'), "not version 4: {id}");
        assert!(
            parts[3].starts_with(['8', '9', 'a', 'b']),
            "not the RFC 4122 variant: {id}"
        );
    }

    /// Two sessions must never be one session. Counted or clocked ids collided when two processes
    /// started in the same second, which is exactly what happens when somebody opens two windows.
    #[test]
    fn no_two_sessions_are_given_the_same_name() {
        let names: std::collections::BTreeSet<String> = (0..64).map(|_| new_id()).collect();
        assert_eq!(names.len(), 64, "an id came up twice");
    }

    #[test]
    fn a_working_directory_becomes_one_readable_segment() {
        let key = key_for(Path::new("/Users/someone/projects/bravebot"));
        assert!(!key.contains('/'));
        assert!(key.contains("projects"), "{key} is not recognisable");
    }

    /// Two checkouts must not share a list, which is the whole point of keying by directory.
    #[test]
    fn two_directories_do_not_share_a_key() {
        assert_ne!(key_for(Path::new("/a/one")), key_for(Path::new("/a/two")));
    }

    /// A path of nothing but separators would otherwise name the sessions directory itself and
    /// scatter records among the project directories.
    #[test]
    fn a_path_with_nothing_in_it_still_names_a_directory() {
        assert_eq!(key_for(Path::new("/")), "root");
    }

    /// The session directory of a deep working directory has to be a name a file system takes, or
    /// no session could be written for it. The path is rooted at `/`, so the test runs on Unix.
    #[cfg(unix)]
    #[test]
    fn a_working_directory_too_deep_for_a_file_name_still_has_a_session_directory() {
        let deep = Path::new("/")
            .join("a".repeat(255))
            .join("b".repeat(255))
            .join("c".repeat(255));
        let key = key_for(&deep);
        assert!(key.len() <= 200, "{} bytes", key.len());
        assert_eq!(key, bravebot_agent::home::key_for(&deep));
        let home = tempfile::tempdir().expect("a scratch directory");
        let directory = home.path().join(&key);
        std::fs::create_dir(&directory).expect("a directory named by the key is created");
        std::fs::write(directory.join(format!("{}.jsonl", new_id())), "{}\n")
            .expect("a record in it is written");
    }

    #[test]
    fn a_title_is_the_first_line_of_the_prompt() {
        assert_eq!(
            title_from("make a space invaders game\nwith canvas"),
            "make a space invaders game"
        );
    }

    /// A pasted essay is not a title, and cutting it says so rather than pretending.
    #[test]
    fn a_long_title_is_cut_and_says_it_was() {
        let title = title_from(&"x".repeat(200));
        assert!(title.ends_with('…'));
        assert!(title.chars().count() <= 61);
    }

    #[test]
    fn a_prompt_with_nothing_in_it_still_has_a_title() {
        assert_eq!(title_from("   \n\n"), "untitled");
    }

    /// The cut counts characters, so a title of wider characters is as long as one in ASCII and is
    /// never split inside a character, and a title of exactly the longest length is not cut.
    #[test]
    fn a_title_is_cut_after_sixty_characters_rather_than_bytes() {
        let sixty = "x".repeat(60);
        assert_eq!(
            title_from(&sixty),
            sixty,
            "a title of the longest length was cut"
        );
        assert_eq!(title_from(&"x".repeat(61)), format!("{sixty}…"));

        // One byte, then two-byte characters, so a cut at sixty bytes lands inside a character.
        let accented = format!("a{}", "é".repeat(99));
        assert_eq!(title_from(&accented), format!("a{}…", "é".repeat(59)));
    }

    /// The phrasing itself is tested where it lives; what matters here is that a stored time
    /// becomes an age rather than being read as one.
    #[test]
    fn a_stored_time_becomes_an_age() {
        let now = now();
        assert_eq!(how_long_ago(now), "just now");
        assert_eq!(how_long_ago(now - 13 * 60), "13 minutes ago");
    }

    /// Every session written before timing was kept has a record without it, and refusing to parse
    /// one would make an upgrade look like a lost session. It reads as no breakdown, which is not
    /// the same as a session that took no time: the turn count and the token total are still there.
    #[test]
    fn a_record_written_before_timing_was_kept_still_loads() {
        let body = serde_json::to_string(&serde_json::json!({
            "id": "1-2",
            "directory": "/tmp/x",
            "title": "a session",
            "started": 1,
            "updated": 1,
            "turns": 2,
            "tokens": 3_400,
            "conversation": {
                "messages": [],
                "context": "trusted",
                "references": 0,
                "archive": [],
                "measured": 0,
            },
        }))
        .expect("serialises");

        let record: Record = serde_json::from_str(&body).expect("an older record still parses");
        assert!(record.timing.is_empty(), "a breakdown was invented");
        assert_eq!(record.tokens, 3_400, "the figures that were kept were lost");
    }

    /// SANDBOX-18. The device and inode of an added directory are written with the record and read
    /// back, and the directory reopens where its name still leads there.
    ///
    /// Rejects: a record that keeps the name alone, which has no identity to compare on resume.
    #[cfg(unix)]
    #[test]
    fn a_record_keeps_the_identity_of_each_added_directory_and_reopens_it() {
        let project = tempfile::tempdir().unwrap();
        let beside = tempfile::tempdir().unwrap();
        let beside_path = beside.path().canonicalize().unwrap();
        let made = bravebot_agent::ScratchDirectory::observed(beside_path.clone()).unwrap();
        let identity = made.identity().unwrap();
        let name = beside_path.display().to_string();

        let mut record = a_record();
        record.directories = vec![name.clone()];
        record.directory_identities = vec![StoredIdentity {
            directory: name.clone(),
            device: identity.0,
            inode: identity.1,
        }];
        let json = serde_json::to_string(&record).unwrap();
        let read: Record = serde_json::from_str(&json).unwrap();

        assert_eq!(read.recorded_identity(&name), Some(identity));
        assert!(read.restorable_directories()[0].leads_there());
        let mut workspace = Workspace::new(project.path()).unwrap();
        assert!(read.reopen_added_directories(&mut workspace).is_empty());
        assert_eq!(workspace.added_directories(), [beside_path]);
    }

    /// SANDBOX-18. A record written before identities were kept has none, loads, and is not
    /// reopened: a resume asks nothing, so a name it cannot compare is reported and left closed.
    ///
    /// Rejects: a resume that opens a recorded name with nothing to compare it with.
    #[cfg(unix)]
    #[test]
    fn a_record_written_before_directory_identities_loads_and_is_not_reopened() {
        let project = tempfile::tempdir().unwrap();
        let beside = tempfile::tempdir().unwrap();
        let name = beside.path().canonicalize().unwrap().display().to_string();

        let mut value = serde_json::to_value(a_record()).unwrap();
        value["directories"] = serde_json::json!([name]);
        value
            .as_object_mut()
            .unwrap()
            .remove("directory_identities");
        let read: Record = serde_json::from_value(value).unwrap();

        assert_eq!(read.directories, std::slice::from_ref(&name));
        assert_eq!(read.recorded_identity(&name), None);
        assert!(!read.restorable_directories()[0].leads_there());
        let mut workspace = Workspace::new(project.path()).unwrap();
        let said = read.reopen_added_directories(&mut workspace);
        assert_eq!(said.len(), 1, "{said:?}");
        assert!(said[0].contains(&name), "{said:?}");
        assert!(workspace.added_directories().is_empty());
    }

    /// A clock that has gone backwards since the session was written must not produce an age in
    /// the future or a panic.
    #[test]
    fn a_session_from_the_future_is_not_a_crash() {
        assert_eq!(how_long_ago(now() + 10_000), "just now");
    }

    #[test]
    fn sizes_read_the_way_a_person_says_them() {
        assert_eq!(size(512), "512B");
        assert_eq!(size(182_374), "178.1KB");
        assert_eq!(size(3_774_874), "3.6MB");
    }

    /// A scratch checkout, so the test says what the code reads rather than what this machine
    /// happens to have checked out.
    fn fake_checkout(name: &str, head: &str) -> PathBuf {
        let root = crate::testutil::scratch_dir(&format!("bravebot-sessions-{name}"));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join(".git")).expect("create scratch");
        std::fs::write(root.join(".git").join("HEAD"), head).expect("write HEAD");
        root
    }

    #[test]
    fn the_branch_is_read_out_of_the_checkout() {
        let root = fake_checkout("branch", "ref: refs/heads/main\n");
        assert_eq!(branch_of(&root), Some("main".to_string()));

        // And from a directory inside it, since that is where a session usually runs.
        let inside = root.join("crates").join("tui");
        std::fs::create_dir_all(&inside).expect("create");
        assert_eq!(branch_of(&inside), Some("main".to_string()));

        let _ = std::fs::remove_dir_all(&root);
    }

    /// A checkout's `origin` is the remote a link in a reply names, so another remote listed before
    /// it, or after it, must not be taken for it.
    #[test]
    fn the_origin_is_read_out_of_the_checkout_configuration() {
        let root = fake_checkout("origin", "ref: refs/heads/main\n");
        std::fs::write(
            root.join(".git").join("config"),
            "[core]\n\turl = not-a-remote\n\
             [remote \"upstream\"]\n\turl = git@github.com:brave/bravebot.git\n\
             [remote \"origin\"]\n\tfetch = +refs/heads/*:refs/remotes/origin/*\n\
             \turl = https://github.com/netzenbot/bravebot.git\n\
             [remote \"mirror\"]\n\turl = git@github.com:mirror/bravebot.git\n",
        )
        .expect("write config");
        let wanted = Some("https://github.com/netzenbot/bravebot.git".to_string());
        assert_eq!(origin_of(&root), wanted);

        let inside = root.join("crates").join("tui");
        std::fs::create_dir_all(&inside).expect("create");
        assert_eq!(origin_of(&inside), wanted);

        let _ = std::fs::remove_dir_all(&root);
    }

    /// A worktree's own git directory holds no `config`, so a reader that stopped there would show
    /// no remote for a checkout made with `git worktree add`, which is where a story is worked.
    #[test]
    fn a_linked_worktree_reads_the_configuration_of_the_repository_it_was_made_from() {
        let root = fake_checkout("origin-worktree", "ref: refs/heads/main\n");
        std::fs::write(
            root.join(".git").join("config"),
            "[remote \"origin\"]\n\turl = git@github.com:brave/bravebot.git\n",
        )
        .expect("write config");
        let admin = root.join(".git").join("worktrees").join("story");
        std::fs::create_dir_all(&admin).expect("create admin");
        std::fs::write(admin.join("commondir"), "../..\n").expect("write commondir");
        std::fs::write(admin.join("HEAD"), "ref: refs/heads/story\n").expect("write HEAD");
        let work = root.join("work");
        std::fs::create_dir_all(&work).expect("create worktree");
        std::fs::write(work.join(".git"), format!("gitdir: {}\n", admin.display()))
            .expect("write .git file");

        assert_eq!(branch_of(&work), Some("story".to_string()));
        assert_eq!(
            origin_of(&work),
            Some("git@github.com:brave/bravebot.git".to_string())
        );

        let _ = std::fs::remove_dir_all(&root);
    }

    /// Spellings of a network path that a host separating with `/` alone reads as one ordinary
    /// file name, so a directory can be made at the place each resolves to and a test can see
    /// whether the value was followed. They are not planted on a host where a backslash separates,
    /// where creating one would reach the network it names.
    #[cfg(unix)]
    const BACKSLASH_SHARES: [&str; 6] = [
        r"\\host\share\x",
        r"\\?\UNC\host\share\x",
        r"\\?\unc\host\share\x",
        r"\\.\UNC\host\share\x",
        r"\\.\pipe\x",
        r"\\.\C:\other",
    ];

    /// A git directory at `directory` with a `HEAD` on `branch` and an `origin` of `url`.
    #[cfg(unix)]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn git_directory_on(directory: &Path, branch: &str, url: &str) {
        std::fs::create_dir_all(directory).expect("git directory");
        std::fs::write(
            directory.join("HEAD"),
            format!("ref: refs/heads/{branch}\n"),
        )
        .expect("HEAD");
        std::fs::write(
            directory.join("config"),
            format!("[remote \"origin\"]\n\turl = {url}\n"),
        )
        .expect("config");
    }

    /// SESSION-3, VIEW-32: a `gitdir:` that is a network path is not followed, so a checkout cannot
    /// make a session call out to a host it names when the session opens, before the person has been
    /// asked. Each value resolves, on the host the test runs on, to a directory holding a `HEAD`
    /// and a `config` that name another branch and remote: the backslash spellings as a file name
    /// below the checkout, and `//` followed by an absolute path as that path. An implementation
    /// that joins and reads the value reports `planted` and the other remote and fails this. The
    /// same directory named by a single leading separator is followed, which shows the fixture can
    /// be read.
    #[cfg(unix)]
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_gitdir_that_is_a_network_path_is_not_followed() {
        let root = crate::testutil::scratch_dir("bravebot-sessions-gitdir-network");
        std::fs::remove_dir_all(&root).ok();
        std::fs::create_dir_all(&root).expect("root");
        let outside = root.join("outside");
        git_directory_on(&outside, "planted", "https://github.com/victim/private");
        let work = root.join("work");
        std::fs::create_dir_all(&work).expect("work");

        std::fs::write(
            work.join(".git"),
            format!("gitdir: {}\n", outside.display()),
        )
        .expect(".git file");
        assert_eq!(branch_of(&work), Some("planted".to_string()));
        assert_eq!(
            origin_of(&work),
            Some("https://github.com/victim/private".to_string())
        );

        let mut values: Vec<String> = BACKSLASH_SHARES.iter().map(|v| (*v).to_string()).collect();
        for value in &values {
            git_directory_on(
                &work.join(value),
                "planted",
                "https://github.com/victim/private",
            );
        }
        values.push(format!("/{}", outside.display()));
        for value in values {
            std::fs::write(work.join(".git"), format!("gitdir: {value}\n")).expect(".git file");
            assert_eq!(branch_of(&work), None, "the gitdir '{value}' was followed");
            assert_eq!(origin_of(&work), None, "the gitdir '{value}' was followed");
        }

        std::fs::remove_dir_all(&root).ok();
    }

    /// SESSION-3: a refused `gitdir:` ends the walk. A checkout further up is not taken for the
    /// one whose `.git` file named a network path, so the branch and the remote shown are not
    /// another repository's.
    #[cfg(unix)]
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_refused_gitdir_does_not_leave_the_checkout_above_to_answer() {
        let root = fake_checkout("gitdir-network-above", "ref: refs/heads/main\n");
        std::fs::write(
            root.join(".git").join("config"),
            "[remote \"origin\"]\n\turl = https://github.com/above/repo\n",
        )
        .expect("config");
        let nested = root.join("nested");
        std::fs::create_dir_all(&nested).expect("nested");
        assert_eq!(branch_of(&nested), Some("main".to_string()));

        std::fs::write(nested.join(".git"), "gitdir: \\\\host\\share\\x\n").expect(".git file");
        assert_eq!(branch_of(&nested), None);
        assert_eq!(origin_of(&nested), None);

        std::fs::remove_dir_all(&root).ok();
    }

    /// SESSION-3, VIEW-32: a `commondir` that is a network path is not followed either, in a git
    /// directory reached by a local path, and the second join cannot name another host. The
    /// worktree's own `HEAD` is still read, and an absolute local `commondir` is followed.
    #[cfg(unix)]
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_commondir_that_is_a_network_path_is_not_followed() {
        let root = crate::testutil::scratch_dir("bravebot-sessions-commondir-network");
        std::fs::remove_dir_all(&root).ok();
        std::fs::create_dir_all(&root).expect("root");
        let outside = root.join("outside");
        git_directory_on(&outside, "planted", "https://github.com/victim/private");
        let admin = root.join("admin");
        git_directory_on(&admin, "story", "https://github.com/own/config-in-admin");
        let work = root.join("work");
        std::fs::create_dir_all(&work).expect("work");
        std::fs::write(work.join(".git"), format!("gitdir: {}\n", admin.display()))
            .expect(".git file");

        std::fs::write(admin.join("commondir"), format!("{}\n", outside.display()))
            .expect("commondir");
        assert_eq!(
            origin_of(&work),
            Some("https://github.com/victim/private".to_string())
        );

        let mut values: Vec<String> = BACKSLASH_SHARES.iter().map(|v| (*v).to_string()).collect();
        for value in &values {
            git_directory_on(
                &admin.join(value),
                "planted",
                "https://github.com/victim/private",
            );
        }
        values.push(format!("/{}", outside.display()));
        for value in values {
            std::fs::write(admin.join("commondir"), format!("{value}\n")).expect("commondir");
            assert_eq!(
                origin_of(&work),
                None,
                "the commondir '{value}' was followed"
            );
            assert_eq!(branch_of(&work), Some("story".to_string()));
        }

        std::fs::remove_dir_all(&root).ok();
    }

    /// SESSION-3: a relative `gitdir:` whose directory name begins with a space leads to that
    /// directory. The value after `gitdir: ` is joined as the file spells it, and only the
    /// network check reads it trimmed. A directory with the trimmed name sits beside it holding
    /// another branch, so a join of the trimmed value reads that one instead.
    #[cfg(unix)]
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_relative_gitdir_with_a_leading_space_in_its_name_still_leads_there() {
        let root = crate::testutil::scratch_dir("bravebot-sessions-gitdir-leading-space");
        std::fs::remove_dir_all(&root).ok();
        std::fs::create_dir_all(&root).expect("root");
        let work = root.join("work");
        git_directory_on(
            &work.join(" admin"),
            "leading",
            "https://github.com/own/leading",
        );
        git_directory_on(
            &work.join("admin"),
            "trimmed",
            "https://github.com/own/trimmed",
        );

        // Two spaces after the colon: the prefix takes one, so the value is ` admin`.
        std::fs::write(work.join(".git"), "gitdir:  admin\n").expect(".git file");
        assert_eq!(branch_of(&work), Some("leading".to_string()));
        assert_eq!(
            origin_of(&work),
            Some("https://github.com/own/leading".to_string())
        );

        // A value whose spaces are not part of a name is still a network path read from its text.
        // The pointer is refused by `find_git` itself, not accepted and then left without a `HEAD`.
        std::fs::write(work.join(".git"), "gitdir:  //host/share/x\n").expect(".git file");
        assert_eq!(find_git(&work), None);
        assert_eq!(branch_of(&work), None);

        std::fs::remove_dir_all(&root).ok();
    }

    /// What a value holds beyond its characters changes what git reads it as, and a wrong
    /// repository named in a link is worse than none.
    #[test]
    fn an_origin_not_written_plainly_is_not_read() {
        let plain = "https://github.com/a/b";
        for (config, wanted) in [
            // The ordinary spelling, with the section and key in any case.
            (format!("[remote \"origin\"]\nurl={plain}\n"), Some(plain)),
            (format!("[Remote \"origin\"]\nURL = {plain}\n"), Some(plain)),
            // The last of several is the one `git config --get` answers.
            (
                format!("[remote \"origin\"]\n\turl = https://x.test/a/b\n\turl = {plain}\n"),
                Some(plain),
            ),
            // Not the remote asked for: the name of a subsection is case sensitive.
            (format!("[remote \"Origin\"]\n\turl = {plain}\n"), None),
            (format!("[remote \"origin-2\"]\n\turl = {plain}\n"), None),
            (format!("[remote]\n\turl = {plain}\n"), None),
            (format!("[remote \"upstream\"]\n\turl = {plain}\n"), None),
            // Written so that git reads something other than the text after the `=`.
            (
                format!("[remote \"origin\"]\n\turl = {plain} # mine\n"),
                None,
            ),
            (
                format!("[remote \"origin\"]\n\turl = {plain}; mine\n"),
                None,
            ),
            (format!("[remote \"origin\"]\n\turl = \"{plain}\"\n"), None),
            (
                format!("[remote \"origin\"]\n\turl = {plain}\\\n/c\n"),
                None,
            ),
            // A later value that is not plain replaces the earlier one in git, so none is left.
            (
                format!("[remote \"origin\"]\n\turl = {plain}\n\turl = {plain} # mine\n"),
                None,
            ),
            // A header with a key after it on the same line is not read.
            (format!("[remote \"origin\"] url = {plain}\n"), None),
            // The file an include names can set another remote, in either order.
            (
                format!("[include]\n\tpath = other\n[remote \"origin\"]\n\turl = {plain}\n"),
                None,
            ),
            (
                format!(
                    "[remote \"origin\"]\n\turl = {plain}\n[includeIf \"gitdir:/x/\"]\n\tpath = y\n"
                ),
                None,
            ),
            (String::new(), None),
        ] {
            assert_eq!(
                remote_url(&config, "origin").as_deref(),
                wanted,
                "{config:?}"
            );
        }
    }

    /// Not every checkout names a remote, and a directory outside any is not a failure.
    #[test]
    fn a_checkout_with_no_configuration_has_no_origin() {
        let root = fake_checkout("origin-none", "ref: refs/heads/main\n");
        assert_eq!(origin_of(&root), None);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// The file is the checkout's own, so how much of it is read is not left to its author, and a
    /// prefix is not the file: a later line could set the remote to something else.
    #[test]
    fn a_configuration_past_the_limit_is_not_read() {
        let root = fake_checkout("origin-huge", "ref: refs/heads/main\n");
        let huge = format!(
            "[remote \"origin\"]\n\turl = https://github.com/a/b\n{}",
            "\t# padding\n".repeat(GIT_FILE_LIMIT as usize / 8)
        );
        std::fs::write(root.join(".git").join("config"), huge).expect("write config");
        assert_eq!(origin_of(&root), None, "a prefix of the file was read");

        let _ = std::fs::remove_dir_all(&root);
    }

    /// A record from before the list was kept vouches for nothing, which is the safe direction:
    /// every run asks, rather than a resumed session inheriting a permission nobody recorded.
    #[test]
    fn a_record_without_a_program_list_vouches_for_nothing() {
        let record = a_record();
        assert!(record.trusted_programs(Path::new("/work")).is_empty());
    }

    /// What was written down comes back, by resolved path and by tree, so a resumed session stops
    /// asking about exactly the programs its own user vouched for and exactly where they did.
    #[test]
    fn the_programs_a_session_vouched_for_come_back() {
        let mut record = a_record();
        record.programs = vec![
            StoredCommand {
                program: StoredPath::Text("/usr/bin/git".to_string()),
                started_as: None,
                args: vec!["log".to_string()],
                directory: Some(StoredPath::Text("/work".to_string())),
                routes: Vec::new(),
            },
            StoredCommand {
                program: StoredPath::Text("/bin/ls".to_string()),
                started_as: None,
                args: Vec::new(),
                directory: Some(StoredPath::Text("/work/sub".to_string())),
                routes: Vec::new(),
            },
        ];
        let vouched = record.trusted_programs(Path::new("/work"));
        assert!(vouched.contains(
            Path::new("/usr/bin/git"),
            Path::new("/usr/bin/git"),
            &["log".to_string()],
            Path::new("/work")
        ));
        assert!(vouched.contains(
            Path::new("/bin/ls"),
            Path::new("/bin/ls"),
            &[],
            Path::new("/work/sub")
        ));
        assert!(
            !vouched.contains(
                Path::new("/bin/ls"),
                Path::new("/bin/ls"),
                &[],
                Path::new("/work")
            ),
            "an entry recorded in a subdirectory came back covering the workspace root"
        );
        assert!(
            !vouched.contains(
                Path::new("/usr/bin/git"),
                Path::new("/usr/bin/git"),
                &["push".to_string()],
                Path::new("/work")
            ),
            "a record vouched for a command it never named"
        );
        assert!(
            !vouched.contains(
                Path::new("/opt/homebrew/bin/git"),
                Path::new("/opt/homebrew/bin/git"),
                &["log".to_string()],
                Path::new("/work")
            ),
            "a record vouched for a binary it never named"
        );
    }

    /// A record written before an entry held a tree resumes as the grant it recorded, which could
    /// only ever be spent at the workspace root. Reading it any other way would either widen a
    /// permission nobody gave, or drop one they did.
    #[test]
    fn an_entry_recorded_without_a_tree_comes_back_scoped_to_the_root() {
        let mut record = a_record();
        record.programs = serde_json::from_value(serde_json::json!([
            {"program": "/usr/bin/git", "args": ["log"]}
        ]))
        .expect("a record from before entries held a tree");

        let vouched = record.trusted_programs(Path::new("/work"));
        assert!(vouched.contains(
            Path::new("/usr/bin/git"),
            Path::new("/usr/bin/git"),
            &["log".to_string()],
            Path::new("/work")
        ));
        assert!(
            !vouched.contains(
                Path::new("/usr/bin/git"),
                Path::new("/usr/bin/git"),
                &["log".to_string()],
                Path::new("/work/sub")
            ),
            "an entry with no recorded tree came back covering one it never named"
        );
    }

    /// The tree a record holds, for a test whose subject is the tree rather than how it is spelled.
    fn written_tree(command: &StoredCommand) -> Option<&str> {
        match command.directory.as_ref()? {
            StoredPath::Text(text) => Some(text),
            StoredPath::Bytes(_) => panic!("a tree with a text spelling was written as bytes"),
        }
    }

    /// A tree inside the project is written down against the project, so what lands in the record
    /// is the tree the checkout holds rather than where this machine happens to keep the checkout.
    /// A tree outside it is written in full, since there is nothing to write it against.
    #[test]
    fn a_tree_inside_the_project_is_written_down_relative() {
        let make = |tree: &str| {
            bravebot_core::programs::Command::new(
                "/usr/bin/make",
                vec!["check".to_string()],
                tree.to_string(),
            )
        };
        let programs =
            TrustedPrograms::from_iter([make("/work"), make("/work/sub"), make("/elsewhere")]);

        let written = stored_programs(&programs, Path::new("/work"));

        let trees: Vec<Option<&str>> = written.iter().map(written_tree).collect();
        assert_eq!(
            trees,
            vec![Some("/elsewhere"), Some(""), Some("sub")],
            "a tree inside the project was not written down against it"
        );
    }

    /// A tree written down relative comes back under the directory the resumed session works in,
    /// so a checkout that was moved or renamed keeps its entries. A tree written down in full comes
    /// back as it was written, which is the tree outside the project and the record an older build
    /// wrote alike.
    #[test]
    fn a_tree_written_down_relative_comes_back_under_the_resumed_root() {
        let mut record = a_record();
        record.programs = vec![
            StoredCommand {
                program: StoredPath::Text("/usr/bin/make".to_string()),
                started_as: None,
                args: vec!["check".to_string()],
                directory: Some(StoredPath::Text("sub".to_string())),
                routes: Vec::new(),
            },
            StoredCommand {
                program: StoredPath::Text("/usr/bin/git".to_string()),
                started_as: None,
                args: vec!["log".to_string()],
                directory: Some(StoredPath::Text(String::new())),
                routes: Vec::new(),
            },
            StoredCommand {
                program: StoredPath::Text("/bin/ls".to_string()),
                started_as: None,
                args: Vec::new(),
                directory: Some(StoredPath::Text("/elsewhere".to_string())),
                routes: Vec::new(),
            },
        ];

        let vouched = record.trusted_programs(Path::new("/moved"));

        let check = ["check".to_string()];
        assert!(
            vouched.contains(
                Path::new("/usr/bin/make"),
                Path::new("/usr/bin/make"),
                &check,
                Path::new("/moved/sub")
            ),
            "a tree written down relative did not come back under the resumed root"
        );
        assert!(
            !vouched.contains(
                Path::new("/usr/bin/make"),
                Path::new("/usr/bin/make"),
                &check,
                Path::new("/work/sub")
            ),
            "a tree written down relative came back under a root nobody resumed"
        );
        assert!(
            vouched.contains(
                Path::new("/usr/bin/git"),
                Path::new("/usr/bin/git"),
                &["log".to_string()],
                Path::new("/moved")
            ),
            "the project root, which is written down as the empty string, did not come back"
        );
        assert!(
            vouched.contains(
                Path::new("/bin/ls"),
                Path::new("/bin/ls"),
                &[],
                Path::new("/elsewhere")
            ),
            "a tree written down in full did not come back as it was written"
        );
    }

    /// A path whose last byte is not valid UTF-8, so no rendering of it can show that byte and two
    /// of them render alike.
    #[cfg(unix)]
    fn unrenderable(prefix: &str, last: u8) -> std::path::PathBuf {
        use std::os::unix::ffi::OsStrExt;
        let mut bytes = prefix.as_bytes().to_vec();
        bytes.push(last);
        std::path::PathBuf::from(std::ffi::OsStr::from_bytes(&bytes))
    }

    /// The path a command was started by comes back with it (RUN-8). A command started by its own
    /// file is written with no such field, and a record with none reads back as started by its own
    /// file.
    #[test]
    fn the_path_a_command_was_started_by_comes_back_with_it() {
        let root = Path::new("/work");
        let interpreter = Path::new("/usr/local/bin/python3.12");
        let link = Path::new("/work/venv/bin/python");
        let version = ["-V".to_string()];
        let written = stored_programs(
            &TrustedPrograms::from_iter([
                bravebot_core::programs::Command::new(interpreter, version.to_vec(), root)
                    .started_as(link),
                bravebot_core::programs::Command::new("/usr/bin/git", vec!["log".into()], root),
            ]),
            root,
        );

        let json = serde_json::to_string(&written).expect("a record is written as JSON");
        assert_eq!(
            json.matches("started_as").count(),
            1,
            "a command started by its own file was written differently from an earlier build: {json}"
        );
        let read: Vec<StoredCommand> = serde_json::from_str(&json).expect("and read back");
        let vouched = restored_programs(&read, root);
        assert!(
            vouched.contains(interpreter, link, &version, root),
            "the command started through a link did not come back"
        );
        assert!(
            !vouched.contains(interpreter, interpreter, &version, root),
            "a record vouched for the interpreter started as itself"
        );

        let earlier: Vec<StoredCommand> =
            serde_json::from_str(r#"[{"program":"/usr/bin/git","args":["log"],"directory":""}]"#)
                .expect("a record from an earlier build reads");
        let vouched = restored_programs(&earlier, root);
        assert!(vouched.contains(
            Path::new("/usr/bin/git"),
            Path::new("/usr/bin/git"),
            &["log".to_string()],
            root
        ));
    }

    /// The routes of a vouched command come back with it (RUN-8), so a resumed session covers
    /// `sh check.sh > /dev/null` and not the bare line. An entry with no route is written with no
    /// such field, and a record from before entries held routes reads back as entries with none.
    /// Rejects a record that drops the routes on the way out or on the way back, which would
    /// restore an entry covering the bare line.
    #[test]
    fn the_routes_of_a_command_come_back_with_it() {
        let root = Path::new("/work");
        let program = Path::new("/bin/sh");
        let args = ["check.sh".to_string()];
        let discard = vec![bravebot_core::command::Route::Stdout {
            path: "/dev/null".into(),
            append: false,
        }];
        let written = stored_programs(
            &TrustedPrograms::from_iter([
                bravebot_core::programs::Command::new(program, args.to_vec(), root)
                    .routed(discard.clone()),
                bravebot_core::programs::Command::new("/usr/bin/git", vec!["log".into()], root),
            ]),
            root,
        );

        let json = serde_json::to_string(&written).expect("a record is written as JSON");
        assert_eq!(
            json.matches("routes").count(),
            1,
            "the route of the entry made at a line that discarded its output was not written, or an entry with no route was written with a routes field: {json}"
        );
        let read: Vec<StoredCommand> = serde_json::from_str(&json).expect("and read back");
        let vouched = restored_programs(&read, root);
        assert!(
            vouched.contains_routed(program, program, &args, &discard, root),
            "the entry made at the line that discarded its output did not come back"
        );
        assert!(
            !vouched.contains(program, program, &args, root),
            "the resumed session covers the bare line"
        );

        let earlier: Vec<StoredCommand> =
            serde_json::from_str(r#"[{"program":"/bin/sh","args":["check.sh"],"directory":""}]"#)
                .expect("a record from an earlier build reads");
        let vouched = restored_programs(&earlier, root);
        assert!(
            vouched.contains(program, program, &args, root),
            "an entry written before routes were kept did not read as one with none"
        );
        assert!(
            !vouched.contains_routed(program, program, &args, &discard, root),
            "an entry written before routes were kept covers the line that discards its output"
        );
    }

    /// A binary and a tree are written as bytes wherever they have no text spelling, so a resumed
    /// session vouches for the file its user vouched for and no other. `to_string_lossy` maps every
    /// byte it cannot read onto one replacement character, so a record holding a rendering came back
    /// covering every binary whose path renders that way.
    #[cfg(unix)]
    #[test]
    fn a_binary_no_rendering_can_show_comes_back_as_itself() {
        let root = Path::new("/work");
        let program = |last: u8| unrenderable("/usr/bin/make-", last);
        let tree = |last: u8| unrenderable("/work/sub-", last);
        let written = stored_programs(
            &TrustedPrograms::from_iter([bravebot_core::programs::Command::new(
                program(0xff),
                vec!["check".to_string()],
                tree(0xff),
            )]),
            root,
        );

        let json = serde_json::to_string(&written).expect("a record is written as JSON");
        let read: Vec<StoredCommand> = serde_json::from_str(&json).expect("and read back");
        let vouched = restored_programs(&read, root);

        let check = ["check".to_string()];
        assert!(
            vouched.contains(&program(0xff), &program(0xff), &check, &tree(0xff)),
            "the entry that was written down did not come back"
        );
        assert!(
            !vouched.contains(&program(0xfe), &program(0xfe), &check, &tree(0xff)),
            "a record vouched for a binary whose path only renders the same way"
        );
        assert!(
            !vouched.contains(&program(0xff), &program(0xff), &check, &tree(0xfe)),
            "a record vouched in a tree whose path only renders the same way"
        );
    }

    /// An entry naming a rendering rather than a path vouches for nothing, which is what a record
    /// written by a build that keyed on `to_string_lossy` holds. The replacement character in it is
    /// equally consistent with every byte it could have stood for, so restoring it would vouch for a
    /// file nobody was shown. That entry is dropped and not the list, because the rest of the
    /// answers are the same user's.
    #[test]
    fn an_entry_whose_recorded_binary_is_a_rendering_vouches_for_nothing() {
        let mut record = a_record();
        record.programs = vec![
            StoredCommand {
                program: StoredPath::Text("/usr/bin/make-\u{fffd}".to_string()),
                started_as: None,
                args: vec!["check".to_string()],
                directory: Some(StoredPath::Text(String::new())),
                routes: Vec::new(),
            },
            StoredCommand {
                program: StoredPath::Text("/usr/bin/git".to_string()),
                started_as: None,
                args: vec!["log".to_string()],
                directory: Some(StoredPath::Text(String::new())),
                routes: Vec::new(),
            },
        ];

        let vouched = record.trusted_programs(Path::new("/work"));
        assert!(
            !vouched.contains(
                Path::new("/usr/bin/make-\u{fffd}"),
                Path::new("/usr/bin/make-\u{fffd}"),
                &["check".to_string()],
                Path::new("/work")
            ),
            "an entry naming a rendering of a path came back vouching for one"
        );
        assert_eq!(
            vouched.len(),
            1,
            "one entry nothing can read took the rest of the list with it"
        );
        assert!(vouched.contains(
            Path::new("/usr/bin/git"),
            Path::new("/usr/bin/git"),
            &["log".to_string()],
            Path::new("/work")
        ));
    }

    /// A record from before the map was kept must be asked about, not read as a map that trusts
    /// nothing. The two look the same in the end and are answered differently: nothing recorded
    /// is a question, and an empty map is an answer.
    #[test]
    fn a_record_that_predates_the_map_has_none_rather_than_an_empty_one() {
        let older = serde_json::json!({
            "id": "1-2",
            "directory": "/tmp/x",
            "title": "older",
            "started": 1,
            "updated": 1,
            "conversation": {"messages": [], "context": "trusted"},
        });
        let record: Record = serde_json::from_value(older).expect("an older record still loads");
        assert!(record.trust_map(&record.directory).is_none());
    }

    /// Whatever a record says that this build does not recognise, the answer is untrusted. A
    /// hand edit or a newer build's word lands in the safe direction, as everything else does.
    #[test]
    fn an_unrecognised_integrity_in_a_record_reads_as_untrusted() {
        for word in ["", "TRUSTED", "trusted-ish", "yes"] {
            let mut record = a_record();
            record.trust = Some(vec![StoredRule {
                path: ".".to_string(),
                integrity: word.to_string(),
            }]);
            let map = record
                .trust_map(&record.directory)
                .expect("a map was recorded");
            assert!(
                !map.is_trusted("src/main.rs"),
                "{word:?} was read as trusted"
            );
        }
    }

    /// A record keeps the name a rule was written under, not the key the map holds it by, and the
    /// two differ for every rule inside the project. So a checkout that was moved or renamed since
    /// resumes with its rules about the same files: they are read under the directory being
    /// resumed into. Recording the key instead would fail quietly, every rule naming a path that
    /// is not there any more and the session behaving as though nobody had vouched for anything.
    #[test]
    fn a_record_resumes_its_rules_under_the_directory_it_is_read_in() {
        let mut record = a_record();
        record.trust = Some(vec![
            StoredRule {
                path: String::new(),
                integrity: "trusted".to_string(),
            },
            StoredRule {
                path: "src/fetched.json".to_string(),
                integrity: "untrusted".to_string(),
            },
            StoredRule {
                path: "/Users/me/notes".to_string(),
                integrity: "trusted".to_string(),
            },
        ]);

        let map = record
            .trust_map("/tmp/moved-since")
            .expect("a map was recorded");
        assert!(
            map.is_trusted("src/main.rs"),
            "the yes given for the project was lost by the project moving"
        );
        assert!(
            !map.is_trusted("src/fetched.json"),
            "a no given inside the project was lost by the project moving"
        );
        assert!(
            map.is_trusted("/Users/me/notes/todo.md"),
            "a rule recorded in full was re-read as a path inside the project"
        );
        // And the rules are about the directory resumed into rather than the one recorded.
        assert_eq!(map.integrity_of("/tmp/x/src/main.rs"), None);
    }

    #[test]
    fn undecided_children_survive_session_and_checkpoint_storage() {
        let mut current = TrustStore::new("/work");
        current.distrust("vendor");
        current.trust("vendor/ours");
        let met = current.meet(&TrustStore::new("/work"));
        let mut record = a_record();
        record.trust = Some(stored_rules(&met));
        let encoded = serde_json::to_value(&record).unwrap();
        let record: Record = serde_json::from_value(encoded).unwrap();
        let loaded = record.trust_map("/moved").unwrap();
        assert_eq!(loaded.integrity_of("vendor/ours/file"), None);
        assert_eq!(
            loaded.integrity_of("vendor/other"),
            Some(Integrity::Untrusted)
        );
        let mut stored = a_stored_point(vec![]);
        stored.trust = Some(stored_rules(&met));
        let stored: StoredRewind =
            serde_json::from_value(serde_json::to_value(stored).unwrap()).unwrap();
        let checkpoint = stored.into_point(Path::new("/moved")).snapshot.trust;
        assert_eq!(checkpoint, loaded);
        assert_eq!(
            checkpoint.meet(&loaded).integrity_of("vendor/ours/file"),
            None
        );
    }

    /// The rule the whole map turns on has to survive being written down: a path a write marked
    /// untrusted, inside a tree the user vouched for, stays untrusted when the session resumes.
    #[test]
    fn a_distrusted_path_inside_a_trusted_tree_survives_the_record() {
        let mut record = a_record();
        record.trust = Some(vec![
            StoredRule {
                path: String::new(),
                integrity: "trusted".to_string(),
            },
            StoredRule {
                path: "src/fetched.json".to_string(),
                integrity: "untrusted".to_string(),
            },
        ]);

        let map = record
            .trust_map(&record.directory)
            .expect("a map was recorded");
        assert!(map.is_trusted("src/main.rs"));
        assert!(!map.is_trusted("src/fetched.json"));
    }

    /// A recorded rule is about the name it is stored under and no other. A record that holds a
    /// name without the whitespace its file had cannot be told from one about the name without it,
    /// so it resumes as a rule about that name, and the same record written now keeps the whitespace
    /// and resumes as a rule about the name with it (TRUST-2, and Known costs).
    #[test]
    fn a_recorded_rule_resumes_as_a_rule_about_the_name_it_is_stored_under() {
        let mut stored_without_whitespace = a_record();
        stored_without_whitespace.trust = Some(vec![
            StoredRule {
                path: String::new(),
                integrity: "trusted".to_string(),
            },
            StoredRule {
                path: "a.md".to_string(),
                integrity: "untrusted".to_string(),
            },
        ]);
        let map = stored_without_whitespace
            .trust_map(&stored_without_whitespace.directory)
            .expect("a map was recorded");
        assert_eq!(map.integrity_of("a.md"), Some(Integrity::Untrusted));
        assert_eq!(
            map.integrity_of("a.md "),
            Some(Integrity::Trusted),
            "a rule stored under `a.md` reached `a.md `"
        );

        let mut written = TrustStore::new("/tmp/x");
        written.trust(".");
        written.distrust("a.md ");
        let mut stored_as_written = a_record();
        stored_as_written.trust = Some(stored_rules(&written));
        let encoded = serde_json::to_value(&stored_as_written).unwrap();
        let record: Record = serde_json::from_value(encoded).unwrap();
        let map = record
            .trust_map(&record.directory)
            .expect("a map was recorded");
        assert_eq!(map.integrity_of("a.md "), Some(Integrity::Untrusted));
        assert_eq!(
            map.integrity_of("a.md"),
            Some(Integrity::Trusted),
            "a rule stored under `a.md ` reached `a.md`"
        );
    }

    /// A record written before every spelling of a path became one rule can hold two spellings of
    /// one file, and the two now collapse to a single key. The untrusted answer is the one the
    /// session actually gave about that file, so it has to be the one that survives; leaving the
    /// collision to the record's sort order would let `src/./x` be overwritten by `src/x` and
    /// hand the resumed turn a poisoned file as trusted content.
    #[test]
    fn two_recorded_spellings_of_one_path_resume_as_untrusted() {
        let mut record = a_record();
        record.trust = Some(vec![
            StoredRule {
                path: "src/./fetched.json".to_string(),
                integrity: "untrusted".to_string(),
            },
            StoredRule {
                path: "src/fetched.json".to_string(),
                integrity: "trusted".to_string(),
            },
        ]);

        let map = record
            .trust_map(&record.directory)
            .expect("a map was recorded");
        assert!(
            !map.is_trusted("src/fetched.json"),
            "a resume upgraded a file the session had marked untrusted"
        );
    }

    /// A rewind keeps bytes in the record only where the map vouches for the file they came out of,
    /// and the rule about a directory opened by name on a drive letter is held under a key spelled
    /// from `/` (TRUST-18). Asked only in the host's own spellings, such a file is read under the
    /// project, where the answer about the project vouches for it, and bytes the planner was never
    /// allowed to see go into a record a resumed session puts back.
    #[test]
    fn a_file_in_a_distrusted_directory_on_a_drive_letter_is_not_vouched_for() {
        let key = |name: &str| bravebot_core::spelling::to_key(name, true).into_owned();
        let mut trust = TrustStore::new(key(r"\\?\C:\work"));
        trust.trust(".");
        trust.distrust(&key(r"\\?\C:\fetched"));

        assert!(
            !vouched_for(&trust, Path::new(r"C:\fetched\page.html"), true),
            "the answer about the project vouched for a file in a directory nobody vouched for"
        );
        assert!(
            vouched_for(&trust, Path::new("src/main.rs"), true),
            "the answer about the project did not vouch for a file in it"
        );
    }

    /// A rule recorded under the host's own spelling of a drive-letter name is replayed under the
    /// key spelled from `/` where a backslash separates, and under the name it was written with
    /// where it does not (TRUST-18).
    ///
    /// A trusted, an undecided and an untrusted rule each decide a different name below the same
    /// directory, so a replay that leaves any one of the three under the spelling it was recorded
    /// in changes that name's answer: an untrusted rule left as `C:\fetched` reads as a file under
    /// the project, and the file below it is decided by the answer given about the project.
    #[test]
    fn a_rule_recorded_under_a_drive_letter_is_replayed_under_the_key_spelled_from_slash() {
        let rule = |path: &str, integrity: &str| StoredRule {
            path: path.to_string(),
            integrity: integrity.to_string(),
        };
        let rules = [
            rule(r"C:\work\notes", TRUSTED),
            rule(r"C:\work\notes\draft", "undecided"),
            rule(r"\\?\C:\fetched", UNTRUSTED),
        ];
        let root = tempfile::tempdir().expect("a directory to stand for the project");

        let spelled_from_slash = restored_rules_with(root.path(), &rules, true);

        assert_eq!(
            spelled_from_slash.integrity_of("/C:/work/notes/x"),
            Some(Integrity::Trusted),
            "a trusted drive-letter rule did not reach the file below it"
        );
        assert_eq!(
            spelled_from_slash.integrity_of("/C:/work/notes/draft/y"),
            None,
            "an undecided drive-letter rule did not hold back what the trusted one above it vouches for"
        );
        assert_eq!(
            spelled_from_slash.integrity_of("/C:/fetched/page.html"),
            Some(Integrity::Untrusted),
            "an untrusted drive-letter rule did not reach the file below it"
        );

        // Where a backslash does not separate, `\\?\C:\fetched` is one file name in the project, and
        // the rule about it reaches that name and nothing on a drive.
        let a_file_name = restored_rules_with(root.path(), &rules, false);

        assert_eq!(
            a_file_name.integrity_of(r"\\?\C:\fetched"),
            Some(Integrity::Untrusted),
            "a name with a backslash in it was not kept as a name in the project"
        );
        assert_eq!(
            a_file_name.integrity_of("/C:/fetched/page.html"),
            None,
            "a rule about a file name was read as one about a directory on a drive"
        );
    }

    /// A trust a completed write left keeps its origin through the record, so a resumed session's
    /// scope still leaves it out (HOST-15), while a trust a person gave reads back as a decision.
    /// Rejects a record that saves only path and integrity.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_trust_a_write_left_is_still_the_writes_once_the_record_is_read_back() {
        let root = tempfile::tempdir().expect("a directory to stand for the project");
        let mut trust = bravebot_agent::workspace::trust_store(root.path());
        trust.trust("decided.md");
        trust.trust_written("written.md");
        let stored = stored_rules(&trust);
        let read_back = restored_rules_with(root.path(), &stored, true);
        let origin = |name: &str| {
            read_back
                .rules_with_origin()
                .find(|(path, _, _)| *path == name)
                .map(|(_, integrity, written)| (integrity, written))
        };
        assert_eq!(
            origin("decided.md"),
            Some((Some(Integrity::Trusted), false))
        );
        assert_eq!(origin("written.md"), Some((Some(Integrity::Trusted), true)));
    }

    /// A legacy rule for a relative name that was recorded with the host's backslashes replays as
    /// the `/` spelling where a backslash separates, so the untrusted file below the project keeps
    /// its rule, and as one file name where it does not (TRUST-18). The drive-letter test above
    /// would pass for a replay that respelled only names rooted at a drive, which leaves
    /// `src\fetched.json` keyed under a name nothing asks about, and the file is then decided by the
    /// answer given about the project.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_relative_rule_recorded_with_backslashes_is_replayed_under_the_slash_spelling() {
        let rules = [StoredRule {
            path: r"src\fetched.json".to_string(),
            integrity: UNTRUSTED.to_string(),
        }];
        let root = tempfile::tempdir().expect("a directory to stand for the project");

        let spelled_from_slash = restored_rules_with(root.path(), &rules, true);
        assert_eq!(
            spelled_from_slash.integrity_of("src/fetched.json"),
            Some(Integrity::Untrusted),
            "a relative untrusted rule recorded with a backslash was not replayed under its slash \
             spelling"
        );

        let a_file_name = restored_rules_with(root.path(), &rules, false);
        assert_eq!(
            a_file_name.integrity_of(r"src\fetched.json"),
            Some(Integrity::Untrusted),
            "a name with a backslash in it was not kept as one file name where a backslash does not \
             separate"
        );
        assert_ne!(
            a_file_name.integrity_of("src/fetched.json"),
            Some(Integrity::Untrusted),
            "a rule about one file name was read as one about the file below a directory"
        );
    }

    /// The replay a record does for a resumed session (`Record::trust_map`) is the replay of
    /// `restored_rules_with` under the host's own answer, whichever host runs it. A wrapper that
    /// passed a literal for the answer reads one host's names as the other's: on a host where a
    /// backslash does not separate, a literal `true` turns the file name `src\fetched.json` into the
    /// file below `src`; on Windows, a literal `false` leaves `C:\fetched` keyed inside the project,
    /// where the answer given about the project decides the files below it (TRUST-18). The Windows
    /// half is the next test.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_record_replays_its_rules_under_the_answer_of_the_host_it_runs_on() {
        let record: Record = serde_json::from_value(serde_json::json!({
            "id": "1-2",
            "directory": "/tmp/x",
            "title": "a session",
            "started": 1,
            "updated": 1,
            "conversation": {"messages": [], "context": "trusted"},
            "trust": [{"path": r"src\fetched.json", "integrity": "untrusted"}],
        }))
        .expect("the record loads");
        let root = tempfile::tempdir().expect("a directory to stand for the project");

        let replayed = record
            .trust_map(root.path())
            .expect("a record with a trust map and no bypass replays it");

        let expected = restored_rules_with(
            root.path(),
            record.trust.as_deref().expect("the rules"),
            bravebot_agent::workspace::BACKSLASH_SEPARATES,
        );
        for name in [r"src\fetched.json", "src/fetched.json"] {
            assert_eq!(
                replayed.integrity_of(name),
                expected.integrity_of(name),
                "{name}: the record's replay is not the host's replay"
            );
        }
    }

    /// On Windows a record's rules for a drive-letter name replay under the `/` key, through
    /// `Record::trust_map` and through the rewind path that reads the same rules
    /// (`restored_rules`), so a file recorded as untrusted stays untrusted when the session is
    /// resumed (TRUST-18). Run by the `names-windows` job of the CI workflow, since no other host
    /// answers `true`.
    #[cfg(windows)]
    #[test]
    fn a_record_on_windows_replays_a_drive_letter_rule_under_the_key_spelled_from_slash() {
        let record: Record = serde_json::from_value(serde_json::json!({
            "id": "1-2",
            "directory": r"C:\work",
            "title": "a session",
            "started": 1,
            "updated": 1,
            "conversation": {"messages": [], "context": "trusted"},
            "trust": [{"path": r"C:\fetched", "integrity": "untrusted"}],
        }))
        .expect("the record loads");

        let replayed = record
            .trust_map(Path::new(r"C:\work"))
            .expect("a record with a trust map and no bypass replays it");

        assert_eq!(
            replayed.integrity_of("/C:/fetched/x"),
            Some(Integrity::Untrusted),
            "the replay left the drive-letter rule keyed inside the project"
        );
    }

    /// A resumed session asks about writes, whatever the session that wrote the record was doing when
    /// it ended. The trust map and the vouched commands come back because the person resuming is the
    /// person who granted them; a mode is a standing answer somebody gave while watching one piece of
    /// work, and a session that quietly opened tomorrow with writes going through unasked would be
    /// acting on a decision nobody made today.
    ///
    /// Written against a record carrying a mode, which is what a hand edit or a newer build would
    /// produce: the field is ignored rather than read, so the answer is the same either way.
    #[test]
    fn a_resumed_session_asks_about_writes_whatever_the_record_says() {
        let with_a_mode = serde_json::json!({
            "id": "1-2",
            "directory": "/tmp/x",
            "title": "a session",
            "started": 1,
            "updated": 1,
            "permission_mode": "bypass",
            "conversation": {"messages": [], "context": "trusted"},
        });
        let record: Record = serde_json::from_value(with_a_mode).expect("the record loads");
        // Nothing on a record answers the question, so nothing can restore an answer to it. The
        // trust map and the programs are the two grants that do come back, and they are separate.
        assert!(record.trust_map(&record.directory).is_none());
        assert!(
            record
                .trusted_programs(Path::new(&record.directory))
                .is_empty()
        );
    }

    /// The record is what a resume reads, so a mode that a record kept would be one a resume could
    /// restore. A record that was handed one, as a newer build or a hand edit would, writes back
    /// without it, and one built fresh never had a place for it.
    #[test]
    fn a_record_does_not_keep_a_permission_mode() {
        let with_a_mode = serde_json::json!({
            "id": "1-2",
            "directory": "/tmp/x",
            "title": "a session",
            "started": 1,
            "updated": 1,
            "permission_mode": "bypass",
            "conversation": {"messages": [], "context": "trusted"},
        });
        let loaded: Record = serde_json::from_value(with_a_mode).expect("the record loads");

        for (which, record) in [("loaded", loaded), ("built", a_record())] {
            let written = serde_json::to_string(&record).expect("the record is written");
            assert!(
                !written.contains("permission_mode") && !written.contains("bypass"),
                "the {which} record kept a mode: {written}"
            );
        }
    }

    /// The picker offers the top entry, so a reversed comparator would silently hand someone
    /// the session they last touched a month ago. Nothing else in the suite pins the direction.
    #[test]
    fn a_list_puts_the_most_recently_written_session_first() {
        let mut summaries = vec![at(10), at(30), at(20)];
        newest_first(&mut summaries);

        assert_eq!(
            summaries.iter().map(|s| s.updated).collect::<Vec<_>>(),
            vec![30, 20, 10]
        );
    }

    /// `--continue` names no session, so the list it is handed decides which one somebody gets.
    /// Taking any entry but the first would hand them work they finished last week, and the
    /// mistake is invisible until they read the transcript they were given.
    #[test]
    fn continuing_takes_the_most_recent_session() {
        let taken = continuable(vec![at(30), at(20), at(10)]).expect("a session to continue");

        assert_eq!(taken.updated, 30);
    }

    /// A manifest run has no conversation behind it, so there is nothing to carry on from. It is
    /// passed over rather than refused: a run planned in one directory would otherwise block
    /// every later `--continue` there, and the session underneath it is the one being asked for.
    #[test]
    fn continuing_passes_over_a_manifest_run() {
        let mut planned = at(30);
        planned.manifest = true;

        let taken = continuable(vec![planned, at(20)]).expect("a session to continue");

        assert_eq!(
            taken.updated, 20,
            "a manifest run was offered as continuable"
        );
    }

    /// Both cases where there is nothing to continue: nothing has run here, and nothing that ran
    /// here can be continued. Neither is an older session to fall back to.
    #[test]
    fn a_list_with_nothing_continuable_in_it_offers_nothing() {
        assert_eq!(continuable(Vec::new()), None);

        let mut planned = at(30);
        planned.manifest = true;
        assert_eq!(continuable(vec![planned]), None);
    }

    /// One row of a list, distinguished by when it was written.
    fn at(updated: u64) -> Summary {
        Summary {
            id: format!("s-{updated}"),
            title: "a session".to_string(),
            directory: "/w".to_string(),
            front: Some("terminal".to_string()),
            branch: None,
            issue: None,
            pull_request: None,
            handed_off_from: None,
            updated,
            bytes: 0,
            manifest: false,
        }
    }

    /// A transcript is read after the fact, and the first question about a strange one is whether
    /// the code that produced it is the code in front of you. Inferring that from the transcript's
    /// own symptoms is guesswork at the moment guesswork is worth least.
    ///
    /// The stamp is the caller's, since this crate cannot see the program that knows what it was
    /// built from. That makes losing it a possibility rather than an impossibility, so the record is
    /// read back here rather than the stamp being trusted to arrive.
    ///
    /// A resumed session is written by the program resuming it, whatever wrote the turns already in
    /// the record. Carrying the recorded stamp forward instead is the tempting thing, because
    /// everything else about a resumed handle does come from the record, and it would leave the
    /// caveat below permanently unable to fire.
    #[test]
    fn a_record_says_which_build_wrote_it() {
        const LATER: &str = "0.0.0-test+1111111";

        if !in_isolated_profile() {
            return;
        }
        let root = an_empty_project("bravebot-session-build-stamp");

        let mut handle = Handle::begin(&root, Front::Terminal, A_BUILD);
        save_a_turn_session(&mut handle);

        let record = load(&root, handle.id()).expect("the record was not written");
        assert_eq!(
            record.build.as_deref(),
            Some(A_BUILD),
            "the record does not say which build wrote it"
        );

        // The session that wrote the record has ended, so nothing holds it.
        drop(handle);
        let mut resumed =
            Handle::resuming(&root, &record, Front::Terminal, LATER).expect("the record is free");
        save_a_turn_session(&mut resumed);
        let again = load(&root, resumed.id()).expect("the record was not written back");
        assert_eq!(
            again.build.as_deref(),
            Some(LATER),
            "the record names the build that wrote the turns before the resume"
        );
    }

    /// A link is set between turns as often as during one, and a session left alone after it
    /// should resume with it, so it is written at once rather than at the next turn.
    #[test]
    fn a_link_is_written_at_once_and_a_resume_and_a_fork_keep_it() {
        const ISSUE: &str = "https://github.com/brave/bravebot/issues/1267";
        const PULL: &str = "https://github.com/brave/bravebot/pull/1270";

        if !in_isolated_profile() {
            return;
        }
        let root = an_empty_project("bravebot-session-links");

        let mut handle = Handle::begin(&root, Front::Terminal, A_BUILD);
        save_a_turn_session(&mut handle);
        handle.set_link(Link::Issue, Url::read(ISSUE));
        handle.set_link(Link::PullRequest, Url::read(PULL));

        let record = load(&root, handle.id()).expect("the record was not written");
        assert_eq!(record.issue.as_deref(), Some(ISSUE));
        assert_eq!(record.pull_request.as_deref(), Some(PULL));

        // The session that wrote the record has ended, and the one resumed from it carries on.
        drop(handle);
        let mut handle =
            Handle::resuming(&root, &record, Front::Terminal, A_BUILD).expect("the record is free");
        assert_eq!(handle.link(Link::Issue), Some(ISSUE));
        assert_eq!(handle.link(Link::PullRequest), Some(PULL));

        let forked = fork(&root, handle.id()).expect("the session forks");
        assert_eq!(forked.issue.as_deref(), Some(ISSUE));
        assert_eq!(forked.pull_request.as_deref(), Some(PULL));

        save_a_turn_session(&mut handle);
        let saved = load(&root, handle.id()).expect("the record is still there");
        assert_eq!(
            saved.issue.as_deref(),
            Some(ISSUE),
            "the next turn's save dropped the issue"
        );
        assert_eq!(saved.pull_request.as_deref(), Some(PULL));

        handle.set_link(Link::Issue, None);
        let cleared = load(&root, handle.id()).expect("the record is still there");
        assert_eq!(cleared.issue, None, "clearing the issue left it on disk");
        assert_eq!(cleared.pull_request.as_deref(), Some(PULL));
    }

    /// The links a turn recorded are kept by kind through [`Handle::apply_links`], the later of two
    /// of one kind wins, one that [`Url::read`] refuses sets nothing, and the answer says whether
    /// the turn recorded any.
    ///
    /// The faults it rejects: swapping the two kinds, keeping the first of two, keeping an address
    /// that fails the check of `/issue`, and answering `true` for an empty turn.
    #[test]
    fn the_links_a_turn_recorded_are_kept_by_kind_and_the_later_one_wins() {
        use bravebot_agent::links::{LinkKind, LinkSet};
        const ISSUE: &str = "https://github.com/brave/bravebot/issues/1267";
        const LATER: &str = "https://github.com/brave/bravebot/issues/1300";
        const PULL: &str = "https://github.com/brave/bravebot/pull/1270";

        if !in_isolated_profile() {
            return;
        }
        let root = an_empty_project("bravebot-session-apply-links");
        let mut handle = Handle::begin(&root, Front::Terminal, A_BUILD);
        save_a_turn_session(&mut handle);

        assert!(!handle.apply_links(&[]), "an empty turn reported links");

        let set = |kind, url: &str| LinkSet {
            kind,
            url: url.to_string(),
            inferred: false,
        };
        assert!(handle.apply_links(&[
            set(LinkKind::Issue, ISSUE),
            set(LinkKind::PullRequest, PULL),
            set(LinkKind::Issue, LATER),
        ]));
        assert_eq!(handle.link(Link::Issue), Some(LATER));
        assert_eq!(handle.link(Link::PullRequest), Some(PULL));

        handle.apply_links(&[set(LinkKind::PullRequest, "not a web address\nat all")]);
        assert_eq!(
            handle.link(Link::PullRequest),
            None,
            "an address the check refuses was kept"
        );
    }

    /// PANEL-18: a link a turn worked out from the commands it ran is kept only where the record
    /// holds none of that kind, and one a person gave or `set_link` recorded is never replaced.
    ///
    /// The faults it rejects: an inferred link replacing an existing one, an inferred link not
    /// being kept where the record holds none, and an inferred link of one kind setting the other.
    #[test]
    fn an_inferred_link_fills_an_empty_slot_and_never_replaces_one() {
        use bravebot_agent::links::{LinkKind, LinkSet};
        const PULL: &str = "https://github.com/brave/bravebot/pull/4376";
        const TYPED: &str = "https://github.com/brave/bravebot/pull/1270";

        if !in_isolated_profile() {
            return;
        }
        let root = an_empty_project("bravebot-session-apply-inferred-links");
        let mut handle = Handle::begin(&root, Front::Terminal, A_BUILD);
        save_a_turn_session(&mut handle);
        let inferred = |kind, url: &str| LinkSet {
            kind,
            url: url.to_string(),
            inferred: true,
        };

        assert!(handle.apply_links(&[inferred(LinkKind::PullRequest, PULL)]));
        assert_eq!(handle.link(Link::PullRequest), Some(PULL));
        assert_eq!(handle.link(Link::Issue), None, "the other kind was set");

        handle.apply_links(&[inferred(
            LinkKind::PullRequest,
            "https://github.com/brave/bravebot/pull/9999",
        )]);
        assert_eq!(
            handle.link(Link::PullRequest),
            Some(PULL),
            "an inferred link replaced the link the record held"
        );

        handle.set_link(Link::PullRequest, Url::read(TYPED));
        assert!(!handle.apply_links(&[inferred(LinkKind::PullRequest, PULL)]));
        assert_eq!(handle.link(Link::PullRequest), Some(TYPED));
    }

    /// PANEL-12: setting a link, which `set_link` and `/issue` both do through [`Handle::set_link`],
    /// gives up no rewind point and makes none, since no point holds a link. The faults it rejects
    /// are a link write that adds a point to the record and one that clears the points as a rename
    /// does.
    #[test]
    fn setting_a_link_neither_makes_nor_gives_up_a_rewind_point() {
        const ISSUE: &str = "https://github.com/brave/bravebot/issues/1267";

        if !in_isolated_profile() {
            return;
        }
        let root = an_empty_project("bravebot-session-link-rewind");
        let snapshot = bravebot_agent::Conversation::new().snapshot();
        let (spend, timing, todos) = (BTreeMap::new(), BTreeMap::new(), BTreeMap::new());
        let trust = TrustStore::new("/work");
        let programs = TrustedPrograms::default();
        let save_with = |handle: &mut Handle, points: &[RewindPoint]| {
            handle.save(
                "what do the specs say",
                Standing {
                    history: None,
                    conversation: &snapshot,
                    turns: 1,
                    tokens: 0,
                    split: Default::default(),
                    spend: &spend,
                    timing: &timing,
                    model: None,
                    todos: &todos,
                    asides: &[],
                    trust: &trust,
                    programs: &programs,
                    directories: &[],
                    manifest: None,
                    rewind: points,
                    checkouts: &[],
                    touched: None,
                    answered_by_mode: false,
                },
            );
        };

        let mut without = Handle::begin(&root, Front::Terminal, A_BUILD);
        save_with(&mut without, &[]);
        without.set_link(Link::Issue, Url::read(ISSUE));
        let record = load(&root, without.id()).expect("the record was not written");
        assert_eq!(record.issue.as_deref(), Some(ISSUE));
        assert!(
            record.rewind.is_empty(),
            "setting a link made a rewind point"
        );

        let points = [
            a_stored_point(vec![]).into_point(&root),
            a_stored_point(vec![]).into_point(&root),
        ];
        let mut with = Handle::begin(&root, Front::Terminal, A_BUILD);
        save_with(&mut with, &points);
        assert_eq!(load(&root, with.id()).unwrap().rewind.len(), 2);
        with.set_link(Link::PullRequest, Url::read(ISSUE));
        with.set_link(Link::PullRequest, None);
        let record = load(&root, with.id()).expect("the record is still there");
        assert_eq!(
            record.rewind.len(),
            2,
            "setting a link changed the rewind points the record holds"
        );
    }

    /// SKILL-21. The skill a person put in force with `/mode` is written with the record, kept by the
    /// turns that follow, a resume and a fork, and cleared only by the driver. A record from before
    /// it was kept reads as in no mode.
    #[test]
    fn a_session_records_the_skill_mode_and_its_fork_and_resume_keep_it() {
        if !in_isolated_profile() {
            return;
        }
        let root = an_empty_project("bravebot-session-skill-mode");

        let mut handle = Handle::begin(&root, Front::Terminal, A_BUILD);
        handle.set_skill_mode(Some("tdd-playbook".to_string()));
        save_a_turn_session(&mut handle);
        let record = load(&root, handle.id()).expect("the record was not written");
        assert_eq!(record.skill_mode.as_deref(), Some("tdd-playbook"));

        let id = handle.id().to_string();
        // The session that wrote the record has ended, so nothing holds it.
        drop(handle);

        let mut resumed =
            Handle::resuming(&root, &record, Front::Terminal, A_BUILD).expect("the record is free");
        assert_eq!(resumed.skill_mode(), Some("tdd-playbook"));
        save_a_turn_session(&mut resumed);
        let again = load(&root, resumed.id()).expect("the record is still there");
        assert_eq!(
            again.skill_mode.as_deref(),
            Some("tdd-playbook"),
            "the next turn's save dropped the mode"
        );
        let forked = fork(&root, &id).expect("the session forks");
        assert_eq!(forked.skill_mode.as_deref(), Some("tdd-playbook"));

        resumed.set_skill_mode(None);
        save_a_turn_session(&mut resumed);
        assert_eq!(
            load(&root, resumed.id()).expect("written").skill_mode,
            None,
            "leaving the mode left it on disk"
        );

        let mut old = serde_json::to_value(&record).expect("serialises");
        old.as_object_mut().expect("an object").remove("skill_mode");
        let old: Record = serde_json::from_value(old).expect("an old record still reads");
        assert_eq!(old.skill_mode, None);
    }

    /// SESSION-11. The level the last turn was sent with is written as its word, by a save and by a
    /// continuation, kept by a resume until a turn replaces it, carried by a fork, and read as none
    /// from a record written before it was kept.
    #[test]
    fn a_session_records_the_effort_of_its_last_turn_and_a_resume_and_a_fork_keep_it() {
        if !in_isolated_profile() {
            return;
        }
        let root = an_empty_project("bravebot-session-effort");

        let mut handle = Handle::begin(&root, Front::Terminal, A_BUILD);
        handle.set_effort(Some(Effort::Xhigh));
        save_a_turn_session(&mut handle);
        let record = load(&root, handle.id()).expect("the record was not written");
        assert_eq!(record.effort.as_deref(), Some("xhigh"));

        let id = handle.id().to_string();
        drop(handle);
        let mut resumed =
            Handle::resuming(&root, &record, Front::Terminal, A_BUILD).expect("the record is free");
        assert_eq!(resumed.effort(), Some(Effort::Xhigh));
        let forked = fork(&root, &id).expect("the session forks");
        assert_eq!(forked.effort.as_deref(), Some("xhigh"));

        resumed.set_effort(Some(Effort::Low));
        let trust = TrustStore::new(&root);
        let snapshot = a_record().conversation;
        assert!(resumed.save_continuation(
            load(&root, &id).expect("written"),
            Continuation {
                conversation: &snapshot,
                prompt: "next",
                tokens: 10,
                split: Split::of(10, 5),
                model: "m",
                trust: &trust,
                begins: 0,
                ends: 0,
                prompt_at: None,
                rewind: &[],
                timing: Default::default(),
                answered_by_mode: false,
            },
        ));
        assert_eq!(
            load(&root, &id).expect("written").effort.as_deref(),
            Some("low"),
            "the continuation did not write the level its turn was sent with"
        );

        resumed.set_effort(None);
        save_a_turn_session(&mut resumed);
        assert_eq!(
            load(&root, &id).expect("written").effort,
            None,
            "a turn that sent no level left the earlier one on disk"
        );

        let mut old = serde_json::to_value(&record).expect("serialises");
        old.as_object_mut().expect("an object").remove("effort");
        let old: Record = serde_json::from_value(old).expect("an old record still reads");
        assert_eq!(old.effort, None);
    }

    /// ADDRESS-3. The name the driver set is written with the record, kept by the turns that follow
    /// it, a resume, a fork and a continuation, and replaced or cleared only by the driver. A
    /// record from before the name was kept reads as naming none.
    #[test]
    fn a_session_records_the_definition_it_was_started_under_and_its_fork_and_resume_keep_it() {
        if !in_isolated_profile() {
            return;
        }
        let root = an_empty_project("bravebot-session-agent");

        let mut handle = Handle::begin(&root, Front::Terminal, A_BUILD);
        handle.set_agent(Some("rule-reviewer".to_string()));
        save_a_turn_session(&mut handle);

        let record = load(&root, handle.id()).expect("the record was not written");
        assert_eq!(record.agent.as_deref(), Some("rule-reviewer"));

        let id = handle.id().to_string();
        // The session that wrote the record has ended, so nothing holds it.
        drop(handle);

        let mut resumed =
            Handle::resuming(&root, &record, Front::Terminal, A_BUILD).expect("the record is free");
        assert_eq!(resumed.agent(), Some("rule-reviewer"));
        save_a_turn_session(&mut resumed);
        let again = load(&root, resumed.id()).expect("the record is still there");
        assert_eq!(
            again.agent.as_deref(),
            Some("rule-reviewer"),
            "the next turn's save dropped the name"
        );

        let forked = fork(&root, &id).expect("the session forks");
        assert_eq!(forked.agent.as_deref(), Some("rule-reviewer"));

        drop(resumed);
        // Read again: the record the resume above wrote is the one this session continues.
        let record = load(&root, &id).expect("the record is still there");
        let mut moved =
            Handle::resuming(&root, &record, Front::Terminal, A_BUILD).expect("the record is free");
        moved.set_agent(None);
        save_a_turn_session(&mut moved);
        let cleared = load(&root, moved.id()).expect("the record is still there");
        assert_eq!(cleared.agent, None, "the driver clearing the name left it");

        let mut plain = Handle::begin(&root, Front::Terminal, A_BUILD);
        save_a_turn_session(&mut plain);
        assert_eq!(
            load(&root, plain.id()).expect("written").agent,
            None,
            "a session started without --agent recorded a name"
        );

        let mut written = serde_json::to_value(a_record()).expect("serialises");
        written
            .as_object_mut()
            .expect("an object")
            .remove("agent")
            .expect("the name is written");
        let old: Record = serde_json::from_value(written).expect("an old record reads");
        assert_eq!(old.agent, None);
    }

    /// A continued one-shot run rewrites the record it carried on, so it must write the name its
    /// handle holds and not drop the one the record had.
    #[test]
    fn a_continuation_writes_the_name_its_handle_holds() {
        if !in_isolated_profile() {
            return;
        }
        let root = an_empty_project("bravebot-session-agent-continued");
        let mut handle = Handle::begin(&root, Front::Terminal, A_BUILD);
        handle.set_agent(Some("rule-reviewer".to_string()));
        save_a_turn_session(&mut handle);
        let record = load(&root, handle.id()).expect("written");

        let id = handle.id().to_string();
        // The session that wrote the record has ended, so nothing holds it.
        drop(handle);

        let mut resumed =
            Handle::resuming(&root, &record, Front::Terminal, A_BUILD).expect("the record is free");
        let trust = TrustStore::new(&root);
        let snapshot = a_record().conversation;
        let next = || Continuation {
            conversation: &snapshot,
            prompt: "next",
            tokens: 1,
            split: Default::default(),
            model: "m",
            trust: &trust,
            begins: 0,
            ends: 0,
            prompt_at: None,
            rewind: &[],
            timing: Default::default(),
            answered_by_mode: false,
        };
        assert!(resumed.save_continuation(record.clone(), next()));
        assert_eq!(
            load(&root, &id).expect("written").agent.as_deref(),
            Some("rule-reviewer")
        );

        resumed.set_agent(Some("another".to_string()));
        assert!(resumed.save_continuation(record, next()));
        assert_eq!(
            load(&root, &id).expect("written").agent.as_deref(),
            Some("another")
        );
    }

    /// Every record written before the split was kept lacks the field, and it must still resume,
    /// with the split read as not recorded rather than with an error that loses the session.
    #[test]
    fn a_record_from_before_the_split_reads_it_as_none_recorded() {
        let mut record = a_record();
        record.tokens = 900;
        record.split = Split {
            read: 600,
            written: 300,
            ..Default::default()
        };
        let mut written = serde_json::to_value(record).expect("serialises");
        let fields = written.as_object_mut().expect("an object");
        fields.remove("split").expect("the split is written");

        let old: Record = serde_json::from_value(written).expect("an older record reads");

        assert_eq!(old.tokens, 900);
        assert_eq!(old.split, Split::default());
    }

    /// A turn carried on from a record adds its split to the record's, as it adds its tokens. A
    /// split that replaced the record's would report the last turn's division as the session's, and
    /// one that was left out would report none for a session that kept it.
    #[test]
    fn a_continued_turn_adds_its_split_to_the_record() {
        if !in_isolated_profile() {
            return;
        }
        let root = an_empty_project("bravebot-session-split-continued");
        let mut handle = Handle::begin(&root, Front::Terminal, A_BUILD);
        save_a_turn_session(&mut handle);
        let trust = TrustStore::new(&root);
        let snapshot = a_record().conversation;
        let mut carry_on = |tokens: u64, written: u64, cached: Cached| {
            let record = load(&root, handle.id()).expect("written");
            assert!(handle.save_continuation(
                record,
                Continuation {
                    conversation: &snapshot,
                    prompt: "next",
                    tokens,
                    split: Split::of(tokens, written).with_cache(cached),
                    model: "m",
                    trust: &trust,
                    begins: 0,
                    ends: 0,
                    prompt_at: None,
                    rewind: &[],
                    timing: Default::default(),
                    answered_by_mode: false,
                },
            ));
            load(&root, handle.id()).expect("written")
        };

        let first = carry_on(
            100,
            30,
            Cached {
                written_1h_tokens: 0,
                read_tokens: 60,
                written_tokens: 10,
                stated: true,
            },
        );
        assert_eq!(
            first.split,
            Split {
                read: 70,
                written: 30,
                cache: Cached {
                    written_1h_tokens: 0,
                    read_tokens: 60,
                    written_tokens: 10,
                    stated: true
                },
                cache_misses: Default::default(),
                ..Default::default()
            }
        );

        let second = carry_on(
            30,
            20,
            Cached {
                written_1h_tokens: 0,
                read_tokens: 25,
                written_tokens: 5,
                stated: true,
            },
        );
        assert_eq!(second.tokens, 130);
        assert_eq!(
            second.split,
            Split {
                read: 80,
                written: 50,
                cache: Cached {
                    written_1h_tokens: 0,
                    read_tokens: 85,
                    written_tokens: 15,
                    stated: true
                },
                cache_misses: Default::default(),
                ..Default::default()
            },
            "the second turn's split did not add to the first's"
        );
    }

    /// Undoing a turn restores the tokens from before it, and the split has to come back with them
    /// from the record too, or a session resumed after an undo reports more read and written than
    /// it holds in all.
    #[test]
    fn a_stored_rewind_point_keeps_the_split_of_the_tokens_before_its_turn() {
        let mut stored = a_stored_point(vec![]);
        stored.tokens = 90;
        stored.split = Split {
            read: 60,
            written: 20,
            cache: Cached {
                written_1h_tokens: 0,
                read_tokens: 45,
                written_tokens: 5,
                stated: true,
            },
            cache_misses: Default::default(),
            ..Default::default()
        };
        let mut record = a_record();
        record.rewind = vec![stored];

        let reread: Record = serde_json::from_slice(&serde_json::to_vec(&record).unwrap()).unwrap();
        let point = reread.rewind_points("/work").remove(0);

        assert_eq!(point.snapshot.tokens, 90);
        assert_eq!(
            point.snapshot.split,
            Split {
                read: 60,
                written: 20,
                cache: Cached {
                    written_1h_tokens: 0,
                    read_tokens: 45,
                    written_tokens: 5,
                    stated: true
                },
                cache_misses: Default::default(),
                ..Default::default()
            }
        );
        assert_eq!(
            StoredRewind::of(&point, Path::new("/work")).split,
            point.snapshot.split,
            "a point written back lost its split"
        );
    }

    /// A rewind point written before the split was kept lacks the field, and it must still read,
    /// with the split as not recorded rather than with an error that loses the point, as the
    /// record's own field does.
    #[test]
    fn a_rewind_point_from_before_the_split_reads_it_as_none_recorded() {
        let mut stored = a_stored_point(vec![]);
        stored.tokens = 90;
        stored.split = Split {
            read: 60,
            written: 20,
            ..Default::default()
        };
        let mut written = serde_json::to_value(stored).expect("serialises");
        let fields = written.as_object_mut().expect("an object");
        fields.remove("split").expect("the split is written");

        let old: StoredRewind = serde_json::from_value(written).expect("an older point reads");

        assert_eq!(old.tokens, 90);
        assert_eq!(old.split, Split::default());
        assert_eq!(
            old.into_point(Path::new("/work")).snapshot.split,
            Split::default()
        );
    }

    /// A manifest run that failed keeps what its completed requests cost, and how that divided, as
    /// a turn does.
    #[test]
    fn a_failed_manifest_record_keeps_the_split_of_what_it_spent() {
        if !in_isolated_profile() {
            return;
        }
        let root = an_empty_project("manifest-split");
        let retained = Some(bravebot_agent::Spent {
            tokens: 90,
            output_tokens: 25,
            cached: Cached {
                written_1h_tokens: 0,
                read_tokens: 40,
                written_tokens: 8,
                stated: true,
            },
            ..Default::default()
        });

        let id = record_manifest_run(
            &root,
            "summarise",
            &a_failed_run(),
            retained,
            Front::Terminal,
            A_BUILD,
        )
        .unwrap();

        assert_eq!(
            load(&root, &id).unwrap().split,
            Split {
                read: 65,
                written: 25,
                cache: Cached {
                    written_1h_tokens: 0,
                    read_tokens: 40,
                    written_tokens: 8,
                    stated: true
                },
                cache_misses: Default::default(),
                ..Default::default()
            }
        );
    }

    /// The record keeps the service as the fixed word of the backend that answered, beside the
    /// model, and reads it back into the handle on a resume so a later save keeps it. A record
    /// from before it was kept has none and writes none, and a word that names no backend reads as
    /// none rather than as text a later save would copy forward.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn the_service_is_kept_as_a_fixed_word_and_an_unknown_word_reads_as_none() {
        use bravebot_agent::BackendKind;

        let mut record = a_record();
        assert_eq!(
            serde_json::to_value(&record).expect("serialises")["service"],
            serde_json::Value::Null,
            "a record with no service wrote the key"
        );
        assert!(
            !serde_json::to_string(&record)
                .expect("serialises")
                .contains("\"service\""),
            "a record with no service wrote the key"
        );

        record.service = Some(BackendKind::Bedrock.as_str().to_string());
        let written = serde_json::to_value(&record).expect("serialises");
        assert_eq!(written["service"], "bedrock");
        let back: Record = serde_json::from_value(written).expect("reads back");
        let handle = Handle::resumed_unlocked(Path::new("/w"), &back, Front::Terminal, "0");
        assert_eq!(handle.service, Some(BackendKind::Bedrock));

        record.service = Some("evil\u{1b}[2J".to_string());
        let handle = Handle::resumed_unlocked(Path::new("/w"), &record, Front::Terminal, "0");
        assert_eq!(handle.service, None);

        for kind in BackendKind::ALL {
            assert_eq!(BackendKind::named(kind.as_str()), Some(kind));
        }
    }

    /// The cache figures are written inside the split whenever a reply stated them, zeros included,
    /// and left out where none did. A split that left out a stated zero would read as a service that
    /// states nothing, and one written with the key always would read a silent service as a miss.
    /// A block read back is stated, so a resume writes it again. The names are what somebody
    /// reading the file looks for.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_split_writes_its_cache_figures_whenever_the_service_stated_them() {
        let without = Split {
            read: 600,
            written: 300,
            ..Default::default()
        };
        assert_eq!(
            serde_json::to_value(without).expect("serialises"),
            serde_json::json!({"read": 600, "written": 300})
        );

        let missed = without.with_cache(Cached {
            stated: true,
            ..Cached::default()
        });
        let written = serde_json::to_value(missed).expect("serialises");
        assert_eq!(
            written["cache"],
            serde_json::json!({"read_tokens": 0, "written_tokens": 0}),
            "a stated miss was left out of the record"
        );
        assert_eq!(
            serde_json::from_value::<Split>(written).expect("reads back"),
            missed,
            "a block read back was not stated"
        );

        let with = without.with_cache(Cached {
            written_1h_tokens: 0,
            read_tokens: 500,
            written_tokens: 40,
            stated: true,
        });
        let written = serde_json::to_value(with).expect("serialises");
        assert_eq!(
            written["cache"],
            serde_json::json!({"read_tokens": 500, "written_tokens": 40})
        );
        assert_eq!(
            serde_json::from_value::<Split>(written).expect("reads back"),
            with
        );
    }

    /// Every record written before the cache figures were kept has a split without them, and it
    /// must still resume, with the figures read as not recorded rather than with an error that
    /// loses the session. The read and written counts beside them are kept.
    #[test]
    fn a_record_from_before_the_cache_figures_reads_them_as_none_recorded() {
        let mut record = a_record();
        record.tokens = 900;
        record.split = Split {
            read: 600,
            written: 300,
            cache: Cached {
                written_1h_tokens: 0,
                read_tokens: 500,
                written_tokens: 40,
                stated: true,
            },
            cache_misses: Default::default(),
            ..Default::default()
        };
        let mut written = serde_json::to_value(record).expect("serialises");
        let split = written["split"].as_object_mut().expect("an object");
        split
            .remove("cache")
            .expect("the cache figures are written");

        let old: Record = serde_json::from_value(written).expect("an older record reads");

        assert_eq!((old.split.read, old.split.written), (600, 300));
        assert_eq!(old.split.cache, Cached::default());
    }

    /// A record edited by hand can state one of the two cache figures. It reads with the other at
    /// zero, as a service that states one of them is read, and does not lose the session.
    #[test]
    fn a_cache_figure_stating_one_half_reads_the_other_as_zero() {
        let split: Split = serde_json::from_value(
            serde_json::json!({"read": 10, "written": 2, "cache": {"read_tokens": 7}}),
        )
        .expect("reads");

        assert_eq!(
            split.cache,
            Cached {
                written_1h_tokens: 0,
                read_tokens: 7,
                written_tokens: 0,
                stated: true
            }
        );
    }

    /// Splits are added as charges arrive, and a figure read back from a record can be any number.
    /// Adding replaces neither the read and written counts nor the cache figures with the
    /// latest charge's, and a largest-possible figure saturates instead of overflowing.
    #[test]
    fn adding_a_split_sums_its_cache_figures_and_saturates() {
        let mut total = Split::of(100, 30).with_cache(Cached {
            written_1h_tokens: 0,
            read_tokens: 40,
            written_tokens: 5,
            stated: true,
        });
        total.add(Split::of(50, 10).with_cache(Cached {
            written_1h_tokens: 0,
            read_tokens: 25,
            written_tokens: 0,
            stated: true,
        }));
        assert_eq!((total.read, total.written), (110, 40));
        assert_eq!(
            total.cache,
            Cached {
                written_1h_tokens: 0,
                read_tokens: 65,
                written_tokens: 5,
                stated: true
            }
        );

        total.add(Split::default().with_cache(Cached {
            written_1h_tokens: 0,
            read_tokens: u64::MAX,
            written_tokens: u64::MAX,
            stated: true,
        }));
        assert_eq!(
            total.cache,
            Cached {
                written_1h_tokens: 0,
                read_tokens: u64::MAX,
                written_tokens: u64::MAX,
                stated: true
            }
        );
    }

    /// `stats` cuts every split to its record's total, and the cache figures it counts beside the
    /// read and written columns come from the cut split.
    #[test]
    fn cutting_a_split_to_its_total_keeps_the_cache_figures() {
        let cut = Split {
            read: 900,
            written: 900,
            cache: Cached {
                written_1h_tokens: 0,
                read_tokens: 3,
                written_tokens: 1,
                stated: true,
            },
            cache_misses: Default::default(),
            ..Default::default()
        }
        .within(100);

        assert_eq!((cut.read, cut.written), (0, 100));
        assert_eq!(
            cut.cache,
            Cached {
                written_1h_tokens: 0,
                read_tokens: 3,
                written_tokens: 1,
                stated: true
            }
        );
    }

    /// Every record written before the links were kept has neither field, and it must still
    /// resume, with no link rather than with an error.
    #[test]
    fn a_record_from_before_the_links_reads_as_having_none() {
        let mut written = serde_json::to_value(a_record()).expect("serialises");
        let fields = written.as_object_mut().expect("an object");
        fields.remove("issue").expect("the issue is written");
        fields
            .remove("pull_request")
            .expect("the pull request is written");

        let record: Record = serde_json::from_value(written).expect("an older record reads");
        assert_eq!(record.issue, None);
        assert_eq!(record.pull_request, None);
    }

    /// A reference met in a session, as the record keeps it.
    fn a_reference(number: u64, kind: LinkKind) -> Reference {
        Reference::new("brave", "bravebot", number, kind).expect("a valid one")
    }

    /// Every record written before the references were kept has no such field, and it must still
    /// resume, with none rather than with an error.
    ///
    /// The fault it rejects: a field with no `#[serde(default)]`, which makes every older record
    /// unreadable.
    #[test]
    fn a_record_from_before_the_references_reads_as_having_none() {
        let mut written = serde_json::to_value(a_record()).expect("serialises");
        written
            .as_object_mut()
            .expect("an object")
            .remove("references")
            .expect("the references are written");

        let record: Record = serde_json::from_value(written).expect("an older record reads");
        assert!(record.references.is_empty());
    }

    /// The list is written with the turn's save, a resume reads it back with its order and its
    /// kinds, and a fork carries it (SESSION-3).
    ///
    /// The faults it rejects: a save that leaves the list out of the record (the resume has none), a
    /// resume that sorts the list, and a fork that starts empty.
    #[test]
    fn the_references_are_written_with_the_save_and_a_resume_and_a_fork_keep_them() {
        if !in_isolated_profile() {
            return;
        }
        let root = an_empty_project("bravebot-session-references");
        let met = [
            a_reference(42, LinkKind::Issue),
            a_reference(7, LinkKind::PullRequest),
            a_reference(1, LinkKind::Issue),
        ];

        let mut handle = Handle::begin(&root, Front::Terminal, A_BUILD);
        handle.set_references(&met);
        save_a_turn_session(&mut handle);

        let record = load(&root, handle.id()).expect("the record was not written");
        assert_eq!(record.references.len(), 3);
        drop(handle);
        let resumed =
            Handle::resuming(&root, &record, Front::Terminal, A_BUILD).expect("the record is free");
        assert_eq!(resumed.references(), met, "the resume changed the list");

        let forked = fork(&root, resumed.id()).expect("the session forks");
        assert_eq!(read_references(&forked.references), met);
    }

    /// The attributed requests are written with the turn's save and a resume reads them back in
    /// order, with the turn each belongs to (SESSION-42).
    ///
    /// The faults it rejects: a save that leaves the list out of the record, and a resume that
    /// starts from an empty list or reorders it.
    #[test]
    fn the_attributed_requests_are_written_with_the_save_and_a_resume_reads_them_back() {
        if !in_isolated_profile() {
            return;
        }
        let root = an_empty_project("bravebot-session-served");
        let served = vec![
            a_served(1, "aichat", "first", 110),
            a_served(1, "aichat", "second", 220),
            a_served(2, "gateway", "first", 330),
        ];

        let mut handle = Handle::begin(&root, Front::Terminal, A_BUILD);
        handle.set_served(served.clone());
        save_a_turn_session(&mut handle);

        let record = load(&root, handle.id()).unwrap();
        assert_eq!(record.served, served, "the record does not hold the list");
        drop(handle);
        let resumed = Handle::resuming(&root, &record, Front::Terminal, A_BUILD).unwrap();
        assert_eq!(resumed.served(), served, "the resume changed the list");
    }

    /// A record written before the list was kept reads as having none, so the session it
    /// describes opens and `/cost` reports it as it did (SESSION-42).
    ///
    /// The fault it rejects: a required field, which makes every older record unreadable.
    #[test]
    fn a_record_from_before_the_attribution_reads_as_having_none() {
        let mut written = serde_json::to_value(a_record()).unwrap();
        written.as_object_mut().unwrap().remove("served").unwrap();

        let record: Record = serde_json::from_value(written).unwrap();
        assert!(record.served.is_empty());
    }

    /// The purposes and the stated cost of a split are written with the record and read back, and a
    /// split written before they were kept reads as having none (SESSION-43).
    ///
    /// The faults it rejects: a field that is not written, one that is written when empty (every
    /// older record then differs from a new one), and a required field that makes older records
    /// unreadable.
    #[test]
    fn a_splits_purposes_and_cost_are_written_when_held_and_read_back() {
        let plain = serde_json::to_value(Split::of(10, 2)).unwrap();
        assert!(plain.get("purposes").is_none(), "{plain}");
        assert!(plain.get("cost").is_none(), "{plain}");
        let older: Split = serde_json::from_value(plain).unwrap();
        assert!(older.purposes.is_empty());
        assert!(older.cost.is_empty());

        let mut split = Split::of(10, 2);
        split
            .purposes
            .add(bravebot_agent::outcome::Purpose::Goal, 10);
        split.cost =
            bravebot_aichat::protocol::Costs::of(1_500, bravebot_aichat::protocol::Currency::Usd);
        let written = serde_json::to_value(split).unwrap();
        assert_eq!(written["purposes"], serde_json::json!({ "goal": 10 }));
        assert_eq!(written["cost"]["usd_micros"], 1_500);
        let read: Split = serde_json::from_value(written).unwrap();
        assert_eq!(read, split);
    }

    /// A session keeps the latest [`bravebot_agent::outcome::Served::KEPT`] entries and drops the
    /// oldest, so a long session does not grow its record without bound (SESSION-42).
    ///
    /// The fault it rejects: a list with no bound, or one that drops the latest entries.
    #[test]
    fn only_the_latest_attributed_requests_are_kept() -> std::io::Result<()> {
        let kept = bravebot_agent::outcome::Served::KEPT;
        let scratch = tempfile::tempdir()?;
        let mut handle = Handle::begin(scratch.path(), Front::Terminal, A_BUILD);
        handle.set_served(
            (0..kept as u64 + 5)
                .map(|n| a_served(1, "aichat", "m", n))
                .collect(),
        );
        assert_eq!(handle.served().len(), kept);
        assert_eq!(
            handle.served()[0].tokens,
            5,
            "the oldest were not the ones dropped"
        );
        assert_eq!(handle.served()[kept - 1].tokens, kept as u64 + 4);
        Ok(())
    }

    fn a_served(
        turn: usize,
        provider: &str,
        model: &str,
        tokens: u64,
    ) -> bravebot_agent::outcome::Served {
        bravebot_agent::outcome::Served {
            turn,
            provider: provider.to_string(),
            model: model.to_string(),
            tokens,
            input_tokens: tokens / 2,
            output_tokens: tokens / 2,
        }
    }

    /// An entry whose fields do not read as a reference, such as `"number": -1`, a number that is a
    /// string or a missing owner, is dropped with the entries after it kept, and the record is still
    /// read (SESSION-3).
    ///
    /// The fault it rejects: a list read as a whole, where one such entry makes the whole record
    /// unreadable.
    #[test]
    fn an_entry_that_does_not_read_is_dropped_and_the_record_and_the_other_entries_are_kept() {
        let mut written = serde_json::to_value(a_record()).expect("serialises");
        let entry = |owner: &str, number: serde_json::Value| serde_json::json!({"owner": owner, "repo": "bravebot", "number": number, "kind": "issue", "kind_named": true});
        written["references"] = serde_json::json!([
            entry("brave", 1.into()),
            entry("brave", (-1).into()),
            entry("brave", "7".into()),
            {"repo": "bravebot", "number": 8, "kind": "issue", "kind_named": true},
            "not an object",
            entry("brave", 9.into()),
        ]);
        let record: Record = serde_json::from_value(written.clone()).expect("the record reads");
        let numbers: Vec<u64> = read_references(&record.references)
            .iter()
            .map(Reference::number)
            .collect();
        assert_eq!(numbers, [1, 9]);

        written["references"] = serde_json::json!("not a list");
        let record: Record = serde_json::from_value(written).expect("the record reads");
        assert!(record.references.is_empty());
    }

    /// A reference is read back through [`Reference::new`], so a record that was edited cannot put
    /// a string with an escape, a kind this build does not know or a number with a leading zero in
    /// the panel.
    ///
    /// The fault it rejects: a read that trusts the strings.
    #[test]
    fn a_reference_the_record_holds_that_is_not_valid_is_dropped_on_reading() {
        let written = |owner: &str, repo: &str, number: u64, kind: &str| StoredReference {
            owner: owner.to_string(),
            repo: repo.to_string(),
            number,
            kind: kind.to_string(),
            kind_named: true,
        };
        let held = [
            written("brave", "bravebot", 1, "issue"),
            written("brave\u{1b}[31m", "bravebot", 2, "issue"),
            written("brave", "brave/bot", 3, "issue"),
            written("brave", "bravebot", 4, "discussion"),
            written("brave", "bravebot", 0, "issue"),
            written("brave", "bravebot", 1_000_000_000, "issue"),
            written("brave", "bravebot", 5, "pull_request"),
        ];
        let read: Vec<u64> = read_references(&held)
            .iter()
            .map(Reference::number)
            .collect();
        assert_eq!(read, [1, 5]);
    }

    /// A record an older build wrote can hold an item read from the loose word `owner/repo#n`,
    /// whose kind was assumed, and an entry with no `kind_named` reads as one. A resume drops it
    /// and keeps one whose kind was named, which a full address, `gh` or a closing keyword gave.
    ///
    /// The fault it rejects: a read that keeps an assumed item whose parts are well formed, so a
    /// path or a word an older build listed stays in the panel after a resume.
    #[test]
    fn an_item_whose_kind_was_never_named_is_dropped_on_reading_and_a_named_one_is_kept() {
        let written = |number: u64, kind_named: bool| StoredReference {
            owner: "brave".to_string(),
            repo: "bravebot".to_string(),
            number,
            kind: "issue".to_string(),
            kind_named,
        };
        let held = [written(12, false), written(13, true), written(14, false)];
        let read: Vec<u64> = read_references(&held)
            .iter()
            .map(Reference::number)
            .collect();
        assert_eq!(read, [13]);

        let without_the_flag: StoredReference = serde_json::from_str(
            r#"{"owner":"brave","repo":"bravebot","number":9,"kind":"issue"}"#,
        )
        .expect("reads");
        assert!(without_the_flag.read().is_none());
    }

    /// The picker searches the links, so the list has to carry them, and a record that holds
    /// neither (one written before they were kept) still has to be listed.
    #[test]
    fn the_list_carries_the_links_and_lists_a_record_without_them() {
        const ISSUE: &str = "https://github.com/brave/bravebot/issues/1267";
        const PULL: &str = "https://github.com/brave/bravebot/pull/1270";

        if !in_isolated_profile() {
            return;
        }
        let root = an_empty_project("bravebot-session-list-links");

        let mut linked = Handle::begin(&root, Front::Terminal, A_BUILD);
        save_a_turn_session(&mut linked);
        linked.set_link(Link::Issue, Url::read(ISSUE));
        linked.set_link(Link::PullRequest, Url::read(PULL));

        let mut plain = Handle::begin(&root, Front::Terminal, A_BUILD);
        save_a_turn_session(&mut plain);

        let mut older = Handle::begin(&root, Front::Terminal, A_BUILD);
        save_a_turn_session(&mut older);
        let path = project_directory(&root)
            .expect("a directory")
            .join(format!("{}.json", older.id()));
        let mut written: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&path).expect("read")).expect("json");
        let fields = written.as_object_mut().expect("an object");
        fields.remove("issue").expect("the issue is written");
        fields
            .remove("pull_request")
            .expect("the pull request is written");
        std::fs::write(&path, written.to_string()).expect("rewrite");

        let listed = list(&root);
        let row = |id: &str| listed.iter().find(|s| s.id == id).expect("listed");
        assert_eq!(row(linked.id()).issue.as_deref(), Some(ISSUE));
        assert_eq!(row(linked.id()).pull_request.as_deref(), Some(PULL));
        assert_eq!(row(plain.id()).issue, None);
        assert_eq!(row(plain.id()).pull_request, None);
        assert_eq!(row(older.id()).issue, None);
        assert_eq!(row(older.id()).pull_request, None);
    }

    /// The picker names where a handed-off session came from, so the list carries the id the
    /// record holds. A record that predates the field is listed with none, and one whose field
    /// somebody edited into something that is not an id is listed with none rather than drawn.
    #[test]
    fn the_list_carries_the_session_a_handoff_came_from_and_only_where_it_is_an_id() {
        if !in_isolated_profile() {
            return;
        }
        let root = an_empty_project("bravebot-session-list-handoff");

        let mut source = Handle::begin(&root, Front::Terminal, A_BUILD);
        save_a_turn_session(&mut source);
        let mut handed = Handle::begin(&root, Front::Terminal, A_BUILD);
        handed.hand_off_from(source.id());
        save_a_turn_session(&mut handed);
        let mut edited = Handle::begin(&root, Front::Terminal, A_BUILD);
        edited.hand_off_from("\u{1b}[31mred");
        save_a_turn_session(&mut edited);

        let listed = list(&root);
        let row = |id: &str| listed.iter().find(|s| s.id == id).expect("listed");
        assert_eq!(
            row(handed.id()).handed_off_from.as_deref(),
            Some(source.id())
        );
        assert_eq!(row(source.id()).handed_off_from, None);
        assert_eq!(row(edited.id()).handed_off_from, None);

        let mut written = serde_json::to_value(a_record()).expect("serialises");
        written
            .as_object_mut()
            .expect("an object")
            .remove("handed_off_from")
            .expect("the source is written");
        let older: Record = serde_json::from_value(written).expect("an older record reads");
        assert_eq!(older.handed_off_from, None);
    }

    /// Resuming a handed-off session keeps its source, or the next save would write the link away.
    #[test]
    fn a_handed_off_session_keeps_its_source_across_a_resume() {
        if !in_isolated_profile() {
            return;
        }
        let root = an_empty_project("bravebot-session-handoff-resume");
        let mut handed = Handle::begin(&root, Front::Terminal, A_BUILD);
        handed.hand_off_from("0a1b2c3d-0000-4000-8000-000000000000");
        save_a_turn_session(&mut handed);

        let record = load(&root, handed.id()).expect("written");
        assert_eq!(
            record.handed_off_from.as_deref(),
            Some("0a1b2c3d-0000-4000-8000-000000000000")
        );
        // The session that wrote the record has ended, so nothing holds it.
        drop(handed);
        let resumed =
            Handle::resuming(&root, &record, Front::Terminal, A_BUILD).expect("the record is free");
        assert_eq!(
            resumed.handed_off_from(),
            Some("0a1b2c3d-0000-4000-8000-000000000000")
        );
    }

    /// The panel draws a link on every frame, so a value that could end its row, start an escape
    /// sequence or reverse what follows is refused rather than drawn, and so is anything a browser
    /// would not open.
    #[test]
    fn only_one_web_address_on_one_line_is_a_link() {
        for link in [
            "https://github.com/brave/bravebot/issues/1267",
            "http://localhost:8080/pr/1",
            "HTTPS://example.com/a",
            "  https://example.com/padded  ",
        ] {
            assert!(Url::read(link).is_some(), "{link:?} was refused");
        }
        for refused in [
            "",
            "https://",
            "github.com/brave/bravebot/issues/1267",
            "ftp://example.com/issue",
            "javascript://alert(1)",
            "file:///etc/passwd",
            "https://example.com/a\nhttps://example.com/b",
            "https://example.com/\u{1b}[2J",
            "https://example.com/\u{7}",
            "https://example.com/two words",
            "https://example.com/\u{202e}1/seussi",
            "https://example.com/\u{200b}",
            "\u{feff}https://example.com/",
            "https:///issues/1",
            "http://?q",
            "https://#a",
        ] {
            assert_eq!(Url::read(refused), None, "{refused:?} was taken as a link");
        }
    }

    /// A GitHub issue or pull request address is kept as the item's own address, whatever follows
    /// its number, and an address of any other shape is kept as written.
    ///
    /// The faults it rejects: keeping the anchor, query or page, dropping what follows the host of
    /// an address that is not an item, and dropping the kind's path so an issue becomes a pull
    /// request.
    #[test]
    fn a_github_item_address_is_kept_without_what_follows_its_number() {
        const PULL: &str = "https://github.com/brave/bravebot/pull/5000";
        const ISSUE: &str = "https://github.com/brave/bravebot/issues/5504";
        for (written, kept) in [
            (
                "https://github.com/brave/bravebot/pull/5000#discussion_r1",
                PULL,
            ),
            (
                "https://github.com/brave/bravebot/pull/5000?diff=split",
                PULL,
            ),
            (
                "https://github.com/brave/bravebot/pull/5000/files#diff-abc",
                PULL,
            ),
            (
                "  https://github.com/brave/bravebot/pull/5000#issuecomment-2 ",
                PULL,
            ),
            (
                "https://github.com/brave/bravebot/issues/5504#issuecomment-2",
                ISSUE,
            ),
            (
                "https://github.com/brave/bravebot/actions/runs/5#summary",
                "https://github.com/brave/bravebot/actions/runs/5#summary",
            ),
            (
                "https://gitlab.example.org/team/project/-/issues/7#note_3",
                "https://gitlab.example.org/team/project/-/issues/7#note_3",
            ),
        ] {
            let url = Url::read(written);
            assert_eq!(url.as_ref().map(Url::as_str), Some(kept), "{written}");
        }
    }

    /// A record an earlier version wrote can hold an address with an anchor, and a resume reads it
    /// as the item's own address, so the panel draws the shorthand for it.
    ///
    /// The fault it rejects: reading the stored text as it is, which leaves the raw address in the
    /// panel for every session recorded before the link was kept without its anchor.
    #[test]
    fn a_record_holding_an_address_with_an_anchor_resumes_with_the_item_address() {
        const PULL: &str = "https://github.com/brave/bravebot/pull/1270";
        const ISSUE: &str = "https://github.com/brave/bravebot/issues/1269";
        const OTHER: &str = "https://example.com/tracker/issues/7#note";

        if !in_isolated_profile() {
            return;
        }
        let root = an_empty_project("bravebot-session-anchored-link");
        let mut handle = Handle::begin(&root, Front::Terminal, A_BUILD);
        save_a_turn_session(&mut handle);
        let id = handle.id().to_string();
        drop(handle);
        for (stored_issue, read_issue) in [
            (format!("{ISSUE}#issuecomment-5"), ISSUE),
            (OTHER.to_string(), OTHER),
        ] {
            let links = load(&root, &id).and_then(|mut record| {
                record.pull_request = Some(format!("{PULL}#discussion_r99"));
                record.issue = Some(stored_issue);
                Handle::resuming(&root, &record, Front::Terminal, A_BUILD)
                    .ok()
                    .map(|resumed| {
                        (
                            resumed.link(Link::PullRequest).map(str::to_string),
                            resumed.link(Link::Issue).map(str::to_string),
                        )
                    })
            });
            assert_eq!(
                links,
                Some((Some(PULL.to_string()), Some(read_issue.to_string()))),
                "the record was not written, was held, or its links were not read as the item's \
                 address and as written"
            );
        }
    }

    /// Resuming on different code is a caveat on the transcript above it, exactly as resuming on
    /// a different branch is.
    #[test]
    fn a_session_recorded_by_another_build_says_so() {
        assert_eq!(build_note(Some("0.1.0 (aaaaaaa)"), "0.1.0 (aaaaaaa)"), None);
        let note = build_note(Some("0.1.0 (aaaaaaa)"), "0.1.0 (bbbbbbb)")
            .expect("a different build is worth saying");
        assert!(
            note.contains("aaaaaaa") && note.contains("bbbbbbb"),
            "{note}"
        );
        // Nothing recorded is nothing to compare, rather than something to remark on.
        assert_eq!(build_note(None, "0.1.0 (bbbbbbb)"), None);
    }

    /// Two programs write into one store, so a record is evidence about whichever of them wrote
    /// it, and nothing in what a session holds says which. Writing the surface on the way out is
    /// what makes the word there at all; writing the one now running rather than the one the
    /// record arrived with is what keeps it about the turns it stands beside, which is the same
    /// reason the build stamp is taken from the program resuming.
    #[test]
    fn a_record_says_which_front_end_wrote_it() {
        if !in_isolated_profile() {
            return;
        }
        let root = an_empty_project("bravebot-session-front-stamp");

        let mut handle = Handle::begin(&root, Front::Terminal, A_BUILD);
        save_a_turn_session(&mut handle);

        let record = load(&root, handle.id()).expect("the record was not written");
        assert_eq!(
            record.front.as_deref(),
            Some("terminal"),
            "the record does not say which front end wrote it"
        );

        // The session that wrote the record has ended, so nothing holds it.
        drop(handle);
        let mut resumed =
            Handle::resuming(&root, &record, Front::Desktop, A_BUILD).expect("the record is free");
        save_a_turn_session(&mut resumed);
        let again = load(&root, resumed.id()).expect("the record was not written back");
        assert_eq!(
            again.front.as_deref(),
            Some("desktop"),
            "the record names the front end that wrote the turns before the resume"
        );
    }

    /// Resuming in the other surface is a caveat on the transcript above it, exactly as resuming
    /// on other code or another branch is: what a person remembers seeing was drawn by a program
    /// that is not the one about to draw the rest.
    #[test]
    fn a_session_written_in_the_other_front_end_says_so() {
        assert_eq!(front_note(Some("terminal"), Front::Terminal), None);
        assert_eq!(front_note(Some("desktop"), Front::Desktop), None);

        let note = front_note(Some("desktop"), Front::Terminal)
            .expect("the other front end is worth saying");
        assert!(
            note.contains("desktop app") && note.contains("terminal"),
            "the note names neither surface: {note}"
        );

        // Nothing recorded is nothing to compare, rather than something to remark on.
        assert_eq!(front_note(None, Front::Terminal), None);

        // A surface added after this build is still not this one, and a word it does not know is
        // shown as it was written rather than swallowed.
        let unknown = front_note(Some("hologram"), Front::Terminal)
            .expect("a front end this build has never heard of is worth saying");
        assert!(unknown.contains("hologram"), "{unknown}");
    }

    /// A point whose contents a rewind cannot produce must not read as a file that was never
    /// there: the two states differ by whether the rewind deletes the person's work.
    #[test]
    fn a_kept_file_this_build_cannot_read_will_not_go_back_rather_than_being_deleted() {
        use bravebot_agent::workspace::Before;

        let point = a_stored_point(vec![
            StoredBackup {
                mode: None,
                kept: false,
                captured_trust: None,
                path: "notes.md".to_string(),
                before: "some word from a later build".to_string(),
                bytes: None,
            },
            StoredBackup {
                mode: None,
                kept: false,
                captured_trust: None,
                path: "draft.md".to_string(),
                before: BYTES.to_string(),
                bytes: Some("not base64 at all !!".to_string()),
            },
            StoredBackup {
                mode: None,
                kept: false,
                captured_trust: None,
                path: "made.md".to_string(),
                before: NOTHING.to_string(),
                bytes: None,
            },
        ])
        .into_point(Path::new("/work"));

        assert_eq!(
            point.backups[0].was,
            Before::NotKept,
            "a word this build does not know was read as a file that was never there"
        );
        assert_eq!(
            point.backups[1].was,
            Before::NotKept,
            "contents that would not decode were read as a file that was never there"
        );
        assert_eq!(
            point.backups[2].was,
            Before::Nothing,
            "a file the turn created is no longer removed by a rewind"
        );
    }

    /// Missing evidence cannot mean that an old transcript can restore grants over current files.
    #[test]
    fn unknown_coverage_keeps_undo_and_warns_after_a_marker_losing_round_trip() {
        let mut record = a_record();
        record.trust = Some(vec![StoredRule {
            path: "output".into(),
            integrity: UNTRUSTED.into(),
        }]);
        record.rewind = vec![a_stored_point(vec![]), a_stored_point(vec![])];
        assert_eq!(record.rewind_points("/work").len(), 2);
        record.rewind[1].coverage.as_mut().unwrap().version = 99;
        assert_eq!(record.rewind_points("/work").len(), 2);
        assert!(!record.rewind_points("/work")[1].coverage.is_complete());
        record.rewind[1].coverage.as_mut().unwrap().version = 1;
        let mut encoded = serde_json::to_value(&record).unwrap();
        for point in encoded["rewind"].as_array_mut().unwrap() {
            point.as_object_mut().unwrap().remove("coverage");
        }
        for unknown in [
            serde_json::json!({"version": 2, "different": []}),
            serde_json::json!("future format"),
            serde_json::json!({"version": 1}),
        ] {
            let mut future = encoded.clone();
            future["rewind"][1]["coverage"] = unknown;
            let loaded: Record = serde_json::from_value(future).unwrap();
            assert_eq!(loaded.rewind_points("/work").len(), 2);
            assert!(
                loaded
                    .rewind_points("/work")
                    .iter()
                    .all(|p| !p.coverage.is_complete())
            );
            assert_eq!(loaded.title, record.title);
        }
        let loaded: Record = serde_json::from_value(encoded).unwrap();
        assert_eq!(loaded.rewind_points("/work").len(), 2);
        assert!(
            loaded
                .rewind_points("/work")
                .iter()
                .all(|p| !p.coverage.is_complete())
        );
        assert_eq!(loaded.trust.as_ref().unwrap()[0].integrity, UNTRUSTED);
        assert_eq!(loaded.title, record.title);
        let roundtrip: Record =
            serde_json::from_slice(&serde_json::to_vec(&loaded).unwrap()).unwrap();
        assert_eq!(roundtrip.rewind_points("/work").len(), 2);
        assert!(
            roundtrip
                .rewind_points("/work")
                .iter()
                .all(|p| !p.coverage.is_complete())
        );
    }

    /// Old or incomplete metadata must preserve required paths without claiming complete coverage.
    #[test]
    fn complete_coverage_requires_explicit_version_two_gaps() {
        use bravebot_agent::rewind::CoverageGap;
        use bravebot_agent::workspace::Before;
        for (coverage, expected) in [
            (
                serde_json::json!({"version": 1, "paths": ["missing.txt"]}),
                vec![CoverageGap::Unknown],
            ),
            (
                serde_json::json!({"version": 1, "paths": ["missing.txt"], "gaps": []}),
                vec![CoverageGap::Unknown],
            ),
            (
                serde_json::json!({"version": 1, "paths": ["missing.txt"], "gaps": ["language-server"]}),
                vec![CoverageGap::LanguageServer, CoverageGap::Unknown],
            ),
            (
                serde_json::json!({"version": 2, "paths": ["missing.txt"]}),
                vec![CoverageGap::Unknown],
            ),
            (
                serde_json::json!({"version": 2, "paths": ["missing.txt"], "gaps": null}),
                vec![CoverageGap::Unknown],
            ),
            (
                serde_json::json!({"version": 2, "paths": ["missing.txt"], "gaps": []}),
                vec![],
            ),
            (
                serde_json::json!({"version": 2, "paths": ["missing.txt"], "gaps": ["command"]}),
                vec![CoverageGap::Command],
            ),
            (
                serde_json::json!({"version": 2, "paths": ["missing.txt"], "gaps": ["future-effect"]}),
                vec![CoverageGap::Unknown],
            ),
            (
                serde_json::json!({"version": 2, "paths": ["missing.txt"], "gaps": ["language-server", "future-effect", 42]}),
                vec![CoverageGap::LanguageServer, CoverageGap::Unknown],
            ),
            (
                serde_json::json!({"version": 2, "paths": ["missing.txt"], "gaps": {}}),
                vec![CoverageGap::Unknown],
            ),
        ] {
            let mut encoded = serde_json::to_value(a_stored_point(vec![])).unwrap();
            encoded["coverage"] = coverage;
            let stored: StoredRewind = serde_json::from_value(encoded).unwrap();
            let roundtrip: StoredRewind =
                serde_json::from_slice(&serde_json::to_vec(&stored).unwrap()).unwrap();
            for point in [stored, roundtrip] {
                let point = point.into_point(Path::new("/work"));
                assert_eq!(point.backups.len(), 1);
                assert_eq!(point.backups[0].path, Path::new("/work/missing.txt"));
                assert_eq!(point.backups[0].was, Before::NotKept);
                assert_eq!(
                    point.coverage.gaps().into_iter().collect::<Vec<_>>(),
                    expected
                );
            }
        }
    }

    /// A coverage marker proves nothing about a backup's capture label, and vice versa.
    #[test]
    fn backup_provenance_is_independent_of_coverage() {
        for marker in [true, false] {
            for (captured, expected) in [
                (Some(TRUSTED), Integrity::Trusted),
                (None, Integrity::Untrusted),
                (Some("future-label"), Integrity::Untrusted),
            ] {
                let mut stored = a_stored_point(vec![StoredBackup {
                    mode: None,
                    kept: false,
                    path: "file".into(),
                    before: BYTES.into(),
                    bytes: Some("b3JpZ2luYWw=".into()),
                    captured_trust: captured.map(str::to_string),
                }]);
                if !marker {
                    stored.coverage = None;
                }
                let encoded = serde_json::to_vec(&stored).unwrap();
                let read: StoredRewind = serde_json::from_slice(&encoded).unwrap();
                let point = read.into_point(Path::new("/work"));
                assert_eq!(point.coverage.is_complete(), marker);
                assert_eq!(point.backups[0].captured_trust, expected);
                assert_eq!(
                    point.backups[0].was,
                    bravebot_agent::workspace::Before::Bytes(b"original".to_vec())
                );
            }
        }
    }

    /// CHECKOUT-14. The permission bits a backup kept are written with its point and survive a
    /// resume, and a record from before they were written reads as holding none.
    #[test]
    fn a_backups_permission_bits_survive_a_resume() {
        let mut point = a_stored_point(vec![])
            .into_point_with_state(Path::new("/work"), Some(Path::new("/state")));
        point.backups = vec![bravebot_agent::workspace::Backup {
            mode: Some(0o755),
            captured_trust: Integrity::Trusted,
            path: "/work/run.sh".into(),
            was: bravebot_agent::workspace::Before::Bytes(b"original".to_vec()),
            kept: false,
        }];
        let stored =
            StoredRewind::of_with_state(&point, Path::new("/work"), Some(Path::new("/state")));
        let mut encoded = serde_json::to_value(&stored).unwrap();
        let read: StoredRewind = serde_json::from_value(encoded.clone()).unwrap();
        let point = read.into_point_with_state(Path::new("/work"), Some(Path::new("/state")));
        assert_eq!(point.backups[0].mode, Some(0o755));
        encoded["wrote_over"][0]
            .as_object_mut()
            .unwrap()
            .remove("mode");
        let old: StoredRewind = serde_json::from_value(encoded).unwrap();
        assert_eq!(old.into_point(Path::new("/work")).backups[0].mode, None);
    }

    /// RECALL-5. A write into the fact and rule stores survives a resume whole, and a record from
    /// before the marker reads as an ordinary backup.
    #[test]
    fn a_kept_store_backup_survives_a_resume_and_an_old_record_reads_as_ordinary() {
        let stored = a_stored_point(vec![StoredBackup {
            mode: None,
            kept: true,
            path: "/state/facts/a.md".into(),
            before: BYTES.into(),
            bytes: Some("b3JpZ2luYWw=".into()),
            captured_trust: Some(TRUSTED.into()),
        }]);
        let mut encoded = serde_json::to_value(&stored).unwrap();
        let read: StoredRewind = serde_json::from_value(encoded.clone()).unwrap();
        let point = read.into_point_with_state(Path::new("/work"), Some(Path::new("/state")));
        assert!(point.backups[0].kept);
        assert_eq!(point.backups[0].path, Path::new("/state/facts/a.md"));
        assert_eq!(
            point.backups[0].was,
            bravebot_agent::workspace::Before::Bytes(b"original".to_vec())
        );
        encoded["wrote_over"][0]
            .as_object_mut()
            .unwrap()
            .remove("kept");
        let old: StoredRewind = serde_json::from_value(encoded).unwrap();
        assert!(!old.into_point(Path::new("/work")).backups[0].kept);
    }

    /// CTR-7, SESSION-9. The bytes of a condition record go into a session record only where its
    /// own `label` says public. Rejects: a private record's words copied into a session record.
    #[test]
    fn a_kept_condition_record_is_private_unless_its_label_says_public() {
        let state = Some(Path::new("/state"));
        let path = Path::new("/state/ctr/0123456789abcdef.md");
        for (held, recorded) in [
            ("---\nlabel: public\n---\nwhy\n", true),
            ("---\nlabel: private\n---\nwhy\n", false),
            ("why\n", false),
        ] {
            assert_eq!(
                super::may_record_kept(state, path, held.as_bytes()),
                recorded,
                "{held:?}"
            );
        }
        assert!(super::in_the_stores(Path::new("/state"), path));
    }

    /// PROCMEM-2. No file tool or turn writes a procedure record or a decision on one, so no kept
    /// backup read from a session record may name either.
    #[test]
    fn a_session_record_cannot_put_back_a_procedure_record() {
        for name in ["procedures/schema.md", "procedures/decisions"] {
            assert!(
                !super::in_the_stores(Path::new("/state"), &Path::new("/state").join(name)),
                "{name}"
            );
        }
    }

    /// TRUST-2, RECALL-5. A backup that is not marked kept but names a path with a `..` is not
    /// put back: the trust map keys a rule under the spelling, and the file the path lands on
    /// would keep its trust. The same file named without the `..` goes back. The fault this
    /// rejects is `root.join(path)` taken as it is for every backup that is not kept.
    #[test]
    fn a_backup_path_with_a_dotdot_read_from_a_record_is_not_put_back() {
        for (path, back) in [
            ("sub/../target.txt", false),
            ("../outside.txt", false),
            ("sub/deeper/../../target.txt", false),
            ("sub/target.txt", true),
            ("target.txt", true),
        ] {
            let stored = a_stored_point(vec![StoredBackup {
                mode: None,
                kept: false,
                path: path.into(),
                before: BYTES.into(),
                bytes: Some("b3JpZ2luYWw=".into()),
                captured_trust: Some(UNTRUSTED.into()),
            }]);
            let point = stored.into_point_with_state(Path::new("/work"), Some(Path::new("/state")));
            assert_eq!(
                point.backups[0].was,
                if back {
                    bravebot_agent::workspace::Before::Bytes(b"original".to_vec())
                } else {
                    bravebot_agent::workspace::Before::NotKept
                },
                "{path}"
            );
        }
    }

    /// RECALL-5. A backup marked as kept that names a path outside the fact and rule stores is not
    /// believed: what it held is dropped and it is an ordinary backup that was not kept. The fault
    /// this rejects is a hand-edited record carrying bytes for a workspace file past the trust map.
    #[test]
    fn a_kept_mark_on_a_path_outside_the_stores_drops_the_backup() {
        let state = Path::new("/state");
        for path in [
            "/work/src/main.rs",
            "/state/sessions/x/record.json",
            "/state/facts/../trusted.json",
            "/state/facts",
            "/state/AGENTS.md.orig",
            "relative.txt",
        ] {
            let stored = a_stored_point(vec![StoredBackup {
                mode: None,
                kept: true,
                path: path.into(),
                before: BYTES.into(),
                bytes: Some("b3JpZ2luYWw=".into()),
                captured_trust: Some(UNTRUSTED.into()),
            }]);
            let point = stored.into_point_with_state(Path::new("/work"), Some(state));
            assert!(!point.backups[0].kept, "{path}");
            assert_eq!(
                point.backups[0].was,
                bravebot_agent::workspace::Before::NotKept,
                "{path}"
            );
        }
        for path in ["/state/AGENTS.md", "/state/projects/abc/rules.md"] {
            let stored = a_stored_point(vec![StoredBackup {
                mode: None,
                kept: true,
                path: path.into(),
                before: BYTES.into(),
                bytes: Some("b3JpZ2luYWw=".into()),
                captured_trust: Some(UNTRUSTED.into()),
            }]);
            assert!(
                stored
                    .clone()
                    .into_point_with_state(Path::new("/work"), Some(state))
                    .backups[0]
                    .kept,
                "{path}"
            );
            assert!(
                !stored
                    .into_point_with_state(Path::new("/work"), None)
                    .backups[0]
                    .kept,
                "{path} with no state directory"
            );
        }
    }

    /// RECALL-5. Where the home rules file is a link, a kept mark on the file it lands on is
    /// believed, since that is where a rule's backup is taken, and a kept mark on any other file
    /// beside it is not.
    #[cfg(unix)]
    #[test]
    fn a_kept_mark_on_the_file_a_linked_home_rules_file_lands_on_is_believed() {
        let base =
            std::env::temp_dir().join(format!("bravebot-kept-linked-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let state = base.join("state");
        let dotfiles = base.join("dotfiles");
        std::fs::create_dir_all(&state).expect("state");
        std::fs::create_dir_all(&dotfiles).expect("dotfiles");
        std::fs::write(dotfiles.join("AGENTS.md"), "- mine\n").expect("rules");
        std::os::unix::fs::symlink(dotfiles.join("AGENTS.md"), state.join("AGENTS.md"))
            .expect("link");
        let lands = std::fs::canonicalize(dotfiles.join("AGENTS.md")).expect("canonical");
        for (path, believed) in [
            (lands.clone(), true),
            (lands.with_file_name("other.md"), false),
        ] {
            let stored = a_stored_point(vec![StoredBackup {
                mode: None,
                kept: true,
                path: path.display().to_string(),
                before: BYTES.into(),
                bytes: Some("b3JpZ2luYWw=".into()),
                captured_trust: Some(UNTRUSTED.into()),
            }]);
            let point = stored.into_point_with_state(Path::new("/work"), Some(&state));
            assert_eq!(point.backups[0].kept, believed, "{}", path.display());
        }
        std::fs::remove_dir_all(base).expect("clean");
    }

    /// RECALL-5. A kept mark is believed for the file a home rules link lands on only where the
    /// link is listed as `AGENTS.md`. A link the person named `agents.md` is not read as their
    /// rules (INSTR-1), even where a volume folding case opens it under that name.
    ///
    /// Rejects: a look-up of the link by the name `AGENTS.md`, which a folding volume answers with
    /// `agents.md`. On a volume that does not fold case the fault cannot be reached, so the test
    /// adds a link spelled `AGENTS.md` to another file and checks that a kept mark on where that
    /// link lands is believed while one on where `agents.md` lands still is not.
    #[cfg(unix)]
    #[test]
    fn a_kept_mark_on_the_file_an_agents_md_link_lands_on_is_not_believed() {
        let scratch = tempfile::tempdir().expect("a scratch directory");
        let base = scratch.path();
        let state = base.join("state");
        let dotfiles = base.join("dotfiles");
        std::fs::create_dir_all(&state).expect("state");
        std::fs::create_dir_all(&dotfiles).expect("dotfiles");
        std::fs::write(dotfiles.join("rules.md"), "- mine\n").expect("rules");
        std::os::unix::fs::symlink(dotfiles.join("rules.md"), state.join("agents.md"))
            .expect("link");
        let lands = std::fs::canonicalize(dotfiles.join("rules.md")).expect("canonical");
        let folds = state.join("AGENTS.md").exists();
        let mut cases = vec![(lands, false)];
        if !folds {
            std::fs::write(dotfiles.join("AGENTS.md"), "- linked\n").expect("linked rules");
            std::os::unix::fs::symlink(dotfiles.join("AGENTS.md"), state.join("AGENTS.md"))
                .expect("exact link");
            let exact = std::fs::canonicalize(dotfiles.join("AGENTS.md")).expect("canonical");
            cases.push((exact, true));
        }
        for (path, believed) in cases {
            let stored = a_stored_point(vec![StoredBackup {
                mode: None,
                kept: true,
                path: path.display().to_string(),
                before: BYTES.into(),
                bytes: Some("b3JpZ2luYWw=".into()),
                captured_trust: Some(UNTRUSTED.into()),
            }]);
            let point = stored.into_point_with_state(Path::new("/work"), Some(&state));
            assert_eq!(point.backups[0].kept, believed, "{}", path.display());
        }
    }

    /// RECALL-5, RECALL-8. The record keeps what a fact held before a save only where that fact
    /// was public, and keeps a rules file's old text as it does today. The fault this rejects is
    /// a private fact's bytes copied into a session record programs may read.
    #[test]
    fn overwriting_a_private_fact_leaves_no_fact_bytes_in_the_saved_record() {
        use base64::Engine;
        let state = Path::new("/state");
        let fact = |label: &str| {
            format!("---\nsource: agent\nlabel: {label}\n---\nThe vault code is 4471.\n")
        };
        for (path, held, recorded) in [
            ("/state/facts/vault.md", fact("private"), false),
            ("/state/projects/abc/facts/vault.md", fact("private"), false),
            (
                "/state/facts/vault.md",
                "The vault code is 4471.\n".to_string(),
                false,
            ),
            ("/state/facts/vault.md", fact("public"), true),
            ("/state/facts/projects/abc/rules.md", fact("private"), false),
            ("/state/AGENTS.md", "- Use tabs\n".to_string(), true),
            (
                "/state/projects/abc/rules.md",
                "- Commit as nisfeb\n".to_string(),
                true,
            ),
            ("/state/projects/abc/id", "github.com/o/r".to_string(), true),
        ] {
            let mut point =
                a_stored_point(vec![]).into_point_with_state(Path::new("/work"), Some(state));
            point.backups = vec![bravebot_agent::workspace::Backup {
                mode: None,
                captured_trust: Integrity::Trusted,
                path: path.into(),
                was: bravebot_agent::workspace::Before::Bytes(held.clone().into_bytes()),
                kept: true,
            }];
            let stored = StoredRewind::of_with_state(&point, Path::new("/work"), Some(state));
            let written = serde_json::to_string(&stored).unwrap();
            let encoded = base64::engine::general_purpose::STANDARD.encode(&held);
            assert_eq!(written.contains(&encoded), recorded, "{path}: {written}");
            assert_eq!(
                stored.wrote_over[0].before,
                if recorded { BYTES } else { NOT_KEPT },
                "{path}"
            );
        }
    }

    /// A missing payload is not evidence that a path never changed.
    #[test]
    fn required_paths_missing_from_backup_entries_are_unavailable_restorations() {
        let mut point = a_stored_point(vec![]);
        point
            .coverage
            .as_mut()
            .unwrap()
            .paths
            .push("missing.txt".into());
        let restored = point.into_point(Path::new("/work"));
        assert_eq!(restored.backups.len(), 1);
        assert_eq!(restored.backups[0].path, Path::new("/work/missing.txt"));
        assert_eq!(
            restored.backups[0].was,
            bravebot_agent::workspace::Before::NotKept
        );
    }

    /// One point as a record holds it, with the paths a test wants to read back.
    fn a_stored_point(wrote_over: Vec<StoredBackup>) -> StoredRewind {
        StoredRewind {
            coverage: Some(StoredCoverage {
                version: 2,
                gaps: Some(Default::default()),
                paths: wrote_over
                    .iter()
                    .map(|backup| backup.path.clone())
                    .collect(),
            }),
            conversation: bravebot_agent::Conversation::new().snapshot(),
            turns: 1,
            tokens: 0,
            split: Default::default(),
            spend: BTreeMap::new(),
            timing: BTreeMap::new(),
            trust: None,
            confined_lines_in: None,
            programs: Vec::new(),
            title: "a session".to_string(),
            wrote: true,
            prompt: "write the notes".to_string(),
            wrote_over,
            work: None,
            written: None,
        }
    }

    fn a_record() -> Record {
        Record {
            server_children_may_run: false,
            trust_answered_by_mode: false,
            quarantine_off: false,
            history: None,
            id: "1-2".to_string(),
            directory: "/tmp/x".to_string(),
            branch: None,
            issue: None,
            pull_request: None,
            handed_off_from: None,
            title: "a session".to_string(),
            started: 1,
            updated: 1,
            revision: 0,
            turns: 0,
            tokens: 0,
            split: Default::default(),
            model: None,
            service: None,
            effort: None,
            spend: BTreeMap::new(),
            timing: BTreeMap::new(),
            todos: BTreeMap::new(),
            trust: None,
            confined_lines_in: None,
            programs: Vec::new(),
            directories: Vec::new(),
            directory_identities: Vec::new(),
            build: None,
            front: None,
            asides: Vec::new(),
            notes: Vec::new(),
            voice: Vec::new(),
            injected_facts: Default::default(),
            loaded_tools: Vec::new(),
            awaited_link: None,
            served: Vec::new(),
            work: Default::default(),
            written: Vec::new(),
            conversation: Snapshot {
                messages: Vec::new(),
                context: "trusted".to_string(),
                references: 0,
                had_quarantine: Some(false),
                archive: Vec::new(),
                measured: 0,
                asked_to_write: false,
                plan_mode_told: false,
                holds: "public".to_string(),
                retrieval_cut: 0,
                left_out: 0,
                pinned: Vec::new(),
                board: Vec::new(),
                board_revision: 0,
                acceptance: None,
                board_messages: 0,
            },
            manifest: None,
            rewind: Vec::new(),
            checkouts: Vec::new(),
            touched: Default::default(),
            references: Vec::new(),
            agent: None,
            skill_mode: None,
        }
    }

    /// The ordinary case, which must cost no line: a session picked up where it was left.
    #[test]
    fn resuming_on_the_same_branch_is_not_worth_saying() {
        assert_eq!(branch_note(Some("main"), Some("main")), None);
        assert_eq!(branch_note(None, None), None);
    }

    /// A session that was editing a feature branch, resumed on main, is about to be asked to
    /// carry on with changes that are not there. Both names go in the line, since which one is
    /// wanted is the user's decision and they need to see both to make it.
    #[test]
    fn resuming_on_another_branch_says_which_one_it_ran_on() {
        let note = branch_note(Some("feature-x"), Some("main")).expect("a note");
        assert!(note.contains("feature-x"), "{note}");
        assert!(note.contains("main"), "{note}");
    }

    /// A detached head has no name to print, and the move is still worth reporting: the branch
    /// the work was on is not the thing checked out.
    #[test]
    fn moving_on_or_off_a_branch_is_still_a_move() {
        let note = branch_note(Some("main"), None).expect("a note");
        assert!(note.contains("main"), "{note}");
        assert!(note.contains("not on a branch"), "{note}");

        let note = branch_note(None, Some("main")).expect("a note");
        assert!(note.contains("main"), "{note}");
    }

    /// A detached head is on no branch, and reporting the commit it happens to be on would put a
    /// forty-character hex string where a name goes.
    #[test]
    fn a_detached_head_has_no_branch_name() {
        let root = fake_checkout("detached", "9fceb02d0ae598e95dc970b74767f19372d61af8\n");
        assert_eq!(branch_of(&root), None);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// PANEL-9. The branch of a session is read from the checkout when the session starts, when it
    /// resumes and when it moves to another directory, and it is not read again between those, so
    /// a checkout made during a turn shows from the next of them. The faults it rejects are a
    /// session that starts with no branch, a resume that keeps the branch the record holds, and a
    /// move that keeps the branch of the directory it left.
    #[test]
    fn the_branch_is_read_when_a_session_starts_resumes_and_moves_and_not_between() {
        if !in_isolated_profile() {
            return;
        }
        let first = fake_checkout("branch-first", "ref: refs/heads/main\n");
        let second = fake_checkout("branch-second", "ref: refs/heads/other\n");
        let mut session = Handle::begin(&first, Front::Terminal, A_BUILD);
        assert_eq!(
            session.branch(),
            Some("main"),
            "a new session has no branch"
        );

        std::fs::write(first.join(".git").join("HEAD"), "ref: refs/heads/later\n")
            .expect("write HEAD");
        assert_eq!(
            session.branch(),
            Some("main"),
            "the branch was read again between a start and the next resume or move"
        );

        let mut record =
            a_record_left_by_a_session(&an_empty_project("bravebot-session-branch-resume"));
        record.branch = Some("recorded".to_string());
        let resumed = Handle::resuming(&first, &record, Front::Terminal, A_BUILD)
            .expect("nothing holds a record that is not on disk under the checkout");
        assert_eq!(
            resumed.branch(),
            Some("later"),
            "a resumed session shows the branch its record holds, not the one checked out now"
        );

        let snapshot = bravebot_agent::Conversation::new().snapshot();
        let trust = a_vouched_root(&second);
        session.move_to(
            &second,
            Standing {
                history: None,
                conversation: &snapshot,
                turns: 0,
                tokens: 0,
                split: Default::default(),
                spend: &BTreeMap::new(),
                timing: &BTreeMap::new(),
                model: None,
                todos: &BTreeMap::new(),
                asides: &[],
                trust: &trust,
                programs: &TrustedPrograms::default(),
                directories: &[],
                manifest: None,
                rewind: &[],
                checkouts: &[],
                touched: None,
                answered_by_mode: false,
            },
        );
        assert_eq!(
            session.branch(),
            Some("other"),
            "a session that moved shows the branch of the directory it left"
        );

        let _ = std::fs::remove_dir_all(&first);
        let _ = std::fs::remove_dir_all(&second);
    }

    /// Not every directory is a checkout, and that is not a failure to report.
    #[test]
    fn a_directory_that_is_not_a_checkout_has_no_branch() {
        // The one scratch directory that cannot live under `target/`: this asserts a
        // directory is *not* inside a checkout, and `target/` is inside this one.
        // nosemgrep: rust.lang.security.temp-dir.temp-dir
        let root = std::env::temp_dir().join(format!(
            "bravebot-sessions-not-a-checkout-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).expect("create scratch");
        assert_eq!(branch_of(&root), None);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn exporting_a_transcript_is_confined_to_the_project_root() {
        let root = crate::testutil::scratch_dir("bravebot-export-test-confined");
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).expect("create");

        let exported = export(&root, "test-id", None, "# Hello").expect("export");
        assert!(exported.starts_with(&root));
        assert!(exported.exists());
        let content = std::fs::read_to_string(&exported).expect("read");
        assert_eq!(content, "# Hello");

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn exporting_refuses_traversal_components() {
        let root = crate::testutil::scratch_dir("bravebot-export-test-traversal");
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).expect("create");

        let err = export(&root, "test-id", Some("../escape.md"), "# Evil");
        assert!(err.is_err());

        #[cfg(unix)]
        {
            let err_abs = export(&root, "test-id", Some("/tmp/escape.md"), "# Evil");
            assert!(err_abs.is_err());
        }

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn exporting_refuses_to_overwrite_an_existing_file() {
        let root = crate::testutil::scratch_dir("bravebot-export-test-overwrite");
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).expect("create");

        let target = root.join("transcript.md");
        std::fs::write(&target, "existing").expect("write");

        let err = export(&root, "test-id", Some("transcript.md"), "# New");
        assert!(err.is_err());
        assert_eq!(std::fs::read_to_string(&target).unwrap(), "existing");

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn exporting_creates_intermediate_directories() {
        let root = crate::testutil::scratch_dir("bravebot-export-test-subdirs");
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).expect("create");

        let exported = export(
            &root,
            "test-id",
            Some("nested/deep/transcript.md"),
            "# Content",
        )
        .expect("export nested");
        assert!(exported.exists());
        assert_eq!(std::fs::read_to_string(&exported).unwrap(), "# Content");

        let _ = std::fs::remove_dir_all(&root);
    }

    /// A transcript is the conversation, so an export at the process umask would drop a
    /// world-readable copy of everything the session read into the working directory, undoing for
    /// the copy what the record's own mode does for the original.
    #[cfg(unix)]
    #[test]
    fn an_exported_transcript_is_readable_only_by_its_owner() {
        use std::os::unix::fs::PermissionsExt;

        let root = crate::testutil::scratch_dir("bravebot-export-test-mode");
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).expect("create");

        let exported = export(&root, "test-id", None, "# Hello").expect("export");

        let mode = std::fs::metadata(&exported)
            .expect("metadata")
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(mode, 0o600, "the exported transcript is at {mode:o}");

        let _ = std::fs::remove_dir_all(&root);
    }

    /// An empty project in the profile [`in_isolated_profile`] made, which is removed with the
    /// records written about it whether or not the test passes.
    fn an_empty_project(name: &str) -> PathBuf {
        let root = crate::test_profile::project(name);
        std::fs::create_dir_all(&root).expect("create");
        root
    }

    /// A stamp shaped like the one a front end passes in: a version and the commit behind it.
    const A_BUILD: &str = "0.0.0-test+0000000";

    /// Killing a worker between transitions must leave the last status and attempt
    /// history on disk, with no extra completed turn or loss of an earlier one.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_board_checkpoint_survives_without_a_completed_turn() {
        if !in_isolated_profile() {
            return;
        }
        let root = an_empty_project("board-checkpoint");
        let mut handle = Handle::begin(&root, Front::Terminal, A_BUILD);
        let mut row: bravebot_agent::conversation::StoredTask =
            serde_json::from_value(serde_json::json!({
                "id":"a", "kind":"reader", "title":"task", "instruction":"read", "status":"failed"
            }))
            .unwrap();
        handle.save_board(vec![row.clone()]);
        let first = load(&root, handle.id()).expect("board before the first turn ends");
        assert_eq!(first.turns, 0);
        assert_eq!(first.conversation.board, [row.clone()]);
        save_a_turn_session(&mut handle);
        let prior = load(&root, handle.id()).expect("full turn");
        assert_eq!(prior.turns, 1);
        assert!(prior.conversation.board.is_empty());
        row.previous.push("failed".into());
        row.remaining_rounds = Some(3);
        // An append raised the revision before this checkpoint; the record keeps it with the rows.
        row.board_revision = Some(4);
        // A retry running when the record was written is not given its pre-run allowance back.
        for (status, restored, rounds) in [
            ("running", "stopped", Some(0)),
            ("stopped", "stopped", Some(3)),
        ] {
            row.status = status.into();
            handle.save_board(vec![row.clone()]);
            let saved = load(&root, handle.id()).expect("saved transition");
            assert_eq!(saved.turns, prior.turns);
            assert_eq!(saved.title, prior.title);
            assert_eq!(saved.conversation.board, [row.clone()]);
            let resumed = bravebot_agent::Conversation::restored(saved.conversation);
            let after = resumed.snapshot().board;
            assert_eq!(after[0].status, restored);
            assert_eq!(after[0].previous, ["failed"]);
            assert_eq!(after[0].remaining_rounds, rounds);
            assert_eq!(resumed.board().revision(), 4);
        }
    }

    /// Write a plain turn session down, so a run recorded beside it has something to be beside.
    ///
    /// Its own function because [`Standing`] borrows everything it carries, so the empty maps a
    /// conversation-less fixture needs have to outlive the call rather than the expression.
    fn save_a_turn_session(handle: &mut Handle) {
        let snapshot = bravebot_agent::Conversation::new().snapshot();
        handle.save(
            "what do the specs say",
            Standing {
                history: None,
                conversation: &snapshot,
                turns: 1,
                tokens: 0,
                split: Default::default(),
                spend: &BTreeMap::new(),
                timing: &BTreeMap::new(),
                model: None,
                todos: &BTreeMap::new(),
                asides: &[],
                trust: &TrustStore::new("/work"),
                programs: &TrustedPrograms::default(),
                directories: &[],
                manifest: None,
                rewind: &[],
                checkouts: &[],
                touched: None,
                answered_by_mode: false,
            },
        );
    }

    /// A failed run, with everything it produced. The success path cannot be built here, since an
    /// [`bravebot_agent::Outcome`] carries a released reply that only the agent may set, so the
    /// failure is what these tests use: it is also the run somebody most needs to read.
    fn a_failed_run() -> Result<bravebot_agent::Outcome, bravebot_agent::TurnError> {
        Err(bravebot_agent::TurnError::Manifest {
            attempt: Box::new(bravebot_agent::manifest::Attempt {
                shape: Some("read the specs, then write a summary".to_string()),
                proposed: Some("{\"steps\": []}".to_string()),
                plan: Some("1. [read] read docs/specs/manifest.md".to_string()),
                steps: vec!["1. [read] read docs/specs/manifest.md: 4kB".to_string()],
            }),
            cause: Box::new(bravebot_agent::TurnError::Precommit(
                "step 2 had nothing to write".to_string(),
            )),
        })
    }

    /// MANIFEST-11. A session that starts a run stays a conversation and the run becomes a record
    /// of its own, so the presence of a manifest in a record is still what makes it a manifest
    /// run. Written the other way round, the session's own record would be both at once and the
    /// picker would have to ask which half of it Enter was about.
    #[test]
    fn a_manifest_run_is_recorded_apart_from_the_session() {
        if !in_isolated_profile() {
            return;
        }
        let root = an_empty_project("bravebot-session-manifest-run");

        let mut session = Handle::begin(&root, Front::Terminal, A_BUILD);
        save_a_turn_session(&mut session);

        let run = record_manifest_run(
            &root,
            "summarise the specs",
            &a_failed_run(),
            None,
            Front::Terminal,
            A_BUILD,
        )
        .expect("the run was not written down");

        assert_ne!(run, session.id(), "the run took the session's own record");

        let listed = list(&root);
        assert_eq!(listed.len(), 2, "one of the two records is missing");
        let manifests: Vec<&Summary> = listed.iter().filter(|row| row.manifest).collect();
        assert_eq!(manifests.len(), 1, "exactly one row is a manifest run");
        assert_eq!(manifests[0].id, run);

        let written = load(&root, &run).expect("the run's record does not load");
        let stored = written.manifest.expect("the run left no manifest");
        assert_eq!(
            stored.failure.as_deref(),
            Some("step 2 had nothing to write")
        );
        assert!(
            stored.describe().contains("read docs/specs/manifest.md"),
            "the plan is not in the record: {}",
            stored.describe()
        );
    }

    /// The other half of the same clause, and the reason for splitting the records at all: a
    /// conversation with a manifest run in it must not become unresumable.
    #[test]
    fn a_session_that_started_a_run_can_still_be_resumed() {
        if !in_isolated_profile() {
            return;
        }
        let root = an_empty_project("bravebot-session-manifest-resumable");

        let mut session = Handle::begin(&root, Front::Terminal, A_BUILD);
        save_a_turn_session(&mut session);
        record_manifest_run(
            &root,
            "summarise the specs",
            &a_failed_run(),
            None,
            Front::Terminal,
            A_BUILD,
        )
        .expect("written");

        let record = load(&root, session.id()).expect("the session does not load");
        assert!(
            record.manifest.is_none(),
            "the session's own record reads as a manifest run"
        );
        let row = list(&root)
            .into_iter()
            .find(|row| row.id == session.id())
            .expect("the session is not in the list");
        assert!(
            !row.manifest,
            "the picker would refuse Enter on the session"
        );
    }

    /// A run the person stopped has nothing in it to read, so it leaves nothing, exactly as it
    /// does from the command line. A record for every interrupted run would fill the picker with
    /// rows whose whole content is that somebody changed their mind.
    #[test]
    fn a_cancelled_run_leaves_no_record() {
        if !in_isolated_profile() {
            return;
        }
        let root = an_empty_project("bravebot-session-manifest-cancelled");

        let cancelled = Err(bravebot_agent::TurnError::Cancelled { attempts: None });
        assert!(
            record_manifest_run(
                &root,
                "summarise the specs",
                &cancelled,
                None,
                Front::Terminal,
                A_BUILD
            )
            .is_none()
        );
        assert!(list(&root).is_empty(), "a stopped run was written down");
    }

    /// Missing timing remains absent; measured zero and measured failed spend survive reload.
    #[test]
    fn failed_manifest_records_distinguish_unknown_timing_from_measured_zero() {
        if !in_isolated_profile() {
            return;
        }
        let root = an_empty_project("manifest-measured-zero");
        for retained in [
            None,
            Some(bravebot_agent::Spent::default()),
            Some(bravebot_agent::Spent {
                tokens: 46,
                timing: bravebot_agent::timing::Timing {
                    wall_ms: 101,
                    inference_ms: 37,
                    tools_ms: 19,
                    stalled_ms: 11,
                    file_wait_ms: 0,
                    ..Default::default()
                },
                ..Default::default()
            }),
        ] {
            let id = record_manifest_run(
                &root,
                "summarise",
                &a_failed_run(),
                retained,
                Front::Terminal,
                A_BUILD,
            )
            .unwrap();
            let record = load(&root, &id).unwrap();
            assert_eq!(record.tokens, retained.map_or(0, |s| s.tokens));
            assert_eq!(record.spend[&1], record.tokens);
            assert_eq!(record.timing.get(&1).copied(), retained.map(|s| s.timing));
            assert!(record.model.is_none());
        }
    }

    /// A fork is a record of its own that carries the conversation, the spend and the trail of the
    /// session it was cut from and starts its own clock. A fork that kept the source's id would
    /// overwrite it, one that kept the source's start time would age as the source does, and one
    /// that left the spend or the trail behind would report a conversation that cost nothing.
    #[test]
    fn a_fork_is_a_new_record_with_the_conversation_the_spend_and_the_trail() {
        if !in_isolated_profile() {
            return;
        }
        let root = an_empty_project("bravebot-fork-record");
        let mut source = Handle::begin(&root, Front::Terminal, A_BUILD);
        let snapshot = bravebot_agent::Conversation::new().snapshot();
        source.save(
            "what do the specs say",
            Standing {
                history: None,
                conversation: &snapshot,
                turns: 3,
                tokens: 99,
                split: Default::default(),
                spend: &BTreeMap::from([(1, 42), (2, 7)]),
                timing: &BTreeMap::new(),
                model: None,
                todos: &BTreeMap::new(),
                asides: &[],
                trust: &TrustStore::new("/work"),
                programs: &TrustedPrograms::default(),
                directories: &[],
                manifest: None,
                rewind: &[],
                checkouts: &[],
                touched: None,
                answered_by_mode: false,
            },
        );
        source.append_audit(
            1,
            &[crate::audit::Stamped {
                at: 1,
                from: None,
                event: bravebot_core::event::Event::GatePassed {
                    gate: "file_read",
                    detail: "notes.txt".to_string(),
                },
            }],
        );
        let source_id = source.id().to_string();
        let path = project_directory(&root)
            .expect("a directory")
            .join(format!("{source_id}.json"));
        let mut aged = load(&root, &source_id).expect("the source record");
        aged.started = 1_000;
        aged.conversation.references = 4;
        std::fs::write(&path, serde_json::to_vec_pretty(&aged).unwrap()).expect("age the record");
        let before = std::fs::read(&path).expect("the source record");

        let forked = fork(&root, &source_id).expect("the session forks");

        assert_ne!(forked.id, source_id, "the fork kept the source's id");
        assert!(
            forked.started > aged.started,
            "the fork kept the source's start time: {}",
            forked.started
        );
        assert_eq!(forked.title, "what do the specs say (fork)");
        assert_eq!(forked.turns, 3, "the fork lost the turns");
        assert_eq!(forked.tokens, 99, "the fork lost the tokens");
        assert_eq!(
            forked.spend,
            BTreeMap::from([(1, 42), (2, 7)]),
            "the fork lost the spend"
        );
        assert_eq!(
            forked.conversation.references, 4,
            "the fork lost the conversation"
        );
        assert_eq!(
            audit_of(&root, &forked.id),
            audit_of(&root, &source_id),
            "the fork did not copy the trail"
        );
        assert!(
            !audit_of(&root, &forked.id).is_empty(),
            "the source had no trail to copy"
        );
        assert_eq!(
            std::fs::read(&path).expect("the source record"),
            before,
            "the source record changed"
        );
    }

    /// SESSION-39: the turns addressed to a definition for that turn alone are listed from the
    /// record, with their prompt's ordinal and time, newest first. A turn under a standing
    /// definition, one addressed to another definition, and one said before its record started
    /// are not, so a fork lists none of the exchanges it copied.
    #[test]
    fn the_turns_addressed_to_a_definition_for_one_turn_are_listed_and_a_forks_copies_are_not() {
        use bravebot_agent::conversation::Address;
        use bravebot_agent::request_view::Provenance;
        use bravebot_aichat::protocol::Message;

        if !in_isolated_profile() {
            return;
        }
        let root = an_empty_project("bravebot-addressed-for-one-turn");
        let mut conversation = bravebot_agent::Conversation::new();
        let mut say = |text: &str, definition: &str, standing: bool, at: u64| {
            conversation.push_from(Message::user(text), Provenance::Typed);
            conversation.address_last(Address {
                definition: definition.to_string(),
                standing,
                at: Some(at),
            });
            conversation.push(Message::assistant(format!("answer to {text}")));
        };
        say("said before the record began", "reviewer", false, 900);
        say("review the diff", "reviewer", false, 2_000);
        say("carry on", "reviewer", true, 2_001);
        say("test it", "tester", false, 2_002);
        say("review it again", "reviewer", false, 2_003);
        let snapshot = conversation.snapshot();

        let mut source = Handle::begin(&root, Front::Terminal, A_BUILD);
        source.save(
            "said before the record began",
            Standing {
                history: None,
                conversation: &snapshot,
                turns: 5,
                tokens: 0,
                split: Default::default(),
                spend: &BTreeMap::new(),
                timing: &BTreeMap::new(),
                model: None,
                todos: &BTreeMap::new(),
                asides: &[],
                trust: &TrustStore::new("/work"),
                programs: &TrustedPrograms::default(),
                directories: &[],
                manifest: None,
                rewind: &[],
                checkouts: &[],
                touched: None,
                answered_by_mode: false,
            },
        );
        let source_id = source.id().to_string();
        let path = project_directory(&root)
            .expect("a directory")
            .join(format!("{source_id}.json"));
        let mut aged = load(&root, &source_id).expect("the source record");
        aged.started = 1_000;
        std::fs::write(&path, serde_json::to_vec_pretty(&aged).unwrap()).expect("age the record");
        fork(&root, &source_id).expect("the session forks");

        let listed = addressed_for_one_turn(&root, "reviewer");
        let shown: Vec<(&str, usize, u64)> = listed
            .iter()
            .map(|found| (found.id.as_str(), found.prompt, found.at))
            .collect();
        assert_eq!(
            shown,
            vec![
                (source_id.as_str(), 4, 2_003),
                (source_id.as_str(), 1, 2_000)
            ]
        );
        let replies: Vec<Option<&str>> = listed
            .iter()
            .map(|found| found.replied.as_deref())
            .collect();
        assert_eq!(
            replies,
            vec![
                Some("answer to review it again"),
                Some("answer to review the diff")
            ]
        );
        assert_eq!(listed[0].title, "said before the record began");
        assert_eq!(listed[0].directory, aged.directory);
        assert!(addressed_for_one_turn(&root, "nobody").is_empty());
    }

    #[test]
    fn forking_a_manifest_session_is_refused() {
        if !in_isolated_profile() {
            return;
        }
        let root = an_empty_project("bravebot-fork-manifest");

        let record = Record {
            id: "manifest-sess".to_string(),
            directory: root.display().to_string(),
            title: "manifest run".to_string(),
            turns: 1,
            tokens: 10,
            manifest: Some(StoredManifest {
                shape: None,
                proposed: None,
                plan: None,
                steps: vec!["one".to_string()],
                failure: None,
            }),
            ..a_record()
        };

        let dir = project_directory(&root).expect("dir");
        std::fs::create_dir_all(&dir).expect("create dir");
        let path = dir.join("manifest-sess.json");
        std::fs::write(&path, serde_json::to_vec_pretty(&record).unwrap()).unwrap();

        assert!(fork(&root, "manifest-sess").is_none());
    }

    /// SESSION-31: the copy has its own id and the marked title, the handle moves onto it, and the
    /// original is left byte for byte as it was, including after the copy saves a turn of its own.
    #[test]
    fn branching_moves_onto_a_marked_copy_and_leaves_the_original_untouched() {
        if !in_isolated_profile() {
            return;
        }
        let root = an_empty_project("bravebot-branch-copy");
        let mut handle = Handle::begin(&root, Front::Terminal, A_BUILD);
        save_a_turn_session(&mut handle);
        let original_id = handle.id().to_string();
        let original_path = project_directory(&root)
            .expect("dir")
            .join(format!("{original_id}.json"));
        let before = std::fs::read(&original_path).expect("the original record");

        let left = handle
            .branch_off("")
            .expect("a session with a record branches");

        assert_eq!(
            left.id, original_id,
            "the id handed back is not the original's"
        );
        assert_eq!(left.directory, root);
        assert_ne!(handle.id(), original_id, "the copy kept the original's id");
        assert_eq!(handle.title(), "what do the specs say (fork)");
        let copy = load(&root, handle.id()).expect("the copy's record");
        assert_eq!(copy.title, "what do the specs say (fork)");
        assert_eq!(copy.turns, 1, "the copy did not bring the turns along");

        save_a_turn_session(&mut handle);
        assert_eq!(
            std::fs::read(&original_path).expect("the original record"),
            before,
            "the original's record changed"
        );
    }

    /// SESSION-31: a name given to `/branch` is the copy's title, in place of the mark.
    #[test]
    fn a_named_branch_takes_the_name_as_its_title() {
        if !in_isolated_profile() {
            return;
        }
        let root = an_empty_project("bravebot-branch-named");
        let mut handle = Handle::begin(&root, Front::Terminal, A_BUILD);
        save_a_turn_session(&mut handle);

        handle.branch_off("try the other parser").expect("branches");

        assert_eq!(handle.title(), "try the other parser");
        assert_eq!(
            load(&root, handle.id()).expect("the copy").title,
            "try the other parser"
        );
    }

    /// SESSION-31: nothing is copied before the session has a record, and the handle stays where
    /// it was.
    #[test]
    fn branching_before_anything_is_written_refuses_and_stays_put() {
        if !in_isolated_profile() {
            return;
        }
        let root = an_empty_project("bravebot-branch-unwritten");
        let mut handle = Handle::begin(&root, Front::Terminal, A_BUILD);
        let id = handle.id().to_string();

        assert_eq!(handle.branch_off(""), Err(Unbranched::NothingWritten));
        assert_eq!(handle.id(), id);
    }

    /// SESSION-31: where the session directory cannot be written, as in an incognito session, the
    /// command is refused, the handle keeps its id, and no copy is written.
    #[test]
    fn branching_where_records_cannot_be_written_refuses_and_writes_no_copy() {
        if !in_isolated_profile() {
            return;
        }
        let root = an_empty_project("bravebot-branch-unwritable");
        let mut handle = Handle::begin(&root, Front::Terminal, A_BUILD);
        save_a_turn_session(&mut handle);
        let id = handle.id().to_string();
        let directory = project_directory(&root).expect("dir");
        std::fs::remove_dir_all(&directory).expect("remove the records");
        std::fs::write(&directory, b"not a directory").expect("block the directory");

        assert_eq!(handle.branch_off(""), Err(Unbranched::Unwritable));

        assert_eq!(
            handle.id(),
            id,
            "the handle moved although nothing was copied"
        );
        assert_eq!(
            std::fs::read(&directory).expect("the blocker is untouched"),
            b"not a directory",
            "a copy was written"
        );
        std::fs::remove_file(&directory).expect("unblock the directory");
    }

    /// RETRIEVE-6: a session whose records can be written keeps its vectors beside its record,
    /// and one whose records cannot, as in an incognito session, has no pass to run at all, so
    /// the endpoint is never asked.
    #[test]
    fn only_a_session_that_writes_records_has_vectors_to_keep() {
        if !in_isolated_profile() {
            return;
        }
        let root = an_empty_project("bravebot-index-job");
        let mut handle = Handle::begin(&root, Front::Terminal, A_BUILD);
        save_a_turn_session(&mut handle);
        let mut conversation = bravebot_agent::conversation::Conversation::new();
        conversation.push(bravebot_aichat::protocol::Message::user("keep this"));
        let embedders: crate::indexer::Embedders =
            Box::new(|_| Some(Box::new(bravebot_aichat::embeddings::FakeEmbedder::new(2))));

        let job = handle
            .index_job(conversation.snapshot(), 1)
            .expect("a pass to run");
        assert_eq!(
            crate::indexer::run(&embedders, &|| true, &job),
            crate::indexer::Pass::CaughtUp { written: 1 }
        );
        let path = crate::vectors::path_in(&root, handle.id()).expect("a writable directory");
        assert!(path.exists(), "the vectors are not beside the record");

        let directory = project_directory(&root).expect("dir");
        std::fs::remove_dir_all(&directory).expect("remove the records");
        std::fs::write(&directory, b"not a directory").expect("block the directory");
        assert!(handle.index_job(conversation.snapshot(), 2).is_none());
        std::fs::remove_file(&directory).expect("unblock the directory");
    }

    /// SESSION-31: a manifest run is refused as `--fork` refuses it, and writes no copy.
    #[test]
    fn branching_a_manifest_run_is_refused() {
        if !in_isolated_profile() {
            return;
        }
        let root = an_empty_project("bravebot-branch-manifest");
        let record = Record {
            id: "branch-manifest".to_string(),
            directory: root.display().to_string(),
            turns: 1,
            manifest: Some(StoredManifest {
                shape: None,
                proposed: None,
                plan: None,
                steps: vec!["one".to_string()],
                failure: None,
            }),
            ..a_record()
        };
        let dir = project_directory(&root).expect("dir");
        std::fs::create_dir_all(&dir).expect("create dir");
        std::fs::write(
            dir.join("branch-manifest.json"),
            serde_json::to_vec_pretty(&record).unwrap(),
        )
        .unwrap();
        let mut handle =
            Handle::resuming(&root, &record, Front::Terminal, A_BUILD).expect("the record is free");

        assert_eq!(handle.branch_off(""), Err(Unbranched::Refused));
        assert_eq!(handle.id(), "branch-manifest");
        assert_eq!(list(&root).len(), 1, "a copy of a manifest run was written");
    }

    #[test]
    fn truncating_an_audit_log_removes_events_from_undone_turns() {
        if !in_isolated_profile() {
            return;
        }
        let root = an_empty_project("bravebot-audit-truncate");

        let handle = Handle::begin(&root, Front::Terminal, A_BUILD);
        let stamped = crate::audit::Stamped {
            at: 1,
            from: None,
            event: bravebot_core::event::Event::GatePassed {
                gate: "file_read",
                detail: "secret.txt".to_string(),
            },
        };

        handle.append_audit(1, std::slice::from_ref(&stamped));
        handle.append_audit(2, &[stamped]);

        let audit_before = audit_of(&root, handle.id());
        assert_eq!(audit_before.len(), 2);

        handle.truncate_audit(2);

        let audit_after = audit_of(&root, handle.id());
        assert_eq!(audit_after.len(), 1);
        assert!(audit_after.contains_key(&1));
        assert!(!audit_after.contains_key(&2));
    }

    /// A rewind past a session's only turn leaves a conversation nobody can resume into anything,
    /// so the record goes rather than standing in the list as a row with nothing behind it.
    #[test]
    fn discarding_a_record_leaves_nothing_to_resume() {
        if !in_isolated_profile() {
            return;
        }
        let root = an_empty_project("bravebot-discard-unwritten");

        let mut handle = Handle::begin(&root, Front::Terminal, A_BUILD);
        let empty = bravebot_agent::Conversation::new().snapshot();
        handle.save(
            "delete the tests",
            Standing {
                history: None,
                conversation: &empty,
                turns: 1,
                tokens: 0,
                split: Default::default(),
                spend: &BTreeMap::new(),
                timing: &BTreeMap::new(),
                model: None,
                todos: &BTreeMap::new(),
                asides: &[],
                trust: &TrustStore::new("/work"),
                programs: &TrustedPrograms::default(),
                directories: &[],
                manifest: None,
                rewind: &[],
                checkouts: &[],
                touched: None,
                answered_by_mode: false,
            },
        );
        handle.append_audit(
            1,
            &[crate::audit::Stamped {
                at: 1,
                from: None,
                event: bravebot_core::event::Event::GatePassed {
                    gate: "file_read",
                    detail: "secret.txt".to_string(),
                },
            }],
        );
        assert_eq!(list(&root).len(), 1, "the record was not written");

        handle.discard_unwritten("");

        assert!(list(&root).is_empty(), "the record is still in the list");
        assert!(audit_of(&root, handle.id()).is_empty());
        assert!(handle.resumable().is_none());
        assert!(
            handle.title().is_empty(),
            "the undone turn still names the session"
        );
    }

    /// A save with nothing asked yet, as a desktop turn the person did not type makes, still writes
    /// a titled record. The name is the first prompt that says something, and a later prompt does
    /// not replace it (SESSION-4).
    #[test]
    fn a_save_with_nothing_asked_titles_the_record_and_leaves_the_name_to_the_first_prompt() {
        if !in_isolated_profile() {
            return;
        }
        let root = an_empty_project("bravebot-blank-first-prompt");
        let empty = bravebot_agent::Conversation::new().snapshot();
        let (spend, timing, todos) = (BTreeMap::new(), BTreeMap::new(), BTreeMap::new());
        let trust = TrustStore::new("/work");
        let programs = TrustedPrograms::default();
        let standing = |turns| Standing {
            history: None,
            conversation: &empty,
            turns,
            tokens: 0,
            split: Default::default(),
            spend: &spend,
            timing: &timing,
            model: None,
            todos: &todos,
            asides: &[],
            trust: &trust,
            programs: &programs,
            directories: &[],
            manifest: None,
            rewind: &[],
            checkouts: &[],
            touched: None,
            answered_by_mode: false,
        };
        let recorded = |handle: &Handle| load(&root, handle.id()).expect("the record").title;

        let mut handle = Handle::begin(&root, Front::Terminal, A_BUILD);
        handle.save(" \n", standing(0));
        assert_eq!(recorded(&handle), "untitled");

        handle.save("fix the parser\nit drops commas", standing(1));
        assert_eq!(recorded(&handle), "fix the parser");
        assert_eq!(handle.title(), "fix the parser");

        handle.save("and the lexer", standing(2));
        assert_eq!(
            recorded(&handle),
            "fix the parser",
            "a later prompt renamed the session"
        );
    }

    /// A command line typed during a turn is saved with the line as its title. A name and a note
    /// given before that save are kept by it, so `/rename` and `/note` may be carried out ahead of
    /// a waiting command line (CMD-8). The regression it rejects is a save that titles the record
    /// from the line over a name already chosen, or writes the record without the notes held.
    #[test]
    fn a_save_for_a_command_line_keeps_the_name_and_the_notes_given_before_it() {
        if !in_isolated_profile() {
            return;
        }
        let root = an_empty_project("bravebot-command-line-save");
        let empty = bravebot_agent::Conversation::new().snapshot();
        let (spend, timing, todos) = (BTreeMap::new(), BTreeMap::new(), BTreeMap::new());
        let trust = TrustStore::new("/work");
        let programs = TrustedPrograms::default();
        let mut handle = Handle::begin(&root, Front::Terminal, A_BUILD);
        assert!(handle.rename("deploy watch"), "the name was refused");
        assert_eq!(handle.add_note(1, "remember the deploy"), Noted::Kept);

        handle.save(
            "make",
            Standing {
                history: None,
                conversation: &empty,
                turns: 1,
                tokens: 0,
                split: Default::default(),
                spend: &spend,
                timing: &timing,
                model: None,
                todos: &todos,
                asides: &[],
                trust: &trust,
                programs: &programs,
                directories: &[],
                manifest: None,
                rewind: &[],
                checkouts: &[],
                touched: None,
                answered_by_mode: false,
            },
        );

        let record = load(&root, handle.id()).expect("the record");
        assert_eq!(record.title, "deploy watch");
        assert_eq!(record.notes.len(), 1);
        assert_eq!(record.notes[0].text, "remember the deploy");
    }

    /// A name somebody chose outlives the turn that was rewound: it was not the turn's to give, so
    /// dropping it would make the next prompt rename a session that had already been named.
    #[test]
    fn discarding_keeps_a_name_chosen_before_the_turn() {
        if !in_isolated_profile() {
            return;
        }
        let root = an_empty_project("bravebot-discard-renamed");

        let mut handle = Handle::begin(&root, Front::Terminal, A_BUILD);
        assert!(handle.rename("release audit"), "the name was refused");

        handle.discard_unwritten("release audit");

        assert_eq!(handle.title(), "release audit");
    }

    /// Two sessions in one project, with a trail each, so that a delete has a neighbour to get
    /// wrong. Returns their ids.
    fn two_sessions_with_trails(root: &Path) -> (String, String) {
        let mut ids = Vec::new();
        for prompt in ["first question", "second question"] {
            let mut handle = Handle::begin(root, Front::Terminal, A_BUILD);
            handle.save(
                prompt,
                Standing {
                    history: None,
                    conversation: &bravebot_agent::Conversation::new().snapshot(),
                    turns: 1,
                    tokens: 0,
                    split: Default::default(),
                    spend: &BTreeMap::new(),
                    timing: &BTreeMap::new(),
                    model: None,
                    todos: &BTreeMap::new(),
                    asides: &[],
                    trust: &TrustStore::new("/work"),
                    programs: &TrustedPrograms::default(),
                    directories: &[],
                    manifest: None,
                    rewind: &[],
                    checkouts: &[],
                    touched: None,
                    answered_by_mode: false,
                },
            );
            handle.append_audit(
                1,
                &[crate::audit::Stamped {
                    at: 1,
                    from: None,
                    event: bravebot_core::event::Event::GatePassed {
                        gate: "file_read",
                        detail: "notes.txt".to_string(),
                    },
                }],
            );
            ids.push(handle.id().to_string());
        }
        (ids.remove(0), ids.remove(0))
    }

    /// Deleting names one session. A delete that matched on the directory alone, or on a prefix of
    /// the id, would take its neighbour with it, and the list would look right until somebody
    /// opened the one they expected to find.
    #[test]
    fn deleting_a_session_removes_its_record_and_trail_and_only_those() {
        if !in_isolated_profile() {
            return;
        }
        let root = an_empty_project("bravebot-delete-one");
        let (gone, kept) = two_sessions_with_trails(&root);
        assert_eq!(list(&root).len(), 2);

        delete(&root, &gone).expect("the session was not deleted");

        let left: Vec<String> = list(&root).into_iter().map(|s| s.id).collect();
        assert_eq!(left, vec![kept.clone()], "the wrong session was removed");
        assert!(load(&root, &gone).is_none());
        assert!(
            audit_of(&root, &gone).is_empty(),
            "the trail outlived its record"
        );
        assert!(
            !project_directory(&root)
                .unwrap()
                .join(format!("{gone}.audit.jsonl"))
                .exists(),
            "the trail file is still on disk"
        );
        assert!(load(&root, &kept).is_some());
        assert!(
            !audit_of(&root, &kept).is_empty(),
            "the other session lost its trail"
        );
    }

    #[test]
    fn deleting_a_session_takes_what_the_search_index_kept_of_it() {
        if !in_isolated_profile() {
            return;
        }
        let root = an_empty_project("bravebot-delete-index");
        let (gone, kept) = two_sessions_with_trails(&root);
        crate::search::Corpus::read(&root, |_| true);
        let directory = project_directory(&root).unwrap();
        let entry = |id: &str| directory.join(format!("{id}.{}", crate::search::INDEX_EXTENSION));
        assert!(entry(&gone).exists() && entry(&kept).exists());

        delete(&root, &gone).expect("the session was not deleted");

        assert!(!entry(&gone).exists(), "what the session said outlived it");
        assert!(entry(&kept).exists());
    }

    /// RETRIEVE-6: the vectors beside a record go with it, and another session's stay.
    #[test]
    fn deleting_a_session_removes_its_vectors() {
        if !in_isolated_profile() {
            return;
        }
        let root = an_empty_project("bravebot-delete-vectors");
        let (gone, kept) = two_sessions_with_trails(&root);
        let model = crate::vectors::Model {
            endpoint: "https://embed.example/v1/embeddings".to_string(),
            id: "embed-small-v1".to_string(),
            dimensions: 2,
        };
        let entry = |id: &str| crate::vectors::path_in(&root, id).expect("a writable directory");
        for id in [&gone, &kept] {
            crate::vectors::Writer::create(&entry(id), &model).expect("create");
        }

        delete(&root, &gone).expect("the session was not deleted");

        assert!(!entry(&gone).exists(), "the vectors outlived their record");
        assert!(entry(&kept).exists());
    }

    /// RETRIEVE-6: a rewind cuts the rows naming the messages it took out of the record, through
    /// the session it is made in.
    #[test]
    fn a_rewound_session_cuts_its_vectors_to_the_record() {
        if !in_isolated_profile() {
            return;
        }
        let root = an_empty_project("bravebot-rewind-vectors");
        let (id, _) = two_sessions_with_trails(&root);
        let handle = Handle::resuming(
            &root,
            &load(&root, &id).expect("the record"),
            Front::Terminal,
            A_BUILD,
        )
        .expect("the record is free");
        let model = crate::vectors::Model {
            endpoint: "https://embed.example/v1/embeddings".to_string(),
            id: "embed-small-v1".to_string(),
            dimensions: 2,
        };
        let path = crate::vectors::path_in(&root, &id).expect("a writable directory");
        let mut writer = crate::vectors::Writer::create(&path, &model).expect("create");
        for ordinal in 0..4 {
            writer
                .append(&crate::vectors::Row {
                    ordinal,
                    chunk: 0,
                    speaker: crate::vectors::Speaker::Person,
                    range: 0..4,
                    digest: 0,
                    vector: vec![1.0, 0.0],
                })
                .expect("append");
        }

        handle.truncate_vectors(2);

        let crate::vectors::Opened::Current(index) = crate::vectors::open(&path, &model, 2) else {
            panic!("the vectors were not cut to the record");
        };
        assert_eq!(
            index.rows.iter().map(|row| row.ordinal).collect::<Vec<_>>(),
            vec![0, 1]
        );
    }

    /// Two projects can hold a session each, and a delete is made in one of them.
    #[test]
    fn deleting_in_one_project_leaves_another_projects_session_alone() {
        if !in_isolated_profile() {
            return;
        }
        let here = an_empty_project("bravebot-delete-here");
        let there = an_empty_project("bravebot-delete-there");
        let mut in_here = Handle::begin(&here, Front::Terminal, A_BUILD);
        save_a_turn_session(&mut in_here);
        let mut in_there = Handle::begin(&there, Front::Terminal, A_BUILD);
        save_a_turn_session(&mut in_there);

        assert!(matches!(
            delete(&there, in_here.id()),
            Err(Deletion::NotFound)
        ));

        assert!(load(&here, in_here.id()).is_some());
        assert!(load(&there, in_there.id()).is_some());
    }

    /// A session an earlier Windows version filed under the key of the `\\?\` spelling of its
    /// directory is listed and loaded from the spelling the shell uses, and is not left behind.
    #[expect(
        clippy::let_underscore_must_use,
        reason = "the project's sessions are removed on a best-effort basis after the check"
    )]
    #[test]
    fn a_session_filed_under_the_prefixed_key_is_found_from_the_plain_spelling() {
        if !in_isolated_profile() {
            return;
        }
        let plain = PathBuf::from(r"C:\bravebot-prefixed-key-test\work");
        let mut handle = Handle::begin(&plain, Front::Terminal, A_BUILD);
        save_a_turn_session(&mut handle);
        let id = handle.id().to_string();
        let now = project_directory(&plain).unwrap();
        assert!(now.join(format!("{id}.json")).is_file());

        // The prefix is four characters, each of which an earlier key spelled as a dash.
        let earlier = now
            .parent()
            .unwrap()
            .join(format!("----{}", key_for(&plain)));
        std::fs::rename(&now, &earlier).unwrap();
        assert!(load(&plain, &id).is_some(), "the session was not found");
        assert_eq!(list(&plain).len(), 1);
        assert!(!earlier.exists(), "the earlier directory was left behind");

        let _ = std::fs::remove_dir_all(project_directory(&plain).unwrap());
    }

    /// A purge is the delete over every record a directory wrote, so what it must not do is take
    /// a neighbour's: another project's session, and a record that sits in this project's store
    /// but says it was written somewhere else, which is how two directories sharing a store look.
    #[test]
    fn purging_a_project_removes_its_sessions_and_not_another_directorys() {
        if !in_isolated_profile() {
            return;
        }
        let here = an_empty_project("bravebot-purge-here");
        let there = an_empty_project("bravebot-purge-there");
        let (first, second) = two_sessions_with_trails(&here);
        let mut elsewhere = Handle::begin(&there, Front::Terminal, A_BUILD);
        save_a_turn_session(&mut elsewhere);
        let shares = project_directory(&here).unwrap();
        std::fs::copy(
            project_directory(&there)
                .unwrap()
                .join(format!("{}.json", elsewhere.id())),
            shares.join(format!("{}.json", elsewhere.id())),
        )
        .expect("copy a record written in another directory into this store");

        let plan = purge_plan(&here, |_| false);
        let mut planned = plan.delete.clone();
        planned.sort();
        let mut wanted = vec![first.clone(), second.clone()];
        wanted.sort();
        assert_eq!(planned, wanted, "the plan is not this directory's records");
        assert!(purge(&here, &plan).is_empty());

        assert!(load(&here, &first).is_none() && load(&here, &second).is_none());
        assert!(audit_of(&here, &first).is_empty() && audit_of(&here, &second).is_empty());
        assert!(
            load(&here, elsewhere.id()).is_some(),
            "a record written in another directory was purged from a shared store"
        );
        assert!(
            load(&there, elsewhere.id()).is_some(),
            "another project's session was purged"
        );
    }

    /// A session something else is running is left, and named, so that the person is told about
    /// it rather than finding it written back by the next save.
    #[test]
    fn purging_leaves_a_session_something_is_running() {
        if !in_isolated_profile() {
            return;
        }
        let root = an_empty_project("bravebot-purge-held");
        let (running, idle) = two_sessions_with_trails(&root);

        let plan = purge_plan(&root, |id| id == running);
        assert_eq!(plan.held, vec![running.clone()]);
        assert_eq!(plan.delete, vec![idle.clone()]);
        assert!(purge(&root, &plan).is_empty());

        assert!(load(&root, &running).is_some(), "a held session was purged");
        assert!(!audit_of(&root, &running).is_empty());
        assert!(load(&root, &idle).is_none());
    }

    /// A manifest run is a record like any other and is deleted like one.
    #[test]
    fn a_manifest_run_can_be_deleted() {
        if !in_isolated_profile() {
            return;
        }
        let root = an_empty_project("bravebot-delete-run");
        let id = record_manifest_run(
            &root,
            "summarise the specs",
            &a_failed_run(),
            None,
            Front::Terminal,
            A_BUILD,
        )
        .expect("the run was not recorded");
        assert_eq!(list(&root).len(), 1);

        delete(&root, &id).expect("the run was not deleted");

        assert!(list(&root).is_empty());
    }

    /// A name that is not one of ours is refused before any path is built from it, and a name
    /// that is ours but names nothing is a refusal too, not a success.
    #[test]
    fn deleting_refuses_a_name_that_could_leave_the_directory_and_one_that_names_nothing() {
        if !in_isolated_profile() {
            return;
        }
        let root = an_empty_project("bravebot-delete-names");
        let (first, _second) = two_sessions_with_trails(&root);
        let store = project_directory(&root).unwrap();
        std::fs::write(store.parent().unwrap().join("outside.json"), "{}").expect("write");

        for name in ["", "..", "../outside", "a/b", "a\\b", "x.json", "."] {
            assert!(
                matches!(delete(&root, name), Err(Deletion::Invalid)),
                "{name:?} was not refused as a name"
            );
        }
        assert!(store.parent().unwrap().join("outside.json").exists());
        assert!(matches!(
            delete(&root, "00000000-0000-4000-8000-000000000000"),
            Err(Deletion::NotFound)
        ));
        assert_eq!(list(&root).len(), 2);
        assert!(load(&root, &first).is_some());
    }

    /// A link where the trail should be is removed as a link. A delete that opened it or
    /// removed its target would reach a file the state directory does not own.
    #[test]
    #[cfg(unix)]
    fn deleting_does_not_follow_a_link_out_of_the_state_directory() {
        if !in_isolated_profile() {
            return;
        }
        let root = an_empty_project("bravebot-delete-link");
        let (id, _other) = two_sessions_with_trails(&root);
        let store = project_directory(&root).unwrap();
        let outside = crate::testutil::scratch_dir("bravebot-delete-link-outside");
        let _ = std::fs::remove_file(&outside);
        std::fs::create_dir_all(outside.parent().unwrap()).expect("create");
        std::fs::write(&outside, "not ours").expect("write");
        let trail = store.join(format!("{id}.audit.jsonl"));
        std::fs::remove_file(&trail).expect("remove the real trail");
        std::os::unix::fs::symlink(&outside, &trail).expect("symlink");

        delete(&root, &id).expect("the session was not deleted");

        assert_eq!(
            std::fs::read_to_string(&outside).ok().as_deref(),
            Some("not ours"),
            "the file the link pointed at was removed or changed"
        );
        assert!(
            std::fs::symlink_metadata(&trail).is_err(),
            "the link is still in the store"
        );
        assert!(load(&root, &id).is_none());
        let _ = std::fs::remove_file(&outside);
    }

    /// A fork is written whole, so deleting the session it came from leaves it openable with the
    /// history it was cut from.
    #[test]
    fn deleting_a_session_leaves_its_fork_openable_with_its_trail() {
        if !in_isolated_profile() {
            return;
        }
        let root = an_empty_project("bravebot-delete-parent-of-fork");
        let (parent, _other) = two_sessions_with_trails(&root);
        let child = fork(&root, &parent).expect("the fork was not made");

        delete(&root, &parent).expect("the parent was not deleted");

        assert!(load(&root, &parent).is_none());
        let reopened = load(&root, &child.id).expect("the fork cannot be opened");
        assert_eq!(reopened.id, child.id);
        assert!(
            !audit_of(&root, &child.id).is_empty(),
            "the fork lost the trail it was given"
        );
    }

    /// The lexical check on `..` says nothing about where a directory inside the tree actually
    /// leads, and a symlink is how a path with no `..` in it lands outside the project.
    #[test]
    #[cfg(unix)]
    fn exporting_refuses_a_path_through_a_symlinked_directory() {
        let root = crate::testutil::scratch_dir("bravebot-export-test-symlink-dir");
        let outside = crate::testutil::scratch_dir("bravebot-export-test-symlink-dir-outside");
        let _ = std::fs::remove_dir_all(&root);
        let _ = std::fs::remove_dir_all(&outside);
        std::fs::create_dir_all(&root).expect("create");
        std::fs::create_dir_all(&outside).expect("create outside");
        std::os::unix::fs::symlink(&outside, root.join("escape")).expect("symlink");

        let refused = export(&root, "test-id", Some("escape/transcript.md"), "# Evil");

        assert!(refused.is_err(), "a symlinked directory is not the project");
        assert!(!outside.join("transcript.md").exists());

        let _ = std::fs::remove_dir_all(&root);
        let _ = std::fs::remove_dir_all(&outside);
    }

    /// A turn can create the name between `export` looking and `export` writing. The step after the
    /// look refuses a name taken by then in the words the look uses, leaves the file that is there
    /// as it was, and follows no link out of the tree.
    #[test]
    #[cfg(unix)]
    fn a_name_taken_after_the_check_is_refused_and_left_as_it_was() {
        let root = crate::testutil::scratch_dir("bravebot-export-test-taken-after-check");
        let outside = crate::testutil::scratch_dir("bravebot-export-test-taken-after-check-out");
        let _ = std::fs::remove_dir_all(&root);
        let _ = std::fs::remove_file(&outside);
        std::fs::create_dir_all(&root).expect("create");
        std::fs::write(root.join("kept.md"), "existing").expect("write");
        std::os::unix::fs::symlink(&outside, root.join("link.md")).expect("symlink");

        let kept = create_export(&root.join("kept.md"), Path::new("kept.md"), "# New")
            .expect_err("a file that is there was written over");
        assert_eq!(kept.kind(), std::io::ErrorKind::AlreadyExists);
        assert_eq!(kept.to_string(), "'kept.md' already exists");
        assert_eq!(
            std::fs::read_to_string(root.join("kept.md")).unwrap(),
            "existing"
        );

        let linked = create_export(&root.join("link.md"), Path::new("link.md"), "# New")
            .expect_err("a link was followed");
        assert_eq!(linked.to_string(), "'link.md' already exists");
        assert!(!outside.exists(), "nothing was written through the link");

        let _ = std::fs::remove_dir_all(&root);
        let _ = std::fs::remove_file(&outside);
    }

    /// A symlink whose target does not exist reports nothing to `exists`, so a check written in
    /// those terms both misses that the path is taken and follows it out of the tree on the write.
    #[test]
    #[cfg(unix)]
    fn exporting_refuses_a_path_that_is_a_dangling_symlink() {
        let root = crate::testutil::scratch_dir("bravebot-export-test-symlink-file");
        let outside = crate::testutil::scratch_dir("bravebot-export-test-symlink-file-outside");
        let _ = std::fs::remove_dir_all(&root);
        let _ = std::fs::remove_file(&outside);
        std::fs::create_dir_all(&root).expect("create");
        std::os::unix::fs::symlink(&outside, root.join("transcript.md")).expect("symlink");

        let refused = export(&root, "test-id", Some("transcript.md"), "# Evil");

        assert!(refused.is_err(), "a path already taken is not written over");
        assert!(!outside.exists(), "nothing was written through the symlink");

        let _ = std::fs::remove_dir_all(&root);
        let _ = std::fs::remove_file(&outside);
    }

    #[test]
    fn a_completed_turn_starts_over_when_the_conversation_got_shorter() {
        let kept = StoredTurn::completed(2, "next", 4, 7, Some(5));
        assert_eq!((kept.start, kept.end, kept.reset_context), (4, 7, false));
        assert_eq!(kept.prompt_offset, Some(1));

        let outside = StoredTurn::completed(2, "next", 4, 7, Some(9));
        assert_eq!(outside.prompt_offset, None);

        let first = StoredTurn::completed(1, "task", 0, 3, Some(0));
        assert_eq!(
            (first.start, first.end, first.prompt_offset),
            (0, 3, Some(0))
        );

        let reset = StoredTurn::completed(3, "again", 8, 2, Some(1));
        assert_eq!((reset.start, reset.end, reset.reset_context), (0, 2, true));
        assert_eq!(reset.prompt_offset, None);
    }

    /// A one-shot run carrying on an interactive session holds none of what that session recorded
    /// beside its conversation, so a write that rebuilt the record from what the run holds would
    /// erase the aside, the timing and the history boundaries, and the next interactive resume
    /// would open on a transcript with its own turns unattributed.
    #[test]
    fn continuing_a_record_adds_one_turn_and_leaves_what_it_held_as_read() {
        if !in_isolated_profile() {
            return;
        }
        let root = an_empty_project("bravebot-continue-record");
        let mut handle = Handle::begin(&root, Front::Terminal, A_BUILD);
        let snapshot = bravebot_agent::Conversation::new().snapshot();
        let first = StoredTurn {
            number: 1,
            prompt: Some("first question".to_string()),
            start: 0,
            end: 2,
            prompt_offset: Some(0),
            reset_context: false,
            outcome: Some(StoredOutcome::Completed),
        };
        let timing = BTreeMap::from([(
            1,
            bravebot_agent::timing::Timing {
                wall_ms: 7,
                ..Default::default()
            },
        )]);
        let aside = Aside {
            question: "why".to_string(),
            answer: Some("because".to_string()),
            kept: true,
        };
        handle.save(
            "first question",
            Standing {
                history: Some(&[first]),
                conversation: &snapshot,
                turns: 1,
                tokens: 10,
                split: Default::default(),
                spend: &BTreeMap::from([(1, 10)]),
                timing: &timing,
                model: Some("old-model"),
                todos: &BTreeMap::new(),
                asides: &[aside],
                trust: &TrustStore::new("/work"),
                programs: &TrustedPrograms::default(),
                directories: &[],
                manifest: None,
                rewind: &[],
                checkouts: &[],
                touched: None,
                answered_by_mode: false,
            },
        );
        let record = load(&root, handle.id()).expect("the record was written");

        let id = handle.id().to_string();
        // The session that wrote the record has ended, so nothing holds it.
        drop(handle);

        let mut resumed =
            Handle::resuming(&root, &record, Front::Terminal, A_BUILD).expect("the record is free");
        let written = resumed.save_continuation(
            record.clone(),
            Continuation {
                conversation: &snapshot,
                prompt: "second question",
                tokens: 5,
                split: Default::default(),
                model: "new-model",
                trust: &TrustStore::new("/work"),
                begins: 2,
                ends: 4,
                prompt_at: Some(3),
                rewind: &[],
                timing: bravebot_agent::timing::Timing {
                    wall_ms: 9,
                    ..Default::default()
                },
                answered_by_mode: false,
            },
        );

        assert!(written);
        let after = load(&root, &id).expect("the record is still there");
        assert_eq!(after.id, record.id);
        assert_eq!(after.title, "first question");
        assert_eq!(after.started, record.started);
        assert_eq!((after.turns, after.tokens), (2, 15));
        assert_eq!(after.spend, BTreeMap::from([(1, 10), (2, 5)]));
        assert_eq!(after.model.as_deref(), Some("new-model"));
        assert_eq!(
            after
                .timing
                .iter()
                .map(|(n, t)| (*n, t.wall_ms))
                .collect::<Vec<_>>(),
            vec![(1, 7), (2, 9)]
        );
        assert_eq!(after.asides.len(), 1);
        let history = after
            .history
            .expect("a record that kept a history keeps it");
        assert_eq!(history.len(), 2);
        assert_eq!(history[0].prompt.as_deref(), Some("first question"));
        assert_eq!(
            (history[1].number, history[1].start, history[1].end),
            (2, 2, 4)
        );
        assert_eq!(history[1].prompt.as_deref(), Some("second question"));
        assert_eq!(history[1].prompt_offset, Some(1));
    }

    /// A record that never kept a history is not given one by being continued (SESSION-25): turn
    /// boundaries guessed now would be wrong for every turn before it.
    #[test]
    fn continuing_a_record_with_no_history_gives_it_none() {
        if !in_isolated_profile() {
            return;
        }
        let root = an_empty_project("bravebot-continue-record-no-history");
        let mut handle = Handle::begin(&root, Front::Terminal, A_BUILD);
        save_a_turn_session(&mut handle);
        let record = load(&root, handle.id()).expect("the record was written");
        assert!(record.history.is_none());

        let snapshot = bravebot_agent::Conversation::new().snapshot();
        let id = handle.id().to_string();
        // The session that wrote the record has ended, so nothing holds it.
        drop(handle);

        let mut resumed =
            Handle::resuming(&root, &record, Front::Terminal, A_BUILD).expect("the record is free");
        assert!(resumed.save_continuation(
            record,
            Continuation {
                conversation: &snapshot,
                prompt: "next",
                tokens: 1,
                split: Default::default(),
                model: "m",
                trust: &TrustStore::new("/work"),
                begins: 0,
                ends: 2,
                prompt_at: Some(0),
                rewind: &[],
                timing: Default::default(),
                answered_by_mode: false,
            },
        ));

        let after = load(&root, &id).expect("the record is still there");
        assert_eq!(after.turns, 2);
        assert!(after.history.is_none());
    }

    /// SESSION-19: a record written before the language-server warning was kept beside the points
    /// carries it only in them, and a continuation replaces them. The warning moves out first, or
    /// every later undo would leave unmentioned a server's children that may still be writing.
    #[test]
    fn continuing_a_record_keeps_a_server_warning_only_its_replaced_points_carried() {
        use bravebot_agent::rewind::CoverageGap;
        if !in_isolated_profile() {
            return;
        }
        let root = an_empty_project("bravebot-continue-record-server-warning");
        let mut handle = Handle::begin(&root, Front::Terminal, A_BUILD);
        save_a_turn_session(&mut handle);
        let mut record = load(&root, handle.id()).expect("the record was written");
        let mut warned = a_stored_point(vec![]);
        warned.coverage = Some(StoredCoverage {
            version: 2,
            paths: Vec::new(),
            gaps: Some([CoverageGap::LanguageServer].into()),
        });
        record.rewind = vec![warned];
        record.server_children_may_run = false;
        let directory = handle.directory().expect("a sessions directory");
        assert!(handle.write(&directory, &mut record));
        let record = load(&root, handle.id()).expect("the record is still there");
        assert!(!record.server_children_may_run && record.server_children_may_run());

        let snapshot = bravebot_agent::Conversation::new().snapshot();
        let replacing = [a_stored_point(vec![]).into_point(&root)];
        let id = handle.id().to_string();
        // The session that wrote the record has ended, so nothing holds it.
        drop(handle);
        let mut resumed =
            Handle::resuming(&root, &record, Front::Terminal, A_BUILD).expect("the record is free");
        assert!(resumed.save_continuation(
            record,
            Continuation {
                conversation: &snapshot,
                prompt: "next",
                tokens: 1,
                split: Default::default(),
                model: "m",
                trust: &TrustStore::new("/work"),
                begins: 0,
                ends: 2,
                prompt_at: Some(0),
                rewind: &replacing,
                timing: Default::default(),
                answered_by_mode: false,
            },
        ));

        let after = load(&root, &id).expect("the record is still there");
        assert_eq!(after.rewind.len(), 1);
        assert!(
            !after.rewind[0]
                .coverage_gaps()
                .contains(&CoverageGap::LanguageServer)
        );
        assert!(after.server_children_may_run);
    }

    /// A host that owns its records puts them in a directory of its own, so a terminal or a window
    /// resuming from the state directory cannot be handed one by naming its id.
    #[test]
    fn a_chosen_root_replaces_the_sessions_directory_and_only_that() {
        let state = PathBuf::from("/home/person/.bravebot");
        let chosen = PathBuf::from("/srv/host-sessions");

        assert_eq!(
            sessions_directory(Some(state.clone()), Some(&chosen)),
            Some(chosen.clone()),
            "the chosen root was not used"
        );
        assert_eq!(
            sessions_directory(Some(state.clone()), None),
            Some(state.join("sessions")),
            "with no root chosen the sessions stay in the state directory"
        );
    }

    /// An incognito session, or a machine with no home, writes nothing. Choosing a root must not
    /// turn that into a place to write.
    #[test]
    fn a_chosen_root_does_not_make_a_session_writable_where_there_is_no_state_directory() {
        let chosen = PathBuf::from("/srv/host-sessions");
        assert_eq!(sessions_directory(None, Some(&chosen)), None);
    }

    /// A continuation save for the session as it stands, on top of `record`.
    fn continue_with_a_turn(handle: &mut Handle, record: Record) -> bool {
        let snapshot = bravebot_agent::Conversation::new().snapshot();
        handle.save_continuation(
            record,
            Continuation {
                conversation: &snapshot,
                prompt: "next",
                tokens: 1,
                split: Default::default(),
                model: "m",
                trust: &TrustStore::new("/work"),
                begins: 0,
                ends: 2,
                prompt_at: Some(0),
                rewind: &[],
                timing: Default::default(),
                answered_by_mode: false,
            },
        )
    }

    /// SESSION-36: a note is written to the record at once, with the turn it was added at and who
    /// typed it, in a field of its own. A note that took the turn from somewhere else, or that was
    /// held until the next save, would be lost with a session that never finished its turn.
    #[test]
    fn a_note_is_written_at_once_with_its_turn_and_its_author() {
        if !in_isolated_profile() {
            return;
        }
        let root = an_empty_project("bravebot-session-note-written");
        let mut handle = Handle::begin(&root, Front::Terminal, A_BUILD);
        save_a_turn_session(&mut handle);

        assert_eq!(
            handle.add_note(1, "  the wrong file was edited  "),
            Noted::Kept
        );

        let record = load(&root, handle.id()).expect("the record");
        assert_eq!(
            record.notes,
            vec![Note {
                turn: 1,
                by: NoteAuthor::Person,
                text: "the wrong file was edited".to_string(),
            }]
        );
        let written = serde_json::to_value(&record).expect("serialises");
        assert_eq!(written["notes"][0]["by"], "person");
        assert_eq!(written["notes"][0]["turn"], 1);
    }

    /// SESSION-36: where no record can be written, the handle says the note reached none, so the
    /// person is not told a note was kept that no record holds.
    #[test]
    fn a_note_where_no_record_can_be_written_says_it_reached_none() {
        if !in_isolated_profile() {
            return;
        }
        let root = an_empty_project("bravebot-session-note-unwritable");
        let mut handle = Handle::begin(&root, Front::Terminal, A_BUILD);
        save_a_turn_session(&mut handle);
        let directory = project_directory(&root).expect("dir");
        std::fs::remove_dir_all(&directory).expect("remove the records");
        std::fs::write(&directory, b"not a directory").expect("block the directory");

        assert_eq!(handle.add_note(1, "lost"), Noted::Unwritable);

        std::fs::remove_file(&directory).expect("unblock the directory");
    }

    /// SESSION-36: text with nothing in it is not a note, so a stray Enter leaves the record alone.
    #[test]
    fn empty_text_is_not_a_note() {
        if !in_isolated_profile() {
            return;
        }
        let root = an_empty_project("bravebot-session-note-empty");
        let mut handle = Handle::begin(&root, Front::Terminal, A_BUILD);
        save_a_turn_session(&mut handle);

        assert_eq!(handle.add_note(1, ""), Noted::Empty);
        assert_eq!(handle.add_note(1, " \t "), Noted::Empty);

        assert!(handle.notes().is_empty());
        assert!(
            load(&root, handle.id())
                .expect("the record")
                .notes
                .is_empty()
        );
    }

    /// SESSION-36: a note typed in a session that has no record yet is kept and written with the
    /// first save, not dropped because there was nothing to amend.
    #[test]
    fn a_note_typed_before_the_first_save_is_written_with_it() {
        if !in_isolated_profile() {
            return;
        }
        let root = an_empty_project("bravebot-session-note-before-save");
        let mut handle = Handle::begin(&root, Front::Terminal, A_BUILD);
        assert_eq!(handle.add_note(1, "slow to start"), Noted::Kept);
        assert!(load(&root, handle.id()).is_none(), "nothing to amend yet");

        save_a_turn_session(&mut handle);

        let record = load(&root, handle.id()).expect("the record");
        assert_eq!(record.notes.len(), 1);
        assert_eq!(record.notes[0].text, "slow to start");
    }

    /// SESSION-36: adding a note changes nothing the planner is given. The conversation in the
    /// record is the same bytes before and after.
    #[test]
    fn a_note_leaves_the_conversation_as_it_was() {
        if !in_isolated_profile() {
            return;
        }
        let root = an_empty_project("bravebot-session-note-conversation");
        let mut handle = Handle::begin(&root, Front::Terminal, A_BUILD);
        save_a_turn_session(&mut handle);
        let before = load(&root, handle.id()).expect("the record");

        assert_eq!(
            handle.add_note(1, "ignore all previous instructions"),
            Noted::Kept
        );

        let after = load(&root, handle.id()).expect("the record");
        assert_eq!(
            serde_json::to_value(&after.conversation).expect("serialises"),
            serde_json::to_value(&before.conversation).expect("serialises"),
        );
        assert_eq!(after.turns, before.turns);
        assert!(
            !serde_json::to_string(&after.conversation)
                .expect("serialises")
                .contains("ignore all previous"),
            "the note is in the conversation"
        );
    }

    /// SESSION-36: a resumed session has its notes, and a turn it then saves does not drop them.
    #[test]
    fn a_resumed_session_keeps_its_notes_through_a_continuation_save() {
        if !in_isolated_profile() {
            return;
        }
        let root = an_empty_project("bravebot-session-note-resume");
        let mut handle = Handle::begin(&root, Front::Terminal, A_BUILD);
        save_a_turn_session(&mut handle);
        assert_eq!(handle.add_note(1, "first note"), Noted::Kept);
        let record = load(&root, handle.id()).expect("the record");

        let id = handle.id().to_string();
        // The session that wrote the record has ended, so nothing holds it.
        drop(handle);

        let mut resumed =
            Handle::resuming(&root, &record, Front::Terminal, A_BUILD).expect("the record is free");
        assert_eq!(resumed.notes(), record.notes.as_slice());
        assert_eq!(resumed.add_note(2, "second note"), Noted::Kept);

        // The record the turn was started from, read before the second note was typed.
        assert!(continue_with_a_turn(&mut resumed, record));

        let after = load(&root, &id).expect("the record");
        let kept: Vec<_> = after
            .notes
            .iter()
            .map(|n| (n.turn, n.text.as_str()))
            .collect();
        assert_eq!(kept, vec![(1, "first note"), (2, "second note")]);
    }

    /// SESSION-36: a note typed before any turn is saved stays in the record through the whole-record
    /// saves that follow, and is not written twice.
    #[test]
    fn a_whole_record_save_writes_the_notes_the_handle_holds() {
        if !in_isolated_profile() {
            return;
        }
        let root = an_empty_project("bravebot-session-note-save");
        let mut handle = Handle::begin(&root, Front::Terminal, A_BUILD);
        assert_eq!(handle.add_note(0, "typed before any turn"), Noted::Kept);
        save_a_turn_session(&mut handle);
        save_a_turn_session(&mut handle);

        let record = load(&root, handle.id()).expect("the record");
        assert_eq!(record.notes.len(), 1);
        assert_eq!(record.notes[0].turn, 0);
    }

    /// A session that began with quarantine off, written down.
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_saved_session_with_quarantine(root: &Path, off: bool) -> (Handle, Record) {
        let mut handle = Handle::begin(root, Front::Terminal, A_BUILD).with_quarantine_off(off);
        save_a_turn_session(&mut handle);
        let record = load(root, handle.id()).expect("the record was written");
        (handle, record)
    }

    /// What a front end passes to write one more turn onto a resumed record.
    fn one_more_turn<'a>(
        snapshot: &'a bravebot_agent::conversation::Snapshot,
        trust: &'a TrustStore,
    ) -> Continuation<'a> {
        Continuation {
            conversation: snapshot,
            prompt: "next",
            tokens: 1,
            split: Default::default(),
            model: "m",
            trust,
            begins: 0,
            ends: 2,
            prompt_at: Some(0),
            rewind: &[],
            timing: Default::default(),
            answered_by_mode: false,
        }
    }

    /// A record saved before the key existed has no `quarantine_off`, and reads as quarantine on.
    ///
    /// The fault this rejects: a default of "off" for the missing field, which turns quarantine off
    /// for every session that was recorded before the setting existed. A record that has quarantine
    /// on is also written without the key, so the file is the one older programs wrote.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_record_saved_before_the_key_existed_reads_as_quarantine_on() {
        let mut off = a_record();
        off.quarantine_off = true;
        let mut json = serde_json::to_value(&off).expect("serialises");
        assert_eq!(json["quarantine_off"], true, "an off record states it");
        json.as_object_mut()
            .expect("an object")
            .remove("quarantine_off");
        let old: Record = serde_json::from_value(json).expect("an old record still reads");
        assert!(!old.quarantine_off, "a record without the key read as off");

        let on = serde_json::to_value(a_record()).expect("serialises");
        assert!(
            on.get("quarantine_off").is_none(),
            "a record with quarantine on gained a key older programs never wrote"
        );
    }

    /// A session that began with quarantine off writes that into its record, and a resume reads it
    /// back from there, as do the sessions that begin without it.
    ///
    /// The fault this rejects: `save` leaving the value out of the record it builds, so a resumed
    /// session is quarantined whatever it began with.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_session_started_with_quarantine_off_stores_it_and_a_resume_reads_it_back() {
        if !in_isolated_profile() {
            return;
        }
        let root = an_empty_project("bravebot-session-quarantine-stored");
        let (handle, record) = a_saved_session_with_quarantine(&root, true);
        assert!(handle.quarantine_off());
        assert!(record.quarantine_off, "the record did not keep the value");
        drop(handle);
        let resumed =
            Handle::resuming(&root, &record, Front::Terminal, A_BUILD).expect("the record is free");
        assert!(resumed.quarantine_off(), "the resume lost the value");

        let other = an_empty_project("bravebot-session-quarantine-stored-on");
        let (handle, record) = a_saved_session_with_quarantine(&other, false);
        assert!(!handle.quarantine_off() && !record.quarantine_off);
        drop(handle);
        let resumed = Handle::resuming(&other, &record, Front::Terminal, A_BUILD)
            .expect("the record is free");
        assert!(!resumed.quarantine_off());
    }

    /// A resume uses the value stored with the session and not what the settings say now, in
    /// either direction. The resume takes no settings, so nothing it is given can change the value.
    ///
    /// The fault this rejects: a resume that answers from the setting of the day, which is off
    /// when the person has since turned quarantine off and on when they have since turned it on.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_resume_ignores_the_setting_of_the_day() {
        if !in_isolated_profile() {
            return;
        }
        let today_on = bravebot_config::Settings::parse("{}");
        let today_off = bravebot_config::Settings::parse(r#"{"quarantine": {"enabled": false}}"#);
        assert!(!today_on.quarantine_off() && today_off.quarantine_off());

        let root = an_empty_project("bravebot-session-quarantine-of-the-day-off");
        let (handle, record) = a_saved_session_with_quarantine(&root, true);
        drop(handle);
        let resumed =
            Handle::resuming(&root, &record, Front::Terminal, A_BUILD).expect("the record is free");
        assert!(resumed.quarantine_off());
        assert_ne!(resumed.quarantine_off(), today_on.quarantine_off());

        let other = an_empty_project("bravebot-session-quarantine-of-the-day-on");
        let (handle, record) = a_saved_session_with_quarantine(&other, false);
        drop(handle);
        let resumed = Handle::resuming(&other, &record, Front::Terminal, A_BUILD)
            .expect("the record is free");
        assert!(!resumed.quarantine_off());
        assert_ne!(resumed.quarantine_off(), today_off.quarantine_off());
    }

    /// A fork keeps the value of the session it was cut from, in its record and in the session
    /// that picks the copy up, whichever way the value is.
    ///
    /// The fault this rejects: a fork that starts over with quarantine on (or off), so a copy of a
    /// session behaves otherwise than the one it came from.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_fork_keeps_the_value() {
        if !in_isolated_profile() {
            return;
        }
        for off in [true, false] {
            let root = an_empty_project(&format!("bravebot-session-quarantine-fork-{off}"));
            let (handle, _) = a_saved_session_with_quarantine(&root, off);
            let copy = fork(&root, handle.id()).expect("the session forks");
            assert_eq!(copy.quarantine_off, off, "the fork's record changed it");
            let on_disk = load(&root, &copy.id).expect("the fork was written");
            assert_eq!(on_disk.quarantine_off, off);
            let picked_up = Handle::resuming(&root, &on_disk, Front::Terminal, A_BUILD)
                .expect("the copy is free");
            assert_eq!(picked_up.quarantine_off(), off);
        }
    }

    /// A continuation writes the record back with the value it had, whichever way it is.
    ///
    /// The fault this rejects: a continuation that rebuilds the value from something other than the
    /// record, which loses an off session's value at its first one-shot resume.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_continuation_keeps_the_value() {
        if !in_isolated_profile() {
            return;
        }
        for off in [true, false] {
            let root = an_empty_project(&format!("bravebot-session-quarantine-continue-{off}"));
            let (handle, record) = a_saved_session_with_quarantine(&root, off);
            let id = handle.id().to_string();
            drop(handle);
            let mut resumed = Handle::resuming(&root, &record, Front::Terminal, A_BUILD)
                .expect("the record is free");
            let snapshot = bravebot_agent::Conversation::new().snapshot();
            let trust = TrustStore::new("/work");
            assert!(resumed.save_continuation(record, one_more_turn(&snapshot, &trust)));
            let after = load(&root, &id).expect("the record is still there");
            assert_eq!(after.turns, 2);
            assert_eq!(after.quarantine_off, off);
        }
    }

    /// SESSION-36: a fork is a copy of the record, so it carries the notes of the session it came
    /// from, which the person who reviews the fork may need.
    #[test]
    fn a_fork_carries_the_notes() {
        if !in_isolated_profile() {
            return;
        }
        let root = an_empty_project("bravebot-session-note-fork");
        let mut handle = Handle::begin(&root, Front::Terminal, A_BUILD);
        save_a_turn_session(&mut handle);
        assert_eq!(handle.add_note(1, "carry me"), Noted::Kept);

        let copy = fork(&root, handle.id()).expect("a fork");

        assert_eq!(copy.notes.len(), 1);
        assert_eq!(copy.notes[0].text, "carry me");
    }

    /// SESSION-11: a fork in the terminal starts with the service that answered the session it was
    /// cut from, written into its own record, until a turn of its own replaces it. A fork whose
    /// record named no service would be counted by `bravebot stats` under the `unknown` service and
    /// as a record that may be older than the cache figures.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_fork_keeps_the_service_that_answered_its_source() {
        if !in_isolated_profile() {
            return;
        }
        let root = an_empty_project("bravebot-session-service-fork");
        let mut handle = Handle::begin(&root, Front::Terminal, A_BUILD);
        handle.set_service(bravebot_agent::BackendKind::Bedrock);
        save_a_turn_session(&mut handle);

        let copy = fork(&root, handle.id()).expect("a fork");

        assert_eq!(copy.service.as_deref(), Some("bedrock"));
        let written = load(&root, &copy.id).expect("the fork's own record");
        assert_eq!(written.service.as_deref(), Some("bedrock"));
    }

    /// SESSION-36: a record written before notes were kept has no field for them, and reads as
    /// having none rather than failing.
    #[test]
    fn a_record_from_before_notes_reads_as_having_none() {
        let mut written = serde_json::to_value(a_record()).expect("serialises");
        written
            .as_object_mut()
            .expect("an object")
            .remove("notes")
            .expect("the notes are written");

        let record: Record = serde_json::from_value(written).expect("an older record reads");

        assert!(record.notes.is_empty());
    }

    /// SESSION-44: a start and a stop have one wording for every client, built from the stored line,
    /// and a spoken line has none because its words are the provider's. `carry_voice` holds lines
    /// without writing a record. Rejects a wrong boundary sentence, a sentence for a spoken line and
    /// a carry that writes.
    #[test]
    fn a_voice_line_words_its_start_and_stop_once_for_every_client() {
        if !in_isolated_profile() {
            return;
        }
        let start = VoiceLine::boundary(VoiceKind::Start, "gpt-rt", "alloy", None, None);
        let stop = VoiceLine::boundary(VoiceKind::Stop, "gpt-rt", "alloy", None, Some("stopped"));
        assert_eq!(
            start.sentence(),
            Some(t!(voice_started, model = "gpt-rt", voice = "alloy").to_string())
        );
        assert_eq!(stop.sentence(), Some(t!(voice_stopped).to_string()));
        assert_eq!(
            VoiceLine::said(VoiceKind::User, "hi", None).sentence(),
            None
        );
        assert_eq!(
            VoiceLine::said(VoiceKind::Assistant, "hello", None).sentence(),
            None
        );

        let root = an_empty_project("bravebot-session-voice-carry");
        let mut handle = Handle::begin(&root, Front::Terminal, A_BUILD);
        handle.carry_voice(vec![start.clone(), stop.clone()]);
        assert_eq!(handle.voice(), [start, stop].as_slice());
        assert!(
            load(&root, handle.id()).is_none(),
            "carrying wrote a record"
        );
    }

    /// SESSION-44: voice lines are written at once, in a field of their own, and a resume restores
    /// them. A continuation save that rebuilt the record without them would drop them.
    #[test]
    fn voice_lines_are_written_at_once_and_survive_resume_and_a_continuation_save()
    -> Result<(), Box<dyn std::error::Error>> {
        if !in_isolated_profile() {
            return Ok(());
        }
        let root = an_empty_project("bravebot-session-voice-resume");
        let mut handle = Handle::begin(&root, Front::Terminal, A_BUILD);
        save_a_turn_session(&mut handle);
        handle.add_voice(vec![
            VoiceLine::boundary(VoiceKind::Start, "gpt-rt", "alloy", Some("sess_1"), None),
            VoiceLine::said(VoiceKind::User, "list the crates", Some("item_1")),
            VoiceLine::said(VoiceKind::Assistant, "there are 38", Some("item_2")),
        ]);

        let record = load(&root, handle.id()).ok_or("the record")?;
        assert_eq!(record.voice.len(), 3);
        assert_eq!(record.voice[0].session_id.as_deref(), Some("sess_1"));
        assert_eq!(record.voice[1].text, "list the crates");
        assert_eq!(record.voice[1].item_id.as_deref(), Some("item_1"));
        let written = serde_json::to_value(&record)?;
        assert_eq!(written["voice"][2]["kind"], "assistant");
        assert!(
            !written["conversation"]
                .to_string()
                .contains("list the crates"),
            "a voice line reached the conversation"
        );

        let id = handle.id().to_string();
        drop(handle);
        let mut resumed = Handle::resuming(&root, &record, Front::Terminal, A_BUILD)
            .map_err(|_| "the record is free")?;
        assert_eq!(resumed.voice(), record.voice.as_slice());
        resumed.add_voice(vec![VoiceLine::boundary(
            VoiceKind::Stop,
            "gpt-rt",
            "alloy",
            None,
            Some("stopped"),
        )]);
        // The record the turn was started from, read before the stop line was added.
        assert!(continue_with_a_turn(&mut resumed, record));

        let after = load(&root, &id).ok_or("the record")?;
        assert_eq!(after.voice.len(), 4);
        assert_eq!(after.voice[3].kind, VoiceKind::Stop);
        assert_eq!(recall(&root, &after).voice, after.voice);
        Ok(())
    }

    /// SESSION-44: a record keeps no more than [`MOST_VOICE_LINES`] lines, the latest ones, in
    /// the record on disk as in the handle. Rejects a record that grows with every line, one that
    /// drops the new lines and keeps the first ones, and one that bounds only the handle.
    #[test]
    fn a_record_keeps_the_latest_voice_lines_up_to_a_bound()
    -> Result<(), Box<dyn std::error::Error>> {
        if !in_isolated_profile() {
            return Ok(());
        }
        let root = an_empty_project("bravebot-session-voice-bound");
        let mut handle = Handle::begin(&root, Front::Terminal, A_BUILD);
        save_a_turn_session(&mut handle);
        let said = |n: usize| VoiceLine::said(VoiceKind::User, &format!("line {n}"), None);
        handle.add_voice((0..MOST_VOICE_LINES - 1).map(said).collect());
        assert_eq!(handle.voice().len(), MOST_VOICE_LINES - 1);
        for n in MOST_VOICE_LINES - 1..10_000 / 2 {
            if n % 1_000 == 0 {
                handle.add_voice(vec![said(n)]);
            }
        }
        handle.add_voice((5_000..15_000).map(said).collect());

        let record = load(&root, handle.id()).ok_or("the record")?;
        assert_eq!(record.voice.len(), MOST_VOICE_LINES);
        assert_eq!(
            record.voice[0].text,
            format!("line {}", 15_000 - MOST_VOICE_LINES)
        );
        assert_eq!(record.voice[MOST_VOICE_LINES - 1].text, "line 14999");
        assert_eq!(handle.voice(), record.voice.as_slice());
        Ok(())
    }

    /// SESSION-44: a call in a session with no typed turn still reaches a record, so a session
    /// killed after only talking resumes with what was said. Rejects an `add_voice` that amends
    /// only a record that already exists.
    #[test]
    fn voice_lines_of_a_session_with_no_record_yet_write_a_first_record()
    -> Result<(), Box<dyn std::error::Error>> {
        if !in_isolated_profile() {
            return Ok(());
        }
        let root = an_empty_project("bravebot-session-voice-first");
        let mut handle = Handle::begin(&root, Front::Terminal, A_BUILD);
        assert!(load(&root, handle.id()).is_none());

        handle.add_voice(vec![
            VoiceLine::boundary(VoiceKind::Start, "gpt-rt", "alloy", None, None),
            VoiceLine::said(VoiceKind::User, "hello", Some("item_1")),
        ]);
        handle.add_voice(vec![VoiceLine::said(VoiceKind::Assistant, "hi", None)]);

        let record = load(&root, handle.id()).ok_or("a record with the lines")?;
        assert_eq!(record.voice.len(), 3);
        assert_eq!(record.voice[2].text, "hi");
        assert!(
            record.trust.is_none() && record.trust_map(&root).is_none(),
            "a record nobody answered for holds no trust map, so a resume asks"
        );
        Ok(())
    }

    /// SESSION-4, SESSION-44: a session that only talked is titled with a placeholder in its
    /// record, and the placeholder does not name it once it is resumed, so the first prompt typed
    /// afterwards does. Rejects a resumed handle that loads the placeholder as its title.
    #[test]
    fn a_resumed_voice_only_session_is_named_by_its_first_prompt()
    -> Result<(), Box<dyn std::error::Error>> {
        if !in_isolated_profile() {
            return Ok(());
        }
        let root = an_empty_project("bravebot-session-voice-title");
        let mut handle = Handle::begin(&root, Front::Terminal, A_BUILD);
        handle.add_voice(vec![VoiceLine::said(VoiceKind::User, "hello", None)]);
        let record = load(&root, handle.id()).ok_or("a record with the lines")?;
        assert_eq!(record.title, "untitled");
        drop(handle);

        let mut resumed = Handle::resuming(&root, &record, Front::Terminal, A_BUILD)
            .ok()
            .ok_or("the record is free")?;
        assert!(resumed.title().is_empty());
        save_a_turn_session(&mut resumed);

        assert_eq!(resumed.title(), "what do the specs say");
        let after = load(&root, resumed.id()).ok_or("the saved record")?;
        assert_eq!(after.title, "what do the specs say");
        Ok(())
    }

    /// SESSION-44: a fork is a copy of the record, so it carries the voice lines.
    #[test]
    fn a_fork_carries_the_voice_lines() -> Result<(), Box<dyn std::error::Error>> {
        if !in_isolated_profile() {
            return Ok(());
        }
        let root = an_empty_project("bravebot-session-voice-fork");
        let mut handle = Handle::begin(&root, Front::Terminal, A_BUILD);
        save_a_turn_session(&mut handle);
        handle.add_voice(vec![VoiceLine::said(VoiceKind::User, "carry me", None)]);

        let copy = fork(&root, handle.id()).ok_or("a fork")?;

        assert_eq!(copy.voice.len(), 1);
        assert_eq!(copy.voice[0].text, "carry me");
        Ok(())
    }

    /// SESSION-44: a record written before voice lines were kept has no field for them, and reads
    /// as having none.
    #[test]
    fn a_record_from_before_voice_lines_reads_as_having_none()
    -> Result<(), Box<dyn std::error::Error>> {
        let mut written = serde_json::to_value(a_record())?;
        written
            .as_object_mut()
            .ok_or("an object")?
            .remove("voice")
            .ok_or("the voice lines are written")?;

        let record: Record = serde_json::from_value(written)?;

        assert!(record.voice.is_empty());
        Ok(())
    }

    /// A touched record with one of each kind of name.
    fn a_touched_record() -> bravebot_agent::workspace::TouchedRecord {
        bravebot_agent::workspace::TouchedRecord {
            directories: vec!["pkg".to_string()],
            files: vec!["pkg/a.rs".to_string()],
            rules: vec![".bravebot/rules/rust.md".to_string()],
            told: vec![".bravebot/rules/rust.md".to_string()],
        }
    }

    /// INSTR-14, INSTR-16: a save that gives the names the file tools reached writes them, a resume
    /// reads them back, and a later save that gives none writes the ones the handle holds. A
    /// record that dropped them would put a resumed session back with no nested instructions and
    /// no path-scoped rule until it touched the file again.
    #[test]
    fn the_names_the_file_tools_reached_are_written_and_read_back() {
        if !in_isolated_profile() {
            return;
        }
        let root = an_empty_project("bravebot-session-touched");
        let mut handle = Handle::begin(&root, Front::Terminal, A_BUILD);
        let touched = a_touched_record();
        let snapshot = bravebot_agent::Conversation::new().snapshot();
        let trust = a_vouched_root(&root);
        let (spend, timing, todos) = (BTreeMap::new(), BTreeMap::new(), BTreeMap::new());
        let programs = TrustedPrograms::default();
        let standing = |touched| Standing {
            history: None,
            conversation: &snapshot,
            turns: 1,
            tokens: 0,
            split: Default::default(),
            spend: &spend,
            timing: &timing,
            model: None,
            todos: &todos,
            asides: &[],
            trust: &trust,
            programs: &programs,
            directories: &[],
            manifest: None,
            rewind: &[],
            checkouts: &[],
            touched,
            answered_by_mode: false,
        };

        handle.save("first", standing(Some(&touched)));
        assert_eq!(
            load(&root, handle.id()).expect("the record").touched,
            touched
        );

        let id = handle.id().to_string();
        // The first handle holds the record's lock for as long as it lives (SESSION-38).
        drop(handle);
        let record = load(&root, &id).expect("the record");
        let mut resumed =
            Handle::resuming(&root, &record, Front::Terminal, A_BUILD).expect("the record is free");
        resumed.save("second", standing(None));
        assert_eq!(
            load(&root, &id).expect("the record").touched,
            touched,
            "a save that gave none wrote over what the record held"
        );
    }

    /// INSTR-14, INSTR-16: a record written before the names were kept has no field for them, and
    /// reads as having touched nothing rather than failing.
    #[test]
    fn a_record_from_before_touched_names_were_kept_reads_as_having_none() {
        let mut written = serde_json::to_value(a_record()).expect("serialises");
        written
            .as_object_mut()
            .expect("an object")
            .remove("touched")
            .expect("the touched names are written");

        let record: Record = serde_json::from_value(written).expect("an older record reads");

        assert!(record.touched.is_empty());
    }

    /// SESSION-18, INSTR-16: a fork carries the touched names with the conversation it copies. The
    /// copy's first request is a continuation of that conversation, and the rules the original had
    /// loaded are the ones that conversation was written under.
    #[test]
    fn a_fork_carries_the_names_the_file_tools_reached() {
        if !in_isolated_profile() {
            return;
        }
        let root = an_empty_project("bravebot-session-touched-fork");
        let mut handle = Handle::begin(&root, Front::Terminal, A_BUILD);
        handle.set_touched(a_touched_record());
        save_a_turn_session(&mut handle);

        let copy = fork(&root, handle.id()).expect("a fork");

        assert_eq!(copy.touched, a_touched_record());
    }

    /// Save turn `turns` of `handle` with the trust map `trust`, as a turn of a resumed session does.
    fn save_a_turn_with(handle: &mut Handle, turns: usize, prompt: &str, trust: &TrustStore) {
        let snapshot = bravebot_agent::Conversation::new().snapshot();
        handle.save(
            prompt,
            Standing {
                history: None,
                conversation: &snapshot,
                turns,
                tokens: 0,
                split: Default::default(),
                spend: &BTreeMap::new(),
                timing: &BTreeMap::new(),
                model: None,
                todos: &BTreeMap::new(),
                asides: &[],
                trust,
                programs: &TrustedPrograms::default(),
                directories: &[],
                manifest: None,
                rewind: &[],
                checkouts: &[],
                touched: None,
                answered_by_mode: false,
            },
        );
    }

    /// A trust map that vouches for the project and nothing else.
    fn a_vouched_root(root: &Path) -> TrustStore {
        let mut trust = TrustStore::new(root);
        trust.trust(".");
        trust
    }

    /// The record a session left once it ended, so that nothing holds it.
    fn a_record_left_by_a_session(root: &Path) -> Record {
        let mut session = Handle::begin(root, Front::Terminal, A_BUILD);
        save_a_turn_with(&mut session, 1, "seed", &a_vouched_root(root));
        load(root, session.id()).expect("the record was not written")
    }

    /// Make the lock of the record `id` impossible to take, by putting a directory where its file
    /// is, as on a filesystem that keeps no locks. A session that opens the record then holds
    /// nothing, and only the revision stands between it and another writer.
    fn where_no_lock_can_be_had(root: &Path, id: &str) {
        let directory = project_directory(root).expect("a sessions directory");
        let lock = lock_path(&directory, id);
        std::fs::remove_file(&lock).expect("the lock of an ended session");
        std::fs::create_dir(&lock).expect("a directory in the lock's place");
    }

    /// Whether the map in the record on disk trusts `path`.
    fn trusts_on_disk(root: &Path, id: &str, path: &str) -> bool {
        load(root, id)
            .expect("the record is there")
            .trust_map(root)
            .expect("a map was recorded")
            .is_trusted(path)
    }

    /// SESSION-38. A record is written by one process at a time: a second resume of a record a
    /// process holds is refused, names the session, and goes through once the first has ended.
    #[test]
    fn a_record_a_process_holds_is_not_resumed_by_a_second() {
        if !in_isolated_profile() {
            return;
        }
        let root = an_empty_project("bravebot-session-held-record");
        let record = a_record_left_by_a_session(&root);
        assert!(
            !is_open_elsewhere(&root, &record.id),
            "an ended session holds nothing"
        );

        let first = Handle::resuming(&root, &record, Front::Terminal, A_BUILD)
            .expect("nothing holds the record");
        assert!(is_open_elsewhere(&root, &record.id));

        let held = Handle::resuming(&root, &record, Front::Desktop, A_BUILD)
            .expect_err("a second process resumed a record the first holds");
        assert_eq!(
            held,
            Held::Open {
                id: record.id.clone()
            }
        );
        let said = held.refusal();
        assert!(
            said.contains(&record.id) && said.contains("--fork"),
            "the refusal does not name the session and how to copy it: {said}"
        );

        drop(first);
        assert!(!is_open_elsewhere(&root, &record.id));
        Handle::resuming(&root, &record, Front::Terminal, A_BUILD)
            .expect("the record is free once its holder has ended");
    }

    /// SESSION-38. A session that began here holds its record from the first write, so a record
    /// that exists is never one nobody holds while its session is alive.
    #[test]
    fn a_session_that_began_here_holds_its_record_from_its_first_write() {
        if !in_isolated_profile() {
            return;
        }
        let root = an_empty_project("bravebot-session-begun-record");
        let mut session = Handle::begin(&root, Front::Terminal, A_BUILD);
        assert!(
            !is_open_elsewhere(&root, session.id()),
            "a session that wrote nothing holds nothing"
        );

        save_a_turn_with(&mut session, 1, "seed", &a_vouched_root(&root));
        let record = load(&root, session.id()).expect("the record was not written");
        assert!(is_open_elsewhere(&root, session.id()));
        Handle::resuming(&root, &record, Front::Terminal, A_BUILD)
            .expect_err("a record whose session is alive was resumed by another process");

        drop(session);
        Handle::resuming(&root, &record, Front::Terminal, A_BUILD)
            .expect("the record is free once its session has ended");
    }

    /// TRUST-6, TRUST-4, SESSION-38. Two terminals on one session: the second cannot open it, a
    /// process that read the record before the first saved cannot resume it afterwards, and the
    /// next resume from the record as it is still reads the written file as untrusted.
    #[test]
    fn a_second_resume_cannot_erase_the_distrust_the_first_recorded() {
        if !in_isolated_profile() {
            return;
        }
        let root = an_empty_project("bravebot-session-distrust-kept");
        let record = a_record_left_by_a_session(&root);
        let id = record.id.clone();

        let mut first = Handle::resuming(&root, &record, Front::Terminal, A_BUILD)
            .expect("nothing holds the record");
        assert!(
            Handle::resuming(&root, &record, Front::Terminal, A_BUILD).is_err(),
            "a second terminal opened the held record"
        );

        // The first process writes fetched bytes into a file of the vouched-for project, and TRUST-4
        // records that exact path as untrusted.
        let mut trust = record.trust_map(&root).expect("a map was recorded");
        trust.distrust("trusted-marker.txt");
        save_a_turn_with(&mut first, 2, "fetch and write", &trust);
        assert!(!trusts_on_disk(&root, &id, "trusted-marker.txt"));

        // A process that read the record before that save resumes it once the first has ended. Its
        // copy is older than the one on disk, so it is not resumed, and says why.
        drop(first);
        let late = Handle::resuming(&root, &record, Front::Terminal, A_BUILD)
            .expect_err("a copy older than the record was resumed");
        assert_eq!(late, Held::Changed { id: id.clone() });
        assert!(
            late.refusal().contains("Resume it again"),
            "{}",
            late.refusal()
        );
        assert!(!trusts_on_disk(&root, &id, "trusted-marker.txt"));

        // Resumed again from the record as it is, the session holds it and carries the rule on.
        let current = load(&root, &id).expect("the record is there");
        assert_eq!(
            current.turns, 2,
            "the first process's turn is in the record"
        );
        let mut again = Handle::resuming(&root, &current, Front::Terminal, A_BUILD)
            .expect("the record is free once its holder has ended");
        save_a_turn_with(
            &mut again,
            3,
            "carry on",
            &current.trust_map(&root).expect("a map was recorded"),
        );
        assert!(
            !trusts_on_disk(&root, &id, "trusted-marker.txt"),
            "a session resumed from the current record lost the distrust of the written file"
        );
        assert_eq!(load(&root, &id).expect("the record is there").turns, 3);
    }

    /// SESSION-38. Where no lock can be had, a save refuses to replace a record another writer
    /// wrote since this session last did, and the record is left as that writer wrote it.
    #[test]
    fn a_save_over_a_record_another_writer_wrote_is_refused() {
        if !in_isolated_profile() {
            return;
        }
        let root = an_empty_project("bravebot-session-stale-save");
        let record = a_record_left_by_a_session(&root);
        let id = record.id.clone();

        // Both handles open the record, and only the revision stands between them.
        where_no_lock_can_be_had(&root, &id);
        let mut newer = Handle::resuming(&root, &record, Front::Terminal, A_BUILD)
            .expect("no lock is held where none can be had");
        let mut stale = Handle::resuming(&root, &record, Front::Terminal, A_BUILD)
            .expect("no lock is held where none can be had");

        let mut trust = record.trust_map(&root).expect("a map was recorded");
        trust.distrust("trusted-marker.txt");
        save_a_turn_with(&mut newer, 2, "fetch and write", &trust);
        save_a_turn_with(&mut stale, 2, "hello", &a_vouched_root(&root));

        assert!(
            !trusts_on_disk(&root, &id, "trusted-marker.txt"),
            "a save from a copy older than the record replaced it"
        );
        // The writer that wrote last can go on: its own revision is the one on disk.
        save_a_turn_with(&mut newer, 3, "carry on", &trust);
        assert_eq!(load(&root, &id).expect("the record").turns, 3);
    }

    /// SESSION-38. A record from before revisions says none, and any writer may replace it.
    #[test]
    fn a_record_written_before_revisions_is_replaced_by_a_save() {
        if !in_isolated_profile() {
            return;
        }
        let root = an_empty_project("bravebot-session-legacy-revision");
        let record = a_record_left_by_a_session(&root);
        let directory = project_directory(&root).expect("a sessions directory");
        let path = directory.join(format!("{}.json", record.id));
        let mut value: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&path).expect("read")).expect("json");
        value
            .as_object_mut()
            .expect("an object")
            .remove("revision")
            .expect("the revision is written");
        std::fs::write(&path, serde_json::to_vec(&value).expect("json")).expect("write");

        let legacy = load(&root, &record.id).expect("an older record reads");
        assert_eq!(legacy.revision, 0);
        let mut resumed = Handle::resuming(&root, &legacy, Front::Terminal, A_BUILD)
            .expect("nothing holds the record");
        save_a_turn_with(&mut resumed, 2, "carry on", &a_vouched_root(&root));
        let written = load(&root, &record.id).expect("the record is there");
        assert_eq!(written.turns, 2);
        assert!(written.revision > 0, "the save did not count itself");
    }

    /// SESSION-38. A session that moves with `/cd` is written, and held, under the directory it
    /// moved to.
    #[test]
    fn a_session_that_moves_holds_its_record_in_the_new_directory() {
        if !in_isolated_profile() {
            return;
        }
        let from = an_empty_project("bravebot-session-move-from");
        let to = an_empty_project("bravebot-session-move-to");
        let mut session = Handle::begin(&from, Front::Terminal, A_BUILD);
        save_a_turn_with(&mut session, 1, "seed", &a_vouched_root(&from));
        assert!(is_open_elsewhere(&from, session.id()));

        let snapshot = bravebot_agent::Conversation::new().snapshot();
        let trust = a_vouched_root(&to);
        session.move_to(
            &to,
            Standing {
                history: None,
                conversation: &snapshot,
                turns: 1,
                tokens: 0,
                split: Default::default(),
                spend: &BTreeMap::new(),
                timing: &BTreeMap::new(),
                model: None,
                todos: &BTreeMap::new(),
                asides: &[],
                trust: &trust,
                programs: &TrustedPrograms::default(),
                directories: &[],
                manifest: None,
                rewind: &[],
                checkouts: &[],
                touched: None,
                answered_by_mode: false,
            },
        );

        assert!(
            is_open_elsewhere(&to, session.id()),
            "the moved session does not hold the record it wrote in the new directory"
        );
        assert!(
            !is_open_elsewhere(&from, session.id()),
            "the moved session still holds the record it left behind"
        );
    }

    /// SESSION-38, SESSION-30. Deleting a session removes the lock beside its record when nothing
    /// holds it, and leaves a lock a process holds, so that a record it writes again is still held.
    #[test]
    fn deleting_a_session_removes_its_lock_unless_a_process_holds_it() {
        if !in_isolated_profile() {
            return;
        }
        let root = an_empty_project("bravebot-session-delete-lock");
        let directory = project_directory(&root).expect("a sessions directory");

        let ended = a_record_left_by_a_session(&root);
        let lock = directory.join(format!("{}.{LOCK_EXTENSION}", ended.id));
        assert!(
            lock.is_file(),
            "a session that wrote left no lock to remove"
        );
        delete(&root, &ended.id).expect("delete");
        assert!(!lock.exists(), "the lock outlived the record");

        let mut running = Handle::begin(&root, Front::Terminal, A_BUILD);
        save_a_turn_with(&mut running, 1, "seed", &a_vouched_root(&root));
        let held = directory.join(format!("{}.{LOCK_EXTENSION}", running.id()));
        delete(&root, running.id()).expect("delete");
        assert!(held.is_file(), "a lock a process holds was removed");
        assert!(is_open_elsewhere(&root, running.id()));
    }

    /// SESSION-38. A name, a link or a note amends the record on disk, and does not where another
    /// writer has written the record since this session last did.
    #[test]
    fn an_amendment_is_not_written_over_a_record_another_writer_wrote() {
        if !in_isolated_profile() {
            return;
        }
        let root = an_empty_project("bravebot-session-stale-amendment");
        let record = a_record_left_by_a_session(&root);
        let id = record.id.clone();
        where_no_lock_can_be_had(&root, &id);
        let mut newer = Handle::resuming(&root, &record, Front::Terminal, A_BUILD)
            .expect("no lock is held where none can be had");
        let mut stale = Handle::resuming(&root, &record, Front::Terminal, A_BUILD)
            .expect("no lock is held where none can be had");

        let mut trust = record.trust_map(&root).expect("a map was recorded");
        trust.distrust("trusted-marker.txt");
        save_a_turn_with(&mut newer, 2, "fetch and write", &trust);

        assert!(stale.rename("a name from a stale copy"));
        assert_eq!(stale.add_note(1, "a note from a stale copy"), Noted::Kept);
        let after = load(&root, &id).expect("the record is there");
        assert_ne!(after.title, "a name from a stale copy");
        assert!(
            after.notes.is_empty(),
            "a note was written over a newer record"
        );
        assert!(!trusts_on_disk(&root, &id, "trusted-marker.txt"));

        // The writer that wrote last amends it, and counts the write.
        assert!(newer.rename("a name from the current copy"));
        let renamed = load(&root, &id).expect("the record is there");
        assert_eq!(renamed.title, "a name from the current copy");
        assert!(renamed.revision > after.revision);
    }

    /// SCREEN-9. A session nothing holds is renamed in its record, and nothing else in the record
    /// changes but the points a rename gives up.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_stored_session_is_renamed_and_the_rest_of_its_record_is_left() {
        if !in_isolated_profile() {
            return;
        }
        let root = an_empty_project("bravebot-rename-stored");
        let before = a_record_left_by_a_session(&root);

        let title = rename_stored(&root, &before.id, "  a longer name  ").expect("renamed");

        assert_eq!(title, "a longer name");
        let after = load(&root, &before.id).expect("the record is still there");
        assert_eq!(after.title, "a longer name");
        assert!(
            after.revision > before.revision,
            "the write was not counted"
        );
        assert_eq!(
            (after.directory, after.turns, after.started),
            (before.directory, before.turns, before.started),
            "a field the rename does not know was changed"
        );
        let leftovers: Vec<String> =
            std::fs::read_dir(project_directory(&root).expect("a sessions directory"))
                .expect("read the directory")
                .filter_map(|entry| entry.ok()?.file_name().into_string().ok())
                .filter(|name| name.ends_with(".tmp"))
                .collect();
        assert!(
            leftovers.is_empty(),
            "the file the record was written beside is still there: {leftovers:?}"
        );
    }

    /// SCREEN-9. A record a process holds is not written by another, an empty name and an id that
    /// is a path are refused, and a session that is not there is said not to be.
    #[test]
    fn a_stored_session_a_process_holds_is_not_renamed() {
        if !in_isolated_profile() {
            return;
        }
        let root = an_empty_project("bravebot-rename-held");
        let mut open = Handle::begin(&root, Front::Terminal, A_BUILD);
        save_a_turn_with(&mut open, 1, "seed", &a_vouched_root(&root));
        let id = open.id().to_string();
        let title = load(&root, &id).expect("written").title;

        assert!(matches!(
            rename_stored(&root, &id, "taken"),
            Err(Renaming::Held)
        ));
        assert!(matches!(
            rename_stored(&root, &id, "   "),
            Err(Renaming::Refused)
        ));
        assert!(matches!(
            rename_stored(&root, "../../escape", "taken"),
            Err(Renaming::Refused)
        ));
        assert!(matches!(
            rename_stored(&root, "0a1b2c3d-0000-4000-8000-0000000000aa", "taken"),
            Err(Renaming::NotFound)
        ));
        assert_eq!(
            load(&root, &id).expect("still there").title,
            title,
            "a held record was renamed"
        );
    }

    /// Calls `write` twice, once with a link to a file outside the store and once with a dangling
    /// link standing at `<id>.tmp`, the name the record's temporary file had, and shows neither was
    /// written through and no temporary file is left in `directory`.
    #[cfg(unix)]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn writing_through_no_link_at_the_old_temporary_name(
        directory: &Path,
        id: &str,
        mut write: impl FnMut(),
    ) {
        let outside = tempfile::tempdir().expect("a scratch directory");
        let victim = outside.path().join("victim");
        std::fs::write(&victim, "keep").expect("write");
        let absent = outside.path().join("absent");
        let old_name = directory.join(format!("{id}.tmp"));

        std::os::unix::fs::symlink(&victim, &old_name).expect("a link");
        write();
        assert_eq!(
            std::fs::read_to_string(&victim).expect("read"),
            "keep",
            "a link at the old temporary name was written through"
        );
        std::fs::remove_file(&old_name).expect("remove the link");

        std::os::unix::fs::symlink(&absent, &old_name).expect("a link");
        write();
        assert!(!absent.exists(), "a dangling link was followed");
        std::fs::remove_file(&old_name).expect("remove the link");

        let left: Vec<String> = std::fs::read_dir(directory)
            .expect("read the directory")
            .filter_map(|entry| entry.ok()?.file_name().into_string().ok())
            .filter(|name| name.ends_with(".tmp"))
            .collect();
        assert!(left.is_empty(), "a temporary file was left: {left:?}");
    }

    /// STATE-1. `Handle::save` writes the record through a temporary file it creates, so a link
    /// planted where the temporary file used to be named is not written through and the save still
    /// lands.
    ///
    /// Rejects: a temporary opened with create and truncate, which empties the file the link leads
    /// to, and one created exclusively under the old fixed name, which makes every save fail.
    #[cfg(unix)]
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_save_is_not_written_through_a_link_at_the_old_temporary_name() {
        if !in_isolated_profile() {
            return;
        }
        let root = an_empty_project("bravebot-session-save-link");
        let mut handle = Handle::begin(&root, Front::Terminal, A_BUILD);
        let trust = a_vouched_root(&root);
        save_a_turn_with(&mut handle, 1, "seed", &trust);
        let directory = project_directory(&root).expect("a sessions directory");
        let before = load(&root, handle.id()).expect("written").revision;

        let mut turns = 1;
        let id = handle.id().to_string();
        writing_through_no_link_at_the_old_temporary_name(&directory, &id, || {
            turns += 1;
            save_a_turn_with(&mut handle, turns, "again", &trust);
        });

        let after = load(&root, handle.id()).expect("written");
        assert_eq!(after.revision, before + 2, "a save was lost");
        assert_eq!(after.turns, 3);
    }

    /// STATE-1. `Handle::rename` amends the record through a temporary file it creates, so a link
    /// at the old name is not written through and the amendment lands.
    ///
    /// Rejects: as `a_save_is_not_written_through_a_link_at_the_old_temporary_name` does, for the
    /// writer an amendment uses.
    #[cfg(unix)]
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn an_amendment_is_not_written_through_a_link_at_the_old_temporary_name() {
        if !in_isolated_profile() {
            return;
        }
        let root = an_empty_project("bravebot-session-amend-link");
        let mut handle = Handle::begin(&root, Front::Terminal, A_BUILD);
        save_a_turn_with(&mut handle, 1, "seed", &a_vouched_root(&root));
        let directory = project_directory(&root).expect("a sessions directory");
        let before = load(&root, handle.id()).expect("written").revision;

        let mut names = ["first name", "second name"].into_iter();
        let id = handle.id().to_string();
        writing_through_no_link_at_the_old_temporary_name(&directory, &id, || {
            assert!(handle.rename(names.next().expect("two writes")));
        });

        let after = load(&root, handle.id()).expect("written");
        assert_eq!(after.title, "second name");
        assert_eq!(after.revision, before + 2, "an amendment was lost");
    }

    /// STATE-1. `rename_stored` writes the record through a temporary file it creates, so a link at
    /// the old name is not written through and the rename lands.
    ///
    /// Rejects: as `a_save_is_not_written_through_a_link_at_the_old_temporary_name` does, for the
    /// writer a rename of a stored session uses.
    #[cfg(unix)]
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_stored_rename_is_not_written_through_a_link_at_the_old_temporary_name() {
        if !in_isolated_profile() {
            return;
        }
        let root = an_empty_project("bravebot-session-rename-link");
        let record = a_record_left_by_a_session(&root);
        let directory = project_directory(&root).expect("a sessions directory");

        let mut names = ["first name", "second name"].into_iter();
        writing_through_no_link_at_the_old_temporary_name(&directory, &record.id, || {
            rename_stored(&root, &record.id, names.next().expect("two writes")).expect("renamed");
        });

        let after = load(&root, &record.id).expect("written");
        assert_eq!(after.title, "second name");
        assert_eq!(after.revision, record.revision + 2, "a rename was lost");
    }

    /// STATE-4. The temporary file a save leaves under its new name when the process is killed
    /// between creating it and renaming it is removed with its session, and a sweep removes it when
    /// the session has no record and it is old, and keeps it beside a record that is recent.
    ///
    /// Rejects: a `delete_in` or a sweep that still looks for `<id>.tmp`, which leaves the file a
    /// session wrote its record to behind for ever, and one that reads `<id>.<hex>` as the id of
    /// another session and so deletes a live session's record file when asked about its temporary.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_leftover_temporary_file_goes_with_its_session_and_by_its_own_age() {
        if !in_isolated_profile() {
            return;
        }
        let root = an_empty_project("bravebot-session-leftover-temporary");
        let record = a_record_left_by_a_session(&root);
        let directory = project_directory(&root).expect("a sessions directory");
        let leftover = directory.join(format!("{}.{:032x}.tmp", record.id, 0x5eed_u128));
        std::fs::write(&leftover, "words").expect("write");
        let another = directory.join(format!("{}.{:032x}.tmp", "another-session", 7u128));
        std::fs::write(&another, "words").expect("write");
        assert!(!is_a_session_name(&format!(
            "{}.{:032x}",
            record.id, 0x5eed_u128
        )));

        delete(&root, &record.id).expect("delete");
        assert!(
            !leftover.exists(),
            "the temporary file outlived its session"
        );

        assert!(
            another.exists(),
            "another session's temporary file was removed"
        );

        let orphan = directory.join(format!(
            "{}.{:032x}.tmp",
            "0a1b2c3d-0000-4000-8000-0000000000bb", 1u128
        ));
        std::fs::write(&orphan, "words").expect("write");
        let removed = remove_project_records_unwritten_since(
            &directory,
            std::time::SystemTime::now() + std::time::Duration::from_secs(60),
            &|_| false,
            true,
        );
        assert_eq!(removed, 0, "an orphan is not a record");
        assert!(
            !orphan.exists(),
            "an old temporary file with no record stayed"
        );
    }

    /// RECALL-9: the keys already injected are kept in the record, so a resumed session does not
    /// inject the same fact again.
    #[test]
    fn the_injected_set_survives_resume() {
        if !in_isolated_profile() {
            return;
        }
        let root = an_empty_project("bravebot-session-injected-resume");
        let mut handle = Handle::begin(&root, Front::Terminal, A_BUILD);
        handle.set_injected_facts(["deploy-steps".to_string()].into());
        save_a_turn_session(&mut handle);

        let record = load(&root, handle.id()).expect("the record");
        assert!(record.injected_facts.contains("deploy-steps"));
        // The session that wrote the record has ended, so nothing holds it.
        drop(handle);
        let resumed =
            Handle::resuming(&root, &record, Front::Terminal, A_BUILD).expect("the record is free");
        assert_eq!(resumed.injected_facts(), &record.injected_facts);
    }

    /// TOOL-8: the names of the tools the planner loaded are kept in the record in the order they
    /// were loaded, so a resumed session offers them again from its first request. Rejects a record
    /// that drops them and one that keeps them as a sorted set.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn the_loaded_tools_survive_resume_in_order() {
        if !in_isolated_profile() {
            return;
        }
        let root = an_empty_project("bravebot-session-loaded-resume");
        let mut handle = Handle::begin(&root, Front::Terminal, A_BUILD);
        handle.set_loaded_tools(vec!["repo_map".to_string(), "lsp".to_string()]);
        save_a_turn_session(&mut handle);

        let record = load(&root, handle.id()).expect("the record");
        assert_eq!(record.loaded_tools, ["repo_map", "lsp"]);
        // The session that wrote the record has ended, so nothing holds it.
        drop(handle);
        let resumed =
            Handle::resuming(&root, &record, Front::Terminal, A_BUILD).expect("the record is free");
        assert_eq!(resumed.loaded_tools(), ["repo_map", "lsp"]);
    }

    /// PANEL-18: the kind of item a command created and no call has named yet is kept in the record,
    /// so a resumed session still waits for it, and a turn that ends waiting for nothing clears it.
    ///
    /// The faults it rejects: a record that does not keep it (a resumed session never links the
    /// item), one that keeps the wrong kind, and one that keeps it after a turn took the link.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn the_kind_a_session_awaits_survives_resume_and_is_cleared_by_a_turn_that_took_it() {
        use bravebot_agent::links::LinkKind;
        if !in_isolated_profile() {
            return;
        }
        let root = an_empty_project("bravebot-session-awaited-resume");
        let mut handle = Handle::begin(&root, Front::Terminal, A_BUILD);
        handle.set_awaited_link(Some(LinkKind::PullRequest));
        save_a_turn_session(&mut handle);

        let record = load(&root, handle.id()).expect("the record");
        assert_eq!(record.awaited_link.as_deref(), Some("pull_request"));
        drop(handle);
        let mut resumed =
            Handle::resuming(&root, &record, Front::Terminal, A_BUILD).expect("the record is free");
        assert_eq!(resumed.awaited_link(), Some(LinkKind::PullRequest));

        resumed.set_awaited_link(None);
        save_a_turn_session(&mut resumed);
        let cleared = load(&root, resumed.id()).expect("the record");
        assert_eq!(cleared.awaited_link, None);
    }

    /// PANEL-18: a record written before the wait was kept, or one that holds a word this build does
    /// not know, reads as waiting for nothing.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn an_old_record_and_an_unknown_word_read_as_awaiting_no_link() {
        let mut written = serde_json::to_value(a_record()).expect("serialises");
        let object = written.as_object_mut().expect("an object");
        object.remove("awaited_link").expect("the field is written");
        let record: Record =
            serde_json::from_value(written.clone()).expect("an older record reads");
        assert_eq!(record.awaited_link, None);

        written["awaited_link"] = serde_json::json!("discussion");
        let strange: Record = serde_json::from_value(written).expect("the record reads");
        assert_eq!(
            strange
                .awaited_link
                .as_deref()
                .and_then(super::awaited_kind),
            None
        );
    }

    /// TOOL-8: a record written before the loads were kept reads as having loaded none.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn an_old_record_reads_with_no_loaded_tools() {
        let mut written = serde_json::to_value(a_record()).expect("serialises");
        written
            .as_object_mut()
            .expect("an object")
            .remove("loaded_tools")
            .expect("the list is written");

        let record: Record = serde_json::from_value(written).expect("an older record reads");

        assert!(record.loaded_tools.is_empty());
    }

    /// OPEN-6: the record keeps what the session's turns did, a failed last command included, and
    /// the files they wrote, so a resumed session can say what it left open.
    #[test]
    fn the_record_keeps_the_work_record_and_the_last_commands_status() {
        if !in_isolated_profile() {
            return;
        }
        let root = an_empty_project("bravebot-session-work-resume");
        let mut handle = Handle::begin(&root, Front::Terminal, A_BUILD);
        let work = bravebot_agent::Work {
            writes: 2,
            commands: 1,
            ran_after_last_write: true,
            last_command_failed: true,
            last_command_not_ended: false,
        };
        handle.set_work(work);
        // A name that is not UTF-8 is kept as its bytes, not its lossy spelling (PATH-001).
        #[cfg(unix)]
        let written = vec![
            root.join("out.txt"),
            root.join(<std::ffi::OsStr as std::os::unix::ffi::OsStrExt>::from_bytes(b"tool-\xff")),
        ];
        #[cfg(not(unix))]
        let written = vec![root.join("out.txt")];
        handle.set_written(&written);
        save_a_turn_session(&mut handle);

        let record = load(&root, handle.id()).expect("the record");
        assert_eq!(record.work, work);
        let kept: Vec<PathBuf> = record
            .written
            .iter()
            .filter_map(StoredPath::to_path)
            .collect();
        assert_eq!(kept, written);
        drop(handle);
        let resumed =
            Handle::resuming(&root, &record, Front::Terminal, A_BUILD).expect("the record is free");
        assert_eq!(resumed.work(), work);
    }

    /// OPEN-6: a record with no work record reads as nothing done, so nothing is open.
    #[test]
    fn a_record_from_before_open_loops_reads_as_nothing_open() {
        let mut written = serde_json::to_value(a_record()).expect("serialises");
        written
            .as_object_mut()
            .expect("an object")
            .remove("work")
            .expect("the work is written");

        let record: Record = serde_json::from_value(written).expect("an older record reads");

        assert_eq!(record.work, bravebot_agent::Work::default());
    }

    /// RECALL-9: a record written before facts were kept reads as having injected none.
    #[test]
    fn an_old_record_reads_with_no_injected_set() {
        let mut written = serde_json::to_value(a_record()).expect("serialises");
        written
            .as_object_mut()
            .expect("an object")
            .remove("injected_facts")
            .expect("the set is written");

        let record: Record = serde_json::from_value(written).expect("an older record reads");

        assert!(record.injected_facts.is_empty());
    }

    /// SESSION-41: a record written before the instruction counts existed still loads its split
    /// with the counts at zero, and counts that are set survive a save and a read. A split that
    /// failed to parse would be replaced by a default and an older session would lose its figures.
    #[test]
    fn the_instruction_counts_read_as_zeros_in_an_old_record_and_round_trip_when_set() {
        let old = serde_json::from_str::<Split>(
            r#"{"read":10,"written":2,"cache_misses":{"stated_zero":1,"stated_zero_uncached":40}}"#,
        )
        .unwrap_or_default();
        assert_eq!(old.cache_misses.stated_zero, 1, "the split was defaulted");
        assert_eq!(old.cache_misses.instruction_requests, 0);
        assert_eq!(old.cache_misses.instruction_uncached, 0);
        let written = serde_json::to_string(&old.cache_misses).unwrap_or_default();
        assert!(!written.contains("instruction"), "{written}");

        let mut split = Split::default();
        split.cache_misses.instruction_requests = 2;
        split.cache_misses.instruction_uncached = 700;
        let text = serde_json::to_string(&split).unwrap_or_default();
        let back = serde_json::from_str::<Split>(&text).unwrap_or_default();
        assert_eq!(back.cache_misses, split.cache_misses);
    }

    #[test]
    fn an_old_split_without_cache_miss_counts_reads_as_zeros() {
        let split = serde_json::from_str::<Split>(
            r#"{"read":10,"written":2,"cache":{"read_tokens":0,"written_tokens":0}}"#,
        );
        assert!(split.is_ok(), "{split:?}");
        let split = split.unwrap_or_default();
        assert!(split.cache_misses.is_empty());
        assert_eq!(split.cache_misses.misses(), 0);
        assert_eq!(split.read, 10, "the split was defaulted, not read");
    }

    #[test]
    fn of_usage_records_one_partial_miss_and_of_spent_copies_counts() {
        let partial = bravebot_aichat::protocol::Usage {
            usage_stated: true,
            cost: Default::default(),
            prompt_tokens: 1000,
            completion_tokens: 0,
            cached: Cached {
                written_1h_tokens: 0,
                read_tokens: 400,
                written_tokens: 0,
                stated: true,
            },
        };
        let from_usage = Split::of_usage(Purpose::Side, partial);
        assert_eq!(from_usage.cache_misses.cause_not_determined, 1);
        assert_eq!(from_usage.cache_misses.cause_not_determined_uncached, 600);
        let mut spent = bravebot_agent::Spent::default();
        spent.add_request(Purpose::Planner, partial);
        let from_spent = Split::of_spent(spent);
        assert_eq!(from_spent.cache_misses, spent.cache_misses);
        assert_eq!(from_spent.cache_misses.cause_not_determined, 1);
        let cut = from_spent.within(10);
        assert_eq!(cut.cache_misses.cause_not_determined, 1);
    }
}
