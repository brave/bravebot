//! Session state, kept separate from rendering so it can be tested without a terminal.
//!
//! A session is a sequence of independent turns. It holds transcript and input state for
//! display; it does **not** hold a policy. Each turn constructs its own, which is what
//! stops routing from one turn leaking into the next as untrusted content accumulates.

use bravebot_agent::report::{Activity, Landing, Phase, Printed, Reported, Returned, Shown};
use bravebot_agent::standing_definition::Addressed;
use bravebot_agent::watch;
use bravebot_aichat::protocol::Effort;
use bravebot_core::trust::TrustStore;
use bravebot_i18n::t;
use bravebot_session::audit::TrailLine;
use bravebot_session::sessions::{Aside, RewindPoint};
use std::cell::RefCell;
use std::rc::Rc;
use std::time::{Duration, Instant};

mod accounts;
mod attachments;
mod bots;
pub use bots::{ConversationAt, spelling_a_bot_records};
mod completion;
mod editing;
mod entry;
mod files;
mod hover;
mod link;
pub use link::BoxShown;
mod menu;
mod names;
mod open_loops;
mod peek;
mod queue;
mod references;
mod scheduling;
mod scroller;
mod sessions_screen;
mod settings;
mod standing;
mod targets;
mod vi;
mod voice;
mod watching;

use attachments::{put_back_to_names, put_back_to_words};
use editing::Kill;
use entry::JOB_ROW_LINES;
pub use names::NamesFrom;
use vi::{Change, Inserting, Marked, TypedOver, Yanked};

#[cfg(test)]
use attachments::preview_of_dropped;
#[cfg(test)]
use entry::DELEGATE_KEPT;
#[cfg(test)]
use queue::GIVE_WAY_AFTER;
#[cfg(test)]
use vi::UNDO_DEPTH;

pub use accounts::Occupancy;
pub use attachments::{Attached, AttachedImage, Commanded, PastedText, without_text_files};
pub use completion::Offered;
pub use entry::{
    DELEGATE_SHOWN, Delegate, Entries, Entry, JobState, JobView, Kept, Output, Speaker, Tone,
    Watched,
};
pub use hover::Hovered;
pub use menu::{Choice, Menu};
pub use queue::{Bound, Queued};
pub use scroller::{Bar, Footer, HintRow, Laid, Panel, Popup, Scroller, TopOfView};
pub use settings::{ProjectClear, wheel_rows_named};
pub use targets::{Discard, Hit, Scrolled, Space, Target};
pub use vi::Spelled;
pub(crate) use voice::VoiceTrail;
pub use voice::VoiceUi;
pub(crate) use voice::voice_task_prompt;
pub(crate) use watching::GuidanceDraft;
pub use watching::{AsideDone, AsideFlight, WatchScope, Watching};

/// How many bytes of the model's thinking are kept for the screen, counted from the end.
///
/// The thinking is split into lines and drawn again on every frame, so this bounds that work
/// however long the model thinks.
const THINKING_KEPT: usize = 4096;

/// Past this many characters the banner over a link's text says how many and asks for a scroll and a
/// review, since that is more than the box shows (LINK-4).
pub(crate) const LONG_LINK_PROMPT: usize = 1000;

/// How often the loop at rest looks at the servers' pipes for events (SERVERS-29). A look reads
/// what the servers wrote and holds it, so it is spaced well apart; the figure it gives the hint
/// line is at most this old.
pub(crate) const EVENT_LOOK_EVERY: std::time::Duration = std::time::Duration::from_secs(1);

/// How many of the last lines a running command printed are kept to draw, and how many bytes of them.
///
/// A frame draws all of what is kept, and a command can print without end, or print one line that
/// never ends. The end is what a person watching a command wants to see, and the whole of it is
/// drawn when the command ends.
pub const COMMAND_LINES: usize = 200;
pub const COMMAND_BYTES: usize = 32 * 1024;

/// How many rows one mouse wheel event moves the view by where nothing says otherwise.
///
/// Three is what a terminal's own scrollback moves for a notch, so the transcript moves the way the
/// rest of the screen does for somebody who has configured nothing.
pub const WHEEL_ROWS: u16 = 3;

/// The fewest rows a wheel event may be configured to move.
///
/// One, a wheel that moves nothing being indistinguishable from one that is not answered at all.
pub const WHEEL_ROWS_FLOOR: u16 = 1;

/// The most rows a wheel event may be configured to move.
///
/// A screen's worth is the most a single notch can usefully do: past it one event has moved further
/// than the person can see, so the row they were reading is gone and there is nothing on the screen
/// relating where they are now to where they were. Counted in rows rather than in screens because
/// the figure is read once at startup and a screen changes shape while the session runs.
pub const WHEEL_ROWS_CEILING: u16 = 100;

/// Text with the line endings every clipboard uses turned into the one the box draws.
fn normalised(text: &str) -> String {
    text.replace("\r\n", "\n").replace('\r', "\n")
}

/// Why a line cannot be rewritten by the enhance key (INPUT-48).
#[derive(Debug, PartialEq, Eq)]
pub enum Unenhanceable {
    /// It names a picture or a dropped file, which a rewrite of words would lose.
    HoldsAttachment,
    /// It is longer than a rewrite is offered at.
    TooLong,
}

/// One replayed line.
///
/// A line the agent composed is drawn as the message it was, which is what this transcript has
/// always drawn for one and what a file read for a turn has to keep being: the record says where
/// the prompt was, so the context around it is drawn without asking what any of it says. There is
/// no row of this interface's own to draw instead, and inventing one from a tag this build happens
/// to know would put a line on the screen that the live session never had. The exception is a
/// message to or from another session, which the live session drew apart from the prompts and so
/// does this (MSG-11).
///
/// A reply goes through [`crate::reasoning::spoken`] as it did live (VIEW-18): the record holds
/// the reply whole, reasoning block included, and a resume that drew it would put back the
/// paragraph the live session kept off the screen. A reply with nothing left is no entry, as
/// [`Session::narrate`] drops it.
fn recalled_entry(line: &bravebot_agent::conversation::Said) -> Option<Entry> {
    use bravebot_agent::conversation::{Composed, Said};
    Some(match line {
        // Drawn from the tag's fields and never from the frame the planner was shown: the frame
        // is the driver's sentence for the planner, and the words in it are the sender's (MSG-11).
        Said::Composed {
            why:
                Composed::SessionMessage {
                    from,
                    name,
                    label,
                    text,
                },
            ..
        } => Entry::session_message(
            bravebot_agent::messages::heading(true, from, name, label),
            text.as_deref(),
        ),
        Said::Sent {
            to,
            name,
            label,
            text,
        } => Entry::session_message(
            bravebot_agent::messages::heading(false, to, name, label),
            Some(text),
        ),
        Said::User(text, _) | Said::Composed { text, .. } => Entry::user(text),
        Said::Assistant(text) => {
            let text = crate::reasoning::spoken(text);
            if text.trim().is_empty() {
                return None;
            }
            Entry::assistant(text, Vec::new())
        }
        Said::Tool { line, why } => Entry::recalled_tool(line, why),
    })
}

/// Draw the definition a turn was addressed to over the last reply `entries` holds from `from` on,
/// as a live turn does (ADDRESS-12).
///
/// The name is the one the driver recorded beside the prompt, and no reply chooses it. A turn that
/// said nothing has no reply to carry it.
fn label_the_reply(
    entries: &mut [Entry],
    from: usize,
    address: Option<&bravebot_agent::conversation::Address>,
) {
    let Some(address) = address else { return };
    if let Some(reply) = entries
        .iter_mut()
        .skip(from)
        .rev()
        .find(|entry| entry.speaker == Speaker::Assistant)
    {
        reply.answered_as = Some(address.definition.clone());
    }
}

/// The entries a conversation read back from a record draws, with the reply of each addressed turn
/// labelled by the definition the record says it was addressed to.
fn recalled_entries(said: &[bravebot_agent::conversation::Said]) -> Vec<Entry> {
    use bravebot_agent::conversation::Said;
    let mut entries: Vec<Entry> = Vec::new();
    let mut turn: Option<(usize, &bravebot_agent::conversation::Address)> = None;
    for line in said {
        if let Said::User(_, address) = line {
            if let Some((from, address)) = turn.take() {
                label_the_reply(&mut entries, from, Some(address));
            }
            turn = address.as_ref().map(|address| (entries.len(), address));
        }
        entries.extend(recalled_entry(line));
    }
    if let Some((from, address)) = turn {
        label_the_reply(&mut entries, from, Some(address));
    }
    entries
}

/// What the session is doing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    /// Waiting for input.
    Idle,
    /// A turn is in flight. Input is refused so a second turn cannot start mid-flight and
    /// share the first one's state.
    Working,
    /// A command the user typed in shell mode is running.
    ///
    /// Distinct from [`Status::Working`] because the two are not the same wait: a turn spends
    /// tokens and reports phases, and a command does neither, so the indicator that suits one is
    /// mostly empty fields for the other.
    Running,
    /// The user asked to leave.
    Quitting,
}

/// What the last turn came to, for the line that says it is over.
///
/// Kept rather than recomputed from the transcript because the figures are about the turn, and the
/// transcript is about what was said. A turn that spent forty rounds and one that spent one look
/// the same in scrollback.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Finished {
    /// Which turn it was, counted the way the session counts them.
    pub turn: usize,
    /// What the whole turn cost, every round added together.
    pub tokens: u64,
    /// How long it took, wall clock.
    pub took: Duration,
    /// Selects the success, cancellation, or failure status.
    pub ending: bravebot_agent::Ending,
}

impl Finished {
    /// Whether the turn ended by failing, as opposed to answering or being stopped.
    pub fn failed(self) -> bool {
        matches!(self.ending, bravebot_agent::Ending::Failed(_))
    }
}

/// How many lines of results a session holds for the key that expands them.
const SESSION_EXPANDABLE_LINES: usize = 20_000;

/// What the info panel names the session by: its name, its directory, its branch and its links.
///
/// The name is the session record's title, which is the person's first prompt or what they typed
/// at `/rename`. The directory and the branch are the ones the resume list shows, and the links are
/// the ones the person gave with `/issue` and `/pr`.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Identity {
    pub name: String,
    pub directory: String,
    pub branch: Option<String>,
    pub issue: Option<String>,
    pub pull_request: Option<String>,
    /// The id `--resume`, `--fork` and `/resume` take, once a record on disk answers to it.
    pub id: Option<String>,
}

/// Where `needle` occurs in `text`, as character ranges, left to right and never overlapping.
///
/// Literal, character for character. A needle is what somebody typed to find something they have
/// already seen, and a pattern language here would be an interpreter reached by a line typed over
/// text an attacker may have written, with a class of stalls behind it.
///
/// Case-insensitive while the needle is all lower case, exact from the moment it holds a capital,
/// which is the rule every editor with a search box already uses. Folding takes the first
/// character of a lowering so an offset counts the same in both strings.
pub fn matched(text: &str, needle: &str) -> Vec<(usize, usize)> {
    if needle.is_empty() {
        return Vec::new();
    }
    let exact = needle.chars().any(char::is_uppercase);
    let fold = |c: char| {
        if exact {
            c
        } else {
            c.to_lowercase().next().unwrap_or(c)
        }
    };
    let hay: Vec<char> = text.chars().map(fold).collect();
    let pin: Vec<char> = needle.chars().map(fold).collect();

    // A forward scan that never goes back, so nothing it is pointed at can make it take long.
    let mut found = Vec::new();
    let mut at = 0;
    while at + pin.len() <= hay.len() {
        if hay[at..at + pin.len()] == pin[..] {
            found.push((at, at + pin.len()));
            at += pin.len();
        } else {
            at += 1;
        }
    }
    found
}

/// Where the turn in flight began: the counts from before it.
///
/// A prompt reaches the event loop already counted, since [`Session::begin_turn`] pushes it onto
/// the transcript and raises the turn number before handing it back. A snapshot built from the
/// live figures therefore describes the turn it exists to undo, so these are recorded as the turn
/// begins and read from here instead.
#[derive(Debug, Clone, Copy, Default)]
pub struct TurnStart {
    /// Completed turns before this turn.
    pub turns: usize,
    /// Transcript length before this turn's prompt was pushed.
    pub transcript_len: usize,
}

/// What `/schedule` calls with the words after it, the proof a person typed the line, and the
/// session's directory.
pub(crate) type ScheduleRuns = bravebot_schedule::SessionRun;

/// Everything the interface needs to draw itself.
#[derive(Debug)]
pub struct Session {
    pub transcript: Entries,
    /// The transcript's entries as they were last drawn, so a frame that changed none of them
    /// does not draw them again. See [`crate::render::EntryLines`].
    pub(crate) layout: Kept<crate::render::EntryLines>,
    /// The reply still arriving as it was last drawn. See [`crate::render::ReplyLines`].
    pub(crate) reply_layout: Kept<crate::render::ReplyLines>,
    /// The line being typed.
    ///
    /// Private, with `caret`, because the two are one value: a caret is an offset into this string
    /// and nothing may shorten the string without moving it. Read it with [`Session::input`].
    input: String,
    /// Where the next keystroke lands, as a byte offset into `input`.
    ///
    /// A byte offset rather than a character index because every use of it is a slice of `input`,
    /// and it is kept on a character boundary by everything that moves it. Anything that replaces
    /// the line puts it at the end, which is where the line was left off.
    caret: usize,
    /// A line set aside to be typed again later, if there is one.
    ///
    /// Text alone, with no caret and no mode: what was put away is the words, and where the caret
    /// was in them is a fact about an edit that has finished. One slot rather than a stack, so the
    /// key that fills it and the key that empties it are the same key and neither has a depth to
    /// remember.
    stashed: Option<String>,
    /// Whether the line being typed is a command for the shell rather than a prompt for the model.
    ///
    /// Entered by typing `!` on an empty line and left by deleting back past it, so the `!` is a
    /// mode rather than a character: it is never part of `input`, and the command that runs is
    /// exactly what the user sees after the marker.
    pub shell: bool,
    /// Whether the line in the box is the brief `/handoff` wrote, which Enter starts a new session
    /// from rather than sending as a prompt.
    ///
    /// Like `shell`, a mode over the line and not part of it, and it goes with the line: set only
    /// by [`Session::propose_handoff`], and dropped the moment the box is replaced or found empty,
    /// so a prompt typed after the brief was wiped out is never the one that starts a session.
    handoff: bool,
    /// The line the box held before the enhancement now in it replaced it, which the box puts back
    /// on Escape or Ctrl-C (INPUT-48).
    ///
    /// Like `handoff`, a mode over the line and not part of it: set only by
    /// [`Session::propose_enhancement`], and dropped the moment the box is replaced or found empty,
    /// so a line typed after the enhancement was wiped out never has an older one put back over it.
    /// The line as the box held it, so a paste folded behind a marker comes back behind it.
    enhanced: Option<String>,
    /// The words a link put in the box and what has been drawn of them, until they are sent
    /// (LINK-4).
    link: Option<link::Link>,
    /// The prompt a new session is to begin with, once the session [`Session::hand_over`] named has
    /// been set up, and the next pass of the loop sends it.
    handed_over: Option<String>,
    /// Whether the armed line is the private form, typed `!!`: run it, draw what it printed, and put
    /// none of it into the conversation. Read through [`Session::shell_private`], which is false
    /// whenever `shell` is, so a flag left over from a mode that has ended arms nothing.
    shell_private: bool,
    /// Whether the list of keys is up.
    ///
    /// Like `shell`, the `?` that opens it is a mode rather than a character: it is never part of
    /// `input`, so putting the list up and taking it down again leaves nothing behind to delete.
    /// Opened only on an empty line, so it is never standing over a line it says nothing about.
    pub shortcuts: bool,
    /// Which style of editing the box does: the ordinary one, or vi's.
    ///
    /// A choice about the person rather than about the session, so it is read from `~/.bravebot` at
    /// startup and written back when one is made, the same as the model and the theme.
    editing: crate::vim::Editing,
    /// Whether a check that finds nothing may promote a slot without the person being asked.
    ///
    /// A choice about the person rather than about the session, read at startup the same way the
    /// editing style is, and off until one of the three routes says otherwise. Held on the session
    /// because a turn is built from it and because the `a` key changes it mid-session.
    vetting: bool,
    /// Whether quarantine is off for this session: decided when the session was created, stored in
    /// its record, and read back from the record on a resume or a fork. Never read from the
    /// settings again, so a key edited mid-session or since the session began changes nothing here.
    quarantine_off: bool,
    /// Configurable keybindings for navigation and shortcuts.
    bindings: crate::keybindings::Keybindings,
    /// The keys the Sessions screen answers (SCREEN-14), and what was refused when they were read.
    sessions_keys: crate::sessions_keys::SessionsKeys,
    sessions_keys_refused: Vec<crate::sessions_keys::Refused>,
    /// Whether this terminal reports keys the disambiguation protocol's way (INPUT-48), which
    /// decides whether a chord on Escape can arrive at all.
    ///
    /// A fact about the terminal rather than about the session, answered once at startup the way
    /// [`Self::ctrl_enter_arrives`] is, and set before a settings file's chords are read. True on a
    /// session nobody asked, so a test reads the chords it wrote without a terminal to ask.
    keys_disambiguated: bool,
    /// The chords a settings file asked for that this terminal cannot send, kept to be said at
    /// startup (INPUT-32).
    undeliverable_chords: Vec<crate::keybindings::Undeliverable>,
    /// How many rows one mouse wheel event moves the view by.
    ///
    /// A preference about the person's terminal rather than about the session, read once at startup
    /// the way the editing style is. Terminals differ in how many events a notch or a trackpad
    /// swipe sends, so the same number of rows per event is a different amount of movement on each,
    /// and nothing the program can measure says which. Held on the session because the wheel is
    /// answered against it on every event.
    wheel_rows: u16,
    /// Whether the mouse is captured, from `tui.mouse`. On unless the settings turned it off.
    mouse: bool,
    /// Whether a right click opens the small menu, from `tui.contextMenu`. On unless the settings
    /// turned it off (MOUSE-52).
    context_menu: bool,
    /// The menu a right click opened, while it is open (MOUSE-52).
    menu: Option<menu::Menu>,
    /// What an item of the menu that a press took asks for, held for the handler of the press to
    /// carry out, which is what a key does in place of this.
    menu_taken: Option<menu::Choice>,
    /// How long a question the planner puts waits with no key pressed before it is closed without
    /// an answer, from `askIdleSeconds` (ASK-9). `None` waits for as long as it takes.
    ask_idle: Option<Duration>,
    /// Which vi mode the box is in, where vi is the style.
    ///
    /// Every session opens in INSERT, where a typed character is a typed character. Opening in NORMAL
    /// would mean the first sentence somebody typed went nowhere, and a box that swallows what is
    /// typed into it is indistinguishable from one that has stopped working.
    ///
    /// Meaningless while the style is the ordinary one, and never read there. The two are separate
    /// fields because the mode outlives a trip through the ordinary style and back: somebody who
    /// turns vi editing off to paste something and on again is where they left off.
    mode: crate::vim::Mode,
    /// A vi instruction that arrived without everything it needs, waiting for one more key.
    ///
    /// `f` alone says to jump to a character nobody has named yet, so nothing happens until the next
    /// press names it. Held rather than acted on, and cleared by the press that completes or abandons
    /// it, and by Escape: a wait that outlived the pair would swallow letters typed later.
    half_typed: Option<crate::vim::Pending>,
    /// The keys typed of the instruction `half_typed` holds, for the hint line to draw.
    ///
    /// Read only while an instruction is being assembled, so what an abandoned one leaves here is
    /// never drawn.
    typed_so_far: String,
    /// The count typed in front of the instruction being assembled, or `None` where none is.
    ///
    /// Held on the session rather than passed along, because the digits arrive as presses of their
    /// own and the instruction they belong to has not been typed yet. Cleared by the press that
    /// carries the instruction out, and by everything that abandons a half-typed one.
    count: Option<u32>,
    /// The count an operator took before it began waiting for the stretch to act on.
    ///
    /// Separate from `count`, which starts again for the motion: the two multiply, so `2d3w` is six
    /// words, and one field holding both would have to decide which digit won.
    held_count: Option<u32>,
    /// The last jump to a character, for the keys that repeat one.
    ///
    /// Remembered because `;` and `,` mean nothing on their own: they say "that again", and there is
    /// nothing else on the session that says what "that" was.
    last_find: Option<crate::vim::Find>,
    /// The end of the selection the caret is not at, while VISUAL mode is open.
    ///
    /// The caret is the other end, so the two together are the stretch and a motion moves one of them.
    /// `None` outside VISUAL mode, since a selection nobody can see is a stretch the next operator would
    /// act on for reasons the person has no way to account for.
    anchor: Option<usize>,
    /// The selection that ended last, for `gv` to mark out again.
    ///
    /// Rows and columns rather than the offsets the anchor is held as, because what ends a selection
    /// is usually an edit. After `V>` every offset past the first row has moved by the indent, and
    /// the rows put back by offset would come back one short.
    last_selection: Option<Marked>,
    /// What each character typed since `R` took the place of, the latest last, for Backspace to put
    /// back.
    ///
    /// Emptied by every other edit of the line, since each entry is an offset into the line as it
    /// stood when that character went in.
    typed_over: Vec<TypedOver>,
    /// Whether the next character typed over the line begins a change, which it does after `R` and
    /// after any other edit of the line.
    typing_over_begins_a_change: bool,
    /// What the last yank or delete took, for the keys that put it back.
    ///
    /// Vi's unnamed register, and the only one: the named ones are a filing system, and a box holding
    /// one line of thought has nothing to file. Not the system clipboard either, which Ctrl-V owns and
    /// which a person shares with every other window they have open.
    register: Option<Yanked>,
    /// The last readline kill, so the next one in the same direction joins it rather than replacing
    /// it.
    ///
    /// The line and caret the kill left behind are kept with it, and a kill joins only when both are
    /// still as they were: any edit or move in between changes one of them, which is how this knows
    /// the kills were consecutive without every edit having to clear it.
    last_kill: Option<Kill>,
    /// The last change, for the key that does it again.
    ///
    /// The instruction and what was typed into it, rather than the line it produced, so `.` acts at
    /// the caret wherever that now is. That is the whole of why the key is worth having: the change
    /// is repeated somewhere else. The count is part of the instruction, and a count typed in front
    /// of `.` replaces it.
    last_change: Option<Change>,
    /// The line and the caret as they stood before each change, the latest last, for the key that
    /// puts them back.
    ///
    /// As deep as vim's, so a run of `x` and `.` comes back one press at a time. Emptied by a line
    /// that arrives whole, which is not the line these were taken of: a step kept across a send
    /// would put back a prompt that has already gone.
    undo: std::collections::VecDeque<(String, usize)>,
    /// The INSERT session a change or an opening began, while it is open.
    inserting: Option<Inserting>,
    /// Whether a run of typing in the ordinary box has already opened its step on [`Self::undo`],
    /// so the next character typed shares it rather than opening one of its own. The ordinary box
    /// has no mode to open a step at the way vi's INSERT does, so a run opens one at its first key
    /// and this says whether that key has already come.
    ordinary_run_open: bool,
    pub status: Status,
    /// Whether the audit trail is shown alongside replies.
    pub show_trail: bool,
    /// Whether the model's thinking is drawn as it arrives. For this session only, and a matter of
    /// what is drawn: nothing the model is asked or sent depends on it.
    show_thinking: bool,
    /// Whether the person has the info panel open, which the frame then draws only where it fits.
    panel: bool,
    /// The info panel's files state, while it is open (FILES-3).
    ///
    /// Beside `panel` rather than in place of it, so that ending the state puts the panel back as it
    /// was: closed if it was closed.
    files: Option<crate::files_mode::State>,
    /// The paste the info panel is showing whole, while its peek state is open.
    peek: Option<crate::peek_mode::State>,
    /// The width the person has dragged the info panel to, which the frame clamps to the terminal
    /// it is drawn on without changing this.
    panel_width: u16,
    /// The sections of the info panel the person turned off with `/sidebar` (PANEL-17).
    panel_sections: crate::panel::Sections,
    /// Whether a drag that began on the panel's border is still held (PANEL-6).
    panel_drag: bool,
    /// Where on the thumb the scrollbar was taken hold of, while a drag that began on it is held.
    bar_drag: Option<u16>,
    /// The words that were at the top of the view when the scroller closed, until the next frame has
    /// placed them (SCROLL-1).
    words_held: Option<TopOfView>,
    /// Whether the button went down on a panel drawn over the frame and has not come up, so the
    /// drag and the release that follow are that panel's and not the frame's (MOUSE-45).
    pressed_on_a_popup: bool,
    /// The last press a picker answered, which says whether the next one is a double click on its
    /// rows (MOUSE-15).
    pub(crate) pick_click: Option<crate::select::Click>,
    /// Where the last mouse report put the pointer, as a row and a column.
    pointer: Option<(u16, u16)>,
    /// Whether the pointer's last report was a position with no button held and nothing since has
    /// ended that: a key, the terminal being left or resized, or a button going down (MOUSE-51).
    hovering: bool,
    /// The target the pointer is over while it is hovering, as the last frame drew it.
    hover: Option<hover::Hovered>,
    /// Whether a target that was marked has stopped being, which no key or report of the pointer
    /// asked a frame for.
    hover_ended: bool,
    /// Whether the left button is held and has moved a selection, which is what a drag out of the
    /// transcript has to be for the view to scroll toward it (MOUSE-37).
    sweeping: bool,
    /// When the view last scrolled toward a drag held outside the transcript.
    edge_clock: Option<Instant>,
    /// Whether `/caffeinate` is on, and the hold it keeps while work is pending.
    pub(crate) caffeinate: crate::caffeinate::KeepAwake,
    /// When a recap is owed to a person who has been away (CMD-20).
    pub(crate) away: crate::away::Away,
    /// The person's own prompt-file directory (CMD-17), or `None` where nothing reads one.
    prompt_files: Option<std::path::PathBuf>,
    /// A project's own prompt-file directory, where the trust map vouches for it, with the map in
    /// force for the files in it (CMD-17), or `None` where it does not and the person's own
    /// directory is read alone.
    workspace_prompt_files: Option<crate::prompt_files::Project>,
    /// The model a prompt file named, until the loop opens the model picker on it (CMD-17).
    model_to_offer: Option<String>,
    /// What the info panel says this session is.
    identity: Identity,
    /// The GitHub repository a `#<number>` in a reply links into: the one the checkout's `origin`
    /// names, where it is on GitHub (VIEW-32).
    repository: Option<crate::issue_link::Repository>,
    /// Scroll offset from the bottom, in lines.
    pub scroll: u16,
    /// The scroller, while it is open.
    ///
    /// `None` at rest, which is what every key in the box is answered against: the mode is the
    /// one thing that decides whether a letter is a letter or a movement.
    scroller: Option<Scroller>,
    /// The last request a turn built for the planner, kept in memory and nowhere else.
    ///
    /// Not part of the conversation and never saved: it is what `/request` reads, and a session
    /// that has sent nothing in this process has nothing to show.
    last_request: Option<bravebot_agent::request_view::RequestView>,
    /// The delegate view, while it is open.
    ///
    /// `None` at rest, on the same footing as the scroller: what decides whether a letter is a
    /// letter or a movement is the mode, never what happens to be on the screen.
    watching: Option<Watching>,
    pub(crate) guidance: Option<watching::GuidanceDraft>,
    /// The Sessions screen, while it is open (SCREEN-1).
    ///
    /// `None` at rest, on the same footing as the delegate view: it takes every key while it is
    /// open, and the box is not drawn.
    sessions_screen: Option<crate::sessions_screen::SessionsScreen>,
    /// The tasks the person hid in the Sessions screen, which stay hidden while this session lasts.
    sessions_screen_hidden: std::collections::HashSet<String>,
    /// What the Sessions screen was asked for over a running turn, and the person answered `y` to
    /// stopping the turn for, until the turn has ended (SCREEN-15).
    after_the_turn: Option<crate::sessions_screen::Effect>,
    /// What each command this session ran printed, oldest first.
    ///
    /// Held here rather than on the entry that ran it, because the view lists them across the
    /// whole session the way it lists delegates, and an entry is the wrong place to look for the
    /// third command when the second one scrolled away.
    outputs: Vec<Output>,
    /// Where the rows of the turn in flight, or of the last one, begin in `outputs`.
    ///
    /// The jobs the hint line counts and `/status` lists are the rows from here on. A job's row can
    /// come before it and still be reported on: a kept job stopped between turns has its finish
    /// told in the next turn (RUN-27).
    jobs_from: usize,
    /// Every question asked beside the work this session, oldest first.
    ///
    /// Held here rather than in the transcript, because none of it is in the conversation: an
    /// aside drawn among the turn's own lines would read as an exchange the planner had, and the
    /// planner has read neither half of it.
    asides: Vec<Aside>,
    /// The conversation as the running turn last sent it, for a `/btw` typed beside the turn to be
    /// asked over (CMD-8). Replaced at each request the turn makes and dropped when a turn begins.
    fork: Option<bravebot_agent::aside::Fork>,
    /// The file decisions the running turn answers into, shared with it, so a question asked
    /// beside the turn reads the map the turn is using and writes none of its own back (CMD-8).
    turn_files: Option<bravebot_core::file_authority::FileAuthority>,
    /// The question being answered beside the running turn, if there is one (CMD-8).
    aside_flight: Option<watching::AsideFlight>,
    /// Where the turn's own view was when somebody went to look at a delegate.
    ///
    /// Held rather than recomputed, so coming back puts them where they were reading instead of
    /// at the end of a transcript that has moved on while they were away.
    held_view: Option<u16>,
    /// The search over the prompt history, while it is open.
    ///
    /// `None` at rest, on the same footing as the scroller: a mode is what decides whether a
    /// letter typed is a letter in the box or one narrowing a list.
    history_search: Option<crate::history_search::Search>,
    /// The picker `/config`, `/theme` or `/effort` opened while a turn was running, or that was
    /// still open when it ended.
    ///
    /// A mode on the same footing as the search: while one is open it takes every key and is drawn
    /// over the frame. At rest the same pickers are loops of their own and leave this `None`.
    picking: Option<crate::picking::Picking>,
    /// What the picker last closed on, until the loop that can carry it out has done so.
    ///
    /// The key handler only has the session, and what a pick changes may live elsewhere: the
    /// saved theme, and for a later pick the configuration.
    picked: Option<crate::picking::Picked>,
    /// What the last frame laid the transcript out to.
    pub laid: Laid,
    /// How many lines of results are held for expansion across the session, so what a long
    /// session keeps is bounded.
    expandable_lines: usize,
    /// What this platform can confine a process to, reported so the user knows what it offers.
    ///
    /// Not a boundary this session is inside: it confines a process running code we did not write,
    /// and the session starts none of those. The words the screen draws say so.
    ///
    /// The platform's level alone: the sandbox mode is [`Session::sandbox_mode`], and the two are put
    /// together where they are drawn, so `/sandbox` changes what the screen says.
    pub confinement: String,
    /// Whether this kernel leaves every unix socket that has a path reachable from a confined
    /// stage, which the opening screen and `/status` say under `workspace-write` (SANDBOX-3). Read at
    /// start-up with the confinement above, since the kernel does not change while the session runs.
    pub sockets_with_a_path_reachable: bool,
    /// The sandbox mode programs `run` starts are held to, and who chose it (SANDBOX-22).
    ///
    /// Held here and not read from `bravebot_config::sandbox::in_force`, which is what start-up
    /// settled and cannot change: `/sandbox` moves this, and every turn is built from it.
    sandbox: crate::sandbox_command::Sandboxed,
    /// The mode above, as a handle a running turn reads at each call, so `/sandbox` typed while it
    /// runs applies to what it starts after that (SANDBOX-22). Moved only with `sandbox`, by
    /// [`Session::set_sandbox_mode`] and [`Session::with_sandbox`].
    live_sandbox: bravebot_agent::LiveSandbox,
    interface_layout: crate::layout::Layout,
    bots: crate::bots_pane::State,
    without_a_session: bool,
    /// The bot this session was started as, when it was. Absent for every other session, including
    /// a fork of a bot's conversation.
    bot: Option<String>,
    /// A consolidation the last compaction owes, sent before a queued line (BOT-16).
    consolidation_owed: bool,
    /// A carry-over the migration owes, sent after the next turn that ends without a compaction.
    carry_over_owed: bool,
    /// Set when a consolidation ends, and taken by the next choice of what to send, so that
    /// choice leaves an owed carry-over where it is. The consolidating flag is already clear
    /// by then: recording the finished turn clears it before the choice is made.
    carry_over_skipped: bool,
    /// The turn in flight is the consolidation, so its end sends nothing further.
    consolidating: bool,
    /// The map the open session holds, so the memory view can ask the standing the run asks.
    /// Absent when no session is open.
    memory_map: Option<TrustStore>,
    /// A bot the panes asked to open, taken by the loop that owns the phase.
    bot_open: Option<crate::state::bots::BotOpen>,
    /// Archiving the bot this session is ends it and returns to the list.
    return_to_the_list: bool,
    /// Folders a typed `/cd` confirmed in this run. Shared across the sessions of the run.
    confirmed_cd: Rc<RefCell<Vec<std::path::PathBuf>>>,
    /// The workspace from before this session moved into a bot's folder. A later `/cd` is not this.
    before_the_bot: Option<bravebot_agent::Workspace>,
    /// The model the bot's definition last put in force. Cleared when that model leaves, so a later
    /// pick is left alone.
    model_from_the_definition: Option<String>,
    /// The MCP servers this session started, which is what makes the confinement above one it is
    /// using rather than one it has on offer.
    pub servers: Servers,
    /// The language servers this session has started, which the turns' servers report to and the
    /// info panel reads.
    language_servers: bravebot_agent::lsp::Roster,
    /// The background jobs the session keeps between its turns, where it does (RUN-15).
    ///
    /// `None` until the interface that owns the session says it keeps them, which an incognito
    /// session never does: there a job still ends with the turn that started it. Dropping the
    /// value kills whatever is running, so the session ending or being cleared ends them.
    kept_jobs: Option<bravebot_agent::tools::SessionJobs>,
    /// Whether the `suggestions` setting is on for this session (INPUT-43).
    suggesting: bool,
    /// The next prompt the model proposed, drawn in the empty box until a key takes or drops it.
    suggestion: Option<String>,
    /// How much this session asks before it acts, which one key cycles.
    ///
    /// Not persisted, like `shell` and unlike the trust map: a mode is a standing answer somebody
    /// gave while watching a particular piece of work, and a resumed session is a different sitting.
    /// Coming back tomorrow into a session that had stopped asking about writes, with nothing on
    /// screen having been chosen today, is the wrong way for this to be wrong.
    permission_mode: bravebot_agent::LiveMode,
    /// Whether the fourth rung is on the ladder above. True until a settings layer wrote
    /// `permissions.bypassUnreachable`, and never true again after that.
    bypass_reachable: bool,
    /// Whether `--dangerously-skip-permissions` opened the session in bypass. Fixed for the
    /// session: it comes from the command line, and decides whether leaving bypass is named.
    began_in_bypass: bool,
    /// What the configuration says about the tier, drawn beside the confinement on the opening
    /// screen.
    ///
    /// The configuration rather than a request, because a key that is held may still be refused,
    /// so holding one would not settle the tier. See [`crate::status::configured_tier`]. What was
    /// actually sent is settled by the first turn.
    pub tier: String,
    /// How many turns have been submitted, which picks the indicator's word.
    pub turns: usize,
    turn_history: Vec<bravebot_session::sessions::StoredTurn>,
    prompt_at: Option<usize>,
    /// What the turn in flight put in the prompt history, for a stop to take back out. More than one
    /// where queued prompts went together as one turn.
    recall: Vec<crate::history::Ticket>,
    turn_places: std::collections::BTreeMap<usize, usize>,
    /// Task lists whose recorded turn has no known transcript boundary.
    unplaced_todos: std::collections::BTreeMap<usize, Vec<bravebot_core::todo::Row>>,
    /// Tokens spent across the whole session.
    pub tokens: u64,
    /// How many of [`Session::tokens`] the model read and how many it wrote, for the charges that
    /// reported the split. A charge that did not is in the total and in neither of these.
    split: bravebot_session::sessions::Split,
    /// What each turn cost, by turn number, and what was spent before the first turn under zero.
    ///
    /// The session total answers "what has this cost me"; this answers "where did it go", which is
    /// the question when one turn spent most of it. A total alone cannot distinguish a session of
    /// twenty even turns from one turn that ran away, and those want different fixes.
    ///
    /// Zero is the leading entry, and holds what an aside or a run asked for as the first thing a
    /// session did cost. Those are charged somewhere rather than nowhere because they are in the
    /// total either way, and a breakdown that does not add up to the total answers neither
    /// question. See [`Session::end_aside`].
    spend: std::collections::BTreeMap<usize, u64>,
    /// Where each turn's wall clock went, by turn number.
    ///
    /// Kept beside [`Session::spend`] and written down with it. Tokens say what a turn cost the
    /// endpoint; this says what it cost the person, split so the two things a person can act on are
    /// separable from the one they cannot: what was spent waiting on them, and what was spent
    /// waiting on the model.
    timing: std::collections::BTreeMap<usize, bravebot_agent::timing::Timing>,
    /// Each completed planner request attributed to the service and model it was sent to
    /// (SESSION-42), oldest first.
    attributed: Vec<bravebot_agent::outcome::Served>,
    /// How large the last request was, and the budget it is compacted at.
    ///
    /// Not the same figure as [`Session::tokens`], which adds every round of every turn together
    /// and so says what the session has cost. This says how full the context is now.
    occupancy: Occupancy,
    /// What the last turn actually asked for, and what the server answered with.
    ///
    /// `None` until a turn has run, which is the honest reading: whether premium is in use is not a
    /// fact about the configuration, it is a fact about a request, and before the first one there is
    /// nothing to report. Reporting the build's premium host instead said "premium configured" for a
    /// whole session that never presented a key.
    ///
    /// Both halves, because the interesting case is when they differ: the endpoint answers a model
    /// name it will not serve by substituting a weaker one rather than by failing, so a session can
    /// ask for Opus all day and be answered by something else with nothing said. The asked-for half
    /// is a name rather than an optional one: every turn asks for something, whether a person picked
    /// it or the settings file did.
    served: Option<(String, String)>,
    /// The model an earlier process recorded as having answered, for a session picked up from its
    /// record. Read by [`Session::served_model`] only until a turn here sets [`Session::served`],
    /// so a save before the first turn writes back what the record already says rather than
    /// no model, which reads as a record written before the model was kept.
    recorded_model: Option<String>,
    /// Whether the two halves of [`Session::served`] are names from one roster.
    ///
    /// False where the request named an opaque handle standing for a model rather than a model, since
    /// the reply then names something different every time and nothing is wrong. Recorded by the
    /// caller, which knows which backend answered, rather than inferred from how a name is spelled.
    served_names_are_comparable: bool,
    /// Whether the last turn actually presented the premium key.
    ///
    /// `None` until a turn has run. Observed rather than derived from the configuration, which is
    /// the same reasoning as [`Session::served`]: whether premium is in use is a fact about a
    /// request, and every build knows a premium host whether or not one is ever reached.
    premium: Option<bool>,
    /// How much of the last turn's prompt the backend served out of its own cache.
    ///
    /// `None` until a turn has run, and `None` for a session restored from a record: this is not
    /// kept there, so a resumed session says nothing about a cache rather than repeating what the
    /// run before it measured.
    ///
    /// The last turn rather than the session, which is the figure worth reading. Caching is a
    /// property of a request, and a total over a session that compacted part way through mixes the
    /// turns whose prefix survived with the turns whose prefix was rewritten and averages away the
    /// only thing the number is for.
    cached: Option<bravebot_aichat::protocol::Cached>,
    /// Prompt tokens behind [`Session::cached`], for its hit rate.
    cached_prompt_tokens: Option<u64>,
    /// Prompts already sent, for recall with the arrow keys.
    pub history: crate::history::History,
    /// What the mouse is sweeping over, or what it last swept over.
    ///
    /// Kept after the button comes up, so a user can see what they copied rather than watching
    /// it vanish at the moment it is taken.
    pub selection: Option<crate::select::Selection>,
    /// The last press of the left button, which says whether the next one is a double click.
    pub last_click: Option<crate::select::Click>,
    /// Whether the click that began the run [`Session::last_click`] belongs to acted on a target, so
    /// that the presses that follow it on the same cell begin nothing (MOUSE-50).
    pub(crate) click_acted: bool,
    /// What the last press of the left button stood on, which the release must find under it for the
    /// two to be one click (MOUSE-50).
    pub(crate) pressed_on: Option<targets::Pressed>,
    /// How many times the plan has been replaced or dropped, which a press on a row of it is held to.
    plan_generation: u64,
    /// A click on a path that waits to see whether it is the first of a double click, with when it
    /// was made (MOUSE-42).
    pub(crate) pending_click: Option<(std::time::Instant, crate::text_links::PathRef)>,
    /// How much the last copy took, until the next click or the next prompt.
    pub copied: Option<usize>,
    /// The pane the last copy was taken from, where the notice names it (MOUSE-39).
    copied_from: Option<crate::select::Pane>,
    /// What the turn that just finished cost, until the next one starts.
    ///
    /// The spinner going out is how the end of a turn used to be announced, and an announcement
    /// made by something disappearing is one nobody reads. It matters most for the turn that ends
    /// on a sentence like "now let me look at the dispatch code": the model asked for no tool, so
    /// the turn was over, and the only thing that said so was a line that was no longer there.
    ///
    /// `None` before the first turn, so a fresh session says nothing rather than claiming a turn
    /// that has not happened.
    pub finished: Option<Finished>,
    /// Whether the last press took a line out of the box rather than ending the session.
    ///
    /// The hint saying which key ends it hangs on this. It lives for exactly one press, because it
    /// answers the press just made and the next press is the answer to it.
    pub cleared_by_interrupt: bool,
    /// Whether an interrupt on an idle session has already offered the way out.
    ///
    /// The bottom rung of the interrupt ladder ends the session, and a bare interrupt is a single
    /// byte another program can write into the terminal: the editor that activates a virtualenv
    /// writes one before the line it types (#403). One byte must not end a session, so the first
    /// press offers and the second leaves.
    ///
    /// Unlike [`Self::cleared_by_interrupt`] this outlives the press that set it, since the second
    /// press is what reads it. Cleared by any key that is not itself an interrupt, so a person who
    /// went off and did something else is asked again rather than leaving on one press later.
    pub offered_to_leave: bool,
    /// Whether the turn in flight began on a line the person typed that is only `exit` or `quit`
    /// (CMD-2).
    ///
    /// Those words leave in other terminal agents and are a prompt here, so the row under the box
    /// says the line went to the model and which keys stop the turn and leave. Set from the person's
    /// own line by the two calls that take one from the box or the queue, and cleared by every turn
    /// that begins, so the next one is judged on its own. Read only while the turn runs.
    pub leave_word_sent: bool,
    /// Whether the turn in flight began on a line the person typed that is a command which takes no
    /// argument, followed by words (CMD-2).
    ///
    /// Such a line is a prompt, and the row under the box says so, since the person may have meant
    /// the command. Set and cleared in the same places as `leave_word_sent`, from the same line.
    pub command_sent_as_prompt: bool,
    /// Whether the key being answered arrived on its own rather than in a run with others.
    ///
    /// Set from the reader before each key is dispatched, and `true` on a session nobody has read
    /// input into yet, which is what a test constructing one by hand gets. Only the rung that ends
    /// the session asks: a run of two or more events was available in the same instant, so `\x03\x03`
    /// in one write is two key events rather than the two presses that gesture asks for.
    pub key_arrived_alone: bool,
    /// Whether the next frame is to be preceded by giving the terminal's modes back and asking for
    /// them again, and drawn in full, which `/redraw` sets (CMD-33).
    ///
    /// A terminal that was reset or cleared from outside forgets what the interface asked for, such
    /// as the alternate screen, mouse reports, bracketed paste and focus reports, and shows nothing
    /// where the next frame leaves a cell unchanged. No event reports it, so only a person's own
    /// request repairs it.
    pub retake_terminal: bool,
    /// Whether there was a picture on the clipboard when it was last looked at.
    ///
    /// Only ever a hint on screen, so a stale answer costs a line that is briefly wrong and nothing
    /// else. Looked at when the terminal regains focus, which is when somebody has just been
    /// somewhere else copying something, and cleared by a paste, since carrying on saying it after
    /// the picture is in the prompt is nagging.
    pub image_on_clipboard: bool,
    /// Tokens the model has written during the turn in flight.
    ///
    /// Reset when a turn starts, since it measures the reply being written now. The session total
    /// lives in `tokens` and accumulates instead.
    pub written: u64,
    /// Latest cumulative usage, charged when this turn ends.
    progress: bravebot_agent::Spent,
    /// The task list for the turn in flight, as the model last reported it.
    ///
    /// Already shaped and released: these rows came out of the kernel's render gate, so drawing
    /// them decides nothing and needs no label. Cleared when a turn starts, so one turn's plan
    /// never appears beneath another's work.
    pub todos: Vec<bravebot_core::todo::Row>,
    /// The last list the turn in flight reported that had rows, which an empty report leaves
    /// standing. Cleared with `todos`.
    reported: Vec<bravebot_core::todo::Row>,
    /// The tasks of the plan, by place in it, that a click on their mark opened to the whole of their
    /// words (MOUSE-32). Cleared when a report replaces the plan and when it is dropped.
    plan_detail: std::collections::BTreeSet<usize>,
    /// What the turn in flight is waiting on, when it is waiting on the model.
    ///
    /// Cleared between turns. `None` before the first request goes out, which is the only
    /// moment the generic word is all there is to say.
    pub phase: Option<Phase>,
    /// When the phase in force was announced, which a request waiting to be sent again counts its
    /// pause from.
    phase_since: Option<Instant>,
    /// How many lines the check in flight was given, while one is in flight.
    ///
    /// Separate from [`Session::phase`] because a check is not a phase of the turn: it runs inside
    /// a tool call, the phase the round is in does not change while it runs, and it ends at a
    /// moment of its own. A phase is replaced by the next phase, and the moment this has to stop
    /// being drawn is the moment before a prompt is put up, which no phase is announced at.
    checking: Option<bravebot_core::vetting::Checking>,
    /// The hook holding the turn open, as its moment and program, while one runs (HOOK-8).
    hook: Option<(&'static str, String)>,
    /// The delegate the turn is joining, from the moment the driver starts waiting on it until its
    /// report is in or the next round begins (DELEGATE-17).
    ///
    /// Separate from [`Session::phase`] because no request is in flight: the turn has nothing to
    /// ask the model until the report arrives, so without it the screen names nothing at all for
    /// the whole wait.
    waiting_on: Vec<bravebot_agent::report::DelegateId>,
    /// Whether the request in flight is a `/btw` question asked with no turn running.
    ///
    /// Separate from [`Session::phase`] for the reason a check is: it is not a phase of a turn,
    /// since there is no turn, and the interface that sets it is the one that knows what it asked.
    answering: bool,
    /// The agents this session has started and where each stands, one for each delegate entry of
    /// the transcript and in the same order. The rules for it are
    /// [`bravebot_agent::roster::Roster`]'s, which the desktop bridge uses as well, and
    /// [`Session::sync_delegates`] copies the result onto the entries.
    roster: bravebot_agent::roster::Roster,
    pub(crate) board: Option<(bravebot_core::board::Snapshot, std::time::Instant)>,
    /// The first board row on screen, absent when the board is closed.
    pub(crate) board_top: Option<u16>,
    pub(crate) board_digits: String,
    pub(crate) board_edited: bool,
    pub(crate) board_release: bool,
    pub(crate) board_choice: Option<bravebot_core::board::Retry>,
    pub(crate) confirmed_retry: Option<bravebot_core::board::Retry>,
    /// The points this session can be put back to.
    pub rewind: bravebot_session::rewind::RewindStack,
    /// What the last `/hunks` listed, so a number typed after it names the hunk it was read beside.
    pub hunks_listed: Option<crate::hunks_command::Listed>,
    /// The links the last `/open` listed, in the order it numbered them, so a number typed after it
    /// names the link it was read beside (CMD-30).
    pub(crate) links_listed: Option<Vec<crate::text_links::Target>>,
    /// The issues and pull requests the session has met, in the order first met (PANEL-16).
    references: Vec<bravebot_agent::links::Reference>,
    /// Live voice-to-voice session display state.
    voice: VoiceUi,
    /// Running voice-to-voice worker handle, owned by the session so both the idle loop and the
    /// mid-turn handler can mute or stop it.
    voice_handle: Option<bravebot_voice::VoiceHandle>,
    /// Whether the turn in flight, or the last one, was begun for a task a voice model handed over.
    /// Set by [`Session::start_voice_task`] and cleared by every other beginning of a turn, so
    /// `cancel_task` stops that turn and no other, and a stopped one does not put the voice model's
    /// words back in the box.
    voice_turn: bool,
    /// `cancel_task` calls the voice model made that nothing has answered yet.
    voice_cancels: Vec<String>,
    /// The rules the voice connection is made under. Set from the session's own rules before a
    /// voice session starts, so a `deny` rule that covers the endpoint refuses it (NET-14).
    voice_permissions: bravebot_core::permissions::Permissions,
    /// The gate decisions of the voice connection, written by the voice worker thread and read here.
    voice_trail: std::sync::Arc<std::sync::Mutex<bravebot_session::audit::Trail>>,
    /// How many of the trail's events the transcript has been shown.
    voice_trail_shown: usize,
    /// Voice lines waiting to be written to the stored record, oldest first.
    voice_lines: Vec<bravebot_session::sessions::VoiceLine>,
    /// The provider's id for the running voice session, once it has given one.
    voice_session_id: Option<String>,
    /// The model and voice of a call whose start line is not queued yet. The line waits for the
    /// provider's session id, so the stored start carries it.
    voice_start: Option<(String, String)>,
    /// What the person chose with `/voice model`, `/voice voice` and `/voice provider` in this
    /// session. It ranks above the environment and the settings files for the next voice start and
    /// is kept nowhere.
    voice_chosen: bravebot_config::voice::VoiceSettings,
    /// What starts the browser for an address a click or `/open` named, which says whether it was
    /// started. A test names one that starts nothing.
    pub(crate) opens_an_address: fn(&str) -> bool,
    /// Where the turn in flight began, for the snapshot that rewinds to it.
    ///
    /// Private, because it records what [`Session::begin_turn`] found rather than a figure anybody
    /// may set: a caller that could write it could move the rewind point into the middle of the
    /// turn being undone. Read it with [`Session::turn_start`].
    turn_start: TurnStart,
    /// The tool call in flight, if one is.
    ///
    /// Also in the transcript, where it stays. Kept here as well because the indicator needs
    /// to name it, and scanning back through the transcript for the tail would be a worse way
    /// to answer a question the session already knows the answer to.
    pub running: Option<Activity>,
    /// The token that moves the turn's command in flight to the background, while one can be.
    ///
    /// Held only between the driver offering it and that call finishing, and only for the turn's
    /// own call. Delegates run alongside the turn, so a delegate's call finishing while the turn's
    /// command is running must not take the turn's token with it.
    ///
    /// With the moment it was offered, which is the moment the command started.
    movable: Option<(bravebot_core::cancel::Handoff, Instant)>,
    /// Prompts, commands and command lines typed and sent while a turn was running, in the order
    /// they were typed.
    ///
    /// Not in the transcript: they have not happened. They are drawn under the box as waiting,
    /// and each moves into the transcript at the moment it reaches the planner, whether that is
    /// inside the running turn or as a turn of its own.
    ///
    /// Beside [`Session::pending`] rather than in it, because the shared buffer holds only the
    /// resolved words of the prompts. This keeps what it cannot express: commands and command
    /// lines, the line as typed, what each line named, and the hurried flag. Whether the turn has
    /// taken a prompt and which prompts are held back from it are read from the buffer, never
    /// counted here (INPUT-10, "The queue and the shared buffer are two containers").
    pub queued: Vec<Queued>,
    /// Whether the working state is a turn, rather than a summary, an aside, a plan or a goal check.
    ///
    /// Only a turn is stopped by Ctrl-Enter, since only a turn is what the queue is waiting behind.
    /// The others read their keys through the same handler and have no turn to stop.
    turn_in_flight: bool,
    /// Whether the person has asked for what is running to stop, since the last turn began.
    ///
    /// A turn being stopped takes nothing more at its round boundaries, so a prompt waiting behind
    /// it is not going into it. The rows under the box and the status line read this, and only
    /// while a turn is in flight, which is why the next turn beginning is the one place it goes
    /// down.
    stopping: bool,
    /// Whether the terminal tells Ctrl-Enter from Enter.
    ///
    /// Only the hint under the queue reads it. Where the terminal sends the same thing for both,
    /// a row naming the chord would advertise a key that reaches this program as Enter.
    pub ctrl_enter_arrives: bool,
    /// The loop repeating a prompt, where the person started one.
    ///
    /// Private, because every part of it has to move together: a tick is dispatched, the turn
    /// runs, and only then is the next one armed. A field anybody could set would let the three
    /// disagree, and the disagreement a caller would reach for first is arming a tick while one
    /// is still running.
    ///
    /// Not in [`bravebot_session::sessions::Standing`], so nothing about it is written down. A schedule that
    /// outlived the session that set it would start sending prompts at somebody who resumed a
    /// conversation to read it.
    looping: crate::loops::Loops,
    /// The condition this session is working towards, where the person set one.
    ///
    /// Private for the reason the loop is: the condition, the rounds spent and the last verdict
    /// move together, and a field anybody could set would let a goal send the work back without
    /// having counted the round it spent doing so.
    ///
    /// Not in [`bravebot_session::sessions::Standing`] either. A goal that outlived its session would take a
    /// conversation somebody resumed to read and keep working it, with nothing in the transcript
    /// to say why.
    goal: Option<crate::goals::Running>,
    /// What every turn of this session did, added in order (OPEN-1).
    work: bravebot_agent::Work,
    /// What each tick of a loop did, in the order the ticks ended (LOOP-19).
    ///
    /// Written where a tick's turn ends and read by nothing that decides what a loop does next:
    /// the loops do not take it, and no figure in it is compared with a threshold.
    saturation: bravebot_agent::saturation::Ledger,
    /// The files a resumed session's record says it wrote, whose calls replay without what they
    /// wrote (OPEN-6).
    written_before: Vec<std::path::PathBuf>,
    /// The open loops the last turn ended with, which the person was shown, and those the planner
    /// was last told of (OPEN-3, OPEN-4).
    open_loops: bravebot_agent::open_loops::Told,
    /// The definition the turn about to start was addressed to, from a `/agent` line a person typed.
    ///
    /// Taken by the one turn it was set for, so the next line is the session's own planner again
    /// with no mode to leave (ADDRESS-10). Private, because only [`Session::address`] may set it:
    /// that is what keeps a loop's tick, a goal or a watch from ever carrying one (ADDRESS-3).
    addressing: Option<Addressed>,
    /// The words `--system-prompt` and `--append-system-prompt` named, which every turn of this
    /// session carries, loop ticks and goal rounds included (CLI-19).
    ///
    /// Held as the plain strings they were typed as. A turn reads them off the session, and nothing
    /// stores them in the conversation or the record (INSTR-5).
    system_prompts: bravebot_agent::turn::SystemPrompts,
    /// The definition `--agent` named, which every turn this session starts addresses unless a
    /// `/agent` line addressed another for one turn.
    ///
    /// Separate from `addressing` because that one is taken by the turn it was set for, and this
    /// one is never taken. Set once, before the first turn, by the caller holding the command line
    /// (ADDRESS-3). A turn nobody typed carries it because the person started the session under
    /// it, and nothing a turn produced can set it.
    standing: Option<Addressed>,
    /// Whether the `agent` setting is what chose `standing`, which `/status` says (ADDRESS-13).
    standing_by_setting: bool,
    /// The standing watches this session holds, where a turn armed any.
    ///
    /// Private for the reason the loop and the goal are: a watch is looked at, fires, and has the
    /// gap to its next fire measured from the end of the turn the last one started, and a field
    /// anybody could set would let those three disagree.
    ///
    /// Not in [`bravebot_session::sessions::Standing`] either, and more strongly than the other two: a watch
    /// that outlived its session would start sending prompts at somebody who opened a
    /// conversation to read it, about a file that moved while nobody was here.
    watches: watch::Watches,
    /// What `/schedule` calls with the words after it, the proof a person typed the line, and the
    /// session's directory. A field so a test names one that touches neither the state directory
    /// nor the system scheduler.
    pub(crate) schedule: ScheduleRuns,
    /// The `run-now` runs started from this session that have not answered yet, each read once
    /// per pass of the loop so the box is not held for the length of a run.
    schedule_runs: Vec<std::sync::mpsc::Receiver<bravebot_schedule::Reply>>,
    /// Set when `/init`, `/review` or `/help` hands back its prompt, so the turn that sends it says
    /// the driver wrote it.
    driver_prompt_pending: bool,
    /// The server and the fixed question the person asked, with `/event`, to have the oldest event
    /// of that server read in the next turn (SERVERS-29). Typed by the person, so it is theirs;
    /// taken once by the turn that carries it.
    event_read: Option<(String, bravebot_core::processor::EventQuestion)>,
    /// Which servers have events waiting and how many, as the idle loop last read them from the
    /// servers: an alias and a number each, never a sender and never a word of an event (SERVERS-29).
    /// What the hint line draws.
    events_waiting: Vec<(String, usize)>,
    /// When the idle loop last looked at the servers' pipes, so that it looks at most once in
    /// [`EVENT_LOOK_EVERY`].
    events_looked_at: Option<std::time::Instant>,
    /// The resolved words of the prompts in `queued`, for the turn in flight to take between rounds.
    ///
    /// Shared with the worker rather than sent down a channel, because a queued prompt can be
    /// taken back: a line already posted into a channel is gone, and Up would appear to retrieve
    /// a prompt that then arrived anyway. Both ends holding one buffer makes taking it back mean
    /// what it says.
    ///
    /// Holds a copy of every prompt in `queued` that the turn has not taken, and none of the
    /// commands or command lines. The newest copies are held back from the turn in flight where
    /// Ctrl-Enter began a turn for the prompts it hurried, behind a command, and for what was typed
    /// after the press, because they belong to a later turn: left where the turn reads, it would
    /// take them at its first round boundary ahead of the command. The buffer keeps the held run
    /// itself, so `queued` does not and the two cannot disagree about it. The rest of what `queued`
    /// keeps beside the buffer is in INPUT-10, "The queue and the shared buffer are two
    /// containers".
    pending: crate::remote_confirm::Interjections,
    /// The reply the model is writing right now, as far as it has got.
    ///
    /// Not in the transcript, because it is not a thing that happened yet: it is drawn at the
    /// tail and replaced by the entry the round produces. Keeping it apart is what makes that
    /// handover free of a duplicate, and it is why a session written to disk holds finished
    /// turns rather than a half-finished sentence.
    ///
    /// Held as it arrived. What is drawn from it is [`Session::reply_so_far`], since a model
    /// that has nowhere else to put its working writes it in here.
    streaming: String,
    /// What the model has thought in the round now being written, as far back as is kept.
    ///
    /// Apart from `streaming` and from the transcript: it is no part of the reply, is never
    /// written to the session record or sent in a later request, and goes when the round does. The
    /// end of it only, since a model can think for minutes and every frame draws what is held.
    /// Held whether or not it is being shown, so turning it on mid-round shows what has come so far.
    thinking: String,
    /// What the command running right now has printed, as far as it has got and as far back as is
    /// kept (SHELL-7).
    ///
    /// Apart from the transcript for the reason `streaming` is: it is drawn at the tail and replaced
    /// by the entry the command's result makes, so the handover draws nothing twice. The end of it
    /// only, since a command can print without end and every frame draws what is held. Held as it
    /// arrived, and drawn through the same step as the entry that replaces it.
    command_output: String,
    /// How many lines of what the command printed came before the first of `command_output`.
    command_earlier: usize,
    /// Where in the transcript the commands carried out during the turn in flight put what they
    /// said, oldest first.
    ///
    /// The entries are in the transcript as they are said (CMD-8), so they scroll with the rest of
    /// it. The places are kept because a stopped turn gives its prompt back only where the turn
    /// recorded nothing, and what a command said is not the turn's doing.
    said_while_working: Vec<usize>,
    /// The call the model is writing, named as the model named it, until the round's calls start.
    ///
    /// Beside the spinner rather than in the transcript for the reason the reply taking shape is
    /// kept apart: it is not a thing that happened yet. A service holding an argument back sends
    /// nothing else while the model writes it, so this is what says the session is working and on
    /// what, for as long as a long file takes.
    composing: Option<&'static str>,
    /// Whose work the reports arriving now describe, where it is a delegate's.
    ///
    /// Set by the driver and never worked out here. Delegates report alongside the turn and
    /// alongside each other, so where a line arrived in the sequence says nothing about whose it
    /// is. Nothing outlives a turn here: the driver clears it when a delegate finishes, and a
    /// delegate cannot outlive the turn that started it.
    attributed_to: Option<bravebot_agent::report::DelegateId>,
    /// Answers the user has already given this session, keyed by the question.
    ///
    /// A repeated question is answered from here rather than put to them again, since a planner
    /// that loops back over the same decision should not make the user restate it. The memo is the
    /// one every front end keeps; which session it belongs to is this interface's to say, and
    /// the key is trusted text by the time it reaches here.
    pub answers: bravebot_core::ask::AnswerMemo,
    /// Pictures pasted into the line being typed, each with the text standing in for it.
    ///
    /// The marker is the handle. A paste writes `[Image #1]` where the caret was and the picture
    /// travels wherever that text travels, so deleting the marker is how a picture is taken back
    /// and recalling an older prompt leaves none of them behind. Nothing here is pruned as the line
    /// is edited: the line is the record, and this is read against it whenever the answer matters.
    pasted: Vec<AttachedImage>,
    /// A drawn thumbnail for each staged picture that could be drawn, by the marker in the line.
    ///
    /// Display only: nothing here is sent anywhere. Held apart from [`AttachedImage`] because a
    /// drawable picture is neither comparable nor cloneable the way the bytes it came from are.
    /// Emptied when the line is sent. A line that returns to the box after a stopped turn or an
    /// unqueue has them made again from the staged pictures.
    previews: Vec<(String, crate::preview::Preview)>,
    /// The pictures the line carried when it was sent.
    ///
    /// Settled by [`Session::submit`] alongside `sent`, and for the same reason: that is the
    /// moment the line stops changing.
    sent_pasted: Vec<AttachedImage>,
    /// Paragraphs pasted into the line, each with the marker standing in for it.
    ///
    /// Kept for the life of the session rather than settled and cleared the way pictures are. A
    /// marker with nothing behind it costs a picture and leaves the words; here the marker *is* the
    /// words, so a prompt recalled out of the history with one in it would send the placeholder in
    /// place of everything the user pasted, and they would have no way to tell. Numbers are never
    /// reused, so a marker means one thing for as long as the session lasts.
    pasted_text: Vec<PastedText>,
    /// Where the names of the turn in flight are read from. Nothing for a turn the driver began from
    /// its own sentences.
    turn_names: NamesFrom,
    /// Whether history is written to disk.
    ///
    /// Off by default so constructing a session does no I/O: a test would otherwise read and
    /// write the developer's own history, and one that ran twice would see the first run's
    /// prompts. The real session turns it on with [`Session::with_stored_history`].
    persist: bool,
    /// Whether Tip of the Day is shown on the opening screen.
    ///
    /// Off by default, like `persist`: the tip is chosen by the UTC day, so a session that drew
    /// it would show different text on different days and a test that counts or searches the
    /// screen would fail on the days whose tip holds the text. The real session sets it from the
    /// `tipOfTheDay` setting (on unless the person turned it off) when it starts.
    tip_of_the_day: bool,
    /// Notes already said once, so a standing condition is not repeated every turn.
    ///
    /// Skills and standing instructions are looked for afresh each turn, which is what lets one
    /// written mid-session take effect. The reasons a file was left out therefore recur every
    /// turn as well, and saying them each time would bury the work in a condition the user
    /// already knows about and cannot fix from here.
    said: Vec<String>,
    /// When the turn in flight started. `None` when idle.
    ///
    /// An `Instant` rather than a stored elapsed value so the display advances between redraws
    /// without anything having to tick it.
    started: Option<Instant>,
    /// The effective model in force, or `None` to use the configured default.
    ///
    /// Synchronized from `session_model`, `project_model`, and `base_model` in precedence order
    /// (`session > project > global`).
    model: Option<String>,
    /// The global/configured/CLI model layer, or `None` for the configured default.
    base_model: Option<String>,
    /// The project-level model override (`/model project`), if set.
    project_model: Option<String>,
    /// Whether the project has a saved model pick that was set aside or refused, so that the
    /// configured model answers below the session layer and the global layer does not show through
    /// (BACKEND-47).
    project_model_set_aside: bool,
    /// The session-only model override (`/model session`), if set. Recorded nowhere.
    session_model: Option<String>,
    /// The model the turn in flight was begun with.
    ///
    /// `/model` is carried out while a turn runs and changes `model` for the turn after, so what the
    /// turn is checked against when it ends has to be what it was sent with.
    turn_model: Option<String>,
    /// The name the configuration gives each Bedrock model, by request name, for the panel to draw
    /// `model` by. Empty where no account is configured.
    model_labels: Vec<(String, String)>,
    /// The effective effort level in force, or `None` to leave the service its own default.
    ///
    /// Synchronized from `session_effort`, `project_effort`, and `base_effort` in precedence order
    /// (`session > project > global`).
    effort: Option<Effort>,
    /// The global/settings/CLI effort layer.
    base_effort: Option<Effort>,
    /// The project-level effort choice (`/effort project`), if made (`Some(None)` means the project
    /// explicitly sends no level).
    project_effort: Option<Option<Effort>>,
    /// Whether the command line named the model (`--model`), which holds saved picks off for the
    /// run (CLI-31). A directory change reads no project pick then.
    model_named: bool,
    /// Whether the command line named the level (`--effort`), on the same footing.
    effort_named: bool,
    /// The session-only effort override (`/effort session`), if set (`Some(None)` means explicitly
    /// no level for this session). Recorded nowhere.
    session_effort: Option<Option<Effort>>,
    /// Whether the model in force reads the effort level, as its roster row stated.
    ///
    /// True until a listing says otherwise, so a session that has never reached one sends what the
    /// person asked for rather than withholding it on a fact nobody established.
    model_reads_effort: bool,
    /// Whether the model in force is recorded as refusing the cache breakpoints, so that its
    /// requests carry none (BACKEND-27). Noted at the end of each turn and run, and on a pick.
    breakpoints_given_up: bool,
    /// The models the person was told the service refused the tier for, so it is said once each
    /// (BACKEND-82).
    service_tier_told: Vec<String>,
    /// The lookup that settles the budget of the model the session opened on, while its answer is
    /// still on the way (BACKEND-64).
    awaited_listing: Option<accounts::AwaitedListing>,
    /// Whether the model in force is one of the ChatGPT account's, as the configuration names it.
    ///
    /// What decides whether the level a turn sends is the one chosen or the one the session began
    /// with, since the account is sent one level for a whole session, or none where its model has
    /// refused a level.
    model_is_account: bool,
    /// What this session carries into its requests to the ChatGPT account: the identifier they carry
    /// and the effort level the session began with
    /// ([CHATGPT-10](../../../docs/specs/chatgpt-sign-in.md#CHATGPT-10)).
    ///
    /// Begun with the session, once its level is settled, and again where a new one begins, with
    /// `/clear` or a handoff, at the level then chosen. A session picked up with `/resume` is a new
    /// `Session`, so it begins one too, and nothing of it is written to the record. `/branch` moves
    /// onto a copy of the conversation in this same session, so the copy goes on with the identifier
    /// its source had, and the source is not asked anything more.
    account: bravebot_agent::chatgpt::AccountSession,
    /// The model `/advisor` named for this session's planner to consult, resolved.
    ///
    /// Kept for the session only: the `advisorModel` setting is the saved route, and a turn that
    /// finds none here leaves it to that.
    advisor: Option<String>,
    /// The image-generation model `/image-model` chose for this session, or `Some("")` when
    /// `/image-model off` turned it off for this session. `None` inherits `config.image_model()`.
    image_model: Option<String>,
    /// The named option set `/variant` picked for the model in force, which each request carries
    /// as the model's `options` are (BACKEND-45).
    ///
    /// Kept for the session only, as `advisor` is: a name is looked up in whichever model is in
    /// force when a request is built, so one the model lacks adds nothing.
    variant: Option<String>,
    /// The most tokens this session may spend before a turn asks, shared with the turns it starts so
    /// a figure typed at `/limit` reaches one already running.
    ///
    /// Kept for the session only: the `limit` setting is the saved route.
    spend_limit: bravebot_agent::SpendLimit,
    /// The built-in output style `/style` chose, which opens the system prompt of each turn.
    ///
    /// Kept for the session only, as `advisor` is.
    style: Option<bravebot_agent::styles::Style>,
    /// The skill `/mode` put in force, which every turn applies until it is left (SKILL-21).
    ///
    /// The name alone: each turn reads the skill again, so a file that moved or is no longer
    /// trusted is not applied from what was read when the mode was chosen. Recorded with the
    /// session, so a resume puts it back.
    skill_mode: Option<String>,
    /// The names of the project's styles the trust map vouched for when `/style` was last typed.
    ///
    /// A pick of one of them is taken on this list, and the turn reads the file again under its own
    /// map (INSTR-12), so a name that has gone stale costs a notice and no more.
    project_styles: Vec<String>,
    /// Whether `project_styles` has been read since the line last held something other than `/style`.
    project_styles_read: bool,
    /// Which offered command is under the cursor while one is being typed.
    ///
    /// An index into what [`Session::offered`] returns for the current input rather than a copy of
    /// the list, because the list is a function of the input and keeping a second copy in step with
    /// it is the way the two come to disagree. Clamped when it is read, since typing another letter
    /// can shorten the list under a cursor that was further down.
    completion: usize,
    /// The directory a file reference is completed against.
    ///
    /// Empty by default so constructing a session reads no directory: a test would otherwise offer
    /// whatever happened to be in the process's working directory. The real session names it with
    /// [`Session::in_workspace`].
    workspace: std::path::PathBuf,
    /// The open references, so `@` offers their aliases (REFER-6).
    reference_sources: Vec<(String, std::path::PathBuf)>,
    /// The workspace a file named with `@` is surveyed in before the line is sent (NAME-9).
    ///
    /// A clone of the one the session works in, said again wherever the references are. `None`
    /// where nothing named it, which surveys nothing, so constructing a session reads no file.
    named_in: Option<bravebot_agent::Workspace>,
    /// The skills a turn would advertise, held while a slash word is being typed.
    ///
    /// Resolved as one starts and let go once it ends, so a skill written mid-session is offered
    /// the next time, and constructing a session reads no directory.
    skills: Option<Vec<crate::skills::Skill>>,
    /// The past sessions of this directory an `@` could name, held while a reference is typed.
    ///
    /// Held and let go as [`Session::skills`] are, so that offering the list reads no directory
    /// per frame and constructing a session reads none at all.
    past_sessions: Option<Vec<bravebot_mentions::Entry>>,
    /// The definitions an `@` could address the message to, held while a reference is typed, as
    /// [`Session::past_sessions`] are.
    definitions_offered: Option<Vec<bravebot_mentions::Entry>>,
    /// The definition picked from that list for the line in the box, until the line is sent or the
    /// marker the pick wrote is taken out of it. Staged as a dropped file is (DROP-6): it lives
    /// beside the line and the line says it stands.
    pick: Option<completion::Pick>,
    /// What [`Session::offered`] last answered, so a frame and the callers behind a key press ask
    /// the disk once between them.
    offered_memo: Kept<completion::OfferedFor>,
    /// Raised whenever the skills or sessions held change, which are part of what is offered.
    offered_epoch: u64,
    /// Files dropped on the box, by the marker standing for each in the line.
    ///
    /// Kept until the line is sent, and read back out of the line at that point rather than sent
    /// wholesale: deleting a marker is how a user takes an attachment off, and it has to be, since
    /// the marker is the only thing they can see to delete.
    attached: Vec<Attached>,
    /// The attachments the line carried when it was sent.
    ///
    /// Settled by [`Session::submit`], because that is the moment the line stops changing, and
    /// read by the caller building the task after the box has already been cleared.
    sent: Vec<Attached>,
    /// How many attachments this session has made, so a marker is never reused.
    ///
    /// Counts up rather than indexing the list. Renumbering the rest when one is deleted would
    /// change the marker sitting in the line the user is looking at.
    attachments_made: usize,
}

/// The MCP servers a session was started with (SERVERS-14), settled before its screen is drawn.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Servers {
    /// The alias of each server that started and completed its handshake, in order.
    pub started: Vec<String>,
    /// Whether one of them is a process this session confined, which a remote one is not.
    pub confined: bool,
    /// Why each requested server that is not among them is absent, said on the opening screen.
    pub notes: Vec<String>,
    /// The servers themselves, with their lists, for each turn to settle and call.
    pub session: Option<bravebot_agent::mcp::Session>,
    /// The aliases `/mcp disable` turned off for this session. `/mcp reconnect` with no alias
    /// leaves them off, and one named starts it again (SERVERS-19).
    pub disabled: Vec<String>,
}

impl Servers {
    /// The aliases of the started servers whose tools the person has not declined, in the order they
    /// started (PANEL-14).
    ///
    /// A server whose list was put to the person and refused is running and offers the model
    /// nothing for the rest of the session, so the info panel leaves it out. One nobody has been
    /// asked about yet is in, since its list is put to the person before the next turn plans.
    pub fn offered(&self) -> Vec<String> {
        let offering = self
            .session
            .as_ref()
            .map(bravebot_agent::mcp::Session::offering)
            .unwrap_or_default();
        leaving_out_the_declined(&self.started, &offering)
    }
}

/// `started`, without the aliases `offering` says the person declined the tools of.
fn leaving_out_the_declined(
    started: &[String],
    offering: &[(String, bravebot_agent::mcp::Offering)],
) -> Vec<String> {
    started
        .iter()
        .filter(|alias| {
            !offering.iter().any(|(held, how)| {
                held == *alias && *how == bravebot_agent::mcp::Offering::Declined
            })
        })
        .cloned()
        .collect()
}

/// What `/memory` says of one memory standing as `standing` does, which for a listing is the
/// listing's own and for a refused command is what the command found (MEMORY-12, MEMORY-17).
fn standing_line(
    memory: &bravebot_agent::memory::Listed,
    standing: bravebot_agent::memory::Standing,
) -> String {
    use bravebot_agent::memory::Standing;
    let name = memory.name.as_str();
    let path = memory.path.display().to_string();
    match (standing, memory.recorded) {
        (Standing::Withheld, true) => {
            t!(memory_withheld_recorded, name = name, path = path)
        }
        (Standing::Withheld, false) => t!(memory_withheld, name = name, path = path),
        (Standing::Withdrawn, _) => t!(memory_withdrawn, name = name, path = path),
        (Standing::NotRead, _) => t!(memory_not_read, name = name, path = path),
        (Standing::Empty, _) => t!(memory_empty, name = name, path = path),
        (Standing::Kept, _) => t!(memory_kept, name = name, path = path),
    }
}

impl Session {
    pub fn new(confinement: impl Into<String>) -> Self {
        let sandbox = crate::sandbox_command::Sandboxed::at_start();
        Self {
            live_sandbox: bravebot_agent::LiveSandbox::new(sandbox.choice.mode),
            sandbox,
            transcript: Entries::default(),
            layout: Kept::default(),
            reply_layout: Kept::default(),
            input: String::new(),
            caret: 0,
            stashed: None,
            shell: false,
            handoff: false,
            enhanced: None,
            link: None,
            handed_over: None,
            shell_private: false,
            shortcuts: false,
            // The box everybody has, until a settings file or a choice says otherwise. A session
            // constructed by a test reads nothing from disk and edits the ordinary way.
            editing: crate::vim::Editing::default(),
            // Asking, until a flag, a recorded choice or a settings key says otherwise. A session
            // constructed by a test reads nothing from disk and asks.
            vetting: false,
            // Quarantine on, until the opening of a new session reads the home setting or the
            // opening of a resumed one reads its record.
            quarantine_off: false,
            bindings: crate::keybindings::Keybindings::default(),
            sessions_keys: crate::sessions_keys::SessionsKeys::default(),
            sessions_keys_refused: Vec::new(),
            keys_disambiguated: true,
            undeliverable_chords: Vec::new(),
            wheel_rows: WHEEL_ROWS,
            mouse: true,
            context_menu: true,
            menu: None,
            menu_taken: None,
            ask_idle: None,
            mode: crate::vim::Mode::default(),
            half_typed: None,
            count: None,
            held_count: None,
            typed_so_far: String::new(),
            last_find: None,
            anchor: None,
            last_selection: None,
            typed_over: Vec::new(),
            typing_over_begins_a_change: false,
            register: None,
            last_kill: None,
            last_change: None,
            undo: std::collections::VecDeque::new(),
            inserting: None,
            ordinary_run_open: false,
            status: Status::Idle,
            show_trail: false,
            show_thinking: false,
            panel: false,
            files: None,
            peek: None,
            panel_width: crate::panel::WIDTH,
            panel_sections: crate::panel::Sections::default(),
            panel_drag: false,
            bar_drag: None,
            words_held: None,
            pressed_on_a_popup: false,
            pick_click: None,
            pointer: None,
            hovering: false,
            hover: None,
            hover_ended: false,
            sweeping: false,
            edge_clock: None,
            caffeinate: Default::default(),
            away: Default::default(),
            prompt_files: None,
            workspace_prompt_files: None,
            model_to_offer: None,
            identity: Identity::default(),
            repository: None,
            scroll: 0,
            scroller: None,
            last_request: None,
            watching: None,
            guidance: None,
            sessions_screen: None,
            sessions_screen_hidden: std::collections::HashSet::new(),
            after_the_turn: None,
            outputs: Vec::new(),
            jobs_from: 0,
            asides: Vec::new(),
            fork: None,
            turn_files: None,
            aside_flight: None,
            held_view: None,
            history_search: None,
            picking: None,
            picked: None,
            laid: Laid::default(),
            confinement: confinement.into(),
            sockets_with_a_path_reachable: false,
            interface_layout: crate::layout::Layout::default(),
            bots: crate::bots_pane::State::default(),
            without_a_session: false,
            bot: None,
            consolidation_owed: false,
            carry_over_owed: false,
            carry_over_skipped: false,
            consolidating: false,
            memory_map: None,
            bot_open: None,
            return_to_the_list: false,
            confirmed_cd: Rc::new(RefCell::new(Vec::new())),
            before_the_bot: None,
            model_from_the_definition: None,
            servers: Servers::default(),
            language_servers: bravebot_agent::lsp::Roster::default(),
            kept_jobs: None,
            suggesting: false,
            suggestion: None,
            // Asking, which is what a session has always done. `starting_in_bypass` moves it; the
            // key reaches bypass from there unless a layer made it unreachable (MODE-5).
            // The key reaches auto in this client, so the plan prompt offers it (MODE-14, AUTO-1).
            permission_mode: bravebot_agent::LiveMode::default().reaching_auto(true),
            bypass_reachable: true,
            began_in_bypass: false,
            // No subscription until a caller says otherwise, which is what a build with no premium
            // host has and what a test that does not care about tiers should see.
            tier: t!(status_no_subscription).to_string(),
            turns: 0,
            turn_history: Vec::new(),
            prompt_at: None,
            recall: Vec::new(),
            turn_places: Default::default(),
            unplaced_todos: Default::default(),
            tokens: 0,
            split: Default::default(),
            spend: std::collections::BTreeMap::new(),
            timing: std::collections::BTreeMap::new(),
            attributed: Vec::new(),
            occupancy: Occupancy::Unmeasured,
            served: None,
            recorded_model: None,
            // Nothing has been served, so nothing has been compared. Set by the first turn.
            served_names_are_comparable: true,
            premium: None,
            cached: None,
            cached_prompt_tokens: None,
            history: crate::history::History::new(),
            selection: None,
            last_click: None,
            click_acted: false,
            pressed_on: None,
            plan_generation: 0,
            pending_click: None,
            copied: None,
            copied_from: None,
            finished: None,
            cleared_by_interrupt: false,
            expandable_lines: 0,
            offered_to_leave: false,
            leave_word_sent: false,
            command_sent_as_prompt: false,
            key_arrived_alone: true,
            retake_terminal: false,
            image_on_clipboard: false,
            written: 0,
            progress: Default::default(),
            todos: Vec::new(),
            plan_detail: Default::default(),
            reported: Vec::new(),
            phase: None,
            phase_since: None,
            checking: None,
            hook: None,
            waiting_on: Vec::new(),
            answering: false,
            roster: bravebot_agent::roster::Roster::new(),
            board: None,
            board_top: None,
            board_digits: String::new(),
            board_edited: false,
            board_release: false,
            board_choice: None,
            confirmed_retry: None,
            running: None,
            movable: None,
            queued: Vec::new(),
            turn_in_flight: false,
            stopping: false,
            ctrl_enter_arrives: false,
            looping: crate::loops::Loops::default(),
            watches: watch::Watches::new(),
            schedule: bravebot_schedule::in_session,
            schedule_runs: Vec::new(),
            driver_prompt_pending: false,
            event_read: None,
            events_waiting: Vec::new(),
            events_looked_at: None,
            goal: None,
            work: bravebot_agent::Work::default(),
            saturation: bravebot_agent::saturation::Ledger::default(),
            written_before: Vec::new(),
            open_loops: Default::default(),
            addressing: None,
            system_prompts: bravebot_agent::turn::SystemPrompts::default(),
            standing: None,
            standing_by_setting: false,
            rewind: Default::default(),
            hunks_listed: None,
            links_listed: None,
            references: Vec::new(),
            voice: VoiceUi::default(),
            voice_handle: None,
            voice_turn: false,
            voice_cancels: Vec::new(),
            voice_permissions: bravebot_core::permissions::Permissions::default(),
            voice_trail: std::sync::Arc::default(),
            voice_trail_shown: 0,
            voice_lines: Vec::new(),
            voice_session_id: None,
            voice_start: None,
            voice_chosen: bravebot_config::voice::VoiceSettings::default(),
            // A unit test that clicks a link must not start the tester's browser; it names an
            // opener of its own to see the address.
            #[cfg(test)]
            opens_an_address: |_| false,
            #[cfg(not(test))]
            opens_an_address: crate::opener::open_address,
            turn_start: TurnStart::default(),
            pending: crate::remote_confirm::Interjections::new(),
            streaming: String::new(),
            thinking: String::new(),
            command_output: String::new(),
            command_earlier: 0,
            said_while_working: Vec::new(),
            composing: None,
            attributed_to: None,
            answers: bravebot_core::ask::AnswerMemo::default(),
            pasted: Vec::new(),
            previews: Vec::new(),
            sent_pasted: Vec::new(),
            pasted_text: Vec::new(),
            turn_names: NamesFrom::nothing(),
            persist: false,
            tip_of_the_day: false,
            said: Vec::new(),
            started: None,
            model: None,
            base_model: None,
            project_model: None,
            project_model_set_aside: false,
            session_model: None,
            turn_model: None,
            model_labels: Vec::new(),
            effort: None,
            base_effort: None,
            project_effort: None,
            model_named: false,
            effort_named: false,
            session_effort: None,
            model_reads_effort: true,
            breakpoints_given_up: false,
            service_tier_told: Vec::new(),
            awaited_listing: None,
            model_is_account: false,
            account: bravebot_agent::chatgpt::AccountSession::begin(),
            advisor: None,
            image_model: None,
            variant: None,
            spend_limit: bravebot_agent::SpendLimit::default(),
            style: None,
            skill_mode: None,
            completion: 0,
            workspace: std::path::PathBuf::new(),
            reference_sources: Vec::new(),
            named_in: None,
            skills: None,
            project_styles: Vec::new(),
            project_styles_read: false,
            past_sessions: None,
            definitions_offered: None,
            pick: None,
            offered_memo: Kept::default(),
            offered_epoch: 0,
            attached: Vec::new(),
            sent: Vec::new(),
            attachments_made: 0,
        }
    }

    /// Complete file references against this directory.
    ///
    /// Separate from [`Session::new`] so listing a directory is a deliberate choice at one call
    /// site rather than a side effect of constructing a session.
    pub fn in_workspace(mut self, root: impl Into<std::path::PathBuf>) -> Self {
        self.workspace = root.into();
        self.history.set_project(self.project());
        self
    }

    /// Offer the aliases of these references after an `@`, and complete inside their directories
    /// (REFER-6). Said again whenever the workspace's open directories change.
    pub fn set_reference_sources(&mut self, sources: Vec<(String, std::path::PathBuf)>) {
        self.reference_sources = sources;
    }

    /// Survey the files a line names with `@` in this workspace before sending it (NAME-9), and
    /// offer the aliases of its references. Said again whenever the workspace's open directories
    /// or root change, in the places that say [`Session::set_reference_sources`].
    pub fn adopt_workspace(&mut self, workspace: &bravebot_agent::Workspace) {
        self.set_reference_sources(workspace.reference_sources());
        self.named_in = Some(workspace.clone());
    }

    /// Complete against somewhere else from now on, the working directory having moved.
    ///
    /// The box has to follow, and not only for convenience: `@` completes to a path that is then
    /// resolved against the working directory, so a list still drawn from the old one would offer
    /// names that name nothing, or worse, name a different file of the same name.
    pub fn now_in_workspace(&mut self, root: impl Into<std::path::PathBuf>) {
        self.workspace = root.into();
        self.history.set_project(self.project());
        // A path of the list `/open` printed names a file of the directory it was listed in, and a
        // number typed here would show the file of that name in this one.
        self.links_listed = None;
    }

    /// How long the turn in flight has been running, or zero when idle.
    pub fn elapsed(&self) -> Duration {
        self.started.map(|t| t.elapsed()).unwrap_or_default()
    }

    /// What the indicator should call what is happening, most specific first.
    ///
    /// A stop asked for is the first answer, then a check in flight, then the call the model is
    /// writing, then the phase it is waiting in. `None` only before the first request goes out,
    /// when there is genuinely nothing to say yet and the turn's own word is all there is.
    fn what_is_happening(&self) -> Option<String> {
        // A stop ahead of everything, because everything else on this row is what the turn is
        // being taken away from. The turn ends once its worker and its delegates return, which can
        // take seconds, and a row still naming the work through that wait reads as a press nobody
        // heard. Every further press finds the same word, which is its answer too: it asks for the
        // stop already underway.
        if self.stopping && self.a_turn_is_running() {
            let running = self.delegates().iter().filter(|d| d.is_running()).count();
            return Some(if running == 0 {
                t!(indicator_stopping).to_string()
            } else {
                t!(indicator_stopping_delegates, count = running)
            });
        }

        // A hook holds the turn open and nothing else on screen says so, so a slow one looks like
        // a slow model (HOOK-8). Ahead of the phases for the reason a check is: the round's own
        // word is the one thing here that is not what the session is waiting on. The moment is
        // the driver's literal and the program is the person's own file, so no byte read out of
        // anything untrusted is drawn.
        if let Some((moment, program)) = &self.hook {
            return Some(t!(
                indicator_hook,
                moment = *moment,
                program = program.as_str()
            ));
        }

        // A check next, and ahead of every phase: it is a whole model call inside the tool call
        // on the row above, so the round's own word is the one thing here that is not what the
        // session is waiting on. With auto-vetting on and a safe verdict no prompt is ever drawn
        // for it either, so without this the two words on that row are the whole of what a person
        // sees for the whole wait.
        if let Some(checking) = self.checking {
            use bravebot_core::vetting::Checking;
            return Some(match checking {
                Checking::Lines(lines) => t!(indicator_checking, lines = lines),
                Checking::Picture => t!(indicator_checking_picture).to_string(),
                Checking::Pdf => t!(indicator_checking_pdf).to_string(),
            });
        }

        // The one call that is not on a line of its own yet. Its argument can take minutes to
        // write, and a service may send nothing at all until it is whole, so the round's own word
        // would leave a person looking at a count that stands still and nothing else. Named by the
        // word its line will carry once it starts, which the turn chose from the same table.
        if let Some(call) = self.composing {
            return Some(t!(indicator_composing, call = call));
        }

        // The turn has asked for everything it needs from the model and is waiting for a delegate
        // to finish. Nothing else on this row says so, and a screen that names nothing while a
        // delegate works reads as a turn that has stopped (DELEGATE-17).
        if !self.waiting_on.is_empty() {
            let named: Vec<String> = self.waiting_on.iter().map(ToString::to_string).collect();
            return Some(t!(
                indicator_waiting_on_delegate,
                delegate = named.join(", ")
            ));
        }

        // A `/btw` question asked with no turn running has no phase of its own and nothing on the
        // lines above it, so the turn's own word would be the only thing naming a wait that is
        // for a question the person typed.
        if self.answering {
            return Some(t!(indicator_answering).to_string());
        }

        // Only the phases that say something a person cannot see elsewhere. Planning is the
        // first call, before any line has appeared, and reconnecting is a pause that looks
        // exactly like thinking and is not: nothing is being worked out and what the model had
        // written has been thrown away.
        //
        // Compacting is one of them too: the request is being summarised, which takes as long as
        // a round and produces nothing to look at, so without a word for it the session looks
        // stuck at the moment it is doing the most.
        //
        // Thinking is not one of them, and neither is the call in flight or the task in hand:
        // both of those are already on their own lines in the transcript above, and repeating
        // the running call here left the spinner reading "Isolated processor(index.html,
        // server.py)…", which is a strange thing for a word beside a spinner to be. What that
        // word is for is showing that the session is alive while the answer takes its time.
        match self.phase {
            // A request waiting to be sent again says when, until the wait is over. The attempt
            // after it is out and has said nothing yet, which the bare word covers.
            Some(Phase::Reconnecting(Some(retry))) => self
                .phase_since
                .and_then(|since| crate::indicator::waiting_to_retry(retry, since, Instant::now()))
                .or_else(|| Some(Phase::Reconnecting(None).word().to_string())),
            Some(phase @ (Phase::Planning | Phase::Reconnecting(None) | Phase::Compacting)) => {
                Some(phase.word().to_string())
            }
            _ => None,
        }
    }

    /// The indicator to show, or `None` when no turn is running.
    ///
    /// Named after whatever is most specific about the moment, so the line answers the question
    /// a waiting user actually has. Falls back to the turn's own word only before anything has
    /// happened at all.
    pub fn indicator(&self) -> Option<crate::indicator::Indicator> {
        (self.status == Status::Working).then(|| {
            let base = crate::indicator::Indicator::new(
                self.turns.saturating_sub(1),
                self.elapsed(),
                self.tokens,
            );
            let base = base.writing(self.written);
            match self.what_is_happening() {
                Some(what) => base.labelled(what),
                None => base,
            }
        })
    }

    /// Record the task list the turn just reported.
    ///
    /// A report with no rows empties the display but not the plan: the session record cannot tell
    /// a turn that emptied its list from one that kept none, so the last list that had rows
    /// stays what the panel shows ([PANEL-10](../../../docs/specs/info-panel.md#PANEL-10)).
    pub fn set_todos(&mut self, rows: Vec<bravebot_core::todo::Row>) {
        if !rows.is_empty() {
            self.reported = rows.clone();
            // The places are those of the list before, and are the places of other tasks in this one.
            self.plan_detail.clear();
            self.plan_generation += 1;
        }
        self.todos = rows;
    }

    /// Hand over the plan the turn ended with, for the entry that closes it.
    fn take_todos(&mut self) -> Vec<bravebot_core::todo::Row> {
        self.plan_generation += 1;
        self.todos.clear();
        std::mem::take(&mut self.reported)
    }

    /// Drop the live list and the plan kept beside it.
    fn forget_todos(&mut self) {
        self.plan_generation += 1;
        self.todos.clear();
        self.reported.clear();
        self.plan_detail.clear();
    }

    /// The tasks of the plan a click opened to the whole of their words, by place in it (MOUSE-32).
    pub fn plan_detail(&self) -> &std::collections::BTreeSet<usize> {
        &self.plan_detail
    }

    /// Whether the task at `task` in the plan is opened to the whole of its words (MOUSE-32).
    pub fn plan_detail_open(&self, task: usize) -> bool {
        self.plan_detail.contains(&task)
    }

    /// Open the task at `task` in the plan to the whole of its words, or close it again.
    ///
    /// A place beyond the plan opens nothing. The places are those of the plan as it stands and are
    /// dropped when it is replaced, so one never names a task the person did not click.
    pub fn toggle_plan_detail(&mut self, task: usize) {
        if task >= self.plan().len() {
            return;
        }
        if !self.plan_detail.remove(&task) {
            self.plan_detail.insert(task);
        }
    }

    /// Restore checkpoint history and warnings that remain after every checkpoint is consumed.
    pub fn restore_rewind(
        &mut self,
        record: &bravebot_session::sessions::Record,
        workspace: &bravebot_agent::Workspace,
        conversation: &bravebot_agent::Conversation,
    ) {
        if record.server_children_may_run() {
            workspace.mark_rewind_gap(bravebot_agent::rewind::CoverageGap::LanguageServer);
        }
        self.restore_rewind_points(record.rewind_points(workspace.root()), conversation);
    }

    /// Put back the points a record was holding, oldest first, into the transcript `conversation`
    /// was just replayed into.
    ///
    /// Each point's place in the transcript is found again here rather than read off the record.
    /// An index into the transcript is a fact about the list one process drew, and a resumed
    /// session draws another: it opens with a line saying it was resumed, and it carries each
    /// turn's trail where the live session carried events.
    ///
    /// New records use the explicit turn positions built during replay, including failed turns
    /// with no planner messages and cancelled turns returned to the editor. Older points use
    /// their conversation boundary, since old records did not record every turn's identity.
    pub fn restore_rewind_points(
        &mut self,
        points: Vec<RewindPoint>,
        conversation: &bravebot_agent::Conversation,
    ) {
        let whole = conversation.recounted().len();
        let mut points = points;
        for point in &mut points {
            let turn_number = point.snapshot.turns + 1;
            if self
                .turn_history
                .iter()
                .any(|turn| turn.number == turn_number && turn.outcome.is_some())
                && let Some(at) = self.turn_places.get(&turn_number)
            {
                point.snapshot.transcript_len = *at;
                continue;
            }
            let theirs =
                bravebot_agent::Conversation::restored(point.snapshot.conversation.clone())
                    .recounted()
                    .len();
            // Legacy messages precede the first explicit turn. Count back from that boundary,
            // so outcome entries in newer turns cannot shift an old rewind point.
            point.snapshot.transcript_len = self
                .turn_history
                .iter()
                .find(|turn| turn.start >= theirs)
                .and_then(|turn| {
                    self.turn_places
                        .get(&turn.number)
                        .map(|at| at.saturating_sub(turn.start - theirs))
                })
                .unwrap_or_else(|| {
                    self.transcript
                        .len()
                        .saturating_sub(whole.saturating_sub(theirs))
                });
        }
        self.rewind = bravebot_session::rewind::RewindStack::of(points);
    }

    /// Begin again with nothing behind you.
    ///
    /// Everything about the exchange goes: the transcript, the turn count, and what it spent. The
    /// trust map is not held here and goes with it, along with the directories opened under it; the
    /// caller asks the trust question again, because this begins a session and every session is
    /// asked.
    ///
    /// What stays is what belongs to the user rather than to the session: the model, the prompt
    /// history, and what the platform can confine. Re-answering those would be the interface
    /// forgetting something it was told once, and none of them is a permission over the workspace.
    ///
    /// Deliberately not touching the input line, so a prompt half-typed when the user cleared is
    /// still there to send.
    pub fn clear(&mut self) {
        // The service ties requests together by this, and a new conversation shares nothing with the
        // one that is gone.
        self.begin_account_session();
        // A new conversation has sent nothing yet, so Up starts from nothing of its own.
        self.history.forget_session();
        self.transcript.clear();
        self.roster.clear();
        self.board = None;
        self.board_top = None;
        self.board_choice = None;
        self.confirmed_retry = None;
        self.board_digits.clear();
        self.board_edited = false;
        self.board_release = false;
        // The edits it listed were in the transcript that is gone (FILES-10).
        self.files = None;
        self.peek = None;
        self.expandable_lines = 0;
        self.last_request = None;
        self.turns = 0;
        self.turn_history.clear();
        self.prompt_at = None;
        self.recall.clear();
        // ASK-8: kept, a question in the new conversation would be answered from the one that was
        // thrown away, and the person asked nothing.
        self.answers.forget();
        self.turn_places.clear();
        self.unplaced_todos.clear();
        self.hunks_listed = None;
        // The replies it listed were in the transcript that is gone.
        self.links_listed = None;
        // A new session has met nothing (SESSION-3).
        self.forget_references();
        // Counts of a transcript that is gone: kept, they would rewind a later turn to a length the
        // new conversation has never reached.
        self.turn_start = TurnStart::default();
        self.tokens = 0;
        self.split = Default::default();
        self.spend_limit.forget_credits();
        self.spend_limit.forget_the_question_ahead();
        self.spend.clear();
        self.timing.clear();
        self.attributed.clear();
        // Goes with the spend rather than staying like the chosen model: it describes the prompt the
        // cleared conversation sent, and the panel prints it beside a cost that is now zero.
        self.cached = None;
        self.cached_prompt_tokens = None;
        self.occupancy = Occupancy::Unmeasured;
        self.written = 0;
        self.progress = Default::default();
        self.forget_todos();
        self.clear_in_progress();
        self.started = None;
        self.scroll = 0;
        self.selection = None;
        self.forget_the_copy();
        self.finished = None;
        self.rewind.close();
        // A standing condition is worth saying once per session, and this is now a new one: the
        // reason a skill was left out applies to the next turn as much as it did to the last.
        self.said.clear();
        // The loop goes with the conversation it was started in. A schedule surviving into a
        // session that knows nothing about it would send a prompt whose context has been thrown
        // away, which is neither what was asked for nor recognisable as a mistake.
        //
        // Said rather than done in silence (LOOP-11): a schedule that stopped sending turns with
        // nothing written about it looks like one that is live and has found nothing. Silent where
        // there was no loop, and after the transcript was emptied, so the line is the new
        // conversation's first.
        match self.looping.stop_all() {
            0 => {}
            1 => self.note(t!(loop_cleared)),
            count => self.note(t!(loop_cleared_all, count = count)),
        }
        // The goal goes the same way, and for a sharper version of the same reason: a condition
        // judged against an exchange that has been thrown away is judged against nothing, and the
        // first turn of the new session would be sent back for failing a test nobody set here.
        //
        // Said rather than done in silence (GOAL-10): a condition that stopped holding the session
        // open with nothing written about it looks like one that was met or never set. Silent where
        // there was no goal, and after the transcript was emptied, so the line is the new
        // conversation's first.
        self.clear_goal();
        // And the watches, for the sharper version of the same reason again: a fire is a sentence
        // this program writes about a file, and one arriving in a conversation that never asked
        // for it has nothing above it to explain itself by.
        //
        // Said rather than done in silence, because a watch that ended in silence is
        // indistinguishable from one that is live and has seen nothing, and telling those two
        // apart is the whole of what a person armed it to learn. The transcript was emptied at
        // the top of this, so the line lands as the new conversation's first. Silent where there
        // were none, so a person who never armed one is not told about a feature every time they
        // type /clear.
        let ended = self.watches.stop_all();
        if ended > 0 {
            self.note(t!(watches_cleared, count = ended));
        }
        // The delegates went with the transcript that held them, so the mode standing over one
        // is standing over nothing. What the commands printed is kept beside the transcript rather
        // than in it, so it is dropped here by name: a conversation nobody remembers leaving its
        // commands openable is the one case the view could show work from a session that is gone.
        self.outputs.clear();
        self.jobs_from = 0;
        // The jobs of the conversation that is gone are ended with it, by dropping the set that
        // held them (RUN-15). A new set is the new conversation's, and names start again.
        if self.kept_jobs.is_some() {
            self.kept_jobs = Some(bravebot_agent::tools::SessionJobs::new());
        }
        // An aside is a question about a particular exchange, asked over a copy of it. The
        // exchange is gone, so the question no longer has anything to be about, and a row that
        // outlived it would offer an answer to a conversation nobody can read.
        self.asides.clear();
        // And a question still out beside a turn that has ended, whose answer would arrive as a
        // row of the conversation that replaced the one it was about.
        self.stop_aside_beside_a_turn();
        self.aside_flight = None;
        self.watching = None;
        self.guidance = None;
        self.held_view = None;
        self.sessions_screen = None;
        self.after_the_turn = None;
    }

    /// The task list each turn finished with, by turn number, for writing the session down.
    ///
    /// Known turns keep their lists in the transcript. Legacy lists without a known boundary
    /// are kept separately so saving preserves them without assigning them to a guessed prompt.
    pub fn todos_by_turn(
        &self,
    ) -> std::collections::BTreeMap<usize, Vec<bravebot_core::todo::Row>> {
        let mut by_turn = self.unplaced_todos.clone();
        for (&turn, &start) in &self.turn_places {
            let end = self
                .turn_places
                .range((turn + 1)..)
                .next()
                .map_or(self.transcript.len(), |(_, at)| *at);
            for entry in
                &self.transcript[start.min(self.transcript.len())..end.min(self.transcript.len())]
            {
                if !entry.todos.is_empty() {
                    by_turn.insert(turn, entry.todos.clone());
                }
            }
        }
        by_turn
    }

    /// Record how much the model has written so far in the turn in flight.
    pub fn set_written(&mut self, written: u64) {
        self.written = written;
    }

    /// Record what the turn is waiting on.
    pub fn set_phase(&mut self, phase: Phase) {
        self.phase = Some(phase);
        self.phase_since = Some(Instant::now());
        // A phase is announced once at the top of every round and again when a request is being
        // sent afresh. Either way what was on the screen belongs to a reply that is over or to
        // one that has been thrown away, so the tail starts empty. A delegate announces its own
        // phases while the planner writes and while the turn waits on another, and none of them
        // ends that reply or that wait.
        if self.attributed_to.is_none() {
            self.waiting_on.clear();
            self.streaming.clear();
            self.thinking.clear();
        }
        self.drop_composing();
    }

    /// Forget the call being written, where what ended it was the turn's own.
    ///
    /// A delegate works alongside the turn and may announce a phase, say something or start a
    /// call while the planner is still writing one, and none of that is the planner's call
    /// starting or its round ending.
    fn drop_composing(&mut self) {
        if self.attributed_to.is_none() {
            self.composing = None;
        }
    }

    /// Record that a check is running over this many lines, or over a picture or a PDF.
    ///
    /// The tail is left alone, unlike [`Session::set_phase`]: a check runs in the middle of a
    /// round, so the reply the round has written so far is still the reply, and clearing it here
    /// would take a visible answer off the screen because a tool call went to a model.
    pub fn checking(&mut self, checking: bravebot_core::vetting::Checking) {
        self.checking = Some(checking);
    }

    /// Record that the turn is waiting on this delegate's report, beside any it already waits on.
    pub fn waiting_on_delegate(&mut self, id: bravebot_agent::report::DelegateId) {
        if !self.waiting_on.contains(&id) {
            self.waiting_on.push(id);
        }
    }

    /// Record that the check is over.
    pub fn checked(&mut self) {
        self.checking = None;
        self.hook = None;
    }

    /// Record that a hook is running. The tail is left alone, for the reason [`Session::checking`]
    /// leaves it: a hook runs in the middle of a round.
    pub fn hook_running(&mut self, moment: &'static str, program: String) {
        self.hook = Some((moment, program));
    }

    /// Record that the hook is over.
    pub fn hook_over(&mut self) {
        self.hook = None;
    }

    /// Add what the model has written since the last frame to the reply taking shape.
    ///
    /// Empty text is dropped here rather than by the turn, for the same reason narration is:
    /// this side may look at released text, and the turn may not.
    ///
    /// Nothing about the view moves for it, and not through [`Session::back_to_the_tail`] either.
    /// A chunk lands several times a second for as long as the model writes, so putting the view
    /// back for one does not cost a reader their place once: it costs it again before they have
    /// read a line, and scrolling back becomes something they cannot do while a reply arrives. A
    /// view already at the tail needs nothing done to it to follow what arrives, since `scroll` is
    /// 0 there and, with nothing open over it, that is the arm of `draw_transcript` which draws the
    /// end of the transcript.
    pub fn streaming(&mut self, text: &str) {
        if text.is_empty() {
            return;
        }
        // A delegate's half-written sentence is not the turn's. Drawn under the turn's own reply
        // it would read as the planner writing something it never wrote, and there is one model
        // writing at a time.
        if self.attributed_to.is_some() {
            return;
        }
        self.streaming.push_str(text);
    }

    /// Add what the model has thought since the last frame.
    ///
    /// Dropped for a delegate for the reason its half-written reply is: there is one model
    /// thinking at a time, and a delegate's thought drawn at the turn's tail reads as the planner's.
    /// Only the end is kept, however long the model thinks.
    pub fn thinking(&mut self, text: &str) {
        if text.is_empty() || self.attributed_to.is_some() {
            return;
        }
        self.thinking.push_str(text);
        if let Some(excess) = self.thinking.len().checked_sub(THINKING_KEPT) {
            let mut cut = excess;
            while !self.thinking.is_char_boundary(cut) {
                cut += 1;
            }
            self.thinking.drain(..cut);
        }
    }

    /// The thinking to draw at the tail: what the model has thought this round, while it is being
    /// shown, and nothing otherwise.
    pub fn thinking_so_far(&self) -> &str {
        if self.show_thinking {
            self.thinking.trim()
        } else {
            ""
        }
    }

    /// Show the model's thinking as it arrives, or stop showing it, and say which.
    pub fn toggle_thinking(&mut self) {
        self.show_thinking = !self.show_thinking;
        self.note(if self.show_thinking {
            t!(thinking_on)
        } else {
            t!(thinking_off)
        });
    }

    /// Record the call the model is writing, or that an attempt thrown away took it back.
    ///
    /// A delegate's is dropped for the reason its half-written reply is: there is one model
    /// writing at a time, and a call named beside the turn's spinner reads as the planner's.
    pub fn composing(&mut self, call: Option<&'static str>) {
        if self.attributed_to.is_some() {
            return;
        }
        self.composing = call;
    }

    /// Put the turn's own view back at its tail as a piece of work begins or a command line lands.
    ///
    /// Nothing while the delegate view or the scroller is open. Under the delegate view `scroll` is
    /// that view's position and the turn's own is held aside until it closes; under the scroller it
    /// is the row somebody is reading, in the transcript or in the request `/request` opened. A
    /// person who went to read a delegate, what a command printed, an earlier part of the
    /// transcript or the last request asked for that screen, and a row arriving under the turn is
    /// not them asking for another.
    ///
    /// Each of those happens once and changes what the session is doing, so the tail is where its
    /// own view belongs afterwards. Nothing a running turn adds below the view is one of them: a
    /// person who scrolled back while it runs asked to read that place, and with nothing open over
    /// it a view at the tail follows what arrives unmoved, since `scroll` is 0 there.
    fn back_to_the_tail(&mut self) {
        if self.watching.is_none() && !self.scrolling() {
            self.scroll = 0;
        }
    }

    /// The part of the reply taking shape that is meant for the person watching.
    ///
    /// Not the whole of what arrived. A model with no channel of its own for its working writes
    /// it into the reply, and a person waiting on an answer is not waiting on that. See
    /// [`crate::reasoning`].
    pub fn reply_so_far(&self) -> &str {
        crate::reasoning::spoken_so_far(&self.streaming)
    }

    /// Record what the model said on its way to the next tool call.
    ///
    /// Empty text is dropped here rather than by the turn, which cannot look at it to decide.
    /// This side may: the text has been released, and a blank line in a transcript is a
    /// presentation question.
    pub fn narrate(&mut self, text: impl Into<String>) {
        // A delegate says a great deal on its way to an answer and none of it is the turn's. What
        // it concluded arrives as the report, which is the sentence its block ends on. Nor is it
        // the end of the reply the planner may be writing meanwhile, so the tail stays up.
        if self.attributed_to.is_some() {
            return;
        }
        // Cleared first, and whatever the text turns out to be. This is the same words the tail
        // has been showing, now on their way into the transcript, so leaving the tail up would
        // draw them twice; and a round that said nothing has nothing to leave up either.
        self.streaming.clear();
        self.thinking.clear();
        self.drop_composing();
        let text = text.into();
        let text = crate::reasoning::spoken(&text);
        if text.trim().is_empty() {
            return;
        }
        self.transcript.push(Entry::assistant(text, Vec::new()));
    }

    /// Record an answer released for the screen alone, as [`Session::narrate`] records a reply,
    /// and mark the entry so an export does not carry what it said (SESSION-17).
    pub fn narrate_displayed_only(&mut self, text: impl Into<String>) {
        let before = self.transcript.len();
        self.narrate(text);
        if self.transcript.len() > before
            && let Some(entry) = self.transcript.last_mut()
        {
            entry.displayed_only = true;
        }
    }

    /// What a command printed, kept for the view.
    ///
    /// Appended rather than attached to a line, so the third command is where the view expects it
    /// once the second one has scrolled away.
    ///
    /// A look at a background job goes on that job's row instead, after what earlier looks found,
    /// so a finish does not move the row under somebody stepping through the list (WATCH-15).
    pub fn command_printed(&mut self, printed: Printed) {
        if let Some(row) = printed.job.as_deref().and_then(|name| self.job_row(name)) {
            // Each look keeps its first lines. Appending stops at the first look that left some out,
            // so the view never joins two runs of lines with a gap between them, and the row stays
            // bounded however often the job is looked at. The count says what was left out.
            if row.lines.len() == row.total {
                let room = JOB_ROW_LINES.saturating_sub(row.lines.len());
                row.lines.extend(printed.lines.into_iter().take(room));
            }
            row.total += printed.total;
            // Kept from the planner if any look was: one standing for the row cannot say both, and
            // saying a model read what it was kept from is the reading that misleads.
            row.read_by_the_planner &= printed.read_by_the_planner;
            row.outcome = printed.outcome;
            // A look returns every line printed since the last one, so what was drawn live is
            // either in its lines now or is a line it left out and counted.
            row.live.clear();
            row.live_total = 0;
            return;
        }
        // What a job printed is drawn in its row and nowhere else (WATCH-22).
        if printed.job.is_some() {
            return;
        }
        self.outputs.push(Output {
            command: printed.command,
            lines: printed.lines,
            total: printed.total,
            read_by_the_planner: printed.read_by_the_planner,
            outcome: printed.outcome,
            job: None,
            live: Vec::new(),
            live_total: 0,
        });
    }

    /// Show a tool call that has begun.
    pub fn start_activity(&mut self, activity: Activity) {
        // The call has its own line now, so it is no longer one being written.
        self.drop_composing();
        self.running = Some(activity.clone());
        let entry = Entry::tool(activity);
        match self.attributed_at() {
            Some(at) => self.delegate_mut(at).keep(entry),
            None => self.transcript.push(entry),
        }
    }

    /// Record where the last call's result went.
    pub fn landed(&mut self, landing: Landing) {
        if let Some(entry) = self.call_where(|_| true) {
            entry.landing = Some(landing);
        }
    }

    /// Put a glimpse of what the last call handed the planner under that call.
    ///
    /// Dropped where there is no call to put it under, since a few lines of a file without the
    /// line saying which file read as something the session said.
    pub fn returned(&mut self, mut returned: Returned) {
        // A delegate's calls cannot be expanded, and past the session's bound a call keeps only
        // its glimpse and says how much it left out.
        let delegates = self.attributed_to.is_some();
        let held = self.expandable_lines;
        let mut kept = 0;
        if let Some(entry) = self.call_where(|_| true) {
            if delegates || held.saturating_add(returned.whole.len()) > SESSION_EXPANDABLE_LINES {
                returned.whole = returned.lines.clone();
            } else {
                kept = returned.whole.len();
            }
            entry.returned = Some(returned);
        }
        self.expandable_lines += kept;
    }

    /// Show the person quarantined content the planner was not shown.
    ///
    /// Attached to the call that produced it, so it reads as part of that line rather than as
    /// something the session said. Where there is no such line, which should not happen, it goes
    /// on its own rather than being dropped: content released for a screen and then not drawn is
    /// the worst of both.
    ///
    /// Nothing about the view moves for it, for the reason [`Session::back_to_the_tail`] gives.
    pub fn show(&mut self, shown: Shown) {
        match self.call_where(|_| true) {
            Some(entry) if entry.shown.is_none() => {
                entry.shown = Some(shown);
            }
            _ => {
                self.hold(Entry {
                    shown: Some(shown),
                    ..Entry::system("")
                });
            }
        }
    }

    /// Show the answer a manifest run ended with, behind the quarantine bar, as an entry of its
    /// own.
    ///
    /// Not [`Session::show`], which attaches to the last call's line and would put the answer
    /// under a step; and not an assistant entry, which draws markdown, link marks and copy words,
    /// and which `/copy`, `/open` and an export take for the assistant's own words. The entry is
    /// `Entry::system("")` with `shown` set: its text is empty, so an export writes only the
    /// quarantine note for the block and none of the answer. The whole text is held: the block is
    /// the only place the person can read it, so nothing is left out. A text with no lines gives a
    /// block with a heading and no body.
    ///
    /// The origin is a sentence of the catalog and the label is the answer's own, so the heading
    /// and an export's note hold nothing the text wrote.
    pub fn show_a_runs_answer(&mut self, label: String, text: &str) {
        let preview: Vec<String> = text.lines().map(str::to_string).collect();
        self.hold(Entry {
            shown: Some(Shown {
                origin: t!(manifest_run_result).to_string(),
                as_the_planner_had_it: None,
                reach: bravebot_agent::report::Reach::NotThePlanner,
                label,
                lines: preview.len(),
                preview,
            }),
            ..Entry::system("")
        });
    }

    /// Replace the call in flight with how it turned out.
    ///
    /// Matched by position, not by name: only one call runs at a time, so the running entry in
    /// the transcript is necessarily the one that just finished. A finish with no
    /// start before it is appended rather than dropped, since losing the record of a call that
    /// happened is worse than an unpaired line.
    pub fn finish_activity(&mut self, activity: Activity) {
        self.running = None;
        if self.attributed_to.is_none() {
            self.movable = None;
        }
        match self.call_where(Self::still_running) {
            Some(entry) => {
                // What the call put under itself while it ran, such as the questions an
                // `ask_user` call had settled, or what a manifest run's server call returned
                // before it reported finishing, belongs to the call that finishes.
                let held = entry.returned.take();
                let shown = entry.shown.take();
                *entry = Entry::tool(activity);
                entry.returned = held;
                entry.shown = shown;
            }
            // Straight into the delegate's own count where it has one, since a call that
            // finished without this side seeing it start is still a call it made.
            None => match self.attributed_at() {
                Some(at) => self.delegate_mut(at).keep(Entry::tool(activity)),
                None => self.transcript.push(Entry::tool(activity)),
            },
        }
    }

    fn still_running(entry: &Entry) -> bool {
        entry.activity.as_ref().is_some_and(Activity::is_running)
    }

    /// Hold the token that moves the turn's command in flight to the background.
    ///
    /// A delegate's is dropped. Its call is not the one the screen shows running, and the driver
    /// offers it none, so a token attributed to one is not a token anybody here could mean.
    pub fn movable(&mut self, handoff: bravebot_core::cancel::Handoff) {
        if self.attributed_to.is_none() {
            self.movable = Some((handoff, Instant::now()));
        }
    }

    /// Whether the turn's command in flight can be moved to the background now.
    pub fn can_move_to_background(&self) -> bool {
        self.movable.is_some()
    }

    /// Ask for the turn's command in flight to go on in the background, where one can.
    ///
    /// Taken as it is requested, so the hint goes and a second press does nothing. A press with
    /// no command that can be moved does nothing either, which is the key being pressed between
    /// two calls: the next call gets a token of its own, and this press does not reach it.
    ///
    /// Whether a command was moved.
    pub fn move_to_background(&mut self) -> bool {
        let Some((handoff, _)) = self.movable.take() else {
            return false;
        };
        handoff.request();
        true
    }

    /// Replace a line that names a prompt file with the file's text, for the person to read and send.
    ///
    /// Returns whether the key was spent here. A line no file answers to, and a line with a row of
    /// the list highlighted, are left for the arms that follow. A file that cannot be used is said
    /// so and the line stays as typed. Nothing is sent from here: the expanded text is in the box
    /// and Enter on it is an ordinary press (CMD-17).
    pub fn expand_prompt_file(&mut self) -> bool {
        use crate::prompt_files::{Expansion, Why, expand};
        let Some(directory) = self.prompt_files.clone() else {
            return false;
        };
        // `workspace_prompt_files` is the clone `settle_workspace_prompt_files` took on the pass
        // before this one, which while a turn runs may be the pass before the turn started: the
        // loop settles it between frames, and a running turn does not reach that point until it
        // ends. The turn's own map, `turn_files`, is live for as long as the turn is, so asking it
        // instead answers for a file the turn has just written untrusted bytes to, rather than for
        // the file as the map read it before the turn began.
        let project =
            self.workspace_prompt_files
                .clone()
                .map(|project| match self.turn_files.as_ref() {
                    Some(turn_files) => project.with_trust(turn_files.snapshot()),
                    None => project,
                });
        if self.completion != 0 {
            return false;
        }
        let line = self.unfolded(self.input.trim());
        let (text, model) = match expand(&directory, project.as_ref(), &line) {
            Expansion::NotOne => return false,
            Expansion::Expanded(text) => (text, None),
            Expansion::ExpandedForModel { text, model } => (text, Some(model)),
            // `path` is the file the lookup settled on, so a note about a project's own file names
            // it and not the person's file of the same name.
            Expansion::Refused { name, path, why } => {
                let path = path.display().to_string();
                self.note(match why {
                    Why::Unreadable => t!(prompt_file_unreadable, name = name, path = path),
                    Why::TooLarge => t!(prompt_file_too_large, name = name, path = path),
                    Why::Empty => t!(prompt_file_empty, name = name, path = path),
                    Why::AgentNotAName => {
                        t!(prompt_file_agent_not_a_name, name = name, path = path)
                    }
                    Why::ModelNotAName => {
                        t!(prompt_file_model_not_a_name, name = name, path = path)
                    }
                    Why::AgentAndModel => {
                        t!(prompt_file_agent_and_model, name = name, path = path)
                    }
                    Why::BeginsWithACommand => {
                        t!(prompt_file_begins_with_a_command, name = name, path = path)
                    }
                    Why::NotVouchedFor => {
                        t!(prompt_file_not_vouched_for, name = name, path = path)
                    }
                });
                return true;
            }
        };
        // A file's text that would run a prompt of a server once sent is refused as one
        // that opens with a command is: nothing carries out a line from a file (CMD-26).
        let runs_a_prompt = self
            .servers
            .session
            .as_ref()
            .is_some_and(|servers| servers.prompt_request(&text).is_some());
        if runs_a_prompt {
            let name = line
                .trim_start_matches('/')
                .split_whitespace()
                .next()
                .unwrap_or_default()
                .to_string();
            // The project's file where the text came from one, as the refusals above name it: a
            // file there the map no longer vouches for was refused before the text was read, so
            // one that is there is the file this line was answered from.
            let file = format!("{name}.md");
            let path = project
                .and_then(|project| project.file_named(&file))
                .unwrap_or_else(|| directory.join(&file))
                .display()
                .to_string();
            self.note(t!(
                prompt_file_begins_with_a_command,
                name = name,
                path = path
            ));
            return true;
        }
        self.put_in_the_box(text);
        // Held for the loop to open the picker on it. Nothing is chosen here (CMD-17).
        self.model_to_offer = model;
        true
    }

    /// The model a prompt file named, for the picker to open on, taken so it is offered once.
    pub fn take_model_to_offer(&mut self) -> Option<String> {
        self.model_to_offer.take()
    }

    /// Whether the last prompt file expanded named a model the picker has yet to open on.
    pub fn has_model_to_offer(&self) -> bool {
        self.model_to_offer.is_some()
    }

    /// Refuse a line that runs a prompt of an MCP server when the words after its name are not
    /// `name=value` pairs, saying which word. The line stays as typed and nothing is sent (CMD-26).
    ///
    /// Returns whether the key was spent here. A line that names no server's prompt, one whose
    /// arguments parse, and one with a row of the list highlighted are left for the arms that
    /// follow.
    pub fn refuse_unparsable_server_prompt(&mut self) -> bool {
        if self.shell || self.completion != 0 {
            return false;
        }
        let Some(servers) = self.servers.session.clone() else {
            return false;
        };
        let line = self.unfolded(self.input.trim());
        let Some(Err(why)) = servers.prompt_request(&line) else {
            return false;
        };
        self.note(bravebot_agent::mcp::unparsed_prompt(&why));
        true
    }

    /// Refuse a line that names, with `@`, a file the turn could not read, saying which names and
    /// how to send each as text. The line stays in the box exactly as typed, markers and
    /// attachments included, and nothing is sent (NAME-9).
    ///
    /// Returns whether the key was spent here. A shell line, a line with a row of the list
    /// highlighted, and one naming only files the turn can read are left for the arms that follow.
    /// Asked of the line the person wrote, which is the only kind that names files (NAME-1).
    ///
    /// Asked of the line as the box holds it, with each folded paste still a marker. The words
    /// behind a marker are sent as text and name no file (NAME-12), and a person cannot see or edit
    /// them to remove an `@` from them.
    pub fn refuse_unsendable_names(&mut self) -> bool {
        if self.shell || self.completion != 0 {
            return false;
        }
        let Some(workspace) = self.named_in.clone() else {
            return false;
        };
        let line = self.input.trim().to_string();
        let refused: Vec<String> = bravebot_agent::named::surveyed(
            &workspace,
            bravebot_mentions::referenced(&line),
            |name| bravebot_mentions::resolved(workspace.root(), name, &self.reference_sources),
        )
        .into_iter()
        .filter_map(Result::err)
        .collect();
        if refused.is_empty() {
            return false;
        }
        self.note_refused(refused.join("\n"));
        true
    }

    /// The worker appended the submitted prompt at this recounted position.
    pub fn prompt_recorded(&mut self, at: usize) {
        self.prompt_at = Some(at);
    }

    /// The prompt has been taken out of the conversation, so the position it was recorded at holds
    /// nothing of this turn's. Another message may have moved into it.
    pub fn prompt_withdrawn(&mut self) {
        self.prompt_at = None;
    }

    /// Record one ended turn without copying model output out of the display.
    /// Conversation offsets refer to the archive plus current messages, so compaction keeps them.
    pub fn record_turn(&mut self, start: usize, conversation: &bravebot_agent::Conversation) {
        use bravebot_session::sessions::{StoredOutcome, StoredTurn};
        let entries = &self.transcript[self.turn_start.transcript_len.min(self.transcript.len())..];
        let prompt = entries
            .first()
            .filter(|e| e.is_prompt())
            .map(|e| e.text.clone());
        let outcome = self.finished.map(|finished| {
            // The transcript's failure entry, which names the model, replaces this reason below.
            match StoredOutcome::ended(self.turns, finished.ending, None, None) {
                StoredOutcome::Failed { reason } => StoredOutcome::Failed {
                    reason: entries
                        .iter()
                        // A voice connection's error is not why the turn failed (SESSION-17).
                        .find(|e| e.speaker == Speaker::Failure && !e.by_voice)
                        .map_or(reason, |e| e.text.clone()),
                },
                outcome => outcome,
            }
        });
        let end = conversation.recounted().len();
        let reset_context = end < start;
        self.turn_history.push(StoredTurn {
            number: self.turns,
            prompt,
            start: if reset_context { 0 } else { start },
            end,
            reset_context,
            prompt_offset: self
                .prompt_at
                .filter(|at| !reset_context && *at >= start && *at < end)
                .map(|at| at - start),
            outcome,
        });
    }

    pub fn turn_history(&self) -> &[bravebot_session::sessions::StoredTurn] {
        &self.turn_history
    }

    /// Turns keyed by display entry, excluding prompts returned to the editor.
    pub(crate) fn transcript_turns(&self) -> std::collections::BTreeMap<usize, usize> {
        let hidden: std::collections::BTreeSet<_> = self
            .turn_history
            .iter()
            .filter(|turn| turn.prompt.is_none())
            .map(|turn| turn.number)
            .collect();
        self.turn_places
            .iter()
            .filter(|(number, _)| !hidden.contains(number))
            .map(|(&number, &at)| (at, number))
            .collect()
    }

    /// Remove display metadata with the turns a rewind removed.
    pub fn rewind_history(&mut self) {
        self.turn_history.retain(|turn| turn.number <= self.turns);
        self.turn_places.retain(|turn, _| *turn <= self.turns);
        self.unplaced_todos.retain(|turn, _| *turn <= self.turns);
        self.forget_todos();
        self.progress = Default::default();
    }

    /// Fill the transcript from a conversation resumed off disk.
    ///
    /// Explicit turn history belongs to the display alone. The conversation remains the only
    /// source of planner context; a retained prompt or failure reason grants it no new content.
    ///
    /// `recalled` is what each turn left beneath it: the plan it worked to and what its gates
    /// decided, by turn number. Both go on the last thing that turn said, which is where a live
    /// turn puts them, so a resumed transcript reads the same as one that is still running. A
    /// turn that said nothing keeps them on the prompt, since the alternative is dropping the
    /// record of a turn that was refused before it could answer.
    pub fn replay(
        &mut self,
        conversation: &bravebot_agent::Conversation,
        title: &str,
        recalled: &bravebot_session::sessions::Recalled,
    ) {
        self.note(t!(session_resumed, title = title));
        // The spoken lines of earlier voice sessions, for the transcript only. They are entries
        // marked as voice's, and nothing here adds a message to the conversation.
        for line in &recalled.voice {
            use bravebot_session::sessions::VoiceKind;
            if let Some(sentence) = line.sentence() {
                self.transcript.push(Entry::system(sentence));
                continue;
            }
            match line.kind {
                VoiceKind::Start | VoiceKind::Stop => {}
                VoiceKind::User => self.transcript.push(Entry::user(&line.text).from_voice()),
                VoiceKind::Assistant => self
                    .transcript
                    .push(Entry::assistant(line.text.clone(), Vec::new()).from_voice()),
            }
        }
        self.unplaced_todos = recalled.todos.clone();

        if let Some(history) = &recalled.history {
            use bravebot_session::sessions::StoredOutcome;
            let said = conversation.recounted();
            let mut cursor = 0;
            let reset = history
                .iter()
                .rposition(|turn| turn.reset_context)
                .unwrap_or(0);
            for (index, turn) in history.iter().enumerate() {
                let (start, end) = if index < reset {
                    (0, 0)
                } else {
                    (turn.start, turn.end)
                };
                // Messages outside turns (for example shell mode) have no turn ownership.
                for line in said.iter().take(start).skip(cursor) {
                    self.transcript.extend(recalled_entry(line));
                }
                self.turn_places.insert(turn.number, self.transcript.len());
                if let Some(prompt) = &turn.prompt {
                    self.unplaced_todos.remove(&turn.number);
                    // This session's own, as far back as its record goes. A cancelled turn's prompt
                    // left the history when it was cancelled (SESSION-6), so no entry is its.
                    if !matches!(turn.outcome, Some(StoredOutcome::Cancelled { .. })) {
                        self.history
                            .adopt(&self.recallable(prompt), recalled.started);
                    }
                    self.transcript.push(Entry::user(prompt));
                    let replies_from = self.transcript.len();
                    for (offset, line) in said.iter().enumerate().take(end).skip(start) {
                        // Only the submitted prompt is replaced by its display copy. Context,
                        // corrections and delegate reports can also have the user role.
                        if turn.prompt_offset == Some(offset - start) {
                            continue;
                        }
                        self.transcript.extend(recalled_entry(line));
                    }
                    // Under the definition the turn was addressed to, from the record (ADDRESS-12).
                    let address = match turn
                        .prompt_offset
                        .and_then(|offset| said.get(start + offset))
                    {
                        Some(bravebot_agent::conversation::Said::User(_, address)) => {
                            address.as_ref()
                        }
                        _ => None,
                    };
                    label_the_reply(&mut self.transcript, replies_from, address);
                    match &turn.outcome {
                        Some(StoredOutcome::Failed { reason }) => {
                            self.transcript.push(Entry::failure(reason))
                        }
                        Some(StoredOutcome::Cancelled { reason }) => {
                            self.transcript.push(Entry::stopped(reason))
                        }
                        Some(StoredOutcome::Completed) | None => {}
                    }
                    if let Some(last) = self.transcript.last_mut() {
                        last.trail = recalled
                            .trails
                            .get(&turn.number)
                            .cloned()
                            .unwrap_or_default();
                        last.todos = recalled
                            .todos
                            .get(&turn.number)
                            .cloned()
                            .unwrap_or_default();
                    }
                }
                cursor = end;
            }
            for line in said.iter().skip(cursor) {
                self.transcript.extend(recalled_entry(line));
            }
            self.turn_history = history.clone();
            self.turns = recalled
                .turns
                .unwrap_or_else(|| history.last().map_or(0, |t| t.number));
            self.restore_asides(recalled.asides.clone());
            return;
        }

        // Legacy records contain user-role context, corrections and shell messages as well as
        // prompts. None of those roles establish turn ownership. Keep the messages unassigned
        // and preserve the recorded count rather than saving guessed boundaries as history.
        self.transcript
            .extend(recalled_entries(&conversation.recounted()));
        self.turns = recalled.turns.unwrap_or(0);

        // Into the view and not into the transcript, which is the whole of what an aside is: the
        // planner has read neither the question nor the answer, so a resumed transcript holding
        // either would show the person an exchange the session never had.
        self.restore_asides(recalled.asides.clone());
    }

    /// Begin sweeping a selection where the button went down.
    ///
    /// Allowed while a turn runs: reading and copying what is already on the screen changes
    /// nothing about the turn, and a long turn is exactly when someone wants to.
    pub fn begin_selection(&mut self, row: u16, column: u16) {
        use crate::select::{Pane, Selection};
        // A press on the transcript counts the transcript's rows, wherever the view draws it, so
        // scrolling does not move the selection off its text (MOUSE-34). A press between regions
        // belongs to none and starts nothing.
        // Not in a transcript of more rows than the layout counts: its rows and the first one on the
        // screen stop at the largest a row number holds, so its rows cannot be told apart, and the
        // press counts the screen's rows as it does in a pane that does not scroll.
        let window = self.laid.window.filter(|window| {
            window.area.contains((column, row).into()) && self.laid.rows < u16::MAX
        });
        // Nor does a press on the info panel's border column, whatever state the panel is in
        // (MOUSE-2).
        let pane = crate::select::pane_at(&self.laid.panes, row, column)
            .filter(|_| !self.on_the_panel_border_column(row, column));
        self.selection = match (window, pane) {
            (Some(window), Some((Pane::Transcript | Pane::Screen, _))) => {
                Some(Selection::in_transcript(row, column, window))
            }
            (_, pane) => pane.map(|(pane, bounds)| Selection::in_pane(row, column, pane, bounds)),
        };
        self.forget_the_copy();
    }

    /// Begin a selection that takes in the whole word or row under the press, as a double or
    /// triple click does.
    pub fn begin_selection_by(&mut self, row: u16, column: u16, unit: crate::select::Unit) {
        self.begin_selection(row, column);
        self.selection = self.selection.map(|selection| selection.by(unit));
    }

    /// Whether a press at `row` and `column` lands in the pane the selection held belongs to.
    pub fn selection_holds(&self, row: u16, column: u16) -> bool {
        self.selection
            .is_some_and(|selection| selection.holds(row, column))
    }

    /// Follow the pointer with the loose end of the selection.
    pub fn extend_selection(&mut self, row: u16, column: u16) {
        let text_rows = self.laid.text_rows();
        if let Some(selection) = &mut self.selection {
            selection.extend_within(row, column, text_rows);
        }
    }

    /// Follow the pointer of a drag with the button held. Until the button is let go, a pointer
    /// outside the transcript scrolls it toward the pointer (MOUSE-37).
    pub fn sweep_to(&mut self, row: u16, column: u16) {
        self.extend_selection(row, column);
        self.sweeping = self.selection.is_some();
    }

    /// The button is no longer held, or something else has taken the drag.
    pub fn stop_sweeping(&mut self) {
        self.sweeping = false;
        self.edge_clock = None;
    }

    /// Whether a selection that has taken something in is on the screen, which Escape puts away
    /// before it does anything else (MOUSE-38). A press that swept nothing is not one.
    pub fn holds_a_selection(&self) -> bool {
        self.selection
            .is_some_and(|selection| !selection.is_empty())
    }

    /// Forget the selection, after a click that swept over nothing.
    pub fn clear_selection(&mut self) {
        self.selection = None;
        self.forget_the_copy();
    }

    /// Record what a copy took, for the line that reports it.
    pub fn note_copied(&mut self, characters: usize) {
        self.copied = Some(characters);
        self.copied_from = None;
    }

    /// Record what a selection of `pane` took. The line that reports it names the pane where the
    /// pane is not the one a drag is expected to be in (MOUSE-39).
    pub fn note_copied_from(&mut self, characters: usize, pane: crate::select::Pane) {
        self.copied = Some(characters);
        self.copied_from = Some(pane);
    }

    /// The pane the last copy was taken from, while the line reporting it is up.
    pub fn copied_from(&self) -> Option<crate::select::Pane> {
        self.copied.and(self.copied_from)
    }

    /// Take down the line that reports what the last copy took.
    fn forget_the_copy(&mut self) {
        self.copied = None;
        self.copied_from = None;
    }

    /// The replies in this session's transcript, the latest first, as the transcript holds them.
    ///
    /// A blank one is passed over, since it has nothing to copy and the export skips it too.
    pub fn replies_newest_first(&self) -> impl Iterator<Item = &str> {
        self.transcript
            .iter()
            .rev()
            .filter(|entry| entry.is_reply())
            .map(|entry| entry.text.as_str())
            .filter(|text| !text.trim().is_empty())
    }

    /// The fenced blocks of this session's replies, the latest first, as the replies wrote them
    /// (MOUSE-27).
    ///
    /// A reply's blocks come last to first, so the first is the last block of the latest reply that
    /// has one. A block with nothing in it is passed over, as it has no word to click.
    pub fn blocks_newest_first(&self) -> impl Iterator<Item = String> + '_ {
        self.replies_newest_first()
            .flat_map(|reply| crate::markdown::copyable_blocks(reply).into_iter().rev())
    }

    /// Settle a turn that was stopped: either un-sent whole, or recorded as having stopped.
    ///
    /// The text returns to the box so a user who changed their mind can adjust it rather than
    /// retype it, which is the whole point of cancelling rather than waiting. Three things stop
    /// that, and each means the prompt stays sent: work that is already on the screen, prompts
    /// waiting behind this one, and a box that is not empty.
    ///
    /// Returns whether the prompt was un-sent. The caller then takes it out of the conversation as
    /// well, since a prompt out of the transcript that the planner still reads is sent again with
    /// every request.
    pub fn restore(&mut self, prompt: impl Into<String>) -> bool {
        self.status = Status::Idle;
        self.started = None;
        self.clear_in_progress();
        // A prompt is English and a command line is not, so the line coming back must not land
        // behind a marker that would run it. Belt and braces with the guard in
        // [`Session::type_char`]: this is the state the returning text lands in, and it has to be
        // safe whatever left the mode armed.
        self.shell = false;
        // The words a stopped reply had written are no part of any reply, and nothing recorded
        // them, so they come down with the stop as they do at every other ending a round has.
        // Left up they are an answer drawn above a prompt that has gone back to the box.
        self.streaming.clear();
        self.thinking.clear();
        self.composing = None;

        self.forget_cancelled_prompt();

        // Un-sent whole only where nothing was recorded after the prompt, nothing is waiting
        // behind it, and the box is free to take it. The first two mean there is something to have
        // second thoughts about; the third is the only place the line can go.
        //
        // Measured from where this turn's own prompt sits, because the speaker of the last entry
        // cannot tell that prompt from one interjected mid-turn: both are `User` entries, and a
        // stop just after the turn took an interjection would read as nothing recorded. That
        // un-sends the interjection, which the planner has read and the conversation carries on
        // with, and hands the opening prompt back to the box while its own entry stays above as
        // sent, leaving one prompt in two places and the stop in neither.
        //
        // [`Session::begin_turn`] keeps the length from before it pushed the prompt, so nothing is
        // recorded exactly when that prompt is the whole of what this turn added. Any other length
        // leaves it sent, which is also the safe answer where the transcript has been rewound from
        // under the figure: the entry popped below is then not the prompt.
        let said_by_commands = self
            .said_while_working
            .iter()
            .filter(|&&at| at > self.turn_start.transcript_len)
            .count();
        let something_was_recorded =
            self.transcript.len() != self.turn_start.transcript_len + 1 + said_by_commands;
        let waiting = !self.queued.is_empty();
        let the_box_is_taken = !self.input.trim().is_empty();
        if something_was_recorded || waiting || the_box_is_taken || self.voice_turn {
            // The turn visibly did things, some of which touched the workspace. Putting the
            // prompt back would offer to redo work that is on the screen, and removing what
            // happened would hide it, so both stay and the stop is recorded.
            //
            // Or the person has queued more prompts, and the next of them is about to go. The
            // box belongs to what they type next, not to a line they sent before the two that
            // are still to run, and the conversation has to read in the order it happened.
            //
            // Or the box is taken, by a line typed while the turn ran or one walked back to. That
            // line is what the person is looking at and keeps the box, so the prompt has nowhere
            // to be put back to, and popping it anyway would leave it in no transcript, no history
            // and no box, with nothing left to ask for it back with.
            let todos = self.take_todos();
            self.transcript
                .push(Entry::stopped(t!(turn_cancelled, turn = self.turns)).with_todos(todos));
            return false;
        }

        // By place, since a command typed during the turn may have said something after it.
        self.transcript.remove(self.turn_start.transcript_len);
        self.said_while_working.clear();
        // Back the way it was typed. A paste that returned as its words would fill the box
        // somebody is about to edit with the stack trace they folded away in the first place.
        let prompt = prompt.into();
        let returning = self
            .shown_exactly(&prompt)
            .unwrap_or_else(|| self.folded(&prompt));
        self.set_input(returning);
        self.return_what_the_turn_took();
        true
    }

    /// Put a rewound turn's prompt back in the box, for editing and sending again.
    ///
    /// Only into an empty box, for the reason [`Session::restore`] is: a line already there was
    /// typed after the prompt was sent and is what the person is looking at, so the prompt
    /// arriving would be written over something they are still working on. Shell mode goes off
    /// with the line, because what arrives is a prompt and not a command.
    ///
    /// The words alone. What the prompt named was settled when it was sent, so a marker coming
    /// back with it would stand for nothing.
    pub fn return_prompt(&mut self, prompt: &str) {
        if self.status != Status::Idle || !self.input.trim().is_empty() {
            return;
        }
        self.replace_the_box(prompt, false);
    }

    /// Put the brief `/handoff` wrote in the box for the person to read and edit.
    ///
    /// A line already in the box is kept as the draft Up brings back, as clearing it does, so a
    /// brief arriving after the person started typing something else costs them nothing. Enter on
    /// the line then starts a new session from it (see [`Session::take_handoff`]), and any edit that
    /// leaves the box empty, or replaces it, ends that.
    pub fn propose_handoff(&mut self, brief: &str) {
        if self.status != Status::Idle {
            return;
        }
        self.replace_the_box(brief, true);
        self.handoff = true;
    }

    /// Put the commit message `/commit-message` drafted in the box for the person to read, edit and
    /// send (CMD-23).
    ///
    /// A line already in the box is kept as the draft Up brings back, so a draft arriving after the
    /// person started typing something else costs them nothing. The text goes in after the leading
    /// words the driver wrote, and with what a terminal draws as nothing taken out, as a paste's is
    /// (PASTE-10): the draft was written about files nobody may have vouched for. Enter on it is an
    /// ordinary press, so nothing here sends and nothing here runs.
    pub fn propose_commit_message(&mut self, message: &str) {
        if self.status != Status::Idle {
            return;
        }
        let (message, removed) = crate::invisible::without_invisible(&normalised(message));
        if removed > 0 {
            self.note(t!(paste_invisible_removed, count = removed));
        }
        self.replace_the_box(crate::commit_message_command::box_text(&message), true);
    }

    /// Whether Enter on the box starts a new session from it.
    pub fn handoff_pending(&self) -> bool {
        self.handoff && !self.input.trim().is_empty()
    }

    /// End a handoff the box was holding, where the box has since been emptied.
    ///
    /// Asked before each key and each paste: the one edit that leaves the box empty is the one
    /// that decides the next thing typed is a new line and not the brief being edited.
    pub fn drop_a_wiped_handoff(&mut self) {
        if self.input.trim().is_empty() {
            self.handoff = false;
            if let Some(link) = self.link.as_mut() {
                link.held = false;
            }
        }
    }

    /// Put the words a `bravebot://open` link carried in the box, as a paste puts them, and keep that
    /// they came from a link (LINK-4).
    ///
    /// What a terminal draws as nothing comes out and is counted, as from a paste. Unlike a paste a long
    /// one is not folded. Nothing here sends. The count is of the text as it was after that, which is
    /// what the person is asked to read.
    pub fn prefill_from_link(&mut self, text: &str) {
        let (cleaned, removed) = crate::invisible::without_invisible(&normalised(text));
        if removed > 0 {
            self.note(t!(paste_invisible_removed, count = removed));
        }
        if cleaned.trim().is_empty() {
            return;
        }
        let (cleaned, blank) = without_blank_runs(&cleaned);
        if blank > 0 {
            self.note(t!(deep_link_blank_lines_removed, count = blank));
        }
        // Written whole rather than folded behind a marker, which `paste_text` does for a long
        // paste: the point of the banner is that the person reads what is in the box, and a marker
        // would hide the words a page chose behind a label that Enter then expands.
        self.paste(&cleaned);
        self.link = Some(link::Link::new(cleaned.chars().count(), &self.input));
    }

    /// The length of the text a link put in the box, while the box holds anything: the banner under
    /// the line is drawn for as long as this answers (LINK-4).
    pub fn link_prompt(&self) -> Option<usize> {
        self.link
            .as_ref()
            .filter(|link| !self.input.trim().is_empty() && link.holds(&self.input))
            .map(|link| link.characters)
    }

    /// Take the brief as the person left it, to start a new session from.
    ///
    /// Taken as the box showed it, with each folded paste still a marker, and not as the words the
    /// markers stand for: the first prompt of the new session is sent from that line as Enter sends
    /// a line, so the names it reads are the ones typed there and none from a paste (NAME-12). The
    /// session keeps its pastes across the clear, so the markers still stand for the same words.
    ///
    /// The line comes off the box with what it named, as a command's does. It is not recorded in the
    /// history here: it is recorded as the prompt it becomes, by [`Session::start_handed_over`].
    pub fn take_handoff(&mut self) -> Option<String> {
        if !self.handoff_pending() || self.status != Status::Idle {
            return None;
        }
        let typed = self.input.trim().to_string();
        self.take_line(&typed);
        Some(typed)
    }

    /// The words the enhance key would rewrite, or why the line is not words it can (INPUT-48).
    ///
    /// A folded paste is put back to the words it stands for, as it is where the line leaves the box
    /// for the planner. A line that names a picture or a dropped file is refused, because the rewrite
    /// is words and the marker standing for the file is not: a rewrite that dropped it would lose the
    /// attachment, and one that kept it would send a file its writer had not chosen to keep. A line
    /// longer than a rewrite is offered at is refused too, since the request would be paid for and
    /// the answer, which keeps what the line says, could not be used.
    pub fn draft_to_enhance(&self) -> Result<String, Unenhanceable> {
        if !self.pasted_named(&self.input).is_empty()
            || !self.attachments_named(&self.input).is_empty()
        {
            return Err(Unenhanceable::HoldsAttachment);
        }
        let draft = self.unfolded(self.input.trim());
        if draft.chars().count() > bravebot_agent::aside::ENHANCE_LIMIT {
            return Err(Unenhanceable::TooLong);
        }
        Ok(draft)
    }

    /// What an answer to the request for an enhancement offers, with what draws as nothing taken out
    /// and counted, as it is from a paste (`pasting.md` PASTE-10), or `None` where nothing usable is
    /// left (INPUT-48).
    ///
    /// Taken out before the answer is counted, so one made of nothing but those characters is empty
    /// and not offered: the person is about to read this line and send it as their own, and what
    /// they cannot see they cannot have meant.
    pub fn clean_enhancement(&mut self, shown: &str) -> Option<String> {
        let (text, removed) = crate::invisible::without_invisible(&normalised(shown));
        if removed > 0 {
            self.note(t!(enhance_invisible_removed, count = removed));
        }
        bravebot_agent::aside::enhancement(&text)
    }

    /// Put the enhancement of `line` in the box for the person to read and edit (INPUT-48).
    ///
    /// `line` is what the box held when the request went out. A box that holds something else by now
    /// has been typed into since, and what is there is what the person is looking at, so nothing is
    /// written over it and `false` comes back. Where it holds `line`, that line is kept as the one
    /// [`Session::restore_unenhanced`] puts back.
    pub fn propose_enhancement(&mut self, line: &str, text: String) -> bool {
        if self.status != Status::Idle || self.input != line {
            return false;
        }
        // The oldest line, so enhancing an enhancement and pressing Escape lands on what the person
        // wrote and not on the rewrite before this one.
        let original = self.enhanced.clone().unwrap_or_else(|| line.to_string());
        self.replace_the_box(text, false);
        self.enhanced = Some(original);
        true
    }

    /// Whether the line in the box is an enhancement, which Escape and Ctrl-C put the original back
    /// over and Enter sends as a prompt and never as a command.
    pub fn enhanced_pending(&self) -> bool {
        self.enhanced.is_some() && !self.input.trim().is_empty()
    }

    /// End an enhancement the box was holding, where the box has since been emptied.
    ///
    /// Asked before each key and each paste, for the reason [`Session::drop_a_wiped_handoff`] is: the
    /// one edit that leaves the box empty is the one that decides the next thing typed is a new line
    /// and not the enhancement being edited.
    pub fn drop_a_wiped_enhancement(&mut self) {
        if self.input.trim().is_empty() {
            self.enhanced = None;
        }
    }

    /// Put back the line the enhancement in the box replaced (INPUT-48).
    ///
    /// What is in the box now is kept as the draft Up brings back, as clearing it does, so an edit
    /// made to the enhancement is not lost with it. Once the original is back the box holds an
    /// ordinary line, and the next Escape clears it as it clears any.
    pub fn restore_unenhanced(&mut self) {
        if self.status != Status::Idle {
            return;
        }
        let Some(original) = self.enhanced.take() else {
            return;
        };
        self.replace_the_box(original, true);
    }

    /// Hold the prompt the session beginning now is to open with.
    pub fn hand_over(&mut self, prompt: String) {
        self.handed_over = Some(prompt);
    }

    /// Hold a prompt from the command line for the session beginning now to open with (CLI-31).
    ///
    /// It arrives whole from outside the box, as a paste does, and is drawn as the person's own line,
    /// so it loses what a paste loses and the count is said (PASTE-10). Sent as it came, a message
    /// spelled in characters nothing draws would reach the planner as words nobody read.
    pub fn hand_over_from_the_command_line(&mut self, prompt: &str) {
        let (text, removed) = crate::invisible::without_invisible(&normalised(prompt));
        if removed > 0 {
            self.note(t!(cli_prompt_invisible_removed, count = removed));
        }
        self.hand_over(text);
    }

    /// Send the prompt [`Session::hand_over`] held, as the person's own line.
    ///
    /// It goes through [`Session::submit`], the path a prompt they typed takes, because that is what
    /// it is: they read it and chose to send it. The line a handoff holds is the brief as the box
    /// showed it, so `submit` reads the names the person typed there and none from a folded paste
    /// (NAME-12). A line already in the box by now is kept as the draft Up brings back first.
    pub fn start_handed_over(&mut self) -> Option<String> {
        if self.status != Status::Idle {
            return None;
        }
        let prompt = self.handed_over.take()?;
        if !self.input.trim().is_empty() {
            self.history.keep_draft(self.input.clone());
        }
        self.set_input(prompt);
        self.submit()
    }

    /// Whether the armed command line is the private form, whose output is never recorded.
    pub fn shell_private(&self) -> bool {
        self.shell && self.shell_private
    }

    /// Take the current line as a command to run, if shell mode is on and there is one.
    ///
    /// Leaves shell mode, so the next line is a prompt again: the mode lasts for one command, the
    /// way it does in the interface this follows. The line is recorded in the prompt history, since
    /// a command someone ran is a line they may well want back.
    pub fn submit_command(&mut self) -> Option<String> {
        if self.status != Status::Idle || !self.shell {
            return None;
        }
        let line = self.input.trim().to_string();
        if line.is_empty() {
            return None;
        }
        self.set_input(String::new());
        self.shell = false;
        self.completion = 0;
        self.remember(&line);
        self.transcript.push(Entry::shell(line.clone()));
        self.scroll = 0;
        Some(line)
    }

    /// Record a prompt as sent, in this session and on disk.
    ///
    /// One place rather than three, because a prompt reaches the history from three of them and
    /// what is recorded beside it has to be the same each time. Nothing is written for a prompt
    /// the history collapsed into the one before it: the file would hold the second copy that the
    /// session in front of the person does not.
    ///
    /// What is written is the line with its markers settled, because the session that recalls it
    /// staged none of them.
    fn remember(&mut self, prompt: &str) -> crate::history::Ticket {
        // The one place every line the box sends reaches, so a prompt, a command, a shell line and
        // a line that waits for the turn are each read once (PANEL-16).
        self.note_typed(prompt);
        let project = self.project();
        let stored = self.history.push(self.recallable(prompt), project).cloned();
        if let (true, Some(entry)) = (self.persist, stored) {
            bravebot_session::store::append_history(&entry);
        }
        self.history.ticket()
    }

    /// The workspace root the session is in, as a path. Empty for a session built without one.
    pub(crate) fn workspace_root(&self) -> Option<std::path::PathBuf> {
        match self.workspace.as_os_str().is_empty() {
            true => None,
            false => Some(self.workspace.clone()),
        }
    }

    /// The workspace a prompt is recorded as having been sent from.
    ///
    /// `None` for a session built without one, which is every session in a test: a prompt recorded
    /// against the process's working directory would file the suite's prompts under whatever
    /// directory cargo happened to run in.
    pub(crate) fn project(&self) -> Option<String> {
        match self.workspace.as_os_str().is_empty() {
            true => None,
            false => Some(self.workspace.display().to_string()),
        }
    }

    /// Reuse the latest failed turn's transcript reason in the fixed status area.
    pub fn failure_said(&self) -> Option<&str> {
        self.finished.filter(|finished| finished.failed())?;
        self.transcript
            .iter()
            .rev()
            .find(|entry| entry.speaker == Speaker::Failure && !entry.by_voice)
            .map(|entry| entry.text.as_str())
    }

    /// The spinner glyph for this moment, for a command in flight.
    pub fn spinner(&self) -> &'static str {
        crate::indicator::glyph_at(self.elapsed())
    }

    /// How long the command in flight has been running, in the words the indicator uses.
    pub fn elapsed_words(&self) -> String {
        crate::indicator::format_elapsed(self.elapsed())
    }

    /// Note that a command is running, so the box shows it rather than an empty prompt.
    ///
    /// Through [`Session::back_to_the_tail`], because the command starting is not always a press:
    /// one that waited in the queue is run as the turn ends, and nothing closes a view when a turn
    /// ends.
    pub fn begin_command(&mut self) {
        // The menu a right click opened while a turn ran holds the input, and the loop that runs a
        // command reads only the keys that stop it, so one left up would shut those out (MOUSE-52).
        self.close_the_menu();
        self.status = Status::Running;
        self.started = Some(Instant::now());
        self.command_output.clear();
        self.command_earlier = 0;
        self.back_to_the_tail();
    }

    /// Note that it finished, whatever came of it.
    ///
    /// What it printed so far goes with it. What the command's result releases is drawn by
    /// [`Session::printed`] in its place, and a command that released nothing leaves nothing of it.
    pub fn finish_command(&mut self) {
        self.status = Status::Idle;
        self.started = None;
        self.command_output.clear();
        self.command_earlier = 0;
    }

    /// Note that it ended because it was stopped or ran out of time, and keep what it had printed.
    ///
    /// The rows become an entry, since a person stops a command from what it has printed and would
    /// lose the reason with them. The entry is for the screen alone: the command released nothing,
    /// so nothing of it is recorded in the conversation (SHELL-7). Where the rows held only the end
    /// of it, the entry begins with the line saying how many came before. Whether anything was
    /// kept, so the caller can say it was not sent.
    pub fn finish_stopped_command(&mut self) -> bool {
        let kept = self
            .command_so_far()
            .map(|(text, earlier)| (text.trim_end().to_string(), earlier))
            .filter(|(text, _)| !text.is_empty());
        self.finish_command();
        let Some((text, earlier)) = kept else {
            return false;
        };
        let text = match earlier {
            0 => text,
            count => format!("{}\n{text}", t!(transcript_earlier_lines, count = count)),
        };
        self.transcript
            .push(Entry::output_for_the_screen_alone(text));
        self.back_to_the_tail();
        true
    }

    /// Add what the running command has printed since the last frame to what is drawn of it.
    ///
    /// The view does not move for it, as it does not for [`Session::streaming`]: a chunk lands
    /// several times a second for as long as the command prints, and putting the view back for each
    /// would leave nobody able to scroll back while it runs. A view at the tail follows what
    /// arrives, since `scroll` is 0 there.
    ///
    /// Only the end is kept, [`COMMAND_LINES`] lines and [`COMMAND_BYTES`] bytes of it, a last line
    /// with no newline yet being one of the lines. The lines before it are counted so the drawing
    /// can say so. The released text that replaces it when the command ends is whole.
    ///
    /// Looked at from the end, and a piece that fills what is kept alone is cut before anything is
    /// looked at in it: this runs between frames, and a command that prints faster than they are
    /// drawn hands it a great deal at once.
    pub fn command_printing(&mut self, text: &str) {
        if text.is_empty() {
            return;
        }
        let mut text = text;
        if text.len() > COMMAND_BYTES {
            let mut from = text.len() - COMMAND_BYTES;
            while !text.is_char_boundary(from) {
                from += 1;
            }
            self.command_earlier +=
                self.command_output.matches('\n').count() + text[..from].matches('\n').count();
            self.command_output.clear();
            text = &text[from..];
        }
        self.command_output.push_str(text);

        let newlines_kept = match self.command_output.ends_with('\n') {
            true => COMMAND_LINES,
            false => COMMAND_LINES - 1,
        };
        let mut cut = self
            .command_output
            .rmatch_indices('\n')
            .nth(newlines_kept)
            .map_or(0, |(at, _)| at + 1);
        let over = (self.command_output.len() - cut).saturating_sub(COMMAND_BYTES);
        if over > 0 {
            cut += over;
            while !self.command_output.is_char_boundary(cut) {
                cut += 1;
            }
        }
        self.command_earlier += self.command_output[..cut].matches('\n').count();
        self.command_output.drain(..cut);
    }

    /// What the running command has printed, and how many lines came before it, or `None` while it
    /// has printed nothing.
    pub fn command_so_far(&self) -> Option<(&str, usize)> {
        (!self.command_output.is_empty()).then_some((&self.command_output, self.command_earlier))
    }

    /// Show what a command printed, or that it printed nothing.
    ///
    /// Through [`Session::back_to_the_tail`], for the reason [`Session::begin_command`] is: what a
    /// command captured lands when it finishes rather than when anybody asks to see it, and a person
    /// who opened a view while it ran is reading that view.
    pub fn printed(&mut self, text: &str) {
        self.print(text, Entry::output);
    }

    /// Show what a command run privately printed, with a line saying it went no further.
    ///
    /// The output is for the screen alone, so an export does not write it (SESSION-17).
    pub fn printed_privately(&mut self, text: &str) {
        self.print(text, Entry::output_for_the_screen_alone);
        self.transcript.push(Entry::system(t!(shell_kept_private)));
        self.back_to_the_tail();
    }

    /// What a command printed as an entry made by `output`, or the note that it printed nothing.
    fn print(&mut self, text: &str, output: fn(String) -> Entry) {
        if text.trim().is_empty() {
            self.transcript.push(Entry::system(t!(session_no_output)));
        } else {
            self.transcript.push(output(text.trim_end().to_string()));
        }
        self.back_to_the_tail();
    }

    /// Take the current input as a prompt, if there is one.
    ///
    /// Clears the field and records the prompt in the transcript, so the display reflects
    /// the submission even before a reply arrives.
    ///
    /// A folded paste is put back to its words here, which is where the line stops being
    /// something being typed and becomes something that was sent.
    pub fn submit(&mut self) -> Option<String> {
        if self.status != Status::Idle {
            return None;
        }
        let typed = self.input.trim().to_string();
        if typed.is_empty() {
            return None;
        }
        let prompt = self.unfolded(&typed);
        // Recorded here rather than in `begin_turn`, because a queued prompt was recorded when it
        // was queued: from the person's side that is when they sent it. Before the line is taken,
        // because taking it clears what the markers in it stand for.
        let recall = self.remember(&prompt);
        // Settled from the line as it was typed, since that is where the markers are. Everything
        // still named goes; a marker the user deleted is an attachment they took off, and it goes
        // nowhere. Pictures settle the same way and at the same moment, since a marker rubbed out
        // means the same thing whether the thing behind it was dropped or pasted.
        let taken = self.take_line(&typed);
        // The line as the box showed it, which a loop's ticks and a stop's put-back also keep.
        let begun = self.begin_turn(
            prompt,
            taken,
            vec![recall],
            NamesFrom::the_box_line(typed.clone()),
        );
        // Read from the line as the box held it, which the person typed, and it decides only whether
        // the row under the box says the word went to the model (CMD-2).
        self.leave_word_sent = crate::command_table::is_a_lone_leave_word(&typed);
        self.command_sent_as_prompt = crate::command_table::is_a_command_given_words(&typed);
        Some(begun)
    }

    /// Whether what the session is working on is a turn, rather than a compaction, an aside or
    /// another of the loops that share the working status.
    pub fn a_turn_is_running(&self) -> bool {
        self.status == Status::Working && self.turn_in_flight
    }

    /// Marks a turn in flight so a test can open the form while one runs.
    ///
    /// The form tests are a separate binary, which links this library built without `cfg(test)`.
    pub fn pretend_a_turn_is_running(&mut self) {
        self.status = Status::Working;
        self.turn_in_flight = true;
    }

    /// The oldest loop repeating a prompt, where one is running: the only one in a session that
    /// holds one, and some loop at all exactly when any is live.
    pub fn looping(&self) -> Option<&crate::loops::Running> {
        self.looping.oldest()
    }

    /// Every loop repeating a prompt, numbered and oldest first.
    pub fn loops(&self) -> &crate::loops::Loops {
        &self.looping
    }

    /// Start repeating a prompt, and give back the first tick to send now.
    ///
    /// The first tick goes immediately rather than after a wait. Somebody who has just asked for
    /// something every five minutes wants to see it happen, and a loop whose first sign of life
    /// is five minutes of nothing is one nobody can tell is running.
    ///
    /// `pasted` is what the person pasted into the line they typed `/loop` on, and it goes with the
    /// first tick: that tick is the turn the picture was pasted into, and it is a turn like any
    /// other. Every tick after it sends the same words with the marker put back, because the picture
    /// went with the tick that took it and a loop sends the same line however long it runs.
    ///
    /// `names` is where the loop's ticks read their `@` names from (NAME-12): the line the box
    /// showed when `/loop` was typed, or nothing.
    ///
    /// `None` where the session is not free to start a turn, since the first tick is a turn like
    /// any other and there is nowhere to put it.
    pub fn start_loop(
        &mut self,
        request: crate::loops::Request,
        pasted: Vec<AttachedImage>,
        attached: Vec<Attached>,
        names: NamesFrom,
    ) -> Option<String> {
        if self.status != Status::Idle {
            self.note(t!(loop_busy));
            return None;
        }
        // Refused rather than replacing one: the person typed every loop that is live, and the
        // cost of one more is the cost of another turn on every tick.
        if self.looping.is_full() {
            self.note(t!(loop_full, count = crate::loops::MAX_LIVE));
            return None;
        }
        // The other half of the rule `start_goal` states: one thing at a time, whichever of the
        // two was asked for second.
        if bravebot_agent::goal::taken_off_by_a_loop(&mut self.goal) {
            self.note(t!(loop_replaces_goal));
        }
        // A person typing `/loop` is present and means it, so their request stands and the
        // watches end saying so. A turn asking for a watch under a loop is refused instead: a
        // turn that silently took somebody's loop off would be ending work they are waiting on.
        self.end_watches_for_another_kind();

        let (adjusted, pacing) = (request.adjusted, request.pacing);
        let pasted_a_picture = !pasted.is_empty();
        let mut running = crate::loops::Running::begin(request).names_as(names);
        if !pasted.is_empty() || !attached.is_empty() {
            // Nothing is said about a dropped file, because a later tick is sent its name and a name
            // is something the turn can act on: it reads the file through the gate it reads any other
            // file through, so what the later ticks lose is a round trip rather than the file.
            let settled = put_back_to_words(
                &put_back_to_names(running.prompt(), &attached),
                &pasted,
                "a picture goes with the first tick of a loop, and this is a later one",
            );
            running = running.carrying(crate::loops::Carried { pasted, attached }, settled);
        }
        // Numbered before anything is said about it, so what is said is the number it has.
        let number = self.looping.start(running);

        match adjusted {
            Some(crate::loops::Held::Raised(every)) => {
                self.note(t!(loop_interval_raised, every = crate::loops::spell(every)))
            }
            Some(crate::loops::Held::Capped(every)) => {
                self.note(t!(loop_interval_capped, every = crate::loops::spell(every)))
            }
            None => {}
        }
        match pacing {
            crate::loops::Pacing::Every(every) => self.note(t!(
                loop_started_every,
                number = number,
                every = crate::loops::spell(every)
            )),
            crate::loops::Pacing::SelfPaced => {
                self.note(t!(loop_started_self_paced, number = number))
            }
            // Not started here: `/after` sends nothing now, and [`Session::start_after`] says so.
            crate::loops::Pacing::Once(_) => {}
        }

        // Said before the first tick goes, because it is about every tick after it: somebody who
        // pasted a screenshot into a loop is owed the difference between the turn that sees it and
        // the ones that read a sentence in its place.
        if pasted_a_picture {
            self.note(t!(paste_with_the_first_tick));
        }
        self.dispatch_tick_of(number)
    }

    /// Start a turn on a person's task, addressed to the definition they named.
    ///
    /// The task is the prompt and goes into the transcript and the conversation like any other,
    /// because the exchange is the session's own rather than a delegate's to report on
    /// (ADDRESS-9). Only the name is held apart, for the one turn that takes it.
    pub fn address(
        &mut self,
        addressed: Addressed,
        task: &str,
        pasted: Vec<AttachedImage>,
        attached: Vec<Attached>,
        names: NamesFrom,
    ) -> String {
        self.addressing = Some(addressed);
        // The task is the line without the pick's marker, which need not be a stretch of the line,
        // so the line is the one the box showed and not the task (NAME-12).
        self.begin_composed_turn_with(task.to_string(), (attached, pasted), names)
    }

    /// Where the names of the turn in flight are read from (NAME-12). Nothing for a turn the driver
    /// began from its own sentences.
    pub fn names_of_the_turn(&self) -> &NamesFrom {
        &self.turn_names
    }

    /// Begin the turn `/init` is, or say why there is none (CMD-13).
    ///
    /// An existing `AGENTS.md` is a refusal and not a question: the turn is never started, so
    /// nothing is read and nothing is offered a write over a file somebody wrote.
    pub fn start_init(&mut self) -> Option<String> {
        if crate::init_command::already_there(&self.workspace) {
            self.note(t!(init_already_there, file = crate::init_command::FILE));
            return None;
        }
        self.driver_prompt_pending = true;
        // The sentence is the driver's and holds no `@`, so the turn names nothing.
        Some(self.begin_turn(
            crate::init_command::PROMPT.to_string(),
            (Vec::new(), Vec::new()),
            Vec::new(),
            NamesFrom::nothing(),
        ))
    }

    /// Begin a consolidation or a carry-over. The prompt is this program's, so it names nothing.
    ///
    /// The turn is begun when the prompt is chosen, so a memory edit sees it running before the
    /// gate. A refusal then calls [`Session::drop_a_drivers_turn`], which takes the entry back
    /// without putting the prompt in the box.
    pub(crate) fn begin_a_drivers_turn(&mut self, prompt: String) -> String {
        self.driver_prompt_pending = true;
        self.begin_turn(
            prompt,
            (Vec::new(), Vec::new()),
            Vec::new(),
            NamesFrom::nothing(),
        )
    }

    /// Begin a turn whose prompt the driver wrote around words the person typed after a command.
    ///
    /// The prompt is not part of the line the box handed over, so the line is passed as `names`: the
    /// names the turn reads are the ones typed on that line and never the words a paste on it stood
    /// for (NAME-12).
    fn begin_composed_turn(&mut self, prompt: String, names: NamesFrom) -> String {
        self.begin_composed_turn_with(prompt, (Vec::new(), Vec::new()), names)
    }

    /// [`Session::begin_composed_turn`] for a turn that carries what the line named.
    fn begin_composed_turn_with(
        &mut self,
        prompt: String,
        taken: (Vec<Attached>, Vec<AttachedImage>),
        names: NamesFrom,
    ) -> String {
        self.begin_turn(prompt, taken, Vec::new(), names)
    }

    pub(crate) fn set_board_target(&mut self, count: usize) -> Option<String> {
        let (view, _) = self.board.as_ref()?;
        view.target.set(count);
        if self.a_turn_is_running() {
            return None;
        }
        self.board_edited = true;
        if count == 0
            || !view.groups[0]
                .tasks
                .iter()
                .any(|task| matches!(task.waiting, Some(bravebot_core::board::Wait::Slot)))
        {
            return None;
        }
        self.board_top = None;
        self.board_release = true;
        self.driver_prompt_pending = true;
        Some(self.begin_composed_turn(t!(board_release_report).to_string(), NamesFrom::nothing()))
    }

    pub(crate) fn confirm_retry(&mut self, choice: bravebot_core::board::Retry) -> String {
        let prompt = t!(board_retry_report, id = choice.id());
        self.confirmed_retry = Some(choice);
        self.driver_prompt_pending = true;
        self.begin_composed_turn(prompt, NamesFrom::nothing())
    }

    /// Begin the turn `/review` is (CMD-18).
    pub fn start_review(
        &mut self,
        asked: &crate::review_command::Asked,
        names: NamesFrom,
    ) -> String {
        self.driver_prompt_pending = true;
        self.begin_composed_turn(crate::review_command::prompt(asked), names)
    }

    /// Begin the turn `/help` is (CMD-24).
    pub fn start_help(&mut self, question: &str, names: NamesFrom) -> String {
        self.driver_prompt_pending = true;
        self.begin_composed_turn(crate::help_command::prompt(question), names)
    }

    /// Put the release notes `/changelog` shows in the transcript (CMD-25).
    ///
    /// `release` is what the build carries for `running`, which is the newest release's where the
    /// changelog has no heading for that version, and `None` where it carries no release at all.
    pub fn report_changelog(
        &mut self,
        running: &str,
        release: Option<crate::help_command::Release<'_>>,
    ) {
        let Some(release) = release else {
            self.note(t!(changelog_none));
            return;
        };
        let (heading, notes) = crate::help_command::shown(&release, running);
        self.note(format!("{heading}\n{notes}"));
    }

    /// Put the whole plan in the transcript, as `/todos` does, or say there is none (VIEW-37).
    ///
    /// The rows as they stand, whether the turn that wrote them is still running or not, and
    /// whether a turn is running now, which decides how a row still to do is drawn (PANEL-10). Both
    /// are kept as of the press. Nothing here reads a task's text: the heading counts statuses, and
    /// the rows go to the entry to be drawn.
    pub fn report_plan(&mut self) {
        let rows = self.plan().to_vec();
        if rows.is_empty() {
            self.note(t!(todos_none));
            return;
        }
        let counted = |status| rows.iter().filter(|row| row.status == status).count();
        let done = counted(bravebot_core::todo::Status::Done);
        let cancelled = counted(bravebot_core::todo::Status::Cancelled);
        // As the planner's own result says it, which counts the cancelled rows apart.
        let heading = if cancelled == 0 {
            t!(todos_heading, done = done, total = rows.len())
        } else {
            t!(
                todos_heading_cancelled,
                done = done,
                total = rows.len(),
                cancelled = cancelled
            )
        };
        let left_open = !self.a_turn_is_running();
        self.transcript
            .push(Entry::printed_plan(heading, rows, left_open));
    }

    /// Whether the turn starting now sends a prompt the driver wrote, without taking the answer.
    pub fn driver_prompt_is_pending(&self) -> bool {
        self.driver_prompt_pending
    }

    /// Whether the turn starting now sends a prompt the driver wrote, as `/init`, `/review` and
    /// `/help` do.
    /// Taken once.
    pub fn take_driver_prompt(&mut self) -> bool {
        std::mem::take(&mut self.driver_prompt_pending)
    }

    /// Carry out `/event` with the words after it, which the person typed (SERVERS-29): with none,
    /// say which servers left events waiting, as an alias and a count each; with a server and one
    /// of the fixed questions, ask for the oldest event of that server to be read in the next turn;
    /// with anything else, say what the command takes. Nothing an event holds is read or shown.
    pub fn ask_about_events(&mut self, argument: &str) {
        use bravebot_agent::server_events::{Asked, listing, parse_command};
        match parse_command(argument) {
            Asked::List => {
                for line in listing(self.servers.session.as_ref()) {
                    self.note(line);
                }
            }
            Asked::Read(alias, question) => {
                self.note(t!(
                    event_command_asked,
                    alias = alias.as_str(),
                    question = question.name()
                ));
                self.event_read = Some((alias, question));
            }
            Asked::Refused(said) => self.note(said),
        }
    }

    /// Which servers have events waiting and how many each, for the hint line (SERVERS-29). An alias
    /// and a number, as the servers' session counted them.
    pub fn events_waiting(&self) -> &[(String, usize)] {
        &self.events_waiting
    }

    /// Record which servers have events waiting, and whether that differs from what was recorded.
    /// The one place the figure is written, whether it comes from a look at the servers or from a
    /// test.
    pub(crate) fn note_events_waiting(&mut self, waiting: Vec<(String, usize)>) -> bool {
        let changed = self.events_waiting != waiting;
        self.events_waiting = waiting;
        changed
    }

    /// Look at the servers' pipes for events, where the last look was at least [`EVENT_LOOK_EVERY`]
    /// ago, say what it took in as notes, and record how many wait for each server. Whether what is
    /// drawn changed: the hint line's figure, or a note added.
    ///
    /// Called by the loop at rest only, so no turn is calling a server while this reads one. It
    /// starts nothing and no event begins a turn: an event is a count here, and what it holds is
    /// neither read nor kept (the servers' session holds it, in a quarantined slot). Each note is a
    /// fixed sentence naming the alias the person gave the server and a number, so it says that
    /// events waited or were dropped and nothing of what they hold. The hint line still shows how
    /// many wait, and `/event` lists them.
    pub fn look_for_events(&mut self, now: std::time::Instant) -> bool {
        let due = self
            .events_looked_at
            .is_none_or(|last| now.saturating_duration_since(last) >= EVENT_LOOK_EVERY);
        if !due {
            return false;
        }
        self.events_looked_at = Some(now);
        let Some(servers) = self.servers.session.as_ref() else {
            return self.note_events_waiting(Vec::new());
        };
        let said = servers.look_for_events();
        let waiting = servers.events_waiting();
        let spoke = !said.is_empty();
        for sentence in said {
            self.note(sentence);
        }
        self.note_events_waiting(waiting) || spoke
    }

    /// The event read the person asked for with `/event`, for the turn starting now to carry.
    /// Taken once, so no later turn inherits it.
    pub fn take_event_read(&mut self) -> Option<(String, bravebot_core::processor::EventQuestion)> {
        self.event_read.take()
    }

    /// The definition the turn starting now was addressed to, taken so no later turn inherits it.
    ///
    /// Falls back to the session's standing definition where no `/agent` line named one. That one
    /// is not taken, because every turn of a session started under `--agent` addresses it (CLI-17).
    pub fn take_addressing(&mut self) -> Option<Addressed> {
        self.addressing.take().or_else(|| self.standing.clone())
    }

    /// Work every turn of this session under `definition`, from the first one on.
    ///
    /// For the caller that read the name off the command line, and for `address_the_row`, which the
    /// bots layout calls with the row's definition (ADDRESS-3). Neither is a turn.
    /// Nothing clears it. A session started under a definition keeps it until the session ends, and
    /// a person who wants the planner back starts a new session.
    ///
    /// A model the definition names becomes the session's model, because every turn asks for it,
    /// so the window, the effort level and `/status` have to be that model's. It ranks above the
    /// session, project and global layers ([`Session::sync_model`] settles the model from all of
    /// them), so a directory change that reads another project's pick leaves it in force. It is
    /// not recorded as a pick, so a later session without `--agent` opens on the model it would
    /// have.
    pub fn work_under(&mut self, definition: Addressed) {
        self.standing = Some(definition);
        self.standing_by_setting = false;
        self.sync_model();
    }

    /// Carry these words in the system prompt of every turn this session sends (CLI-19).
    pub fn with_system_prompts(
        mut self,
        system_prompts: bravebot_agent::turn::SystemPrompts,
    ) -> Self {
        self.system_prompts = system_prompts;
        self
    }

    /// The words the command line put in the system prompt of every turn this session sends.
    pub fn system_prompts(&self) -> &bravebot_agent::turn::SystemPrompts {
        &self.system_prompts
    }

    /// Say that the `agent` setting is what chose the definition this session works under.
    pub fn standing_chosen_by_setting(&mut self) {
        self.standing_by_setting = true;
    }

    /// Whether the `agent` setting, and not the command line or a record, chose the definition.
    pub fn standing_is_by_setting(&self) -> bool {
        self.standing_by_setting
    }

    /// The definition every turn of this session addresses, where it was started under one.
    pub fn standing_definition(&self) -> Option<&Addressed> {
        self.standing.as_ref()
    }

    /// The condition this session is working towards, where one is set.
    pub fn goal(&self) -> Option<&crate::goals::Running> {
        self.goal.as_ref()
    }

    /// The goal turns are told about and judged against: the one that is set, unless the person
    /// has held it still.
    ///
    /// The one place that decides it, so a turn's prompt and the check after it cannot disagree.
    pub fn goal_in_force(&self) -> Option<&crate::goals::Running> {
        self.goal().filter(|goal| !goal.is_paused())
    }

    /// Work towards a condition from the next turn on.
    ///
    /// Nothing is sent. A goal has a condition and no prompt, so there is no line here that
    /// anybody endorsed and nothing for a turn to be about: what a goal keeps going is whatever
    /// the person asks for next.
    pub fn start_goal(&mut self, condition: String) {
        let said = t!(goal_set, condition = &condition);
        let goal = crate::goals::Running::begin(
            condition,
            self.tokens.saturating_add(self.progress.tokens),
            self.turn_in_flight,
        );
        // One at a time. Both of these keep a session working without anybody typing, and a loop
        // whose ticks were each held open by a goal is neither of the two things a person asked
        // for: the interval stops meaning anything, and the condition is judged against a turn
        // that was going to be repeated anyway. The rule is `bravebot_agent::goal::start`, which
        // the desktop bridge calls too.
        let started = bravebot_agent::goal::start(&mut self.goal, &mut self.looping, goal);
        if started.replaced {
            self.note(t!(goal_replaced));
        }
        if !started.loops_ended.is_empty() {
            self.note(t!(goal_replaces_loop));
        }
        self.end_watches_for_another_kind();
        self.note(said);
    }

    /// Add what a turn did to the session's record (OPEN-1) and to the goal's, where a goal is set
    /// (GROUND-4).
    pub fn worked(&mut self, work: bravebot_agent::Work) {
        self.work.then(work);
        if let Some(goal) = self.goal.as_mut() {
            goal.worked(work);
        }
    }

    /// Take the goal off without saying anything, and say whether there was one.
    ///
    /// For the endings that have their own sentence. A message is chosen by a name written in the
    /// source rather than passed in, so the caller that knows which ending this is is the caller
    /// that has to say it.
    pub fn drop_goal(&mut self) -> bool {
        self.goal.take().is_some()
    }

    /// Take the goal off because somebody asked, and say whether there was one.
    pub fn clear_goal(&mut self) -> bool {
        let cleared = self.drop_goal();
        if cleared {
            self.note(t!(goal_cleared));
        }
        cleared
    }

    /// Hold the goal still because somebody asked, and say so. Where there is none, or it is
    /// already held, say that instead.
    ///
    /// The condition and the rounds spent stay where they are, and nothing about the goal is put
    /// in a turn or put to the judge until it is resumed.
    pub fn pause_goal(&mut self) {
        match self.goal.as_mut().map(crate::goals::Running::pause) {
            None => self.note(t!(goal_none)),
            Some(true) => self.note(t!(goal_paused)),
            Some(false) => self.note(t!(goal_already_paused)),
        }
    }

    /// Arm a held goal again because somebody asked, and say so.
    pub fn resume_goal(&mut self) {
        match self.goal.as_mut().map(crate::goals::Running::resume) {
            None => self.note(t!(goal_none)),
            Some(true) => self.note(t!(goal_resumed)),
            Some(false) => self.note(t!(goal_not_paused)),
        }
    }

    /// Take the goal off because it has been met, and say so.
    pub fn goal_met(&mut self, reason: String) {
        let usage = self.goal_usage();
        if !self.drop_goal() {
            return;
        }
        if reason.is_empty() {
            self.note(t!(goal_met_unsaid));
        } else {
            self.note(t!(goal_met, reason = &reason));
        }
        self.note_usage(usage);
    }

    /// How long the goal has run and what the session has spent since it was armed, in words, or
    /// `None` where there is no goal.
    ///
    /// A turn is charged to the session only when it ends, so what the turn in flight has spent so
    /// far is added, or the figure would sit still until the turn is over.
    fn goal_usage(&self) -> Option<String> {
        let goal = self.goal.as_ref()?;
        Some(t!(
            goal_usage,
            elapsed = crate::indicator::format_elapsed(goal.elapsed(Instant::now())),
            tokens = crate::status::tokens(goal.spent(self.spent_tokens()))
        ))
    }

    /// Say what a goal that has just ended cost. Taken before the goal is dropped, so it is passed
    /// in.
    fn note_usage(&mut self, usage: Option<String>) {
        if let Some(usage) = usage {
            self.note(usage);
        }
    }

    /// Say what the goal is, or that there is none.
    ///
    /// What the bare command answers. The last verdict is part of it: a goal that has been judged
    /// three times and keeps hearing the same thing is one a person wants to reword rather than
    /// wait out.
    pub fn report_goal(&mut self) {
        let Some(goal) = self.goal.as_ref() else {
            self.note(t!(goal_none));
            return;
        };
        let condition = goal.condition().to_string();
        let last = goal.last_reason().map(str::to_string);
        let usage = self.goal_usage();
        self.note(t!(goal_active, condition = &condition));
        self.note_usage(usage);
        match last {
            Some(reason) => self.note(t!(goal_last_check, reason = &reason)),
            None => self.note(t!(goal_never_checked)),
        }
    }

    /// Record that the goal was not met, and give back the prompt that sends the work back.
    ///
    /// `None` where the goal has spent its rounds, which ends it, or where consecutive rounds made
    /// no tool call, which leaves it set. The reason is kept either way, so a goal that has just
    /// given up can still say what it kept hearing.
    pub fn goal_not_met(&mut self, reason: String) -> Option<String> {
        self.goal_judged(Ok(bravebot_agent::goal::Verdict::NotMet { reason }))
    }

    /// Act on what a check of the goal came back with, and give back the prompt that sends the
    /// work back where there is one.
    ///
    /// `Err` is a check whose request failed, carrying what a person can be told about it.
    pub fn goal_judged(
        &mut self,
        judged: Result<bravebot_agent::goal::Verdict, String>,
    ) -> Option<String> {
        use bravebot_agent::goal::Settled;
        // Counted off the turn that was just judged, before the next one moves the mark.
        let tool_calls = self.transcript
            [self.turn_start.transcript_len.min(self.transcript.len())..]
            .iter()
            .filter(|entry| entry.speaker == Speaker::Tool)
            .count();
        // Taken before the decision, which may drop the goal the figure is read from.
        let usage = self.goal_usage();

        // `settle` decides, in the order GOAL-6 gives: a paused goal or one taken off ignores the
        // verdict, a failed check ends the goal, and only a verdict of not-yet sends the work back.
        match bravebot_agent::goal::settle(&mut self.goal, judged, tool_calls) {
            Settled::Ignored => None,
            Settled::Failed { problem } => {
                self.note(t!(goal_failed, problem = problem));
                None
            }
            Settled::Met { reason } => {
                if reason.is_empty() {
                    self.note(t!(goal_met_unsaid));
                } else {
                    self.note(t!(goal_met, reason = &reason));
                }
                self.note_usage(usage);
                None
            }
            Settled::Impossible { reason } => {
                self.note(t!(goal_impossible, reason = &reason));
                self.note_usage(usage);
                None
            }
            Settled::Unreadable => {
                self.note(t!(goal_unreadable));
                None
            }
            Settled::Quarantined => {
                self.note(t!(goal_quarantined));
                None
            }
            Settled::Spent { rounds, reason } => {
                self.note(t!(goal_spent, rounds = rounds));
                self.note_usage(usage);
                // The sentence `/goal` answers with, said here because there is no goal left to
                // ask: the round that spent the budget is the one whose reason a person wants,
                // and this is the only place it is ever reported.
                if !reason.is_empty() {
                    self.note(t!(goal_last_check, reason = &reason));
                }
                None
            }
            Settled::Stalled { reason } => {
                // The goal stays set, as it does for a turn somebody stopped (GOAL-10): the next
                // prompt is judged against it again.
                self.note(t!(goal_stalled));
                if !reason.is_empty() {
                    self.note(t!(goal_last_check, reason = &reason));
                }
                None
            }
            Settled::CarryOn { prompt, reason } => {
                if reason.is_empty() {
                    self.note(t!(goal_not_met_unsaid));
                } else {
                    self.note(t!(goal_not_met, reason = &reason));
                }
                // The driver's sentence quoting a judge, so the turn names nothing.
                Some(self.begin_turn(
                    prompt,
                    (Vec::new(), Vec::new()),
                    Vec::new(),
                    NamesFrom::nothing(),
                ))
            }
        }
    }

    /// Say where each listed memory is kept and what the map says of it (MEMORY-12), one note
    /// each, or that no definition keeps one. Paths and standings only: nothing a file holds is
    /// read to say them.
    pub fn report_memories(&mut self, memories: &[bravebot_agent::memory::Listed]) {
        if memories.is_empty() {
            self.note(t!(memory_none));
            return;
        }
        for memory in memories {
            self.note(standing_line(memory, memory.standing));
        }
    }

    /// Write out the records of the memory `name` that hold on `date`, then the text that belongs
    /// to no record, which has no date and so always holds (MEMORY-17).
    ///
    /// For the person: a note is drawn in the transcript and is no part of the conversation.
    pub fn report_memory_records(
        &mut self,
        name: &str,
        date: &str,
        parsed: &bravebot_agent::memory::records::Parsed,
    ) {
        let holding = parsed.holding_on(date);
        self.note(t!(
            memory_records_heading,
            name = name,
            date = date,
            count = holding.len()
        ));
        for record in holding {
            let id = record.id.to_string();
            let from = record.valid_from.as_str();
            let heading = match &record.invalid_at {
                Some(until) => t!(memory_record_until, id = id, from = from, until = until),
                None => t!(memory_record, id = id, from = from),
            };
            self.note(format!("{heading}\n{}", record.body));
        }
        if !parsed.notes.is_empty() {
            self.note(format!(
                "{}\n{}",
                t!(memory_records_notes),
                parsed.notes.join("\n\n")
            ));
        }
        if parsed.unread_lines > 0 {
            self.note(t!(memory_records_unread, count = parsed.unread_lines));
        }
    }

    /// Say why `/memory show` or `/memory delete` did nothing to the memory `listed` (MEMORY-17).
    /// `id` is the record a deletion named.
    pub fn report_memory_refusal(
        &mut self,
        listed: &bravebot_agent::memory::Listed,
        id: Option<usize>,
        refusal: bravebot_agent::memory::records::Refusal,
    ) {
        use bravebot_agent::memory::records::Refusal;
        let name = listed.name.as_str();
        let id = id.map(|id| id.to_string()).unwrap_or_default();
        let said = match refusal {
            Refusal::NoRecords => t!(memory_records_not_kept, name = name).to_string(),
            Refusal::Standing(standing) => standing_line(listed, standing),
            Refusal::Denied => t!(memory_records_denied, name = name).to_string(),
            Refusal::NoSuchRecord => t!(memory_delete_no_record, name = name, id = id).to_string(),
            Refusal::AlreadyDeleted => t!(memory_delete_already, id = id, name = name).to_string(),
            Refusal::Changed => t!(memory_delete_changed, name = name).to_string(),
            Refusal::Failed(error) => {
                t!(memory_records_failed, name = name, error = error).to_string()
            }
        };
        self.note_refused(said);
    }

    /// Say which definitions keep no memory because the working directory is the home directory,
    /// one note for all of them, naming each (MEMORY-12). Nothing is said where there are none.
    pub fn report_memories_left(&mut self, names: &[String]) {
        if names.is_empty() {
            return;
        }
        self.note(t!(memory_left_in_home, names = names.join(", ")));
    }

    /// Say which rule files are kept and each fact in scope with its standing (RECALL-11). Front
    /// matter and line counts only: a fact's text is not shown. What a file says of itself is
    /// untrusted text, so each value is made printable and cut short before it is drawn.
    pub fn report_recall(&mut self, kept: &bravebot_agent::recall::overview::Overview) {
        use bravebot_agent::recall::fact::{Scope, Source};
        use bravebot_core::label::Confidentiality;
        if kept.rules.is_empty() {
            self.note(t!(memory_no_rules));
        }
        for rules in &kept.rules {
            let path = shown(&rules.path.display().to_string());
            self.note(if rules.more {
                t!(memory_rules_file_more, path = path, lines = rules.lines)
            } else {
                t!(memory_rules_file, path = path, lines = rules.lines)
            });
        }
        if kept.facts.is_empty() {
            self.note(t!(memory_no_facts));
        }
        for (scope, fact) in &kept.facts {
            let scope = match scope {
                Scope::Project => t!(memory_scope_project),
                Scope::Everywhere => t!(memory_scope_everywhere),
            };
            let source = match fact.source {
                Source::Person => t!(memory_source_person),
                Source::Agent => t!(memory_source_agent),
            };
            let label = match fact.label {
                Confidentiality::Public => t!(memory_label_public),
                Confidentiality::Private => t!(memory_label_private),
            };
            let standing = match &fact.superseded_by {
                None => t!(memory_standing_live).to_string(),
                Some(by) => t!(memory_standing_superseded, by = shown(by)),
            };
            let verified = match &fact.verified {
                Some(date) => shown(date),
                None => t!(memory_verified_never).to_string(),
            };
            self.note(t!(
                memory_fact,
                key = shown(&fact.key),
                scope = scope,
                source = source,
                label = label,
                verified = verified,
                standing = standing
            ));
        }
    }

    /// Say which checkouts the session keeps, what each took on disk, whether a remote branch is
    /// at its commit as `pushed` reads it, and what the record shows done in each, or that it keeps
    /// none (CHECKOUT-15).
    ///
    /// The names are the ones a planner typed. Twenty at most, since a delegate can write
    /// thousands of files and the transcript is not where to read that many.
    pub fn report_checkouts(
        &mut self,
        checkouts: &[bravebot_agent::workspace::SessionCheckout],
        mut pushed: impl FnMut(
            &bravebot_agent::workspace::SessionCheckout,
        ) -> crate::checkouts_command::Pushed,
    ) {
        use crate::checkouts_command::Pushed;
        if checkouts.is_empty() {
            self.note(t!(checkouts_none));
            return;
        }
        for checkout in checkouts {
            let id = checkout.id.as_str();
            self.note(t!(
                checkouts_listed,
                id = id,
                path = checkout.path.display().to_string(),
                commit = checkout.commit.get(..10).unwrap_or(&checkout.commit),
                delegate = checkout.delegate.to_string()
            ));
            self.note(match checkout.size {
                Some(size) if size.whole => t!(checkouts_size, id = id, size = on_disk(&size)),
                Some(size) => t!(checkouts_size_partial, id = id, size = on_disk(&size)),
                None => t!(checkouts_size_unmeasured, id = id),
            });
            self.note(match pushed(checkout) {
                Pushed::At {
                    branch: Some(branch),
                    remote,
                } => t!(checkouts_pushed, id = id, branch = branch, remote = remote),
                Pushed::At {
                    branch: None,
                    remote,
                } => t!(checkouts_detached_pushed, id = id, remote = remote),
                Pushed::Nowhere {
                    branch: Some(branch),
                } => t!(checkouts_unpushed, id = id, branch = branch),
                Pushed::Nowhere { branch: None } => t!(checkouts_detached_unpushed, id = id),
                Pushed::Unread => t!(checkouts_head_unread, id = id),
            });
            let Some(done) = checkout.done() else {
                self.note(t!(checkouts_nothing_done, id = id));
                continue;
            };
            if !done.named.is_empty() {
                let mut paths = done.named;
                if done.more > 0 {
                    paths.push(t!(checkouts_more, count = done.more).to_string());
                }
                self.note(t!(checkouts_written, id = id, paths = paths.join(", ")));
            }
            if done.referenced > 0 {
                self.note(t!(checkouts_referenced, id = id, count = done.referenced));
            }
            self.note(t!(checkouts_unread, id = id));
        }
    }

    /// Name each checkout in the working directory's `checkouts/` that no session record lists,
    /// where nothing removes one (CHECKOUT-16). Another session may be using it.
    pub fn report_unlisted_checkouts(&mut self, unlisted: &[(String, std::path::PathBuf)]) {
        for (id, path) in unlisted {
            self.note(t!(
                checkouts_unlisted,
                id = id.as_str(),
                path = path.display().to_string()
            ));
        }
    }

    /// Start a turn for a prompt, whether it was sent just now or waited for its turn.
    ///
    /// Four of the five ways in here are nobody's press: a prompt the queue gives up when the turn
    /// ends, a loop's tick, a watch firing, and a goal sending the work back. The fifth is
    /// [`Session::submit`], and while a view is open there is no box to press Enter in, since every
    /// key belongs to the mode. So the view is put back to its tail through
    /// [`Session::back_to_the_tail`], which leaves an open one where its reader put it.
    ///
    /// `names` says where the turn reads its `@` names from (NAME-12): the line the box showed, or
    /// nothing. There is no default, so a path that begins a turn has to choose.
    fn begin_turn(
        &mut self,
        prompt: String,
        taken: (Vec<Attached>, Vec<AttachedImage>),
        recall: Vec<crate::history::Ticket>,
        names: NamesFrom,
    ) -> String {
        // Recorded here because this is the last moment these figures exist: the prompt goes into
        // the transcript and the count goes up below, and `/undo` rewinds to what they replaced.
        self.turn_start = TurnStart {
            turns: self.turns,
            transcript_len: self.transcript.len(),
        };
        // A list of hunks describes the turn before this one, and a number typed after this turn
        // must be read beside a list of its own. So must the links of the latest reply, which this
        // turn is about to replace.
        self.hunks_listed = None;
        self.links_listed = None;
        self.prompt_at = None;
        // The last turn's exchange is not this one's: a question asked before this turn has sent
        // its first request would be answered over the wrong conversation.
        self.fork = None;
        self.said_while_working.clear();
        // Set again by the call that took a line from the box, after this returns. A tick, a watch,
        // a goal sending the work back and a command's own prompt are not a lone word the person
        // typed, so the mark left by the last turn must not describe them.
        self.leave_word_sent = false;
        self.command_sent_as_prompt = false;
        self.voice_turn = false;
        self.recall = recall;
        (self.sent, self.sent_pasted) = taken;
        self.turn_names = names;
        self.turn_places
            .insert(self.turns + 1, self.transcript.len());
        self.transcript.push(Entry::user(prompt.clone()));
        self.status = Status::Working;
        self.turn_in_flight = true;
        self.turn_model = self.model.clone();
        self.stopping = false;
        self.back_to_the_tail();
        self.turns += 1;
        // The last turn's figures are not this one's, and a line reporting a finished turn while
        // another is running is a line about the wrong turn.
        self.finished = None;
        // Left up past the next prompt, a copy's count would hide the hint that a picture is on
        // the clipboard, and no key would take it down.
        self.forget_the_copy();
        // The previous turn's plan is not this turn's. Leaving it would show finished work as
        // though the new turn had it outstanding.
        self.forget_todos();
        self.written = 0;
        self.progress = Default::default();
        self.clear_in_progress();
        self.started = Some(Instant::now());
        // The last turn's jobs ended with it, and the rows stay in the list; what the hint line
        // and `/status` say about jobs is about this turn's from here on. Where the session keeps
        // its jobs, one still going from an earlier turn is this turn's too, and the list starts
        // at the first of them (RUN-15).
        self.jobs_from = match self.kept_jobs {
            Some(_) => self
                .outputs
                .iter()
                .position(|row| row.job.as_ref().is_some_and(JobView::is_running))
                .unwrap_or(self.outputs.len()),
            None => self.outputs.len(),
        };
        prompt
    }

    /// Take back a consolidation or carry-over the gate refused.
    ///
    /// [`Session::begin_turn`] pushed the prompt as a user entry and counted the turn. The prompt
    /// is this program's, so it does not return to the box, and a queued line or a draft stays.
    /// The system note the choice already wrote stays above the refusal.
    ///
    /// [`Session::begin_a_drivers_turn`] marked the next prompt as the driver's before the gate.
    /// The turn task is the only reader of that mark, and a refused turn never reaches it, so the
    /// mark is cleared here. Left set, the next line the person types would vouch for no file.
    pub(crate) fn drop_a_drivers_turn(&mut self) {
        self.driver_prompt_pending = false;
        self.status = Status::Idle;
        self.started = None;
        self.clear_in_progress();
        self.streaming.clear();
        self.thinking.clear();
        self.composing = None;
        self.turn_in_flight = false;
        self.finished = None;
        let at = self.turn_start.transcript_len;
        if self
            .transcript
            .get(at)
            .is_some_and(|entry| entry.speaker == Speaker::User)
        {
            self.transcript.remove(at);
        }
        self.turn_places.remove(&(self.turn_start.turns + 1));
        self.turns = self.turn_start.turns;
    }

    /// Where the turn in flight began, for the snapshot `/undo` rewinds to.
    pub fn turn_start(&self) -> TurnStart {
        self.turn_start
    }

    /// Use the session's clock, which starts when Enter is pressed, even without an outcome.
    fn finish_turn(&mut self, tokens: u64, ending: bravebot_agent::Ending) {
        let took = self.elapsed();
        self.finished = Some(Finished {
            turn: self.turns,
            tokens,
            took,
            ending,
        });
        self.timing.entry(self.turns).or_default().wall_ms +=
            u64::try_from(took.as_millis()).unwrap_or(u64::MAX);
        self.started = None;
        self.clear_in_progress();
        self.streaming.clear();
        self.thinking.clear();
        self.composing = None;
        // A delegate does not outlive its turn (DELEGATE-17), so one the driver did not report
        // finished did not finish.
        self.roster.turn_ended();
        self.sync_delegates();
        // A lost worker may have missed the last board update. Don't keep ticking
        // a dead delegate's clock or guess how its task ended.
        if self.board.as_ref().is_some_and(|(view, _)| {
            view.groups.iter().any(|group| {
                group.status == bravebot_core::board::Status::Running && group.count() != 0
            })
        }) {
            self.board = None;
            self.board_top = None;
        }
        // The driver says which jobs the turn stopped before it says the turn is over. A worker
        // that ended without saying so stopped them all the same, since none outlives its turn,
        // except where the session keeps them: those are still running (RUN-15).
        if self.kept_jobs.is_none() {
            for row in &mut self.outputs[self.jobs_from..] {
                if let Some(job) = row.job.as_mut().filter(|job| job.is_running()) {
                    job.state = JobState::EndedWithTurn;
                }
            }
        } else {
            // A stop asked for while the last reply was in flight was never read by the turn.
            self.carry_out_stops();
        }
    }

    /// Record a completed turn, and what it cost.
    pub fn complete(
        &mut self,
        reply: impl Into<String>,
        trail: Vec<bravebot_session::audit::TrailLine>,
        tokens: u64,
    ) {
        self.complete_as(reply, trail, tokens, None);
    }

    /// Record a completed turn, what it cost, and which definition answered where a person
    /// addressed one.
    pub fn complete_as(
        &mut self,
        reply: impl Into<String>,
        trail: Vec<bravebot_session::audit::TrailLine>,
        tokens: u64,
        answered_as: Option<String>,
    ) {
        // The list moves onto the entry rather than being dropped, so what the turn set out to do
        // stays in the scrollback next to the answer it produced.
        let todos = self.take_todos();
        let reply = reply.into();
        self.transcript.push(
            Entry::assistant(crate::reasoning::spoken(&reply), trail)
                .with_todos(todos)
                .answered_as(answered_as),
        );
        self.status = Status::Idle;
        self.away.turn_done(std::time::Instant::now());
        self.finish_turn(tokens, bravebot_agent::Ending::Done);
        // Accumulated across the session: the figure answers "what has this cost me", which is
        // about the session rather than the last turn. Added to the turn's figure rather than set,
        // since a turn that compacted part way through has already put that cost there.
        self.charge(tokens);
    }

    /// Add tokens to the session's total and to the current turn's figure in the breakdown.
    ///
    /// The one place both are written, so the breakdown adds up to the total. Zero is the leading
    /// entry, before the first turn: whatever is spent there is spent outside every turn.
    fn charge(&mut self, tokens: u64) {
        self.tokens = self.tokens.saturating_add(tokens);
        let row = self.spend.entry(self.turns).or_insert(0);
        *row = row.saturating_add(tokens);
    }

    fn forget_cancelled_prompt(&mut self) {
        for ticket in std::mem::take(&mut self.recall) {
            if let (Some(entry), true) = (self.history.withdraw(ticket), self.persist) {
                bravebot_session::store::remove_history_entry(&entry);
            }
        }
    }

    /// Mark a deliberate stop before returning its prompt to the editor.
    pub fn stopped(&mut self, attempts: Option<u32>) {
        let tokens = self.charge_progress();
        self.finish_turn(tokens, bravebot_agent::Ending::Stopped { attempts });
        if self.is_quitting() {
            self.forget_cancelled_prompt();
            let todos = self.take_todos();
            self.transcript
                .push(Entry::stopped(t!(turn_cancelled, turn = self.turns)).with_todos(todos));
        } else {
            self.status = Status::Idle;
        }
    }

    /// Record a failure. The turn is over either way, so the session returns to idle.
    ///
    /// The list is kept on the entry as it stood, unfinished. A failed turn that had got three of
    /// five tasks done is more useful shown that way than blank.
    pub fn fail(&mut self, message: impl Into<String>, ending: bravebot_agent::Ending) {
        let tokens = self.charge_progress();
        let todos = self.take_todos();
        self.transcript
            .push(Entry::failure(message).with_todos(todos));
        self.status = Status::Idle;
        // Reported as a failure rather than left to the success line, which would put a tick
        // beside a turn that did not finish.
        self.finish_turn(tokens, ending);
    }

    /// Enter the working state for something that is not a turn.
    ///
    /// `/compact` makes a model call and takes as long as a round does, so the spinner has to run
    /// for it or the session reads as stopped at the moment it is busiest. Not a turn: nothing
    /// joins the transcript, the count of turns does not move, and the task list is left alone,
    /// since the work it describes is still outstanding afterwards.
    ///
    /// Through [`Session::back_to_the_tail`] rather than by writing `scroll`, because an aside
    /// begins without anybody pressing anything for it: a goal check goes out as soon as the turn
    /// ends, and nothing closes a view when a turn ends. While a view is open `scroll` is that
    /// view's position, so putting it back to the tail here would yank the run somebody opened.
    pub fn begin_aside(&mut self) {
        self.status = Status::Working;
        self.turn_in_flight = false;
        self.back_to_the_tail();
        self.clear_in_progress();
        self.started = Some(Instant::now());
    }

    /// Name the request [`Session::begin_aside`] began as a `/btw` question, so the indicator says
    /// what is being waited for. Ended with the request, by whatever ends it.
    pub fn answering_a_question(&mut self) {
        self.answering = true;
    }

    /// Leave it again, adding what it cost to the session's total.
    ///
    /// Charged to the turn in flight, since `/compact` is asked for in the middle of one and its
    /// cost is part of what that turn spent. Attributing it to no turn would lose it from the
    /// per-turn figures while still counting it in the total, so the two would not add up.
    ///
    /// An aside asked before the session's first turn has no turn in flight to charge, and is
    /// charged to a leading entry instead: the breakdown is keyed by turn number, and the number
    /// before the first turn is one nothing else ever writes to. Skipping the breakdown there
    /// would be the same disagreement by another route, since the total is added to either way.
    pub fn end_aside(&mut self, tokens: u64) {
        let took = self.leave_work(tokens);
        // All of it is inference: a `/compact` is a model call and nothing else, so it is charged
        // to both figures rather than only to the wall clock, or an aside would read as time the
        // harness spent on itself.
        self.timing.entry(self.turns).or_default().inference_ms += took;
    }

    /// [`Session::end_aside`] for a model call that reported its usage, so that the cost is
    /// charged with how it divides into what was read and what was written.
    pub fn end_aside_of(
        &mut self,
        purpose: bravebot_agent::outcome::Purpose,
        usage: bravebot_aichat::protocol::Usage,
    ) {
        self.end_aside(usage.total());
        self.charged_split(bravebot_session::sessions::Split::of_usage(purpose, usage));
    }

    /// Leave a manifest run the session started, adding what it cost to the session's total.
    ///
    /// [`Session::end_aside`] in every respect but the breakdown, and charged to the same turn for
    /// the same reason. What differs is that an aside is one model call, so all of its wall clock is
    /// inference, while a run plans, walks steps and waits at prompts and comes back having measured
    /// that split itself. Charging the whole of it to inference would report the minutes a person
    /// spent reading a plan as minutes a model spent thinking, and the plan prompt is the longest
    /// wait this mode has.
    ///
    /// `spent` is absent only when no timing report arrived. Failed and stopped runs retain the
    /// latest measured breakdown. The session measures its own wall time.
    pub fn end_run(&mut self, tokens: u64, spent: Option<bravebot_agent::timing::Timing>) {
        self.leave_work(tokens);
        let entry = self.timing.entry(self.turns).or_default();
        if let Some(spent) = spent {
            entry.add_measured(spent);
        }
    }

    /// Clear what the status line shows of work in progress, which a turn, an aside or a run each
    /// begins and ends with.
    ///
    /// One place, so a seventh indicator cannot be cleared at five of the sites and left stale at
    /// the sixth.
    fn clear_in_progress(&mut self) {
        self.phase = None;
        self.phase_since = None;
        self.checking = None;
        self.hook = None;
        self.waiting_on.clear();
        self.answering = false;
        self.running = None;
        self.movable = None;
    }

    /// What [`Session::end_aside`] and [`Session::end_run`] share: leave the working state and
    /// charge `tokens` and the wall clock to the turn in flight. Returns the milliseconds the wall
    /// clock read, for the caller to charge to whichever other figures it knows about.
    fn leave_work(&mut self, tokens: u64) -> u64 {
        self.status = Status::Idle;
        // An aside that wrote something as it went has been drawing it at the tail, where the
        // turn's own half-written reply is drawn. Left up it would read as the planner having
        // said it, which the planner has not: what an aside wrote is the aside's, and the row it
        // becomes is where it is drawn.
        self.streaming.clear();
        self.thinking.clear();
        self.composing = None;
        // Read before the timer is cleared.
        let took = u64::try_from(self.elapsed().as_millis()).unwrap_or(u64::MAX);
        self.started = None;
        self.clear_in_progress();
        self.charge(tokens);
        self.timing.entry(self.turns).or_default().wall_ms += took;
        took
    }

    pub fn note(&mut self, message: impl Into<String>) {
        if self.without_a_session {
            self.bots.say(message.into());
            return;
        }
        self.transcript.push(Entry::system(message));
    }

    /// A note saying something a person asked for was done, drawn as finished and not in the ink
    /// every other note shares (VIEW-8).
    pub fn note_done(&mut self, message: impl Into<String>) {
        self.transcript.push(Entry::done(message));
    }

    /// A note saying something a person asked for was not done, and why, drawn as failed and not in
    /// the ink every other note shares (VIEW-8).
    pub fn note_refused(&mut self, message: impl Into<String>) {
        self.transcript.push(Entry::refused(message));
    }

    /// Carry out a command while a turn is working, keeping where in the transcript it said things.
    ///
    /// What `answer` notes stays in the transcript, so it scrolls with the rest of the history. A
    /// command answered here only appends, so the entries added at the end are all of what it said.
    /// They are remembered in [`Session::said_while_working`] so that a stop does not count them as
    /// the turn having done something.
    pub fn answer_while_working<R>(&mut self, answer: impl FnOnce(&mut Self) -> R) -> R {
        let before = self.transcript.len();
        let answered = answer(self);
        self.said_while_working
            .extend(before..self.transcript.len());
        self.scroll = 0;
        answered
    }

    /// What the commands carried out during the turn in flight have said, oldest first.
    pub fn said_while_working(&self) -> Vec<&Entry> {
        self.said_while_working
            .iter()
            .filter_map(|&at| self.transcript.get(at))
            .collect()
    }

    /// Attach a turn's trail to the last entry the turn itself wrote, skipping what commands said
    /// while it worked, which is the commands' and not the turn's.
    pub fn keep_trail(&mut self, trail: Vec<bravebot_session::audit::TrailLine>) {
        let said = &self.said_while_working;
        let last = self
            .transcript
            .iter_mut()
            .enumerate()
            .rev()
            .find(|(at, _)| !said.contains(at));
        if let Some((_, entry)) = last {
            entry.trail = trail;
        }
    }

    /// Add lines to the trail of the last entry a turn itself wrote, keeping the lines already there.
    ///
    /// For lines that arrive in parts, such as the voice connection's, where [`Session::keep_trail`]
    /// would replace what an earlier part or a turn left on the entry.
    pub fn extend_trail(&mut self, lines: Vec<bravebot_session::audit::TrailLine>) {
        let said = &self.said_while_working;
        let last = self
            .transcript
            .iter_mut()
            .enumerate()
            .rev()
            .find(|(at, _)| !said.contains(at));
        if let Some((_, entry)) = last {
            entry.trail.extend(lines);
        }
    }

    /// Stop treating the entries commands said during the turn as the turn's own to set apart,
    /// now that the turn has been folded in.
    pub fn settle_what_was_said(&mut self) {
        self.said_while_working.clear();
    }

    /// Put a status report in the transcript, one note per line.
    ///
    /// In the transcript rather than over the screen, so it scrolls back with everything else and
    /// can be copied out with the mouse.
    ///
    /// Both columns are padded here rather than by the renderer, because this is the only place that
    /// knows the lines belong to one block. Values are aligned as well as labels: a note trailing a
    /// short value would otherwise sit wherever that value happened to end, and a column of asides
    /// starting in a different place on every row is harder to read than no column at all.
    pub fn report(&mut self, report: crate::status::Report) {
        let width_of = |pick: fn(&crate::status::Line) -> &str| {
            report
                .lines
                .iter()
                .map(|line| pick(line).chars().count())
                .max()
                .unwrap_or(0)
        };
        let labels = width_of(|line| &line.label);
        // Only rows that carry a note need their value padded, so a long value on a row without one
        // does not push every aside across the screen.
        let values = report
            .lines
            .iter()
            .filter(|line| !line.note.is_empty())
            .map(|line| line.value.chars().count())
            .max()
            .unwrap_or(0);

        for line in report.lines {
            let label = format!(
                "{}{}",
                line.label,
                " ".repeat(labels - line.label.chars().count())
            );
            if line.note.is_empty() {
                self.note(format!("{label}  {}", line.value));
                continue;
            }
            let value = format!(
                "{}{}",
                line.value,
                " ".repeat(values.saturating_sub(line.value.chars().count()))
            );
            self.note(format!("{label}  {value}  {}", line.note));
        }
    }

    /// Say something once for the whole session, ignoring it if it has been said already.
    pub fn note_once(&mut self, message: impl Into<String>) {
        let message = message.into();
        if self.said.iter().any(|said| said == &message) {
            return;
        }
        self.said.push(message.clone());
        self.note(message);
    }

    /// Say on the transcript that a question was closed on the clock, where `answers` hold one
    /// (ASK-9), so a person who comes back can see that it was put and nobody answered.
    pub fn note_closed_on_the_clock(&mut self, answers: &[bravebot_core::ask::Answer]) {
        let closed = answers.contains(&bravebot_core::ask::Answer::TimedOut);
        if let (true, Some(idle)) = (closed, self.ask_idle) {
            self.note(t!(session_question_timed_out, seconds = idle.as_secs()));
        }
    }

    pub fn toggle_trail(&mut self) {
        self.show_trail = !self.show_trail;
    }

    /// Keep the session's background jobs between turns (RUN-15).
    pub fn keep_jobs_between_turns(&mut self) {
        self.kept_jobs = Some(bravebot_agent::tools::SessionJobs::new());
    }

    /// The jobs the session keeps between turns, for the next turn to be given, where it keeps any.
    pub fn kept_jobs(&self) -> Option<&bravebot_agent::tools::SessionJobs> {
        self.kept_jobs.as_ref()
    }

    /// Where the language servers this session starts report themselves, for the turns to hand to
    /// their servers.
    pub fn language_servers(&self) -> &bravebot_agent::lsp::Roster {
        &self.language_servers
    }

    /// Name the language servers the panel shows, where a test has no process to start.
    #[cfg(test)]
    pub(crate) fn report_language_servers(&mut self, roster: bravebot_agent::lsp::Roster) {
        self.language_servers = roster;
    }

    /// What the info panel names the session by.
    pub fn identity(&self) -> &Identity {
        &self.identity
    }

    /// The task list the panel shows: the one the turn in flight reported, or else the last one a
    /// turn finished with.
    ///
    /// Past the turn in flight it is read off the transcript rather than kept, so a resumed session shows the plan it was left
    /// with and `/clear`, which empties the transcript, empties this too.
    pub fn plan(&self) -> &[bravebot_core::todo::Row] {
        if !self.todos.is_empty() {
            return &self.todos;
        }
        // An empty report in a turn that had already reported rows leaves those rows the plan.
        if !self.reported.is_empty() {
            return &self.reported;
        }
        self.transcript
            .iter()
            .rev()
            .find(|entry| !entry.todos.is_empty())
            .map_or(&[], |entry| entry.todos.as_slice())
    }

    /// Where in the transcript the plan [`Session::plan`] gives is drawn, where it is read off the
    /// transcript: the entry the turn that wrote it ended with. `None` while the plan is the list
    /// the turn in flight reported, which is drawn above the box and not in the transcript, and
    /// where there is no plan.
    pub fn plan_entry(&self) -> Option<usize> {
        if !self.todos.is_empty() || !self.reported.is_empty() {
            return None;
        }
        self.transcript
            .iter()
            .rposition(|entry| !entry.todos.is_empty())
    }

    /// Whether any turn has left a trail, meaning the toggle has something to reveal.
    ///
    /// A trail lands on an entry when the turn it belongs to ends, so a session that has not
    /// finished one holds nothing for the key to show.
    pub fn has_trail(&self) -> bool {
        self.transcript.iter().any(|entry| !entry.trail.is_empty())
    }

    pub fn quit(&mut self) {
        self.status = Status::Quitting;
    }

    pub fn is_quitting(&self) -> bool {
        self.status == Status::Quitting
    }
}
/// What a checkout takes on disk: whole kilobytes, rounded up, under a megabyte, megabytes under a
/// gigabyte and gigabytes from there.
fn on_disk(size: &bravebot_agent::git::checkout::Size) -> String {
    size.said()
}

/// The most characters of a value a file supplied that one note shows.
const SHOWN_AT_MOST: usize = 120;

/// A value read out of a file, as one safe line: control characters and characters that draw as
/// nothing written out, and a value cut short where what is drawn runs past [`SHOWN_AT_MOST`].
///
/// Measured as drawn, since one character can be written out as several.
fn shown(text: &str) -> String {
    let drawn = crate::render::printable(text);
    let mut out: String = drawn.chars().take(SHOWN_AT_MOST).collect();
    if drawn.chars().count() > SHOWN_AT_MOST {
        out.push('\u{2026}');
    }
    out
}

/// `text` with each run of blank lines cut to one empty line, and how many lines that removed. A run
/// of them pushes the words above it out of the box (LINK-4).
fn without_blank_runs(text: &str) -> (String, usize) {
    let mut kept: Vec<&str> = Vec::new();
    let mut removed = 0;
    let mut after_blank = false;
    for line in text.split('\n') {
        let blank = line.trim().is_empty();
        if blank && after_blank {
            removed += 1;
        } else {
            kept.push(if blank { "" } else { line });
        }
        after_blank = blank;
    }
    (kept.join("\n"), removed)
}

#[cfg(test)]
mod tests;
