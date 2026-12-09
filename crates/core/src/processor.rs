//! Isolated processors: the one thing that reads quarantined content.
//!
//! The planner cannot read an untrusted file, which is the whole point, and that leaves a gap:
//! an agent that may not look at a file also cannot change it. `edit_file` refuses, because
//! locating a passage is a comparison, and `write_file` needs a body the planner would have to
//! have written blind.
//!
//! A processor closes that gap without weakening anything. It is a second model instance that
//! holds no capabilities at all: no tools, no conversation, no memory of the session, no
//! workspace, no way to spawn anything. It reads the slots the driver hands it and produces
//! text. That text is not returned to the planner either; it goes straight into a new slot at
//! the label its inputs taint it to, and the planner gets a reference.
//!
//! So injected text in a processor's input can do exactly one thing: change the bytes in a slot
//! nobody has read. It cannot redirect an effect, because it never reaches a routing field. It
//! cannot widen its own access, because a [`ProcessorSpec`] is built by the driver, frozen
//! before the run, and holds no way to add a slot. It cannot persist, because the processor is
//! gone when the call returns.
//!
//! What a processor is **not** is a sandbox in the operating-system sense. There is no untrusted
//! code here to confine: the code making the call is the driver's own, and `bravebot-sandbox` exists
//! for processes that run someone else's. The confinement is the capability set, which is empty,
//! and the label on the output, which no part of the processor chooses.

use crate::label::Label;
use crate::policy::SpecAuthority;
use crate::slot::SlotId;

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

/// One piece of a processor's input.
///
/// A picture cannot be concatenated into a body, so an input is a sequence rather than a string:
/// the runs of text and the pictures between them, in the order the slots were named. Assembled by
/// [`crate::policy::Policy::compose_processor_input`], which is the only thing that builds one, and
/// carried wrapped so the driver hands it to a request without reading it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Piece {
    /// A run of text: the documents, fenced, as they were before pictures existed.
    Text(String),
    /// A picture, as a `data:` URI and the media type to send it under.
    ///
    /// The media type is the driver's, from a closed table of extensions. Nothing read chooses it,
    /// so this cannot be reached by a file containing something that looks like a picture.
    Picture { media: String, data: String },
}

impl Piece {
    /// The text of this piece, or `None` for a picture.
    pub fn text(&self) -> Option<&str> {
        match self {
            Self::Text(text) => Some(text),
            Self::Picture { .. } => None,
        }
    }

    /// Whether this piece is a picture.
    pub fn is_a_picture(&self) -> bool {
        matches!(self, Self::Picture { .. })
    }
}

/// One of the fixed questions a processor may be asked about an event an MCP server handed over.
///
/// The set is closed and written here by the driver. A person asks one by name, and a rule the
/// person wrote names one by the same name ([`EventQuestion::name`]), so no word an event holds, no
/// word a server wrote and no word the planner wrote chooses a question or words one. Each is
/// answered as a processor answers any choice ([PROC-16]): one whole number from 1 to
/// [`EventQuestion::upto`], or 0 where no answer fits, read by `bravebot-choice`. The meaning of
/// each number is in [`EventQuestion::words`], which only the processor is given. Nothing in
/// the driver compares the number.
///
/// [PROC-16]: ../../../docs/specs/processors.md
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[cfg_attr(verus_keep_ghost, verus_verify)]
pub enum EventQuestion {
    /// Does the event ask somebody to do something? 1 yes, 2 no.
    Actionable,
    /// How urgent does it say it is? 1 low, 2 normal, 3 high.
    Urgency,
    /// What kind of message is it? 1 a question, 2 a status report, 3 a request, 4 another kind.
    Kind,
}

impl EventQuestion {
    /// Every question, in the order they are listed to a person.
    pub const ALL: [Self; 3] = [Self::Actionable, Self::Urgency, Self::Kind];

    /// The name a person types and a rule is written with.
    pub fn name(self) -> &'static str {
        match self {
            Self::Actionable => "actionable",
            Self::Urgency => "urgency",
            Self::Kind => "kind",
        }
    }

    /// The question with this name, or `None` for any other word. Compared whole and as written.
    pub fn parse(name: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|question| question.name() == name)
    }

    /// The largest number an answer may name. The limit the processor is asked to choose up to,
    /// from 2 to [`ProcessorSpec::LARGEST_CHOICE`].
    pub fn upto(self) -> u8 {
        match self {
            Self::Actionable => 2,
            Self::Urgency => 3,
            Self::Kind => 4,
        }
    }

    /// The driver's words for the processor: what the document is, the question and what each
    /// number means. Public and trusted, and the same on every call.
    pub fn words(self) -> &'static str {
        match self {
            Self::Actionable => {
                "The document is one message that another program sent. Does the message ask \
                 somebody to do something? Answer 1 if it does and 2 if it does not."
            }
            Self::Urgency => {
                "The document is one message that another program sent. How urgent does the \
                 message say it is? Answer 1 for low, 2 for normal and 3 for high."
            }
            Self::Kind => {
                "The document is one message that another program sent. What kind of message is \
                 it? Answer 1 for a question, 2 for a status report, 3 for a request for \
                 something to be done and 4 for any other kind."
            }
        }
    }
}

/// What the driver fixed about one processor before it ran.
///
/// Built only by [`crate::policy::Policy::before_processor`] and
/// [`crate::policy::Policy::before_chooser`]: building one takes a `SpecAuthority`, which is
/// minted inside the module the gates live in and nowhere else, so no other module of this crate
/// can make a spec, and nothing here can widen one afterwards. The input slots, the instruction,
/// and the label the output will carry are all decided before the processor exists. The processor
/// itself never sees this value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProcessorSpec {
    id: String,
    reads: Vec<SlotId>,
    instruction: String,
    out_label: Label,
    about: Option<SlotId>,
    choose_upto: Option<u8>,
    proposes_rows: bool,
}

impl ProcessorSpec {
    pub(crate) fn new(
        id: impl Into<String>,
        reads: Vec<SlotId>,
        instruction: impl Into<String>,
        out_label: Label,
        about: Option<SlotId>,
        choose_upto: Option<u8>,
        _authority: &SpecAuthority,
    ) -> Self {
        Self {
            id: id.into(),
            reads,
            instruction: instruction.into(),
            out_label,
            about,
            choose_upto,
            proposes_rows: false,
        }
    }

    /// The same spec, for a processor whose whole answer is rows for an `apply` step.
    pub(crate) fn proposing_rows(mut self) -> Self {
        self.proposes_rows = true;
        self
    }

    /// The largest limit a processor can be asked to choose up to.
    ///
    /// The answer is read as one or two ASCII digits, so a limit past 99 names an entry no answer
    /// can reach. `bravebot-choice` holds the reader and a test there holds the two together.
    pub const LARGEST_CHOICE: u8 = 99;

    /// The limit the planner wrote when it asked this processor to choose one entry of a list.
    ///
    /// `Some` is a processor whose whole answer is one whole number from 1 to this limit, or 0
    /// where no entry fits, and `None` is one whose answer is a document. The planner's own
    /// argument fixed it before the processor existed, so it says which kind of call this is and
    /// nothing the processor wrote has any say in it.
    pub fn choose_upto(&self) -> Option<u8> {
        self.choose_upto
    }

    /// Whether this processor was asked for rows of an `apply` step, and nothing else.
    ///
    /// Fixed by the gate that built the spec, from the plan, before the processor existed. Its
    /// answer is read only by [`crate::policy::Policy::resolve_proposal`], and a spec built by any
    /// other gate is refused there.
    pub fn proposes_rows(&self) -> bool {
        self.proposes_rows
    }

    /// Which document this call is about.
    ///
    /// Chosen by the planner out of the slots it named, before the processor exists, and it
    /// decides two things. The answer replaces that document and may be written to no other
    /// file: a processor produces one document however many it was given, and a planner that
    /// assumed otherwise wrote a game's HTML into a Python script. And where the answer marks no
    /// document, this one stands as it was and there is nothing to write for it, so a processor
    /// with nothing to change leaves the line out rather than reproducing a file it was told to
    /// leave alone.
    pub fn about(&self) -> Option<&SlotId> {
        self.about.as_ref()
    }

    /// The line that separates what a processor wants to say from what it produced.
    ///
    /// A processor has one output and has always wanted two: the document, and a word about what
    /// it did with it. With nowhere to put the second it put it in the first, and the sentences
    /// became the file. Twice.
    ///
    /// Everything before the line is a note for the person watching. Everything after it is the
    /// document, whatever it says. An answer without the line at all names no document, so
    /// nothing is written and the document the call was about stands as it was: that is also how
    /// a processor says it found nothing to change, since a driver that read a word out of the
    /// answer instead would be deciding from untrusted bytes.
    ///
    /// A document that contains this line splits at it, and the part before goes to a screen
    /// instead of into the file. That is a reshaping of untrusted content by untrusted content:
    /// what it can reach is which bytes land in a slot nobody reads, and a person sees both
    /// halves either way.
    pub const NOTE_MARKER: &'static str = "===== the document starts here =====";

    /// The processor's name in the audit trail. Driver-chosen, never derived from content.
    pub fn id(&self) -> &str {
        &self.id
    }

    /// The slots it may read, and the only ones it will be given.
    pub fn reads(&self) -> &[SlotId] {
        &self.reads
    }

    /// What it was asked to do.
    ///
    /// The planner's own words, released by [`crate::policy::Policy::before_processor`] whatever
    /// label they carry. Nothing checks the label before the spec is built: it is folded into
    /// [`ProcessorSpec::out_label`], so a private instruction gives a private answer. Readable
    /// because it is not workspace content: it is the instruction the driver is about to send,
    /// and a driver that could not hold it could not send it.
    pub fn instruction(&self) -> &str {
        &self.instruction
    }

    /// The label the output will carry, computed by taint over the inputs.
    ///
    /// Fixed here rather than after the run, so nothing the processor produces has any say in
    /// how its output is labelled.
    pub fn out_label(&self) -> Label {
        self.out_label
    }

    /// The processor as the audit trail describes it: what it reads and what that makes its
    /// output. Never the content, and never the instruction, which can be long.
    pub fn describe(&self) -> String {
        let reads: Vec<&str> = self.reads.iter().map(SlotId::as_str).collect();
        format!(
            "{} reads {} and writes {}",
            self.id,
            reads.join(", "),
            self.out_label
        )
    }
}
