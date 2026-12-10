//! Tip of the Day state and preference switch for the desktop window.
//!
//! Reads and writes `tipOfTheDay` in `~/.bravebot/settings.json` through the same shared helpers
//! `bravebot-tui` uses, and returns the curated tip catalog (with localized titles and bodies from
//! `bravebot-i18n::tips`) and today's index from `bravebot_config::tip_of_the_day` so the desktop
//! UI never duplicates tip text or rotation rules.

use crate::protocol::{Failure, Request};
use bravebot_agent::accounts::{TipOfTheDayNotSaved, save_tip_of_the_day_in};
use bravebot_config::Settings;
use bravebot_config::tip_of_the_day::{self, Tip};
use serde_json::{Value, json};
use std::path::Path;
use std::time::SystemTime;

/// Whether Tip of the Day is enabled, today's tip, its index, and the full catalog.
pub fn get() -> Value {
    report(tip_of_the_day::enabled(Settings::written_tip_of_the_day()))
}

/// As [`get`], reading from a named state directory so tests need no ambient home.
#[doc(hidden)]
pub fn get_in(state: &Path) -> Value {
    report(tip_of_the_day::enabled(
        Settings::written_tip_of_the_day_in(Some(state.to_path_buf())),
    ))
}

/// Write `tipOfTheDay` into the person's own settings file.
pub fn set(request: &Request) -> Result<Value, Failure> {
    let Some(state) = bravebot_agent::home::writable() else {
        let Some(_enabled) = request.param("enabled").as_bool() else {
            return Err(Failure::bad_request("`enabled` must be true or false"));
        };
        let mut answer = report(tip_of_the_day::enabled(Settings::written_tip_of_the_day()));
        answer["saved"] = json!(false);
        answer["unsaved"] = json!("no_directory");
        return Ok(answer);
    };
    set_in(request, &state)
}

/// As [`set`], writing to a named state directory so tests need no ambient home.
#[doc(hidden)]
pub fn set_in(request: &Request, state: &Path) -> Result<Value, Failure> {
    let Some(enabled) = request.param("enabled").as_bool() else {
        return Err(Failure::bad_request("`enabled` must be true or false"));
    };
    let written = save_tip_of_the_day_in(state, enabled);
    let read_back = Settings::written_tip_of_the_day_in(Some(state.to_path_buf()));
    let mut answer = report(tip_of_the_day::enabled(read_back));
    answer["saved"] = json!(written.is_ok() && read_back == Some(enabled));
    if let Err(why) = written {
        answer["unsaved"] = json!(match why {
            TipOfTheDayNotSaved::NoDirectory => "no_directory",
            TipOfTheDayNotSaved::Unwritable => "unwritable",
        });
    }
    Ok(answer)
}

fn report(enabled: bool) -> Value {
    report_on(enabled, SystemTime::now())
}

/// The report as it stands on the UTC day containing `now`, so a test can name the day.
fn report_on(enabled: bool, now: SystemTime) -> Value {
    let index = tip_of_the_day::day_index(now);
    let today = tip_of_the_day::at(index);
    let tips: Vec<Value> = tip_of_the_day::all().iter().map(tip_json).collect();
    json!({
        "enabled": enabled,
        "changeable": true,
        "reason": Value::Null,
        "index": index,
        "count": tips.len(),
        "tip": tip_json(today),
        "tips": tips,
    })
}

fn tip_json(tip: &Tip) -> Value {
    let (title, body) = bravebot_i18n::tips::text(tip.id).unwrap_or((tip.id, ""));
    json!({
        "id": tip.id,
        "title": title,
        "body": body,
        "docUrl": tip.doc_url,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn req(params: Value) -> Request {
        Request {
            id: 1,
            method: "tip_of_the_day.set".to_string(),
            params,
        }
    }

    /// Every tip must have text in the catalog and every localized tip must be in the rotation,
    /// or a tip would be skipped or shown without copy.
    #[test]
    fn every_configured_tip_has_localized_text_and_every_localized_tip_is_configured() {
        let configured: Vec<&str> = tip_of_the_day::all().iter().map(|tip| tip.id).collect();
        for id in &configured {
            assert!(
                bravebot_i18n::tips::text(id).is_some(),
                "no localized text for {id}"
            );
        }
        for id in bravebot_i18n::tips::ids() {
            assert!(
                configured.contains(&id),
                "{id} has text and no catalog entry"
            );
        }
    }

    /// The report follows the shared schedule: on a given UTC day it names the tip and index the
    /// config catalog selects for that day, the index differs between days, and it comes back to the
    /// same tip after a whole lap of the catalog. A report fixed to one index passes the check that
    /// `tip` and `index` agree, and fails this.
    #[test]
    fn the_report_names_the_tip_the_shared_schedule_selects_for_the_day() {
        let day = |days: u64| {
            std::time::UNIX_EPOCH + std::time::Duration::from_secs(days * 86_400 + 3_600)
        };
        let count = u64::try_from(tip_of_the_day::all().len()).unwrap();
        let mut seen = std::collections::HashSet::new();
        for days in [3, 4, 10, 10 + count] {
            let reported = report_on(true, day(days));
            let expected = tip_of_the_day::for_day(days);
            assert_eq!(reported["tip"]["id"], json!(expected.id), "day {days}");
            assert_eq!(
                reported["index"],
                json!(days % count),
                "day {days} is not its remainder of the catalog"
            );
            seen.insert(reported["index"].as_u64().unwrap());
        }
        assert_eq!(seen.len(), 3, "days 3, 4 and 10 share an index");
        assert_ne!(report_on(true, day(3))["index"], json!(0));
        assert_eq!(
            report_on(true, day(10))["tip"],
            report_on(true, day(10 + count))["tip"]
        );
    }

    /// A tip is reported with the copy of its own identifier, whichever position it holds in the
    /// rotation, so adding or moving a tip cannot pair it with another's text.
    #[test]
    fn each_reported_tip_carries_the_text_of_its_own_id() {
        let reported = get_in(tempfile::tempdir().unwrap().path());
        for tip in reported["tips"].as_array().unwrap() {
            let (title, body) = bravebot_i18n::tips::text(tip["id"].as_str().unwrap()).unwrap();
            assert_eq!(tip["title"], json!(title));
            assert_eq!(tip["body"], json!(body));
        }
        let index = usize::try_from(reported["index"].as_u64().unwrap()).unwrap();
        assert_eq!(reported["tip"], reported["tips"][index]);
    }

    /// A pre-upgrade or fresh home has no `tipOfTheDay` key, so tips must be on, and a toggle must
    /// be kept by the file the terminal reads too.
    #[test]
    fn defaults_to_enabled_with_catalog_and_persists_toggle() {
        let dir = tempfile::tempdir().unwrap();
        let initial = get_in(dir.path());
        assert_eq!(initial["enabled"], json!(true));
        assert_eq!(initial["changeable"], json!(true));
        assert!(
            initial["tip"]["title"]
                .as_str()
                .is_some_and(|s| !s.is_empty())
        );
        assert!(initial["tips"].as_array().is_some_and(|a| !a.is_empty()));

        let off = set_in(&req(json!({ "enabled": false })), dir.path()).unwrap();
        assert_eq!(off["enabled"], json!(false));
        assert_eq!(off["saved"], json!(true));
        assert_eq!(get_in(dir.path())["enabled"], json!(false));

        let on = set_in(&req(json!({ "enabled": true })), dir.path()).unwrap();
        assert_eq!(on["enabled"], json!(true));
        assert_eq!(on["saved"], json!(true));
        assert_eq!(get_in(dir.path())["enabled"], json!(true));
    }

    /// An upgrade must not turn tips off or lose the person's other settings when it writes the
    /// new key.
    #[test]
    fn pre_upgrade_settings_default_to_enabled_and_preserve_existing_keys() {
        let dir = tempfile::tempdir().unwrap();
        let file = bravebot_config::user_settings_file(dir.path());
        std::fs::write(&file, r#"{"terminalTitle": false}"#).unwrap();

        assert_eq!(get_in(dir.path())["enabled"], json!(true));

        let off = set_in(&req(json!({ "enabled": false })), dir.path()).unwrap();
        assert_eq!(off["enabled"], json!(false));
        assert_eq!(off["saved"], json!(true));

        let raw: Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
        assert_eq!(raw["terminalTitle"], json!(false));
        assert_eq!(raw["tipOfTheDay"], json!(false));
    }

    /// A failed write must not look saved, or the window would hide the card for a choice the
    /// next launch forgets.
    #[test]
    fn unwritable_settings_file_reports_unsaved() {
        let dir = tempfile::tempdir().unwrap();
        let file = bravebot_config::user_settings_file(dir.path());
        std::fs::create_dir_all(&file).unwrap();

        let answer = set_in(&req(json!({ "enabled": false })), dir.path()).unwrap();
        assert_eq!(answer["saved"], json!(false));
        assert_eq!(answer["unsaved"], json!("unwritable"));
        assert_eq!(answer["enabled"], json!(true));
    }

    /// A string that reads as false must not turn tips off, since only a boolean is a choice.
    #[test]
    fn non_boolean_enabled_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let err = set_in(&req(json!({ "enabled": "false" })), dir.path()).unwrap_err();
        assert!(err.message.contains("enabled"), "{}", err.message);
    }
}
