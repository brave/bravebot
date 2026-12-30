//! `remember_ctr`: the planner keeps a condition-transition-reasoning record (CTR).

use super::recall::{about_facts, project_to_write};
use super::{Produced, Tools};
use crate::recall::ctr::{
    Consolidated, MOST_BYTES, Record, Store, consolidate, id_of, is_an_id, one_line,
};
use crate::recall::fact::{Scope, Source};
use bravebot_core::event::Sink;
use bravebot_core::label::Confidentiality;
use bravebot_core::policy::Policy;
use bravebot_i18n::t;
use serde_json::Value;

/// Keep a record the planner wrote (CTR-4 to CTR-6). Shown in the transcript and undone like a file
/// write.
///
/// The condition, the transition and the reasoning are the planner's own words, each an argument of
/// its own and none a reference, and a context that took in something untrusted is refused, as is a
/// session with quarantine off. Nothing is matched or written before that. The answer names other
/// records by id and quotes none.
#[expect(
    clippy::too_many_lines,
    reason = "one save: each check and refusal in the order CTR-3 to CTR-6 state them"
)]
pub(super) fn remember_ctr<S: Sink>(
    policy: &mut Policy<'_, S>,
    tools: &Tools,
    arguments: &Value,
) -> Produced {
    if tools.delegated || !tools.ctr {
        return Produced::problem("error: no such tool 'remember_ctr'");
    }
    // With quarantine off the context stays trusted after a read or a fetch (QUARANTINE-3), so the
    // words may be copied from one and a later session would be given them as trusted. The person's
    // setting decides this, never content.
    if policy.quarantine_is_off() {
        return Produced::problem(
            "refused: a session with quarantine off keeps no condition record, so nothing was \
             kept. Do not retry; say it in your reply if it matters.",
        );
    }
    let Some((home, project)) = project_to_write(policy, tools) else {
        return Produced::problem(
            "remember_ctr kept nothing: this session writes nothing to the user's state \
             directory. Do not retry; say it in your reply if it matters.",
        );
    };
    let store = Store::new(home, project);
    let text_of = |name: &str| arguments.get(name).and_then(Value::as_str);
    let (Some(condition), Some(transition), Some(reasoning)) = (
        text_of("condition"),
        text_of("transition"),
        text_of("reasoning"),
    ) else {
        return Produced::problem(
            "error: 'scope', 'condition', 'transition' and 'reasoning' are required strings",
        );
    };
    let scope = match text_of("scope") {
        Some("everywhere") => Scope::Everywhere,
        Some("project") => Scope::Project,
        _ => return Produced::problem("error: 'scope' is \"everywhere\" or \"project\""),
    };
    let supersedes = text_of("supersedes");
    if supersedes.is_some_and(|old| !is_an_id(old)) {
        return Produced::problem(
            "error: 'supersedes' is not the id of a record, so nothing was kept",
        );
    }

    // Each of the three at the confidentiality of the planner's context, and refused where the
    // context is not trusted.
    let mut label = Confidentiality::Public;
    let mut released = Vec::new();
    for words in [condition, transition, reasoning] {
        let words = policy.label_model_output("remember_ctr", words.to_string());
        match policy.release_into_kept_fact("remember_ctr", words) {
            Ok((text, held)) => {
                label = label.join(held);
                released.push(text);
            }
            Err(denial) => return Produced::problem(format!("refused: {denial}")),
        }
    }
    let condition = one_line(&released[0]);
    let transition = one_line(&released[1]);
    let reasoning = released[2].trim();
    if condition.is_empty() || transition.is_empty() || reasoning.is_empty() {
        return Produced::problem(
            "error: 'condition', 'transition' or 'reasoning' is empty, so nothing was kept",
        );
    }
    let id = id_of(&condition, &transition);
    if supersedes == Some(id.as_str()) {
        return Produced::problem(
            "error: 'supersedes' names the record this condition and transition make, so \
             nothing was kept",
        );
    }

    let kept = consolidate(&store.load().records);
    // What an answer says rests on every record compared, so each is held at the join of all their
    // labels (CTR-6).
    let compared: Vec<Confidentiality> = kept.iter().map(|held| held.record.label).collect();
    let refused = |policy: &mut Policy<'_, S>, told: String| Produced {
        failed: true,
        ..about_facts(
            policy,
            "remember_ctr",
            told.clone(),
            told,
            compared.iter().copied(),
        )
    };
    let existing = find(&kept, &id, scope).filter(|held| held.scope == scope);
    if let Some(held) = existing {
        if held.record.source == Source::Person {
            return refused(
                policy,
                format!(
                    "refused: {id} is a record the user wrote, so it is not saved over and \
                     nothing was kept."
                ),
            );
        }
        // A replaced record comes back only by replacing what replaced it.
        if let Some(by) = &held.record.superseded_by
            && supersedes != Some(by.as_str())
        {
            return refused(
                policy,
                format!(
                    "refused: {id} was replaced by {by}, so nothing was kept. Pass supersedes: \
                     {by} if this is what follows again."
                ),
            );
        }
    }
    let replaced = match supersedes {
        None => None,
        Some(old) => match find(&kept, old, scope) {
            // A project's record is read in its own project alone, so one replacing a record kept
            // for every project would leave the other projects with neither (CTR-5).
            Some(held) if scope == Scope::Project && held.scope == Scope::Everywhere => {
                // Except where it is what replaced this project's record: naming it brings that
                // record back and marks nothing.
                if existing.and_then(|held| held.record.superseded_by.as_deref()) != Some(old) {
                    return refused(
                        policy,
                        format!(
                            "refused: {old} is kept for every project, so a save for this \
                             project cannot replace it and nothing was kept. Pass scope: \
                             everywhere to replace it."
                        ),
                    );
                }
                None
            }
            Some(held) => Some(held),
            None => {
                return refused(
                    policy,
                    format!("error: no kept record has the id {old}, so nothing was kept"),
                );
            }
        },
    };

    let today = crate::preamble::today();
    let record = Record {
        source: Source::Agent,
        label: existing.map_or(label, |held| label.join(held.record.label)),
        created: existing
            .and_then(|held| held.record.created.clone())
            .or_else(|| Some(today.clone())),
        verified: Some(today),
        superseded_by: None,
        // A field is one line of front matter, so an id that could end it is left out.
        session: tools
            .remembering
            .filter(|id| !id.is_empty() && !id.chars().any(char::is_control))
            .map(str::to_string),
        // The spelling first kept stays.
        condition: existing.map_or(condition, |held| held.record.condition.clone()),
        transition: existing.map_or(transition, |held| held.record.transition.clone()),
        reasoning: format!("{reasoning}\n"),
    };
    if !record.fits_a_block() {
        return refused(
            policy,
            format!(
                "error: the condition, transition and reasoning are together too long to be \
                 recalled whole within {MOST_BYTES} bytes, so nothing was kept. Shorten them."
            ),
        );
    }

    // Each file is backed up before it is written, so the session's undo takes the save apart.
    let path = existing
        .and_then(|held| held.copies.first())
        .map_or_else(|| store.new_path(scope, &id), |held| held.path.clone());
    tools.workspace.record_home_backup(&path);
    let replaced_copies = replaced.map_or(&[][..], |held| &held.copies[..]);
    for copy in replaced_copies {
        tools.workspace.record_home_backup(&copy.path);
    }
    if scope == Scope::Project {
        tools.workspace.record_home_backup(&store.id_path());
    }
    if let Err(failure) = store.write(scope, &path, &record) {
        return Produced::problem(format!("error: the record was not kept: {failure}"));
    }
    // Every copy of the replaced pair is marked, or an unmarked one would stand in for it.
    for copy in replaced_copies {
        let marked = Record {
            superseded_by: Some(id.clone()),
            ..copy.record.clone()
        };
        if let Err(failure) = store.write(copy.scope, &copy.path, &marked) {
            return Produced::problem(format!(
                "error: {id} was kept, but the record it replaces could not be marked: {failure}"
            ));
        }
    }

    let mut told = format!("kept condition record {id}");
    if let Some(old) = supersedes.filter(|_| replaced.is_some()) {
        told.push_str(&format!(" and marked {old} as replaced"));
    }
    told.push('.');
    let competing: Vec<String> = kept
        .iter()
        .filter(|held| {
            let other = held.record.id();
            held.scope == scope
                && held.record.is_live()
                && other != id
                && supersedes != Some(other.as_str())
                && crate::recall::ctr::canonical(&held.record.condition)
                    == crate::recall::ctr::canonical(&record.condition)
        })
        .map(|held| held.record.id())
        .collect();
    if !competing.is_empty() {
        told.push_str(&format!(
            " Other transitions are kept for this condition: {}. Supersede one if this replaces \
             it.",
            competing.join(", ")
        ));
    }
    let note = t!(
        ctr_remembered,
        condition = shown(&record.condition),
        transition = shown(&record.transition)
    )
    .to_string();
    about_facts(
        policy,
        "remember_ctr",
        told,
        note,
        compared.iter().copied().chain([record.label]),
    )
}

/// The record with `wanted` as its id, the one in `scope` first.
fn find<'a>(kept: &'a [Consolidated], wanted: &str, scope: Scope) -> Option<&'a Consolidated> {
    kept.iter()
        .filter(|held| held.record.id() == wanted)
        .min_by_key(|held| held.scope != scope)
}

/// The most characters of a condition or a transition the transcript shows.
const SHOWN: usize = 80;

fn shown(text: &str) -> String {
    text.chars().take(SHOWN).collect()
}
