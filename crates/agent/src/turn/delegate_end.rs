//! The sentences about a delegate that has ended, and about the checkout it worked in.
//!
//! Every one is built from what the driver already holds: which way the run came back, its round
//! count and the bound its spec fixed, whether a person stopped it, and the checkout's recorded
//! state. None reads a report, which is why they can live apart from the presentation of one in
//! `collect_delegates`.

use std::time::Duration;

use bravebot_core::delegate::{DelegateId, Finish};
use bravebot_core::event::Sink;
use bravebot_core::policy::Policy;
use bravebot_i18n::t;

use super::{TOOL_BUDGET_SPENT, TurnError, Worked, Working};
use crate::outcome::Category;
use crate::report::Reporter;
use crate::tools;

/// How a delegate's run came back, from the way the result arrived, the run's own counts and the
/// fixed name of a failure, so the record says why it stopped without holding what any service or
/// tool said (TRACE-8).
pub(super) fn finish_of<T>(
    delegated: &Result<T, TurnError>,
    ran: Option<(Duration, usize)>,
) -> Finish {
    match (delegated, ran) {
        (_, None) => Finish::Lost,
        (Ok(_), Some((took, rounds))) => Finish::Answered { took, rounds },
        // A refused typed answer has its own fixed name, so the trail counts it apart from every
        // other failure and the caller's sentence is chosen from the name alone (DELEGATE-65).
        (Err(TurnError::AnswerRefused), Some((took, rounds))) => Finish::Failed {
            took,
            rounds,
            why: ANSWER_REFUSED,
            cause: None,
        },
        (Err(error), Some((took, rounds))) => match error.ending() {
            crate::outcome::Ending::Stopped { .. } => Finish::Stopped { took, rounds },
            ending => {
                let diagnosis = ending.diagnosis();
                Finish::Failed {
                    took,
                    rounds,
                    why: diagnosis.map_or("internal", |diagnosis| diagnosis.category.name()),
                    // Which part of the request ended, as the network layer chose it from the kind
                    // of error the transport raised. Said to the planner and the person, and left
                    // out of the trail (TRACE-8).
                    cause: diagnosis
                        .and_then(|diagnosis| diagnosis.cause)
                        .map(crate::outcome::TransportCause::name),
                }
            }
        },
    }
}

/// Which stop ended a delegate that did not report. `Finish` records only that it stopped, which
/// is what the trail says (TRACE-8), so the planner's sentence is chosen from what the driver holds
/// beside it: whether the person's stop of this one delegate was honoured (DELEGATE-25).
///
/// A limit the person gave the run (TURN-14) is not among them. A delegate's own task carries no
/// run limit (`Task::delegated` keeps the default `RunLimits`), and a parent that reaches its own
/// limit waits for its delegates rather than stopping them, so no delegate ends at one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum StoppedBy {
    /// The person stopped this delegate alone.
    Person,
    /// The planner that started this delegate stopped it alone (DELEGATE-67).
    Planner,
    /// The turn's own stop, which stops every delegate in it. Set by the person's stop, by a
    /// client that cancels the turn on its own, or by the closing of a session.
    Turn,
}

impl StoppedBy {
    /// From the flags of the delegate's own stop, never from the error's text. `by_planner` is
    /// read only where the stop was honoured.
    pub(super) fn of(stop_honoured: bool, by_planner: bool) -> Self {
        match (stop_honoured, by_planner) {
            (true, true) => Self::Planner,
            (true, false) => Self::Person,
            (false, _) => Self::Turn,
        }
    }
}

/// The fixed name a [`Finish::Failed`] gives a delegate whose answer did not fit the shape its
/// definition declares, in the trail and in the person's note (DELEGATE-65, TRACE-8).
pub(super) const ANSWER_REFUSED: &str = "answer-refused";

/// The cause a [`Finish::Failed`] names, read back from its fixed name.
fn cause_named(name: &str) -> Option<crate::outcome::TransportCause> {
    use crate::outcome::TransportCause;
    [
        TransportCause::Connection,
        TransportCause::Begin,
        TransportCause::IdleGap,
    ]
    .into_iter()
    .find(|cause| cause.name() == name)
}

/// The three sentences around a delegate's report: the person's note, the driver's account of a
/// stop, and the planner's account of a limit.
///
/// The first value is read by the person and is looked up in the catalog (LOCALE-1). The other two
/// are read by the planner and stay in the source.
///
/// Two counts the driver already holds: the rounds this delegate made, and the bound its spec
/// fixed before it started. Nothing here reads the report, so the comparison is between
/// driver-held numbers and never between bytes a delegate wrote (DELEGATE-26).
pub(super) fn answered_sentences(
    kind: &str,
    id: DelegateId,
    rounds: usize,
    bound: usize,
    stop_honoured: bool,
    by_planner: bool,
) -> (String, String, String) {
    let reached = rounds >= bound;
    // One lookup per sentence with a name written here (LOCALE-2). The catalog's language counts
    // the rounds (LOCALE-5).
    let note = match (stop_honoured, reached) {
        (true, _) if by_planner => t!(
            delegate_answered_stopped_by_planner,
            kind = kind,
            rounds = rounds
        ),
        (true, _) => t!(delegate_answered_stopped, kind = kind, rounds = rounds),
        (false, true) => t!(delegate_answered_at_limit, kind = kind, rounds = rounds),
        (false, false) => t!(delegate_answered, kind = kind, rounds = rounds),
    };
    // Said before the report, in the driver's own words, as whose work a report is
    // is (DELEGATE-14). The report keeps the label its own context earned. Who asked for the stop
    // is read from the flag the ask set (DELEGATE-67).
    let stopped = match (stop_honoured, by_planner) {
        (true, true) => {
            format!("The planner stopped the {kind} delegate {id} before it reported. ")
        }
        (true, false) => {
            format!("The person stopped the {kind} delegate {id} before it reported. ")
        }
        (false, _) => String::new(),
    };
    // Beside the report rather than inside it, so the planner reads the same sentence
    // whether it is shown the words or handed a reference to them (AGENT-4). The
    // delegate is told on its limiting round to say what stopped it (DELEGATE-6), and
    // that is model text the planner may never see.
    let bound_text = match (stop_honoured, reached) {
        (false, true) => format!(
            " It stopped at its limit of {} and may not be finished.",
            tools::tally(bound, "round", "rounds")
        ),
        _ => String::new(),
    };
    (note, stopped, bound_text)
}

/// What the planner is told when a running delegate has stopped to put it a question (DELEGATE-72).
///
/// The sentences are the driver's own and stay in the source. `question` is the delegate's text and
/// is quoted verbatim as the delegate's words; a delegate holding private or untrusted content may
/// not ask, so it is public. `n` is the number of the question the driver counted. Nothing here
/// reads or branches on the question: the sentence is the kind the delegate was started as, its
/// number, that count and the question quoted whole.
///
/// `may_ask_the_person` is whether this turn may call `ask_user`, read from the list its own kind
/// may call, so a parent that is itself a delegate is told to answer from what it has and is not
/// sent to a tool it cannot call.
pub(super) fn asked_account(
    kind: &str,
    id: DelegateId,
    n: usize,
    question: &str,
    may_ask_the_person: bool,
) -> String {
    let how = match may_ask_the_person {
        true => "after putting it to the person with ask_user if you cannot answer it yourself",
        false => "from what you have, since you cannot put it to the person",
    };
    format!(
        "The {kind} delegate {id} stopped to ask you one question and is waiting for your answer. \
         It asked: \"{question}\" Answer it with job_output naming {id} and answer, {how}; it \
         continues with its conversation and its limits as they were. Question {n} of {}.",
        bravebot_core::cancel::MOST_QUESTIONS
    )
}

/// What a spent token budget adds beside a delegate's report: a clause for the person's note, read
/// from the catalog (LOCALE-1), and a sentence for the planner, which stays in the source. Both
/// are empty where the delegate carried no budget or stayed under it.
///
/// Two counts the driver holds: the budget its spec fixed and the tokens its backend reported,
/// never a report's bytes (DELEGATE-29). `answered` says whether there is a report to sit beside:
/// where there is none, the sentence says the same task will not get further.
pub(super) fn budget_sentences(
    budget: Option<u64>,
    tokens: u64,
    answered: bool,
) -> (String, String) {
    let Some(budget) = budget.filter(|budget| tokens >= *budget) else {
        return (String::new(), String::new());
    };
    match answered {
        true => (
            t!(delegate_budget_answered, budget = budget),
            format!(" It spent its budget of {budget} tokens and may not be finished."),
        ),
        false => (
            t!(delegate_budget_spent, budget = budget),
            format!(
                " It had spent its budget of {budget} tokens, so the same task will not get \
                 further."
            ),
        ),
    }
}

/// How the check of a delegate went, for the person's line and the planner's sentence
/// (DELEGATE-74): the model's name, from trusted configuration, and one fixed word.
pub(super) fn check_sentences(checked: &crate::delegate::Checked) -> (String, String) {
    let model = checked.model.as_str();
    let (said, how) = match checked.passed {
        Some(true) => (t!(delegate_check_passed, model = model), "passed"),
        Some(false) => (t!(delegate_check_failed, model = model), "failed"),
        None => (
            t!(delegate_check_no_result, model = model),
            "gave no result",
        ),
    };
    (
        said,
        format!(" The check the person set for it {how}, with the delegate run on {model}."),
    )
}

/// How a delegate's goal ended, for the person's note and for the planner (DELEGATE-70): one of
/// seven sentences, chosen from the outcome the driver decided (six outcomes, where gave up has a
/// sentence for a judge that gave no reason and one for a judge that gave one), and the count of
/// times the work was sent back.
///
/// The first value is read by the person and is looked up in the catalog (LOCALE-1), and never
/// holds the judge's words. The second is read by the planner and stays in the source. It holds the
/// judge's last reason where the delegate gave up, since that is the one thing the planner can act
/// on, and says in the same sentence whose words they are: a model's, not the driver's. A reason
/// that is empty (the judge said not met and gave none) is not printed as an empty quotation, and
/// is told apart from a judge that could not be reached or read, which has a sentence of its own.
///
/// The reason is not an input of anything that is recorded: the trail's record of the delegate's
/// end names the outcome and the count alone (TRACE-8).
pub(super) fn goal_sentences(result: &crate::goal::DelegateGoalResult) -> (String, String) {
    use crate::goal::GoalOutcome;
    let rounds = result.rounds;
    let sent_back = tools::tally(rounds, "round", "rounds");
    match &result.outcome {
        GoalOutcome::Met => (
            t!(delegate_goal_met, rounds = rounds),
            format!(" Its goal was met, after {sent_back} sent back."),
        ),
        GoalOutcome::Never => (
            t!(delegate_goal_never).to_string(),
            " Its goal can never be met, so the same goal on the same task will not get further."
                .to_string(),
        ),
        GoalOutcome::GaveUp { reason } if reason.trim().is_empty() => (
            t!(delegate_goal_gave_up_no_reason, rounds = rounds),
            format!(
                " It gave up on its goal after {sent_back} sent back. The judge of the goal said \
                 it was not met and gave no reason. The goal was not met."
            ),
        ),
        GoalOutcome::JudgeUnavailable => (
            t!(delegate_goal_judge_unavailable, rounds = rounds),
            format!(
                " It gave up on its goal after {sent_back} sent back, since the judge of the goal \
                 could not be reached or read, so no reason was given. The goal was not met."
            ),
        ),
        GoalOutcome::GaveUp { reason } => (
            t!(delegate_goal_gave_up, rounds = rounds),
            format!(
                " It gave up on its goal after {sent_back} sent back. The goal was not met. The \
                 last reason the judge of the goal gave, which is a model's text from the \
                 delegate's side and not the driver's, was: \"{}\".",
                reason.trim()
            ),
        ),
        GoalOutcome::NoToolsLeft => (
            t!(delegate_goal_no_tools_left).to_string(),
            " It gave up on its goal because it had no tools left to do more work, and no judge of \
             the goal was asked. The goal was not met."
                .to_string(),
        ),
        GoalOutcome::BudgetSpent => (
            t!(delegate_goal_budget_spent).to_string(),
            " It spent its token budget before its goal was met, so the goal was not met and the \
             same task will not get further."
                .to_string(),
        ),
    }
}

/// The person's note and the planner's message for a delegate that ended without answering.
///
/// The first value is read by the person and is looked up in the catalog (LOCALE-1). The second is
/// read by the planner and stays in the source: a translation must not change what the model is
/// told, so no `t!` is written in `cause_text`, `bound_text` or the body built from them.
#[expect(
    clippy::too_many_lines,
    reason = "one sentence for each way a delegate can end without answering"
)]
pub(super) fn unfinished_account(
    finish: &Finish,
    ran: Option<(Duration, usize)>,
    bound: usize,
    id: DelegateId,
    stopped_by: StoppedBy,
) -> (String, String) {
    use crate::outcome::TransportCause;
    // The same comparison the answering arm makes, on the same two driver-held counts.
    // A delegate that spent its whole budget and then failed to answer is the common
    // way the bound is reached rather than a corner of it, and the planner told only
    // that it did not finish retries the identical task (DELEGATE-26). Of the failures, only
    // the four categories below are named to the planner; a stop is told as which stop it was,
    // a lost thread as lost, and a failure after the person's stop of this delegate is told as
    // that stop as well as the failure.
    let reached = ran.is_some_and(|(_, rounds)| rounds >= bound);
    // An answer that did not fit is not helped by more rounds: the delegate had one request.
    if matches!(finish, Finish::Failed { why, .. } if *why == ANSWER_REFUSED) {
        return (
            t!(delegate_answer_refused).to_string(),
            format!(
                "{TOOL_BUDGET_SPENT} The delegate {id} did not finish. {}",
                crate::turn::ANSWER_REFUSED_SENTENCE
            ),
        );
    }
    let bound_text = match reached {
        true => format!(
            " It had spent its limit of {}, so the same task will not get further.",
            tools::tally(bound, "round", "rounds")
        ),
        false => String::new(),
    };
    // A delegate whose requests met a limit, an outage, a silence or a reply that stopped
    // meets it again when the same delegate is started again, and the planner told only that
    // it did not finish starts another (DELEGATE-26). The sentence is chosen from the closed
    // category name the trail records and the closed name of which part of the request ended,
    // so no word of the failure reaches the planner (BACKEND-37).
    let cause = match finish {
        Finish::Failed {
            cause: Some(cause), ..
        } => cause_named(cause),
        _ => None,
    };
    let cause_text = match finish {
        Finish::Failed { why, .. } if *why == Category::RateLimited.name() => {
            " It ended because the service asked for fewer requests (rate-limited), so \
             starting the same delegate again meets the same limit."
        }
        Finish::Failed { why, .. } if *why == Category::Unavailable.name() => {
            " It ended because the service could not answer (unavailable), so starting the \
             same delegate again meets the same limit."
        }
        // A connection that could not be made is not helped by smaller replies, so the task is
        // not said to need splitting.
        Finish::Failed { why, .. }
            if *why == Category::Transport.name() && cause == Some(TransportCause::Connection) =>
        {
            " It ended because the connection to the service could not be made or failed \
             (transport), and the service sent no refusal. Starting the same delegate again may \
             meet the same failed connection."
        }
        Finish::Failed { why, .. }
            if *why == Category::Transport.name() && cause == Some(TransportCause::Begin) =>
        {
            " It ended because the service's reply did not begin within the time it was given \
             (transport), and the service sent no refusal. Starting the same delegate again on \
             the same task may meet the same silence. Split the task so that each delegate \
             makes smaller replies or writes."
        }
        Finish::Failed { why, .. }
            if *why == Category::Transport.name() && cause == Some(TransportCause::IdleGap) =>
        {
            " It ended because the service's reply went quiet for longer than the gap allowed \
             (transport), and the service sent no refusal. Starting the same delegate again on \
             the same task may meet the same silence. Split the task so that each delegate \
             makes smaller replies or writes."
        }
        Finish::Failed { why, .. } if *why == Category::Transport.name() => {
            " It ended because a request to the service did not get through or went quiet \
             (transport), and the service sent no refusal. Starting the same delegate again \
             on the same task may meet the same silence. Split the task so that each delegate \
             makes smaller replies or writes."
        }
        Finish::Failed { why, .. }
            if *why == Category::Incomplete.name() && cause == Some(TransportCause::IdleGap) =>
        {
            " It ended because the service's reply began and then went quiet for longer than the \
             gap allowed (incomplete), and the service sent no refusal. Starting the same \
             delegate again on the same task may stop the same way. Split the task so that each \
             delegate makes smaller replies or writes."
        }
        Finish::Failed { why, .. } if *why == Category::Incomplete.name() => {
            " It ended because the service's reply stopped before it was finished \
             (incomplete), and the service sent no refusal. Starting the same delegate again \
             on the same task may stop the same way. Split the task so that each delegate \
             makes smaller replies or writes."
        }
        // Which stop it was, from the flags above. None of these says whether starting it again
        // gets further, since a run that was stopped can end differently when started again.
        Finish::Stopped { .. } => match stopped_by {
            StoppedBy::Person => " The person stopped it before it reported.",
            StoppedBy::Planner => " The planner stopped it before it reported.",
            // Not said to be the person's: the turn's token is also set by a client that cancels
            // the turn on its own and by the closing of a session.
            StoppedBy::Turn => {
                " The turn was stopped before it reported, which stops every delegate in it."
            }
        },
        // The thread ended without handing anything back, which the driver sees when it joins
        // it. The planner already reads the loss from the missing duration (DELEGATE-9).
        Finish::Lost => {
            " The driver lost its thread and has no record of how it ended or what it did."
        }
        _ => "",
    };
    // The person's note is read from the catalog (LOCALE-1), one lookup per sentence with a name
    // written here (LOCALE-2). It carries the same fixed name the trail records, and never the
    // error's own text, with which part of the request ended where the driver knows it.
    let note = match (finish, cause) {
        (Finish::Failed { why, .. }, Some(cause)) => {
            let part = match cause {
                TransportCause::Connection => t!(delegate_cause_connection),
                TransportCause::Begin => t!(delegate_cause_begin),
                TransportCause::IdleGap => t!(delegate_cause_idle_gap),
            };
            t!(delegate_unfinished_why_cause, why = *why, cause = part)
        }
        (Finish::Failed { why, .. }, None) => t!(delegate_unfinished_why, why = *why),
        (Finish::Stopped { .. }, _) => t!(delegate_stopped).to_string(),
        _ => t!(delegate_unfinished).to_string(),
    };
    // The catalog's language counts the rounds, so the plural is its own (LOCALE-5).
    let note = match reached {
        true => t!(delegate_unfinished_at_limit, note = note, rounds = bound),
        false => note,
    };
    // The person's stop of this one delegate, honoured before its last request failed: the
    // failure's sentence alone would leave out that the person asked it to stop (DELEGATE-25).
    // Chosen from the variant and the driver's flag, as the stop's own sentence is.
    let person_stop = match (finish, stopped_by) {
        (Finish::Failed { .. }, StoppedBy::Person) => " The person stopped it before it reported.",
        (Finish::Failed { .. }, StoppedBy::Planner) => {
            " The planner stopped it before it reported."
        }
        _ => "",
    };
    let body = format!(
        "{TOOL_BUDGET_SPENT} The delegate {id} did not finish.{person_stop}{cause_text}{bound_text}"
    );
    (note, body)
}

/// What the person's note reads between its own words and a clause that follows after a comma, in
/// the catalog's own punctuation (LOCALE-1).
pub(super) fn joined_by_comma(note: String, clause: &str) -> String {
    t!(delegate_note_comma, note = note, clause = clause)
}

/// What the person's note reads between its own words and a clause that follows after a
/// semicolon, in the catalog's own punctuation and spacing (LOCALE-1).
pub(super) fn joined_by_semicolon(note: String, clause: &str) -> String {
    t!(delegate_note_semicolon, note = note, clause = clause)
}

/// What a kept checkout's note says about bringing its files back, naming `apply_checkout` only
/// where the collecting turn's own list holds it (TOOL-6): the tool is never offered to a
/// delegate (it is in `NEVER_DELEGATED`), so a turn that is itself a delegate collecting another
/// delegate's kept checkout must not be told to call a tool it does not have. Where the list
/// lacks it, the clause says only where the files are, so the person still knows, by another way.
fn apply_checkout_clause(beside: tools::Beside, id: &str, path: &std::path::Path) -> String {
    match (
        beside.holds(tools::Named::ApplyCheckout),
        beside.loadable(tools::Named::ApplyCheckout),
    ) {
        (true, _) => format!(
            " apply_checkout with checkout \"{id}\" brings the files it names back into the \
             working directory, asking the person about each."
        ),
        // Held back for `load_tool` (TOOL-8): the one situation the tool is for, so the route is
        // named with the load step.
        (false, true) => format!(
            " Call load_tool with the name apply_checkout to load it. apply_checkout with checkout \
             \"{id}\" then brings the files it names back into the working directory, asking the \
             person about each."
        ),
        (false, false) => format!(
            " The files it holds stay at {} until the person brings them back another way.",
            path.display()
        ),
    }
}

/// What the person's note says of a checkout that was kept: its number, and its size where it was
/// measured, as a lower bound where not every directory could be read.
fn kept_mark(id: &str, size: Option<crate::git::checkout::Size>) -> String {
    match size {
        Some(size) if size.whole => t!(
            delegate_checkout_kept_size_mark,
            id = id,
            size = size.said()
        ),
        Some(size) => t!(
            delegate_checkout_kept_size_partial_mark,
            id = id,
            size = size.said()
        ),
        None => t!(delegate_checkout_kept_mark, id = id),
    }
}

/// What the planner is told about a delegate's checkout, and the clause the person's note gains.
///
/// The first value is read by the planner and stays in the source. The second is read by the
/// person and is looked up in the catalog (LOCALE-1).
///
/// `beside` is the collecting turn's own tool list: `apply_checkout` is never offered to a
/// delegate, so a turn that is itself a delegate collecting another delegate's kept checkout is
/// not told to call it (TOOL-6). Where the list lacks it, the note says only where the files are.
pub(super) fn checkout_account(
    retired: crate::workspace::Retired,
    checkout: &crate::workspace::CheckoutInfo,
    beside: tools::Beside,
) -> (String, String) {
    use crate::workspace::Retired;
    match retired {
        Retired::Removed => (
            format!(
                "Its checkout {} was removed, since nothing was done in it.",
                checkout.id()
            ),
            t!(delegate_checkout_removed_mark).to_string(),
        ),
        // The size is the person's alone. It is a measure of files programs wrote, and the
        // planner decides nothing by it.
        Retired::Kept => (
            format!(
                "Its checkout {} of commit {} was kept at {}, since something was done in \
                 it. {}{}",
                checkout.id(),
                checkout.commit(),
                checkout.path().display(),
                crate::delegate::checkout_candidates(&checkout.candidates()),
                apply_checkout_clause(beside, checkout.id(), checkout.path()),
            ),
            kept_mark(checkout.id(), checkout.size()),
        ),
        Retired::Stuck => stuck_checkout(checkout.id(), checkout.commit(), checkout.path()),
    }
}

/// What the delegate did, for the person's note and the planner's message: how many calls ran a
/// program and how many changed a file, and where (GROUND-2, GROUND-3). The writes are said to be
/// in the project, or in its own checkout where it worked in one, and a count of the writes that
/// landed in the session's own directory follows where there were any.
///
/// The first value is read by the person and is looked up in the catalog (LOCALE-1), each count
/// in the plural of the catalog's language (LOCALE-5). The second is read by the planner and stays
/// in the source.
///
/// Fixed words and three counts the driver holds. No path, no command and no word of a report, so
/// a delegate cannot speak to the planner through them (GROUND-6).
pub(super) fn work_sentences(
    work: crate::outcome::Work,
    session_writes: usize,
    in_checkout: bool,
) -> (String, String) {
    let did = format!(
        "ran {} and made {} {}{}",
        tools::tally(work.commands, "command", "commands"),
        tools::tally(work.writes, "write", "writes"),
        match in_checkout {
            true => "in its own checkout",
            false => "in the project",
        },
        match session_writes {
            0 => String::new(),
            count => format!(" and {count} in the session directory"),
        }
    );
    let place = match in_checkout {
        true => t!(delegate_work_in_checkout),
        false => t!(delegate_work_in_project),
    };
    let seen = t!(
        delegate_work,
        commands = t!(delegate_work_commands, count = work.commands),
        writes = t!(delegate_work_writes, count = work.writes),
        place = place
    );
    let seen = match session_writes {
        0 => seen,
        session => t!(delegate_work_and_session, work = seen, session = session),
    };
    (seen, format!(" It {did}."))
}

/// The most paths the planner's sentence about what a delegate wrote names, before it counts the
/// rest (GROUND-2).
const WRITTEN_NAMED: usize = 10;

/// What the driver recorded of the order and the places of a delegate's writes, for the planner
/// beside the count of [`work_sentences`] (GROUND-2): whether a program ran after its last write,
/// and the paths it wrote, up to [`WRITTEN_NAMED`], with how many more there were.
///
/// It says what ran and where a write landed, and nothing of whether a program passed. A delegate
/// that made no writes is told as having made none, and not as having run nothing after one. A
/// name is given only where the driver placed it from the name the delegate typed to a file tool,
/// and only where it is plain (`plain_name` in the delegate module); a write through a reference and a
/// name that is not plain are counted and not named. No command and no word of a report is in it
/// (GROUND-6).
pub(super) fn written_sentences(
    work: crate::outcome::Work,
    written: &crate::workspace::Candidates,
) -> String {
    let mut said = match (work.writes, work.ran_after_last_write) {
        (0, _) => " It made no writes, so no program could run after one.".to_string(),
        (_, true) => " A program ran after its last write.".to_string(),
        (_, false) => " No program ran after its last write.".to_string(),
    };
    if !written.named.is_empty() {
        let paths: Vec<(&str, String)> = written
            .named
            .iter()
            .map(|path| (path.as_str(), String::new()))
            .collect();
        said.push_str(&format!(
            " The driver recorded writes to {} (it names at most {WRITTEN_NAMED}).",
            crate::delegate::naming_up_to(&paths, WRITTEN_NAMED)
        ));
    } else if work.writes > 0 && written.referenced == 0 {
        said.push_str(" The driver recorded no write by a name the delegate typed.");
    }
    if written.referenced > 0 {
        said.push_str(&format!(
            " It also recorded {} through a reference, and does not name the file a reference \
             holds.",
            tools::tally(written.referenced, "write", "writes")
        ));
    }
    said
}

/// What a delegate's end says of its scratch directory, where the driver made one for it alone:
/// that it has been removed, so what the next step needs must be in the report text or in a file in
/// the project (DELEGATE-34). `None` where it had none, or kept the session's.
///
/// The first value is the person's, from the catalog (LOCALE-1), and the second the planner's, in
/// the source. Decided from a flag the driver set when it made the directory, and fixed words with
/// no path, so nothing a delegate or its report said is in it (GROUND-6).
pub(super) fn scratch_sentences(removed: bool) -> Option<(String, String)> {
    removed.then(|| {
        (
            t!(delegate_scratch_removed).to_string(),
            " Its scratch directory has been removed, so anything the next step needs must be in the report text or in a file in the project."
                .to_string(),
        )
    })
}

/// A length of time in whole minutes, rounded down: `under a minute`, `1 minute`, `7 minutes`.
///
/// Coarse on purpose. A delegate chooses how long it runs, so the figure the planner reads is the
/// least precise one that still serves an estimate (DELEGATE-9). The words are fixed source text,
/// never the catalog's, since a translation must not change what the model is told.
pub(super) fn whole_minutes(took: Duration) -> String {
    match took.as_secs() / 60 {
        0 => "under a minute".to_string(),
        minutes => tools::tally(
            usize::try_from(minutes).unwrap_or(usize::MAX),
            "minute",
            "minutes",
        ),
    }
}

/// What the planner is told of time beside a finished delegate: how long it ran, where the driver
/// holds that, and how long the turn has run since the prompt (DELEGATE-9).
///
/// Two durations the driver measured with its own monotonic clock, said in whole minutes in fixed
/// words. Nothing here reads a report, a path or a command, and nothing branches on either figure
/// (LABEL-5). A delegate whose thread was lost has no duration to say, and the turn's is still
/// said.
pub(super) fn time_sentences(delegate_took: Option<Duration>, turn_ran: Duration) -> String {
    let took = delegate_took.map_or_else(String::new, |took| {
        format!(" It ran for {}.", whole_minutes(took))
    });
    format!(
        "{took} The turn has run for {} since the prompt.",
        whole_minutes(turn_ran)
    )
}

/// What is said of a checkout nothing was done in that could not be removed: where it is and the
/// commit it holds, for the planner, and the fact alone, from the catalog, for the person.
fn stuck_checkout(id: &str, commit: &str, path: &std::path::Path) -> (String, String) {
    (
        format!(
            "Its checkout {id} of commit {commit} could not be removed and is at {}.",
            path.display()
        ),
        t!(delegate_checkout_stuck_mark).to_string(),
    )
}

/// The bounds a delegate's spec fixed, which how it ended is counted against.
#[derive(Clone, Copy)]
pub(super) struct Limit {
    /// The most rounds of tool calls its spec allows (TRACE-8).
    pub rounds: usize,
    /// The most tokens its spec allows (DELEGATE-29).
    pub budget: Option<u64>,
}

/// Whether a delegate that came back with a report had used the whole of a bound its spec fixed:
/// every round it was allowed, or the token budget it was given (DELEGATE-38).
///
/// Two comparisons of counts the driver holds, the same two the sentences that say a delegate
/// "may not be finished" make ([`answered_sentences`], [`budget_sentences`]). The report is not
/// read. A delegate that used its whole bound is not recorded `finished`, so a task that depends on
/// it does not start on work that may be half done.
pub(super) fn used_its_bound(ran: Option<(Duration, usize)>, limit: Limit, tokens: u64) -> bool {
    let rounds_used = ran.is_some_and(|(_, rounds)| rounds >= limit.rounds);
    let budget_spent = limit.budget.is_some_and(|budget| tokens >= budget);
    rounds_used || budget_spent
}

/// Whether a delegate that came back with a report had a goal the judge did not accept: one that
/// was set and did not end as met (DELEGATE-38, DELEGATE-70). That is a goal that ended any other
/// way, and one that was never judged, because the delegate was stopped or the run was replayed,
/// so `had_goal` is held apart from the outcome: no outcome is not no goal. Decided from the
/// outcome the driver reached, never from the report. Such a delegate is not recorded `finished`,
/// so a task that depends on it does not start on work the judge did not accept.
pub(super) fn goal_not_met(had_goal: bool, goal: Option<&crate::goal::DelegateGoalResult>) -> bool {
    had_goal && !goal.is_some_and(|result| matches!(result.outcome, crate::goal::GoalOutcome::Met))
}

/// A delegate taken back: how it ended, what it cost, and the checkout it leaves to account for.
///
/// What `collect_delegates` presents from, once the decisions, clock and record of the run are
/// already taken back. Nothing here is a report that has been presented.
pub(super) struct Joined {
    pub id: DelegateId,
    pub limit: Limit,
    pub stop: bravebot_core::cancel::DelegateStop,
    /// The run's result, or why none came back.
    pub delegated: Result<crate::delegate::Delegated, TurnError>,
    /// How long the run took and how many rounds it made, where it came back at all.
    pub ran: Option<(Duration, usize)>,
    /// What its own backend reported it spent on a failed run: the part that completed.
    pub partial: crate::outcome::Spent,
    pub finish: Finish,
    /// What its own backend reported it spent.
    pub tokens: u64,
    /// What it did, how many of its writes landed in the session's own directory, and whether it
    /// did it in a checkout of its own, where it came back at all.
    pub work: Option<(
        crate::outcome::Work,
        usize,
        bool,
        crate::workspace::Candidates,
    )>,
    /// Whether the driver made a scratch directory for this delegate alone, which went when it
    /// ended (DELEGATE-34). False where none came back.
    pub scratch_removed: bool,
    /// The reviewer of its work, run or not, where it had one (DELEGATE-77).
    pub review: Option<crate::delegate::Review>,
    /// Whether its definition declares a validation (DELEGATE-76).
    pub validated: bool,
    /// The checkout it worked in, and what retiring it did.
    pub retired: Option<(
        crate::workspace::Retired,
        std::sync::Arc<crate::workspace::CheckoutInfo>,
    )>,
}

/// Retire the checkout a delegate worked in, if it had one: record its removal, or which files of
/// one that stays differ from its commit (TRACE-14).
fn retire_checkout<S: Sink>(
    checkout: Option<&std::sync::Arc<crate::workspace::CheckoutInfo>>,
    policy: &mut Policy<'_, S>,
) -> Option<(
    crate::workspace::Retired,
    std::sync::Arc<crate::workspace::CheckoutInfo>,
)> {
    let retired =
        checkout.map(|checkout| (checkout.retire(&policy.file_authority()), checkout.clone()));
    match &retired {
        Some((crate::workspace::Retired::Removed, checkout)) => crate::workspace::record_checkout(
            policy.sink(),
            crate::workspace::Happened::Removed,
            checkout.path(),
        ),
        // To the trail and to nothing else: `Joined` carries no name from it, so neither the
        // planner's account of the delegate nor the person's note can hold one.
        Some((crate::workspace::Retired::Kept, checkout)) => {
            // Written whatever the status found, so nothing here turns on what the files hold.
            let changed = checkout.changed_since_commit(policy);
            policy
                .sink()
                .emit(bravebot_core::event::Event::ChangedPaths(changed));
        }
        Some((crate::workspace::Retired::Stuck, _)) | None => {}
    }
    retired
}

/// Join a delegate's thread and take back what it decided, how long it waited and how it ended.
///
/// Nothing here reads a report: the presentation of one stays with `collect_delegates`.
#[expect(
    clippy::too_many_arguments,
    reason = "the delegate, policy, reporter and the turn's wait, spend, notice and workspace tallies are separate state"
)]
#[expect(
    clippy::too_many_lines,
    reason = "one join, then each tally taken from it"
)]
pub(super) fn join_delegate<S: Sink, R: Reporter>(
    working: Working<'_>,
    policy: &mut Policy<'_, S>,
    reporter: &mut R,
    waits: &mut crate::timing::DelegateWait,
    spent: &mut crate::timing::Elapsed,
    notices: &mut Vec<String>,
    worked: &mut Worked,
    round: usize,
) -> Joined {
    let id = working.id;
    // A wake that took the turn here already named the delegate it waited on, and naming it again
    // would show a wait that is not happening.
    if !waits.wake_announced() {
        reporter.delegate_waiting(id);
    }
    // After the report above, not before it: what a delegate's requests are clipped to is the
    // wait itself, and a reporter that draws a screen or blocks on the lock another delegate
    // holds is the parent's own overhead. Starting the window first would charge whatever a
    // request happened to overlap of it as inference the parent never spent waiting.
    let joined_at = waits.join_window_start();
    #[cfg(test)]
    if let Some(started) = working.join_started {
        // A closed receiver means the test observer has already exited.
        let _ = started.send(());
    }
    let mut scratch_removed = false;
    let mut ran_on = None;
    let mut review = None;
    let (delegated, ran, partial, requests, blocked, work) = match working.handle.join() {
        Ok((ended, partial, requests, blocked)) => {
            ran_on = ended.ran_on;
            review = ended.reviewed;
            // Before anything else, and on both of the ways a run can end. A person who
            // vouched for the build inside this delegate is not asked again by a delegate
            // spawned after it, and one whose run failed had the same person answer the same
            // question (DELEGATE-11): taking the record back only from a delegate that
            // reported would leave the next run asking.
            policy.adopt_from_delegate(&working.seeded, &ended.vouched);
            // Also on both of the ways a run can end, and for a reason of the same shape:
            // the person whose formatter would not start is owed the sentence whether or not
            // the delegate that fired it went on to report.
            notices.extend(ended.notices);
            // On both of the ways a run can end too, since a stopped delegate leaves the files
            // it changed and has run what it ran. Only from one that shares this turn's
            // workspace, or from one in a checkout given its changes: a delegate in a checkout
            // of its own built the commit the checkout holds, which has none of this turn's
            // changes in it (TURN-4).
            match working.checkout.as_deref() {
                None => worked.adopt(round, &ended.worked),
                // A checkout given the working directory's changes was built and tested with
                // them, so a program run there counts as run against this turn's change, and
                // what it wrote there is not this turn's (CHECKOUT-23).
                Some(checkout)
                    if checkout
                        .carried()
                        .is_some_and(|carried| carried.changed_anything()) =>
                {
                    worked.adopt_run(&ended.worked)
                }
                Some(_) => {}
            }
            let ran = Some((ended.took, ended.rounds));
            // Set by the driver where it made the directory (DELEGATE-34).
            scratch_removed = ended.worked.own_scratch;
            let work = Some((
                ended.worked.work,
                ended.worked.session_writes,
                working.checkout.is_some(),
                ended.worked.written.clone(),
            ));
            (ended.delegated, ran, partial, requests, blocked, work)
        }
        // A thread that panicked is a delegate that stopped, which is all anybody can be
        // told about it: what it was doing died with it, and the turn is still running.
        // Nothing came back, not even a record, so there is no adoption either: "nothing
        // moved" and "nothing is known" are different things, and the trail should not
        // record the second as the first.
        Err(_) => {
            // Its reviewer was approved and counted, so the trail still accounts for it.
            if let Some((reviewer, _)) = working.reviewer {
                policy.record_reviewer_lost(reviewer);
            }
            (
                Err(TurnError::Precommit(
                    "the delegate stopped without finishing".to_string(),
                )),
                None,
                Default::default(),
                Vec::new(),
                Vec::new(),
                None,
            )
        }
    };

    // The spans reach this turn's parent too, if it is a delegate itself, which is joined over a
    // window that holds this one. Still named by the tool each was blocked inside.
    policy
        .file_authority()
        .record_waits(blocked.iter().copied());
    let added = waits.collected(
        crate::timing::Interval::since(joined_at),
        requests,
        &blocked,
    );
    spent.inference += added.inference;
    spent.file_wait += added.file_wait;
    spent.file_wait_by_tool.add(added.by_tool);

    let finish = finish_of(&delegated, ran);
    // What its own backend reported it spent, which on a failed run is the part that completed.
    let tokens = match &delegated {
        Ok(delegated) => delegated.budgeted_tokens,
        Err(_) => partial.budgeted_tokens,
    };
    policy.record_delegate_end_within(
        id,
        working.rounds,
        working.budget.map(|budget| (budget, tokens)),
        finish,
        ran_on.as_ref(),
    );
    // How its goal ended is recorded beside the end: the kind and the count, never the judge's
    // reason (TRACE-8).
    if let Ok(delegated) = &delegated
        && let Some(result) = &delegated.goal
    {
        policy.record_delegate_goal(id, result.outcome.kind(), result.rounds);
    }

    // Before the checkout the two shared is retired, for the reason the delegate's own decisions
    // are taken back first.
    if let Some(review) = review.as_mut() {
        super::delegate_validation::take_back_review(
            review,
            working.checkout.as_deref(),
            policy,
            notices,
            worked,
        );
    }

    // After the decisions it made are taken back, so a rule that distrusts a path survives the
    // withdrawal of the rest (CHECKOUT-12).
    let retired = retire_checkout(working.checkout.as_ref(), policy);

    Joined {
        validated: working.validated,
        id,
        limit: Limit {
            rounds: working.rounds,
            budget: working.budget,
        },
        stop: working.stop,
        delegated,
        ran,
        partial,
        finish,
        tokens,
        work,
        scratch_removed,
        review,
        retired,
    }
}

#[cfg(test)]
mod tests {
    use super::{
        StoppedBy, apply_checkout_clause, goal_sentences, scratch_sentences, stuck_checkout,
        time_sentences, unfinished_account, whole_minutes, work_sentences,
    };
    use crate::goal::{DelegateGoalResult, GoalOutcome};
    use crate::tools::{Beside, Named};
    use bravebot_core::delegate::{DelegateId, Finish};
    use std::path::Path;
    use std::time::Duration;

    /// DELEGATE-70 (R18-R22, R29-R32). Each of the six ways a delegate's goal ends is its own
    /// sentence for the planner, with the count of sent-back rounds where there is one, and the
    /// person's clause reads from the catalog and never holds the judge's words.
    ///
    /// Rejects: one sentence for every outcome, a met goal told as not met (or the reverse), the
    /// round count left out or in the wrong plural, the person's clause carrying the judge's reason
    /// (the reason is model text and the person's note is built from the catalog alone), a reason
    /// left out of the planner's sentence, and one printed unlabelled as the driver's own words.
    #[test]
    fn each_way_a_goal_ends_is_its_own_sentence_with_its_count() {
        let said = |outcome, rounds| goal_sentences(&DelegateGoalResult { outcome, rounds });

        let (note, told) = said(GoalOutcome::Met, 2);
        assert_eq!(note, "its goal was met after being sent back 2 times");
        assert_eq!(told, " Its goal was met, after 2 rounds sent back.");
        assert_eq!(
            said(GoalOutcome::Met, 0).0,
            "its goal was met without being sent back"
        );
        assert_eq!(
            said(GoalOutcome::Met, 1).0,
            "its goal was met after being sent back 1 time"
        );

        let (note, told) = said(GoalOutcome::Never, 1);
        assert_eq!(note, "its goal can never be met");
        assert!(told.starts_with(" Its goal can never be met"), "{told}");

        let (note, told) = said(
            GoalOutcome::GaveUp {
                reason: "no test run shows a pass".to_string(),
            },
            5,
        );
        assert_eq!(note, "it gave up on its goal after being sent back 5 times");
        assert!(!note.contains("no test run"), "the person's note: {note}");
        assert!(
            told.starts_with(" It gave up on its goal after 5 rounds sent back."),
            "{told}"
        );
        assert!(
            told.contains("a model's text from the delegate's side")
                && told.ends_with("was: \"no test run shows a pass\"."),
            "{told}"
        );

        let (note, told) = said(GoalOutcome::BudgetSpent, 3);
        assert_eq!(note, "it spent its token budget before its goal was met");
        assert!(
            told.starts_with(" It spent its token budget before its goal was met"),
            "{told}"
        );
    }

    /// DELEGATE-70. A delegate that gave up because the judge said not met and gave no reason is
    /// told without an empty quotation, and the sentences say the judge gave none and do not say it
    /// could not be reached.
    ///
    /// Rejects: a sentence that ends `was: "".`, one that is the same as the reasoned sentence, and
    /// one that says a judge that answered could not be reached or read.
    #[test]
    fn a_goal_given_up_with_no_reason_is_not_told_with_an_empty_one() {
        for reason in ["", "  "] {
            let (note, told) = goal_sentences(&DelegateGoalResult {
                outcome: GoalOutcome::GaveUp {
                    reason: reason.to_string(),
                },
                rounds: 0,
            });
            assert_eq!(
                note,
                "it gave up on its goal after being sent back 0 times, as the judge gave no reason"
            );
            assert!(!told.contains("\"\""), "{told}");
            assert!(!told.contains("was:"), "{told}");
            assert!(!told.contains("could not be reached"), "{told}");
            assert!(told.contains("gave no reason"), "{told}");
        }
    }

    /// DELEGATE-70. A judge that could not be reached, read or trusted, with no reason given
    /// before, is its own sentence, and its kind on the trail is gave up.
    ///
    /// Rejects: the sentence of a judge that answered with no reason, and a kind of its own on the
    /// trail.
    #[test]
    fn a_judge_that_could_not_be_reached_or_read_is_told_as_such() {
        let (note, told) = goal_sentences(&DelegateGoalResult {
            outcome: GoalOutcome::JudgeUnavailable,
            rounds: 1,
        });
        assert_eq!(
            note,
            "it gave up on its goal after being sent back 1 time, as the judge could not be \
             reached or read"
        );
        assert!(told.contains("could not be reached or read"), "{told}");
        assert!(!told.contains("\"\"") && !told.contains("was:"), "{told}");
        assert_eq!(
            GoalOutcome::JudgeUnavailable.kind(),
            bravebot_core::delegate::GoalEnded::GaveUp
        );
    }

    /// TRACE-2, TRACE-8 (R37). What the trail is given of a goal's ending is the fixed kind alone:
    /// two endings that differ only in the judge's words are the same kind.
    ///
    /// Rejects: a kind that holds the reason, which would put model text in the audit trail.
    #[test]
    fn the_kind_the_trail_records_holds_none_of_the_judges_words() {
        let gave_up = |reason: &str| GoalOutcome::GaveUp {
            reason: reason.to_string(),
        };
        assert_eq!(gave_up("one thing").kind(), gave_up("another").kind());
        assert_eq!(
            gave_up("").kind(),
            bravebot_core::delegate::GoalEnded::GaveUp
        );
        assert_eq!(
            GoalOutcome::Met.kind(),
            bravebot_core::delegate::GoalEnded::Met
        );
        assert_eq!(
            GoalOutcome::Never.kind(),
            bravebot_core::delegate::GoalEnded::Never
        );
        assert_eq!(
            GoalOutcome::BudgetSpent.kind(),
            bravebot_core::delegate::GoalEnded::BudgetSpent
        );
    }

    /// TOOL-6. A kept checkout's note names `apply_checkout` only where the collecting turn's own
    /// list holds it, since a delegate cannot call the tool and a sentence may not name a
    /// tool the turn reading it does not have. Where the list lacks it, the clause says only
    /// where the files are, which is still true and still useful without naming a tool to fetch
    /// them with.
    #[test]
    fn the_apply_checkout_clause_names_the_tool_only_where_the_list_holds_it() {
        let path = Path::new("/tmp/checkout-c3");
        let holding = Beside::every();
        let named = apply_checkout_clause(holding, "c3", path);
        assert!(
            named.contains("apply_checkout with checkout \"c3\" brings the files it names back"),
            "{named}"
        );

        let without = holding.without(Named::ApplyCheckout);
        let unnamed = apply_checkout_clause(without, "c3", path);
        assert!(
            !unnamed.contains("apply_checkout"),
            "named a tool the list does not hold: {unnamed}"
        );
        assert!(
            unnamed.contains("/tmp/checkout-c3") && unnamed.contains("another way"),
            "{unnamed}"
        );

        // TOOL-8: held back for `load_tool`, the clause names the load step and then the tool.
        let loadable = without.with_loadable(&["apply_checkout".to_string()]);
        let through_the_loader = apply_checkout_clause(loadable, "c3", path);
        assert!(
            through_the_loader.contains("Call load_tool with the name apply_checkout")
                && through_the_loader.contains("apply_checkout with checkout \"c3\""),
            "a held-back apply_checkout was not named through load_tool: {through_the_loader}"
        );
        // A list holding the tool is not told to load it.
        assert_eq!(
            apply_checkout_clause(
                holding.with_loadable(&["apply_checkout".to_string()]),
                "c3",
                path
            ),
            named
        );
    }

    /// DELEGATE-9. A duration is said in whole minutes rounded down, `under a minute` below the
    /// first, and `1 minute` in the singular.
    ///
    /// The faults this rejects: rounding up (59 seconds read as 1 minute), `0 minutes` for a short
    /// run, `1 minutes`, the figure kept in seconds or in fractions of a minute, and a minute
    /// boundary read one second early.
    #[test]
    fn a_duration_is_said_in_whole_minutes_rounded_down() {
        for (seconds, said) in [
            (0, "under a minute"),
            (59, "under a minute"),
            (60, "1 minute"),
            (119, "1 minute"),
            (120, "2 minutes"),
            (7 * 60 + 41, "7 minutes"),
            (125 * 60, "125 minutes"),
        ] {
            assert_eq!(
                whole_minutes(Duration::from_secs(seconds)),
                said,
                "{seconds} seconds"
            );
        }
        // Milliseconds below a whole second never round a minute up.
        assert_eq!(
            whole_minutes(Duration::from_millis(59_999)),
            "under a minute"
        );
    }

    /// DELEGATE-9. The sentences beside a finished delegate hold its own minutes where its run came
    /// back, and the turn's minutes whatever happened to the delegate, in fixed words with no other
    /// text.
    ///
    /// The faults this rejects: the turn's minutes left out, the delegate's minutes said for a
    /// delegate whose thread was lost and has no duration (it would read as `under a minute`), the
    /// two figures swapped, and a sentence that holds more than the two figures.
    #[test]
    fn the_time_sentences_hold_the_delegates_minutes_only_where_it_has_a_duration() {
        assert_eq!(
            time_sentences(
                Some(Duration::from_secs(3 * 60 + 5)),
                Duration::from_secs(9 * 60)
            ),
            " It ran for 3 minutes. The turn has run for 9 minutes since the prompt."
        );
        assert_eq!(
            time_sentences(Some(Duration::from_secs(10)), Duration::from_secs(61)),
            " It ran for under a minute. The turn has run for 1 minute since the prompt."
        );
        assert_eq!(
            time_sentences(None, Duration::from_secs(4 * 60)),
            " The turn has run for 4 minutes since the prompt."
        );
    }

    /// TRACE-8. The person's note names the cause of each ending that handed nothing back: the
    /// fixed name of a failure, a stop, and a loss. A stop must not read as a failure, nor a loss as
    /// one the delegate stopped for, since each calls for a different response.
    #[test]
    fn the_note_for_a_delegate_that_did_not_answer_names_why_it_ended() {
        let took = Duration::from_secs(3);
        let spent = |bound| Some((took, bound));
        let note = |finish: Finish, ran, bound| {
            unfinished_account(&finish, ran, bound, DelegateId::nth(2), StoppedBy::Turn).0
        };
        assert_eq!(
            note(
                Finish::Failed {
                    took,
                    rounds: 4,
                    why: "unavailable",
                    cause: None,
                },
                spent(4),
                9
            ),
            "the delegate could not finish (unavailable)"
        );
        assert_eq!(
            note(Finish::Stopped { took, rounds: 4 }, spent(4), 9),
            "the delegate was stopped"
        );
        assert_eq!(note(Finish::Lost, None, 9), "the delegate could not finish");
        // A failure at the limit says so as well, after the cause rather than instead of it.
        assert_eq!(
            note(
                Finish::Failed {
                    took,
                    rounds: 9,
                    why: "transport",
                    cause: None,
                },
                spent(9),
                9
            ),
            "the delegate could not finish (transport), having spent its limit of 9 rounds"
        );
    }

    /// BACKEND-37, DELEGATE-26. A delegate that ended rate-limited, unavailable, transport or
    /// incomplete is told to the planner with the category and that starting it again on the same
    /// task meets the same ending, and every other ending is told as before, so the planner is
    /// given a category only for the four where a repeat cannot pass. The sentence composes with
    /// the bound sentence and carries nothing else, and the transport and incomplete ones say
    /// that the task should be split and never that a refusal may be the cause.
    #[test]
    fn the_planner_is_told_the_category_only_where_a_repeat_ends_the_same_way() {
        let took = Duration::from_secs(3);
        let body = |why: &'static str, rounds, bound| {
            unfinished_account(
                &Finish::Failed {
                    took,
                    rounds,
                    why,
                    cause: None,
                },
                Some((took, rounds)),
                bound,
                DelegateId::nth(1),
                super::StoppedBy::Turn,
            )
            .1
        };
        let head = format!(
            "{} The delegate d1 did not finish.",
            super::TOOL_BUDGET_SPENT
        );
        assert_eq!(
            body("rate-limited", 2, 9),
            format!(
                "{head} It ended because the service asked for fewer requests (rate-limited), \
                 so starting the same delegate again meets the same limit."
            )
        );
        assert_eq!(
            body("unavailable", 2, 9),
            format!(
                "{head} It ended because the service could not answer (unavailable), so \
                 starting the same delegate again meets the same limit."
            )
        );
        // With the bound spent as well, both sentences are said, cause first.
        assert_eq!(
            body("rate-limited", 9, 9),
            format!(
                "{head} It ended because the service asked for fewer requests (rate-limited), \
                 so starting the same delegate again meets the same limit. It had spent its \
                 limit of 9 rounds, so the same task will not get further."
            )
        );
        assert_eq!(
            body("unavailable", 9, 9),
            format!(
                "{head} It ended because the service could not answer (unavailable), so \
                 starting the same delegate again meets the same limit. It had spent its \
                 limit of 9 rounds, so the same task will not get further."
            )
        );
        // A silence and a reply that stopped are each told with the task to be split, and the
        // sentence is the driver's: it holds no word of the failure and does not say a refusal
        // may be the cause.
        let transport = format!(
            "{head} It ended because a request to the service did not get through or went quiet \
             (transport), and the service sent no refusal. Starting the same delegate again on \
             the same task may meet the same silence. Split the task so that each delegate \
             makes smaller replies or writes."
        );
        let incomplete = format!(
            "{head} It ended because the service's reply stopped before it was finished \
             (incomplete), and the service sent no refusal. Starting the same delegate again \
             on the same task may stop the same way. Split the task so that each delegate \
             makes smaller replies or writes."
        );
        assert_eq!(body("transport", 2, 9), transport);
        assert_eq!(body("incomplete", 2, 9), incomplete);
        let spent = " It had spent its limit of 9 rounds, so the same task will not get further.";
        assert_eq!(body("transport", 9, 9), format!("{transport}{spent}"));
        assert_eq!(body("incomplete", 9, 9), format!("{incomplete}{spent}"));
        // Chosen from the closed name alone: a name that only contains one is not taken for it.
        for why in ["transport-timeout", "Transport", "incomplete "] {
            assert_eq!(body(why, 2, 9), head, "{why} was taken for a category");
        }
        for told in [&transport, &incomplete] {
            assert!(
                told.contains("the service sent no refusal"),
                "the sentence leaves a refusal open as the cause: {told}"
            );
        }
        // Every other category is told as it was.
        for why in [
            "refused",
            "unauthorized",
            "billing",
            "undecodable",
            "unrecognised",
            "too-long",
            "unconfigured",
            "blocked",
            "workspace",
            "internal",
            "timeout",
        ] {
            assert_eq!(body(why, 2, 9), head, "{why} was named to the planner");
        }
    }

    /// DELEGATE-9, DELEGATE-25, DELEGATE-26. A delegate that was stopped is told to the planner with
    /// which stop it was: the person's stop of that delegate, or a stop of the turn, which is not
    /// said to be the person's. One whose thread was lost is told that the driver lost it. One the
    /// person stopped whose last request then failed is told of the person's stop and of the
    /// failure. Each is one fixed sentence after the head, composes with the bound sentence, and
    /// none says a repeat will or will not get further.
    ///
    /// The faults this rejects: a stop told as only that the delegate did not finish, every stop
    /// told with one sentence (the two would be equal), the turn's stop said to be the person's,
    /// the person's own stop dropped where the run's error was a cancel or a failure, a failure
    /// told as a stop where the person did not stop it, a lost thread told as a stop, and a stop
    /// sentence that says the same task will not get further.
    #[test]
    fn the_planner_is_told_which_stop_ended_a_delegate_or_that_its_thread_was_lost() {
        let took = Duration::from_secs(3);
        let head = format!(
            "{} The delegate d1 did not finish.",
            super::TOOL_BUDGET_SPENT
        );
        let stopped = |by, rounds| {
            unfinished_account(
                &Finish::Stopped { took, rounds },
                Some((took, rounds)),
                9,
                DelegateId::nth(1),
                by,
            )
            .1
        };
        assert_eq!(
            stopped(StoppedBy::Person, 2),
            format!("{head} The person stopped it before it reported.")
        );
        assert_eq!(
            stopped(StoppedBy::Planner, 2),
            format!("{head} The planner stopped it before it reported.")
        );
        assert_eq!(
            stopped(StoppedBy::Turn, 2),
            format!(
                "{head} The turn was stopped before it reported, which stops every delegate in it."
            )
        );
        // A stop at the bound says both, the stop first.
        assert_eq!(
            stopped(StoppedBy::Turn, 9),
            format!(
                "{head} The turn was stopped before it reported, which stops every delegate in \
                 it. It had spent its limit of 9 rounds, so the same task will not get further."
            )
        );
        for by in [StoppedBy::Person, StoppedBy::Planner, StoppedBy::Turn] {
            let told = stopped(by, 2);
            assert!(!told.contains("will not get further"), "{told}");
            assert!(!told.contains("The person stopped the turn"), "{told}");
        }
        // A lost thread is told the same whatever stop flags are passed, since it is not a stop.
        for by in [StoppedBy::Person, StoppedBy::Planner, StoppedBy::Turn] {
            assert_eq!(
                unfinished_account(&Finish::Lost, None, 9, DelegateId::nth(1), by).1,
                format!(
                    "{head} The driver lost its thread and has no record of how it ended or what \
                     it did."
                )
            );
        }
        // A failure after the person stopped the delegate is told as both: the person's stop,
        // then the failure's own sentence, then the bound. Without the person's stop it is the
        // failure's alone.
        let failed = |why, rounds, by| {
            unfinished_account(
                &Finish::Failed {
                    took,
                    rounds,
                    why,
                    cause: None,
                },
                Some((took, rounds)),
                9,
                DelegateId::nth(1),
                by,
            )
            .1
        };
        let person = " The person stopped it before it reported.";
        let limited = " It ended because the service asked for fewer requests (rate-limited), so \
                       starting the same delegate again meets the same limit.";
        assert_eq!(
            failed("refused", 2, StoppedBy::Person),
            format!("{head}{person}")
        );
        assert_eq!(
            failed("rate-limited", 2, StoppedBy::Planner),
            format!("{head} The planner stopped it before it reported.{limited}")
        );
        assert_eq!(failed("refused", 2, StoppedBy::Turn), head);
        assert_eq!(
            failed("rate-limited", 2, StoppedBy::Person),
            format!("{head}{person}{limited}")
        );
        assert_eq!(
            failed("rate-limited", 2, StoppedBy::Turn),
            format!("{head}{limited}")
        );
        assert_eq!(
            failed("rate-limited", 9, StoppedBy::Person),
            format!(
                "{head}{person}{limited} It had spent its limit of 9 rounds, so the same task \
                 will not get further."
            )
        );
    }

    /// DELEGATE-25. Which stop it was is read from the flag of the delegate's own stop: the
    /// person's stop of that delegate where it was honoured and the turn's stop where not.
    ///
    /// The faults this rejects: the flag ignored, and the flag read inverted.
    #[test]
    fn which_stop_it_was_follows_the_delegate_s_own_stop() {
        assert_eq!(StoppedBy::of(false, false), StoppedBy::Turn);
        assert_eq!(StoppedBy::of(false, true), StoppedBy::Turn);
        assert_eq!(StoppedBy::of(true, false), StoppedBy::Person);
        assert_eq!(StoppedBy::of(true, true), StoppedBy::Planner);
    }

    /// BACKEND-37, DELEGATE-26. A delegate whose request failed in transport is told to the planner
    /// by which part of the request ended: a connection that could not be made is not told to split
    /// the task, since smaller replies do not help it, and a reply that did not begin or went quiet
    /// is. An incomplete reply that went quiet past the gap says so. The person's note names the
    /// part beside the category. Each sentence is the driver's and none holds anything the service
    /// sent.
    ///
    /// The faults this rejects: one sentence for every transport failure, the connection told to
    /// split the task, the cause dropped from the person's note, and a cause name that is not one of
    /// the three taken for one.
    #[test]
    fn the_planner_is_told_which_part_of_a_request_a_delegate_s_transport_failure_ended() {
        let took = Duration::from_secs(3);
        let account = |why: &'static str, cause: Option<&'static str>| {
            unfinished_account(
                &Finish::Failed {
                    took,
                    rounds: 2,
                    why,
                    cause,
                },
                Some((took, 2)),
                9,
                DelegateId::nth(1),
                super::StoppedBy::Turn,
            )
        };
        let head = format!(
            "{} The delegate d1 did not finish.",
            super::TOOL_BUDGET_SPENT
        );

        let (note, body) = account("transport", Some("connection"));
        assert_eq!(
            body,
            format!(
                "{head} It ended because the connection to the service could not be made or \
                 failed (transport), and the service sent no refusal. Starting the same delegate \
                 again may meet the same failed connection."
            )
        );
        assert!(!body.contains("Split the task"), "{body}");
        assert_eq!(
            note,
            "the delegate could not finish (transport: the connection failed)"
        );

        let (note, body) = account("transport", Some("idle-gap"));
        assert_eq!(
            body,
            format!(
                "{head} It ended because the service's reply went quiet for longer than the gap \
                 allowed (transport), and the service sent no refusal. Starting the same delegate \
                 again on the same task may meet the same silence. Split the task so that each \
                 delegate makes smaller replies or writes."
            )
        );
        assert_eq!(
            note,
            "the delegate could not finish (transport: the reply went quiet)"
        );

        let (note, body) = account("transport", Some("begin"));
        assert!(
            body.contains("reply did not begin within the time it was given (transport)"),
            "{body}"
        );
        assert!(body.contains("Split the task"), "{body}");
        assert_eq!(
            note,
            "the delegate could not finish (transport: the reply did not begin)"
        );

        let (note, body) = account("incomplete", Some("idle-gap"));
        assert!(
            body.contains(
                "reply began and then went quiet for longer than the gap allowed (incomplete)"
            ),
            "{body}"
        );
        assert_eq!(
            note,
            "the delegate could not finish (incomplete: the reply went quiet)"
        );

        // A cause name outside the three is no cause, and the sentence is the category's alone.
        let (note, body) = account("transport", Some("idle"));
        assert_eq!(body, account("transport", None).1);
        assert_eq!(note, "the delegate could not finish (transport)");
    }

    /// TRACE-8, DELEGATE-26. How a delegate's run ended carries which part of the request a
    /// transport failure ended, as the fixed name of the cause the network layer chose, and no cause
    /// for a failure that has none.
    ///
    /// The fault this rejects: the cause dropped between the turn's error and the record of how
    /// the delegate ended, which leaves the planner's sentence the category's alone.
    #[test]
    fn how_a_delegate_ended_carries_the_cause_of_a_transport_failure() {
        use crate::backend::BackendError;
        use bravebot_aichat::ChatError;
        let took = Duration::from_secs(1);
        let failed = |cause| {
            let error = super::TurnError::Chat(BackendError::from(ChatError::Egress(
                bravebot_net::EgressError::Transport {
                    url: "https://example.invalid".to_string(),
                    detail: "PRIVATE-DETAIL".to_string(),
                    transient: true,
                    cause: Some(cause),
                },
            )));
            super::finish_of::<()>(&Err(error), Some((took, 2)))
        };
        for (cause, name) in [
            (bravebot_net::TransportCause::Connection, "connection"),
            (bravebot_net::TransportCause::Begin, "begin"),
            (bravebot_net::TransportCause::IdleGap, "idle-gap"),
        ] {
            assert_eq!(
                failed(cause),
                Finish::Failed {
                    took,
                    rounds: 2,
                    why: "transport",
                    cause: Some(name),
                }
            );
        }
        let refused = super::TurnError::Chat(BackendError::from(ChatError::NoContent));
        assert_eq!(
            super::finish_of::<()>(&Err(refused), Some((took, 2))),
            Finish::Failed {
                took,
                rounds: 2,
                why: "undecodable",
                cause: None,
            }
        );
    }

    /// Runs the calling test again in a process that chose French before it asked for anything, and
    /// returns false in the process that called it, once that run has passed. The catalog is chosen
    /// once per process (LOCALE-7), so a test that reads a catalog other than the reference needs a
    /// process of its own. A run that executed no test fails, so a filter that matches nothing is
    /// not a pass.
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn in_french(test: &str) -> bool {
        const CHILD: &str = "FRENCH_CHILD_OF_THE_DELEGATE_NOTE";
        if std::env::var_os(CHILD).is_none() {
            let name = module_path!()
                .split_once("::")
                .map_or("", |(_, path)| path)
                .to_string()
                + "::"
                + test;
            // nosemgrep: rust.lang.security.current-exe.current-exe
            let child = std::process::Command::new(std::env::current_exe().expect("a test binary"))
                .args(["--exact", &name, "--test-threads=1", "--nocapture"])
                .env(CHILD, "1")
                .output()
                .expect("the test binary starts");
            let report = String::from_utf8_lossy(&child.stdout).into_owned()
                + &String::from_utf8_lossy(&child.stderr);
            assert!(
                report.contains("1 passed"),
                "the child ran nothing: {report}"
            );
            assert!(child.status.success(), "{report}");
            return false;
        }
        bravebot_i18n::init(bravebot_i18n::resolve("fr"));
        assert_eq!(
            bravebot_i18n::locale().tag(),
            "fr",
            "the child chose no catalog"
        );
        true
    }

    /// LOCALE-1, LOCALE-5, LOCALE-7. The person's note for a delegate that did not finish is read
    /// from the chosen catalog, and the planner's message beside it is the same in every language.
    ///
    /// The faults this rejects: the note kept as a source literal (it would read as English), the
    /// category or the cause phrase dropped or left in English, the round count left out or formed
    /// by English's plural (French counts 0 as singular, so `0 tour` is the form and `0 tours` the
    /// fault; `1 tours` and `9 tour` likewise), the limit clause missing from an ending that has a
    /// cause, one that was stopped, or one that left no record, and the planner's message taken
    /// from the catalog.
    #[test]
    #[expect(clippy::too_many_lines, reason = "a test of one clause with its setup")]
    fn the_note_for_a_delegate_that_did_not_finish_is_said_in_the_chosen_catalog() {
        let took = Duration::from_secs(3);
        let failed = |why: &'static str, cause: Option<&'static str>, rounds| Finish::Failed {
            took,
            rounds,
            why,
            cause,
        };
        let note = |finish: Finish, ran, bound| {
            unfinished_account(&finish, ran, bound, DelegateId::nth(1), StoppedBy::Turn)
        };
        let planner_in_english = [
            note(failed("unavailable", None, 9), Some((took, 9)), 9).1,
            note(Finish::Lost, None, 9).1,
            note(
                failed("transport", Some("connection"), 2),
                Some((took, 2)),
                2,
            )
            .1,
            note(Finish::Stopped { took, rounds: 1 }, Some((took, 1)), 1).1,
        ];
        if !in_french("the_note_for_a_delegate_that_did_not_finish_is_said_in_the_chosen_catalog") {
            return;
        }

        assert_eq!(
            note(
                failed("transport", Some("connection"), 2),
                Some((took, 2)),
                9
            )
            .0,
            "le delegue n'a pas pu terminer (transport : la connexion a echoue)"
        );
        assert_eq!(
            note(failed("transport", Some("begin"), 2), Some((took, 2)), 9).0,
            "le delegue n'a pas pu terminer (transport : la reponse n'a pas commence)"
        );
        assert_eq!(
            note(
                failed("incomplete", Some("idle-gap"), 2),
                Some((took, 2)),
                9
            )
            .0,
            "le delegue n'a pas pu terminer (incomplete : la reponse s'est tue)"
        );
        assert_eq!(
            note(failed("unavailable", None, 4), Some((took, 4)), 9).0,
            "le delegue n'a pas pu terminer (unavailable)"
        );
        assert_eq!(
            note(Finish::Stopped { took, rounds: 4 }, Some((took, 4)), 9).0,
            "le delegue a ete arrete"
        );
        assert_eq!(
            note(Finish::Lost, None, 9).0,
            "le delegue n'a pas pu terminer"
        );
        // The limit is counted by the catalog's own plural: a singular and a plural, and French
        // counts none as singular where English does not.
        assert_eq!(
            note(failed("unavailable", None, 9), Some((took, 9)), 9).0,
            "le delegue n'a pas pu terminer (unavailable), apres avoir atteint sa limite de 9 tours"
        );
        assert_eq!(
            note(failed("unavailable", None, 1), Some((took, 1)), 1).0,
            "le delegue n'a pas pu terminer (unavailable), apres avoir atteint sa limite de 1 tour"
        );
        assert_eq!(
            note(failed("unavailable", None, 0), Some((took, 0)), 0).0,
            "le delegue n'a pas pu terminer (unavailable), apres avoir atteint sa limite de 0 tour"
        );
        // The limit follows every kind of ending, each of which builds its own sentence first.
        assert_eq!(
            note(
                failed("transport", Some("connection"), 2),
                Some((took, 2)),
                2
            )
            .0,
            "le delegue n'a pas pu terminer (transport : la connexion a echoue), apres avoir \
             atteint sa limite de 2 tours"
        );
        assert_eq!(
            note(Finish::Stopped { took, rounds: 1 }, Some((took, 1)), 1).0,
            "le delegue a ete arrete, apres avoir atteint sa limite de 1 tour"
        );
        assert_eq!(
            note(Finish::Lost, Some((took, 0)), 0).0,
            "le delegue n'a pas pu terminer, apres avoir atteint sa limite de 0 tour"
        );

        // A refused answer's note is the catalog's sentence, and the planner reads the driver's
        // fixed sentence for it in every language (DELEGATE-65).
        let refused = note(failed(super::ANSWER_REFUSED, None, 1), Some((took, 1)), 1);
        assert_eq!(
            refused.0,
            "la reponse du delegue ne correspond pas a la forme que declare sa definition, donc \
             rien n'en est montre"
        );
        assert!(
            refused.1.contains(crate::turn::ANSWER_REFUSED_SENTENCE),
            "{}",
            refused.1
        );

        // What the planner reads is the same in French as in the reference.
        assert_eq!(
            note(failed("unavailable", None, 9), Some((took, 9)), 9).1,
            planner_in_english[0]
        );
        assert_eq!(note(Finish::Lost, None, 9).1, planner_in_english[1]);
        assert_eq!(
            note(
                failed("transport", Some("connection"), 2),
                Some((took, 2)),
                2
            )
            .1,
            planner_in_english[2]
        );
        assert_eq!(
            note(Finish::Stopped { took, rounds: 1 }, Some((took, 1)), 1).1,
            planner_in_english[3]
        );
    }

    /// LOCALE-1, LOCALE-5. The rest of the note a person reads under a delegate that ended, for one
    /// that answered and one that did not, is read from the chosen catalog, and the sentences the
    /// planner reads beside them are the same in every language.
    ///
    /// The faults this rejects: a sentence kept as a source literal (it reads as English under
    /// French), a count formed by English's plural (`0 commandes`, `0 tours` and `0 ecritures` where
    /// French counts none as singular, and `1 tours` or `2 tour` for the others), the words that
    /// mark a lower bound or the session directory left in English, a joiner left as English
    /// punctuation (French spaces a semicolon), and a planner sentence taken from the catalog.
    #[test]
    #[expect(clippy::too_many_lines, reason = "a test of one clause with its setup")]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn the_rest_of_a_delegate_s_note_is_said_in_the_chosen_catalog() {
        use super::{
            answered_sentences, budget_sentences, joined_by_comma, joined_by_semicolon, kept_mark,
        };
        use crate::git::checkout::Size;
        let id = DelegateId::nth(2);
        let work = |commands, writes| crate::outcome::Work {
            writes,
            commands,
            ran_after_last_write: false,
            last_command_failed: false,
            last_command_not_ended: false,
        };
        let english = (
            answered_sentences("review", id, 3, 3, false, false),
            answered_sentences("review", id, 3, 3, true, false),
            budget_sentences(Some(1000), 1000, true),
            budget_sentences(Some(1000), 1000, false),
            work_sentences(work(2, 3), 1, false),
            stuck_checkout("c4", "0123", Path::new("/state/c4")),
            scratch_sentences(true),
        );
        if !in_french("the_rest_of_a_delegate_s_note_is_said_in_the_chosen_catalog") {
            return;
        }

        // A delegate that answered. French counts none as singular, so 0 and 1 are `tour`.
        let said = |rounds, bound, stopped| {
            answered_sentences("review", id, rounds, bound, stopped, false)
        };
        assert_eq!(
            said(0, 3, false).0,
            "un delegue review a repondu apres 0 tour"
        );
        assert_eq!(
            said(1, 3, false).0,
            "un delegue review a repondu apres 1 tour"
        );
        assert_eq!(
            said(2, 3, false).0,
            "un delegue review a repondu apres 2 tours"
        );
        assert_eq!(
            said(3, 3, false).0,
            "un delegue review a atteint sa limite de 3 tours et a repondu avec ce qu'il avait, \
             il n'a donc peut-etre pas termine"
        );
        assert_eq!(
            said(1, 1, false).0,
            "un delegue review a atteint sa limite de 1 tour et a repondu avec ce qu'il avait, \
             il n'a donc peut-etre pas termine"
        );
        assert_eq!(
            said(0, 0, false).0,
            "un delegue review a atteint sa limite de 0 tour et a repondu avec ce qu'il avait, \
             il n'a donc peut-etre pas termine"
        );
        assert_eq!(
            said(0, 3, true).0,
            "vous avez arrete un delegue review apres 0 tour et il a repondu avec ce qu'il avait"
        );
        assert_eq!(
            said(1, 3, true).0,
            "vous avez arrete un delegue review apres 1 tour et il a repondu avec ce qu'il avait"
        );
        assert_eq!(
            said(3, 3, true).0,
            "vous avez arrete un delegue review apres 3 tours et il a repondu avec ce qu'il avait"
        );
        assert_eq!(said(3, 3, false).1, english.0.1);
        assert_eq!(said(3, 3, false).2, english.0.2);
        assert_eq!(said(3, 3, true).1, english.1.1);

        // The token budget, for a delegate that answered and one that did not.
        assert_eq!(
            budget_sentences(Some(1000), 1000, true).0,
            "il a depense son budget de 1000 jetons, il n'a donc peut-etre pas termine"
        );
        assert_eq!(
            budget_sentences(Some(1000), 1000, false).0,
            "apres avoir depense son budget de 1000 jetons"
        );
        assert_eq!(budget_sentences(Some(1000), 999, false).0, "");
        assert_eq!(budget_sentences(Some(1000), 1000, true).1, english.2.1);
        assert_eq!(budget_sentences(Some(1000), 1000, false).1, english.3.1);

        // What it did: each count by the catalog's plural, the place, and the session directory.
        assert_eq!(
            work_sentences(work(0, 0), 0, false).0,
            "il a lance 0 commande et fait 0 ecriture dans le projet"
        );
        assert_eq!(
            work_sentences(work(1, 1), 0, true).0,
            "il a lance 1 commande et fait 1 ecriture dans sa propre copie de travail"
        );
        assert_eq!(
            work_sentences(work(2, 3), 0, false).0,
            "il a lance 2 commandes et fait 3 ecritures dans le projet"
        );
        assert_eq!(
            work_sentences(work(0, 2), 1, false).0,
            "il a lance 0 commande et fait 2 ecritures dans le projet et 1 dans le repertoire de \
             la session"
        );
        assert_eq!(
            work_sentences(work(2, 3), 1, false).1,
            english.4.1,
            "the planner's sentence is the reference's"
        );

        // What became of its checkout: kept (with a size, a lower bound and none), and stuck.
        let megabyte = 1 << 20;
        let whole = |bytes| Some(Size { bytes, whole: true });
        assert_eq!(
            kept_mark("c1", whole(5 * megabyte + 300 * 1024)),
            "sa copie de travail c1 a ete gardee, elle occupe 5,3 Mo sur le disque"
        );
        assert_eq!(
            kept_mark("c1", whole(4097)),
            "sa copie de travail c1 a ete gardee, elle occupe 5 Ko sur le disque"
        );
        assert_eq!(
            kept_mark(
                "c1",
                Some(Size {
                    bytes: 5 * megabyte + 300 * 1024,
                    whole: false
                })
            ),
            "sa copie de travail c1 a ete gardee, elle occupe au moins 5,3 Mo sur le disque"
        );
        assert_eq!(kept_mark("c1", None), "sa copie de travail c1 a ete gardee");
        let (told, mark) = stuck_checkout("c4", "0123", Path::new("/state/c4"));
        assert_eq!(mark, "sa copie de travail n'a pas pu etre supprimee");
        assert_eq!(told, english.5.0);

        // The scratch directory: the person's clause is the catalog's, the planner's is not.
        let (said_scratch, told_scratch) = scratch_sentences(true).expect("said where made");
        assert_eq!(said_scratch, "son repertoire temporaire a ete supprime");
        assert_eq!(
            Some(told_scratch),
            english.6.map(|(_, told)| told),
            "the planner's sentence is the reference's"
        );
        assert_eq!(scratch_sentences(false), None);

        // The parts are joined in the catalog's own punctuation.
        assert_eq!(joined_by_comma("a".to_string(), "b"), "a, b");
        assert_eq!(
            joined_by_semicolon("a".to_string(), "b"),
            "a ; b",
            "French spaces a semicolon"
        );
    }

    /// DELEGATE-34, GROUND-2. A delegate that had a scratch directory of its own is said to have
    /// lost it, in the person's clause and the planner's sentence, and one that had none is said
    /// nothing of. The planner's sentence holds no path.
    ///
    /// Rejects a sentence said whatever the flag (the false case would carry it), one that is
    /// never said, one with a path or a `/` in it, and one that does not tell the planner where
    /// the next step's material has to be.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_delegate_s_own_scratch_directory_is_said_to_be_gone_and_only_then() {
        assert_eq!(scratch_sentences(false), None);
        let (said, told) = scratch_sentences(true).expect("said where the driver made one");
        assert_eq!(said, "its scratch directory was removed");
        assert_eq!(
            told,
            " Its scratch directory has been removed, so anything the next step needs must be in \
             the report text or in a file in the project."
        );
        assert!(
            !told.contains('/'),
            "a path in the planner's sentence: {told}"
        );
    }

    /// GROUND-2, GROUND-3. A delegate that worked in a checkout of its own is said to have, since
    /// its writes there are not in the working directory.
    #[test]
    fn a_delegate_in_a_checkout_is_said_to_have_worked_there() {
        let work = crate::outcome::Work {
            writes: 3,
            commands: 1,
            ran_after_last_write: false,
            last_command_failed: false,
            last_command_not_ended: false,
        };
        assert_eq!(
            work_sentences(work, 0, true),
            (
                "it ran 1 command and made 3 writes in its own checkout".to_string(),
                " It ran 1 command and made 3 writes in its own checkout.".to_string()
            )
        );
        assert_eq!(
            work_sentences(work, 0, false).1,
            " It ran 1 command and made 3 writes in the project."
        );
    }

    /// GROUND-2. Writes in the session's own directory are said after the project's, as a number
    /// and nothing else, and said in a checkout as well. Nothing is added where there were none.
    ///
    /// Rejects a figure folded into the project's writes (the first number would be 4), a clause
    /// that is always present (the zero case would carry it), and one dropped in a checkout.
    #[test]
    fn writes_in_the_session_directory_are_said_apart_from_the_projects() {
        let work = crate::outcome::Work {
            writes: 0,
            commands: 1,
            ran_after_last_write: true,
            last_command_failed: false,
            last_command_not_ended: false,
        };
        assert_eq!(
            work_sentences(work, 1, false),
            (
                "it ran 1 command and made 0 writes in the project and 1 in the session directory"
                    .to_string(),
                " It ran 1 command and made 0 writes in the project and 1 in the session directory."
                    .to_string()
            )
        );
        assert_eq!(
            work_sentences(work, 3, true).1,
            " It ran 1 command and made 0 writes in its own checkout and 3 in the session \
             directory."
        );
        assert!(!work_sentences(work, 0, false).1.contains("session"));
    }

    /// GROUND-2, GROUND-6. The planner is told whether a program ran after the delegate's last
    /// write, from the driver's record: yes, no, or that there were no writes. Paths are bounded
    /// at ten with the rest counted, a name that is not plain is counted and not named, and a write
    /// through a reference is counted without a name.
    ///
    /// Rejects a delegate with no writes told as having run nothing after one, a name that is not
    /// plain given to the planner, an eleventh name given, and a reference's file named.
    #[test]
    fn written_sentences_say_what_ran_after_the_last_write_and_name_a_bounded_set_of_plain_paths() {
        use super::written_sentences;
        use crate::workspace::Candidates;
        let work = |writes, ran_after_last_write| crate::outcome::Work {
            writes,
            commands: 1,
            ran_after_last_write,
            ..Default::default()
        };
        let none = Candidates::default();
        assert!(
            written_sentences(work(1, true), &none).contains("A program ran after its last write.")
        );
        assert!(
            written_sentences(work(1, false), &none)
                .contains("No program ran after its last write.")
        );
        let said = written_sentences(work(0, true), &none);
        assert!(said.contains("It made no writes") && !said.contains("No program ran after"));
        let mut many = Candidates::default();
        for number in 0..12 {
            many.named.insert(format!("f{number:02}.rs"));
        }
        many.named.insert("odd name.rs".to_string());
        many.referenced = 2;
        let said = written_sentences(work(3, false), &many);
        assert!(
            said.contains("`f00.rs`") && !said.contains("f11.rs") && !said.contains("odd name")
        );
        assert!(
            said.contains("at most 10") && said.contains("more"),
            "{said}"
        );
        assert!(said.contains("2 writes through a reference"), "{said}");
    }

    /// CHECKOUT-18. A checkout that could not be removed is reported with its number, the commit it
    /// holds and where it is, which is all the planner has to go on, and the person's line says it
    /// was not removed rather than that it was.
    #[test]
    fn a_checkout_that_could_not_be_removed_is_named_with_its_place_and_commit() {
        let (said, mark) = stuck_checkout(
            "c4",
            "0123456789abcdef0123456789abcdef01234567",
            Path::new("/state/checkouts/project/c4"),
        );
        assert_eq!(
            said,
            "Its checkout c4 of commit 0123456789abcdef0123456789abcdef01234567 could not be \
             removed and is at /state/checkouts/project/c4."
        );
        assert_eq!(mark, "its checkout could not be removed");
    }
}
