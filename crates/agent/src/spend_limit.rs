//! The most a session may spend before it asks (TURN-8).
//!
//! A count of tokens the backends reported, or of Leo Premium credentials spent, compared with a
//! number the person set. Nothing here reads a reply or a tool result, so the stop depends on no
//! content.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use bravebot_config::limit::{Limit, Unit};

use bravebot_core::ask::{Answer, Asking, Choice, Question, Series};
use bravebot_core::event::Sink;
use bravebot_core::policy::{AfterAskingAhead, AfterSpendLimit, Policy};
use bravebot_i18n::t;

use crate::confirm::Confirmer;
use crate::report::Reporter;

/// How many times a figure that is not a usable limit is asked about again before the turn stops.
const MOST_ASKS: usize = 3;

/// A session's limit and the credentials it has spent, shared between the session that sets the
/// one and the turns that add to the other.
///
/// Shared rather than copied into each turn so that `/limit` typed while a turn runs reaches that
/// turn's next request, and so that the figure a person gives at the question is the session's
/// afterwards.
#[derive(Debug, Clone, Default)]
pub struct SpendLimit(Arc<Shared>);

#[derive(Debug, Default)]
struct Shared {
    limit: Mutex<Option<Limit>>,
    credits: AtomicU64,
    /// The share of the limit, in percent, at or under which the person is asked once before the
    /// limit is reached. Zero is no question.
    ask_percent_left: AtomicU64,
    /// Whether that question was put in this session, whatever the answer was.
    asked_ahead: AtomicBool,
}

impl SpendLimit {
    pub fn new(limit: Option<Limit>) -> Self {
        let handle = Self::default();
        handle.set(limit);
        handle
    }

    /// The limit, or `None` for no limit.
    pub fn limit(&self) -> Option<Limit> {
        *self.0.limit.lock().unwrap_or_else(|held| held.into_inner())
    }

    /// Set the limit. A figure of zero is no limit: a ceiling of nothing would stop the first
    /// request.
    pub fn set(&self, limit: Option<Limit>) {
        *self.0.limit.lock().unwrap_or_else(|held| held.into_inner()) =
            limit.filter(|limit| limit.figure > 0);
    }

    /// Credentials the session's turns have spent, delegates included.
    pub fn credits(&self) -> u64 {
        self.0.credits.load(Ordering::Relaxed)
    }

    /// Count one credential spent.
    pub(crate) fn add_credit(&self) {
        self.0.credits.fetch_add(1, Ordering::Relaxed);
    }

    /// Start counting credentials again, for a session that begins afresh.
    pub fn forget_credits(&self) {
        self.0.credits.store(0, Ordering::Relaxed);
    }

    /// The share of the limit, in percent, that is left when the person is asked once before the
    /// limit is reached, or `None` for no such question.
    pub fn ask_percent_left(&self) -> Option<u64> {
        Some(self.0.ask_percent_left.load(Ordering::Relaxed)).filter(|percent| *percent > 0)
    }

    /// Set the share left that asks the question before the limit. Zero, or a share of a hundred
    /// or more, is no question: the first would ask before the first request and the second could
    /// never be told from the limit itself.
    pub fn set_ask_percent_left(&self, percent: Option<u64>) {
        let percent = percent.filter(|percent| (1..100).contains(percent));
        self.0
            .ask_percent_left
            .store(percent.unwrap_or(0), Ordering::Relaxed);
    }

    /// Whether the question before the limit was put in this session. It is put once, so the
    /// answer is kept here and not worked out again from the figures.
    pub fn asked_ahead(&self) -> bool {
        self.0.asked_ahead.load(Ordering::Relaxed)
    }

    /// Start the session's one question before the limit again, for a session that begins afresh.
    pub fn forget_the_question_ahead(&self) {
        self.0.asked_ahead.store(false, Ordering::Relaxed);
    }

    /// Whether the person is due the question before the limit: a share is set, the question was
    /// not put yet, and what is left of `limit` is at or under that share of it.
    ///
    /// Counts and the person's own figures only. The product is taken in 128 bits so a figure near
    /// the top of 64 bits cannot wrap.
    fn due_ahead(&self, limit: Limit, spent: u64) -> bool {
        let Some(percent) = self.ask_percent_left() else {
            return false;
        };
        if self.asked_ahead() || spent >= limit.figure {
            return false;
        }
        let left = u128::from(limit.figure - spent);
        left * 100 <= u128::from(limit.figure) * u128::from(percent)
    }
}

/// What the turn does after the limit was reached.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Held {
    /// Under the limit, or the person raised or lifted it.
    Go,
    /// The person chose to stop, or could not be asked.
    Stop,
}

/// The row that ends the turn. First, so a bare Enter on the question is the safe answer.
const STOP: usize = 0;
/// The row that goes on with no limit, or, in the question before the limit, under the same one.
const WITHOUT_A_LIMIT: usize = 1;
/// The row of the question before the limit that goes on under the limit the session has.
const GO_ON_AHEAD: usize = 1;

/// The question before the limit, built from counts and fixed words, with a key of its own as
/// [`asking`] gives its question.
fn asking_ahead(spent: u64, limit: Limit, rejected: Option<&str>) -> Asking {
    let unit = noun(limit.unit);
    let mut prompt = t!(
        spend_limit_ahead,
        spent = spent,
        limit = limit.figure,
        left = limit.figure.saturating_sub(spent),
        unit = unit
    );
    if let Some(text) = rejected {
        prompt.push(' ');
        prompt.push_str(&t!(
            spend_limit_not_a_limit,
            text = text,
            spent = spent,
            unit = unit
        ));
    }
    prompt.push(' ');
    prompt.push_str(match limit.unit {
        Unit::Tokens => t!(spend_limit_how_to_raise),
        Unit::Credits => t!(spend_limit_how_to_raise_credits),
    });
    question(
        prompt,
        vec![
            Choice::new(t!(spend_limit_stop), None),
            Choice::new(t!(spend_limit_go_on), None),
        ],
    )
}

/// The question, with the words and rows given and a key that is new each time.
fn question(prompt: String, rows: Vec<Choice>) -> Asking {
    static ASKED: AtomicU64 = AtomicU64::new(0);
    let mut asking = bravebot_core::ask::asking(&Series::new(vec![Question::new(
        t!(spend_limit_header),
        prompt,
        rows,
        false,
    )]));
    for prompt in &mut asking.prompts {
        prompt.key = format!("spend limit {}", ASKED.fetch_add(1, Ordering::Relaxed));
    }
    asking
}

/// The question, built from counts and fixed words.
///
/// Its key is new each time. An interface remembers the answer to a question by its key, and an
/// answer to this one is about the moment it was asked: the same figures can come back after a
/// stop, and drawing nothing then would stop the turn on an answer nobody gave.
fn asking(spent: u64, limit: Limit, rejected: Option<&str>) -> Asking {
    let unit = noun(limit.unit);
    let mut prompt = t!(
        spend_limit_reached,
        spent = spent,
        limit = limit.figure,
        unit = unit
    );
    if let Some(text) = rejected {
        prompt.push(' ');
        prompt.push_str(&t!(
            spend_limit_not_a_limit,
            text = text,
            spent = spent,
            unit = unit
        ));
    }
    prompt.push(' ');
    prompt.push_str(match limit.unit {
        Unit::Tokens => t!(spend_limit_how_to_raise),
        Unit::Credits => t!(spend_limit_how_to_raise_credits),
    });
    question(
        prompt,
        vec![
            Choice::new(t!(spend_limit_stop), None),
            Choice::new(t!(spend_limit_without_a_limit), None),
        ],
    )
}

/// The noun a limit's sentences count in.
pub fn noun(unit: Unit) -> &'static str {
    match unit {
        Unit::Tokens => t!(limit_unit_tokens),
        Unit::Credits => t!(limit_unit_credits),
    }
}

/// What the session has spent, in the unit a limit counts.
pub fn spent_in(unit: Unit, limit: &SpendLimit, tokens: u64) -> u64 {
    match unit {
        Unit::Tokens => tokens,
        Unit::Credits => limit.credits(),
    }
}

/// Let the turn go on while it is under its limit, and put the question once it is not.
///
/// `tokens` is the session's total including this turn so far, and the credentials spent are read
/// from `limit`, whichever the limit counts. The person is asked whether to stop, to go on without
/// a limit, or to go on under the figure they type; the answer is recorded in the trail and, when
/// it changes the limit, written back to `limit`. No permission rule and no mode answers it, and
/// an interface that cannot ask stops the turn.
pub(crate) fn hold<S, C, R>(
    limit: &SpendLimit,
    tokens: u64,
    round: usize,
    policy: &mut Policy<'_, S>,
    confirmer: &mut C,
    reporter: &mut R,
) -> Held
where
    S: Sink,
    C: Confirmer + ?Sized,
    R: Reporter + ?Sized,
{
    let Some(ceiling) = limit.limit() else {
        return Held::Go;
    };
    let spent = spent_in(ceiling.unit, limit, tokens);
    if spent < ceiling.figure {
        if limit.due_ahead(ceiling, spent) {
            return hold_ahead(limit, ceiling, spent, round, policy, confirmer, reporter);
        }
        return Held::Go;
    }
    let unit = noun(ceiling.unit);
    let mut rejected: Option<String> = None;
    for _ in 0..MOST_ASKS {
        let answers = confirmer.ask_user(&asking(spent, ceiling, rejected.as_deref()));
        let then = match answers.as_slice() {
            [Answer::Chosen(rows)] if rows.as_slice() == [WITHOUT_A_LIMIT] => {
                AfterSpendLimit::Lifted
            }
            [Answer::Chosen(rows)] if rows.as_slice() == [STOP] => AfterSpendLimit::Stopped,
            [Answer::Typed(text)] => {
                match bravebot_config::limit::parse(text, ceiling.unit)
                    .filter(|raised| raised.unit == ceiling.unit && raised.figure > spent)
                {
                    Some(raised) => AfterSpendLimit::Raised(raised.figure),
                    None => {
                        rejected = Some(text.clone());
                        continue;
                    }
                }
            }
            _ => AfterSpendLimit::Unanswered,
        };
        policy.record_spend_limit(round, spent, ceiling.figure, ceiling.unit.word(), then);
        return match then {
            AfterSpendLimit::Raised(figure) => {
                limit.set(Some(Limit {
                    unit: ceiling.unit,
                    figure,
                }));
                reporter.notice(t!(spend_limit_raised, limit = figure, unit = unit));
                Held::Go
            }
            AfterSpendLimit::Lifted => {
                limit.set(None);
                reporter.notice(t!(spend_limit_lifted).to_string());
                Held::Go
            }
            AfterSpendLimit::Stopped | AfterSpendLimit::Unanswered => {
                reporter.notice(t!(
                    spend_limit_stopped,
                    spent = spent,
                    limit = ceiling.figure,
                    unit = unit
                ));
                Held::Stop
            }
        };
    }
    policy.record_spend_limit(
        round,
        spent,
        ceiling.figure,
        ceiling.unit.word(),
        AfterSpendLimit::Unanswered,
    );
    reporter.notice(t!(
        spend_limit_stopped,
        spent = spent,
        limit = ceiling.figure,
        unit = unit
    ));
    Held::Stop
}

/// Put the question before the limit, once, while the session is still under it (TURN-8).
///
/// The question is recorded as put before it is asked, so a stop, a declined question and a figure
/// that is no limit each leave it asked: it is never put twice. The person may stop, go on under the
/// limit they have, or type a new one in the limit's unit above what is spent. Typing no limit at
/// all is the question at the limit, which still comes when the limit is reached.
fn hold_ahead<S, C, R>(
    limit: &SpendLimit,
    ceiling: Limit,
    spent: u64,
    round: usize,
    policy: &mut Policy<'_, S>,
    confirmer: &mut C,
    reporter: &mut R,
) -> Held
where
    S: Sink,
    C: Confirmer + ?Sized,
    R: Reporter + ?Sized,
{
    limit.0.asked_ahead.store(true, Ordering::Relaxed);
    let unit = noun(ceiling.unit);
    let mut rejected: Option<String> = None;
    for _ in 0..MOST_ASKS {
        let answers = confirmer.ask_user(&asking_ahead(spent, ceiling, rejected.as_deref()));
        let then = match answers.as_slice() {
            [Answer::Chosen(rows)] if rows.as_slice() == [GO_ON_AHEAD] => AfterAskingAhead::WentOn,
            [Answer::Chosen(rows)] if rows.as_slice() == [STOP] => AfterAskingAhead::Stopped,
            [Answer::Typed(text)] => {
                match bravebot_config::limit::parse(text, ceiling.unit)
                    .filter(|raised| raised.unit == ceiling.unit && raised.figure > spent)
                {
                    Some(raised) => AfterAskingAhead::Raised(raised.figure),
                    None => {
                        rejected = Some(text.clone());
                        continue;
                    }
                }
            }
            _ => AfterAskingAhead::Unanswered,
        };
        policy.record_spend_limit_ahead(round, spent, ceiling.figure, ceiling.unit.word(), then);
        return match then {
            AfterAskingAhead::Raised(figure) => {
                limit.set(Some(Limit {
                    unit: ceiling.unit,
                    figure,
                }));
                reporter.notice(t!(spend_limit_raised, limit = figure, unit = unit));
                Held::Go
            }
            AfterAskingAhead::WentOn => Held::Go,
            AfterAskingAhead::Stopped | AfterAskingAhead::Unanswered => {
                reporter.notice(t!(
                    spend_limit_stopped_ahead,
                    spent = spent,
                    limit = ceiling.figure,
                    unit = unit
                ));
                Held::Stop
            }
        };
    }
    policy.record_spend_limit_ahead(
        round,
        spent,
        ceiling.figure,
        ceiling.unit.word(),
        AfterAskingAhead::Unanswered,
    );
    reporter.notice(t!(
        spend_limit_stopped_ahead,
        spent = spent,
        limit = ceiling.figure,
        unit = unit
    ));
    Held::Stop
}

#[cfg(test)]
mod tests {
    use super::*;

    /// ASK-9: a spend limit is a decision about the person's money, so its question waits for them.
    /// Rejects: a flag set on every question the driver puts.
    #[test]
    fn the_spend_limit_question_is_never_closed_when_nobody_answers() {
        assert!(!asking(900, Limit::tokens(500), None).closes_when_idle);
    }

    #[test]
    fn a_limit_is_none_until_one_is_set_and_zero_clears_it() {
        let limit = SpendLimit::default();
        assert_eq!(limit.limit(), None);
        limit.set(Some(Limit::tokens(500)));
        assert_eq!(limit.limit(), Some(Limit::tokens(500)));
        limit.set(Some(Limit::credits(0)));
        assert_eq!(limit.limit(), None);
        limit.set(Some(Limit::credits(3)));
        limit.set(None);
        assert_eq!(limit.limit(), None);
        assert_eq!(
            SpendLimit::new(Some(Limit::credits(7))).limit(),
            Some(Limit::credits(7))
        );
    }

    #[test]
    fn a_clone_shares_the_figure_and_the_credits_with_the_session_that_set_it() {
        let session = SpendLimit::new(Some(Limit::tokens(100)));
        let turn = session.clone();
        turn.set(Some(Limit::credits(9)));
        turn.add_credit();
        turn.add_credit();
        assert_eq!(session.limit(), Some(Limit::credits(9)));
        assert_eq!(session.credits(), 2);
        session.forget_credits();
        assert_eq!(turn.credits(), 0);
    }

    #[test]
    fn every_question_has_a_key_of_its_own() {
        let first = asking(10, Limit::tokens(10), None);
        let second = asking(10, Limit::tokens(10), None);
        assert_ne!(first.prompts[0].key, second.prompts[0].key);
    }

    #[test]
    fn the_first_row_is_the_one_that_stops() {
        let asked = asking(10, Limit::tokens(10), None);
        assert_eq!(asked.prompts[0].rows[STOP].label, t!(spend_limit_stop));
        assert_eq!(
            asked.prompts[0].rows[WITHOUT_A_LIMIT].label,
            t!(spend_limit_without_a_limit)
        );
    }

    #[test]
    fn the_question_names_what_the_limit_counts() {
        let tokens = asking(10, Limit::tokens(10), None).prompts[0]
            .question
            .clone();
        let credits = asking(10, Limit::credits(10), None).prompts[0]
            .question
            .clone();
        assert!(
            tokens.contains("10 tokens") && tokens.contains("such as 2m"),
            "{tokens}"
        );
        assert!(
            credits.contains("10 credits") && credits.contains("such as 200"),
            "{credits}"
        );
        assert!(!credits.contains("tokens"), "{credits}");
    }
}
