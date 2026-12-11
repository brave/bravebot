//! The workers that make one request on a thread of their own while the interface draws: a
//! summary, an aside, a commit message, a handoff, an enhanced prompt and a goal check.

use super::*;

/// Interpret a key press while a summary or an aside is out.
///
/// Both stop keys stop the request (INPUT-4), the way they stop a turn: it is walked away from, the
/// conversation stays as it was, and the session stays open. Leaving is the press made with nothing
/// running, so no press here leaves.
///
/// Both keys are read against [`stops_the_turn`], as the turn's own loop reads them, so a scroller,
/// a view or a search opened while the request was out answers the press and the press that reaches
/// the request behind it is the next one. Without that, the key that closes those modes everywhere
/// else stopped the request from inside them.
pub(super) fn one_request_key(session: &mut Session, key: KeyEvent, cancel: &Cancel) -> Action {
    // Presses only, for the reason the outer loop ignores releases, and for one this function
    // brings with it: the press that closes a mode leaves nothing open, so its own release would
    // read as a second press and stop a request the first never reached.
    if key.kind == KeyEventKind::Release {
        return Action::None;
    }

    if !stops_the_turn(session, key) {
        let action = handle_key_while_working(session, key);
        if sessions_screen::say_why_it_waits(session, &action, sessions_screen::Busy::Request) {
            return Action::None;
        }
        return act_while_working(session, action, crate::clipboard::paste);
    }

    stop_what_is_running(session, cancel);
    Action::None
}

/// What a compaction won back, in tokens.
///
/// The summariser read the part of the exchange that stopped being sent and wrote what replaced
/// it, so the difference between the two halves of its own usage is the room the conversation
/// gave back. Nothing else here can supply the figure: the server is the only thing that counts
/// tokens, and it does not count the shortened conversation until the next request.
///
/// The figure only ever over-states. What the summariser read holds the instructions it was
/// given as well as the exchange, and there is no tokeniser here to take them off again; a server
/// that reported no count of what it wrote leaves the interface's own estimate of the reply
/// standing in its place, which counts chunks rather than tokens and so counts no more of them.
/// Saturating, because those are two counts of different things and nothing guarantees their
/// order: subtracting the other way round would report a compaction that shortened nothing as
/// having freed sixteen million million million tokens.
pub(super) fn room_won_back(usage: &bravebot_aichat::protocol::Usage) -> u64 {
    usage.prompt_tokens.saturating_sub(usage.completion_tokens)
}

/// Summarise the conversation, showing the spinner while it happens.
///
/// A smaller relative of [`run_turn_animated`], and smaller because there is less to do: a
/// summariser has no tools, so nothing asks about a write, nothing asks the user a question, and
/// nothing lands in the workspace. What is left is a model call that takes as long as a round, and
/// a loop that keeps the screen alive while it does.
///
/// Either stop key walks away from the request and leaves the conversation as it was, as a failed
/// summary does (INPUT-4). A summary that has already come back is kept: the stop landed too late
/// to be one.
///
/// A summary that comes back fires the person's `compacted` hooks in `workspace`'s directory
/// (HOOK-2), and the loop below says which one is running while it holds the screen (HOOK-9). A stop
/// key does not reach a hook: it runs to its bound, as one after a cancelled turn does.
pub(super) fn compact_animated(
    terminal: &mut Terminal<CrosstermBackend<io::Stdout>>,
    session: &mut Session,
    config: &Config,
    conversation: Conversation,
    trust: &TrustStore,
    focus: &str,
    workspace: &Workspace,
) -> io::Result<(Conversation, Vec<Stamped>)> {
    // For the reason a turn does it: the summary is one request to the same backend, and a sign-in
    // is not something a worker thread can ask for.
    sign_in_if_needed(terminal, session, config)?;

    let (to_main, from_worker) = mpsc::channel::<crate::remote_confirm::ToMain>();

    let worker_config = config.clone();
    let worker_trust = trust.clone();
    let model = session.model().map(str::to_string);
    let account = session.account_session().clone();
    let focus = (!focus.is_empty()).then(|| focus.to_string());
    let cancel = Cancel::new();
    let worker_cancel = cancel.clone();
    let worker_workspace = workspace.clone();
    let home = bravebot_agent::home::directory();

    session.begin_aside();

    let worker = thread::spawn(move || {
        summarise_on_a_worker(
            &worker_config,
            &account,
            conversation,
            model.as_deref(),
            worker_trust,
            focus.as_deref(),
            &worker_cancel,
            &worker_workspace,
            home.as_deref(),
            to_main,
        )
    });

    drive_worker(
        terminal,
        session,
        &from_worker,
        // Which of a mode standing over the session and the request a stop key is asking about is
        // that function's to say.
        |session, key| one_request_key(session, key, &cancel),
        |_, session, message| compact_reported(session, message),
    )?;

    let (done, conversation, sink) = join_the_summary(worker)?;

    compact_ended(session, config.context_budget, &done, cancel.is_cancelled());

    Ok((conversation, sink.events().to_vec()))
}

/// Take back what the thread summarising the conversation returns, and the conversation with it.
///
/// A thread that panicked hands back nothing, and the conversation went into it. There is no
/// conversation to put in its place: a fresh one is trusted and public, which would reset the
/// integrity and confidentiality the conversation had gathered (COMPACT-3), and the caller would
/// save it over the session's record. So a panic is an error, which ends the session as every
/// other failure of a worker does, with the conversation and the record on disk as they were.
///
/// Apart from [`compact_animated`] so that a thread that panics is somewhere a test can reach
/// without a terminal. It is not shared with the other workers in this file, because what each
/// has to give back when its thread panics differs, and a conversation is not something to
/// substitute.
pub(super) fn join_the_summary(
    worker: thread::JoinHandle<(
        Result<Option<bravebot_agent::compact::Compacted>, String>,
        Conversation,
        Trail,
    )>,
) -> io::Result<(
    Result<Option<bravebot_agent::compact::Compacted>, String>,
    Conversation,
    Trail,
)> {
    worker
        .join()
        .map_err(|_| io::Error::other(t!(compact_ended_unexpectedly).to_string()))
}

/// What the thread `compact_animated` starts runs: the summary, and the hooks a person declared for
/// `compacted` once it is adopted, in the directory the session works in (HOOK-2).
///
/// Apart from [`compact_animated`] so that what the terminal hands the agent, the state directory
/// the hooks are read from and the workspace they run in, is somewhere a test can call without a
/// terminal.
#[expect(
    clippy::too_many_arguments,
    reason = "the arguments are what the worker thread owns or borrows, so a test can call it without a terminal"
)]
pub(super) fn summarise_on_a_worker(
    config: &Config,
    account: &bravebot_agent::chatgpt::AccountSession,
    conversation: Conversation,
    model: Option<&str>,
    trust: TrustStore,
    focus: Option<&str>,
    cancel: &Cancel,
    workspace: &Workspace,
    home: Option<&Path>,
    to_main: mpsc::Sender<crate::remote_confirm::ToMain>,
) -> (
    Result<Option<bravebot_agent::compact::Compacted>, String>,
    Conversation,
    Trail,
) {
    let mut sink = Trail::new();
    let mut reporter = crate::remote_confirm::RemoteReporter::new(to_main);
    let egress = Egress::new();
    let mut conversation = conversation;
    // Reduced to what a person can be told before it crosses back, since the error types are
    // the kernel's and this thread is the only place they mean anything.
    let done = turn::compact(
        config,
        &egress,
        account,
        &mut conversation,
        model,
        &mut reporter,
        &mut sink,
        trust,
        focus,
        cancel,
        Some(turn::Hooked { home, workspace }),
    )
    .map_err(|error| bravebot_agent::report::why_a_summary_failed(&error));
    (done, conversation, sink)
}

/// Take what the thread summarising the conversation says while it works.
///
/// Apart from [`compact_animated`] so that what a hook running after the summary shows, and says
/// when it goes wrong, is somewhere a test can call.
pub(super) fn compact_reported(session: &mut Session, message: crate::remote_confirm::ToMain) {
    match message {
        crate::remote_confirm::ToMain::Phase(phase) => session.set_phase(phase),
        crate::remote_confirm::ToMain::Narration(text) => session.narrate(text),
        crate::remote_confirm::ToMain::Notice(text) => session.note_once(text),
        crate::remote_confirm::ToMain::Streaming(text) => session.streaming(&text),
        crate::remote_confirm::ToMain::Thinking(text) => session.thinking(&text),
        crate::remote_confirm::ToMain::Composing(call) => session.composing(call),
        crate::remote_confirm::ToMain::HookStarted(moment, program) => {
            session.hook_running(moment, program)
        }
        crate::remote_confirm::ToMain::HookFinished => session.hook_over(),
        _ => {}
    }
}

/// Take what a summary came back with, and say what the person needs to know of it.
///
/// `stopped` is whether a stop key was pressed, and it only matters to a summary that did not
/// come back: one that did is kept, the stop having landed too late to be one. Apart from
/// [`compact_animated`], which needs a terminal and a backend to reach, so that what the end does
/// to the session is somewhere a test can call.
pub(super) fn compact_ended(
    session: &mut Session,
    budget: u64,
    done: &Result<Option<bravebot_agent::compact::Compacted>, String>,
    stopped: bool,
) {
    match done {
        Ok(Some(summary)) => {
            session.end_aside_of(summary.usage);
            session.compacted(room_won_back(&summary.usage), budget);
            session.note(t!(
                compact_done,
                summarised = summary.summarised,
                kept = summary.kept
            ));
        }
        Ok(None) => {
            session.end_aside(0);
            session.note(t!(compact_nothing_to_do));
        }
        Err(_) if stopped => {
            session.end_aside(0);
            session.note(t!(compact_stopped));
        }
        Err(message) => {
            session.end_aside(0);
            session.note(t!(compact_failed, problem = message));
        }
    }
}

/// Ask one question beside the work, redrawing while it is answered.
///
/// The same shape as `compact_animated`, and for the same reasons: one request, off the thread
/// that owns the terminal, with the loop below drawing so a slow answer does not read as a hang.
///
/// The conversation is lent by reference and comes back unchanged, which is the whole of what
/// makes this an aside. Nothing here can push a message, so there is no path by which the question
/// or its answer reaches the exchange a later turn resumes.
///
/// A question that could not be answered leaves a line in the transcript rather than a row with
/// nothing in it. The gates it did pass are still returned, since they decided about a request
/// that really went out.
#[expect(
    clippy::too_many_arguments,
    reason = "the terminal, session and trust are exclusive borrows of the event loop's own state, which a bundle would have to hold together"
)]
pub(super) fn aside_animated(
    terminal: &mut Terminal<CrosstermBackend<io::Stdout>>,
    session: &mut Session,
    config: &Config,
    conversation: &Conversation,
    trust: &mut TrustStore,
    question: &str,
    recap: bool,
    pasted: &[crate::state::AttachedImage],
    attached: &[crate::state::Attached],
    workspace: &Workspace,
) -> io::Result<Vec<Stamped>> {
    let asked = if recap {
        RECAP_LABEL.to_string()
    } else {
        question.to_string()
    };
    let (done, events) = ask_animated(
        terminal,
        session,
        config,
        conversation,
        trust,
        question,
        recap,
        None,
        pasted,
        attached,
        workspace,
    )?;
    match done {
        Ok(answered) => aside_answered(session, asked, answered),
        Err(unanswered) => aside_unanswered(session, unanswered),
    }
    Ok(events)
}

/// Why a request asked beside the work brought nothing back.
pub(super) enum Unanswered {
    /// The person stopped it (INPUT-4).
    Stopped,
    /// It failed, in a sentence a person can be told.
    Failed(String),
}

/// What a request asked beside the work is writing, where it is neither a question nor a recap.
#[derive(Clone, Copy)]
pub(super) enum Writing<'a> {
    /// The brief `/handoff` writes, for this goal.
    Brief(&'a str),
    /// The rewrite of this draft that the enhance key asks for (INPUT-48).
    Enhancement(&'a str),
}

/// The request an aside, a handoff's brief and an enhancement share, drawn while it is answered.
///
/// Hands back what came of it and leaves what that means to the caller: a question's answer is a
/// row beside the transcript, and a brief or an enhancement goes into the box. A stop key walks
/// away from the request and comes back as [`Unanswered::Stopped`] (INPUT-4). `writing` says what
/// the request is for where it is not a question or a recap.
#[expect(
    clippy::too_many_arguments,
    reason = "the terminal, session and trust are exclusive borrows of the event loop's own state, which a bundle would have to hold together"
)]
pub(super) fn ask_animated(
    terminal: &mut Terminal<CrosstermBackend<io::Stdout>>,
    session: &mut Session,
    config: &Config,
    conversation: &Conversation,
    trust: &mut TrustStore,
    question: &str,
    recap: bool,
    writing: Option<Writing<'_>>,
    pasted: &[crate::state::AttachedImage],
    attached: &[crate::state::Attached],
    workspace: &Workspace,
) -> io::Result<(
    Result<bravebot_agent::aside::Answered, Unanswered>,
    Vec<Stamped>,
)> {
    // For the reason a turn and a summary both do it: this is one request to the same backend,
    // and a sign-in is not something a worker thread can ask for.
    sign_in_if_needed(terminal, session, config)?;

    let (to_main, from_worker) = mpsc::channel::<crate::remote_confirm::ToMain>();

    let worker_config = config.clone();
    let mut worker_trust = trust.clone();
    let worker_workspace = workspace.clone();
    let model = session.model().map(str::to_string);
    let account = session.account_session().clone();
    let cancel = Cancel::new();
    let worker_cancel = cancel.clone();
    // Taken here, before the worker starts, because that is what crosses to it: the request, not
    // the conversation. The conversation stays on this thread and is not touched again, so there
    // is no path by which an aside could add anything to it.
    //
    // The pictures go with the question, in the order the markers in it number them, the way they go
    // with a prompt: somebody asking about a screenshot beside the work is asking about the thing
    // they pasted, and pasting.md PASTE-2 is the whole of why it may be looked at.
    let asking = match writing {
        Some(Writing::Brief(goal)) => bravebot_agent::aside::Question::handoff(conversation, goal),
        Some(Writing::Enhancement(draft)) => {
            bravebot_agent::aside::Question::enhance(conversation, draft)
        }
        None if recap => bravebot_agent::aside::Question::recap(conversation),
        None => bravebot_agent::aside::Question::about(
            conversation,
            question,
            pasted
                .iter()
                .map(|image| PastedImage {
                    media_type: image.media_type,
                    bytes: image.bytes.clone(),
                })
                .collect(),
        ),
    };
    // The files dropped onto the line, as paths to read rather than as bytes: the read itself is the
    // worker's, so that it lands in the same trail as the request it travels in. Only what is carried
    // as bytes reaches here, since `crate::state::without_text_files` settled the rest to their names
    // before the action was built.
    let dropped: Vec<_> = attached
        .iter()
        .filter_map(|file| match file.kind {
            bravebot_filetype::by_name::Kind::Attachment(media) => {
                Some(bravebot_agent::turn::Attachment {
                    path: file.name.clone(),
                    media: media.to_string(),
                })
            }
            bravebot_filetype::by_name::Kind::Text => None,
        })
        .collect();
    session.begin_aside();
    if writing.is_none() && !recap {
        session.answering_a_question();
    }

    let worker = thread::spawn(move || {
        // Dropped when this thread ends, which is how the loop driving it learns it has: it draws
        // frames until every sender is gone.
        let _ends_with_the_worker = to_main;
        let mut sink = Trail::new();
        let egress = Egress::new();
        // Before the question's own policy exists, which is the whole point: that one holds
        // `WebFetch` alone and reaches no workspace, so what reads a dropped file is a policy of its
        // own holding `FileRead` and nothing else. See `bravebot_agent::attached`.
        // The map is lent to the read rather than copied for it, so the rule each drop records is
        // in it afterwards: the question's own policy is built from it, and the main thread takes it
        // as the session's below. A read that failed part way still recorded rules for the files it
        // got to, so it travels back from here too.
        let asking = match bravebot_agent::attached::read(
            &worker_workspace,
            &dropped,
            &mut worker_trust,
            &mut sink,
        ) {
            Ok(carried) => asking.carrying(carried),
            // Reduced to a sentence here for the reason the answer is below: the error types are the
            // kernel's, and this thread is the only place they mean anything.
            Err(error) => return (Err(error.to_string()), sink, Some(worker_trust)),
        };
        // Reduced to what a person can be told before it crosses back, since the error types are
        // the kernel's and this thread is the only place they mean anything.
        let done = turn::aside(
            &worker_config,
            &egress,
            &account,
            asking,
            model.as_deref(),
            &mut sink,
            worker_trust.clone(),
            // Taken and dropped. An answer has to be released to be looked at, and the one place
            // this side could draw it as it arrives is the tail the turn's own half-written reply
            // fills, which is among the turn's own lines.
            |_written| {},
            &worker_cancel,
        )
        .map_err(|e| e.to_string());
        (done, sink, Some(worker_trust))
    });

    drive_worker(
        terminal,
        session,
        &from_worker,
        // The same shape as a summary's keys, and the same function reads them.
        |session, key| one_request_key(session, key, &cancel),
        |_, session, message| aside_reported(session, message),
    )?;

    let (done, sink, vouched) = worker.join().unwrap_or_else(|_| {
        (
            Err(t!(btw_ended_unexpectedly).to_string()),
            Trail::new(),
            None,
        )
    });

    // What the question read is not the question's to keep. Dropping a file is the grant and the
    // grant lasts the rest of the session (`dropping.md` DROP-2), so the map the read recorded its
    // rules in becomes the session's, exactly as a turn's does. Without this the read would happen
    // against a clone nothing ever looks at again, and the next prompt naming the same picture would
    // be handed a sentence about one.
    if let Some(vouched) = vouched {
        *trust = vouched;
    }

    let done = done.map_err(|message| {
        if cancel.is_cancelled() {
            Unanswered::Stopped
        } else {
            Unanswered::Failed(message)
        }
    });

    Ok((done, sink.events().to_vec()))
}

/// Draft a commit message from changes, redrawing while it is answered.
///
/// The same shape as [`ask_animated`], and for the same reasons: one request, off the thread that
/// owns the terminal, with the loop below drawing so a slow answer does not read as a hang. What
/// differs is what crosses to the worker. No conversation does, since the draft is not about the
/// exchange and nothing it makes is for it, so there is no path by which the diff or the draft
/// reaches a later turn except the line the person sends (CMD-23).
///
/// Hands back what came of it and leaves what that means to the caller. A stop key walks away from
/// the request and comes back as [`Unanswered::Stopped`] (INPUT-4).
pub(super) fn commit_message_animated(
    terminal: &mut Terminal<CrosstermBackend<io::Stdout>>,
    session: &mut Session,
    config: &Config,
    trust: &TrustStore,
    asked: &crate::commit_message_command::Asked,
    workspace: &Workspace,
) -> io::Result<(
    Result<bravebot_agent::commit_message::Drafted, Unanswered>,
    Vec<Stamped>,
)> {
    sign_in_if_needed(terminal, session, config)?;

    let (to_main, from_worker) = mpsc::channel::<crate::remote_confirm::ToMain>();

    let worker_config = config.clone();
    let worker_trust = trust.clone();
    let worker_workspace = workspace.clone();
    let asked = asked.clone();
    let model = session.model().map(str::to_string);
    let account = session.account_session().clone();
    let cancel = Cancel::new();
    let worker_cancel = cancel.clone();
    session.begin_aside();

    let worker = thread::spawn(move || {
        // Dropped when this thread ends, which is how the loop driving it learns it has: it draws
        // frames until every sender is gone.
        let _ends_with_the_worker = to_main;
        let mut sink = Trail::new();
        let egress = Egress::new();
        // Reduced to what a person can be told before it crosses back, since the error types are
        // the kernel's and this thread is the only place they mean anything.
        let done = turn::commit_message(
            &worker_config,
            &egress,
            &account,
            &worker_workspace,
            &asked.source,
            crate::commit_message_command::format_for(
                asked.format.as_deref(),
                worker_config.commit_message_instructions.as_deref(),
            ),
            model.as_deref(),
            &mut sink,
            worker_trust,
            &worker_cancel,
        )
        .map_err(|e| e.to_string());
        (done, sink)
    });

    drive_worker(
        terminal,
        session,
        &from_worker,
        |session, key| one_request_key(session, key, &cancel),
        |_, session, message| aside_reported(session, message),
    )?;

    let (done, sink) = worker
        .join()
        .unwrap_or_else(|_| (Err(t!(btw_ended_unexpectedly).to_string()), Trail::new()));
    let done = done.map_err(|message| {
        if cancel.is_cancelled() {
            Unanswered::Stopped
        } else {
            Unanswered::Failed(message)
        }
    });
    Ok((done, sink.events().to_vec()))
}

/// Take what the request for a commit message came back with.
///
/// CMD-23: a draft is put in the box and nowhere else, for the person to read and edit, and a
/// refusal or a stop leaves the box as it was. An answer with no message is a diff of a path
/// nobody vouched for, which was never sent to a model: the box is left alone and a note says no
/// draft was written (LABEL-8). [`handoff_answered`] and [`enhance_answered`] instead hold back an
/// answer that was made and then found to have met something untrusted. Apart from
/// [`commit_message_animated`] so a test can call it without a backend.
pub(super) fn commit_message_answered(
    session: &mut Session,
    done: Result<bravebot_agent::commit_message::Drafted, Unanswered>,
) {
    match done {
        Ok(drafted) => {
            session.end_aside_of(drafted.usage);
            let Some(message) = drafted.message else {
                session.note(t!(commit_message_untrusted));
                return;
            };
            session.propose_commit_message(&message);
            if let Some(written) = &drafted.substituted {
                session.note(t!(processor_model_substituted, model = written));
            }
            if drafted.partial {
                session.note(t!(commit_message_partial));
            }
            session.note(t!(commit_message_ready));
        }
        Err(Unanswered::Stopped) => {
            session.end_aside(0);
            session.note(t!(commit_message_stopped));
        }
        Err(Unanswered::Failed(message)) => {
            session.end_aside(0);
            session.note(t!(commit_message_failed, problem = message));
        }
    }
}

/// Why `/handoff` asks for nothing, as the line to tell the person, where it does not.
///
/// SESSION-34: the decision is [`bravebot_agent::aside::handoff_refusal`], the one the desktop's
/// Hand Off item makes; only the words are the terminal's.
pub(super) fn handoff_refusal(goal: &str, turns: usize, recorded: bool) -> Option<&'static str> {
    use bravebot_agent::aside::HandoffRefusal;
    bravebot_agent::aside::handoff_refusal(goal, turns, recorded).map(|refusal| match refusal {
        HandoffRefusal::NoGoal => t!(handoff_needs_a_goal),
        HandoffRefusal::NothingToHandOff => t!(handoff_nothing_to_hand_off),
    })
}

/// Take what the request for a `/handoff` brief came back with.
///
/// SESSION-34: only a brief the planner could have held is offered. Where the exchange has met
/// something untrusted the answer is on no screen but a note, and a person reading it is not a
/// gate. Whether it could have been held is [`bravebot_agent::aside::Answered::kept`] being
/// present, which the aside's own policy decided from the labels; the brief's bytes are not
/// looked at here. Apart from [`ask_animated`] so a test can call it without a backend.
pub(super) fn handoff_answered(
    session: &mut Session,
    goal: &str,
    done: Result<bravebot_agent::aside::Answered, Unanswered>,
) {
    match done {
        Ok(answered) if answered.kept.is_some() => {
            session.end_aside_of(answered.usage);
            session.propose_handoff(&bravebot_agent::aside::handoff_prompt(
                &answered.shown,
                goal,
            ));
            session.note(t!(handoff_ready));
        }
        Ok(answered) => {
            session.end_aside_of(answered.usage);
            session.note(t!(handoff_untrusted));
        }
        Err(Unanswered::Stopped) => {
            session.end_aside(0);
            session.note(t!(handoff_stopped));
        }
        Err(Unanswered::Failed(message)) => {
            session.end_aside(0);
            session.note(t!(handoff_failed, problem = message));
        }
    }
}

/// Take what the request for an enhancement of `line` came back with (INPUT-48).
///
/// Only a rewrite the planner could have held is offered, as a brief is: where the exchange has met
/// something untrusted the answer is on no screen but a note, because a person reading it is not a
/// gate. Whether it could have been held is [`bravebot_agent::aside::Answered::kept`] being
/// present, which the aside's own policy decided from the labels, and what the rewrite says is not
/// looked at. Only its length is: one that is empty or too long is not offered rather than cut.
/// Apart from [`ask_animated`] so a test can call it without a backend.
pub(super) fn enhance_answered(
    session: &mut Session,
    line: &str,
    done: Result<bravebot_agent::aside::Answered, Unanswered>,
) {
    match done {
        Ok(answered) => {
            session.end_aside(answered.usage.total());
            if answered.kept.is_none() {
                session.note(t!(enhance_untrusted));
            } else if let Some(text) = session.clean_enhancement(&answered.shown) {
                if session.propose_enhancement(line, text) {
                    // Escape is vi's own in vi's style, so the line is put back with Ctrl-C there.
                    session.note(match session.editing() {
                        crate::vim::Editing::Ordinary => t!(enhance_ready),
                        crate::vim::Editing::Vi => t!(enhance_ready_vi),
                    });
                } else {
                    session.note(t!(enhance_line_changed));
                }
            } else {
                session.note(t!(
                    enhance_unusable,
                    limit = bravebot_agent::aside::ENHANCE_LIMIT
                ));
            }
        }
        Err(Unanswered::Stopped) => {
            session.end_aside(0);
            session.note(t!(enhance_stopped));
        }
        Err(Unanswered::Failed(message)) => {
            session.end_aside(0);
            session.note(t!(enhance_failed, problem = message));
        }
    }
}

/// Take what a question asked beside the work came back without.
///
/// Apart from [`aside_animated`] for the reason [`aside_answered`] is.
pub(super) fn aside_unanswered(session: &mut Session, why: Unanswered) {
    session.end_aside(0);
    match why {
        Unanswered::Stopped => session.note(t!(btw_stopped)),
        Unanswered::Failed(message) => session.note(t!(btw_failed, problem = message)),
    }
}

/// Take what a question asked beside the work came back with.
///
/// WATCH-18: the row and the view are where an aside is read, and neither half of it is anywhere
/// else. Apart from [`aside_animated`], which needs a terminal and a backend to reach, so that
/// what an answer does to the session is somewhere a test can call.
pub(super) fn aside_answered(
    session: &mut Session,
    asked: String,
    answered: bravebot_agent::aside::Answered,
) {
    session.end_aside_of(answered.usage);
    // The row and the view are the whole of it, and nothing joins the transcript. A line there
    // about an exchange the planner has read no part of is one a reader takes it to have had, and
    // what says afterwards that an aside happened is the hint line, which counts the rows and
    // names the key that opens them.
    session.asked_aside(bravebot_session::sessions::Aside {
        question: asked,
        answer: Some(answered.shown),
        kept: answered.kept.is_some(),
    });
}

/// Take what the thread answering a question beside the work says while it works.
///
/// Apart from [`aside_animated`] for the reason [`aside_answered`] is, and under the same clause:
/// an answer arriving as it is written is half of an aside, and the one place this side could draw
/// it is the tail where the planner's own half-written reply goes.
pub(super) fn aside_reported(session: &mut Session, message: crate::remote_confirm::ToMain) {
    match message {
        crate::remote_confirm::ToMain::Phase(phase) => session.set_phase(phase),
        crate::remote_confirm::ToMain::Notice(text) => session.note_once(text),
        _ => {}
    }
}

/// Start answering a question typed while a turn runs, on a thread of its own (CMD-8).
///
/// The question is asked over the exchange the turn last sent, which the turn published at that
/// request ([`Session::fork`]), and its policy reads the turn's own file decisions
/// ([`Session::turn_files`]), shared and not copied. Nothing here takes the terminal: the turn's
/// loop keeps it and drains the worker each frame ([`settle_aside_beside_a_turn`]). A stop of the
/// turn ends the question with it. A turn that ends by itself leaves it out, and the loop that waits
/// for the person drains it from then ([`settle_aside_between_turns`]).
///
/// Says in the transcript that the question is out, since its answer is a row and not a line of the
/// turn's.
///
/// There is no sign-in, because the turn running beside it has signed in to the same backend. A
/// second question while one is out is refused and not queued, and so is one with dropped files:
/// reading them records a rule in the map the turn is answering into. The record, the rewind point
/// and the conversation belong to the turn and are not reached from here.
pub(super) fn ask_aside_beside_a_turn(
    session: &mut Session,
    config: &Config,
    question: &str,
    pasted: &[crate::state::AttachedImage],
    attached: &[crate::state::Attached],
) {
    if question.is_empty() {
        session.note(t!(btw_needs_a_question));
        return;
    }
    if session.aside_in_flight() {
        session.note_refused(t!(btw_one_at_a_time));
        return;
    }
    if !attached.is_empty() {
        session.note_refused(t!(btw_no_files_beside_a_turn));
        return;
    }
    let (Some(fork), Some(files)) = (session.fork().cloned(), session.turn_files().cloned()) else {
        session.note_refused(t!(btw_nothing_sent_yet));
        return;
    };

    let (to_main, from_worker) = mpsc::channel::<crate::remote_confirm::ToMain>();
    let worker_config = config.clone();
    let model = session.model().map(str::to_string);
    let account = session.account_session().clone();
    let cancel = Cancel::new();
    let worker_cancel = cancel.clone();
    let asking = bravebot_agent::aside::Question::over(
        fork,
        question,
        pasted
            .iter()
            .map(|image| PastedImage {
                media_type: image.media_type,
                bytes: image.bytes.clone(),
            })
            .collect(),
    );

    let worker = thread::spawn(move || {
        // Dropped when this thread ends, which is how the loop driving it learns it has: it draws
        // frames until every sender is gone.
        let _ends_with_the_worker = to_main;
        let mut sink = Trail::new();
        let egress = Egress::new();
        turn::aside_sharing(
            &worker_config,
            &egress,
            &account,
            asking,
            model.as_deref(),
            &mut sink,
            files,
            |_written| {},
            &worker_cancel,
        )
        .map_err(|e| e.to_string())
    });

    session.begin_aside_beside_a_turn(crate::state::AsideFlight {
        asked: question.to_string(),
        cancel,
        from_worker,
        worker,
    });
    // The answer is a row of the agents list and nothing is drawn among the turn's lines for it
    // (WATCH-18), so without this nothing on the screen says the line typed went anywhere.
    let chord = session.bindings().watch_name();
    session.note(t!(btw_asked_beside_a_turn, chord = chord));
}

/// A question asked beside a turn whose worker has ended, and what it came to.
struct EndedAside {
    /// What the row will say was asked.
    asked: String,
    /// Whether its stop was pressed, which is what tells a refusal from a request walked away from.
    stopped: bool,
    done: crate::state::AsideDone,
}

/// Wait for the worker of a question asked beside a turn and take what it came to.
///
/// Called once the worker has ended, or once its stop has been pressed, which it returns to
/// promptly as a stopped summary does. An answer that arrived before a stop did is kept and not
/// reported as stopped: the request was not walked away from.
fn join_the_aside(flight: crate::state::AsideFlight) -> EndedAside {
    let stopped = flight.cancel.is_cancelled();
    let done = flight
        .worker
        .join()
        .unwrap_or_else(|_| Err(t!(btw_ended_unexpectedly).to_string()));
    EndedAside {
        asked: flight.asked,
        stopped,
        done,
    }
}

/// Take the question asked beside a turn if its worker has ended, and leave it out if not.
///
/// The worker holds the `Sender` to end with it and sends nothing, and `aside_sharing` takes no
/// confirmer, so no `Reply` is owed for anything that did arrive.
fn take_the_ended_aside(session: &mut Session) -> Option<EndedAside> {
    let flight = session.take_aside_flight()?;
    loop {
        match flight.from_worker.try_recv() {
            Ok(_) => {}
            Err(mpsc::TryRecvError::Empty) => {
                session.begin_aside_beside_a_turn(flight);
                return None;
            }
            Err(mpsc::TryRecvError::Disconnected) => break,
        }
    }
    Some(join_the_aside(flight))
}

/// Keep what a question asked beside a turn came to, and say so.
///
/// An answer becomes a row of the agents list without opening the view, which would take the screen
/// from a person reading the turn or typing the next prompt (WATCH-19), and what it cost is charged
/// to the turn it was asked beside (SESSION-11). The note names the key that opens the row, since
/// the row is otherwise announced by a count on the bottom line that a narrow terminal drops.
fn land_the_aside(session: &mut Session, ended: EndedAside) {
    match ended.done {
        Ok(answered) => {
            session.charge_aside_beside_a_turn(answered.usage);
            session.kept_aside_beside_a_turn(bravebot_session::sessions::Aside {
                question: ended.asked,
                answer: Some(answered.shown),
                kept: answered.kept.is_some(),
            });
            let chord = session.bindings().watch_name();
            session.note(t!(btw_answered_beside_a_turn, chord = chord));
        }
        Err(_) if ended.stopped => session.note(t!(btw_stopped)),
        Err(message) => session.note(t!(btw_failed, problem = message)),
    }
}

/// Take what the question asked beside the running turn has done since the last frame.
///
/// Run on every frame of the turn. The worker says nothing while it works, and its end is what the
/// channel reports. Once the worker has ended the answer is kept and said (WATCH-19). A stop of the
/// turn stops the question with it (INPUT-4).
pub(super) fn settle_aside_beside_a_turn(session: &mut Session, turn_cancel: &Cancel) {
    if turn_cancel.is_cancelled() {
        session.stop_aside_beside_a_turn();
    }
    if let Some(ended) = take_the_ended_aside(session) {
        session.answer_while_working(|session| land_the_aside(session, ended));
    }
}

/// Take what the question asked beside a turn has done, once that turn has ended.
///
/// Run on every pass of the loop that waits for the person, and says whether the question ended so
/// the caller can write the record down. Not [`Session::answer_while_working`]: no turn is open to
/// count the note as something a command said, and that call would also move the view to the tail
/// of a transcript somebody may be reading back. The row is not opened for the reason the turn's
/// is not: the person is at the box, and a view taking keys would take the next prompt they type
/// (WATCH-19).
pub(super) fn settle_aside_between_turns(session: &mut Session) -> bool {
    let Some(ended) = take_the_ended_aside(session) else {
        return false;
    };
    land_the_aside(session, ended);
    true
}

/// What becomes of a question still out when the turn it was asked beside has ended.
///
/// A turn that ended by itself leaves its question out, for [`settle_aside_between_turns`]. One that
/// was stopped ends it, for the reason [`end_aside_beside_a_turn`] gives.
pub(super) fn leave_the_aside_at_the_end_of_a_turn(session: &mut Session, turn_cancel: &Cancel) {
    if turn_cancel.is_cancelled() {
        end_aside_beside_a_turn(session);
    }
}

/// End a question still out when the turn it was asked beside has been stopped.
///
/// A turn that ended any other way leaves its question out, for [`settle_aside_between_turns`]:
/// the person asked it and is owed the answer, and stopping it here would have thrown away a
/// request that was nearly done. A stop is the person asking for the work to end, which a question
/// asked beside it is part of (INPUT-4), so it is stopped and said to be.
pub(super) fn end_aside_beside_a_turn(session: &mut Session) {
    session.stop_aside_beside_a_turn();
    if let Some(flight) = session.take_aside_flight() {
        let ended = join_the_aside(flight);
        session.answer_while_working(|session| land_the_aside(session, ended));
    }
}

/// Interpret a key press while the goal check is out.
///
/// Read against [`stops_the_turn`] first, for the reason a summary reads it, and here the mode is
/// the likelier of the two to be open: nothing closes a view when a turn ends, so one opened while
/// the turn ran is still standing over the session when the goal goes to the judge.
///
/// Past that, both keys stop the check and the goal behind it with it (INPUT-4, GOAL-10). The goal
/// is the thing a person watching this actually wants off: without that, the key pressed at the
/// ninth round would stop only the request and the tenth would go out anyway. With the goal
/// already off there is only the request left to stop, and no press here leaves.
pub(super) fn goal_check_key(session: &mut Session, key: KeyEvent, cancel: &Cancel) -> Action {
    // Presses only, as in [`one_request_key`]: the release of the press that closed a mode arrives
    // with nothing open and would clear the goal the press was never about.
    if key.kind == KeyEventKind::Release {
        return Action::None;
    }

    if !stops_the_turn(session, key) {
        let action = handle_key_while_working(session, key);
        if sessions_screen::say_why_it_waits(session, &action, sessions_screen::Busy::Request) {
            return Action::None;
        }
        return act_while_working(session, action, crate::clipboard::paste);
    }

    if session.goal().is_some() {
        session.clear_goal();
    }
    stop_what_is_running(session, cancel);
    Action::None
}

/// Put the session's stopping condition to a judge, and give back the prompt that carries the work
/// on where it is not met yet.
///
/// `None` whenever nothing should happen: no goal is set, or the turn that just ended produced no
/// answer to judge. A turn that failed leaves the goal armed and is not judged, because a request
/// that never came back says nothing about whether the work is finished; the next turn is judged
/// instead.
///
/// The same shape as `aside_animated`, and for the same reasons: one request, off the thread that
/// owns the terminal, with the loop below drawing so a slow answer does not read as a hang. The
/// conversation is lent by reference and comes back unchanged. What goes back into it is the
/// driver's own sentence, sent as an ordinary prompt by the caller, so the exchange only ever
/// grows the way it grows for anything else.
pub(super) fn goal_check_animated(
    terminal: &mut Terminal<CrosstermBackend<io::Stdout>>,
    session: &mut Session,
    config: &Config,
    conversation: &Conversation,
    trust: &TrustStore,
) -> io::Result<(Option<String>, Vec<Stamped>)> {
    if session.goal_in_force().is_none() {
        return Ok((None, Vec::new()));
    }
    // Read rather than assumed: `begin_aside` below sets the session working again, and after that
    // there is no telling a turn that answered from one that did not.
    if session.finished.is_none_or(|turn| turn.ending.unanswered()) {
        return Ok((None, Vec::new()));
    }
    // An invariant of the branch above, not a runtime condition.
    // nosemgrep: trailofbits.rs.panic-in-function-returning-result.panic-in-function-returning-result
    let goal = session
        .goal_in_force()
        .expect("the goal was there a moment ago");
    let (condition, record) = (goal.condition().to_string(), goal.record());

    // For the reason a turn and an aside both do it: this is one request to the same backend, and
    // a sign-in is not something a worker thread can ask for.
    sign_in_if_needed(terminal, session, config)?;

    let (to_main, from_worker) = mpsc::channel::<crate::remote_confirm::ToMain>();

    let worker_config = config.clone();
    let worker_trust = trust.clone();
    let model = session.model().map(str::to_string);
    let account = session.account_session().clone();
    // Taken here, before the worker starts, because that is what crosses to it: the request, not
    // the conversation. The conversation stays on this thread and is not touched again.
    let check = bravebot_agent::goal::Check::of(conversation, &condition, record);
    let cancel = Cancel::new();
    let worker_cancel = cancel.clone();

    session.begin_aside();

    let worker = thread::spawn(move || {
        check_the_goal_on_a_worker(
            &worker_config,
            &account,
            check,
            model.as_deref(),
            worker_trust,
            &worker_cancel,
            to_main,
        )
    });

    drive_worker(
        terminal,
        session,
        &from_worker,
        // Which of the goal, a mode over the session, and the request a stop key is asking about
        // is that function's to say.
        |session, key| goal_check_key(session, key, &cancel),
        |_, session, message| match message {
            crate::remote_confirm::ToMain::Phase(phase) => session.set_phase(phase),
            crate::remote_confirm::ToMain::Notice(text) => session.note_once(text),
            _ => {}
        },
    )?;

    let (done, sink) = worker
        .join()
        .unwrap_or_else(|_| (Err(t!(goal_ended_unexpectedly).to_string()), Trail::new()));

    Ok((
        goal_checked(session, done, cancel.is_cancelled()),
        sink.events().to_vec(),
    ))
}

/// The goal check, as the thread that runs it does it.
///
/// Apart from [`goal_check_animated`] so a test can run what the thread runs without a terminal. The
/// failure is reduced to the sentence a person is told before it crosses back, since the error types
/// are the kernel's and this thread is the only place they mean anything: the sentence of the ChatGPT
/// account's failure where it was that account's, and the category's name otherwise.
pub(super) fn check_the_goal_on_a_worker(
    config: &Config,
    account: &bravebot_agent::chatgpt::AccountSession,
    check: bravebot_agent::goal::Check,
    model: Option<&str>,
    trust: TrustStore,
    cancel: &Cancel,
    to_main: mpsc::Sender<crate::remote_confirm::ToMain>,
) -> (Result<bravebot_agent::goal::Assessed, String>, Trail) {
    // Dropped when this returns, which is how the loop driving it learns it has: it draws frames
    // until every sender is gone.
    let _ends_with_the_worker = to_main;
    let mut sink = Trail::new();
    let egress = Egress::new();
    let done = turn::goal(
        config, &egress, account, check, model, &mut sink, trust, cancel,
    )
    .map_err(|e| e.to_string());
    (done, sink)
}

/// Take what the goal check came back with, and give back the prompt that carries the work on
/// where there is one.
///
/// A check that failed after a stop key was pressed says nothing about the goal: the key took it
/// off, so the failure is the request being walked away from and is neither reported nor held
/// against anything. One that failed with no stop pressed is the goal's own failure, and a verdict
/// that arrives anyway is [`Session::goal_judged`]'s to drop. Apart from [`goal_check_animated`],
/// which needs a terminal and a backend to reach, so that what the end does to the session is
/// somewhere a test can call.
pub(super) fn goal_checked(
    session: &mut Session,
    done: Result<bravebot_agent::goal::Assessed, String>,
    stopped: bool,
) -> Option<String> {
    session.end_aside_of(
        done.as_ref()
            .map_or_else(|_| Default::default(), |assessed| assessed.usage),
    );
    match done {
        Err(_) if stopped => None,
        done => session.goal_judged(done.map(|assessed| assessed.verdict)),
    }
}

/// Interpret a key press while a peer-review check is out.
///
/// Modes open over the session answer stop keys first, as during a goal check. Otherwise Ctrl-C or
/// Escape stops both the in-flight check and the peer review loop behind it.
pub(super) fn peer_review_check_key(
    session: &mut Session,
    key: KeyEvent,
    cancel: &Cancel,
) -> Action {
    if key.kind == KeyEventKind::Release {
        return Action::None;
    }

    if !stops_the_turn(session, key) {
        let action = handle_key_while_working(session, key);
        if sessions_screen::say_why_it_waits(session, &action, sessions_screen::Busy::Request) {
            return Action::None;
        }
        return act_while_working(session, action, crate::clipboard::paste);
    }

    if session.peer_review().is_some() {
        session.stop_peer_review();
    }
    stop_what_is_running(session, cancel);
    Action::None
}

/// Whether a peer-review round should run now. When `after_turn` is true, an unanswered turn
/// (stopped by the person or failed) is skipped so the loop stays armed for the next completed
/// turn or `/peer-review stop`.
pub(super) fn peer_review_should_check(session: &Session, after_turn: bool) -> bool {
    if after_turn && session.finished.is_none_or(|turn| turn.ending.unanswered()) {
        return false;
    }
    session.peer_review().is_some()
}

/// Run one animated peer-review check on a worker thread and return the next driver-written prompt
/// when the reviewer requested changes and rounds remain.
///
/// `after_turn` is `true` when invoked automatically at the end of an authoring turn: an
/// unanswered turn (failed or stopped by the person) is not reviewed, leaving the peer review loop
/// in place for the next completed turn or `/peer-review stop`.
pub(super) fn peer_review_check_animated(
    terminal: &mut Terminal<CrosstermBackend<io::Stdout>>,
    session: &mut Session,
    config: &Config,
    conversation: &Conversation,
    workspace: &Workspace,
    trust: &TrustStore,
    after_turn: bool,
) -> io::Result<(Option<String>, Vec<Stamped>)> {
    if !peer_review_should_check(session, after_turn) {
        return Ok((None, Vec::new()));
    }
    let Some(running) = session.peer_review() else {
        return Ok((None, Vec::new()));
    };
    let check = bravebot_agent::peer_review::Check::of(
        conversation,
        running.target().clone(),
        running.focus().map(str::to_string),
        running.round(),
        running.max_rounds(),
        Some(running.model().to_string()),
        session.advisor().map(str::to_string),
        running.record(),
    );

    let (to_main, from_worker) = mpsc::channel::<crate::remote_confirm::ToMain>();

    let worker_config = config.clone();
    let worker_workspace = workspace.clone();
    let worker_trust = trust.clone();
    let model = session.model().map(str::to_string);
    let account = session.account_session().clone();
    let cancel = Cancel::new();
    let worker_cancel = cancel.clone();

    session.begin_aside();

    let worker = thread::spawn(move || {
        check_peer_review_on_a_worker(
            &worker_config,
            &account,
            &worker_workspace,
            check,
            model.as_deref(),
            worker_trust,
            &worker_cancel,
            to_main,
        )
    });

    drive_worker(
        terminal,
        session,
        &from_worker,
        |session, key| peer_review_check_key(session, key, &cancel),
        |_, session, message| match message {
            crate::remote_confirm::ToMain::Phase(phase) => session.set_phase(phase),
            crate::remote_confirm::ToMain::Notice(text) => session.note_once(text),
            _ => {}
        },
    )?;

    let (done, sink) = worker.join().unwrap_or_else(|_| {
        (
            Err(t!(peer_review_ended_unexpectedly).to_string()),
            Trail::new(),
        )
    });

    Ok((
        peer_review_checked(session, done, cancel.is_cancelled()),
        sink.events().to_vec(),
    ))
}

/// Run one peer-review round on a worker thread, separated from [`peer_review_check_animated`] so
/// tests can exercise it without a terminal.
#[expect(
    clippy::too_many_arguments,
    reason = "worker inputs mirror check_the_goal_on_a_worker plus the workspace for trust-gated diff reading"
)]
pub(super) fn check_peer_review_on_a_worker(
    config: &Config,
    account: &bravebot_agent::chatgpt::AccountSession,
    workspace: &Workspace,
    check: bravebot_agent::peer_review::Check,
    model: Option<&str>,
    trust: TrustStore,
    cancel: &Cancel,
    to_main: mpsc::Sender<crate::remote_confirm::ToMain>,
) -> (Result<bravebot_agent::peer_review::Reviewed, String>, Trail) {
    let _ends_with_the_worker = to_main;
    let mut sink = Trail::new();
    let egress = Egress::new();
    let done = turn::peer_review(
        config, &egress, account, workspace, check, model, &mut sink, trust, cancel,
    )
    .map_err(|e| e.to_string());
    (done, sink)
}

/// Apply the result of a peer-review round to `session`, charging its token usage and returning
/// the next driver-written authoring prompt when changes were requested and rounds remain.
pub(super) fn peer_review_checked(
    session: &mut Session,
    done: Result<bravebot_agent::peer_review::Reviewed, String>,
    stopped: bool,
) -> Option<String> {
    session.end_aside_of(
        done.as_ref()
            .map_or_else(|_| Default::default(), |reviewed| reviewed.usage),
    );
    match done {
        Err(_) if stopped => None,
        done => session.peer_review_judged(done.map(|reviewed| reviewed.verdict)),
    }
}
