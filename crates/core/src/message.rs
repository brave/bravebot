//! A message one session's planner wrote for another session's planner (MSG-1, MSG-2).
//!
//! What the policy layer lets leave this session, and the facts about it the trail records. The text
//! is the planner's own words and is never read by anything that decides where it goes.

use crate::label::Label;
use crate::value::Labelled;

/// The most characters a message may hold. A sender refuses a longer one (MSG-1) and a receiver
/// refuses one as well, because it cannot rely on the sender having done so (MSG-6).
pub const MOST_CHARACTERS: usize = 4_000;

/// How many messages one turn may put to one session (MSG-10).
pub const MOST_PER_TARGET_PER_TURN: usize = 10;

/// How many messages one delegate of a team may send to one task in one run (DELEGATE-46).
pub const MOST_TEAM_PER_TARGET: usize = 10;

/// How many messages may be held unread for one delegate of a team (DELEGATE-46).
pub const MOST_TEAM_HELD_UNREAD: usize = 8;

/// How many tasks one `message_session` call of a team's delegate may name in its `to` list
/// (DELEGATE-56). A longer list is refused whole and nothing is delivered. The word that means every
/// reachable peer ([`EVERYONE`]) is not counted: the board bounds what it expands to.
pub const MOST_TEAM_RECIPIENTS: usize = 16;

/// How many reference ids one message of a team's delegate may name in its `refs` list
/// (DELEGATE-45). A longer list, and a list that names one id twice, is refused whole and nothing is
/// sent, so a sender chooses neither how many copies a receiver's quarantine takes from one message
/// nor a repeated line in the receiver's frame.
pub const MOST_TEAM_REFERENCES: usize = 8;

/// The recipient that means every task of the board the sender may reach (DELEGATE-56). Not a valid
/// task id ([`crate::board::valid_id`] takes only ASCII letters, digits, `.`, `_` and `-`), so it
/// can never name a task.
pub const EVERYONE: &str = "*";

/// The most seconds one `wait_for_message` call waits (DELEGATE-57).
pub const MOST_WAIT_SECONDS: u64 = 120;

/// The seconds a `wait_for_message` call waits where it names none (DELEGATE-57).
pub const DEFAULT_WAIT_SECONDS: u64 = 30;

/// How long, in minutes, the board's traffic is watched for a run of sends with no task finished
/// (DELEGATE-55).
pub const TRAFFIC_WINDOW_MINUTES: u64 = 10;

/// How many sends to the board within [`TRAFFIC_WINDOW_MINUTES`], accepted or refused, make the
/// traffic high (DELEGATE-55). A send counts when it names a declared task, whatever became of it.
pub const TRAFFIC_THRESHOLD: usize = 50;

/// How many sender and receiver pairs a traffic warning names, the busiest first (DELEGATE-55).
pub const PAIRS_NAMED: usize = 3;

/// One sender and receiver pair of the board and what it sent in the window of a warning.
///
/// The ids are the board's, written by a planner whose context had met nothing untrusted
/// (DELEGATE-37), and the counts are the driver's own.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PairTraffic {
    pub from: String,
    pub to: String,
    /// Sends from `from` to `to` in the window, accepted or refused.
    pub sent: usize,
    /// Of those, the ones the board refused.
    pub refused: usize,
}

/// What the driver tells the person when the board's traffic is high and no task has finished
/// (DELEGATE-55). Counts and task ids only: nothing of any message is in it, so it is the same for
/// two runs whose events are the same and whose words differ.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrafficWarning {
    /// Sends to the board in the window, accepted or refused.
    pub messages: usize,
    /// Of those, the ones the board refused.
    pub refused: usize,
    /// The busiest pairs, the most sends first, at most [`PAIRS_NAMED`].
    pub pairs: Vec<PairTraffic>,
}

impl TrafficWarning {
    /// The line the trail keeps for the warning, from the same facts the person is shown.
    pub(crate) fn detail(&self) -> String {
        let pairs: Vec<String> = self
            .pairs
            .iter()
            .map(|pair| {
                format!(
                    "task {} to task {}: {} sent, {} refused",
                    pair.from, pair.to, pair.sent, pair.refused
                )
            })
            .collect();
        format!(
            "swarm message traffic is high: {} message(s), {} refused, in {} minutes with no task \
             finished; busiest pairs: {}",
            self.messages,
            self.refused,
            TRAFFIC_WINDOW_MINUTES,
            pairs.join("; ")
        )
    }
}

/// The facts about one message between delegates of a team that the trail keeps, and none of its
/// words (DELEGATE-47, MSG-11).
#[derive(Debug, Clone, Copy)]
pub struct TeamSent {
    /// The sender's delegate number.
    pub from: crate::delegate::DelegateId,
    /// The receiver's delegate number, or `None` where its task had not been started.
    pub to: Option<crate::delegate::DelegateId>,
    pub label: Label,
    /// How many characters the text held.
    pub length: usize,
    /// How many references the message carried (DELEGATE-45). No id is kept.
    pub references: usize,
    /// Where the message held typed fields, how many fields the board's shape declares and how
    /// many outcomes that shape allows, both from the board's declaration (DELEGATE-43). No value
    /// is kept.
    pub fields: Option<(usize, u128)>,
    /// What became of it, in a word from a fixed set.
    pub outcome: &'static str,
}

impl TeamSent {
    /// The sentence the trail keeps for it.
    pub fn detail(&self) -> String {
        let to = match self.to {
            Some(to) => format!("delegate {to}"),
            None => "a task whose delegate has not started".to_string(),
        };
        let carried = if self.references == 0 {
            String::new()
        } else {
            format!(" carrying {} reference(s)", self.references)
        };
        let typed = match self.fields {
            Some((named, outcomes)) => format!(
                " with typed fields of a shape that declares {named} field(s) and allows \
                 {outcomes} outcome(s)"
            ),
            None => String::new(),
        };
        format!(
            "a message of {} character(s){carried}{typed} from delegate {} to {to}, labelled {}: {}",
            self.length, self.from, self.label, self.outcome
        )
    }
}

/// The reference ids a delegate of a team named in a message's `refs` field, carried as the planner
/// wrote them and read by nothing on the way (DELEGATE-45).
///
/// Each id is a planner argument, labelled as one, and is never compared, searched or measured
/// here: the only thing this type tells anyone is how many ids the call held, which is the shape of
/// the call. The ids are never taken from the message's text. Resolving an id against the sender's
/// own quarantine is the work of the gate that accepts a reference for a message, and nothing else
/// may read one.
#[derive(Debug, Clone, Default)]
pub struct CarriedReferences(Vec<Labelled<String>>);

impl CarriedReferences {
    /// The ids of one call, in the order written.
    pub fn new(ids: Vec<Labelled<String>>) -> Self {
        Self(ids)
    }

    /// A message that names no reference.
    pub fn none() -> Self {
        Self::default()
    }

    /// How many ids the call held.
    pub fn len(&self) -> usize {
        self.0.len()
    }

    /// Whether the call held none.
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Each id with its label, to be handed unread to the gate that resolves it.
    pub fn iter(&self) -> impl Iterator<Item = &Labelled<String>> {
        self.0.iter()
    }
}

/// The typed fields one call of a delegate of a team put in a message, with the shape the board
/// declared for them (DELEGATE-43, TEAMBOARD-12).
///
/// `shape` is the driver's canonical text of the board's declaration and `outcomes` the number of
/// texts the reader can write for it, both from the board record a clean context wrote. `value` is
/// the call's `fields` as the planner wrote them, labelled as the planner argument it is, and read
/// only by the shape reader the send gate hands it to.
#[derive(Debug, Clone)]
pub struct TypedFields {
    shape: String,
    outcomes: u128,
    value: Labelled<String>,
}

impl TypedFields {
    /// The fields of one call, under the board's declared shape.
    pub fn new(shape: String, outcomes: u128, value: Labelled<String>) -> Self {
        Self {
            shape,
            outcomes,
            value,
        }
    }

    /// The canonical text of the board's declared shape.
    pub fn shape(&self) -> &str {
        &self.shape
    }

    /// How many texts the reader can write for the board's shape.
    pub fn outcomes(&self) -> u128 {
        self.outcomes
    }

    /// The call's fields, unread.
    pub fn value(&self) -> &Labelled<String> {
        &self.value
    }
}

/// What the references of one message resolved to: a copy of the content of each slot the sender
/// named, in the order named, each under its slot's own label (DELEGATE-45).
///
/// Only [`crate::policy::Policy::accept_reference_for_message`] makes one, at the moment it checks
/// the ids against the sender's own quarantine, so what reaches the receiver is what the slot held
/// when it was checked and nothing a later write could change. No id travels: the receiver keeps
/// each copy under a name minted in its own quarantine. Nothing here reads a byte.
#[derive(Debug, Clone, Default)]
pub struct CarriedCopies(Vec<Labelled<String>>);

impl CarriedCopies {
    pub(crate) fn new(copies: Vec<Labelled<String>>) -> Self {
        Self(copies)
    }

    /// A message that carries no reference.
    pub fn none() -> Self {
        Self::default()
    }

    /// How many references the message carries.
    pub fn len(&self) -> usize {
        self.0.len()
    }

    /// Whether it carries none.
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Each copy, still labelled, to be written into the receiver's quarantine.
    pub fn iter(&self) -> impl Iterator<Item = &Labelled<String>> {
        self.0.iter()
    }

    /// Each copy, still labelled, taken out to be written into the receiver's quarantine.
    pub fn into_copies(self) -> Vec<Labelled<String>> {
        self.0
    }
}

/// A message the policy layer let through: the name the planner gave the target, the words, the
/// reference ids it named apart from the words, and the label the sender's own context gives them.
///
/// Only [`crate::policy::Policy::before_message`] and
/// [`crate::policy::Policy::before_team_message`] make one, so the label is never the planner's
/// choice and no text changes it. It has no equality, since comparing two would read the ids.
#[derive(Debug, Clone)]
pub struct SessionMessage {
    target: String,
    text: String,
    references: CarriedReferences,
    label: Label,
    /// Whether the call held `text`. A message from a context that has met something untrusted
    /// never does (DELEGATE-43).
    worded: bool,
    /// What the shape reader wrote of the call's typed fields, trusted at the sender's
    /// confidentiality, where it held any (DELEGATE-43).
    fields: Option<Labelled<String>>,
}

impl SessionMessage {
    pub(crate) fn new(
        target: String,
        text: String,
        references: CarriedReferences,
        label: Label,
    ) -> Self {
        Self {
            target,
            text,
            references,
            label,
            worded: true,
            fields: None,
        }
    }

    /// This message, marked as holding text or not.
    #[must_use]
    pub(crate) fn worded(mut self, worded: bool) -> Self {
        self.worded = worded;
        self
    }

    /// This message, with what the shape reader wrote of its typed fields.
    #[must_use]
    pub(crate) fn with_fields(mut self, fields: Option<Labelled<String>>) -> Self {
        self.fields = fields;
        self
    }

    /// Whether the sender gave text. Where it did not, the receiver is shown none.
    pub fn is_worded(&self) -> bool {
        self.worded
    }

    /// What the shape reader wrote of the typed fields, under the label the gate gave it.
    pub fn fields(&self) -> Option<&Labelled<String>> {
        self.fields.as_ref()
    }

    /// The session's name as the planner wrote it, to be compared with the roster.
    pub fn target(&self) -> &str {
        &self.target
    }

    /// The words to carry to the receiver.
    pub fn text(&self) -> &str {
        &self.text
    }

    /// The reference ids the sender named in the `refs` field, carried unread. A message between
    /// sessions names none.
    pub fn references(&self) -> &CarriedReferences {
        &self.references
    }

    /// The label the words are sent under: the integrity of the context that wrote them, and
    /// private where that context holds something private.
    pub fn label(&self) -> Label {
        self.label
    }
}

/// What a person was asked about a message, and what they answered (MSG-3, MSG-4).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Answered {
    /// Nobody was asked: a standing answer given earlier this turn covers this target.
    Covered,
    /// The person said to send this one.
    Once,
    /// The person said to send this one and the later ones to this session until the turn ends.
    ForTheTurn,
    /// The person said not to send it, or nobody could be asked.
    Declined,
}

impl Answered {
    fn words(self) -> &'static str {
        match self {
            Self::Covered => "nobody was asked, an earlier answer this turn covered it",
            Self::Once => "the person said to send it",
            Self::ForTheTurn => {
                "the person said to send it and the later ones to this session this turn"
            }
            Self::Declined => "the person declined, or nobody could be asked",
        }
    }
}

/// The facts about one message that the trail keeps, and none of its words (MSG-11).
#[derive(Debug, Clone, Copy)]
pub struct Sent<'a> {
    /// The sender's id.
    pub from: &'a str,
    /// The receiver's id.
    pub to: &'a str,
    pub label: Label,
    /// How many characters the text held.
    pub length: usize,
    pub answered: Answered,
    /// What became of it at the receiver, in a word from a fixed set.
    pub outcome: &'static str,
}

impl Sent<'_> {
    pub(crate) fn detail(&self) -> String {
        format!(
            "a message of {} character(s) from session {} to session {}, labelled {}: {}; {}",
            self.length,
            self.from,
            self.to,
            self.label,
            self.answered.words(),
            self.outcome
        )
    }
}
