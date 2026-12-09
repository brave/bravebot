//! Tip of the Day state and preference switch for the desktop window.
//!
//! Reads and writes `tipOfTheDay` in `~/.bravebot/settings.json` through the same shared helpers
//! `bravebot-tui` uses, and returns the curated tip catalog and today's index from
//! `bravebot_config::tip_of_the_day` so the desktop UI never duplicates tip text or rotation rules.

use crate::protocol::{Failure, Request};
use bravebot_agent::accounts::{TipOfTheDayNotSaved, save_tip_of_the_day, save_tip_of_the_day_in};
use bravebot_config::Settings;
use bravebot_config::tip_of_the_day::{self, Tip};
use serde_json::{Value, json};
use std::path::Path;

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
    let Some(enabled) = request.param("enabled").as_bool() else {
        return Err(Failure::bad_request("`enabled` must be true or false"));
    };
    let written = save_tip_of_the_day(enabled);
    let mut answer = report(tip_of_the_day::enabled(Settings::written_tip_of_the_day()));
    answer["saved"] = json!(written.is_ok() && Settings::written_tip_of_the_day() == Some(enabled));
    if let Err(why) = written {
        answer["unsaved"] = json!(match why {
            TipOfTheDayNotSaved::NoDirectory => "no_directory",
            TipOfTheDayNotSaved::Unwritable => "unwritable",
        });
    }
    Ok(answer)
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
    let index = tip_of_the_day::today_index();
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
    json!({
        "id": tip.id,
        "title": tip.title,
        "body": tip.body,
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

    #[test]
    fn defaults_to_enabled_with_catalog_and_persists_toggle() {
        let dir = tempfile::tempdir().expect("tempdir");
        let initial = get_in(dir.path());
        assert_eq!(initial["enabled"], json!(true));
        assert_eq!(initial["changeable"], json!(true));
        assert!(
            initial["tip"]["title"]
                .as_str()
                .is_some_and(|s| !s.is_empty())
        );
        assert!(initial["tips"].as_array().is_some_and(|a| !a.is_empty()));

        let off = set_in(&req(json!({ "enabled": false })), dir.path()).expect("set off");
        assert_eq!(off["enabled"], json!(false));
        assert_eq!(off["saved"], json!(true));
        assert_eq!(get_in(dir.path())["enabled"], json!(false));

        let on = set_in(&req(json!({ "enabled": true })), dir.path()).expect("set on");
        assert_eq!(on["enabled"], json!(true));
        assert_eq!(on["saved"], json!(true));
        assert_eq!(get_in(dir.path())["enabled"], json!(true));
    }

    #[test]
    fn non_boolean_enabled_is_refused() {
        let dir = tempfile::tempdir().expect("tempdir");
        let err = set_in(&req(json!({ "enabled": "false" })), dir.path()).unwrap_err();
        assert!(err.message.contains("enabled"), "{}", err.message);
    }
}
