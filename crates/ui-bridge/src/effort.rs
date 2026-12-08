//! The effort level the window's model picker shows and records.
//!
//! The same record `/effort` keeps under `~/.bravebot` (SESSION-15), so a level picked in one front
//! end is the level in the other, ranked against the settings layers as BACKEND-43 ranks it.

use crate::protocol::{ErrorCode, Failure, Request};
use bravebot_config::Settings;
use bravebot_session::store::{self, Effort};
use serde_json::{Value, json};

/// The level recorded, the level a turn would ask for, and whether a checkout's settings name an
/// effort that outranks any pick. A word that names no level still outranks the pick, and a turn
/// then asks for none, so `inForce` is null while `outranked` is true.
///
/// `began` is the level the window's open session began with, which a model of the ChatGPT account
/// is sent for the whole session ([CHATGPT-10](../../../docs/specs/chatgpt-sign-in.md#CHATGPT-10)).
/// Where one is given it is reported as `sessionBegan`, null for a session that began with no level.
/// Where no open session is known, `None`, the report has no `sessionBegan` key.
pub fn get(
    project: Option<&std::path::Path>,
    settings: &Settings,
    began: Option<Option<Effort>>,
) -> Value {
    let project_recorded = project.and_then(store::load_project_effort);
    let recorded = store::load_effort();
    let in_force = store::effort_for_project(project_recorded, recorded, settings);
    let mut report = json!({
        "recorded": project_recorded.or(recorded).map(Effort::as_str),
        "inForce": in_force.map(Effort::as_str),
        "outranked": settings.effort_outranks_a_pick(),
    });
    if let Some(level) = began {
        report["sessionBegan"] = json!(level.map(Effort::as_str));
    }
    report
}

/// Record the level named by `level`, or remove the record for `null`. A word that names no level is
/// refused and nothing is written. Writing is best-effort, so the record is read back and a record
/// that does not hold the level asked for is a failure, which the picker takes as not saved.
pub fn set(request: &Request) -> Result<Value, Failure> {
    let level = match request.params.get("level") {
        None | Some(Value::Null) => None,
        Some(Value::String(word)) => Some(Effort::named(word).ok_or_else(|| {
            Failure::bad_request(format!(
                "`{}` is not an effort level; the levels are {}",
                word.trim(),
                Effort::ALL.map(Effort::as_str).join(", ")
            ))
        })?),
        Some(_) => return Err(Failure::bad_request("level must be a word or null")),
    };
    store::save_effort(level);
    let recorded = store::load_effort();
    if recorded != level {
        return Err(Failure::new(
            ErrorCode::Internal,
            "The reasoning level could not be saved. Check that ~/.bravebot can be written.",
        ));
    }
    Ok(json!({ "recorded": recorded.map(Effort::as_str) }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bridge::test_profile;

    /// A report with no open session has no `sessionBegan` key, and one for a session that began
    /// with no level says null rather than leaving the key out.
    #[test]
    fn the_starting_level_is_reported_only_for_a_known_session() {
        if !test_profile::in_isolated_profile() {
            return;
        }
        let settings = Settings::default();
        assert!(get(None, &settings, None).get("sessionBegan").is_none());
        assert_eq!(
            get(None, &settings, Some(None))["sessionBegan"],
            Value::Null
        );
        assert!(
            get(None, &settings, Some(None))
                .as_object()
                .unwrap()
                .contains_key("sessionBegan")
        );
        assert_eq!(
            get(None, &settings, Some(Some(Effort::High)))["sessionBegan"],
            "high"
        );
    }
}
