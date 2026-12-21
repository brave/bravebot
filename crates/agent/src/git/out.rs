//! What a read prints: the collectors that keep a file's lines apart from the surrounding text, and the helpers that word them.

use std::borrow::Cow;
use std::fmt::Write as _;
use std::time::Instant;

use gix_object::Kind;
use gix_object::tree::EntryKind;

use bravebot_core::paging::within;

use super::{BINARY_PROBE, Listing, MAX_COUNT, MAX_LINE_CHARS, MAX_LINES, Request};

/// What [`Text::add`] writes after a line it shortened.
const LINE_CUT: &str = " [line cut]";

/// Lines of one file, as an answer printed them.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Printed {
    /// Relative to the repository's root.
    pub path: String,
    /// Which line of the file the first of them is.
    pub first_line: usize,
    pub text: String,
}

/// How far a log has got: the matching commits it passed over for `skip`, then those it listed.
#[derive(Default)]
pub(super) struct Page {
    pub(super) passed: usize,
    pub(super) shown: usize,
}

/// Where the next line a search prints goes.
pub(super) enum Place {
    Passed,
    Here,
    /// The page is full, and this skip starts the next one with it.
    Next(usize),
}

impl Page {
    pub(super) fn place(&mut self, request: &Request<'_>) -> Place {
        if self.passed < request.skip {
            self.passed += 1;
            return Place::Passed;
        }
        if self.shown == request.count.min(MAX_COUNT) {
            return Place::Next(request.skip + self.shown);
        }
        self.shown += 1;
        Place::Here
    }
}

pub(super) struct Out<'w> {
    pub(super) text: Text,
    pub(super) shown: Vec<String>,
    pub(super) printed: Vec<Printed>,
    pub(super) withheld_any: bool,
    pub(super) timed_out: bool,
    pub(super) withheld: &'w dyn Fn(&str) -> bool,
    pub(super) deadline: Instant,
    /// Set by a status, for [`Answer::listing`].
    pub(super) listing: Option<Listing>,
    /// Whether a status left out something it could have listed, beyond what the answer's own
    /// flags say.
    pub(super) listing_partial: bool,
    /// From [`Request::every_untracked`].
    pub(super) every_untracked: bool,
    /// From [`Request::beside`].
    pub(super) beside: crate::tools::Beside,
    /// Set by a show of a file, for [`Answer::next_line`](super::Answer::next_line).
    pub(super) next_line: Option<usize>,
    /// Set by a show, for [`Answer::showed`](super::Answer::showed).
    pub(super) showed: Option<super::Showed>,
}

impl Out<'_> {
    /// Whether the deadline has passed, noting that it has.
    pub(super) fn late(&mut self) -> bool {
        if Instant::now() >= self.deadline {
            self.timed_out = true;
        }
        self.timed_out
    }

    /// What can still read a file this answer declines to show, diff or search, from the tools the
    /// turn's list holds ([TOOL-6](../../../../docs/specs/tools/tool-surface.md#TOOL-6)): the text
    /// that goes at the end of the note, empty where the turn holds neither tool. It depends on
    /// the turn's list alone, never on a byte of the file.
    pub(super) fn instead(&self) -> &'static str {
        match (
            self.beside.holds(crate::tools::Named::ReadFile),
            self.beside.holds(crate::tools::Named::Run),
        ) {
            (true, true) => "; use read_file on the working copy, or run",
            (true, false) => "; use read_file on the working copy",
            (false, true) => "; use run",
            (false, false) => "",
        }
    }

    /// What can still search a file a search passes over for its size, as [`Out::instead`] says
    /// what can read one: the `search` tool on the working copy, which reads a file of any size,
    /// and `run`, each only where the turn's list holds it.
    pub(super) fn search_instead(&self) -> &'static str {
        match (
            self.beside.holds(crate::tools::Named::Search),
            self.beside.holds(crate::tools::Named::Run),
        ) {
            (true, true) => "; use the search tool on the working copy, or run",
            (true, false) => "; use the search tool on the working copy",
            (false, true) => "; use run",
            (false, false) => "",
        }
    }

    /// Whether another entry fits. One that does not is what makes a full answer a cut one.
    pub(super) fn room(&mut self) -> bool {
        if self.text.full() {
            self.text.cut = true;
            return false;
        }
        true
    }

    /// Where the answer stands before one file's patch, for [`Out::settle`].
    pub(super) fn mark(&self) -> Mark {
        Mark {
            body: self.text.body.len(),
            around: self.text.around.len(),
            lines: self.text.lines,
            shortened: self.text.shortened,
            shown: self.shown.len(),
            printed: self.printed.len(),
        }
    }

    /// After one file's patch: where the answer's bytes ran out inside it and an earlier file is
    /// already in the answer, take the patch back whole, so the answer ends at a file the planner
    /// has all of and the path of the file left out is not recorded as shown. A patch that is the
    /// answer's first stays as far as its whole lines fit, since no later page would hold it
    /// either.
    pub(super) fn settle(&mut self, mark: &Mark) {
        if !self.text.over() || mark.shown == 0 {
            return;
        }
        self.text.body.truncate(mark.body);
        self.text.around.truncate(mark.around);
        self.text.lines = mark.lines;
        self.text.shortened = mark.shortened;
        self.shown.truncate(mark.shown);
        self.printed.truncate(mark.printed);
    }
}

/// What [`Out::mark`] records.
pub(super) struct Mark {
    body: usize,
    around: usize,
    lines: usize,
    shortened: bool,
    shown: usize,
    printed: usize,
}

#[derive(Default)]
pub(super) struct Text {
    pub(super) body: String,
    /// The body with each line of a file's contents left blank, so its line numbers are the
    /// body's.
    pub(super) around: String,
    pub(super) lines: usize,
    pub(super) cut: bool,
    /// Whether a line was shortened at [`MAX_LINE_CHARS`].
    pub(super) shortened: bool,
    /// The most bytes the body holds, for a question held to any.
    most: Option<usize>,
    /// Whether a line was refused because the body would then hold more than `most`.
    over: bool,
}

impl Text {
    /// Hold the body to `most` bytes from here on, each line added whole or not at all.
    pub(super) fn hold_to(&mut self, most: usize) {
        self.most = Some(most);
    }

    /// Add a line, shortened past [`MAX_LINE_CHARS`], and say how many of its bytes were shown;
    /// `None` once the answer is full. `content` marks a line of a file's contents.
    pub(super) fn add(&mut self, line: &str, content: bool) -> Option<usize> {
        if self.lines >= MAX_LINES || self.over {
            self.cut = true;
            return None;
        }
        if let Some(most) = self.most
            && within(self.body.len(), Self::bytes_of(line), most).is_none()
        {
            self.cut = true;
            self.over = true;
            return None;
        }
        let (end, shortened) = Self::end_of(line);
        if shortened {
            self.cut = true;
            self.shortened = true;
        }
        self.body.push_str(&line[..end]);
        if shortened {
            self.body.push_str(LINE_CUT);
        }
        self.body.push('\n');
        if !content {
            self.around.push_str(&line[..end]);
        }
        self.around.push('\n');
        self.lines += 1;
        Some(end)
    }

    /// Add a line that is not a file's contents; false once the answer is full.
    pub(super) fn line(&mut self, line: &str) -> bool {
        self.add(line, false).is_some()
    }

    pub(super) fn full(&self) -> bool {
        self.lines >= MAX_LINES || self.over
    }

    /// Whether a line was refused for the bytes the body may hold, so nothing more is added.
    pub(super) fn over(&self) -> bool {
        self.over
    }

    /// Where [`Text::add`] stops a line, at a char boundary past [`MAX_LINE_CHARS`], and whether
    /// that is short of its end.
    fn end_of(line: &str) -> (usize, bool) {
        match line.char_indices().nth(MAX_LINE_CHARS) {
            Some((end, _)) => (end, true),
            None => (line.len(), false),
        }
    }

    /// The bytes [`Text::add`] puts in the body for `line`: what it keeps of it, the mark of a
    /// cut, and the newline.
    fn bytes_of(line: &str) -> usize {
        let (end, shortened) = Self::end_of(line);
        let mark = if shortened { LINE_CUT.len() } else { 0 };
        end.saturating_add(mark).saturating_add(1)
    }

    /// Whether the body with `lines` added is at most `most` bytes.
    pub(super) fn fits(&self, lines: &[String], most: usize) -> bool {
        let mut used = Some(self.body.len());
        for line in lines {
            used = used.and_then(|used| within(used, Self::bytes_of(line), most));
        }
        used.is_some()
    }

    /// Add a line that is not a file's contents where the body is then at most `most` bytes; false,
    /// with the answer cut, where it would be more or the answer is full. The line is added as
    /// [`Text::add`] prints it, or not at all.
    pub(super) fn line_within(&mut self, line: &str, most: usize) -> bool {
        if within(self.body.len(), Self::bytes_of(line), most).is_none() {
            self.cut = true;
            return false;
        }
        self.line(line)
    }
}

/// Bytes as text, with each byte that is not part of UTF-8 written as `\xNN` rather than all of
/// them replaced by one character, so two lines that differ only there still differ.
pub(super) fn escaped(bytes: &[u8]) -> Cow<'_, str> {
    match std::str::from_utf8(bytes) {
        Ok(text) => Cow::Borrowed(text),
        Err(_) => {
            let mut text = String::with_capacity(bytes.len());
            for chunk in bytes.utf8_chunks() {
                text.push_str(chunk.valid());
                for byte in chunk.invalid() {
                    let _ = write!(text, "\\x{byte:02x}");
                }
            }
            Cow::Owned(text)
        }
    }
}

/// The line for a page with nothing on it: `what` is the end of "(no ...)", as in "commits match".
pub(super) fn nothing_past(out: &mut Out<'_>, skip: usize, what: &str) {
    out.text.line(&match skip {
        0 => format!("(no {what})"),
        skip => format!("(no {what} past the first {skip})"),
    });
}

pub(super) fn message(out: &mut Out<'_>, message: &[u8]) {
    let text = String::from_utf8_lossy(message);
    for line in text.trim_end().lines() {
        if !out.text.line(&format!("    {line}")) {
            return;
        }
    }
}

/// Whether `path` is inside the filter, or a directory the filter is inside of.
pub(super) fn in_scope(path: &str, filter: Option<&str>) -> bool {
    let Some(filter) = filter else {
        return true;
    };
    inside(path, filter) || inside(filter, path)
}

/// Whether `path` is the filter or below it.
pub(super) fn inside(path: &str, filter: &str) -> bool {
    path == filter
        || path
            .strip_prefix(filter)
            .is_some_and(|rest| rest.starts_with('/'))
}

pub(super) fn join(prefix: &str, name: &str) -> String {
    if prefix.is_empty() {
        name.to_owned()
    } else {
        format!("{prefix}/{name}")
    }
}

pub(super) fn is_binary(bytes: &[u8]) -> bool {
    bytes[..bytes.len().min(BINARY_PROBE)].contains(&0)
}

pub(super) fn entry_word(kind: EntryKind) -> &'static str {
    match kind {
        EntryKind::Tree => "tree",
        EntryKind::Commit => "commit",
        _ => "blob",
    }
}

pub(super) fn kind_word(kind: Kind) -> &'static str {
    match kind {
        Kind::Commit => "commit",
        Kind::Tree => "tree",
        Kind::Blob => "blob",
        Kind::Tag => "tag",
    }
}

/// A field shown on one line, with anything that would break the line replaced.
pub(super) fn one_line(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes)
        .chars()
        .map(|c| if c.is_control() { '\u{fffd}' } else { c })
        .collect()
}
