use crate::protocol::{ErrorCode, Failure, Request};
use bravebot_agent::bots::{self, Refused};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

pub fn list(request: &Request) -> Result<Value, Failure> {
    let data_folder = data_folder(request)?;
    let listing = bots::list(&data_folder);
    Ok(json!({
        "bots": listing.rows.iter().map(bots::Row::to_value).collect::<Vec<_>>(),
        "dropped": listing.dropped.iter().map(|each| json!({
            "index": each.index,
            "slug": each.slug,
            "reason": each.reason.to_string(),
        })).collect::<Vec<_>>(),
        "unreadable": listing.unreadable.map(|problem| json!({
            "path": problem.path.display().to_string(),
            "reason": problem.reason,
        })),
        "oldRowsWaiting": listing.old_rows_waiting,
    }))
}

pub fn replace(request: &Request) -> Result<Value, Failure> {
    let data_folder = data_folder(request)?;
    let Some(entries) = request.param("bots").as_array() else {
        return Err(Failure::bad_request("`bots` must be an array"));
    };
    match bots::replace(&data_folder, entries) {
        Ok(rows) => Ok(json!({ "bots": rows.iter().map(bots::Row::to_value).collect::<Vec<_>>() })),
        Err(refused) => Err(failure(&refused)),
    }
}

/// Whether a chat in `project`, with the record `id` where it has one, belongs to a bot: the
/// project is a bot's home folder, or a bot's row lists the chat. Nothing is moved or written.
pub fn is_a_bots_chat(project: &Path, id: Option<&str>) -> bool {
    let Some(home) = bravebot_agent::home::directory() else {
        return false;
    };
    // Used only to compose the home folder of a row that names none.
    let data_folder = bots::data_folder(bots::System::current(), |name| std::env::var_os(name))
        .unwrap_or_default();
    bots::list_in(&home, false, &data_folder, 0.0)
        .rows
        .iter()
        .any(|row| {
            let folder = Path::new(&row.home);
            folder == project
                || folder.canonicalize().is_ok_and(|real| real == project)
                || id.is_some_and(|id| row.conversations.iter().any(|each| each.id == id))
        })
}

fn data_folder(request: &Request) -> Result<PathBuf, Failure> {
    let named = request.string("dataFolder")?;
    if !bots::is_absolute_path(&named) {
        return Err(Failure::bad_request(
            "`dataFolder` must be an absolute path",
        ));
    }
    Ok(PathBuf::from(named))
}

fn failure(refused: &Refused) -> Failure {
    let code = match refused {
        Refused::Ceiling | Refused::Entry { .. } => ErrorCode::BadRequest,
        Refused::Unreadable(_) | Refused::OldFile(_) | Refused::Locked(_) => {
            ErrorCode::StateUnusable
        }
        Refused::NoFolder | Refused::Incognito => ErrorCode::NoHome,
        Refused::Io(_) => ErrorCode::StateUnusable,
    };
    Failure::new(code, refused.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use bravebot_agent::bots::{Problem, Reason};

    fn problem() -> Problem {
        Problem {
            path: Path::new("/state/bots.json").to_path_buf(),
            reason: "it is not JSON".to_string(),
        }
    }

    #[test]
    fn each_refusal_is_answered_with_the_code_that_says_what_went_wrong() {
        let cases = [
            (Refused::Ceiling, "bad_request"),
            (
                Refused::Entry {
                    index: 0,
                    slug: None,
                    reason: Reason::BadSlug,
                },
                "bad_request",
            ),
            (Refused::NoFolder, "no_home"),
            (Refused::Incognito, "no_home"),
            (Refused::Io(problem()), "state_unusable"),
            (Refused::Unreadable(problem()), "state_unusable"),
            (Refused::OldFile(problem()), "state_unusable"),
            (
                Refused::Locked(Path::new("/state/bots.json.lock").to_path_buf()),
                "state_unusable",
            ),
        ];
        for (refused, code) in cases {
            assert_eq!(failure(&refused).code.as_str(), code, "{refused:?}");
        }
    }
}
