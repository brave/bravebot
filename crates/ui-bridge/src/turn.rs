//! Running a turn, and telling a front-end what it is doing.
//!
//! Three implementations of the seams the turn engine takes its interface as. Two of them
//! only talk, and one of them asks — and the asymmetry between those decides how each
//! behaves when something goes wrong.
//!
//! [`BridgeReporter`] and [`BridgeSink`] **announce**. There is no reply to wait for and
//! nothing to refuse, so every failure is a dropped line.
//!
//! [`BridgeConfirmer`] **asks**, and blocks until it is answered. Every failure resolves
//! to refusal: a channel that cannot carry the question cannot carry consent either. That
//! is the single most important property in this file, and the tests in `tests/refusal.rs`
//! exist to keep it true.

use crate::emit::Emitter;
use crate::protocol::Event;
use crate::wire;
use bravebot_agent::aside::Fork;
use bravebot_agent::confirm::{
    CallDecision, Confirmer, Decision, ExposureRequest, FetchDecision, FetchRequest, HookRequest,
    HostRequest, ManifestRequest, McpCallRequest, MoveRequest, OutputRequest, RunDecision,
    RunRequest, ServerRequest, ToolListRequest, VetRequest, VouchRequest, WriteDecision,
    WriteRequest,
};
use bravebot_agent::report::{
    self, Activity, CallId, Landing, Phase, Reporter, Request, Shown, Why,
};
use bravebot_core::ask::{Answer, AnswerMemo, Asking};
use bravebot_core::delegate::DelegateId;
use bravebot_core::event::Sink;
use bravebot_core::file_authority::FileAuthority;
use bravebot_core::todo::Row;
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::Receiver;
use std::sync::{Arc, Mutex};

/// Which kind of approval or question this is.
///
/// Recorded alongside the id so an answer has to be an answer to the question that was
/// actually asked. Without it, a front-end that replied to a write while a run was
/// outstanding would have its approval applied to the run — the ids match, and nothing
/// else would notice.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Write,
    Run,
    Output,
    Vouch,
    Vet,
    /// Whether to fetch one URL, which is consent to talk to its host and to nothing it sends back.
    Fetch,
    /// Whether to start a language server for the session.
    Server,
    /// Whether to run a frozen plan. Asked once per manifest run, before its first step.
    Manifest,
    /// Whether the planner may be given a vouched file the scan found a credential in.
    Exposure,
    /// Whether to use an MCP server a project requests, asked before it is started (SERVERS-4).
    McpServer,
    /// Whether to offer an MCP server's tools to the model (SERVERS-8).
    McpTools,
    /// Whether to make one call to an MCP server's tool (SERVERS-7).
    McpCall,
    /// Whether a remote MCP server moved where its reply pointed (SERVERS-11).
    McpMove,
    /// Whether programs may reach more hosts through the session proxy for this session (SANDBOX-24).
    Host,
    /// Whether programs may reach a path outside the workspace for this session (SANDBOX-28).
    Path,
    /// Whether a hook a plugin carries may run, asked before it first does (HOOK-11).
    PluginHook,
    Ask,
}

/// The question waiting on a person right now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Question {
    pub id: u64,
    pub kind: Kind,
    /// Whether only a connection that is not a device may answer it, because a device is not
    /// offered it ([`crate::device_view`]).
    pub local_only: bool,
}

/// What is waiting, if anything.
///
/// Shared between the worker that asked and the dispatch thread that will be told the
/// answer. `None` means nothing is outstanding, so a reply that names a request cannot be
/// applied — which is what makes an approval single-use rather than replayable.
pub type Pending = Arc<Mutex<Option<Question>>>;

/// What a turn's trail is to say about the host client that acted on it (TRACE-7), left by the
/// thread that took the action and written by the turn's sink before the next entry it records.
/// Each line is made by the host from a name the person gave a client, never from anything a
/// session read.
#[derive(Clone, Default)]
pub struct ActorNotes(Arc<Mutex<Vec<String>>>);

impl ActorNotes {
    pub fn note(&self, line: String) {
        if let Ok(mut notes) = self.0.lock() {
            notes.push(line);
        }
    }

    #[cfg(test)]
    pub fn take_for_test(&self) -> Vec<String> {
        self.take()
    }

    fn take(&self) -> Vec<String> {
        self.0
            .lock()
            .map(|mut notes| std::mem::take(&mut *notes))
            .unwrap_or_default()
    }
}

/// What a front-end answered.
///
/// One variant per question rather than a bare [`Decision`] for every kind, so a reply
/// carries which question it is answering and the kernel's own types come back intact —
/// [`RunDecision`] in particular, whose `remember` is a second answer that a `Decision`
/// has nowhere to put.
///
/// Not `Copy`, because [`Reply::Ask`] carries one answer per question.
#[derive(Debug, Clone)]
pub enum Reply {
    /// A yes or a no, with the note typed beside it where there is one (PROMPT-12).
    Write(WriteDecision),
    Run(RunDecision),
    Output(Decision),
    Vouch(Decision),
    Vet(Decision),
    Fetch(FetchDecision),
    Server(Decision),
    Manifest(Decision),
    Exposure(Decision),
    /// Three answers: no, yes, and yes for every server this project requests from now on.
    McpServer(bravebot_agent::servers::Answer),
    /// The refusal of a question about starting a server that is made because nobody can answer it
    /// ([`Kind::refusal`]), not an answer a person gave. The agent is told no for it, and the
    /// bridge does not record it as a decline, so the alias is asked about again.
    McpServerRefused,
    McpTools(Decision),
    /// Three answers: no, yes, and yes without asking again about this tool in this project.
    McpCall(CallDecision),
    McpMove(Decision),
    Host(Decision),
    Path(Decision),
    PluginHook(Decision),
    /// One answer per question, in the order they were asked. Empty means nobody could be
    /// asked — see [`Confirmer::ask_user`].
    Ask(Vec<Answer>),
}

impl Reply {
    pub fn kind(&self) -> Kind {
        match self {
            Reply::Write(_) => Kind::Write,
            Reply::Run(_) => Kind::Run,
            Reply::Output(_) => Kind::Output,
            Reply::Vouch(_) => Kind::Vouch,
            Reply::Vet(_) => Kind::Vet,
            Reply::Fetch(_) => Kind::Fetch,
            Reply::Server(_) => Kind::Server,
            Reply::Manifest(_) => Kind::Manifest,
            Reply::Exposure(_) => Kind::Exposure,
            Reply::McpServer(_) | Reply::McpServerRefused => Kind::McpServer,
            Reply::McpTools(_) => Kind::McpTools,
            Reply::McpCall(_) => Kind::McpCall,
            Reply::McpMove(_) => Kind::McpMove,
            Reply::Host(_) => Kind::Host,
            Reply::Path(_) => Kind::Path,
            Reply::PluginHook(_) => Kind::PluginHook,
            Reply::Ask(_) => Kind::Ask,
        }
    }

    /// The yes or no this reply carries, where a yes or a no is all it is.
    ///
    /// `None` for the ones that carry more: a run's answer is a decision and whether to remember
    /// it, an MCP server's and an MCP call's are each one of three, and a series of questions has
    /// an answer per question. Reading any of them as a bare decision would drop the part that
    /// makes it the answer it is, so none has one here.
    pub fn decision(&self) -> Option<Decision> {
        match self {
            Reply::Write(write) => Some(write.decision),
            Reply::Fetch(fetch) => Some(fetch.decision),
            Reply::Output(decision)
            | Reply::Vouch(decision)
            | Reply::Vet(decision)
            | Reply::Server(decision)
            | Reply::Manifest(decision)
            | Reply::Exposure(decision)
            | Reply::McpTools(decision)
            | Reply::McpMove(decision)
            | Reply::Host(decision)
            | Reply::Path(decision)
            | Reply::PluginHook(decision) => Some(*decision),
            Reply::Run(_)
            | Reply::McpServer(_)
            | Reply::McpServerRefused
            | Reply::McpCall(_)
            | Reply::Ask(_) => None,
        }
    }
}

impl Kind {
    /// The refusal of a question of this kind, in the shape its own answer takes.
    ///
    /// What is sent when nobody is going to answer: a session closing, or the process ending. It
    /// is the kind's own variant because the worker discards a reply of any other kind as an
    /// answer to a different question, and would then wait on a channel nothing else writes to.
    ///
    /// Written as a match with no wildcard, so a kind added above does not build until somebody
    /// has said what refusing it looks like.
    pub fn refusal(self) -> Reply {
        match self {
            Kind::Write => Reply::Write(WriteDecision::reject()),
            Kind::Run => Reply::Run(RunDecision::reject()),
            Kind::Output => Reply::Output(Decision::Reject),
            Kind::Vouch => Reply::Vouch(Decision::Reject),
            Kind::Vet => Reply::Vet(Decision::Reject),
            Kind::Fetch => Reply::Fetch(FetchDecision::once(Decision::Reject)),
            Kind::Server => Reply::Server(Decision::Reject),
            Kind::Manifest => Reply::Manifest(Decision::Reject),
            Kind::Exposure => Reply::Exposure(Decision::Reject),
            Kind::McpServer => Reply::McpServerRefused,
            Kind::McpTools => Reply::McpTools(Decision::Reject),
            Kind::McpCall => Reply::McpCall(CallDecision::reject()),
            Kind::McpMove => Reply::McpMove(Decision::Reject),
            Kind::Host => Reply::Host(Decision::Reject),
            Kind::Path => Reply::Path(Decision::Reject),
            Kind::PluginHook => Reply::PluginHook(Decision::Reject),
            // No answers at all, which is how this question says nobody was asked.
            Kind::Ask => Reply::Ask(Vec::new()),
        }
    }
}

// ---------------------------------------------------------------- publishing

/// The slot a turn's reporter keeps the latest exchange in, for a question asked beside the turn
/// (CMD-8).
pub type ExchangeSlot = Arc<Mutex<Option<Fork>>>;

/// What the turn in flight has published for a `/btw` asked while it runs (CMD-8): the exchange as
/// its latest request was built, and the turn's own file authority, which a question beside the
/// turn shares.
///
/// Held on the session beside its state and not inside it, because the turn's worker holds the
/// state for the whole turn. Emptied when the next turn begins, so a question is never asked over
/// an exchange the session has moved past.
#[derive(Clone, Default)]
pub struct Published {
    exchange: ExchangeSlot,
    files: Arc<Mutex<Option<FileAuthority>>>,
    /// The account session the turn is sent under, which a question beside it is sent under too
    /// (CHATGPT-10: one session to the account), since the session's own copy is in its state.
    account: Arc<Mutex<Option<bravebot_agent::chatgpt::AccountSession>>>,
}

impl Published {
    /// The slot a turn's [`BridgeReporter::publishing`] fills.
    pub fn exchange_slot(&self) -> ExchangeSlot {
        Arc::clone(&self.exchange)
    }

    /// The exchange the turn last published, if it has built a request yet.
    pub fn exchange(&self) -> Option<Fork> {
        locked(&self.exchange).clone()
    }

    /// Keep the file authority the turn runs under.
    pub fn keep_files(&self, files: FileAuthority) {
        *locked(&self.files) = Some(files);
    }

    /// The file authority of the turn that published the exchange.
    pub fn files(&self) -> Option<FileAuthority> {
        locked(&self.files).clone()
    }

    /// Keep the account session the turn is sent under.
    pub fn keep_account(&self, account: bravebot_agent::chatgpt::AccountSession) {
        *locked(&self.account) = Some(account);
    }

    /// The account session of the turn that published the exchange.
    pub fn account(&self) -> Option<bravebot_agent::chatgpt::AccountSession> {
        locked(&self.account).clone()
    }

    /// A turn is beginning, so what the last one published is dropped.
    pub fn turn_begins(&self) {
        *locked(&self.exchange) = None;
        *locked(&self.files) = None;
        *locked(&self.account) = None;
    }
}

/// The slot's contents, whether or not a thread panicked holding it: a slot holds one value that
/// is replaced whole, so a poisoned one is never half written.
fn locked<T>(slot: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    slot.lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

// ---------------------------------------------------------------- announcing

/// Tells a front-end what a turn is doing.
pub struct BridgeReporter {
    /// Owned only while the session runs its turn. Never sent to the window.
    pub(crate) board_record: Option<bravebot_session::sessions::Handle>,
    spent: Option<bravebot_agent::Spent>,
    emitter: Emitter,
    session: String,
    /// The last token count actually sent. See [`Reporter::output_tokens`].
    last_tokens: Option<u64>,
    /// What the turn said about itself as it ran. See [`BridgeReporter::notices`].
    notices: Vec<String>,
    /// The delegate the next report belongs to, or `None` for the turn's own.
    reporting_for: Option<DelegateId>,
    /// Where the submitted prompt entered the recounted conversation (SESSION-23).
    prompt_at: Option<usize>,
    /// The task list as the turn last wrote it, kept for the record (SESSION-23).
    task_list: Vec<Row>,
    /// The files the turn's successful writes landed on. See [`BridgeReporter::written`].
    written: Vec<PathBuf>,
    /// The agents the conversation has started, which the rules for are
    /// [`bravebot_agent::roster::Roster`]'s and the terminal uses as well. Shared with the session
    /// so the list lasts across turns (VIEW-35).
    roster: Arc<Mutex<bravebot_agent::roster::Roster>>,
    /// Where the session's reports are answered from while the turn holds its state (CMD-8).
    /// `None` for a reporter whose requests and spend are not the session's turn's.
    reports: Option<crate::reports::Shared>,
    /// Where the exchange is kept at each round for a question asked beside the turn (CMD-8), or
    /// `None` where nothing asks one, so no fork is built.
    published: Option<ExchangeSlot>,
    /// How many tool calls the turn's own planner started. See [`BridgeReporter::tool_calls`].
    tool_calls: usize,
    /// The session's mode handle and the mode the window was last told, or `None` for a reporter
    /// that does not watch one. See [`BridgeReporter::watching_mode`].
    mode: Option<(bravebot_agent::LiveMode, bravebot_agent::PermissionMode)>,
    /// The conversation budget BACKEND-7 holds for the model this turn is sent to, for a usage
    /// update after each round (ACP's `usage_update`), or `None` for a reporter that does not
    /// report one. See [`BridgeReporter::measuring_usage`].
    window: Option<u64>,
    /// The session's credits spent, read for a usage update's cost where the session spends them
    /// (TURN-8). Set together with `window`.
    spend_limit: Option<bravebot_agent::SpendLimit>,
    /// The turn's own requests attributed to a service and model (SESSION-42).
    served: Vec<bravebot_agent::outcome::Served>,
    /// Each delegate this reporter was told started, with the kind of delegate it is and the
    /// `spawn_agent` call that started it, so the calls it makes can be sent with both (ACP-23).
    /// Both are the driver's own: the kind is from the closed set and the call is dispatch's id.
    delegates:
        std::collections::HashMap<DelegateId, (bravebot_core::delegate::Kind, Option<CallId>)>,
}

impl BridgeReporter {
    pub fn new(emitter: Emitter, session: impl Into<String>) -> Self {
        Self {
            emitter,
            board_record: None,
            spent: None,
            session: session.into(),
            last_tokens: None,
            notices: Vec::new(),
            reporting_for: None,
            prompt_at: None,
            task_list: Vec::new(),
            written: Vec::new(),
            roster: Arc::default(),
            reports: None,
            published: None,
            tool_calls: 0,
            mode: None,
            window: None,
            spend_limit: None,
            served: Vec::new(),
            delegates: std::collections::HashMap::new(),
        }
    }

    /// Tell the window when the turn changes the session's mode, as approving a plan does
    /// (MODE-14). The mode the handle holds now is taken as the one the window already has, which
    /// is the one `turn.started` sent.
    pub fn watching_mode(mut self, mode: bravebot_agent::LiveMode) -> Self {
        let now = mode.get();
        self.mode = Some((mode, now));
        self
    }

    /// Send `session.mode` if the watched mode differs from the one last sent. The payload has the
    /// shape of the reply to a `session.mode` request, so the window applies both the same way.
    /// The handle is the session's, and a delegate does not change it, so this does not look at
    /// whom the report is for.
    fn tell_mode_if_changed(&mut self) {
        let Some((handle, told)) = &mut self.mode else {
            return;
        };
        let now = handle.get();
        if now == *told {
            return;
        }
        *told = now;
        self.say(
            "session.mode",
            json!({ "permissionMode": wire::permission_mode_name(now) }),
        );
    }

    /// How many tool calls the turn's own planner started, which a goal's check counts towards a
    /// stall (GOAL-20). A delegate's calls are left out, as they are of the turn's own tool rows
    /// in the terminal.
    pub fn tool_calls(&self) -> usize {
        self.tool_calls
    }

    /// Keep the exchange each round's request is built over in `slot`, replacing the one before.
    pub fn publishing(mut self, slot: ExchangeSlot) -> Self {
        self.published = Some(slot);
        self
    }

    /// Send a usage update after each round (ACP's `usage_update`): the tokens now in context
    /// against `window`, the conversation budget BACKEND-7 holds for the model this turn is sent
    /// to, and the credits `spend_limit` counts where the session spends them. A reporter nobody
    /// calls this on sends none.
    pub fn measuring_usage(mut self, window: u64, spend_limit: bravebot_agent::SpendLimit) -> Self {
        self.window = Some(window);
        self.spend_limit = Some(spend_limit);
        self
    }

    /// Report into the session's own list of agents and not a fresh one.
    pub fn sharing(mut self, roster: Arc<Mutex<bravebot_agent::roster::Roster>>) -> Self {
        self.roster = roster;
        self
    }

    /// Keep the turn's request and what it spends in the session's report store, so `/cost`,
    /// `/context` and `/request` are answered while the turn runs (CMD-8).
    pub fn holding(mut self, reports: crate::reports::Shared) -> Self {
        self.reports = Some(reports);
        self
    }

    /// The turn or run is over, so an agent still working is marked as not finished
    /// (DELEGATE-17) and the list is sent again if that changed one.
    ///
    /// Called before the event that ends the turn or the run, whichever way it ended, so a window
    /// has the list it is to draw when it hears the end (VIEW-35).
    pub fn turn_ended(&mut self) {
        self.tell_mode_if_changed();
        let mut roster = self
            .roster
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if !roster.turn_ended().is_empty() {
            self.announce_agents(&roster);
        }
    }

    /// The whole list and its counts, for a window to store and draw. The kind and the task are
    /// carried as the driver was given them and nothing here reads them. `note` is the driver's
    /// note on a finished agent, with the counts GROUND-3 asks for, or null (VIEW-35).
    fn announce_agents(&self, roster: &bravebot_agent::roster::Roster) {
        use bravebot_agent::roster::AgentState;
        let listed: Vec<Value> = roster
            .agents()
            .iter()
            .map(|agent| {
                json!({
                    "id": agent.id.to_string(),
                    "kind": agent.kind,
                    "task": agent.task,
                    "state": match agent.state {
                        AgentState::Working => "working",
                        AgentState::Finished => "finished",
                        AgentState::Failed => "failed",
                    },
                    "note": agent.note,
                })
            })
            .collect();
        let counts = roster.counts();
        self.say(
            "agents",
            json!({ "agents": listed, "started": counts.started, "working": counts.working }),
        );
    }

    /// The latest cumulative measurements, retained for manifest storage on failure.
    pub fn spent(&self) -> Option<bravebot_agent::Spent> {
        self.spent
    }

    /// The turn's own requests attributed to a service and model, in order, taken once at the
    /// turn's end for the session to keep (SESSION-42). The turn number is the caller's to set.
    pub fn take_served(&mut self) -> Vec<bravebot_agent::outcome::Served> {
        std::mem::take(&mut self.served)
    }

    /// The task list the turn last wrote, whichever way it ended. Empty where it wrote none.
    pub fn task_list(&self) -> &[Row] {
        &self.task_list
    }

    /// The files the turn's writes landed on, each once, in the order first written, whichever
    /// way the turn ended. A write that failed is left out. The session keeps these to ask git
    /// which are still uncommitted (OPEN-1).
    pub fn written(&self) -> &[PathBuf] {
        &self.written
    }

    /// Where the turn's prompt landed in the recounted conversation, if it got that far.
    pub fn prompt_at(&self) -> Option<usize> {
        self.prompt_at
    }

    /// What the turn said as it ran, in the order it said it.
    ///
    /// What a turn that failed has instead of an outcome. A hook that could not be started is said
    /// here as it happens (HOOK-7), and a turn that then fails for its own reasons produces nothing
    /// to carry it, so the event reporting the failure carries these instead.
    pub fn notices(&self) -> &[String] {
        &self.notices
    }

    /// A call's data, with the delegate that made it where one did (ACP-23).
    ///
    /// `delegate` is `{ id, kind, parentCall }`: the delegate's number, the name of the kind it
    /// holds out of `Kind::NAMES`, and the id dispatch gave the `spawn_agent` call that started it,
    /// or `null` where no call did. All three are the driver's own record, taken from the
    /// `Delegation` it reported and never from the call's arguments or results. Absent for the
    /// turn's own calls and for a delegate this reporter was not told started.
    fn of_this_run(&self, mut data: Value) -> Value {
        if let Some(id) = self.reporting_for
            && let Some((kind, parent)) = self.delegates.get(&id)
            && let Some(object) = data.as_object_mut()
        {
            object.insert(
                "delegate".to_string(),
                json!({
                    "id": id.to_string(),
                    "kind": kind.as_str(),
                    "parentCall": parent.map(CallId::get),
                }),
            );
        }
        data
    }

    fn say(&self, name: &'static str, data: serde_json::Value) {
        self.emitter.send(Event::new(name, &self.session, data));
    }

    /// A narration the bridge words itself: the sentence, and the words of it that are a command,
    /// or `null`, so the window draws them as code without reading the sentence for them. Tagged
    /// with `kind`, which of the catalog's notices this is, chosen by which caller this is and
    /// never by the sentence, so a consumer that tells a notice from an ordinary narration (the
    /// ACP bridge, [ACP-17](../../../docs/specs/acp.md#ACP-17)) reads the tag rather than the
    /// text.
    fn narrate_said(&self, kind: &'static str, said: &crate::account_words::Said) {
        self.say(
            "narration",
            json!({ "text": said.sentence, "command": said.command, "kind": kind }),
        );
    }

    /// A usage update for the round that just finished (ACP's `usage_update`): the tokens the
    /// request left in context, the window held for the model, and the session's credits spent
    /// where it has any. Sent only where [`Self::measuring_usage`] was called; `cost` is sent only
    /// where the session has spent at least one credit, so a session that spends none is never
    /// given an invented cost.
    fn usage(&self, spent: &bravebot_agent::Spent) {
        let Some(window) = self.window else {
            return;
        };
        let mut data = json!({ "used": spent.context_tokens, "size": window });
        if let Some(credits) = self
            .spend_limit
            .as_ref()
            .map(bravebot_agent::SpendLimit::credits)
            .filter(|credits| *credits > 0)
        {
            data["cost"] = json!({ "amount": credits as f64, "currency": "credits" });
        }
        self.say("usage", data);
    }
}

impl Reporter for BridgeReporter {
    fn request_served(&mut self, served: bravebot_agent::outcome::Served) {
        if let Some(reports) = &self.reports {
            crate::reports::hold(reports).request_served(served.clone());
        }
        self.served.push(served);
    }

    fn spent(&mut self, spent: bravebot_agent::Spent) {
        self.spent = Some(spent);
        if let Some(reports) = &self.reports {
            crate::reports::hold(reports).spent(&spent);
        }
    }

    /// A round finished. The cumulative total is reported as [`Reporter::spent`] always is, and a
    /// usage update follows it where this reporter was given a window to measure against
    /// (ACP's `usage_update`, after each round).
    fn request_spent(&mut self, _request: Request, spent: bravebot_agent::Spent) {
        self.usage(&spent);
        self.spent(spent);
    }

    /// Built only for a reporter that keeps it, since building one copies every span.
    fn wants_request_view(&self) -> bool {
        self.reports.is_some()
    }

    /// The turn's own request. A delegate's never arrives here: the handle a delegate reports
    /// through drops it.
    fn request_built(&mut self, view: bravebot_agent::request_view::RequestView) {
        if let Some(reports) = &self.reports {
            crate::reports::hold(reports).request_built(view);
        }
    }

    fn prompt_recorded(&mut self, at: usize) {
        self.prompt_at = Some(at);
    }

    fn wants_fork(&self) -> bool {
        self.published.is_some()
    }

    fn exchange_forked(&mut self, fork: Fork) {
        if let Some(slot) = &self.published {
            *locked(slot) = Some(fork);
        }
    }

    /// The planner has read a line the person typed while the turn ran, so a front end moves it
    /// from waiting to said. Emitted at the moment it is taken, and always before the turn's end,
    /// so a line still waiting when the turn ends was not read.
    fn interjected(&mut self, said: String) {
        self.say("turn.interjected", json!({ "prompt": said }));
    }

    fn save_board(&mut self, rows: Vec<bravebot_agent::conversation::StoredTask>) {
        if let Some(handle) = &mut self.board_record {
            handle.save_board(rows);
        }
    }

    fn board_changed(&mut self, board: bravebot_core::board::Snapshot) {
        use bravebot_core::board::Wait;
        let groups = board.groups.map(|group| {
            let tasks: Vec<_> = group
                .tasks
                .iter()
                .map(|task| {
                    let waiting = match &task.waiting {
                        None => Value::Null,
                        Some(Wait::Slot) => json!("slot"),
                        Some(Wait::Dependencies {
                            unfinished,
                            blocked_by,
                        }) => {
                            json!({"unfinished": unfinished, "blockedBy": blocked_by})
                        }
                    };
                    json!({
                        "id": task.id, "delegate": task.delegate.map(|id| id.to_string()),
                        "elapsedMillis": task.elapsed.as_millis(), "waiting": waiting
                    })
                })
                .collect();
            json!({"status": group.status.as_str(), "count": group.count(), "tasks": tasks})
        });
        self.say("board", json!({"groups": groups}));
    }

    fn todos(&mut self, rows: Vec<Row>) {
        let wired: Vec<_> = rows.iter().map(wire::row).collect();
        self.task_list = rows;
        self.say("todos", json!({ "rows": wired }));
    }

    /// How much the model has written, when it changes and not before.
    ///
    /// The engine reports this on a timer rather than on a change, so a slow round
    /// repeats one figure many times. A terminal redrawing a counter does not care; a
    /// front-end across a pipe is woken for every one of them. In the first live turn
    /// this was 130 of 168 events, and 63 of those said nothing new.
    ///
    /// Coalescing loses nothing: the figure is cumulative, so the newest supersedes every
    /// earlier one, and a front-end that never saw the repeats shows the same number.
    fn output_tokens(&mut self, written: u64) {
        if self.last_tokens == Some(written) {
            return;
        }
        self.last_tokens = Some(written);
        self.say("tokens", json!({ "written": written }));
    }

    fn phase(&mut self, phase: Phase) {
        self.tell_mode_if_changed();
        let delegate = self.reporting_for.map(|id| id.to_string());
        self.say(
            "phase",
            json!({
                "phase": wire::phase(phase),
                "retry": wire::retry(phase),
                "delegate": delegate,
            }),
        );
    }

    fn reporting_for(&mut self, delegate: Option<DelegateId>) {
        self.reporting_for = delegate;
    }

    /// The call the model is writing, as the word its row will start with, or `null` once
    /// there is none.
    ///
    /// A delegate's is dropped: one model writes at a time, and a call named beside the turn's
    /// working line would read as the planner's.
    fn composing(&mut self, call: Option<&'static str>) {
        if self.reporting_for.is_some() {
            return;
        }
        self.say("composing", json!({ "call": call }));
    }

    /// What the model said between tool calls.
    ///
    /// Empty where it went straight from one call to the next, which the engine still
    /// reports. There is nothing to draw for it, and an interface that made a bubble per
    /// empty narration would show a row of blank messages.
    ///
    /// A delegate's is dropped, as its `composing` and `thinking` are: what it writes between its
    /// calls is drawn nowhere ([WATCH-6](../../../docs/specs/watching.md#WATCH-6)), and a client
    /// that took it for the turn's own words would show the planner saying what it never said.
    fn narration(&mut self, text: String) {
        if text.trim().is_empty() || self.reporting_for.is_some() {
            return;
        }
        self.say("narration", json!({ "text": text }));
    }

    /// A summary could not be made and the turn goes on without it. Where it was the ChatGPT
    /// account that failed the window is told in its own sentences, tagged `summary-failed`
    /// ([ACP-17](../../../docs/specs/acp.md#ACP-17)), with the command the second names beside it
    /// to draw as code. Any other failure is said in the terminal's words, untagged: ACP-17 reads
    /// the tag to find the account's own two sentences, and nothing else.
    fn summary_failed(&mut self, why: Why) {
        match why {
            Why::Account(failure) => {
                for said in crate::account_words::of_summary_failure(failure) {
                    self.narrate_said("summary-failed", &said);
                }
            }
            Why::Category(_) => self.narration(report::summary_failed_in_the_terminals_words(why)),
        }
    }

    /// The turn moved to the person's fallback model. Said in the window's own words and tagged
    /// `fallback` ([ACP-17](../../../docs/specs/acp.md#ACP-17)) where the ChatGPT account was what
    /// failed, and in the terminal's words, untagged, otherwise.
    fn fell_back(&mut self, from: &str, to: &str, why: Why) {
        match why {
            Why::Account(failure) => {
                self.narrate_said(
                    "fallback",
                    &crate::account_words::of_fall_back(failure, from, to),
                );
            }
            Why::Category(_) => {
                self.narration(report::fell_back_in_the_terminals_words(from, to, why));
            }
        }
    }

    /// What the model has thought since the last event, for the window to draw on request
    /// (VIEW-34).
    ///
    /// The engine reports it with every frame of a streamed reply, empty for most of them, and an
    /// event is a wake-up across a pipe, so an empty one is not sent. A delegate's is dropped for
    /// the reason its call is: one model thinks at a time, and a delegate's thought drawn beside the
    /// turn's working line would read as the planner's. Nothing is kept here, since the window holds
    /// the end of it and the turn's record never has it.
    fn thinking(&mut self, text: String) {
        if text.is_empty() || self.reporting_for.is_some() {
            return;
        }
        self.say("thinking", json!({ "text": text }));
    }

    /// Kept for whichever event ends the turn to carry, rather than sent as its own.
    ///
    /// An event of this reporter's names the session and not the turn, and a notice belongs to the
    /// turn it was said in: the window files these under a turn number, so one arriving loose would
    /// have nowhere to go. `turn.done` and `turn.error` both have that number.
    fn notice(&mut self, text: String) {
        self.notices.push(text);
    }

    /// A check running, which is news here for the same reason a phase is: a whole model call
    /// inside the tool call already reported, and no front-end can time it from the outside.
    ///
    /// The count, or which kind of file, and nothing else. What the check reads and what it
    /// decides go to a person on the prompt, and this event crosses a pipe to a program.
    fn check_started(&mut self, checking: bravebot_core::vetting::Checking) {
        use bravebot_core::vetting::Checking;
        let shape = match checking {
            Checking::Lines(lines) => json!({ "lines": lines }),
            Checking::Picture => json!({ "file": "picture" }),
            Checking::Pdf => json!({ "file": "pdf" }),
        };
        self.say("check.started", shape);
    }

    /// Sent however the check ended, including the failure nobody could read a verdict out of: a
    /// front-end told only that one began has no way back to a screen that is not checking.
    fn check_finished(&mut self) {
        self.say("check.finished", json!({}));
    }

    /// A hook running, news here for the reason a check is: it holds the turn open and no
    /// front-end can see it from the outside. The moment's word and the program as the person's
    /// own file spells it, and nothing the hook printed.
    fn hook_started(&mut self, moment: &'static str, program: String) {
        self.say(
            "hook.started",
            json!({ "moment": moment, "program": program }),
        );
    }

    /// Sent however the hook ended, a stopped one included.
    fn hook_finished(&mut self) {
        self.say("hook.finished", json!({}));
    }

    /// A delegate has begun, which the window counts and lists (VIEW-35).
    ///
    /// The driver's own spelling of its number, its kind, and the task the planner wrote, which the
    /// window draws and never reads. None of what the delegate prints crosses, and neither does
    /// the stop token: a window has no way to stop one.
    fn delegate_started(&mut self, delegation: bravebot_agent::report::Delegation) {
        let mut roster = self
            .roster
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        self.delegates
            .insert(delegation.id, (delegation.holds, delegation.spawned_by));
        roster.start(delegation.id, delegation.kind, delegation.task);
        self.announce_agents(&roster);
    }

    /// A delegate has finished, named by its number because several run at once.
    ///
    /// Whether it failed is the driver's own word. The note is the driver's own sentence, with the
    /// commands and writes it counted (GROUND-3, GROUND-6), and is kept on the agent that finished
    /// so the list carries it. What the delegate reported is not sent: it is the delegate's
    /// findings, and the window has no screen for them (VIEW-35).
    fn delegate_finished(
        &mut self,
        delegate: DelegateId,
        note: String,
        failed: bool,
        _reported: Option<bravebot_agent::report::Reported>,
    ) {
        let mut roster = self
            .roster
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(at) = roster.finish(delegate, failed) {
            roster.noted(at, note);
            self.announce_agents(&roster);
        }
    }

    fn quarantined(&mut self, shown: Shown) {
        self.say("quarantined", wire::shown(&shown));
    }

    fn landed(&mut self, call: Option<CallId>, landing: Landing) {
        self.say(
            "landed",
            json!({ "call": call.map(CallId::get), "landing": wire::landing(landing) }),
        );
    }

    fn tool_started(&mut self, activity: Activity) {
        if self.reporting_for.is_none() {
            self.tool_calls += 1;
        }
        self.say("tool.started", self.of_this_run(wire::activity(&activity)));
    }

    fn tool_finished(&mut self, activity: Activity) {
        self.say("tool.finished", self.of_this_run(wire::activity(&activity)));
        // The turn's own writes only, as `composing` and `thinking` keep to the turn's own. What a
        // delegate wrote in a checkout is counted as a kept checkout instead.
        if self.reporting_for.is_none()
            && let Some(written) = activity.written.filter(|_| !activity.failed)
            && !self.written.contains(&written.landed)
        {
            self.written.push(written.landed);
        }
        // `propose_plan` sets the mode an approval chose just before it finishes, so the window
        // hears it before the next round and before any write the new mode answers (MODE-14).
        self.tell_mode_if_changed();
    }
}

/// Collects the audit trail, and streams it as it arrives.
///
/// Both, deliberately. The collected copy is what gets written beside the record at the
/// end of the turn, in the agent's own format, so `bravebot --resume` reads a complete trail.
/// The stream is for the interface, which should not have to wait for a turn to end
/// before it can show what the gates decided.
///
/// The two can disagree if a turn dies before its trail is written. The interface reloads
/// on `turn.done` for that reason; until then what it holds is provisional.
pub struct BridgeSink {
    emitter: Emitter,
    session: String,
    /// The key the number below is sent under: `turn`, or `run` for a manifest run.
    counted: &'static str,
    turn: usize,
    trail: bravebot_session::audit::Trail,
    actors: ActorNotes,
}

impl BridgeSink {
    pub fn new(emitter: Emitter, session: impl Into<String>, turn: usize) -> Self {
        Self {
            emitter,
            session: session.into(),
            counted: "turn",
            turn,
            trail: bravebot_session::audit::Trail::new(),
            actors: ActorNotes::default(),
        }
    }

    /// Write what `actors` is given about the clients that act on this turn.
    pub fn noting(mut self, actors: ActorNotes) -> Self {
        self.actors = actors;
        self
    }

    /// Write what the clients that acted since the last entry left, for a turn that ends with no
    /// entry after a cancel.
    pub fn write_notes(&mut self) {
        let notes = self.actors.take();
        if notes.is_empty() {
            return;
        }
        // Entries about the turn, not about a delegate that happens to be recording.
        let recording = self.trail.recording();
        self.trail.recording_for(None);
        for detail in notes {
            self.write(bravebot_core::event::Event::GatePassed {
                gate: "actor",
                detail,
            });
        }
        self.trail.recording_for(recording);
    }

    /// A sink for a manifest run, whose events carry `run` and no `turn`.
    ///
    /// A run is not one of the session's turns, so its events must not be filed under a turn
    /// number. A front end that groups audit events by turn leaves these out.
    pub fn for_run(emitter: Emitter, session: impl Into<String>, run: usize) -> Self {
        Self {
            counted: "run",
            ..Self::new(emitter, session, run)
        }
    }

    /// The trail as the agent writes it down.
    pub fn trail(&self) -> &bravebot_session::audit::Trail {
        &self.trail
    }
}

/// Each top-level string field of a recorded event, drawn by
/// `bravebot_agent::confirm::printable_spelled`, keyed by the field's name (TRACE-11). A list of
/// strings, such as the paths of changed files, is drawn name by name and joined with commas.
///
/// Sent beside the event, which stays as the audit file holds it. The window draws these words
/// instead of the field, so the terminal and the window picture a control character and write out
/// a character that draws as nothing with one definition ([LAYER-3]), and a field added to an
/// event is covered without being named. Every string field is drawn and none is chosen by its
/// text.
///
/// [LAYER-3]: ../../../docs/specs/layering.md
fn pictured_fields(event: &serde_json::Value) -> serde_json::Map<String, serde_json::Value> {
    event
        .as_object()
        .into_iter()
        .flatten()
        .filter_map(|(field, value)| {
            let drawn = match value.as_array() {
                Some(entries) => entries
                    .iter()
                    .map(|entry| {
                        entry
                            .as_str()
                            .map(bravebot_agent::confirm::printable_spelled)
                    })
                    .collect::<Option<Vec<_>>>()?
                    .join(", "),
                None => bravebot_agent::confirm::printable_spelled(value.as_str()?),
            };
            Some((field.clone(), serde_json::Value::String(drawn)))
        })
        .collect()
}

impl BridgeSink {
    fn write(&mut self, event: bravebot_core::event::Event) {
        // Projected with the agent's own function rather than a second spelling of it:
        // two renderings of one trail would drift the moment either changed.
        let written = bravebot_session::audit::as_json(&event, self.trail.recording());
        let data = json!({
            self.counted: self.turn,
            "pictured": pictured_fields(&written),
            "event": written,
        });
        self.emitter.send(Event::new("audit", &self.session, data));
        self.trail.emit(event);
    }
}

impl Sink for BridgeSink {
    fn emit(&mut self, event: bravebot_core::event::Event) {
        self.write_notes();
        self.write(event);
    }

    /// Passed to the trail, which both readers above take the answer from: the record written at
    /// the end of the turn and the event sent out as it happens name the same run (TRACE-4).
    fn recording_for(&mut self, delegate: Option<DelegateId>) {
        self.trail.recording_for(delegate);
    }
}

// ---------------------------------------------------------------- asking

/// The next number in a session's sequence of question numbers, or nothing once it is used up.
// A compare-and-swap loop: `fetch_update` is deprecated for `try_update` in current Rust, which
// the minimum supported version does not have.
fn next_question(ids: &AtomicU64) -> Option<u64> {
    let mut last = ids.load(Ordering::SeqCst);
    loop {
        let next = last.checked_add(1)?;
        match ids.compare_exchange_weak(last, next, Ordering::SeqCst, Ordering::SeqCst) {
            Ok(_) => return Some(next),
            Err(seen) => last = seen,
        }
    }
}

/// Carries a write to whoever is watching, and waits.
///
/// Everything about this type is arranged so that the answer is either an explicit
/// approval from a person or a refusal. There is no third outcome and no timeout: a write
/// waits for a human for as long as that takes, which is what it should do.
pub struct BridgeConfirmer {
    emitter: Emitter,
    session: String,
    pending: Pending,
    answers: Receiver<Reply>,
    ids: Arc<AtomicU64>,
    cancel: bravebot_core::cancel::Cancel,
    /// Whether a plan was put to the person and not approved. See [`Self::declined_a_plan`].
    declined_a_plan: bool,
    /// Which kinds somebody can answer now. Every kind, until a host says otherwise.
    answerers: crate::answerers::Answerers,
    /// What the person typed while this turn ran. Empty for a confirmer nobody can type into.
    interjections: crate::running::Interjections,
    /// What the person answered to the planner's questions, for the rest of the session (ASK-8).
    /// Shared by every turn of it; [`Self::remembering`] gives a confirmer the session's own.
    answered: Arc<Mutex<AnswerMemo>>,
    /// A line for each question this turn did not put because the person had answered it already.
    reused: Vec<String>,
    /// The words a plan question names its task by. See [`Self::titling_plans`].
    plan_title: Option<String>,
    /// Told when the person approves a grant no ceiling holds. See [`Self::watched_by`].
    scope_watch: Option<crate::widening::ScopeWatch>,
    /// Whether a connection that is not a device can answer. See [`Self::answered_locally_by`].
    locally: Option<crate::device_view::Locally>,
    /// Whether a plugin's hook may be asked about. See [`Self::asking_about_hooks`].
    asks_about_hooks: bool,
    /// Run by a test as a reply is received, before the stop flag is read for it, so a test can stop
    /// the turn after a reply is received and before the stop flag is read for it, and check that an
    /// accepted no is still returned.
    #[cfg(test)]
    on_received: Option<Box<dyn Fn() + Send + Sync>>,
}

impl BridgeConfirmer {
    pub fn new(
        emitter: Emitter,
        session: impl Into<String>,
        pending: Pending,
        answers: Receiver<Reply>,
        ids: Arc<AtomicU64>,
        cancel: bravebot_core::cancel::Cancel,
    ) -> Self {
        Self {
            emitter,
            session: session.into(),
            pending,
            answers,
            ids,
            cancel,
            declined_a_plan: false,
            answerers: crate::answerers::Answerers::default(),
            interjections: crate::running::Interjections::default(),
            answered: Arc::default(),
            reused: Vec::new(),
            plan_title: None,
            scope_watch: None,
            locally: None,
            asks_about_hooks: false,
            #[cfg(test)]
            on_received: None,
        }
    }

    /// Run `received` as each reply is received, before the stop flag is read for it.
    #[cfg(test)]
    pub(crate) fn on_receipt(mut self, received: impl Fn() + Send + Sync + 'static) -> Self {
        self.on_received = Some(Box::new(received));
        self
    }

    /// Ask `locally`, before a question devices are not offered is put, whether a connection that
    /// is not a device can answer it, and refuse it unasked where none can, so it does not wait on a
    /// device that is not shown it (decision 19).
    pub(crate) fn answered_locally_by(
        mut self,
        locally: Option<crate::device_view::Locally>,
    ) -> Self {
        self.locally = locally;
        self
    }

    /// Ask about a plugin's hooks where `asking` is set (HOOK-11). Off until this is called. When it
    /// is set, a hook is still asked about only where one client answers everything
    /// ([`crate::answerers::Answerers::draws_plugin_hooks`]).
    pub fn asking_about_hooks(mut self, asking: bool) -> Self {
        self.asks_about_hooks = asking;
        self
    }

    /// Tell `watch` when the person approves a fetch or a line run with no sandbox, before the
    /// answer is acted on, and narrow who can answer to what it answers. A ceiling has no field for
    /// either, so no ceiling covers one (decision 18).
    pub(crate) fn watched_by(mut self, watch: Option<crate::widening::ScopeWatch>) -> Self {
        self.scope_watch = watch;
        self
    }

    /// The person approved `grant` for this turn in answer to the question numbered `question`:
    /// tell the scope watch, before anything that follows from it is sent.
    fn granted(&mut self, grant: crate::widening::Grant, question: Option<u64>) {
        let Some(watch) = &self.scope_watch else {
            return;
        };
        let session = &self.session;
        // Worked out while who can answer is held, so a client that leaves or is approved on the
        // host's thread meanwhile is not overwritten. A set that cannot be written is left as it
        // was; the host refuses an answer from a connection it stopped either way.
        self.answerers
            .set_by(|| {
                watch(
                    session,
                    &crate::widening::Widening::Granted(grant, question),
                )
            })
            .ok();
    }

    /// Send `title` with each plan question as the task's `title`: the task with each dropped
    /// file's marker replaced by its name, which the run's record is also titled by. Without it a
    /// plan question's `title` is its task.
    pub(crate) fn titling_plans(mut self, title: String) -> Self {
        self.plan_title = Some(title);
        self
    }

    /// Answer a question the person already answered in this session from `answered`, and keep
    /// what they answer from now on there.
    ///
    /// A confirmer without it remembers for itself alone, which is a turn: the session's memo is
    /// what lets a later turn's repeat of a question go unasked.
    pub(crate) fn remembering(mut self, answered: Arc<Mutex<AnswerMemo>>) -> Self {
        self.answered = answered;
        self
    }

    /// What this turn answered from memory instead of asking, one line for each question, in the
    /// words the terminal says it in.
    pub fn reused(&self) -> &[String] {
        &self.reused
    }

    /// The session's answers. A turn that panicked holding the lock left nothing half written,
    /// since the memo only ever gains or replaces a whole entry, so it is read as it stands.
    fn memo(&self) -> std::sync::MutexGuard<'_, AnswerMemo> {
        self.answered
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Read what the person types into this turn from `interjections` at each round boundary.
    pub(crate) fn taking_interjections(
        mut self,
        interjections: crate::running::Interjections,
    ) -> Self {
        self.interjections = interjections;
        self
    }

    /// Ask only what `answerers` says somebody can answer, and refuse the rest without showing it.
    pub(crate) fn answerable_by(mut self, answerers: crate::answerers::Answerers) -> Self {
        self.answerers = answerers;
        self
    }

    /// Whether a plan was put to the person and came back without a yes.
    ///
    /// A run that ends this way fails with the agent's sentence about an unapproved plan. A
    /// front end is sent this flag so that it does not have to read that sentence to tell a
    /// declined plan from a failed one.
    pub fn declined_a_plan(&self) -> bool {
        self.declined_a_plan
    }

    /// Put one question to whoever is watching, and block until it is answered.
    ///
    /// The whole of the asking is here, once, because every question has
    /// the same failure modes and each of them must resolve to refusal. Writing that several
    /// times would be four chances to get it wrong in a way no test distinguishes.
    ///
    /// `None` means nobody answered — a poisoned lock, a departed front-end, a closed
    /// session, a shutting-down process, or a reply to a different question. Every caller
    /// turns that into its own flavour of no.
    fn ask(
        &mut self,
        kind: Kind,
        event: &'static str,
        data: impl FnOnce(u64) -> Value,
    ) -> Option<Reply> {
        self.ask_where(kind, false, event, data)
    }

    /// The person's answer to the question about starting a server, or `None` where the wait was
    /// interrupted or nobody answered, which is not a decision. A refusal made because no client can
    /// answer ([`Reply::McpServerRefused`]) is not a person's no, so it is `None` as well. An accepted
    /// no is returned whether or not the turn was stopped as it arrived or after it, because the
    /// confirmer says what it
    /// received and the caller does not read the stop flag again to tell a no from an interrupted
    /// wait. A yes that arrives with the turn already stopped is not one (the stop wins).
    pub(crate) fn answer_to_start(
        &mut self,
        question: &bravebot_agent::servers::Question<'_>,
    ) -> Option<bravebot_agent::servers::Answer> {
        match self.ask_received(Kind::McpServer, false, "mcp-server.request", |id| {
            wire::mcp_server_request(id, question)
        }) {
            Some((Reply::McpServer(bravebot_agent::servers::Answer::No), _)) => {
                Some(bravebot_agent::servers::Answer::No)
            }
            Some((Reply::McpServer(answer), false)) => Some(answer),
            _ => None,
        }
    }

    /// As [`Self::ask`], for a question that only a connection that is not a device may answer
    /// where `local_only` is set: it is refused unasked where none can, checked under the same lock
    /// that registers it, and registered so that the loss of the last one refuses it.
    fn ask_where(
        &mut self,
        kind: Kind,
        local_only: bool,
        event: &'static str,
        data: impl FnOnce(u64) -> Value,
    ) -> Option<Reply> {
        self.ask_received(kind, local_only, event, data)
            .and_then(|(reply, stopped)| (!stopped).then_some(reply))
    }

    /// As [`Self::ask_where`], giving the reply that was received for the question with whether the
    /// turn was already stopped when it was, and `None` where no reply was received: the wait was
    /// interrupted, nobody could answer or the reply was for another question. A reply received is
    /// not dropped here for a stop, so a caller that must keep an accepted refusal does not have to
    /// ask the stop flag afterwards, which a stop that arrives in between would have changed.
    fn ask_received(
        &mut self,
        kind: Kind,
        local_only: bool,
        event: &'static str,
        data: impl FnOnce(u64) -> Value,
    ) -> Option<(Reply, bool)> {
        if self.cancel.is_cancelled() {
            return None;
        }
        // Registered before the question goes out, so an answer that arrives immediately
        // has something to match against. The other order has a race the front-end wins.
        let Ok(mut pending) = self.pending.lock() else {
            // Another thread panicked while holding this. Nothing can be registered, so
            // nothing can be answered, so nothing is approved.
            return None;
        };
        // Checked under the lock that registers the question. A narrowing after this point finds
        // the question registered and refuses it; one before it is seen here. Checked
        // anywhere else, a question could be registered between the two and wait for nobody.
        if !self.answerers.can_answer(kind) {
            return None;
        }
        if local_only
            && self
                .locally
                .as_ref()
                .is_some_and(|locally| !locally(&self.session, kind))
        {
            return None;
        }
        // From the session's own counter, so a later turn does not reuse a number. A counter with
        // nothing left refuses the question, like every other way of not asking.
        let id = next_question(&self.ids)?;
        *pending = Some(Question {
            id,
            kind,
            local_only,
        });
        self.emitter
            .send(Event::new(event, &self.session, data(id)));
        // Answering cannot consume a question before its display is published.
        drop(pending);

        // Blocks until the dispatch thread sends an answer, or until the sending end is
        // dropped — which is what a departed front-end, a closed session, or a shutting
        // down process looks like from here. All of them are refusals.
        let reply = loop {
            if self.cancel.is_cancelled() {
                break None;
            }
            match self
                .answers
                .recv_timeout(std::time::Duration::from_millis(50))
            {
                Ok(reply) => {
                    #[cfg(test)]
                    if let Some(received) = &self.on_received {
                        received();
                    }
                    break Some((reply, self.cancel.is_cancelled()));
                }
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => continue,
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break None,
            }
        };

        // Consumed either way. An id that is no longer pending cannot be answered again,
        // so an approval cannot be replayed against a second question.
        if let Ok(mut pending) = self.pending.lock() {
            *pending = None;
        }

        // Whoever cancelled the turn, if anyone did, stays the name on the view.
        self.emitter
            .view_answered(&self.session, id, crate::view::Acting::Same);

        // Belt and braces. `Running::answer` already refuses a reply whose kind does not
        // match the outstanding question, so this should be unreachable — and it is
        // checked anyway, because the cost of being wrong is an approval landing on a
        // question nobody was shown.
        reply.filter(|(reply, _)| reply.kind() == kind)
    }

    /// Put a question whose answer is a yes or a no, and read anything but a yes as a no.
    ///
    /// The whole of what a new approval of that shape needs from this type. Nobody answering, an
    /// answer to a different question and an answer that carries no decision all arrive at the
    /// refusal, so a kind added through here cannot be approved by a reply that was not about it.
    ///
    /// The kind is compared here as well as in [`Self::ask`], for the reason every other question
    /// in this file matches on its own variant: [`Reply::decision`] reads a yes out of any reply
    /// that is one, so without this the check in `ask` would be the only thing between a yes
    /// about a write and a request leaving the machine.
    fn yes_or_no(
        &mut self,
        kind: Kind,
        event: &'static str,
        data: impl FnOnce(u64) -> Value,
    ) -> Decision {
        self.ask(kind, event, data)
            .filter(|reply| reply.kind() == kind)
            .and_then(|reply| reply.decision())
            .unwrap_or(Decision::Reject)
    }
}

impl Confirmer for BridgeConfirmer {
    /// Ask whether to fetch one URL.
    ///
    /// The host goes out beside the URL, taken from it by the agent's parser, because the host is
    /// what a yes agrees to talk to and a URL can be written to read as another one. A yes is
    /// consent to that one request: what comes back stays quarantined whatever is answered, and
    /// nothing is remembered, so the next fetch asks again (FETCH-1, FETCH-3).
    fn confirm_fetch(&mut self, request: &FetchRequest) -> Decision {
        self.confirm_fetch_for_the_session(request).decision
    }

    /// A window may keep the host for the session (FETCH-3) where the agent says the question may
    /// keep it. A keep that arrives for a question that did not offer it is read as the one-time
    /// yes it also is, so a window cannot widen an answer its card did not offer.
    fn confirm_fetch_for_the_session(&mut self, request: &FetchRequest) -> FetchDecision {
        // A redirect's address is a remote server's choice, which a device is not shown, so the
        // question waits only on a connection that is not one.
        let mut asked = None;
        let may_keep = request.may_keep_host;
        let answered = self
            .ask_where(
                Kind::Fetch,
                request.redirected_from.is_some(),
                "fetch.request",
                |id| {
                    asked = Some(id);
                    wire::fetch_request(id, request)
                },
            )
            .filter(|reply| reply.kind() == Kind::Fetch);
        let decision = match answered {
            Some(Reply::Fetch(decision)) if decision.keep_host && !may_keep => {
                FetchDecision::once(decision.decision)
            }
            Some(Reply::Fetch(decision)) => decision,
            _ => FetchDecision::once(Decision::Reject),
        };
        if decision.decision == Decision::Approve {
            self.granted(crate::widening::Grant::Fetch, asked);
        }
        decision
    }

    /// Ask whether the planner may read a vouched file the scan found a credential in (CRED-15).
    ///
    /// The request names the file and each finding: a kind, a location and a masked preview. It
    /// carries no part of a value and no text of the file (CRED-19).
    ///
    /// An approval discloses the file to the model. It covers this file for the session and
    /// writes no rule. A refusal keeps the file's text from the planner, which is told why.
    fn confirm_exposing_read(&mut self, request: &ExposureRequest) -> Decision {
        self.yes_or_no(Kind::Exposure, "exposure.request", |id| {
            wire::exposure_request(id, request)
        })
    }

    /// Ask whether to offer an MCP server's tools to the model (SERVERS-8).
    ///
    /// The request carries each tool as the client drew it, the server's descriptions among them.
    /// A yes offers the list for this session and records nothing. A no offers none of its tools for the rest of this one.
    fn confirm_tool_list(&mut self, request: &ToolListRequest) -> Decision {
        self.yes_or_no(Kind::McpTools, "mcp-tools.request", |id| {
            wire::mcp_tools_request(id, request)
        })
    }

    /// Ask whether to make one call to an MCP server's tool (SERVERS-7).
    ///
    /// Answer 2, stop asking about this tool in this project, is kept only where the request says
    /// it can be recorded. A front end that sent it anyway gets answer 1, which is the narrower.
    ///
    /// A call to a server declared to ask every call is refused with no card, since the window
    /// draws none that says no answer to it lasts (SERVERS-21). The refusal says nobody was asked,
    /// so the planner and the person are not told that the person declined it.
    fn confirm_mcp_call(&mut self, request: &McpCallRequest) -> CallDecision {
        if request.asked_every_call {
            return CallDecision::unasked();
        }
        match self.ask(Kind::McpCall, "mcp-call.request", |id| {
            wire::mcp_call_request(id, request)
        }) {
            Some(Reply::McpCall(decision)) if decision.stand && !request.may_stand => {
                CallDecision::approve()
            }
            Some(Reply::McpCall(decision)) => decision,
            _ => CallDecision::reject(),
        }
    }

    /// Ask whether programs this session starts may reach a path outside the workspace
    /// (SANDBOX-28).
    ///
    /// The request names the path as the agent spells it, whether programs may write there, and
    /// the planner's reason. A yes lasts for this session and writes no rule. The agent binds the
    /// grant to its own request, not to anything the window sends back. A no leaves the path out
    /// of reach.
    fn confirm_path(&mut self, request: &bravebot_agent::confirm::PathRequest) -> Decision {
        self.yes_or_no(Kind::Path, "path.request", |id| {
            wire::path_request(id, request)
        })
    }

    /// Ask whether programs may reach more hosts through the session proxy (SANDBOX-24).
    ///
    /// The request names each host the program tried to reach and the list did not allow. A yes
    /// allows them for the rest of this session and writes no rule. A no leaves the connection
    /// refused.
    fn confirm_host(&mut self, request: &HostRequest) -> Decision {
        self.yes_or_no(Kind::Host, "host.request", |id| {
            wire::host_request(id, request)
        })
    }

    /// Whether a plugin's hook can be asked about: the session asks about hooks, and one client
    /// answers everything. An editor over ACP is such a client too, and the local host's sessions
    /// count as desktop ones, so neither check alone is enough (HOOK-11).
    fn can_ask_about_a_hook(&self) -> bool {
        self.asks_about_hooks && self.answerers.draws_plugin_hooks()
    }

    /// Never: no card draws a server's form in the window or the editor yet, so a request for input
    /// is answered `cancel` with nobody asked and the person is told (SERVERS-28, a known cost, as
    /// SERVERS-21 is for a call the window cannot draw). Stated here and not left to the default, so
    /// that putting the form to a client is a change to this line.
    fn can_put_a_server_question(&self) -> Result<(), bravebot_core::policy::NobodyToAsk> {
        Err(bravebot_core::policy::NobodyToAsk::Headless)
    }

    /// Ask whether a hook a plugin carries may run (HOOK-11).
    ///
    /// Refused unasked where [`Confirmer::can_ask_about_a_hook`] is false. The agent records a yes
    /// against the words it holds: the window's reply carries a decision and nothing else.
    fn confirm_hook(&mut self, request: &HookRequest) -> Decision {
        if !self.can_ask_about_a_hook() {
            return Decision::Reject;
        }
        self.yes_or_no(Kind::PluginHook, "plugin-hook.request", |id| {
            wire::plugin_hook_request(id, request)
        })
    }

    /// Declined without asking: the desktop hosts no background session, and a session offered no
    /// way to send is never asked (MSG-3).
    fn confirm_message(
        &mut self,
        _request: &bravebot_agent::confirm::MessageRequest,
    ) -> bravebot_agent::confirm::MessageDecision {
        bravebot_agent::confirm::MessageDecision::Decline
    }

    /// Ask whether a remote MCP server moved where its reply pointed (SERVERS-11).
    ///
    /// Nothing was sent there. A yes declares the server at the new address, and every later
    /// request to it goes there.
    fn confirm_move(&mut self, request: &MoveRequest) -> Decision {
        self.yes_or_no(Kind::McpMove, "mcp-move.request", |id| {
            wire::mcp_move_request(id, request)
        })
    }

    /// Ask whether to start a language server.
    ///
    /// The request names the language, the resolved binary, the tree it would index, and whether
    /// starting it runs build tooling. Build tooling runs code from the dependency tree with the
    /// person's own access (LSP-5).
    ///
    /// An approval starts one process for the session and is not remembered after it. It does
    /// not change how the server's answers are labelled.
    fn confirm_server(&mut self, request: &ServerRequest) -> Decision {
        self.yes_or_no(Kind::Server, "server.request", |id| {
            wire::server_request(id, request)
        })
    }

    /// Ask whether to run a frozen plan (MANIFEST-10).
    ///
    /// The request carries the task and every step. An approval covers this plan only and is not
    /// remembered. It does not approve the plan's writes: each write is still asked about when
    /// its step is reached.
    fn confirm_manifest(&mut self, request: &ManifestRequest) -> Decision {
        let title = self
            .plan_title
            .clone()
            .unwrap_or_else(|| request.task.clone());
        let decision = self.yes_or_no(Kind::Manifest, "manifest.request", |id| {
            wire::manifest_request(id, request, &title)
        });
        self.declined_a_plan = decision == Decision::Reject;
        decision
    }

    fn confirm_vetted_read(&mut self, request: &VetRequest) -> Decision {
        match self.ask(Kind::Vet, "vet.request", |id| {
            wire::vet_request(id, request)
        }) {
            Some(Reply::Vet(decision)) => decision,
            _ => Decision::Reject,
        }
    }

    // Whatever `turn.interject` left since the last boundary. Polling must neither block nor
    // consume an approval reply, and this reads a queue of its own, never the answers.
    fn interjection(&mut self) -> Option<String> {
        self.interjections.take()
    }

    // Read while the turn waits on a reply, so a line `turn.interject` adds then is seen as it
    // arrives (INPUT-46).
    fn arrival(&self) -> bravebot_agent::interjections::Arrival {
        self.interjections.arrival()
    }

    fn confirm_write(&mut self, request: &WriteRequest) -> WriteDecision {
        // A body nobody vouched for, an isolated processor's remark, or a request the approval
        // sends out is not shown to a device, so the question waits only on a connection that is
        // not one.
        let local_only =
            request.untrusted || request.remark.is_some() || request.outgoing.is_some();
        match self.ask_where(Kind::Write, local_only, "confirm.request", |id| {
            wire::write_request(id, request)
        }) {
            Some(Reply::Write(decision)) => decision,
            _ => WriteDecision::reject(),
        }
    }

    /// Ask whether to run a pipeline.
    ///
    /// The refusal is the interesting path, and it refuses **without** remembering:
    /// a single unanswered "no" costs one command, where a remembered one would vouch for
    /// a program on the strength of a question nobody saw. `RunDecision::reject()` is that
    /// pair, and it is what every failure here resolves to.
    ///
    /// A line asked to run with no sandbox (SANDBOX-29) is put only to a client that draws it as
    /// unconfined, and refused unasked where the client may not. A yes to it is a yes to that line
    /// once: an answer that names a standing one is not acted on.
    fn confirm_run(&mut self, request: &RunRequest) -> RunDecision {
        if request.unconfined && !self.answerers.draws_unconfined_runs() {
            return RunDecision::reject();
        }
        let mut asked = None;
        match self.ask(Kind::Run, "run.request", |id| {
            asked = Some(id);
            wire::run_request(id, request)
        }) {
            // Rebuilt from whether it approved, so no standing answer survives and a no stays a no.
            // A note is kept where the answer could carry one.
            Some(Reply::Run(decision)) if request.unconfined => {
                let once = if decision.approved() {
                    self.granted(crate::widening::Grant::UnconfinedRun, asked);
                    RunDecision::approve()
                } else {
                    RunDecision::reject()
                };
                match decision.note() {
                    Some(note) => once.with_note(note),
                    None => once,
                }
            }
            Some(Reply::Run(decision)) => decision,
            _ => RunDecision::reject(),
        }
    }

    /// Ask whether the planner may read what a command printed.
    ///
    /// The one question here whose answer rests on bytes rather than on a prediction, so
    /// the bytes go on the wire — see [`wire::output_request`] for why that is the point of
    /// the question rather than a leak, and what it means for a front-end.
    fn confirm_read_output(&mut self, request: &OutputRequest) -> Decision {
        match self.ask(Kind::Output, "output.request", |id| {
            wire::output_request(id, request)
        }) {
            Some(Reply::Output(decision)) => decision,
            _ => Decision::Reject,
        }
    }

    /// Ask whether to vouch for a quarantined file the model wants to read.
    ///
    /// A yes writes a standing rule into the trust map, so it outlives the turn that asked
    /// — which is exactly why an unanswered one must not be read as one.
    fn confirm_vouch(&mut self, request: &VouchRequest) -> Decision {
        match self.ask(Kind::Vouch, "vouch.request", |id| {
            wire::vouch_request(id, request)
        }) {
            Some(Reply::Vouch(decision)) => decision,
            _ => Decision::Reject,
        }
    }

    /// Put a series of questions to the person.
    ///
    /// The only one of the five that is not a yes or a no, and the only one where the empty
    /// reply is the right way to say nothing: the contract asks for **no answers at all**
    /// when nobody could be asked, rather than a decline for each question. The kernel reads
    /// a missing answer as a decline anyway, and saying nothing is the one reply that cannot
    /// be wrong about how many questions there were.
    ///
    /// So a decline the person actually made and a question that never reached them arrive
    /// at the same place by different routes, and only one of them claims a person chose it.
    ///
    /// Answers are read against the prompts they answer, which is what stops a front-end
    /// returning an index for a choice that does not exist.
    ///
    /// A question the person answered earlier in the session is not put again. What is put is the
    /// rest of the series, and the remembered answers are woven back in at their own places. What
    /// a front end's reply carries is remembered, a decline among it, since [`wire::answers`] reads
    /// an entry it cannot use as one and that is what the planner is told. A question nobody could
    /// be asked, or that the reply has no entry for, stays unsettled.
    fn ask_user(&mut self, asking: &Asking) -> Vec<Answer> {
        // A server's form is never put here: no card draws it, and what a person typed in one would
        // be kept in the session's memory by the lines below. Nobody could be asked, which is no
        // answers (SERVERS-28). Out of reach today, since `can_put_a_server_question` says no.
        if asking.server.is_some() {
            return Vec::new();
        }
        // A planner that loops back over a decision does not make the person restate it, and a
        // series where some are settled puts only the rest (ASK-8).
        let settled = self.memo().read(asking);
        for prompt in settled.reused() {
            let said = bravebot_i18n::t!(session_answered_already, question = &prompt.question)
                .to_string();
            // Once for each question, however many times the turn asked it.
            if !self.reused.contains(&said) {
                self.reused.push(said);
            }
        }
        if settled.is_settled() {
            return settled.finish(&mut self.memo(), Vec::new());
        }

        match self.ask(Kind::Ask, "ask.request", |id| {
            wire::ask_request(id, settled.outstanding())
        }) {
            Some(Reply::Ask(answers)) => {
                let fresh = wire::fitted(answers, settled.outstanding());
                // Said to the window as data, from the values it was asked for and gave back, once
                // for the questions put (ASK-13). It is for the screen: the planner is told the
                // answers by the call's result, and a front end that answered nothing is not drawn
                // as having skipped.
                if !fresh.is_empty() {
                    self.emitter.send(Event::new(
                        "ask.settled",
                        &self.session,
                        wire::ask_settled(settled.outstanding(), &fresh),
                    ));
                }
                settled.finish(&mut self.memo(), fresh)
            }
            // Nobody could be asked. What the person answered before still stands, and the rest
            // is not remembered as declined.
            _ if settled.reuses_any() => settled.finish(&mut self.memo(), Vec::new()),
            _ => Vec::new(),
        }
    }
}

/// The questions put while a session's MCP servers start, through the same channel a turn's
/// questions take.
///
/// A window is always there to answer, so nobody being present is never the reason a server is
/// left out. A turn stopped while one of these is waiting answers it no, as every other question
/// here is answered.
impl bravebot_agent::servers::Asker for BridgeConfirmer {
    fn anybody_there(&self) -> bool {
        true
    }

    /// Never: the window has a person to approve a start and no card that draws a server's form, so
    /// a server started here is not told it may ask (SERVERS-28, a known cost). Stated here and not
    /// left to the default, so that drawing the form is a change to this line, beside
    /// [`Confirmer::can_put_a_server_question`].
    fn can_put_a_form(&self) -> bool {
        false
    }

    /// Ask whether to use a server a project requests (SERVERS-4).
    fn ask_to_start(
        &mut self,
        question: &bravebot_agent::servers::Question<'_>,
    ) -> bravebot_agent::servers::Answer {
        self.answer_to_start(question)
            .unwrap_or(bravebot_agent::servers::Answer::No)
    }

    /// Ask whether a server whose handshake was redirected moved there (SERVERS-11). The same
    /// question, and the same card, as [`Confirmer::confirm_move`].
    fn ask_to_move(&mut self, request: &MoveRequest) -> bool {
        self.confirm_move(request) == Decision::Approve
    }
}

#[cfg(test)]
#[path = "answering_tests.rs"]
mod answering_tests;

#[cfg(test)]
#[path = "notice_tests.rs"]
mod notice_tests;

#[cfg(test)]
#[path = "written_tests.rs"]
mod written_tests;

#[cfg(test)]
#[path = "mode_event_tests.rs"]
mod mode_event_tests;

#[cfg(test)]
#[path = "usage_tests.rs"]
mod usage_tests;
