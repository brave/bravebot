//! What a `turn.send` carries as bytes: pictures a person pasted and pictures or PDFs a person
//! dropped, and what a front end is told about a file it is about to stage.
//!
//! Each list is checked in full before a turn starts, and anything this side can tell is wrong
//! refuses the send. A turn that lost the picture it was sent with answers without what it was
//! asked about and reports success, which is worse than a send the caller is told to retry.

use crate::protocol::{Failure, Request};
use base64::Engine;
use bravebot_agent::turn::{MAX_PASTED_IMAGE_BYTES, PASTED_IMAGE_MEDIA, PastedImage};
use bravebot_agent::workspace::{MAX_SCALABLE_PICTURE_BYTES, dropped_size_limit};
use bravebot_filetype::by_name::{Kind, kind_of, media_for};
use serde_json::{Value, json};
use std::path::Path;

/// The pictures a person pasted into this prompt (PASTE-2).
///
/// `images` is a list of `{ "media", "data" }`, the data standard base64. An absent or `null`
/// list is none. Any other shape, a type outside [`PASTED_IMAGE_MEDIA`], data that does not decode, an
/// empty picture or one over [`MAX_PASTED_IMAGE_BYTES`] refuses the send.
pub fn pasted(request: &Request) -> Result<Vec<PastedImage>, Failure> {
    let entries = match request.params.get("images") {
        None | Some(Value::Null) => return Ok(Vec::new()),
        Some(Value::Array(entries)) => entries,
        Some(_) => return Err(Failure::bad_request("`images` must be a list")),
    };
    entries.iter().map(pasted_image).collect()
}

fn pasted_image(entry: &Value) -> Result<PastedImage, Failure> {
    let (Some(media), Some(data)) = (
        entry.get("media").and_then(Value::as_str),
        entry.get("data").and_then(Value::as_str),
    ) else {
        return Err(Failure::bad_request(
            "a pasted picture is an object with a string `media` and a string `data`",
        ));
    };
    let Some(media_type) = PASTED_IMAGE_MEDIA
        .iter()
        .copied()
        .find(|known| *known == media)
    else {
        return Err(Failure::bad_request(format!(
            "a pasted picture is one of {}, and {media} is not",
            PASTED_IMAGE_MEDIA.join(", ")
        )));
    };
    // Refused before decoding, so an oversized string is never decoded into memory.
    if data.len() > MAX_PASTED_IMAGE_BYTES.div_ceil(3) * 4 {
        return Err(too_large(data.len() / 4 * 3));
    }
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(data)
        .map_err(|_| Failure::bad_request("a pasted picture's `data` is not standard base64"))?;
    if bytes.is_empty() {
        return Err(Failure::bad_request("a pasted picture holds no bytes"));
    }
    if bytes.len() > MAX_PASTED_IMAGE_BYTES {
        return Err(too_large(bytes.len()));
    }
    Ok(PastedImage { media_type, bytes })
}

/// The type a front end that re-encodes a pasted picture writes it as. PNG, because it is lossless
/// and every clipboard offers a picture as one.
const REENCODED: &str = "image/png";

/// Whether a front end may stage a pasted picture of `bytes` (PASTE-11): `{ "ok": true }` with the
/// type to name it by once re-encoded and the noun its marker uses, or `{ "ok": false }` with the
/// note to show for one too large. The cap is the one [`pasted`] holds a send to and the terminal's
/// clipboard reader stages by, the note is the terminal's, and the noun is the one the terminal
/// writes, so a picture one front end takes the other takes under the same marker.
pub fn paste_check(request: &Request) -> Result<Value, Failure> {
    let Some(bytes) = request.param("bytes").as_u64() else {
        return Err(Failure::bad_request("`bytes` must be a whole number"));
    };
    let most = MAX_PASTED_IMAGE_BYTES as u64;
    Ok(if bytes > most {
        json!({ "ok": false, "note": bravebot_i18n::sizes::paste_too_large(bytes, most) })
    } else {
        json!({ "ok": true, "media": REENCODED, "noun": Kind::Attachment(REENCODED).noun() })
    })
}

/// A pasted picture over the cap, scaled down the way the terminal scales one (PASTE-6, PASTE-11).
///
/// `data` is the picture as it came off the clipboard, standard base64. The answer is
/// `{ "ok": true }` with the type, the marker's noun, the scaled picture as base64 and its length,
/// or `{ "ok": false }` with the terminal's note at the size the picture was pasted at, for one
/// that will not decode or is still over the cap. The scaling and the cap are
/// [`bravebot_agent::picture::pasted_within_cap`]'s, the function the terminal's clipboard reader
/// calls. Data longer than [`MAX_SCALABLE_PICTURE_BYTES`] would decode to is refused before it is
/// decoded, so the bridge holds no more than a dropped picture is read to. Data that is not a
/// string, not base64 or holds no bytes is `bad_request`.
pub fn paste_scale(request: &Request) -> Result<Value, Failure> {
    let Some(data) = request.param("data").as_str() else {
        return Err(Failure::bad_request("`data` must be a string"));
    };
    let too_large = |pasted: usize| {
        json!({
            "ok": false,
            "note": bravebot_i18n::sizes::paste_too_large(pasted as u64, MAX_PASTED_IMAGE_BYTES as u64),
        })
    };
    if data.len() > MAX_SCALABLE_PICTURE_BYTES.div_ceil(3) * 4 {
        return Ok(too_large(data.len() / 4 * 3));
    }
    let pasted = base64::engine::general_purpose::STANDARD
        .decode(data)
        .map_err(|_| Failure::bad_request("`data` is not standard base64"))?;
    if pasted.is_empty() {
        return Err(Failure::bad_request("`data` holds no bytes"));
    }
    Ok(match bravebot_agent::picture::pasted_within_cap(&pasted) {
        Some(png) => json!({
            "ok": true,
            "media": REENCODED,
            "noun": Kind::Attachment(REENCODED).noun(),
            "bytes": png.len(),
            "data": base64::engine::general_purpose::STANDARD.encode(&png),
        }),
        None => too_large(pasted.len()),
    })
}

/// A text paste with the characters a terminal draws as nothing taken out (PASTE-10):
/// `{ "text", "removed" }`, and `note` as well when any were removed. The map is the terminal's,
/// [`bravebot_core::invisible::without_invisible`], and the note is the terminal's, so a paste one
/// front end cleans the other cleans the same way and says so in the same words.
pub fn paste_clean(request: &Request) -> Result<Value, Failure> {
    let Some(text) = request.param("text").as_str() else {
        return Err(Failure::bad_request("`text` must be a string"));
    };
    let (cleaned, removed) = bravebot_core::invisible::without_invisible(text);
    let mut answer = json!({ "text": cleaned, "removed": removed });
    if removed > 0 {
        answer["note"] = json!(bravebot_i18n::t!(paste_invisible_removed, count = removed));
    }
    Ok(answer)
}

fn too_large(size: usize) -> Failure {
    Failure::bad_request(format!(
        "a pasted picture of {size} bytes is over the {MAX_PASTED_IMAGE_BYTES} a paste may be"
    ))
}

/// A line typed into a running turn, with each marker in it replaced by what the turn can be given
/// (DROP-8).
///
/// `files` is a list of `{ marker, name }`, a dropped file standing for its name, and `pictures` a
/// list of markers, each standing for a sentence saying it cannot be shown. Both are optional. The
/// words are the ones the terminal uses, from `bravebot_filetype::markers`, so the two front ends
/// hand the planner the same line.
pub fn in_words(request: &Request, line: &str) -> Result<String, Failure> {
    in_words_because(
        request,
        line,
        "a picture cannot join a turn that is already running",
    )
}

/// A line the driver carries out itself, such as `/schedule`, with each dropped file's marker
/// replaced by the file's name and each pasted picture's marker by the sentence that it cannot
/// join the command (DROP-4). The params are those of [`in_words`], and the sentence is the one the
/// terminal writes for such a line, so nothing but names and sentences enters the line.
pub fn in_words_for_a_command(request: &Request, line: &str) -> Result<String, Failure> {
    in_words_because(
        request,
        line,
        bravebot_filetype::markers::A_PICTURE_CANNOT_JOIN_A_COMMAND,
    )
}

/// `line` with each marker in `files` replaced by the file's name, and each marker in `pictures`
/// by a sentence saying the picture cannot be shown, for the reason `why`.
fn in_words_because(request: &Request, line: &str, why: &str) -> Result<String, Failure> {
    let refused = |what: &str| Failure::bad_request(format!("`{what}` is malformed"));
    let mut named = Vec::new();
    match request.params.get("files") {
        None | Some(Value::Null) => {}
        Some(Value::Array(files)) => {
            for file in files {
                let (Some(marker), Some(name)) = (
                    file.get("marker").and_then(Value::as_str),
                    file.get("name").and_then(Value::as_str),
                ) else {
                    return Err(refused("files"));
                };
                named.push((marker, name));
            }
        }
        Some(_) => return Err(refused("files")),
    }
    let mut pictures = Vec::new();
    match request.params.get("pictures") {
        None | Some(Value::Null) => {}
        Some(Value::Array(markers)) => {
            for marker in markers {
                pictures.push(marker.as_str().ok_or_else(|| refused("pictures"))?);
            }
        }
        Some(_) => return Err(refused("pictures")),
    }
    let line = bravebot_filetype::markers::put_back_to_names(line, named);
    Ok(bravebot_filetype::markers::put_back_to_words(
        &line, pictures, why,
    ))
}

/// The pictures and PDFs a person dropped onto this prompt, each with the media type its
/// extension names (DROP-10).
///
/// `attachments` is a list of absolute paths. Each must name a regular file whose extension the
/// agent carries as bytes, no larger than the agent will carry. The type comes from the agent's
/// table and never from the caller. An absent or `null` list is none, and any other shape
/// refuses the send.
pub fn dropped(request: &Request) -> Result<Vec<(String, &'static str)>, Failure> {
    let entries = match request.params.get("attachments") {
        None | Some(Value::Null) => return Ok(Vec::new()),
        Some(Value::Array(entries)) => entries,
        Some(_) => {
            return Err(Failure::bad_request(
                "`attachments` must be a list of paths",
            ));
        }
    };
    entries
        .iter()
        .map(|entry| {
            let named = entry
                .as_str()
                .ok_or_else(|| Failure::bad_request("`attachments` must be a list of paths"))?;
            dropped_attachment(named).map(|media| (named.to_string(), media))
        })
        .collect()
}

/// Whether `named` spells a network path: two separators, each `\` or `/`, at its start, which
/// is a share (`\\host\share`, `//host/share`), the verbatim form of one (`\\?\UNC\host\share`) or a
/// device (`\\.\pipe\x`), or the native form `\??\UNC\host\share`. The verbatim form of a drive
/// (`\\?\C:\work`, `\??\C:\work`) is spelled as a drive path, as `C:\work` is, and is not one.
/// The text does not say whether a drive letter is a local disk or a mapped share; a name under
/// a letter is judged as every other drive path is.
///
/// Windows connects to the host a network path names when the path is opened or its type is asked
/// for, so a path that is one is refused before `is_dir`, `is_file` or `metadata` is called on it.
/// It is judged from the text alone, on every host, so that a name is refused alike wherever it
/// is read: a host that separates with `/` only reads `//x` as `/x`.
pub(crate) fn names_a_network_path(named: &str) -> bool {
    fn separator(c: char) -> bool {
        c == '\\' || c == '/'
    }
    fn at_a_drive(text: &str) -> bool {
        let mut chars = text.chars();
        chars
            .next()
            .is_some_and(|letter| letter.is_ascii_alphabetic())
            && chars.next() == Some(':')
            && chars.next().is_none_or(separator)
    }
    if let Some(rest) = named
        .strip_prefix(separator)
        .and_then(|rest| rest.strip_prefix(separator))
    {
        let verbatim_drive = rest
            .strip_prefix('?')
            .and_then(|tail| tail.strip_prefix(separator))
            .is_some_and(at_a_drive);
        return !verbatim_drive;
    }
    named
        .strip_prefix(separator)
        .and_then(|rest| rest.strip_prefix("??"))
        .and_then(|rest| rest.strip_prefix(separator))
        .is_some_and(|tail| !at_a_drive(tail))
}

/// The questions a dropped name is asked of the file system. Every one can make Windows connect to
/// the host of a network path, so the sinks ask them through this trait, which a test replaces
/// with one that records the questions.
pub(crate) trait FileSystem {
    fn is_dir(&self, path: &Path) -> bool;
    fn is_file(&self, path: &Path) -> bool;
    fn metadata(&self, path: &Path) -> Option<std::fs::Metadata>;
}

/// The file system of this host.
pub(crate) struct Disk;

impl FileSystem for Disk {
    fn is_dir(&self, path: &Path) -> bool {
        path.is_dir()
    }
    fn is_file(&self, path: &Path) -> bool {
        path.is_file()
    }
    fn metadata(&self, path: &Path) -> Option<std::fs::Metadata> {
        path.metadata().ok()
    }
}

/// A file system that records each question it is asked and finds nothing, for a test of the
/// order a sink asks them in.
#[cfg(test)]
#[derive(Default)]
pub(crate) struct Asked(pub(crate) std::cell::RefCell<Vec<String>>);

#[cfg(test)]
impl FileSystem for Asked {
    fn is_dir(&self, path: &Path) -> bool {
        self.0
            .borrow_mut()
            .push(format!("is_dir {}", path.display()));
        false
    }
    fn is_file(&self, path: &Path) -> bool {
        self.0
            .borrow_mut()
            .push(format!("is_file {}", path.display()));
        false
    }
    fn metadata(&self, path: &Path) -> Option<std::fs::Metadata> {
        self.0
            .borrow_mut()
            .push(format!("metadata {}", path.display()));
        None
    }
}

fn dropped_attachment(named: &str) -> Result<&'static str, Failure> {
    dropped_attachment_on(&Disk, named)
}

fn dropped_attachment_on(disk: &impl FileSystem, named: &str) -> Result<&'static str, Failure> {
    if names_a_network_path(named) {
        return Err(Failure::bad_request(format!(
            "{named} is a network path, and dropping one is refused"
        )));
    }
    let path = Path::new(named);
    if !path.is_absolute() {
        return Err(Failure::bad_request(format!(
            "a dropped file is named by an absolute path, and {named} is not one"
        )));
    }
    if disk.is_dir(path) {
        return Err(Failure::bad_request(format!(
            "{named} is a directory, and dropping one attaches nothing"
        )));
    }
    let metadata = disk
        .metadata(path)
        .filter(std::fs::Metadata::is_file)
        .ok_or_else(|| Failure::bad_request(format!("{named} names no file to drop")))?;
    let Some(media) = media_for(named) else {
        return Err(Failure::bad_request(format!(
            "{named} is not a picture or a PDF; a text file belongs in `dropped`"
        )));
    };
    if let Some(note) = over_the_cap(path, metadata.len(), media) {
        return Err(Failure::bad_request(note));
    }
    Ok(media)
}

/// The note for a dropped picture or PDF of `bytes` at `path` that is larger than the agent will
/// carry, or `None` when it is within the cap. The cap is the agent's for the type `media` names: a
/// PNG or JPEG the agent scales down is held to its ceiling and not to the size a request carries.
/// The window shows the note as it stands, so it is in the terminal's words and in the locale
/// `bravebot-rpc` chose, which is `en-US`.
fn over_the_cap(path: &Path, bytes: u64, media: &str) -> Option<String> {
    let most = dropped_size_limit(media) as u64;
    (bytes > most).then(|| {
        let name = path
            .file_name()
            .map_or_else(|| path.to_string_lossy(), |name| name.to_string_lossy());
        bravebot_i18n::sizes::attachment_too_large(&name, bytes, most)
    })
}

/// More files than one drop names; a longer list is not a drop.
const MOST_IN_ONE_DROP: usize = 100;

/// What each dropped file is, for a front end staging a drop (DROP-12).
///
/// `files` is a list of `{ "path", "bytes" }`, the size being what the front end found on disk, and
/// the answer is one entry per file in the same order: `null` for a type nothing takes, whose path
/// the front end writes out as text (DROP-4); `{ "note" }` for a picture or PDF larger than the
/// agent will carry, which the front end shows and leaves out; and otherwise the kind and the noun
/// its marker uses. The rules are `bravebot_filetype`'s, the ones the terminal stages a drop by,
/// and the cap is the agent's, the one `turn.send` holds an attachment to. No file is opened.
pub fn classified(request: &Request) -> Result<Value, Failure> {
    let refused = || {
        Failure::bad_request(format!(
            "`files` must be a list of at most {MOST_IN_ONE_DROP} objects with a string `path` and a whole `bytes`"
        ))
    };
    let Some(files) = request
        .param("files")
        .as_array()
        .filter(|files| files.len() <= MOST_IN_ONE_DROP)
    else {
        return Err(refused());
    };
    let files = files
        .iter()
        .map(|file| {
            let (Some(path), Some(bytes)) = (
                file.get("path").and_then(Value::as_str),
                file.get("bytes").and_then(Value::as_u64),
            ) else {
                return Err(refused());
            };
            let Some(kind) = kind_of(path) else {
                return Ok(Value::Null);
            };
            // Text has no cap: the turn reads it the way it reads a file named with `@`.
            if let Kind::Attachment(media) = kind
                && let Some(note) = over_the_cap(Path::new(path), bytes, media)
            {
                return Ok(json!({ "note": note }));
            }
            Ok(json!({ "kind": word(kind), "noun": kind.noun() }))
        })
        .collect::<Result<Vec<_>, Failure>>()?;
    Ok(json!({ "files": files }))
}

/// The kind as the window's `DropKind` spells it.
fn word(kind: Kind) -> &'static str {
    match kind {
        Kind::Attachment(bravebot_core::vetting::PDF) => "pdf",
        Kind::Attachment(_) => "image",
        Kind::Text => "text",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bravebot_filetype::markers::{A_PICTURE_CANNOT_JOIN_A_COMMAND, picture_in_words};

    fn request(params: Value) -> Request {
        Request {
            id: 1,
            method: "schedule.command".to_string(),
            params,
        }
    }

    /// Rejects a command line that reaches the driver with a dropped file's marker in place of
    /// its name (DROP-4).
    #[test]
    fn a_command_line_names_each_dropped_file() {
        let request = request(json!({
            "files": [{ "marker": "[Image #1]", "name": "shot.png" }],
        }));
        assert_eq!(
            in_words_for_a_command(&request, "list [Image #1]").unwrap(),
            "list shot.png"
        );
    }

    /// Rejects a command line whose pasted picture is described with the interjection's reason,
    /// or left as its marker, in place of the terminal's sentence for a command (DROP-4).
    #[test]
    fn a_picture_pasted_onto_a_command_line_is_said_not_to_join_it() {
        let request = request(json!({ "pictures": ["[Image #2]"] }));
        assert_eq!(
            in_words_for_a_command(&request, "list [Image #2]").unwrap(),
            format!(
                "list {}",
                picture_in_words("[Image #2]", A_PICTURE_CANNOT_JOIN_A_COMMAND)
            )
        );
    }

    /// Rejects a change to the sentence an interjected line gives a pasted picture (DROP-8).
    #[test]
    fn an_interjected_picture_keeps_its_own_sentence() {
        let request = request(json!({ "pictures": ["[Image #2]"] }));
        assert_eq!(
            in_words(&request, "see [Image #2]").unwrap(),
            format!(
                "see {}",
                picture_in_words(
                    "[Image #2]",
                    "a picture cannot join a turn that is already running"
                )
            )
        );
    }

    /// Rejects a `pastes.scale` that decodes data longer than the ceiling a dropped picture is read
    /// to. The data is not base64, so decoding it would answer a bad request rather than the note.
    #[test]
    fn a_paste_past_the_scalable_ceiling_is_refused_before_it_is_decoded() {
        let length = MAX_SCALABLE_PICTURE_BYTES.div_ceil(3) * 4 + 4;
        let answer = paste_scale(&request(json!({ "data": "!".repeat(length) }))).unwrap();
        assert_eq!(
            answer,
            json!({
                "ok": false,
                "note": bravebot_i18n::sizes::paste_too_large(
                    (length / 4 * 3) as u64,
                    MAX_PASTED_IMAGE_BYTES as u64
                ),
            })
        );
        // At the ceiling the data is decoded, and so refused for not being base64.
        let at = MAX_SCALABLE_PICTURE_BYTES.div_ceil(3) * 4;
        let failure = paste_scale(&request(json!({ "data": "!".repeat(at) }))).unwrap_err();
        assert_eq!(failure.code, crate::protocol::ErrorCode::BadRequest);
    }

    /// Rejects a `pastes.scale` whose `data` is missing, not a string, not base64 or empty, and is
    /// answered as anything but a bad request.
    #[test]
    fn malformed_data_refuses_a_paste_scale() {
        for params in [
            json!({}),
            json!({ "data": 7 }),
            json!({ "data": ["iVBORw=="] }),
            json!({ "data": "not base64!" }),
            json!({ "data": "" }),
        ] {
            let failure = paste_scale(&request(params.clone())).unwrap_err();
            assert_eq!(
                failure.code,
                crate::protocol::ErrorCode::BadRequest,
                "{params}"
            );
        }
    }

    /// Rejects a network-path test that misses a share spelling, including the spellings of this
    /// machine's own share of a drive, or refuses a drive path spelled in its verbatim form.
    #[test]
    fn a_name_is_a_network_path_when_it_starts_with_two_separators() {
        for named in [
            "//host/share/x",
            r"\\host\share\x",
            r"\/host/share",
            r"/\host/share",
            r"\\?\UNC\host\share",
            r"\\.\UNC\host\share",
            r"\\.\pipe\x",
            r"\??\UNC\host\share",
            r"//?/UNC/host/share",
            r"\\localhost\C$\work\a.png",
            r"\\127.0.0.1\C$\work\a.png",
            r"\\?\UNC\localhost\C$\work\a.png",
            "//",
        ] {
            assert!(names_a_network_path(named), "{named}");
        }
        for named in [
            "/home/me/a.png",
            "/home//me/a.png",
            r"C:\work\a.png",
            r"C:/work/a.png",
            r"\work\a.png",
            r"\\?\C:\work\a.png",
            r"\??\C:\work\a.png",
            "a.png",
            "",
        ] {
            assert!(!names_a_network_path(named), "{named}");
        }
    }

    /// Rejects a `dropped_attachment` that asks the file system anything about a network path
    /// before refusing it: the file system is not asked, and the answer is the refusal for a
    /// share, not the one for a file that is not there. A name on this machine is asked about, so
    /// the recording file system is the one the function used.
    #[test]
    fn a_dropped_picture_on_a_network_path_is_refused_without_asking_the_file_system() {
        for named in [
            "//host/share/a.png",
            r"\\host\share\a.png",
            r"\\?\UNC\host\share\a.png",
        ] {
            let disk = Asked::default();
            let failure = dropped_attachment_on(&disk, named).unwrap_err();
            assert_eq!(failure.code, crate::protocol::ErrorCode::BadRequest);
            assert!(
                failure.message.contains("network path"),
                "{named}: {failure:?}"
            );
            assert_eq!(disk.0.borrow().as_slice(), &[] as &[String], "{named}");
        }
        let here = if cfg!(windows) {
            r"C:\work\a.png"
        } else {
            "/work/a.png"
        };
        let disk = Asked::default();
        let failure = dropped_attachment_on(&disk, here).unwrap_err();
        assert!(failure.message.contains("names no file"), "{failure:?}");
        assert_eq!(
            disk.0.borrow().as_slice(),
            [format!("is_dir {here}"), format!("metadata {here}")]
        );
    }

    /// Rejects a command line carried out with `files` or `pictures` of the wrong shape.
    #[test]
    fn malformed_markers_refuse_a_command_line() {
        for params in [
            json!({ "files": "shot.png" }),
            json!({ "files": [{ "marker": "[Image #1]" }] }),
            json!({ "pictures": [1] }),
            json!({ "pictures": {} }),
        ] {
            let failure = in_words_for_a_command(&request(params.clone()), "list").unwrap_err();
            assert_eq!(
                failure.code,
                crate::protocol::ErrorCode::BadRequest,
                "{params}"
            );
        }
    }
}
