// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

//! The chat screen of one open session, as the platform is told it.
//!
//! The presenter object holds the app's own state for the session, works out the screen from it
//! and the session's view each time either changes, and tells the platform the screen with the
//! changes to its rows, one at a time and in order. The person's actions go to the session through
//! it, each to the request the view names, and their outcome is held in the app's own state.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};

use bravebot_session_client as core;
use bravebot_session_presenter::local::{Decision, Ended, Local, Problem};
use bravebot_session_presenter::screens::{self, Answering, Context, RowModel, View};

use super::{Link, SessionHandle};
use crate::ffi::{BindingError, ChatScreen, Outcome, RowChange, ScreenRow, chat_screen};

/// Told the chat screen each time it changes, one at a time and in order, with the changes to
/// the rows the platform holds. It may call back into the presenter: a screen that makes is told
/// after this one, on the thread telling this one.
#[uniffi::export(with_foreign)]
pub trait ChatListener: Send + Sync {
    fn on_chat(&self, screen: ChatScreen, changes: Vec<RowChange>);
}

/// What the presenter holds between one screen and the next.
struct Held {
    local: Local,
    answers: Vec<String>,
    first_prompt: Option<String>,
    /// The first prompt seen in the view, kept after the view evicts the row that held it.
    prompt: screens::FirstPrompt,
    workspace: Option<String>,
    /// The session's id, which a person types on the computer to approve a stopped phone.
    session: String,
    /// The rows of the last screen worked out, so the next is told as changes to them.
    rows: Vec<RowModel>,
}

impl Held {
    /// What the screen knows besides the view and the app's own state, the same wherever it is
    /// worked out.
    fn context<'a>(&'a self, trust: Option<&'a serde_json::Value>) -> Context<'a> {
        Context {
            answers: &self.answers,
            trust,
            first_prompt: self.prompt.title(self.first_prompt.as_deref()),
            workspace: self.workspace.as_deref(),
            session: Some(&self.session),
        }
    }
}

/// The screens waiting to be told, and whether a thread is telling them.
///
/// A screen is worked out and queued under this lock, so the queue holds the screens in the
/// order they were made, each with the changes from the one before. One thread at a time tells
/// them, outside every lock, so a listener may call back into the presenter: a screen it makes is
/// queued and told after the one being told, on the thread already telling.
pub(crate) struct Telling<T> {
    queue: VecDeque<T>,
    busy: bool,
}

impl<T> Default for Telling<T> {
    fn default() -> Self {
        Self {
            queue: VecDeque::new(),
            busy: false,
        }
    }
}

impl<T> Telling<T> {
    /// Queue `screen` and say whether the caller is to tell the queue, where no thread is.
    pub(crate) fn queue(&mut self, screen: T) -> bool {
        self.queue.push_back(screen);
        !std::mem::replace(&mut self.busy, true)
    }

    /// The next screen to tell, or none, which ends this thread's telling.
    pub(crate) fn next(&mut self) -> Option<T> {
        let next = self.queue.pop_front();
        self.busy = next.is_some();
        next
    }
}

/// A screen to tell the platform: the screen, the changes to the rows it was told before, and the
/// rows the screen holds.
struct Told {
    screen: ChatScreen,
    changes: Vec<RowChange>,
    rows: Vec<RowModel>,
}

/// An action the person started that has not ended: the state it set in the app's own state.
#[derive(Clone, Copy)]
enum Action {
    Send,
    /// An answer to the question in this row, of this request; none for the trust question.
    Reply(Option<u64>, Option<u64>),
    /// A cancel sent while the question in this row was waiting.
    Cancel(Option<u64>),
}

/// Ends an action as one of unknown outcome where its future is dropped before it ended, as when
/// the platform gives up the call, so the control it holds back works again.
struct Unfinished<'a> {
    presenter: &'a ChatPresenter,
    action: Option<Action>,
}

impl<'a> Unfinished<'a> {
    fn new(presenter: &'a ChatPresenter, action: Action) -> Self {
        Self {
            presenter,
            action: Some(action),
        }
    }

    /// The action ended, and its caller says how.
    fn ended(mut self) {
        self.action = None;
    }
}

impl Drop for Unfinished<'_> {
    fn drop(&mut self) {
        let Some(action) = self.action.take() else {
            return;
        };
        let unknown = || Ended::Unknown(Problem::Failed);
        match action {
            Action::Send => self.presenter.update(|local| {
                local.end_send(unknown());
                true
            }),
            Action::Reply(row, request) => {
                let still_waiting = self.presenter.still_waiting(row);
                self.presenter.update(|local| {
                    local.end_reply(row, unknown(), still_waiting);
                    if let Some(request) = request {
                        // An answer the view already showed resolved keeps what that said.
                        local.gave_up(row.filter(|_| still_waiting), request);
                    }
                    true
                })
            }
            Action::Cancel(row) => self.presenter.update(|local| {
                local.end_cancel(row, Err(unknown()));
                true
            }),
        };
    }
}

/// The chat screen of one open session.
#[derive(uniffi::Object)]
pub struct ChatPresenter {
    session: Arc<SessionHandle>,
    link: Arc<Link>,
    listener: Arc<dyn ChatListener>,
    held: Mutex<Held>,
    /// The screens worked out and not yet told, in the order they were made.
    telling: Mutex<Telling<Told>>,
    /// The rows of the last screen told to the platform, which a screen still queued is told as
    /// changes to.
    told: Mutex<Vec<RowModel>>,
    /// The app has left the session, so nothing more is told.
    stopped: std::sync::atomic::AtomicBool,
    subscription: Mutex<Option<u64>>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// What a request was about, which decides how a refusal for going past the ceiling reads.
#[derive(Clone, Copy)]
pub(crate) enum About<'a> {
    /// A request, or a join, of this session.
    Session(&'a str),
    /// A session not yet opened.
    NewSession,
}

/// How a request ended, as the app's own state holds it.
pub(crate) fn ended<T>(result: &Result<T, core::ClientError>, about: About<'_>) -> Ended {
    let Err(error) = result else {
        return Ended::Done;
    };
    match (error.refusal_reason(), about) {
        (Some(core::RefusalReason::PastCeiling), About::Session(session)) => {
            return Ended::Refused(Problem::stopped(session));
        }
        (Some(core::RefusalReason::PastCeiling), About::NewSession) => {
            return Ended::Refused(Problem::PastCeilingAtStart);
        }
        // The host gives a grant's reason only for a join, never for a session not yet opened.
        (Some(core::RefusalReason::OneTurnGrant), About::Session(_)) => {
            return Ended::Refused(Problem::KeptOut);
        }
        (Some(core::RefusalReason::OneTurnGrant), About::NewSession) | (None, _) => {}
    }
    match BindingError::from(error.clone()) {
        BindingError::StaleAction { .. } => Ended::Refused(Problem::NotWaiting),
        BindingError::Unsupported { detail } => Ended::Refused(Problem::not_sent(&detail)),
        BindingError::Rpc {
            code,
            outcome: Outcome::Rejected,
            ..
        } if code == "turn_in_flight" => Ended::Refused(Problem::TurnRunning),
        BindingError::Rpc {
            code,
            outcome: Outcome::Rejected,
            ..
        } => Ended::Refused(Problem::refused(&code)),
        BindingError::Rpc { code, .. } => Ended::Unknown(Problem::refused(&code)),
        _ => Ended::Unknown(Problem::Failed),
    }
}

fn end_reason(reason: core::EndReason) -> screens::EndReason {
    match reason {
        core::EndReason::Detached => screens::EndReason::Detached,
        core::EndReason::SequenceGap => screens::EndReason::SequenceGap,
        core::EndReason::ProtocolError => screens::EndReason::ProtocolError,
        core::EndReason::ConnectionLost => screens::EndReason::ConnectionLost,
    }
}

/// The view's own fields of the question waiting, which are what the presenter reads.
pub(crate) fn waiting_of(view: &core::ViewState) -> Option<screens::Pending> {
    view.pending.as_ref().map(|pending| screens::Pending {
        row: pending.row,
        request: pending.request,
        kind: pending.kind.clone(),
        supported: pending.supported,
        data: pending.data.clone(),
    })
}

/// The session's view as the presenter reads it, with `pending` the question waiting in it.
pub(crate) fn view_of<'a>(
    view: &'a core::ViewState,
    pending: Option<&'a screens::Pending>,
) -> View<'a> {
    View {
        status: view.status,
        pending,
        rows: &view.rows,
        omitted: view.omitted,
        actor: view.actor.as_deref(),
        ended: view.ended.as_ref().map(|end| end_reason(end.reason)),
        stopped: view.stopped.as_deref(),
    }
}

impl ChatPresenter {
    fn about(&self) -> About<'_> {
        About::Session(self.session.session.id())
    }

    fn view(&self) -> Option<Arc<core::ViewState>> {
        self.session.session.view()
    }

    /// The row of the question waiting in the view, where its request is `request`.
    fn waiting_row(&self, request: u64) -> Option<u64> {
        self.view()
            .and_then(|view| {
                view.pending
                    .as_ref()
                    .map(|pending| (pending.row, pending.request))
            })
            .filter(|(_, waiting)| *waiting == request)
            .map(|(row, _)| row)
    }

    fn still_waiting(&self, row: Option<u64>) -> bool {
        row.is_some()
            && self
                .view()
                .and_then(|view| view.pending.as_ref().map(|pending| pending.row))
                == row
    }

    /// Work out the screen and tell the platform, where the session has a view.
    fn tell(&self) {
        if self.stopped.load(std::sync::atomic::Ordering::SeqCst) {
            return;
        }
        let mut telling = lock(&self.telling);
        let Some(view) = self.view() else {
            return;
        };
        let trust = self.session.session.startup_trust();
        let pending = waiting_of(&view);
        let screen_changes = {
            let mut held = lock(&self.held);
            // The client tells its listeners when a reply settles, so a given-up answer it no
            // longer holds is let go here and the card's answers work again.
            if held
                .local
                .given_up()
                .is_some_and(|request| !self.session.session.replying(request))
            {
                held.local.let_go();
            }
            held.local.set_stopped(view.stopped.is_some());
            let read = view_of(&view, pending.as_ref());
            held.prompt.observe(&read);
            let context = held.context(trust.as_ref());
            let (screen, rows) = chat_screen(screens::chat(&read, &held.local, &context));
            let changes = screens::changes(&held.rows, &rows);
            held.rows.clone_from(&rows);
            (screen, changes, rows)
        };
        let (screen, changes, rows) = screen_changes;
        let changes = changes.into_iter().map(RowChange::from).collect();
        if !telling.queue(Told {
            screen,
            changes,
            rows,
        }) {
            return;
        }
        drop(telling);
        loop {
            let Some(Told {
                screen,
                changes,
                rows,
            }) = lock(&self.telling).next()
            else {
                return;
            };
            if self.stopped.load(std::sync::atomic::Ordering::SeqCst) {
                continue;
            }
            *lock(&self.told) = rows;
            // UniFFI makes a throw in the platform's listener a panic. That screen is lost, and
            // the next is told as changes to the rows it would have held.
            let _told = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                self.listener.on_chat(screen, changes);
            }));
        }
    }

    /// Whether an answer to `request`, or to the trust question where it is none, works now as
    /// the card on screen says, a yes needing the card read to its end where it waits for that.
    fn may_answer(&self, request: Option<u64>, yes: bool) -> bool {
        let Some(view) = self.view() else {
            return false;
        };
        // An answer to this request that the platform gave up may still be held by the client,
        // which refuses another until its reply or its deadline. A tap waits on that quietly.
        if let Some(request) =
            request.filter(|request| lock(&self.held).local.answer_given_up(*request))
        {
            if self.session.session.replying(request) {
                return false;
            }
            lock(&self.held).local.let_go();
        }
        let answering = {
            let trust = self.session.session.startup_trust();
            let pending = waiting_of(&view);
            let held = lock(&self.held);
            let context = held.context(trust.as_ref());
            screens::answering(
                &view_of(&view, pending.as_ref()),
                &held.local,
                &context,
                request,
                yes,
            )
        };
        match answering {
            Answering::May => true,
            // A tap for a question no longer on screen says so, as a refused answer does.
            Answering::NotWaiting => {
                self.update(|local| {
                    local.report(Problem::NotWaiting);
                    true
                });
                false
            }
            // The card's buttons already show that its answer does not work now.
            Answering::HeldBack => false,
        }
    }

    /// Start an answer to `request`, or to the trust question where it is none, only if its card
    /// still allows it. This is the check of [`Self::may_answer`] made again under the one hold of
    /// the app's own state that starts the reply, so the app cannot leave the foreground, nor
    /// another answer begin, between the check and the start.
    pub(crate) fn begin_answer(
        &self,
        request: Option<u64>,
        yes: bool,
        row: Option<u64>,
        decision: Option<Decision>,
    ) -> bool {
        self.begin_with(request, yes, row, decision, |_, _| Some(()))
            .is_some()
    }

    /// [`Self::begin_answer`], where `make` works out what is sent from the view and the app's own
    /// state under the same hold, so what is sent is what the card showed at the start and not an
    /// earlier copy of a draft the person has since changed. None where the answer did not begin,
    /// or where `make` gives none.
    pub(crate) fn begin_with<T>(
        &self,
        request: Option<u64>,
        yes: bool,
        row: Option<u64>,
        decision: Option<Decision>,
        make: impl FnOnce(&View<'_>, &Local) -> Option<T>,
    ) -> Option<T> {
        let view = self.view()?;
        let trust = self.session.session.startup_trust();
        let pending = waiting_of(&view);
        let begun = {
            let mut guard = lock(&self.held);
            let held = &mut *guard;
            let context = held.context(trust.as_ref());
            let read = view_of(&view, pending.as_ref());
            let answering = screens::answering(&read, &held.local, &context, request, yes);
            // A question that went from the screen between the two checks is said, as in the first.
            if answering == Answering::NotWaiting {
                held.local.report(Problem::NotWaiting);
            }
            if answering == Answering::May {
                make(&read, &held.local).filter(|_| held.local.start_reply(row, decision))
            } else {
                None
            }
        };
        self.tell();
        begun
    }

    /// `change` of the app's own state, given the session's view, and the screen told after it.
    fn with_view(&self, change: impl FnOnce(&View<'_>, &mut Local)) {
        if let Some(view) = self.view() {
            let pending = waiting_of(&view);
            change(
                &view_of(&view, pending.as_ref()),
                &mut lock(&self.held).local,
            );
        }
        self.tell();
    }

    /// Answer the agent's questions of `request`: with the answers the card shows, or, where
    /// `declining`, with `null` to each, which records the question as rejected where there is at
    /// least one. The answers are worked out as the reply starts.
    async fn answer(&self, request: u64, declining: bool) {
        let row = self.waiting_row(request);
        let Some(answers) = self.begin_with(Some(request), !declining, row, None, |view, local| {
            if declining {
                screens::declined(view, request)
            } else {
                screens::answers_to_send(view, local, request)
            }
        }) else {
            return;
        };
        let questions = answers.len();
        let read = answers
            .iter()
            .map(core::AskAnswer::from_json)
            .collect::<Result<Vec<_>, _>>();
        let unfinished = Unfinished::new(self, Action::Reply(row, Some(request)));
        let result = match read {
            Ok(answers) => self.session.session.answer(request, &answers).await,
            Err(error) => Err(error),
        };
        unfinished.ended();
        let still_waiting = self.still_waiting(row);
        let ended = ended(&result, self.about());
        self.update(|local| {
            if let (Ended::Done, true, Some(row)) = (&ended, declining, row) {
                local.declined(row, questions);
            }
            local.end_reply(row, ended, still_waiting);
            true
        });
    }

    fn update(&self, change: impl FnOnce(&mut Local) -> bool) -> bool {
        let done = change(&mut lock(&self.held).local);
        self.tell();
        done
    }
}

#[uniffi::export]
impl ChatPresenter {
    /// The chat screen of `session`, reached through `link`, told to `listener` now and each time
    /// it changes. `answers` are the kinds the connection may answer, empty for a `read` grant.
    /// `workspace` is the one the session was opened in, `first_prompt` the list's, and
    /// `foreground` whether the app is in the foreground as the presenter is made.
    #[uniffi::constructor]
    pub fn new(
        link: Arc<Link>,
        session: Arc<SessionHandle>,
        answers: Vec<String>,
        workspace: Option<String>,
        first_prompt: Option<String>,
        foreground: bool,
        listener: Arc<dyn ChatListener>,
    ) -> Arc<Self> {
        let mut local = Local::new();
        local.set_foreground(foreground);
        let session_id = session.session.id().to_owned();
        let presenter = Arc::new(Self {
            session,
            link,
            listener,
            held: Mutex::new(Held {
                local,
                answers,
                first_prompt,
                prompt: screens::FirstPrompt::default(),
                workspace,
                session: session_id,
                rows: Vec::new(),
            }),
            telling: Mutex::new(Telling::default()),
            told: Mutex::new(Vec::new()),
            stopped: std::sync::atomic::AtomicBool::new(false),
            subscription: Mutex::new(None),
        });
        let weak: Weak<Self> = Arc::downgrade(&presenter);
        let number = presenter.session.session.subscribe(move |_| {
            if let Some(presenter) = weak.upgrade() {
                presenter.tell();
            }
        });
        *lock(&presenter.subscription) = Some(number);
        presenter.tell();
        presenter
    }

    /// The rows of the last screen told to the platform, whole, for a platform that draws the
    /// screen again. A screen still to be told is told as changes to these.
    pub fn rows(&self) -> Vec<ScreenRow> {
        lock(&self.told)
            .iter()
            .cloned()
            .map(ScreenRow::from)
            .collect()
    }

    /// The app came to the foreground or left it. A question is answered only in the foreground.
    pub fn set_foreground(&self, foreground: bool) {
        self.update(|local| {
            local.set_foreground(foreground);
            true
        });
    }

    /// The sessions list's first prompt for the session, once it has one.
    pub fn set_first_prompt(&self, first_prompt: Option<String>) {
        lock(&self.held).first_prompt = first_prompt;
        self.tell();
    }

    /// Send `text` through the link, which keeps it before its line is written. Returns whether
    /// the host accepted it, so the platform takes the sent text off the front of its field.
    pub async fn send(&self, text: String) -> bool {
        if !self.update(Local::start_send) {
            return false;
        }
        let unfinished = Unfinished::new(self, Action::Send);
        let result = self.link.link.send(&self.session.session, &text).await;
        unfinished.ended();
        let ended = ended(&result, self.about());
        let accepted = ended == Ended::Done;
        self.update(|local| {
            local.end_send(ended);
            true
        });
        accepted
    }

    /// Approve or reject the question the card showed, by the request it showed.
    pub async fn decide(&self, request: u64, approve: bool) {
        if !self.may_answer(Some(request), approve) {
            return;
        }
        let row = self.waiting_row(request);
        let decision = if approve {
            Decision::Approved
        } else {
            Decision::Rejected
        };
        if !self.begin_answer(Some(request), approve, row, Some(decision)) {
            return;
        }
        let answer = if approve {
            core::Decision::Approve
        } else {
            core::Decision::Reject
        };
        let unfinished = Unfinished::new(self, Action::Reply(row, Some(request)));
        let result = self.session.session.decide(request, answer, &[]).await;
        unfinished.ended();
        let still_waiting = self.still_waiting(row);
        self.update(|local| {
            local.end_reply(row, ended(&result, self.about()), still_waiting);
            true
        });
    }

    /// The person has read the card of `request` to its end, which the platform measures. The
    /// card's yes works from then on.
    pub fn read_to_end(&self, request: u64) {
        self.update(|local| {
            local.read_to_end(request);
            true
        });
    }

    /// The person changed the text in the message field, so the line about the send it refused
    /// goes, and the line about any other problem stays.
    pub fn edited(&self) {
        // The screen is drawn again only where a line went, since this is called for each character typed.
        if lock(&self.held).local.edited() {
            self.tell();
        }
    }

    /// The person took or dropped choice `index` of the question at `prompt` of the agent's
    /// questions the card showed as `request`.
    pub fn choose(&self, request: u64, prompt: u64, index: u64) {
        let Ok(prompt) = usize::try_from(prompt) else {
            return;
        };
        self.with_view(|view, local| screens::choose(view, local, request, prompt, index));
    }

    /// The person's typed text for the question at `prompt` of the agent's questions the card
    /// showed as `request` is now `text`.
    pub fn type_answer(&self, request: u64, prompt: u64, text: String) {
        let Ok(prompt) = usize::try_from(prompt) else {
            return;
        };
        self.with_view(|view, local| screens::type_answer(view, local, request, prompt, text));
    }

    /// Send the answers the card shows for the agent's questions it showed as `request`. Nothing
    /// is sent while no question has an answer.
    pub async fn send_answers(&self, request: u64) {
        if !self.may_answer(Some(request), true) {
            return;
        }
        self.answer(request, false).await;
    }

    /// Decline the agent's questions the card showed as `request`, which answers `null` to each.
    pub async fn decline(&self, request: u64) {
        if !self.may_answer(Some(request), false) {
            return;
        }
        self.answer(request, true).await;
    }

    /// Answer the startup question about trust.
    pub async fn trust(&self, trusted: bool) {
        if !self.may_answer(None, trusted) {
            return;
        }
        if !self.begin_answer(None, trusted, None, None) {
            return;
        }
        let unfinished = Unfinished::new(self, Action::Reply(None, None));
        let result = self.session.session.answer_trust(trusted, &[]).await;
        unfinished.ended();
        self.update(|local| {
            local.end_reply(None, ended(&result, self.about()), false);
            true
        });
    }

    /// Cancel the turn on screen, which refuses any question it waits on.
    pub async fn cancel(&self) {
        if !self.update(Local::start_cancel) {
            return;
        }
        let view = self.view();
        let waiting_row = view
            .as_ref()
            .and_then(|view| view.pending.as_ref().map(|pending| pending.row));
        // The client names the turn on screen itself, and names none while a send is unanswered
        // or the view is not current.
        let unfinished = Unfinished::new(self, Action::Cancel(waiting_row));
        let result = self.session.session.cancel(None).await;
        unfinished.ended();
        let stopped = match &result {
            // Only the host's word that the turn had ended says nothing was stopped: a cancel that
            // named no turn is not told it.
            Ok(cancelled) => Ok(cancelled.cancelled != Some(false)),
            Err(_) => Err(ended(&result, self.about())),
        };
        self.update(|local| {
            local.end_cancel(waiting_row, stopped);
            true
        });
    }

    /// Close the session on the host, which the person chose. Returns whether the view is detached.
    /// Not named `close`, which each generated class already has for freeing the Rust object.
    pub async fn close_on_host(&self) -> bool {
        let result = self.session.session.close().await;
        let detached = matches!(&result, Ok(outcome) if outcome.view_detached);
        if let Err(error) = &result {
            let problem = match ended(&Err::<(), _>(error.clone()), self.about()) {
                Ended::Refused(problem) | Ended::Unknown(problem) => problem,
                Ended::Done => Problem::Failed,
            };
            self.update(|local| {
                local.report(problem);
                true
            });
        }
        detached
    }

    /// Stop telling the platform, for a session the app has left. An action still in flight ends
    /// without telling it.
    ///
    /// The subscription number is taken before `unsubscribe` is called, so the subscription lock
    /// is not held while the session locks its own state. A second call, and the one from `Drop`,
    /// finds no number and does not unsubscribe again.
    pub fn stop(&self) {
        self.stopped
            .store(true, std::sync::atomic::Ordering::SeqCst);
        let number = lock(&self.subscription).take();
        if let Some(number) = number {
            self.session.session.unsubscribe(number);
        }
    }
}

impl Drop for ChatPresenter {
    fn drop(&mut self) {
        self.stop();
    }
}
