//! What a turn is asked to do: the [`Task`] a caller builds, and what it carries.

use base64::Engine;
use bravebot_aichat::protocol::{Effort, ImageUrl, Part};
use bravebot_core::capability::{Capability, CapabilitySet};
use bravebot_core::permissions::Permissions;
use std::path::PathBuf;

use super::MAX_TOOL_ROUNDS;
use crate::conversation::Composed;
use crate::open_loops::Loops;
use crate::tools;

/// The interface a person is using to talk to the planner, as the front end that builds the task
/// says it (INSTR-9).
///
/// Defined here and supplied by the caller, because this crate cannot see which front end is
/// calling it and does not depend on the crate that records one. It selects one of three fixed
/// sentences and nothing else: no file, tool result or record decides it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FrontEnd {
    /// The full-screen terminal interface.
    Terminal,
    /// The desktop application.
    Desktop,
    /// An editor that hosts the session over the Agent Client Protocol.
    Editor,
}

impl FrontEnd {
    /// The sentence the planner's system prompt carries for this front end.
    pub const fn sentence(self) -> &'static str {
        match self {
            Self::Terminal => "The person is using the terminal client.",
            Self::Desktop => "The person is using the desktop app.",
            Self::Editor => {
                "The person is using an editor that hosts this session over the Agent Client Protocol."
            }
        }
    }
}

/// A file the user attached, to be carried rather than read as text.
///
/// Separate from [`Task::files`] because the two differ in what reaches the planner: a context
/// file arrives as text in a message, an attachment as bytes in a part. Trusted for the same
/// reason though, which is that the user named it.
#[derive(Debug, Clone)]
pub struct Attachment {
    /// Workspace-relative, and routing: it decides which file is opened.
    pub path: String,
    /// The media type to name in the URI, chosen by the interface from a closed table of
    /// extensions.
    ///
    /// Not routing. It cannot redirect anything, since the path alone decides what is opened, and
    /// it is one of a handful of constants rather than anything a user or a model composed.
    pub media: String,
}

/// What `--system-prompt` and `--append-system-prompt` named (CLI-19).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SystemPrompts {
    /// Stands in for [`OPENING`] alone. Everything after it in the prompt stays, so the planner
    /// still has the guidance its refusals and its quarantine rest on.
    ///
    /// [`OPENING`]: super::OPENING
    pub replacing: Option<String>,
    /// Added to the standing instructions as the last source, after the project's `AGENTS.md`
    /// (INSTR-10). A delegate is given this one and not the other.
    pub appending: Option<String>,
}

/// What the person who started a run said it may spend before it stops (TURN-14, CLI-38).
///
/// Counts the driver keeps itself, rounds made and tokens the backends reported, so reaching one
/// depends on no reply and no tool result. `None` is no limit of the person's, which leaves the run
/// to [`Task::rounds`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RunLimits {
    /// The most rounds of tool calls the run may make. A planner that asks for another round after
    /// that many ends the run, and the round it asked for is not run.
    pub rounds: Option<usize>,
    /// The most tokens the run may have spent when it is about to send a request. A request already
    /// sent is paid for whatever it came to, so the total passes this by the round that reached it.
    pub tokens: Option<u64>,
    /// The most whole seconds the run may have been going when it is about to send a request. The
    /// count starts when the turn does. A request already sent is waited for, so the run passes
    /// this by as long as that request took.
    ///
    /// Also what delegation reads: a run under this limit starts no delegate with
    /// `INTEGRATION_RESERVE` (in `bravebot_core::policy`) or less of it left (DELEGATE-29).
    pub seconds: Option<u64>,
}

/// What takes the next look at a turn's line once the turn ends, as the caller says it.
///
/// More than a flag, because "nothing asks again" and "something else of this session's asks
/// again" are both reasons the turn may not arrange a look itself, and they want different words:
/// a turn told nothing will ask again says so to the person, which is false where the session's
/// own loop, goal or watch is about to start another turn. Read only where the turn is not a tick.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum LaterLook {
    /// Nothing will ask this turn's line again: a caller that runs a turn and stops, or a line
    /// this program wrote rather than the person.
    #[default]
    Nothing,
    /// The caller sends this turn's line again after a wait the turn asks for, so the turn
    /// arranges its own later look.
    ThisTurnArranges,
    /// The person typed the line while this session's loop is running. The loop starts its next
    /// tick on its own line, and a wait this turn asked for would be dropped.
    UnderALoop,
    /// The person typed the line while this session works towards a goal. The goal sends the
    /// work back on its own, and a wait this turn asked for would be dropped.
    UnderAGoal,
    /// The person typed the line while this session holds a standing watch. The watch starts a
    /// turn when its file changes, and a wait this turn asked for would be dropped.
    UnderAWatch,
}

impl LaterLook {
    /// What takes the next look at a line, from what the caller knows of the line and of the
    /// session it was typed into. The one place the rule is written, so the terminal, the desktop
    /// bridge and a one-shot `--goal` run cannot drift apart on it (SCHED-6).
    ///
    /// The order is the rule. A line this program wrote is one nothing sends again, whatever the
    /// session holds: a loop, goal or watch repeats or answers the person's line, never the
    /// driver's sentence. Then a loop, a goal and a watch, in that order: a session keeps one of
    /// the three at a time, and the order settles a state that holds more than one. A goal the
    /// person paused sends nothing back until it is resumed, so a line under one is answered as
    /// one nothing sends again. Only where the session holds none of the three does the caller's
    /// own habit decide: a caller that sends the line again after a wait has the turn arrange it.
    ///
    /// Every input is the session's own state or who wrote the line, never the line itself.
    pub fn for_line(line: AboutTheLine) -> Self {
        if !line.the_persons {
            LaterLook::Nothing
        } else if line.loop_live {
            LaterLook::UnderALoop
        } else {
            match line.goal {
                GoalHeld::InForce => LaterLook::UnderAGoal,
                GoalHeld::Paused => LaterLook::Nothing,
                GoalHeld::None if line.watch_live => LaterLook::UnderAWatch,
                GoalHeld::None if line.sent_again_after_a_wait => LaterLook::ThisTurnArranges,
                GoalHeld::None => LaterLook::Nothing,
            }
        }
    }

    /// Whether the turn arranges its own later look, which is the one case a wait it asks for is
    /// kept.
    pub fn this_turn_arranges(self) -> bool {
        self == LaterLook::ThisTurnArranges
    }
}

/// What [`LaterLook::for_line`] is told: who wrote the line, what the caller does with a wait,
/// and what the session holds as the line is sent. Each client reads these from its own state.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "each flag is a separate fact about the line or the session, set by the client and \
              read once by `LaterLook::for_line`"
)]
pub struct AboutTheLine {
    /// The person wrote the line, rather than this program (`/init`, `/review`, a goal's
    /// carry-on, a watch's firing).
    pub the_persons: bool,
    /// The caller sends the line again after a wait the turn asks for, which the terminal and the
    /// desktop bridge do for a line the person typed, and a one-shot run does not.
    pub sent_again_after_a_wait: bool,
    /// A loop is live in the session.
    pub loop_live: bool,
    /// What the session holds of a goal.
    pub goal: GoalHeld,
    /// A standing watch is live in the session.
    pub watch_live: bool,
}

/// Whether a session holds a goal, and whether the person paused it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum GoalHeld {
    /// No goal is set.
    #[default]
    None,
    /// A goal is set and sends the work back while its condition is unmet.
    InForce,
    /// A goal is set and the person paused it, so it sends nothing back until it is resumed.
    Paused,
}

/// What a delegate takes from the turn that started it so that its requests share a prefix with
/// that turn's: the tool list as built and the system prompt without the kept facts, which a
/// delegate is never given.
#[derive(Debug, Clone)]
pub struct Inherited {
    pub tools: Vec<bravebot_aichat::protocol::Tool>,
    pub system: crate::request_view::Prompt,
    /// Whether the turn that started the delegate may call `job_output`, the one tool that answers
    /// a delegate's question: its list holds `job_output` and its own kind may call it. A reader
    /// that shares its parent's list holds `job_output` and may not call it, so neither its
    /// delegates nor those of a `--no-shell` planner are offered `need_input` (DELEGATE-72).
    pub parent_may_answer: bool,
}

impl Inherited {
    /// Whether `tools` holds `job_output`, one of the two facts [`Inherited::parent_may_answer`]
    /// records. The other is whether the turn's kind may call it.
    pub fn may_answer(tools: &[bravebot_aichat::protocol::Tool]) -> bool {
        tools.iter().any(|tool| tool.function.name == "job_output")
    }
}

/// What a turn is asked to do.
#[derive(Debug, Clone)]
pub struct Task {
    /// An operator selection, never taken from a prompt or a tool argument.
    pub(super) board_retry: Option<bravebot_core::board::Retry>,
    pub(super) board_release: bool,
    pub(crate) file_authority: Option<bravebot_core::file_authority::FileAuthority>,
    /// The session's background jobs, where the session keeps them between turns (RUN-15).
    ///
    /// `None` for a one-shot run, an incognito session and every delegate, whose jobs end with
    /// the turn that started them.
    pub(crate) jobs: Option<tools::SessionJobs>,
    /// The keys of the kept facts already put in front of the planner on this session, so a fact is
    /// injected once per session (RECALL-9).
    ///
    /// Supplied by the session, which holds it across turns and resume. Empty by default, which is
    /// a caller that keeps nothing between turns: every turn then injects afresh.
    pub injected_facts: std::collections::BTreeSet<String>,
    /// The tools the planner loaded with `load_tool` earlier in this session, in the order it
    /// loaded them, which the turn offers from its first request (TOOL-8).
    ///
    /// Names only select among the tools the turn holds back: a name the turn does not hold back
    /// is ignored. A delegate that inherited its parent's list is sent it as it was, so it ignores
    /// them all. Supplied by the session, which holds them across turns. Empty by default, which
    /// is a caller that keeps nothing between turns.
    pub loaded_tools: Vec<String>,
    /// The user's instruction. The only trusted input.
    pub prompt: String,
    /// Why this prompt exists, where nobody typed it.
    ///
    /// `None` for a line a person wrote, which is nearly every turn. A watch firing submits an
    /// ordinary turn whose prompt the agent composed, and a transcript drawn later has nothing
    /// but the sentence to go on unless the record says so. See [`Composed`].
    pub composed: Option<Composed>,
    /// Whether the driver wrote this prompt and no person typed it, which the view of the request
    /// says of it. Set only by a caller that composed the line itself.
    pub driver_wrote_the_prompt: bool,
    /// Whether the prompt is a task a voice model handed over from microphone audio and the person
    /// confirmed with a key. Such a prompt is also written by the driver for `@path` purposes, so
    /// a spoken name vouches for no file, and is recorded and labelled as the voice model's words.
    pub from_a_voice_task: bool,
    /// Whether a question put to this run reaches nobody, as in a one-shot run (ASK-7). Set only by
    /// a caller that knows, from how it was started, that it has no one to ask; the system prompt
    /// then tells the planner to say in its reply what the person can do on another run (TURN-16).
    pub nobody_answers: bool,
    /// The open loops of earlier turns the planner is told of at the start of the turn, where they
    /// changed since it was last told (OPEN-4). The running jobs it names are read again when the
    /// message is sent.
    pub open_loops: Option<Loops>,
    /// Whether the caller shows the person the open loops at the end of a turn, which then says
    /// nothing of its own about changes left unbuilt (OPEN-3).
    pub shows_open_loops: bool,
    /// Workspace-relative files to include as context. Trusted because the user named
    /// them, not the model.
    pub files: Vec<String>,
    /// Files the user attached, carried as bytes rather than read as text.
    pub attachments: Vec<Attachment>,
    /// Text files the user dropped on the window.
    ///
    /// Context, exactly as [`Task::files`] is and trusted for the same reason, and kept apart from
    /// them only because a drop may name a file outside the workspace: the path came from a
    /// gesture rather than from anything a model said. Nothing else in the directory it came from
    /// becomes reachable.
    pub dropped_text: Vec<String>,
    /// Parts of past sessions the person named with `@session:<id>`, as `(id, text)`.
    ///
    /// Part of the person's own message, which is what the person did: they typed the name and
    /// sent the line. The text is read out of a stored record by the caller, and a record holds
    /// only what a planner could hold (SESSION-2), so no untrusted byte comes in this way. The
    /// driver carries it and branches on none of it.
    pub session_excerpts: Vec<(String, String)>,
    /// Input piped into the process on stdin.
    ///
    /// Untrusted, unlike [`Task::files`]. Naming a file says which bytes the user meant; a pipe
    /// says only that some bytes arrived, and `gh pr diff` carries whatever the author of the
    /// pull request wrote. So the planner is shown a reference, never the bytes.
    pub piped: Option<String>,
    /// A stored recipe whose steps are this run's plan, in place of one a planner writes
    /// ([recipes.md](../../../../docs/specs/recipes.md)). Only a manifest run reads it.
    pub recipe: Option<crate::recipe::Request>,
    /// A prompt of an MCP server the person ran by typing its name at the start of the line.
    ///
    /// The words are the person's own, so they are carried as they are. What the server returns is
    /// not: the turn fetches it and holds it as a reference, untrusted and private, so the planner
    /// is shown a handle and never the text (MCP-11).
    pub mcp_prompt: Option<crate::mcp::PromptRequest>,
    /// A held event of an MCP server the person asked to have read, as the server's alias and the
    /// name of one of the fixed questions (SERVERS-29). Both are the person's own typing and are
    /// compared whole against the session's servers and the closed set of questions, so nothing an
    /// event holds chooses either. The turn has a processor read the oldest event and tells the
    /// planner one sentence and a reference to a choice it is not shown.
    pub event_read: Option<(String, bravebot_core::processor::EventQuestion)>,
    /// Whether the lines a running turn takes were sent on a channel the person vouched for with a
    /// flag they typed, rather than typed at a keyboard (CLI-36).
    ///
    /// `false` for every caller but a one-shot run reading `--input-format lines` with
    /// `--trust-input-lines`. It changes what the audit trail says an interjection was and nothing
    /// else: the line is the person's words either way, and may not route either way.
    pub vouched_channel: bool,
    /// Images the user pasted, carried with the prompt they were pasted into.
    ///
    /// Trusted for the reason [`Task::prompt`] is, and by the same act: the user copied something
    /// and pressed a key. The caveat is shell mode's, and stated in
    /// [`Policy::admit_pasted_image`]: a screenshot of a hostile page carries a stranger's words
    /// into the context as though the user had written them.
    ///
    /// [`Policy::admit_pasted_image`]: bravebot_core::policy::Policy::admit_pasted_image
    pub images: Vec<PastedImage>,
    /// The `run` line the driver runs after this delegate's last round, whose exit status says
    /// whether it passed (DELEGATE-81). Written from the person's settings and from
    /// nothing a model wrote. `None` for every task that is not a checked delegate's.
    pub(crate) check: Option<String>,
    /// The user's own directory, holding standing instructions and skills.
    ///
    /// Supplied by the caller rather than read from the environment, and `None` by default. A
    /// library that reached for `$HOME` behind its callers' backs would make every test depend
    /// on whatever the developer happened to have installed, and a run would differ from the
    /// same run elsewhere for reasons nothing in the task described.
    pub home: Option<PathBuf>,
    /// The user's profile directory, which is the directory `home` sits inside.
    ///
    /// What a leading `~` in a command line the planner sends stands for (CMDLINE-4). Carried
    /// beside `home` rather than derived from it, because the two answer different questions and
    /// the four things read out of `home` all want the state directory: a `~` names a file of the
    /// user's, and resolving it against `~/.bravebot` would put every home-relative path the
    /// planner writes inside the directory this program keeps its own files in.
    ///
    /// Supplied by the caller for the reason `home` is, and `None` by default, which refuses a
    /// `~` for want of anything to stand for rather than guessing at one.
    pub profile: Option<PathBuf>,
    /// The directory the platform keeps this user's disposable files in, where the copy of a
    /// picture goes that a person opens before letting the planner see it (VET-4).
    ///
    /// Supplied by the caller for the reason `home` is, and `None` by default, which refuses that
    /// prompt rather than writing the copy anywhere this library chose.
    pub cache: Option<PathBuf>,
    /// The run prompts this session has already put to the person, by program and arguments.
    ///
    /// Empty by default and for a caller that keeps nothing between turns. It grants nothing and
    /// no gate reads it: what it decides is whether a run prompt says that this line's arguments
    /// have already differed and so that a pattern in a settings file is what ends the asking.
    ///
    /// Carried by the caller for the reason `home` and `remembering` are: a turn is where a prompt
    /// is drawn, and a session is where somebody answers the same shape of prompt all day.
    pub asked_about: bravebot_core::programs::AskedAbout,
    /// The files this session has been asked about, and agreed to the planner being given.
    ///
    /// Empty by default and for a caller that keeps nothing between turns, which costs one extra
    /// question about each such file per turn rather than anything a gate reads: the read was
    /// already allowed by the trust map before the scan ran.
    ///
    /// Carried by the caller for the reason [`Task::asked_about`] is: a turn is where a question
    /// is drawn, and a session is where somebody answers the same one all day.
    pub exposed: bravebot_core::credentials::Exposed,
    /// The session this turn belongs to, where a run prompt's answer may outlive it.
    ///
    /// `None` by default and for every turn with nobody to put a prompt to: a one-shot run, a
    /// session whose channel has closed. Such a turn reads no record of remembered lines and writes
    /// none, because what a record answers is a prompt, and where no prompt can be drawn it would
    /// be saying instead which effects may happen with nobody there to see them.
    ///
    /// The session's own identifier rather than a flag, because the reading back has to say which
    /// answers a person is still carrying from an earlier session and a flat list cannot.
    /// Supplied per turn for the reason `home` is: which session this is belongs to the caller.
    pub remembering: Option<String>,
    /// A model the planner may put a question to, when the session named one.
    ///
    /// `None` leaves it to the `advisorModel` setting, which may name none. Never offered on a
    /// delegate's turn: a delegate is not shown the tool and a call to it is answered as an
    /// unknown name.
    pub advisor: Option<String>,
    /// A model for `image_generate`, when the session named one.
    ///
    /// `None` leaves it to the `imageModel` setting, which may name none. `Some("")` turns the
    /// tool off for this session even when `imageModel` is set. Never offered on a delegate's
    /// turn.
    pub image_model: Option<String>,
    /// Where messages from other sessions wait for this session's planner (MSG-6).
    ///
    /// `None` for every session that is not a background one, and for every delegate: a delegate's
    /// task came from a planner, so a message aimed at the session is for the planner that started
    /// it and stays in the inbox for that planner's next request.
    ///
    /// A caller that sets one also implements [`Reporter::session_message`], which is the only thing
    /// that shows the person a message going in: the default says nothing, and a planner that
    /// changes course on a message nobody saw arrive reads as one that changed its mind unprompted.
    ///
    /// [`Reporter::session_message`]: crate::report::Reporter::session_message
    pub inbox: Option<std::sync::Arc<dyn crate::messages::Inbox>>,
    /// What finds the earlier excerpts a turn over its budget sends in place of a summary, or
    /// `None` where the turn compacts as it always has
    /// ([RETRIEVE-17](../../../../docs/specs/retrieval.md#RETRIEVE-17)).
    ///
    /// Set by the bridge for a bot's turn with the setting on and for nothing else. A delegate
    /// never retrieves, since its conversation is its own and not the record the vectors are of.
    pub retriever: Option<std::sync::Arc<dyn crate::retrieval::Retriever>>,
    /// How this session reaches the other background sessions, or `None` where it cannot send
    /// (MSG-12).
    ///
    /// `None` for every session that is not a background one and for every delegate, so none of
    /// them is offered `message_session` and a call to it by name is answered as an unknown name.
    /// A caller that sets one also implements [`Reporter::message_sent`] and answers
    /// [`Confirmer::confirm_message`]: the first is the only thing that shows the person a message
    /// going out under a standing answer, and the second is where the person approves the target.
    ///
    /// [`Reporter::message_sent`]: crate::report::Reporter::message_sent
    /// [`Confirmer::confirm_message`]: crate::confirm::Confirmer::confirm_message
    pub courier: Option<std::sync::Arc<dyn crate::messages::Courier>>,
    /// Whether the front end running this turn writes the links `set_link` records to the session
    /// record (SETLINK-2).
    ///
    /// `false` unless a caller says so, because a default cannot know whether anything keeps a link
    /// once the turn returns. A one-shot run, `--plain`, a goal run and a manifest run drop them, so
    /// the planner is not offered a tool whose "recorded" would be untrue.
    pub keeps_links: bool,
    /// Whether every built-in this turn would offer is offered in full from its first request,
    /// with none held back for `load_tool` (TOOL-8).
    ///
    /// `false` unless a caller says so, so every front end holds back what is outside the core
    /// list. No front end sets it: a manifest run's planning requests carry no tool list at all
    /// (MANIFEST-5), so they have nothing to hold back. A test of a held-back tool's own behaviour
    /// sets it so the script does not have to load the tool first. The delegates the turn starts
    /// take it as they take its deadlines. Read from the task alone, never from anything the turn
    /// reads.
    pub every_tool_in_full: bool,
    /// The tool list and system prompt of the turn that started this delegate, as that turn's next
    /// request sends them, so the delegate's request begins with the same bytes (DELEGATE-35).
    /// `None` for every turn that is not a delegate started by one, which builds its own.
    pub inherited: Option<Inherited>,
    /// The front end the person is using, where the caller says so (INSTR-9).
    ///
    /// `None` unless a caller says so, and then the prompt says nothing about one: a default would
    /// guess for every caller that has no person at an interface, such as a one-shot run, a goal
    /// run or a delegate. Supplied per turn from the front end running now and never read back from
    /// a session record, so a session resumed in another front end names the one in use.
    pub front_end: Option<FrontEnd>,
    /// The owner and repository a bare issue or pull request number in a command is read as
    /// belonging to: the session's own `/pr` or `/issue` link, where it has one (PANEL-16).
    pub default_repository: Option<(String, String)>,
    /// Which of the session's links its record holds, as two booleans and never an address. A
    /// creation is told how the session learns its number only where the record holds no link of
    /// that kind (PANEL-18). Supplied per turn by the front end, and empty where it keeps none.
    pub held_links: crate::links::HeldLinks,
    /// The kind of item a command of an earlier turn created and no later call has named yet
    /// (PANEL-18), so the first call of this turn that names an item of that kind sets the link, as
    /// it would in the turn that created it. Ignored where the record holds a link of that kind.
    /// Supplied per turn by the front end from the session's record, and `None` where it keeps none.
    pub awaited_link: Option<crate::links::LinkKind>,
    /// The model to request, when the user has chosen one.
    ///
    /// `None` means the configured default applies. Supplied per turn rather than read here for
    /// the same reason as `home`: where the choice is stored is the caller's business, and a turn
    /// should not differ from the same turn elsewhere for reasons the task does not state.
    pub model: Option<String>,
    /// How hard to think, when the user has asked for a level.
    ///
    /// `None` leaves the service its own default, which is what a build nobody has asked sends.
    /// Supplied per turn for the reason `model` is: where the choice is kept is the caller's
    /// business.
    pub effort: Option<Effort>,
    /// The named option set of the model a person picked, which the model's request carries as its
    /// `options` are ([BACKEND-45](../../../../docs/specs/backends.md#BACKEND-45)).
    ///
    /// `None` is the body a model's `options` alone make. Supplied per turn for the reason `model`
    /// is, and never chosen here: a name nobody typed is not asked for.
    pub variant: Option<String>,
    /// The session this turn belongs to, as far as the ChatGPT account is concerned: the identifier
    /// its requests carry and the effort level they are held to
    /// ([CHATGPT-10](../../../../docs/specs/chatgpt-sign-in.md#CHATGPT-10)).
    ///
    /// Said by a caller that keeps a session across turns, once when the session begins, so each
    /// turn of it is built with the same one. Left unsaid, the task is a session of its own and
    /// begins one the first time a request asks, at the level the task asks for: a one-shot run and
    /// a delegate are that. Every clone of a task is in the session the task is in, whether it was
    /// made before the session began or after, so the rounds of a goal run, which are made from
    /// clones of its first task, are one session. A caller that builds a task for each turn of a
    /// session and does not say would give each turn an identifier of its own, so the turns of a
    /// session would not carry the one identifier the service's cache hits were seen with.
    account: std::sync::Arc<std::sync::OnceLock<crate::chatgpt::AccountSession>>,
    /// The schema the person running this task supplied for its reply, sent with each of the
    /// planner's requests.
    ///
    /// The planner's own requests only: a delegate is built with none, and a compaction summary and
    /// a manifest step are not the reply the person asked a shape of. Held here rather than checked
    /// here, because whether the finished reply conforms is the caller's question to put once the
    /// turn has ended.
    pub output_schema: Option<crate::output_schema::OutputSchema>,
    /// How many tool-calling rounds this turn may make, or `None` for no bound.
    ///
    /// The caller's business, like `model` and `home`, because the right answer depends on who is
    /// there. A person watching a turn is a better bound than any number: they can see what it is
    /// doing, and a stop reaches it mid-round. A bound would only interrupt work that was going
    /// fine. So the interface passes `None`, and an unattended run passes
    /// [`MAX_TOOL_ROUNDS`], where nothing else can end a loop.
    pub rounds: Option<usize>,
    /// What the person who started this run said it may spend, which ends the run where
    /// [`Task::rounds`] takes its tools away (TURN-14).
    ///
    /// Empty unless a caller says otherwise, and only a caller with a flag to read them from does.
    /// A delegate carries none: its bounds are its definition's, and what it spends reaches the
    /// run's total when it is collected.
    pub limits: RunLimits,
    /// The instant the run that started this delegate was to end by, where a person bounded that
    /// run by seconds, which the delegates this one starts are checked against (DELEGATE-29).
    /// `None` for a turn, whose own limit is in [`Task::limits`], and for a delegate of a run with
    /// no such limit.
    pub(crate) spawn_deadline: Option<std::time::Instant>,
    /// The session's spend limit, which the turn asks about before a request that would go past it
    /// (TURN-8). Empty unless a caller with a person in front of it sets one, for the reason
    /// `rounds` is the caller's: only that caller can put the question.
    pub spend_limit: crate::spend_limit::SpendLimit,
    /// What the session had spent before this turn, which the limit is read against together with
    /// what the turn has spent so far.
    pub spent_before: u64,
    /// The token a person sets to stop this one delegate, where the task is a delegate's.
    ///
    /// Read at a round boundary and treated as that round's limit: the delegate loses its tools
    /// and answers with what it has (DELEGATE-25). `None` for a turn, which has the stop keys.
    pub stop: Option<bravebot_core::cancel::DelegateStop>,
    /// Where a delegate stands in the order its call's first requests go out in (DELEGATE-35).
    /// `None` for a turn and for a call that started one delegate.
    pub(crate) first_request: Option<crate::delegate::FirstRequest>,
    /// Where this run's delegates append the record of their requests and answers, in a swarm run.
    /// `None` for a turn that is not in swarm mode, and for the turn itself, which
    /// keeps its own in the state that starts the delegates; a delegate holds its turn's.
    pub(crate) swarm_record: Option<crate::swarm_record::SwarmRecord>,
    /// How much of what a program printed may enter this turn's conversation, or `None` for the
    /// built-in cap.
    ///
    /// The caller's business for the reason `rounds` is: both are budgets on the same context, and
    /// which of a settings file's layers named this one is something only the caller that read them
    /// knows. `None` rather than the built-in number, so the default lives in one place
    /// ([`crate::tools::OUTPUT_CAP`]) and a caller saying "unchanged" is not a second copy of it.
    pub output_cap: Option<usize>,
    /// The most one `download_url` call this turn makes may write to a file, or `None` for the
    /// built-in cap ([`crate::tools::DOWNLOAD_CAP`]).
    ///
    /// The caller's business for the reason `output_cap` is: it is what `download.maxBytes` came to
    /// across the layers of a settings file only the caller read.
    pub download_cap: Option<usize>,
    /// How long a command this turn runs may take, and the most one call may ask for.
    ///
    /// The caller's business for the reason `output_cap` is, and resolved rather than optional: the
    /// two figures constrain each other, so a caller handing over what a file said one at a time
    /// would leave the arithmetic to be done again here. [`crate::exec::Deadlines::resolve`] is
    /// where it is done, and [`crate::exec::Deadlines::BUILT_IN`] is what a caller that read no
    /// settings file gets.
    pub deadlines: crate::exec::Deadlines,
    /// Whether a program `run` starts is confined to what its plan accounts for.
    ///
    /// Off unless the caller turns it on, which every front end does: a test that runs a program
    /// in a scratch directory outside the places a session is opened on would otherwise be
    /// refused. A delegate inherits the spawning turn's answer, since the person's answer about
    /// what a program may reach does not stop being theirs because the work moved.
    pub confine_runs: bool,
    /// Which profile those programs run under, or that none does (SANDBOX-22).
    ///
    /// Read only where `confine_runs` is true. A delegate inherits it with `confine_runs`, and holds
    /// the same handle, so a mode the person chooses while the turn runs is the one each call
    /// after it is decided under.
    pub sandbox: crate::LiveSandbox,
    /// Whether the front end can put a line that starts with no sandbox to a person (SANDBOX-29).
    ///
    /// Off unless the caller turns it on. The terminal interface, a session in lines and the desktop
    /// window draw the question and turn it on. A host client of the bridge refuses the request
    /// without asking and a run with nobody to ask refuses every question, so both leave it off. A
    /// refusal names the `unconfined` argument only where this is on, so a planner
    /// is not pointed at a request its front end would turn down. A delegate is never pointed at it.
    pub asks_about_unconfined: bool,
    /// Rules the user wrote in advance about which actions to ask them about.
    ///
    /// Supplied per turn for the reason `home` and `model` are: which file they came from is the
    /// caller's business. Empty by default, which is a session that behaves as it did before a
    /// settings file could say anything.
    pub permissions: Permissions,
    /// What the settings say a commit message and a pull request this turn writes may carry.
    ///
    /// Empty by default, which is a caller that read no settings file: neither destination is
    /// decided and the planner is told nothing about either, exactly as it was before the block
    /// existed. Supplied per turn for the reason `permissions` is: which files it was resolved
    /// from is the caller's business, and a turn should not differ from the same turn elsewhere
    /// for reasons the task does not state.
    ///
    /// Nothing here writes a commit message. What this decides is what the planner is told
    /// (BACKEND-30), which is where the answer has to be for it to survive a long turn.
    pub attribution: bravebot_config::Attribution,
    /// The words the command line put in the planner's system prompt, where it did (CLI-19).
    ///
    /// Plain strings, without a label, because a person typed them as an argument of the command
    /// they ran, which is the footing their own message has (LABEL-8).
    /// They grant nothing: the mode, the permission prompts and every refusal are enforced below
    /// the prompt, whatever it says. Empty by default, which is every caller that read no flag.
    pub system_prompts: SystemPrompts,
    /// The built-in style `/style` chose, which stands in for the opening where `--system-prompt`
    /// did not (CLI-19). A person's own words win over it. Not given to a delegate.
    pub style: Option<crate::styles::Style>,
    /// The name of the skill `/mode` made the session's mode, whose body each turn reads again and
    /// puts in its system instructions (SKILL-21). Only a name: the body comes from the catalogue
    /// the turn resolved, through the gate any skill goes through. Not given to a delegate.
    pub skill_mode: Option<String>,
    /// The name of one skill the turn takes out of the catalogue it resolved, which is the baseline
    /// arm of a skill evaluation. Taken out after discovery, so every gate has run on every other
    /// skill and nothing else about the turn changes: hooks, `AGENTS.md`, definitions and servers
    /// stay in force. Set by the driver from a command line the person typed and never from a file.
    pub without_skill: Option<String>,
    /// How much this turn asks before it acts.
    ///
    /// Carried by the task because the planner has to be told about one of them: plan mode refuses
    /// writes however the person would have answered, and a planner reading an unexplained refusal
    /// retries. The others change who answers a question rather than anything about the work, and
    /// say nothing. See [`crate::PermissionMode::instruction`].
    ///
    /// The confirmer enforces it. This is the half the model is told, and the two are set from the
    /// same value by the caller.
    pub permission_mode: crate::LiveMode,
    /// The mode this turn began in, where the caller read it before the turn started.
    ///
    /// `None` for a caller that sized nothing from the mode, and the turn then reads
    /// [`Task::permission_mode`] as it opens. A caller that did, as the terminal does with the
    /// window of a turn on the plan model (BACKEND-56), reads it once and says so here. The key
    /// that sets the mode can be pressed between two readings, and a turn that took the other one
    /// would run on a model the caller did not size anything for.
    pub began_in: Option<crate::PermissionMode>,
    /// Which tick of a loop this turn is, where a caller is running one.
    ///
    /// `None` for an ordinary turn, and for a prompt the person typed in the middle of a loop.
    /// It changes two things and nothing else: the planner is told it is being asked the same
    /// question again, and a self-paced tick is offered a way to say when the next is due. It
    /// cannot say what the next tick asks, because the line belongs to the person who typed it
    /// and the caller holds it.
    pub tick: Option<Tick>,
    /// Whether this turn may arm a standing watch, and why not where it may not.
    ///
    /// `Unavailable` by default, which is a caller that keeps no watches: the tool is not
    /// offered and a call to it is answered as an unknown name. A caller that does keep them
    /// says how many slots are free, because the bound is the session's and only the session can
    /// count it.
    pub arming: crate::watch::Arming,
    /// What takes the next look at this turn's line once it ends.
    ///
    /// [`LaterLook::Nothing`] by default, which is every caller that runs a turn and stops and
    /// says nothing: a delegate, a one-shot run without `--goal`, anything with nothing holding
    /// the line afterwards. A caller that keeps a goal or watches says so through
    /// [`LaterLook::for_line`], as the terminal, the desktop bridge and a `--goal` run do. Only
    /// [`LaterLook::ThisTurnArranges`] offers the turn a way to arrange a later look. Every other
    /// answer withholds it and a call to that tool is answered as an unknown name, because the
    /// wait would be discarded and the confirmation would be telling somebody a watch exists that
    /// does not (SCHED-6). Those answers differ in what the turn is told about the next look: none
    /// at all, or the one this session's loop, goal or watch takes on its own.
    ///
    /// Supplied per turn rather than per session, because the answer differs turn by turn on a
    /// caller that keeps a line at all: a loop repeats a line somebody endorsed, so a turn
    /// running a sentence this program wrote has nothing a later look could repeat.
    ///
    /// Read only where `tick` is `None`. A tick is already the thing being asked again, and what
    /// it may say about the next one is the loop's own question.
    pub later_look: LaterLook,
    /// The condition this session is working towards, where a person set one.
    ///
    /// `None` for a turn with no goal. It changes one thing: the planner is told what the session
    /// is working towards, so the turn aims at it rather than being judged against a condition it
    /// was never shown. Whether it holds is decided after the turn, by the caller, and there is no
    /// tool here that reads or writes this.
    ///
    /// A turn cannot edit it, because the line belongs to the person who typed it and the caller
    /// holds it. A delegate carries none: it has a job of its own, given to it by the turn that
    /// spawned it.
    pub working_towards: Option<String>,
    /// Whether a check that finds nothing may promote a slot without anybody being asked.
    ///
    /// `false` by default, which is every caller that says nothing: what this turns off is a person
    /// being asked before content nobody vouched for reaches the planner, so a default that had it
    /// on would be a different product.
    ///
    /// Supplied per turn for the reason `home` and `permissions` are, and resolved by the caller
    /// rather than here: the three routes into it are a flag, a file in the person's own directory
    /// and a settings key, and which of them won is the caller's business.
    /// `bravebot_core::vetting::auto` is the rule they resolve it with.
    pub auto_vetting: bool,
    /// Whether the session was started with quarantine off, so that nothing is held from the
    /// planner: no vetting, no processor tools, no trust boundary on what it reads.
    ///
    /// `false` by default, which is every caller that says nothing. The caller reads it once from
    /// the session's own record (`Handle::quarantine_off`), which was set at the start from the home
    /// settings and is never read again. A delegate takes its parent's value from the parent's
    /// policy and reads no setting.
    pub quarantine_off: bool,
    /// What the context of each delegate this turn starts has met before its first round.
    ///
    /// `Trusted`, since a delegate begins from an empty conversation and a run whose own context
    /// has met something untrusted cannot delegate at all (DELEGATE-2). It is here so a test can
    /// start a delegate whose context has met something untrusted and follow its report through
    /// the real turn to the person's screen (WATCH-13). A caller can only lower it, and it is a
    /// value the caller chose, never one read from anything a delegate saw.
    pub delegates_have_met: bravebot_core::label::Integrity,
    /// What this turn is a delegate of, where it is one rather than a person's.
    ///
    /// `None` for every turn somebody typed the prompt for. Where it is set, four things come
    /// from it and from nowhere else: the capabilities the turn holds, the tools it is offered,
    /// the prompt in front of it, and its round bound. Nothing widens it, because the kernel
    /// built it before this turn existed and there is no method here that could.
    pub delegate: Option<bravebot_core::delegate::DelegateSpec>,
    /// The reports of the tasks a board says this delegate's task depends on, or of the delegate
    /// it waited for (DELEGATE-78): where each is from, the tool it is presented as and the
    /// report with the label its delegate's context gave it (DELEGATE-40). Presented to the
    /// delegate by the kernel's gate after its task, so a report that read untrusted content
    /// reaches it as a reference. Empty for every other turn.
    pub dependency_reports: Vec<(String, &'static str, bravebot_core::value::Labelled<String>)>,
    /// The slots the call that started this delegate named in `references` (DELEGATE-79). Each is
    /// held under a name minted here and described after the task. Empty for every other turn.
    pub(crate) handed: Vec<bravebot_core::HandedSlot>,
    /// What a delegate that is a task of a team holds to send and receive messages with
    /// (DELEGATE-42, DELEGATE-44). Set by the driver when it starts the task and `None` for every
    /// other turn.
    pub(crate) team: Option<crate::messages::Team>,
    /// The definition the person's line addressed, by the name they typed, where it addressed
    /// one.
    ///
    /// Only a caller holding a line off the input box sets this (ADDRESS-3). It goes into the
    /// routing table, and the kernel matches it against the set this turn resolves, so a name
    /// matching nothing ends the turn before anything is sent.
    pub addressing: Option<String>,
    /// Whether [`Task::addressing`] is the definition the session stands under (a bot's
    /// conversation, a session started with `--agent`) and not one named for this turn alone.
    ///
    /// Recorded beside the prompt so a surface can tell the two apart once the turn is over
    /// (ADDRESS-12). It decides nothing about the turn itself.
    pub addressing_is_standing: bool,
    /// Whether [`Task::model`] outranks the model an addressed definition names.
    ///
    /// Set only by a caller whose model was named on its own command line. CLI-9 ranks that flag
    /// above everything else, and a definition is not one of the layers it ranks. The turn reports
    /// it on the outcome where it changed the model asked for (ADDRESS-11).
    pub model_outranks_a_definition: bool,
    /// The MCP servers this session reached at its start, each by the alias it was declared
    /// under.
    ///
    /// Empty unless a caller launched some. A turn holds a grant to call each server named here
    /// and no other, which is what SERVERS-9 asks of a grant: one per server rather than one for
    /// every server.
    pub servers: Vec<bravebot_core::capability::ServerAlias>,
    /// The servers themselves, whose tools a turn offers once somebody vouched for their lists.
    ///
    /// `None` for a caller that reached none. A delegate is handed its parent's and offered the
    /// tools of the servers its spec holds, which for a kind that holds no servers is none.
    pub mcp: Option<crate::mcp::Session>,
    /// Whether the turn checks a trusted answer against [`QUIET_MARKER`] through
    /// `Policy::read_trusted_content` to set [`Outcome::silent`] (SCHEDULE-9).
    ///
    /// Off by default so ordinary interactive, desktop, delegate and non-quiet one-shot turns never
    /// emit a `trusted-read: quiet-marker` audit event. Only the one-shot path enables this when
    /// running a `--quiet` scheduled entry.
    pub check_quiet_marker: bool,
    /// How much longer than they were measured the turn and each of its delegates are read as
    /// having run, in the minutes the planner is told (DELEGATE-9). Zero for every caller but a
    /// test, which has no other way to have run three minutes without waiting them out.
    #[doc(hidden)]
    pub clocks_read_ahead: ClocksReadAhead,
}

/// The time added to the turn's own measured duration and to each delegate's, for a test of the
/// minutes the planner is told.
#[doc(hidden)]
#[derive(Debug, Clone, Copy, Default)]
pub struct ClocksReadAhead {
    pub turn: std::time::Duration,
    pub delegate: std::time::Duration,
}

/// One tick of a loop, as the turn running it needs to know about it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Tick {
    /// Which tick this is, counting the first.
    pub number: usize,
    /// Whether nobody gave an interval, so this turn says when the next tick is due.
    pub self_paced: bool,
    /// Whether this turn is not offered the tool that sets the pace, though nobody gave an
    /// interval: it is addressed to a definition (ADDRESS-8), so the loop ends after it.
    pub unpaceable: bool,
}

/// The largest image a paste will carry.
///
/// Not a policy rule: nothing about a big picture is unsafe, it is that encoding one into a request
/// costs a third again in base64 and a screenshot of a large display already runs to several
/// megabytes. Every front end that takes a paste holds it to this one number, so a screenshot one
/// takes the other takes too.
pub const MAX_PASTED_IMAGE_BYTES: usize = 10 * 1024 * 1024;

/// The media types a front end that cannot see the clipboard may name for a pasted picture
/// (PASTE-3).
///
/// The type lands in a `data:` URL, where it is routing. A caller's string only selects an entry
/// here, and the entry is what is sent.
pub const PASTED_IMAGE_MEDIA: &[&str] = &["image/png", "image/jpeg", "image/gif", "image/webp"];

/// An image on its way into a prompt, before it has been encoded for the wire.
///
/// Raw bytes rather than the finished data URL, so the size that is recorded and reported is the
/// size of the picture rather than the size of its encoding.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PastedImage {
    /// The IANA type of the bytes, chosen by whichever clipboard flavour answered.
    ///
    /// From a fixed set the driver owns, never from a filename or anything else read: it lands in
    /// the data URL, where it is routing, and a media type taken from content would be one an
    /// attacker chose. Static, so the set stays the clipboard reader's own literals from where it
    /// is read to where it is sent, and a type derived from content does not compile.
    pub media_type: &'static str,
    pub bytes: Vec<u8>,
}

impl PastedImage {
    /// The part of a message that carries the picture.
    ///
    /// One place, because three requests carry a paste now: a turn's prompt, a question asked
    /// beside the work, and the task a manifest run is planned from. The encoding happens here
    /// rather than in the interface because a data URI is the wire's business, and holding raw
    /// bytes until this point keeps the size the trail reports honest.
    ///
    /// The record `pasting.md` PASTE-8 asks for is the caller's, and each of the three takes it
    /// where it has the policy: [`Policy::admit_pasted_image`] is not on this path because a part
    /// can be built on a thread that holds no policy at all.
    ///
    /// [`Policy::admit_pasted_image`]: bravebot_core::policy::Policy::admit_pasted_image
    pub(crate) fn part(&self) -> Part {
        let encoded = base64::engine::general_purpose::STANDARD.encode(&self.bytes);
        Part::ImageUrl {
            image_url: ImageUrl {
                url: format!("data:{};base64,{}", self.media_type, encoded),
            },
        }
    }
}

impl Task {
    pub fn new(prompt: impl Into<String>) -> Self {
        Self {
            file_authority: None,
            jobs: None,
            prompt: prompt.into(),
            // A line somebody typed until a caller says what composed it.
            composed: None,
            driver_wrote_the_prompt: false,
            from_a_voice_task: false,
            nobody_answers: false,
            open_loops: None,
            shows_open_loops: false,
            injected_facts: std::collections::BTreeSet::new(),
            loaded_tools: Vec::new(),
            files: Vec::new(),
            attachments: Vec::new(),
            dropped_text: Vec::new(),
            session_excerpts: Vec::new(),
            images: Vec::new(),
            piped: None,
            recipe: None,
            dependency_reports: Vec::new(),
            handed: Vec::new(),
            team: None,
            mcp_prompt: None,
            event_read: None,
            vouched_channel: false,
            home: None,
            profile: None,
            cache: None,
            // Nothing has been asked about until a caller says so, which is what a caller keeping
            // nothing between turns is saying.
            asked_about: bravebot_core::programs::AskedAbout::new(),
            // Nothing agreed to until a caller says so, for the same reason.
            exposed: bravebot_core::credentials::Exposed::new(),
            // Nothing is remembered past the session unless a caller says which session this is,
            // which is the caller saying there is somebody a prompt could be put to.
            remembering: None,
            advisor: None,
            image_model: None,
            inbox: None,
            retriever: None,
            courier: None,
            keeps_links: false,
            every_tool_in_full: false,
            spawn_deadline: None,
            inherited: None,
            front_end: None,
            default_repository: None,
            held_links: crate::links::HeldLinks::default(),
            awaited_link: None,
            model: None,
            effort: None,
            variant: None,
            account: std::sync::Arc::default(),
            output_schema: None,
            tick: None,
            // No watches unless a caller says it keeps some, for the reason `rounds` is bounded
            // by default: a default cannot know whether anybody is there to read a fire.
            arming: crate::watch::Arming::Unavailable,
            // And nothing will ask again unless a caller says it will, for the same reason: a
            // default cannot know whether anything is still holding the line once this returns.
            later_look: LaterLook::Nothing,
            working_towards: None,
            // Bounded unless a caller says otherwise. The unbounded case needs somebody watching,
            // and a default cannot know whether anybody is, so the default is the one that is
            // wrong in the cheaper direction.
            rounds: Some(MAX_TOOL_ROUNDS),
            limits: RunLimits::default(),
            spend_limit: crate::spend_limit::SpendLimit::default(),
            spent_before: 0,
            stop: None,
            first_request: None,
            swarm_record: None,
            // The built-in cap, which is a caller that read no settings file saying nothing about
            // what a command's output may spend.
            output_cap: None,
            download_cap: None,
            // And the built-in figures for how long one may run, for the same reason.
            deadlines: crate::exec::Deadlines::BUILT_IN,
            // Unconfined, which is what a turn has always done.
            confine_runs: false,
            sandbox: crate::LiveSandbox::default(),
            asks_about_unconfined: false,
            permissions: Permissions::new(),
            // Asking, which is what a turn has always done.
            permission_mode: crate::LiveMode::default(),
            began_in: None,
            // Asking too: nobody has said a check's word may stand in for an answer.
            auto_vetting: false,
            quarantine_off: false,
            delegates_have_met: bravebot_core::label::Integrity::Trusted,
            // Nothing said about either destination, which is a caller that read no settings
            // file. Empty is a value the block can carry and this is not it.
            attribution: bravebot_config::Attribution::default(),
            system_prompts: SystemPrompts::default(),
            style: None,
            skill_mode: None,
            without_skill: None,
            delegate: None,
            addressing: None,
            addressing_is_standing: false,
            model_outranks_a_definition: false,
            check: None,
            servers: Vec::new(),
            mcp: None,
            check_quiet_marker: false,
            clocks_read_ahead: ClocksReadAhead::default(),
            board_retry: None,
            board_release: false,
        }
    }

    /// The task one delegate was given.
    ///
    /// Its prompt is the task the kernel recorded on the spec, and its bound is the one its
    /// definition chose beneath its kind's ceiling: a caller cannot set either, which is the
    /// difference between a delegate and a turn. See [`crate::delegate`].
    pub fn delegated(spec: bravebot_core::delegate::DelegateSpec) -> Self {
        let rounds = spec.rounds();
        Self {
            rounds: Some(rounds),
            delegate: Some(spec.clone()),
            ..Self::new(spec.task())
        }
    }

    pub fn with_file(mut self, path: impl Into<String>) -> Self {
        self.files.push(path.into());
        self
    }

    /// Whether a person typed this prompt: no delegate's task, nothing the driver composed or wrote.
    ///
    /// What decides whether a word of the prompt may name a skill kept from the planner
    /// ([`crate::skills::Catalogue::named_in`]), so a kind of turn added later is held back by this
    /// one question and not by whichever of its parts somebody remembers.
    pub fn typed_by_a_person(&self) -> bool {
        self.delegate.is_none() && self.composed.is_none() && !self.driver_wrote_the_prompt
    }

    /// Say that this prompt was composed rather than typed, and what for.
    ///
    /// Only a caller that composed the prompt itself may say so, which is why this is a builder on
    /// the task rather than anything a request can carry: a caller able to set an arbitrary tag
    /// would be able to have a transcript draw the interface's own rows about a line a person
    /// typed. A front end reaching this through the bridge may name its own tag and none of the
    /// agent's.
    pub fn composed_rather_than_typed(mut self, composed: Composed) -> Self {
        self.composed = Some(composed);
        self
    }

    /// Run released tasks before requesting a tool-free report.
    pub fn release_board(mut self) -> Self {
        self.board_release = true;
        self.written_by_the_driver()
    }

    /// Run the selected board attempt and its dependents before asking for a report without tools.
    pub fn retry_board_task(mut self, retry: bravebot_core::board::Retry) -> Self {
        self.board_retry = Some(retry);
        self.written_by_the_driver()
    }

    /// Say that the driver wrote this prompt, for a line it sends when nobody typed one.
    pub fn written_by_the_driver(mut self) -> Self {
        self.driver_wrote_the_prompt = true;
        self
    }

    /// Say that this prompt is a task a voice model handed over from microphone audio, which the
    /// person confirmed with a key before the turn.
    ///
    /// Only a caller that asked the person first may say so. The prompt is not the person's typing,
    /// so no `@path` in it vouches for a file, and it is recorded and shown to the planner as a
    /// voice model's words and not as a sentence the program wrote.
    pub fn from_a_voice_task(mut self) -> Self {
        self.from_a_voice_task = true;
        self.written_by_the_driver()
    }

    /// Say that the caller shows the open loops, and tell the planner of `loops` at the start of
    /// the turn where there is something to say (OPEN-3, OPEN-4).
    pub fn with_open_loops(mut self, loops: Option<Loops>) -> Self {
        self.open_loops = loops;
        self.shows_open_loops = true;
        self
    }

    /// Include a text file the user dropped, which may sit anywhere on the disk.
    pub fn with_dropped_text(mut self, path: impl Into<String>) -> Self {
        self.dropped_text.push(path.into());
        self
    }

    /// Add what a past session said to the message, as the person named it.
    pub fn with_session_excerpt(mut self, id: impl Into<String>, text: impl Into<String>) -> Self {
        self.session_excerpts.push((id.into(), text.into()));
        self
    }

    pub fn with_attachment(mut self, path: impl Into<String>, media: impl Into<String>) -> Self {
        self.attachments.push(Attachment {
            path: path.into(),
            media: media.into(),
        });
        self
    }

    /// Attach an image the user pasted into this prompt.
    pub fn with_image(mut self, image: PastedImage) -> Self {
        self.images.push(image);
        self
    }

    pub fn with_piped_input(mut self, text: impl Into<String>) -> Self {
        self.piped = Some(text.into());
        self
    }

    /// A manifest run of a stored recipe (RECIPE-9). Its task line, which the plan approval shows,
    /// is the recipe's name and the input values.
    pub fn from_recipe(request: crate::recipe::Request) -> Self {
        let mut task = Self::new(request.line());
        task.recipe = Some(request);
        task
    }

    /// Run a prompt of an MCP server the session reached, which the turn fetches before it plans.
    pub fn with_mcp_prompt(mut self, request: Option<crate::mcp::PromptRequest>) -> Self {
        self.mcp_prompt = request;
        self
    }

    /// Have the turn read the oldest event held for an MCP server for one of the fixed questions,
    /// the person having asked for it (SERVERS-29). The words are the person's own, parsed by
    /// [`crate::server_events::parse_request`].
    pub fn with_event_read(
        mut self,
        request: Option<(String, bravebot_core::processor::EventQuestion)>,
    ) -> Self {
        self.event_read = request;
        self
    }

    /// Say that the lines handed to a running turn come from a channel the person vouched for
    /// (CLI-36), so the trail records them as that.
    pub fn with_vouched_channel(mut self) -> Self {
        self.vouched_channel = true;
        self
    }

    /// Say that nobody can answer a question put to this run, so the planner is told what to say
    /// in its reply in the place of asking (TURN-16).
    pub fn with_nobody_answering(mut self) -> Self {
        self.nobody_answers = true;
        self
    }

    /// Name the kept facts the session has already injected (RECALL-9).
    pub fn with_injected_facts(mut self, injected: std::collections::BTreeSet<String>) -> Self {
        self.injected_facts = injected;
        self
    }

    /// Name the tools the session has loaded with `load_tool`, in the order they were loaded
    /// (TOOL-8).
    pub fn with_loaded_tools(mut self, loaded: Vec<String>) -> Self {
        self.loaded_tools = loaded;
        self
    }

    /// Name the user's own directory, usually [`crate::home::directory`].
    ///
    /// Without one, a turn has no global skills and no global standing instructions, which is
    /// the correct behaviour for a caller that has not said where those live.
    pub fn with_home(mut self, home: Option<PathBuf>) -> Self {
        self.home = home;
        self
    }

    /// Name the directory a leading `~` stands for, usually [`crate::home::profile`].
    ///
    /// Without one a command line that starts a path with `~` is refused, which is the correct
    /// answer for a caller that has not said where the user's home is: the alternative is showing
    /// somebody an approval prompt naming a directory this program invented.
    pub fn with_profile(mut self, profile: Option<PathBuf>) -> Self {
        self.profile = profile;
        self
    }

    /// Name the directory a copy of a picture is put in for a person to open, usually
    /// [`crate::home::cache`].
    ///
    /// Without one, `vet_content` over a picture refuses where it would have asked somebody.
    pub fn with_cache(mut self, cache: Option<PathBuf>) -> Self {
        self.cache = cache;
        self
    }

    /// Carry in the run prompts this session has already drawn.
    ///
    /// Said by a caller that holds a session together across turns. Without it every turn starts
    /// with nothing to compare a line against, so no prompt says a line's arguments have varied.
    pub fn already_asked_about(mut self, asked: bravebot_core::programs::AskedAbout) -> Self {
        self.asked_about = asked;
        self
    }

    /// Carry in the files this session has already agreed the planner may be given.
    ///
    /// Said by a caller that holds a session together across turns. Without it every turn asks
    /// again about each file the scan finds something in.
    pub fn already_exposed(mut self, exposed: bravebot_core::credentials::Exposed) -> Self {
        self.exposed = exposed;
        self
    }

    /// Name the session whose run prompts may have their answers remembered past it.
    ///
    /// Said only by a caller that can put a prompt to somebody. Without it a turn neither reads the
    /// record of remembered lines nor writes one, and every run asks.
    pub fn remembering(mut self, session: Option<String>) -> Self {
        self.remembering = session;
        self
    }

    /// Name the model the planner may consult, or `None` to leave it to the `advisorModel` setting.
    pub fn with_advisor(mut self, model: Option<String>) -> Self {
        self.advisor = model;
        self
    }

    /// Name the model `image_generate` uses, or `None` to leave it to the `imageModel` setting.
    /// Pass `Some(String::new())` to turn `image_generate` off for this session.
    pub fn with_image_model(mut self, model: Option<String>) -> Self {
        self.image_model = model;
        self
    }

    /// Give the turn the inbox of the background session it runs in, or `None` for any other.
    pub fn with_inbox(mut self, inbox: Option<std::sync::Arc<dyn crate::messages::Inbox>>) -> Self {
        self.inbox = inbox;
        self
    }

    /// Give the turn what retrieves for it, or `None` for a turn that compacts.
    pub fn with_retriever(
        mut self,
        retriever: Option<std::sync::Arc<dyn crate::retrieval::Retriever>>,
    ) -> Self {
        self.retriever = retriever;
        self
    }

    /// Give the turn the courier of the background session it runs in, or `None` for any other.
    pub fn with_courier(
        mut self,
        courier: Option<std::sync::Arc<dyn crate::messages::Courier>>,
    ) -> Self {
        self.courier = courier;
        self
    }

    /// Say that the front end running this turn keeps the links `set_link` records (SETLINK-2).
    pub fn keeping_links(mut self, keeps: bool) -> Self {
        self.keeps_links = keeps;
        self
    }

    /// Offer every built-in this turn would offer in full, with none held back for `load_tool`
    /// (TOOL-8). See [`Task::every_tool_in_full`].
    pub fn offering_every_tool_in_full(mut self) -> Self {
        self.every_tool_in_full = true;
        self
    }

    /// Say which front end the person is using, so the planner is told (INSTR-9).
    pub fn in_front_end(mut self, front_end: FrontEnd) -> Self {
        self.front_end = Some(front_end);
        self
    }

    /// Say which repository a bare `#n` or number in a command the planner writes belongs to, where
    /// the session has a link that names one (PANEL-16).
    pub fn with_default_repository(mut self, owner: &str, repo: &str) -> Self {
        self.default_repository = Some((owner.to_string(), repo.to_string()));
        self
    }

    /// Say which links the session's record holds, so a creation is told how the session learns its
    /// number only where the record has no link of that kind (PANEL-18).
    pub fn with_held_links(mut self, held: crate::links::HeldLinks) -> Self {
        self.held_links = held;
        self
    }

    /// Say which kind of item an earlier turn's command created and no call has named yet, so a
    /// later turn's first call that names one sets the link (PANEL-18).
    pub fn with_awaited_link(mut self, awaited: Option<crate::links::LinkKind>) -> Self {
        self.awaited_link = awaited;
        self
    }

    /// Address a definition by the name a person typed, or `None` for the session's own planner.
    pub fn addressing(mut self, name: Option<String>) -> Self {
        self.addressing = name;
        self
    }

    /// The tool names a call is dispatched under, where the turn was confined to some: the
    /// definition a person addressed, or the `tools:` line a delegate was started with. `None`
    /// where neither narrowed the turn. A name outside it is answered as any unknown name is
    /// (DELEGATE-19, MODE-9), so the offer is not all that holds a narrowing.
    pub(crate) fn confined_to<'a>(
        &'a self,
        addressed: Option<&'a bravebot_core::delegate::Addressed>,
    ) -> Option<&'a [String]> {
        addressed
            .map(bravebot_core::delegate::Addressed::tools)
            .or_else(|| {
                self.delegate
                    .as_ref()
                    .and_then(bravebot_core::delegate::DelegateSpec::tools)
            })
    }

    /// Say that the definition [`Task::addressing`] names is the one the session stands under,
    /// and not one named for this turn alone.
    pub fn addressing_standing(mut self, standing: bool) -> Self {
        self.addressing_is_standing = standing;
        self
    }

    /// Say that [`Task::model`] was named on the command line, so it outranks a definition's.
    pub fn model_outranks_a_definition(mut self, outranks: bool) -> Self {
        self.model_outranks_a_definition = outranks;
        self
    }

    /// Request a particular model rather than the configured default.
    pub fn with_model(mut self, model: Option<String>) -> Self {
        self.model = model;
        self
    }

    /// Ask for a particular amount of thinking rather than the service's own default.
    pub fn with_effort(mut self, effort: Option<Effort>) -> Self {
        self.effort = effort;
        self
    }

    /// Ask with the named option set of the model, rather than with its `options` alone.
    pub fn with_variant(mut self, variant: Option<String>) -> Self {
        self.variant = variant;
        self
    }

    /// Make this turn one of `session`, whose identifier and effort level its requests to the ChatGPT
    /// account carry.
    ///
    /// Said by a caller that holds a session between turns, once, when the session begins, so every
    /// turn of it carries the same identifier.
    pub fn in_account_session(mut self, session: crate::chatgpt::AccountSession) -> Self {
        self.account = std::sync::Arc::new(session.into());
        self
    }

    /// The session this turn belongs to for the ChatGPT account: the one it was given, and
    /// otherwise a session begun for it by this first call, at the level the task asks for.
    pub fn account_session(&self) -> &crate::chatgpt::AccountSession {
        self.account
            .get_or_init(|| crate::chatgpt::AccountSession::begin_with(self.effort))
    }

    /// Ask for a reply that matches a schema the person supplied.
    pub fn with_output_schema(
        mut self,
        schema: Option<crate::output_schema::OutputSchema>,
    ) -> Self {
        self.output_schema = schema;
        self
    }

    /// Bound how many tool-calling rounds this turn may make, or `None` to leave it unbounded.
    ///
    /// `None` is for a caller with a person in front of it, who is the better bound. See
    /// [`Task::rounds`].
    pub fn with_rounds(mut self, rounds: Option<usize>) -> Self {
        self.rounds = rounds;
        self
    }

    /// End the run where the person who started it said it may not go on. See [`Task::limits`].
    pub fn with_run_limits(mut self, limits: RunLimits) -> Self {
        self.limits = limits;
        self
    }

    /// Hold the turn to the session's spend limit, given what the session had spent before it began.
    ///
    /// See [`Task::spend_limit`].
    pub fn with_spend_limit(
        mut self,
        limit: crate::spend_limit::SpendLimit,
        spent_before: u64,
    ) -> Self {
        self.spend_limit = limit;
        self.spent_before = spent_before;
        self
    }

    /// Let a person stop this delegate alone, without stopping the turn that started it.
    pub fn stoppable_by(mut self, stop: bravebot_core::cancel::DelegateStop) -> Self {
        self.stop = Some(stop);
        self
    }

    /// Put this delegate in the order its call's first requests go out in (DELEGATE-35).
    pub(crate) fn with_first_request(
        mut self,
        first_request: Option<crate::delegate::FirstRequest>,
    ) -> Self {
        self.first_request = first_request;
        self
    }

    /// Bound how much of what a program printed may enter the conversation, or `None` for the
    /// built-in cap.
    ///
    /// What `run.maxOutput` comes to. A caller that read no settings file passes `None`, which is
    /// the cap every turn ran under before the key existed. See [`Task::output_cap`].
    pub fn with_output_cap(mut self, cap: Option<usize>) -> Self {
        self.output_cap = cap;
        self
    }

    /// Bound how much one `download_url` call may write to a file, or `None` for the built-in cap.
    ///
    /// What `download.maxBytes` comes to. See [`Task::download_cap`].
    pub fn with_download_cap(mut self, cap: Option<usize>) -> Self {
        self.download_cap = cap;
        self
    }

    /// State how long a command may run, and the most one call may ask for.
    ///
    /// What `run.defaultSeconds` and `run.maxSeconds` come to, which is
    /// [`crate::exec::Deadlines::resolve`]'s answer. A caller that read no settings file leaves this
    /// alone and runs under the figures every turn ran under before the keys existed. See
    /// [`Task::deadlines`].
    pub fn with_deadlines(mut self, deadlines: crate::exec::Deadlines) -> Self {
        self.deadlines = deadlines;
        self
    }

    /// Hold every program `run` starts to the profile its plan accounts for. See
    /// [`Task::confine_runs`].
    pub fn with_confined_runs(mut self, confine: bool) -> Self {
        self.confine_runs = confine;
        self
    }

    /// Hold those programs to `mode`'s profile. See [`Task::sandbox`].
    ///
    /// A [`crate::LiveSandbox`] is read again whenever the turn starts a call, so a mode the person
    /// changes while the turn runs is the one the rest of it follows (SANDBOX-22). A bare
    /// [`bravebot_sandbox::SandboxMode`] is a mode that never changes.
    pub fn with_sandbox_mode(mut self, mode: impl Into<crate::LiveSandbox>) -> Self {
        self.sandbox = mode.into();
        self
    }

    /// Say the front end can ask about a line that starts with no sandbox. See
    /// [`Task::asks_about_unconfined`].
    pub fn asking_about_unconfined(mut self, asks: bool) -> Self {
        self.asks_about_unconfined = asks;
        self
    }

    /// Keep this turn's background jobs with the session, so they are running when the next turn
    /// begins and end when the session does (RUN-15).
    ///
    /// Only an interactive session says so. A delegate ignores it, since what it starts has to end
    /// before the turn that spawned it can.
    pub fn keeping_jobs(mut self, jobs: tools::SessionJobs) -> Self {
        self.jobs = Some(jobs);
        self
    }

    /// Retain live file decisions after success, failure or cancellation.
    /// The caller seeds this from its current map and reads it after the turn has joined
    /// its children. This authority replaces the file map passed to the run.
    pub fn with_file_authority(
        mut self,
        authority: bravebot_core::file_authority::FileAuthority,
    ) -> Self {
        self.file_authority = Some(authority);
        self
    }

    /// Apply the rules a person wrote in advance about what to ask them about.
    pub fn with_permissions(mut self, permissions: Permissions) -> Self {
        self.permissions = permissions;
        self
    }

    /// State what the settings say a commit message and a pull request may carry.
    pub fn with_attribution(mut self, attribution: bravebot_config::Attribution) -> Self {
        self.attribution = attribution;
        self
    }

    /// Open the system prompt with this style's words, unless `--system-prompt` named its own.
    pub fn with_style(mut self, style: Option<crate::styles::Style>) -> Self {
        self.style = style;
        self
    }

    /// Run the turn with the skill of this name taken out of its catalogue. See
    /// [`Task::without_skill`].
    pub fn without_skill(mut self, name: Option<String>) -> Self {
        self.without_skill = name;
        self
    }

    /// Keep the skill of this name applied to the turn, as the person's `/mode` pick (SKILL-21).
    pub fn with_skill_mode(mut self, name: Option<String>) -> Self {
        self.skill_mode = name;
        self
    }

    /// State the words the command line put in the system prompt (CLI-19).
    pub fn with_system_prompts(mut self, system_prompts: SystemPrompts) -> Self {
        self.system_prompts = system_prompts;
        self
    }

    /// Say which tick of a loop this turn is.
    pub fn ticking(mut self, tick: Option<Tick>) -> Self {
        self.tick = tick;
        self
    }

    /// Say whether this turn may arm a standing watch, and why not where it may not.
    pub fn arming(mut self, arming: crate::watch::Arming) -> Self {
        self.arming = arming;
        self
    }

    /// Say whether this caller will send this turn's line again after a wait the turn asks for:
    /// [`LaterLook::ThisTurnArranges`] where it will and [`LaterLook::Nothing`] where nothing
    /// asks again. A caller whose own loop, goal or watch takes the next look says so with
    /// [`Task::later_look`] instead.
    pub fn looking_again(mut self, looking_again: bool) -> Self {
        self.later_look = if looking_again {
            LaterLook::ThisTurnArranges
        } else {
            LaterLook::Nothing
        };
        self
    }

    /// Say what takes the next look at this turn's line once it ends.
    pub fn later_look(mut self, later_look: LaterLook) -> Self {
        self.later_look = later_look;
        self
    }

    /// Say what condition the session is working towards, where a person set one.
    pub fn working_towards(mut self, condition: Option<String>) -> Self {
        self.working_towards = condition;
        self
    }

    /// Say how much this turn asks before it acts.
    ///
    /// The caller must give the same mode to [`crate::Confining`], which is what enforces it. This
    /// only decides what the planner is told.
    ///
    /// A [`crate::LiveMode`] is read again whenever the turn decides something, so a mode the
    /// person changes while the turn runs is the one the rest of the turn follows (MODE-8).
    pub fn with_permission_mode(mut self, mode: impl Into<crate::LiveMode>) -> Self {
        self.permission_mode = mode.into();
        self
    }

    /// Say which mode the turn began in, from a reading the caller has already taken.
    ///
    /// The turn takes it as the mode it started in, and reads [`Task::permission_mode`] only for
    /// what it decides after that, so a mode chosen as the turn opens changes none of it (MODE-8).
    pub fn beginning_in(mut self, mode: crate::PermissionMode) -> Self {
        self.began_in = Some(mode);
        self
    }

    /// Say whether a check that finds nothing may promote a slot without anybody being asked.
    ///
    /// The caller has already resolved the three routes into one answer with
    /// `bravebot_core::vetting::auto`. Nothing here reads a file, a flag or a setting, for the
    /// reason nothing here reads `$HOME`.
    pub fn with_auto_vetting(mut self, auto: bool) -> Self {
        self.auto_vetting = auto;
        self
    }

    /// Say whether the session was started with quarantine off.
    ///
    /// The caller passes the session's stored value (`Handle::quarantine_off`, or
    /// `Record::quarantine_off` on a resume). Nothing here reads a file or a setting. A delegate's
    /// task gets the parent's value from the parent's policy and is not given this by a caller.
    pub fn with_quarantine_off(mut self, off: bool) -> Self {
        self.quarantine_off = off;
        self
    }

    /// Say what the context of each delegate this turn starts has met before its first round.
    ///
    /// Only a test has a reason to pass anything but [`Integrity::Trusted`]: no delegate a person's
    /// turn starts has met anything (DELEGATE-8). A delegate started this way answers from a
    /// context that has met something untrusted, so its report is quarantined from the turn that
    /// started it and drawn for the person as kept from the planner (WATCH-13). The value is met
    /// with what each delegate starts from, so it can only lower.
    ///
    /// [`Integrity::Trusted`]: bravebot_core::label::Integrity::Trusted
    pub fn with_delegates_that_have_met(mut self, met: bravebot_core::label::Integrity) -> Self {
        self.delegates_have_met = met;
        self
    }

    /// Name the MCP servers this session reached, each by its alias.
    ///
    /// The turn holds a grant to call each one and no other (`mcp-servers.md` SERVERS-9). A
    /// delegate's grant comes from its spec, so this says nothing to one.
    pub fn with_servers(mut self, servers: Vec<bravebot_core::capability::ServerAlias>) -> Self {
        self.servers = servers;
        self
    }

    /// Read the turn as having run `turn` longer than it was measured to, and each delegate it
    /// starts as having run `delegate` longer, in the minutes the planner is told (DELEGATE-9).
    /// For a test: three minutes cannot be waited out.
    #[doc(hidden)]
    #[must_use]
    pub fn with_clocks_read_ahead(
        mut self,
        turn: std::time::Duration,
        delegate: std::time::Duration,
    ) -> Self {
        self.clocks_read_ahead = ClocksReadAhead { turn, delegate };
        self
    }

    /// Give the turn the servers this session reached, where it reached any, and a grant to call
    /// each of them.
    pub fn with_mcp(mut self, session: Option<crate::mcp::Session>) -> Self {
        self.servers = session
            .as_ref()
            .map(crate::mcp::Session::grants)
            .unwrap_or_default();
        self.mcp = session;
        self
    }
}

/// The capabilities a turn begins with.
///
/// FileWrite and ShellExec are granted, but granting the capability is not what permits the
/// effect: both gates additionally require a single-use endorsement that only a user's approval
/// creates. Without one, a write or a run is refused even though the capability is present.
///
/// A delegate holds what the kernel worked out before it existed, which is its kind's set
/// narrowed by whatever the run that spawned it held. Taken from the spec rather than recomputed
/// here, because a second computation of the same thing is a second answer waiting to disagree
/// with the one the trail recorded. The servers it holds are there too, where its kind holds
/// servers, and are those its parent held that its definition selects.
pub(super) fn held(task: &Task) -> CapabilitySet {
    match &task.delegate {
        Some(spec) => spec.capabilities().clone(),
        None => CapabilitySet::from_iter(
            [
                Capability::WebFetch,
                Capability::WebSearch,
                Capability::FileRead,
                Capability::FileWrite,
                Capability::ShellExec,
                Capability::LanguageServer,
            ]
            .into_iter()
            .chain(task.servers.iter().cloned().map(Capability::McpCall)),
        ),
    }
}
