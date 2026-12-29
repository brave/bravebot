//! The question `propose_plan` puts to the person, and what each answer to it does to the mode.
//!
//! The plan is the planner's own text and is the one question's prompt. The choices are fixed
//! here and never written by the planner, so the mode the session moves to is picked from a list
//! the person sees in full (MODE-14). Auto is on the list only where the client can take the
//! session into auto (AUTO-1). Bypassing is not on the list (MODE-5).

use std::sync::atomic::{AtomicU64, Ordering};

use crate::PermissionMode;
use bravebot_core::ask::{Answer, Asking, Choice, Question};
use bravebot_i18n::t;

/// What the person's answer comes to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Approval {
    /// Plan mode ends and the session continues in this mode.
    LeaveFor(PermissionMode),
    /// The session stays in plan mode.
    KeepPlanning,
}

/// The modes the prompt offers, in the order its choices are drawn. Auto is the third, and is
/// drawn only where `auto_reachable` says the client can take the session into auto (AUTO-1).
fn offered(auto_reachable: bool) -> Vec<PermissionMode> {
    let mut modes = vec![PermissionMode::AcceptEdits, PermissionMode::Ask];
    if auto_reachable {
        modes.push(PermissionMode::Auto);
    }
    modes
}

/// The question: the plan, with one choice for each mode in [`offered`] and the one that keeps
/// planning.
pub fn question(plan: &str, auto_reachable: bool) -> Question {
    let mut choices = vec![
        Choice::new(
            t!(agent_plan_approval_accept_edits),
            Some(t!(agent_plan_approval_accept_edits_detail).to_string()),
        ),
        Choice::new(
            t!(agent_plan_approval_ask),
            Some(t!(agent_plan_approval_ask_detail).to_string()),
        ),
    ];
    if auto_reachable {
        choices.push(Choice::new(
            t!(agent_plan_approval_auto),
            Some(t!(agent_plan_approval_auto_detail).to_string()),
        ));
    }
    choices.push(Choice::new(t!(agent_plan_approval_keep_planning), None));
    Question::new(t!(agent_plan_approval_header), plan, choices, false)
}

/// Give each prompt a key no other prompt has had, so an interface that remembers an answer by key
/// puts this one to the person again.
///
/// An approval is a permission to change the mode, given for one moment. A yes remembered under the
/// plan's own key would end plan mode a second time, with no question, for the same plan proposed
/// after the person had gone back to planning.
pub fn asked_afresh(asking: &mut Asking) {
    static ASKED: AtomicU64 = AtomicU64::new(0);
    for prompt in &mut asking.prompts {
        prompt.key = format!("plan approval {}", ASKED.fetch_add(1, Ordering::Relaxed));
    }
}

/// What an answer to [`question`] asked with the same `auto_reachable` does. Anything other than
/// one of the approving choices keeps planning: a typed reply is feedback for the planner, and a
/// skip approves nothing.
pub fn approval(answer: Option<&Answer>, auto_reachable: bool) -> Approval {
    match answer {
        Some(Answer::Chosen(chosen)) => match chosen.as_slice() {
            [index] => offered(auto_reachable)
                .get(*index)
                .map_or(Approval::KeepPlanning, |mode| Approval::LeaveFor(*mode)),
            _ => Approval::KeepPlanning,
        },
        _ => Approval::KeepPlanning,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_approving_choices_leave_plan_mode_and_the_last_does_not() {
        let pick = |index, auto| approval(Some(&Answer::Chosen(vec![index])), auto);
        assert_eq!(
            pick(0, false),
            Approval::LeaveFor(PermissionMode::AcceptEdits)
        );
        assert_eq!(pick(1, false), Approval::LeaveFor(PermissionMode::Ask));
        assert_eq!(pick(2, false), Approval::KeepPlanning);
        assert_eq!(
            pick(0, true),
            Approval::LeaveFor(PermissionMode::AcceptEdits)
        );
        assert_eq!(pick(1, true), Approval::LeaveFor(PermissionMode::Ask));
        assert_eq!(pick(2, true), Approval::LeaveFor(PermissionMode::Auto));
        assert_eq!(pick(3, true), Approval::KeepPlanning);
    }

    /// MODE-14. No index reaches auto where the client cannot take the session there, and where it
    /// can, auto is the choice drawn third. The regression it rejects is an approval that reads the
    /// answer against a list with auto in it when the prompt was drawn without it.
    #[test]
    fn auto_is_reached_only_through_the_choice_that_is_drawn_for_it() {
        for index in 0..8 {
            assert_ne!(
                approval(Some(&Answer::Chosen(vec![index])), false),
                Approval::LeaveFor(PermissionMode::Auto)
            );
        }
        let drawn = |auto| {
            question("1. edit a.rs", auto)
                .choices
                .iter()
                .map(|choice| choice.label.clone())
                .collect::<Vec<_>>()
        };
        assert!(!drawn(false).contains(&t!(agent_plan_approval_auto).to_string()));
        assert_eq!(
            drawn(true).get(2),
            Some(&t!(agent_plan_approval_auto).to_string())
        );
    }

    #[test]
    fn no_answer_selects_bypassing_or_leaves_plan_mode_without_a_choice() {
        for auto in [false, true] {
            for index in 0..8 {
                assert_ne!(
                    approval(Some(&Answer::Chosen(vec![index])), auto),
                    Approval::LeaveFor(PermissionMode::Bypass)
                );
            }
            assert_eq!(
                approval(Some(&Answer::Chosen(vec![])), auto),
                Approval::KeepPlanning
            );
            assert_eq!(
                approval(Some(&Answer::Chosen(vec![0, 1])), auto),
                Approval::KeepPlanning
            );
            assert_eq!(
                approval(Some(&Answer::Typed("0".into())), auto),
                Approval::KeepPlanning
            );
            assert_eq!(
                approval(Some(&Answer::Declined), auto),
                Approval::KeepPlanning
            );
            assert_eq!(approval(None, auto), Approval::KeepPlanning);
        }
    }

    #[test]
    fn the_question_carries_the_plan_and_one_choice_per_outcome() {
        for auto in [false, true] {
            let asked = question("1. edit a.rs", auto);
            assert_eq!(asked.prompt, "1. edit a.rs");
            assert_eq!(asked.choices.len(), offered(auto).len() + 1);
            assert!(!asked.multiple);
        }
    }
}
