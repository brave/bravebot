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
/// `recorded` is the global record alone, the one `set` writes. A folder's own record (a level or no
/// level) decides `inForce` over it, and `overriddenByProject` says so: it is true exactly when the
/// folder has a record and the settings do not outrank a pick, so a pick made here changes
/// `recorded` and leaves `inForce` as the folder's record gives it.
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
    let outranked = settings.effort_outranks_a_pick();
    let mut report = json!({
        "recorded": recorded.map(Effort::as_str),
        "inForce": in_force.map(Effort::as_str),
        "outranked": outranked,
        "overriddenByProject": store::project_effort_decides(project_recorded, settings),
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

/// The level a `turn.send` names for itself, or `None` where it names none.
///
/// A level named here is in force for that turn and records nothing, as `/effort session` puts one
/// in force for a session (CMD-35). It outranks every recorded level and settings file, which is
/// where a session pick ranks (BACKEND-43). A word that names no level refuses the send, as
/// `effort.set` refuses one, so a typing error is not read as asking for none.
pub fn requested(value: Option<&Value>) -> Result<Option<Effort>, Failure> {
    match value {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(word)) => Effort::named(word).map(Some).ok_or_else(|| {
            Failure::bad_request(format!(
                "`{}` is not an effort level; the levels are {}",
                word.trim(),
                Effort::ALL.map(Effort::as_str).join(", ")
            ))
        }),
        Some(_) => Err(Failure::bad_request("effort must be a word or null")),
    }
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

    /// BACKEND-43: the picker reads the level recorded for the folder it is open for. `recorded` is
    /// the global level for every folder. A project's level is the one in force over it, a project's
    /// choice of no level is in force as no level and not as the global one, and in both the report
    /// says the project overrides the global record. A folder with no record of its own is answered
    /// by the global level and is not overridden, and a checkout's settings that outrank a pick still
    /// answer and are not reported as a project override.
    ///
    /// Rejects: a report that gives the project's level as the recorded one, so an edit of the
    /// global record looks like it took effect, one that reads the global record alone for
    /// `inForce`, one that treats a project's no level as an absent record, and one that does not
    /// say the project overrides.
    #[test]
    fn the_picker_reads_the_level_recorded_for_the_folder() {
        if !test_profile::in_isolated_profile() {
            return;
        }
        let settings = Settings::default();
        let with_a_level = test_profile::project("effort-get-level");
        let with_none = test_profile::project("effort-get-none");
        let with_nothing = test_profile::project("effort-get-nothing");
        store::save_effort(Some(Effort::High));
        store::save_project_effort(&with_a_level, Some(Effort::Low));
        store::save_project_effort(&with_none, None);

        let report = get(Some(&with_a_level), &settings, None);
        assert_eq!(report["recorded"], "high", "{report}");
        assert_eq!(report["inForce"], "low", "{report}");
        assert_eq!(report["overriddenByProject"], true, "{report}");
        let report = get(Some(&with_none), &settings, None);
        assert_eq!(report["recorded"], "high", "{report}");
        assert_eq!(report["inForce"], Value::Null, "{report}");
        assert_eq!(report["overriddenByProject"], true, "{report}");
        let report = get(Some(&with_nothing), &settings, None);
        assert_eq!(report["recorded"], "high");
        assert_eq!(report["inForce"], "high");
        assert_eq!(report["overriddenByProject"], false, "{report}");
        let report = get(None, &settings, None);
        assert_eq!(report["overriddenByProject"], false, "{report}");

        let checkout = test_profile::project("effort-get-checkout");
        std::fs::create_dir_all(checkout.join(".bravebot")).unwrap();
        std::fs::write(
            checkout.join(".bravebot/settings.json"),
            r#"{"effort": "max"}"#,
        )
        .unwrap();
        store::save_project_effort(&checkout, Some(Effort::Low));
        let outranking = crate::settings::layers(Some(&checkout), None);
        let report = get(Some(&checkout), &outranking, None);
        assert_eq!(report["recorded"], "high", "{report}");
        assert_eq!(report["inForce"], "max", "{report}");
        assert_eq!(report["outranked"], true);
        assert_eq!(report["overriddenByProject"], false, "{report}");
    }

    /// ACP-14: the level a turn names for itself is read from the one field. A turn that names
    /// none, or null, asks for none of its own, a level is read as `effort.set` reads one, and a
    /// word that is no level, or a value that is no word, refuses the send.
    ///
    /// Rejects: a reader that takes a misspelt level or a number as no level, so the turn runs on
    /// a different level than the editor chose without saying so.
    #[test]
    fn a_turn_names_a_level_of_its_own_or_none_and_a_bad_word_is_refused() {
        assert!(matches!(requested(None), Ok(None)));
        assert!(matches!(requested(Some(&Value::Null)), Ok(None)));
        assert!(matches!(
            requested(Some(&json!("high"))),
            Ok(Some(Effort::High))
        ));
        assert!(matches!(
            requested(Some(&json!("xhigh"))),
            Ok(Some(Effort::Xhigh))
        ));
        assert!(requested(Some(&json!("bogus"))).is_err());
        assert!(requested(Some(&json!(""))).is_err());
        assert!(requested(Some(&json!(5))).is_err());
    }
}
