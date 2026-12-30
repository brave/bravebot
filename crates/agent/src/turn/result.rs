//! What a turn ends with: the limit that stopped it, the error that failed it, and the outcome,
//! wakeup and decisions it hands back.

use bravebot_aichat::protocol::{CacheMissCounts, Cached};
use bravebot_core::programs::TrustedPrograms;
use bravebot_core::trust::TrustStore;
use bravebot_core::value::Labelled;
use bravebot_i18n::t;
use std::fmt;

use super::Task;
use crate::timing::Timing;
use crate::workspace::WorkspaceError;

/// Which of the limits a person gave a run ended it, and what the run had done by then (TURN-14).
///
/// Numbers the driver counted and nothing a reply or a tool result said, so a caller may put them
/// in a sentence or a result object without reading content.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LimitReached {
    /// The planner asked for a round of tool calls past the most the run may make. The round it
    /// asked for was not run.
    Rounds {
        /// The limit, which is also how many rounds were made.
        most: usize,
    },
    /// The run had spent as many tokens as it may when it was about to send another request, which
    /// was not sent.
    Tokens {
        /// The limit.
        most: u64,
        /// Tokens the run had spent, which is at least `most`.
        spent: u64,
        /// Rounds of tool calls made before the run stopped.
        rounds: usize,
    },
    /// The run had been going for as long as its person allowed when it was about to send another
    /// request, which was not sent.
    Seconds {
        /// The limit, in whole seconds.
        most: u64,
        /// Whole seconds the run had been going, which is at least `most`.
        spent: u64,
        /// Rounds of tool calls made before the run stopped.
        rounds: usize,
    },
}

impl LimitReached {
    /// Rounds of tool calls the run made before it stopped.
    pub fn rounds(&self) -> usize {
        match *self {
            Self::Rounds { most } => most,
            Self::Tokens { rounds, .. } | Self::Seconds { rounds, .. } => rounds,
        }
    }

    /// What a run says of a limit it answered at: it was asked to answer without tools before a
    /// request projected to reach the limit, and this is that answer (TURN-14).
    pub fn wrapped_up_said(&self) -> String {
        match *self {
            Self::Tokens { most, spent, .. } => {
                t!(run_limit_wrapped_up_tokens, spent = spent, most = most).to_string()
            }
            other => other.to_string(),
        }
    }
}

impl fmt::Display for LimitReached {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::Rounds { most } => write!(f, "{}", t!(run_limit_rounds, most = most)),
            Self::Tokens { most, spent, .. } => {
                write!(f, "{}", t!(run_limit_tokens, spent = spent, most = most))
            }
            Self::Seconds { most, spent, .. } => {
                write!(f, "{}", t!(run_limit_seconds, spent = spent, most = most))
            }
        }
    }
}

#[derive(Debug)]
pub enum TurnError {
    /// The user asked for the turn to stop.
    Cancelled { attempts: Option<u32> },
    /// The run reached a limit its person gave it, and stopped before going past it (TURN-14).
    LimitReached(LimitReached),
    /// Routing could not be precommitted.
    Precommit(String),
    /// A delegate's answer did not fit the shape its definition declares (DELEGATE-65). Carries
    /// nothing, so what its caller and the trail are told is the same whatever the answer held.
    AnswerRefused,
    /// A file operation failed or was refused.
    Workspace(WorkspaceError),
    /// The read of a file the person named with `@` failed for a reason they can act on (NAME-13).
    ///
    /// `name` is the word the turn was handed for the file. It is the person's own and is read only
    /// by the line the person is shown and the record of the turn, never by the planner: the
    /// note it receives about a failed turn is made from [`TurnError::ending`], which is the
    /// workspace category here as it is for [`TurnError::Workspace`]. `cause` is what the read
    /// reported and is what is displayed, so a one-shot run says what it always said.
    Named {
        name: String,
        why: crate::named::Unsendable,
        cause: WorkspaceError,
    },
    /// The model call failed or was refused.
    Chat(crate::backend::BackendError),
    /// A manifest run stopped before it had a frozen plan, or a step failed.
    ///
    /// Carries what the run produced so a caller can still look at it. A plan that would not
    /// parse has no rendered form, so the model's own words are the only thing left.
    ///
    /// The failure itself travels rather than a sentence about it, so what stopped the run is
    /// still something a caller can decide from. Flattened to a sentence, a step that lost the
    /// backend and a plan that would not parse arrive indistinguishable.
    Manifest {
        attempt: Box<crate::manifest::Attempt>,
        cause: Box<TurnError>,
    },
}

/// What a run that delegated is told of a delegate whose answer did not fit the shape its
/// definition declares (DELEGATE-65). Fixed: it is the same for every answer that does not fit,
/// so nothing the delegate wrote reaches the caller by way of it. Read by a model, so it stays in
/// the source and out of the catalog (LOCALE-1).
pub const ANSWER_REFUSED_SENTENCE: &str = "The delegate's answer did not fit the shape its \
     definition declares, so nothing of it is shown. Ask again, or start a delegate whose \
     definition declares no shape to see its words as a reference.";

impl fmt::Display for TurnError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Cancelled { .. } => write!(f, "cancelled"),
            Self::LimitReached(reached) => write!(f, "{reached}"),
            Self::Precommit(detail) => write!(f, "{detail}"),
            Self::Workspace(e) | Self::Named { cause: e, .. } => write!(f, "{e}"),
            Self::Chat(e) => write!(f, "{e}"),
            Self::AnswerRefused => write!(f, "{ANSWER_REFUSED_SENTENCE}"),
            Self::Manifest { cause, .. } => write!(f, "{cause}"),
        }
    }
}

impl std::error::Error for TurnError {}

impl TurnError {
    /// Classify a failure or cancellation without copying raw error text.
    pub fn ending(&self) -> crate::outcome::Ending {
        use crate::outcome::{Category, Diagnosis, Ending};
        match self {
            Self::Cancelled { attempts } => Ending::Stopped {
                attempts: *attempts,
            },
            // The person's own limit, so a stop and not a failure of anything. No request was
            // handed to egress after it was reached.
            Self::LimitReached(_) => Ending::Stopped { attempts: Some(0) },
            Self::Chat(error) => Ending::Failed(error.diagnosis()),
            Self::Workspace(_) | Self::Named { .. } => {
                Ending::Failed(Diagnosis::of(Category::Workspace))
            }
            // A precommit that would not hold and a plan that would not run are both this program
            // failing to get a turn off the ground, whatever the wording of either.
            Self::Precommit(_) | Self::Manifest { .. } | Self::AnswerRefused => {
                Ending::Failed(Diagnosis::of(Category::Internal))
            }
        }
    }

    /// The file the person named with `@` that ended the turn, and why it could not be read, where
    /// that is what ended it.
    ///
    /// Beside [`Self::ending`] rather than in it, since a diagnosis is `Copy` and this carries the
    /// name. Only a front end that shows the person the failure reads it.
    pub fn named_file(&self) -> Option<(&str, crate::named::Unsendable)> {
        match self {
            Self::Named { name, why, .. } => Some((name, *why)),
            Self::Manifest { cause, .. } => cause.named_file(),
            _ => None,
        }
    }

    /// The error of a read of the file named `name` with `@`: [`TurnError::Named`] where the read
    /// failed for one of the reasons [`crate::named::Unsendable`] has, and the plain workspace
    /// error for any other.
    pub fn of_a_named_read(name: &str, cause: WorkspaceError) -> Self {
        match crate::named::Unsendable::of(&cause) {
            Some(why) => Self::Named {
                name: name.to_string(),
                why,
                cause,
            },
            None => Self::Workspace(cause),
        }
    }

    /// The limit that ended the run, where one did.
    pub fn limit_reached(&self) -> Option<&LimitReached> {
        match self {
            Self::LimitReached(reached) => Some(reached),
            Self::Manifest { cause, .. } => cause.limit_reached(),
            _ => None,
        }
    }

    /// What the reply the output ceiling stopped was doing, where that is what ended the turn.
    ///
    /// Beside [`Self::ending`] rather than in it, since a diagnosis is `Copy` and this carries a
    /// tool's name.
    pub fn cut_off(&self) -> Option<&bravebot_aichat::CutOff> {
        match self {
            Self::Chat(error) => error.cut_off(),
            Self::Manifest { cause, .. } => cause.cut_off(),
            _ => None,
        }
    }
}

impl From<WorkspaceError> for TurnError {
    fn from(value: WorkspaceError) -> Self {
        Self::Workspace(value)
    }
}

impl From<crate::backend::BackendError> for TurnError {
    fn from(value: crate::backend::BackendError) -> Self {
        // A reply stopped part way through is the person's own stop arriving back, not a
        // failure of the call. Reported as one, it would be written into the transcript as
        // something that went wrong with the model.
        if value.is_cancelled() {
            return Self::Cancelled {
                attempts: value.diagnosis().attempts,
            };
        }
        Self::Chat(value)
    }
}

impl From<bravebot_aichat::ChatError> for TurnError {
    fn from(value: bravebot_aichat::ChatError) -> Self {
        Self::from(crate::backend::BackendError::from(value))
    }
}

/// When the next tick of a self-paced loop is due, as the turn that has just ended asked for it.
///
/// A duration and a flag, and deliberately nothing else. What the next tick *says* is the line
/// the person typed, held by whoever started the loop, so there is no field here for a turn to
/// write its own next prompt into.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Wakeup {
    /// How long to wait, already held to the bounds below.
    pub after: std::time::Duration,
    /// Whether the turn found nothing to do, as it reported.
    pub quiet: bool,
    /// Whether the turn said the loop is finished, so no further tick is wanted.
    ///
    /// One routing boolean that can only end the loop the person started: it cannot start,
    /// lengthen or change what runs.
    pub stop: bool,
}

impl Wakeup {
    /// The shortest wait a turn may ask for.
    ///
    /// The wait is measured from the end of a tick and a tick is a whole turn, so how fast a watch
    /// actually looks is set by how long the turn takes rather than by this. It is not zero because
    /// a loop with no gap at all is a way to spend a rate limit rather than a way to watch
    /// something.
    pub const FLOOR: std::time::Duration = std::time::Duration::from_secs(1);

    /// The longest.
    ///
    /// A person started the loop and is entitled to see it do something. A turn that wants longer
    /// can say so in its answer, where somebody reads it, rather than by going quiet for a day.
    pub const CEILING: std::time::Duration = std::time::Duration::from_secs(3_600);

    /// What a turn asked for, held to the bounds.
    ///
    /// Held here rather than where the loop is kept, so the seconds the planner is told back are
    /// the seconds it gets. A tool that echoed the number it was given would be reporting a wait
    /// that is not going to happen.
    pub fn asked(seconds: u64, quiet: bool) -> Self {
        Self {
            after: std::time::Duration::from_secs(seconds).clamp(Self::FLOOR, Self::CEILING),
            quiet,
            stop: false,
        }
    }

    /// A turn saying the loop is finished.
    ///
    /// The wait is the floor and is never used: the loop that reads this ends instead of arming a
    /// tick.
    pub fn finished(quiet: bool) -> Self {
        Self {
            stop: true,
            ..Self::asked(0, quiet)
        }
    }
}

/// The exact reply a `--quiet` scheduled run writes when there is nothing worth reporting
/// (SCHEDULE-9).
pub const QUIET_MARKER: &str = "[SILENT]";

/// Whether `answer` is trusted and trims to [`QUIET_MARKER`], decided inside the driver through
/// [`bravebot_core::policy::Policy::read_trusted_content`] while the policy is still open
/// (SCHEDULE-9).
///
/// Checking the label before calling the gate avoids emitting a blocked-gate refusal on ordinary
/// turns whose answer is untrusted, while every trusted answer is still read through the
/// trusted-read gate rather than around it.
pub(crate) fn is_silent_answer<S: bravebot_core::event::Sink>(
    policy: &mut bravebot_core::policy::Policy<'_, S>,
    answer: &Labelled<String>,
) -> bool {
    answer.label().is_trusted()
        && policy
            .read_trusted_content("quiet-marker", answer)
            .is_ok_and(|text| text.trim() == QUIET_MARKER)
}

/// The result of a turn.
#[derive(Debug)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "each boolean on Outcome is an independent turn fact (clean, premium, silent, model comparison)"
)]
pub struct Outcome {
    /// The assistant's reply. Untrusted, since it is model output.
    pub reply: Labelled<String>,
    /// The same reply, as the kernel labelled it from the context that produced it.
    ///
    /// [`Outcome::reply`] carries the transport's label, which is pessimistic because a JSON
    /// string arrives with no provenance. This one carries the kernel's, which tracked what
    /// entered the context and is the only thing that can say. A nested run's caller presents
    /// this one: presenting the other would quarantine every report a delegate ever made,
    /// whatever its context had actually met.
    pub answer: Labelled<String>,
    /// Whether [`Outcome::answer`] was trusted and trimmed to [`QUIET_MARKER`], decided through
    /// [`bravebot_core::policy::Policy::read_trusted_content`] while the policy was still open
    /// (SCHEDULE-9).
    pub silent: bool,
    /// The model the server reported using.
    pub model: String,
    /// Which backend answered the last request, chosen by this program from the backend that sent
    /// it and never from anything the service wrote. `None` where no request was sent.
    pub backend: Option<crate::outcome::BackendKind>,
    /// How many tool-calling rounds the turn took.
    pub steps: usize,
    /// Whether no gate refused anything during the turn.
    pub clean: bool,
    /// The refusals no later call to the same tool got past, each as `gate: reason`, in order.
    /// Empty where `clean` is false means the turn cannot say which refusals those were.
    pub standing_refusals: Vec<String>,
    /// How many refusals a later call to the same tool got past.
    pub worked_around: usize,
    /// The trust map after the turn, including any rule the turn recorded itself.
    pub trust: TrustStore,
    /// The programs vouched for after the turn, including any the user vouched for during it.
    ///
    /// Travels back rather than being recorded by whoever drew the prompt, so there is one copy
    /// of the answer and nothing to disagree with it.
    pub programs: TrustedPrograms,
    /// The run prompts put to the person after the turn, including any this one drew.
    ///
    /// Travels back for the reason [`Outcome::programs`] does, and grants nothing at all: a caller
    /// that drops it loses a sentence of advice at a later prompt and nothing else.
    pub asked_about: bravebot_core::programs::AskedAbout,
    /// The files agreed to be shown to the planner after the turn, including any it asked about.
    ///
    /// Travels back for the reason [`Outcome::asked_about`] does, and grants as little: a caller
    /// that drops it asks about the same file once more next turn and nothing else.
    pub exposed: bravebot_core::credentials::Exposed,
    /// Tokens the turn cost in total, summed over every round.
    ///
    /// A turn is several requests when the model calls tools, and each re-sends the whole
    /// history, so one round's count understates what the turn actually cost.
    pub tokens: u64,
    /// Of [`Outcome::tokens`], what a delegate's token budget counts: the total less the checks
    /// made over content nobody vouched for and the processors' calls, which were never added to it
    /// (DELEGATE-29).
    pub budgeted_tokens: u64,
    /// Of those, the ones the model wrote.
    ///
    /// Kept apart from the total because it answers a different question: the total is dominated by
    /// the history each round re-sends, while this tracks how much the model actually produced.
    pub output_tokens: u64,
    /// What the last round's request came to, as the server counted it.
    ///
    /// Occupancy rather than cost, and the difference matters. [`Outcome::tokens`] adds every
    /// round together and so says what the turn spent; this says how full the context was when it
    /// ended, which is the only figure worth comparing against
    /// [`bravebot_config::Config::context_budget`].
    pub context_tokens: u64,
    /// Of [`Outcome::tokens`], how much the backend served out of its prompt cache.
    ///
    /// Summed over the rounds like the total, and for the same reason: a turn's first round writes
    /// the prefix that the rest of them read back, so the round that paid for it and the rounds
    /// that profited are only the same figure once added together.
    ///
    /// Both figures zero from a backend that reports nothing about a cache, which is the same thing
    /// this says about a turn whose cache missed.
    pub cached: Cached,
    /// Cache-miss categories already counted for the requests in this turn.
    pub cache_misses: CacheMissCounts,
    /// Of [`Outcome::tokens`], what each purpose charged (SESSION-43).
    pub purposes: crate::outcome::Purposes,
    /// What the services said this turn's requests cost, where they said. Display only (SESSION-43).
    pub cost: bravebot_aichat::protocol::Costs,
    /// Whether this turn's requests went out on the premium tier.
    ///
    /// A fact about what happened rather than about the configuration. Every build that knows a
    /// premium host used to report itself as premium, so a session whose credentials could not be
    /// read said "premium" while being answered by a weaker model.
    pub premium: bool,
    /// When the planner asked to be asked again, whether or not this turn was a tick of a loop.
    ///
    /// A tick is setting the pace of a loop already running. Any other turn is asking to start
    /// one, which is how a turn told to report a change gets the later look that would catch it.
    ///
    /// `None` from a turn that was offered the chance and said nothing. The caller decides what
    /// that silence means; nothing here waits for it.
    pub wakeup: Option<Wakeup>,
    /// The paths this turn asked to have standing watches armed on, in the order it asked.
    ///
    /// Travels back for the reason a wakeup does: a watch outlives the turn, so the session is
    /// what holds one. Each has been through the gate a read of that path goes through, and the
    /// session applies the bound on how many may be live.
    pub watches: Vec<crate::watch::Armed>,
    /// The issue and pull request links this turn recorded, in the order it asked (SETLINK-1).
    ///
    /// Each is an address the person typed, so what the session holds is something they wrote.
    /// Travels back because the session record is held by whatever owns the session.
    pub links: Vec<crate::links::LinkSet>,
    /// Where the turn's wall clock went.
    ///
    /// Beside the token figures because it answers the other half of the same question. Tokens say
    /// what a turn cost the endpoint; this says what it cost the person in front of it, and the two
    /// have no relation: the cheapest turn in a session can be the one that took ten minutes
    /// because it stopped and waited to be allowed to run a command.
    pub timing: Timing,
    /// The reply, released for display while the policy was still open.
    pub(crate) display: String,
    /// What to tell the person watching about standing instructions and skills.
    ///
    /// The driver's own words about what loaded and what did not, never anything read out of a
    /// file, so they may go straight to a screen.
    pub notices: Vec<String>,
    /// What a manifest run produced, when this outcome came from one.
    ///
    /// Absent for a turn. On failure the same value is on [`TurnError::Manifest`].
    pub attempt: Option<crate::manifest::Attempt>,
    /// The definition this turn ran under, where the person's line addressed one.
    ///
    /// The kernel's match rather than anything the reply says about itself, so an interface
    /// drawing the reply under a name is drawing the driver's word for it (ADDRESS-12).
    pub addressed: Option<bravebot_core::delegate::Addressed>,
    /// Whether the turn compared the model that answered with one it asked for itself: an
    /// addressed definition's (ADDRESS-11) or a loaded skill's (SKILL-15).
    pub(crate) compared_the_model_itself: bool,
    /// The limit a person gave the run that it wrapped up before, where it did (TURN-14).
    ///
    /// Set where the driver took the tools away from the run's last request because a token limit
    /// was projected to be reached, and the run answered. Numbers the driver counted, from the
    /// same figures a run stopped at the limit reports: `spent` is what the run had spent when the
    /// answer came back, which is above `most` where that request went past it. A caller that
    /// reads any answer as a finished run reads this to tell the two apart.
    pub limit_reached: Option<LimitReached>,
    /// How a delegate's goal ended, where this turn was a delegate with one (DELEGATE-70). The
    /// driver's own decision from the judge's verdict and the delegate's budget.
    pub goal: Option<crate::goal::DelegateGoalResult>,
    /// Whether this turn was a delegate with a goal, whether or not the goal was judged: a delegate
    /// stopped before it was judged, or answered from a replay, has no `goal` result and still had
    /// a goal, which its board task is recorded `stopped` for (DELEGATE-70).
    pub had_goal: bool,
    /// How the fixed validation of this delegate's work ended, where this turn was a delegate
    /// whose definition declares one (DELEGATE-75).
    pub validation: Option<crate::delegate::Validated>,
}

impl Outcome {
    /// The reply as text, for showing to the user.
    ///
    /// Authorised inside [`resume`], while the policy is still alive, so the release is
    /// recorded in the audit trail rather than happening implicitly after the fact.
    pub fn reply_for_display(&self) -> &str {
        &self.display
    }

    /// Whether the turn's last round was asked of the session's own model, so that a front end
    /// may compare [`Outcome::model`] with it.
    ///
    /// False where an addressed definition's model was asked for, a loaded skill named the
    /// model, or the turn moved to the fallback model (BACKEND-53). The first two have already been
    /// compared with the one that answered (ADDRESS-11, SKILL-15), and a comparison with the
    /// session's would report a substitution that did not happen. The fallback is the model the
    /// person named for the turn to move to, and the session's is the one that failed. True for a definition whose model the command line's outranked, since the
    /// command line's is what was asked for.
    pub fn ran_on_the_sessions_model(&self) -> bool {
        !self.compared_the_model_itself
    }
}

/// Session decisions after an ordinary turn ending. Advice and exposure answers are live-only.
#[derive(Debug, Clone)]
pub struct Decisions {
    pub trust: TrustStore,
    pub programs: TrustedPrograms,
    pub asked_about: bravebot_core::programs::AskedAbout,
    pub exposed: bravebot_core::credentials::Exposed,
    /// The keys of the kept facts injected on this session so far, this turn's among them
    /// (RECALL-9). Written however the turn ended, so a fact the planner was shown on a turn that
    /// failed is not shown again.
    pub injected_facts: std::collections::BTreeSet<String>,
    /// The tools loaded with `load_tool` on this session so far, in the order they were loaded,
    /// this turn's among them (TOOL-8). Written however the turn ended, so a tool loaded on a turn
    /// that failed is still offered on the next.
    pub loaded_tools: Vec<String>,
    /// The links `set_link` recorded this turn, in the order asked, however the turn ended
    /// (SETLINK-2). A link is written to the record at once (PANEL-12), so a turn that failed
    /// after recording one still leaves it. A turn that answered has the same list on its outcome.
    pub links: Vec<crate::links::LinkSet>,
    /// The kind of item a command created and no call has named yet, however the turn ended
    /// (PANEL-18), so a later turn's first call that names one sets the link. The session record
    /// holds it, as it holds the loaded tools.
    pub awaited_link: Option<crate::links::LinkKind>,
}

impl Decisions {
    pub(super) fn initial(task: &Task, trust: TrustStore, programs: TrustedPrograms) -> Self {
        Self {
            trust: task
                .file_authority
                .as_ref()
                .map(|files| files.snapshot())
                .unwrap_or(trust),
            programs,
            asked_about: task.asked_about.clone(),
            exposed: task.exposed.clone(),
            injected_facts: task.injected_facts.clone(),
            loaded_tools: task.loaded_tools.clone(),
            links: Vec::new(),
            awaited_link: task.awaited_link,
        }
    }
}

/// A continuing caller adopts `decisions` before handling `outcome` or saving the session.
/// Every field is returned after child cleanup, including on early context-loading errors.
#[must_use = "adopt the decisions before handling the outcome"]
pub struct CompletedTurn {
    pub outcome: Result<Outcome, TurnError>,
    pub decisions: Decisions,
    /// What the turn and the delegates it took back did, however it ended (GROUND-4).
    pub work: crate::outcome::Work,
}
