//! `bravebot sessions import <claude-code|opencode>`: copy sessions another coding agent kept
//! (SESSION-32, IMPORT-11).
//!
//! Run by a person and never by a session. It lists what the other program kept for a workspace,
//! and copies what is named; nothing is copied for a bare listing.

use crate::exit::{Ending, fail};
use crate::progress::{printable, printable_path};
use bravebot_i18n::t;
use bravebot_session::import::{self, Copied, Failed, Found, Pick, Unreadable};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

/// A program whose sessions can be copied.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tool {
    ClaudeCode,
    Opencode,
}

impl Tool {
    fn from_word(word: &str) -> Option<Self> {
        match word {
            import::CLAUDE_CODE => Some(Self::ClaudeCode),
            import::OPENCODE => Some(Self::Opencode),
            _ => None,
        }
    }

    /// The name it goes by, the same in every language.
    fn name(self) -> &'static str {
        match self {
            Self::ClaudeCode => "Claude Code",
            Self::Opencode => "opencode",
        }
    }

    /// What a listing shows for a session's own name, and a person types back. opencode's names
    /// open with the time, which sessions share, so the whole of one is shown.
    fn shown(self, source_id: &str) -> String {
        match self {
            Self::ClaudeCode => source_id.chars().take(8).collect(),
            Self::Opencode => source_id.to_string(),
        }
    }
}

/// What was asked for, once the words are read.
#[derive(Debug, PartialEq, Eq)]
struct Request {
    project: Option<PathBuf>,
    selection: Selection,
}

#[derive(Debug, PartialEq, Eq)]
enum Selection {
    /// Nothing named: list what is there.
    Listing,
    Every,
    Named(Vec<String>),
}

/// `bravebot sessions import <tool> [--project <dir>] [--all | <id>...]`, after `import`.
pub(crate) fn command(args: &[String]) -> ExitCode {
    let Some((word, rest)) = args.split_first() else {
        return fail(Ending::Argument, t!(sessions_import_usage));
    };
    let (Some(tool), Some(request)) = (Tool::from_word(word), read(rest)) else {
        return fail(Ending::Argument, t!(sessions_import_usage));
    };
    let project = match crate::background::project_directory(request.project) {
        Ok(path) => path,
        Err(code) => return code,
    };
    match sessions_of(tool, &project) {
        Ok(found) => take(tool, &found, &project, &request.selection),
        Err(line) => fail(Ending::Failed, line),
    }
}

/// What `tool` kept for `project`, or the line saying why it could not be read.
fn sessions_of(tool: Tool, project: &Path) -> Result<Vec<Found>, String> {
    let places = bravebot_config::import::Places::from_env();
    let no_source = || t!(sessions_import_no_source, tool = tool.name());
    match tool {
        Tool::ClaudeCode => {
            let claude_dir = places
                .claude_code
                .as_deref()
                .and_then(Path::parent)
                .ok_or_else(no_source)?;
            Ok(import::claude_code(claude_dir, project))
        }
        Tool::Opencode => {
            let database = places.opencode_sessions.ok_or_else(no_source)?;
            import::opencode(&database, project).map_err(|err| unreadable(&database, &err))
        }
    }
}

/// The refusal for a database that could not be read. SQLite's message can quote the file.
fn unreadable(database: &Path, err: &Unreadable) -> String {
    let path = printable_path(database);
    match err {
        Unreadable::Layout => t!(sessions_import_unknown_layout, path = path),
        Unreadable::Database(err) => t!(
            sessions_import_unreadable,
            path = path,
            problem = printable(&err.to_string())
        ),
    }
}

fn read(words: &[String]) -> Option<Request> {
    let mut project = None;
    let mut every = false;
    let mut named = Vec::new();
    let mut words = words.iter();
    while let Some(word) = words.next() {
        match word.as_str() {
            "--project" if project.is_none() => project = Some(PathBuf::from(words.next()?)),
            "--all" => every = true,
            flag if flag.starts_with('-') => return None,
            id => named.push(id.to_string()),
        }
    }
    let selection = match (every, named.is_empty()) {
        (true, true) => Selection::Every,
        (false, true) => Selection::Listing,
        (false, false) => Selection::Named(named),
        (true, false) => return None,
    };
    Some(Request { project, selection })
}

/// List `found`, or copy the sessions of it that were chosen.
fn take(tool: Tool, found: &[Found], project: &Path, selection: &Selection) -> ExitCode {
    let chosen: Vec<&Found> = match selection {
        Selection::Listing => {
            list(tool, found, project);
            return ExitCode::SUCCESS;
        }
        Selection::Every => found.iter().collect(),
        Selection::Named(typed) => {
            let mut picked = Vec::new();
            for name in typed {
                match import::pick(found, name) {
                    Ok(one) => picked.push(one),
                    Err(Pick::Missing) => {
                        return fail(Ending::Argument, missing(tool, name));
                    }
                    Err(Pick::Ambiguous) => {
                        return fail(Ending::Argument, ambiguous(tool, name));
                    }
                }
            }
            picked
        }
    };

    let mut failed = false;
    for one in chosen {
        match import::copy(project, one) {
            Ok(Copied::Written) => println!("{}", copied(&one.title, &one.id)),
            Ok(Copied::Already) => println!("{}", there(&one.title)),
            Err(Failed::NoStateDirectory) => {
                return fail(Ending::Failed, t!(sessions_no_home));
            }
            Err(Failed::Write(err)) => {
                failed = true;
                eprintln!(
                    "{}",
                    t!(
                        sessions_import_failed,
                        title = printable(&one.title),
                        problem = err
                    )
                );
            }
        }
    }
    if failed {
        ExitCode::from(Ending::Failed.status())
    } else {
        ExitCode::SUCCESS
    }
}

fn list(tool: Tool, found: &[Found], project: &Path) {
    if found.is_empty() {
        println!(
            "{}",
            t!(
                sessions_import_none,
                tool = tool.name(),
                directory = printable_path(project)
            )
        );
        return;
    }
    for one in found {
        let id = tool.shown(&one.source_id);
        let when = bravebot_session::sessions::how_long_ago(one.updated);
        println!("{}", row(one.imported, &id, &when, &one.title));
    }
    println!("{}", t!(sessions_import_how));
}

/// The line for a session no copy of which is here yet, or that is already copied. The id and the
/// title are text another program wrote.
fn row(imported: bool, id: &str, when: &str, title: &str) -> String {
    if imported {
        t!(
            sessions_import_row_there,
            id = printable(id),
            when = when,
            title = printable(title)
        )
    } else {
        t!(
            sessions_import_row,
            id = printable(id),
            when = when,
            title = printable(title)
        )
    }
}

/// The line after a session was copied.
fn copied(title: &str, id: &str) -> String {
    t!(
        sessions_import_copied,
        title = printable(title),
        id = printable(id)
    )
}

/// The line for a session that was already here.
fn there(title: &str) -> String {
    t!(sessions_import_there, title = printable(title))
}

/// The refusal for a typed id that begins no session.
fn missing(tool: Tool, typed: &str) -> String {
    t!(
        sessions_import_missing,
        tool = tool.name(),
        id = printable(typed)
    )
}

/// The refusal for a typed id that begins more than one session.
fn ambiguous(tool: Tool, typed: &str) -> String {
    t!(
        sessions_import_ambiguous,
        tool = tool.name(),
        id = printable(typed)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(line: &str) -> Vec<String> {
        line.split_whitespace().map(str::to_string).collect()
    }

    #[test]
    fn the_words_after_the_tool_say_what_to_copy() {
        assert_eq!(
            read(&words("")),
            Some(Request {
                project: None,
                selection: Selection::Listing
            })
        );
        assert_eq!(
            read(&words("--all --project /w")),
            Some(Request {
                project: Some(PathBuf::from("/w")),
                selection: Selection::Every
            })
        );
        assert_eq!(
            read(&words("ab12 --project /w cd34")),
            Some(Request {
                project: Some(PathBuf::from("/w")),
                selection: Selection::Named(words("ab12 cd34"))
            })
        );
    }

    /// LAYER-3: a session's title and id are text another program wrote, so every line that
    /// prints one draws control characters and bidirectional overrides as pictures.
    #[test]
    fn the_title_and_id_of_a_session_another_program_wrote_are_drawn_as_pictures() {
        let title = "fix\u{1b}[2J\u{202e}it";
        let id = "ab\u{1b}[31m\u{202e}cd";
        let title_pictured = "fix\u{241b}[2J\u{2039}U+202E\u{203A}it";
        let id_pictured = "ab\u{241b}[31m\u{2039}U+202E\u{203A}cd";

        let lines = [
            ("a row", row(false, id, "3m ago", title), true, true),
            (
                "a row already copied",
                row(true, id, "3m ago", title),
                true,
                true,
            ),
            ("a copy", copied(title, id), true, true),
            ("a session already here", there(title), true, false),
            ("a missing id", missing(Tool::Opencode, id), false, true),
            (
                "an ambiguous id",
                ambiguous(Tool::Opencode, id),
                false,
                true,
            ),
        ];
        for (what, line, names_title, names_id) in lines {
            assert!(
                !line.contains(['\u{1b}', '\u{202e}']),
                "{what} printed a raw character: {line:?}"
            );
            assert_eq!(
                line.contains(title_pictured),
                names_title,
                "{what} did not draw the title: {line:?}"
            );
            assert_eq!(
                line.contains(id_pictured),
                names_id,
                "{what} did not draw the id: {line:?}"
            );
        }
    }

    /// SESSION-32: a refusal for a database names its path and can quote what SQLite read in it,
    /// so neither draws a control character.
    #[test]
    fn a_refused_database_and_what_sqlite_said_of_it_are_drawn_as_pictures() {
        let path = Path::new("/w/\u{1b}[31m\u{202e}db");
        let path_pictured = "\u{241b}[31m\u{2039}U+202E\u{203A}db";
        let said = rusqlite::Error::InvalidParameterName("x\u{1b}[2J\u{202e}y".to_string());
        let said_pictured = "x\u{241b}[2J\u{2039}U+202E\u{203A}y";

        for (err, quoted) in [
            (Unreadable::Layout, None),
            (Unreadable::Database(said), Some(said_pictured)),
        ] {
            let line = unreadable(path, &err);
            assert!(!line.contains(['\u{1b}', '\u{202e}']), "{line:?}");
            assert!(line.contains(path_pictured), "{line:?}");
            if let Some(quoted) = quoted {
                assert!(line.contains(quoted), "{line:?}");
            }
        }
    }

    #[test]
    fn a_muddled_request_is_refused_rather_than_guessed_at() {
        for muddled in [
            "--all ab12",
            "--project",
            "--project /a --project /b",
            "--everything",
            "-x",
        ] {
            assert_eq!(read(&words(muddled)), None, "{muddled}");
        }
    }
}
