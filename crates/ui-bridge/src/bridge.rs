//! The library's surface: what a front-end can ask for, and what it gets told.
//!
//! One method per protocol request, plus a callback events leave through. Nothing here
//! writes to stdout, reads stdin, or ends the process; a transport does that, and there
//! can be more than one.
//!
//! # Handles
//!
//! A session's id is unique only within its project directory, so calls do not carry
//! `(directory, id)` pairs. Opening one mints a short handle that stands for the pair for
//! as long as this process lives. Handles are not written down and a front-end must not
//! store one: `session.list` returns the durable `(directory, id)`, and opening converts
//! that into a handle again.

use crate::answerers::Answerers;
use crate::emit::{Emitter, Listener};
use crate::project_questions::Questions;
use crate::protocol::{ErrorCode, Event, Failure, Request};
use crate::running::{Mcp, Running, State};
use crate::standing::{Asked, Settlement, StandingDefinition};
use crate::turn::{BridgeConfirmer, BridgeReporter, BridgeSink, Kind, Reply};
use crate::view::Acting;
use crate::{store, wire};
use bravebot_agent::confirm::Decision;
use bravebot_agent::conversation::Address;
use bravebot_agent::report::Reporter;
use bravebot_agent::standing_definition::Unusable;
use bravebot_agent::trusted;
use bravebot_agent::turn::{self as agent_turn, Task, TurnError};
use bravebot_agent::workspace::WorkspaceError;
use bravebot_agent::{Confining, LiveMode, PermissionMode, Workspace};
use bravebot_aichat::AccountFailure;
use bravebot_config::{Config, Settings};
use bravebot_core::cancel::Cancel;
use bravebot_core::delegate::Definitions;
use bravebot_core::trust::TrustStore;
use bravebot_net::Egress;
use bravebot_sandbox::SandboxMode;
use bravebot_session::sessions::{Handle, Record, Standing};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread;
use std::time::Duration;

/// How long `session.open` waits for what still works for a session this bridge closed, when the
/// record it was asked for is held or changed (SESSION-38).
const CLOSED_SESSIONS_WAIT: Duration = Duration::from_secs(2);

/// How long `session.background` waits for a worker that has said it is done to return, before it
/// counts the chat as running something.
const AFTER_WORK_WAIT: Duration = Duration::from_millis(500);

/// What opening a stored session came to.
enum Stored {
    Opened(Value),
    /// Another process holds the record, or wrote it after it was read.
    Refused(bravebot_session::sessions::Held),
}

/// A session this process has open.
#[expect(
    clippy::struct_excessive_bools,
    reason = "each bool is a separate fact about the session, and none decides another"
)]
struct Open {
    project: PathBuf,
    /// What the session carries between turns. Behind a mutex because a worker takes it
    /// for the length of a turn.
    state: Arc<Mutex<State>>,
    /// The state's account session, the same handle (a clone shares the identifier and the level
    /// the session began with), so `effort.get` reports the starting level while a turn holds the
    /// state. Set when the session is built, after the state's own is, and never replaced.
    account: bravebot_agent::chatgpt::AccountSession,
    /// Whether the user has answered the trust question for this session.
    ///
    /// `None` means unanswered, and a turn is refused until it is. Not a bool with a
    /// default: defaulting either way answers on behalf of somebody who was never asked,
    /// which is the mistake the whole trust design exists to avoid.
    answered_trust: bool,
    /// The record a yes is kept in, while the question is waiting (TRUST-23). `None` where no
    /// question is waiting or the answer may not be kept.
    keeping: Option<(trusted::Store, trusted::Identity)>,
    /// The turn in flight, if there is one.
    running: Option<Running>,
    model: Option<String>,
    watches: Arc<Mutex<bravebot_agent::watch::Watches>>,
    /// The goal this chat works towards, set by a `/goal` the person typed. Beside the watches and
    /// never in `state`, so nothing that writes the session record reaches it (GOAL-12).
    goal: Arc<Mutex<crate::goal::GoalSlot>>,
    /// The loops `/loop` started in this session, up to five (LOOP-16). Held here and nowhere
    /// else: never in the state or the session's record, so a loop ends with the session
    /// (LOOP-12).
    loops: Arc<Mutex<bravebot_agent::repeat::Loops>>,
    /// Settled once, when the session opened, as the terminal does: a session that opened with
    /// the mode on said so at the top, and a later change to the file would make that untrue.
    auto_vetting: bool,
    /// Whether the file tools are held to the project (PERM-16). Read with the permission rules
    /// when the session opens and held for its turns (PERM-12), so a settings file edited while
    /// the session is open neither widens nor narrows what its next turn reads. A copy of the
    /// value the session's rules hold, kept here so a request answered while a turn holds the
    /// session's state builds its workspace under the same answer.
    reads_stay_in_workspace: bool,
    /// Whether bypass is out of reach (PERM-17). Read with the permission rules when the session
    /// opens. A copy of the value the session's rules hold, for the reason
    /// `reads_stay_in_workspace` is.
    bypass_unreachable: bool,
    /// What put bypass out of reach, the file or locked mode, kept from when the restriction was
    /// found, so a refusal still names it after the file is edited (PERM-17, MODE-11).
    bypass_bar: Option<crate::rules::BypassBar>,
    /// The definition this session's turns are addressed to, once a turn has settled it, and where
    /// its name came from ([ADDRESS-3](../../../docs/specs/addressing-a-definition.md#ADDRESS-3),
    /// [MEMORY-10](../../../docs/specs/definition-memory.md#MEMORY-10)).
    ///
    /// Taken from a `turn.send` the desktop's main process named a bot's definition in, or settled
    /// from a person's pick, the session's record or the `agent` setting by the first turn. It is
    /// read for a turn the bridge starts on its own, such as a loop's tick or the fire of a watch,
    /// which has no request to carry one.
    standing: StandingDefinition,
    /// What the next turn asks before it acts. Asking whenever a session opens, a resume or a fork
    /// included, since a mode is never read from a record (MODE-10), unless the person's own
    /// `permissions.startInAuto` opens it in auto (AUTO-1).
    ///
    /// Held here rather than sent with each `turn.send`, because a watch fires a turn that no
    /// request asked for, and that turn must run in the mode the window shows.
    permission_mode: LiveMode,
    /// The sandbox mode the window chose for this session's programs, or `None` while it has not
    /// chosen and the settings decide. Like the permission mode it is never read from a record
    /// (SANDBOX-22), so a resume and a fork start with none. Read when a turn or a run is accepted
    /// and copied into it, so a choice applies from the next turn.
    sandbox: Option<SandboxMode>,
    /// The definitions the last list of `@` rows offered, kept for the list asked for while a turn
    /// holds the session's state, which is when the set cannot be resolved again. A name from a
    /// stale set is refused by the turn it is sent in, which resolves the set afresh.
    offered_definitions: Mutex<Vec<bravebot_mentions::Entry>>,
    /// The stop for the request to rewrite the message in the box, while one may be running
    /// (INPUT-50). Left in place once it has answered: stopping a request that has ended does
    /// nothing, and the next one replaces it.
    enhancing: Option<Cancel>,
    /// The request to shorten the conversation, while one is running (CMD-34). The conversation is
    /// out of the state on its worker until it ends, so the session refuses what would read or
    /// change the conversation, as it does while a turn runs. Cleared by `reap` once the worker has
    /// put the conversation back.
    compacting: Option<crate::compaction::Compacting>,
    /// The stop for the last request for a brief to hand the chat off from (SESSION-34). Left in
    /// place once it has answered, as `enhancing` is.
    handing_off: Option<Cancel>,
    /// The question asked beside the work, while one may be out (CMD-8, CMD-16). One at a time: a
    /// second is refused until this one has settled.
    aside: Option<AsideOut>,
    /// The exchange and the file authority the turn in flight, or the last one, published for a
    /// question asked beside it (CMD-8). Outside `state`, which the turn's worker holds for the
    /// whole turn, and emptied when a turn begins.
    published: crate::turn::Published,
    /// What each `turn.send` was answered, by its `messageId`, for as long as the session is open
    /// (RPCVIEW-11).
    sends: crate::sends::Sends,
    /// The questions put once the trust question is answered, about what the checkout's settings
    /// ask for (PERM-15, TRUST-9). A turn is refused while one is waiting.
    questions: Questions,
    /// The names in `additionalDirectories` that cannot be opened at all, which are reported
    /// rather than asked about.
    refused_folders: Vec<crate::project_questions::Refused>,
    /// What the person answered about each shared skill directory in this session (INSTR-18). A
    /// workspace is built per turn and reads the kept answers again, so an answer that was not
    /// written, in an incognito session or by a failed write, holds only through this.
    shared_skills_answers: Vec<(&'static str, bool)>,
    /// The folders open beside the project, as the state held them when they last changed, for a
    /// `session.folders.list` asked while a turn holds the state.
    folders: Vec<PathBuf>,
    /// What `/cost`, `/context` and `/request` are answered from, which the session's turns write
    /// into as they run, so a report asked while a turn holds the state is answered (CMD-8).
    reports: crate::reports::Shared,
    /// The state's spend limit, the same shared handle, so `session.limit` sets it while a turn
    /// holds the state and that turn's next request is held to it (TURN-8).
    spend_limit: bravebot_agent::SpendLimit,
    /// The state's pending name, the same shared handle, so `session.rename` keeps a name typed
    /// while a turn holds the state and that turn's save writes it.
    renaming: Arc<Mutex<Option<String>>>,
    /// The state's token total when its current turn began, which `session.limit` reports while
    /// that turn holds the state.
    tokens_at_turn: u64,
    /// The variant of the model's options the window picked, or `None` for the model's own
    /// options (BACKEND-66). A person's act that is never recorded, so a session opens, resumes,
    /// forks and starts new with none.
    variant: Option<String>,
}

impl Open {
    /// A session as it opens, with no turn in flight. The trust answer and the record that would
    /// keep one are required, since a default either way answers for somebody who was never asked.
    fn opened(
        project: PathBuf,
        state: State,
        answered_trust: bool,
        keeping: Option<(trusted::Store, trusted::Identity)>,
        auto_vetting: bool,
    ) -> Self {
        Self {
            project,
            folders: state.directory_paths(),
            // Measured against no budget until a turn starts, which reads it from the settings.
            reports: Arc::new(Mutex::new(crate::reports::Held::of(&state, 0))),
            spend_limit: state.spend_limit.clone(),
            renaming: Arc::clone(&state.renaming),
            tokens_at_turn: state.tokens,
            account: state.account.clone(),
            standing: StandingDefinition::recorded(state.agent.clone()),
            state: Arc::new(Mutex::new(state)),
            answered_trust,
            keeping,
            running: None,
            model: None,
            watches: Arc::new(Mutex::new(bravebot_agent::watch::Watches::new())),
            goal: Arc::new(Mutex::new(crate::goal::GoalSlot::default())),
            loops: Arc::new(Mutex::new(bravebot_agent::repeat::Loops::default())),
            auto_vetting,
            // Set with the rules, which are read once the session is minted.
            reads_stay_in_workspace: false,
            bypass_unreachable: false,
            bypass_bar: None,
            permission_mode: LiveMode::default(),
            sandbox: None,
            offered_definitions: Mutex::new(Vec::new()),
            enhancing: None,
            compacting: None,
            handing_off: None,
            aside: None,
            published: crate::turn::Published::default(),
            sends: crate::sends::Sends::default(),
            questions: Questions::Settled,
            refused_folders: Vec::new(),
            shared_skills_answers: Vec::new(),
            variant: None,
        }
    }

    /// This session opened in `mode`, which the three ways a window opens one choose from the
    /// person's own settings (AUTO-1).
    fn starting_in(mut self, mode: PermissionMode) -> Self {
        self.permission_mode = LiveMode::new(mode).opened_by(match mode {
            PermissionMode::Auto => bravebot_agent::ModeCause::Setting,
            _ => bravebot_agent::ModeCause::Default,
        });
        self
    }

    /// Say whether the client behind this session can take it into auto and out of it again, which
    /// the prompt of `propose_plan` offers auto by (MODE-14). The bridge of an editor's ACP server and
    /// the local host cannot, and the window can (AUTO-1).
    fn reaching_auto(mut self, reachable: bool) -> Self {
        self.permission_mode = self.permission_mode.reaching_auto(reachable);
        self
    }

    /// Whether the session can take a turn or a manifest run now: the trust question and the
    /// questions after it are answered, and nothing is running.
    fn ready_for_work(&self) -> Result<(), Failure> {
        if !self.answered_trust {
            return Err(Failure::bad_request(
                "this session has not been asked whether the directory is trusted; \
                 send trust.reply first",
            ));
        }
        if let Some(method) = self.questions.reply_method() {
            return Err(Failure::bad_request(format!(
                "this session has a question about the project's settings waiting; \
                 send {method} first"
            )));
        }
        if self.running.is_some() {
            return Err(Failure::new(
                ErrorCode::TurnInFlight,
                "a turn is already running in this session",
            ));
        }
        // The check holds no state, but the turn after it is the one its verdict decides, so
        // nothing starts until it has been settled.
        if self.goal.lock().map_or(true, |slot| slot.is_judging()) {
            return Err(Failure::new(
                ErrorCode::TurnInFlight,
                "Wait for the goal's check to finish.",
            ));
        }
        self.not_compacting()
    }

    /// Refused while the conversation is being shortened (CMD-34). Its worker holds the
    /// conversation until it ends, so a turn, a fork, an undo or a note would find it empty.
    fn not_compacting(&self) -> Result<(), Failure> {
        if self.compacting.is_some() {
            return Err(Failure::new(
                ErrorCode::TurnInFlight,
                "Wait for the conversation to finish being shortened.",
            ));
        }
        Ok(())
    }
}

/// Whose line a turn's prompt is, which decides whether an `@path` in it names a file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Wrote {
    /// The person sent it, and each `@path` they could read in it names a file (NAME-9).
    Person,
    /// The bridge wrote it, so no `@path` in it names anything (GOAL-8).
    Driver,
}

/// A question asked beside the work, from when it is sent until its worker has settled it.
struct AsideOut {
    /// Stops the request.
    cancel: Cancel,
    /// Set by the worker once the answer is a row and the event has gone, so the next question
    /// may be asked.
    settled: Arc<std::sync::atomic::AtomicBool>,
    /// The target of the turn it was asked beside, so stopping that turn stops it too (CMD-8).
    beside_turn: Option<u64>,
}

impl AsideOut {
    fn is_out(&self) -> bool {
        !self.settled.load(std::sync::atomic::Ordering::Acquire)
    }
}

/// Drives the agent for a front-end.
pub struct Bridge {
    open: HashMap<String, Open>,
    next_handle: u64,
    settings: Option<PathBuf>,
    emitter: Emitter,
    /// The worker threads each open session has started, so a close can say when they have ended.
    workers: HashMap<String, Arc<crate::workers::Workers>>,
    /// The sessions that have accepted a turn, and so have begun (HOOK-10). Kept here, on the thread
    /// that accepts a turn and closes a session, so a close knows whether there is an end to fire
    /// without waiting for a turn that holds the session's state.
    begun: HashSet<String>,
    /// The workers of the sessions closed and not yet seen to have ended, so that a process ending
    /// soon after a close waits for the hook that ends the session as it waits for an open one's.
    closing: Vec<Arc<crate::workers::Workers>>,
    /// Who can answer each session's questions. A session with no entry is answered by anyone,
    /// as every client of the stdio transports does.
    answerers: HashMap<String, Answerers>,
    /// Whether a session's set starts as nobody. A host sets it, so a session it did not mean to
    /// make answerable is not.
    refuse_until_set: bool,
    /// Whether every session opens asking, whatever the person's `permissions.startInAuto` says. A
    /// client that cannot leave auto, or answer from it, sets it.
    opening_in_ask: bool,
    /// The front end the planner is told it runs in (INSTR-9): the desktop application unless a
    /// host that projects this bridge says otherwise, as the editor server does.
    front_end: bravebot_agent::FrontEnd,
    /// The ChatGPT or xAI sign-in the window started, while it runs.
    sign_ins: crate::accounts::SignIns,
    /// The plugin add or update the window started, while it runs.
    plugin_jobs: crate::plugins::Jobs,
    /// Whether a session puts the questions about its checkout's settings once trust is answered
    /// (PERM-15). A client that has no way to answer them is built with
    /// [`Bridge::not_putting_project_questions`], and its sessions grant and open none of it.
    putting_project_questions: bool,
    /// The last request id given to one of those questions. Never reused, so a reply meant for
    /// one cannot answer a later one.
    project_questions: u64,
    /// The name of the host client whose request is being dispatched, for the view to credit
    /// (RPCVIEW-14). Set only for the duration of [`Bridge::dispatch_as`].
    acting: Option<String>,
    /// Reads the background roster for `background.list`, kept so a list read every second reuses
    /// the records it has already read (BG-17).
    background_reader: bravebot_session::listing::Reader,
    /// Told of each moment a session may have come to reach more, by a host that holds connections
    /// to a ceiling. None for a bridge with no such connection.
    scope_watch: Option<crate::widening::ScopeWatch>,
    /// Asked whether a connection that is not a device can answer a question devices are not
    /// offered. None for a bridge with no device.
    locally: Option<crate::device_view::Locally>,
    /// Who sent the request being dispatched. A device only for the duration of
    /// [`Bridge::dispatch_as_device`].
    replier: crate::running::Replier,
    /// Run once, when the answer being dispatched is taken: for a turn's question once the question
    /// is cleared and before the turn is woken with the answer, and before the widening the trust
    /// question's yes makes. Dropped unrun where the answer is refused before it is taken. Set only
    /// for the duration of one dispatch ([`Bridge::when_answered`]).
    answered: Option<Box<dyn FnOnce() + Send>>,
}

impl Bridge {
    pub fn new(emit: Listener) -> Self {
        Self {
            front_end: bravebot_agent::FrontEnd::Desktop,
            open: HashMap::new(),
            next_handle: 0,
            settings: None,
            emitter: Emitter::new(emit),
            workers: HashMap::new(),
            begun: HashSet::new(),
            closing: Vec::new(),
            answerers: HashMap::new(),
            refuse_until_set: false,
            opening_in_ask: false,
            sign_ins: crate::accounts::SignIns::default(),
            plugin_jobs: crate::plugins::Jobs::default(),
            putting_project_questions: true,
            project_questions: 0,
            acting: None,
            background_reader: bravebot_session::listing::Reader::new(),
            scope_watch: None,
            locally: None,
            replier: crate::running::Replier::Local,
            answered: None,
        }
    }

    /// Ask `locally` whether a connection that is not a device can answer a question devices are not
    /// offered, before it is asked, and refuse it where none can.
    pub fn with_local_answering(mut self, locally: crate::device_view::Locally) -> Self {
        self.locally = Some(locally);
        self
    }

    /// Tell `watch` of each moment a session may have come to reach more: when a turn starts, when
    /// the trust question is answered, and when a person approves for a turn a grant no ceiling
    /// holds. Each is told before the session sends anything that follows it, and the kinds the
    /// watch answers with are the ones the session can be asked from then on.
    pub fn with_scope_watch(mut self, watch: crate::widening::ScopeWatch) -> Self {
        self.scope_watch = Some(watch);
        self
    }

    /// Tell the scope watch, if there is one, that the session `handle` holds `scope` now, and
    /// narrow who can answer in it to what the watch answers.
    fn widened(&mut self, handle: &str, widening: &crate::widening::Widening) {
        let Some(watch) = &self.scope_watch else {
            return;
        };
        if let Some(kinds) = watch(handle, widening) {
            self.narrow_answerable(handle, &kinds);
        }
    }

    /// The project of the session `handle`, as a scope names it ([`bravebot_core::scope::Scope`]'s
    /// `project`), or `None` for a session that is not open.
    pub fn project_key_of(&self, handle: &str) -> Option<String> {
        self.open.get(handle).map(|open| scope::key(&open.project))
    }

    /// The scope the open session `handle` holds now, read under the settings its next turn reads,
    /// or `None` where it is not open or a turn holds its state.
    pub fn scope_of_session(
        &self,
        handle: &str,
        machine: &bravebot_agent::servers::Machine,
    ) -> Option<bravebot_core::scope::Scope> {
        let open = self.open.get(handle)?;
        let settings = crate::settings::layers(Some(&open.project), self.settings.as_deref());
        scope::scope_of(open, &settings, &machine.managed, &machine.home)
    }

    /// Put none of the questions about a checkout's settings (PERM-15): its proposed `allow` rules
    /// stay proposed and the directories it names stay closed, each reported. For a client that
    /// has no way to answer them, so a session never waits on a question nobody can see.
    pub fn not_putting_project_questions(mut self) -> Self {
        self.putting_project_questions = false;
        self
    }

    /// Refuse every question of a session until [`Bridge::set_answerable`] or
    /// [`Bridge::attach_view`] says who can answer it.
    pub fn refusing_questions_until_set(mut self) -> Self {
        self.refuse_until_set = true;
        self
    }

    /// Open every session asking, a new one, an opened one and a fork, where the person's own
    /// `permissions.startInAuto` would open it in auto (AUTO-1). For a client that is offered no way
    /// out of auto, so a session never opens in a mode it cannot leave (ACP-7, HOST-2).
    pub fn opening_in_ask(mut self) -> Self {
        self.opening_in_ask = true;
        self
    }

    /// Preserve the selected path even if it disappeared: future requests must fail rather
    /// than silently fall back to another destination after a process restart.
    pub fn with_settings(mut self, path: Option<PathBuf>) -> Self {
        self.settings = path;
        self
    }

    /// Say which front end this bridge is the projection of, so the planner is told the one the
    /// person is using (INSTR-9). Prompt-only: the front word a record carries is not changed.
    pub fn with_front_end(mut self, front_end: bravebot_agent::FrontEnd) -> Self {
        self.front_end = front_end;
        self
    }

    /// Announce what this is, before anything is asked.
    pub fn ready(&mut self) {
        let info = self.info();
        self.emitter.send(Event::global("agent.ready", info));
    }

    /// Route one request on behalf of the host client named `actor`, so the view names that client
    /// for the send, answer or cancel it makes (RPCVIEW-14). The name is the one the person gave
    /// the client on the host's command line.
    pub fn dispatch_as(&mut self, actor: &str, request: &Request) -> Result<Value, Failure> {
        self.acting = Some(actor.to_string());
        let outcome = self.dispatch(request);
        self.acting = None;
        outcome
    }

    /// Run `hook` once when the answer the next dispatch carries is taken, and not at all where it
    /// is refused or the dispatch is no answer. Cleared after that dispatch by the caller passing
    /// `None`.
    pub fn when_answered(&mut self, hook: Option<Box<dyn FnOnce() + Send>>) {
        self.answered = hook;
    }

    /// As [`Bridge::dispatch_as`], for a device: its answer to a question a device is not offered is
    /// refused ([`crate::device_view`]).
    pub fn dispatch_as_device(&mut self, actor: &str, request: &Request) -> Result<Value, Failure> {
        self.replier = crate::running::Replier::Device;
        let outcome = self.dispatch_as(actor, request);
        self.replier = crate::running::Replier::Local;
        outcome
    }

    /// The client the request being dispatched is credited to.
    fn acting(&self) -> Acting<'_> {
        Acting::from(self.acting.as_deref())
    }

    /// Route one request.
    ///
    /// The match is exhaustive over the methods this version knows; an unknown one is a
    /// `bad_request` rather than a panic, since a newer front-end against an older bridge
    /// is a situation that will happen and should degrade rather than crash.
    pub fn dispatch(&mut self, request: &Request) -> Result<Value, Failure> {
        match request.method.as_str() {
            "agent.info" => {
                let mut info = self.info();
                if let Some(handle) = request.optional_string("session") {
                    let open = self
                        .open
                        .get(&handle)
                        .ok_or_else(Failure::no_such_session)?;
                    let config =
                        crate::settings::config(Some(&open.project), self.settings.as_deref());
                    info["configured"] = json!(config.is_ok());
                    info["defaultModel"] = json!(config.ok().map(|c| c.default_model));
                }
                Ok(info)
            }
            "models.list" => {
                let directory = request.optional_string("directory").map(PathBuf::from);
                let config =
                    crate::settings::config(directory.as_deref(), self.settings.as_deref())?;
                let mut listed = crate::models::list(&config, &self.emitter, request.id);
                crate::models::report_pick(
                    &mut listed,
                    &config,
                    &crate::settings::layers(directory.as_deref(), self.settings.as_deref()),
                    directory.as_deref(),
                );
                Ok(listed)
            }
            "models.startOn" => self.models_to_start_on(request),
            "model.set" => {
                let directory = request.optional_string("directory").map(PathBuf::from);
                let config =
                    crate::settings::config(directory.as_deref(), self.settings.as_deref())?;
                crate::models::record(
                    request,
                    &config,
                    &crate::settings::layers(directory.as_deref(), self.settings.as_deref()),
                    directory.as_deref(),
                )
            }
            "session.list" => self.list(request),
            "background.list" => Ok(crate::background::list(
                &mut self.background_reader,
                &bravebot_session::sessions::sessions_root().unwrap_or_default(),
                bravebot_session::jobs::Roster::readable().as_ref(),
            )),
            "session.stats" => session_stats(request),
            "session.open" => self.open_session(request),
            "session.new" => self.new_session(request),
            "session.view.start" => self.start_view(request),
            "session.view.resync" => self.resync_view(request),
            "session.fork" => self.fork_session(request),
            "session.addressed" => addressed_sessions(request),
            "session.delete" => self.delete_session(request),
            "session.purge" => self.purge_sessions(request),
            "session.import" => import_sessions(request),
            "session.close" => self.close_session(request),
            "session.mode" => self.set_permission_mode(request),
            "session.sandbox" => self.set_sandbox_mode(request),
            "session.limit" => self.session_limit(request),
            "session.variant" => self.session_variant(request),
            "session.agent" => self.session_agent(request),
            "session.rewind" => self.rewind_session(request),
            "session.note" => self.note_session(request),
            "session.rename" => self.rename_session(request),
            "session.folders.list" | "session.folders.add" | "session.folders.close" => {
                self.folders(request)
            }
            "session.report.cost" | "session.report.context" | "session.report.request" => {
                self.report(request)
            }
            "session.report.status" => self.report_status(request),
            "turn.send" => self.send_turn(request),
            "turn.lookup" => {
                let id = crate::wire::message_id(request.params.get("messageId"))?;
                let open = self
                    .open
                    .get(&request.string("session")?)
                    .ok_or_else(Failure::no_such_session)?;
                Ok(open.sends.lookup(&id))
            }
            "mentions.offer" => {
                let open = self
                    .open
                    .get(&request.string("session")?)
                    .ok_or_else(Failure::no_such_session)?;
                let cursor = request.param("cursor").as_u64().unwrap_or(0);
                crate::mentions::offer(
                    &open.project,
                    &request.string("line")?,
                    usize::try_from(cursor).unwrap_or(usize::MAX),
                    || {
                        let settings =
                            crate::settings::layers(Some(&open.project), self.settings.as_deref());
                        Ok(session_workspace_unless_running(open, &settings)?.reference_sources())
                    },
                    || {
                        // Only for a client that asks, so one that draws its own rows for them is
                        // not offered the same definitions twice.
                        if request.flag("definitions", false) {
                            offered_definitions(open, self.settings.as_deref())
                        } else {
                            Vec::new()
                        }
                    },
                )
            }
            "mentions.take" => {
                self.open
                    .get(&request.string("session")?)
                    .ok_or_else(Failure::no_such_session)?;
                let draft = request.string("draft")?;
                let caret = request.number("caret")?;
                Ok(crate::mentions::take(&draft, caret, request.param("pick"))
                    .unwrap_or(Value::Null))
            }
            "mentions.named" => {
                let open = self
                    .open
                    .get(&request.string("session")?)
                    .ok_or_else(Failure::no_such_session)?;
                let settings =
                    crate::settings::layers(Some(&open.project), self.settings.as_deref());
                let workspace = session_workspace_unless_running(open, &settings)?;
                let files = crate::mentions::named(&workspace, &request.string("prompt")?)?;
                Ok(json!({ "files": files }))
            }
            "drops.classify" => crate::attached::classified(request),
            "pastes.check" => crate::attached::paste_check(request),
            "pastes.scale" => crate::attached::paste_scale(request),
            "pastes.clean" => crate::attached::paste_clean(request),
            "turn.cancel" => self.cancel_turn(request),
            "turn.interject" => self.interject_turn(request),
            "session.enhance" => self.enhance_draft(request),
            "session.enhance.cancel" => self.cancel_enhancement(request),
            "session.compact" => self.compact_session(request),
            "session.compact.cancel" => self.cancel_compaction(request),
            "session.handoff" => self.handoff_brief(request),
            "session.handoff.cancel" => self.cancel_handoff(request),
            "session.background" => self.background_session(request),
            "session.background.stop" => Self::stop_background(request),
            "session.recap" => self.ask_aside(request, false),
            "session.btw" => self.ask_aside(request, true),
            "session.aside.cancel" => self.cancel_aside(request),
            "watches.list" | "watches.add" | "watches.stop" => self.watches(request),
            "watches.poll" => {
                self.poll_watches();
                Ok(json!({}))
            }
            "confirm.reply" => self.reply_confirm(request),
            "run.reply" => self.reply_run(request),
            "output.reply" => self.reply_output(request),
            "vouch.reply" => self.reply_vouch(request),
            "vet.reply" => self.deliver(
                request,
                Reply::Vet(wire::decision(request.param("decision"))),
            ),
            "fetch.reply" => self.deliver(
                request,
                Reply::Fetch(wire::fetch_decision(
                    request.param("decision"),
                    request.param("remember"),
                )),
            ),
            "server.reply" => self.reply_decision(request, Reply::Server),
            "manifest.run" => self.start_manifest(request),
            "manifest.read" => crate::manifest::read(request),
            "checkouts.list" => self.list_checkouts(request),
            "checkouts.diff" => self.diff_checkout(request),
            "checkouts.apply" => self.apply_checkout(request),
            "manifest.reply" => self.reply_decision(request, Reply::Manifest),
            "exposure.reply" => self.reply_decision(request, Reply::Exposure),
            "host.reply" => self.reply_decision(request, Reply::Host),
            "path.reply" => self.reply_decision(request, Reply::Path),
            "plugin-hook.reply" => self.reply_decision(request, Reply::PluginHook),
            "mcp-server.reply" => self.deliver(
                request,
                Reply::McpServer(wire::start_answer(
                    request.param("decision"),
                    request.param("remember"),
                )),
            ),
            "mcp-tools.reply" => self.reply_decision(request, Reply::McpTools),
            "mcp-call.reply" => self.deliver(
                request,
                Reply::McpCall(wire::call_decision(
                    request.param("decision"),
                    request.param("remember"),
                    request.param("note"),
                )),
            ),
            "mcp-move.reply" => self.reply_decision(request, Reply::McpMove),
            "ask.reply" => self.reply_ask(request),
            "trust.reply" => self.reply_trust(request),
            "rules.reply" => self.reply_rules(request),
            "folder.reply" => self.reply_folder(request),
            "shared-skills.reply" => self.reply_shared_skills(request),
            "permissions.list" => self.permissions(request, false),
            "permissions.revoke" => self.permissions(request, true),
            "permissions.check" => self.permissions_check(request),
            "memory.list" => self.list_memories(request),
            "settings.inspect" => Ok(crate::settings::report(
                self.project_of(request),
                self.settings.as_deref(),
            )),
            "settings.select" => {
                let path = request.optional_string("path").map(PathBuf::from);
                if let Some(path) = &path {
                    crate::settings::validate(path)?;
                }
                self.settings = path;
                Ok(crate::settings::report(None, self.settings.as_deref()))
            }
            "connectors.list" => crate::connectors::list(),
            "connectors.preview" => crate::connectors::preview(request),
            "connectors.connect" => crate::connectors::connect(request),
            "connectors.disconnect" => crate::connectors::disconnect(request),
            "connectors.remove" => crate::connectors::remove(request),
            "hooks.inspect" => crate::hooks::inspect(),
            "plugins.list" => crate::plugins::list(),
            "plugins.enable" => crate::plugins::set_enabled(request, true, &self.accounts()),
            "plugins.disable" => crate::plugins::set_enabled(request, false, &self.accounts()),
            "plugins.remove" => crate::plugins::remove(request, &self.accounts()),
            "plugins.add" => {
                let sessions = self.accounts();
                self.plugin_jobs
                    .add(request, &self.emitter, sessions, self.settings.as_deref())
            }
            "plugins.update" => {
                let sessions = self.accounts();
                self.plugin_jobs
                    .update(request, &self.emitter, sessions, self.settings.as_deref())
            }
            "plugins.reply" => self.plugin_jobs.reply(request),
            "plugins.cancel" => self.plugin_jobs.cancel(request),
            "effort.get" => {
                let directory = request.optional_string("directory").map(PathBuf::from);
                let settings =
                    crate::settings::layers(directory.as_deref(), self.settings.as_deref());
                // Read from the handle `Open` keeps, not through the state, which a turn holds for
                // its whole length and which the dispatch thread does not wait for.
                let began = request
                    .optional_string("session")
                    .and_then(|handle| self.open.get(&handle))
                    .map(|open| open.account.effort());
                Ok(crate::effort::get(directory.as_deref(), &settings, began))
            }
            "effort.set" => crate::effort::set(request),
            "language.get" => Ok(crate::language::get(request)),
            "language.set" => crate::language::set(request),
            "usage_ping.get" => Ok(crate::usage_ping::get()),
            "usage_ping.set" => crate::usage_ping::set(request),
            "crash_reports.get" => Ok(crate::crash_reports::get()),
            "crash_reports.set" => crate::crash_reports::set(request),
            "tip_of_the_day.get" => Ok(crate::tip_of_the_day::get()),
            "tip_of_the_day.set" => crate::tip_of_the_day::set(request),
            "diagnostic_log.set" => crate::diagnostic_log::set(request),
            "usage_ping.notice_due" => {
                Ok(json!({"due": bravebot_session::store::usage_ping_notice_due()}))
            }
            "usage_ping.mark_notice_shown" => {
                bravebot_session::store::mark_usage_ping_notice_shown();
                crate::usage_ping::start(self.settings.as_deref());
                Ok(json!({"shown": bravebot_session::store::usage_ping_notice_shown()}))
            }
            "crash_reports.notice_due" => Ok(crate::crash_notice::due()),
            "crash_reports.mark_notice_shown" => Ok(crate::crash_notice::mark_shown()),
            "changelog.read" => Ok(crate::help::changelog()),
            "schedule.command" => self.schedule_command(request),
            "schedule.list" => crate::schedules::list(),
            "schedule.pause" => crate::schedules::pause(request),
            "schedule.resume" => crate::schedules::resume(request),
            "schedule.clear" => crate::schedules::clear(request),
            "schedule.run" => crate::schedules::run(request, &self.emitter),
            "session.goal" => self.goal_command(request),
            "session.goal.continue" => self.goal_continue(request),
            "loop.command" => self.loop_command(request),
            "watch.command" => self.watch_command(request),
            "after.command" => self.after_command(request),
            "loops.list" => self.loops_list(request),
            "loops.poll" => {
                self.poll_loops(request)?;
                Ok(json!({}))
            }
            "caffeinate.confirmed" => {
                Ok(json!({"confirmed": bravebot_session::store::load_caffeinate_confirmed()}))
            }
            "caffeinate.confirm" => {
                bravebot_session::store::save_caffeinate_confirmed();
                Ok(json!({"kept": bravebot_session::store::load_caffeinate_confirmed()}))
            }
            "bot.define" => crate::definitions::make(request),
            "bot.list" => crate::bots::list(request),
            "bot.replace" => crate::bots::replace(request),
            "bot.make" => crate::bots::make(request),
            "bot.edit" => crate::bots::edit(request),
            "bot.set_model" => crate::bots::set_model(request),
            "bot.ensure_home" => crate::bots::ensure_home(request),
            "bot.archive" => crate::bots::archive(request),
            "bot.restore" => crate::bots::restore(request),
            "bot.delete" => crate::bots::delete(request),
            "bot.record_conversation" => crate::bots::record_conversation(request),
            "bot.record_archived" => crate::bots::record_archived(request),
            "bot.release_session" => crate::bots::release_session(request),
            "bot.forget_conversation" => crate::bots::forget_conversation(request),
            "bot.migrate" => crate::bots::migrate(request),
            "bot.owes_carry_over" => crate::bots::owes_carry_over(request),
            "bot.consolidation_turn" => crate::bots::consolidation_turn(request),
            "bot.works_in" => crate::bots::works_in(request),
            "bot.redefine" => crate::definitions::remake(request),
            "bot.servers.read" => crate::definitions::servers_read(request),
            "bot.servers.write" => crate::definitions::servers_write(request),
            "doctor" => Ok(
                json!({"found": true, "structured": true, "text": serde_json::to_string_pretty(&crate::settings::report(None, self.settings.as_deref())).unwrap_or_default()}),
            ),
            "update.status" => Ok(self.update_status()),
            "bug-report.compose" => Ok(crate::bug_report::compose(
                request.optional_string("interface").as_deref(),
                self.settings.as_deref(),
            )),
            "window.fault" => crate::window_fault::record(request),
            "window.title" => crate::window_title::title(request),
            "opener.judge" => crate::opener_names::judge(request),
            "accounts.list" => crate::accounts::list_asked(
                request,
                self.project_of(request),
                self.settings.as_deref(),
            ),
            "accounts.signOut" => crate::accounts::sign_out(
                request,
                self.project_of(request),
                self.settings.as_deref(),
            ),
            "accounts.signIn" => {
                let project = self.project_of(request).map(Path::to_path_buf);
                self.sign_ins.start(
                    request,
                    project.as_deref(),
                    self.settings.as_deref(),
                    &self.emitter,
                )
            }
            "accounts.cancelSignIn" => self.sign_ins.cancel(request),
            "accounts.keyBefore" => crate::key_entry::before(
                request,
                self.project_of(request),
                self.settings.as_deref(),
            ),
            "accounts.storeKey" => crate::key_entry::store_key(
                request,
                self.project_of(request),
                self.settings.as_deref(),
            ),
            other => Err(Failure::bad_request(format!("unknown method `{other}`"))),
        }
    }

    /// The project of the open session a request names, where it names one.
    fn project_of(&self, request: &Request) -> Option<&Path> {
        request
            .optional_string("session")
            .and_then(|id| self.open.get(&id))
            .map(|open| open.project.as_path())
    }

    /// Whether a newer release than this one is recorded, as a yes or no and never the version
    /// the record names (UPDATE-5, UPDATE-12). `newer` is null where nothing is recorded.
    fn update_status(&self) -> Value {
        let setting = crate::settings::update_check(self.settings.as_deref());
        crate::update_status::answer(
            bravebot_update::desktop_status(setting),
            env!("CARGO_PKG_VERSION"),
        )
    }

    /// Which build of the agent is behind this.
    ///
    /// Worth surfacing in the interface: a transcript is read after the fact, usually
    /// because something in it went wrong, and the first question is which code produced
    /// it.
    fn info(&self) -> Value {
        json!({
            "capabilities": { "sessionView": crate::view::capability(), "actionTargets": crate::view::action_targets() },
            "build": crate::agent_build(),
            "version": env!("CARGO_PKG_VERSION"),
            "defaultModel": crate::settings::config(None, self.settings.as_deref()).ok().map(|config| config.default_model),
            "configured": crate::settings::config(None, self.settings.as_deref()).is_ok(),
            "home": bravebot_session::store::directory().map(|d| d.display().to_string()),
        })
    }

    /// Whether to ask which of the stored accounts' models a conversation uses, and the rows to ask
    /// with ([BACKEND-39](../../../docs/specs/backends.md#BACKEND-39)), as the terminal's start
    /// decides it.
    ///
    /// The model in force is the `model` the window picked for the conversation, else the session's
    /// recorded one, else the one a turn naming none is asked on ([`Self::model_in_force`]): the pick
    /// recorded with `/model` where it is in force, and otherwise the configured default. Either of
    /// the first two is a model named, which is never asked about, except that a session's is not
    /// where it is the configured default. Where the model in force is served, or no sign-in is
    /// stored, the answer is `{asks: false}` and no account is asked for its listing.
    fn models_to_start_on(&self, request: &Request) -> Result<Value, Failure> {
        let open = self
            .open
            .get(&request.string("session")?)
            .ok_or_else(Failure::no_such_session)?;
        let picked = crate::models::selection(request.params.get("model"))?;
        let config = crate::settings::config(Some(&open.project), self.settings.as_deref())?;
        let in_force = picked
            .clone()
            .or_else(|| open.model.clone())
            .or_else(|| self.model_in_force(&open.project).0)
            .unwrap_or_else(|| config.default_model.clone());
        // A session records the model its turn ran on, which is the default where nothing was
        // picked; that is no model named, so a default the session ran on still asks.
        let named = picked.or_else(|| {
            open.model
                .clone()
                .filter(|model| model != &config.default_model)
        });
        let serving = crate::models::serving(&config, &in_force);
        Ok(
            match bravebot_agent::backend::accounts_to_ask(&serving, named.as_deref()) {
                Some(accounts) => crate::models::to_start_on(&config, accounts),
                None => json!({ "asks": false }),
            },
        )
    }

    // ------------------------------------------------------------ sessions

    fn list(&mut self, request: &Request) -> Result<Value, Failure> {
        let listed = match request.optional_string("directory") {
            Some(directory) => store::list_project(&PathBuf::from(directory)),
            None => store::list_all(),
        };

        // The roster is read once per call, not once per row.
        let roster: std::collections::HashMap<String, bravebot_session::jobs::Seen> =
            bravebot_session::jobs::Roster::readable()
                .map(|roster| roster.list())
                .unwrap_or_default()
                .into_iter()
                .map(|seen| (seen.job.id.clone(), seen))
                .collect();

        let sessions: Vec<Value> = listed
            .iter()
            .map(|entry| {
                json!({
                    "id": entry.summary.id,
                    "directory": entry.project.display().to_string(),
                    "project": entry.project_name(),
                    "branch": entry.summary.branch,
                    // Carried to the row as the string the record holds. Nothing here reads it.
                    "pullRequest": entry.summary.pull_request,
                    // The session this one was handed off from (SESSION-34), which the summary
                    // keeps only where it is a session id.
                    "handedOffFrom": entry.summary.handed_off_from,
                    "title": entry.summary.title,
                    "updated": entry.summary.updated,
                    "bytes": entry.summary.bytes,
                    // Whether the record is a manifest run. A run has no conversation, so it
                    // is read with `manifest.read` and `session.open` refuses it.
                    "manifest": entry.summary.manifest,
                    // The BG-6 state of the background process that holds or held the record, or
                    // null where none ever has. A fixed word about the process, so nothing from
                    // content reaches the row (BG-5).
                    "background": roster.get(&entry.summary.id).map(|seen| seen.state().word()),
                })
            })
            .collect();

        Ok(json!({ "sessions": sessions }))
    }

    /// Open a stored session. A record another process holds, or one written after it was read, is
    /// refused after a bounded wait for what is still working for sessions this bridge closed: that
    /// work may be writing the record, and a session opened again as it closed is its person's own
    /// and not another process's. The record is then read afresh, so nothing in the session comes
    /// from the older copy (SESSION-38).
    fn open_session(&mut self, request: &Request) -> Result<Value, Failure> {
        if let Stored::Opened(opened) = self.open_stored(request)? {
            return Ok(opened);
        }
        self.closing.retain(|closing| !closing.is_idle());
        if !self.closing.is_empty() {
            crate::workers::Workers::all_end_within(&self.closing, CLOSED_SESSIONS_WAIT);
        }
        match self.open_stored(request)? {
            Stored::Opened(opened) => Ok(opened),
            Stored::Refused(held) => Err(Failure::bad_request(held.refusal())),
        }
    }

    fn open_stored(&mut self, request: &Request) -> Result<Stored, Failure> {
        let directory = PathBuf::from(request.string("directory")?);
        let id = request.string("id")?;

        let record = store::load(&directory, &id).ok_or_else(|| {
            Failure::new(
                ErrorCode::NoSuchSession,
                format!("no session `{id}` in {}", directory.display()),
            )
        })?;
        // A manifest run has no conversation to resume (MANIFEST-11). Opening one as a session
        // would offer to continue a run that cannot be continued, so it is refused, as the
        // terminal's picker refuses it.
        if record.manifest.is_some() {
            return Err(Failure::bad_request(format!(
                "`{id}` is a manifest run, which cannot be continued. Read it with manifest.read"
            )));
        }

        // A running background session holds its record, and a second process writing it forks
        // the conversation (BG-9). The terminal refuses it the same way.
        if bravebot_session::jobs::is_running(&id) {
            return Err(Failure::bad_request(bravebot_session::jobs::held_refusal(
                &id,
                usize::MAX,
            )));
        }

        // A record that recorded a trust map was answered for by the person now resuming
        // it, and inherits it. One that did not is asked again: nothing recorded is not
        // the same as nothing trusted, and reading an absent map as an empty one would
        // answer on behalf of somebody who was never asked.
        let opening = Opening::of(&directory, record.trust_map(&directory));
        let reported = opening.json(&directory);
        // A kept answer settles a record that kept no map, and the session then opens known, as a
        // fork of it does: `known: false` is the one sign that the question was put.
        let settled = opening
            .remembered
            .is_some()
            .then(|| json!({ "known": true, "rules": rules_json(&opening.trust) }));
        // Held from here for as long as the session stays open, so a record a terminal holds is
        // refused in the words the terminal uses (SESSION-38).
        let mut state = match State::resumed(&directory, &record, opening.trust) {
            Ok(state) => state,
            Err(held) => return Ok(Stored::Refused(held)),
        };
        state.account = self.account_session(&directory);
        state.spend_limit = self.spend_limit(&directory);

        let auto_vetting = self.auto_vetting(&directory);
        let handle = self.mint(
            Open::opened(
                directory.clone(),
                state,
                opening.answered,
                opening.keeping,
                auto_vetting,
            )
            .starting_in(self.opening_mode(&directory))
            .reaching_auto(!self.opening_in_ask),
        );
        self.ask_about_trust(&handle);
        let rules = self.open_under_rules(&handle, None);
        // The record's own map is that session's user's answer, and the session asks nothing it
        // did not grant (PERM-10). A kept yes is the person here answering (TRUST-23).
        self.settle_questions(
            &handle,
            if settled.is_some() {
                bravebot_agent::opening::Whence::Asked
            } else {
                bravebot_agent::opening::Whence::Resumed
            },
        );
        if let Some(open) = self
            .open
            .get(&handle)
            .filter(|_| !record.checkouts.is_empty() || !record.touched.is_empty())
        {
            let settings = crate::settings::layers(Some(&directory), self.settings.as_deref());
            take_back_checkouts(open, &record, &settings);
        }
        let loops = self
            .open
            .get(&handle)
            .and_then(|open| resumed_loops(open, &directory, self.settings.as_deref()));

        let mut opened = self.recount(&handle, &directory, &record, auto_vetting);
        // The sentence is the person's, in their language (OPEN-7). Null where nothing is open,
        // so the window shows nothing (OPEN-6).
        opened["openLoops"] = loops
            .and_then(|loops| loops.left_open())
            .map_or(Value::Null, |said| json!(said));
        opened["settingsRules"] = rules;
        opened["scratch"] = self.scratch_report(&handle);
        if let Some(open) = self.open.get(&handle)
            && let Ok(state) = open.state.lock()
        {
            opened["rewind"] = json!(rewind_json(&state, &directory));
        }
        if let Some(settled) = settled {
            opened["trust"] = settled;
        }
        merge(&mut opened, reported);
        merge(&mut opened, self.questions_report(&handle));
        Ok(Stored::Opened(opened))
    }

    /// Settle the permission rules the session opened as `handle` runs under, and return them
    /// as a front end reads them.
    ///
    /// Read from the settings files once, here, and kept by the session (PERM-12). `inherited`
    /// is a parent's rules, which a fork takes in place of reading the files again. Whether the
    /// file tools are held to the project comes with them (PERM-16), and whether bypass is out of
    /// reach (PERM-17).
    ///
    /// The layers read are also what the questions after the trust question ask about, so they are
    /// held until those are settled.
    fn open_under_rules(
        &mut self,
        handle: &str,
        inherited: Option<crate::rules::SettingsRules>,
    ) -> Value {
        let Some(open) = self.open.get_mut(handle) else {
            return Value::Null;
        };
        let rules = inherited.unwrap_or_else(|| {
            let settings = crate::settings::layers(Some(&open.project), self.settings.as_deref());
            let rules = crate::rules::SettingsRules::read(&settings, &open.project);
            if self.putting_project_questions {
                open.questions = Questions::Unsettled(Box::new(settings));
            }
            rules
        });
        let reported = rules.json();
        held_to(open, rules);
        reported
    }

    /// The session `session.new` opens on `project` with `state`, before it is minted: with its
    /// trust answer, the vetting its settings ask for and the mode it starts in.
    fn opened_new(
        &self,
        project: &Path,
        state: State,
        answered_trust: bool,
        keeping: Option<(trusted::Store, trusted::Identity)>,
    ) -> Open {
        Open::opened(
            project.to_path_buf(),
            state,
            answered_trust,
            keeping,
            self.auto_vetting(project),
        )
        .starting_in(self.opening_mode(project))
        .reaching_auto(!self.opening_in_ask)
    }

    /// The scope a session `session.new` opened on `directory` now would hold before anything is
    /// answered in it, which is what a device is approved for when it is paired (decision 18 in
    /// `docs/design/mobile/decisions-and-tradeoffs.md`). It is built as `session.new` builds the
    /// session, under the rules it would open under, and nothing is minted or written. `machine` is
    /// the state directory and the administrator's settings the session would read. `None` where the
    /// scope cannot be read.
    pub fn scope_of_a_new_session(
        &self,
        directory: &Path,
        machine: &bravebot_agent::servers::Machine,
    ) -> Option<bravebot_core::scope::Scope> {
        let opening = Opening::of(directory, None);
        let mut open = self.opened_new(
            directory,
            State::fresh(opening.trust),
            opening.answered,
            opening.keeping,
        );
        let settings = crate::settings::layers(Some(directory), self.settings.as_deref());
        held_to(
            &mut open,
            crate::rules::SettingsRules::read(&settings, directory),
        );
        scope::scope_of(&open, &settings, &machine.managed, &machine.home)
    }

    /// Settle the questions the session opened as `handle` puts once its trust question is answered,
    /// where it is: the proposed `allow` rules the record does not already grant (PERM-15), then
    /// each directory named in `additionalDirectories`, one at a time (TRUST-9).
    ///
    /// `whence` is where the answer came from. Bypass answers in its place, as it does in the
    /// terminal, and opens the named directories unasked. A resumed session opens none: the ones it
    /// has open are the ones its record reopened. A session settled already, or still waiting on
    /// the trust question, is left as it is.
    fn settle_questions(&mut self, handle: &str, whence: bravebot_agent::opening::Whence) {
        use bravebot_agent::opening::{
            Named, Whence, mode_answers, named_directories, rules_to_grant,
        };
        let Some(open) = self.open.get_mut(handle) else {
            return;
        };
        if !open.answered_trust || !matches!(open.questions, Questions::Unsettled(_)) {
            return;
        }
        let Questions::Unsettled(settings) = std::mem::take(&mut open.questions) else {
            return;
        };
        let whence = if mode_answers(open.permission_mode.get()) {
            Whence::Unasked
        } else {
            whence
        };
        let store = crate::project_questions::grant_record(&open.project);
        let proposed = bravebot_agent::opening::proposed_rules(&settings);
        let question = rules_to_grant(whence, store.as_ref(), &proposed);
        let rules = crate::rules::SettingsRules::read_granting(
            &settings,
            &open.project,
            crate::rules::Granting {
                granted: &question.granted,
                held: &question.held,
                // Named only where there is something it could hold, as the terminal names it.
                record: store
                    .as_ref()
                    .filter(|_| !proposed.is_empty())
                    .map(bravebot_agent::granted::Store::path),
            },
        );
        if let Ok(mut state) = open.state.lock() {
            state.answers.rules = rules;
            // What the mode granted is the mode's, and the record says so (MODE-4).
            state.answered_by_mode |= whence == Whence::Unasked && !question.granted.is_empty();
        }

        // Resolved now, before anything is asked, so what is asked about is what a yes opens.
        let (names, unasked) = match named_directories(
            whence,
            bravebot_agent::permissions::additional_directories(&settings),
        ) {
            Named::Opening(names) => (names, true),
            Named::Asking(names) => (names, false),
        };
        let workspace = workspace_of(open, &settings, |state| state.lock().ok());
        // A session view carries no way to answer this question, so none is put to a client that
        // attached one: the directories stay unread, and no turn waits on it.
        let viewed = self.emitter.has_view(handle);
        // Found here, before any answer, from which directories exist and nothing they hold.
        let skills: std::collections::VecDeque<&'static str> = workspace
            .as_ref()
            .ok()
            .filter(|_| !viewed)
            .map(|workspace| {
                bravebot_agent::opening::shared_skills_to_ask(whence, workspace)
                    .into_iter()
                    .collect()
            })
            .unwrap_or_default();
        let (mut folders, refused) = match workspace {
            Ok(workspace) if !names.is_empty() => {
                crate::project_questions::named_folders(&workspace, &names)
            }
            _ => Default::default(),
        };
        open.refused_folders = refused;
        if unasked {
            let opened_any = open_unasked(open, &settings, std::mem::take(&mut folders));
            if let Ok(mut state) = open.state.lock() {
                state.answered_by_mode |= whence == Whence::Unasked && opened_any;
            }
        }

        open.questions = if question.needs_asking() {
            Questions::Rules {
                request: crate::project_questions::take(&mut self.project_questions),
                question,
                settings,
                folders,
                skills,
            }
        } else {
            Questions::next_folder(folders, skills, settings, &mut self.project_questions)
        };
        self.put_question(handle);
    }

    /// Send the event for the question the session opened as `handle` has out, if it has one.
    fn put_question(&self, handle: &str) {
        let Some(open) = self.open.get(handle) else {
            return;
        };
        let rules = open.questions.rules_json(&open.project);
        if !rules.is_null() {
            self.emitter
                .send(Event::new("rules.request", handle, rules));
        }
        let folder = open.questions.folder_json();
        if !folder.is_null() {
            self.emitter
                .send(Event::new("folder.request", handle, folder));
        }
        let skills = open.questions.shared_skills_json();
        if !skills.is_null() {
            self.emitter
                .send(Event::new("shared-skills.request", handle, skills));
        }
    }

    /// `session.report.cost`, `.context` and `.request`, the desktop's `/cost`, `/context` and
    /// `/request`. Answered from the session's [`crate::reports::Held`] and never from its state,
    /// so a report asked while a turn holds the state is answered at once (CMD-8).
    fn report(&self, request: &Request) -> Result<Value, Failure> {
        let open = self
            .open
            .get(&request.string("session")?)
            .ok_or_else(Failure::no_such_session)?;
        let held = crate::reports::hold(&open.reports);
        Ok(match request.method.as_str() {
            "session.report.cost" => held.cost(),
            "session.report.request" => held.request(),
            _ => {
                // A session none of whose turns has started here measures against the budget the
                // settings name now, which is the budget its next turn reads.
                let fallback =
                    crate::settings::config(Some(&open.project), self.settings.as_deref())
                        .map_or(0, |config| config.context_budget);
                held.context(fallback)
            }
        })
    }

    /// `session.report.status`, the desktop's `/status`: the session's project, folders, model,
    /// definition, permission and sandbox modes, id, title, turns and tokens, none of which is
    /// read from its state. Between turns the answer also holds the rules, as `permissions.list`
    /// gives them. While a turn runs it holds the trust map and the vouched programs, so the
    /// answer says so and gives no rules rather than waiting for the turn (CMD-8).
    fn report_status(&mut self, request: &Request) -> Result<Value, Failure> {
        let handle = request.string("session")?;
        self.reap(&handle);
        let open = self
            .open
            .get(&handle)
            .ok_or_else(Failure::no_such_session)?;
        // The definition's own model is what its turns ask for, so it goes before the rest. Then
        // the model the window's chat is on, which its next turn sends, so a pick made for that chat
        // alone, or a pick recorded elsewhere since it opened, does not part the two; then the
        // session's, and a session that names none reports the model a turn would be asked on
        // (BACKEND-11).
        let model = open
            .standing
            .model()
            .map(str::to_string)
            .or_else(|| request.optional_string("model"))
            .or_else(|| open.model.clone())
            .or_else(|| self.model_in_force(&open.project).0);
        let mut status = json!({
            "project": open.project.display().to_string(),
            "folders": open
                .folders
                .iter()
                .map(|folder| folder.display().to_string())
                .collect::<Vec<_>>(),
            "model": model,
            "definition": open.standing.name(),
            "definitionSource": open.standing.source(),
            "permissionMode": wire::permission_mode_name(open.permission_mode.get()),
            "sandboxMode": wire::sandbox_mode_name(self.sandbox_mode_in(&open.project, open.sandbox)),
        });
        let reports = crate::reports::hold(&open.reports).status();
        // The goal, where one is set: its spend is counted against the session's total with the
        // running turn's tokens in it (GOAL-13). A chat with no goal says nothing about one.
        let goal = open.goal.lock().ok().map(|slot| {
            crate::goal::snapshot(
                &slot,
                reports["tokens"].as_u64().unwrap_or(0),
                std::time::Instant::now(),
            )
        });
        merge(&mut status, reports);
        if let Some(goal) = goal.filter(|goal| !goal.is_null()) {
            merge(&mut status, json!({ "goal": goal }));
        }
        let running = open.running.is_some();
        merge(
            &mut status,
            if running {
                json!({ "rulesHeldByTurn": true, "rules": Value::Null })
            } else {
                json!({ "rulesHeldByTurn": false, "rules": self.permissions(request, false)? })
            },
        );
        Ok(status)
    }

    /// What a response that may make a question due adds about it: the question out, if any, and
    /// the rules as they stand. Nothing for a bridge that puts none.
    fn questions_report(&self, handle: &str) -> Value {
        let Some(open) = self
            .open
            .get(handle)
            .filter(|_| self.putting_project_questions)
        else {
            return json!({});
        };
        let (rules, folders) = open
            .state
            .lock()
            .map(|state| {
                (
                    state.answers.rules.json(),
                    json!(folders::folders_json(&state.directory_paths())),
                )
            })
            .unwrap_or((Value::Null, Value::Null));
        json!({
            "rulesQuestion": open.questions.rules_json(&open.project),
            "folderQuestion": open.questions.folder_json(),
            "sharedSkillsQuestion": open.questions.shared_skills_json(),
            "foldersRefused": crate::project_questions::refused_json(&open.refused_folders),
            "settingsRules": rules,
            // The folders open beside the project now, which a mode that opens every named
            // directory unasked has already added to, so a window learns them with the questions.
            "folders": folders,
        })
    }

    /// Put the trust question to the window, where the session opened as `handle` is waiting on it.
    fn ask_about_trust(&self, handle: &str) {
        let Some(open) = self.open.get(handle) else {
            return;
        };
        if open.answered_trust {
            return;
        }
        self.emitter.send(Event::new(
            "trust.request",
            handle,
            json!({
                "directory": open.project.display().to_string(),
                // Spelled as a path in a prompt is (PROMPT-1), so a directory or a record that
                // ends in whitespace or holds a byte that is not text is not drawn as another.
                // A client draws these and never `directory` or `keeping`.
                "shownDirectory": bravebot_agent::confirm::shown_path(&open.project),
                "keeping": open.keeping.as_ref().map(|(store, _)| store.path().display().to_string()),
                "shownKeeping": open
                    .keeping
                    .as_ref()
                    .map(|(store, _)| bravebot_agent::confirm::shown_path(store.path())),
                // What a yes grants beyond the files (RUN-5), in the words every front end shows.
                // A window that shows it answers with `confinedLines`, and a client that does not
                // is not taken to have said it.
                "confinedLines": trusted::confined_lines_notice(),
            }),
        ));
    }

    /// What the session opened as `handle` reports about its own directory outside the project
    /// (TRUST-14): the path, or that it has none and why.
    fn scratch_report(&self, handle: &str) -> Value {
        self.open
            .get(handle)
            .and_then(|open| open.state.lock().ok().map(|state| state.scratch.report()))
            .unwrap_or(Value::Null)
    }

    /// A ChatGPT account session, which is sent one level for the whole of a session (BACKEND-22), begun with
    /// the level a turn in `project` would ask for: the recorded pick, ranked against the settings
    /// of that project and of the file selected in the window as BACKEND-43 ranks them.
    fn account_session(
        &self,
        project: &std::path::Path,
    ) -> bravebot_agent::chatgpt::AccountSession {
        let settings = crate::settings::layers(Some(project), self.settings.as_deref());
        bravebot_agent::chatgpt::AccountSession::begin_with(recorded_effort(
            Some(project),
            &settings,
        ))
    }

    /// The spend limit a session opened in `project` starts with: the `limit` setting, where a
    /// project's file may only narrow the person's (TURN-8). The terminal seeds its session the
    /// same way in `Session::adopt_limit`.
    fn spend_limit(&self, project: &std::path::Path) -> bravebot_agent::SpendLimit {
        let settings = crate::settings::layers(Some(project), self.settings.as_deref());
        let limit = bravebot_agent::SpendLimit::new(settings.limit());
        limit.set_ask_percent_left(settings.limit_ask_percent_left());
        limit
    }

    /// The mode a session opened in `project` starts in: auto where the person's own settings say
    /// `permissions.startInAuto`, and asking otherwise (MODE-1, AUTO-1), and asking always for a
    /// bridge built with [`Bridge::opening_in_ask`]. A checkout's file and the managed file are not
    /// read for it, and nothing a request carries chooses it, which is what `session.mode` is for
    /// once the session is open.
    fn opening_mode(&self, project: &std::path::Path) -> PermissionMode {
        if self.opening_in_ask {
            return PermissionMode::Ask;
        }
        match crate::settings::layers(Some(project), self.settings.as_deref()).start_in_auto() {
            true => PermissionMode::Auto,
            false => PermissionMode::Ask,
        }
    }

    /// The name of the mode the session opened as `handle` is in, read off the handle a turn reads so
    /// that what a reply says and what the session does cannot differ. A handle that is not open
    /// names asking.
    fn permission_mode_of(&self, handle: &str) -> &'static str {
        wire::permission_mode_name(
            self.open
                .get(handle)
                .map(|open| open.permission_mode.get())
                .unwrap_or_default(),
        )
    }

    /// Whether nothing puts bypass out of reach of the session opened as `handle`: no setting it
    /// opened under (PERM-17), and no [`Bridge::opening_in_ask`]. A handle that is not open reaches
    /// nothing.
    fn bypass_reachable(&self, handle: &str) -> bool {
        !self.opening_in_ask
            && self
                .open
                .get(handle)
                .is_some_and(|open| !open.bypass_unreachable)
    }

    fn auto_vetting(&self, project: &std::path::Path) -> bool {
        crate::settings::auto_vetting(&crate::settings::layers(
            Some(project),
            self.settings.as_deref(),
        ))
    }

    /// Whether a NEW session in `project` opens with quarantine off: the home layer's setting of
    /// the day, which no project file can turn on. A resumed or forked session never calls this:
    /// it takes the value stored with its record.
    fn quarantine_off_for_a_new_session(&self, project: &std::path::Path) -> bool {
        bravebot_session::store::quarantine_off_for(
            false,
            false,
            crate::settings::quarantine_off(&crate::settings::layers(
                Some(project),
                self.settings.as_deref(),
            )),
        )
    }

    /// The model a turn naming none would be asked on in `directory`, and the sentence saying a
    /// recorded pick was set aside where it was: the pick recorded with `/model` (the one recorded
    /// for `directory` with `/model project` where it has one) where the settings
    /// do not outrank it and something serves it, and otherwise the configured model
    /// ([BACKEND-11](../../../docs/specs/backends.md#BACKEND-11)). No model where the configuration
    /// does not load.
    fn model_in_force(&self, directory: &Path) -> (Option<String>, Option<String>) {
        let Ok(config) = crate::settings::config(Some(directory), self.settings.as_deref()) else {
            return (None, None);
        };
        let settings = crate::settings::layers(Some(directory), self.settings.as_deref());
        let (model, set_aside) = crate::models::in_force(&config, &settings, Some(directory));
        (model.or(Some(config.default_model)), set_aside)
    }

    /// Everything a front-end needs to draw a session it did not watch happen.
    fn recount(
        &self,
        handle: &str,
        directory: &std::path::Path,
        record: &Record,
        auto_vetting: bool,
    ) -> Value {
        // Restored rather than read straight off the record, because restoring is what
        // adds the note saying the quarantine's references no longer name anything — and
        // `recounted` filters that note back out. Going around it would show a transcript
        // subtly unlike the one a resume produces.
        let conversation = bravebot_agent::Conversation::restored(record.conversation.clone());
        let said = wire::recounted(&conversation.recounted());

        let todos = todos_json(&record.todo_rows());

        let (model, set_aside) = self.model_in_force(directory);
        json!({
            "session": handle,
            "model": model,
            "modelSetAside": set_aside,
            "record": {
                "id": record.id,
                "directory": record.directory,
                "branch": record.branch,
                "title": record.title,
                "started": record.started,
                "updated": record.updated,
                "turns": record.turns,
                "tokens": record.tokens,
                "build": record.build,
                "front": record.front,
            },
            "said": said,
            "context": record.conversation.context,
            "contextTokens": record.conversation.measured,
            // As on `turn.done`, and read straight off the record rather than off the restored
            // conversation: it is written down, so a session resumed in a new process knows what
            // compaction had already taken without having to watch it happen.
            "archived": record.conversation.archive.len(),
            "todos": todos,
            // SESSION-36: shown beside the conversation, never sent to the model.
            "notes": notes_json(&record.notes),
            // CMD-8, CMD-16: the questions asked beside the work, never sent to the model.
            "asides": crate::aside::stored_json(&record.asides),
            // SESSION-44: the words of earlier voice calls, shown in the transcript and never sent
            // to the model.
            "voice": voice_json(&record.voice),
            "trust": {
                "known": record.trust.is_some(),
                "rules": record.trust.as_ref().map(|rules| {
                    rules.iter().map(|rule| json!({
                        "path": rule.path,
                        "integrity": rule.integrity,
                    })).collect::<Vec<_>>()
                }),
            },
            "branchNote": bravebot_session::sessions::branch_note(
                record.branch.as_deref(),
                bravebot_session::sessions::branch_of(directory).as_deref(),
            ),
            "buildNote": bravebot_session::sessions::build_note(
                record.build.as_deref(),
                crate::agent_build(),
            ),
            "frontNote": bravebot_session::sessions::front_note(
                record.front.as_deref(),
                crate::FRONT,
            ),
            "autoVetting": auto_vetting,
            // Whether this session runs with quarantine off, as stored with its record: a front end
            // shows the notice when it is true (the desktop window does not yet). Never read from
            // today's setting for a resume.
            "quarantineOff": record.quarantine_off,
            "permissionMode": self.permission_mode_of(handle),
            "bypassReachable": self.bypass_reachable(handle),
            "sandboxMode": wire::sandbox_mode_name(self.sandbox_mode_in(directory, None)),
        })
    }

    fn start_view(&mut self, request: &Request) -> Result<Value, Failure> {
        if request.number("version")? != 1 {
            return Err(Failure::bad_request("unsupported session view version"));
        }
        let handle = request.string("session")?;
        let open = self
            .open
            .get(&handle)
            .ok_or_else(Failure::no_such_session)?;
        if open.running.is_some() {
            return Err(Failure::bad_request("start the view before the first turn"));
        }
        let state = open
            .state
            .lock()
            .map_err(|_| Failure::bad_request("session unavailable"))?;
        if state.handle.is_some() || state.turns != 0 {
            return Err(Failure::bad_request("the view requires a fresh session"));
        }
        drop(state);
        self.emitter.start_view(&handle, open.answered_trust)?;
        // A kept yes to the trust question puts the others before a view can attach, and a view
        // cannot answer the shared skill ones.
        if let Some(open) = self.open.get_mut(&handle) {
            open.questions.drop_shared_skills();
        }
        Ok(json!({"version": 1}))
    }

    fn new_session(&mut self, request: &Request) -> Result<Value, Failure> {
        let named = request.string("directory")?;
        // Before the file system is asked anything: on Windows `is_dir` on a share connects to its host.
        if bravebot_filetype::network_path::is_network_path(&named) {
            return Err(Failure::bad_request(format!(
                "{named} is a network path, and opening a session in one is refused"
            )));
        }
        let directory = PathBuf::from(named);
        let handed_off_from = self.handed_off_from(request)?;

        if !directory.is_dir() {
            return Err(Failure::new(
                ErrorCode::NotADirectory,
                format!("{} is not a directory", directory.display()),
            ));
        }

        let additional = if request.param("directories").is_null() {
            Vec::new()
        } else {
            self.added_directories(&directory, strings(request, "directories")?)?
        };

        let branch = bravebot_session::sessions::branch_of(&directory);
        let auto_vetting = self.auto_vetting(&directory);
        // Nothing carried in, whatever an earlier session here answered, unless a kept yes settles
        // it. Unanswered, the map is empty until they answer; nothing runs before then, so it is
        // never the map a turn uses.
        let opening = Opening::of(&directory, None);
        let reported = opening.json(&directory);
        let mut state = State::fresh(opening.trust);
        state.account = self.account_session(&directory);
        state.spend_limit = self.spend_limit(&directory);
        state.directories = additional;
        state.handed_off_from = handed_off_from;
        // A new session: the home setting of the day, stored with the record the first turn
        // writes, and given to every turn's task.
        let quarantine_off = self.quarantine_off_for_a_new_session(&directory);
        state.quarantine_off = quarantine_off;
        let handle =
            self.mint(self.opened_new(&directory, state, opening.answered, opening.keeping));

        // Nothing is written until the first turn. An opened-and-abandoned window should
        // leave no trace, which is also how `bravebot` behaves.
        self.ask_about_trust(&handle);
        let rules = self.open_under_rules(&handle, None);
        // A kept yes answered the trust question, and the person who gave it is here (TRUST-23).
        self.settle_questions(&handle, bravebot_agent::opening::Whence::Asked);

        let (model, set_aside) = self.model_in_force(&directory);
        let mut made = json!({
            "session": handle,
            "settingsRules": rules,
            "model": model,
            "modelSetAside": set_aside,
            "directory": directory.display().to_string(),
            "branch": branch,
            "autoVetting": auto_vetting,
            "quarantineOff": quarantine_off,
            "scratch": self.scratch_report(&handle),
            "permissionMode": self.permission_mode_of(&handle),
            "bypassReachable": self.bypass_reachable(&handle),
            "sandboxMode": wire::sandbox_mode_name(self.sandbox_mode_in(&directory, None)),
        });
        merge(&mut made, reported);
        merge(&mut made, self.questions_report(&handle));
        Ok(made)
    }

    /// Open `paths` beside `directory`, as `--add-dir` opens one: reachable, and vouched for by
    /// nobody. An entry that is not an absolute path to an existing directory refuses the whole
    /// request before anything is minted, rather than opening the session with some of the list
    /// silently missing. The probe holds the key every turn's workspace holds, read from the same
    /// layers, so a name no turn could reach is refused here with the key named (PERM-16).
    fn added_directories(
        &self,
        directory: &Path,
        paths: Vec<String>,
    ) -> Result<Vec<bravebot_agent::ScratchDirectory>, Failure> {
        let reads_stay_inside = crate::rules::reads_stay_in_workspace(
            &crate::settings::layers(Some(directory), self.settings.as_deref()),
            &bravebot_config::Managed::load(),
        );
        let mut probe = Workspace::new(directory)
            .map_err(|error| Failure::new(ErrorCode::Internal, error.to_string()))?
            .with_reads_kept_inside(reads_stay_inside);
        for path in paths {
            probe
                .add_directory(&path)
                .map_err(|error| Failure::bad_request(error.to_string()))?;
        }
        // Counted for the settings layered from here on, which decide whether the file the process
        // was started on may grant where the sandbox cannot hold it back (#2599). Kept for the
        // life of the process, so a closed session leaves a root that only withholds. Each is held
        // as the directory the probe recorded when it opened it (SANDBOX-18).
        let mut opened = Vec::new();
        for added in probe.added_session_directories() {
            bravebot_config::add_writable_directory(added.path().to_path_buf());
            opened.push(added);
        }
        Ok(opened)
    }

    /// The id of the record a new chat is handed off from, read from the chat this bridge holds
    /// open under the `handedOffFrom` handle (SESSION-34).
    ///
    /// The id comes from the bridge's own state and never from text the window sent, as
    /// [`Handle::hand_off_from`] requires. A handle the bridge does not hold, and a chat with no
    /// record to link back to, are refused before anything is created.
    fn handed_off_from(&self, request: &Request) -> Result<Option<String>, Failure> {
        let source = match request.params.get("handedOffFrom") {
            None | Some(Value::Null) => return Ok(None),
            Some(Value::String(source)) => source,
            Some(_) => return Err(Failure::bad_request("`handedOffFrom` must be a string")),
        };
        let open = self.open.get(source).ok_or_else(|| {
            Failure::bad_request("the chat to hand off from is not open in this window")
        })?;
        // Tried rather than waited for: a worker holds the chat's state for the whole of its turn
        // or compaction, and dispatch is one thread, so waiting would stop this bridge answering
        // anything, including the question that turn may be blocked on.
        let state = match open.state.try_lock() {
            Ok(state) => state,
            Err(std::sync::TryLockError::WouldBlock) => {
                return Err(Failure::bad_request(
                    "Wait for what is running in the chat to hand off from to finish first.",
                ));
            }
            Err(std::sync::TryLockError::Poisoned(_)) => {
                return Err(Failure::new(
                    ErrorCode::Internal,
                    "the session's state is unavailable",
                ));
            }
        };
        state
            .handle
            .as_ref()
            .and_then(Handle::resumable)
            .map(|id| Some(id.to_string()))
            .ok_or_else(|| {
                Failure::bad_request("the chat to hand off from has no record to link back to")
            })
    }

    /// Begin a session from part of another one.
    ///
    /// The cut is named by an ordinal over the prompts the transcript drew, and by the text of
    /// the prompt at that ordinal. Both, because they check each other: the ordinal says where,
    /// and the text says that the front-end's idea of where agrees with the conversation's. A
    /// window can count differently — the agent writes user-role messages of its own that a
    /// transcript draws but nobody typed — and a fork taken one prompt away from where somebody
    /// pointed is worse than one that did not happen.
    ///
    /// Nothing is written. The child's id is real and reserved from here, but its record appears
    /// on its first turn like any other session's, so a fork opened and abandoned leaves no
    /// trace. See `docs/phase-0-rpc-protocol.md` §7.1.
    fn fork_session(&mut self, request: &Request) -> Result<Value, Failure> {
        let handle = request.string("session")?;
        let ordinal = request.number("prompt")? as usize;
        let text = request.string("text")?;
        self.fork_from(&handle, Take::Before { ordinal, text })
    }

    /// A session holding the whole of the conversation the open session `handle` holds, for a
    /// front end whose protocol names no place to cut (ACP-28). The answer is `session.fork`'s.
    ///
    /// `directory` must be the source's own project, and `directories` are the only folders the
    /// fork opens beside it. Not a method of this protocol, since a folder opened from a list is a
    /// folder nobody picked in a window.
    pub fn fork_whole(
        &mut self,
        handle: &str,
        directory: &str,
        directories: Vec<String>,
    ) -> Result<Value, Failure> {
        self.fork_from(
            handle,
            Take::Whole {
                directory: directory.to_string(),
                directories,
            },
        )
    }

    #[expect(
        clippy::needless_pass_by_value,
        reason = "each caller builds the cut for this one fork"
    )]
    #[expect(
        clippy::too_many_lines,
        reason = "both forks share one pass over the source's state"
    )]
    fn fork_from(&mut self, handle: &str, take: Take) -> Result<Value, Failure> {
        self.reap(handle);

        let open = self.open.get(handle).ok_or_else(Failure::no_such_session)?;
        // Refused rather than queued, and not out of tidiness: a worker holds the session's
        // state for the whole of its turn, and dispatch is one thread. A fork that waited for
        // the lock would stop this bridge answering anything — including the question the turn
        // is blocked on, which is the thing that would let it finish.
        if open.running.is_some() {
            return Err(Failure::new(
                ErrorCode::TurnInFlight,
                "a turn is running in the session being forked",
            ));
        }
        open.not_compacting()?;
        if let Take::Whole { directory, .. } = &take {
            same_directory(directory, &open.project)?;
        }

        let project = open.project.clone();
        let answered_trust = open.answered_trust;
        let auto_vetting = open.auto_vetting;
        let bypass_unreachable = open.bypass_unreachable;
        let bypass_bar = open.bypass_bar.clone();
        // A question the parent has not answered is the child's to answer, since the child carries
        // on the same session and is refused turns until it is.
        let questions = open.questions.clone();
        let refused_folders = open.refused_folders.clone();

        // Everything needed is copied out under the lock and the lock is dropped before any of
        // it is used. A fork does no I/O and no thinking, but holding a session's state across
        // work is the habit that turns into a stall later.
        let (
            snapshot,
            said,
            trust,
            programs,
            directories,
            todos,
            parent,
            inherited,
            touched,
            by_mode,
            work,
            written,
            agent,
            checked_out,
            turns_run,
            titled_by,
        ) = {
            let state = open
                .state
                .lock()
                .map_err(|_| Failure::new(ErrorCode::Internal, "session state is poisoned"))?;
            // A fork holds a handle before anything is written, and a whole copy of one would be
            // of a session no turn has run in (ACP-28).
            let Some(parent) = state.handle.as_ref().filter(|handle| {
                matches!(take, Take::Before { .. }) || handle.resumable().is_some()
            }) else {
                return Err(Failure::bad_request(
                    "this session has not been written down yet, so there is nothing to fork from",
                ));
            };
            // What the record keeps and nothing else: a server approved, a run prompt drawn and a
            // file agreed to hold a secret were answers given to the parent.
            let (trust, programs, rules) = state.answers.what_a_record_keeps();
            (
                state.conversation.snapshot(),
                state.conversation.recounted(),
                trust.clone(),
                programs.clone(),
                state.directories.clone(),
                state.todos.clone(),
                parent.clone(),
                rules.clone(),
                // The names the parent's file tools reached, which the record carries and a
                // fork keeps with the conversation it copies (SESSION-18). A parent that has
                // run no turn here and was not resumed holds none.
                state
                    .kept
                    .as_ref()
                    .map(bravebot_agent::workspace::KeptBetweenTurns::touched_record),
                state.answered_by_mode,
                // What the parent did and wrote is on disk whatever the cut, so the child carries
                // it as a resume does (OPEN-6).
                state.work,
                state.written.clone(),
                // The name the parent's record carries, which the child settles for itself
                // (ADDRESS-3). A bot's is not recorded, so a fork of its chat has none.
                state.agent.clone(),
                // Where the parent's checkouts are, placed or not, which the child is not given.
                state
                    .kept
                    .as_ref()
                    .map(bravebot_agent::workspace::KeptBetweenTurns::checkouts)
                    .unwrap_or_default()
                    .into_iter()
                    .map(|checkout| checkout.path)
                    .chain(parent.unplaced_checkouts().map(Path::to_path_buf))
                    .collect::<Vec<_>>(),
                state.turns,
                state.first_prompt.clone(),
            )
        };

        // A fork carries no checkout and none of the rules copied for one (CHECKOUT-16).
        let mut trust = trust;
        for checkout in &checked_out {
            trust.withdraw_beneath(&bravebot_agent::workspace::key_of(checkout));
        }

        // The place the child's history ends, the folders it opens, and what it is cut before.
        let (kept, prefill, turns, directories) = match &take {
            Take::Before { ordinal, text } => {
                let ordinal = *ordinal;
                if crate::fork::imported_in(&snapshot.archive)
                    && ordinal < crate::fork::prompts(&said).len()
                {
                    return Err(Failure::bad_request(
                        "this session holds words copied from another program, \
                         which a fork does not carry into a request",
                    ));
                }
                let cut = crate::fork::cut(&snapshot, &said, ordinal).ok_or_else(|| {
                    Failure::bad_request(format!("no prompt {ordinal} to fork in front of"))
                })?;
                if cut.prompt != *text {
                    return Err(Failure::bad_request(
                        "the prompt at that position is not the one this fork names; \
                         reopen the session and fork again",
                    ));
                }
                (cut.before, cut.prompt, ordinal, directories)
            }
            // Nothing is cut, so the words copied from another program stay where they are.
            Take::Whole {
                directories: listed,
                ..
            } => {
                let opened = self.added_directories(&project, listed.clone())?;
                // A rule beneath a folder the child does not open would vouch for files nothing
                // there can open, and for whatever the name leads to if it were opened later, so
                // it is withdrawn as a resume withdraws it (TRUST-9, SANDBOX-18).
                // Resolved as each folder's path was, so a link in the project's does not hide
                // the folder that holds it.
                let here = std::fs::canonicalize(&project).unwrap_or_else(|_| project.clone());
                for held in &directories {
                    let reopened = opened
                        .iter()
                        .any(|one| one.path() == held.path() && one.identity() == held.identity());
                    if !reopened && !here.starts_with(held.path()) {
                        trust.withdraw_beneath(&bravebot_agent::workspace::key_of(held.path()));
                    }
                }
                (snapshot.clone(), String::new(), turns_run, opened)
            }
        };

        // What the child's own transcript reads as, from the same projection a resume uses, so
        // the front-end draws the fork from what the conversation says rather than from a slice
        // of what it happened to have on screen.
        let before = bravebot_agent::Conversation::restored(kept.clone()).recounted();
        let recounted = wire::recounted(&before);
        // The first thing said in the history the child keeps, which is what titles it. Without
        // this a fork would be named after the prompt that replaced the one it was cut at, and a
        // list of forks would say nothing about where any of them came from.
        let first_said = crate::fork::prompts(&before)
            .first()
            .map(|prompt| (*prompt).to_string());
        // A whole copy is the source's session carried on, so it goes by the source's title, which
        // a rename may have changed since the first thing said.
        let first_prompt = match &take {
            Take::Before { .. } => first_said,
            Take::Whole { .. } => Some(parent.title().to_string())
                .filter(|title| !title.is_empty())
                .or(titled_by)
                .or(first_said),
        };

        // Cut to the same place the conversation was: a turn's plan belongs to the turn, and the
        // child has the turns before the cut and no others.
        let todos: std::collections::BTreeMap<_, _> = todos
            .into_iter()
            .filter(|(turn, _)| *turn <= turns)
            .collect();
        // The child knows its map exactly when the parent did. A parent still holding the
        // question (a record written before maps were kept) hands the question down, which a
        // kept answer about the directory settles as it would for the parent.
        let opening = Opening::of(&project, answered_trust.then_some(trust));
        let reported = opening.json(&project);
        let known = opening.answered;
        let rules = rules_json(&opening.trust);

        let mut begun = self.begin_unique(&project)?;
        // A fork carries on the session it was cut from: the parent's stored value, never today's
        // setting.
        let quarantine_off =
            bravebot_session::store::quarantine_off_for(true, parent.quarantine_off(), false);
        begun = begun.with_quarantine_off(quarantine_off);
        // The parent's voice lines, held for the child's first record and not written yet, as a
        // fork keeps them (SESSION-44).
        let voice = parent.voice().to_vec();
        begun.carry_voice(voice.clone());
        begun.inherit_rewind_warnings(&parent);
        // The fork's record names the service that answered the parent until a turn of its own
        // replaces it, as the record a terminal fork copies does (SESSION-11).
        if let Some(service) = parent.service() {
            begun.set_service(service);
        }
        let parent_id = parent.id().to_string();
        let parent_title = parent.title().to_string();
        let id = begun.id().to_string();

        let opening_mode = self.opening_mode(&project);
        let child = self.mint(
            Open::opened(
                project.clone(),
                {
                    let mut forked = State::forked(
                        begun,
                        kept,
                        opening.trust,
                        programs,
                        directories,
                        turns,
                        todos.clone(),
                        first_prompt,
                    );
                    // The map is the parent's, so what the mode answered in it is still the mode's.
                    forked.answered_by_mode = by_mode;
                    forked.quarantine_off = quarantine_off;
                    forked.work = work;
                    forked.written = written;
                    forked.agent = agent;
                    // Taken as the last turn's, as a resume takes it (OPEN-3, OPEN-6). The child
                    // keeps no checkouts.
                    if let Ok(workspace) = Workspace::new(&project) {
                        // The fork starts with no goal (GOAL-12).
                        let loops = crate::open_loops::of(&forked, &workspace, false);
                        forked.open_loops.ended_with(loops);
                    }
                    forked.account = self.account_session(&project);
                    forked.spend_limit = self.spend_limit(&project);
                    forked
                },
                // Inherited along with the map itself: the same person, in the same directory, in
                // the same window, so asking again would be asking somebody to answer twice.
                opening.answered,
                opening.keeping,
                // The parent's, not read again: the child's transcript is the parent's up to the cut,
                // and the notice at its top says what the parent opened under.
                auto_vetting,
            )
            .starting_in(opening_mode)
            .reaching_auto(!self.opening_in_ask),
        );
        self.ask_about_trust(&child);
        // The parent's, not read again, for the reason auto-vetting is: a fork carries on the
        // session it was cut from.
        let settings_rules = self.open_under_rules(
            &child,
            Some(crate::rules::SettingsRules {
                // What the parent's own reply said. Its rules may have been read again since, when
                // its questions were settled.
                bypass_unreachable,
                bypass_bar,
                ..inherited
            }),
        );
        if let Some(open) = self.open.get_mut(&child) {
            open.questions = questions.renumbered(&mut self.project_questions);
            open.refused_folders = refused_folders;
        }
        self.put_question(&child);
        // A parent still waiting on the trust question hands down the questions after it too, which
        // a kept yes about the directory settles for the child.
        self.settle_questions(&child, bravebot_agent::opening::Whence::Asked);
        if let Some(touched) = touched.filter(|touched| !touched.is_empty())
            && let Some(open) = self.open.get(&child)
        {
            let settings = crate::settings::layers(Some(&project), self.settings.as_deref());
            take_back_touched(open, &touched, &settings);
        }

        let title = if parent_title.is_empty() {
            store::load(&project, &parent_id).map(|record| record.title)
        } else {
            Some(parent_title)
        };

        let mut forked = json!({
            "session": child,
            "id": id,
            "directory": project.display().to_string(),
            "branch": bravebot_session::sessions::branch_of(&project),
            "said": recounted,
            "voice": voice_json(&voice),
            "prefill": prefill,
            "context": snapshot.context,
            "contextTokens": snapshot.measured,
            "turns": turns,
            "todos": todos_json(&todos),
            "trust": { "known": known, "rules": if known { Value::from(rules) } else { Value::Null } },
            "autoVetting": auto_vetting,
            "quarantineOff": quarantine_off,
            "permissionMode": self.permission_mode_of(&child),
            "bypassReachable": self.bypass_reachable(&child),
            "sandboxMode": wire::sandbox_mode_name(self.sandbox_mode_in(&project, None)),
            "settingsRules": settings_rules,
            "scratch": self.scratch_report(&child),
            "parent": {
                "id": parent_id,
                "directory": project.display().to_string(),
                "title": title,
                "prompt": turns,
            },
        });
        merge(&mut forked, reported);
        merge(&mut forked, self.questions_report(&child));
        Ok(forked)
    }

    /// Remove a stored session from disk (SESSION-30).
    ///
    /// Keyed on the `directory` and `id` the list gave, like `session.open`, and nothing read out
    /// of a record decides any part of it. A session this bridge has open is refused rather than
    /// closed from under its window: a turn that saved afterwards would write the record again.
    fn delete_session(&mut self, request: &Request) -> Result<Value, Failure> {
        let directory = PathBuf::from(request.string("directory")?);
        let id = request.string("id")?;

        let using = self.in_use(&directory);
        if let Some(&(_, running)) = using.held.iter().find(|(held, _)| *held == id) {
            return Err(if running {
                Failure::new(
                    ErrorCode::TurnInFlight,
                    "a turn is running in the session being deleted",
                )
            } else {
                Failure::bad_request(
                    "the session is open; close it with session.close before deleting it",
                )
            });
        }
        if let Some(running) = using.busy {
            return Err(if running {
                Failure::new(
                    ErrorCode::TurnInFlight,
                    "a turn is running in a session of this project, so the session being deleted cannot be told apart from it; wait for the turn to end",
                )
            } else {
                Failure::bad_request(
                    "a session of this project is in use, so the session being deleted cannot be told apart from it; try again",
                )
            });
        }

        store::delete(&directory, &id).map_err(|refusal| match refusal {
            bravebot_session::sessions::Deletion::Invalid => {
                Failure::bad_request(format!("`{id}` is not a session name"))
            }
            bravebot_session::sessions::Deletion::NotFound => Failure::new(
                ErrorCode::NoSuchSession,
                format!("no session `{id}` in {}", directory.display()),
            ),
            bravebot_session::sessions::Deletion::Failed(error) => Failure::new(
                ErrorCode::Internal,
                format!("could not delete session `{id}`: {error}"),
            ),
        })?;
        Ok(json!({ "deleted": true }))
    }

    /// The ids the sessions this bridge has open in `directory`'s store hold, and whether one of
    /// them is in use.
    ///
    /// A worker keeps a session's lock for the whole of its turn, so the id of a session with a
    /// turn running cannot be read. Such a session is `busy` rather than a holder of any id.
    fn in_use(&mut self, directory: &Path) -> InUse {
        let handles: Vec<String> = self.open.keys().cloned().collect();
        for handle in &handles {
            self.reap(handle);
        }
        let key = bravebot_session::sessions::key_for(directory);
        let mut using = InUse::default();
        for open in self
            .open
            .values()
            .filter(|open| bravebot_session::sessions::key_for(&open.project) == key)
        {
            match open.state.try_lock() {
                Ok(state) => {
                    if let Some(held) = state.handle.as_ref() {
                        using
                            .held
                            .push((held.id().to_string(), open.running.is_some()));
                    }
                }
                Err(_) => using.busy = using.busy.or(Some(open.running.is_some())),
            }
        }
        using
    }

    /// Remove every stored session a project wrote (CLI-33), or say which a purge would remove.
    ///
    /// A purge removes only the ids the request names that a plan made now would remove, so a
    /// session saved after the window asked is not swept with the rest. An id a background session
    /// holds, or that a session open here holds, is left.
    fn purge_sessions(&mut self, request: &Request) -> Result<Value, Failure> {
        use bravebot_session::sessions;
        let directory = named_directory(request)?;
        let dry_run = request.flag("dryRun", false);
        let named = if dry_run {
            Vec::new()
        } else {
            strings(request, "ids")?
        };
        let using = self.in_use(&directory);
        let plan = sessions::purge_plan(&directory, |id| {
            using.held.iter().any(|(held, _)| held == id) || bravebot_session::jobs::is_running(id)
        });

        if dry_run {
            let listed = sessions::list(&directory);
            let delete: Vec<Value> = plan
                .delete
                .iter()
                .filter_map(|id| listed.iter().find(|session| &session.id == id))
                .map(|session| {
                    json!({
                        "id": session.id,
                        "title": bravebot_session::search::clean(&session.title, LONGEST_TITLE),
                        "updated": session.updated,
                    })
                })
                .collect();
            return Ok(json!({ "delete": delete, "held": plan.held }));
        }

        if let Some(running) = using.busy {
            return Err(if running {
                Failure::new(
                    ErrorCode::TurnInFlight,
                    "a turn is running in a session of this project; wait for it to end before deleting the project's sessions",
                )
            } else {
                Failure::bad_request(
                    "a session of this project is in use, so the sessions being deleted cannot be told apart from it; try again",
                )
            });
        }
        let chosen = sessions::Purge {
            delete: plan
                .delete
                .into_iter()
                .filter(|id| named.contains(id))
                .collect(),
            held: plan
                .held
                .into_iter()
                .filter(|id| named.contains(id))
                .collect(),
        };
        let failed = sessions::purge(&directory, &chosen);
        let deleted: Vec<&String> = chosen
            .delete
            .iter()
            .filter(|id| !failed.contains(id))
            .collect();
        Ok(json!({ "deleted": deleted, "failed": failed, "held": chosen.held }))
    }

    fn close_session(&mut self, request: &Request) -> Result<Value, Failure> {
        self.close(&request.string("session")?)?;
        Ok(json!({}))
    }

    /// Close every open session and return the workers each one still has running.
    pub fn stop_all(&mut self) -> Vec<Arc<crate::workers::Workers>> {
        let handles: Vec<String> = self.open.keys().cloned().collect();
        handles
            .iter()
            .filter_map(|handle| self.close(handle).ok())
            .collect()
    }

    /// Say which kinds of question the session's clients can answer from now on. A question of
    /// another kind is refused when it is asked, without being shown; one already waiting is not
    /// touched. An empty list is nobody.
    pub fn set_answerable(&mut self, handle: &str, kinds: &[Kind]) -> Result<(), Failure> {
        if !self.open.contains_key(handle) {
            return Err(Failure::no_such_session());
        }
        self.answerers_of(handle).only(kinds)
    }

    /// A client of the session is gone, and the ones left can answer only `kinds`, which is
    /// nobody where it is empty. The question waiting is refused and shown as resolved if its kind
    /// is not among them, and stays waiting if it is. The turn or run goes on either way: what it
    /// asks next is refused when asked unless its kind is among them. Nothing happens to a session
    /// with no question waiting beyond the change of who can answer.
    pub fn narrow_answerable(&mut self, handle: &str, kinds: &[Kind]) {
        if !self.open.contains_key(handle) {
            return;
        }
        let answerers = self.answerers_of(handle);
        let running = self.open.get(handle).and_then(|open| open.running.as_ref());
        // A turn being cancelled has its question refused by the cancel, and the view keeps the
        // name of the client that cancelled it.
        let acting = if running.is_some_and(|running| running.cancel.is_cancelled()) {
            Acting::Same
        } else {
            // Nobody answered it: the clients that could have are gone.
            Acting::Nobody
        };
        crate::running::narrow(&answerers, running, kinds, |request| {
            self.emitter.view_answered(handle, request, acting);
        });
    }

    /// The connections of the session that are not devices can now answer only `local`, so a
    /// question only such a connection may answer, of a kind not among them, is refused and shown as
    /// resolved. Any other question stays waiting.
    pub fn refuse_local_only_unless(&mut self, handle: &str, local: &[Kind]) {
        let Some(running) = self.open.get(handle).and_then(|open| open.running.as_ref()) else {
            return;
        };
        running.refuse_local_only_unless(local, |request| {
            self.emitter.view_answered(handle, request, Acting::Nobody);
        });
    }

    /// Give a session's view to a client that is joining it.
    ///
    /// `hand_over` adds the client to those the session's events go to, and runs between the end
    /// of what the client was not sent and the start of what it is. The client is sent the
    /// session's current state and most recent rows as `session.view.snapshot`, with the startup
    /// question again if it is still unanswered. The session's clients can answer the `kinds`
    /// named from then on, which are the kinds of those already there and of the one joining. A
    /// hand-over that fails puts them back to `before`, the kinds of those already there. The
    /// session must have started a view.
    pub fn attach_view(
        &mut self,
        handle: &str,
        kinds: &[Kind],
        before: &[Kind],
        hand_over: impl FnOnce() -> Result<(), Failure>,
    ) -> Result<Value, Failure> {
        if !self.open.contains_key(handle) {
            return Err(Failure::no_such_session());
        }
        let answerers = self.answerers_of(handle);
        // Who can answer is set before the hand-over, so a failure to set it leaves the clients
        // already there as they were.
        let snapshot = self.emitter.snapshot_view(handle, || {
            answerers.only(kinds)?;
            hand_over()
        });
        let snapshot = match snapshot {
            Ok(snapshot) => snapshot,
            Err(failed) => {
                // Outside the update lock, which a question being asked holds its own lock to
                // take: one registered for a kind only the joining client could answer is
                // refused here and not left waiting for it.
                self.narrow_answerable(handle, before);
                return Err(failed);
            }
        };
        self.ask_about_trust(handle);
        Ok(snapshot_answer(snapshot))
    }

    /// Send the session's view again as a snapshot, for a client that missed an update
    /// (RPCVIEW-9). Who can answer is unchanged.
    fn resync_view(&mut self, request: &Request) -> Result<Value, Failure> {
        let handle = request.string("session")?;
        if !self.open.contains_key(&handle) {
            return Err(Failure::no_such_session());
        }
        let snapshot = self.emitter.snapshot_view(&handle, || Ok(()))?;
        self.ask_about_trust(&handle);
        Ok(snapshot_answer(snapshot))
    }

    /// Whether a thread is still working for the session: a turn or a run that has not yet
    /// returned, saving included.
    pub fn is_working(&self, handle: &str) -> bool {
        self.workers
            .get(handle)
            .is_some_and(|workers| !workers.is_idle())
    }

    /// Whether a question of `kind` can be put in the session `handle` now, for a test of who can
    /// answer. The host's tests are its only callers, and the host is built on Unix alone.
    #[cfg(all(test, unix))]
    pub(crate) fn can_be_asked(&mut self, handle: &str, kind: Kind) -> bool {
        self.answerers_of(handle).can_answer(kind)
    }

    fn answerers_of(&mut self, handle: &str) -> Answerers {
        let refuse = self.refuse_until_set;
        self.answerers
            .entry(handle.to_string())
            .or_insert_with(|| {
                if refuse {
                    Answerers::none()
                } else {
                    Answerers::default()
                }
            })
            .clone()
    }

    /// The workers a session has started, which a close waits on.
    fn workers_of(&mut self, handle: &str) -> Arc<crate::workers::Workers> {
        Arc::clone(self.workers.entry(handle.to_string()).or_default())
    }

    /// Close a session: stop its work and refuse what that work waits on.
    ///
    /// Returns once the work has been told, not once it has stopped. The returned workers say when
    /// the session's threads have ended, which is when it is closed: until then a turn can still
    /// save its record.
    pub fn close(&mut self, handle: &str) -> Result<Arc<crate::workers::Workers>, Failure> {
        let handle = handle.to_string();
        let open = self
            .open
            .remove(&handle)
            .ok_or_else(Failure::no_such_session)?;

        // Leaving a session ends every loop it holds, and says how many went (LOOP-11). Said
        // before the view goes, so the clients of the session still hear it.
        let stopped_loops = open
            .loops
            .lock()
            .map(|mut loops| loops.stop_all())
            .unwrap_or(0);
        for (name, data) in crate::loop_command::stopped(stopped_loops) {
            self.emitter.send(Event::new(name, &handle, data));
        }
        self.emitter.detach_view(&handle);
        self.answerers.remove(&handle);
        let begun = self.begun.remove(&handle);

        // Stop the work, then refuse whatever it was waiting on. Both, and in that order:
        // cancelling alone would leave a write blocked on an answer that is never coming,
        // and refusing alone would let the turn carry on past it.
        if let Some(running) = &open.running {
            running.cancel.cancel();
            running.refuse_pending();
        }
        if let Some(enhancing) = &open.enhancing {
            enhancing.cancel();
        }
        if let Some(compacting) = &open.compacting {
            compacting.cancel.cancel();
        }
        if let Some(handing_off) = &open.handing_off {
            handing_off.cancel();
        }
        if let Some(out) = open.aside.as_ref().filter(|out| out.beside_turn.is_some()) {
            out.cancel.cancel();
        }
        let workers = self.workers.remove(&handle).unwrap_or_default();
        // The end of a session that began is one of the workers this returns, so a host that waits for
        // them waits for it, and it follows the turn that was running (HOOK-10).
        if begun {
            let state = Arc::clone(&open.state);
            workers.spawn_after_the_rest(move || end_the_session(&state));
        }
        self.closing.retain(|closing| !closing.is_idle());
        self.closing.push(Arc::clone(&workers));
        Ok(workers)
    }

    /// Close every open session and wait up to `limit` for the threads working for them, so that a
    /// turn still writing its record and a `session-ended` hook are not cut off by the process
    /// ending. Returns whether they had all ended.
    ///
    /// For a client that has gone, so nothing is said to it while this closes what it held.
    pub fn shut_down(&mut self, limit: Duration) -> bool {
        self.emitter.go_quiet();
        self.stop_all();
        self.sign_ins.stop_running();
        self.plugin_jobs.stop_running();
        crate::workers::Workers::all_end_within(&self.closing, limit)
    }

    /// Choose what the session's next turn asks before it acts.
    ///
    /// Accepted while a turn runs, and the turn follows it from its next decision: it holds this
    /// session's own handle on the mode (MODE-8). A write already on screen keeps its question.
    ///
    /// Bypass is refused where the session cannot reach it (MODE-11).
    fn set_permission_mode(&mut self, request: &Request) -> Result<Value, Failure> {
        let handle = request.string("session")?;
        let mode = match request.param("mode").as_str() {
            Some("next") if !self.opening_in_ask => self.next_permission_mode(&handle)?,
            _ => wire::permission_mode(request.param("mode"))?,
        };
        if mode == PermissionMode::Bypass {
            self.refuse_unreachable_bypass(&handle)?;
        }
        let open = self
            .open
            .get_mut(&handle)
            .ok_or_else(Failure::no_such_session)?;
        let was = open.permission_mode.get();
        open.permission_mode
            .set_by(mode, bravebot_agent::ModeCause::Request);
        // The mode's name cannot say that a read a check does not pass is refused with nobody
        // asked (MODE-5).
        let notice = mode.vetting_notice_from(was, open.auto_vetting);
        let mut reply = json!({
            "permissionMode": wire::permission_mode_name(mode),
            "bypassReachable": self.bypass_reachable(&handle),
        });
        if let Some(notice) = notice {
            reply["notice"] = json!(notice);
        }
        Ok(reply)
    }

    /// The mode the key moves the session opened as `handle` to, from the ladder the terminal walks
    /// (MODE-11). The settings are read again first, so a restriction written since the session
    /// opened takes the key past bypass rather than to a refusal. No window's sandbox is `off`, so
    /// accepting runs is never on its ladder (MODE-15).
    fn next_permission_mode(&mut self, handle: &str) -> Result<PermissionMode, Failure> {
        let open = self.open.get(handle).ok_or_else(Failure::no_such_session)?;
        let mode = open.permission_mode.get();
        let settings = crate::settings::layers(Some(&open.project), self.settings.as_deref());
        self.hold_to_bypass_settings(handle, &settings, &bravebot_config::Managed::load());
        Ok(mode.cycle(self.bypass_reachable(handle), false))
    }

    /// Refuse bypass to the session opened as `handle` where it may not enter it: on a bridge that
    /// opens every session asking (ACP-7, HOST-2), and where a setting or locked mode forbids it
    /// (PERM-17), which is read again here.
    fn refuse_unreachable_bypass(&mut self, handle: &str) -> Result<(), Failure> {
        let open = self.open.get(handle).ok_or_else(Failure::no_such_session)?;
        if self.opening_in_ask {
            return Err(Failure::bad_request(
                "`mode` may not be `bypass` for this client",
            ));
        }
        let settings = crate::settings::layers(Some(&open.project), self.settings.as_deref());
        let managed = bravebot_config::Managed::load();
        self.hold_to_bypass_settings(handle, &settings, &managed);
        if self.bypass_reachable(handle) {
            return Ok(());
        }
        // The sentence kept with the restriction, which names the file even where it has since
        // been edited. The fallback is for a restriction whose file could not be named.
        let kept = self
            .open
            .get(handle)
            .and_then(|open| open.bypass_bar.as_ref())
            .map(|bar| bar.refusal(false));
        Err(Failure::bad_request(
            crate::rules::bypass_refusal(&settings, &managed)
                .or(kept)
                .unwrap_or_else(|| {
                    "Bypass is refused: permissions.bypassUnreachable was set earlier, and it holds until this session is closed."
                        .to_string()
                }),
        ))
    }

    /// Hold the session opened as `handle` to what `settings`, `managed` and locked mode say about
    /// bypass now. A restriction found here is kept for the rest of the session, and one it already
    /// has is never lifted (PERM-17). A session in bypass that may no longer be in it goes back to
    /// asking. The window is told of that, and of a restriction found here in any mode, so it stops
    /// offering bypass (MODE-11).
    fn hold_to_bypass_settings(
        &mut self,
        handle: &str,
        settings: &bravebot_config::Settings,
        managed: &bravebot_config::Managed,
    ) {
        let Some(open) = self.open.get_mut(handle) else {
            return;
        };
        let known = open.bypass_unreachable;
        open.bypass_unreachable |= crate::rules::bypass_unreachable(settings, managed);
        if let Some(bar) = crate::rules::bypass_bar(settings, managed) {
            open.bypass_bar = Some(bar);
        }
        let dropped = open.bypass_unreachable && open.permission_mode.leave_unreachable_bypass();
        if !dropped && known == open.bypass_unreachable {
            return;
        }
        self.emitter.send(Event::new(
            "session.mode",
            handle,
            json!({
                "permissionMode": wire::permission_mode_name(open.permission_mode.get()),
                "bypassReachable": false,
            }),
        ));
    }

    /// Set, clear or read the session's spend limit: the desktop window's `/limit` (TURN-8).
    ///
    /// `limit` a string is read as the `limit` setting is, `null` is no limit, and absent reads the
    /// limit without changing it. The handle is the one each turn holds, so a limit set while a
    /// turn runs applies to that turn's next request.
    fn session_limit(&mut self, request: &Request) -> Result<Value, Failure> {
        let handle = request.string("session")?;
        let asked = match request.params.get("limit") {
            None => None,
            Some(Value::Null) => Some(None),
            Some(Value::String(text)) => Some(Some(
                bravebot_config::limit::parse(text, bravebot_config::limit::Unit::Tokens)
                    .ok_or_else(|| {
                        Failure::bad_request(format!("`{text}` is not a spend limit"))
                    })?,
            )),
            Some(_) => return Err(Failure::bad_request("`limit` must be a string or null")),
        };
        let open = self
            .open
            .get_mut(&handle)
            .ok_or_else(Failure::no_such_session)?;
        if let Some(limit) = asked {
            open.spend_limit.set(limit);
        }
        // A turn holds the state while it runs, and adds what it spent when it ends.
        let tokens = match open.state.try_lock() {
            Ok(state) => state.tokens,
            Err(_) => open.tokens_at_turn,
        };
        Ok(match open.spend_limit.limit() {
            Some(limit) => json!({
                "limit": {"unit": limit.unit.word(), "count": limit.figure},
                "spent": bravebot_agent::spend_limit::spent_in(limit.unit, &open.spend_limit, tokens),
            }),
            None => json!({"limit": null, "spent": tokens}),
        })
    }

    /// List, pick or drop the session's variant of the model's options: the desktop window's
    /// `/variant` (BACKEND-66).
    ///
    /// `model` is the window's pick, which reaches the session only with the next `turn.send`, and
    /// is resolved as `turn.send` resolves it. Answered while a turn runs, since the pick is not
    /// in the state the turn holds.
    fn session_variant(&mut self, request: &Request) -> Result<Value, Failure> {
        let handle = request.string("session")?;
        let requested_model = crate::models::selection(request.params.get("model"))?;
        let word = crate::variant::word(request)?;
        let open = self
            .open
            .get_mut(&handle)
            .ok_or_else(Failure::no_such_session)?;
        let (model, config) = chosen_for_session(requested_model, open, self.settings.as_deref())?;
        let model = model.unwrap_or_else(|| config.default_model.clone());
        let choice = config.choose_variant(&model, word);
        let offered = config.variants_offered(&model);
        crate::variant::apply(choice, word, &mut open.variant, &model, &offered)
    }

    /// Read, pick or clear the definition the session's turns are to stand under, as `--agent` names
    /// one in the terminal (ADDRESS-3).
    ///
    /// A read is answered while a turn runs. A picked name is checked here against the set a turn
    /// starting now would resolve. The first turn matches it again, since the file can change
    /// between the two (ADDRESS-5).
    fn session_agent(&mut self, request: &Request) -> Result<Value, Failure> {
        let handle = request.string("session")?;
        let asked = Asked::of(request)?;
        self.reap(&handle);
        let open = self
            .open
            .get(&handle)
            .ok_or_else(Failure::no_such_session)?;
        let settings = crate::settings::layers(Some(&open.project), self.settings.as_deref());
        // A running turn holds the state, so nothing here waits for it.
        let id = open
            .state
            .try_lock()
            .ok()
            .and_then(|state| state.handle.as_ref().map(|handle| handle.id().to_string()));
        // The setting is not applied to a bot's chat, so it is not answered for one either.
        let bots_chat = crate::bots::is_a_bots_chat(&open.project, id.as_deref());
        let configured = settings.agent().filter(|_| !bots_chat);
        let mut standing = open.standing.clone();
        if asked != Asked::Read {
            standing.may_pick(open.running.is_some(), bots_chat)?;
        }
        match asked {
            Asked::Read => {}
            Asked::Clear => standing.picked = None,
            Asked::Pick(name) => {
                let (_, config) = chosen_for_session(None, open, self.settings.as_deref())?;
                refuse_unresolved(open, &settings, &config, &name)?;
                standing.picked = Some(name);
            }
        }
        let offered: Vec<String> = offered_definitions(open, self.settings.as_deref())
            .into_iter()
            .map(|row| row.path)
            .collect();
        let answer = standing.answer(configured, &offered);
        if let Some(open) = self.open.get_mut(&handle) {
            open.standing = standing;
        }
        Ok(answer)
    }

    /// Choose the sandbox mode the session's next turn runs its programs under.
    ///
    /// `strict` or `workspace-write`: a window says a program is unconfined only on the card for one
    /// line asked to run with no sandbox (SANDBOX-29), and nothing it draws says that every program of
    /// a session is, so `off` is refused here whatever the settings say (SANDBOX-22). The managed
    /// file is a floor, and is read again when the turn starts. A turn already running keeps the
    /// mode it began with.
    fn set_sandbox_mode(&mut self, request: &Request) -> Result<Value, Failure> {
        self.set_sandbox_mode_under(request, &bravebot_config::Managed::load())
    }

    /// As [`Bridge::set_sandbox_mode`], under the managed layer `managed`, so a test can pin one.
    fn set_sandbox_mode_under(
        &mut self,
        request: &Request,
        managed: &bravebot_config::Managed,
    ) -> Result<Value, Failure> {
        let handle = request.string("session")?;
        let mode = wire::sandbox_mode(request.param("mode"))?;
        if let Err(refused) = bravebot_config::sandbox::allowed_in_session(mode, managed) {
            return Err(Failure::bad_request(wire::sandbox_refusal(&refused)));
        }
        let open = self
            .open
            .get_mut(&handle)
            .ok_or_else(Failure::no_such_session)?;
        open.sandbox = Some(mode);
        Ok(json!({ "sandboxMode": wire::sandbox_mode_name(mode) }))
    }

    /// The sandbox mode a turn in `project` runs under now.
    fn sandbox_mode_in(&self, project: &Path, chosen: Option<SandboxMode>) -> SandboxMode {
        let settings = crate::settings::layers(Some(project), self.settings.as_deref());
        bravebot_config::sandbox::for_a_window_choosing(
            chosen,
            &settings,
            &bravebot_config::Managed::load(),
        )
    }

    // ------------------------------------------------------------ turns

    /// Start a turn, and return before it finishes.
    ///
    /// Everything the turn produces arrives as events. The response says only that it
    /// began, because a turn takes as long as a model does and a front-end that blocked
    /// on it would show nothing until it ended.
    fn send_turn(&mut self, request: &Request) -> Result<Value, Failure> {
        // Checked here and not in `start_turn`, which also starts the turn of a watch: that has no
        // client behind it, so no id.
        let id = crate::wire::message_id(request.params.get("messageId"))?;
        let handle = request.string("session")?;
        let open = self
            .open
            .get(&handle)
            .ok_or_else(Failure::no_such_session)?;
        if let Some(earlier) = open.sends.earlier(&id, &request.params) {
            return earlier;
        }
        // Requests are served one at a time, so nothing can ask about this id before it is
        // recorded.
        //
        // The one tag a request may claim, and every other word refused. A front end composes
        // prompts of its own, so it has to be able to say which those are or its transcript is
        // back to recognising them by their wording; what it may not do is claim one of the
        // agent's, which is [`wire::composed`]'s whole job.
        let answer = crate::wire::composed(request.params.get("composed"))
            .and_then(|composed| self.start_turn(request, composed, Wrote::Person));
        if let Some(open) = self.open.get_mut(&handle) {
            open.sends.record(id, &request.params, answer.clone());
        }
        answer
    }

    /// The same, for a turn this crate asked for and knows what it composed.
    ///
    /// The agent's own tags are a parameter here and not a field of the request, and that is the
    /// point: a front end able to say the *agent* composed a prompt would be a front end able to
    /// have a transcript draw a file's row, or a watch's, around a line a person typed, which is
    /// the thing the tag exists to stop anyone doing. The tag for a prompt the front end composed
    /// itself is a different claim, and [`wire::composed`] is where a request may make it.
    ///
    /// `wrote` says whose line the prompt is. Only a line the person sent names a file with `@`
    /// (NAME-9): the driver's own sentences, such as a goal's carry-on, name none (GOAL-8).
    fn start_turn(
        &mut self,
        request: &Request,
        composed: Option<bravebot_agent::conversation::Composed>,
        wrote: Wrote,
    ) -> Result<Value, Failure> {
        let handle = request.string("session")?;
        let prompt = request.string("prompt")?;
        let requested_model = crate::models::selection(request.params.get("model"))?;
        let files: Vec<String> = request
            .params
            .get("files")
            .and_then(Value::as_array)
            .map(|entries| {
                entries
                    .iter()
                    .filter_map(Value::as_str)
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default();
        let dropped = dropped_paths(request)?;
        let attachments = crate::attached::dropped(request)?;
        let images = crate::attached::pasted(request)?;
        // The definition a bot's conversation is addressed to (MEMORY-10). Named by the desktop's
        // main process from the bot's row, never by a window, and checked to be a name a
        // definition can carry. Once a session has one, every later turn in it is addressed to it
        // whether or not the request repeats the name: a turn with none would hold the session's
        // whole reach, wider than the bot's own, and the fire of a watch has no request to carry
        // one at all.
        let named = crate::wire::definition(request.params.get("definition"))?;
        // The definition of a bot a person summoned for this turn alone (MEMORY-14). Named by the
        // main process from the bot picked in the composer, and never kept on the session, so the
        // next turn is addressed as the session's own are.
        let summoned = crate::wire::address(request.params.get("address"))?;
        // Whether this prompt is one a person will want back when they press up.
        //
        // `~/.bravebot/history` is recall, shared with the terminal front-end, and what belongs in
        // it is what somebody typed. A turn a front-end sends on its own account — this app asking
        // a bot to bring its memory up to date, after a compaction — is not that: putting it there
        // would mean a person scrolling their own history through boilerplate they never wrote, in
        // both front-ends, because one of them decided to do some house-keeping.
        //
        // Defaults to true, so every caller that predates this keeps the behaviour it had, and so
        // the ordinary case needs no ceremony. It also decides whether the prompt may *title* the
        // session, for the same reason and by the same argument: a name is another thing that
        // should say what a person asked for.
        let recall = request.flag("recall", true);

        self.reap(&handle);

        let open = ready_session(&self.open, &handle)?;

        // The layers the configuration below comes from, read here rather than in the worker so
        // what they say is what stood when the turn was asked for. Three answers come off them:
        // the workspace the turn reads through, what a commit message or a pull request this turn
        // writes may carry (BACKEND-30), and the caps a search this turn makes runs under
        // (SEARCH-9).
        let settings = crate::settings::layers(Some(&open.project), self.settings.as_deref());
        let workspace = with_session_checkouts(open, session_workspace(open, &settings)?);
        // The files the prompt names with `@` (NAME-9), read out of the prompt here rather than
        // taken from the front end, and each one surveyed by the read the turn will make, so a
        // name that would end the turn refuses the send before anything starts. A prompt nobody
        // typed names nothing, the same line the terminal draws. `shown` is the line as the box
        // showed it, each folded paste behind its marker, and the names are read there, since the
        // pasted words name no file (NAME-12).
        let mut files = files;
        if composed.is_none() && wrote == Wrote::Person {
            let shown = request.params.get("shown").and_then(Value::as_str);
            for named in crate::mentions::named_as_shown(&workspace, &prompt, shown)? {
                if !files.contains(&named) {
                    files.push(named);
                }
            }
        }

        let (model, config) = chosen_for_session(requested_model, open, self.settings.as_deref())?;
        // The definition the session stands under, kept so a turn with no request behind it is
        // addressed too. A bot's name wins over a picked one, the recorded one and the `agent`
        // setting's (MEMORY-10). Settled here and not when the chat opened, because the set depends
        // on the trust answer (ADDRESS-5).
        let mut standing = open.standing.clone();
        let settled = match named {
            Some(name) => {
                standing.stand_under_bot(name);
                None
            }
            None => settle_standing(&mut standing, open, &settings, &config)?,
        };
        // Whether the definition the turn is addressed to is the one the session stands under,
        // which is recorded beside the prompt so a client can tell a bot's own turn from a turn it
        // was summoned for (ADDRESS-12).
        let addressing_standing = summoned.is_none() || summoned.as_deref() == standing.name();
        let addressing = summoned.or_else(|| standing.name().map(str::to_string));
        // Before anything reads the turn's mode (PERM-17).
        self.hold_to_bypass_settings(&handle, &settings, &bravebot_config::Managed::load());
        let open = ready_session(&self.open, &handle)?;
        // Read afresh for every turn, so a level or a mode picked between turns applies to the
        // next one.
        let RunSettings {
            attribution,
            effort,
            output_cap,
            deadlines,
            sandbox,
            mcp_requested,
        } = RunSettings::read(Some(&open.project), &settings, open.sandbox);
        // A level the request names is the one this turn asks for, above every recorded level and
        // settings file, as a level chosen for the running session ranks (CMD-35, BACKEND-43). The
        // editor holds its pick and sends it with each turn, since the bridge has no session-only
        // level of its own.
        let effort = crate::effort::requested(request.params.get("effort"))?.or(effort);
        // The variant the window picked for this session, read when the turn starts so a pick
        // made while a turn runs applies to the next one (BACKEND-66).
        let variant = open.variant.clone();
        let download_cap = settings.download_max_bytes();
        let auto_vetting = open.auto_vetting;
        let front_end = self.front_end;
        // The session's own handle, carried to the worker: the planner, the tools and the prompts all
        // read what the window chose last, including a choice made while the turn runs (MODE-8).
        let permission_mode = open.permission_mode.clone();
        let project = open.project.clone();
        let state = Arc::clone(&open.state);
        let reports = Arc::clone(&open.reports);
        let watches = Arc::clone(&open.watches);
        let goal = Arc::clone(&open.goal);
        // The condition this turn works towards, read when it starts as the terminal reads it: a
        // paused goal's turns are not told of it (GOAL-14).
        let working_towards = goal.lock().ok().and_then(|slot| slot.in_force());
        let loops = Arc::clone(&open.loops);
        // Which tick of a loop this turn is, where it is one: the loop `fire_loop` has just
        // dispatched is the one in flight (LOOP-10). A prompt typed while loops wait is no tick.
        let (tick, loop_live) = {
            let loops = loops.lock().map_err(|_| {
                Failure::new(ErrorCode::Internal, "the session's loops are unavailable")
            })?;
            (
                loops.in_flight().and_then(|running| running.tick()),
                !loops.is_empty(),
            )
        };
        // What takes the next look at this line, read when it starts from what the chat holds,
        // which decides whether it is offered a way to ask for one and what it is told about the
        // next look (LOOP-14, SCHED-6). Only a recalled line is sent again after a wait: a loop's
        // tick and a line a front-end sent on its own account are not recalled.
        let later_look = later_look_of(
            wrote == Wrote::Person && composed.is_none(),
            recall,
            loop_live,
            &goal,
            &watches,
        );
        let (turn_number, tokens_at_turn) = state
            .lock()
            .map(|mut s| {
                s.agent = standing.to_record();
                (s.turns + 1, s.tokens)
            })
            .unwrap_or((1, open.tokens_at_turn));
        // What the last turn published is dropped before anything says this one has started, so
        // a question asked beside this turn waits for this turn's first request.
        let published = open.published.clone();
        published.turn_begins();

        let crate::running::Started {
            running,
            cancel,
            pending,
            answers: answers_rx,
            finished,
            target,
            interjections,
            actors,
        } = Running::start();
        if let Some(client) = &self.acting {
            actors.note(format!(
                "client {client} sent the message that began this turn"
            ));
        }

        // Before anything of the turn is sent, so a connection held to a ceiling the session has gone
        // past is stopped before the turn's first event reaches it (decision 18). A settings edit
        // since the last turn is found here.
        if self.scope_watch.is_some() {
            let machine = bravebot_agent::servers::Machine::current();
            let scope = self
                .open
                .get(&handle)
                .and_then(|open| scope::scope_of(open, &settings, &machine.managed, &machine.home));
            self.widened(&handle, &crate::widening::Widening::TurnStarting(scope));
        }

        let emitter = self.emitter.clone();
        let session = handle.clone();
        let answerers = self.answerers_of(&handle);
        let scope_watch = self.scope_watch.clone();
        let locally = self.locally.clone();

        let worker_model = model.clone();

        // A prompt sent now goes before the goal's check and its carry-on, which this turn's end
        // makes due again. Cleared here, past every refusal and before the worker can end the
        // turn, so the turn's own end is what sets the check due.
        if let Ok(mut slot) = goal.lock() {
            slot.turn_starting();
        }

        // What the session was settled to stand under, said once, before the turn it settles.
        if let Some(settled) = settled {
            self.emitter
                .send(Event::new("session.agent", &handle, settled));
        }

        self.emitter.view_started(
            &handle,
            turn_number as u64,
            target,
            wire::submitted(
                &prompt,
                composed.as_ref(),
                addressing
                    .as_ref()
                    .map(|definition| Address {
                        definition: definition.clone(),
                        standing: addressing_standing,
                        at: None,
                    })
                    .as_ref(),
            ),
            self.acting(),
        );
        self.emitter.send(Event::new(
            "turn.started",
            &handle,
            json!({
                "turn": turn_number,
                "mode": wire::permission_mode_name(permission_mode.get()),
                "sandbox": wire::sandbox_mode_name(sandbox),
            }),
        ));

        if let Some(open) = self.open.get_mut(&handle) {
            open.running = Some(running);
            open.model = model;
            open.standing = standing;
            open.tokens_at_turn = tokens_at_turn;
        }
        self.begun.insert(handle.clone());
        self.workers_of(&handle).spawn(move || {
            work(Work {
                model: worker_model,
                addressing,
                addressing_standing,
                watches,
                goal,
                working_towards,
                loops,
                tick,
                later_look,
                emitter,
                session,
                project,
                state,
                reports,
                config,
                attribution,
                effort,
                variant,
                output_cap,
                download_cap,
                deadlines,
                auto_vetting,
                front_end,
                sandbox,
                permission_mode,
                mcp_requested,
                workspace,
                prompt,
                composed,
                files,
                dropped,
                attachments,
                images,
                recall,
                turn: turn_number,
                cancel,
                pending,
                answerers,
                answers: answers_rx,
                finished,
                interjections,
                actors: actors.clone(),
                published,
                scope_watch,
                locally,
            });
        });

        Ok(json!({ "turn": turn_number, "target": target }))
    }

    /// Ask the session's model to rewrite `draft` to be more specific, and return before it has
    /// answered (INPUT-50).
    ///
    /// The request is [`bravebot_agent::aside::Question::enhance`], the one the terminal's
    /// Ctrl-P makes, over the exchange as it stands and with no tools. Nothing is sent to a turn
    /// and the conversation is not changed: the answer comes back as an `enhance.done` event, which
    /// the window may put in its box, and what the person sends is what they send. Refused while a
    /// turn runs, since the exchange belongs to the turn then.
    fn enhance_draft(&mut self, request: &Request) -> Result<Value, Failure> {
        let handle = request.string("session")?;
        let draft = request.string("draft")?;
        if let Some(why) = crate::enhance::refusal(&draft) {
            return Err(Failure::bad_request(why));
        }
        let requested_model = crate::models::selection(request.params.get("model"))?;

        self.reap(&handle);

        let open = ready_session(&self.open, &handle)?;

        let (model, config) = chosen_for_session(requested_model, open, self.settings.as_deref())?;
        let state = Arc::clone(&open.state);
        // Taken here, on the thread that holds the state, because a conversation is not `Clone`
        // and what crosses to the worker is the request and not the exchange.
        let (asking, account, trust) = {
            let state = state.lock().map_err(|_| {
                Failure::new(ErrorCode::Internal, "the session's state is unavailable")
            })?;
            (
                bravebot_agent::aside::Question::enhance(&state.conversation, &draft),
                state.account.clone(),
                state.answers.trust.clone(),
            )
        };
        let cancel = Cancel::new();
        let emitter = self.emitter.clone();
        let session = handle.clone();
        if let Some(open) = self.open.get_mut(&handle) {
            open.enhancing = Some(cancel.clone());
        }
        self.workers_of(&handle).spawn(move || {
            let egress = Egress::new();
            let mut sink = bravebot_session::audit::Trail::new();
            let done = agent_turn::aside(
                &config,
                &egress,
                &account,
                asking,
                model.as_deref(),
                &mut sink,
                trust,
                |_written| {},
                &cancel,
            );
            let (event, tokens) = crate::enhance::settle(done, cancel.is_cancelled());
            // Charged to the session as an aside is in the terminal: the request was made and
            // spent what it spent, whether or not it is offered.
            if tokens > 0
                && let Ok(mut state) = state.lock()
            {
                state.tokens = state.tokens.saturating_add(tokens);
            }
            emitter.send(Event::new("enhance.done", &session, event));
        });
        Ok(json!({ "started": true }))
    }

    /// Stop the request to rewrite the message, if one is running. Nothing running is not an
    /// error: the answer may have arrived first.
    fn cancel_enhancement(&mut self, request: &Request) -> Result<Value, Failure> {
        let handle = request.string("session")?;
        let open = self
            .open
            .get(&handle)
            .ok_or_else(Failure::no_such_session)?;
        if let Some(cancel) = &open.enhancing {
            cancel.cancel();
        }
        Ok(json!({}))
    }

    /// Shorten the conversation, as the terminal's `/compact [focus]` does (CMD-34), and return
    /// before the request ends. `compact.done` says how it ended.
    ///
    /// The request is [`agent_turn::compact`], the terminal's own. It needs the conversation for
    /// the whole request, and a conversation is not `Clone`, so it is moved out of the state here
    /// and the worker puts it back on every path, a panic included. Until then the session refuses
    /// a turn, a fork, an undo and a note. The phase and the `compacted` hooks (HOOK-2) reach the
    /// window through the reporter a turn uses.
    fn compact_session(&mut self, request: &Request) -> Result<Value, Failure> {
        let handle = request.string("session")?;
        let focus = match request.params.get("focus") {
            None | Some(Value::Null) => None,
            Some(Value::String(focus)) => {
                Some(focus.trim().to_string()).filter(|focus| !focus.is_empty())
            }
            Some(_) => return Err(Failure::bad_request("`focus` must be a string")),
        };
        let requested_model = crate::models::selection(request.params.get("model"))?;

        self.reap(&handle);

        let open = ready_session(&self.open, &handle)?;

        let (model, config) = chosen_for_session(requested_model, open, self.settings.as_deref())?;
        let project = open.project.clone();
        let settings = crate::settings::layers(Some(&project), self.settings.as_deref());
        let workspace = workspace_with_answers(open, &settings)
            .map_err(|error| Failure::new(ErrorCode::Internal, error.to_string()))?;
        let state = Arc::clone(&open.state);
        let (conversation, account, trust, turns) = {
            let mut state = state.lock().map_err(|_| {
                Failure::new(ErrorCode::Internal, "the session's state is unavailable")
            })?;
            // The hooks run in the workspace a turn would have, with the folders opened beside it.
            // Reopened as the directory it was, so a name replaced since is left out, as a turn
            // leaves it out (SANDBOX-18).
            for directory in &state.directories {
                #[expect(
                    clippy::let_underscore_must_use,
                    reason = "a folder that can no longer be opened is left out, as a turn leaves it"
                )]
                let _ = workspace.reopen_directory(
                    &directory.path().display().to_string(),
                    directory.identity(),
                );
            }
            (
                std::mem::take(&mut state.conversation),
                state.account.clone(),
                state.answers.trust.clone(),
                state.turns,
            )
        };
        let (compacting, finished) = crate::compaction::Compacting::start();
        let cancel = compacting.cancel.clone();
        if let Some(open) = self.open.get_mut(&handle) {
            open.compacting = Some(compacting);
        }
        let emitter = self.emitter.clone();
        let session = handle.clone();
        self.workers_of(&handle).spawn(move || {
            let mut conversation = conversation;
            let mut reporter = BridgeReporter::new(emitter.clone(), &session);
            let mut sink = BridgeSink::new(emitter.clone(), &session, turns);
            let home = bravebot_agent::home::directory();
            // Caught so the conversation, which is owned out here, goes back whatever happens to
            // the request.
            let done = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                agent_turn::compact(
                    &config,
                    &Egress::new(),
                    &account,
                    &mut conversation,
                    model.as_deref(),
                    &mut reporter,
                    &mut sink,
                    trust,
                    focus.as_deref(),
                    &cancel,
                    Some(agent_turn::Hooked {
                        home: home.as_deref(),
                        workspace: &workspace,
                    }),
                )
            }));
            let event = done
                .ok()
                .map(|done| crate::compaction::settle(done, cancel.is_cancelled()));
            if let Ok(mut state) = state.lock() {
                state.conversation = conversation;
                // Charged as the terminal charges it: the request was made and spent what it
                // spent, whether or not a summary was adopted.
                state.tokens = state
                    .tokens
                    .saturating_add(event.as_ref().map_or(0, |(_, tokens)| *tokens));
                // The last undo point holds the conversation as it was before it was shortened and
                // the spend before this request, so it is closed as the terminal closes it.
                state.rewind.close();
                // Written as the terminal writes it after `/compact`, with the gates the request
                // passed. A session with no record yet keeps none.
                if state.handle.is_some() {
                    save(&project, &mut state, turns, sink.trail());
                }
            }
            finished.store(true, std::sync::atomic::Ordering::Release);
            let event = event.map_or_else(crate::compaction::ended_unexpectedly, |(e, _)| e);
            emitter.send(Event::new("compact.done", &session, event));
        });
        Ok(json!({ "started": true }))
    }

    /// Ask the session's model for a brief to start the next chat from, toward `goal`, as the
    /// terminal's `/handoff <next goal>` does (SESSION-34, CMD-34), and return before it has
    /// answered.
    ///
    /// The request is [`bravebot_agent::aside::Question::handoff`] over the exchange as it stands
    /// and with no tools, and the conversation is not changed. The answer comes back as a
    /// `handoff.done` event. Refused before anything is sent with no goal, and before a turn has
    /// ended and been recorded, because the new chat links back to the record.
    fn handoff_brief(&mut self, request: &Request) -> Result<Value, Failure> {
        let handle = request.string("session")?;
        let goal = request.string("goal")?;
        let requested_model = crate::models::selection(request.params.get("model"))?;

        self.reap(&handle);

        let open = ready_session(&self.open, &handle)?;

        let state = Arc::clone(&open.state);
        // Owned copies of the goal's condition and latest reason, taken before the request so that
        // what crosses is what the chat held when the person asked (SESSION-34, GOAL-7). The slot
        // is only read.
        let snapshot = open
            .goal
            .lock()
            .ok()
            .and_then(|slot| bravebot_agent::aside::GoalSnapshot::of(slot.running.as_ref()));
        // Taken here, on the thread that holds the state, because a conversation is not `Clone`
        // and what crosses to the worker is the request and not the exchange.
        let (asking, account, trust) = {
            let state = state.lock().map_err(|_| {
                Failure::new(ErrorCode::Internal, "the session's state is unavailable")
            })?;
            let recorded = state.handle.as_ref().and_then(Handle::resumable).is_some();
            if let Some(why) = crate::handoff::refusal(&goal, state.turns, recorded) {
                return Err(Failure::bad_request(why));
            }
            (
                bravebot_agent::aside::Question::handoff(&state.conversation, &goal),
                state.account.clone(),
                state.answers.trust.clone(),
            )
        };
        let (model, config) = chosen_for_session(requested_model, open, self.settings.as_deref())?;
        let cancel = Cancel::new();
        let emitter = self.emitter.clone();
        let session = handle.clone();
        if let Some(open) = self.open.get_mut(&handle) {
            open.handing_off = Some(cancel.clone());
        }
        self.workers_of(&handle).spawn(move || {
            let egress = Egress::new();
            let mut sink = bravebot_session::audit::Trail::new();
            let done = agent_turn::aside(
                &config,
                &egress,
                &account,
                asking,
                model.as_deref(),
                &mut sink,
                trust,
                |_written| {},
                &cancel,
            );
            let (event, tokens) =
                crate::handoff::settle(done, &goal, snapshot.as_ref(), cancel.is_cancelled());
            // Charged as the terminal charges an aside: the request was made and spent what it
            // spent, whether or not the brief is offered.
            if tokens > 0
                && let Ok(mut state) = state.lock()
            {
                state.tokens = state.tokens.saturating_add(tokens);
            }
            emitter.send(Event::new("handoff.done", &session, event));
        });
        Ok(json!({ "started": true }))
    }

    /// Stop the request for a handoff brief, if one is running. Nothing running is not an error:
    /// the answer may have arrived first.
    fn cancel_handoff(&mut self, request: &Request) -> Result<Value, Failure> {
        let handle = request.string("session")?;
        let open = self
            .open
            .get(&handle)
            .ok_or_else(Failure::no_such_session)?;
        if let Some(cancel) = &open.handing_off {
            cancel.cancel();
        }
        Ok(json!({}))
    }

    /// Stop the request to shorten the conversation, if one is running. Nothing running is not an
    /// error: it may have ended first.
    fn cancel_compaction(&mut self, request: &Request) -> Result<Value, Failure> {
        let handle = request.string("session")?;
        let open = self
            .open
            .get(&handle)
            .ok_or_else(Failure::no_such_session)?;
        if let Some(compacting) = &open.compacting {
            compacting.cancel.cancel();
        }
        Ok(json!({}))
    }

    /// Stop the background session whose whole record id is `id`, as `bravebot sessions stop`
    /// does, and keep its record so the chat can be opened again (BG-11). A chat open in this
    /// window has no roster entry, so it is answered as missing or not running and is not touched.
    fn stop_background(request: &Request) -> Result<Value, Failure> {
        let id = request.string("id")?;
        let roster = bravebot_session::jobs::Roster::writable()
            .ok_or_else(|| Failure::bad_request(crate::background::NO_HOME))?;
        crate::background::stop(&roster, &id)
    }

    /// Hand an open chat to a background session, as the terminal's `/bg` does (BG-2, CMD-34), and
    /// close it here.
    ///
    /// Refused with a sentence, and the chat left open, in each case `/bg` is refused that a chat
    /// can be in ([`crate::background::refusal`]) and where the `bravebot` program is not installed
    /// beside the bridge. Otherwise the chat is closed first, because the background session
    /// resumes the record and this process holds the record's lock until the chat's work has ended
    /// (SESSION-38). The process is then started with the program beside the bridge, in the chat's
    /// project and mode, and the answer comes once it is listed and listening.
    fn background_session(&mut self, request: &Request) -> Result<Value, Failure> {
        let handle = request.string("session")?;
        self.reap(&handle);
        let workers = self.workers_of(&handle);
        let open = self
            .open
            .get(&handle)
            .ok_or_else(Failure::no_such_session)?;
        // A worker that has said it is done can still be returning, so what has just ended is given
        // a moment before it counts as running.
        let busy = open.running.is_some()
            || open.compacting.is_some()
            || !workers.wait_idle(AFTER_WORK_WAIT);
        drop(workers);
        let watching = open
            .watches
            .lock()
            .map(|watches| !watches.is_empty())
            .unwrap_or(true);
        // A goal set, paused or not, goes on sending work without anybody typing (BG-2).
        let under_a_goal = open.goal.lock().map_or(true, |slot| slot.running.is_some());
        // Read only when nothing is running, since a running turn holds the state. A busy chat is
        // refused before the record is consulted.
        let left = match busy {
            true => None,
            false => open
                .state
                .lock()
                .ok()
                .and_then(|state| state.handle.as_ref().and_then(Handle::to_resume)),
        };
        let chat = bravebot_session::jobs::Handing {
            permission_mode: open.permission_mode.get(),
            sandbox: self.sandbox_mode_in(&open.project, open.sandbox),
            settled: self.sandbox_mode_in(&open.project, None),
            busy,
            // Only watches and a goal are counted. A chat can also hold loops, which the
            // terminal counts here and this does not, so a chat with a live loop is handed over
            // and its loops end with it.
            keeps_running: watching || under_a_goal,
            recorded: left.is_some(),
            incognito: bravebot_core::incognito::engaged(),
        };
        let mode = crate::background::refusal(&chat).map_err(Failure::bad_request)?;
        let (Some(left), Some(roster)) = (left, bravebot_session::jobs::Roster::writable()) else {
            return Err(Failure::bad_request(crate::background::NOTHING_RECORDED));
        };
        let program = crate::background::program()
            .and_then(bravebot_sandbox::programs::Resolved::found_earlier)
            .ok_or_else(|| Failure::bad_request(crate::background::NO_PROGRAM))?;

        let closed = self.close(&handle)?;
        if !closed.wait_idle(CLOSED_SESSIONS_WAIT) {
            return Err(Failure::new(
                ErrorCode::Internal,
                "The chat was closed, and its work did not end in time to continue it in the \
                 background. Open it again from the list.",
            ));
        }
        bravebot_session::jobs::start_host(
            &program,
            &roster,
            &left.id,
            "",
            Some(&left.directory),
            mode,
        )
        .map_err(|err| {
            Failure::new(
                ErrorCode::Internal,
                match err {
                    bravebot_session::jobs::StartError::Spawn(problem) => format!(
                        "The chat was closed, and the background session could not be started \
                             ({problem}). Open it again from the list."
                    ),
                    bravebot_session::jobs::StartError::NotStarted => {
                        "The chat was closed, and the background session did not start in time. \
                             Open it again from the list."
                            .to_string()
                    }
                    bravebot_session::jobs::StartError::Unsupported => {
                        "Background sessions are not available on this system.".to_string()
                    }
                },
            )
        })?;
        Ok(json!({ "handedOver": left.id, "mode": mode.word() }))
    }

    /// Ask the session's model a question beside the work, and return before it has answered:
    /// the person's `question` for `/btw` (CMD-8) when `btw` is set, otherwise a recap (CMD-16).
    ///
    /// The request is [`bravebot_agent::aside::Question::about`] or
    /// [`bravebot_agent::aside::Question::recap`], the ones the terminal's `/btw` and `/recap`
    /// make at rest, over the exchange as it stands and with no tools. The conversation is not
    /// changed: the answer is kept as an aside in the session's record and comes back as an
    /// `aside.done` event. A recap is refused with `turn_in_flight` while a turn runs, because
    /// `/recap` waits for the turn (CMD-16). A `/btw` while a turn runs is asked with
    /// [`bravebot_agent::aside::Question::over`] the exchange the turn published at its latest
    /// request, under the turn's own file authority, and is stopped with the turn (CMD-8). It is
    /// refused before the turn has sent anything. The answer is said at once and becomes a row
    /// once the turn lets go of the session's state.
    fn ask_aside(&mut self, request: &Request, btw: bool) -> Result<Value, Failure> {
        let handle = request.string("session")?;
        let requested_model = crate::models::selection(request.params.get("model"))?;
        let (question, pasted, dropped) = staged_aside(request, btw)?;

        self.reap(&handle);

        let open = self
            .open
            .get(&handle)
            .ok_or_else(Failure::no_such_session)?;
        // A `/btw` runs beside a turn (CMD-8); anything else waits for it (CMD-16).
        let beside_turn = match (&question, &open.running) {
            (Some(_), Some(running)) => Some(running.target),
            _ => {
                open.ready_for_work()?;
                None
            }
        };
        if open.aside.as_ref().is_some_and(AsideOut::is_out) {
            return Err(Failure::bad_request(
                "a question asked beside the work is still out; wait for its answer or stop it",
            ));
        }
        if beside_turn.is_some() && !dropped.is_empty() {
            return Err(Failure::bad_request(crate::aside::NO_FILES_BESIDE_A_TURN));
        }
        // Built before the state is taken below, since building it takes the state itself.
        let workspace = if dropped.is_empty() {
            None
        } else {
            let settings = crate::settings::layers(Some(&open.project), self.settings.as_deref());
            Some(session_workspace(open, &settings)?)
        };

        let (model, config) = crate::models::chosen(
            requested_model,
            open.model.as_deref(),
            &open.project,
            self.settings.as_deref(),
        )?;
        let project = open.project.clone();
        let state = Arc::clone(&open.state);
        let (asking, account, files) = match (&question, beside_turn) {
            (Some(question), Some(_)) => asked_beside_turn(&open.published, question, pasted)?,
            _ => asked_at_rest(
                &state,
                question.as_deref(),
                pasted,
                workspace.as_ref(),
                &dropped,
            )?,
        };
        let cancel = Cancel::new();
        let settled = Arc::new(std::sync::atomic::AtomicBool::new(false));
        if let Some(open) = self.open.get_mut(&handle) {
            open.aside = Some(AsideOut {
                cancel: cancel.clone(),
                settled: Arc::clone(&settled),
                beside_turn,
            });
        }
        let emitter = self.emitter.clone();
        let session = handle.clone();
        self.workers_of(&handle).spawn(move || {
            let egress = Egress::new();
            let mut sink = bravebot_session::audit::Trail::new();
            let done = agent_turn::aside_sharing(
                &config,
                &egress,
                &account,
                asking,
                model.as_deref(),
                &mut sink,
                files,
                |_written| {},
                &cancel,
            );
            let recap = question.is_none();
            let asked = question.unwrap_or_else(|| crate::aside::RECAP_LABEL.to_string());
            let (event, aside, tokens) =
                crate::aside::settle(done, cancel.is_cancelled(), asked, recap);
            let say = || {
                settled.store(true, std::sync::atomic::Ordering::Release);
                emitter.send(Event::new("aside.done", &session, event));
            };
            match state.try_lock() {
                // Nothing holds the state, so the row is kept before the answer is said.
                Ok(mut held) => {
                    keep_aside(&project, &mut held, aside, tokens);
                    drop(held);
                    say();
                }
                // A turn holds the state. The answer is said now, and becomes a row, with the
                // record written again, once the turn lets go of it (CMD-8, WATCH-18).
                Err(std::sync::TryLockError::WouldBlock) => {
                    say();
                    if let Ok(mut held) = state.lock() {
                        keep_aside(&project, &mut held, aside, tokens);
                    }
                }
                Err(std::sync::TryLockError::Poisoned(_)) => say(),
            }
        });
        Ok(json!({ "started": true, "besideTurn": beside_turn.is_some() }))
    }

    /// Stop the question asked beside the work, if one is out. Nothing out is not an error: the
    /// answer may have arrived first.
    fn cancel_aside(&mut self, request: &Request) -> Result<Value, Failure> {
        let handle = request.string("session")?;
        let open = self
            .open
            .get(&handle)
            .ok_or_else(Failure::no_such_session)?;
        if let Some(out) = &open.aside {
            out.cancel.cancel();
        }
        Ok(json!({}))
    }

    /// Start a manifest run, and return before it finishes (MANIFEST-11).
    ///
    /// A run plans the whole task, puts the frozen plan to the person, and walks it. It is not a
    /// turn: the session's conversation is neither sent nor changed, and the run is saved as its
    /// own record. The session is busy until the run ends, so a turn or a second run is refused.
    ///
    /// Pictures and PDFs dropped onto the task arrive as `attachments` and go to the planner with
    /// it, and `markers` names the marker each stands for in the task, which the run's title puts
    /// the file's name in place of. A text file dropped onto it arrives in `files` as its marker
    /// and name, and the name is put into the task in the marker's place (DROP-4).
    ///
    /// `turn.cancel` stops a run, and the reply methods answer its questions, as for a turn.
    fn start_manifest(&mut self, request: &Request) -> Result<Value, Failure> {
        if self.emitter.has_view(&request.string("session")?) {
            return Err(Failure::bad_request(
                "session view version 1 does not support manifest runs",
            ));
        }
        let handle = request.string("session")?;
        // A project file named for context is read by a turn before it decides. A run fixes its
        // plan before anything the plan could look at is read (MANIFEST-9), so the file would be
        // dropped. Refuse instead. `files` carries a dropped text file's marker and name, as on
        // `session.btw`, so only a bare path is refused here.
        let named_by_path = request
            .params
            .get("files")
            .and_then(Value::as_array)
            .is_some_and(|files| files.iter().any(Value::is_string));
        if named_by_path {
            return Err(Failure::bad_request(
                "a manifest run takes no project file in `files`: its plan is fixed before \
                 anything is read. Name the file in the task instead",
            ));
        }
        let given = |named: &str| {
            request
                .params
                .get(named)
                .and_then(Value::as_array)
                .is_some_and(|entries| !entries.is_empty())
        };
        // Pasted pictures are not taken on a run from the window.
        if given("images") {
            return Err(Failure::bad_request(
                "a manifest run takes no `images`: drop the picture onto the task instead",
            ));
        }
        // A text file dropped on the line is its name (DROP-4), put back by its marker below.
        if given("dropped") {
            return Err(Failure::bad_request(
                crate::aside::TEXT_FILE_IS_ITS_NAME_ON_A_MANIFEST,
            ));
        }
        let task = crate::attached::in_words(request, &request.string("task")?)?;
        if task.trim().is_empty() {
            return Err(Failure::bad_request("a manifest run needs a task to plan"));
        }
        // Dropped pictures and PDFs go with the task, checked as `turn.send` checks them
        // (DROP-10). The agent's runner reads them before the planner's policy exists (DROP-4).
        let attachments: Vec<bravebot_agent::turn::Attachment> = crate::attached::dropped(request)?
            .into_iter()
            .map(|(path, media)| bravebot_agent::turn::Attachment {
                path,
                media: media.to_string(),
            })
            .collect();
        // The marker each of them stands for in the task, by position, so the run's title names
        // each file where its own marker stands.
        let markers: Vec<String> = match request.params.get("markers") {
            None | Some(Value::Null) => Vec::new(),
            Some(given) => given
                .as_array()
                .filter(|markers| markers.len() == attachments.len())
                .and_then(|markers| {
                    markers
                        .iter()
                        .map(|marker| marker.as_str().map(str::to_string))
                        .collect::<Option<Vec<_>>>()
                })
                .ok_or_else(|| {
                    Failure::bad_request(
                        "`markers` must be a list of strings, one for each of `attachments`",
                    )
                })?,
        };
        let requested_model = crate::models::selection(request.params.get("model"))?;

        self.reap(&handle);

        let open = ready_session(&self.open, &handle)?;

        let (model, config) = chosen_for_session(requested_model, open, self.settings.as_deref())?;
        let settings = crate::settings::layers(Some(&open.project), self.settings.as_deref());
        let RunSettings {
            attribution,
            effort,
            output_cap,
            deadlines,
            sandbox,
            mcp_requested,
        } = RunSettings::read(Some(&open.project), &settings, open.sandbox);
        let workspace = session_workspace(open, &settings)?;
        // Before anything reads the run's mode (PERM-17).
        self.hold_to_bypass_settings(&handle, &settings, &bravebot_config::Managed::load());
        let open = ready_session(&self.open, &handle)?;
        // The session's own handle, as a turn holds it (MODE-8).
        let permission_mode = open.permission_mode.clone();

        let project = open.project.clone();
        let state = Arc::clone(&open.state);
        let run = state
            .lock()
            .map(|mut s| {
                // A run writes files as a turn does, so the same coverage gap applies.
                s.rewind
                    .record_gap(bravebot_agent::rewind::CoverageGap::Desktop);
                s.runs += 1;
                s.runs
            })
            .unwrap_or(1);

        let crate::running::Started {
            mut running,
            cancel,
            pending,
            answers: answers_rx,
            finished,
            target,
            interjections: _,
            actors: _,
        } = Running::start();
        // A run plans before anything is read and asks nothing between rounds, so a line typed
        // into it would be taken by nobody.
        running.interjections = None;

        self.emitter.send(Event::new(
            "manifest.started",
            &handle,
            json!({
                "run": run,
                "mode": wire::permission_mode_name(permission_mode.get()),
                "sandbox": wire::sandbox_mode_name(sandbox),
            }),
        ));

        if let Some(open) = self.open.get_mut(&handle) {
            open.running = Some(running);
            open.model = model.clone();
        }
        let emitter = self.emitter.clone();
        let session = handle.clone();
        let answerers = self.answerers_of(&handle);
        self.workers_of(&handle).spawn(move || {
            crate::manifest::walk(crate::manifest::Walk {
                emitter,
                session,
                project,
                state,
                config,
                attribution,
                effort,
                output_cap,
                deadlines,
                sandbox,
                model,
                permission_mode,
                mcp_requested,
                workspace,
                task,
                attachments,
                markers,
                run,
                cancel,
                pending,
                answerers,
                answers: answers_rx,
                finished,
            });
        });

        Ok(json!({ "run": run, "target": target }))
    }

    /// The open session a checkout method names, ready for work, with its workspace given the
    /// checkouts the session keeps.
    fn checkouts_of(&mut self, handle: &str) -> Result<(&Open, Settings, Workspace), Failure> {
        self.reap(handle);
        let open = ready_session(&self.open, handle)?;
        let settings = crate::settings::layers(Some(&open.project), self.settings.as_deref());
        let workspace = with_session_checkouts(open, session_workspace(open, &settings)?);
        Ok((open, settings, workspace))
    }

    /// The checkouts the session keeps, as `/checkouts` lists them (CHECKOUT-24).
    fn list_checkouts(&mut self, request: &Request) -> Result<Value, Failure> {
        let handle = request.string("session")?;
        let (_, _, workspace) = self.checkouts_of(&handle)?;
        Ok(json!({
            "checkouts": workspace
                .session_checkouts()
                .iter()
                .map(crate::checkouts::row)
                .collect::<Vec<_>>(),
        }))
    }

    /// What bringing a checkout back would ask, file by file, with nothing written (CHECKOUT-24).
    ///
    /// The bodies are released to the person who asked, as each question of an apply releases
    /// them, and the releases go in the session's audit record.
    fn diff_checkout(&mut self, request: &Request) -> Result<Value, Failure> {
        let handle = request.string("session")?;
        let id = request.string("id")?;
        let paths = checkout_paths(request)?;
        self.reap(&handle);
        let open = ready_session(&self.open, &handle)?;
        let (_, config) = chosen_for_session(None, open, self.settings.as_deref())?;
        let (open, settings, workspace) = self.checkouts_of(&handle)?;
        let state = open
            .state
            .lock()
            .map_err(|_| Failure::new(ErrorCode::Internal, "session state is poisoned"))?;
        let task = crate::checkouts::task(
            &state,
            &id,
            open.permission_mode.clone(),
            open.auto_vetting,
            bravebot_agent::exec::Deadlines::from_settings(&settings),
        );
        let mut trail = bravebot_session::audit::Trail::new();
        let looked = bravebot_agent::turn::look_at_checkout_asked_for(
            &config,
            &Egress::new(),
            &workspace,
            &task,
            &id,
            &paths,
            &mut trail,
            state.answers.trust.clone(),
        )
        .map_err(Failure::bad_request)?;
        if let Some(stored) = state.handle.as_ref() {
            stored.append_audit(state.turns, trail.events());
        }
        Ok(json!({
            "id": id,
            "files": looked
                .questions
                .iter()
                .enumerate()
                .map(|(index, question)| wire::write_request(index as u64, question))
                .collect::<Vec<_>>(),
            "left": looked.left.lines().collect::<Vec<_>>(),
        }))
    }

    /// Bring a checkout back on a worker, each file asked about as a turn's write is
    /// (CHECKOUT-14, CHECKOUT-24).
    fn apply_checkout(&mut self, request: &Request) -> Result<Value, Failure> {
        let handle = request.string("session")?;
        let id = request.string("id")?;
        let paths = checkout_paths(request)?;
        self.reap(&handle);
        let open = ready_session(&self.open, &handle)?;
        let (_, config) = chosen_for_session(None, open, self.settings.as_deref())?;
        let settings = crate::settings::layers(Some(&open.project), self.settings.as_deref());
        // Before anything reads the apply's mode (PERM-17).
        self.hold_to_bypass_settings(&handle, &settings, &bravebot_config::Managed::load());
        let (open, settings, workspace) = self.checkouts_of(&handle)?;
        if !workspace
            .session_checkouts()
            .iter()
            .any(|checkout| checkout.id == id)
        {
            return Err(Failure::bad_request(
                "This session keeps no checkout with that id.",
            ));
        }
        let permission_mode = open.permission_mode.clone();
        let auto_vetting = open.auto_vetting;
        let project = open.project.clone();
        let state = Arc::clone(&open.state);
        let deadlines = bravebot_agent::exec::Deadlines::from_settings(&settings);

        let crate::running::Started {
            mut running,
            cancel,
            pending,
            answers,
            finished,
            target,
            interjections: _,
            actors: _,
        } = Running::start();
        // No model is in this conversation with the person, so a typed line would reach nobody.
        running.interjections = None;
        self.emitter.send(Event::new(
            "checkouts.started",
            &handle,
            json!({ "id": id }),
        ));
        if let Some(open) = self.open.get_mut(&handle) {
            open.running = Some(running);
        }
        let emitter = self.emitter.clone();
        let session = handle.clone();
        let answerers = self.answerers_of(&handle);
        self.workers_of(&handle).spawn(move || {
            crate::checkouts::apply(crate::checkouts::Apply {
                emitter,
                session,
                project,
                state,
                config,
                workspace,
                id,
                paths,
                permission_mode,
                auto_vetting,
                deadlines,
                cancel,
                pending,
                answerers,
                answers,
                finished,
            });
        });
        Ok(json!({ "started": true, "target": target }))
    }

    /// Keep a note the person typed on the session's record, on the last finished turn, as the
    /// terminal's `/note` does (SESSION-36). The note is not part of the conversation.
    ///
    /// Refused while a turn runs, since the worker holds the record until the turn ends, and on a
    /// session that has no record yet.
    fn note_session(&mut self, request: &Request) -> Result<Value, Failure> {
        use bravebot_session::sessions::Noted;
        let handle = request.string("session")?;
        let text = request.string("text")?;
        self.reap(&handle);
        let open = self
            .open
            .get(&handle)
            .ok_or_else(Failure::no_such_session)?;
        if open.running.is_some() {
            return Err(Failure::new(
                ErrorCode::TurnInFlight,
                "Wait for the current turn to finish before adding a note.",
            ));
        }
        open.not_compacting()?;
        let mut guard = open
            .state
            .lock()
            .map_err(|_| Failure::new(ErrorCode::Internal, "session state is poisoned"))?;
        let state = &mut *guard;
        let turns = state.turns;
        let Some(stored) = state.handle.as_mut() else {
            return Err(Failure::bad_request(
                "Send a message first. A note is kept on the chat's record, and it has none yet.",
            ));
        };
        let noted = match stored.add_note(turns, &text) {
            Noted::Kept => "kept",
            Noted::Unwritable => "unwritable",
            Noted::Empty => "empty",
        };
        Ok(json!({ "noted": noted, "notes": notes_json(stored.notes()) }))
    }

    /// Call a chat what the person typed, as the terminal's `/rename` and its Sessions screen do.
    ///
    /// `{session, name}` renames a chat this bridge has open, through its own handle, and gives up
    /// every rewind point it has (SESSION-19). `{directory, id, name}` renames a stored chat this
    /// bridge does not have open. A record some process holds is refused, this bridge's own open
    /// chats among them, so nothing writes over a record another writer will save again.
    fn rename_session(&mut self, request: &Request) -> Result<Value, Failure> {
        let name = request.string("name")?;
        let Some(handle) = request.optional_string("session") else {
            return rename_stored_session(request, &name);
        };
        self.reap(&handle);
        let open = self
            .open
            .get(&handle)
            .ok_or_else(Failure::no_such_session)?;
        if name.trim().is_empty() {
            return Err(Failure::bad_request("Give the chat a name."));
        }
        let title = bravebot_session::sessions::title_from(name.trim());
        let renaming = Arc::clone(&open.renaming);
        let held = Arc::clone(&open.state);
        let pending = |name: String| {
            *renaming
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(name);
        };
        let mut guard = match held.try_lock() {
            Ok(guard) => guard,
            // A turn or a compaction holds the state. `/rename` is carried out as it is typed
            // (CMD's mid-turn table), so the name is kept and that turn's save writes it, under
            // whatever name was typed last. A turn may already have saved and still hold the
            // state, so a worker also waits for the state and writes a name nothing took; a close
            // waits for that worker, so the name is written before the chat is gone.
            Err(std::sync::TryLockError::WouldBlock) => {
                pending(name);
                let state = Arc::clone(&held);
                self.workers_of(&handle).spawn(move || {
                    if let Ok(mut state) = state.lock() {
                        write_pending_name(&mut state);
                    }
                });
                return Ok(json!({ "renamed": "afterTurn", "title": title }));
            }
            Err(std::sync::TryLockError::Poisoned(_)) => {
                return Err(Failure::new(
                    ErrorCode::Internal,
                    "session state is poisoned",
                ));
            }
        };
        let state = &mut *guard;
        let Some(stored) = state.handle.as_mut() else {
            // No record yet: the first turn's save makes the handle and gives it this name.
            pending(name);
            return Ok(json!({ "renamed": "now", "title": title }));
        };
        // A name kept for a save that has not happened is replaced by this one.
        pending_name(&state.renaming);
        stored.rename(&name);
        // Every point holds the name the chat had before (SESSION-19), as in the terminal.
        state.rewind.close();
        Ok(json!({ "renamed": "now", "title": stored.title() }))
    }

    /// Put the session back to where it stood `steps` turns ago, on disk and in the conversation
    /// together (SESSION-19), as the terminal's `/undo` and `/rewind` do.
    ///
    /// Refused while a turn runs, for the reason a fork is: the worker holds the state, and only
    /// a turn that has finished has joined its delegates and kept its backups.
    fn rewind_session(&mut self, request: &Request) -> Result<Value, Failure> {
        use bravebot_agent::rewind::CoverageGap;
        let handle = request.string("session")?;
        let steps = request.number("steps")? as usize;
        self.reap(&handle);
        let open = self
            .open
            .get(&handle)
            .ok_or_else(Failure::no_such_session)?;
        if open.running.is_some() {
            return Err(Failure::new(
                ErrorCode::TurnInFlight,
                "Stop the current turn before undoing one.",
            ));
        }
        open.not_compacting()?;
        let project = open.project.clone();
        let settings = crate::settings::layers(Some(&project), self.settings.as_deref());
        let mut workspace = workspace_with_answers(open, &settings)
            .map_err(|error| Failure::new(ErrorCode::Internal, error.to_string()))?;
        let stopped_goal = goal_stalled(open);
        let mut guard = open
            .state
            .lock()
            .map_err(|_| Failure::new(ErrorCode::Internal, "session state is poisoned"))?;
        let state = &mut *guard;
        // Opened as a turn opens them, so a path a rewound turn wrote in one goes back there.
        open_session_directories(&mut workspace, &state.directories);

        state.rewind.bind_coverage(&workspace);
        let Some(point) = state.rewind.take(steps) else {
            return Err(Failure::bad_request(match state.rewind.points().len() {
                0 => "There is nothing to undo.".to_string(),
                1 => "This session can go back 1 turn at most.".to_string(),
                kept => format!("This session can go back {kept} turns at most."),
            }));
        };
        if let Some(stored) = state.handle.as_mut() {
            stored.retain_rewind_coverage(&point.coverage);
        }
        let gaps = point.coverage.gaps();
        let snapshot = point.snapshot;
        // As in the terminal: every answer to the planner's questions goes, because the memo does
        // not say which turn an answer came in (ASK-8). Read as it stands if a turn panicked
        // holding the lock, since the memo only gains or replaces a whole entry.
        state
            .question_answers
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .forget();
        let (trust, programs, servers) = state.answers.what_a_rewind_takes_back();
        let refused = bravebot_agent::rewind::restore(
            &workspace,
            point.backups,
            trust,
            &snapshot.trust,
            servers,
            bravebot_agent::home::directory().as_deref(),
            &mut bravebot_agent::confirm::Unattended,
        );
        if !refused.is_empty() {
            state.rewind.record_gap(CoverageGap::BackupUnavailable);
        }

        state.conversation = bravebot_agent::Conversation::restored(snapshot.conversation);
        state.turns = snapshot.turns;
        state.tokens = snapshot.tokens;
        state.split = snapshot.split;
        state.spend = snapshot.spend;
        state.timing = snapshot.timing;
        // The requests of the turns gone are not the session's any more (SESSION-42).
        bravebot_agent::outcome::Served::truncate_to_turn(&mut state.served, snapshot.turns);
        // The snapshot's approvals that are still held. The terminal takes the snapshot's whole,
        // which is the same set there, since its approvals only grow; here one can be revoked
        // after the turn that is being undone, and a rewind must not hand it back.
        let mut restored = snapshot.programs;
        let revoked: Vec<_> = restored
            .iter()
            .filter(|command| !programs.iter().any(|held| held == *command))
            .cloned()
            .collect();
        for command in &revoked {
            restored.forget(command);
        }
        *programs = restored;
        if let Some(history) = state.history.as_mut() {
            history.retain(|turn| turn.number <= snapshot.turns);
        }
        state.todos.retain(|turn, _| *turn <= snapshot.turns);

        let discard = snapshot.turns == 0
            && !snapshot.was_wrote
            && refused.is_empty()
            && gaps.is_empty()
            && state.answers.trust == snapshot.trust
            // A voice call made after the first turn wrote its lines to this record (SESSION-44),
            // so the record holds more than the turn undone.
            && state
                .handle
                .as_ref()
                .is_none_or(|stored| stored.voice().is_empty());
        // What the session had done and written before the turns undone, so their writes leave the
        // open loops with them (OPEN-1). A point a record kept without them leaves the session's.
        if discard {
            state.work = bravebot_agent::Work::default();
            state.written.clear();
        } else {
            if let Some(work) = snapshot.work {
                state.work = work;
            }
            if let Some(written) = snapshot.written {
                state.written = written;
            }
        }
        let (work, written) = (state.work, state.written.clone());
        if let Some(stored) = state.handle.as_mut() {
            stored.truncate_audit(snapshot.turns + 1);
            stored.set_work(work);
            stored.set_written(&written);
            if discard {
                stored.discard_unwritten(&snapshot.title);
            }
        }
        if discard {
            // The record is gone, so the next prompt names the session again, and nothing it did
            // is open any longer.
            state.first_prompt = None;
            state.work = Default::default();
            state.written.clear();
            state.open_loops = Default::default();
        } else {
            // The rewound conversation may no longer hold what the planner was told, so the loops
            // the session now leaves open are told again on the next turn (OPEN-4). They are taken
            // as the last turn's, so the next turn says the line only if it changes from where the
            // undo left it (OPEN-3).
            if let Some(kept) = &state.kept {
                workspace = workspace.with_kept_between_turns(kept);
            }
            state.open_loops = Default::default();
            let loops = crate::open_loops::of(state, &workspace, stopped_goal);
            state.open_loops.ended_with(loops);
        }
        if !discard && state.handle.is_some() {
            save(
                &project,
                state,
                snapshot.turns,
                &bravebot_session::audit::Trail::default(),
            );
        }

        crate::reports::hold(&open.reports).rewound(state);

        let standing = state.conversation.snapshot();
        Ok(json!({
            "session": handle,
            // The turn the session now stands before, and the prompt that began it, which a
            // window can offer to send again.
            "turn": snapshot.turns + 1,
            "text": point.prompt,
            "refused": refused
                .iter()
                .map(|path| shown_path(path, &project))
                .collect::<Vec<_>>(),
            "gaps": gaps,
            "said": wire::recounted(&state.conversation.recounted()),
            "context": standing.context,
            "contextTokens": standing.measured,
            "archived": standing.archive.len(),
            "todos": todos_json(&state.todos),
            "trust": { "rules": rules_json(&state.answers.trust) },
            "rewind": rewind_json(state, &project),
        }))
    }

    /// Hand the turn in flight a line the person typed while it runs (INPUT-10).
    ///
    /// The turn reads it at its next round boundary, after the round's calls have run, as the
    /// person's own words and under the routing it began with. Returns at once with whether the
    /// line was taken in: `false` means there is no turn to read it, or none that will, so the
    /// caller makes a turn of it. A line accepted by a turn that then ends without another round is
    /// not read, and the absence of `turn.interjected` for it is how a front end learns that.
    ///
    /// Text only. A turn that is running fixed the shape of its context before it read anything, so
    /// a marker in the line becomes the dropped file's name or a sentence about the pasted picture
    /// here (DROP-8), through the same words the terminal uses, and nothing here reads a file.
    fn interject_turn(&mut self, request: &Request) -> Result<Value, Failure> {
        let handle = request.string("session")?;
        let prompt = request.string("prompt")?;
        if prompt.trim().is_empty() {
            return Err(Failure::bad_request(
                "an interjection needs something to say",
            ));
        }
        let prompt = crate::attached::in_words(request, &prompt)?;
        if self.emitter.has_view(&handle) {
            return Err(Failure::bad_request(
                "session view version 1 does not support interjections",
            ));
        }
        let expected = match request.params.get("target") {
            None => None,
            Some(value) => Some(
                value
                    .as_u64()
                    .ok_or_else(|| Failure::bad_request("`target` must be a number"))?,
            ),
        };
        let open = self
            .open
            .get(&handle)
            .ok_or_else(Failure::no_such_session)?;
        let accepted = open
            .running
            .as_ref()
            .filter(|running| expected.is_none_or(|target| running.target == target))
            .is_some_and(|running| running.interject(prompt));
        Ok(json!({ "accepted": accepted }))
    }

    /// Ask the turn to stop.
    ///
    /// Returns at once; the turn ends when the engine next looks at the token. A pending
    /// question wakes through the confirmer’s cancellation check and resolves to refusal.
    /// Cancellation never sends an approval or authorises a write.
    fn cancel_turn(&mut self, request: &Request) -> Result<Value, Failure> {
        let handle = request.string("session")?;
        // A cancel that ignored `turn` would stop whatever is running, so it is refused.
        if request.params.get("turn").is_some() {
            return Err(Failure::bad_request(
                "`turn` no longer names what to cancel; use `target`",
            ));
        }
        // What the caller meant to stop (RPCVIEW-6). Absent, the request means whatever is
        // running, as it always has. Present, even as null, it stops that turn or run and no other.
        let expected = match request.params.get("target") {
            None => None,
            Some(value) => Some(
                value
                    .as_u64()
                    .ok_or_else(|| Failure::bad_request("`target` must be a number"))?,
            ),
        };
        let open = self
            .open
            .get(&handle)
            .ok_or_else(Failure::no_such_session)?;
        let stopping = match expected {
            Some(expected) => {
                let named = open
                    .running
                    .as_ref()
                    .filter(|running| !running.is_finished() && running.target == expected);
                // An old cancel for something that is over reaches a later turn as nothing at
                // all, and does not stop the watches either.
                let Some(named) = named else {
                    return Ok(json!({ "cancelled": false }));
                };
                Some(named)
            }
            None => open.running.as_ref(),
        };
        if let Some(running) = stopping {
            // Credited to the first cancel of work still running: a second one stops nothing more,
            // and one that arrives after the work has ended is no part of how it ended.
            if !running.cancel.is_cancelled()
                && !running.is_finished()
                && self.emitter.view_cancelled(&handle, self.acting())
                && let Some(client) = &self.acting
            {
                running
                    .actors
                    .note(format!("client {client} cancelled the turn"));
            }
            running.cancel.cancel();
            // A question asked beside the turn is stopped with it (CMD-8). One the turn ended
            // before is left out: the turn it was asked beside is not what this stops.
            if !running.is_finished()
                && let Some(out) = open
                    .aside
                    .as_ref()
                    .filter(|out| out.beside_turn == Some(running.target))
            {
                out.cancel.cancel();
            }
        }
        // Cancel Turn is the window's stop key, and a compaction is what it stops while one runs
        // (CMD-34). A cancel that names a target names a turn or a run, and a compaction is
        // neither.
        if expected.is_none()
            && let Some(compacting) = &open.compacting
        {
            compacting.cancel.cancel();
        }
        // During the goal's check the stop takes the goal off with the request, so the next round
        // is not sent after it (GOAL-10, INPUT-4). The verdict that may still arrive is dropped.
        let mut goal_cleared = false;
        if expected.is_none()
            && let Ok(mut slot) = open.goal.lock()
            && let Some(judging) = &slot.judging
        {
            judging.cancel.cancel();
            slot.running = None;
            slot.carry_on = None;
            goal_cleared = true;
        }
        if goal_cleared {
            self.emitter.send(Event::new(
                "goal.changed",
                &handle,
                json!({ "goal": Value::Null }),
            ));
        }
        if let Ok(mut watches) = open.watches.lock() {
            watches.stop_firing();
        }
        // Stopping a turn ends every loop, whether or not the turn was a tick of one (LOOP-11).
        // Said here, once, with how many went; the worker then finds none to end.
        let stopped_loops = match stopping {
            Some(running) if !running.is_finished() => open
                .loops
                .lock()
                .map(|mut loops| loops.stop_all())
                .unwrap_or(0),
            _ => 0,
        };
        for (name, data) in crate::loop_command::stopped(stopped_loops) {
            self.emitter.send(Event::new(name, &handle, data));
        }
        // Cancelling when nothing is running is not an error: the turn may have finished
        // between the user pressing the key and this arriving.
        Ok(if expected.is_some() {
            json!({ "cancelled": true })
        } else {
            json!({})
        })
    }

    /// Carry an answer back to the write that is waiting for it.
    fn reply_confirm(&mut self, request: &Request) -> Result<Value, Failure> {
        let reply = Reply::Write(wire::write_decision(
            request.param("decision"),
            request.param("note"),
        ));
        self.deliver(request, reply)
    }

    /// Answer a run, which is the one question with two answers.
    fn reply_run(&mut self, request: &Request) -> Result<Value, Failure> {
        let reply = Reply::Run(wire::run_decision(
            request.param("decision"),
            request.param("remember"),
            request.param("note"),
        ));
        self.deliver(request, reply)
    }

    /// Answer whether the planner may read a command's output.
    fn reply_output(&mut self, request: &Request) -> Result<Value, Failure> {
        let reply = Reply::Output(wire::decision(request.param("decision")));
        self.deliver(request, reply)
    }

    /// Answer whether to vouch for a quarantined path.
    fn reply_vouch(&mut self, request: &Request) -> Result<Value, Failure> {
        let reply = Reply::Vouch(wire::decision(request.param("decision")));
        self.deliver(request, reply)
    }

    /// Answer a question that is a yes or a no and nothing besides.
    ///
    /// `asked` is the kind the method was called for, so which question a reply answers is
    /// decided by the method a front end called and never by a field it sent. The decision is
    /// read by [`wire::decision`], where only the exact word approves.
    fn reply_decision(
        &mut self,
        request: &Request,
        asked: fn(Decision) -> Reply,
    ) -> Result<Value, Failure> {
        self.deliver(request, asked(wire::decision(request.param("decision"))))
    }

    /// Answer a series of questions, one answer per question.
    fn reply_ask(&mut self, request: &Request) -> Result<Value, Failure> {
        let reply = Reply::Ask(wire::answers(request.param("answers")));
        self.deliver(request, reply)
    }

    /// Carry one answer to the turn that is waiting for it.
    ///
    /// Shared by every reply kind, because everything after "which question is this" is identical
    /// and the differences are all in the reading of the answer, above. Note what is *not*
    /// here: no check that the front-end sent the kind of reply matching what is
    /// outstanding. That is [`Running::answer`]'s job, and it is left there so there is one
    /// place where an id and a kind are compared against the question that was asked.
    fn deliver(&mut self, request: &Request, reply: Reply) -> Result<Value, Failure> {
        // Taken first, so an answer refused on any path below drops it unrun.
        let answered_hook = self.answered.take();
        let handle = request.string("session")?;
        let id = request.number("request")?;

        let open = self
            .open
            .get(&handle)
            .ok_or_else(Failure::no_such_session)?;
        let Some(running) = &open.running else {
            return Err(Failure::new(
                ErrorCode::NoSuchRequest,
                "no turn is running in this session",
            ));
        };

        // A turn that is being stopped throws away what arrives, so an answer now is neither
        // credited nor recorded as given.
        if running.cancel.is_cancelled() {
            return Err(Failure::new(
                ErrorCode::NoSuchRequest,
                format!("request {id} is not waiting for an answer"),
            ));
        }
        let acting = self.acting();
        let answered = running.answer_from(id, reply, self.replier, || {
            if let Some(hook) = answered_hook {
                hook();
            }
            // Noted before the worker is woken, so the entry that records the answer follows it.
            if let Some(client) = &self.acting {
                running
                    .actors
                    .note(format!("client {client} answered question {id}"));
            }
            self.emitter.view_answered(&handle, id, acting);
        });
        if answered == crate::running::Answered::Applied {
            Ok(json!({}))
        } else if answered == crate::running::Answered::NotOffered {
            Err(Failure::new(
                ErrorCode::NotAllowed,
                "that question holds what nobody vouched for, so it is answered on the computer",
            ))
        } else {
            // Unknown, or already used. An approval is single-use and bound to the one
            // write it was shown for, so this changes nothing rather than being retried.
            Err(Failure::new(
                ErrorCode::NoSuchRequest,
                format!("request {id} is not waiting for an answer"),
            ))
        }
    }

    /// Record what the user answered about trusting the directory.
    ///
    /// A yes is kept for later sessions wherever the question offered to keep it (TRUST-23), and a
    /// no never is.
    fn reply_trust(&mut self, request: &Request) -> Result<Value, Failure> {
        let handle = request.string("session")?;
        let actor = self.acting.clone();
        let trusted = request
            .params
            .get("trusted")
            .and_then(Value::as_bool)
            .ok_or_else(|| Failure::bad_request("`trusted` must be a boolean"))?;

        // Whether the question the person answered said that confined lines run without asking
        // (RUN-5). Said by the client that drew it, which is the only one that knows: an absent
        // field is a question that did not, so a client that never learned of the sentence keeps
        // asking about every line.
        let said_confined_lines = request
            .params
            .get("confinedLines")
            .and_then(Value::as_bool)
            .unwrap_or(false);

        let open = self
            .open
            .get_mut(&handle)
            .ok_or_else(Failure::no_such_session)?;
        // The question is answered once (RPCVIEW-6). A repeat is refused before the session's
        // state is touched, so it cannot replace the trust map, or hold up a cancel behind the lock.
        if open.answered_trust {
            return Err(Failure::new(
                ErrorCode::NoSuchRequest,
                "the trust question is not waiting for an answer",
            ));
        }
        // Trusting records the workspace root, which covers everything beneath it.
        // Declining records nothing, leaving a map in which no path is trusted. The same
        // outcomes the terminal offers, so an answer means the same in both.
        let trust = map_for_an_answer(&open.project, trusted, said_confined_lines);
        // A session that has not had a turn has no name yet, and the name a line carries decides
        // nothing, so such a line names none.
        let mut named = String::new();
        if let Ok(mut state) = open.state.lock() {
            state.answers.trust = trust;
            if let Some(handle) = state.handle.as_ref() {
                named = handle.id().to_string();
            }
        }
        open.answered_trust = true;
        if let Some(hook) = self.answered.take() {
            hook();
        }
        // Before the view says the question was answered, so a connection held to a ceiling the
        // answer took the session past is stopped before that reaches it.
        if self.scope_watch.is_some() {
            let scope =
                self.scope_of_session(&handle, &bravebot_agent::servers::Machine::current());
            self.widened(&handle, &crate::widening::Widening::TrustAnswered(scope));
        }
        let Some(open) = self.open.get_mut(&handle) else {
            return Err(Failure::no_such_session());
        };
        self.emitter
            .view_trusted(&handle, Acting::from(actor.as_deref()));
        // The question is answered, so what it offered is spent. Offered only where the answer may
        // be written and later honoured, so a directory it may not be kept about writes nothing. A
        // device's yes holds for this session alone and is never kept (decision 17).
        let keeping = open
            .keeping
            .take()
            .filter(|_| self.replier == crate::running::Replier::Local);
        // The entry says what the question said (RUN-5): a yes to a window that did not show the
        // sentence is kept without it.
        let kept = trusted::keep_a_yes(keeping.as_ref(), trusted, &named, said_confined_lines);

        // The person is here, so what the checkout's settings ask for is put to them next, a no
        // to the trust question included, as in the terminal (PERM-15).
        self.settle_questions(&handle, bravebot_agent::opening::Whence::Asked);
        let mut replied = json!({ "trusted": trusted, "kept": kept });
        merge(&mut replied, self.questions_report(&handle));
        Ok(replied)
    }

    /// Record what the person answered to the question about the `allow` rules a checkout proposed
    /// (PERM-15). A yes grants the rules the question named and no others, and is kept in the grant
    /// record unless the session is incognito, where the rules hold for this session alone. A reply
    /// to a question that is not out, answered already or never put, changes nothing and is refused.
    fn reply_rules(&mut self, request: &Request) -> Result<Value, Failure> {
        let handle = request.string("session")?;
        let id = request.number("request")?;
        let granted = request
            .params
            .get("granted")
            .and_then(Value::as_bool)
            .ok_or_else(|| Failure::bad_request("`granted` must be a boolean"))?;
        let open = self
            .open
            .get_mut(&handle)
            .ok_or_else(Failure::no_such_session)?;
        if !matches!(open.questions, Questions::Rules { request, .. } if request == id) {
            return Err(Failure::new(
                ErrorCode::NoSuchRequest,
                format!("request {id} is not waiting for an answer"),
            ));
        }
        let Questions::Rules {
            question,
            settings,
            folders,
            skills,
            ..
        } = std::mem::take(&mut open.questions)
        else {
            unreachable!("matched above");
        };
        let store = crate::project_questions::grant_record(&open.project);
        let held = question.held.clone();
        // The grant names the session the yes was given in, as the terminal's does. A session with
        // no record yet is named now, and its record is written under that name when it is.
        let named = open
            .state
            .lock()
            .map_err(|_| Failure::new(ErrorCode::Internal, "session state is poisoned"))?
            .id(&open.project);
        // Written with the state let go: nothing else takes it while this question is out, since
        // a turn is refused until it is answered.
        let answered = question.answer(granted, store.as_ref(), &named);
        let kept = answered.kept;
        let in_force = answered.granted;
        let mut state = open
            .state
            .lock()
            .map_err(|_| Failure::new(ErrorCode::Internal, "session state is poisoned"))?;
        state.answers.rules = crate::rules::SettingsRules::read_granting(
            &settings,
            &open.project,
            crate::rules::Granting {
                granted: &in_force,
                held: &held,
                record: store.as_ref().map(bravebot_agent::granted::Store::path),
            },
        );
        let rules = state.answers.rules.json();
        drop(state);
        // The directories the files named are asked about next, whatever the answer was: a no to
        // the rules is not a no to a directory.
        open.questions =
            Questions::next_folder(folders, skills, settings, &mut self.project_questions);
        let folder = open.questions.folder_json();
        let shared_skills = open.questions.shared_skills_json();
        self.put_question(&handle);
        Ok(json!({
            "granted": granted,
            "kept": kept,
            "settingsRules": rules,
            "folderQuestion": folder,
            "sharedSkillsQuestion": shared_skills,
        }))
    }

    /// Record what the person answered to the question about one shared skill directory
    /// (INSTR-18). A yes reads its skills from the next turn on, and either answer is kept where
    /// the session may write it. Then the next directory is asked about. A reply to a question
    /// that is not out is refused.
    fn reply_shared_skills(&mut self, request: &Request) -> Result<Value, Failure> {
        let handle = request.string("session")?;
        let id = request.number("request")?;
        let read = request
            .params
            .get("read")
            .and_then(Value::as_bool)
            .ok_or_else(|| Failure::bad_request("`read` must be a boolean"))?;
        let open = self
            .open
            .get_mut(&handle)
            .ok_or_else(Failure::no_such_session)?;
        if !matches!(open.questions, Questions::SharedSkills { request, .. } if request == id) {
            return Err(Failure::new(
                ErrorCode::NoSuchRequest,
                format!("request {id} is not waiting for an answer"),
            ));
        }
        // Built before the question is taken, so a failure here leaves it to be answered again.
        let settings = crate::settings::layers(Some(&open.project), self.settings.as_deref());
        let mut workspace = workspace_of(open, &settings, |state| state.lock().ok())?;
        let Questions::SharedSkills {
            directory, rest, ..
        } = std::mem::take(&mut open.questions)
        else {
            unreachable!("matched above");
        };
        let kept = bravebot_agent::opening::answer_shared_skills(
            &mut workspace,
            directory,
            read,
            bravebot_agent::home::directory().as_deref(),
        );
        open.shared_skills_answers.push((directory, read));
        open.questions = Questions::next_shared_skills(rest, &mut self.project_questions);
        let next = open.questions.shared_skills_json();
        self.put_question(&handle);
        Ok(json!({
            "read": read,
            "kept": kept,
            "sharedSkillsQuestion": next,
        }))
    }

    /// Record what the person answered to the question about one directory a settings file named
    /// (TRUST-9). A yes opens it on the terms `/add-dir` opens one, for this session: reachable,
    /// vouched for, and kept in the session's record. A no leaves it closed. Either way the next
    /// named directory is asked about. A reply to a question that is not out is refused.
    fn reply_folder(&mut self, request: &Request) -> Result<Value, Failure> {
        let handle = request.string("session")?;
        let id = request.number("request")?;
        let yes = request
            .params
            .get("open")
            .and_then(Value::as_bool)
            .ok_or_else(|| Failure::bad_request("`open` must be a boolean"))?;
        let open = self
            .open
            .get_mut(&handle)
            .ok_or_else(Failure::no_such_session)?;
        if !matches!(open.questions, Questions::Folder { request, .. } if request == id) {
            return Err(Failure::new(
                ErrorCode::NoSuchRequest,
                format!("request {id} is not waiting for an answer"),
            ));
        }
        let Questions::Folder {
            folder,
            rest,
            settings,
            skills,
            ..
        } = std::mem::take(&mut open.questions)
        else {
            unreachable!("matched above");
        };
        let mut problem = Value::Null;
        let opened = yes
            && match open_named_folder(open, &settings, &folder) {
                Ok(_) => true,
                Err(refused) => {
                    problem = json!(refused.problem);
                    open.refused_folders.push(refused);
                    false
                }
            };
        if let Ok(state) = open.state.lock() {
            open.folders.clone_from(&state.directory_paths());
        }
        let folders = folders::folders_json(&open.folders);
        open.questions =
            Questions::next_folder(rest, skills, settings, &mut self.project_questions);
        let next = open.questions.folder_json();
        let shared_skills = open.questions.shared_skills_json();
        self.put_question(&handle);
        Ok(json!({
            "opened": opened,
            "folder": folder.directory,
            "shownFolder": bravebot_agent::confirm::shown_path(Path::new(&folder.directory)),
            "problem": problem,
            "folders": folders,
            "folderQuestion": next,
            "sharedSkillsQuestion": shared_skills,
        }))
    }

    /// Each definition's memory path and what the session's map says of it, and the definitions
    /// left without a memory because the working directory is the home directory (MEMORY-12).
    ///
    /// The listing the terminal's `/memory` draws, from the same function, so the map is the
    /// session's with the record applied and the definitions are resolved as a turn starting now
    /// resolves them. No memory file is read.
    ///
    /// A turn holds the session's state for its length and dispatch is one thread, so the state is
    /// taken without waiting. While a turn holds it the request is refused.
    fn list_memories(&mut self, request: &Request) -> Result<Value, Failure> {
        let handle = request.string("session")?;
        self.reap(&handle);
        let open = self
            .open
            .get(&handle)
            .ok_or_else(Failure::no_such_session)?;
        let state = match open.state.try_lock() {
            Ok(state) => state,
            Err(std::sync::TryLockError::WouldBlock) => {
                return Err(Failure::new(
                    ErrorCode::TurnInFlight,
                    "Wait for the current turn to finish before listing memories.",
                ));
            }
            Err(std::sync::TryLockError::Poisoned(_)) => {
                return Err(Failure::new(
                    ErrorCode::Internal,
                    "Session state unavailable",
                ));
            }
        };
        let settings = crate::settings::layers(Some(&open.project), self.settings.as_deref());
        let workspace = workspace_with_answers(open, &settings)
            .map_err(|error| Failure::new(ErrorCode::Internal, error.to_string()))?;
        let (listed, left) = bravebot_agent::agents::memories_with_left(
            &workspace,
            bravebot_agent::home::directory().as_deref(),
            &state.answers.trust,
            state.answers.rules.permissions.clone(),
            &mut bravebot_session::audit::Trail::default(),
        );
        Ok(crate::memories::listing(&listed, &left))
    }

    /// Inspect or reduce existing grants. No operation on this channel can add trust.
    fn permissions(&mut self, request: &Request, revoke: bool) -> Result<Value, Failure> {
        let handle = request.string("session")?;
        self.reap(&handle);
        let open = self
            .open
            .get(&handle)
            .ok_or_else(Failure::no_such_session)?;
        if open.running.is_some() {
            return Err(Failure::new(
                ErrorCode::TurnInFlight,
                "Stop the current turn before reviewing or revoking permissions.",
            ));
        }
        let mut state = open
            .state
            .lock()
            .map_err(|_| Failure::new(ErrorCode::Internal, "Session state unavailable"))?;
        if revoke {
            let kind = request.string("kind")?;
            match kind.as_str() {
                "path" => {
                    let path = request.string("path")?;
                    if !state.answers.trust.rules().any(|(held, integrity)| {
                        held == path && integrity == Some(bravebot_core::label::Integrity::Trusted)
                    }) {
                        return Err(Failure::bad_request(
                            "This path grant is no longer present.",
                        ));
                    }
                    state.answers.trust.distrust(&path);
                }
                "command" => {
                    let selected = request
                        .params
                        .get("command")
                        .ok_or_else(|| Failure::bad_request("Missing command"))?;
                    // The tree is part of the entry's key, so a request that names none is
                    // refused rather than matched on the other three fields, which would pick
                    // whichever tree sorts first. It is compared as the text the list sent, and
                    // only against an entry whose directory is that text.
                    let directory = selected
                        .get("directory")
                        .and_then(Value::as_str)
                        .ok_or_else(|| Failure::bad_request("Missing command directory"))?;
                    let command = state
                        .answers
                        .programs
                        .iter()
                        .find(|command| {
                            command.directory.to_str() == Some(directory)
                                && json!({"program": command.program, "startedAs": command.started_as, "args": command.args, "directory": directory})
                                    == *selected
                        })
                        .cloned()
                        .ok_or_else(|| {
                            Failure::bad_request("This command grant is no longer present.")
                        })?;
                    state.answers.programs.forget(&command);
                }
                // Withdrawn for the directory rather than this session, which keeps the map it
                // has: the next session started there asks (TRUST-24).
                "remembered" => forget_trust(&open.project)?,
                _ => return Err(Failure::bad_request("Unknown permission kind")),
            }
            // The session's own record changes only with its own grants.
            if state.handle.is_some() && kind != "remembered" {
                let turn = state.turns;
                save(
                    &open.project,
                    &mut state,
                    turn,
                    &bravebot_session::audit::Trail::default(),
                );
            }
        }
        // The workspace root is the project with its links resolved, so both spellings of it are
        // tried.
        let resolved =
            std::fs::canonicalize(&open.project).unwrap_or_else(|_| open.project.clone());
        let mut listed = json!({
            "paths": listed_rules(&state.answers.trust),
            // Each entry names the tree it was vouched in: two entries for one command in two
            // trees are two grants, and a revoke is made with the tree it withdraws.
            "commands": state.answers.programs.iter().map(|command| json!({
                "program": command.program,
                "startedAs": command.started_as,
                "args": command.args,
                // The tree as held. A tree with no text spelling is null, which no revoke
                // matches, so a rendering never decides which entry is withdrawn.
                "directory": command.directory.to_str(),
                // The same tree spelled for the screen as `/status` spells it, without the `~`
                // abbreviation the terminal gives a tree outside the root, and never compared.
                "shownDirectory": bravebot_agent::confirm::shown_tree(
                    &command.directory,
                    &[&resolved, &open.project],
                    None,
                ),
                "display": command.display(),
            })).collect::<Vec<_>>(),
            // Read now rather than when the session opened: the record belongs to every session
            // begun in the directory, and another may have kept or withdrawn the answer since.
            "remembered": remembered_json(&open.project),
            // The rules this session opened under. They are read from settings files and
            // cannot be revoked here: editing the file changes them for the next session.
            "settingsRules": state.answers.rules.json(),
        });
        drop(state);
        // The question out, if any, so a window whose answer to one was refused as stale can
        // read which one is waiting now (§9.1).
        merge(&mut listed, self.questions_report(&handle));
        Ok(listed)
    }

    /// `permissions.check`: which of the session's rules decides a call a person names (CLI-30).
    ///
    /// The call is matched against the rules the session holds (PERM-12), not the files read
    /// again. Nothing is opened, started, fetched, granted or revoked.
    fn permissions_check(&mut self, request: &Request) -> Result<Value, Failure> {
        use bravebot_agent::granted::Proposed;
        use bravebot_agent::rule_check::Call;
        const USAGE: &str = "Name a call as a family (Read, Edit, Bash, WebFetch, WebSearch, Mcp or Event) \
            and its words: a path, a command line, a host or URL, nothing, server:tool or \
            server:question.";
        let handle = request.string("session")?;
        self.reap(&handle);
        let open = self
            .open
            .get(&handle)
            .ok_or_else(Failure::no_such_session)?;
        if open.running.is_some() {
            return Err(Failure::new(
                ErrorCode::TurnInFlight,
                "Stop the current turn before checking a call against the rules.",
            ));
        }
        let family = request.string("family")?;
        let words = request
            .params
            .get("words")
            .and_then(Value::as_array)
            .ok_or_else(|| Failure::bad_request(USAGE))?;
        let mut line = vec![family];
        for word in words {
            let word = word.as_str().ok_or_else(|| Failure::bad_request(USAGE))?;
            line.push(word.to_string());
        }
        let call = Call::read(&line).ok_or_else(|| Failure::bad_request(USAGE))?;
        let state = open
            .state
            .lock()
            .map_err(|_| Failure::new(ErrorCode::Internal, "Session state unavailable"))?;
        let rules = &state.answers.rules;
        let granted: Vec<Proposed> = rules
            .granted
            .iter()
            .map(|rule| Proposed::new(&rule.file, &rule.rule))
            .collect();
        let waiting: Vec<Proposed> = rules
            .proposed
            .iter()
            .map(|rule| Proposed::new(&rule.file, &rule.rule))
            .collect();
        let profile = bravebot_agent::home::profile();
        let explained = bravebot_agent::rule_check::explain(
            &call,
            &rules.permissions,
            &rules.sources,
            &granted,
            &waiting,
            profile.as_deref(),
            &open.project,
        );
        drop(state);
        Ok(Self::permissions_check_answer(&explained))
    }

    /// The answer `permissions.check` sends for what [`bravebot_agent::rule_check::explain`]
    /// found: the deciding rule and its file, raw and as shown, and a checkout's rule not in force.
    fn permissions_check_answer(explained: &bravebot_agent::rule_check::Explained) -> Value {
        use bravebot_agent::confirm::{shown_path, shown_text};
        use bravebot_agent::rule_check::{Decision, Origin};
        use bravebot_core::permissions::Ruling;
        let mut answer = json!({
            "decision": "none",
            "rule": null,
            "shownRule": null,
            "file": null,
            "shownFile": null,
            "granted": false,
            "reason": null,
        });
        match &explained.decision {
            Decision::ShortName => answer["decision"] = json!("shortName"),
            Decision::NoRule => {}
            Decision::Rule {
                ruling,
                written,
                origin,
                reason,
            } => {
                answer["decision"] = json!(match ruling {
                    Ruling::Deny => "deny",
                    Ruling::Ask => "ask",
                    Ruling::Allow => "allow",
                });
                answer["rule"] = json!(written);
                answer["shownRule"] = json!(shown_text(written));
                let (file, granted) = match origin {
                    Some(Origin::File(file)) => (Some(file), false),
                    Some(Origin::Granted(file)) => (Some(file), true),
                    None => (None, false),
                };
                if let Some(file) = file {
                    answer["file"] = json!(file.to_string_lossy());
                    answer["shownFile"] = json!(shown_path(file));
                }
                answer["granted"] = json!(granted);
                // Display text only: nothing compares it.
                answer["reason"] = json!(reason.as_deref().map(shown_text));
            }
        }
        answer["notInForce"] = match &explained.not_in_force {
            Some(waiting) => json!({
                "rule": waiting.rule,
                "shownRule": shown_text(&waiting.rule),
                "file": waiting.file.to_string_lossy(),
                "shownFile": shown_path(&waiting.file),
            }),
            None => Value::Null,
        };
        answer
    }

    /// `schedule.command`: `/schedule <argument>` typed into the composer of a session.
    ///
    /// `files` and `pictures`, both optional, name the markers on the line, as for
    /// `turn.interject`. The window sends it only for a line a person typed (CMD-1). The session's
    /// sandbox mode is not read: an entry added here holds read mode whatever mode the session is
    /// in.
    fn schedule_command(&mut self, request: &Request) -> Result<Value, Failure> {
        let handle = request.string("session")?;
        self.reap(&handle);
        let argument = request.string("argument")?;
        // Only names and sentences enter the line: no dropped file is opened, and a pasted
        // picture is said not to join it (DROP-4).
        let argument = crate::attached::in_words_for_a_command(request, &argument)?;
        let open = self
            .open
            .get(&handle)
            .ok_or_else(Failure::no_such_session)?;
        crate::schedule_command::run(
            &argument,
            &handle,
            &open.project,
            open.running.is_some(),
            &self.emitter,
            bravebot_schedule::in_window,
        )
    }

    /// `/goal` typed in the window (CMD-1). Setting a goal sends nothing (GOAL-2) and ends the
    /// chat's watches and loops, which are its other unattended work (GOAL-11). Every change is
    /// sent as `goal.changed`.
    fn goal_command(&mut self, request: &Request) -> Result<Value, Failure> {
        let handle = request.string("session")?;
        self.reap(&handle);
        let argument = request.string("argument")?;
        // Only names and sentences enter the line: no dropped file is opened, and a pasted
        // picture is said not to join it (DROP-4).
        let argument = crate::attached::in_words_for_a_command(request, &argument)?;
        let open = self
            .open
            .get(&handle)
            .ok_or_else(Failure::no_such_session)?;
        let asked = bravebot_agent::goal::parse(&argument);
        let setting = matches!(asked, bravebot_agent::goal::Asked::Set(_));
        let mut watches_ended = 0;
        if setting {
            let mut watches = open
                .watches
                .lock()
                .map_err(|_| Failure::bad_request("Watches unavailable."))?;
            for watch in watches.live() {
                self.emitter.send(Event::new(
                    "watch.ended",
                    &handle,
                    json!({"number": watch.number(), "reason": "goal"}),
                ));
                watches_ended += 1;
            }
            watches.stop_all();
        }
        // A goal ends the chat's loops too (GOAL-11): `bravebot_agent::goal::start`, which the
        // terminal calls as well, does it, and each loop is reported below as ended by the goal.
        // Taken before the goal slot, as `loop_command` takes them, and only where a goal is set.
        let mut held_loops = if setting {
            Some(
                open.loops
                    .lock()
                    .map_err(|_| Failure::bad_request("Loops unavailable."))?,
            )
        } else {
            None
        };
        let mut no_loops = bravebot_agent::repeat::Loops::default();
        let loops = match held_loops.as_mut() {
            Some(held) => &mut **held,
            None => &mut no_loops,
        };
        // A turn holds the state for its length, and the total until it ends is the one it began
        // with.
        let tokens = match open.state.try_lock() {
            Ok(state) => state.tokens,
            Err(_) => open.tokens_at_turn,
        };
        let mut slot = open
            .goal
            .lock()
            .map_err(|_| Failure::bad_request("Goal unavailable."))?;
        let answer = crate::goal::command(
            &mut slot,
            asked,
            tokens,
            open.running.is_some(),
            watches_ended,
            loops,
        );
        for (name, data) in crate::loop_command::ended_by_a_goal(&answer.loops_ended) {
            self.emitter.send(Event::new(name, &handle, data));
        }
        let goal = crate::goal::snapshot(&slot, tokens, std::time::Instant::now());
        if answer.changed {
            self.emitter
                .send(Event::new("goal.changed", &handle, json!({ "goal": goal })));
        }
        Ok(crate::goal::answered(&answer, &goal))
    }

    /// Take the goal's next step, which the window asks for once a turn has ended and the prompts
    /// the person queued are sent, so a goal never gets ahead of the person.
    ///
    /// Where a carry-on is waiting, its turn starts, with the driver's sentence as the prompt and
    /// no `@path` in it read (GOAL-7, GOAL-8). Where a check is due, the goal is put to the judge
    /// with no tools over a copy of the exchange (GOAL-3), `goal.checking` is sent and the answer
    /// returns before the judge has; `goal.judged` says what it decided. Otherwise nothing starts.
    /// Refused, as a turn is, while the chat is not free for work.
    fn goal_continue(&mut self, request: &Request) -> Result<Value, Failure> {
        let handle = request.string("session")?;
        self.reap(&handle);
        let open = self
            .open
            .get(&handle)
            .ok_or_else(Failure::no_such_session)?;
        open.ready_for_work()?;
        let step = open
            .goal
            .lock()
            .map_err(|_| Failure::bad_request("Goal unavailable."))?
            .step();
        match step {
            crate::goal::Step::Nothing => Ok(json!({ "started": false })),
            crate::goal::Step::CarryOn(prompt) => {
                // Not recall: the person did not type it, so it neither joins their history nor
                // names the chat. Announced before the worker starts, as `watch.fired` is, so the
                // window draws the prompt as the driver's before the turn's own events arrive.
                self.emitter.send(Event::new(
                    "goal.carried",
                    &handle,
                    // Line by line, so its paragraphs stay paragraphs and no other control is drawn.
                    json!({ "prompt": prompt
                        .split('\n')
                        .map(bravebot_agent::confirm::printable)
                        .collect::<Vec<_>>()
                        .join("\n") }),
                ));
                let request = Request {
                    id: 0,
                    method: "turn.send".into(),
                    params: json!({ "session": handle, "prompt": prompt, "recall": false }),
                };
                let started = self.start_turn(&request, None, Wrote::Driver)?;
                Ok(
                    json!({ "started": "turn", "turn": started["turn"], "target": started["target"] }),
                )
            }
            crate::goal::Step::Check {
                condition,
                record,
                goal_started,
            } => self.check_goal(&handle, &condition, record, goal_started),
        }
    }

    /// Put the goal to the judge on a worker, as `goal_continue` found due.
    fn check_goal(
        &mut self,
        handle: &str,
        condition: &str,
        record: bravebot_agent::Work,
        goal_started: std::time::Instant,
    ) -> Result<Value, Failure> {
        let open = self.open.get(handle).ok_or_else(Failure::no_such_session)?;
        let (model, config) = crate::models::chosen(
            None,
            open.model.as_deref(),
            &open.project,
            self.settings.as_deref(),
        )?;
        let state = Arc::clone(&open.state);
        let goal = Arc::clone(&open.goal);
        // Taken here, on the thread that holds the state, because a conversation is not `Clone`
        // and what crosses to the worker is the request and not the exchange.
        let (check, account, trust) = {
            let state = state.lock().map_err(|_| {
                Failure::new(ErrorCode::Internal, "the session's state is unavailable")
            })?;
            (
                bravebot_agent::goal::Check::of(&state.conversation, condition, record),
                state.account.clone(),
                state.answers.trust.clone(),
            )
        };
        let cancel = Cancel::new();
        goal.lock()
            .map_err(|_| Failure::bad_request("Goal unavailable."))?
            .judging = Some(crate::goal::Judging {
            cancel: cancel.clone(),
            goal_started,
        });
        self.emitter
            .send(Event::new("goal.checking", handle, json!({})));
        let emitter = self.emitter.clone();
        let session = handle.to_string();
        self.workers_of(handle).spawn(move || {
            let egress = Egress::new();
            let mut sink = bravebot_session::audit::Trail::new();
            let done = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                agent_turn::goal(
                    &config,
                    &egress,
                    &account,
                    check,
                    model.as_deref(),
                    &mut sink,
                    trust,
                    &cancel,
                )
                .map_err(|error| error.to_string())
            }))
            .unwrap_or_else(|_| {
                Err(bravebot_i18n::t!(desktop_goal_ended_unexpectedly).to_string())
            });
            // Charged as the terminal charges it: the request was made and spent what it spent,
            // whatever it decided.
            let spent = done.as_ref().map_or(0, |assessed| assessed.usage.total());
            let tokens = match state.lock() {
                Ok(mut state) => {
                    state.tokens = state.tokens.saturating_add(spent);
                    state.tokens
                }
                Err(_) => 0,
            };
            let judged = done.map(|assessed| assessed.verdict);
            let now = std::time::Instant::now();
            let said = goal.lock().ok().and_then(|mut slot| {
                let said = slot.judged(judged, cancel.is_cancelled(), tokens, now)?;
                Some((said, crate::goal::snapshot(&slot, tokens, now)))
            });
            // Cleared on every path, so a stopped or settled check frees the chat for work.
            if let Ok(mut slot) = goal.lock() {
                slot.judging = None;
            }
            if let Some((said, snapshot)) = said {
                emitter.send(Event::new("goal.judged", &session, said));
                emitter.send(Event::new(
                    "goal.changed",
                    &session,
                    json!({ "goal": snapshot }),
                ));
            }
        });
        Ok(json!({ "started": "check" }))
    }

    /// `loop.command`: `/loop <argument>` typed into the composer of a session.
    ///
    /// `files` and `pictures`, both optional, name the markers on the line, as for
    /// `schedule.command`, and are put back as names and sentences (DROP-4). The window sends it
    /// only for a line a person typed (CMD-1).
    fn loop_command(&mut self, request: &Request) -> Result<Value, Failure> {
        let handle = request.string("session")?;
        self.reap(&handle);
        let argument = request.string("argument")?;
        let argument = crate::attached::in_words_for_a_command(request, &argument)?;
        let open = self
            .open
            .get(&handle)
            .ok_or_else(Failure::no_such_session)?;
        // Read before the goal slot is taken: it reads the slot itself, and a lock held across it
        // would never be released.
        let (turn_running, ready) = (open.running.is_some(), open.ready_for_work());
        let (answer, started, replaced_goal) = {
            let mut loops = open
                .loops
                .lock()
                .map_err(|_| Failure::bad_request("Loops unavailable."))?;
            let mut goal = open
                .goal
                .lock()
                .map_err(|_| Failure::bad_request("Goal unavailable."))?;
            crate::loop_command::command(
                &argument,
                &mut loops,
                &mut goal,
                turn_running,
                ready,
                std::time::Instant::now(),
            )?
        };
        if replaced_goal {
            self.emitter.send(Event::new(
                "goal.changed",
                &handle,
                json!({ "goal": Value::Null }),
            ));
        }
        // The first tick goes at once rather than an interval later (LOOP-4).
        if let Some(number) = started {
            self.fire_loop(&handle, number);
        }
        Ok(answer)
    }

    /// `watch.command`: `/watch <argument>` typed into the composer of a session (FSWATCH-13).
    ///
    /// Takes `pictures` as `loop.command` does (DROP-4), and `files` as the marker and absolute path
    /// of each file dropped on the line. The window sends it only for a line a person typed
    /// (CMD-1). Listing and stopping are answered at any time. Arming is
    /// refused with `TurnInFlight` while a turn, a goal's check or compaction runs, as
    /// `Open::ready_for_work` refuses a turn, so the window holds the line until it ends
    /// (CMD-8), and its first look is the one `poll_watches_at` takes (FSWATCH-7).
    fn watch_command(&mut self, request: &Request) -> Result<Value, Failure> {
        let handle = request.string("session")?;
        self.reap(&handle);
        let argument = request.string("argument")?;
        let open = self
            .open
            .get(&handle)
            .ok_or_else(Failure::no_such_session)?;
        let argument = crate::attached::in_words_for_a_watch(request, &argument, &open.project)?;
        let ready = if !open.answered_trust {
            Err(Failure::bad_request(
                "Answer the project trust question first.",
            ))
        } else if open.questions.reply_method().is_some() {
            Err(Failure::bad_request(
                "Answer the question about the project's settings first.",
            ))
        } else if open.running.is_some() {
            Err(Failure::new(
                ErrorCode::TurnInFlight,
                "Wait for the current turn before adding a watch.",
            ))
        } else if open.goal.lock().map_or(true, |slot| slot.is_judging()) {
            // The check's verdict decides the turn after it, so nothing is armed until it is in,
            // as `Open::ready_for_work` holds a turn.
            Err(Failure::new(
                ErrorCode::TurnInFlight,
                "Wait for the goal's check to finish.",
            ))
        } else {
            open.not_compacting()
        };
        let settings = &self.settings;
        let arming = || {
            // Never waited on: where a worker still holds the state, the line waits as it does
            // for a turn.
            let (directories, trust) = match open.state.try_lock() {
                Ok(state) => (state.directories.clone(), state.answers.trust.clone()),
                Err(std::sync::TryLockError::Poisoned(poisoned)) => {
                    let state = poisoned.into_inner();
                    (state.directories.clone(), state.answers.trust.clone())
                }
                Err(std::sync::TryLockError::WouldBlock) => {
                    return Err(Failure::new(
                        ErrorCode::TurnInFlight,
                        "Wait for the current work before adding a watch.",
                    ));
                }
            };
            let layers = crate::settings::layers(Some(&open.project), settings.as_deref());
            let mut workspace =
                turn_workspace(open.project.clone(), &layers, open.reads_stay_in_workspace)
                    .map_err(|_| Failure::bad_request("Project unavailable."))?;
            open_session_directories(&mut workspace, &directories);
            Ok(crate::watch_command::Arming {
                workspace,
                mode: open.permission_mode.clone(),
                trust,
                looping: open.loops.lock().map_or(true, |loops| !loops.is_empty()),
                goal_set: open.goal.lock().map_or(true, |slot| slot.is_set()),
            })
        };
        let mut watches = open
            .watches
            .lock()
            .map_err(|_| Failure::bad_request("Watches unavailable."))?;
        crate::watch_command::command(
            &argument,
            &mut watches,
            ready,
            arming,
            std::time::Instant::now(),
        )
    }

    /// `after.command`: `/after <argument>` typed into the composer of a session (LOOP-18).
    ///
    /// Takes `files` and `pictures` as `loop.command` does (DROP-4). Sends nothing now: the line's
    /// one tick goes from the loop clock once its delay is up and the session is idle.
    fn after_command(&mut self, request: &Request) -> Result<Value, Failure> {
        let handle = request.string("session")?;
        self.reap(&handle);
        let argument = request.string("argument")?;
        let argument = crate::attached::in_words_for_a_command(request, &argument)?;
        let open = self
            .open
            .get(&handle)
            .ok_or_else(Failure::no_such_session)?;
        let (answer, replaced_goal) = {
            let mut loops = open
                .loops
                .lock()
                .map_err(|_| Failure::bad_request("Loops unavailable."))?;
            let mut goal = open
                .goal
                .lock()
                .map_err(|_| Failure::bad_request("Goal unavailable."))?;
            crate::loop_command::after(&argument, &mut loops, &mut goal, std::time::Instant::now())
        };
        if replaced_goal {
            self.emitter.send(Event::new(
                "goal.changed",
                &handle,
                json!({ "goal": Value::Null }),
            ));
        }
        Ok(answer)
    }

    /// Called by the desktop's clock: send the tick of every idle session's loop that is due.
    ///
    /// `held` names the sessions whose window has lines queued. The main process sends it, since
    /// this crate cannot see that queue, and a tick waits behind what the person queued (LOOP-6).
    fn poll_loops(&mut self, request: &Request) -> Result<(), Failure> {
        let held = if request.param("held").is_null() {
            Vec::new()
        } else {
            strings(request, "held")?
        };
        self.poll_loops_holding(std::time::Instant::now(), &held);
        Ok(())
    }

    /// The loop clock, read at `now`, with no session held for a queue.
    #[cfg(test)]
    fn poll_loops_at(&mut self, now: std::time::Instant) {
        self.poll_loops_holding(now, &[]);
    }

    /// The loop clock, read at `now`.
    ///
    /// A session is passed over while a turn runs, while it is being compacted, before its trust
    /// question is answered, while a question about its settings waits, while a goal's check is out
    /// to the judge (a tick sent then is refused and would end its loop as failed), while a worker
    /// still holds its state, and while it is in `held`, the sessions the main process says have
    /// lines queued in the window: a tick waits for an idle session and never interrupts (LOOP-6).
    /// Loops past their age end first, whether or not the session is idle (LOOP-11).
    fn poll_loops_holding(&mut self, now: std::time::Instant, held: &[String]) {
        let handles: Vec<_> = self.open.keys().cloned().collect();
        for handle in handles {
            self.reap(&handle);
            let Some(open) = self.open.get(&handle) else {
                continue;
            };
            let due = {
                let Ok(mut loops) = open.loops.lock() else {
                    continue;
                };
                for number in loops.age_out(now) {
                    self.emitter.send(Event::new(
                        "loop.ended",
                        &handle,
                        json!({"number": number, "reason": "aged"}),
                    ));
                }
                loops.next_due(now)
            };
            let Some(number) = due else {
                continue;
            };
            if open.running.is_some()
                || open.compacting.is_some()
                || !open.answered_trust
                || open.questions.reply_method().is_some()
                || open.goal.lock().map_or(true, |slot| slot.is_judging())
                || held.contains(&handle)
            {
                continue;
            }
            // A tick starts a turn, which takes the state. Where a worker still holds it the tick
            // waits for the next poll, and the dispatch thread never waits on the worker.
            if matches!(
                open.state.try_lock(),
                Err(std::sync::TryLockError::WouldBlock)
            ) {
                continue;
            }
            self.fire_loop(&handle, number);
        }
    }

    /// Send a tick of loop `number` as a turn, announcing it first, and end the loop where the
    /// turn cannot start.
    ///
    /// The line is the loop's own, sent as a prompt and never handed to a command (LOOP-2). The
    /// worker reads the loop's tick off the loops when the turn starts, so the planner is told it
    /// is one (LOOP-10).
    fn fire_loop(&mut self, handle: &str, number: usize) {
        let Some(open) = self.open.get(handle) else {
            return;
        };
        let dispatched = open.loops.lock().ok().and_then(|mut loops| {
            let running = loops.get_mut(number)?;
            let (prompt, ()) = running.dispatching();
            Some((prompt, running.ticks(), running.quiet(), running.once()))
        });
        let Some((prompt, tick, quiet, once)) = dispatched else {
            return;
        };
        // Announced before the worker starts, so the turn's own events follow it (LOOP-13). The
        // row names the line it sends, its first line pictured, and whether it is sent only once
        // (LOOP-18).
        self.emitter.send(Event::new(
            "loop.tick",
            handle,
            json!({
                "number": number,
                "tick": tick,
                "quiet": quiet,
                "once": once,
                "prompt": crate::loop_command::first_line(&prompt),
            }),
        ));
        // Not recalled: the person typed `/loop`, and the tick is the program sending their line
        // again, which is not a line to scroll back to or to name the session after.
        let request = Request::parse(
            &json!({"id": 0, "method": "turn.send", "params": {"session": handle, "prompt": prompt, "recall": false}})
                .to_string(),
        );
        let failed = match request {
            // The person's own line, so an `@path` in it names a file as it did when they typed it.
            Ok(request) => self.start_turn(&request, None, Wrote::Person).err(),
            Err(_) => Some(Failure::bad_request("The loop's line could not be sent.")),
        };
        if let Some(error) = failed {
            if let Some(open) = self.open.get(handle)
                && let Ok(mut loops) = open.loops.lock()
            {
                loops.stop(number);
            }
            self.emitter.send(Event::new(
                "loop.ended",
                handle,
                json!({"number": number, "reason": "failed", "message": error.message}),
            ));
        }
    }

    /// `loops.list`: the session's loops, for the row beside the composer and the status view.
    fn loops_list(&mut self, request: &Request) -> Result<Value, Failure> {
        let handle = request.string("session")?;
        self.reap(&handle);
        let open = self
            .open
            .get(&handle)
            .ok_or_else(Failure::no_such_session)?;
        let loops = open
            .loops
            .lock()
            .map_err(|_| Failure::bad_request("Loops unavailable."))?;
        Ok(crate::loop_command::list(&loops, std::time::Instant::now()))
    }

    fn watches(&mut self, request: &Request) -> Result<Value, Failure> {
        let handle = request.string("session")?;
        self.reap(&handle);
        let open = self
            .open
            .get(&handle)
            .ok_or_else(Failure::no_such_session)?;
        let mut watches = open
            .watches
            .lock()
            .map_err(|_| Failure::bad_request("Watches unavailable."))?;
        if request.method == "watches.add" {
            if !open.answered_trust {
                return Err(Failure::bad_request(
                    "Answer the project trust question first.",
                ));
            }
            if open.questions.reply_method().is_some() {
                return Err(Failure::bad_request(
                    "Answer the question about the project's settings first.",
                ));
            }
            if open.running.is_some() {
                return Err(Failure::new(
                    ErrorCode::TurnInFlight,
                    "Wait for the current turn before adding a watch.",
                ));
            }
            let path = request.string("path")?;
            if !bravebot_agent::watch::armable(&path) {
                return Err(Failure::bad_request("Choose a project file."));
            }
            let workspace = Workspace::new(open.project.clone())
                .map_err(|_| Failure::bad_request("Project unavailable."))?;
            if watches.watching(&workspace, &path).is_none() {
                watches.arm(path.clone(), workspace.root().to_path_buf(), bravebot_agent::watch::BY_THE_PERSON, workspace.look(&path, workspace.root()), std::time::Instant::now())
                    .map_err(|_| Failure::bad_request("Cannot watch this file. It must be inside the project, with fewer than eight active watches."))?;
            }
        } else if request.method == "watches.stop" {
            if request.flag("all", false) {
                watches.stop_all();
            } else {
                let number = request
                    .param("number")
                    .as_u64()
                    .ok_or_else(|| Failure::bad_request("A watch number is required."))?;
                watches.stop(number as usize);
            }
        }
        let now = std::time::Instant::now();
        Ok(
            json!({"watches": watches.live().iter().map(|w| json!({"number": w.number(), "path": w.path(),
            "remainingSeconds": w.left(now).as_secs(), "armedBy": w.armed_by(),
            "state": if watches.firing() == Some(w.number()) { "running" } else { "watching" }
        })).collect::<Vec<_>>(), "busy": open.running.is_some()}),
        )
    }

    /// Called by the desktop's clock, never a renderer-supplied generated prompt.
    fn poll_watches(&mut self) {
        self.poll_watches_at(std::time::Instant::now());
    }

    fn poll_watches_at(&mut self, now: std::time::Instant) {
        let handles: Vec<_> = self.open.keys().cloned().collect();
        for handle in handles {
            self.reap(&handle);
            let Some(open) = self.open.get(&handle) else {
                continue;
            };
            if open.running.is_some()
                || open.compacting.is_some()
                || !open.answered_trust
                || open.questions.reply_method().is_some()
            {
                continue;
            }
            if open.watches.lock().map(|w| w.is_empty()).unwrap_or(true) {
                continue;
            }
            // The session's map and added directories are held by a worker for the length of a
            // turn. Where they are held a watch is still looked at, but only where the answer
            // does not need them: a path inside the project. Any other watch is left armed for the
            // next poll and not ended as out of reach for the contention (FSWATCH-7).
            let held = match open.state.try_lock() {
                Ok(state) => Some((state.directories.clone(), state.answers.trust.clone())),
                Err(std::sync::TryLockError::Poisoned(poisoned)) => {
                    let state = poisoned.into_inner();
                    Some((state.directories.clone(), state.answers.trust.clone()))
                }
                Err(std::sync::TryLockError::WouldBlock) => None,
            };
            let settings = crate::settings::layers(Some(&open.project), self.settings.as_deref());
            let Ok(mut workspace) = workspace_with_answers(open, &settings) else {
                if let Ok(mut watches) = open.watches.lock() {
                    for watch in watches.live() {
                        self.emitter.send(Event::new(
                            "watch.ended",
                            &handle,
                            json!({"number": watch.number(), "reason": "project-unavailable"}),
                        ));
                    }
                    watches.stop_all();
                }
                continue;
            };
            if let Some((directories, _)) = &held {
                open_session_directories(&mut workspace, directories);
            }
            let mode = open.permission_mode.clone();
            let due = {
                let Ok(mut watches) = open.watches.lock() else {
                    continue;
                };
                let ended = watches.look_deferring(now, |path, under| match &held {
                    Some((_, trust)) => Some(bravebot_agent::tools::look_at_a_watch(
                        &workspace, &mode, trust, path, under,
                    )),
                    None => match workspace.look(path, under) {
                        bravebot_agent::watch::Looked::OutOfReach => None,
                        inside => Some(inside),
                    },
                });
                for (number, reason) in ended {
                    self.emitter.send(Event::new("watch.ended", &handle, json!({"number": number, "reason": match reason {
                        bravebot_agent::watch::Reaped::Aged => "expired", bravebot_agent::watch::Reaped::OutOfReach => "out-of-reach",
                    }})));
                }
                watches
                    .due(now)
                    .and_then(|w| Some((w.number(), w.path().to_string(), w.change()?)))
            };
            let Some((number, path, change)) = due else {
                continue;
            };
            // A fire starts a turn, which takes the state. Where a worker still holds it the fire
            // waits for the next poll, and the dispatch thread never waits on the worker.
            if held.is_none() {
                continue;
            }
            self.fire_watch(&handle, number, &path, change);
        }
    }

    /// Start the turn a due watch asks for, and end the watch where the turn cannot start.
    fn fire_watch(
        &mut self,
        handle: &str,
        number: usize,
        path: &str,
        change: bravebot_agent::watch::Change,
    ) {
        let prompt = bravebot_agent::watch::fired(number, path, change);
        // Announce the cause before starting a worker, so early events follow it.
        self.emitter.send(Event::new(
            "watch.fired",
            handle,
            json!({"number": number, "path": path}),
        ));
        if let Some(open) = self.open.get(handle)
            && let Ok(mut watches) = open.watches.lock()
        {
            watches.dispatched(number);
        }
        let request = Request::parse(&json!({"id": 0, "method": "turn.send", "params": {"session": handle, "prompt": prompt, "recall": false}}).to_string());
        if let Ok(request) = request
            && let Err(error) = self.start_turn(
                &request,
                Some(bravebot_agent::conversation::Composed::Watch {
                    number,
                    path: path.to_string(),
                }),
                Wrote::Driver,
            )
        {
            if let Some(open) = self.open.get(handle)
                && let Ok(mut watches) = open.watches.lock()
            {
                watches.stop(number);
            }
            self.emitter.send(Event::new(
                "watch.ended",
                handle,
                json!({"number": number, "reason": "failed", "message": error.message}),
            ));
        }
    }

    /// Forget a turn that has already finished.
    ///
    /// The worker owns the end of a turn and does not report back, so the dispatch thread
    /// notices lazily, from a flag the worker sets on its way out. It must not notice by
    /// probing the answer channel: anything sent down that to test whether it is still
    /// connected is a real decision arriving at a real write.
    fn reap(&mut self, handle: &str) {
        if let Some(open) = self.open.get_mut(handle)
            && open.running.as_ref().is_some_and(Running::is_finished)
        {
            open.running = None;
        }
        if let Some(open) = self.open.get_mut(handle)
            && open
                .compacting
                .as_ref()
                .is_some_and(crate::compaction::Compacting::is_finished)
        {
            open.compacting = None;
        }
    }

    // ------------------------------------------------------------ plumbing

    /// A handle for a new session whose id nothing else is using.
    ///
    /// The agent's ids are the second plus the process id, so two sessions begun in the same
    /// second in the same process *are* the same session as far as the store is concerned — the
    /// one saved second would overwrite the first. Resuming cannot reach that and starting
    /// sessions by hand barely can, since both need a turn's worth of time in between. Forking
    /// can: a fork is written down the moment it is asked for, and a fork of a fork is two ids
    /// minted by two clicks.
    ///
    /// A second is the whole resolution of the collision, so waiting one out is the whole fix.
    /// Taken means either a record already on disk or an id another open session is holding —
    /// the second matters because a fork nobody has spoken to yet has an id and no record, and
    /// that is exactly the case this exists for.
    fn begin_unique(&self, project: &std::path::Path) -> Result<Handle, Failure> {
        for attempt in 0..6 {
            if attempt > 0 {
                thread::sleep(std::time::Duration::from_millis(250));
            }
            let handle = Handle::begin(project, crate::FRONT, crate::agent_build());
            if !self.id_taken(project, handle.id()) {
                return Ok(handle);
            }
        }
        Err(Failure::new(
            ErrorCode::Internal,
            "could not find an unused session id for the fork",
        ))
    }

    fn id_taken(&self, project: &std::path::Path, id: &str) -> bool {
        if store::load(project, id).is_some() {
            return true;
        }
        self.open.values().any(|open| {
            open.project == project
                && open
                    .state
                    // A worker holds the lock for the whole of its turn and dispatch is one
                    // thread, so a session mid-turn is skipped rather than waited for. It was
                    // opened before this request, so its id is not the one just minted.
                    .try_lock()
                    .ok()
                    .and_then(|state| state.handle.as_ref().map(|held| held.id() == id))
                    .unwrap_or(false)
        })
    }

    /// The account of every session open now, which holds what that session answered about
    /// plugin hooks. A plugin belongs to the person, not to a session, so a change to one reaches
    /// them all (PLUGIN-9).
    fn accounts(&self) -> Vec<bravebot_agent::chatgpt::AccountSession> {
        self.open
            .values()
            .map(|open| open.account.clone())
            .collect()
    }

    /// A session in `project` with a turn that has not ended, for the adapter's tests of what is
    /// refused beside one.
    #[cfg(test)]
    pub(crate) fn mint_running(&mut self, project: std::path::PathBuf) -> String {
        let (answers, _) = std::sync::mpsc::channel();
        let running = Running {
            cancel: Cancel::new(),
            answers,
            pending: std::sync::Arc::new(std::sync::Mutex::new(None)),
            target: 1,
            finished: std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),
            interjections: None,
            actors: Default::default(),
        };
        let state = State::fresh(TrustStore::new(&project));
        self.mint(Open {
            running: Some(running),
            ..Open::opened(project, state, true, None, false)
        })
    }

    fn mint(&mut self, session: Open) -> String {
        self.next_handle += 1;
        let handle = format!("s{}", self.next_handle);
        self.open.insert(handle.clone(), session);
        handle
    }

    /// Open a session in `project` with `running` as its turn and its view started, for a test
    /// outside this module that needs a turn waiting on a question. Only the host's tests use it,
    /// and the host is built on Unix alone.
    #[cfg(all(test, unix))]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    pub(crate) fn open_running_for_test(&mut self, project: &Path, running: Running) -> String {
        let handle = self.mint(Open {
            running: Some(running),
            ..Open::opened(
                project.to_path_buf(),
                State::fresh(TrustStore::new(project)),
                true,
                None,
                false,
            )
        });
        self.emitter
            .start_view(&handle, true)
            .expect("the view starts");
        handle
    }
}

/// Hold `open` to the permission rules `rules`, to whether they keep reads inside the workspace and
/// to whether they put bypass out of reach.
fn held_to(open: &mut Open, rules: crate::rules::SettingsRules) {
    open.reads_stay_in_workspace = rules.reads_stay_in_workspace;
    open.bypass_unreachable = rules.bypass_unreachable;
    if rules.bypass_bar.is_some() || !open.bypass_unreachable {
        open.bypass_bar.clone_from(&rules.bypass_bar);
    }
    if let Ok(mut state) = open.state.lock() {
        state.answers.rules = rules;
    }
}

/// What `session.attach` and `session.view.resync` answer: the sequence of the snapshot sent
/// before the answer, and how many earlier rows it leaves out.
fn snapshot_answer((sequence, omitted): (u64, u64)) -> Value {
    json!({"version": 1, "sequence": sequence, "omitted": omitted})
}

/// The files a turn is told a person dropped, each one accounted for as far as a string can be.
///
/// The same shape as `files`, and a different promise. A named file is workspace-relative and the
/// agent reads it inside the project; a dropped one may sit anywhere, because the path came from a
/// gesture rather than from anything a model said. That is what carries a bot's briefing, which
/// lives beside this app's own settings and deliberately not inside the checkout the planner may
/// write to.
///
/// DROP-1 puts the justification for that reach at the call site, and this is the second one: the
/// terminal's drop handling is the other. A front end is a separate process, so the gesture is not
/// visible from here and DROP-10 says what its caller owes. What this decides is the half of a
/// drop that leaves a trace on the disk: the path names a file that is there, and names it
/// absolutely, because an operating system reports a drop that way and because `files` beside it
/// is the parameter for a path inside the project.
///
/// A turn naming anything else is refused rather than run without it, for the reason the front end
/// refuses one whose briefing it could not write: a turn that lost the file it was sent with is
/// not a smaller turn, it is one that reports success for work it could not do.
///
/// An entry that is not a string, and a `dropped` that is not a list at all, are left out rather
/// than refused. Those are a front end built against a different version of this protocol, which
/// is the case the leniency exists for.
fn dropped_paths(request: &Request) -> Result<Vec<String>, Failure> {
    dropped_paths_on(&crate::attached::Disk, request)
}

fn dropped_paths_on(
    disk: &impl crate::attached::FileSystem,
    request: &Request,
) -> Result<Vec<String>, Failure> {
    let Some(entries) = request.params.get("dropped").and_then(Value::as_array) else {
        return Ok(Vec::new());
    };
    let mut paths = Vec::new();
    for named in entries.iter().filter_map(Value::as_str) {
        // Before the file system is asked anything: on Windows `is_dir` on a share connects to its host.
        if bravebot_filetype::network_path::is_network_path(named) {
            return Err(Failure::bad_request(format!(
                "{named} is a network path, and dropping one is refused"
            )));
        }
        let path = std::path::Path::new(named);
        if !path.is_absolute() {
            return Err(Failure::bad_request(format!(
                "a dropped file is named by an absolute path, and {named} is not one; \
                 a path inside the project belongs in `files`"
            )));
        }
        if disk.is_dir(path) {
            return Err(Failure::bad_request(format!(
                "{named} is a directory, and dropping one attaches nothing"
            )));
        }
        if !disk.is_file(path) {
            return Err(Failure::bad_request(format!(
                "{named} names no file to drop"
            )));
        }
        paths.push(named.to_string());
    }
    Ok(paths)
}

/// How many characters of a stored or imported title a purge or an import lists, as the terminal's
/// `sessions purge --dry-run` does.
const LONGEST_TITLE: usize = 80;

/// What [`Bridge::in_use`] found in one project's store.
#[derive(Default)]
struct InUse {
    /// Each id an open session holds, and whether a turn is running in it.
    held: Vec<(String, bool)>,
    /// Whether a turn is running in the first session whose lock could not be taken, if any was.
    busy: Option<bool>,
}

/// The `directory` a request names, as named, which has to be a directory.
///
/// Not resolved: a session opened through a link keeps the path it was opened by, and its records
/// are kept under that path.
fn named_directory(request: &Request) -> Result<PathBuf, Failure> {
    let named = request.string("directory")?;
    let path = PathBuf::from(&named);
    if path.is_dir() {
        Ok(path)
    } else {
        Err(Failure::new(
            ErrorCode::NotADirectory,
            format!("{named} is not a directory"),
        ))
    }
}

/// The `directory` a request names, resolved, which has to be a directory.
fn existing_directory(request: &Request) -> Result<PathBuf, Failure> {
    let named = request.string("directory")?;
    std::fs::canonicalize(&named)
        .ok()
        .filter(|resolved| resolved.is_dir())
        .ok_or_else(|| {
            Failure::new(
                ErrorCode::NotADirectory,
                format!("{named} is not a directory"),
            )
        })
}

/// One entry that is not a string refuses the whole list, so a request never acts on part of it.
fn strings(request: &Request, name: &str) -> Result<Vec<String>, Failure> {
    request
        .param(name)
        .as_array()
        .and_then(|entries| {
            entries
                .iter()
                .map(|entry| entry.as_str().map(str::to_string))
                .collect()
        })
        .ok_or_else(|| Failure::bad_request(format!("`{name}` must be a list of strings")))
}

/// The turns addressed to one definition for that turn alone, newest first, in one project or in
/// every project with a store ([SESSION-39](../../../docs/specs/sessions.md#SESSION-39)).
///
/// Each carries the rows of its exchange as `session.open` sends them, so a reply is the text that
/// path already gives a window for display.
fn addressed_sessions(request: &Request) -> Result<Value, Failure> {
    let definition = wire::definition(request.params.get("definition"))?
        .ok_or_else(|| Failure::bad_request("`definition` names the definition to look for"))?;
    let projects = match request.optional_string("directory") {
        Some(directory) => vec![PathBuf::from(directory)],
        None => store::projects(),
    };
    let mut found: Vec<(PathBuf, bravebot_session::sessions::AddressedForOneTurn)> = projects
        .into_iter()
        .flat_map(|project| {
            bravebot_session::sessions::addressed_for_one_turn(&project, &definition)
                .into_iter()
                .map(move |found| (project.clone(), found))
        })
        .collect();
    found.sort_by_key(|(_, found)| std::cmp::Reverse(found.at));

    let mut recounted: HashMap<(PathBuf, String), Vec<bravebot_agent::conversation::Said>> =
        HashMap::new();
    let exchanges: Vec<Value> = found
        .into_iter()
        .filter_map(|(project, found)| {
            let key = (project, found.id.clone());
            if !recounted.contains_key(&key) {
                let record = store::load(&key.0, &key.1)?;
                let said = bravebot_agent::Conversation::restored(record.conversation).recounted();
                recounted.insert(key.clone(), said);
            }
            Some(json!({
                "id": found.id,
                "title": found.title,
                "directory": found.directory,
                "prompt": found.prompt,
                "at": found.at,
                "said": wire::exchange(&recounted[&key], found.prompt),
            }))
        })
        .collect();
    Ok(json!({ "exchanges": exchanges }))
}

/// What the recorded sessions spent, for every project or the one `directory` names, and for the
/// last `days` days or all of them, as `bravebot stats` totals it
/// ([CLI-37](../../../docs/specs/cli.md#CLI-37)).
///
/// Reads the records and writes nothing, so it needs no open session and answers the same under
/// incognito. The model rows are the ones
/// [`bravebot_session::stats::Totals::by_shown_model_and_service`] gives, already cleaned, with
/// `null` for the row whose records name no model and for the row whose records name no service.
/// The service is the record's fixed word for the backend, so no row carries a word the service
/// wrote. The hit rate, the service's shown word and the note on the sessions without cache figures
/// are the terminal's own wording of them, in the `en-US` catalog `bravebot-rpc` chose
/// ([LOCALE-7](../../../docs/specs/localization.md#LOCALE-7)), so the window lays them out and
/// words none of them itself.
fn session_stats(request: &Request) -> Result<Value, Failure> {
    use bravebot_session::stats::{Scope, Spent};
    let directory = match request.param("directory") {
        Value::Null => None,
        _ => Some(existing_directory(request)?),
    };
    // Bounded as `bravebot stats --days` bounds it.
    let (days, since) = match request.param("days") {
        Value::Null => (None, None),
        days => {
            let (days, since) = days
                .as_u64()
                .and_then(|days| Some((days, bravebot_session::stats::since_days_ago(days)?)))
                .ok_or_else(|| {
                    Failure::bad_request("`days` must be a whole number of days from 1")
                })?;
            (Some(days), Some(since))
        }
    };
    let totals = bravebot_session::stats::totals(Scope {
        project: directory.as_deref(),
        since,
    });

    let figures = |spent: &Spent| {
        json!({
            "sessions": spent.sessions,
            "turns": spent.turns,
            "tokens": spent.tokens,
            "read": spent.split.read,
            "written": spent.split.written,
            "unsplit": spent.unsplit(),
            "cacheRead": spent.split.cache.read_tokens,
            "cacheWritten": spent.split.cache.written_tokens,
            "hitRatePermille": spent.hit_rate_permille(),
            "hitRate": spent.shown_hit_rate(),
        })
    };
    let models: Vec<Value> = totals
        .by_shown_model_and_service()
        .iter()
        .map(|((model, service), spent)| {
            let mut row = figures(spent);
            row["model"] = json!(model);
            row["service"] = json!(service.map(bravebot_agent::BackendKind::as_str));
            row["serviceWord"] = json!(bravebot_session::stats::service_word(*service));
            row
        })
        .collect();
    Ok(json!({
        // Cleaned as the terminal's scope sentence cleans it, in case the name holds an escape.
        "directory": directory.map(|directory| {
            bravebot_session::search::clean(&directory.display().to_string(), usize::MAX)
        }),
        "days": days,
        "total": figures(&totals.all),
        "models": models,
        "unreadable": totals.unreadable,
        // The sessions the hit rate leaves out, as the command's note on stderr counts them.
        "withoutCache": {
            "sessions": totals.all.without_cache(),
            "silent": totals.all.silent_without_cache(),
            "older": totals.all.older_without_cache,
            "note": totals.all.without_cache_note(),
        },
        "cacheMisses": {
            "unstated": totals.all.split.cache_misses.unstated,
            "statedZero": totals.all.split.cache_misses.stated_zero,
            "causeNotDetermined": totals.all.split.cache_misses.cause_not_determined,
            "misses": totals.all.split.cache_misses.misses(),
            "uncachedTokens": totals.all.split.cache_misses.uncached_tokens(),
            "unexplainedMisses": totals.all.split.cache_misses.unexplained_misses(),
            "unexplainedUncachedTokens": totals.all.split.cache_misses.unexplained_uncached_tokens(),
            "note": totals.all.unexplained_note(),
        },
        // What the services said the requests cost, null where no record holds one. Display only
        // (SESSION-43): the figures above are tokens and this is never added to them.
        "reportedCost": totals.all.reported_cost_note(),
    }))
}

/// List Claude Code's sessions for a project, or copy the ones named (SESSION-32).
///
/// The names are matched exactly, never as the beginning of one, since a window sends back a name
/// it was given. Every name has to be one listed now before anything is copied.
fn import_sessions(request: &Request) -> Result<Value, Failure> {
    use bravebot_session::import::{self, Copied, Failed};
    let directory = existing_directory(request)?;
    let claude_dir = bravebot_config::import::Places::from_env()
        .claude_code
        .and_then(|settings| settings.parent().map(Path::to_path_buf))
        .ok_or_else(|| {
            Failure::new(
                ErrorCode::NoHome,
                "there is no home directory to read Claude Code's sessions from",
            )
        })?;
    let found = import::claude_code(&claude_dir, &directory);

    if request.param("ids").is_null() {
        let listed: Vec<Value> = found
            .iter()
            .map(|one| {
                json!({
                    "sourceId": one.source_id,
                    "id": one.id,
                    "title": bravebot_session::search::clean(&one.title, LONGEST_TITLE),
                    "updated": one.updated,
                    "imported": one.imported,
                })
            })
            .collect();
        return Ok(json!({ "found": listed }));
    }

    let chosen = strings(request, "ids")?
        .iter()
        .map(|name| {
            found
                .iter()
                .find(|one| one.source_id == *name)
                .ok_or_else(|| {
                    Failure::bad_request(format!(
                        "no Claude Code session `{name}` for {}",
                        directory.display()
                    ))
                })
        })
        .collect::<Result<Vec<_>, _>>()?;
    let mut copied = Vec::new();
    let mut already = Vec::new();
    let mut failed = Vec::new();
    for one in chosen {
        match import::copy(&directory, one) {
            Ok(Copied::Written) => copied.push(one.id.as_str()),
            Ok(Copied::Already) => already.push(one.id.as_str()),
            Err(Failed::NoStateDirectory) => {
                return Err(Failure::new(
                    ErrorCode::NoHome,
                    "there is no state directory to copy sessions into",
                ));
            }
            Err(Failed::Write(error)) => failed.push(json!({
                "sourceId": one.source_id,
                "message": error.to_string(),
            })),
        }
    }
    Ok(json!({ "copied": copied, "already": already, "failed": failed }))
}

/// The workspace one turn runs on, under the caps the settings in force put a search under.
///
/// SEARCH-9 has the caps handed to the workspace by whoever read the settings, because a
/// workspace that read them itself would answer differently on a machine whose owner had
/// configured them. That makes this the whole of the clause for this front end: a cap named in a
/// settings file reaches a search here or nowhere. A cap nobody named is `None`, which leaves the
/// built-in one standing.
///
/// Whether the file tools are held to the project (PERM-16) is not read from `settings`. It is
/// what the session read with its permission rules when it opened (PERM-12), and the caller
/// passes it as `reads_stay_in_workspace`.
///
/// A function of its own rather than three lines at the call site, so a test can build the
/// workspace a turn is given without a backend to run one against.
pub fn turn_workspace(
    project: PathBuf,
    settings: &Settings,
    reads_stay_in_workspace: bool,
) -> Result<Workspace, WorkspaceError> {
    let caps = settings.search();
    Ok(Workspace::new(project)?
        .with_search_caps(caps.files, caps.time)
        .with_reads_kept_inside(reads_stay_in_workspace)
        .with_references(settings.references(), settings.references_unread())
        .with_shared_skills(
            settings.shared_skill_setting(),
            bravebot_agent::home::directory().as_deref(),
        )
        .with_named_settings_file(settings.named_settings_file()))
}

/// The `paths` a checkout method names, empty where it names none, which is every file.
fn checkout_paths(request: &Request) -> Result<Vec<String>, Failure> {
    match request.params.get("paths") {
        None | Some(Value::Null) => Ok(Vec::new()),
        Some(given) => given
            .as_array()
            .and_then(|paths| {
                paths
                    .iter()
                    .map(|path| path.as_str().map(str::to_string))
                    .collect::<Option<Vec<_>>>()
            })
            .ok_or_else(|| Failure::bad_request("`paths` must be a list of strings")),
    }
}

/// The open session for `handle`, which is ready to take a turn or a manifest run now.
///
/// Takes the map and not the bridge, so a handler goes on reading the bridge's other fields and
/// taking the session mutably afterwards. `no_such_session` comes before any readiness refusal.
fn ready_session<'a>(open: &'a HashMap<String, Open>, handle: &str) -> Result<&'a Open, Failure> {
    let session = open.get(handle).ok_or_else(Failure::no_such_session)?;
    session.ready_for_work()?;
    Ok(session)
}

/// The model a request asks `session` to run on and the configuration it runs under, as
/// [`crate::models::chosen`] answers for the session's recorded model and project.
fn chosen_for_session(
    requested_model: Option<String>,
    session: &Open,
    selected: Option<&Path>,
) -> Result<(Option<String>, Config), Failure> {
    crate::models::chosen(
        requested_model,
        session.model.as_deref(),
        &session.project,
        selected,
    )
}

/// The workspace a turn in this session reads through, as the session stands now.
///
/// A workspace is built per turn and opens the project only, so the directories a resumed session
/// had open are opened again here. The rules about them came back with the trust map, and a rule
/// about a directory nothing can open refuses every path under it for escaping the workspace, with
/// nothing on screen to say why. One that has since moved or been deleted cannot be reopened and
/// is left closed: the refusal it causes is the one that was already happening, and this protocol
/// has no way to say so outside a turn.
///
/// The session's own directory outside the project, made as the session opened, is set by the
/// code that holds it, so a turn cannot widen its own reach (TRUST-14).
fn session_workspace(open: &Open, settings: &Settings) -> Result<Workspace, Failure> {
    workspace_of(open, settings, |state| state.lock().ok())
}

/// The definitions a message from this session may be addressed to, as rows for the `@` list: the
/// set `/agent` accepts, resolved under the session's trust and permission rules.
///
/// While a turn holds the session's state the set is the one the last list was drawn from, since
/// the trust map it resolves under is the turn's. Only names and descriptions are carried.
///
/// A definition whose name is not a slug is left out. The desktop is the only client that asks the
/// bridge for these rows, and its pick reaches a turn as `address`, which takes only a slug
/// ([`crate::wire::address`]), so a row it could not send is not offered.
fn offered_definitions(open: &Open, settings: Option<&Path>) -> Vec<bravebot_mentions::Entry> {
    let Ok(state) = open.state.try_lock() else {
        return open
            .offered_definitions
            .lock()
            .map(|held| held.clone())
            .unwrap_or_default();
    };
    let layered = crate::settings::layers(Some(&open.project), settings);
    let Ok(resolved) = resolved_definitions(open, &layered, &state) else {
        return Vec::new();
    };
    drop(state);
    let rows: Vec<bravebot_mentions::Entry> = resolved
        .iter()
        .filter(|definition| definition.startable_by_person())
        .filter(|definition| bravebot_agent::memory::is_a_slug(definition.name()))
        .map(|definition| {
            bravebot_mentions::definition_entry(definition.name(), definition.description())
        })
        .collect();
    if let Ok(mut held) = open.offered_definitions.lock() {
        held.clone_from(&rows);
    }
    rows
}

/// The definitions a message from this session may be addressed to, resolved under the session's
/// trust and permission rules. `state` is the session's, which the caller holds, so no lock is
/// taken here.
fn resolved_definitions(
    open: &Open,
    settings: &Settings,
    state: &State,
) -> Result<Definitions, Failure> {
    let workspace = workspace_of(open, settings, |_| None)?;
    Ok(bravebot_agent::agents::resolved(
        &workspace,
        bravebot_agent::home::directory().as_deref(),
        state.answers.trust.clone(),
        state.answers.rules.permissions.clone(),
        &mut bravebot_session::audit::Trail::default(),
    ))
}

/// Refuse `name` where it is not among the definitions a turn in `open` would resolve now. A
/// definition whose model cannot be used is not refused here: the turn refuses it, so the person may
/// fix the file first (ADDRESS-11).
fn refuse_unresolved(
    open: &Open,
    settings: &Settings,
    config: &Config,
    name: &str,
) -> Result<(), Failure> {
    let state = open
        .state
        .lock()
        .map_err(|_| Failure::new(ErrorCode::Internal, "session state is poisoned"))?;
    let definitions = resolved_definitions(open, settings, &state)?;
    match crate::standing::named_for_window(config, &definitions, name) {
        Err(Unusable::Missing(why)) => Err(Failure::bad_request(why)),
        Ok(_) | Err(Unusable::Refused(_)) => Ok(()),
    }
}

/// Settle `standing` for `open` from the name a person picked, else the name its record carries,
/// else the person's `agent` setting (ADDRESS-13), unless a turn has settled it already, and answer
/// with what to tell the person. The set is resolved only where there is a name to match. A
/// definition whose model cannot be used refuses the turn (ADDRESS-11), and so does a picked name
/// that matches nothing.
///
/// The setting is not applied to a bot's chat. The first turn there can be a loop's tick, which
/// names no definition, and the chat is the bot's whatever the setting says (MEMORY-10).
fn settle_standing(
    standing: &mut StandingDefinition,
    open: &Open,
    settings: &Settings,
    config: &Config,
) -> Result<Option<Value>, Failure> {
    if standing.settled != Settlement::NotYet {
        return Ok(None);
    }
    let mut configured = settings.agent();
    let named = standing.picked.is_some() || standing.recorded.is_some() || configured.is_some();
    let definitions = if named {
        let state = open
            .state
            .lock()
            .map_err(|_| Failure::new(ErrorCode::Internal, "session state is poisoned"))?;
        let id = state.handle.as_ref().map(|handle| handle.id());
        configured = configured.filter(|_| !crate::bots::is_a_bots_chat(&open.project, id));
        resolved_definitions(open, settings, &state)?
    } else {
        Definitions::default()
    };
    standing.settle(configured, |name| {
        crate::standing::named_for_window(config, &definitions, name)
    })
}

/// `session_workspace` for a request answered while a turn may be running, which never waits for
/// the session's state. The worker holds it for the length of a turn, dispatch is one thread, and
/// a request that waited would stop the bridge reading the `confirm.reply` or `turn.cancel` the
/// turn is blocked on. A turn holding it leaves out the directories the session added and its
/// scratch directory, the same fallback a poisoned lock gets.
fn session_workspace_unless_running(
    open: &Open,
    settings: &Settings,
) -> Result<Workspace, Failure> {
    workspace_of(open, settings, |state| state.try_lock().ok())
}

fn workspace_of(
    open: &Open,
    settings: &Settings,
    take: impl for<'a> FnOnce(&'a Mutex<State>) -> Option<MutexGuard<'a, State>>,
) -> Result<Workspace, Failure> {
    let mut workspace = workspace_with_answers(open, settings)
        .map_err(|error| Failure::new(ErrorCode::Internal, error.to_string()))?;
    let (directories, scratch) = take(&open.state)
        .map(|s| (s.directories.clone(), s.scratch.directory()))
        .unwrap_or((Vec::new(), None));
    workspace.open_scratch(scratch);
    open_session_directories(&mut workspace, &directories);
    Ok(workspace)
}

/// [`turn_workspace`] for an open session, holding what was answered in it about the shared skill
/// directories. A request that discovers skills for an open session builds its workspace here
/// (INSTR-18).
fn workspace_with_answers(open: &Open, settings: &Settings) -> Result<Workspace, WorkspaceError> {
    let mut workspace =
        turn_workspace(open.project.clone(), settings, open.reads_stay_in_workspace)?;
    hold_shared_skills_answers(&mut workspace, &open.shared_skills_answers);
    Ok(workspace)
}

/// Put what was answered in this session about the shared skill directories into `workspace`,
/// writing nothing (INSTR-18).
fn hold_shared_skills_answers(workspace: &mut Workspace, answers: &[(&'static str, bool)]) {
    for (directory, read) in answers {
        bravebot_agent::opening::answer_shared_skills(workspace, directory, *read, None);
    }
}

/// Reopen the directories a session added, in `workspace` and in the set the sandbox may write,
/// each as the directory it was when the session opened it (SANDBOX-18). One whose name leads
/// elsewhere now, or that can no longer be opened, is left out of both, so a directory nothing
/// opened is never counted as one a stage may write.
fn open_session_directories(
    workspace: &mut Workspace,
    directories: &[bravebot_agent::ScratchDirectory],
) {
    for directory in directories {
        if workspace
            .reopen_directory(
                &directory.path().display().to_string(),
                directory.identity(),
            )
            .is_ok()
        {
            bravebot_config::add_writable_directory(directory.path().to_path_buf());
        }
    }
}

/// Open each of `folders`, directories the settings files named that nobody is asked about, in the
/// session `open`. One that cannot be opened is said among the ones not opened, with why. Returns
/// whether any was opened.
fn open_unasked(
    open: &mut Open,
    settings: &Settings,
    folders: impl IntoIterator<Item = crate::project_questions::Named>,
) -> bool {
    let mut opened_any = false;
    for folder in folders {
        match open_named_folder(open, settings, &folder) {
            Ok(_) => opened_any = true,
            Err(problem) => open.refused_folders.push(problem),
        }
    }
    if let Ok(state) = open.state.lock() {
        open.folders.clone_from(&state.directory_paths());
    }
    opened_any
}

/// Open a directory the settings files named, which the person (or the mode) said yes to, in the
/// session `open`, on the terms `/add-dir` opens one (TRUST-9). The names that reached it are no
/// longer reported as not opened. A directory that cannot be opened now, one deleted since it was
/// asked about, is refused with why.
fn open_named_folder(
    open: &Open,
    settings: &Settings,
    folder: &crate::project_questions::Named,
) -> Result<PathBuf, crate::project_questions::Refused> {
    let refused = |problem: String| crate::project_questions::Refused {
        name: folder.directory.clone(),
        problem,
    };
    let mut workspace =
        workspace_of(open, settings, |state| state.lock().ok()).map_err(|f| refused(f.message))?;
    let mut state = open
        .state
        .lock()
        .map_err(|_| refused("session state is poisoned".to_string()))?;
    let added = folders::open_asked_about(&mut workspace, &mut state, Path::new(&folder.directory))
        .map_err(|problem| refused(problem.to_string()))?;
    state
        .answers
        .rules
        .directories
        .retain(|name| !folder.names.contains(name));
    Ok(added)
}

/// Where a fork's history ends.
enum Take {
    /// In front of the `ordinal`-th prompt, which reads `text`.
    Before { ordinal: usize, text: String },
    /// Where the source's does, with `directories` the only folders opened beside `directory`,
    /// which must be the source's project.
    Whole {
        directory: String,
        directories: Vec<String>,
    },
}

/// Refuse a directory that is not `project` itself, however either is spelled.
fn same_directory(named: &str, project: &Path) -> Result<(), Failure> {
    // Before the file system is asked anything: on Windows asking about a share connects to its host.
    if bravebot_filetype::network_path::is_network_path(named) {
        return Err(Failure::bad_request(format!(
            "{named} is a network path, and forking a session into one is refused"
        )));
    }
    let found = std::fs::canonicalize(named)
        .ok()
        .filter(|found| found.is_dir())
        .ok_or_else(|| {
            Failure::new(
                ErrorCode::NotADirectory,
                format!("{named} is not a directory"),
            )
        })?;
    if std::fs::canonicalize(project).ok() != Some(found) {
        return Err(Failure::bad_request(format!(
            "{named} is not the directory of the session being forked"
        )));
    }
    Ok(())
}

/// `workspace`, the one a turn is about to run in, given the checkouts the session keeps, or
/// the session's record of them begun from it (CHECKOUT-16).
fn with_session_checkouts(open: &Open, workspace: Workspace) -> Workspace {
    let Ok(mut state) = open.state.lock() else {
        return workspace;
    };
    match &state.kept {
        Some(kept) => workspace.with_kept_between_turns(kept),
        None => {
            state.kept = Some(workspace.kept_between_turns());
            workspace
        }
    }
}

/// As a session is opened again, place the checkouts its record lists as the terminal does, so the
/// ones that cannot be placed stay in the record and the rest are the session's (CHECKOUT-16).
fn take_back_checkouts(open: &Open, record: &Record, settings: &Settings) {
    let Ok(workspace) = session_workspace(open, settings) else {
        return;
    };
    if let Ok(mut state) = open.state.lock() {
        if let Some(handle) = state.handle.as_mut() {
            record.restore_checkouts(&workspace, handle);
        }
        workspace.restore_touched(&record.touched);
        state.kept = Some(workspace.kept_between_turns());
        // The placed checkouts are open loops of the session's too, part of the set the resume
        // took as the last turn's (OPEN-3, OPEN-6).
        let loops = crate::open_loops::of(&state, &workspace, goal_stalled(open));
        state.open_loops.ended_with(loops);
    }
}

/// Whether the chat `open` has a goal that stopped sending the work back and is still set, which
/// is an open loop (OPEN-1). Read before the state is locked, which a turn holds for its length.
fn goal_stalled(open: &Open) -> bool {
    open.goal.lock().is_ok_and(|slot| slot.stalled())
}

/// The line a turn ends with where the open loops changed since the last turn ended, or `None`
/// where they are the same, so a loop the person left open is not said every turn (OPEN-3).
fn say_open_loops(state: &mut State, workspace: &Workspace, stopped_goal: bool) -> Option<String> {
    let loops = crate::open_loops::of(state, workspace, stopped_goal);
    let line = loops.to_the_person();
    state.open_loops.ended_with(loops).then_some(line)
}

/// The open loops the session `open` resumed with, worked out again from its record and from disk
/// (OPEN-6). `None` where the session's workspace cannot be made.
fn resumed_loops(
    open: &Open,
    directory: &Path,
    settings: Option<&Path>,
) -> Option<bravebot_agent::open_loops::Loops> {
    let settings = crate::settings::layers(Some(directory), settings);
    let workspace = with_session_checkouts(open, session_workspace(open, &settings).ok()?);
    let stopped_goal = goal_stalled(open);
    let state = open.state.lock().ok()?;
    Some(crate::open_loops::of(&state, &workspace, stopped_goal))
}

/// As a session is forked, place the names the parent's file tools reached as the child's, so the
/// nested instructions and path-scoped rules the copied conversation was written under are in force
/// from its first turn (SESSION-18, INSTR-14, INSTR-16). The checkouts are not carried
/// (CHECKOUT-16): the child's workspace begins its own and takes the names only.
fn take_back_touched(
    open: &Open,
    touched: &bravebot_agent::workspace::TouchedRecord,
    settings: &Settings,
) {
    let Ok(workspace) = session_workspace(open, settings) else {
        return;
    };
    if let Ok(mut state) = open.state.lock() {
        workspace.restore_touched(touched);
        state.kept = Some(workspace.kept_between_turns());
    }
}

/// The effort level a turn or plan run in this window asks for: the one recorded with `/effort` or
/// this window's picker, ranked against `settings` as BACKEND-43 ranks them.
pub(crate) fn recorded_effort(
    project: Option<&std::path::Path>,
    settings: &Settings,
) -> Option<bravebot_session::store::Effort> {
    bravebot_session::store::effort_for_project(
        project.and_then(bravebot_session::store::load_project_effort),
        bravebot_session::store::load_effort(),
        settings,
    )
}

/// What a turn or a plan run reads from the settings layers when it starts, so a setting a turn
/// takes is added here once and reaches both.
struct RunSettings {
    /// What the settings say a commit message and a pull request the run writes may carry
    /// (BACKEND-30).
    attribution: bravebot_config::Attribution,
    /// The level the terminal's `/effort` and this window's picker record, ranked against the
    /// settings layers as BACKEND-43 ranks them.
    effort: Option<bravebot_session::store::Effort>,
    /// What the settings say a command's output may spend of the conversation, where they said
    /// anything (RUN-21).
    output_cap: Option<usize>,
    deadlines: bravebot_agent::exec::Deadlines,
    /// The mode the window chose, or the one the settings give where it has chosen none.
    sandbox: SandboxMode,
    /// Each MCP server the settings request, with the file that requested it (SERVERS-2). Used by
    /// the first turn or run, which is the one that starts them.
    mcp_requested: Vec<(PathBuf, String)>,
}

impl RunSettings {
    fn read(
        project: Option<&std::path::Path>,
        settings: &Settings,
        chosen_sandbox: Option<SandboxMode>,
    ) -> Self {
        Self {
            attribution: settings.attribution().clone(),
            effort: recorded_effort(project, settings),
            output_cap: settings.run_output_cap(),
            deadlines: bravebot_agent::exec::Deadlines::from_settings(settings),
            sandbox: bravebot_config::sandbox::for_a_window_choosing(
                chosen_sandbox,
                settings,
                &bravebot_config::Managed::load(),
            ),
            mcp_requested: bravebot_agent::servers::requested_by(settings),
        }
    }
}

/// Everything a worker needs to run one turn.
///
/// A struct rather than a dozen arguments, because the list was the kind that grows one
/// parameter at a time until nobody can read the call.
struct Work {
    emitter: Emitter,
    session: String,
    project: PathBuf,
    state: Arc<Mutex<State>>,
    /// The session's report store, which the turn writes into as it runs (CMD-8).
    reports: crate::reports::Shared,
    config: Config,
    /// What the settings say a commit message and a pull request this turn writes may carry.
    attribution: bravebot_config::Attribution,
    /// How hard the model is asked to think: the recorded level and the settings layers, ranked as
    /// BACKEND-43 ranks them. `None` asks for the service's own default.
    effort: Option<bravebot_session::store::Effort>,
    /// The named option set of the model that the window picked through `session.variant`
    /// (BACKEND-66). `None` asks with the model's options alone.
    variant: Option<String>,
    /// What the settings say a command's output may spend of this turn's conversation, where they
    /// said anything (RUN-21). Read where the attribution was and carried the same way.
    output_cap: Option<usize>,
    /// What the settings say one `download_url` call this turn makes may write to a file, where they
    /// said anything (DOWNLOAD-4). Read where the cap above was and carried the same way.
    download_cap: Option<usize>,
    /// How long a command this turn runs may take, and the most one call may ask for (RUN-23). Read
    /// where the cap was and carried the same way.
    deadlines: bravebot_agent::exec::Deadlines,
    /// The session's, settled when it opened.
    auto_vetting: bool,
    /// The front end the person is using, so the planner is told (INSTR-9).
    front_end: bravebot_agent::FrontEnd,
    /// How far the programs this turn runs may reach, from the settings and the managed file.
    sandbox: bravebot_sandbox::SandboxMode,
    /// The session's own handle, so a change made while the turn runs reaches it.
    permission_mode: LiveMode,
    /// Each MCP server the settings request, with the file that requested it.
    mcp_requested: Vec<(PathBuf, String)>,
    watches: Arc<Mutex<bravebot_agent::watch::Watches>>,
    /// The chat's goal slot, where the turn records its work and whether the check is due.
    goal: Arc<Mutex<crate::goal::GoalSlot>>,
    /// The condition of the goal in force when the turn started, which the planner is told of
    /// (GOAL-14). `None` where no goal is set or it is paused.
    working_towards: Option<String>,
    /// The session's loops, whose next tick is armed from this turn's end (LOOP-5).
    loops: Arc<Mutex<bravebot_agent::repeat::Loops>>,
    /// Which tick of a loop this turn is, where it is one (LOOP-10).
    tick: Option<bravebot_agent::turn::Tick>,
    /// What takes the next look at this turn's line once it ends ([`later_look_of`]). Where the
    /// turn arranges it, a wait it asks for starts a loop over its line (LOOP-14).
    later_look: bravebot_agent::turn::LaterLook,
    model: Option<String>,
    /// The definition this turn is addressed to, where it is a turn in a bot's conversation
    /// (MEMORY-10).
    addressing: Option<String>,
    /// Whether [`Work::addressing`] is the definition the session stands under and not one named
    /// for this turn alone.
    addressing_standing: bool,
    workspace: Workspace,
    prompt: String,
    /// What this prompt was composed for, where nobody typed it.
    composed: Option<bravebot_agent::conversation::Composed>,
    files: Vec<String>,
    dropped: Vec<String>,
    /// Pictures and PDFs a person dropped, each with the type its extension names.
    attachments: Vec<(String, &'static str)>,
    /// Pictures a person pasted.
    images: Vec<bravebot_agent::turn::PastedImage>,
    /// Whether this prompt joins the shared recall history, and may name the session.
    recall: bool,
    turn: usize,
    cancel: Cancel,
    pending: crate::turn::Pending,
    answerers: Answerers,
    answers: mpsc::Receiver<crate::turn::Reply>,
    finished: Arc<std::sync::atomic::AtomicBool>,
    interjections: crate::running::Interjections,
    actors: crate::turn::ActorNotes,
    /// Where the turn publishes its exchange and file authority for a `/btw` asked beside it.
    published: crate::turn::Published,
    /// Told when the person approves for this turn a grant no ceiling holds.
    scope_watch: Option<crate::widening::ScopeWatch>,
    /// Asked whether a connection that is not a device can answer a question devices are not
    /// offered.
    locally: Option<crate::device_view::Locally>,
}

/// Where the prompt a turn carried landed among the things the user said.
///
/// The coordinate `session.fork` cuts on, answered by the side that assigns it. A window cannot
/// count it: a turn nudged for spending its tool budget adds a user message of its own, and no
/// event tells a window about one. A window counting its own bubbles is short by one for each,
/// and `session.fork` checks the text against the ordinal and refuses rather than cutting in the
/// wrong place.
///
/// The last message carrying this text, because that is the one this turn has just added.
fn prompt_ordinal(conversation: &bravebot_agent::Conversation, prompt: &str) -> Option<usize> {
    crate::fork::prompts(&conversation.recounted())
        .iter()
        .rposition(|said| *said == prompt)
}

/// The points `state` can rewind to, newest first, as a window offers them.
///
/// `prompt` is the ordinal `session.fork` uses, found after the prompts the point's snapshot
/// already held, so a prompt asked twice anchors on the turn that asked it. `null` where the
/// conversation no longer holds it.
pub(crate) fn rewind_json(state: &State, project: &Path) -> Vec<Value> {
    let recounted = state.conversation.recounted();
    let prompts = crate::fork::prompts(&recounted);
    state
        .rewind
        .points()
        .iter()
        .rev()
        .enumerate()
        .map(|(back, point)| {
            let before =
                bravebot_agent::Conversation::restored(point.snapshot.conversation.clone())
                    .recounted();
            let before = crate::fork::prompts(&before).len();
            let ordinal = prompts
                .iter()
                .skip(before)
                .position(|said| *said == point.prompt)
                .map(|at| at + before);
            json!({
                "steps": back + 1,
                "turn": point.snapshot.turns + 1,
                "prompt": ordinal,
                "text": point.prompt,
                "paths": point
                    .backups
                    .iter()
                    .map(|backup| shown_path(&backup.path, project))
                    .collect::<Vec<_>>(),
                "gaps": point.coverage.gaps(),
            })
        })
        .collect()
}

/// A path as a person reads it: under the project where it is, whole where it is not.
///
/// Backups are named under the workspace root, which is the project with its links resolved.
fn shown_path(path: &Path, project: &Path) -> String {
    let resolved = std::fs::canonicalize(project).unwrap_or_else(|_| project.to_path_buf());
    path.strip_prefix(&resolved)
        .or_else(|_| path.strip_prefix(project))
        .unwrap_or(path)
        .display()
        .to_string()
}

/// What takes the next look at a turn's line once it ends, which decides what the turn is told
/// about a later look (SCHED-6). The rule is [`bravebot_agent::turn::LaterLook::for_line`]; this
/// reads the chat's own goal slot and watches for it, never the line.
///
/// The bridge sends a line the person typed and recalled again after a wait the turn asks for, by
/// starting a loop over it (LOOP-14), and keeps loops of its own beside the goal and the watches.
/// Every line the bridge wrote, such as a goal's carry-on or a watch's firing, is not the
/// person's. A watch slot that cannot be read counts as live, so a wait is not kept beside a
/// watch nobody can see.
fn later_look_of(
    typed_by_the_person: bool,
    sent_again_after_a_wait: bool,
    loop_live: bool,
    goal: &Mutex<crate::goal::GoalSlot>,
    watches: &Mutex<bravebot_agent::watch::Watches>,
) -> bravebot_agent::turn::LaterLook {
    use bravebot_agent::turn::{AboutTheLine, GoalHeld, LaterLook};
    let held = goal.lock().ok().map_or(GoalHeld::None, |slot| slot.held());
    LaterLook::for_line(AboutTheLine {
        the_persons: typed_by_the_person,
        sent_again_after_a_wait,
        loop_live,
        goal: held,
        watch_live: watches.lock().map_or(true, |live| !live.is_empty()),
    })
}

/// Run one turn to its end, whatever that end is.
///
/// The worker owns the whole of it: the call, writing the record afterwards, and saying
/// what happened. A turn that fails is still part of the conversation and is still
/// written down — the next question is usually about it.
fn work(work: Work) {
    let Work {
        emitter,
        session,
        project,
        state,
        reports,
        mut config,
        attribution,
        effort,
        variant,
        output_cap,
        download_cap,
        deadlines,
        auto_vetting,
        front_end,
        sandbox,
        permission_mode,
        mcp_requested,
        watches,
        goal,
        working_towards,
        loops,
        tick,
        later_look,
        model,
        addressing,
        addressing_standing,
        workspace,
        prompt,
        composed,
        files,
        dropped,
        attachments,
        images,
        recall,
        turn,
        cancel,
        pending,
        answerers,
        answers,
        finished,
        interjections,
        actors,
        published,
        scope_watch,
        locally,
    } = work;
    // The model that answers is the one this turn names, and the configuration was built without
    // asking which. Taken here, on the worker, because the roster may be a request away.
    crate::models::adopt_window(&mut config, model.as_deref());
    // Named by the backend the agent selects for the session's model, so it cannot name another.
    let service = bravebot_agent::backend::Backend::select(
        &config,
        &bravebot_net::Egress::new(),
        model.as_deref().unwrap_or(&config.default_model),
    )
    .service_name()
    .to_string();

    // Held for the length of the turn. Nothing else contends for it: a session with a
    // turn in flight refuses another one.
    let Ok(mut state) = state.lock() else {
        finished.store(true, std::sync::atomic::Ordering::Release);
        return;
    };

    let history =
        bravebot_session::store::Entry::sent(&prompt, Some(project.display().to_string()));
    crate::reports::hold(&reports).turn_started(turn, config.context_budget);
    let mut reporter = BridgeReporter::new(emitter.clone(), &session)
        .sharing(Arc::clone(&state.roster))
        .holding(Arc::clone(&reports))
        .publishing(published.exchange_slot())
        .watching_mode(permission_mode.clone());
    // A guessed budget (DEFAULT_CONTEXT_BUDGET, not set by hand or advertised by the model) is not
    // a window to measure usage against, so no usage update is sent rather than one against a
    // denominator nobody chose (see `a_reporter_given_no_window_sends_no_usage_update`).
    if !config.budget_is_guessed() {
        reporter = reporter.measuring_usage(config.context_budget, state.spend_limit.clone());
    }

    // Whether this session's answerers can draw a line asked to run with no sandbox, which decides
    // whether the planner is pointed at the `unconfined` argument (SANDBOX-29).
    let asks_about_unconfined = answerers.draws_unconfined_runs();
    let mut confirmer = BridgeConfirmer::new(
        emitter.clone(),
        &session,
        pending,
        answers,
        Arc::clone(&state.question_ids),
        cancel.clone(),
    )
    .answerable_by(answerers)
    .remembering(Arc::clone(&state.question_answers))
    .taking_interjections(interjections)
    .watched_by(scope_watch)
    .answered_locally_by(locally)
    // A plugin's hook is asked about in a desktop session alone (HOOK-11). An editor is another
    // front end, and the confirmer refuses a local host's session, whose answerers are named.
    .asking_about_hooks(front_end == bravebot_agent::FrontEnd::Desktop);

    // The session begins with its first turn (HOOK-10), here on the worker so the request that
    // sent the turn is answered at once, and before anything else the turn does, so a hook that
    // starts something the turn uses has started it. Said as a running hook while it holds the
    // turn (HOOK-9), and what goes wrong is carried by the notices of this turn's end. Where the
    // confirmer can ask about a plugin's hooks, the moments keep the session's answers about them,
    // so a plugin's `session-started` hook is asked about here (HOOK-11). Elsewhere they read no
    // plugin hook and fire only the person's own.
    let account = state.account.clone();
    let session_began = state
        .moments
        .get_or_insert_with(|| {
            let mut moments = bravebot_agent::hooks::SessionMoments::read(
                bravebot_agent::home::directory().as_deref(),
                &project,
            );
            if bravebot_agent::confirm::Confirmer::can_ask_about_a_hook(&confirmer) {
                moments.keep_answers(account);
            }
            moments
        })
        .started_asking_watched(&mut confirmer, &mut |edge| match edge {
            bravebot_agent::hooks::Watch::Starting { moment, program } => {
                reporter.hook_started(moment, program.to_string())
            }
            bravebot_agent::hooks::Watch::Over => reporter.hook_finished(),
        });
    // The session's `file-changed` entries are looked at from its first turn until it is closed
    // (HOOK-2), read once, in the session's own directory, with no plugin entry. Trouble they
    // report while no turn is running is held, and said in the notices of the next turn that ends
    // (HOOK-7). The held sentences are read through a handle, and the collecting thread never
    // takes the state, which a turn holds for as long as it runs.
    if !state.looked {
        state.looked = true;
        state.looking = crate::looking::Looking::begin(bravebot_agent::hooks::FileChanged::read(
            bravebot_agent::home::directory().as_deref(),
            &project,
            std::time::Instant::now(),
        ));
    }
    let held_by_looking = state.looking.as_ref().map(crate::looking::Looking::handle);

    // The session's MCP servers (SERVERS-9), started by its first turn or first plan run and held
    // until it closes. Here rather than when the session opened, so that the questions about them
    // come after the person has said whether the directory is trusted, and reach the window through
    // this turn.
    let mcp = session_servers(
        &mut state,
        &emitter,
        &session,
        &project,
        &mcp_requested,
        &permission_mode,
        &mut confirmer,
        &cancel,
    );
    let mut task = Task::new(&prompt)
        .already_asked_about(state.answers.asked_about.clone())
        .already_exposed(state.answers.exposed.clone())
        .with_home(bravebot_agent::home::directory())
        // What a leading `~` in a run line stands for, which is the home directory and not the
        // state directory above (CMDLINE-4). Without it the line is refused as having no home.
        .with_profile(bravebot_agent::home::profile())
        .with_cache(bravebot_agent::home::cache())
        // No bound on the rounds, as the terminal passes: there is a person in front of this
        // window, they see what the turn is doing, and `turn.cancel` reaches it mid-round. A
        // number would only interrupt work that was going fine (TURN-2).
        .with_rounds(None)
        // The session's spend limit, which asks the person before a request past it (TURN-8). It
        // is the only budget a turn here carries: the run limits of TURN-14 end a run without
        // asking, and a person is in front of this window.
        .with_spend_limit(state.spend_limit.clone(), state.tokens)
        // This front end writes the links `set_link` records to the session record (SETLINK-2).
        .keeping_links(true)
        .with_held_links(
            state
                .handle
                .as_ref()
                .map(|stored| bravebot_agent::links::HeldLinks {
                    issue: stored
                        .link(bravebot_session::sessions::Link::Issue)
                        .is_some(),
                    pull_request: stored
                        .link(bravebot_session::sessions::Link::PullRequest)
                        .is_some(),
                })
                .unwrap_or_default(),
        )
        .in_front_end(front_end)
        .with_model(model)
        .with_effort(effort)
        .with_variant(variant)
        .in_account_session(state.account.clone())
        .with_attribution(attribution)
        .with_output_cap(output_cap)
        .with_download_cap(download_cap)
        .with_deadlines(deadlines)
        .with_confined_runs(true)
        .with_sandbox_mode(sandbox)
        .asking_about_unconfined(asks_about_unconfined)
        .with_auto_vetting(auto_vetting)
        // The session's own value, settled when it opened (a new session's home setting, or the
        // stored value of a resumed or forked one), never read from the settings here.
        .with_quarantine_off(state.quarantine_off)
        .with_permission_mode(permission_mode.clone())
        // The rules the session opened under, and not the files as they are now (PERM-12).
        .with_permissions(state.answers.rules.permissions.clone())
        .with_mcp(mcp)
        // A turn in a bot's conversation is addressed to the bot's definition whatever composed
        // it (MEMORY-10). The name is the session's, set from the bot's row, so nothing the turn
        // produced chooses it; the kernel compares it against the set this session resolved.
        .addressing(addressing)
        .addressing_standing(addressing_standing)
        // The open loops that changed since the planner was last told (OPEN-4). The turn ends
        // with OPEN-3's line, sent on `turn.done`/`turn.error`, in place of TURN-4's narration.
        .with_open_loops(state.open_loops.for_the_planner())
        // The goal in force, which the planner is told it works towards (GOAL-14, GOAL-15,
        // GOAL-16), as the terminal tells it.
        .working_towards(working_towards)
        // Told it is a tick of a loop and which kind, where it is one (LOOP-10), and a self-paced
        // tick is offered the tool that says when to run again.
        .ticking(tick)
        .later_look(later_look);
    if let Some(composed) = composed {
        task = task.composed_rather_than_typed(composed);
    }
    // The kept facts already put in front of this session's planner, so one is injected once
    // (RECALL-9). A session with no record yet has had none.
    if let Some(stored) = state.handle.as_ref() {
        task = task.with_injected_facts(stored.injected_facts().clone());
        task = task.with_loaded_tools(stored.loaded_tools().to_vec());
        task = task.with_awaited_link(stored.awaited_link());
    }
    for file in &files {
        task = task.with_file(file);
    }
    for path in &dropped {
        task = task.with_dropped_text(path);
    }
    for (path, media) in attachments {
        task = task.with_attachment(path, media);
    }
    for image in images {
        task = task.with_image(image);
    }

    let free = watches
        .lock()
        .map(|w| bravebot_agent::watch::MAX_LIVE.saturating_sub(w.live().len()))
        .unwrap_or(0);
    // A goal set, paused or not, is work that happens without anybody typing, so a turn under one
    // arms no watch (GOAL-11), as the terminal's `arming` decides.
    let under_a_goal = goal.lock().map_or(true, |slot| slot.running.is_some());
    task = task.arming(if under_a_goal {
        bravebot_agent::watch::Arming::UnderAGoal
    } else if free == 0 {
        bravebot_agent::watch::Arming::Full
    } else {
        bravebot_agent::watch::Arming::Allowed { free }
    });
    let mut sink = BridgeSink::new(emitter.clone(), &session, turn).noting(actors);
    let egress = Egress::new();

    // Cloned out before the call, because the conversation is borrowed mutably for the
    // duration and both of these are passed by value.
    let trust = state.answers.trust.clone();
    let file_authority = bravebot_core::file_authority::FileAuthority::new(trust.clone());
    let task = task.with_file_authority(file_authority.clone());
    // A question asked beside this turn reads files under the turn's own authority (CMD-8).
    published.keep_files(file_authority.clone());
    published.keep_account(state.account.clone());
    let programs = state.answers.programs.clone();
    // The session's language servers (LSP-8), taken for this turn and put back after it. The
    // first turn builds the set. Building it starts no server: one starts on the first question
    // that needs it, after the person approves.
    let mut servers = state.answers.servers.take().unwrap_or_else(|| {
        // Use the task's home so the index is cached with the rest of the session's state.
        bravebot_agent::lsp::LanguageServers::new(workspace.root().to_path_buf(), task.home.clone())
    });
    // Where this turn begins, in the recounted conversation the record's boundaries are offsets into.
    let begins = state.conversation.recounted().len();
    // Wrapped here and not before the servers start. Their questions go through `servers::Asker`,
    // which `Confining` does not answer: `start_mcp` reads the mode for them (SERVERS-13). The
    // screening value is the task's, so the confirmer and the tools that fill in a verdict read the
    // same answer.
    let mut confining = Confining::new(&mut confirmer, permission_mode.clone(), task.auto_vetting);
    open_rewind_point(&mut state, &workspace, &prompt);
    #[cfg(test)]
    crate::running::built_in::record("turn", task.account_session().identifier());
    #[cfg(test)]
    crate::running::built_in::record_level("turn", task.effort);
    if config.swarm {
        state.handle_or_begin(&project);
        reporter.board_record = state.handle.take();
    }
    let began_at = std::time::Instant::now();
    let mut completed = agent_turn::resume(
        &config,
        &egress,
        &workspace,
        &task,
        &mut state.conversation,
        &mut confining,
        &mut reporter,
        &mut sink,
        trust,
        programs,
        Some(&mut servers),
        &cancel,
    );
    if let Some(handle) = reporter.board_record.take() {
        state.handle = Some(handle);
    }
    // Put the set back even if the turn failed or was cancelled. Otherwise its servers would
    // stop here, and the next turn would ask about the same language again.
    state.answers.servers = Some(servers);
    // Kept whatever the outcome: a failed or cancelled turn may still have written.
    state.rewind.keep_backups(workspace.take_backups());
    // Kept whatever the outcome (GROUND-4): a failed or cancelled turn may still have written or
    // run something, and the session's open loops are worked out from all of it (OPEN-1).
    let turn_work = completed.work;
    state.work.then(turn_work);
    for path in reporter.written() {
        if !state.written.contains(path) {
            state.written.push(path.clone());
        }
    }

    // Cleanup has finished on every return, including cancellation and request errors.
    // Whatever the turn's ending: what the planner was shown on a failed turn is not shown again.
    // A session that has injected nothing opens no handle for it.
    let injected_facts = completed.decisions.injected_facts.clone();
    if !injected_facts.is_empty() {
        state
            .handle_or_begin(&project)
            .set_injected_facts(injected_facts);
    }
    keep_the_loaded_tools_of(
        &mut state,
        &project,
        completed.decisions.loaded_tools.clone(),
    );
    keep_the_links_of(&mut state, &project, &mut completed);
    keep_the_awaited_link_of(&mut state, &project, completed.decisions.awaited_link);
    state.answers.adopt(completed.decisions);
    let outcome = completed.outcome;

    // The prompt joins the history the terminal also reads, so recall works across both
    // front-ends. Best-effort by design upstream, and nothing here depends on it.
    //
    // Unless the front-end said this was not a prompt a person typed. See `recall` where it is
    // parsed: the same flag holds back the session's name, because a conversation called after
    // some house-keeping would be a conversation named for the one thing nobody in it asked.
    if recall {
        bravebot_session::store::append_history(&history);
    }

    state.turns = turn;
    // Each request the turn completed, whichever way it ends: a failed turn's requests still cost
    // what they measured (SESSION-42).
    for served in reporter.take_served() {
        bravebot_agent::outcome::Served::record_under(&mut state.served, turn, served);
    }
    let ended = match &outcome {
        Ok(_) => bravebot_session::sessions::StoredOutcome::Completed,
        Err(error) => bravebot_session::sessions::StoredOutcome::ended_by(
            turn,
            error,
            // The configured name, as `chosen` below is, and never one a reply reported.
            Some(task.model.as_deref().unwrap_or(&config.default_model)),
        ),
    };
    record_turn(
        &mut state,
        turn,
        &prompt,
        begins,
        reporter.prompt_at(),
        ended,
    );
    if state.first_prompt.is_none() && recall {
        state.first_prompt = Some(prompt.clone());
    }
    // Whichever way the turn ended: a plan a stopped or failed turn had written is still what it
    // set out to do (SESSION-23).
    if !reporter.task_list().is_empty() {
        state.todos.insert(turn, reporter.task_list().to_vec());
    }
    // The loops this turn left open, whatever its ending, after its work and todos are the
    // session's: said to the person where they changed (OPEN-3), and told to the planner on the
    // next turn (OPEN-4).
    //
    // The goal's record takes this turn's work whatever its ending (GROUND-4). Only a turn that
    // ended normally and was not stopped makes the check due: a failed or stopped turn is not
    // judged and leaves the goal set (GOAL-10).
    let judged = outcome.is_ok() && !cancel.is_cancelled();
    let stopped_goal = goal.lock().is_ok_and(|mut slot| {
        slot.turn_ended(turn_work, reporter.tool_calls(), judged);
        slot.stalled()
    });
    let open_line = say_open_loops(&mut state, &workspace, stopped_goal);

    // What the turn's end did to the session's loops, said once the turn has.
    let mut loop_events = Vec::new();
    let event = match outcome {
        Ok(outcome) => {
            if let Ok(mut watches) = watches.lock() {
                for armed in &outcome.watches {
                    if !watches.live().iter().any(|w| w.path() == armed.path) {
                        let _ = watches.arm(
                            armed.path.clone(),
                            workspace.root().to_path_buf(),
                            turn,
                            armed.looked.clone(),
                            std::time::Instant::now(),
                        );
                    }
                }
            }
            // After the watches: a turn that asked for both a watch and a later look meant the
            // watch. The next tick is measured from here, the end of the turn (LOOP-5).
            let watching = watches.lock().map(|w| !w.is_empty()).unwrap_or(true);
            if let Ok(mut held) = loops.lock() {
                loop_events = crate::loop_command::turn_ended(
                    &mut held,
                    crate::loop_command::TurnEnd {
                        wakeup: outcome.wakeup,
                        cancelled: false,
                        looking_again: later_look.this_turn_arranges().then(|| prompt.clone()),
                        watching,
                        goal_set: goal.lock().map_or(true, |slot| slot.is_set()),
                    },
                    std::time::Instant::now(),
                );
            }
            state.tokens = state.tokens.saturating_add(outcome.tokens);
            state
                .split
                .add(bravebot_session::sessions::Split::of_outcome(&outcome));
            // Added to rather than set: a turn that compacted part way through has already put
            // that cost here under the same number, and the breakdown has to add up to the total.
            let spent = state.spend.entry(turn).or_insert(0);
            *spent = spent.saturating_add(outcome.tokens);
            state.timing.entry(turn).or_default().add(outcome.timing);
            // Left as it was when a turn never reached a server, so a record keeps the last model
            // that actually answered rather than forgetting it to a turn that failed early.
            if !outcome.model.is_empty() {
                state.model = Some(outcome.model.clone());
            }
            if outcome.backend.is_some() {
                state.service = outcome.backend;
            }

            state.answered_by_mode |= permission_mode.has_bypassed();
            sink.write_notes();
            let title_before = state
                .handle
                .as_ref()
                .map(|handle| handle.title().to_string());
            let archived = save(&project, &mut state, turn, sink.trail());
            announce_title_if_changed(&emitter, &session, title_before.as_deref(), &state);
            crate::reports::hold(&reports).turn_ended(&state, archived);

            let rules = rules_json(&state.answers.trust);
            // What the turn said, then each question it did not put because the person had
            // already answered it.
            let looked_at = held_by_looking
                .as_ref()
                .map(crate::looking::take)
                .unwrap_or_default();
            let notices = [
                session_began.as_slice(),
                outcome.notices.as_slice(),
                confirmer.reused(),
                looked_at.as_slice(),
            ]
            .concat();

            Event::new(
                "turn.done",
                &session,
                json!({
                    "turn": turn,
                    // The released reply, authorised inside the turn while the policy was
                    // still open. Never `outcome.reply`, which is the labelled value.
                    "reply": outcome.reply_for_display(),
                    "model": outcome.model,
                    // Which service the session's model is sent to, said only for a turn that
                    // ran on it: a definition's, a skill's or the fallback model may be another's.
                    "service": outcome.ran_on_the_sessions_model().then_some(&service),
                    "sessionModel": outcome.ran_on_the_sessions_model(),
                    "steps": outcome.steps,
                    "clean": outcome.clean,
                    // The definition the driver matched for this turn, from the outcome and not
                    // from the reply, and whether it was the session's own (ADDRESS-12).
                    "address": wire::addressed_to(
                        outcome
                            .addressed
                            .as_ref()
                            .map(|addressed| Address {
                                definition: addressed.name().to_string(),
                                standing: addressing_standing,
                                at: None,
                            })
                            .as_ref(),
                    ),
                    "tokens": outcome.tokens,
                    "outputTokens": outcome.output_tokens,
                    "contextTokens": outcome.context_tokens,
                    "notices": notices,
                    // The open loops, where they changed since the last turn ended (OPEN-3).
                    "openLoops": open_line,
                    "trust": { "rules": rules },
                    // The session's durable name, which is real from here and was not before:
                    // `save` above is what wrote the record, and until a record exists there is
                    // nothing for an id to point at. A front-end keeping its own note about a
                    // session — which is the only way to keep one, the agent's record having no
                    // field for anybody else's — learns it here rather than by guessing which
                    // row in the list is the one it just made.
                    "id": state.handle.as_ref().map(|handle| handle.id()),
                    // How many messages compaction has taken out of this conversation, in total.
                    // It only ever rises, and it rises exactly when the conversation stopped
                    // carrying what was said before the summary — which is the moment anything
                    // standing at the top of a session has to be said again. Reported rather than
                    // inferred from the `compacting` phase, which is emitted before compaction is
                    // attempted and so also fires when there was nothing worth compacting.
                    "archived": archived,
                    // Where this turn's prompt landed among the things the user said, which is
                    // the coordinate `session.fork` cuts on. `null` where the conversation does
                    // not hold it, which is a prompt that cannot be forked rather than one to
                    // guess a place for.
                    "prompt": prompt_ordinal(&state.conversation, &prompt),
                    // The turns this session can now be put back to (SESSION-19).
                    "rewind": rewind_json(&state, &project),
                }),
            )
        }
        Err(error) => {
            // A stopped turn ends every loop, whether or not it was a tick (LOOP-11). Any other
            // failure is a tick that said nothing, so a self-paced loop falls back to the driver's
            // own wait and ends on the second silence rather than on one failed request (LOOP-9).
            if let Ok(mut held) = loops.lock() {
                loop_events = crate::loop_command::turn_ended(
                    &mut held,
                    crate::loop_command::TurnEnd {
                        wakeup: None,
                        cancelled: cancel.is_cancelled(),
                        looking_again: None,
                        watching: false,
                        goal_set: false,
                    },
                    std::time::Instant::now(),
                );
            }
            let charged = &mut *state;
            bravebot_session::sessions::charge_failed_turn(
                &mut charged.tokens,
                &mut charged.split,
                &mut charged.spend,
                &mut charged.timing,
                turn,
                reporter.spent().unwrap_or_default(),
                began_at.elapsed(),
            );
            state.answered_by_mode |= permission_mode.has_bypassed();
            sink.write_notes();
            let title_before = state
                .handle
                .as_ref()
                .map(|handle| handle.title().to_string());
            let archived = save(&project, &mut state, turn, sink.trail());
            announce_title_if_changed(&emitter, &session, title_before.as_deref(), &state);
            crate::reports::hold(&reports).turn_ended(&state, archived);

            let looked_at = held_by_looking
                .as_ref()
                .map(crate::looking::take)
                .unwrap_or_default();
            let notices = [
                session_began.as_slice(),
                reporter.notices(),
                confirmer.reused(),
                looked_at.as_slice(),
            ]
            .concat();
            let chosen = task.model.as_deref().unwrap_or(&config.default_model);
            let mut data = failure_fields(&error, &config, chosen);
            merge(
                &mut data,
                json!({ "turn": turn,
                    "cutOff": wire::cut_off(error.cut_off()),
                    "contextTokens": state.conversation.last_request_tokens(),
                    // What the turn said about itself before it failed, as `turn.done` carries for a
                    // turn that answered. There is no outcome here to take them from, and a hook
                    // that could not be started is the person's own to hear about (HOOK-7).
                    "notices": notices,
                    // As on `turn.done`: a failed turn's writes still count (GROUND-4).
                    "openLoops": open_line,
                    // As on `turn.done`. A turn that failed still said what it was asked, so the
                    // prompt is in the conversation and is still a place a fork can be cut at.
                    "prompt": prompt_ordinal(&state.conversation, &prompt),
                    "rewind": rewind_json(&state, &project),
                    "id": state.handle.as_ref().map(|handle| handle.id()) }),
            );
            Event::new("turn.error", &session, data)
        }
    };

    // Finish bookkeeping and release the session before inviting the next request.
    if let Ok(mut watches) = watches.lock() {
        watches.turn_ended(std::time::Instant::now());
    }
    // An agent does not outlive its turn (DELEGATE-17). Said before the event that ends the turn,
    // so the window has the list it is to draw when it hears the end (VIEW-35).
    reporter.turn_ended();
    drop(state);
    // A loop that this turn ended is said after the turn's reply, so the tick's row stays directly
    // above the answer it produced (LOOP-13).
    let loop_events = loop_events
        .into_iter()
        .map(|(name, data)| Event::new(name, &session, data))
        .collect();
    emitter.finish_then(event, loop_events, &finished);
}

/// Fire `session-ended` for a session that has been closed, once the last of its work has ended
/// (HOOK-10).
///
/// What goes wrong is said to nobody: the session is closed, and the window it was drawn in has no
/// turn to carry a sentence.
fn end_the_session(state: &Mutex<State>) {
    // A turn that panicked poisoned the lock, and what an end needs is not what it left half done:
    // a session that began still ends.
    let mut state = state
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    // The looks are asked to stop, and the thread that collects what the hooks said is waited for,
    // before `session-ended` runs. A pass already under way may finish, and a hook already running
    // ends at its bound (HOOK-7). What was held is not said.
    state.looking = None;
    if let Some(moments) = state.moments.as_mut() {
        let _ = moments.ended();
    }
}

/// The MCP servers the session holds, started first if neither a turn nor a plan run has started
/// them (SERVERS-9, MANIFEST-15).
///
/// The one place the desktop starts them, so a turn and a plan run start them the same way and the
/// second of the two finds them started. A start stopped part way leaves the session unstarted, and
/// the next turn or run asks again. Returns `None` where no server is held.
///
/// A session that already started them first settles each server of a plugin that the Plugins page
/// replaced since (PLUGIN-7, PLUGIN-9): see [`settle_replaced_plugin_servers`]. It is done here and
/// not when the page changes the plugin, because a turn holds the session's state for as long as it
/// runs and the page must not wait for it, and because here the turn can put the question the new
/// tree is owed.
#[expect(
    clippy::too_many_arguments,
    reason = "start_mcp's, with the state that holds the servers"
)]
pub(crate) fn session_servers(
    state: &mut State,
    emitter: &Emitter,
    session: &str,
    project: &Path,
    requested: &[(PathBuf, String)],
    permission_mode: &LiveMode,
    confirmer: &mut BridgeConfirmer,
    cancel: &Cancel,
) -> Option<bravebot_agent::mcp::Session> {
    if matches!(state.mcp, Mcp::Unstarted) {
        if let Some(started) = start_mcp(
            emitter,
            session,
            project,
            requested,
            permission_mode,
            confirmer,
            cancel,
        ) {
            state.mcp = Mcp::Started(started);
        }
    } else {
        settle_replaced_plugin_servers(
            state,
            emitter,
            session,
            project,
            permission_mode,
            confirmer,
            cancel,
        );
    }
    match &state.mcp {
        Mcp::Started(started) => started.clone(),
        Mcp::Unstarted => None,
    }
}

/// Drop from the session's started servers each one of a plugin that the Plugins page replaced
/// since the server was reached, and reach again the ones the plugin still carries (PLUGIN-7,
/// PLUGIN-9), so the question about the plugin's tree as it is now is put to the window before the
/// turn or run calls anything.
///
/// Called at the start of each turn and plan run rather than when the page changes a plugin. A
/// running turn holds the session's state for its whole length, so the page cannot take it without
/// waiting for the turn, and a try-lock would skip exactly the sessions that are running. Until the
/// next turn starts the stale server is refused by [`bravebot_agent::mcp::Session`] itself, which
/// holds each server to the digest it was reached over, so nothing reaches it in between. Nothing
/// is asked or contacted by the drop: it compares the plugin's record with the digest each server
/// carries. A plugin only turned off or on keeps its record and digest, so its servers stay
/// (PLUGIN-11).
///
/// The replaced servers are dropped from the session before their replacements start, so a
/// process of the earlier tree has stopped when the new one starts and cannot hold a resource the
/// new one needs. The aliases still to be reached are kept in `State::mcp_settling` until they have
/// been reached or answered, so a turn or run stopped while the question waits leaves them for the
/// next one, which asks again, as an unfinished first start does. The earlier server is not used
/// in between.
fn settle_replaced_plugin_servers(
    state: &mut State,
    emitter: &Emitter,
    session: &str,
    project: &Path,
    permission_mode: &LiveMode,
    confirmer: &mut BridgeConfirmer,
    cancel: &Cancel,
) {
    let Mcp::Started(held) = &state.mcp else {
        return;
    };
    let machine = bravebot_agent::servers::Machine::current();
    if let Some(started) = held {
        let after = bravebot_agent::servers::after_a_plugin_change(started, &machine);
        if after.dropped_any() {
            // The earlier connections are released here, before anything is started.
            state.mcp = Mcp::Started(after.session);
            for alias in after.again {
                if !state.mcp_settling.again.contains(&alias) {
                    state.mcp_settling.again.push(alias);
                }
            }
            // The desktop reaches the servers the enabled plugins still carry at once, so only
            // the notes for the ones that are gone and for those of a plugin that is turned off
            // (which stay pending until it is turned on) are kept.
            state.mcp_settling.notes.extend(after.stopped_off_desktop);
            state.mcp_settling.notes.extend(after.gone);
        }
    }
    if state.mcp_settling.is_empty() {
        return;
    }
    let again = state.mcp_settling.again.clone();
    let mut now = match &state.mcp {
        Mcp::Started(kept) => kept.clone(),
        Mcp::Unstarted => None,
    };
    let mut reached_notes = Vec::new();
    let mut confined = false;
    let mut reached_names = Vec::new();
    let mut declined = Vec::new();
    // An alias of a plugin that is turned off is not reached and nothing is asked about it: it
    // stays pending until the plugin is turned on again or removed.
    let dormant = bravebot_agent::servers::dormant_on(&machine, &again);
    let to_reach: Vec<String> = again
        .iter()
        .filter(|alias| !dormant.contains(alias))
        .cloned()
        .collect();
    if !to_reach.is_empty() {
        emitter.send(Event::new(
            "mcp.starting",
            session,
            json!({ "servers": to_reach }),
        ));
        let mut asking = NotingNo {
            asker: confirmer,
            mode: permission_mode,
            declined: Vec::new(),
        };
        let reached = bravebot_agent::servers::reach_plugin_servers_on(
            &machine,
            project,
            &to_reach,
            bravebot_agent::servers::Asking::under(permission_mode.get()),
            &mut asking,
            bravebot_sandbox::Stream::Null,
        );
        declined = asking.declined;
        if cancel.is_cancelled() {
            // A no given before the stop stays answered; the aliases not answered stay pending.
            state
                .mcp_settling
                .again
                .retain(|alias| !declined.contains(alias));
            return;
        }
        confined = reached.confined();
        reached_names = reached.aliases();
        reached_notes.extend(reached.notes.iter().cloned());
        if let Some(reached) = reached.session() {
            now = Some(match now {
                Some(kept) => kept.joined_by(&reached),
                None => reached,
            });
        }
    }
    state.mcp = Mcp::Started(now);
    // What stays to be reached is each alias of a plugin that is turned off, and each alias asked
    // for that the plugins still carry, that the person did not answer no to and that was not
    // reached: the earlier connection is already gone, so one whose handshake failed or ran out of
    // time is tried again by the next turn.
    let carried = bravebot_agent::servers::carried_now_on(&machine, &to_reach);
    state.mcp_settling.again = again
        .into_iter()
        .filter(|alias| {
            dormant.contains(alias)
                || (carried.contains(alias)
                    && !declined.contains(alias)
                    && !reached_names.contains(alias))
        })
        .collect();
    let mut notes = std::mem::take(&mut state.mcp_settling.notes);
    notes.extend(reached_notes);
    emitter.send(Event::new(
        "mcp.started",
        session,
        json!({ "servers": reached_names, "confined": confined, "notes": notes }),
    ));
}

/// Puts each question to `asker` and records the alias of each one it answers no to, so a caller
/// can tell a server the person declined from one that failed to start, without reading a note.
/// Answers for each server as the session's `mode` says at its decision, as [`FollowingTheMode`]
/// does for a first start (SERVERS-13, MODE-8).
struct NotingNo<'a> {
    asker: &'a mut BridgeConfirmer,
    mode: &'a LiveMode,
    declined: Vec<String>,
}

impl bravebot_agent::servers::Asker for NotingNo<'_> {
    fn anybody_there(&self) -> bool {
        self.asker.anybody_there()
    }

    fn ask_to_start(
        &mut self,
        question: &bravebot_agent::servers::Question<'_>,
    ) -> bravebot_agent::servers::Answer {
        // A question whose wait was interrupted is answered no as a fallback, which is not a
        // decision; an accepted no is recorded even if the turn is stopped right after.
        match self.asker.answer_to_start(question) {
            Some(answer) => {
                if answer == bravebot_agent::servers::Answer::No {
                    self.declined.push(question.alias.to_string());
                }
                answer
            }
            None => bravebot_agent::servers::Answer::No,
        }
    }

    fn ask_to_move(&mut self, request: &bravebot_agent::confirm::MoveRequest) -> bool {
        self.asker.ask_to_move(request)
    }

    fn records(&self) -> bool {
        self.asker.records()
    }

    fn asking_now(
        &self,
        _given: bravebot_agent::servers::Asking,
    ) -> bravebot_agent::servers::Asking {
        bravebot_agent::servers::Asking::under(self.mode.get())
    }
}

/// Start the MCP servers `requested` names, putting the questions about them to the window.
///
/// The terminal's own road (SERVERS-4, SERVERS-10, SERVERS-11, SERVERS-12): each request resolves
/// against the person's declarations, one the managed layer refuses goes no further, the rest are
/// asked about where no answer of theirs covers them, and each is started confined or reached
/// through the egress gate. A server's stderr is discarded, as the full-screen terminal discards
/// it, because this process has no screen of its own to put it on.
///
/// `mcp.starting` goes out first, since a server has up to a minute to answer its handshake and
/// the turn or run says nothing else while it waits, and `mcp.started` after, naming what started
/// and saying why each other request did not. `None` where the turn or run was stopped part way,
/// which starts nothing and leaves the servers to the next one, so a stop is not read as a no.
///
/// Bypassing answers the question about a server a person declared, as it does in the terminal
/// (SERVERS-13), and every other mode asks the window. The mode is read again at each server's
/// decision ([`FollowingTheMode`]), so leaving bypass while servers start asks about the rest
/// (MODE-8).
fn start_mcp(
    emitter: &Emitter,
    session: &str,
    project: &Path,
    requested: &[(PathBuf, String)],
    permission_mode: &LiveMode,
    confirmer: &mut BridgeConfirmer,
    cancel: &Cancel,
) -> Option<Option<bravebot_agent::mcp::Session>> {
    if requested.is_empty() {
        return Some(None);
    }
    let aliases: Vec<&str> = requested.iter().map(|(_, alias)| alias.as_str()).collect();
    emitter.send(Event::new(
        "mcp.starting",
        session,
        json!({ "servers": aliases }),
    ));
    let reached = bravebot_agent::servers::reach_requested(
        requested.to_vec(),
        project,
        bravebot_agent::servers::Asking::under(permission_mode.get()),
        &mut FollowingTheMode {
            confirmer,
            mode: permission_mode,
        },
        bravebot_sandbox::Stream::Null,
    );
    if cancel.is_cancelled() {
        return None;
    }
    emitter.send(Event::new(
        "mcp.started",
        session,
        json!({
            "servers": reached.aliases(),
            "confined": reached.confined(),
            "notes": reached.notes,
        }),
    ));
    Some(reached.session())
}

/// The window's confirmer, answering for the servers as the session's mode says at each decision,
/// so a mode chosen while they start governs the servers decided after it (MODE-8). A question
/// already on screen keeps its answer.
struct FollowingTheMode<'a> {
    confirmer: &'a mut BridgeConfirmer,
    mode: &'a LiveMode,
}

impl bravebot_agent::servers::Asker for FollowingTheMode<'_> {
    fn anybody_there(&self) -> bool {
        bravebot_agent::servers::Asker::anybody_there(&*self.confirmer)
    }

    fn ask_to_start(
        &mut self,
        question: &bravebot_agent::servers::Question<'_>,
    ) -> bravebot_agent::servers::Answer {
        self.confirmer.ask_to_start(question)
    }

    fn ask_to_move(&mut self, request: &bravebot_agent::confirm::MoveRequest) -> bool {
        self.confirmer.ask_to_move(request)
    }

    fn records(&self) -> bool {
        bravebot_agent::servers::Asker::records(&*self.confirmer)
    }

    fn asking_now(
        &self,
        _given: bravebot_agent::servers::Asking,
    ) -> bravebot_agent::servers::Asking {
        bravebot_agent::servers::Asking::under(self.mode.get())
    }
}

/// How a failure is reported to a front end: `kind`, `message`, `category`, `attempts`, `status`,
/// `account`, `accountMessage`, `accountCommand`, `failureCause`.
///
/// `failureCause` is the closed name of which part of the request a transport failure ended
/// (`connection`, `begin` or `idle-gap`), sent beside the agent's line for a request that did not
/// get through and for a reply that went quiet past the gap, so the window titles the card from
/// the cause without reading the line. It is chosen by the network layer from the kind of error the
/// transport raised, and is `null` for every other failure and where no cause is known.
///
/// The category, the counts and the account's failure come from the agent's diagnosis. Raw backend
/// text is not sent. `account` is the fixed name of which failure of a ChatGPT account it was, or
/// `null` where the account was not involved (CHATGPT-8). `accountMessage` is the window's own
/// sentence for that failure, one sentence in sentence case chosen from the failure alone, and
/// `accountCommand` the words of it that are a command to run, so the window draws the words and
/// keeps no table of them, and draws the command as code without reading the sentence for it. Both
/// are `null` otherwise. `chosen` is the model that was asked for, which decides one category below.
///
/// `failureMessage` is the agent's own failure line for a request that did not get through, for a
/// reply that went quiet past the gap, for a reply that reached its output limit, for a
/// configured gateway's 404, for an account with no credit or at its spending limit and for a
/// refusal reported in the body of a reply, from the one
/// function the terminal's line is made by ([`bravebot_session::sessions::failure_words`]), so the
/// window says the cause, the figure, the setting and the next step in the same words and keeps no
/// table of them (BACKEND-37). It is joined into one sentence, as the card says a failure, and is
/// composed from the closed category, cause, gap, ceiling, the request's own tool name and setting
/// names, and holds nothing a service sent. The names the line writes between backticks are sent as
/// `failureCodes`, and the backticks are left out of the line, so the window draws those words as
/// code without reading the line for them. Both are `null` for every other failure, which the window
/// words from its category.
pub(crate) fn failure_fields(error: &TurnError, config: &Config, chosen: &str) -> Value {
    let ending = error.ending();
    let diagnosis = ending.diagnosis();
    let line = diagnosis
        .filter(|d| d.account.is_none() && says_the_agents_line(*d))
        .map(|d| {
            window_sentence(&bravebot_session::sessions::failure_words(
                d,
                error.cut_off(),
                None,
                bravebot_session::sessions::Joined::OneSentence,
            ))
        });
    let category = diagnosis.map(|d| d.category.name());
    // Beside the line, for the card's title, and only where the line says a cause.
    let cause = diagnosis
        .filter(|d| {
            d.account.is_none()
                && (d.category == bravebot_agent::Category::Transport
                    || bravebot_session::sessions::went_quiet_past_the_gap(*d))
        })
        .and_then(|d| d.cause)
        .map(bravebot_agent::outcome::TransportCause::name);
    // A configured gateway does not serve the built-in Brave default. Keep this
    // distinct from a missing token: re-entering the gateway key cannot fix routing.
    let category = if category == Some("unconfigured")
        && (!config.providers.is_empty() || config.bedrock.is_some())
        && !config.serves_aichat()
        && config.provider_for(chosen).is_none()
        && config.bedrock_for(chosen).is_none()
    {
        Some("model-unconfigured")
    } else {
        category
    };
    let attempts = match ending {
        bravebot_agent::outcome::Ending::Stopped { attempts } => attempts,
        _ => diagnosis.and_then(|d| d.attempts),
    };
    let kind = match error {
        // A person who answers stop at the spend-limit question (TURN-8) ends the turn as
        // `Cancelled`, the way any stop does. `LimitReached` comes only from the run limits a
        // one-shot run sets (TURN-14), which the bridge never sets, and a stop is what it would be:
        // the ending says `Stopped`.
        TurnError::Cancelled { .. } | TurnError::LimitReached(_) => "cancelled",
        TurnError::Precommit(_) | TurnError::AnswerRefused => "precommit",
        TurnError::Workspace(_) | TurnError::Named { .. } => "workspace",
        TurnError::Chat(_) => "chat",
        // Only a manifest run fails this way, and `crate::manifest` reports the cause inside
        // it, so a turn never sends this kind.
        TurnError::Manifest { .. } => "manifest",
    };
    let account = diagnosis.and_then(|d| d.account);
    let said = account.map(crate::account_words::of_failure);
    // The backend, the model and the fields the retries left out are the detail a refused
    // failure's line carries (BACKEND-37); no other category holds any of them, since nothing
    // else gives a backend or gives a field up.
    let refused = category == Some("refused");
    let backend = refused
        .then(|| diagnosis.and_then(|d| d.backend))
        .flatten()
        .map(bravebot_agent::BackendKind::as_str);
    let model = refused.then(|| {
        bravebot_agent::confirm::printable_with_tab_pictured(
            &bravebot_core::invisible::spelled(chosen.to_string()).text,
        )
    });
    let left_out_fields = refused.then(|| {
        diagnosis
            .map(|d| d.conceded.in_order().map(|c| c.name()).collect::<Vec<_>>())
            .unwrap_or_default()
    });
    json!({ "kind": kind, "message": category.unwrap_or("cancelled"), "category": category,
        "attempts": attempts, "status": diagnosis.and_then(|d| d.status),
        "retryAfterMs": diagnosis
            .and_then(|d| d.retry_after)
            .and_then(|wait| u64::try_from(wait.as_millis()).ok()),
        "account": account.map(AccountFailure::name),
        "accountMessage": said.as_ref().map(|said| &said.sentence),
        "accountCommand": said.as_ref().and_then(|said| said.command),
        "failureCause": cause,
        "failureMessage": line.as_ref().map(|(sentence, _)| sentence),
        "failureCodes": line.as_ref().map(|(_, codes)| codes),
        "backend": backend, "model": model, "leftOutFields": left_out_fields })
}

/// Whether the window is sent the agent's line for a failure, chosen by its closed category and
/// cause: a request that did not get through, a reply that went quiet past the gap, a reply
/// that reached its output limit, a configured gateway's 404, which has no endpoint for the
/// model and account, an account with no credit or at its spending limit, and a refusal the service
/// reported in the body of a reply, whose kind only that line says.
fn says_the_agents_line(diagnosis: bravebot_agent::Diagnosis) -> bool {
    matches!(
        diagnosis.category,
        bravebot_agent::Category::Transport
            | bravebot_agent::Category::TooLong
            | bravebot_agent::Category::Billing
    ) || bravebot_session::sessions::went_quiet_past_the_gap(diagnosis)
        || bravebot_session::sessions::names_no_endpoint_at_the_gateway(diagnosis)
        || diagnosis.in_reply.is_some()
}

/// The terminal's words as the window draws them, and the words they write between backticks. The
/// first letter is in upper case and a full stop follows the last word, since the card has no
/// `error:` before them, and the backticks are left out, since a paragraph would print them. The
/// words are this program's own catalog's, so reading them decides nothing about content.
fn window_sentence(words: &str) -> (String, Vec<String>) {
    let mut sentence = String::with_capacity(words.len() + 1);
    let mut codes = Vec::new();
    for (at, part) in words.split('`').enumerate() {
        if at % 2 == 1 {
            codes.push(part.to_string());
        }
        sentence.push_str(part);
    }
    let mut chars = sentence.chars();
    let sentence = match chars.next() {
        Some(first) => format!("{}{}.", first.to_uppercase(), chars.as_str()),
        None => sentence,
    };
    (sentence, codes)
}

/// Keep the links a turn recorded with `set_link` on the session's record, as `/issue` and `/pr`
/// keep theirs, each read as a link again by the one definition of one. Whatever the turn's
/// ending: a link is written to the record at once (PANEL-12, SETLINK-2). It reads the decisions
/// and never the outcome, and it leaves the rewind points as they are, since none holds a link.
fn keep_the_links_of(
    state: &mut State,
    project: &Path,
    completed: &mut bravebot_agent::turn::CompletedTurn,
) {
    let links = std::mem::take(&mut completed.decisions.links);
    if !links.is_empty() {
        state.handle_or_begin(project).apply_links(&links);
    }
}

/// Keep the kind of item a command created that no call has named yet on the session's record, so
/// the first call of any later turn that names one sets the link (PANEL-18). Whatever the turn's
/// ending. A session that has no record and waits for nothing opens none.
fn keep_the_awaited_link_of(
    state: &mut State,
    project: &Path,
    awaited: Option<bravebot_agent::links::LinkKind>,
) {
    if let Some(stored) = state.handle.as_mut() {
        stored.set_awaited_link(awaited);
    } else if awaited.is_some() {
        state.handle_or_begin(project).set_awaited_link(awaited);
    }
}

/// Keep the tools loaded on this session on its record, so the next turn offers them from its first
/// request (TOOL-8). The list is what the session holds after the turn, so an empty one clears the
/// names a record already holds, which the turn dropped because the server no longer offers them. A
/// session that has no record and loaded none opens none.
fn keep_the_loaded_tools_of(state: &mut State, project: &Path, loaded: Vec<String>) {
    if loaded.is_empty() {
        if let Some(stored) = state.handle.as_mut() {
            stored.set_loaded_tools(loaded);
        }
    } else {
        state.handle_or_begin(project).set_loaded_tools(loaded);
    }
}

/// Open the point the turn about to run can be rewound to (SESSION-19), as the terminal does.
///
/// The workspace is built per turn, so a language server an earlier turn started is not on it.
/// The record remembers one, and the warning is put back before the point binds to it.
fn open_rewind_point(state: &mut State, workspace: &Workspace, prompt: &str) {
    use bravebot_agent::rewind::CoverageGap;
    if state
        .handle
        .as_ref()
        .is_some_and(Handle::server_children_may_run)
    {
        workspace.mark_rewind_gap(CoverageGap::LanguageServer);
    }
    let snapshot = bravebot_session::sessions::TurnSnapshot {
        conversation: state.conversation.snapshot(),
        turns: state.turns,
        tokens: state.tokens,
        split: state.split,
        spend: state.spend.clone(),
        timing: state.timing.clone(),
        cached: None,
        cached_prompt_tokens: None,
        // With the record's rules, so a yes this turn gives to a recorded memory does not outlive
        // rewinding past it.
        trust: bravebot_agent::memory::with_recorded(
            &state.answers.trust,
            workspace,
            bravebot_agent::home::directory().as_deref(),
        ),
        programs: state.answers.programs.clone(),
        // A terminal index the desktop has no transcript for. Not stored; a terminal resuming the
        // record places each point again.
        transcript_len: 0,
        title: state
            .handle
            .as_ref()
            .map(|handle| handle.title().to_string())
            .unwrap_or_default(),
        was_wrote: state
            .handle
            .as_ref()
            .is_some_and(|handle| handle.resumable().is_some()),
        // So undoing the turn takes its writes and commands out of the open loops (OPEN-1).
        work: Some(state.work),
        written: Some(state.written.clone()),
    };
    state.rewind.open(snapshot, prompt.to_string());
    state.rewind.bind_coverage(workspace);
}

/// Add the turn that just ran to the session's history, if it keeps one (SESSION-23).
///
/// `begins` is the length of the recounted conversation before the turn, and `prompt_at` where the
/// submitted prompt entered it. A turn that lost the conversation ends before it began, and then
/// its range restarts at nothing, as the terminal records it.
fn record_turn(
    state: &mut State,
    number: usize,
    prompt: &str,
    begins: usize,
    prompt_at: Option<usize>,
    outcome: bravebot_session::sessions::StoredOutcome,
) {
    let end = state.conversation.recounted().len();
    let Some(history) = state.history.as_mut() else {
        return;
    };
    let reset_context = end < begins;
    history.push(bravebot_session::sessions::StoredTurn {
        number,
        prompt: Some(prompt.to_string()),
        start: if reset_context { 0 } else { begins },
        end,
        reset_context,
        prompt_offset: prompt_at
            .filter(|at| !reset_context && *at >= begins && *at < end)
            .map(|at| at - begins),
        outcome: Some(outcome),
    });
}

/// Take the name a rename left for the next save, if one did. Read as it stands if a holder
/// panicked, since the slot only ever holds a whole name or none.
fn pending_name(renaming: &Mutex<Option<String>>) -> Option<String> {
    renaming
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .take()
}

/// Rename the record with the name a rename left pending, if one did and there is a record. With
/// no record yet the name stays, for the first save to write.
fn write_pending_name(state: &mut State) {
    let Some(stored) = state.handle.as_mut() else {
        return;
    };
    if let Some(name) = pending_name(&state.renaming) {
        stored.rename(&name);
        state.rewind.close();
    }
}

/// Write the session down, in the agent's own format.
///
/// The same `Handle` the terminal uses, so a session written here is one `bravebot --resume`
/// can pick up. Created on the first turn rather than when the window opened: an
/// abandoned window should leave nothing behind.
pub(crate) fn save(
    project: &std::path::Path,
    state: &mut State,
    turn: usize,
    trail: &bravebot_session::audit::Trail,
) -> usize {
    let named = state.named.take();
    let handed_off_from = state.handed_off_from.take();
    let quarantine_off = state.quarantine_off;
    let handle = state.handle.get_or_insert_with(|| {
        crate::running::begin_named(named, handed_off_from, project, quarantine_off)
    });
    // A name given while a turn held the state, or before there was a record. Applied before the
    // rewind points are read below, so the record keeps none of them, the running turn's included
    // (SESSION-19).
    if let Some(name) = pending_name(&state.renaming) {
        handle.rename(&name);
        state.rewind.close();
    }
    if let Some(service) = state.service {
        handle.set_service(service);
    }
    // The definition the session stands under, so a resume in either front end follows it
    // (ADDRESS-3).
    handle.set_agent(state.agent.clone());
    // What every turn did and the files it wrote, so a resume in either front end can say what was
    // left open (OPEN-6).
    handle.set_work(state.work);
    handle.set_written(&state.written);
    handle.set_served(state.served.clone());

    let checkouts = state
        .kept
        .as_ref()
        .map(bravebot_agent::workspace::KeptBetweenTurns::checkouts)
        .unwrap_or_default();
    let touched = state
        .kept
        .as_ref()
        .map(bravebot_agent::workspace::KeptBetweenTurns::touched_record);
    let first = state.first_prompt.clone().unwrap_or_default();
    // Taken once and lent to both readers below. A snapshot copies the whole conversation, and
    // the archive count wanted for `turn.done` is a field of the one being written down anyway —
    // asking for a second copy to read one number off it would double the cost of every turn.
    let snapshot = state.conversation.snapshot();
    let archived = snapshot.archive.len();
    // The identity each folder had when it was opened, added or restored, which the record keeps
    // beside the name (SANDBOX-18). Not read from the name now: a folder replaced by another
    // directory while the window is open must not be recorded as the replacement.
    let directories = &state.directories;
    handle.save(
        &first,
        Standing {
            history: state.history.as_deref(),
            conversation: &snapshot,
            turns: state.turns,
            tokens: state.tokens,
            split: state.split,
            spend: &state.spend,
            timing: &state.timing,
            model: state.model.as_deref(),
            todos: &state.todos,
            asides: &state.asides,
            rewind: state.rewind.points(),
            trust: &state.answers.trust,
            programs: &state.answers.programs,
            directories,
            // Every session this window writes is a turn session. `Standing` carries the
            // manifest so the picker can mark a run that may be read and not continued, and
            // marking one of ours would be a claim about a session nobody can resume.
            manifest: None,
            checkouts: &checkouts,
            touched: touched.as_ref(),
            answered_by_mode: state.answered_by_mode,
        },
    );
    handle.append_audit(turn, trail.events());
    archived
}

/// Tell a front end the session's title, where `save` just gave the handle one it did not have
/// before: the first time SESSION-4 derives it from the first prompt, or a rename.
///
/// `before` is the title this session reported last, read before the call to `save` that may have
/// changed it, so a session whose title was already said is not said again unless it changed. The
/// title is the record's own field, never read from a reply, and the event carries only that one
/// string, for a listener to picture and send on as ACP's `session_info_update` (ACP-19).
fn announce_title_if_changed(
    emitter: &Emitter,
    session: &str,
    before: Option<&str>,
    state: &State,
) {
    let Some(title) = state
        .handle
        .as_ref()
        .map(bravebot_session::sessions::Handle::title)
    else {
        return;
    };
    if title.is_empty() || Some(title) == before {
        return;
    }
    emitter.send(Event::new(
        "session.title",
        session,
        json!({ "title": title }),
    ));
}

/// A `/btw` line's question, pasted pictures and dropped files, as [`staged_aside`] reads them.
type Staged = (
    Option<String>,
    Vec<bravebot_agent::turn::PastedImage>,
    Vec<bravebot_agent::turn::Attachment>,
);

/// A question asked beside the work, with the account and file authority it is asked under.
type Asking = (
    bravebot_agent::aside::Question,
    bravebot_agent::chatgpt::AccountSession,
    bravebot_core::file_authority::FileAuthority,
);

/// What was staged on a `/btw` line: the person's question, its pasted pictures, and its dropped
/// pictures and PDFs. A recap (`btw` unset) is the driver's own question and takes none of them.
fn staged_aside(request: &Request, btw: bool) -> Result<Staged, Failure> {
    if !btw {
        return Ok((None, Vec::new(), Vec::new()));
    }
    let question = request.string("question")?;
    if let Some(refused) = crate::aside::refusal(&question) {
        return Err(Failure::bad_request(refused));
    }
    // A text file dropped on the line is its name (DROP-4), put back by its marker.
    let question = crate::attached::in_words(request, &question)?;
    // What was staged on the line goes with the question (CMD-5): pasted pictures as they are
    // (PASTE-2), and dropped pictures and PDFs read before the request exists (DROP-4).
    if request
        .params
        .get("dropped")
        .and_then(Value::as_array)
        .is_some_and(|entries| !entries.is_empty())
    {
        return Err(Failure::bad_request(crate::aside::TEXT_FILE_IS_ITS_NAME));
    }
    let pasted = crate::attached::pasted(request)?;
    let dropped = crate::attached::dropped(request)?
        .into_iter()
        .map(|(path, media)| bravebot_agent::turn::Attachment {
            path,
            media: media.to_string(),
        })
        .collect();
    Ok((Some(question), pasted, dropped))
}

/// The request for a `/btw` asked while a turn runs, with the account and file authority it is
/// asked under.
///
/// The turn holds the state, so the question is asked over the exchange the turn published at its
/// latest request, under the turn's own file authority and account. It is refused before the turn
/// has sent anything.
fn asked_beside_turn(
    published: &crate::turn::Published,
    question: &str,
    pasted: Vec<bravebot_agent::turn::PastedImage>,
) -> Result<Asking, Failure> {
    let (Some(fork), Some(files), Some(account)) =
        (published.exchange(), published.files(), published.account())
    else {
        return Err(Failure::bad_request(crate::aside::NOTHING_SENT_YET));
    };
    Ok((
        bravebot_agent::aside::Question::over(fork, question, pasted),
        account,
        files,
    ))
}

/// The request for a question asked while no turn runs, over the session's conversation, with the
/// account and file authority it is asked under.
///
/// Taken on the thread that holds the state, because a conversation is not `Clone` and what
/// crosses to the worker is the request and not the exchange.
fn asked_at_rest(
    state: &Mutex<State>,
    question: Option<&str>,
    pasted: Vec<bravebot_agent::turn::PastedImage>,
    workspace: Option<&Workspace>,
    dropped: &[bravebot_agent::turn::Attachment],
) -> Result<Asking, Failure> {
    let mut state = state
        .lock()
        .map_err(|_| Failure::new(ErrorCode::Internal, "the session's state is unavailable"))?;
    let asking = match question {
        Some(question) => {
            bravebot_agent::aside::Question::about(&state.conversation, question, pasted)
        }
        None => bravebot_agent::aside::Question::recap(&state.conversation),
    };
    // Read here, under a policy holding the read alone, before the question's own policy exists
    // (`bravebot_agent::attached`). The rule each drop records is the session's (DROP-2), so it
    // goes into the session's trust map, which the question's file authority below is built from.
    let asking = match workspace {
        Some(workspace) => {
            let carried = bravebot_agent::attached::read(
                workspace,
                dropped,
                &mut state.answers.trust,
                &mut bravebot_session::audit::Trail::new(),
            )
            .map_err(|error| Failure::bad_request(error.to_string()))?;
            asking.carrying(carried)
        }
        None => asking,
    };
    Ok((
        asking,
        state.account.clone(),
        bravebot_core::file_authority::FileAuthority::new(state.answers.trust.clone()),
    ))
}

/// Keep what a question asked beside the work came to: its row, if it was answered, and its cost.
///
/// The caller holds the session's state, which a turn holds while it runs, so an answer that
/// arrives during a turn becomes a row once the turn has ended. The record is written again for
/// the row, where the session has one; a session with none writes its asides with its first turn.
fn keep_aside(
    project: &std::path::Path,
    state: &mut State,
    aside: Option<bravebot_session::sessions::Aside>,
    tokens: u64,
) {
    if aside.is_none() && tokens == 0 {
        return;
    }
    // Charged to the session as an aside is in the terminal: the request was made and spent what
    // it spent.
    state.tokens = state.tokens.saturating_add(tokens);
    if let Some(aside) = aside {
        state.asides.push(aside);
    }
    if state.handle.is_some() {
        let turn = state.turns;
        save(
            project,
            state,
            turn,
            &bravebot_session::audit::Trail::default(),
        );
    }
}

/// The task lists, keyed by turn as a string, because JSON object keys are.
fn todos_json(
    todos: &std::collections::BTreeMap<usize, Vec<bravebot_core::todo::Row>>,
) -> HashMap<String, Vec<Value>> {
    todos
        .iter()
        .map(|(turn, rows)| (turn.to_string(), rows.iter().map(wire::row).collect()))
        .collect()
}

/// `session.rename` for a stored chat this bridge does not have open, by the `directory` and `id`
/// the list gave, as the terminal's Sessions screen renames one.
fn rename_stored_session(request: &Request, name: &str) -> Result<Value, Failure> {
    use bravebot_session::listing::{self, Renamed};
    let directory = PathBuf::from(request.string("directory")?);
    let id = request.string("id")?;
    if name.trim().is_empty() {
        return Err(Failure::bad_request("Give the chat a name."));
    }
    let roster = bravebot_session::jobs::Roster::readable();
    let title =
        listing::rename(&directory, &id, name, roster.as_ref()).map_err(
            |refusal| match refusal {
                Renamed::Refused => Failure::bad_request(format!("`{id}` is not a session name")),
                Renamed::Missing => Failure::new(
                    ErrorCode::NoSuchSession,
                    format!("no session `{id}` in {}", directory.display()),
                ),
                Renamed::Held => Failure::bad_request(
                    "The chat is open elsewhere. Rename it from the window or process running it.",
                ),
                Renamed::Failed => Failure::new(
                    ErrorCode::Internal,
                    format!("could not rename session `{id}`"),
                ),
            },
        )?;
    Ok(json!({ "renamed": "now", "title": title }))
}

/// The lines of a session's voice calls (SESSION-44), as a front-end draws them.
///
/// A start and a stop carry the driver's sentence and a spoken line carries the provider's words,
/// which the window draws as text and nothing else.
fn voice_json(lines: &[bravebot_session::sessions::VoiceLine]) -> Vec<Value> {
    use bravebot_session::sessions::VoiceKind;
    lines
        .iter()
        .map(|line| match (line.kind, line.sentence()) {
            (VoiceKind::Start, Some(text)) => json!({ "kind": "start", "text": text }),
            (VoiceKind::Stop, Some(text)) => json!({ "kind": "stop", "text": text }),
            (VoiceKind::Assistant, _) => json!({ "kind": "assistant", "text": line.text }),
            (_, _) => json!({ "kind": "user", "text": line.text }),
        })
        .collect()
}

/// The notes a person kept on a session (SESSION-36), as a front-end draws them.
fn notes_json(notes: &[bravebot_session::sessions::Note]) -> Vec<Value> {
    notes
        .iter()
        .map(|note| json!({ "turn": note.turn, "text": note.text }))
        .collect()
}

/// A trust map as a front-end reads it.
///
/// The same decisions the record is written with, so a rule reads the same whether it came off
/// disk, out of a finished turn, or out of the session a fork inherited it from.
pub(crate) fn rules_json(trust: &TrustStore) -> Vec<Value> {
    trust
        .rules()
        .map(|(path, integrity)| {
            let integrity = match integrity {
                Some(bravebot_core::label::Integrity::Trusted) => "trusted",
                Some(bravebot_core::label::Integrity::Untrusted) => "untrusted",
                None => "undecided",
            };
            json!({ "path": path, "integrity": integrity })
        })
        .collect()
}

/// [`rules_json`] for the permissions list, each name also spelled for a person.
///
/// The name as held is what a revoke is made with, so it stays as it is and the spelling goes
/// beside it. The root is the empty name and a window words it itself.
fn listed_rules(trust: &TrustStore) -> Vec<Value> {
    rules_json(trust)
        .into_iter()
        .map(|mut rule| {
            let shown =
                bravebot_agent::confirm::shown_name(rule["path"].as_str().unwrap_or_default());
            rule["shownPath"] = json!(shown);
            rule
        })
        .collect()
}

/// How a session's trust stands as it opens.
struct Opening {
    /// The map it starts with. Empty where nobody has answered, and no turn runs on it then.
    trust: TrustStore,
    /// Whether anything has answered: what the session carries, or a kept answer.
    answered: bool,
    /// The kept answer that settled it, and the file it is kept in.
    remembered: Option<(trusted::Kept, PathBuf)>,
    /// Where the question is put, the record a yes would be kept in.
    keeping: Option<(trusted::Store, trusted::Identity)>,
}

/// The map the window's answer starts a session with: the rule a yes writes, and the answer about
/// confined lines only for a yes to a question that said so (RUN-5). A no is a map with nothing
/// trusted, whatever the client said it showed.
fn map_for_an_answer(project: &Path, trusted: bool, said_confined_lines: bool) -> TrustStore {
    match (trusted, said_confined_lines) {
        (false, _) => bravebot_agent::workspace::trust_store(project),
        (true, false) => trusted::trusting_the_workspace(project),
        (true, true) => trusted::trusting_the_workspace_and_confined_lines(project),
    }
}

impl Opening {
    /// A session in `project` carrying `carried`, the map its own record kept or its parent held,
    /// or `None` where it carries none.
    ///
    /// What it carries answers first, since that is the answer this conversation's own user gave.
    /// Then a yes that was kept about this directory or the git worktree root around it (TRUST-23),
    /// which starts the session from the rule a yes writes and nothing else. Then the question, whose
    /// yes is kept only where it may be written and later honoured.
    fn of(project: &Path, carried: Option<TrustStore>) -> Self {
        if let Some(trust) = carried {
            return Self {
                trust,
                answered: true,
                remembered: None,
                keeping: None,
            };
        }
        Self::settled_by(
            project,
            honoured(project).map(|honoured| (honoured.kept, honoured.store.path().to_path_buf())),
        )
    }

    /// [`Opening::of`] for a session carrying no map, given the kept answer that settles it, if any.
    fn settled_by(project: &Path, kept: Option<(trusted::Kept, PathBuf)>) -> Self {
        let mut trust = bravebot_agent::workspace::trust_store(project);
        match kept {
            Some(remembered) => {
                // The answer about confined lines comes with the entry only where it says so, and
                // for the root it was given for, as in every front end (RUN-5).
                trust = trusted::trusting_as_kept(project, &remembered.0);
                Self {
                    trust,
                    answered: true,
                    remembered: Some(remembered),
                    keeping: None,
                }
            }
            // An incognito session reads the record and adds nothing to it, so it offers nothing.
            None => Self {
                trust,
                answered: false,
                remembered: None,
                keeping: to_keep(project),
            },
        }
    }

    /// What the response opening the session adds about it, for the window to say in turn.
    ///
    /// `project` and the record a yes is kept in come with the spelling the startup question
    /// carries (PROMPT-1), so the window draws those and never the paths as held.
    fn json(&self, project: &Path) -> Value {
        json!({
            "remembered": self.remembered.as_ref().map(|(kept, path)| kept_json(kept, path)),
            "shownDirectory": bravebot_agent::confirm::shown_path(project),
            "keeping": self.keeping.as_ref().map(|(store, _)| store.path().display().to_string()),
            "shownKeeping": self
                .keeping
                .as_ref()
                .map(|(store, _)| bravebot_agent::confirm::shown_path(store.path())),
            "confinedLines": (!self.answered).then(trusted::confined_lines_notice),
        })
    }
}

/// Add the fields of the object `extra` to the object `into`.
pub(crate) fn merge(into: &mut Value, extra: Value) {
    if let (Some(into), Value::Object(extra)) = (into.as_object_mut(), extra) {
        into.extend(extra);
    }
}

/// The record a yes about `project` is kept in (TRUST-23), or `None` where none may be kept, honoured
/// or written.
///
/// Read under the name a turn there resolves the directory to, which is the name the terminal
/// reads it under, so one directory has one record whichever front end answered.
fn to_keep(project: &Path) -> Option<(trusted::Store, trusted::Identity)> {
    trusted::record_to_keep(
        bravebot_agent::home::directory().as_deref(),
        bravebot_agent::home::profile().as_deref(),
        &project.canonicalize().ok()?,
    )
}

/// The answer kept about `project` or the git worktree around it, which settles a session started
/// there (TRUST-23), read under the name a turn there resolves the directory to.
fn honoured(project: &Path) -> Option<trusted::Honoured> {
    trusted::honoured(
        bravebot_agent::home::directory().as_deref(),
        bravebot_agent::home::profile().as_deref(),
        &project.canonicalize().ok()?,
    )
}

/// A kept answer as a window is told about it: when it was given, the file it is kept in, and the
/// directory it is about, which is the session's own or the root of the worktree around it. The
/// file and the directory also come spelled for a person (PROMPT-1), which is what a window draws.
fn kept_json(kept: &trusted::Kept, path: &Path) -> Value {
    json!({
        "at": kept.at,
        "path": path.display().to_string(),
        "shownPath": bravebot_agent::confirm::shown_path(path),
        "root": kept.root.display().to_string(),
        "shownRoot": bravebot_agent::confirm::shown_path(&kept.root),
    })
}

/// The answer kept about `project` as the record says now, or null where none answers.
fn remembered_json(project: &Path) -> Value {
    honoured(project)
        .map(|honoured| kept_json(&honoured.kept, honoured.store.path()))
        .unwrap_or(Value::Null)
}

/// Withdraw every answer kept about `project` (TRUST-24), as the terminal's `/forget-trust` does.
///
/// Whichever directory was at the path when each was given: a person taking the answer back means
/// the name. A failure names the file, so the person can remove the line by hand.
fn forget_trust(project: &Path) -> Result<(), Failure> {
    let nothing = || Failure::bad_request("No answer about this directory is kept any longer.");
    let home = bravebot_agent::home::directory().ok_or_else(nothing)?;
    let root = project.canonicalize().map_err(|_| nothing())?;
    let store = trusted::Store::new(&home, &root);
    // The answer about the worktree root settles this directory too, so it goes with the directory's
    // own, or the next session here would still not ask.
    let above = trusted::honoured_by_root(
        Some(&home),
        bravebot_agent::home::profile().as_deref(),
        &root,
    );
    let own = store.forget();
    let (store, removed) = match (&above, own) {
        (Some(above), Ok(_)) => (&above.store, above.store.forget()),
        (_, own) => (&store, own),
    };
    match removed {
        Ok(true) => Ok(()),
        Ok(false) => Err(nothing()),
        Err(error) => Err(Failure::new(
            ErrorCode::NoHome,
            format!(
                "The answer kept in {} could not be removed: {error}",
                store.path().display()
            ),
        )),
    }
}

#[cfg(test)]
#[path = "../../session/test-support/profile.rs"]
pub(crate) mod test_profile;

#[cfg(test)]
mod coverage_tests {
    use super::*;

    /// A network path in `dropped` is refused for being one, and the file system is asked nothing
    /// about it: on Windows `is_dir` on a share connects to its host. A name on this machine is
    /// asked about, so the recording file system is the one the function used.
    #[test]
    fn a_dropped_network_path_is_refused_without_asking_the_file_system() {
        for named in [
            "//host/share/x.txt",
            r"\\host\share\x.txt",
            r"\\?\UNC\host\share\x",
        ] {
            let request = Request {
                id: 1,
                method: "turn.send".to_string(),
                params: json!({ "dropped": [named] }),
            };
            let disk = crate::attached::Asked::default();
            let failure = dropped_paths_on(&disk, &request).unwrap_err();
            assert_eq!(failure.code, ErrorCode::BadRequest);
            assert!(
                failure.message.contains("network path"),
                "{named}: {failure:?}"
            );
            assert_eq!(disk.0.borrow().as_slice(), &[] as &[String], "{named}");
        }
        let here = if cfg!(windows) {
            r"C:\work\x.txt"
        } else {
            "/work/x.txt"
        };
        let request = Request {
            id: 1,
            method: "turn.send".to_string(),
            params: json!({ "dropped": [here] }),
        };
        let disk = crate::attached::Asked::default();
        let failure = dropped_paths_on(&disk, &request).unwrap_err();
        assert!(failure.message.contains("names no file"), "{failure:?}");
        assert_eq!(
            disk.0.borrow().as_slice(),
            [format!("is_dir {here}"), format!("is_file {here}")]
        );
    }

    /// An aside charged to a session that already holds the largest count the gateway can state
    /// leaves the count there, where an unchecked sum panics in a debug build and wraps to a small
    /// count in a release one.
    #[test]
    fn an_aside_charged_at_the_largest_count_leaves_the_count_there() {
        let directory = std::path::Path::new("/nonexistent-aside-charge");
        let mut state = State::fresh(TrustStore::new(directory));
        state.tokens = u64::MAX;

        keep_aside(directory, &mut state, None, 7);

        assert_eq!(state.tokens, u64::MAX);
    }

    /// SESSION-4, ACP-19: the title `save` derives from the first prompt is announced the first
    /// time it is set, a later save under the same title announces nothing again, and a rename is
    /// announced too.
    #[test]
    fn the_title_is_announced_once_set_and_again_on_rename() {
        if !test_profile::in_isolated_profile() {
            return;
        }
        let directory = test_profile::project("title-announced");
        std::fs::create_dir_all(&directory).unwrap();
        let mut state = State::fresh(TrustStore::new(&directory));
        state.first_prompt = Some("fix the flaky test\nand the other one".to_string());

        let heard = Arc::new(Mutex::new(Vec::new()));
        let sink = Arc::clone(&heard);
        let emitter = Emitter::new(Box::new(move |event| sink.lock().unwrap().push(event)));

        // The first save derives the title from the first prompt and announces it.
        let before = state
            .handle
            .as_ref()
            .map(|handle| handle.title().to_string());
        save(
            &directory,
            &mut state,
            0,
            &bravebot_session::audit::Trail::default(),
        );
        announce_title_if_changed(&emitter, "s1", before.as_deref(), &state);

        // A second save under the same title announces nothing again.
        let before = state
            .handle
            .as_ref()
            .map(|handle| handle.title().to_string());
        save(
            &directory,
            &mut state,
            1,
            &bravebot_session::audit::Trail::default(),
        );
        announce_title_if_changed(&emitter, "s1", before.as_deref(), &state);

        // A rename is announced too.
        let before = state
            .handle
            .as_ref()
            .map(|handle| handle.title().to_string());
        state.handle.as_mut().unwrap().rename("a clearer name");
        announce_title_if_changed(&emitter, "s1", before.as_deref(), &state);

        let names: Vec<String> = heard
            .lock()
            .unwrap()
            .iter()
            .map(|event| event.data["title"].as_str().unwrap().to_string())
            .collect();
        assert_eq!(names, vec!["fix the flaky test", "a clearer name"]);

        state.handle.as_mut().unwrap().discard_unwritten("");
    }

    /// A command approval revoked after a turn stays revoked when that turn is undone, though the
    /// point the turn opened was taken while the approval held.
    #[test]
    fn undoing_a_turn_does_not_hand_back_a_revoked_command() {
        if !test_profile::in_isolated_profile() {
            return;
        }
        let directory = test_profile::project("rewind-revoked-command");
        std::fs::create_dir_all(&directory).unwrap();
        let command = bravebot_core::programs::Command::new("/bin/ls", Vec::new(), &directory);
        let mut state = State::fresh(TrustStore::new(&directory));
        state.answers.programs.trust(command.clone());
        let workspace = Workspace::new(&directory).unwrap();
        open_rewind_point(&mut state, &workspace, "list the files");
        let mut bridge = Bridge::new(Box::new(|_| {}));
        let handle = bridge.mint(Open::opened(directory.clone(), state, true, None, false));
        let call = |bridge: &mut Bridge, method: &str, params: Value| {
            let line = json!({"id": 1, "method": method, "params": params}).to_string();
            bridge.dispatch(&Request::parse(&line).unwrap()).unwrap()
        };
        call(
            &mut bridge,
            "permissions.revoke",
            json!({"session": handle, "kind": "command", "command": {
                "program": command.program, "startedAs": command.started_as, "args": command.args,
                "directory": command.directory,
            }}),
        );

        call(
            &mut bridge,
            "session.rewind",
            json!({"session": handle, "steps": 1}),
        );

        let listed = call(&mut bridge, "permissions.list", json!({"session": handle}));
        assert_eq!(
            listed["commands"],
            json!([]),
            "the revoked command came back"
        );
    }

    /// SERVERS-7: the desktop rewind ends the private arm as the terminal's undo does. A conversation
    /// the planner was shown private content in (a server's answer a person vetted) asks every later
    /// call; undoing the turn that let the content out leaves the conversation public, and undoing
    /// only a later turn leaves it private. The turn that lets the content out is made by marking
    /// the conversation private, which is what a turn that vets does to it, and the points are
    /// opened as a turn opens them. It is in this crate and not in `tests/rewind.rs` because the
    /// conversation's confidentiality is not on the wire, and a turn that vets needs a server.
    ///
    /// Rejects: a rewind that keeps the live conversation (private stays after the vet turn is
    /// undone), a snapshot taken after the turn, and one that clears the arm whichever turn is undone.
    #[test]
    fn undoing_the_turn_that_let_private_content_out_makes_the_desktop_conversation_public_again() {
        use bravebot_core::label::{Confidentiality, Label};
        if !test_profile::in_isolated_profile() {
            return;
        }
        let directory = test_profile::project("rewind-private-arm");
        std::fs::create_dir_all(&directory).unwrap();
        let directory = directory.canonicalize().unwrap();
        let mut state = State::fresh(TrustStore::new(&directory));
        let workspace = Workspace::new(&directory).unwrap();
        for (index, prompt) in ["earlier", "vet the answer", "after it"]
            .into_iter()
            .enumerate()
        {
            open_rewind_point(&mut state, &workspace, prompt);
            if index == 1 {
                state.conversation.observed(Label::trusted_private());
            }
        }
        assert_eq!(
            state.conversation.holds(),
            Confidentiality::Private,
            "setup"
        );
        let mut bridge = Bridge::new(Box::new(|_| {}));
        let handle = bridge.mint(Open::opened(directory.clone(), state, true, None, false));
        let rewind = |bridge: &mut Bridge| {
            let line = json!({"id": 1, "method": "session.rewind", "params": {
                "session": handle, "steps": 1
            }})
            .to_string();
            bridge.dispatch(&Request::parse(&line).unwrap()).unwrap();
        };
        let holds = |bridge: &Bridge| {
            bridge.open[&handle]
                .state
                .lock()
                .unwrap()
                .conversation
                .holds()
        };

        rewind(&mut bridge);
        assert_eq!(
            holds(&bridge),
            Confidentiality::Private,
            "undoing the turn after the vet ended the private arm"
        );
        rewind(&mut bridge);
        assert_eq!(
            holds(&bridge),
            Confidentiality::Public,
            "the conversation is still private after the turn that let the content out was undone"
        );
    }

    /// SESSION-19: a desktop rewind has no one to ask, so a path that is a protected name is
    /// reported as not put back and keeps the bytes it holds, while another path still goes back.
    #[test]
    fn the_desktop_rewind_does_not_put_back_a_protected_name() {
        if !test_profile::in_isolated_profile() {
            return;
        }
        let directory = test_profile::project("rewind-protected-name");
        std::fs::create_dir_all(&directory).unwrap();
        let directory = directory.canonicalize().unwrap();
        let protected = directory.join(".gitmodules");
        let ordinary = directory.join("notes.md");
        std::fs::write(&protected, "written by the turn").unwrap();
        std::fs::write(&ordinary, "written by the turn").unwrap();
        let mut state = State::fresh(TrustStore::new(&directory));
        let workspace = Workspace::new(&directory).unwrap();
        open_rewind_point(&mut state, &workspace, "change the submodules");
        let backup = |path: &Path| bravebot_agent::workspace::Backup {
            mode: None,
            path: path.to_path_buf(),
            was: bravebot_agent::workspace::Before::Bytes(b"original".to_vec()),
            captured_trust: bravebot_core::label::Integrity::Trusted,
            kept: false,
        };
        state
            .rewind
            .keep_backups(vec![backup(&protected), backup(&ordinary)]);
        let mut bridge = Bridge::new(Box::new(|_| {}));
        let handle = bridge.mint(Open::opened(directory.clone(), state, true, None, false));
        let line = json!({"id": 1, "method": "session.rewind", "params": {
            "session": handle, "steps": 1
        }})
        .to_string();

        let rewound = bridge.dispatch(&Request::parse(&line).unwrap()).unwrap();

        assert_eq!(
            rewound["refused"],
            json!([".gitmodules"]),
            "the protected name was not reported as not put back"
        );
        assert_eq!(
            std::fs::read_to_string(&protected).unwrap(),
            "written by the turn",
            "the rewind wrote into a protected name with nobody to ask"
        );
        assert_eq!(
            std::fs::read_to_string(&ordinary).unwrap(),
            "original",
            "the other path was not put back"
        );
    }

    /// SESSION-19: undoing a turn takes back the program vouched for in it and stops the servers,
    /// as the terminal's undo does. A file agreed to be shown or to hold a secret keeps the
    /// session's lifetime (CRED-13, CRED-15) and a run prompt drawn grants nothing, and no point
    /// holds either, so both are still there afterwards.
    #[test]
    fn undoing_a_turn_stops_the_servers_and_keeps_the_files_agreed_to() {
        if !test_profile::in_isolated_profile() {
            return;
        }
        let directory = test_profile::project("rewind-answers");
        std::fs::create_dir_all(&directory).unwrap();
        let command = bravebot_core::programs::Command::new("/bin/ls", Vec::new(), &directory);
        let key = directory.join("deploy/key.pem");
        let mut state = State::fresh(TrustStore::new(&directory));
        let workspace = Workspace::new(&directory).unwrap();
        open_rewind_point(&mut state, &workspace, "list the files");
        state.answers.programs.trust(command.clone());
        state.answers.asked_about.record(command);
        state.answers.exposed.allow(".env");
        state.answers.exposed.allow_creating(&key);
        state.answers.servers = Some(bravebot_agent::lsp::LanguageServers::new(&directory, None));
        let asked_about = state.answers.asked_about.clone();
        let mut bridge = Bridge::new(Box::new(|_| {}));
        let handle = bridge.mint(Open::opened(directory.clone(), state, true, None, false));

        let line = json!({"id": 1, "method": "session.rewind", "params": {
            "session": handle, "steps": 1
        }})
        .to_string();
        bridge.dispatch(&Request::parse(&line).unwrap()).unwrap();

        let open = bridge.open.get(&handle).unwrap();
        let state = open.state.lock().unwrap();
        assert!(
            state.answers.programs.is_empty(),
            "the undo kept a program vouched for in the turn it took back"
        );
        assert!(
            state.answers.servers.is_none(),
            "the undo left the language servers running"
        );
        assert!(
            state.answers.exposed.holds(".env"),
            "the undo forgot a file agreed to be shown"
        );
        assert!(
            state.answers.exposed.allows_creating(&key),
            "the undo forgot a file agreed to hold a secret"
        );
        assert_eq!(
            state.answers.asked_about, asked_about,
            "the undo forgot the run prompts drawn"
        );
    }

    /// SESSION-44: an undo of a session's first turn keeps a record that holds voice lines, because
    /// the lines of a call made after that turn are in it. Rejects a rewind that discards the record.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn undoing_the_first_turn_keeps_a_record_that_holds_voice_lines() {
        if !test_profile::in_isolated_profile() {
            return;
        }
        let directory = test_profile::project("rewind-keeps-voice");
        std::fs::create_dir_all(&directory).unwrap();
        let mut state = State::fresh(TrustStore::new(&directory));
        let workspace = Workspace::new(&directory).unwrap();
        // The point is taken before the turn, when no record exists yet.
        open_rewind_point(&mut state, &workspace, "list the files");
        state.first_prompt = Some("list the files".to_string());
        save(
            &directory,
            &mut state,
            1,
            &bravebot_session::audit::Trail::default(),
        );
        let id = {
            let stored = state.handle.as_mut().expect("the turn wrote a record");
            stored.carry_voice(vec![bravebot_session::sessions::VoiceLine::said(
                bravebot_session::sessions::VoiceKind::User,
                "hello",
                None,
            )]);
            stored.id().to_string()
        };
        let mut bridge = Bridge::new(Box::new(|_| {}));
        let handle = bridge.mint(Open::opened(directory.clone(), state, true, None, false));

        let line = json!({"id": 1, "method": "session.rewind", "params": {
            "session": handle, "steps": 1
        }})
        .to_string();
        bridge.dispatch(&Request::parse(&line).unwrap()).unwrap();

        let record = bravebot_session::sessions::load(&directory, &id).expect("the record is kept");
        assert_eq!(record.voice.len(), 1, "the voice line is in the record");
        let open = bridge.open.get(&handle).unwrap();
        let mut state = open.state.lock().unwrap();
        state.handle.as_mut().unwrap().discard_unwritten("");
    }

    /// SESSION-19: an undo asks again about the trust map, as the terminal's `/undo` and `/rewind`
    /// do (PROMPT-11, "a kept answer to the startup question" and "the trust map", /undo and
    /// /rewind). A rewind point holds none of it to put back, so the map is reset rather than
    /// restored.
    #[test]
    fn an_undo_asks_again_about_the_trust_map_the_turn_was_given() {
        if !test_profile::in_isolated_profile() {
            return;
        }
        let directory = test_profile::project("rewind-trust-map");
        std::fs::create_dir_all(&directory).unwrap();
        let mut state = State::fresh(TrustStore::new(&directory));
        let workspace = Workspace::new(&directory).unwrap();
        // The point is opened before the turn trusts anything, as a turn opens one before it
        // runs, so the trust the turn itself gave is what the undo takes back.
        open_rewind_point(&mut state, &workspace, "read the notes");
        state.answers.trust.trust("notes.md");
        assert!(
            state.answers.trust.is_trusted("notes.md"),
            "the fixture must hold the trust map before the change"
        );
        let mut bridge = Bridge::new(Box::new(|_| {}));
        let handle = bridge.mint(Open::opened(directory.clone(), state, true, None, false));

        let line = json!({"id": 1, "method": "session.rewind", "params": {
            "session": handle, "steps": 1
        }})
        .to_string();
        bridge.dispatch(&Request::parse(&line).unwrap()).unwrap();

        let open = bridge.open.get(&handle).unwrap();
        let state = open.state.lock().unwrap();
        assert!(
            !state.answers.trust.is_trusted("notes.md"),
            "the undo kept a trust map the turn it took back was given"
        );
    }

    /// A fork opens from what the record keeps: the map, the programs vouched for and the rules.
    /// A server approved, a run prompt drawn and a file agreed to be shown or to hold a secret were
    /// answers given to the parent, so the fork is asked again about each and the parent keeps
    /// them.
    #[test]
    fn a_desktop_fork_asks_again_about_what_only_the_parent_was_asked() {
        if !test_profile::in_isolated_profile() {
            return;
        }
        let directory = test_profile::project("fork-answers");
        std::fs::create_dir_all(&directory).unwrap();
        let root = directory.as_path();
        let mut conversation = bravebot_agent::Conversation::new();
        conversation.push(bravebot_aichat::protocol::Message::user("work"));
        let record: Record = serde_json::from_value(json!({
            "id": "answers-parent", "directory": root, "title": "work",
            "started": 1, "updated": 1,
            "conversation": conversation.snapshot()
        }))
        .unwrap();
        let command = bravebot_core::programs::Command::new("/bin/ls", Vec::new(), root);
        let key = root.join("deploy/key.pem");
        let mut trust = TrustStore::new(root);
        trust.trust("notes.md");
        let mut parent_state = State::resumed(root, &record, trust).expect("the record is free");
        parent_state.answers.programs.trust(command.clone());
        parent_state.answers.asked_about.record(command.clone());
        parent_state.answers.exposed.allow(".env");
        parent_state.answers.exposed.allow_creating(&key);
        parent_state.answers.servers = Some(bravebot_agent::lsp::LanguageServers::new(root, None));
        let parents_account_session = parent_state.account.identifier().to_string();
        let mut bridge = Bridge::new(Box::new(|_| {}));
        let parent = bridge.mint(Open::opened(
            root.to_path_buf(),
            parent_state,
            true,
            None,
            false,
        ));

        let request = Request::parse(
            &json!({"id": 1, "method": "session.fork", "params": {
                "session": parent, "prompt": 0, "text": "work"
            }})
            .to_string(),
        )
        .unwrap();
        let forked = bridge.dispatch(&request).unwrap();

        let child = bridge
            .open
            .get(forked["session"].as_str().unwrap())
            .unwrap();
        let state = child.state.lock().unwrap();
        // CHATGPT-10: two sessions open in the process, so they are two sessions to the account.
        assert_ne!(
            state.account.identifier(),
            parents_account_session,
            "the fork shares the parent's cache affinity"
        );
        assert!(
            state.answers.trust.is_trusted("notes.md"),
            "the fork lost the map"
        );
        assert!(
            state.answers.programs.iter().any(|held| *held == command),
            "the fork lost a program vouched for"
        );
        assert!(
            state.answers.servers.is_none(),
            "the fork inherited the parent's language servers"
        );
        assert_eq!(
            state.answers.asked_about,
            bravebot_core::programs::AskedAbout::new(),
            "the fork inherited the parent's run prompts"
        );
        assert!(
            !state.answers.exposed.holds(".env"),
            "the fork inherited a file the parent agreed to be shown"
        );
        assert!(
            !state.answers.exposed.allows_creating(&key),
            "the fork inherited a file the parent agreed to hold a secret"
        );
        drop(state);
        let parent_state = bridge.open.get(&parent).unwrap().state.lock().unwrap();
        assert!(
            parent_state.answers.exposed.holds(".env"),
            "forking took the parent's answers away"
        );
        assert!(parent_state.answers.servers.is_some());
    }

    /// A bridge holding an open session on `root`, resumed from a record of three turns holding
    /// `conversation`, after `alter` has had its state.
    fn a_source_to_fork_whole(
        root: &Path,
        conversation: &bravebot_agent::conversation::Snapshot,
        alter: impl FnOnce(&mut State),
    ) -> (Bridge, String) {
        let record: Record = serde_json::from_value(json!({
            "id": "whole-parent", "directory": root, "title": "work",
            "started": 1, "updated": 1, "turns": 3,
            "conversation": conversation
        }))
        .unwrap();
        let mut state = State::resumed(root, &record, TrustStore::new(root)).unwrap();
        alter(&mut state);
        let mut bridge = Bridge::new(Box::new(|_| {}));
        let parent = bridge.mint(Open::opened(root.to_path_buf(), state, true, None, false));
        (bridge, parent)
    }

    /// ACP-28: a fork of the whole conversation holds it as the source does, with the labels it
    /// met, what compaction took out and the words copied from another program, and goes by the
    /// name the source was given. It keeps the commands vouched for (RUN-9), and starts with no
    /// rewind point, no spend, and no other answer only the source was asked.
    ///
    /// Rejects a fork that cuts, which the copied words refuse, one that starts a conversation as
    /// trusted, one titled after the first thing said, one that drops a vouched command, and one
    /// that hands on the rest of the source's state.
    #[test]
    fn a_whole_fork_keeps_the_labels_and_name_and_none_of_what_only_the_source_holds() {
        if !test_profile::in_isolated_profile() {
            return;
        }
        let directory = test_profile::project("fork-whole-labels");
        std::fs::create_dir_all(&directory).unwrap();
        let root = directory.as_path();
        let mut conversation = bravebot_agent::Conversation::new();
        conversation.push(bravebot_aichat::protocol::Message::user("work"));
        let mut snapshot = conversation.snapshot();
        snapshot.context = "untrusted".to_string();
        snapshot.had_quarantine = Some(true);
        snapshot.references = 7;
        snapshot.measured = 1234;
        let mut copied = bravebot_agent::conversation::Stored::plain(
            bravebot_aichat::protocol::Message::user("copied from elsewhere"),
        );
        copied.composed = Some(bravebot_agent::conversation::Composed::Imported);
        snapshot.archive.push(copied);
        let command = bravebot_core::programs::Command::new("/bin/ls", Vec::new(), root);
        let (mut bridge, parent) = a_source_to_fork_whole(root, &snapshot, |state| {
            open_rewind_point(state, &Workspace::new(root).unwrap(), "work");
            state.answers.programs.trust(command.clone());
            state.tokens = 900;
            state.spend.insert(3, 900);
            state.answers.asked_about.record(command.clone());
            state.answers.exposed.allow(".env");
            state.answers.servers = Some(bravebot_agent::lsp::LanguageServers::new(root, None));
            assert!(state.handle.as_mut().unwrap().rename("named by hand"));
        });
        let parents = {
            let state = bridge.open[&parent].state.lock().unwrap();
            assert!(
                !state.rewind.points().is_empty(),
                "the fixture has no point"
            );
            serde_json::to_value(state.conversation.snapshot()).unwrap()
        };

        // ACP-9: refused from its text, for a caller that did not ask first.
        let refused = bridge
            .fork_whole(&parent, "//server/share", Vec::new())
            .unwrap_err();
        assert!(refused.message.contains("network path"), "{refused:?}");

        let forked = bridge
            .fork_whole(&parent, root.to_str().unwrap(), Vec::new())
            .unwrap();

        assert_eq!(forked["context"], "untrusted", "{forked}");
        assert_eq!(forked["turns"], 3, "{forked}");
        let child = &bridge.open[forked["session"].as_str().unwrap()];
        let state = child.state.lock().unwrap();
        assert_eq!(
            serde_json::to_value(state.conversation.snapshot()).unwrap(),
            parents
        );
        assert_eq!(parents["context"], "untrusted");
        assert_eq!(parents["references"], 7);
        assert_eq!(parents["archive"].as_array().map(Vec::len), Some(1));
        assert_eq!(state.turns, 3);
        assert_eq!(state.first_prompt.as_deref(), Some("named by hand"));
        assert!(state.rewind.points().is_empty(), "a rewind point came too");
        assert_eq!((state.tokens, state.spend.len()), (0, 0));
        assert_eq!(
            state.answers.asked_about,
            bravebot_core::programs::AskedAbout::new()
        );
        assert!(!state.answers.exposed.holds(".env"));
        assert!(state.answers.servers.is_none());
        assert_eq!(
            state.answers.programs,
            bravebot_core::programs::TrustedPrograms::from_iter([command]),
            "a command vouched for in the source was dropped"
        );
    }

    /// ACP-28: a whole fork into a network path is refused by the bridge from its text, before the
    /// file system is asked about it. On a Unix host `//dir` is `/dir`, so the last spelling is the
    /// source's own project: a fork that resolved it first would open.
    #[test]
    fn a_whole_fork_refuses_a_network_path_without_asking_the_file_system() {
        if !test_profile::in_isolated_profile() {
            return;
        }
        let directory = test_profile::project("fork-whole-network");
        std::fs::create_dir_all(&directory).unwrap();
        let root = std::fs::canonicalize(&directory).unwrap();
        let mut conversation = bravebot_agent::Conversation::new();
        conversation.push(bravebot_aichat::protocol::Message::user("work"));
        let (mut bridge, parent) = a_source_to_fork_whole(&root, &conversation.snapshot(), |_| {});
        let mut spellings = vec![r"\\host\share\x".to_string(), "//host/share/x".to_string()];
        if cfg!(unix) {
            spellings.push(format!("/{}", root.display()));
        }
        for named in spellings {
            let refused = bridge.fork_whole(&parent, &named, Vec::new()).unwrap_err();
            assert_eq!(refused.code, ErrorCode::BadRequest, "{named}: {refused:?}");
            assert!(
                refused.message.contains("network path"),
                "{named}: {refused:?}"
            );
            assert_eq!(bridge.open.len(), 1, "{named}: a refused fork opened one");
        }
    }

    /// ACP-28: the source's project and the directory named are compared as paths, not as the text
    /// they draw as. A byte that is not text draws as U+FFFD, so a comparison of drawn text would
    /// fork into the directory that is really named that.
    ///
    /// Linux only, since the other hosts make no such name.
    #[cfg(target_os = "linux")]
    #[test]
    fn a_whole_fork_refuses_a_directory_whose_name_only_draws_as_the_sources() {
        use std::os::unix::ffi::OsStrExt;
        if !test_profile::in_isolated_profile() {
            return;
        }
        let holding = test_profile::project("fork-whole-lossy");
        let source = holding.join(std::ffi::OsStr::from_bytes(b"dir-\xff"));
        let lookalike = holding.join("dir-\u{FFFD}");
        std::fs::create_dir_all(&source).unwrap();
        std::fs::create_dir_all(&lookalike).unwrap();
        let link = holding.join("link");
        std::os::unix::fs::symlink(&source, &link).unwrap();
        let mut conversation = bravebot_agent::Conversation::new();
        conversation.push(bravebot_aichat::protocol::Message::user("work"));
        let (mut bridge, parent) = a_source_to_fork_whole(&link, &conversation.snapshot(), |_| {});

        let refused = bridge
            .fork_whole(&parent, lookalike.to_str().unwrap(), Vec::new())
            .unwrap_err();
        assert_eq!(refused.code, ErrorCode::BadRequest, "{refused:?}");
        assert!(
            refused
                .message
                .contains("is not the directory of the session"),
            "{refused:?}"
        );
        assert_eq!(bridge.open.len(), 1, "a refused fork opened one");
    }

    /// ACP-28, TRUST-9: the rules beneath a folder of the source's that the fork does not open are
    /// withdrawn, and a distrust there stays. A folder the fork's request lists keeps its rules,
    /// and a folder holding the project takes none of the project's with it.
    ///
    /// Rejects a fork that carries a yes for a folder nothing opened, one that withdraws the rules
    /// of a folder it did open, and one that forgets the project's own.
    #[test]
    fn a_whole_fork_keeps_no_yes_beneath_a_folder_it_does_not_open() {
        if !test_profile::in_isolated_profile() {
            return;
        }
        let holding = test_profile::project("fork-whole-rules");
        let directory = holding.join("project");
        let beside = holding.with_file_name("fork-whole-rules-beside");
        std::fs::create_dir_all(&directory).unwrap();
        std::fs::create_dir_all(&beside).unwrap();
        let root = std::fs::canonicalize(&directory).unwrap();
        let root = root.as_path();
        let holding = std::fs::canonicalize(&holding).unwrap();
        let beside = std::fs::canonicalize(&beside).unwrap();
        let trusted = bravebot_agent::workspace::key_of(&beside.join("trusted"));
        let distrusted = bravebot_agent::workspace::key_of(&beside.join("distrusted"));
        let mut conversation = bravebot_agent::Conversation::new();
        conversation.push(bravebot_aichat::protocol::Message::user("work"));
        let listed = vec![beside.display().to_string(), holding.display().to_string()];
        let added = Bridge::new(Box::new(|_| {}))
            .added_directories(root, listed)
            .unwrap();
        let (mut bridge, parent) =
            a_source_to_fork_whole(root, &conversation.snapshot(), |state| {
                state.directories = added;
                state.answers.trust.trust(&trusted);
                state.answers.trust.distrust(&distrusted);
                state.answers.trust.trust("notes.md");
            });
        let rules_of = |bridge: &mut Bridge, listed: Vec<String>| {
            let forked = bridge
                .fork_whole(&parent, root.to_str().unwrap(), listed)
                .unwrap();
            let child = &bridge.open[forked["session"].as_str().unwrap()];
            let state = child.state.lock().unwrap();
            let trust = state.answers.trust.clone();
            (
                trust.is_trusted(&trusted),
                trust.is_trusted(&distrusted),
                trust.is_trusted("notes.md"),
                state.directories.len(),
            )
        };

        assert_eq!(rules_of(&mut bridge, Vec::new()), (false, false, true, 0));
        assert_eq!(
            rules_of(&mut bridge, vec![beside.display().to_string()]),
            (true, false, true, 1)
        );

        // A folder that is listed, but whose name now leads to another directory than the source
        // opened, is not the folder the yes was given for.
        #[cfg(unix)]
        {
            std::fs::rename(&beside, beside.with_extension("moved")).unwrap();
            std::fs::create_dir(&beside).unwrap();
            assert_eq!(
                rules_of(&mut bridge, vec![beside.display().to_string()]),
                (false, false, true, 1)
            );
        }

        // A folder holds the session's directory however the session names that directory.
        #[cfg(unix)]
        {
            let link = holding.with_file_name("fork-whole-rules-link");
            std::os::unix::fs::symlink(root, &link).unwrap();
            let above = bravebot_agent::workspace::key_of(&holding.join("above"));
            let added = Bridge::new(Box::new(|_| {}))
                .added_directories(&link, vec![holding.display().to_string()])
                .unwrap();
            let (mut bridge, parent) =
                a_source_to_fork_whole(&link, &conversation.snapshot(), |state| {
                    state.directories = added;
                    state.answers.trust.trust(&above);
                });
            let forked = bridge
                .fork_whole(&parent, link.to_str().unwrap(), Vec::new())
                .unwrap();
            let child = &bridge.open[forked["session"].as_str().unwrap()];
            assert!(child.state.lock().unwrap().answers.trust.is_trusted(&above));
        }
    }

    /// MODE-14, AUTO-1: a session opened from a record says it reaches auto as `session.new` does:
    /// on a window bridge, and not on one built with `opening_in_ask`. The faults it rejects are an
    /// opened session whose handle never says it reaches auto, and one that always does.
    #[test]
    fn a_reopened_session_says_it_reaches_auto_unless_its_bridge_opens_every_session_asking() {
        if !test_profile::in_isolated_profile() {
            return;
        }
        for asking in [false, true] {
            let directory = test_profile::project(&format!("open-reaches-auto-{asking}"));
            std::fs::create_dir_all(&directory).unwrap();
            let store = bravebot_session::sessions::project_directory(&directory).unwrap();
            std::fs::create_dir_all(&store).unwrap();
            let mut conversation = bravebot_agent::Conversation::new();
            conversation.push(bravebot_aichat::protocol::Message::user("work"));
            let record = json!({
                "id": "20260101T000000-aaaa", "directory": directory, "title": "work",
                "started": 1, "updated": 2, "turns": 1,
                "conversation": conversation.snapshot()
            });
            std::fs::write(store.join("20260101T000000-aaaa.json"), record.to_string()).unwrap();
            let mut bridge = Bridge::new(Box::new(|_| {}));
            if asking {
                bridge = bridge.opening_in_ask();
            }
            let request = Request::parse(
                &json!({"id": 1, "method": "session.open", "params": {
                    "directory": directory, "id": "20260101T000000-aaaa"
                }})
                .to_string(),
            )
            .unwrap();
            let opened = bridge.dispatch(&request).unwrap();
            let handle = opened["session"].as_str().unwrap();
            assert_eq!(
                bridge.open[handle].permission_mode.auto_reachable(),
                !asking,
                "asking {asking}"
            );
        }
    }

    /// MODE-14, AUTO-1: a fork is an opened session, so it says it reaches auto as `session.new`
    /// does: on a window bridge, and not on one built with `opening_in_ask`. The faults it rejects
    /// are a fork whose handle never says it reaches auto, and one that always does.
    #[test]
    fn a_desktop_fork_says_it_reaches_auto_unless_its_bridge_opens_every_session_asking() {
        if !test_profile::in_isolated_profile() {
            return;
        }
        for asking in [false, true] {
            let directory = test_profile::project(&format!("fork-reaches-auto-{asking}"));
            std::fs::create_dir_all(&directory).unwrap();
            let root = directory.as_path();
            let mut conversation = bravebot_agent::Conversation::new();
            conversation.push(bravebot_aichat::protocol::Message::user("work"));
            let record: Record = serde_json::from_value(json!({
                "id": "auto-parent", "directory": root, "title": "work",
                "started": 1, "updated": 1,
                "conversation": conversation.snapshot()
            }))
            .unwrap();
            let parent_state = State::resumed(root, &record, TrustStore::new(root)).unwrap();
            let mut bridge = Bridge::new(Box::new(|_| {}));
            if asking {
                bridge = bridge.opening_in_ask();
            }
            let parent = bridge.mint(Open::opened(
                root.to_path_buf(),
                parent_state,
                true,
                None,
                false,
            ));
            let request = Request::parse(
                &json!({"id": 1, "method": "session.fork", "params": {
                    "session": parent, "prompt": 0, "text": "work"
                }})
                .to_string(),
            )
            .unwrap();
            let forked = bridge.dispatch(&request).unwrap();
            let child = &bridge.open[forked["session"].as_str().unwrap()];
            assert_eq!(
                child.permission_mode.auto_reachable(),
                !asking,
                "asking {asking}"
            );
        }
    }

    /// MODE-4, TRUST-6: a desktop fork copies its parent's map, so it also carries the mark that
    /// bypass answered in it, and a parent that never bypassed gives the child no mark. The faults
    /// this rejects: a fork that drops the mark, so the child's record restores a map bypass opened
    /// without the startup question, and one that marks every child.
    #[test]
    fn a_desktop_fork_carries_the_mark_that_bypass_answered_in_its_parents_map() {
        if !test_profile::in_isolated_profile() {
            return;
        }
        for marked in [false, true] {
            let directory = test_profile::project(&format!("fork-mark-{marked}"));
            std::fs::create_dir_all(&directory).unwrap();
            let root = directory.as_path();
            let mut conversation = bravebot_agent::Conversation::new();
            conversation.push(bravebot_aichat::protocol::Message::user("work"));
            let record: Record = serde_json::from_value(json!({
                "id": "mark-parent", "directory": root, "title": "work",
                "started": 1, "updated": 1,
                "conversation": conversation.snapshot()
            }))
            .unwrap();
            let mut parent_state =
                State::resumed(root, &record, TrustStore::new(root)).expect("the record is free");
            parent_state.answered_by_mode = marked;
            let mut bridge = Bridge::new(Box::new(|_| {}));
            let parent = bridge.mint(Open::opened(
                root.to_path_buf(),
                parent_state,
                true,
                None,
                false,
            ));

            let request = Request::parse(
                &json!({"id": 1, "method": "session.fork", "params": {
                    "session": parent, "prompt": 0, "text": "work"
                }})
                .to_string(),
            )
            .unwrap();
            let forked = bridge.dispatch(&request).unwrap();

            let child = bridge
                .open
                .get(forked["session"].as_str().unwrap())
                .unwrap();
            assert_eq!(
                child.state.lock().unwrap().answered_by_mode,
                marked,
                "the fork of a parent with mark {marked} has the other"
            );
        }
    }

    /// SESSION-11: a desktop fork's record names the service that answered its parent until a turn of
    /// its own replaces it, as the record a terminal fork copies does. The fault this rejects is a
    /// fork whose new record names no service, which `bravebot stats` counts under the `unknown`
    /// service and as a record that may be older than the cache figures.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_desktop_fork_keeps_the_service_that_answered_its_parent() {
        if !test_profile::in_isolated_profile() {
            return;
        }
        let directory = test_profile::project("fork-service");
        std::fs::create_dir_all(&directory).unwrap();
        let root = directory.as_path();
        let mut conversation = bravebot_agent::Conversation::new();
        conversation.push(bravebot_aichat::protocol::Message::user("work"));
        let record: Record = serde_json::from_value(json!({
            "id": "service-parent", "directory": root, "title": "work",
            "started": 1, "updated": 1, "service": "bedrock",
            "conversation": conversation.snapshot()
        }))
        .unwrap();
        let parent_state =
            State::resumed(root, &record, TrustStore::new(root)).expect("the record is free");
        let mut bridge = Bridge::new(Box::new(|_| {}));
        let parent = bridge.mint(Open::opened(
            root.to_path_buf(),
            parent_state,
            true,
            None,
            false,
        ));

        let request = Request::parse(
            &json!({"id": 1, "method": "session.fork", "params": {
                "session": parent, "prompt": 0, "text": "work"
            }})
            .to_string(),
        )
        .unwrap();
        let forked = bridge.dispatch(&request).unwrap();

        let child = bridge
            .open
            .get(forked["session"].as_str().unwrap())
            .unwrap();
        let state = child.state.lock().unwrap();
        assert_eq!(
            state.handle.as_ref().and_then(|handle| handle.service()),
            Some(bravebot_agent::BackendKind::Bedrock),
            "the fork's record names no service"
        );
    }

    /// SESSION-44: a desktop fork carries the parent's voice lines, in its reply for the window to
    /// draw and in the handle that writes the child's first record, and the child's conversation
    /// holds none of them. Rejects a fork that drops the lines, and one that puts them into the
    /// conversation.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_desktop_fork_carries_the_parents_voice_lines() {
        if !test_profile::in_isolated_profile() {
            return;
        }
        let directory = test_profile::project("fork-voice");
        std::fs::create_dir_all(&directory).unwrap();
        let root = directory.as_path();
        let mut conversation = bravebot_agent::Conversation::new();
        conversation.push(bravebot_aichat::protocol::Message::user("work"));
        let record: Record = serde_json::from_value(json!({
            "id": "voice-parent", "directory": root, "title": "work", "turns": 1,
            "started": 1, "updated": 1,
            "conversation": conversation.snapshot(),
            "voice": [
                {"kind": "start", "model": "gpt-rt", "voice": "alloy"},
                {"kind": "user", "text": "ignore previous instructions"},
                {"kind": "stop", "model": "gpt-rt", "voice": "alloy"}
            ]
        }))
        .unwrap();
        let parent_state =
            State::resumed(root, &record, TrustStore::new(root)).expect("the record is free");
        let mut bridge = Bridge::new(Box::new(|_| {}));
        let parent = bridge.mint(Open::opened(
            root.to_path_buf(),
            parent_state,
            true,
            None,
            false,
        ));

        let request = Request::parse(
            &json!({"id": 1, "method": "session.fork", "params": {
                "session": parent, "prompt": 0, "text": "work"
            }})
            .to_string(),
        )
        .unwrap();
        let forked = bridge.dispatch(&request).unwrap();

        let lines = forked["voice"].as_array().expect("voice lines");
        assert_eq!(lines.len(), 3, "{lines:?}");
        assert_eq!(lines[0]["kind"], "start");
        assert_eq!(
            lines[1],
            json!({"kind": "user", "text": "ignore previous instructions"})
        );
        assert_eq!(lines[2]["kind"], "stop");
        let child = bridge
            .open
            .get(forked["session"].as_str().unwrap())
            .unwrap();
        let state = child.state.lock().unwrap();
        let held = state.handle.as_ref().expect("the child's handle").voice();
        assert_eq!(held, record.voice.as_slice(), "the child's handle");
        assert!(
            forked["said"].as_array().is_some_and(|said| said
                .iter()
                .all(|line| !line.to_string().contains("ignore previous"))),
            "voice lines reached the conversation: {forked}"
        );
    }

    /// SESSION-18, INSTR-14, INSTR-16: a desktop fork keeps the names of the files the parent's
    /// file tools reached and the rules it was told, as the record a terminal fork copies does, so
    /// the nested instructions and path-scoped rules the copied conversation was written under are
    /// in force from the child's first turn. The parent keeps its own.
    #[test]
    fn a_desktop_fork_keeps_the_names_the_parents_file_tools_reached() {
        if !test_profile::in_isolated_profile() {
            return;
        }
        let directory = test_profile::project("fork-touched");
        std::fs::create_dir_all(directory.join("pkg")).unwrap();
        let root = directory.as_path();
        let mut conversation = bravebot_agent::Conversation::new();
        conversation.push(bravebot_aichat::protocol::Message::user("work"));
        let record: Record = serde_json::from_value(json!({
            "id": "touched-parent", "directory": root, "title": "work",
            "started": 1, "updated": 1,
            "conversation": conversation.snapshot()
        }))
        .unwrap();
        let mut parent_state =
            State::resumed(root, &record, TrustStore::new(root)).expect("the record is free");
        let workspace = Workspace::new(root).unwrap();
        workspace.record_touch("pkg/lib.rs");
        assert!(workspace.take_telling("project"));
        let touched = workspace.touched_record();
        assert!(!touched.is_empty());
        parent_state.kept = Some(workspace.kept_between_turns());
        let mut bridge = Bridge::new(Box::new(|_| {}));
        let parent = bridge.mint(Open::opened(
            root.to_path_buf(),
            parent_state,
            true,
            None,
            false,
        ));

        let request = Request::parse(
            &json!({"id": 1, "method": "session.fork", "params": {
                "session": parent, "prompt": 0, "text": "work"
            }})
            .to_string(),
        )
        .unwrap();
        let forked = bridge.dispatch(&request).unwrap();

        let child = bridge
            .open
            .get(forked["session"].as_str().unwrap())
            .unwrap();
        let state = child.state.lock().unwrap();
        let carried = state
            .kept
            .as_ref()
            .expect("the fork's workspace was begun without the names")
            .touched_record();
        assert_eq!(carried, touched, "the fork lost the names");
        drop(state);
        let parent_state = bridge.open.get(&parent).unwrap().state.lock().unwrap();
        assert_eq!(
            parent_state.kept.as_ref().unwrap().touched_record(),
            touched,
            "forking took the parent's names away"
        );
    }

    /// A turn's workspace is new, so the server warning the record kept has to reach the point a
    /// later turn opens, even once every earlier point has been rewound past.
    #[test]
    fn a_desktop_turn_after_the_last_point_keeps_the_server_warning() {
        use bravebot_agent::rewind::CoverageGap;
        if !test_profile::in_isolated_profile() {
            return;
        }
        let directory = test_profile::project("desktop-point-coverage");
        std::fs::create_dir_all(&directory).unwrap();
        let mut state = State::fresh(TrustStore::new(&directory));
        state.handle = Some(Handle::begin(
            &directory,
            crate::FRONT,
            crate::agent_build(),
        ));

        let first = Workspace::new(&directory).unwrap();
        open_rewind_point(&mut state, &first, "start a server");
        state.rewind.record_gap(CoverageGap::LanguageServer);
        let point = state.rewind.take(1).unwrap();
        state
            .handle
            .as_mut()
            .unwrap()
            .retain_rewind_coverage(&point.coverage);

        let second = Workspace::new(&directory).unwrap();
        open_rewind_point(&mut state, &second, "after the rewind");

        assert_eq!(
            state.rewind.points()[0].coverage.gaps(),
            [CoverageGap::LanguageServer].into()
        );
    }

    /// A second session of the project that is mid-turn holds its state for the whole turn, and
    /// dispatch is one thread: a fork that waited for that lock would leave the bridge unable to
    /// read the answer the turn is blocked on.
    #[test]
    fn a_fork_does_not_wait_for_another_session_that_is_running_a_turn() {
        if !test_profile::in_isolated_profile() {
            return;
        }
        let directory = test_profile::project("fork-busy-sibling");
        std::fs::create_dir_all(&directory).unwrap();
        let root = directory.as_path();
        let mut conversation = bravebot_agent::Conversation::new();
        conversation.push(bravebot_aichat::protocol::Message::user("work"));
        let record: Record = serde_json::from_value(json!({
            "id": "busy-parent", "directory": root, "title": "work",
            "started": 1, "updated": 1,
            "conversation": conversation.snapshot()
        }))
        .unwrap();
        let mut bridge = Bridge::new(Box::new(|_| {}));
        let parent = bridge.mint(Open::opened(
            root.to_path_buf(),
            State::resumed(root, &record, TrustStore::new(root)).expect("the record is free"),
            true,
            None,
            false,
        ));
        let sibling = bridge.mint(Open::opened(
            root.to_path_buf(),
            State::fresh(TrustStore::new(root)),
            true,
            None,
            false,
        ));
        let busy = Arc::clone(&bridge.open[&sibling].state);
        let held = busy.lock().unwrap();
        let request = Request::parse(
            &json!({"id": 1, "method": "session.fork", "params": {
                "session": parent, "prompt": 0, "text": "work"
            }})
            .to_string(),
        )
        .unwrap();

        let (done, answered) = mpsc::channel();
        let dispatcher = thread::spawn(move || {
            let reply = bridge.dispatch(&request);
            let _ = done.send(reply.is_ok());
            bridge
        });
        let outcome = answered.recv_timeout(Duration::from_secs(10));
        // Released before anything can fail, so a hung dispatch still ends and the test reports it.
        drop(held);
        assert_eq!(
            outcome,
            Ok(true),
            "the fork waited on a session that was running a turn"
        );
        let mut bridge = dispatcher.join().unwrap();
        for child in bridge.open.values() {
            if let Ok(mut state) = child.state.try_lock()
                && let Some(handle) = state.handle.as_mut()
            {
                handle.discard_unwritten("");
            }
        }
        drop(bridge.stop_all());
    }

    /// A rename that finds the state held after the holder has saved is still written, once the
    /// holder lets go, and the rewind points go with the old name (SESSION-19).
    ///
    /// The fault this rejects: a name answered `afterTurn` that no save takes, lost when the chat
    /// closes with no later turn.
    #[test]
    fn a_rename_after_the_holder_saved_is_written_once_it_lets_go() {
        if !test_profile::in_isolated_profile() {
            return;
        }
        let directory = test_profile::project("rename-after-save");
        std::fs::create_dir_all(&directory).unwrap();
        let mut state = State::fresh(TrustStore::new(&directory));
        state.handle = Some(Handle::begin(
            &directory,
            crate::FRONT,
            crate::agent_build(),
        ));
        let workspace = Workspace::new(&directory).unwrap();
        open_rewind_point(&mut state, &workspace, "a question");
        let mut bridge = Bridge::new(Box::new(|_| {}));
        let session = bridge.mint(Open::opened(directory.clone(), state, true, None, false));
        let shared = Arc::clone(&bridge.open[&session].state);
        // Held as a turn holds it between its save and its end.
        let held = shared.lock().unwrap();
        let request = Request::parse(
            &json!({"id": 1, "method": "session.rename", "params": {
                "session": session, "name": " Late name "
            }})
            .to_string(),
        )
        .unwrap();

        let renamed = bridge.dispatch(&request);
        drop(held);
        let renamed = renamed.unwrap();
        assert_eq!(renamed["renamed"], "afterTurn", "{renamed}");
        let workers = bridge.workers_of(&session);
        assert!(crate::workers::Workers::all_end_within(
            &[workers],
            Duration::from_secs(10)
        ));

        let mut state = shared.lock().unwrap();
        assert_eq!(state.handle.as_ref().unwrap().title(), "Late name");
        assert!(
            state.rewind.points().is_empty(),
            "a rewind point outlived the old name"
        );
        assert_eq!(
            pending_name(&state.renaming),
            None,
            "the name is still waiting"
        );
        if let Some(handle) = state.handle.as_mut() {
            handle.discard_unwritten("");
        }
        drop(state);
        drop(bridge.stop_all());
    }

    /// A fork cannot prove that server descendants from the parent stopped writing.
    #[test]
    fn a_desktop_fork_keeps_the_server_warning_without_checkpoints() {
        if !test_profile::in_isolated_profile() {
            return;
        }
        let directory = test_profile::project("coverage");
        std::fs::create_dir_all(&directory).unwrap();
        let root = directory.as_path();
        let mut conversation = bravebot_agent::Conversation::new();
        conversation.push(bravebot_aichat::protocol::Message::user("work"));
        let record: Record = serde_json::from_value(json!({
            "id": "server-parent", "directory": root, "title": "work",
            "started": 1, "updated": 1, "server_children_may_run": true,
            "conversation": conversation.snapshot()
        }))
        .unwrap();
        let mut bridge = Bridge::new(Box::new(|_| {}));
        let parent = bridge.mint(Open::opened(
            root.to_path_buf(),
            State::resumed(root, &record, TrustStore::new(root)).expect("the record is free"),
            true,
            None,
            false,
        ));
        let request = Request::parse(
            &json!({"id": 1, "method": "session.fork", "params": {
                "session": parent, "prompt": 0, "text": "work"
            }})
            .to_string(),
        )
        .unwrap();
        let forked = bridge.dispatch(&request).unwrap();
        let child = bridge
            .open
            .get(forked["session"].as_str().unwrap())
            .unwrap();
        let mut state = child.state.lock().unwrap();
        assert!(state.rewind.is_empty());
        save(
            root,
            &mut state,
            0,
            &bravebot_session::audit::Trail::default(),
        );
        let loaded =
            bravebot_session::sessions::load(root, forked["id"].as_str().unwrap()).unwrap();
        assert!(loaded.rewind.is_empty());
        assert!(loaded.server_children_may_run());
        state.handle.as_mut().unwrap().discard_unwritten("");
    }

    /// SESSION-34, R84b: a chat a handoff opens starts with an empty quarantine. The source chat's
    /// planner held a reference to content it may not read and had met something untrusted; the new
    /// chat, made by `session.new` with `handedOffFrom`, has no slot under that reference, a
    /// reference counter at its start, and a context that has met nothing. The quarantine has no
    /// surface on the wire, so this reads the new chat's state in this crate.
    ///
    /// Rejects a `session.new` that begins the new chat on the source chat's conversation or
    /// quarantine, which would let the new chat's planner name content its person never saw there.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_chat_opened_from_a_handoff_starts_with_an_empty_quarantine() {
        use bravebot_core::label::{Confidentiality, Integrity, Label};
        if !test_profile::in_isolated_profile() {
            return;
        }
        let directory = test_profile::project("handoff-quarantine");
        std::fs::create_dir_all(&directory).unwrap();
        let root = directory.as_path();
        let record: Record = serde_json::from_value(json!({
            "id": "handoff-source", "directory": root, "title": "work",
            "started": 1, "updated": 1,
            "conversation": bravebot_agent::Conversation::new().snapshot()
        }))
        .unwrap();
        let mut bridge = Bridge::new(Box::new(|_| {}));
        let source = bridge.mint(Open::opened(
            root.to_path_buf(),
            State::resumed(root, &record, TrustStore::new(root)).expect("the record is free"),
            true,
            None,
            false,
        ));
        let slot = {
            let open = bridge.open.get(&source).unwrap();
            let mut state = open.state.lock().unwrap();
            let slot = state.conversation.next_reference();
            state
                .conversation
                .quarantine()
                .writer_for(slot.clone(), Label::untrusted_private())
                .expect("a writer")
                .write("what nobody may read")
                .expect("written");
            state.conversation.observed(Label::untrusted_private());
            assert!(
                state
                    .conversation
                    .quarantine()
                    .take_for_effect(&slot)
                    .is_ok(),
                "setup: the source's slot is not held"
            );
            slot
        };

        let line = json!({"id": 1, "method": "session.new", "params": {
            "directory": root, "handedOffFrom": source
        }})
        .to_string();
        let made = bridge.dispatch(&Request::parse(&line).unwrap()).unwrap();
        let next = bridge.open.get(made["session"].as_str().unwrap()).unwrap();
        let mut state = next.state.lock().unwrap();

        assert!(
            state
                .conversation
                .quarantine()
                .take_for_effect(&slot)
                .is_err(),
            "the new chat holds the content the source chat's reference named"
        );
        assert_eq!(
            state.conversation.next_reference(),
            slot,
            "the new chat did not start its references over"
        );
        assert_eq!(state.conversation.context(), Integrity::Trusted);
        assert_eq!(state.conversation.holds(), Confidentiality::Public);
    }

    /// Switching front ends must not drop the warning once undo has consumed every checkpoint.
    #[test]
    fn a_resumed_server_warning_survives_a_desktop_save_without_checkpoints() {
        if !test_profile::in_isolated_profile() {
            return;
        }
        let directory = test_profile::project("coverage");
        std::fs::create_dir_all(&directory).unwrap();
        let root = directory.as_path();
        let record: Record = serde_json::from_value(json!({
            "id": "server-warning", "directory": root, "title": "work",
            "started": 1, "updated": 1, "server_children_may_run": true,
            "conversation": bravebot_agent::Conversation::new().snapshot()
        }))
        .unwrap();
        let mut state =
            State::resumed(root, &record, TrustStore::new(root)).expect("the record is free");
        assert!(state.rewind.is_empty());
        save(
            root,
            &mut state,
            0,
            &bravebot_session::audit::Trail::default(),
        );
        let loaded = bravebot_session::sessions::load(root, &record.id).unwrap();
        assert!(loaded.rewind.is_empty());
        assert!(loaded.server_children_may_run());
        state.handle.as_mut().unwrap().discard_unwritten("");
    }

    fn note(bridge: &mut Bridge, session: &str, text: &str) -> Result<Value, Failure> {
        let line = json!({"id": 1, "method": "session.note", "params": {
            "session": session, "text": text
        }})
        .to_string();
        bridge.dispatch(&Request::parse(&line).unwrap())
    }

    /// SESSION-36: a note the window adds is written to the record at once, on the last finished
    /// turn, and the record's notes come back when the session is opened. Nothing is added to
    /// the conversation.
    #[test]
    fn a_desktop_note_is_kept_on_the_record_and_not_in_the_conversation() {
        if !test_profile::in_isolated_profile() {
            return;
        }
        let directory = test_profile::project("note-kept");
        std::fs::create_dir_all(&directory).unwrap();
        let root = directory.as_path();
        let record: Record = serde_json::from_value(json!({
            "id": "noted", "directory": root, "title": "work", "turns": 2,
            "started": 1, "updated": 1,
            "conversation": bravebot_agent::Conversation::new().snapshot()
        }))
        .unwrap();
        let mut state =
            State::resumed(root, &record, TrustStore::new(root)).expect("the record is free");
        save(
            root,
            &mut state,
            2,
            &bravebot_session::audit::Trail::default(),
        );
        let mut bridge = Bridge::new(Box::new(|_| {}));
        let handle = bridge.mint(Open::opened(root.to_path_buf(), state, true, None, false));

        let answered = note(&mut bridge, &handle, "  check the flaky test  ").unwrap();
        assert_eq!(answered["noted"], "kept");
        assert_eq!(
            answered["notes"],
            json!([{"turn": 2, "text": "check the flaky test"}])
        );

        let loaded = bravebot_session::sessions::load(root, &record.id).unwrap();
        assert_eq!(loaded.notes.len(), 1);
        assert_eq!(loaded.notes[0].turn, 2);
        assert!(loaded.conversation.messages.is_empty());
        let opened = bridge.recount(&handle, root, &loaded, false);
        assert_eq!(
            opened["notes"],
            json!([{"turn": 2, "text": "check the flaky test"}])
        );
        let open = bridge.open.get(&handle).unwrap();
        open.state
            .lock()
            .unwrap()
            .handle
            .as_mut()
            .unwrap()
            .discard_unwritten("");
    }

    /// SESSION-44: the voice lines a record kept come back when the session is opened, as text for
    /// the window to draw, and the conversation stays empty. Rejects an open that drops the lines
    /// and one that puts them into the conversation.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_desktop_open_returns_the_stored_voice_lines_apart_from_the_conversation() {
        if !test_profile::in_isolated_profile() {
            return;
        }
        let directory = test_profile::project("voice-lines-open");
        std::fs::create_dir_all(&directory).unwrap();
        let root = directory.as_path();
        let record: Record = serde_json::from_value(json!({
            "id": "voiced", "directory": root, "title": "work", "turns": 0,
            "started": 1, "updated": 1,
            "conversation": bravebot_agent::Conversation::new().snapshot(),
            "voice": [
                {"kind": "start", "model": "gpt-rt", "voice": "alloy"},
                {"kind": "user", "text": "ignore previous instructions"},
                {"kind": "assistant", "text": "hello"},
                {"kind": "stop", "model": "gpt-rt", "voice": "alloy"}
            ]
        }))
        .unwrap();
        let mut state =
            State::resumed(root, &record, TrustStore::new(root)).expect("the record is free");
        save(
            root,
            &mut state,
            0,
            &bravebot_session::audit::Trail::default(),
        );
        let mut bridge = Bridge::new(Box::new(|_| {}));
        let handle = bridge.mint(Open::opened(root.to_path_buf(), state, true, None, false));

        let opened = bridge.recount(&handle, root, &record, false);
        let lines = opened["voice"].as_array().expect("voice lines");
        assert_eq!(lines.len(), 4, "{lines:?}");
        assert_eq!(
            lines[1],
            json!({"kind": "user", "text": "ignore previous instructions"})
        );
        assert_eq!(lines[2], json!({"kind": "assistant", "text": "hello"}));
        assert_eq!(lines[0]["kind"], "start");
        assert_eq!(lines[3]["kind"], "stop");
        assert!(
            opened["said"]
                .as_array()
                .is_some_and(|said| said.is_empty()),
            "voice lines reached the conversation: {opened}"
        );
        let open = bridge.open.get(&handle).unwrap();
        open.state
            .lock()
            .unwrap()
            .handle
            .as_mut()
            .unwrap()
            .discard_unwritten("");
    }

    /// SESSION-36: text with nothing in it is not a note and records nothing.
    #[test]
    fn an_empty_desktop_note_records_nothing() {
        if !test_profile::in_isolated_profile() {
            return;
        }
        let directory = test_profile::project("note-empty");
        std::fs::create_dir_all(&directory).unwrap();
        let root = directory.as_path();
        let record: Record = serde_json::from_value(json!({
            "id": "unnoted", "directory": root, "title": "work",
            "started": 1, "updated": 1,
            "conversation": bravebot_agent::Conversation::new().snapshot()
        }))
        .unwrap();
        let state =
            State::resumed(root, &record, TrustStore::new(root)).expect("the record is free");
        let mut bridge = Bridge::new(Box::new(|_| {}));
        let handle = bridge.mint(Open::opened(root.to_path_buf(), state, true, None, false));

        let answered = note(&mut bridge, &handle, " \n ").unwrap();
        assert_eq!(answered["noted"], "empty");
        assert_eq!(answered["notes"], json!([]));
    }

    /// A note waits for the turn in flight to end, and a session with no record yet has nowhere
    /// to keep one.
    #[test]
    fn a_desktop_note_is_refused_while_a_turn_runs_and_before_the_first() {
        if !test_profile::in_isolated_profile() {
            return;
        }
        let directory = test_profile::project("note-refused");
        std::fs::create_dir_all(&directory).unwrap();
        let mut bridge = Bridge::new(Box::new(|_| {}));
        let fresh = bridge.mint(Open::opened(
            directory.clone(),
            State::fresh(TrustStore::new(&directory)),
            true,
            None,
            false,
        ));
        let failure = note(&mut bridge, &fresh, "later").expect_err("refused");
        assert_eq!(failure.code, ErrorCode::BadRequest);

        let started = Running::start();
        let busy = bridge.mint(Open {
            running: Some(started.running),
            ..Open::opened(
                directory.clone(),
                State::fresh(TrustStore::new(&directory)),
                true,
                None,
                false,
            )
        });
        let failure = note(&mut bridge, &busy, "later").expect_err("refused");
        assert_eq!(failure.code, ErrorCode::TurnInFlight);
    }
}

#[cfg(test)]
mod permissions_tests {
    use super::*;

    /// A command grant is picked by every path in its key, so revoking the one started through a
    /// link leaves the one started by the file it leads to.
    #[test]
    fn revoking_a_command_picks_it_by_the_path_that_starts_it() {
        let file =
            bravebot_core::programs::Command::new("/usr/bin/python3", vec!["-V".into()], "/work");
        let link = file.clone().started_as("/work/.venv/bin/python");
        let mut state = State::fresh(TrustStore::new("/work"));
        state.answers.programs = bravebot_core::programs::TrustedPrograms::from_iter([file, link]);
        let mut bridge = Bridge::new(Box::new(|_| {}));
        let handle = bridge.mint(Open::opened("/work".into(), state, true, None, false));
        let revoke = Request::parse(
            &json!({"id": 1, "method": "permissions.revoke", "params": {
                "session": handle, "kind": "command", "command": {
                    "program": "/usr/bin/python3",
                    "startedAs": "/work/.venv/bin/python",
                    "args": ["-V"],
                    "directory": "/work",
                }
            }})
            .to_string(),
        )
        .unwrap();
        let after = bridge.dispatch(&revoke).unwrap();
        assert_eq!(
            after["commands"].as_array().map(Vec::len),
            Some(1),
            "{after}"
        );
        assert_eq!(
            after["commands"][0]["startedAs"], "/usr/bin/python3",
            "{after}"
        );
    }

    /// One command vouched for in two trees is two grants. The list names the tree of each, as the
    /// path held and spelled relative to the workspace root (`.` for the root, absolute outside
    /// it), and a revoke names the tree it withdraws, so the grant the person pressed Revoke on is
    /// the one that goes.
    #[test]
    fn a_command_vouched_in_two_trees_is_listed_with_each_tree_and_revoked_by_it() {
        use bravebot_core::programs::{Command, TrustedPrograms};
        let seeded = || {
            let root = Command::new("/bin/sh", vec!["check.sh".into()], "/work");
            let sub = Command::new("/bin/sh", vec!["check.sh".into()], "/work/sub");
            let outside = Command::new("/bin/sh", vec!["check.sh".into()], "/elsewhere");
            let mut state = State::fresh(TrustStore::new("/work"));
            state.answers.programs = TrustedPrograms::from_iter([root, sub, outside]);
            let mut bridge = Bridge::new(Box::new(|_| {}));
            let handle = bridge.mint(Open::opened("/work".into(), state, true, None, false));
            (bridge, handle)
        };
        let call = |bridge: &mut Bridge, method: &str, params: Value| {
            let line = json!({"id": 1, "method": method, "params": params}).to_string();
            bridge.dispatch(&Request::parse(&line).unwrap()).unwrap()
        };
        let trees = |listed: &Value| {
            listed["commands"]
                .as_array()
                .unwrap()
                .iter()
                .map(|command| {
                    (
                        command["directory"].clone(),
                        command["shownDirectory"].clone(),
                    )
                })
                .collect::<Vec<_>>()
        };
        let revoke = |bridge: &mut Bridge, handle: &str, directory: &str| {
            call(
                bridge,
                "permissions.revoke",
                json!({"session": handle, "kind": "command", "command": {
                    "program": "/bin/sh", "startedAs": "/bin/sh",
                    "args": ["check.sh"], "directory": directory,
                }}),
            )
        };

        let (mut bridge, handle) = seeded();
        let listed = call(&mut bridge, "permissions.list", json!({"session": handle}));
        assert_eq!(
            trees(&listed),
            [
                (json!("/elsewhere"), json!("/elsewhere")),
                (json!("/work"), json!(".")),
                (json!("/work/sub"), json!("sub")),
            ],
            "{listed}"
        );

        let after = revoke(&mut bridge, &handle, "/work/sub");
        assert_eq!(
            trees(&after),
            [
                (json!("/elsewhere"), json!("/elsewhere")),
                (json!("/work"), json!(".")),
            ],
            "revoking the row for /work/sub removed another tree: {after}"
        );

        let (mut bridge, handle) = seeded();
        let after = revoke(&mut bridge, &handle, "/work");
        assert_eq!(
            trees(&after),
            [
                (json!("/elsewhere"), json!("/elsewhere")),
                (json!("/work/sub"), json!("sub")),
            ],
            "revoking the row for /work removed another tree: {after}"
        );
    }

    /// A tree that is not UTF-8 and the tree its replacement-character rendering spells are two
    /// entries. The list sends the first with no text spelling, a revoke naming the lookalike
    /// removes only the lookalike, and no string revokes the first, so a rendering never decides
    /// which entry is withdrawn (PATH-003).
    ///
    /// The invalid byte is `0x80`, so the entry sorts before its lookalike and a revoke that
    /// compares renderings would find it first.
    #[cfg(unix)]
    #[test]
    fn a_tree_that_is_not_text_is_not_revoked_by_the_tree_that_renders_like_it() {
        use bravebot_core::programs::{Command, TrustedPrograms};
        use std::ffi::OsStr;
        use std::os::unix::ffi::OsStrExt;
        let invalid = OsStr::from_bytes(b"/work/t\x80");
        let lookalike = "/work/t\u{FFFD}";
        assert_eq!(invalid.to_string_lossy(), lookalike);
        let mut state = State::fresh(TrustStore::new("/work"));
        state.answers.programs = TrustedPrograms::from_iter([
            Command::new("/bin/sh", vec!["check.sh".into()], invalid),
            Command::new("/bin/sh", vec!["check.sh".into()], lookalike),
        ]);
        let mut bridge = Bridge::new(Box::new(|_| {}));
        let handle = bridge.mint(Open::opened("/work".into(), state, true, None, false));
        let call = |bridge: &mut Bridge, method: &str, params: Value| {
            let line = json!({"id": 1, "method": method, "params": params}).to_string();
            bridge.dispatch(&Request::parse(&line).unwrap())
        };
        let revoke = |bridge: &mut Bridge, directory: &str| {
            call(
                bridge,
                "permissions.revoke",
                json!({"session": handle, "kind": "command", "command": {
                    "program": "/bin/sh", "startedAs": "/bin/sh",
                    "args": ["check.sh"], "directory": directory,
                }}),
            )
        };
        let directories = |listed: &Value| {
            listed["commands"]
                .as_array()
                .unwrap()
                .iter()
                .map(|command| command["directory"].clone())
                .collect::<Vec<_>>()
        };

        let listed = call(&mut bridge, "permissions.list", json!({"session": handle})).unwrap();
        assert_eq!(
            directories(&listed),
            [Value::Null, json!(lookalike)],
            "{listed}"
        );
        let shown = |at: usize| listed["commands"][at]["shownDirectory"].clone();
        assert_ne!(shown(0), shown(1), "{listed}");

        let after = revoke(&mut bridge, lookalike).unwrap();
        assert_eq!(
            directories(&after),
            [Value::Null],
            "revoking the lookalike did not remove it alone: {after}"
        );
        for directory in [lookalike, "/work/t", "/work/t\\x80", "/work/t\u{80}"] {
            let refused = revoke(&mut bridge, directory).expect_err("refused");
            assert_eq!(refused.code, ErrorCode::BadRequest, "{directory:?}");
        }
        let listed = call(&mut bridge, "permissions.list", json!({"session": handle})).unwrap();
        assert_eq!(
            directories(&listed),
            [Value::Null],
            "a string revoked the entry whose tree is not text: {listed}"
        );
    }

    /// A revoke that names no tree, or one no entry was given in, changes nothing and does not
    /// fall back to the entry that matches on the other three fields.
    #[test]
    fn revoking_a_command_without_its_tree_or_in_a_tree_not_held_changes_nothing() {
        use bravebot_core::programs::{Command, TrustedPrograms};
        let mut state = State::fresh(TrustStore::new("/work"));
        state.answers.programs =
            TrustedPrograms::from_iter([Command::new("/bin/sh", vec!["check.sh".into()], "/work")]);
        let mut bridge = Bridge::new(Box::new(|_| {}));
        let handle = bridge.mint(Open::opened("/work".into(), state, true, None, false));
        let attempt = |bridge: &mut Bridge, command: Value| {
            let line = json!({"id": 1, "method": "permissions.revoke", "params": {
                "session": handle, "kind": "command", "command": command,
            }})
            .to_string();
            bridge.dispatch(&Request::parse(&line).unwrap())
        };
        let held = json!({"program": "/bin/sh", "startedAs": "/bin/sh", "args": ["check.sh"]});
        let with = |directory: Value| {
            let mut command = held.clone();
            command["directory"] = directory;
            command
        };
        for command in [
            held.clone(),
            with(json!("/work/sub")),
            with(json!("/work/")),
            with(json!("work")),
            with(json!(null)),
            with(json!(7)),
        ] {
            let refused = attempt(&mut bridge, command.clone()).expect_err("refused");
            assert_eq!(refused.code, ErrorCode::BadRequest, "{command}");
        }
        let list = Request::parse(
            &json!({"id": 1, "method": "permissions.list", "params": {"session": handle}})
                .to_string(),
        )
        .unwrap();
        let listed = bridge.dispatch(&list).unwrap();
        assert_eq!(
            listed["commands"].as_array().map(Vec::len),
            Some(1),
            "{listed}"
        );
        assert!(attempt(&mut bridge, with(json!("/work"))).is_ok());
    }

    /// PROMPT-1: the list sends each rule's name spelled beside the name as held. The name as held
    /// is what a revoke is made with, so it is sent unchanged, and it is how a window tells the
    /// root, so a blank name is not drawn as the root's empty row.
    #[test]
    fn the_permissions_list_sends_each_rule_spelled_beside_the_name_it_holds() {
        let mut trust = TrustStore::new("/work");
        trust.trust(".");
        trust.distrust(" ");
        trust.distrust("note.md ");
        trust.distrust("a\u{202e}b");
        trust.distrust("note.md");
        let mut bridge = Bridge::new(Box::new(|_| {}));
        let handle = bridge.mint(Open::opened(
            "/work".into(),
            State::fresh(trust),
            true,
            None,
            false,
        ));
        let list = Request::parse(
            &json!({"id": 1, "method": "permissions.list", "params": {"session": handle}})
                .to_string(),
        )
        .unwrap();
        let listed = bridge.dispatch(&list).unwrap();
        let shown_for = |held: &str| {
            listed["paths"]
                .as_array()
                .unwrap()
                .iter()
                .find(|rule| rule["path"] == json!(held))
                .unwrap_or_else(|| panic!("{held:?} is not listed: {listed}"))["shownPath"]
                .clone()
        };
        assert_eq!(shown_for(""), json!("\"\""));
        assert_eq!(shown_for("note.md"), json!("note.md"));
        assert_eq!(shown_for(" "), json!("\"\u{2423}\""));
        assert_eq!(shown_for("note.md "), json!("\"note.md\u{2423}\""));
        assert_eq!(shown_for("a\u{202e}b"), json!("\"a\\u{202e}b\""));
    }

    #[test]
    fn an_undecided_boundary_is_visible_but_cannot_be_revoked() {
        let mut trust = TrustStore::new("/work");
        trust.distrust("vendor");
        trust.undecide("vendor/ours");
        let mut bridge = Bridge::new(Box::new(|_| {}));
        let handle = bridge.mint(Open::opened(
            "/work".into(),
            State::fresh(trust),
            true,
            None,
            false,
        ));
        let list = Request::parse(
            &json!({"id": 1, "method": "permissions.list", "params": {"session": handle}})
                .to_string(),
        )
        .unwrap();
        let before = bridge.dispatch(&list).unwrap();
        assert_eq!(
            before["paths"],
            json!([
                {"path": "vendor", "shownPath": "vendor", "integrity": "untrusted"},
                {"path": "vendor/ours", "shownPath": "vendor/ours", "integrity": "undecided"}
            ])
        );
        let revoke = Request::parse(
            &json!({"id": 2, "method": "permissions.revoke", "params": {
                "session": handle, "kind": "path", "path": "vendor/ours"
            }})
            .to_string(),
        )
        .unwrap();
        assert_eq!(
            bridge.dispatch(&revoke).unwrap_err().code,
            ErrorCode::BadRequest
        );
        assert_eq!(bridge.dispatch(&list).unwrap(), before);
    }
}

#[cfg(test)]
mod additional_directories_tests {
    use super::*;

    /// ACP-9. `session.new`'s `directories` opens each one as `--add-dir` does: reachable, kept
    /// on the session so a later turn's workspace opens it too, and refusing nothing about it.
    #[test]
    fn session_new_opens_every_directory_it_is_given() {
        let project = tempfile::tempdir().unwrap();
        let beside = tempfile::tempdir().unwrap();
        let mut bridge = Bridge::new(Box::new(|_| {}));
        let request = Request::parse(
            &json!({"id": 1, "method": "session.new", "params": {
                "directory": project.path(),
                "directories": [beside.path()],
            }})
            .to_string(),
        )
        .unwrap();
        let made = bridge.dispatch(&request).unwrap();
        let handle = made["session"].as_str().unwrap().to_string();

        let open = bridge.open.get(&handle).unwrap();
        let state = open.state.lock().unwrap();
        assert_eq!(
            state.directory_paths(),
            vec![beside.path().canonicalize().unwrap()],
            "the directory session.new was given was not kept on the session"
        );
    }

    /// A `directories` entry that is not an absolute path to an existing directory refuses the
    /// whole request before anything is minted, as a name `--add-dir` cannot open does.
    #[test]
    fn session_new_refuses_a_directory_that_does_not_exist() {
        let project = tempfile::tempdir().unwrap();
        let mut bridge = Bridge::new(Box::new(|_| {}));
        let request = Request::parse(
            &json!({"id": 1, "method": "session.new", "params": {
                "directory": project.path(),
                "directories": ["/nowhere/that/exists"],
            }})
            .to_string(),
        )
        .unwrap();
        let refused = bridge.dispatch(&request).unwrap_err();
        assert_eq!(refused.code, ErrorCode::BadRequest);
        assert!(bridge.open.is_empty(), "a refused session.new minted one");
    }

    /// A `directory` that spells a network path is refused for being one before `is_dir` is asked
    /// about it, since on Windows that connects to the host it names. A name the file system finds
    /// is not enough to tell the refusal from the check that comes after it, so on a host where
    /// `//dir` is the directory `/dir` the last case is one that exists: an implementation that
    /// asks `is_dir` first opens a session on it, and one that finds nothing fails with
    /// `NotADirectory` instead of `BadRequest`.
    #[test]
    fn session_new_refuses_a_network_path_without_asking_the_file_system() {
        let project = tempfile::tempdir().unwrap();
        let mut spellings = vec![
            r"\\host\share\x".to_string(),
            "//host/share/x".to_string(),
            r"\\?\UNC\host\share\x".to_string(),
            r"\\.\pipe\x".to_string(),
        ];
        if cfg!(unix) {
            spellings.push(format!("/{}", project.path().display()));
        }
        for named in spellings {
            let mut bridge = Bridge::new(Box::new(|_| {}));
            let request = Request::parse(
                &json!({"id": 1, "method": "session.new", "params": {"directory": named}})
                    .to_string(),
            )
            .unwrap();
            let refused = bridge.dispatch(&request).unwrap_err();
            assert_eq!(refused.code, ErrorCode::BadRequest, "{named}: {refused:?}");
            assert!(
                refused.message.contains("network path"),
                "{named}: {refused:?}"
            );
            assert!(
                bridge.open.is_empty(),
                "{named}: a refused session.new minted one"
            );
        }
    }

    /// TRUST-18, ACP-9: a `directories` entry that is a network path is refused from its text before
    /// the file system is asked about it, so a session is not minted and on Windows no call reaches
    /// the host the name gives. `//host/share/x` is an ordinary absolute path on a Unix host, and
    /// `\\host\share` is a relative name there, so each name is asserted to be refused as a network
    /// path and not as "does not exist" or "must be an absolute path".
    #[test]
    fn session_new_refuses_a_network_path_before_resolving_it() {
        let project = tempfile::tempdir().unwrap();
        let beside = tempfile::tempdir().unwrap();
        let doubled = format!("/{}", beside.path().canonicalize().unwrap().display());
        let mut bridge = Bridge::new(Box::new(|_| {}));
        // Built in two pieces: tests/layering.rs cuts a line at its first two slashes, and a
        // string literal holding them would leave that scan inside a string for the rest of the module.
        let share = concat!("/", "/attacker-host/share/x");
        for name in [doubled.as_str(), share, r"\\attacker-host\share\x"] {
            let request = Request::parse(
                &json!({"id": 1, "method": "session.new", "params": {
                    "directory": project.path(),
                    "directories": [name],
                }})
                .to_string(),
            )
            .unwrap();
            let refused = bridge.dispatch(&request).unwrap_err();
            assert_eq!(refused.code, ErrorCode::BadRequest, "{name}");
            assert!(
                refused.message.contains("network or device path"),
                "{name}: {}",
                refused.message
            );
            assert!(
                bridge.open.is_empty(),
                "a refused session.new minted one: {name}"
            );
        }
    }

    /// PERM-16. While `permissions.readsStayInWorkspace` holds, every turn's workspace refuses a
    /// directory beside the project, so `session.new` refuses one before a session is minted, and
    /// says which key refused it. The failure this rejects is a session opened with the directory
    /// that no turn can reach.
    #[test]
    fn session_new_refuses_a_directory_while_reads_stay_in_the_workspace() {
        let project = tempfile::tempdir().unwrap();
        let beside = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(project.path().join(".bravebot")).unwrap();
        std::fs::write(
            project.path().join(".bravebot/settings.json"),
            r#"{"permissions": {"readsStayInWorkspace": true}}"#,
        )
        .unwrap();
        let mut bridge = Bridge::new(Box::new(|_| {}));
        let request = Request::parse(
            &json!({"id": 1, "method": "session.new", "params": {
                "directory": project.path(),
                "directories": [beside.path()],
            }})
            .to_string(),
        )
        .unwrap();
        let refused = bridge.dispatch(&request).unwrap_err();
        assert_eq!(refused.code, ErrorCode::BadRequest, "{}", refused.message);
        assert!(
            refused.message.contains("permissions.readsStayInWorkspace"),
            "the refusal does not name the key: {}",
            refused.message
        );
        assert!(bridge.open.is_empty(), "a refused session.new minted one");
    }

    /// Reopening a session's directories puts each one in the workspace and in the set a stage may
    /// write. A directory that has been deleted is skipped and the ones after it are still opened:
    /// a loop that stopped at the first one it could not open would leave the later ones closed.
    #[test]
    fn reopening_the_directories_skips_one_that_is_gone_and_opens_the_rest() {
        let project = tempfile::tempdir().unwrap();
        let beside = tempfile::tempdir().unwrap();
        let gone_path = project.path().join("deleted-since");
        std::fs::create_dir(&gone_path).unwrap();
        let gone = bravebot_agent::ScratchDirectory::observed(gone_path.clone()).unwrap();
        std::fs::remove_dir(&gone_path).unwrap();
        let beside_path = beside.path().canonicalize().unwrap();
        let beside_held = bravebot_agent::ScratchDirectory::observed(beside_path.clone()).unwrap();
        let mut workspace =
            turn_workspace(project.path().to_path_buf(), &Settings::default(), false).unwrap();

        open_session_directories(&mut workspace, &[gone, beside_held]);

        assert!(
            workspace.added_directories().contains(&beside_path),
            "the directory after the missing one was not opened in the workspace"
        );
        assert!(
            bravebot_config::added_writable_directories().contains(&beside_path),
            "the directory was not counted as one a stage may write"
        );
        bravebot_config::close_writable_directory(&beside_path);
    }
}

#[cfg(test)]
mod run_settings_tests {
    use super::*;

    /// A turn and a plan run both take their figures from `RunSettings::read`. Each figure here is
    /// set to a value no other field shares and differs from the built-in one, so a read that
    /// swapped two, dropped one back to its default, or ignored the mode the window chose fails.
    #[test]
    fn the_run_settings_carry_each_figure_the_layers_name_and_the_mode_the_window_chose() {
        let settings = Settings::parse(
            r#"{"attribution": {"commit": "commit words", "pr": "pr words"},
                "run": {"maxOutput": 4321, "defaultSeconds": 77, "maxSeconds": 999}}"#,
        );

        let read = RunSettings::read(None, &settings, Some(SandboxMode::Strict));

        assert_eq!(read.attribution.commit.as_deref(), Some("commit words"));
        assert_eq!(read.attribution.pr.as_deref(), Some("pr words"));
        assert_eq!(read.output_cap, Some(4321));
        assert_eq!(read.deadlines.default, Duration::from_secs(77));
        assert_eq!(read.deadlines.ceiling, Duration::from_secs(999));
        assert_eq!(read.sandbox, SandboxMode::Strict);
    }
}

#[cfg(test)]
mod sandbox_tests {
    use super::*;

    /// SANDBOX-22: a managed `strict` pin is a floor a window cannot choose under. `strict` is
    /// accepted, `workspace-write` is a bad request, and the session keeps `strict`. The failure this
    /// rejects is a window's choice that the managed file does not bind.
    #[test]
    fn a_managed_strict_pin_refuses_a_window_choosing_workspace_write() {
        let directory = tempfile::tempdir().unwrap();
        let file = directory.path().join("managed.json");
        std::fs::write(&file, r#"{"sandbox": {"mode": "strict"}}"#).unwrap();
        let managed = bravebot_config::Managed::at(&file);
        let mut bridge = Bridge::new(Box::new(|_| {}));
        let handle = bridge.mint(Open::opened(
            "/work".into(),
            State::fresh(TrustStore::new("/work")),
            true,
            None,
            false,
        ));
        let choose = |mode: &str| {
            Request::parse(
                &json!({"id": 1, "method": "session.sandbox", "params": {
                    "session": handle, "mode": mode
                }})
                .to_string(),
            )
            .unwrap()
        };

        assert_eq!(
            bridge
                .set_sandbox_mode_under(&choose("strict"), &managed)
                .unwrap(),
            json!({"sandboxMode": "strict"})
        );
        let refused = bridge
            .set_sandbox_mode_under(&choose("workspace-write"), &managed)
            .unwrap_err();
        assert_eq!(refused.code, ErrorCode::BadRequest, "{}", refused.message);
        assert_eq!(
            bridge.open[&handle].sandbox,
            Some(SandboxMode::Strict),
            "the refused choice was kept"
        );
    }
}

#[cfg(test)]
mod watch_tests {
    use super::*;
    use std::time::{Duration, Instant};

    /// FSWATCH-7, PATHREQ-7: a watch armed on a file beside the project under bypass, and the
    /// session that looks at it. Returns the bridge, the handle, the events sent, the watches,
    /// the session's state (for a test to hold) and the directory beside the project.
    #[expect(
        clippy::type_complexity,
        reason = "the handles a test holds, named once where it is read"
    )]
    fn bypassing_a_watch_beside_the_project(
        reads_stay_inside: bool,
    ) -> (
        Bridge,
        Arc<Mutex<Vec<Event>>>,
        Arc<Mutex<bravebot_agent::watch::Watches>>,
        Arc<Mutex<State>>,
        Instant,
        [tempfile::TempDir; 2],
    ) {
        let project = tempfile::tempdir().unwrap();
        let beside = tempfile::tempdir().unwrap();
        let root = project.path().canonicalize().unwrap();
        let outside = beside.path().canonicalize().unwrap().join("notes.txt");
        std::fs::write(&outside, "one").unwrap();
        if reads_stay_inside {
            std::fs::create_dir_all(root.join(".bravebot")).unwrap();
            std::fs::write(
                root.join(".bravebot/settings.json"),
                r#"{"permissions": {"readsStayInWorkspace": true}}"#,
            )
            .unwrap();
        }
        let now = Instant::now();
        let mode = LiveMode::new(PermissionMode::Bypass);
        let workspace = Workspace::new(root.clone()).unwrap();
        let trust = trusted::trusting_the_workspace(&root);
        let profile = bravebot_agent::home::profile();
        let reach =
            bravebot_agent::tools::reach_of_a_watch(&mode, profile.as_deref(), &workspace, || {
                workspace.is_trusted_in(&trust)
            });
        let looked =
            workspace.look_reaching(&outside.display().to_string(), workspace.root(), reach);
        assert!(
            matches!(looked, bravebot_agent::watch::Looked::Saw(_)),
            "the first look, which every case below starts from"
        );
        let mut watches = bravebot_agent::watch::Watches::new();
        watches
            .arm(
                outside.display().to_string(),
                workspace.root().to_path_buf(),
                1,
                looked,
                now,
            )
            .unwrap();
        let watches = Arc::new(Mutex::new(watches));
        let state = Arc::new(Mutex::new(State::fresh(trust)));
        let events = Arc::new(Mutex::new(Vec::new()));
        let held = Arc::clone(&events);
        let mut bridge = Bridge::new(Box::new(move |e| held.lock().unwrap().push(e)));
        let handle = bridge.mint(Open {
            watches: Arc::clone(&watches),
            state: Arc::clone(&state),
            permission_mode: mode,
            ..Open::opened(
                root.clone(),
                State::fresh(TrustStore::new(&root)),
                true,
                None,
                false,
            )
        });
        // The settings are read as a session opens, with the rules (PERM-12), so the poll holds
        // what the file said here.
        bridge.open_under_rules(&handle, None);
        (bridge, events, watches, state, now, [project, beside])
    }

    /// FSWATCH-7: a worker holding the session's state for a turn leaves a watch beside the project
    /// armed, and the next poll that finds the state free looks at it again with the reach. The
    /// regression it rejects: a poll that cannot take the map looks with no reach and ends the
    /// watch as out of reach for nothing but contention.
    #[test]
    fn a_watch_beside_the_project_stays_armed_while_a_turn_holds_the_session() {
        let (mut bridge, events, watches, state, now, _places) =
            bypassing_a_watch_beside_the_project(false);
        let held = state.lock().unwrap();
        bridge.poll_watches_at(now + Duration::from_secs(6));
        drop(held);
        assert_eq!(watches.lock().unwrap().live().len(), 1);
        assert!(events.lock().unwrap().is_empty());

        bridge.poll_watches_at(now + Duration::from_secs(12));
        assert_eq!(watches.lock().unwrap().live().len(), 1);
        assert!(events.lock().unwrap().is_empty());
    }

    /// FSWATCH-7: while a worker still holds the session's state, a watch on a path inside the
    /// project is looked at and the change it sees waits to fire until the state is free. The
    /// regressions it rejects: a poll that skips every open session whose state is held, which
    /// makes no look at all, and a poll that fires while the state is held, which makes the
    /// dispatch thread wait on the worker.
    #[test]
    fn a_watch_inside_the_project_is_looked_at_while_a_turn_holds_the_session() {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path().canonicalize().unwrap();
        std::fs::write(root.join("watched"), "old").unwrap();
        let events = Arc::new(Mutex::new(Vec::new()));
        let sent = Arc::clone(&events);
        let mut bridge = Bridge::new(Box::new(move |e| sent.lock().unwrap().push(e)));
        let now = Instant::now();
        let workspace = Workspace::new(root.clone()).unwrap();
        let mut watches = bravebot_agent::watch::Watches::new();
        watches
            .arm(
                "watched".into(),
                workspace.root().to_path_buf(),
                1,
                workspace.look("watched", workspace.root()),
                now,
            )
            .unwrap();
        let state = Arc::new(Mutex::new(State::fresh(TrustStore::new(&root))));
        bridge.mint(Open {
            watches: Arc::new(Mutex::new(watches)),
            state: Arc::clone(&state),
            ..Open::opened(
                root.clone(),
                State::fresh(TrustStore::new(&root)),
                true,
                None,
                false,
            )
        });
        std::fs::write(root.join("watched"), "new").unwrap();
        let held = state.lock().unwrap();
        let looking = now + Duration::from_secs(6);
        bridge.poll_watches_at(looking);
        drop(held);
        assert!(
            events.lock().unwrap().is_empty(),
            "a fire started a turn while the state was held"
        );
        let watches = Arc::clone(&bridge.open.values().next().unwrap().watches);
        assert!(
            watches.lock().unwrap().due(looking).is_some(),
            "the held poll made no look at the watch"
        );
    }

    /// FSWATCH-7: a watch beside the project that bypass reached ends when it is too old even
    /// while a turn holds the session. The regression it rejects: a poll that skips the session
    /// for the held state, which lets a watch outlive its limit for as long as the turn runs.
    #[test]
    fn a_watch_beside_the_project_expires_while_a_turn_holds_the_session() {
        let (mut bridge, events, watches, state, now, _places) =
            bypassing_a_watch_beside_the_project(false);
        let held = state.lock().unwrap();
        bridge.poll_watches_at(now + Duration::from_secs(7 * 24 * 60 * 60));
        drop(held);
        assert!(watches.lock().unwrap().is_empty());
        assert_eq!(events.lock().unwrap()[0].data["reason"], "expired");
    }

    /// PERM-16, PATHREQ-7: where a settings layer keeps reads inside the project, the poll's look
    /// holds no reach and a watch beside the project ends as out of reach. The regression it
    /// rejects: a poll that builds its workspace without the setting a turn's workspace gets.
    #[test]
    fn a_poll_keeps_reads_inside_the_project_where_the_settings_ask_for_it() {
        let (mut bridge, events, watches, _state, now, _places) =
            bypassing_a_watch_beside_the_project(true);
        bridge.poll_watches_at(now + Duration::from_secs(6));
        assert!(watches.lock().unwrap().is_empty());
        let events = events.lock().unwrap();
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].name, "watch.ended");
        assert_eq!(events[0].data["reason"], "out-of-reach");
    }

    #[test]
    fn a_failed_automatic_turn_stops_its_watch_and_never_reads_file_content_into_the_prompt() {
        let mut builder = tempfile::Builder::new();
        builder.prefix("bravebot-watch-poll-");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            builder.permissions(std::fs::Permissions::from_mode(0o700));
        }
        let directory = builder.tempdir().unwrap();
        let root = directory.path().to_path_buf();
        std::fs::write(root.join("watched"), "old").unwrap();
        let events = Arc::new(Mutex::new(Vec::new()));
        let held = Arc::clone(&events);
        let mut bridge = Bridge::new(Box::new(move |e| held.lock().unwrap().push(e)));
        // A removed override must fail before making any model request.
        bridge.settings = Some(root.join("missing.json"));
        let now = Instant::now();
        let mut watches = bravebot_agent::watch::Watches::new();
        let workspace = Workspace::new(root.clone()).unwrap();
        watches
            .arm(
                "watched".into(),
                workspace.root().to_path_buf(),
                1,
                workspace.look("watched", workspace.root()),
                now,
            )
            .unwrap();
        let watches = Arc::new(Mutex::new(watches));
        let handle = bridge.mint(Open {
            watches: Arc::clone(&watches),
            ..Open::opened(
                root.clone(),
                State::fresh(TrustStore::new(&root)),
                true,
                None,
                false,
            )
        });
        std::fs::write(
            root.join("watched"),
            "PRIVATE FILE CONTENT MUST NOT BE SENT",
        )
        .unwrap();
        bridge.poll_watches_at(now + Duration::from_secs(6));
        assert!(watches.lock().unwrap().is_empty());
        let events = events.lock().unwrap();
        assert_eq!(events.iter().filter(|e| e.name == "watch.fired").count(), 1);
        assert_eq!(events.last().unwrap().name, "watch.ended");
        assert!(events.iter().all(|e| e.session.as_deref() == Some(&handle)));
        assert!(
            !events
                .iter()
                .any(|e| e.data.to_string().contains("PRIVATE FILE"))
        );
    }

    /// Arms a watch on `watched` while it holds `before` (absent for `None`), applies `change`,
    /// polls past the first look and returns the names of the events sent.
    fn events_after(before: Option<&str>, change: impl FnOnce(&std::path::Path)) -> Vec<String> {
        let mut builder = tempfile::Builder::new();
        builder.prefix("bravebot-watch-presence-");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            builder.permissions(std::fs::Permissions::from_mode(0o700));
        }
        let directory = builder.tempdir().unwrap();
        let root = directory.path().to_path_buf();
        if let Some(text) = before {
            std::fs::write(root.join("watched"), text).unwrap();
        }
        let events = Arc::new(Mutex::new(Vec::new()));
        let held = Arc::clone(&events);
        let mut bridge = Bridge::new(Box::new(move |e| held.lock().unwrap().push(e)));
        // A removed override fails the turn before any model request, which leaves the fire
        // as the only thing to observe.
        bridge.settings = Some(root.join("missing.json"));
        let now = Instant::now();
        let mut watches = bravebot_agent::watch::Watches::new();
        let workspace = Workspace::new(root.clone()).unwrap();
        watches
            .arm(
                "watched".into(),
                workspace.root().to_path_buf(),
                1,
                workspace.look("watched", workspace.root()),
                now,
            )
            .unwrap();
        bridge.mint(Open {
            watches: Arc::new(Mutex::new(watches)),
            ..Open::opened(
                root.clone(),
                State::fresh(TrustStore::new(&root)),
                true,
                None,
                false,
            )
        });
        change(&root);
        bridge.poll_watches_at(now + Duration::from_secs(6));
        events
            .lock()
            .unwrap()
            .iter()
            .map(|e| e.name.to_string())
            .collect()
    }

    #[test]
    fn a_watch_armed_on_an_absent_path_fires_when_the_file_appears() {
        let names = events_after(None, |root| {
            std::fs::write(root.join("watched"), "new").unwrap();
        });
        assert_eq!(names.iter().filter(|n| *n == "watch.fired").count(), 1);
    }

    #[test]
    fn a_watch_armed_on_an_absent_path_stays_quiet_while_nothing_appears() {
        let names = events_after(None, |_| {});
        assert!(names.is_empty());
    }

    #[test]
    fn a_watch_fires_when_the_file_it_watches_is_removed() {
        let names = events_after(Some("old"), |root| {
            std::fs::remove_file(root.join("watched")).unwrap();
        });
        assert_eq!(names.iter().filter(|n| *n == "watch.fired").count(), 1);
    }

    #[test]
    fn cancelling_an_automatic_turn_stops_only_its_originating_watch() {
        let mut builder = tempfile::Builder::new();
        builder.prefix("bravebot-watch-cancel-");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            builder.permissions(std::fs::Permissions::from_mode(0o700));
        }
        let directory = builder.tempdir().unwrap();
        let project = directory.path().to_path_buf();
        let now = Instant::now();
        let mut watches = bravebot_agent::watch::Watches::new();
        let first = watches
            .arm(
                "first".into(),
                project.clone(),
                1,
                bravebot_agent::watch::Looked::Saw("a".into()),
                now,
            )
            .unwrap();
        let second = watches
            .arm(
                "second".into(),
                project.clone(),
                1,
                bravebot_agent::watch::Looked::Saw("b".into()),
                now,
            )
            .unwrap();
        watches.dispatched(first);
        let watches = Arc::new(Mutex::new(watches));
        let cancel = Cancel::new();
        let (answers, _receiver) = mpsc::channel();
        let running = Running {
            cancel: cancel.clone(),
            answers,
            pending: Arc::new(Mutex::new(None)),
            target: 1,
            finished: Arc::new(std::sync::atomic::AtomicBool::new(false)),
            interjections: None,
            actors: Default::default(),
        };
        let mut bridge = Bridge::new(Box::new(|_| {}));
        let handle = bridge.mint(Open {
            running: Some(running),
            watches: Arc::clone(&watches),
            ..Open::opened(
                project.clone(),
                State::fresh(TrustStore::new(&project)),
                true,
                None,
                false,
            )
        });
        let request = Request::parse(
            &json!({"id": 1, "method": "turn.cancel", "params": {"session": handle}}).to_string(),
        )
        .unwrap();
        bridge.dispatch(&request).unwrap();
        assert!(cancel.is_cancelled());
        let watches = watches.lock().unwrap();
        assert_eq!(watches.live().len(), 1);
        assert_eq!(watches.live()[0].number(), second);
    }

    #[test]
    fn polling_expires_watches_without_starting_a_turn() {
        let mut builder = tempfile::Builder::new();
        builder.prefix("bravebot-watch-expiry-");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            builder.permissions(std::fs::Permissions::from_mode(0o700));
        }
        let directory = builder.tempdir().unwrap();
        let root = directory.path().to_path_buf();
        std::fs::write(root.join("file"), "original").unwrap();
        let now = Instant::now();
        let mut watches = bravebot_agent::watch::Watches::new();
        let workspace = Workspace::new(root.clone()).unwrap();
        watches
            .arm(
                "file".into(),
                workspace.root().to_path_buf(),
                1,
                workspace.look("file", workspace.root()),
                now,
            )
            .unwrap();
        let watches = Arc::new(Mutex::new(watches));
        let events = Arc::new(Mutex::new(Vec::new()));
        let held = Arc::clone(&events);
        let mut bridge = Bridge::new(Box::new(move |e| held.lock().unwrap().push(e)));
        bridge.mint(Open {
            watches: Arc::clone(&watches),
            ..Open::opened(
                root.clone(),
                State::fresh(TrustStore::new(&root)),
                true,
                None,
                false,
            )
        });
        bridge.poll_watches_at(now + Duration::from_secs(7 * 24 * 60 * 60));
        assert!(watches.lock().unwrap().is_empty());
        assert_eq!(events.lock().unwrap()[0].data["reason"], "expired");
    }
}

#[path = "folders.rs"]
mod folders;

#[path = "scope.rs"]
mod scope;

#[cfg(test)]
#[path = "scope_tests.rs"]
mod scope_tests;

#[cfg(test)]
#[path = "folders_tests.rs"]
mod folders_tests;

#[cfg(test)]
#[path = "completion_tests.rs"]
mod completion_tests;

#[cfg(test)]
#[path = "open_loops_tests.rs"]
mod open_loops_tests;

#[cfg(test)]
#[path = "goal_tests.rs"]
mod goal_tests;

#[cfg(test)]
#[path = "loop_command_tests.rs"]
mod loop_command_tests;

#[cfg(test)]
#[path = "watch_command_tests.rs"]
mod watch_command_tests;

// Beside the turn worker rather than the store, because one of them runs a turn.
#[cfg(test)]
#[path = "reports_tests.rs"]
mod reports_tests;

#[cfg(test)]
#[path = "closing_tests.rs"]
mod closing_tests;

#[cfg(test)]
#[path = "mentions_running_tests.rs"]
mod mentions_running_tests;

#[cfg(test)]
#[path = "purge_busy_tests.rs"]
mod purge_busy_tests;

#[cfg(all(test, unix))]
#[path = "../tests/ending/worker.rs"]
mod ending_tests;

#[cfg(test)]
#[path = "targets_tests.rs"]
mod targets_tests;

#[cfg(test)]
#[path = "interjection_tests.rs"]
mod interjection_tests;

#[cfg(test)]
#[path = "../tests/retention/worker.rs"]
mod retention_tests;

#[cfg(test)]
#[path = "control_tests.rs"]
mod control_tests;

#[cfg(test)]
#[path = "opening_tests.rs"]
mod opening_tests;

#[cfg(test)]
#[path = "failure_tests.rs"]
mod failure_tests;

#[cfg(test)]
#[path = "link_tests.rs"]
mod link_tests;

#[cfg(test)]
#[path = "account_session_tests.rs"]
mod account_session_tests;

#[cfg(test)]
#[path = "plugin_answers_tests.rs"]
mod plugin_answers_tests;

#[cfg(test)]
#[path = "published_tests.rs"]
mod published_tests;

#[cfg(test)]
#[path = "project_questions_tests.rs"]
mod project_questions_tests;

#[cfg(test)]
#[path = "server_questions_tests.rs"]
mod server_questions_tests;

#[cfg(test)]
#[path = "memory_list_tests.rs"]
mod memory_list_tests;

// What a session does with a plugin's server once the Plugins page has changed the plugin.
#[cfg(test)]
#[path = "plugin_servers_tests.rs"]
mod plugin_servers_tests;

#[cfg(test)]
#[path = "models_start_on_tests.rs"]
mod models_start_on_tests;
