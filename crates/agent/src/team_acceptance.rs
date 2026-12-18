//! The question a board's human acceptance checkpoint puts to the person, and what each answer
//! comes to (DELEGATE-50).
//!
//! The question is the driver's own words around two task ids, the attempt of each and the label
//! each report carries. It holds no word of either report: the reports were already shown to the
//! person as every delegate's report is ([DELEGATE-8]), so the question never carries
//! untrusted bytes into the screen's margin, and nothing a report says can reach it. The two
//! choices are fixed here, so the answer is picked from a list the person sees in full.

use std::sync::atomic::{AtomicU64, Ordering};

use bravebot_core::ask::{Answer, Asking, Choice, Question};
use bravebot_i18n::t;

/// What a person's answer comes to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    /// The person accepted this producer and reviewer attempt pair.
    Accepted,
    /// The person declined it. The held-back tasks stay waiting.
    Declined,
    /// No answer that is either: a skip, typed words, a timeout, or nobody to ask. Nothing is
    /// recorded and the held-back tasks stay waiting.
    Unanswered,
}

/// One task the question names: its id, the attempt the driver is on and the label its report
/// carries, in the form the question prints it.
pub struct Named<'a> {
    pub id: &'a str,
    pub attempt: u32,
    pub label: String,
}

/// The question: the producer and the reviewer, and the tasks that start if the person accepts.
pub fn question(producer: &Named<'_>, reviewer: &Named<'_>, protected: &[String]) -> Question {
    Question::new(
        t!(agent_team_acceptance_header),
        t!(
            agent_team_acceptance_prompt,
            producer = producer.id,
            producer_attempt = producer.attempt.to_string(),
            producer_label = producer.label.as_str(),
            reviewer = reviewer.id,
            reviewer_attempt = reviewer.attempt.to_string(),
            reviewer_label = reviewer.label.as_str(),
            protected = protected.join(", ")
        )
        .to_string(),
        vec![
            Choice::new(
                t!(agent_team_acceptance_accept),
                Some(t!(agent_team_acceptance_accept_detail).to_string()),
            ),
            Choice::new(
                t!(agent_team_acceptance_decline),
                Some(t!(agent_team_acceptance_decline_detail).to_string()),
            ),
        ],
        false,
    )
}

const KEY_PREFIX: &str = "team acceptance ";

/// Only a checkpoint has this driver-issued one-use key. Ordinary prompts always
/// carry the kernel's length-prefixed canonical key, regardless of their wording.
/// This tag only identifies the card for display. Approval still requires a choice.
pub fn is_checkpoint(asking: &Asking) -> bool {
    matches!(asking.prompts.as_slice(), [prompt] if prompt.key.strip_prefix(KEY_PREFIX)
        .is_some_and(|serial| serial.parse::<u64>().is_ok()))
}

/// Give each prompt a key no other prompt has had, so an interface that remembers an answer by
/// key puts this one to the person again. An acceptance is about one pair of attempts, and an
/// answer remembered under the question's own key would answer the same words about a later pair.
pub fn asked_afresh(asking: &mut Asking) {
    static ASKED: AtomicU64 = AtomicU64::new(0);
    for prompt in &mut asking.prompts {
        prompt.key = format!("{KEY_PREFIX}{}", ASKED.fetch_add(1, Ordering::Relaxed));
    }
}

/// What an answer to [`question`] comes to. Only the first choice accepts; typed words, a skip, a
/// timeout, a second choice picked together with the first and no answer at all accept nothing.
pub fn verdict(answer: Option<&Answer>) -> Verdict {
    match answer {
        Some(Answer::Chosen(chosen)) => match chosen.as_slice() {
            [0] => Verdict::Accepted,
            [1] => Verdict::Declined,
            _ => Verdict::Unanswered,
        },
        _ => Verdict::Unanswered,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Rejects an answer decoder that accepts on anything but the one fixed first choice: typed
    /// words that say "accept", a skip, a timeout, no answer, both choices together or an index
    /// past the list.
    #[test]
    fn only_the_first_choice_accepts() {
        assert_eq!(verdict(Some(&Answer::Chosen(vec![0]))), Verdict::Accepted);
        assert_eq!(verdict(Some(&Answer::Chosen(vec![1]))), Verdict::Declined);
        for other in [
            Some(Answer::Typed("accept".into())),
            Some(Answer::Typed("0".into())),
            Some(Answer::Declined),
            Some(Answer::TimedOut),
            Some(Answer::Chosen(vec![])),
            Some(Answer::Chosen(vec![0, 1])),
            Some(Answer::Chosen(vec![2])),
            None,
        ] {
            assert_eq!(verdict(other.as_ref()), Verdict::Unanswered, "{other:?}");
        }
    }

    /// Rejects a question that names the wrong tasks or drops the attempt, which would let one
    /// answer read as covering work it was not shown.
    #[test]
    fn the_question_names_both_tasks_their_attempts_and_what_it_releases() {
        let asked = question(
            &Named {
                id: "build",
                attempt: 2,
                label: "(U,pub)".to_string(),
            },
            &Named {
                id: "check",
                attempt: 3,
                label: "(T,pub)".to_string(),
            },
            &["ship".to_string(), "announce".to_string()],
        );
        for word in ["build", "check", "ship, announce", "(U,pub)", "(T,pub)"] {
            assert!(asked.prompt.contains(word), "{word}: {}", asked.prompt);
        }
        assert!(asked.prompt.contains('2') && asked.prompt.contains('3'));
        assert_eq!(asked.choices.len(), 2);
        assert!(!asked.multiple);
    }

    /// Rejects a key reused between two questions, which an interface would answer from memory.
    #[test]
    fn each_question_carries_a_key_no_earlier_question_had() {
        let one = |_: ()| {
            let named = |id| Named {
                id,
                attempt: 1,
                label: "(T,pub)".to_string(),
            };
            let series = bravebot_core::ask::Series::new(vec![question(
                &named("a"),
                &named("b"),
                &["c".to_string()],
            )]);
            let mut asking = bravebot_core::ask::asking(&series);
            assert!(!is_checkpoint(&asking));
            asked_afresh(&mut asking);
            assert!(is_checkpoint(&asking));
            asking.prompts[0].key.clone()
        };
        assert_ne!(one(()), one(()));
    }
}
