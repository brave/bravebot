//! Naming a file with `@` from the window ([NAME-9](../../../docs/specs/naming-files.md#NAME-9)).
//!
//! The rules are `bravebot-mentions`', the ones the terminal uses. This module answers the two
//! questions the window asks of them, against the session's project: what to offer while a name is
//! typed, and which files a prompt names. Both answers go to a person, and neither reaches a model:
//! the files a turn reads are named again from the prompt by `turn.send` itself.

use crate::protocol::Failure;
use bravebot_agent::Workspace;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

/// What the window offers for `line`, with the cursor on row `cursor`.
///
/// `line` is the text the offer is made for, and the window sends the draft up to its caret, so a
/// name written in front of text already in the box is offered as it is at the end of one. The
/// text after the caret is not sent, so it is neither read nor replaced.
///
/// `typed` is what follows the `@` of the last word, or null when the line is not being typed
/// towards a name, which is what closes the list. `completes` is whether Enter on that row
/// completes the name rather than sending the line (NAME-7).
///
/// Each entry carries `written`, the path as it is written in a line (each whitespace character and
/// each backslash behind a backslash, NAME-8), and the answer carries `word`, the last word of the
/// line, which is the part a completion replaces. Both come from `bravebot-mentions`, as they do in
/// the terminal, so the window splices them rather than working out where the word begins or how a
/// name is written (NAME-9).
///
/// Each entry also carries `shownPath`, `path` drawn through
/// [`bravebot_agent::confirm::shown_name`], the marking a vouch prompt already gives a path, so
/// two entries whose names differ only by whitespace or a character that draws as nothing cannot
/// draw as the same row (NAME-4). `path`'s own trailing `/` for a directory is taken off before
/// marking, since marking would otherwise quote the whole name with the `/` inside the quotes and
/// the row's own re-adding of it (the window draws the directory and the name in separate spans,
/// and only the second ever carries a trailing `/`) would have nothing left at the end to find and
/// take off again. The window draws `shownPath` and picks by `path`, exactly as the terminal does.
///
/// The definitions a message may be addressed to come first, the rows `bravebot-mentions` builds
/// from `definitions` ([ADDRESS-2](../../../docs/specs/addressing-a-definition.md#ADDRESS-2)), and
/// the files after them. Every entry carries `kind` (`file`, `directory`, `session` or
/// `definition`) and `description`, which is a definition's own words and null for the rest. The
/// window draws both and decides nothing from either. A definition row also carries `marker`, the
/// `[@name]` a pick writes into the line, built by [`bravebot_mentions::marker`] as the terminal
/// builds it, and null for the rest.
///
/// `sources` and `definitions` are asked for only once a name is being typed, because they open the
/// session's workspace and the window asks about every line, most of which name nothing.
pub fn offer(
    project: &Path,
    line: &str,
    cursor: usize,
    sources: impl FnOnce() -> Result<Vec<(String, PathBuf)>, Failure>,
    definitions: impl FnOnce() -> Vec<bravebot_mentions::Entry>,
) -> Result<Value, Failure> {
    let Some(typed) = bravebot_mentions::typed_reference(line) else {
        return Ok(json!({ "typed": null, "word": null, "entries": [], "completes": false }));
    };
    let sources = sources()?;
    let mut entries = bravebot_mentions::definitions_matching(&typed, &definitions());
    entries.extend(bravebot_mentions::matching(project, &typed, &sources));
    let completes = bravebot_mentions::enter_completes(project, &typed, &entries, cursor, &sources);
    let entries: Vec<Value> = entries
        .into_iter()
        .map(|entry| {
            json!({
                "path": entry.path,
                "shownPath": bravebot_agent::confirm::shown_name(entry.path.trim_end_matches('/')),
                "written": bravebot_mentions::escape(&entry.path),
                "directory": entry.is_directory,
                "kind": entry.kind.as_str(),
                "description": match entry.kind {
                    bravebot_mentions::Kind::Definition => entry.note.clone(),
                    _ => None,
                },
                "marker": match entry.kind {
                    bravebot_mentions::Kind::Definition => {
                        Some(bravebot_mentions::marker(&entry.path, &entry.path))
                    }
                    _ => None,
                },
            })
        })
        .collect();
    let word = &line[bravebot_mentions::last_word_starts_at(line)..];
    Ok(json!({ "typed": typed, "word": word, "entries": entries, "completes": completes }))
}

/// The most bytes a pick's path or marker may hold. A draft is bounded by the request line the
/// host reads, and a name is written into it, so a name longer than a path the file system holds
/// is not one the list offered.
const MAX_WRITTEN: usize = 4096;

/// `draft` with the word before the caret replaced by the pick, and the caret after it, or null
/// where nothing may be taken (NAME-14).
///
/// `caret` counts UTF-16 units, as the window's text box does, and the answer's caret is counted
/// the same way, so the window sets it without knowing how the text is encoded here. The splice
/// is `bravebot-mentions`' ([`bravebot_mentions::take_reference`] and
/// [`bravebot_mentions::take_definition`]), the one the terminal uses, so the window writes
/// nothing of its own into the draft.
///
/// `pick` is `{ "kind": "reference", "path": ..., "directory": ... }` with the `path` of a row of
/// [`offer`] (it is escaped here, as `written` is), or `{ "kind": "definition", "marker": ...,
/// "earlier": ... }` where `earlier` is the marker of a pick the draft already holds, or null.
///
/// Nothing is validated against the list: the pick is written into the person's own draft and
/// no effect follows, and a head that does not end in a word beginning with `@` takes nothing.
/// A path or marker that is empty, holds a line break or a NUL, or is over [`MAX_WRITTEN`] bytes
/// also takes nothing, as does a pick of another shape.
pub fn take(draft: &str, caret: u64, pick: &Value) -> Option<Value> {
    let byte = byte_offset(draft, caret)?;
    let spliced = match pick.get("kind")?.as_str()? {
        "reference" => {
            let path = writable(pick.get("path")?.as_str()?)?;
            let directory = pick.get("directory")?.as_bool()?;
            bravebot_mentions::take_reference(
                draft,
                byte,
                &bravebot_mentions::escape(path),
                !directory,
            )?
        }
        "definition" => {
            let marker = writable(pick.get("marker")?.as_str()?)?;
            let earlier = match pick.get("earlier") {
                None | Some(Value::Null) => None,
                Some(earlier) => Some(writable(earlier.as_str()?)?),
            };
            bravebot_mentions::take_definition(draft, byte, marker, earlier)?
        }
        _ => return None,
    };
    let caret = utf16_offset(&spliced.text, spliced.caret)?;
    Some(json!({ "draft": spliced.text, "caret": caret }))
}

fn writable(text: &str) -> Option<&str> {
    let fits = !text.is_empty() && text.len() <= MAX_WRITTEN && !text.contains(['\n', '\r', '\0']);
    fits.then_some(text)
}

/// The byte offset of the character boundary `caret` UTF-16 units into `text`, or `None` where
/// the caret is past the end or between the two units of a surrogate pair.
fn byte_offset(text: &str, caret: u64) -> Option<usize> {
    let mut units: u64 = 0;
    for (at, c) in text.char_indices() {
        if units >= caret {
            return (units == caret).then_some(at);
        }
        units = units.saturating_add(u64::try_from(c.len_utf16()).ok()?);
    }
    (units == caret).then_some(text.len())
}

/// The UTF-16 units before the byte offset `byte` of `text`.
fn utf16_offset(text: &str, byte: usize) -> Option<usize> {
    text.get(..byte).map(|before| before.encode_utf16().count())
}

/// The files `prompt` names with `@`, in the order written, each surveyed by the read a turn
/// makes of a named file: confined to the workspace, a file that is there, and text.
///
/// A name that fails is a refused request naming it, so nothing is sent. Refused rather than left
/// out, because a file the person thinks went and did not would be worse than a send that says
/// why it stopped.
pub fn named(workspace: &Workspace, prompt: &str) -> Result<Vec<String>, Failure> {
    surveyed(workspace, bravebot_mentions::referenced(prompt))
}

/// The files a sent `prompt` names, read out of `shown`, the line as the window's box showed it,
/// where one is given.
///
/// The words behind a folded paste are sent as text and name no file (NAME-12), so the names are
/// read in the line with each paste still behind its marker. `shown` only narrows: a name it holds
/// that `prompt` does not is left out, so a window cannot name a file the sent words never named.
pub fn named_as_shown(
    workspace: &Workspace,
    prompt: &str,
    shown: Option<&str>,
) -> Result<Vec<String>, Failure> {
    let Some(shown) = shown else {
        return named(workspace, prompt);
    };
    let sent = bravebot_mentions::referenced(prompt);
    let names = bravebot_mentions::referenced(shown)
        .into_iter()
        .filter(|name| sent.contains(name))
        .collect();
    surveyed(workspace, names)
}

fn surveyed(workspace: &Workspace, names: Vec<String>) -> Result<Vec<String>, Failure> {
    let sources = workspace.reference_sources();
    // A name under a reference's alias is the file in that directory (REFER-6).
    bravebot_agent::named::surveyed(workspace, names, |name| {
        bravebot_mentions::resolved(workspace.root(), name, &sources)
    })
    .into_iter()
    .map(|surveyed| surveyed.map_err(Failure::bad_request))
    .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::ErrorCode;
    use std::cell::Cell;

    /// The window splices what the bridge hands it, so a name holding a space has to arrive
    /// escaped, and the word being replaced has to be the whole last word, escaped space and all.
    #[test]
    fn an_entry_with_a_space_is_offered_escaped_over_the_whole_word() {
        let root = tempfile::Builder::new()
            .prefix("bravebot-offer-space-")
            .tempdir()
            .expect("a scratch project");
        std::fs::create_dir_all(root.path().join("My Documents")).expect("directory");
        let answer = offer(
            root.path(),
            "read @My\\ Doc",
            0,
            || Ok(Vec::new()),
            Vec::new,
        )
        .expect("answers");
        assert_eq!(answer["word"], "@My\\ Doc");
        assert_eq!(answer["entries"][0]["path"], "My Documents/");
        assert_eq!(answer["entries"][0]["written"], "My\\ Documents/");
    }

    /// The window sends the draft up to its caret, so a name written in front of text already in
    /// the box is a head cut out of the middle of a line. It is answered as the end of a line is,
    /// with the word the head ends in, and a head that ends in a space is offered nothing.
    #[test]
    fn a_head_cut_from_the_middle_of_a_line_is_offered_the_file_and_a_space_offers_nothing()
    -> Result<(), String> {
        let root = tempfile::Builder::new()
            .prefix("bravebot-offer-head-")
            .tempdir()
            .map_err(|error| format!("a scratch project: {error}"))?;
        std::fs::create_dir_all(root.path().join("src"))
            .map_err(|error| format!("directory: {error}"))?;
        std::fs::write(root.path().join("src/main.rs"), "")
            .map_err(|error| format!("file: {error}"))?;
        let line = "@src/ma explain this";
        let (head, _) = line.split_at("@src/ma".len());
        let answer = offer(root.path(), head, 0, || Ok(Vec::new()), Vec::new)
            .map_err(|failure| failure.message)?;
        assert_eq!(answer["typed"], "src/ma");
        assert_eq!(answer["word"], "@src/ma");
        assert_eq!(answer["entries"][0]["path"], "src/main.rs");
        assert_eq!(answer["entries"][0]["written"], "src/main.rs");
        assert_eq!(answer["completes"], true);

        // Asked about the whole line, the last word is `this`, which names nothing: the reason
        // the window sends the head.
        let whole = offer(root.path(), line, 0, || Ok(Vec::new()), Vec::new)
            .map_err(|failure| failure.message)?;
        assert_eq!(whole["typed"], Value::Null);

        // The caret after a space is not after a word.
        let (spaced, _) = line.split_at("@src/ma ".len());
        let none = offer(root.path(), spaced, 0, || Ok(Vec::new()), Vec::new)
            .map_err(|failure| failure.message)?;
        assert_eq!(none["typed"], Value::Null);
        assert_eq!(none["word"], Value::Null);
        assert_eq!(none["entries"], json!([]));
        Ok(())
    }

    /// NAME-4: the window draws `shownPath`, not `path`, so a name holding a character that
    /// reads as nothing is visible there the same way the terminal's own list marks it, through
    /// the one function ([`bravebot_agent::confirm::shown_name`]) both front ends call.
    #[test]
    fn an_entry_carries_its_path_marked_for_a_character_that_reads_as_nothing() {
        let root = tempfile::Builder::new()
            .prefix("bravebot-offer-marked-")
            .tempdir()
            .expect("a scratch project");
        std::fs::write(root.path().join("a\u{200b}b.md"), "").expect("file");
        let answer =
            offer(root.path(), "read @a", 0, || Ok(Vec::new()), Vec::new).expect("answers");
        assert_eq!(answer["entries"][0]["path"], "a\u{200b}b.md");
        assert_eq!(
            answer["entries"][0]["shownPath"],
            bravebot_agent::confirm::shown_name("a\u{200b}b.md")
        );
        assert_ne!(
            answer["entries"][0]["shownPath"].as_str().unwrap(),
            "a\u{200b}b.md",
            "the marking changed nothing, so the test proves nothing"
        );
    }

    /// NAME-4: a marked directory's `shownPath` holds no trailing `/`, the same as a marked
    /// file's holds no quote mark around one that is not there. Marking the path whole, slash
    /// included, would put the closing quote after the slash, and the row that takes the slash
    /// off the end to draw the directory's icon and name in their own spans would find the quote
    /// there instead and take nothing off.
    #[test]
    fn a_marked_directorys_shown_path_carries_no_trailing_slash() {
        let root = tempfile::Builder::new()
            .prefix("bravebot-offer-marked-dir-")
            .tempdir()
            .expect("a scratch project");
        std::fs::create_dir_all(root.path().join("a\u{200b}b")).expect("directory");
        let answer =
            offer(root.path(), "read @a", 0, || Ok(Vec::new()), Vec::new).expect("answers");
        assert_eq!(answer["entries"][0]["path"], "a\u{200b}b/");
        assert_eq!(answer["entries"][0]["directory"], true);
        let shown = answer["entries"][0]["shownPath"].as_str().unwrap();
        assert_eq!(shown, bravebot_agent::confirm::shown_name("a\u{200b}b"));
        assert!(!shown.ends_with('/'), "{shown:?}");
    }

    /// NAME-9, NAME-11: the window is offered what the terminal is, so a fragment that begins
    /// nothing in the project finds the file below it, with the path a completion writes, and Enter
    /// completes it rather than sending the fragment.
    #[test]
    fn a_fragment_is_offered_the_file_below_it_and_enter_completes_it() {
        let root = tempfile::Builder::new()
            .prefix("bravebot-offer-found-")
            .tempdir()
            .expect("a scratch project");
        std::fs::create_dir_all(root.path().join("crates/cli/src")).expect("directory");
        std::fs::write(root.path().join("crates/cli/src/main.rs"), "").expect("file");
        let answer =
            offer(root.path(), "read @mainrs", 0, || Ok(Vec::new()), Vec::new).expect("answers");
        assert_eq!(answer["entries"][0]["path"], "crates/cli/src/main.rs");
        assert_eq!(answer["entries"][0]["written"], "crates/cli/src/main.rs");
        assert_eq!(answer["entries"][0]["directory"], false);
        assert_eq!(answer["completes"], true);
    }

    /// ADDRESS-2: the definitions come ahead of the files, each says what it is, what it is for and
    /// the marker a pick writes, and a file says neither more nor less than it did. The first row is the one the window's
    /// cursor starts on, so a definition is what Enter picks.
    #[test]
    fn definitions_are_offered_ahead_of_the_files_with_their_kind_and_description() {
        let root = tempfile::Builder::new()
            .prefix("bravebot-offer-definitions-")
            .tempdir()
            .expect("a scratch project");
        std::fs::write(root.path().join("review-notes.md"), "").expect("file");
        let answer = offer(
            root.path(),
            "ask @rev",
            0,
            || Ok(Vec::new()),
            || {
                vec![
                    bravebot_mentions::definition_entry("reviewer", "Reviews a diff."),
                    bravebot_mentions::definition_entry("lantern", "Keeps the lights."),
                ]
            },
        )
        .expect("answers");
        let rows = answer["entries"].as_array().expect("rows");
        assert_eq!(rows.len(), 2, "lantern does not hold the word: {rows:?}");
        assert_eq!(rows[0]["path"], "reviewer");
        assert_eq!(rows[0]["kind"], "definition");
        assert_eq!(rows[0]["description"], "Reviews a diff.");
        assert_eq!(rows[0]["marker"], "[@reviewer]");
        assert_eq!(rows[1]["path"], "review-notes.md");
        assert_eq!(rows[1]["kind"], "file");
        assert_eq!(rows[1]["description"], Value::Null);
        assert_eq!(rows[1]["marker"], Value::Null);
        assert_eq!(answer["completes"], true, "Enter on a definition picks it");
    }

    /// The window asks about every line it holds, and opening the session's workspace for each one
    /// made a turn waiting on an approval unable to be stopped. Only a name being typed needs it.
    #[test]
    fn a_line_naming_nothing_does_not_open_the_workspace() {
        let asked = Cell::new(false);
        let answer = offer(
            Path::new("."),
            "no reference here",
            0,
            || {
                asked.set(true);
                Ok(Vec::new())
            },
            || {
                asked.set(true);
                Vec::new()
            },
        )
        .expect("answers");
        assert!(
            !asked.get(),
            "the workspace or the definitions were read for a plain line"
        );
        assert_eq!(answer["typed"], Value::Null);
    }

    /// The window sends the caret in UTF-16 units and takes the answer's caret in the same, so a
    /// reference taken in the middle of a draft keeps the text after the caret byte for byte and
    /// puts the caret after the gap space. Rejects a splice that drops, trims or re-encodes the
    /// tail, and one that leaves the caret before the space.
    #[test]
    fn a_file_taken_before_text_keeps_the_tail_and_puts_the_caret_after_a_gap_space() {
        let pick = json!({ "kind": "reference", "path": "src/main.rs", "directory": false });
        assert_eq!(
            take("@ma,rest  \u{e9}\t", 3, &pick),
            Some(json!({ "draft": "@src/main.rs ,rest  \u{e9}\t", "caret": 13 }))
        );
        assert_eq!(
            take("read @ma and more", 8, &pick),
            Some(json!({ "draft": "read @src/main.rs and more", "caret": 18 }))
        );
    }

    /// A file at the end of the draft gets the space that closes it, with the caret after it.
    /// Rejects a take that leaves the caret before the space or writes no space.
    #[test]
    fn a_file_taken_at_the_end_gets_a_trailing_space() {
        let pick = json!({ "kind": "reference", "path": "src/main.rs", "directory": false });
        assert_eq!(
            take("read @ma", 8, &pick),
            Some(json!({ "draft": "read @src/main.rs ", "caret": 18 }))
        );
    }

    /// A directory is not finished, so the caret stays directly after its slash and the path can
    /// go on. Rejects a take that closes a directory with a space.
    #[test]
    fn a_directory_leaves_the_caret_after_its_slash() {
        let pick = json!({ "kind": "reference", "path": "src/", "directory": true });
        assert_eq!(
            take("read @sr", 8, &pick),
            Some(json!({ "draft": "read @src/", "caret": 10 }))
        );
        assert_eq!(
            take("@sr tail", 3, &pick),
            Some(json!({ "draft": "@src/ tail", "caret": 5 }))
        );
    }

    /// A name holding a space is written as it is read back, each space behind a backslash.
    /// Rejects a take that writes the path as the row shows it.
    #[test]
    fn a_path_holding_a_space_is_written_escaped() {
        let pick = json!({ "kind": "reference", "path": "My Documents/", "directory": true });
        assert_eq!(
            take("@My", 3, &pick),
            Some(json!({ "draft": "@My\\ Documents/", "caret": 15 }))
        );
    }

    /// Text before the caret is counted in UTF-16 units: `é` is one unit and two bytes, the
    /// emoji two units and four bytes. Rejects an answer whose caret is a byte offset (11 and 12
    /// here) and one counted in characters (8 for the emoji draft).
    #[test]
    fn the_caret_is_counted_in_utf16_units_past_non_ascii_text() {
        let pick = json!({ "kind": "reference", "path": "a.rs", "directory": false });
        assert_eq!(
            take("caf\u{e9} @a", 7, &pick),
            Some(json!({ "draft": "caf\u{e9} @a.rs ", "caret": 11 }))
        );
        assert_eq!(
            take("\u{1f600} @ma", 6, &pick),
            Some(json!({ "draft": "\u{1f600} @a.rs ", "caret": 9 }))
        );
        let directory = json!({ "kind": "reference", "path": "src/", "directory": true });
        assert_eq!(
            take("\u{1f600} @sr tail", 6, &directory),
            Some(json!({ "draft": "\u{1f600} @src/ tail", "caret": 8 }))
        );
    }

    /// A caret between the two units of an emoji is not a place the text can be cut, and one past
    /// the end is not in the draft. Rejects a caret that is rounded to the next character, which
    /// here would take the file at the `@a😀` word, and one that is accepted past the end.
    #[test]
    fn a_caret_inside_a_surrogate_pair_or_past_the_end_takes_nothing() {
        let pick = json!({ "kind": "reference", "path": "a.rs", "directory": false });
        assert_eq!(take("@a\u{1f600} x", 3, &pick), None);
        assert!(take("@a\u{1f600} x", 2, &pick).is_some());
        assert_eq!(take("@a", 3, &pick), None);
        assert_eq!(take("@a", 99, &pick), None);
    }

    /// Only a head that ends in a word beginning with `@` takes anything. Rejects a take that
    /// writes the reference after a plain word or after a space.
    #[test]
    fn a_head_not_ending_in_an_at_word_takes_nothing() {
        let pick = json!({ "kind": "reference", "path": "a.rs", "directory": false });
        assert_eq!(take("read ma", 7, &pick), None);
        assert_eq!(take("@ma ", 4, &pick), None);
        assert_eq!(take("", 0, &pick), None);
    }

    /// A path or a marker with a line break or a NUL has no written form, and an empty one or one
    /// of another shape is not a pick. Rejects a take that writes any of them into the draft.
    #[test]
    fn a_pick_with_a_line_break_a_nul_or_the_wrong_shape_takes_nothing() {
        for path in ["a\nb", "a\rb", "a\0b", ""] {
            let pick = json!({ "kind": "reference", "path": path, "directory": false });
            assert_eq!(take("@a", 2, &pick), None, "{path:?}");
        }
        let marker = json!({ "kind": "definition", "marker": "[@a\nb]" });
        assert_eq!(take("@a", 2, &marker), None);
        let earlier = json!({ "kind": "definition", "marker": "[@a]", "earlier": "[@b\0]" });
        assert_eq!(take("@a", 2, &earlier), None);
        let long = "a".repeat(MAX_WRITTEN + 1);
        let pick = json!({ "kind": "reference", "path": long, "directory": false });
        assert_eq!(take("@a", 2, &pick), None);
        for pick in [
            json!({ "kind": "other", "path": "a.rs", "directory": false }),
            json!({ "kind": "reference", "path": "a.rs" }),
            json!({ "kind": "reference", "directory": false }),
            json!({ "kind": "definition" }),
            json!({ "path": "a.rs", "directory": false }),
            json!(null),
        ] {
            assert_eq!(take("@a", 2, &pick), None, "{pick}");
        }
    }

    /// A definition replaces the word with its marker, and the marker of an earlier pick is taken
    /// out of the head, with the caret moving back with the text. Rejects a take that leaves the
    /// earlier marker standing, or reports the caret as it was before the removal.
    #[test]
    fn a_definition_taken_removes_the_earlier_marker_before_the_caret() {
        let pick = json!({ "kind": "definition", "marker": "[@reviewer]", "earlier": null });
        assert_eq!(
            take("ask @rev please", 8, &pick),
            Some(json!({ "draft": "ask [@reviewer] please", "caret": 16 }))
        );
        let pick =
            json!({ "kind": "definition", "marker": "[@reviewer]", "earlier": "[@lantern]" });
        assert_eq!(
            take("[@lantern] ask @rev", 19, &pick),
            Some(json!({ "draft": "ask [@reviewer] ", "caret": 16 }))
        );
    }

    /// The marker of an earlier pick after the caret is taken out of the tail too. Rejects a take
    /// that looks for it only before the caret.
    #[test]
    fn a_definition_taken_removes_the_earlier_marker_after_the_caret() {
        let pick =
            json!({ "kind": "definition", "marker": "[@reviewer]", "earlier": "[@lantern]" });
        assert_eq!(
            take("@rev then [@lantern] go", 4, &pick),
            Some(json!({ "draft": "[@reviewer] then go", "caret": 12 }))
        );
    }

    /// A workspace that cannot be opened is the refusal of the request being typed towards a name,
    /// not an empty list that looks like nothing matched.
    #[test]
    fn a_name_being_typed_reports_a_workspace_that_will_not_open() {
        let refused = offer(
            Path::new("."),
            "read @par",
            0,
            || Err(Failure::new(ErrorCode::Internal, "no workspace")),
            Vec::new,
        )
        .expect_err("refused");
        assert_eq!(refused.message, "no workspace");
    }
}
