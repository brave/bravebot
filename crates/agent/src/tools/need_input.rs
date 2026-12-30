//! `need_input`: a delegate stops and puts one question to the planner that started it, and the
//! planner's answer is the call's result (issue 5682).
//!
//! The question is held on the delegate's [`DelegateStop`] and the call blocks until the planner
//! answers, the stop is asked for, the turn is cancelled, the turn closes its questions because it
//! will answer no more, or the planner is shown the question and replies without answering it. At
//! most [`MOST_QUESTIONS`] are put, each at most [`MOST_QUESTION_CHARACTERS`] long. A context that
//! has read content it does not trust, or holds private content, may not ask at all, so a question
//! cannot carry what an injected page told it to say or private words to the planner, and nothing
//! is opened. A private answer is held by the delegate's context from then on. The trail records
//! the delegate's number and the question's number and never a word of either side's text.
//!
//! [`DelegateStop`]: bravebot_core::cancel::DelegateStop
//! [`MOST_QUESTIONS`]: bravebot_core::cancel::MOST_QUESTIONS
//! [`MOST_QUESTION_CHARACTERS`]: bravebot_core::cancel::MOST_QUESTION_CHARACTERS

use super::{Produced, Tools};
use bravebot_core::cancel::{Asked, MOST_QUESTION_CHARACTERS, a_question_may_be_put};
use bravebot_core::event::Sink;
use bravebot_core::label::{Confidentiality, Integrity};
use bravebot_core::policy::Policy;
use serde_json::Value;

/// Put the delegate's question to the planner and return the answer.
pub(super) fn need_input<S: Sink>(
    policy: &mut Policy<'_, S>,
    tools: &mut Tools<'_>,
    arguments: &Value,
) -> Produced {
    let integrity = policy.context_integrity();
    let confidentiality = policy.context_confidentiality();
    let question = arguments
        .get("question")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let blank = question.trim().is_empty();
    let characters = question.chars().count();
    if !a_question_may_be_put(integrity, confidentiality, blank, characters) {
        // Which condition refused it, for the delegate's answer. Whether it is put is decided
        // above and nowhere else.
        return Produced::problem(if integrity != Integrity::Trusted {
            "You have read content that is not trusted, so you may not put a question to the \
             planner. Continue with what you have or report what you could not settle."
                .to_string()
        } else if confidentiality != Confidentiality::Public {
            "You hold private content, so you may not put a question to the planner. Continue \
             with what you have or report what you could not settle."
                .to_string()
        } else if blank {
            "error: 'question' is required and must not be blank".to_string()
        } else {
            format!(
                "error: 'question' is over {MOST_QUESTION_CHARACTERS} characters; put it shorter"
            )
        });
    }
    let (Some(stop), Some(call)) = (tools.stop.clone(), tools.delegate) else {
        return Produced::problem("error: no such tool 'need_input'");
    };
    let id = call.id;
    let cancel = tools.cancel;
    let asked_number = std::cell::Cell::new(None);
    let asked = stop.ask(
        question.to_string(),
        || cancel.is_cancelled(),
        |n| {
            asked_number.set(Some(n));
            policy.record_delegate_question(id, n);
        },
    );
    match asked {
        Asked::Answered(text, label) => {
            policy.record_delegate_answer(id, asked_number.get(), true);
            // The words reach this context, so it holds what they held (DELEGATE-72).
            policy.heard_from_the_planner(label);
            Produced::new(
                bravebot_core::value::Labelled::new(text, label),
                "the planner's answer",
                "the planner answered",
            )
        }
        Asked::Released => {
            policy.record_delegate_answer(id, asked_number.get(), false);
            Produced::problem(
                "The planner did not answer your question. Continue with what you have or report \
                 what you could not settle.",
            )
        }
        Asked::PastLimit => Produced::problem(
            "You have already asked three questions. Continue with what you have or report what \
             you could not settle.",
        ),
    }
}
