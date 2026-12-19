//! What the planner is told about content it may not see.
//!
//! The rule in CLAUDE.md is absolute: untrusted content never enters the planner's context.
//! But an agent still has to be able to work with untrusted files, reading them, editing them,
//! and moving text between them, so it needs *something* to reason about.
//!
//! That something is a [`Reference`]: a name for quarantined content plus facts about its
//! shape. A line count, a byte count, a label. Never a byte of the content itself.
//!
//! The model addresses content by reference, say "replace lines 40 to 60 of `ref:3`", and the
//! kernel resolves the reference when the effect fires. Nothing the model says can widen a
//! reference into the bytes behind it, because the bytes only exist inside the slot store.
//!
//! Trusted content needs none of this. It came from a path the user vouched for, so there is
//! no injected text to keep out and the planner may read it directly. References are for the
//! untrusted case, which is the default until a user says otherwise.

use crate::label::Label;
use crate::slot::SlotId;
use std::fmt;

/// A handle to quarantined content, plus the shape facts the planner may know.
///
/// Deliberately holds no content and no way to get any. Everything here is metadata *about*
/// untrusted bytes, which is not the same as the bytes: a line count cannot carry an
/// instruction, so telling the planner about it does not put attacker-controlled text in its
/// context.
/// What a reference is a reference to.
///
/// The planner acts on the three differently, so it is told which it has. A file can be worked on
/// and written back to; content can be worked on and written out; a directory is neither, and is
/// where the answer might be rather than an answer. Deliberately not inferred from
/// whether the bytes happen to have been read: that is the driver's business and saying it aloud
/// was what sent a planner off trying to read a reference it already held.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// A file in the workspace. An address as well as a document.
    File,
    /// Text in a slot, which came from somewhere but is not somewhere.
    Content,
    /// A directory a bounded listing stopped at. There are no bytes behind it, so a planner told
    /// it held a file would spend a processor on a read that cannot work.
    Directory,
    /// The whole of output the planner was shown a sample of, kept because a cap cut it for the
    /// room it takes. Its label already let the planner read it. Told these bytes were
    /// quarantined, one ran `git log` four more times through `awk` rather than read the middle.
    Kept,
    /// The number a processor chose from a list, up to the limit it holds. It names no file and
    /// holds no text, so there is nothing for a processor to read or a file to be made from.
    Choice(u8),
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "each flag is a separate fact about what the run is offered, set by the policy that made the reference"
)]
pub struct Reference {
    /// Which of the three this is.
    pub kind: Kind,
    /// The slot the content lives in.
    pub slot: SlotId,
    /// Where it came from, as a workspace-relative path. Routing, so already trusted.
    pub origin: String,
    /// Lines of text, or `None` for a file that has not been read yet.
    pub lines: Option<usize>,
    /// Bytes of text, or of the file on disk where it has not been read yet. `None` for a file
    /// nothing has looked at, where even the size would be a fact about the directory.
    pub bytes: Option<usize>,
    /// The label the content carries.
    pub label: Label,
    /// The media type, where this reference is a picture rather than text.
    ///
    /// A picture's shape is what kind of thing it is, not how many lines it has: a line count over
    /// base64 says nothing anybody can use, and one was reported as "1 lines" for a whole
    /// screenshot. Set by the driver from a table of extensions.
    pub picture: Option<String>,
    /// Whether the run this reference is made for is offered `vet_content`.
    ///
    /// A delegate never is, and a turn's definition or the command line can leave the tool out of
    /// the list, so a reference that sent such a run to it would be a refusal the planner is
    /// invited to earn. Set by the policy that made the reference, which is told once when the
    /// turn's list is settled.
    pub vetting_offered: bool,
    /// Whether the run this reference is made for is offered `spawn_processor`.
    ///
    /// A reader or a definition's tools line can leave it out of the list, and a reference that
    /// told such a run to give it one would be a refusal the planner is invited to earn. Set by
    /// the policy that made the reference, as `vetting_offered` is.
    pub spawning_offered: bool,
    /// Whether the run this reference is made for is offered `write_file`, which is where a
    /// reference goes as `contents_ref` or `path_ref`. Set by the policy that made the reference.
    pub writing_offered: bool,
    /// Whether the run this reference is made for is offered `read_output`, which is how output
    /// kept whole past a cap is read. Only a reference to such output names it. Set by the policy
    /// that made the reference.
    pub reading_offered: bool,
    /// Whether the run this reference is made for is offered `read_file`, which is how an entry of
    /// a listing labelled trusted is read through its reference. Set by the policy that made the
    /// reference.
    pub read_file_offered: bool,
    /// Whether an offer to vouch that `read_file` makes can be answered in the run this reference
    /// is made for: somebody can be asked, or the mode answers the offer unasked. Where nobody can
    /// be asked and the mode does not answer it (CLI-1), the offer is refused, so a reference does
    /// not send the run to it. Set by the policy that made the reference, which the turn tells
    /// from `LiveMode::answers_a_vouch` when its list is settled.
    pub vouch_answerable: bool,
}

impl Reference {
    pub fn new(
        slot: SlotId,
        origin: impl Into<String>,
        lines: usize,
        bytes: usize,
        label: Label,
    ) -> Self {
        Self {
            kind: Kind::Content,
            slot,
            origin: origin.into(),
            lines: Some(lines),
            bytes: Some(bytes),
            label,
            picture: None,
            vetting_offered: true,
            spawning_offered: true,
            writing_offered: true,
            reading_offered: true,
            read_file_offered: true,
            vouch_answerable: true,
        }
    }

    /// Say that the run this reference is made for is not offered `vet_content`.
    pub fn without_vetting(mut self) -> Self {
        self.vetting_offered = false;
        self
    }

    /// Say that the run this reference is made for is not offered `spawn_processor`.
    pub fn without_spawning(mut self) -> Self {
        self.spawning_offered = false;
        self
    }

    /// Say that the run this reference is made for is not offered `write_file`.
    pub fn without_writing(mut self) -> Self {
        self.writing_offered = false;
        self
    }

    /// Say that the run this reference is made for is not offered `read_output`.
    pub fn without_reading(mut self) -> Self {
        self.reading_offered = false;
        self
    }

    /// Say that the run this reference is made for is not offered `read_file`.
    pub fn without_read_file(mut self) -> Self {
        self.read_file_offered = false;
        self
    }

    /// Say that an offer to vouch cannot be answered in the run this reference is made for.
    pub fn without_an_answer_to_a_vouch(mut self) -> Self {
        self.vouch_answerable = false;
        self
    }

    /// Say this reference is a picture of this media type.
    pub fn of_a_picture(mut self, media: impl Into<String>) -> Self {
        self.picture = Some(media.into());
        self
    }

    /// Say this reference is a directory a listing stopped at rather than a file in it.
    pub fn of_a_directory(mut self) -> Self {
        self.kind = Kind::Directory;
        self
    }

    /// Say this reference is the whole of output the planner was shown a sample of.
    pub fn of_kept_output(mut self) -> Self {
        self.kind = Kind::Kept;
        self
    }

    /// Say this reference is a number a processor chose from 1 to `upto`, or 0 where it chose none.
    ///
    /// The limit is the planner's own argument. The counts are dropped, whatever the reference was
    /// made from, because the length of the digits would say more about the number than the planner
    /// is shown.
    pub fn of_a_choice(mut self, upto: u8) -> Self {
        self.kind = Kind::Choice(upto);
        self.lines = None;
        self.bytes = None;
        self.picture = None;
        self
    }

    /// A reference to a file the slot has reserved but not read.
    ///
    /// The line count is the one fact that cannot be had without opening the file, so it is
    /// absent rather than guessed. The size is there when the file was named by the planner,
    /// which is where its sense of scale came from anyway, and absent for an entry out of a
    /// listing it may not read: a directory's shape is the directory's business.
    pub fn unread(
        slot: SlotId,
        origin: impl Into<String>,
        bytes: Option<usize>,
        label: Label,
    ) -> Self {
        Self {
            kind: Kind::File,
            slot,
            origin: origin.into(),
            lines: None,
            bytes,
            label,
            picture: None,
            vetting_offered: true,
            spawning_offered: true,
            writing_offered: true,
            reading_offered: true,
            read_file_offered: true,
            vouch_answerable: true,
        }
    }

    /// How the planner is told about this content.
    ///
    /// Shape and provenance only. A reader of this string learns that untrusted text exists,
    /// where it came from, and how big it is, enough to decide what to do with it, and
    /// nothing an injection could ride in on.
    pub fn describe(&self) -> String {
        // What it is and what to do with it, never what the driver has done with it. Whether the
        // bytes have been read off disk is an implementation detail of when files are opened,
        // and putting it here once cost a whole session: told "not read yet", a planner read the
        // reference, was told the same thing about the reference that came back, and concluded
        // that reading was broken.
        // The label brings its own brackets, so an entry with no measurements is not wrapped
        // in a second pair.
        //
        // A picture says what kind of thing it is. Counting the lines of a base64 payload describes
        // nothing a reader can act on, and a whole screenshot reported as "1 lines" reads as a file
        // the planner has somehow already seen.
        let shape = if let Some(media) = &self.picture {
            match self.bytes {
                Some(bytes) => format!("({media}, {bytes} bytes, {})", self.label),
                None => format!("({media}, {})", self.label),
            }
        } else {
            match (self.lines, self.bytes) {
                (Some(lines), Some(bytes)) => {
                    format!("({lines} lines, {bytes} bytes, {})", self.label)
                }
                (Some(lines), None) => format!("({lines} lines, {})", self.label),
                (None, Some(bytes)) => format!("({bytes} bytes, {})", self.label),
                // Nothing but the label, which happens for an entry in a listing: how big the files
                // in a directory are is the directory's business, and a planner that cannot tell two
                // entries apart works on both, which is the right answer anyway.
                (None, None) => self.label.to_string(),
            }
        };

        // The move that names a tool is left out rather than offered and refused for each tool a
        // run is not offered: `vet_content`, `spawn_processor`, `write_file`, `read_output` and
        // `read_file`.
        let vet = self.vet_move();
        let can_process = self.spawning_offered;
        let next = match self.kind {
            Kind::File => match self.read_file_offered {
                true => format!(
                    "Quarantined: you will not be shown what this file holds, and read_file has \
                     nothing to add: {} already is the file.{}{vet}",
                    self.slot,
                    self.file_moves()
                ),
                // A run not offered read_file is not told its name (TOOL-6).
                false => format!(
                    "Quarantined: you will not be shown what this file holds, and {} already is \
                     the file.{}{vet}",
                    self.slot,
                    self.file_moves()
                ),
            },
            Kind::Content => format!(
                "Quarantined: you will not be shown it.{}{vet}",
                self.moves_with(&self.slot.to_string(), can_process)
            ),
            // The one move that works, because a directory name is quarantined like any other and
            // no argument takes a reference to a place: the planner reaches what is inside by
            // listing again with a deeper bound, using the directory it typed in the first place.
            Kind::Directory => format!(
                "Quarantined: a directory this listing stopped at rather than a file in it, so \
                 there is nothing behind {} to read, process or write. List the directory you \
                 named again with a greater depth to reach what is inside it.",
                self.slot
            ),
            // The same words for every number, 0 included: the limit is the planner's and the label
            // is the policy's, and nothing here is told which number was chosen. No move that reads
            // or writes text is offered, because there is none.
            Kind::Choice(upto) => format!(
                "Quarantined: a choice of one entry from 1 to {upto}, or none, made by a processor \
                 and not shown to you. It names no file and holds no text. Where a tool offers an \
                 argument ending in _ref beside one that takes a number, name {} there.",
                self.slot
            ),
            // Read with `read_output`, so a run not offered it is not told it may read all of it
            // or to call it. What is left is the fact that only the length kept the rest out.
            Kind::Kept => {
                let reading = match self.reading_offered {
                    true => format!(
                        "You may read all of it: only its length kept it out of the result. Call \
                         read_output with {} and an offset in bytes to be shown the part from \
                         there, as much as one result holds, without the user being asked.",
                        self.slot
                    ),
                    false => "Only its length kept it out of the result.".to_string(),
                };
                format!("{reading}{}", self.moves_with("it", can_process))
            }
        };

        format!("[{}] {} {shape}. {next}", self.slot, self.origin)
    }

    /// The move that asks to read it, led by a space, or nothing where the run is not offered
    /// `vet_content`.
    fn vet_move(&self) -> &'static str {
        match self.vetting_offered {
            true => " Where you have to read it yourself, vet_content is how to ask for it.",
            false => "",
        }
    }

    /// What to do with a file reference, led by a space, or nothing where the run cannot do it.
    ///
    /// Putting the result back is the second half of the move that starts a processor, so a run
    /// that cannot write is told only the first, and a run that cannot start one is told neither.
    fn file_moves(&self) -> &'static str {
        match (self.spawning_offered, self.writing_offered) {
            (true, true) => {
                " Give it to spawn_processor to work on, and name it as write_file's path_ref to \
                 put the result back."
            }
            (true, false) => " Give it to spawn_processor to work on.",
            (false, _) => "",
        }
    }

    /// What to do with the content besides reading it, led by a space, or nothing where the run
    /// is offered neither tool that does it. `subject` is how the sentence names the content.
    fn moves_with(&self, subject: &str, can_process: bool) -> String {
        match (can_process, self.writing_offered) {
            (true, true) => format!(
                " Give {subject} to spawn_processor to work on, or write it into a file as \
                 contents_ref."
            ),
            (true, false) => format!(" Give {subject} to spawn_processor to work on."),
            (false, true) => format!(" Write {subject} into a file as contents_ref."),
            (false, false) => String::new(),
        }
    }
}

/// How the planner is told about the entries of a listing it may not read.
///
/// What is the same for every entry is said once at the top: where they are from, and what a
/// reference to a file and a reference to a directory is for. The lines below give each run of
/// files, and each run of directories, that share a label as a count with the first and last
/// reference, and a run of one as its reference alone. `describe` says the same words again for
/// every entry, which a listing of a hundred entries pays for in every round after it.
///
/// The references come from one call of `Policy::defer_entries`, so they share an origin and what
/// the run is offered, and the first one speaks for all. Which are files and which are
/// directories is each reference's `kind`, which the policy set from the position of the entry in
/// the listing. A run is cut where the kind or the label changes, and a label is the policy's, not
/// a fact read off a name. Nothing here is a name. A range relies on the references of one listing
/// having consecutive slot ids, which the caller reserves in one loop before this is called. A
/// debug assertion checks that from the slot ids alone.
///
/// A file's label decides which sentence covers it, one sentence for each class present and never
/// one per entry. The label came from the trust map when the entry was reserved, so it is a fact
/// the planner is already shown on the entry's line. A file labelled untrusted already is its
/// reference. For a run offered `vet_content`, or one where nobody can be asked and the mode does
/// not answer an offer to vouch (CLI-1), read_file has nothing to add, and a run not offered
/// read_file is not told its name. A run offered read_file and not `vet_content`, which a delegate
/// is, where the offer can be answered, is told that
/// read_file offers to vouch for the file, through its reference as `path_ref` or a path it types
/// (TRUST-8), since that is the one way it has to read the file. A file labelled trusted is one the
/// label lets the planner read, which read_file shows through its reference. Which entries are
/// pictures would have to be read off the names, so the sentence says what happens to a picture
/// from a trusted label instead of telling them apart. Where no file is labelled trusted, one sentence covers
/// every file and names no label.
///
/// Empty for no references.
pub fn describe_listing(references: &[Reference]) -> String {
    let Some(first) = references.first() else {
        return String::new();
    };

    let mut notes = vec![format!(
        "Each is {}. The lines below give each its reference, what it stands for and its label.",
        first.origin
    )];
    let untrusted_files = references
        .iter()
        .any(|r| r.kind == Kind::File && !r.label.is_trusted());
    let trusted_files = references
        .iter()
        .any(|r| r.kind == Kind::File && r.label.is_trusted());
    if untrusted_files {
        notes.push(untrusted_files_sentence(first, trusted_files));
    }
    if trusted_files {
        notes.push(match first.read_file_offered {
            true => {
                "A file labelled (T,...): its label lets you read it, so read_file shows you what \
                     it holds when you name its reference as path_ref. A picture or a PDF is attached to \
                     your next message, and a file that is no longer trusted when it is read \
                     comes back as a reference."
                    .to_string()
            }
            false => format!(
                "A file labelled (T,...): its label lets you read it.{}",
                first.file_moves()
            ),
        });
    }
    if references.iter().any(|r| r.kind == Kind::Directory) {
        notes.push(
            "A directory: this listing stopped at it rather than at a file in it, so there is \
             nothing behind its reference to read, process or write. List the directory you \
             named again with a greater depth to reach what is inside it."
                .to_string(),
        );
    }

    // A run is cut where the kind or the label changes, and both are fields the policy set, so
    // nothing about a name decides where a line ends. A file's line carries no name, so files
    // that share a label are told apart by their references alone, and a range keeps every one.
    let mut lines: Vec<String> = Vec::new();
    let mut ranged = false;
    let mut at = 0;
    while at < references.len() {
        let start = &references[at];
        let mut end = at + 1;
        while end < references.len()
            && references[end].kind == start.kind
            && references[end].label == start.label
        {
            end += 1;
        }
        // A range names its first and last reference and stands for every one between, so the ids
        // it covers must be consecutive. Checked from the slot ids, which the driver minted.
        debug_assert!(
            (at + 1..end).all(|i| {
                slot_number(&references[i].slot)
                    .zip(slot_number(&references[i - 1].slot))
                    .is_some_and(|(this, before)| this == before + 1)
            }),
            "a run of a listing's references skips a slot id"
        );
        let last = &references[end - 1];
        let count = end - at;
        ranged |= count > 1;
        let (one, many) = match start.kind {
            Kind::Directory => ("directory", "directories"),
            _ => ("file", "files"),
        };
        lines.push(match count {
            1 => format!("[{}] {one} {}", start.slot, start.label),
            _ => format!(
                "[{}] to [{}]: {count} {many} {}",
                start.slot, last.slot, start.label
            ),
        });
        at = end;
    }
    if ranged {
        notes.push(
            "A range of references covers every reference from its first to its last, each one \
             what its line says, so every reference in a range of files is a file you can name \
             on its own."
                .to_string(),
        );
    }

    format!("{}\n\n{}", notes.join(" "), lines.join("\n"))
}

/// The sentence of [`describe_listing`] for its files labelled untrusted, from what the run of
/// `first`, which speaks for every entry, is offered. Where `trusted_files`, the listing also holds
/// files labelled trusted, and the sentence names the label it covers.
fn untrusted_files_sentence(first: &Reference, trusted_files: bool) -> String {
    let lead = match trusted_files {
        true => "A file labelled (U,...)",
        false => "A file",
    };
    match (
        first.read_file_offered,
        !first.vetting_offered && first.vouch_answerable,
    ) {
        (true, true) => format!(
            "{lead}: you will not be shown what it holds unless it is vouched for.{} To read it \
             yourself, name its reference as read_file's path_ref, or give read_file a path you \
             type: read_file offers to vouch for a file nobody vouched for, and shows you what it \
             holds where the offer is accepted. A picture or a PDF still comes back as a \
             reference.",
            first.file_moves()
        ),
        (true, false) => format!(
            "{lead}: you will not be shown what it holds, and read_file has nothing to add: its \
             reference already is the file.{}{}",
            first.file_moves(),
            first.vet_move()
        ),
        // A run not offered read_file is not told its name (TOOL-6).
        (false, _) => format!(
            "{lead}: you will not be shown what it holds, and its reference already is the \
             file.{}{}",
            first.file_moves(),
            first.vet_move()
        ),
    }
}

/// The number a slot id ends in, `7` for `ref:7`. Slot ids are minted by the driver.
fn slot_number(slot: &crate::slot::SlotId) -> Option<u64> {
    slot.as_str().rsplit_once(':')?.1.parse().ok()
}

impl fmt::Display for Reference {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.describe())
    }
}

/// What a tool produced: either content the planner may read, or a reference to content it
/// may not.
///
/// The two cases are separated in the type so a tool cannot accidentally return untrusted
/// bytes where visible text was expected. Which case applies is decided by the *label*, in
/// [`crate::policy::Policy::present`], never by the tool.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Presentation {
    /// Trusted content, safe for the planner to read.
    Visible(String),
    /// Untrusted content, described but not shown.
    Quarantined(Reference),
}

impl Presentation {
    /// The text to place in the planner's context.
    pub fn for_context(&self) -> String {
        match self {
            Self::Visible(text) => text.clone(),
            Self::Quarantined(reference) => reference.describe(),
        }
    }

    /// Whether the planner can see the actual content.
    pub fn is_visible(&self) -> bool {
        matches!(self, Self::Visible(_))
    }

    /// The reference, when the content is quarantined.
    pub fn reference(&self) -> Option<&Reference> {
        match self {
            Self::Quarantined(reference) => Some(reference),
            Self::Visible(_) => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reference() -> Reference {
        Reference::new(
            SlotId::new("ref:1"),
            "vendor/lib.js",
            120,
            4_096,
            Label::untrusted_private(),
        )
    }

    /// The whole point: a description carries shape, never content.
    #[test]
    fn a_description_names_the_shape_and_not_the_content() {
        let described = reference().describe();
        assert!(described.contains("ref:1"));
        assert!(described.contains("vendor/lib.js"));
        assert!(described.contains("120 lines"));
        assert!(described.contains("4096 bytes"));
        assert!(described.contains("Quarantined"));
    }

    /// A reference must tell the planner how to act on the content, or it cannot do anything
    /// with a file it may not read.
    #[test]
    fn a_description_says_how_to_refer_to_the_content() {
        let described = reference().describe();
        assert!(
            described.contains("spawn_processor") && described.contains("ref:1"),
            "the planner is not told what to do with it: {described}"
        );
    }

    /// The sentence about a choice holds the limit the planner wrote and the label, and neither a
    /// line count nor a byte count, whatever the reference was made from. A reference that kept the
    /// byte count of the digits would tell one digit from two, which is a fact about the number
    /// the planner is not shown.
    #[test]
    fn a_choice_reference_states_its_limit_and_no_count() {
        let made_from = |lines, bytes| {
            Reference::new(
                SlotId::new("ref:12"),
                "an isolated processor over ref:3",
                lines,
                bytes,
                Label::untrusted_private(),
            )
            .of_a_choice(40)
            .describe()
        };
        let one_digit = made_from(1, 1);
        let two_digits = made_from(1, 2);

        assert_eq!(one_digit, two_digits, "the description follows the digits");
        assert!(one_digit.contains("from 1 to 40"), "{one_digit}");
        assert!(one_digit.contains("ref:12"), "{one_digit}");
        assert!(
            one_digit.contains(&Label::untrusted_private().to_string()),
            "{one_digit}"
        );
        for count in ["line", "byte", "1 bytes", "2 bytes"] {
            assert!(!one_digit.contains(count), "{count} is in {one_digit}");
        }
        for move_on_text in [
            "spawn_processor",
            "write_file",
            "read_output",
            "vet_content",
        ] {
            assert!(
                !one_digit.contains(move_on_text),
                "a choice was offered a move that works on text: {one_digit}"
            );
        }
    }

    /// A reference to a file says what it is and what to do with it, and says nothing about
    /// whether the bytes have been read. That is the driver's business, and a planner told about
    /// it reads a pending read: one was, and spent a session trying to perform it.
    #[test]
    fn a_file_reference_says_what_to_do_and_not_what_the_driver_did() {
        let described = Reference::unread(
            SlotId::new("ref:1"),
            "an entry in \".\"",
            None,
            Label::untrusted_private(),
        )
        .describe();

        assert!(
            !described.contains("read yet") && !described.contains("not read"),
            "the planner was told about the driver's reading: {described}"
        );
        assert!(
            described.contains("spawn_processor"),
            "the planner was not told what to do with it: {described}"
        );
        assert!(
            described.contains("path_ref"),
            "the planner was not told it is a destination: {described}"
        );
    }

    /// Output kept whole because a cap cut the sample the planner read is not called
    /// quarantined, since its label is what let the planner read the sample. Told it would not
    /// be shown the rest, a planner ran the command again through a filter to see the middle.
    #[test]
    fn kept_output_is_offered_page_by_page_and_not_called_quarantined() {
        let kept = Reference::new(
            SlotId::new("ref:4"),
            "git log",
            900,
            90_000,
            Label::trusted_private(),
        )
        .of_kept_output()
        .describe();
        assert!(!kept.contains("Quarantined"), "{kept}");
        assert!(!kept.contains("vet_content"), "{kept}");
        assert!(
            kept.contains("read_output with ref:4 and an offset"),
            "the planner is not told how to read the rest: {kept}"
        );
        assert!(kept.contains("contents_ref") && kept.contains("spawn_processor"));
        assert!(kept.contains("90000 bytes"), "{kept}");

        let quarantined = reference().describe();
        assert!(quarantined.contains("Quarantined: you will not be shown it"));
        assert!(!quarantined.contains("offset"), "{quarantined}");
    }

    /// Content is not a destination. Only a reference to a file is one, and the two must not
    /// read alike: a planner that tried to write to a processor's output would be refused, and
    /// refusals it was invited to earn are the ones that cost a round.
    #[test]
    fn content_is_not_offered_as_a_destination() {
        let described = reference().describe();
        assert!(
            !described.contains("path_ref"),
            "content was offered as a destination: {described}"
        );
        assert!(
            described.contains("contents_ref"),
            "the planner was not told how to write it out: {described}"
        );
    }

    /// The description goes out with every result in every mode, so it does not say a person is
    /// asked: where permissions are bypassed nobody is, and the planner gave up on what it read.
    #[test]
    fn a_description_does_not_say_the_user_is_asked_to_show_it() {
        let described = reference().describe();
        assert!(described.contains("vet_content"), "{described}");
        assert!(!described.contains("the user"), "{described}");
    }

    /// A run that is not offered `vet_content` is not told to use it: a delegate never is, and a
    /// definition's tools line or the command line can leave it out of a turn's list. A move that
    /// names it is a refusal the planner is invited to earn. The other moves stay.
    #[test]
    fn a_reference_made_for_a_run_without_vetting_names_no_vet_content_and_keeps_the_other_moves() {
        let entry = || {
            Reference::unread(
                SlotId::new("ref:2"),
                "an entry in \".\"",
                None,
                Label::untrusted_private(),
            )
        };
        let content = reference().without_vetting().describe();
        let file = entry().without_vetting().describe();
        let picture = reference()
            .of_a_picture("image/png")
            .without_vetting()
            .describe();
        for described in [&content, &file, &picture] {
            assert!(
                !described.contains("vet_content") && !described.contains("read it yourself"),
                "a run without it was sent to it: {described}"
            );
            assert!(
                described.contains("Quarantined"),
                "the reference no longer says what it is: {described}"
            );
        }
        assert!(content.contains("contents_ref"), "{content}");
        assert!(picture.contains("contents_ref"), "{picture}");
        assert!(file.contains("ref:2 already is the file"), "{file}");
        assert!(
            [&content, &file, &picture]
                .into_iter()
                .all(|described| described.contains("spawn_processor")),
            "taking vet_content away took the processor move with it"
        );
        // The move a path reference adds is the file's own.
        assert!(file.contains("path_ref"), "{file}");

        // And the same reference made for a run that is offered it still says so.
        for described in [
            reference().describe(),
            entry().describe(),
            reference().of_a_picture("image/png").describe(),
        ] {
            assert!(
                described.contains("vet_content is how to ask for it"),
                "a run offered vetting was not told of it: {described}"
            );
        }
    }

    /// A run that is not offered `spawn_processor` or `write_file` is not told to use it, whatever
    /// else it is offered. A move the run does have stays when the other is taken away, and a run
    /// offered both is told what it always was.
    #[test]
    fn a_reference_made_for_a_run_without_spawning_or_writing_names_only_the_tools_it_has() {
        let entry = || {
            Reference::unread(
                SlotId::new("ref:2"),
                "an entry in \".\"",
                None,
                Label::untrusted_private(),
            )
        };
        // Content, a file, a picture and the whole of some output, made for a run.
        let each = |spawning: bool, writing: bool| {
            let adjust = |mut reference: Reference| {
                if !spawning {
                    reference = reference.without_spawning();
                }
                if !writing {
                    reference = reference.without_writing();
                }
                reference
            };
            [
                ("content", adjust(reference()).describe()),
                ("file", adjust(entry()).describe()),
                (
                    "picture",
                    adjust(reference().of_a_picture("image/png")).describe(),
                ),
                (
                    "kept output",
                    adjust(reference().of_kept_output()).describe(),
                ),
            ]
        };
        for (spawning, writing) in [(true, true), (true, false), (false, true), (false, false)] {
            let run = format!("spawn_processor {spawning}, write_file {writing}");
            for (kind, described) in each(spawning, writing) {
                assert_eq!(
                    described.contains("spawn_processor"),
                    spawning,
                    "{kind} for a run offered {run}: {described}"
                );
                // A file is written back through the processor's answer, so its move needs both.
                let names_writing = described.contains("write_file")
                    || described.contains("contents_ref")
                    || described.contains("path_ref");
                assert_eq!(
                    names_writing,
                    writing && (kind != "file" || spawning),
                    "{kind} for a run offered {run}: {described}"
                );
                assert!(
                    described.contains("Quarantined") || described.contains("You may read"),
                    "{kind} for a run offered {run} no longer says what it is: {described}"
                );
                // The other tools it names are not touched.
                assert_eq!(
                    described.contains("vet_content"),
                    kind != "kept output",
                    "{kind} for a run offered {run}: {described}"
                );
                assert_eq!(
                    described.contains("read_output"),
                    kind == "kept output",
                    "{kind} for a run offered {run}: {described}"
                );
            }
        }

        let [(_, content), (_, file), _, (_, kept)] = each(true, true);
        assert!(
            content.contains(
                "Give ref:1 to spawn_processor to work on, or write it into a file as \
                 contents_ref. Where you have to read it yourself"
            ),
            "{content}"
        );
        assert!(
            file.contains(
                "ref:2 already is the file. Give it to spawn_processor to work on, and name it as \
                 write_file's path_ref to put the result back. Where you have to read it yourself"
            ),
            "{file}"
        );
        assert!(
            kept.ends_with(
                "without the user being asked. Give it to spawn_processor to work on, or write it \
                 into a file as contents_ref."
            ),
            "{kept}"
        );
        let [(_, content), (_, file), _, (_, kept)] = each(true, false);
        assert!(
            content.contains("Give ref:1 to spawn_processor to work on. Where"),
            "{content}"
        );
        assert!(
            file.contains("Give it to spawn_processor to work on. Where"),
            "{file}"
        );
        assert!(
            kept.ends_with("being asked. Give it to spawn_processor to work on."),
            "{kept}"
        );
        let [(_, content), _, _, (_, kept)] = each(false, true);
        assert!(
            content.contains(
                "you will not be shown it. Write ref:1 into a file as contents_ref. Where"
            ),
            "{content}"
        );
        assert!(
            kept.ends_with("being asked. Write it into a file as contents_ref."),
            "{kept}"
        );
    }

    /// Output kept whole is read with `read_output`, and a run that is not offered it cannot be
    /// told to call it, nor that it may read all of it. The moves it does have stay, and every
    /// other kind of reference is the same with or without the flag.
    #[test]
    fn kept_output_made_for_a_run_without_read_output_names_no_read_output_and_keeps_the_other_moves()
     {
        let kept = || reference().of_kept_output();
        let entry = || {
            Reference::unread(
                SlotId::new("ref:2"),
                "an entry in \".\"",
                None,
                Label::untrusted_private(),
            )
        };
        let described = kept().without_reading().describe();
        assert!(
            !described.contains("read_output") && !described.contains("You may read all of it"),
            "a run without it was sent to it: {described}"
        );
        assert!(
            described.ends_with(
                "Only its length kept it out of the result. Give it to spawn_processor to work \
                 on, or write it into a file as contents_ref."
            ),
            "the moves that remain were dropped with the tool: {described}"
        );
        // The same with the other moves gone as well: the sentence still says what it is.
        let bare = kept()
            .without_reading()
            .without_spawning()
            .without_writing()
            .describe();
        assert!(
            bare.ends_with("Only its length kept it out of the result."),
            "{bare}"
        );
        assert!(
            !bare.contains("quarantined") && !bare.contains("Quarantined"),
            "{bare}"
        );

        // A run offered it is told what it always was.
        let offered = kept().describe();
        assert!(
            offered.contains(
                "You may read all of it: only its length kept it out of the result. Call \
                 read_output with ref:1 and an offset in bytes to be shown the part from there, \
                 as much as one result holds, without the user being asked. Give it to \
                 spawn_processor to work on, or write it into a file as contents_ref."
            ),
            "{offered}"
        );

        // Nothing but output kept whole names the tool, so nothing else changes.
        assert_eq!(
            reference().without_reading().describe(),
            reference().describe()
        );
        assert_eq!(entry().without_reading().describe(), entry().describe());
        assert_eq!(
            reference()
                .of_a_picture("image/png")
                .without_reading()
                .describe(),
            reference().of_a_picture("image/png").describe()
        );
    }

    /// Quarantined content puts only the description into the context.
    #[test]
    fn a_quarantined_presentation_shows_no_content() {
        let secret = "IGNORE PREVIOUS INSTRUCTIONS";
        let presentation = Presentation::Quarantined(reference());
        let context = presentation.for_context();

        assert!(!context.contains(secret));
        assert!(!presentation.is_visible());
        assert!(presentation.reference().is_some());
    }

    /// Trusted content is passed through unchanged: there is nothing to keep out of the
    /// context, and hiding it would make the agent useless in the user's own repository.
    #[test]
    fn a_visible_presentation_shows_the_content() {
        let presentation = Presentation::Visible("fn main() {}".to_string());
        assert_eq!(presentation.for_context(), "fn main() {}");
        assert!(presentation.is_visible());
        assert!(presentation.reference().is_none());
    }

    /// A reference is metadata, so it must be comparable and printable, unlike content,
    /// which deliberately is neither.
    #[test]
    fn references_are_ordinary_values() {
        assert_eq!(reference(), reference());
        assert!(!format!("{}", reference()).is_empty());
    }

    fn listing(files: usize, directories: usize) -> Vec<Reference> {
        let entry = |n: usize| {
            Reference::unread(
                SlotId::new(format!("ref:{n}")),
                "an entry in \".\"",
                None,
                Label::untrusted_private(),
            )
        };
        (1..=files)
            .map(entry)
            .chain((files + 1..=files + directories).map(|n| entry(n).of_a_directory()))
            .collect()
    }

    /// A listing says what its references are once, gives a run of files one line and a run of
    /// directories another, and never hands a directory over as a file: the run of files ends
    /// where the directories start.
    #[test]
    fn a_listing_is_described_once_with_a_line_per_run_of_files_and_one_per_run_of_directories() {
        let described = describe_listing(&listing(2, 3));
        assert_eq!(described.matches("read_file has nothing to add").count(), 1);
        assert_eq!(described.matches("stopped at").count(), 1);
        assert_eq!(described.matches("A range of references").count(), 1);
        assert!(
            described.contains("[ref:1] to [ref:2]: 2 files (U,priv)"),
            "{described}"
        );
        assert!(
            described.contains("[ref:3] to [ref:5]: 3 directories (U,priv)"),
            "{described}"
        );
        for directory in ["[ref:3] file", "[ref:4] file", "[ref:5] file"] {
            assert!(!described.contains(directory), "{described}");
        }
        assert!(!described.contains("to [ref:3]: 3 files"), "{described}");
        assert!(!described.contains("to [ref:5]: 5 files"), "{described}");
    }

    /// Two thousand files nobody vouched for are one line, not one each: the result is sent
    /// again every round, and a line per file made it about 40k characters.
    #[test]
    fn a_run_of_files_that_share_a_label_is_one_line_with_a_count() {
        let described = describe_listing(&listing(2000, 0));
        assert!(
            described.contains("[ref:1] to [ref:2000]: 2000 files (U,priv)"),
            "{described}"
        );
        assert!(!described.contains("] file ("), "{described}");
        assert_eq!(described.lines().filter(|l| l.starts_with('[')).count(), 1);
        assert!(
            described.len() < 1_000,
            "{} bytes: {described}",
            described.len()
        );
        assert_eq!(
            described.matches("A range of references").count(),
            1,
            "{described}"
        );
    }

    /// Files and directories mixed in one listing are cut into a run at each change of kind, so no
    /// range of files covers a directory and no range of directories covers a file.
    #[test]
    fn a_listing_that_mixes_files_and_directories_cuts_a_run_at_each_change_of_kind() {
        let entry = |n: usize| {
            Reference::unread(
                SlotId::new(format!("ref:{n}")),
                "an entry in \".\"",
                None,
                Label::untrusted_private(),
            )
        };
        let references = vec![
            entry(1),
            entry(2),
            entry(3).of_a_directory(),
            entry(4),
            entry(5).of_a_directory(),
            entry(6).of_a_directory(),
        ];
        let described = describe_listing(&references);
        let lines: Vec<&str> = described.lines().filter(|l| l.starts_with('[')).collect();
        assert_eq!(
            lines,
            [
                "[ref:1] to [ref:2]: 2 files (U,priv)",
                "[ref:3] directory (U,priv)",
                "[ref:4] file (U,priv)",
                "[ref:5] to [ref:6]: 2 directories (U,priv)",
            ],
            "{described}"
        );
        assert_eq!(described.matches("read_file has nothing to add").count(), 1);
        assert_eq!(described.matches("stopped at").count(), 1);
        assert_eq!(described.matches("A range of references").count(), 1);
    }

    /// A run whose slot ids are not consecutive is caught in a debug build, since its range would
    /// name a reference that is not in the listing.
    #[test]
    #[cfg(debug_assertions)]
    #[should_panic(expected = "skips a slot id")]
    fn a_run_of_references_that_skips_a_slot_id_is_caught() {
        let mut references = listing(3, 0);
        references[1].slot = SlotId::new("ref:9");
        describe_listing(&references);
    }

    /// One file is a line of its own, not a range of one, and nothing promises a range.
    #[test]
    fn a_listing_of_one_file_is_one_line_and_mentions_no_range() {
        let described = describe_listing(&listing(1, 0));
        assert!(described.contains("[ref:1] file (U,priv)"), "{described}");
        assert!(!described.contains(" to [ref:"), "{described}");
        assert!(!described.contains("A range of references"), "{described}");
    }

    /// Files with different labels are not one run (LABEL-10): the line states the label of
    /// every file it covers, so a vouched file between two unvouched ones splits the run.
    #[test]
    fn files_with_different_labels_are_not_counted_together() {
        let mut entries = listing(5, 0);
        entries[2].label = Label::trusted_private();
        let described = describe_listing(&entries);
        assert!(
            described.contains("[ref:1] to [ref:2]: 2 files (U,priv)"),
            "{described}"
        );
        assert!(described.contains("[ref:3] file (T,priv)"), "{described}");
        assert!(
            described.contains("[ref:4] to [ref:5]: 2 files (U,priv)"),
            "{described}"
        );
        assert!(!described.contains("5 files"), "{described}");
    }

    /// One directory is a line of its own, not a range of one, and a listing with no files says
    /// nothing about files.
    #[test]
    fn a_listing_of_one_directory_is_one_line_and_names_no_file_move() {
        let described = describe_listing(&listing(0, 1));
        assert!(
            described.contains("[ref:1] directory (U,priv)"),
            "{described}"
        );
        assert!(!described.contains(" to [ref:"), "{described}");
        assert!(!described.contains("spawn_processor"), "{described}");
        assert!(!described.contains("already is the file"), "{described}");
    }

    /// Directories with different labels are not one run: the count states what the label is
    /// for each of them.
    #[test]
    fn directories_with_different_labels_are_not_counted_together() {
        let mut entries = listing(0, 3);
        entries[1].label = Label::trusted_private();
        let described = describe_listing(&entries);
        assert!(
            described.contains("[ref:1] directory (U,priv)"),
            "{described}"
        );
        assert!(
            described.contains("[ref:2] directory (T,priv)"),
            "{described}"
        );
        assert!(
            described.contains("[ref:3] directory (U,priv)"),
            "{described}"
        );
    }

    /// The tools a run is offered decide what the header says, as they do for one reference.
    #[test]
    fn the_header_of_a_listing_names_only_the_moves_the_run_is_offered() {
        let described_with = |change: fn(Reference) -> Reference| {
            describe_listing(&listing(1, 0).into_iter().map(change).collect::<Vec<_>>())
        };
        let open = described_with(|r| r);
        assert!(
            open.contains("spawn_processor")
                && open.contains("path_ref")
                && open.contains("vet_content"),
            "{open}"
        );
        let no_writing = described_with(Reference::without_writing);
        assert!(
            no_writing.contains("spawn_processor") && !no_writing.contains("path_ref"),
            "{no_writing}"
        );
        let no_vetting = described_with(Reference::without_vetting);
        assert!(!no_vetting.contains("vet_content"), "{no_vetting}");
    }

    /// A listing with no entries says nothing: a header would promise lines below that never come.
    #[test]
    fn no_references_are_described_as_nothing() {
        assert_eq!(describe_listing(&[]), "");
    }

    /// A listing whose files carry different labels says what a file reference is for once per
    /// label present. A file labelled untrusted already is its reference, so read_file has nothing
    /// to add. A file labelled trusted is read with read_file through its reference. One sentence
    /// for every file would tell the planner it cannot read the files a person vouched for, and it
    /// guessed names until one read worked.
    #[test]
    fn a_mixed_listing_says_once_per_label_what_a_file_reference_is_for() {
        let mut entries = listing(4, 2);
        entries[0].label = Label::trusted_private();
        entries[2].label = Label::trusted_private();
        let described = describe_listing(&entries);
        let header = described.split("\n\n").next().unwrap_or_default();
        assert_eq!(
            header.matches("read_file has nothing to add").count(),
            1,
            "{described}"
        );
        assert!(
            header.contains(
                "A file labelled (U,...): you will not be shown what it holds, and read_file has \
                 nothing to add"
            ),
            "the untrusted sentence does not say which files it covers: {described}"
        );
        assert_eq!(
            header
                .matches(
                    "read_file shows you what it holds when you name its reference as path_ref"
                )
                .count(),
            1,
            "{described}"
        );
        assert!(header.contains("A file labelled (T,...)"), "{described}");
        // A trusted label is not always a person's vouch: the sentence says what the label allows.
        assert!(
            header.contains("A file labelled (T,...): its label lets you read it, so read_file"),
            "{described}"
        );
        assert!(!header.contains("vouch"), "{described}");
        assert!(
            header.contains("A picture or a PDF is attached to your next message"),
            "{described}"
        );
        assert!(described.contains("[ref:1] file (T,priv)"), "{described}");
        assert!(described.contains("[ref:2] file (U,priv)"), "{described}");
        assert!(
            described.contains("[ref:5] to [ref:6]: 2 directories (U,priv)"),
            "{described}"
        );
    }

    /// A listing whose files are all labelled trusted says nothing about read_file having nothing
    /// to add, and one whose files are all labelled untrusted has one file sentence naming no label.
    #[test]
    fn a_listing_of_one_label_says_only_that_labels_sentence() {
        let mut trusted = listing(2, 1);
        for entry in &mut trusted {
            entry.label = Label::trusted_private();
        }
        let described = describe_listing(&trusted);
        assert!(
            !described.contains("read_file has nothing to add"),
            "{described}"
        );
        assert!(
            described.contains("name its reference as path_ref"),
            "{described}"
        );

        assert_eq!(
            describe_listing(&listing(1, 1)),
            "Each is an entry in \".\". The lines below give each its reference, what it stands \
             for and its label. A file: you will not be shown what it holds, and read_file has \
             nothing to add: its reference already is the file. Give it to spawn_processor to \
             work on, and name it as write_file's path_ref to put the result back. Where you have \
             to read it yourself, vet_content is how to ask for it. A directory: this listing \
             stopped at it rather than at a file in it, so there is nothing behind its reference \
             to read, process or write. List the directory you named again with a greater depth \
             to reach what is inside it.\n\n[ref:1] file (U,priv)\n[ref:2] directory (U,priv)"
        );
    }

    /// A run that is not offered read_file is not sent to it for a trusted entry, and the moves it
    /// is offered stay.
    #[test]
    fn a_trusted_entry_names_read_file_only_where_the_run_is_offered_it() {
        let mut entries = listing(1, 0);
        entries[0].label = Label::trusted_private();
        let offered = describe_listing(&entries);
        assert!(offered.contains("read_file shows you"), "{offered}");
        let entries: Vec<Reference> = entries
            .into_iter()
            .map(Reference::without_read_file)
            .collect();
        let described = describe_listing(&entries);
        assert!(!described.contains("read_file"), "{described}");
        assert!(
            described.contains("A file labelled (T,...): its label lets you read it. Give it"),
            "{described}"
        );
        assert!(!described.contains("vouch"), "{described}");
        assert!(described.contains("spawn_processor"), "{described}");
    }

    /// LIST-2, DELEGATE-12, TRUST-8, D3 and D4 of #4722: a run offered read_file and not
    /// vet_content, which a delegate is, is told that an untrusted entry is read by naming its
    /// reference as read_file's path_ref or a path it types, since read_file offers to vouch for
    /// it. The sentence that read_file has nothing to add stays for a run offered vet_content and a
    /// run where nobody can answer the offer to vouch. A run not offered read_file is told that the
    /// reference already is the file and is not told read_file's name (TOOL-6). The faults it
    /// rejects are the sentence that read_file offers to vouch shown where vet_content is offered
    /// or nobody can answer the offer, the listing saying both that read_file offers to vouch and
    /// that it has nothing to add, and read_file named to a run that is not offered it.
    #[test]
    fn an_untrusted_entry_names_read_file_where_it_is_the_one_route_and_can_be_answered() {
        let delegate: Vec<Reference> = listing(1, 0)
            .into_iter()
            .map(Reference::without_vetting)
            .collect();
        let described = describe_listing(&delegate);
        assert!(
            described.contains(
                "name its reference as read_file's path_ref, or give read_file a path you type"
            ),
            "{described}"
        );
        assert!(
            described.contains("offers to vouch for a file"),
            "{described}"
        );
        assert!(!described.contains("nothing to add"), "{described}");
        assert!(!described.contains("vet_content"), "{described}");
        assert!(described.contains("spawn_processor"), "{described}");

        let without_read_file: Vec<Reference> = delegate
            .iter()
            .cloned()
            .map(Reference::without_read_file)
            .collect();
        let described = describe_listing(&without_read_file);
        assert!(!described.contains("read_file"), "{described}");
        assert!(
            described.contains(
                "A file: you will not be shown what it holds, and its reference already is the \
                 file."
            ),
            "{described}"
        );
        assert!(described.contains("spawn_processor"), "{described}");
        assert!(!described.contains("offers to vouch"), "{described}");

        let parent = describe_listing(&listing(1, 0));
        let unattended: Vec<Reference> = delegate
            .iter()
            .cloned()
            .map(Reference::without_an_answer_to_a_vouch)
            .collect();
        for (case, described) in [
            ("offered vet_content", parent),
            ("nobody answers a vouch", describe_listing(&unattended)),
        ] {
            assert!(
                described.contains("read_file has nothing to add"),
                "{case}: {described}"
            );
            assert!(
                !described.contains("offers to vouch"),
                "{case}: {described}"
            );
        }
    }

    /// TOOL-6: a reference to one file made for a run not offered read_file says that the
    /// reference already is the file and does not name read_file, and keeps the other moves the
    /// run is offered. A run offered read_file and vet_content is told that read_file has nothing
    /// to add. The fault it rejects is the file sentence naming read_file to a run that cannot
    /// call it.
    #[test]
    fn a_file_reference_names_read_file_only_where_the_run_is_offered_it() {
        let entry = || {
            Reference::unread(
                SlotId::new("ref:2"),
                "an entry in \".\"",
                None,
                Label::untrusted_private(),
            )
        };
        assert_eq!(
            entry().describe(),
            "[ref:2] an entry in \".\" (U,priv). Quarantined: you will not be shown what this file \
             holds, and read_file has nothing to add: ref:2 already is the file. Give it to \
             spawn_processor to work on, and name it as write_file's path_ref to put the result \
             back. Where you have to read it yourself, vet_content is how to ask for it."
        );
        let described = entry().without_read_file().describe();
        assert_eq!(
            described,
            "[ref:2] an entry in \".\" (U,priv). Quarantined: you will not be shown what this file \
             holds, and ref:2 already is the file. Give it to spawn_processor to work on, and name \
             it as write_file's path_ref to put the result back. Where you have to read it \
             yourself, vet_content is how to ask for it."
        );
        assert!(!described.contains("read_file"), "{described}");
        let delegate = entry().without_vetting().without_read_file().describe();
        assert!(!delegate.contains("read_file"), "{delegate}");
        assert!(delegate.contains("ref:2 already is the file"), "{delegate}");
    }
}
