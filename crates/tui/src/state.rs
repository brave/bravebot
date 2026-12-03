//! Session state, kept separate from rendering so it can be tested without a terminal.
//!
//! A session is a sequence of independent turns. It holds transcript and input state for
//! display; it does **not** hold a policy. Each turn constructs its own, which is what
//! stops routing from one turn leaking into the next as untrusted content accumulates.

use bravebot_agent::report::{Activity, Landing, Phase, Printed, Reported, Returned, Shown};
use bravebot_agent::watch;
use bravebot_aichat::protocol::Effort;
use bravebot_i18n::t;
use bravebot_session::audit::TrailLine;
use bravebot_session::sessions::{Aside, RewindPoint};
use std::time::{Duration, Instant};

mod accounts;
mod attachments;
mod completion;
mod editing;
mod entry;
mod files;
mod hover;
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
mod watching;

use attachments::{previews_restaged, put_back_to_names, put_back_to_words};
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
pub use settings::wheel_rows_named;
pub use targets::{Discard, Hit, Scrolled, Space, Target};
pub use vi::Spelled;
pub use watching::{AsideDone, AsideFlight, WatchScope, Watching};

/// How many bytes of the model's thinking are kept for the screen, counted from the end.
///
/// The thinking is split into lines and drawn again on every frame, so this bounds that work
/// however long the model thinks.
const THINKING_KEPT: usize = 4096;

/// Past this many characters the banner over a link's text says how many and asks for a scroll and a
/// review, since that is more than the box shows (LINK-4).
pub(crate) const LONG_LINK_PROMPT: usize = 1000;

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

/// The definition a person's `/agent` line named, and the model its turn will ask for.
///
/// The model travels with the name because the session's is the wrong one for everything asked
/// about the turn before and after it: a sign-in for a model nothing will use, and a reply from the
/// definition's model read as the session's substituted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Addressed {
    pub name: String,
    /// Resolved as the driver resolves it, or `None` where the definition names no model.
    pub model: Option<String>,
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
    /// How many characters the text a link put in the box was, while the box still holds it
    /// (LINK-4).
    link_prompt: Option<usize>,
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
    /// The points this session can be put back to.
    pub rewind: bravebot_session::rewind::RewindStack,
    /// What the last `/hunks` listed, so a number typed after it names the hunk it was read beside.
    pub hunks_listed: Option<crate::hunks_command::Listed>,
    /// The links the last `/open` listed, in the order it numbered them, so a number typed after it
    /// names the link it was read beside (CMD-30).
    pub(crate) links_listed: Option<Vec<crate::text_links::Target>>,
    /// The issues and pull requests the session has met, in the order first met (PANEL-16).
    references: Vec<bravebot_agent::links::Reference>,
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
    /// The model the user chose, or `None` to use the configured default.
    ///
    /// Read from `~/.bravebot` at startup and rewritten when `/model` picks one, so the choice outlives
    /// the session that made it and applies in every directory.
    model: Option<String>,
    /// Whether `model` was picked for this session only (`/model session`), so it is not the one
    /// the next session opens on. Set by that pick and cleared by a pick that is recorded.
    model_is_for_this_session: bool,
    /// The model the turn in flight was begun with.
    ///
    /// `/model` is carried out while a turn runs and changes `model` for the turn after, so what the
    /// turn is checked against when it ends has to be what it was sent with.
    turn_model: Option<String>,
    /// The name the configuration gives each Bedrock model, by request name, for the panel to draw
    /// `model` by. Empty where no account is configured.
    model_labels: Vec<(String, String)>,
    /// How hard to think, or `None` to leave the service its own default.
    ///
    /// Read from `~/.bravebot` at startup and rewritten when `/effort` picks one, the same as the
    /// model: how hard to think is a preference about the work rather than a property of a
    /// checkout. A level chosen with `/effort session` is held here and written nowhere.
    effort: Option<Effort>,
    /// Whether `effort` was chosen for this session only (`/effort session`), so it is not the
    /// level the next session opens on. Set by that choice and cleared by a choice that is
    /// recorded, by `--effort` and by settling the level from the files.
    effort_is_for_this_session: bool,
    /// Whether the model in force reads the effort level, as its roster row stated.
    ///
    /// True until a listing says otherwise, so a session that has never reached one sends what the
    /// person asked for rather than withholding it on a fact nobody established.
    model_reads_effort: bool,
    /// Whether the model in force is recorded as refusing the cache breakpoints, so that its
    /// requests carry none (BACKEND-27). Noted at the end of each turn and run, and on a pick.
    breakpoints_given_up: bool,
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
            link_prompt: None,
            handed_over: None,
            shell_private: false,
            shortcuts: false,
            // The box everybody has, until a settings file or a choice says otherwise. A session
            // constructed by a test reads nothing from disk and edits the ordinary way.
            editing: crate::vim::Editing::default(),
            // Asking, until a flag, a recorded choice or a settings key says otherwise. A session
            // constructed by a test reads nothing from disk and asks.
            vetting: false,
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
            servers: Servers::default(),
            language_servers: bravebot_agent::lsp::Roster::default(),
            kept_jobs: None,
            suggesting: false,
            suggestion: None,
            // Asking, which is what a session has always done. `starting_in_bypass` moves it; the
            // key reaches bypass from there unless a layer made it unreachable (MODE-5).
            permission_mode: bravebot_agent::LiveMode::default(),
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
            goal: None,
            work: bravebot_agent::Work::default(),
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
            said: Vec::new(),
            started: None,
            model: None,
            model_is_for_this_session: false,
            turn_model: None,
            model_labels: Vec::new(),
            effort: None,
            effort_is_for_this_session: false,
            model_reads_effort: true,
            breakpoints_given_up: false,
            awaited_listing: None,
            model_is_account: false,
            account: bravebot_agent::chatgpt::AccountSession::begin(),
            advisor: None,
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
        self.spend.clear();
        self.timing.clear();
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
        use bravebot_agent::mcp::Unparsed;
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
        self.note(match why {
            Unparsed::NotAPair(word) => t!(mcp_prompt_not_a_pair, word = word),
            Unparsed::BadName(word) => t!(mcp_prompt_bad_name, word = word),
            Unparsed::Twice(name) => t!(mcp_prompt_twice, name = name),
            Unparsed::Quote(name) => t!(mcp_prompt_quote, name = name),
            Unparsed::Ambiguous(word) => t!(mcp_prompt_ambiguous, word = word),
        });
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
            .filter(|e| e.speaker == Speaker::User)
            .map(|e| e.text.clone());
        let outcome = self.finished.map(|finished| {
            // The transcript's failure entry, which names the model, replaces this reason below.
            match StoredOutcome::ended(self.turns, finished.ending, None, None) {
                StoredOutcome::Failed { reason } => StoredOutcome::Failed {
                    reason: entries
                        .iter()
                        .find(|e| e.speaker == Speaker::Failure)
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
            .filter(|entry| entry.speaker == Speaker::Assistant)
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
        if something_was_recorded || waiting || the_box_is_taken {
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
        // The pictures come back with the words. A line that returned without them would return
        // carrying markers that name nothing, and the user has no way to tell.
        // The thumbnails were cleared when the line was sent, so they are made again from the
        // staged pictures, or the line would name pictures it draws nothing for.
        let restaged = previews_restaged(&self.sent_pasted, &self.sent);
        self.previews.extend(restaged);
        // A stashed draft can still name attachments staged while this turn ran.
        self.attached.append(&mut self.sent);
        self.pasted.append(&mut self.sent_pasted);
        // Discarded rather than kept: the prompt is going back into the box as though it had never
        // been sent, so a plan for a turn that is being un-sent has nothing to describe.
        self.forget_todos();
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
            self.link_prompt = None;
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
        // Written whole rather than folded behind a marker, which `paste_text` does for a long
        // paste: the point of the banner is that the person reads what is in the box, and a marker
        // would hide the words a page chose behind a label that Enter then expands.
        self.paste(&cleaned);
        self.link_prompt = Some(cleaned.chars().count());
    }

    /// The length of the text a link put in the box, while the box holds anything: the banner under
    /// the line is drawn for as long as this answers (LINK-4).
    pub fn link_prompt(&self) -> Option<usize> {
        self.link_prompt.filter(|_| !self.input.trim().is_empty())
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

    /// The workspace a prompt is recorded as having been sent from.
    ///
    /// `None` for a session built without one, which is every session in a test: a prompt recorded
    /// against the process's working directory would file the suite's prompts under whatever
    /// directory cargo happened to run in.
    fn project(&self) -> Option<String> {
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
            .find(|entry| entry.speaker == Speaker::Failure)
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

    /// The definition the turn starting now was addressed to, taken so no later turn inherits it.
    ///
    /// Falls back to the session's standing definition where no `/agent` line named one. That one
    /// is not taken, because every turn of a session started under `--agent` addresses it (CLI-17).
    pub fn take_addressing(&mut self) -> Option<Addressed> {
        self.addressing.take().or_else(|| self.standing.clone())
    }

    /// Work every turn of this session under `definition`, from the first one on.
    ///
    /// Only for the caller that read it off the command line, before the first turn (ADDRESS-3).
    /// Nothing clears it. A session started under a definition keeps it until the session ends, and
    /// a person who wants the planner back starts a new session.
    ///
    /// A model the definition names becomes the session's model, because every turn asks for it,
    /// so the window, the effort level and `/status` have to be that model's. It is not recorded
    /// as a pick, so a later session without `--agent` opens on the model it would have.
    pub fn work_under(&mut self, definition: Addressed) {
        if let Some(model) = &definition.model {
            self.model = Some(model.clone());
        }
        self.standing = Some(definition);
        self.standing_by_setting = false;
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
        use bravebot_agent::memory::Standing;
        if memories.is_empty() {
            self.note(t!(memory_none));
            return;
        }
        for memory in memories {
            let name = memory.name.as_str();
            let path = memory.path.display().to_string();
            self.note(match (memory.standing, memory.recorded) {
                (Standing::Withheld, true) => {
                    t!(memory_withheld_recorded, name = name, path = path)
                }
                (Standing::Withheld, false) => t!(memory_withheld, name = name, path = path),
                (Standing::NotRead, _) => t!(memory_not_read, name = name, path = path),
                (Standing::Empty, _) => t!(memory_empty, name = name, path = path),
                (Standing::Kept, _) => t!(memory_kept, name = name, path = path),
            });
        }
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
        const NAMED: usize = 20;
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
            if !checkout.worked_in {
                self.note(t!(checkouts_nothing_done, id = id));
                continue;
            }
            let named = &checkout.candidates.named;
            if !named.is_empty() {
                let mut paths: Vec<String> = named.iter().take(NAMED).cloned().collect();
                if named.len() > NAMED {
                    paths.push(t!(checkouts_more, count = named.len() - NAMED).to_string());
                }
                self.note(t!(checkouts_written, id = id, paths = paths.join(", ")));
            }
            let referenced = checkout.candidates.referenced;
            if referenced > 0 {
                self.note(t!(checkouts_referenced, id = id, count = referenced));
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
    pub fn end_aside_of(&mut self, usage: bravebot_aichat::protocol::Usage) {
        self.end_aside(usage.total());
        self.charged_split(bravebot_session::sessions::Split::of_usage(usage));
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

#[cfg(test)]
mod tests {
    /// A value a file supplied is cut by what is drawn of it, so a short value of characters that
    /// draw as nothing, each written out as several, is cut with an ellipsis that says so. Rejects:
    /// deciding the ellipsis by the raw text's length, which drops it for 40 characters written out
    /// as 320 and cut at 120, so a cut value reads as whole.
    #[test]
    fn a_value_written_out_past_the_most_a_note_shows_is_cut_with_an_ellipsis() {
        let value = "\u{202e}".repeat(40);
        let drawn = shown(&value);
        assert_eq!(drawn.chars().count(), SHOWN_AT_MOST + 1, "{drawn:?}");
        assert!(drawn.ends_with('\u{2026}'), "{drawn:?}");
        assert!(drawn.starts_with("\u{2039}U+202E\u{203a}"), "{drawn:?}");
        assert!(
            !drawn
                .chars()
                .any(bravebot_core::invisible::draws_as_nothing),
            "{drawn:?}"
        );
        // A value whose drawing fits is shown whole, with no ellipsis.
        assert_eq!(shown("a\u{200b}b"), "a\u{2039}U+200B\u{203a}b");
    }

    /// INSTR-12. The project's styles are read once each time a line starts with `/style`, not on
    /// every pass and not while a turn runs, and the names stay held after the line goes.
    #[test]
    fn the_project_styles_are_read_once_per_style_line_and_held_after_it() {
        let mut session = Session::new("none");
        let reads = std::cell::Cell::new(0);
        let pass = |session: &mut Session, line: &str, status: Status| {
            session.input = line.to_string();
            session.status = status;
            session.settle_styles(|| {
                reads.set(reads.get() + 1);
                vec!["house".to_string()]
            });
        };
        pass(&mut session, "hello", Status::Idle);
        assert_eq!(reads.get(), 0, "a prompt is not a style line");
        pass(&mut session, "/style ", Status::Working);
        assert_eq!(reads.get(), 0, "a turn is running and holds the map");
        pass(&mut session, "/style ", Status::Idle);
        pass(&mut session, "/style ho", Status::Idle);
        assert_eq!(reads.get(), 1, "read again for the same line");
        assert_eq!(session.project_styles(), ["house"]);
        pass(&mut session, "", Status::Idle);
        assert_eq!(session.project_styles(), ["house"], "dropped with the line");
        pass(&mut session, "/style", Status::Idle);
        assert_eq!(reads.get(), 2, "a second style line reads again");
    }

    use super::*;
    use bravebot_core::ask::Answer;

    /// A failure with nothing interesting known about it, for the tests that care that a turn
    /// failed rather than what it failed of.
    fn went_wrong() -> bravebot_agent::Ending {
        bravebot_agent::Ending::Failed(bravebot_agent::Diagnosis::of(
            bravebot_agent::Category::Internal,
        ))
    }

    mod delegates {
        use super::*;
        use bravebot_agent::report::DelegateId;

        /// A delegate beginning, numbered the way the driver numbers them, and everything
        /// reported next is its work until the driver says otherwise.
        fn spawn(session: &mut Session, kind: &'static str, task: &str) -> DelegateId {
            let id = DelegateId::nth(session.delegates().len() as u32 + 1);
            session.delegate_started(bravebot_agent::report::Delegation {
                stop: Default::default(),
                id,
                kind: kind.to_string(),
                task: task.to_string(),
            });
            session.reporting_for(Some(id));
            id
        }

        /// One model thinks at a time, and a delegate's thought drawn at the turn's tail reads as
        /// the planner's.
        #[test]
        fn a_delegates_thinking_is_not_the_turns() {
            let mut session = session();
            session.type_char('a');
            session.submit();
            session.toggle_thinking();
            spawn(&mut session, "explore", "look around");
            session.thinking("a delegate's");
            assert_eq!(
                session.thinking_so_far(),
                "",
                "a delegate's thought was the turn's"
            );
        }

        /// One model writes at a time, and a delegate's call named beside the turn's spinner reads
        /// as the planner's.
        #[test]
        fn a_delegates_call_being_written_is_not_the_turns() {
            let mut session = session();
            session.type_char('a');
            session.submit();
            let id = spawn(&mut session, "explore", "look around");
            session.composing(Some("Write"));
            assert!(
                session.composing.is_none(),
                "a delegate's call named the turn's spinner"
            );

            // Nor does a delegate's work take back the call the turn is writing.
            session.reporting_for(None);
            session.composing(Some("Write"));
            session.reporting_for(Some(id));
            session.set_phase(Phase::Planning);
            session.narrate("looking");
            session.start_activity(Activity::running("Read", "src/main.rs"));
            session.composing(None);
            session.reporting_for(None);
            assert_eq!(
                session.composing,
                Some("Write"),
                "a delegate's work took back the call the turn is writing"
            );
        }

        /// The planner goes on writing while a delegate works, and a delegate starting a round or
        /// saying something is not the planner's round ending. Taken down for it, the words already
        /// drawn left the screen and came back whole when the planner's round did end.
        #[test]
        fn a_delegates_round_leaves_the_reply_the_turn_is_writing() {
            let mut session = session();
            session.type_char('a');
            session.submit();
            let id = spawn(&mut session, "explore", "look around");

            session.reporting_for(None);
            session.streaming("Meanwhile I will ");
            // A delegate's request sent again throws away the delegate's words, not the turn's.
            session.reporting_for(Some(id));
            session.set_phase(Phase::Planning);
            session.set_phase(Phase::Reconnecting(None));
            session.reporting_for(None);
            assert_eq!(
                session.reply_so_far(),
                "Meanwhile I will ",
                "a delegate's phase took down the reply the turn is writing"
            );

            // A delegate's round that said nothing ends the delegate's round, not the turn's.
            session.streaming("check ");
            session.reporting_for(Some(id));
            session.narrate("Reading the parser.");
            session.narrate("");
            session.reporting_for(None);
            assert_eq!(
                session.reply_so_far(),
                "Meanwhile I will check ",
                "a delegate's narration took down the reply the turn is writing"
            );

            session.streaming("the config.");
            session.narrate("Meanwhile I will check the config.");
            assert!(
                session.streaming.is_empty(),
                "the turn's own round left its tail up"
            );
            assert_eq!(
                session.transcript.last().expect("an entry").text,
                "Meanwhile I will check the config."
            );
        }

        /// The key is for looking at what is happening now, and the delegate that is working is
        /// what is happening now. Anything else makes a person hunt for the one they meant.
        #[test]
        fn watching_opens_on_the_delegate_that_is_working() {
            let mut session = Session::new("none");
            let first = spawn(&mut session, "reader", "find the parser");
            session.delegate_finished(first, "answered".to_string(), false, None);
            spawn(&mut session, "checker", "run the build");

            assert!(
                session.watch(),
                "there was a delegate and the key did nothing"
            );
            assert_eq!(
                session
                    .watched_delegate()
                    .map(|delegate| delegate.kind.as_str()),
                Some("checker"),
                "the view opened on a delegate that had already finished"
            );
        }

        /// A mode that opens on an empty screen is worse than a key that does not answer: the
        /// person is now somewhere, with nothing to read and something to get out of.
        #[test]
        fn there_is_nothing_to_watch_until_a_delegate_has_run() {
            let mut session = Session::new("none");

            assert!(!session.watch(), "the view opened over no delegates at all");
            assert!(session.watching().is_none());
        }

        fn thirty_lines_returned() -> bravebot_agent::report::Returned {
            let lines: Vec<String> = (0..30).map(|n| format!("out {n}")).collect();
            bravebot_agent::report::Returned {
                lines: lines[..5].to_vec(),
                total: 30,
                from_the_end: false,
                whole: lines,
            }
        }

        /// SCROLL-10: a delegate's calls do not expand, so a long result returned while the
        /// driver reports for a delegate keeps only its glimpse and holds nothing for expansion.
        #[test]
        fn a_delegates_long_result_is_not_held_for_expansion() {
            let mut session = Session::new("none");
            spawn(&mut session, "reader", "find the parser");
            session.finish_activity(Activity::running("Read", "f").done("30 lines"));
            session.returned(thirty_lines_returned());

            let delegates = session.delegates();
            let kept = delegates[0]
                .lines
                .iter()
                .find_map(|entry| entry.returned.as_ref())
                .expect("the delegate's call lost its glimpse");
            assert_eq!(kept.whole, kept.lines, "a delegate's result was held whole");
            assert_eq!(kept.total, 30);
            assert_eq!(session.expandable_lines, 0);
        }

        /// MOUSE-25: opening the scroller on a call keeps its heading on the screen row it was drawn
        /// on where the expanded call still fits, moves the view on to show the whole of it where it
        /// would not, and puts its heading at the top where it is taller than the screen. The layout
        /// it is expanded in is the scroller's: the whole screen but the footer.
        #[test]
        fn opening_the_scroller_on_a_call_shows_it_where_it_was_or_whole() {
            use crate::select::Pane;
            use ratatui::layout::Rect;
            let at_rest = |session: &Session, first: u16, last: u16| Laid {
                width: 80,
                columns: 100,
                lines: 30,
                height: 20,
                rows: 100,
                window: Some(crate::select::Window {
                    area: Rect::new(0, 0, 80, 20),
                    top: 0,
                    view: crate::select::View::of(session),
                }),
                panes: vec![
                    (Pane::Transcript, Rect::new(0, 0, 80, 20)),
                    (Pane::Hint, Rect::new(0, 29, 100, 1)),
                ],
                targets: vec![Target::in_transcript(
                    Rect::new(0, first, 80, last - first + 1),
                    Hit::Call(0),
                    0,
                )],
                ..Laid::default()
            };
            // (first and last row at rest, first and last once expanded, the row it opens with at the
            // top of the view)
            let cases = [
                ("fits where it is", (82, 85), (82, 100), 80),
                ("is cut by the bottom", (95, 98), (95, 110), 82),
                ("is taller than the screen", (82, 85), (82, 125), 82),
            ];
            for (name, rest, expanded, top) in cases {
                let mut session = Session::new("none");
                session.finish_activity(Activity::running("Read", "f").done("30 lines"));
                session.returned(thirty_lines_returned());
                session.laid = at_rest(&session, rest.0, rest.1);
                let asked = std::cell::Cell::new((0, 0));
                let opened =
                    session.open_the_scroller_on_the_call(0, rest.0, |session, width, height| {
                        asked.set((width, height));
                        Laid {
                            width,
                            height,
                            rows: 130,
                            window: Some(crate::select::Window {
                                area: Rect::new(0, 0, width, height),
                                top: 0,
                                view: crate::select::View::of(session),
                            }),
                            targets: vec![Target::in_transcript(
                                Rect::new(0, expanded.0, width, expanded.1 - expanded.0 + 1),
                                Hit::Call(0),
                                0,
                            )],
                            ..Laid::default()
                        }
                    });
                assert!(opened, "{name}: nothing opened");
                assert_eq!(asked.get(), (100, 29), "{name}: laid out at the wrong size");
                assert!(session.scrolling(), "{name}");
                assert!(session.transcript[0].expanded, "{name}");
                assert_eq!(session.top_row(), top, "{name}");
            }
        }

        /// SCROLL-10: the key expands nothing while a delegate is the row the view is on, even
        /// when the last frame had a call in the rows on the screen that would otherwise expand.
        #[test]
        fn expanding_does_nothing_while_a_delegate_is_watched() {
            let mut session = Session::new("none");
            session.finish_activity(Activity::running("Read", "f").done("30 lines"));
            session.returned(thirty_lines_returned());
            let id = spawn(&mut session, "reader", "find the parser");
            session.delegate_finished(id, "answered".to_string(), false, None);
            session.reporting_for(None);
            session.laid = Laid {
                width: 80,
                height: 10,
                rows: 40,
                targets: vec![Target::in_transcript(
                    ratatui::layout::Rect::new(0, 32, 80, 7),
                    Hit::Call(0),
                    0,
                )],
                ..Laid::default()
            };

            assert!(session.watch());
            assert!(session.watched_delegate().is_some());
            session.toggle_expanded(|session| session.laid.clone());
            assert!(
                !session.transcript[0].expanded,
                "a call expanded under a watched delegate"
            );

            session.stop_watching();
            session.toggle_expanded(|session| session.laid.clone());
            assert!(
                session.transcript[0].expanded,
                "the fixture's call was not one the key expands"
            );
        }

        /// Which delegate is the question a person has when several are going, and a view that
        /// opened straight into one of them would answer a question they had not asked.
        #[test]
        fn several_delegates_are_opened_on_the_list_of_them() {
            let mut session = Session::new("none");
            spawn(&mut session, "reader", "find the parser");
            spawn(&mut session, "checker", "run the build");

            session.watch();
            assert!(
                session.listing_delegates(),
                "several delegates opened straight into one of them"
            );
            assert!(!session.watching_a_delegate());
        }

        /// One delegate is not a choice, and a list of one is a row somebody has to press through
        /// to reach the only thing behind it.
        #[test]
        fn one_delegate_is_opened_without_a_list_to_pick_from() {
            let mut session = Session::new("none");
            spawn(&mut session, "reader", "find the parser");

            session.watch();
            assert!(
                session.watching_a_delegate(),
                "one delegate was put behind a list of one"
            );
        }

        /// Somebody who went to look at a delegate was reading something when they left. Coming
        /// back to the end of a transcript that moved on while they were away loses their place
        /// for a reason that has nothing to do with them.
        #[test]
        fn coming_back_from_a_delegate_puts_the_turns_view_where_it_was_left() {
            let mut session = Session::new("none");
            spawn(&mut session, "reader", "find the parser");
            session.scroll = 12;

            session.watch();
            session.scroll_up(3);
            session.stop_watching();

            assert_eq!(
                session.scroll, 12,
                "the turn's view came back somewhere else"
            );
        }

        /// Reading back through a delegate must not drag the turn's own view with it, or coming
        /// back out lands somewhere nobody asked to be.
        #[test]
        fn the_turns_view_is_not_dragged_by_reading_through_a_delegate() {
            let mut session = Session::new("none");
            spawn(&mut session, "reader", "find the parser");
            session.watch();

            session.scroll_up(5);
            assert_ne!(
                session.scroll, 0,
                "reading back through a delegate moved nothing"
            );

            session.stop_watching();
            assert_eq!(
                session.scroll, 0,
                "the turn's view was dragged by the delegate's"
            );
        }

        /// Stepping through wants to arrive at the last one and know it is the last. Wrapping
        /// round to the first says the opposite, and says it silently.
        #[test]
        fn moving_between_delegates_stops_at_each_end() {
            let mut session = Session::new("none");
            spawn(&mut session, "reader", "find the parser");
            spawn(&mut session, "checker", "run the build");
            session.watch();
            session.open_watched();
            session.watch_previous();

            session.watch_previous();
            assert_eq!(session.watching().map(|watching| watching.at), Some(0));

            session.watch_next();
            session.watch_next();
            assert_eq!(
                session.watching().map(|watching| watching.at),
                Some(1),
                "moving past the last delegate wrapped round to the first"
            );
        }

        /// The way back was the one destination the list did not offer: somebody comparing two
        /// delegates could reach either and could not reach what they were reading before.
        #[test]
        fn moving_up_from_the_first_delegate_in_the_list_reaches_the_session() {
            let mut session = Session::new("none");
            spawn(&mut session, "reader", "find the parser");
            spawn(&mut session, "checker", "run the build");
            session.watch();
            session.watch_previous();

            assert!(
                !session.listing_on_the_session(),
                "the highlight left the delegates before reaching the first of them"
            );

            session.watch_previous();
            assert!(
                session.listing_on_the_session(),
                "moving up from the first delegate did not reach the session"
            );
            assert_eq!(
                session.list_highlight(),
                0,
                "the session is not the first row of the list"
            );
            assert!(
                session.watched().is_none(),
                "the session row was reported as a delegate"
            );
        }

        /// What n and p are for in a delegate's own view is comparing two runs. A key that
        /// stepped out of the mode partway through would be a different key wearing the name.
        #[test]
        fn the_session_is_not_a_step_in_a_delegates_own_view() {
            let mut session = Session::new("none");
            spawn(&mut session, "reader", "find the parser");
            spawn(&mut session, "checker", "run the build");
            session.watch();
            session.open_watched();
            session.watch_previous();

            session.watch_previous();
            assert!(
                !session.listing_on_the_session(),
                "stepping back past the first delegate left the delegates"
            );
            assert_eq!(
                session
                    .watched_delegate()
                    .map(|delegate| delegate.kind.as_str()),
                Some("reader"),
                "the view stopped being on a delegate"
            );
        }

        /// Going back to the list from a delegate puts the highlight on that delegate. Landing on
        /// the session instead would offer the way out to somebody who asked for the way back.
        #[test]
        fn going_back_to_the_list_lands_on_the_delegate_that_was_open() {
            let mut session = Session::new("none");
            spawn(&mut session, "reader", "find the parser");
            spawn(&mut session, "checker", "run the build");
            session.watch();
            session.open_watched();

            assert!(session.list_delegates());
            assert!(
                !session.listing_on_the_session(),
                "coming back from a delegate landed on the session"
            );
            assert_eq!(
                session
                    .watched_delegate()
                    .map(|delegate| delegate.kind.as_str()),
                Some("checker")
            );
        }

        /// The session is the row above the first delegate, so moving down from it lands on the
        /// first delegate and not on the second, and the highlight sits one row below the session.
        #[test]
        fn moving_down_from_the_session_in_the_list_reaches_the_first_delegate() {
            let mut session = Session::new("none");
            spawn(&mut session, "reader", "find the parser");
            spawn(&mut session, "checker", "run the build");
            session.watch();
            session.watch_previous();
            session.watch_previous();
            assert!(session.listing_on_the_session());

            session.watch_next();
            assert!(
                !session.listing_on_the_session(),
                "moving down from the session stayed on the session"
            );
            assert_eq!(
                session.list_highlight(),
                1,
                "moving down from the session did not land on the first delegate"
            );
            assert_eq!(
                session
                    .watched_delegate()
                    .map(|delegate| delegate.kind.as_str()),
                Some("reader"),
                "moving down from the session skipped the first delegate"
            );
        }

        /// What is on the screen changes when a person asks and not otherwise. A delegate that
        /// answers while somebody is reading it has not asked for anything.
        #[test]
        fn a_delegate_that_finishes_is_still_the_one_being_watched() {
            let mut session = Session::new("none");
            let id = spawn(&mut session, "reader", "find the parser");
            session.watch();

            session.delegate_finished(id, "found it in state.rs".to_string(), false, None);
            assert_eq!(
                session
                    .watched_delegate()
                    .map(|delegate| delegate.kind.as_str()),
                Some("reader"),
                "a delegate finishing took the screen away from it"
            );
        }

        /// The same rule from the other side: a turn that spawns a fourth delegate while somebody
        /// is reading the second must not move them to the fourth.
        #[test]
        fn a_new_delegate_does_not_take_the_screen_from_the_one_being_read() {
            let mut session = Session::new("none");
            spawn(&mut session, "reader", "find the parser");
            spawn(&mut session, "checker", "run the build");
            session.watch();
            session.open_watched();
            session.watch_previous();

            spawn(&mut session, "worker", "write it down");
            assert_eq!(
                session
                    .watched_delegate()
                    .map(|delegate| delegate.kind.as_str()),
                Some("reader"),
                "a delegate starting took the screen from the one being read"
            );
        }

        /// A delegate is a row of the agents list and not of the outputs list, so one starting
        /// while somebody reads what a command printed has no place in that list to move. A
        /// position shifted for a row the list does not hold moved them onto another command.
        #[test]
        fn a_new_delegate_does_not_take_the_screen_from_a_command_being_read() {
            let mut session = Session::new("none");
            ran(&mut session, "cargo test", false);
            ran(&mut session, "cargo build", false);
            assert!(
                session.watch_outputs(),
                "a command was not something to look at"
            );
            session.watch_previous();
            session.open_watched();

            spawn(&mut session, "reader", "find the parser");
            assert_eq!(
                session
                    .watched_output()
                    .map(|output| output.command.as_str()),
                Some("cargo test"),
                "a delegate starting took the screen from the command being read"
            );
        }

        /// The same shift under the list: the highlight is the row somebody moved it to, and a
        /// delegate arriving above it must not leave them pointed at a different row.
        #[test]
        fn a_new_delegate_does_not_move_the_lists_highlight() {
            let mut session = Session::new("none");
            ran(&mut session, "cargo test", false);
            ran(&mut session, "cargo build", false);
            session.watch_outputs();
            session.watch_previous();

            spawn(&mut session, "reader", "find the parser");
            assert_eq!(
                session
                    .watched_output()
                    .map(|output| output.command.as_str()),
                Some("cargo test"),
                "a delegate starting moved the list's highlight to another row"
            );
        }

        /// Somebody reading back up an open view is reading; a delegate they did not ask for
        /// starting must not drop them at its tail.
        #[test]
        fn a_new_delegate_leaves_an_open_view_where_its_reader_put_it() {
            let mut session = Session::new("none");
            spawn(&mut session, "reader", "find the parser");
            session.watch();
            session.scroll_up(6);

            spawn(&mut session, "checker", "run the build");
            assert_eq!(
                session.scroll, 6,
                "a delegate starting pulled the open view back to its tail"
            );
        }

        /// The same rule for everything else the turn reports while the view is open: content
        /// released for the person to read, and the reply taking shape under it. Both land
        /// several times a second during a turn, so either one moving the view is the run
        /// somebody opened being the run they cannot keep on the screen.
        #[test]
        fn nothing_the_turn_reports_moves_an_open_view() {
            let mut session = Session::new("none");
            spawn(&mut session, "reader", "find the parser");
            session.watch();
            session.scroll_up(6);

            session.show(quarantined("notes0.md"));
            assert_eq!(
                session.scroll, 6,
                "a released preview pulled the open view back to its tail"
            );

            session.reporting_for(None);
            session.streaming("the turn is thinking");
            assert_eq!(
                session.scroll, 6,
                "the reply taking shape pulled the open view back to its tail"
            );
        }

        /// An aside begins with nobody having pressed anything: a goal check goes out the moment
        /// a turn ends, and nothing closes a view when a turn ends, so one opened while the turn
        /// ran is still standing over the session when the check goes. Where no view is open the
        /// tail is still where the turn's own view belongs, so both states are checked: a fix
        /// that simply stopped moving the scroll would leave the session's own tail behind.
        #[test]
        fn an_aside_beginning_leaves_an_open_view_where_its_reader_put_it() {
            let mut session = Session::new("none");
            spawn(&mut session, "reader", "find the parser");
            session.watch();
            session.scroll_up(6);

            session.begin_aside();
            assert_eq!(
                session.scroll, 6,
                "an aside beginning pulled the open view back to its tail"
            );

            let mut session = Session::new("none");
            session.scroll_up(6);

            session.begin_aside();
            assert_eq!(
                session.scroll, 0,
                "an aside beginning left the turn's own view short of its tail"
            );
        }

        /// The turn taking a queued prompt is the turn's doing and not a press: the prompt was
        /// sent rounds ago and the person has been reading a view since.
        #[test]
        fn a_turn_taking_a_queued_prompt_leaves_an_open_view_where_its_reader_put_it() {
            let mut session = Session::new("none");
            spawn(&mut session, "reader", "find the parser");
            session.watch();
            queue(&mut session, "and tidy up");
            session.scroll_up(6);

            session.interjected();
            assert_eq!(
                session.scroll, 6,
                "the turn taking a queued prompt pulled the open view back to its tail"
            );
        }

        /// The same holds with no view open, where `scroll` is the transcript's own place, at rest
        /// and under the scroller alike. Each of these lands below somebody reading further up
        /// while the turn runs, and each moving the view would cost them their place once per
        /// event, with nothing pressed to ask for it.
        #[test]
        fn nothing_a_running_turn_adds_moves_a_scrolled_back_view() {
            type Lands = fn(&mut Session);
            let events: [(&str, Lands); 3] = [
                ("a released preview", |session| {
                    session.show(quarantined("notes0.md"))
                }),
                ("a delegate starting", |session| {
                    spawn(session, "reader", "find the parser");
                }),
                ("the turn taking a queued prompt", Session::interjected),
            ];
            for (event, lands) in events {
                for (place, scroller) in [("at rest", false), ("under the scroller", true)] {
                    let mut session = Session::new("none");
                    queue(&mut session, "and tidy up");
                    session.note_layout(Laid {
                        width: 80,
                        height: 10,
                        rows: 100,
                        ..Laid::default()
                    });
                    if scroller {
                        session.open_scroller();
                    }
                    session.scroll_up(40);
                    let looking_at = session.top_row();
                    assert_eq!(looking_at, 50, "the view is not scrolled back off the tail");

                    lands(&mut session);
                    session.note_layout(Laid {
                        width: 80,
                        height: 10,
                        rows: 130,
                        ..Laid::default()
                    });
                    assert_eq!(
                        session.top_row(),
                        looking_at,
                        "{event} moved a view scrolled back {place}"
                    );
                }
            }
        }

        /// Each of these puts the transcript back at its tail, and each happens with nobody pressing
        /// anything for it. Under the scroller no key reaches the box at all, whether it is showing
        /// the transcript or the last request, so the one press the reader made was the one that
        /// took them to the row they are on, and moving them off it takes away what they opened the
        /// scroller to do. With nothing open the tail is still where each of them takes the
        /// transcript, so that state is checked too: a fix that stopped putting the view back at all
        /// would hold the scroller and leave the transcript short of its tail.
        #[test]
        fn what_starts_without_a_press_leaves_an_open_scroller_where_its_reader_put_it() {
            type Step = fn(&mut Session);
            let events: [(&str, Step, Step); 9] = [
                (
                    "the queue starting a turn",
                    |session| {
                        queue(session, "and tidy up");
                        session.complete("an answer", Vec::new(), 0);
                    },
                    |session| {
                        session
                            .send_queued()
                            .expect("the queued prompt did not begin a turn");
                    },
                ),
                (
                    "a loop's tick",
                    |session| {
                        session.start_loop(
                            crate::loops::request("5m /status"),
                            Vec::new(),
                            Vec::new(),
                            NamesFrom::nothing(),
                        );
                        session.complete("an answer", Vec::new(), 0);
                    },
                    |session| {
                        session
                            .dispatch_tick()
                            .expect("the tick did not begin a turn");
                    },
                ),
                (
                    "a watch firing",
                    |session| session.arm_watch("notes.md", "/work", saw("first")),
                    |session| {
                        session
                            .watch_fired(Instant::now() + Duration::from_secs(6), |_, _| {
                                saw("second")
                            })
                            .expect("the change did not begin a turn");
                    },
                ),
                (
                    "a goal sending the work back",
                    |session| session.start_goal("cargo test exits 0".to_string()),
                    |session| {
                        session
                            .goal_not_met("nothing above runs the tests".to_string())
                            .expect("the goal did not send the work back");
                    },
                ),
                (
                    "the queue giving up a command line",
                    |session| {
                        queue_shell(session, "ls -1");
                        session.complete("an answer", Vec::new(), 0);
                    },
                    |session| {
                        session
                            .take_queued_shell()
                            .expect("the queued command line was not taken");
                    },
                ),
                ("a command starting", |_| {}, Session::begin_command),
                (
                    "what a command printed",
                    |_| {},
                    |session| session.printed("first\nsecond"),
                ),
                (
                    "what a command run privately printed",
                    |_| {},
                    |session| session.printed_privately("first\nsecond"),
                ),
                ("an aside beginning", |_| {}, Session::begin_aside),
            ];
            for (event, before, starts) in events {
                for place in ["at rest", "the scroller", "the request view"] {
                    let mut session = Session::new("none");
                    before(&mut session);
                    session.note_layout(Laid {
                        width: 80,
                        height: 10,
                        rows: 100,
                        ..Laid::default()
                    });
                    match place {
                        "at rest" => session.scroll_up(40),
                        "the scroller" => {
                            session.open_scroller();
                            session.scroller_back(40);
                        }
                        _ => {
                            session.set_last_request(a_request());
                            session.show_request();
                            session.scroller_to_last_row();
                            session.scroller_back(40);
                        }
                    }
                    assert_eq!(
                        session.top_row(),
                        50,
                        "the view is not scrolled back off the tail"
                    );

                    starts(&mut session);
                    session.note_layout(Laid {
                        width: 80,
                        height: 10,
                        rows: 130,
                        ..Laid::default()
                    });
                    if place == "at rest" {
                        assert_eq!(
                            session.top_row(),
                            120,
                            "{event} left the transcript short of its tail"
                        );
                    } else {
                        assert!(session.scrolling(), "{event} closed {place}");
                        assert_eq!(
                            session.viewing_request(),
                            place == "the request view",
                            "{event} changed what {place} was showing"
                        );
                        assert_eq!(
                            session.top_row(),
                            50,
                            "{event} moved the row {place} was holding"
                        );
                    }
                }
            }
        }

        /// A prompt typed and sent while a turn is running, which is what the turn later takes.
        fn queue(session: &mut Session, prompt: &str) {
            session.status = Status::Working;
            session.input = prompt.to_string();
            assert!(session.queue(), "the prompt was not taken as a queued one");
        }

        /// The other half of the same queued prompt: where the turn ended before it was taken, the
        /// prompt becomes a turn of its own instead of an interjection. Nobody pressed anything for
        /// that either, and it is the loop draining the queue as the turn finishes, so a view
        /// opened during the turn is still standing over the session when it happens.
        #[test]
        fn a_turn_the_queue_starts_leaves_an_open_view_where_its_reader_put_it() {
            let mut session = Session::new("none");
            spawn(&mut session, "reader", "find the parser");
            queue(&mut session, "and tidy up");
            session.watch();
            session.complete("an answer", Vec::new(), 0);
            session.scroll_up(6);

            session
                .send_queued()
                .expect("the queued prompt did not begin a turn");
            assert_eq!(
                session.scroll, 6,
                "the queue starting a turn pulled the open view back to its tail"
            );

            let mut session = Session::new("none");
            queue(&mut session, "and tidy up");
            session.complete("an answer", Vec::new(), 0);
            session.scroll_up(6);

            session
                .send_queued()
                .expect("the queued prompt did not begin a turn");
            assert_eq!(
                session.scroll, 0,
                "the queue starting a turn left the transcript short of its tail"
            );
        }

        /// A tick of a loop is the clock's doing: the person asked for a prompt every so often
        /// once, rounds ago, and the tick that comes due while they are reading a delegate is not
        /// them asking for the screen back.
        #[test]
        fn a_loop_tick_leaves_an_open_view_where_its_reader_put_it() {
            let mut session = Session::new("none");
            spawn(&mut session, "reader", "find the parser");
            session.start_loop(
                crate::loops::request("5m /status"),
                Vec::new(),
                Vec::new(),
                NamesFrom::nothing(),
            );
            session.complete("an answer", Vec::new(), 0);
            session.watch();
            session.scroll_up(6);

            session
                .dispatch_tick()
                .expect("the tick did not begin a turn");
            assert_eq!(
                session.scroll, 6,
                "a loop's tick pulled the open view back to its tail"
            );

            let mut session = Session::new("none");
            session.start_loop(
                crate::loops::request("5m /status"),
                Vec::new(),
                Vec::new(),
                NamesFrom::nothing(),
            );
            session.complete("an answer", Vec::new(), 0);
            session.scroll_up(6);

            session
                .dispatch_tick()
                .expect("the tick did not begin a turn");
            assert_eq!(
                session.scroll, 0,
                "a loop's tick left the transcript short of its tail"
            );
        }

        /// A file changing on disk is the one event in this program that nobody presses a key for
        /// at all, so a view open when it fires is a view whose reader is still reading.
        #[test]
        fn a_watch_firing_leaves_an_open_view_where_its_reader_put_it() {
            let later = Instant::now() + Duration::from_secs(6);

            let mut session = Session::new("none");
            spawn(&mut session, "reader", "find the parser");
            session.arm_watch("notes.md", "/work", saw("first"));
            session.watch();
            session.scroll_up(6);

            session
                .watch_fired(later, |_, _| saw("second"))
                .expect("the change did not begin a turn");
            assert_eq!(
                session.scroll, 6,
                "a watch firing pulled the open view back to its tail"
            );

            let mut session = Session::new("none");
            session.arm_watch("notes.md", "/work", saw("first"));
            session.scroll_up(6);

            session
                .watch_fired(later, |_, _| saw("second"))
                .expect("the change did not begin a turn");
            assert_eq!(
                session.scroll, 0,
                "a watch firing left the transcript short of its tail"
            );
        }

        /// A command line that waited is given up as the turn ends, starts, and prints what it
        /// captured: three events in a row, none of them a press. All three are checked because
        /// each moves the offset on its own, so a view that survived the first two would still be
        /// pulled to the tail by the third.
        #[test]
        fn a_queued_command_line_leaves_an_open_view_where_its_reader_put_it() {
            let mut session = Session::new("none");
            spawn(&mut session, "reader", "find the parser");
            queue_shell(&mut session, "ls -1");
            session.watch();
            session.complete("an answer", Vec::new(), 0);
            session.scroll_up(6);

            session
                .take_queued_shell()
                .expect("the queued command line was not taken");
            assert_eq!(
                session.scroll, 6,
                "the queue giving up a command line pulled the open view back to its tail"
            );

            session.begin_command();
            assert_eq!(
                session.scroll, 6,
                "the command starting pulled the open view back to its tail"
            );

            session.printed("first\nsecond");
            assert_eq!(
                session.scroll, 6,
                "what the command printed pulled the open view back to its tail"
            );

            let mut session = Session::new("none");
            queue_shell(&mut session, "ls -1");
            session.complete("an answer", Vec::new(), 0);
            session.scroll_up(6);

            session
                .take_queued_shell()
                .expect("the queued command line was not taken");
            assert_eq!(
                session.scroll, 0,
                "the queue giving up a command line left the transcript short of its tail"
            );

            session.scroll_up(6);
            session.begin_command();
            assert_eq!(
                session.scroll, 0,
                "the command starting left the transcript short of its tail"
            );

            session.scroll_up(6);
            session.printed("first\nsecond");
            assert_eq!(
                session.scroll, 0,
                "what the command printed left the transcript short of its tail"
            );
        }

        /// A goal judged the work short and sent it back, which is the goal's round and not a
        /// press: the condition was typed rounds ago and the person has been reading a view since.
        #[test]
        fn a_goal_sending_the_work_back_leaves_an_open_view_where_its_reader_put_it() {
            let mut session = Session::new("none");
            spawn(&mut session, "reader", "find the parser");
            session.start_goal("cargo test exits 0".to_string());
            session.watch();
            session.scroll_up(6);

            session
                .goal_not_met("nothing above runs the tests".to_string())
                .expect("the goal did not send the work back");
            assert_eq!(
                session.scroll, 6,
                "a goal sending the work back pulled the open view back to its tail"
            );

            let mut session = Session::new("none");
            session.start_goal("cargo test exits 0".to_string());
            session.scroll_up(6);

            session
                .goal_not_met("nothing above runs the tests".to_string())
                .expect("the goal did not send the work back");
            assert_eq!(
                session.scroll, 0,
                "a goal sending the work back left the transcript short of its tail"
            );
        }

        /// A command line typed and sent while a turn is running, which the queue gives up when it
        /// ends. Shell mode is armed by hand because `!` is answered only at rest, and the line
        /// under it is queued rather than run for exactly the reason this test is about.
        fn queue_shell(session: &mut Session, line: &str) {
            session.status = Status::Working;
            session.shell = true;
            session.input = line.to_string();
            assert!(
                session.queue_shell(),
                "the command line was not taken as a queued one"
            );
        }

        /// A line typed `!!` and queued behind a turn comes out as the private kind, and the plain
        /// taker leaves it alone, so neither form can be run as the other.
        ///
        /// Rejects: the queue forgetting which form a line was typed in, which would record the
        /// output of a line the person asked to keep private.
        #[test]
        fn a_queued_private_line_is_taken_as_private_only() {
            let mut session = Session::new("none");
            session.shell_private = true;
            queue_shell(&mut session, "cat .env");
            session.status = Status::Idle;

            assert_eq!(session.take_queued_shell(), None);
            assert_eq!(
                session.take_queued_private_shell(),
                Some("cat .env".to_string())
            );
        }

        /// The plain form is unchanged by the private one existing.
        #[test]
        fn a_queued_plain_line_is_not_taken_as_private() {
            let mut session = Session::new("none");
            queue_shell(&mut session, "ls");
            session.status = Status::Idle;

            assert_eq!(session.take_queued_private_shell(), None);
            assert_eq!(session.take_queued_shell(), Some("ls".to_string()));
        }

        /// The whole of what the mode is for: the lines on the screen are the delegate's own.
        #[test]
        fn watching_a_delegate_shows_its_lines_rather_than_the_turns() {
            let mut session = Session::new("none");
            session.reporting_for(None);
            session
                .transcript
                .push(Entry::user("what is in the parser"));
            spawn(&mut session, "reader", "find the parser");
            session.start_activity(Activity::running("Read", "parser.rs"));

            session.watch();
            let viewed = session.viewed();
            assert_eq!(
                viewed.len(),
                1,
                "the turn's own lines were in the delegate's view"
            );
            assert_eq!(
                viewed[0].activity.as_ref().unwrap().target,
                "parser.rs",
                "the delegate's own line was not what was viewed"
            );
        }

        /// A delegate belongs to the conversation that spawned it, and the mode standing over one
        /// after the conversation has gone is standing over nothing.
        #[test]
        fn clearing_closes_the_view_over_a_delegate() {
            let mut session = Session::new("none");
            spawn(&mut session, "reader", "find the parser");
            session.watch();

            session.clear();
            assert!(
                session.watching().is_none(),
                "the view outlived its delegates"
            );
            assert!(session.viewed().is_empty());
        }

        fn ran(session: &mut Session, command: &str, read: bool) {
            session.command_printed(bravebot_agent::report::Printed {
                command: command.to_string(),
                lines: vec!["first".to_string(), "second".to_string()],
                total: 2,
                read_by_the_planner: read,
                outcome: bravebot_agent::report::Outcome::Succeeded,
                job: None,
            });
        }

        /// A command's output is drawn nowhere else in full, which is the same reason a delegate's
        /// work has a view: a line saying "12 lines, quarantined" does not tell somebody who owns
        /// the directory what their agent just ran.
        #[test]
        fn a_command_this_session_ran_is_something_the_view_can_open() {
            let mut session = Session::new("none");
            assert!(!session.watch_outputs(), "the entry opened on nothing");

            ran(&mut session, "cargo test", false);
            assert!(
                !session.watch(),
                "the watch key opened on a command, which is not an agent"
            );
            assert!(
                session.watch_outputs(),
                "a command was not something to look at"
            );
            assert!(matches!(session.watched(), Some(Watched::Output(_))));
            assert_eq!(
                session.watched_output().map(|o| o.command.as_str()),
                Some("cargo test")
            );
        }

        /// WATCH-7. The list the watch key opens holds agents and no command, so a session that
        /// ran a command and a delegate lists the delegate alone. A list built from every kind of
        /// row puts the build that passed beside the agent that did the work.
        #[test]
        fn the_watch_list_holds_the_delegate_and_not_the_command() {
            let mut session = Session::new("none");
            ran(&mut session, "cargo test", true);
            spawn(&mut session, "reader", "find the parser");

            let rows = session.watchable();

            assert_eq!(rows.len(), 1, "the list held a row besides the delegate");
            assert!(matches!(rows[0], Watched::Delegate(_)));
        }

        /// Two lists rather than one: the delegates and asides are opened by the watch key and
        /// the commands by their own entry, so neither list holds a row of the other kind.
        #[test]
        fn the_two_lists_hold_their_own_kinds_of_row() {
            let mut session = Session::new("none");
            spawn(&mut session, "reader", "find the parser");
            ran(&mut session, "cargo test", true);

            let agents = session.watchable_in(WatchScope::Agents);
            assert_eq!(agents.len(), 1);
            assert!(matches!(agents[0], Watched::Delegate(_)));
            let outputs = session.watchable_in(WatchScope::Outputs);
            assert_eq!(outputs.len(), 1);
            assert!(matches!(outputs[0], Watched::Output(_)));
        }

        /// Delegates first and commands after them, so a row's place does not move under somebody
        /// stepping through it when the next command runs.
        #[test]
        fn a_rows_place_in_the_list_does_not_move_when_the_next_command_runs() {
            let mut session = Session::new("none");
            ran(&mut session, "first", true);
            session.watch();
            let before = session.watched_output().map(|o| o.command.clone());
            ran(&mut session, "second", true);
            assert_eq!(
                session.watched_output().map(|o| o.command.clone()),
                before,
                "the view moved to a command nobody asked for"
            );
        }

        /// The one thing a person cannot work out from the bytes, and the thing the whole design
        /// turns on: the same output either reached a model's context or did not.
        #[test]
        fn a_command_row_keeps_whether_the_planner_read_it() {
            let mut session = Session::new("none");
            ran(&mut session, "cat secret", false);
            ran(&mut session, "cargo test", true);
            let kept: Vec<bool> = session
                .outputs()
                .iter()
                .map(|output| output.read_by_the_planner)
                .collect();
            assert_eq!(kept, [false, true]);
        }

        fn job_started(session: &mut Session, name: &str, line: &str) {
            session.job(bravebot_agent::report::JobEvent::Started {
                name: name.to_string(),
                line: line.to_string(),
                moved_after: None,
                stop: bravebot_core::cancel::JobStop::new(),
            });
        }

        fn job_looked(session: &mut Session, name: &str, lines: &[&str]) {
            session.command_printed(bravebot_agent::report::Printed {
                command: "job_output".to_string(),
                lines: lines.iter().map(|line| line.to_string()).collect(),
                total: lines.len(),
                read_by_the_planner: true,
                outcome: bravebot_agent::report::Outcome::Running {
                    ran_for: Duration::from_secs(4),
                    waited: None,
                },
                job: Some(name.to_string()),
            });
        }

        fn job_ended(session: &mut Session, name: &str) {
            session.job(bravebot_agent::report::JobEvent::Ended {
                name: name.to_string(),
                outcome: bravebot_agent::report::Outcome::Succeeded,
            });
        }

        /// A job that has printed nothing yet is still running, and a list that shows it only once
        /// it is looked at says nothing while that is the one thing a person needs to know.
        #[test]
        fn a_job_has_its_row_from_the_moment_it_starts() {
            let mut session = Session::new("none");
            job_started(&mut session, "job:1", "cargo build");

            assert_eq!(session.outputs().len(), 1, "starting made no row");
            let (row, job) = session.jobs().next().expect("the row was not a job");
            assert_eq!(row.command, "cargo build");
            assert_eq!(job.name, "job:1");
            assert!(row.lines.is_empty());
            assert_eq!(session.jobs_running(), 1);
        }

        /// Each look and the finish land on the row made at the start. A row per look would move
        /// the job under somebody stepping through the list and leave a running row behind it.
        #[test]
        fn a_look_and_the_finish_update_the_jobs_row_and_add_none() {
            let mut session = Session::new("none");
            job_started(&mut session, "job:1", "cargo build");
            job_looked(&mut session, "job:1", &["Compiling a"]);
            job_looked(&mut session, "job:1", &["Compiling b"]);
            job_ended(&mut session, "job:1");

            assert_eq!(session.outputs().len(), 1, "a look added a row");
            let (row, job) = session.jobs().next().unwrap();
            assert_eq!(row.lines, ["Compiling a", "Compiling b"]);
            assert_eq!(row.total, 2);
            assert_eq!(row.outcome, bravebot_agent::report::Outcome::Succeeded);
            assert_eq!(job.state, JobState::Ended);
            assert_eq!(session.jobs_running(), 0);
        }

        /// A delegate runs its own turn with its own numbering, so its `job:1` and the turn's are
        /// two jobs, and ending one ends only that one.
        #[test]
        fn a_delegates_job_and_the_turns_of_the_same_name_are_two_rows() {
            let mut session = Session::new("none");
            job_started(&mut session, "job:1", "cargo build");
            let id = spawn(&mut session, "reader", "find the parser");
            job_started(&mut session, "job:1", "cargo test");
            // The delegate's job is the newer row, so a search that ignored whose it is finds it.
            session.reporting_for(None);
            job_ended(&mut session, "job:1");

            let jobs: Vec<_> = session
                .jobs()
                .map(|(row, job)| (row.command.as_str(), job.delegate, job.state))
                .collect();
            assert_eq!(
                jobs,
                [
                    ("cargo build", None, JobState::Ended),
                    ("cargo test", Some(id), JobState::Running),
                ]
            );
        }

        /// WATCH-22. What a job printed is drawn in its row and nowhere else, so a look at a job
        /// with no row of its own adds none. A row made from it would be a second row for the job,
        /// listed as a plain command, and a delegate's row by the same name is not its row either.
        #[test]
        fn a_look_at_a_job_with_no_row_of_its_own_adds_no_row() {
            let mut session = Session::new("none");
            spawn(&mut session, "reader", "find the parser");
            job_started(&mut session, "job:1", "cargo test");
            session.reporting_for(None);
            job_looked(&mut session, "job:1", &["Compiling a"]);

            assert_eq!(session.outputs().len(), 1, "the look made a row");
            assert!(
                session.outputs()[0].lines.is_empty(),
                "the turn's look landed on the delegate's row"
            );
        }

        /// A job the turn stopped did not finish and did not fail, and "running" would be a lie
        /// once the turn that owned it is gone.
        #[test]
        fn a_job_the_turn_stopped_reads_as_stopped_with_the_turn() {
            let mut session = Session::new("none");
            job_started(&mut session, "job:1", "sleep 600");
            session.job(bravebot_agent::report::JobEvent::Dropped {
                name: "job:1".to_string(),
            });

            let (row, job) = session.jobs().next().unwrap();
            assert_eq!(job.state, JobState::EndedWithTurn);
            assert_eq!(job.standing(&row.outcome), "stopped when the turn ended");
            assert_eq!(session.jobs_running(), 0);
        }

        /// No job outlives its turn, so a turn that ends without a word about a job has ended it
        /// all the same; and the next turn's count starts from nothing.
        #[test]
        fn a_turn_ending_ends_its_jobs_and_the_next_counts_only_its_own() {
            let mut session = session();
            session.type_char('a');
            session.submit();
            job_started(&mut session, "job:1", "sleep 600");
            session.complete("an answer", Vec::new(), 0);

            let (_, job) = session
                .jobs()
                .next()
                .expect("the ended turn's job was gone");
            assert_eq!(job.state, JobState::EndedWithTurn);
            assert_eq!(session.jobs_running(), 0);

            session.type_char('b');
            session.submit();
            assert_eq!(
                session.jobs().count(),
                0,
                "the last turn's job was this one's"
            );
            assert_eq!(
                session.outputs().len(),
                1,
                "the last turn's row left the list"
            );
        }

        /// RUN-15. A session that keeps its jobs has one still running when its turn ends, and the
        /// next turn lists it and counts it, so a person can see and stop it there. A turn ending
        /// that marked it ended with the turn, or a next turn that dropped its row, fails here.
        #[test]
        fn a_kept_job_is_still_running_and_listed_in_the_next_turn() {
            let mut session = session();
            session.keep_jobs_between_turns();
            session.type_char('a');
            session.submit();
            job_started(&mut session, "job:1", "sleep 600");
            session.complete("an answer", Vec::new(), 0);

            let (_, job) = session
                .jobs()
                .next()
                .expect("the job was dropped at the turn end");
            assert_eq!(job.state, JobState::Running);
            assert_eq!(session.jobs_running(), 1);

            session.type_char('b');
            session.submit();
            assert_eq!(
                session.jobs().count(),
                1,
                "the next turn did not list the job"
            );
            assert_eq!(session.jobs_running(), 1);

            session.job(bravebot_agent::report::JobEvent::Ended {
                name: "job:1".to_string(),
                outcome: bravebot_agent::report::Outcome::Succeeded,
            });
            assert_eq!(
                session.jobs_running(),
                0,
                "the finish did not reach the kept row"
            );
        }

        /// RUN-15. A job that ended before a turn began no longer counts, and a session that does
        /// not keep jobs is unchanged by the keeping of others.
        #[test]
        fn a_kept_jobs_session_lists_only_what_is_still_running_in_the_next_turn() {
            let mut session = session();
            session.keep_jobs_between_turns();
            session.type_char('a');
            session.submit();
            job_started(&mut session, "job:1", "make");
            session.job(bravebot_agent::report::JobEvent::Ended {
                name: "job:1".to_string(),
                outcome: bravebot_agent::report::Outcome::Succeeded,
            });
            session.complete("an answer", Vec::new(), 0);

            session.type_char('b');
            session.submit();
            assert_eq!(session.jobs().count(), 0, "a finished job was listed again");
            assert!(session.kept_jobs().is_some());
        }

        /// RUN-15. `/clear` ends the conversation the jobs belonged to, and the session still keeps
        /// jobs for the one that begins.
        #[test]
        fn clearing_the_session_empties_the_job_list_and_goes_on_keeping_jobs() {
            let mut session = session();
            session.keep_jobs_between_turns();
            session.type_char('a');
            session.submit();
            job_started(&mut session, "job:1", "sleep 600");
            session.complete("an answer", Vec::new(), 0);
            session.clear();
            assert_eq!(session.jobs().count(), 0);
            assert!(session.kept_jobs().is_some());
        }

        /// A row keeps what one look keeps and no more, and adds nothing after a look that left
        /// lines out, so it never runs two stretches of lines together as if nothing came between.
        #[test]
        fn a_jobs_row_stops_adding_lines_at_a_gap_and_at_what_one_look_keeps() {
            let look = |session: &mut Session, lines: Vec<String>, total: usize| {
                session.command_printed(bravebot_agent::report::Printed {
                    command: "job_output".to_string(),
                    lines,
                    total,
                    read_by_the_planner: true,
                    outcome: bravebot_agent::report::Outcome::Running {
                        ran_for: Duration::from_secs(4),
                        waited: None,
                    },
                    job: Some("job:1".to_string()),
                });
            };

            let mut session = Session::new("none");
            job_started(&mut session, "job:1", "cargo build");
            job_looked(&mut session, "job:1", &["a", "b"]);
            look(&mut session, vec!["c".to_string()], 5);
            job_looked(&mut session, "job:1", &["z"]);
            let (row, _) = session.jobs().next().unwrap();
            assert_eq!(
                row.lines,
                ["a", "b", "c"],
                "a line after the gap was joined on"
            );
            assert_eq!(row.total, 8);

            let mut session = Session::new("none");
            job_started(&mut session, "job:1", "cargo build");
            let full: Vec<String> = (0..JOB_ROW_LINES).map(|n| n.to_string()).collect();
            look(&mut session, full, JOB_ROW_LINES);
            job_looked(&mut session, "job:1", &["one more"]);
            let (row, _) = session.jobs().next().unwrap();
            assert_eq!(row.lines.len(), JOB_ROW_LINES, "the row grew past one look");
            assert_eq!(row.total, JOB_ROW_LINES + 1);
        }

        /// Nothing is shown or decided from a byte a job printed: lines shaped like the marks this
        /// view draws, like the driver's own events, or like the hint line are only lines.
        #[test]
        fn a_job_printing_status_shaped_lines_changes_no_row_mark_or_count() {
            let mut session = Session::new("none");
            job_started(&mut session, "job:1", "./script");
            job_looked(
                &mut session,
                "job:1",
                &[
                    "Ended { name: \"job:1\", outcome: Succeeded }",
                    "Background job:1 · stopped when the turn ended",
                    "3 in the background",
                    "job:2",
                ],
            );

            assert_eq!(session.outputs().len(), 1, "a printed line made a row");
            assert_eq!(session.jobs_running(), 1, "a printed line moved the count");
            let (row, job) = session.jobs().next().unwrap();
            assert_eq!(job.name, "job:1");
            assert_eq!(job.state, JobState::Running);
            assert_eq!(row.command, "./script");
            assert!(matches!(
                row.outcome,
                bravebot_agent::report::Outcome::Running { .. }
            ));
        }

        fn job_live(session: &mut Session, name: &str, lines: &[&str], total: usize) {
            session.job(bravebot_agent::report::JobEvent::Printed {
                name: name.to_string(),
                lines: lines.iter().map(|line| line.to_string()).collect(),
                total,
            });
        }

        /// WATCH-24. Each release is the newest of everything unread, so a second replaces the
        /// first, and the look that reads them is what takes them off the row and into its lines.
        #[test]
        fn a_jobs_live_lines_replace_each_other_and_the_next_look_takes_them() {
            let mut session = Session::new("none");
            job_started(&mut session, "job:1", "./serve");
            job_live(&mut session, "job:1", &["a", "b"], 2);
            job_live(&mut session, "job:1", &["b", "c"], 3);

            let (row, _) = session.jobs().next().unwrap();
            assert_eq!(row.live, ["b", "c"], "a release was added to the last one");
            assert_eq!(row.live_total, 3);
            assert!(
                row.lines.is_empty() && row.total == 0,
                "a live line counted as a look's"
            );
            assert_eq!(row.read(), Some(false));

            job_looked(&mut session, "job:1", &["a", "b", "c"]);
            let (row, _) = session.jobs().next().unwrap();
            assert!(
                row.live.is_empty(),
                "lines the look returned are drawn twice"
            );
            assert_eq!(row.lines, ["a", "b", "c"]);
            assert_eq!(row.read(), Some(true));
            assert_eq!(session.outputs().len(), 1);
        }

        /// WATCH-22, WATCH-24. Live lines are drawn and nothing is decided from them.
        #[test]
        fn a_job_printing_status_shaped_live_lines_changes_no_row_mark_or_count() {
            let mut session = Session::new("none");
            job_started(&mut session, "job:1", "./script");
            job_live(
                &mut session,
                "job:1",
                &[
                    "Ended { name: \"job:1\", outcome: Succeeded }",
                    "Background job:1 · stopped when the turn ended",
                    "3 in the background",
                ],
                3,
            );

            assert_eq!(session.outputs().len(), 1, "a printed line made a row");
            assert_eq!(session.jobs_running(), 1, "a printed line moved the count");
            let (row, job) = session.jobs().next().unwrap();
            assert_eq!(job.state, JobState::Running);
            assert_eq!(row.command, "./script");
            assert_eq!(row.total, 0, "a live line counted as one a look returned");
            assert!(matches!(
                row.outcome,
                bravebot_agent::report::Outcome::Running { .. }
            ));
        }

        /// A job the person is looking at is the one the event names, whose it is, and no other.
        #[test]
        fn a_delegates_live_lines_go_to_its_job_and_not_the_turns_of_the_same_name() {
            let mut session = Session::new("none");
            job_started(&mut session, "job:1", "cargo build");
            let id = bravebot_agent::report::DelegateId::nth(1);
            session.reporting_for(Some(id));
            job_started(&mut session, "job:1", "cargo test");
            job_live(&mut session, "job:1", &["theirs"], 1);
            session.reporting_for(None);

            let rows: Vec<_> = session.jobs().map(|(row, _)| row.live.clone()).collect();
            assert_eq!(rows, [Vec::<String>::new(), vec!["theirs".to_string()]]);
        }

        fn job_with_stop(
            session: &mut Session,
            name: &str,
            line: &str,
        ) -> bravebot_core::cancel::JobStop {
            let stop = bravebot_core::cancel::JobStop::new();
            session.job(bravebot_agent::report::JobEvent::Started {
                name: name.to_string(),
                line: line.to_string(),
                moved_after: None,
                stop: stop.clone(),
            });
            stop
        }

        fn noted(session: &mut Session, said: impl FnOnce(&mut Session)) -> Vec<String> {
            let before = session.transcript.len();
            said(session);
            session.transcript[before..]
                .iter()
                .map(|entry| entry.text.clone())
                .collect()
        }

        /// RUN-27. Each job is listed by the name `/jobs stop` takes, with its command and the
        /// words `/status` uses for where it is; and a turn with none says so.
        #[test]
        fn jobs_lists_each_job_by_the_name_a_stop_takes_and_where_it_is() {
            let mut session = Session::new("none");
            assert_eq!(noted(&mut session, Session::report_jobs), [t!(jobs_none)]);

            job_started(&mut session, "job:1", "cargo build");
            job_started(&mut session, "job:2", "cargo test");
            job_ended(&mut session, "job:2");
            let id = spawn(&mut session, "reader", "find the parser");
            job_started(&mut session, "job:1", "./serve");
            session.reporting_for(None);

            let said = noted(&mut session, Session::report_jobs);
            assert_eq!(said.len(), 3, "{said:?}");
            assert!(
                said[0].starts_with("job:1: cargo build, running "),
                "{said:?}"
            );
            assert_eq!(said[1], "job:2: cargo test, succeeded");
            assert!(
                said[2].starts_with(&format!("job:1 {id}: ./serve, running ")),
                "{said:?}"
            );
            assert!(
                said[2].ends_with(&format!(", started by delegate {id}")),
                "{said:?}"
            );
        }

        /// RUN-27. A row at "being stopped" with no turn in flight is one nothing will read the
        /// token of, so the person's second try is carried out and not answered "already being
        /// stopped", which was the whole of what typing it again did.
        #[test]
        fn a_second_stop_with_no_turn_in_flight_is_not_refused() {
            let mut session = Session::new("none");
            session.keep_jobs_between_turns();
            job_with_stop(&mut session, "job:1", "sleep 600");
            assert!(!session.a_turn_is_running());
            // The first stop finds nothing registered to kill, which leaves the row Stopping.
            assert!(session.stop_job("job:1", None));
            let (_, job) = session.jobs().next().unwrap();
            assert_eq!(job.state, JobState::Stopping);

            let said = noted(&mut session, |session| {
                assert!(session.stop_job("job:1", None));
            });
            assert_eq!(said, [t!(job_stop_asked, name = "job:1")]);
        }

        /// RUN-27. A stop sets the job's token and nothing more, so the row says it is being
        /// stopped, and counts as running, until the driver says it ended and who ended it.
        #[test]
        fn a_stop_sets_the_jobs_token_and_the_row_waits_for_the_driver() {
            let mut session = Session::new("none");
            let stop = job_with_stop(&mut session, "job:1", "sleep 600");
            let other = job_with_stop(&mut session, "job:2", "sleep 600");

            let said = noted(&mut session, |session| {
                assert!(session.stop_job("job:1", None));
            });
            assert_eq!(said, [t!(job_stop_asked, name = "job:1")]);
            assert!(stop.is_requested());
            assert!(!other.is_requested(), "the stop reached another job");
            let (row, job) = session.jobs().next().unwrap();
            assert_eq!(job.state, JobState::Stopping);
            assert_eq!(job.standing(&row.outcome), "being stopped");
            assert_eq!(session.jobs_running(), 2);

            let said = noted(&mut session, |session| {
                assert!(!session.stop_job("job:1", None));
            });
            assert_eq!(said, [t!(job_stop_already_asked, name = "job:1")]);

            session.job(bravebot_agent::report::JobEvent::Ended {
                name: "job:1".to_string(),
                outcome: bravebot_agent::report::Outcome::StoppedByTheUser(Duration::from_secs(3)),
            });
            let (row, job) = session.jobs().next().unwrap();
            assert_eq!(job.state, JobState::Ended);
            assert!(
                job.standing(&row.outcome)
                    .starts_with("stopped by you after"),
                "{}",
                job.standing(&row.outcome)
            );
            assert_eq!(session.jobs_running(), 1);
        }

        /// RUN-27. Each delegate numbers its own jobs, so the delegate's number is what tells two
        /// `job:1`s apart, and a stop without one is the turn's own.
        #[test]
        fn a_stop_reaches_the_job_of_the_delegate_it_names_and_no_other() {
            let mut session = Session::new("none");
            let turns = job_with_stop(&mut session, "job:1", "cargo build");
            let id = spawn(&mut session, "reader", "find the parser");
            let delegates = job_with_stop(&mut session, "job:1", "cargo test");
            session.reporting_for(None);

            assert!(session.stop_job("job:1", Some(&id.to_string())));
            assert!(delegates.is_requested());
            assert!(!turns.is_requested(), "the turn's job:1 was stopped");

            assert!(session.stop_job("job:1", None));
            assert!(turns.is_requested());
        }

        /// RUN-27. A job that is not there, or has already ended, is only answered: no token is
        /// set, since there is nothing left to stop.
        #[test]
        fn a_stop_of_a_job_that_is_not_running_says_so_and_sets_nothing() {
            let mut session = Session::new("none");
            let ended = job_with_stop(&mut session, "job:1", "cargo build");
            job_ended(&mut session, "job:1");
            let dropped = job_with_stop(&mut session, "job:2", "sleep 600");
            session.job(bravebot_agent::report::JobEvent::Dropped {
                name: "job:2".to_string(),
            });

            let said = noted(&mut session, |session| {
                assert!(!session.stop_job("job:9", None));
                assert!(!session.stop_job("job:1", Some("d1")));
                assert!(!session.stop_job("job:1", None));
                assert!(!session.stop_job("job:2", None));
            });
            assert_eq!(
                said,
                [
                    t!(jobs_no_such, name = "job:9").to_string(),
                    t!(jobs_no_such, name = "job:1 of delegate d1").to_string(),
                    t!(jobs_already_ended, name = "job:1").to_string(),
                    t!(jobs_already_ended, name = "job:2").to_string(),
                ]
            );
            assert!(!ended.is_requested());
            assert!(!dropped.is_requested());
        }

        /// Stepping through the outputs list reaches every command, since the keys that move in
        /// it do not ask what a row is.
        #[test]
        fn stepping_through_the_outputs_list_reaches_every_command() {
            let mut session = Session::new("none");
            ran(&mut session, "cargo build", true);
            ran(&mut session, "cargo test", true);

            session.watch_outputs();
            assert!(
                session.listing_delegates(),
                "two rows did not open the list"
            );
            while session
                .watched_output()
                .is_none_or(|output| output.command != "cargo build")
            {
                let before = session.list_highlight();
                session.watch_previous();
                assert_ne!(before, session.list_highlight(), "the list stopped moving");
            }
            session.open_watched();
            assert!(session.watched_output().is_some());
        }

        fn asked(session: &mut Session, question: &str, answer: &str, kept: bool) {
            session.asked_aside(Aside {
                question: question.to_string(),
                answer: Some(answer.to_string()),
                kept,
            });
        }

        /// The answer is drawn nowhere else at all: it is not in the conversation and not in the
        /// transcript, so a row in this list is the only place a person can read it back.
        #[test]
        fn an_aside_is_something_the_view_can_open() {
            let mut session = Session::new("none");
            assert!(!session.watch(), "the key opened on nothing");

            asked(&mut session, "why recursive?", "because of nesting", true);
            assert!(matches!(session.watched(), Some(Watched::Aside(_))));
            assert_eq!(
                session.watched_aside().map(|a| a.question.as_str()),
                Some("why recursive?")
            );
        }

        /// An answer nobody is shown is not an answer. The person typed a question, so the thing
        /// that answers it is what they are looking at when it arrives.
        #[test]
        fn answering_a_question_beside_the_work_opens_the_view_on_it() {
            let mut session = Session::new("none");
            session.scroll = 7;
            asked(&mut session, "why recursive?", "because of nesting", true);

            assert!(
                session.watching_a_delegate(),
                "the answer was left behind a key"
            );
            assert!(
                !session.listing_delegates(),
                "the person was shown a list rather than their answer"
            );
            assert_eq!(
                session.watched_aside().and_then(|a| a.answer.as_deref()),
                Some("because of nesting")
            );

            session.stop_watching();
            assert_eq!(session.scroll, 7, "coming out lost the turn's own view");
        }

        /// The turn's own view is the transcript's offset, and while the view is open that field
        /// holds an offset into a watched row's lines instead. Reading it as the transcript's
        /// brings the conversation back somewhere the person never left it, and the number it
        /// comes back on was measured against another row's lines.
        #[test]
        fn answering_a_question_while_the_view_is_open_keeps_the_turns_own_view() {
            let mut session = Session::new("none");
            spawn(&mut session, "reader", "find the parser");
            session.scroll = 7;
            assert!(session.watch(), "the view did not open on the delegate");
            session.scroll_up(5);
            assert_eq!(session.scroll, 5, "the row's own lines did not move");

            asked(&mut session, "why recursive?", "because of nesting", true);
            assert_eq!(
                session.watched_aside().and_then(|a| a.answer.as_deref()),
                Some("because of nesting"),
                "the view did not move onto the answer"
            );

            session.stop_watching();
            assert_eq!(
                session.scroll, 7,
                "the transcript came back on an offset into a watched row's lines"
            );
        }

        /// The answer lands out of a loop that answers keys, so a person waiting on it may have
        /// gone looking for the prompt that asked for it. A search left open below the view is
        /// what they are dropped into when they close the view, having asked for neither.
        #[test]
        fn answering_a_question_closes_a_history_search_opened_during_the_wait() {
            let mut session = Session::new("none");
            session.history =
                crate::history::History::from_entries(vec![bravebot_session::store::Entry {
                    prompt: "why is the parser recursive?".to_string(),
                    at: None,
                    project: None,
                }]);
            assert!(
                session.open_history_search(),
                "the search did not open on a stored prompt"
            );

            asked(&mut session, "why recursive?", "because of nesting", true);

            assert!(
                !session.searching_history(),
                "the search was left standing under the answer"
            );
        }

        /// Asides come first because they are the only rows that outlive the session that made
        /// them: a resumed list is asides alone, and the delegates the session goes on to spawn
        /// append after them rather than under somebody reading one.
        #[test]
        fn an_aside_keeps_its_place_when_a_delegate_is_spawned_after_it() {
            let mut session = Session::new("none");
            asked(&mut session, "why recursive?", "because of nesting", true);
            let before = session.list_highlight();

            spawn(&mut session, "reader", "find the parser");
            ran(&mut session, "cargo test", true);

            let rows = session.watchable();
            assert_eq!(rows.len(), 2);
            assert!(matches!(rows[0], Watched::Aside(_)));
            assert!(matches!(rows[1], Watched::Delegate(_)));
            assert_eq!(
                session.list_highlight(),
                before,
                "the row moved under somebody reading it"
            );
        }

        /// Neither half of an aside is in the conversation, so neither half may be drawn among
        /// the turn's own lines: a person reading it there would take it for an exchange the
        /// planner had, and the planner has read none of it.
        #[test]
        fn neither_half_of_an_aside_reaches_the_transcript() {
            let mut session = Session::new("none");
            session.transcript.push(Entry::user("add the feature"));
            asked(&mut session, "why recursive?", "because of nesting", true);

            let drawn: Vec<&str> = session
                .transcript
                .iter()
                .map(|entry| entry.text.as_str())
                .collect();
            assert!(
                !drawn.iter().any(|text| text.contains("recursive")),
                "the question was drawn as part of the conversation: {drawn:?}"
            );
            assert!(
                !drawn.iter().any(|text| text.contains("nesting")),
                "the answer was drawn as part of the conversation: {drawn:?}"
            );
        }

        /// A row for an aside opens its own screen rather than the delegate that happens to sit
        /// at the same position, which is what indexing the delegates with a place in the list
        /// would draw.
        #[test]
        fn opening_an_aside_does_not_draw_a_delegates_lines() {
            let mut session = Session::new("none");
            asked(&mut session, "why recursive?", "because of nesting", true);
            spawn(&mut session, "reader", "find the parser");
            session.start_activity(Activity::running("Read", "parser.rs"));

            session.watch();
            session.watch_previous();
            while session.list_highlight() > 1 {
                session.watch_previous();
            }
            session.open_watched();

            assert!(session.watched_aside().is_some(), "the aside did not open");
            assert!(
                !session
                    .viewed()
                    .iter()
                    .any(|entry| entry.text.contains("parser.rs")),
                "a delegate's lines were drawn under an aside's row"
            );
        }

        /// A question about a particular exchange, asked over a copy of it. The exchange is gone,
        /// so an answer left openable would be an answer to a conversation nobody can read.
        #[test]
        fn clearing_forgets_the_asides() {
            let mut session = Session::new("none");
            asked(&mut session, "why recursive?", "because of nesting", true);

            session.clear();
            assert!(
                session.asides().is_empty(),
                "an aside outlived its exchange"
            );
            assert!(session.watching().is_none(), "the view outlived its aside");
        }

        /// A question still out beside a turn that has ended is about the exchange `/clear` empties,
        /// and its answer would arrive as a row of the conversation that replaced it. Rejects
        /// leaving it to land, and leaving the request running with nobody to read it.
        #[test]
        fn clearing_stops_and_drops_a_question_still_out() {
            let mut session = Session::new("none");
            let cancel = bravebot_core::cancel::Cancel::new();
            let (_sender, from_worker) = std::sync::mpsc::channel();
            session.begin_aside_beside_a_turn(AsideFlight {
                asked: "why recursive?".to_string(),
                cancel: cancel.clone(),
                from_worker,
                worker: std::thread::spawn(|| Err("stopped".to_string())),
            });
            assert!(session.aside_in_flight());

            session.clear();

            assert!(
                !session.aside_in_flight(),
                "a question outlived its exchange"
            );
            assert!(cancel.is_cancelled(), "its request was left running");
        }

        /// The one thing this view holds that outlives the session that produced it, and the
        /// whole reason the record keeps it: a person comes back to a session and their question
        /// is still answered.
        #[test]
        fn a_resumed_session_brings_its_asides_back() {
            let mut session = Session::new("none");
            session.restore_asides(vec![Aside {
                question: "why recursive?".to_string(),
                answer: Some("because of nesting".to_string()),
                kept: true,
            }]);

            assert!(session.watch(), "a resumed aside was not something to open");
            assert_eq!(
                session.watched_aside().and_then(|a| a.answer.as_deref()),
                Some("because of nesting")
            );
        }

        /// SESSION-20. A resume puts the asides into the view and neither half into the transcript
        /// the person reads the exchange in, by either path that fills it: the one that has the
        /// turns' own history and the one for a record that has none. Rejects a resume that draws
        /// the question or the answer among the exchange's lines, which shows the person a turn the
        /// session never had and reads as something the planner was told.
        #[test]
        fn a_resume_puts_the_asides_in_the_view_and_neither_half_in_the_transcript() {
            use bravebot_aichat::protocol::Message;

            let mut conversation = bravebot_agent::Conversation::new();
            conversation.push(Message::user("fix the parser"));
            conversation.push(Message::assistant("fixed it"));

            for history in [None, Some(Vec::new())] {
                let mut session = Session::new("none");
                session.replay(
                    &conversation,
                    "a title",
                    &bravebot_session::sessions::Recalled {
                        history,
                        turns: Some(1),
                        trails: Default::default(),
                        todos: Default::default(),
                        asides: vec![Aside {
                            question: "why recursive?".to_string(),
                            answer: Some("because of nesting".to_string()),
                            kept: true,
                        }],
                        started: None,
                    },
                );

                assert_eq!(session.asides().len(), 1, "the aside was not brought back");
                let drawn: Vec<&str> = session
                    .transcript
                    .iter()
                    .map(|entry| entry.text.as_str())
                    .collect();
                assert!(
                    drawn.iter().any(|text| text.contains("fixed it")),
                    "the exchange the session had was not drawn: {drawn:?}"
                );
                assert!(
                    !drawn.iter().any(|text| text.contains("recursive")),
                    "the question was drawn among the exchange's lines: {drawn:?}"
                );
                assert!(
                    !drawn.iter().any(|text| text.contains("nesting")),
                    "the answer was drawn among the exchange's lines: {drawn:?}"
                );
            }
        }

        /// The point of delegating is that the reading lands somewhere else, and the interface
        /// has the same problem the planner does: a turn that asked a delegate to run the build
        /// should not have the build log in the middle of it.
        #[test]
        fn a_delegates_work_goes_under_its_own_block_and_not_into_the_turns_lines() {
            let mut session = Session::new("none");
            session.start_activity(Activity::running("Delegate", ""));
            spawn(&mut session, "reader", "find the parser");
            session.start_activity(Activity::running("Read", "src/parse.rs"));

            let drawn: Vec<&str> = session
                .transcript
                .iter()
                .map(|entry| entry.text.as_str())
                .collect();
            assert!(
                !drawn.iter().any(|text| text.contains("parse.rs")),
                "a delegate's own call was drawn as the turn's: {drawn:?}"
            );
            assert_eq!(
                session.delegates()[0].lines.len(),
                1,
                "the delegate's call was not kept under it"
            );
        }

        /// Two delegates work at once and their reports interleave, so the only thing saying
        /// whose a line is is what the driver said. Two of the same kind produce lines that read
        /// identically.
        #[test]
        fn each_delegates_work_lands_under_the_delegate_that_did_it() {
            let mut session = Session::new("none");
            let first = spawn(&mut session, "reader", "read a.txt");
            let second = spawn(&mut session, "reader", "read b.txt");

            // Interleaved the way they arrive: the second one's call, then the first one's.
            session.reporting_for(Some(second));
            session.start_activity(Activity::running("Read", "b.txt"));
            session.reporting_for(Some(first));
            session.start_activity(Activity::running("Read", "a.txt"));

            let held = session.delegates();
            assert_eq!(held[0].lines[0].activity.as_ref().unwrap().target, "a.txt");
            assert_eq!(held[1].lines[0].activity.as_ref().unwrap().target, "b.txt");
        }

        /// A block that stopped without saying how leaves somebody looking at a last tool call,
        /// unable to tell an answer from a failure.
        #[test]
        fn what_a_delegate_ended_with_closes_its_block() {
            let mut session = Session::new("none");
            let id = spawn(&mut session, "reader", "find the parser");
            session.start_activity(Activity::running("Read", "src/parse.rs"));
            session.delegate_finished(
                id,
                "a reader delegate answered after 2 rounds".to_string(),
                false,
                None,
            );

            let held = session.delegates();
            assert!(!held[0].is_running());
            assert_eq!(
                held[0].note.as_deref(),
                Some("a reader delegate answered after 2 rounds")
            );
        }

        fn spawn_numbered(session: &mut Session, number: u32, task: &str) -> DelegateId {
            let id = DelegateId::nth(number);
            session.delegate_started(bravebot_agent::report::Delegation {
                stop: Default::default(),
                id,
                kind: "reader".to_string(),
                task: task.to_string(),
            });
            id
        }

        /// Several delegates run at once and end in any order, so a finish marks the delegate it
        /// names. A finish paired with the first one still working marks the wrong block.
        #[test]
        fn a_finish_marks_the_delegate_it_names_when_another_started_first_is_still_working() {
            let mut session = Session::new("none");
            let first = spawn_numbered(&mut session, 1, "first");
            let second = spawn_numbered(&mut session, 2, "second");
            session.delegate_finished(second, "second answered".to_string(), true, None);

            let held = session.delegates();
            assert!(
                held[0].is_running(),
                "the delegate that was not named ended"
            );
            assert!(held[1].failed());
            assert_eq!(held[1].note.as_deref(), Some("second answered"));
            session.delegate_finished(first, "first answered".to_string(), false, None);
            let held = session.delegates();
            assert!(!held[0].is_running() && !held[0].failed());
        }

        /// Numbers count from one in every turn, so a finish names the delegate that is still
        /// working. One matched to the first delegate with the number rewrites an earlier turn's.
        #[test]
        fn a_number_used_again_finishes_the_delegate_still_working_and_leaves_the_earlier_one() {
            let mut session = Session::new("none");
            let earlier = spawn_numbered(&mut session, 1, "earlier turn");
            session.delegate_finished(earlier, "earlier answered".to_string(), false, None);
            let later = spawn_numbered(&mut session, 1, "later turn");
            session.delegate_finished(later, "later failed".to_string(), true, None);

            let held = session.delegates();
            assert_eq!(held[0].note.as_deref(), Some("earlier answered"));
            assert!(!held[0].failed(), "the earlier delegate was rewritten");
            assert_eq!(held[1].note.as_deref(), Some("later failed"));
            assert!(held[1].failed());
        }

        /// A delegate does not outlive its turn (DELEGATE-17), so one the driver never reported
        /// finished did not finish, and one that did is left as it ended.
        #[test]
        fn a_turn_ending_marks_a_delegate_still_working_as_failed() {
            let mut session = Session::new("none");
            session.set_input("do the thing".to_string());
            session.submit();
            let ended = spawn_numbered(&mut session, 1, "ended");
            spawn_numbered(&mut session, 2, "never reported");
            session.delegate_finished(ended, "answered".to_string(), false, None);
            session.complete("done", Vec::new(), 10);

            let held = session.delegates();
            assert!(!held[0].is_running() && !held[0].failed());
            assert!(!held[1].is_running(), "a delegate outlived its turn");
            assert!(held[1].failed());
        }

        /// The turn's own lines come back once the driver says the delegate is done, or every
        /// later line would land under a delegate that stopped working some time ago.
        #[test]
        fn the_turns_own_lines_come_back_once_a_delegate_has_finished() {
            let mut session = Session::new("none");
            let id = spawn(&mut session, "reader", "find the parser");
            session.reporting_for(None);
            session.delegate_finished(id, "answered".to_string(), false, None);
            session.start_activity(Activity::running("Read", "afterwards.rs"));

            assert!(
                session.delegates()[0].lines.is_empty(),
                "a line reported after the delegate finished landed under it"
            );
            assert!(
                session.transcript.iter().any(|entry| entry
                    .activity
                    .as_ref()
                    .is_some_and(|a| a.target == "afterwards.rs")),
                "the turn's own line did not come back"
            );
        }

        /// There is one model writing at a time. Drawn in the turn's own view, a delegate's
        /// half-written sentence reads as the planner writing something it never wrote.
        #[test]
        fn a_reply_a_delegate_is_writing_is_not_drawn_over_the_turn() {
            let mut session = Session::new("none");
            session.streaming("the turn is thinking");
            spawn(&mut session, "reader", "find the parser");
            session.streaming(" and now the delegate is");

            assert_eq!(session.streaming, "the turn is thinking");
        }

        /// A delegate says a great deal on its way to an answer and none of it is the turn's.
        /// Pushed into the transcript, it reads as the planner announcing something it never said.
        #[test]
        fn what_a_delegate_says_between_its_tool_calls_is_not_in_the_transcript() {
            let mut session = Session::new("none");
            spawn(&mut session, "reader", "find the parser");
            session.narrate("DELEGATE-SAID-THIS");

            assert!(
                !session
                    .transcript
                    .iter()
                    .any(|entry| entry.text.contains("DELEGATE-SAID-THIS")),
                "a delegate's words between tool calls landed in the turn's transcript"
            );

            session.reporting_for(None);
            session.narrate("THE-TURN-SAID-THIS");
            assert!(
                session
                    .transcript
                    .iter()
                    .any(|entry| entry.text.contains("THE-TURN-SAID-THIS")),
                "the turn's own words were dropped along with the delegate's"
            );
        }

        /// The block where a delegate started is a glance at it rather than the whole of it. It
        /// draws the newest few and says how much has happened, so three rows under a delegate
        /// that has made thirty calls do not read as a delegate doing very little.
        #[test]
        fn a_delegates_block_draws_the_last_of_its_work_and_counts_the_rest() {
            let mut session = Session::new("none");
            spawn(&mut session, "checker", "run everything");
            for round in 0..8 {
                session.start_activity(Activity::running("Run", format!("step {round}")));
            }

            let held = session.delegates();
            assert_eq!(held[0].calls, 8, "the block forgot how much it had done");
            assert_eq!(
                held[0].latest().len(),
                DELEGATE_SHOWN,
                "the block drew more than it says it draws"
            );
            assert_eq!(
                held[0]
                    .latest()
                    .last()
                    .unwrap()
                    .activity
                    .as_ref()
                    .unwrap()
                    .target,
                "step 7",
                "the block drew the oldest lines rather than the newest"
            );
        }

        /// Content released for the person to read is held among the delegate's lines and is not
        /// a call. A block drawing the last three lines therefore drew one call row for a
        /// delegate that had made three calls, and read as a delegate doing nearly nothing.
        #[test]
        fn a_preview_does_not_take_a_calls_place_in_the_block() {
            let mut session = Session::new("none");
            spawn(&mut session, "worker", "summarise the notes");
            for round in 0..4 {
                let call = Activity::running("Isolated processor", format!("notes{round}.md"));
                session.start_activity(call.clone());
                session.finish_activity(call.done("wrote 1 line"));
                // What the processor said about the file, and then the file it wrote: two
                // released previews for the one call, as a spawn_processor result reports.
                session.show(quarantined("what the isolated processor said"));
                session.show(quarantined(&format!("notes{round}.md")));
            }

            let held = session.delegates();
            assert_eq!(held[0].calls, 4, "the delegate forgot the calls it made");
            let latest = held[0].latest();
            assert_eq!(
                latest.len(),
                DELEGATE_SHOWN,
                "a preview took the row one of the delegate's calls is drawn on"
            );
            assert!(
                latest.iter().all(|entry| entry.activity.is_some()),
                "the block was given a row that is not a call to draw"
            );
            assert_eq!(
                latest.last().unwrap().activity.as_ref().unwrap().target,
                "notes3.md",
                "the block drew the oldest of its calls rather than the newest"
            );
        }

        /// VIEW-24: a delegate's glimpse goes under the delegate's own call. The turn's last call
        /// is a different file, and delegates report while the turn is still working.
        #[test]
        fn a_delegates_glimpse_goes_under_the_delegates_call() {
            let mut session = Session::new("none");
            session.start_activity(Activity::running("Read", "turn.rs"));
            session.finish_activity(Activity::running("Read", "turn.rs").done("1 line"));
            spawn(&mut session, "reader", "read the notes");
            let call = Activity::running("Read", "notes.md");
            session.start_activity(call.clone());
            session.finish_activity(call.done("1 line"));
            let glimpse = Returned {
                lines: vec!["a note".to_string()],
                total: 1,
                from_the_end: false,
                whole: vec!["a note".to_string()],
            };
            session.returned(glimpse.clone());

            assert!(
                session.transcript.iter().all(|e| e.returned.is_none()),
                "a delegate's glimpse went under the turn's call"
            );
            assert_eq!(
                session.delegates()[0].lines.last().unwrap().returned,
                Some(glimpse)
            );
        }

        /// Quarantined content as the driver reports it, for the tests about where a preview of
        /// it lands.
        fn quarantined(origin: &str) -> Shown {
            Shown {
                as_the_planner_had_it: None,
                origin: origin.to_string(),
                reach: bravebot_agent::report::Reach::NoModel,
                label: "(U,priv)".to_string(),
                preview: vec!["a line nobody vouched for".to_string()],
                lines: 1,
            }
        }

        /// What the block draws is a window on what is kept. Keeping only the three drawn is what
        /// left the mode that opens over a delegate with three rows to show for an hour's work.
        #[test]
        fn a_delegate_keeps_the_work_its_block_has_no_room_for() {
            let mut session = Session::new("none");
            spawn(&mut session, "checker", "run everything");
            for round in 0..8 {
                session.start_activity(Activity::running("Run", format!("step {round}")));
            }

            assert_eq!(
                session.delegates()[0].lines.len(),
                8,
                "a delegate threw away the work its block had no room for"
            );
        }

        /// A delegate can run for as long as a turn does, and this is held in memory for a person
        /// who may never look at it.
        #[test]
        fn a_delegate_stops_keeping_its_oldest_work() {
            let mut session = Session::new("none");
            spawn(&mut session, "worker", "the long one");
            for round in 0..(DELEGATE_KEPT + 50) {
                session.start_activity(Activity::running("Run", format!("step {round}")));
            }

            let held = session.delegates();
            assert_eq!(
                held[0].calls,
                DELEGATE_KEPT + 50,
                "the count was capped too"
            );
            assert_eq!(held[0].lines.len(), DELEGATE_KEPT, "nothing was dropped");
            assert_eq!(
                held[0].lines[0].activity.as_ref().unwrap().target,
                "step 50",
                "the newest were dropped rather than the oldest"
            );
        }

        /// The bound is on what is held in memory, so it has to hold whatever a line arrived as. A
        /// delegate whose results release more than one preview each grows past it a preview at a
        /// time, and starts dropping its oldest work at half the calls the clause names.
        #[test]
        fn a_preview_is_held_to_the_same_bound_as_a_call() {
            let mut session = Session::new("none");
            spawn(&mut session, "worker", "the long one");
            let rounds = DELEGATE_KEPT + 50;
            for round in 0..rounds {
                let call = Activity::running("Isolated processor", format!("notes{round}.md"));
                session.start_activity(call.clone());
                session.finish_activity(call.done("wrote 1 line"));
                // Two released previews for the one call, as a spawn_processor result reports:
                // the first attaches to the call's line, the second arrives as a line of its own.
                session.show(quarantined("what the isolated processor said"));
                session.show(quarantined(&format!("notes{round}.md")));
            }

            let held = session.delegates();
            assert_eq!(held[0].calls, rounds, "a preview was counted as a call");
            assert_eq!(
                held[0].lines.len(),
                DELEGATE_KEPT,
                "the previews carried the delegate past the bound"
            );
            assert!(
                held[0]
                    .lines
                    .last()
                    .and_then(|entry| entry.shown.as_ref())
                    .is_some_and(|shown| shown.origin == format!("notes{}.md", rounds - 1)),
                "the newest were dropped rather than the oldest"
            );
        }

        /// A delegate belongs to the conversation that started it. Nothing crossed back from one
        /// but the report, and the report went into a turn the new conversation does not have.
        #[test]
        fn clearing_forgets_the_delegates() {
            let mut session = Session::new("none");
            spawn(&mut session, "reader", "find the parser");
            ran(&mut session, "cargo test", false);
            session.clear();

            assert!(session.delegates().is_empty());
            assert!(
                session.watchable().is_empty(),
                "a command from the forgotten conversation is still openable"
            );
        }

        /// A delegate's call finishing while the turn's command still runs says nothing about the
        /// turn's command. Taking the token there would leave a build running with no key to move
        /// it, for no reason the person could see.
        #[test]
        fn a_delegates_call_ending_leaves_the_turns_command_movable() {
            let mut session = session();
            session.type_char('a');
            session.submit();
            session.start_activity(Activity::running("Run", "make check"));
            let handoff = bravebot_core::cancel::Handoff::new();
            session.movable(handoff.clone());

            spawn(&mut session, "explore", "look around");
            session.start_activity(Activity::running("Read", "src/main.rs"));
            session.finish_activity(Activity::running("Read", "src/main.rs").done("1 line"));
            session.reporting_for(None);

            assert!(
                session.can_move_to_background(),
                "a delegate's call took the turn's command's token"
            );
            session.move_to_background();
            assert!(
                handoff.is_requested(),
                "the press did not reach the turn's command"
            );
        }

        /// The screen shows the turn's command running, never a delegate's, so a token reported
        /// for a delegate is one no press here means.
        #[test]
        fn a_delegate_offers_nothing_to_move() {
            let mut session = session();
            session.type_char('a');
            session.submit();
            spawn(&mut session, "checker", "run the build");
            let handoff = bravebot_core::cancel::Handoff::new();
            session.movable(handoff.clone());
            session.reporting_for(None);

            assert!(!session.can_move_to_background());
            session.move_to_background();
            assert!(
                !handoff.is_requested(),
                "a press moved a delegate's command"
            );
        }
    }

    /// One press moves the command and the offer goes with it, so the hint is gone and a second
    /// press has nothing to ask.
    #[test]
    fn a_press_moves_the_turns_command_once() {
        let mut session = session();
        session.type_char('a');
        session.submit();
        let handoff = bravebot_core::cancel::Handoff::new();
        session.movable(handoff.clone());
        assert!(session.can_move_to_background());

        session.move_to_background();
        assert!(handoff.is_requested(), "the press did not ask for the move");
        assert!(
            !session.can_move_to_background(),
            "the hint still offers a move already asked for"
        );
    }

    /// A press a moment after a command ended is about that command. Reaching the next one, which
    /// the person has not seen start, would move a line nobody chose to move.
    #[test]
    fn a_press_after_a_command_ends_does_not_reach_the_next_one() {
        let mut session = session();
        session.type_char('a');
        session.submit();
        session.start_activity(Activity::running("Run", "make check"));
        let first = bravebot_core::cancel::Handoff::new();
        session.movable(first.clone());
        session.finish_activity(Activity::running("Run", "make check").done("passed"));

        assert!(!session.can_move_to_background());
        session.move_to_background();

        session.start_activity(Activity::running("Run", "make test"));
        let second = bravebot_core::cancel::Handoff::new();
        session.movable(second.clone());
        assert!(
            !first.is_requested(),
            "a press moved a command that had ended"
        );
        assert!(
            !second.is_requested(),
            "a press made before the command started moved it"
        );
    }

    /// A turn that ends takes its offer with it, so the next turn's first moment is not one where
    /// the key answers for a command from the last.
    #[test]
    fn a_turn_ending_takes_the_offer_with_it() {
        let mut session = session();
        session.type_char('a');
        session.submit();
        session.movable(bravebot_core::cancel::Handoff::new());
        session.fail("went wrong", went_wrong());

        assert!(!session.can_move_to_background());
    }

    /// A stopped turn ends without the finish that would take the offer down, and an offer left
    /// standing is a hint on an idle screen for a press that moves nothing.
    #[test]
    fn a_stopped_turn_takes_the_offer_with_it() {
        let mut session = session();
        session.type_char('a');
        session.submit();
        session.movable(bravebot_core::cancel::Handoff::new());
        session.restore("a");

        assert!(
            !session.can_move_to_background(),
            "a stopped turn left its command movable"
        );
    }

    /// A turn running a movable command, with its token handed over.
    fn running_a_movable_command() -> (Session, bravebot_core::cancel::Handoff) {
        let mut session = session();
        session.type_char('a');
        session.submit().expect("submitted");
        let handoff = bravebot_core::cancel::Handoff::new();
        session.movable(handoff.clone());
        (session, handoff)
    }

    /// A prompt waiting behind a long command reaches the turn without the person stopping the
    /// turn or knowing the key that moves the command.
    #[test]
    fn a_waiting_prompt_moves_a_command_that_has_run_long_enough() {
        let (mut session, handoff) = running_a_movable_command();
        queue_lines(&mut session, &["and update the docs"]);

        assert!(session.give_way_to_the_queue(Instant::now() + GIVE_WAY_AFTER));
        assert!(
            handoff.is_requested(),
            "the waiting prompt did not move the command"
        );
        assert!(
            !session.can_move_to_background(),
            "the hint still offers a move already asked for"
        );
        assert!(
            !session.give_way_to_the_queue(Instant::now() + GIVE_WAY_AFTER),
            "the command was moved twice"
        );
    }

    /// A command a few seconds in is likely about to finish, and moving it would hand the turn a
    /// job to ask about in place of output that was on its way.
    #[test]
    fn a_waiting_prompt_leaves_a_command_that_only_just_started() {
        let (mut session, handoff) = running_a_movable_command();
        queue_lines(&mut session, &["and update the docs"]);

        let soon = Instant::now() + GIVE_WAY_AFTER - Duration::from_secs(1);
        assert!(!session.give_way_to_the_queue(soon));
        assert!(!handoff.is_requested(), "a command that just started moved");
        assert!(session.can_move_to_background());
    }

    /// A command or a command line waits for the turn to end whatever the command does, so moving
    /// the command for one gets it there no sooner and costs the turn the command's output.
    #[test]
    fn only_a_waiting_prompt_moves_the_command() {
        let (mut session, handoff) = running_a_movable_command();
        let later = Instant::now() + GIVE_WAY_AFTER;
        assert!(
            !session.give_way_to_the_queue(later),
            "moved with nothing waiting"
        );

        queue_lines(&mut session, &["/clear"]);
        session.shell = true;
        session.input = "ls".to_string();
        assert!(session.queue_shell());

        assert!(!session.give_way_to_the_queue(later));
        assert!(
            !handoff.is_requested(),
            "a command or a command line waiting moved the command"
        );
    }

    /// A turn being stopped takes nothing more. What is waiting becomes a turn of its own once the
    /// stop lands, and moving the command would get it there no sooner.
    #[test]
    fn a_turn_being_stopped_moves_nothing() {
        let (mut session, handoff) = running_a_movable_command();
        queue_lines(&mut session, &["and update the docs"]);
        session.stop_asked();

        assert!(!session.give_way_to_the_queue(Instant::now() + GIVE_WAY_AFTER));
        assert!(
            !handoff.is_requested(),
            "a turn being stopped moved its command"
        );
    }

    /// A save outside a turn rewrites the whole record from the session, so a resumed session that
    /// has not been answered yet must still hold the model the record names.
    #[test]
    fn a_resumed_session_keeps_the_recorded_model_until_a_turn_replaces_it() {
        let mut session = Session::new("none");
        assert_eq!(session.served_model(), None);
        let record: bravebot_session::sessions::Record =
            serde_json::from_value(serde_json::json!({
                "id": "1-2",
                "directory": "/tmp/x",
                "title": "a session",
                "started": 1,
                "updated": 1,
                "turns": 1,
                "tokens": 10,
                "model": "qwen-14b",
                "conversation": {
                    "messages": [],
                    "context": "trusted",
                    "references": 0,
                    "archive": [],
                    "measured": 0,
                },
            }))
            .expect("a record parses");
        session.restore_accounts(&record);
        assert_eq!(session.served_model(), Some("qwen-14b"));
        assert_eq!(
            session.substituted_model(),
            None,
            "a recorded model was reported as a substitution before anything was asked"
        );
        session.served("claude-opus", "claude-opus", false, true);
        assert_eq!(session.served_model(), Some("claude-opus"));
    }

    /// The endpoint substitutes rather than refusing, so a session that asked for one model and was
    /// answered by another has to be told: nothing else in the reply says so.
    #[test]
    fn a_model_answered_by_a_different_one_is_reported_as_substituted() {
        let mut session = Session::new("none");
        session.choose_model("claude-opus".to_string(), &a_config());
        session.served("claude-opus", "qwen-14b", false, true);
        assert_eq!(session.substituted_model(), Some("claude-opus"));
    }

    /// A request may name a handle standing for a model rather than a model, and then the reply names
    /// something different every single time. Reported, that is a warning on every turn about nothing
    /// being wrong, which is how a real substitution stops being noticeable.
    #[test]
    fn a_request_whose_name_was_never_comparable_reports_no_substitution() {
        let mut session = Session::new("none");
        session.choose_model(
            "arn:aws:bedrock:us-west-2:1:application-inference-profile/x".to_string(),
            &a_config(),
        );
        session.served(
            "arn:aws:bedrock:us-west-2:1:application-inference-profile/x",
            "claude-sonnet-5",
            false,
            false,
        );
        assert_eq!(session.substituted_model(), None);
    }

    /// The automatic entry asks the server to choose per request, so a concrete name coming back is
    /// that entry working. Called a substitution, it puts a warning about nothing on every session
    /// that picked it from the picker, and says the opposite of what the panel says about the same
    /// turn.
    #[test]
    fn picking_automatic_and_being_answered_by_a_model_is_not_a_substitution() {
        let mut session = Session::new("none");
        session.choose_model(bravebot_config::DEFAULT_MODEL.to_string(), &a_config());
        session.served(
            bravebot_config::DEFAULT_MODEL,
            "claude-3-haiku",
            false,
            true,
        );
        assert_eq!(session.substituted_model(), None);
    }

    /// The ordinary path: asked for and answered by the same model, so there is nothing to say.
    #[test]
    fn a_model_answered_by_itself_is_not_a_substitution() {
        let mut session = Session::new("none");
        session.choose_model("claude-opus".to_string(), &a_config());
        session.served("claude-opus", "claude-opus", false, true);
        assert_eq!(session.substituted_model(), None);
    }

    /// A needle is a run of characters, and finding it is finding those characters. Anything
    /// cleverer is a pattern language, and a pattern language here would be an interpreter
    /// reached by a line typed over text somebody else may have written.
    #[test]
    fn a_search_matches_a_substring_literally() {
        assert_eq!(matched("hello world", "lo wo"), vec![(3, 8)]);
        assert_eq!(matched("aaaa", "aa"), vec![(0, 2), (2, 4)]);
        assert_eq!(matched("hello", "goodbye"), Vec::new());
        assert_eq!(matched("hello", ""), Vec::new());
    }

    /// The rule every search box already uses, so nobody has to be told it: type in lower case
    /// and you are not asking about case, type a capital and you are.
    #[test]
    fn a_needle_in_lower_case_matches_either_case() {
        assert_eq!(matched("Hello There", "hello"), vec![(0, 5)]);
        assert_eq!(matched("SHOUTING", "shouting"), vec![(0, 8)]);
    }

    #[test]
    fn a_needle_holding_a_capital_matches_exactly() {
        assert_eq!(matched("hello", "Hello"), Vec::new());
        assert_eq!(matched("Hello hello", "Hello"), vec![(0, 5)]);
    }

    /// The characters somebody typed, and not what a regular expression would have made of them.
    /// A dot is a dot and a star is a star, which is also what makes the scan unable to backtrack.
    #[test]
    fn a_pattern_is_matched_as_the_characters_it_is_spelled_with() {
        assert_eq!(matched("abc", "a.c"), Vec::new());
        assert_eq!(matched("a.c", "a.c"), vec![(0, 3)]);
        assert_eq!(matched("anything at all", ".*"), Vec::new());
        assert_eq!(matched("one [two] three", "[two]"), vec![(4, 9)]);
    }

    /// Walking the matches has to reach every one of them, and reach them again: somebody who
    /// passes the one they wanted presses the key once more rather than starting the search over.
    #[test]
    fn n_and_shift_n_walk_the_matches_and_wrap() {
        let mut session = Session::new("kernel-enforced");
        session.open_scroller();
        session.note_layout(Laid {
            width: 80,
            height: 10,
            rows: 100,
            ..Laid::default()
        });
        let rows = [20u16, 50, 80];

        session.scroller_to_first_row();
        session.to_a_match(&rows, true);
        assert_eq!(session.top_row(), 20);
        session.to_a_match(&rows, true);
        assert_eq!(session.top_row(), 50);
        session.to_a_match(&rows, true);
        assert_eq!(session.top_row(), 80);
        session.to_a_match(&rows, true);
        assert_eq!(session.top_row(), 20, "the walk did not wrap round");

        session.to_a_match(&rows, false);
        assert_eq!(session.top_row(), 80, "walking back did not wrap round");
        session.to_a_match(&rows, false);
        assert_eq!(session.top_row(), 50);
    }

    /// The footer counts matches, so the walk has to have that many places to stop. A row holding
    /// two of them is two presses: the second leaves the view where it is and moves which match
    /// the footer says the view is on. A walk that stepped by row would leave the second match
    /// unreachable and the count a number nothing answers.
    #[test]
    fn two_matches_on_one_row_are_two_steps_of_the_walk() {
        let mut session = Session::new("kernel-enforced");
        session.open_scroller();
        session.note_layout(Laid {
            width: 80,
            height: 10,
            rows: 100,
            ..Laid::default()
        });
        // Two matches drawn on row 20, one on row 50.
        let rows = [20u16, 20, 50];
        let walked = |session: &Session| {
            (
                session.top_row(),
                session.scroller().expect("the scroller is open").at,
            )
        };

        session.scroller_to_first_row();
        session.to_a_match(&rows, true);
        assert_eq!(walked(&session), (20, 0));
        session.to_a_match(&rows, true);
        assert_eq!(
            walked(&session),
            (20, 1),
            "the second match on the row was stepped over"
        );
        session.to_a_match(&rows, true);
        assert_eq!(walked(&session), (50, 2));
        session.to_a_match(&rows, true);
        assert_eq!(walked(&session), (20, 0), "the walk did not wrap round");

        session.to_a_match(&rows, false);
        assert_eq!(walked(&session), (50, 2), "walking back did not wrap round");
        session.to_a_match(&rows, false);
        assert_eq!(walked(&session), (20, 1));
        session.to_a_match(&rows, false);
        assert_eq!(walked(&session), (20, 0));
    }

    /// A search run while a match is already at the top of the view has found that one, and
    /// stepping over it would mean the first press of the key skipped the answer.
    #[test]
    fn a_search_lands_on_the_match_it_is_already_looking_at() {
        let mut session = Session::new("kernel-enforced");
        session.open_scroller();
        session.note_layout(Laid {
            width: 80,
            height: 10,
            rows: 100,
            ..Laid::default()
        });

        session.land_on_a_match(&[90]);
        assert_eq!(session.top_row(), 90);
        session.land_on_a_match(&[90]);
        assert_eq!(session.top_row(), 90);
    }

    /// Opening the scroller takes the box off the screen and gives the transcript its rows, and
    /// closing it hands them back. Neither is a reason for what somebody is reading to move: the
    /// rows gained appear where the box was, which is beneath what is already on the screen, and
    /// the rows given back are covered by the box coming home.
    #[test]
    fn the_row_at_the_top_of_the_view_survives_the_screen_changing_shape() {
        let mut session = Session::new("kernel-enforced");
        session.note_layout(Laid {
            width: 80,
            height: 18,
            rows: 100,
            ..Laid::default()
        });
        session.scroll_up(20);
        let looking_at = session.top_row();

        session.open_scroller();
        session.note_layout(Laid {
            width: 80,
            height: 23,
            rows: 100,
            ..Laid::default()
        });
        assert_eq!(
            session.top_row(),
            looking_at,
            "the box coming off the screen took the view with it"
        );

        session.close_scroller();
        session.note_layout(Laid {
            width: 80,
            height: 18,
            rows: 100,
            ..Laid::default()
        });
        assert_eq!(
            session.top_row(),
            looking_at,
            "the box coming back took the view with it"
        );
    }

    /// Holding the view is the whole of what the scroller is for. The offset is counted from the
    /// end and the end keeps moving, so rows arriving underneath would otherwise slide the view
    /// down the transcript while somebody was reading it.
    #[test]
    fn what_arrives_while_the_scroller_is_open_does_not_move_the_view() {
        let mut session = Session::new("kernel-enforced");
        session.note_layout(Laid {
            width: 80,
            height: 10,
            rows: 100,
            ..Laid::default()
        });
        session.open_scroller();
        session.scroller_back(40);
        let looking_at = session.top_row();

        session.note_layout(Laid {
            width: 80,
            height: 10,
            rows: 130,
            ..Laid::default()
        });

        assert_eq!(
            session.top_row(),
            looking_at,
            "thirty rows arrived and took the view with them"
        );
    }

    /// The wheel moves the view without opening anything, so a view scrolled back at rest is held
    /// by the offset alone. What the reply adds goes below it: the offset is counted from an end
    /// that every chunk moves, so a chunk that leaves the offset alone still has to leave the row
    /// at the top of the view alone.
    #[test]
    fn a_chunk_of_the_reply_leaves_a_view_scrolled_back_at_rest_where_it_was() {
        let mut session = Session::new("kernel-enforced");
        session.note_layout(Laid {
            width: 80,
            height: 10,
            rows: 100,
            ..Laid::default()
        });
        session.scroll_up(40);
        let looking_at = session.top_row();
        assert_eq!(looking_at, 50, "the view is not scrolled back off the tail");

        session.streaming("a line of the reply\n");
        session.note_layout(Laid {
            width: 80,
            height: 10,
            rows: 130,
            ..Laid::default()
        });

        assert_eq!(
            session.top_row(),
            looking_at,
            "a chunk of the reply took the view back to the tail"
        );
    }

    /// At rest and at the tail the transcript follows what is being written, which is what
    /// somebody watching a reply arrive is watching it for. Holding a view is for one that was
    /// scrolled back, and there is nothing to hold here.
    #[test]
    fn what_arrives_at_rest_still_reaches_the_bottom_of_the_screen() {
        let mut session = Session::new("kernel-enforced");
        session.note_layout(Laid {
            width: 80,
            height: 10,
            rows: 100,
            ..Laid::default()
        });
        session.note_layout(Laid {
            width: 80,
            height: 10,
            rows: 130,
            ..Laid::default()
        });

        assert_eq!(session.scroll, 0, "the view was held back from the tail");
    }

    /// The end of the transcript is wherever it is now, not where it was when the scroller
    /// opened: what arrived underneath is the thing somebody pressing this key wants to see.
    #[test]
    fn the_last_row_reached_from_the_scroller_includes_what_arrived() {
        let mut session = Session::new("kernel-enforced");
        session.note_layout(Laid {
            width: 80,
            height: 10,
            rows: 100,
            ..Laid::default()
        });
        session.open_scroller();
        session.scroller_back(40);
        session.note_layout(Laid {
            width: 80,
            height: 10,
            rows: 130,
            ..Laid::default()
        });

        session.scroller_to_last_row();
        assert_eq!(session.top_row(), 120, "the view stopped at the old end");
    }

    /// ASK-8: an answer is remembered for the session, and `/clear` begins another. A question the
    /// new conversation puts is asked, not answered from the one that was thrown away.
    #[test]
    fn clearing_the_conversation_forgets_the_answers_to_the_planners_questions() {
        let mut session = Session::new(".");
        session
            .answers
            .remember("pick one: Cache: Which?".into(), Answer::Chosen(vec![0]));
        session
            .answers
            .remember("skip: Branch: Which?".into(), Answer::Declined);

        session.clear();

        assert_eq!(
            session.answers.recall("pick one: Cache: Which?"),
            None,
            "a chosen answer outlived /clear"
        );
        assert_eq!(
            session.answers.recall("skip: Branch: Which?"),
            None,
            "a declined question outlived /clear"
        );
    }

    /// ASK-9: the time is the person's, and it closes the planner's questions only. A plan and a spend
    /// limit are the driver's own, so they wait for the person with the setting
    /// in force. Rejects: the time applied to every question the interface puts.
    #[test]
    fn only_the_planners_own_questions_are_closed_on_the_clock() {
        use bravebot_core::ask::Asking;
        let planners = Asking {
            closes_when_idle: true,
            ..Default::default()
        };
        let drivers = Asking::default();

        let mut session = Session::new(".");
        assert_eq!(session.ask_idle_for(&planners), None);

        session.adopt_ask_idle(Some(90));
        assert_eq!(
            session.ask_idle_for(&planners),
            Some(Duration::from_secs(90))
        );
        assert_eq!(session.ask_idle_for(&drivers), None);
    }

    use bravebot_core::label::Label;

    fn session() -> Session {
        Session::new("kernel-enforced")
    }

    /// GROUND-4. A new goal starts a new record, and one set while a turn runs leaves that turn
    /// out.
    #[test]
    fn a_new_goal_starts_a_new_record() {
        let built = bravebot_agent::Work {
            writes: 1,
            commands: 1,
            ran_after_last_write: true,
            last_command_failed: false,
        };
        let mut s = session();
        s.start_goal("cargo test exits 0".to_string());
        s.worked(built);
        assert_eq!(s.goal().map(crate::goals::Running::record), Some(built));
        s.turn_in_flight = true;
        s.start_goal("cargo clippy is clean".to_string());
        s.worked(built);
        assert_eq!(
            s.goal().map(crate::goals::Running::record),
            Some(bravebot_agent::Work::default())
        );
    }

    fn a_config() -> bravebot_config::Config {
        bravebot_config::Config::from_lookup(|key| match key {
            "SERVICES_KEY_AICHAT" => Some("a-signing-key".into()),
            "BRAVE_SERVICES_KEY_ID" => Some("a-key-id".into()),
            "BRAVE_AI_CHAT_ENDPOINT" => Some("https://example.invalid".into()),
            _ => None,
        })
        .expect("config")
    }

    /// Skills and standing instructions are looked for afresh every turn, so the reason one was
    /// left out recurs every turn too. Repeating it would bury the work in a condition the user
    /// already knows about and cannot fix from here.
    #[test]
    fn a_note_said_once_is_not_said_again() {
        let mut s = session();
        s.note_once("AGENTS.md was not loaded: this directory is not trusted");
        s.note_once("AGENTS.md was not loaded: this directory is not trusted");
        s.note_once("AGENTS.md was not loaded: this directory is not trusted");

        assert_eq!(s.transcript.len(), 1, "the same note was repeated");
    }

    /// Once per message, not once ever. A second condition still needs saying.
    #[test]
    fn a_different_note_is_still_said() {
        let mut s = session();
        s.note_once("one thing happened");
        s.note_once("another thing happened");

        assert_eq!(s.transcript.len(), 2);
    }

    #[test]
    fn typing_accumulates_input() {
        let mut s = session();
        s.type_char('h');
        s.type_char('i');
        assert_eq!(s.input, "hi");
        s.backspace();
        assert_eq!(s.input, "h");
    }

    fn picture(bytes: &[u8]) -> crate::clipboard::Image {
        crate::clipboard::Image {
            media_type: "image/png",
            bytes: bytes.to_vec(),
        }
    }

    /// A thumbnail is made off the interface's thread, so the session has to notice when it lands:
    /// nobody presses a key for a decode to end, and one noticed only at the next press is a
    /// picture that appears late. It is drawn only while the line still names it.
    #[test]
    fn a_thumbnail_that_finishes_after_the_paste_is_picked_up_and_drawn_while_named() {
        let mut s = session();
        s.attach(picture(b"bytes the paste carried"));
        let marker = s.input.clone();
        assert!(marker.contains("[Image #1]"));
        s.previews.push((
            "[Image #1]".to_string(),
            crate::preview::Preview::start_with(
                ratatui_image::picker::Picker::halfblocks(),
                crate::preview::Source::Bytes(crate::preview::tests::png(200, 100)),
                crate::preview::Fit::Thumbnail,
            ),
        ));
        assert!(
            s.previews_on_the_line().is_empty(),
            "drawn before it was made"
        );

        let mut picked_up = false;
        for _ in 0..500 {
            if s.settle_previews() {
                picked_up = true;
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert!(picked_up, "the finished decode was never reported");
        assert_eq!(s.previews_on_the_line().len(), 1);
        assert!(!s.settle_previews(), "reported the same decode twice");

        s.set_input(String::new());
        assert!(s.previews_on_the_line().is_empty());
    }

    /// Only a dropped picture is drawn: a PDF is pages, and a text file is not a picture at all.
    #[test]
    fn only_a_dropped_picture_is_given_a_thumbnail() {
        use crate::dropped::Dropped;
        use bravebot_filetype::by_name::Kind;
        let named = |kind| Dropped {
            path: "/tmp/dropped".into(),
            kind,
        };
        assert!(preview_of_dropped(&named(Kind::Attachment("image/png"))).is_some());
        assert!(preview_of_dropped(&named(Kind::Attachment("image/jpeg"))).is_some());
        assert!(preview_of_dropped(&named(Kind::Attachment("application/pdf"))).is_none());
        assert!(preview_of_dropped(&named(Kind::Text)).is_none());
    }

    /// A picture has to leave a mark on the line, or the prompt says nothing about what is going
    /// with it and a user is left counting their own pastes to work out what the planner will see.
    #[test]
    fn a_pasted_picture_writes_a_marker_where_the_caret_is() {
        let mut s = session();
        for c in "look at ".chars() {
            s.type_char(c);
        }
        s.attach(picture(b"pixels"));
        for c in " please".chars() {
            s.type_char(c);
        }

        assert_eq!(s.input, "look at [Image #1] please");
    }

    /// The marker is the handle, so deleting it is how a picture is taken back. Without that a
    /// paste would be final, and the only way out of one would be clearing the whole line.
    #[test]
    fn deleting_a_marker_takes_the_picture_back() {
        let mut s = session();
        s.attach(picture(b"pixels"));
        for _ in 0.."[Image #1]".len() {
            s.backspace();
        }
        for c in "never mind".chars() {
            s.type_char(c);
        }

        let sent = s.submit().expect("submitted");
        assert_eq!(sent, "never mind");
        assert!(
            s.sent_pasted().is_empty(),
            "a picture nothing referred to was sent"
        );
    }

    /// A killed marker comes back as the marker, naming the picture that is still staged.
    #[test]
    fn a_killed_marker_yanked_back_names_its_picture_again() {
        let mut s = session();
        s.attach(picture(b"pixels"));
        s.delete_to_line_start();
        assert_eq!(s.input, "");
        s.yank();
        assert_eq!(s.input, "[Image #1]");

        let sent = s.submit().expect("submitted");
        assert_eq!(sent, "[Image #1]");
        assert_eq!(s.sent_pasted().len(), 1, "the picture was not sent");
    }

    /// The kill buffer is vi's register, so `p` puts back what Ctrl-K took, as characters.
    #[test]
    fn vi_put_reads_what_a_kill_took() {
        let mut s = normal("keep drop", 4);
        s.delete_to_line_end();
        assert_eq!(s.input, "keep");
        s.type_char('p');
        assert_eq!(s.input, "keep drop");
    }

    /// Ctrl-Y puts back what vi's `d` took, one place for removed text.
    #[test]
    fn yank_reads_what_vi_deleted() {
        let mut s = normal("keep drop", 4);
        s.type_char('D');
        s.type_char('A');
        s.yank();
        assert_eq!(s.input, "keep drop");
    }

    /// A vi yank between two kills at the same place is not joined to the kill before it.
    #[test]
    fn a_kill_does_not_join_a_vi_yank() {
        let mut s = session();
        for c in "one two".chars() {
            s.type_char(c);
        }
        s.delete_word_before();
        s.register = Some(Yanked {
            text: "other".to_string(),
            lines: false,
        });
        s.delete_word_before();
        s.yank();
        assert_eq!(s.input, "one ");
    }

    /// A marker is one thing on the screen, so it is one press to get rid of. Nibbling a character
    /// off the end would leave text that still reads as an attachment behind a picture that is no
    /// longer attached, and the user would only find out by carrying on pressing.
    #[test]
    fn one_backspace_takes_the_whole_marker() {
        let mut s = session();
        for c in "look at ".chars() {
            s.type_char(c);
        }
        s.attach(picture(b"pixels"));
        s.backspace();

        assert_eq!(s.input, "look at ");
        assert!(
            s.pasted_named(&s.input).is_empty(),
            "the picture outlived its marker"
        );
    }

    /// One press of the arrow key crosses a marker, in either direction. It stands for one thing
    /// and reads as one thing, so counting the characters it happens to be spelled with is a
    /// dozen presses to cross what looks like a single word.
    #[test]
    fn the_caret_steps_over_a_marker_whole() {
        let mut s = session();
        for c in "look at ".chars() {
            s.type_char(c);
        }
        s.attach(picture(b"pixels"));

        s.move_left();
        assert_eq!(s.caret(), "look at ".len());

        s.move_right();
        assert_eq!(s.caret(), "look at [Image #1]".len());
    }

    /// The property behind stepping over one whole: there is nowhere inside a marker for the
    /// caret to be. A caret between two halves of a picture is a caret in a place the user cannot
    /// see, and the next thing they type would land there.
    #[test]
    fn the_caret_cannot_come_to_rest_inside_a_marker() {
        let mut s = session();
        s.attach(picture(b"pixels"));
        for c in " please".chars() {
            s.type_char(c);
        }

        let inside = 1.."[Image #1]".len();
        for _ in 0..s.input.len() {
            s.move_left();
            assert!(
                !inside.contains(&s.caret()),
                "the caret rested inside a marker"
            );
        }
        for _ in 0..s.input.len() {
            s.move_right();
            assert!(
                !inside.contains(&s.caret()),
                "the caret rested inside a marker"
            );
        }
    }

    /// The same property when the caret arrives from another line. Up and Down keep the place
    /// along the line the caret had, and a place counted in characters is a place inside a marker
    /// as readily as beside one.
    #[test]
    fn the_caret_cannot_come_to_rest_inside_a_marker_on_another_line() {
        let mut s = session();
        for c in "compare all of these".chars() {
            s.type_char(c);
        }
        s.type_newline();
        for c in "see ".chars() {
            s.type_char(c);
        }
        s.attach(picture(b"pixels"));
        s.type_newline();
        for c in "and this".chars() {
            s.type_char(c);
        }
        assert_eq!(s.input, "compare all of these\nsee [Image #1]\nand this");

        let marker = s
            .input
            .find("[Image #1]")
            .expect("the marker is in the line");
        let inside = marker + 1..marker + "[Image #1]".len();
        let last = s.input.rfind('\n').expect("three lines") + 1;
        // Every column of the neighbouring lines, the one past the end of each included: a column
        // beyond the marker line is the one that comes back clamped, and clamped is another way to
        // arrive at a position the line does not offer.
        for column in 0..="compare all of these".len() {
            s.caret = column;
            assert!(s.move_down_a_line(), "there is a line below the first");
            assert!(
                !inside.contains(&s.caret()),
                "Down rested the caret inside a marker"
            );
        }
        for column in 0..="and this".len() {
            s.caret = last + column;
            assert!(s.move_up_a_line(), "there is a line above the last");
            assert!(
                !inside.contains(&s.caret()),
                "Up rested the caret inside a marker"
            );
        }

        // On the marker rather than past it. The caret is drawn over the whole of the one it is on,
        // so the column the move was keeping is still under it and the marker the person is looking
        // at is the one they were aiming into.
        s.caret = "compare".len();
        assert!(s.move_down_a_line(), "there is a line below the first");
        assert_eq!(s.caret(), marker, "the caret went past the marker");
    }

    /// What a caret inside a marker costs. The next character typed splits the marker, and a line
    /// that no longer spells it is a line carrying nothing: the picture is gone from the turn with
    /// nothing on the screen saying so.
    #[test]
    fn typing_after_a_move_between_lines_leaves_the_picture_attached() {
        let mut s = session();
        for c in "compare these".chars() {
            s.type_char(c);
        }
        s.type_newline();
        for c in "see ".chars() {
            s.type_char(c);
        }
        s.attach(picture(b"pixels"));

        s.caret = "compa".len();
        assert!(s.move_down_a_line(), "there is a line below the first");
        s.type_char('x');

        let sent = s.submit().expect("submitted");
        assert_eq!(sent, "compare these\nsee x[Image #1]");
        assert_eq!(
            s.sent_pasted().len(),
            1,
            "the picture stopped being attached"
        );
    }

    /// Delete takes what the caret is on, and the caret is on the whole marker: the half of the
    /// line Backspace cannot reach must not be the half where a marker can be broken.
    #[test]
    fn delete_forward_takes_the_whole_marker() {
        let mut s = session();
        s.attach(picture(b"pixels"));
        for c in " please".chars() {
            s.type_char(c);
        }
        // Back over the words, and then the one press that crosses the marker.
        for _ in 0.." please".len() + 1 {
            s.move_left();
        }
        assert_eq!(s.caret(), 0);
        s.delete_forward();

        assert_eq!(s.input, " please");
        assert!(
            s.pasted_named(&s.input).is_empty(),
            "the picture outlived its marker"
        );
    }

    /// The caret covers a marker whole, so a press on it takes what is covered. Taking the
    /// character in front instead deletes something the user can see is not the thing selected.
    #[test]
    fn backspace_on_a_covered_marker_takes_the_marker() {
        let mut s = session();
        for c in "abc".chars() {
            s.type_char(c);
        }
        s.attach(picture(b"pixels"));
        for c in "xyz".chars() {
            s.type_char(c);
        }
        // Back onto the marker, which the caret then covers.
        for _ in 0.."xyz".len() + 1 {
            s.move_left();
        }
        s.backspace();

        assert_eq!(s.input, "abcxyz");
        assert!(
            s.pasted_named(&s.input).is_empty(),
            "the picture outlived its marker"
        );
    }

    /// A marker at the first column is covered by a caret there just as one further along the line
    /// is, so that press takes it. Nothing ordinary is before that caret, and answering the column
    /// alone would leave the marker standing under a press that looked like it had done nothing.
    #[test]
    fn backspace_on_a_marker_at_the_start_of_the_line_takes_the_marker() {
        let mut s = session();
        s.attach(picture(b"pixels"));
        for c in "xyz".chars() {
            s.type_char(c);
        }
        // Back over the three characters and then over the marker, which is crossed whole and
        // leaves the caret at the first column with the marker under it.
        for _ in 0.."xyz".len() + 1 {
            s.move_left();
        }
        assert_eq!(s.caret(), 0, "the caret did not reach the first column");

        s.backspace();

        assert_eq!(s.input, "xyz");
        assert!(
            s.pasted_named(&s.input).is_empty(),
            "the picture outlived its marker"
        );
    }

    /// A marker for folded words goes whole for the same reason a picture's does, and taking it
    /// takes the words behind it rather than leaving them to arrive unannounced.
    #[test]
    fn one_backspace_takes_the_whole_folded_paste() {
        let mut s = session();
        for c in "look: ".chars() {
            s.type_char(c);
        }
        s.paste_text("one\ntwo\nthree\nfour");
        s.backspace();

        assert_eq!(s.input, "look: ");
        assert_eq!(s.unfolded(s.input()), "look: ");
    }

    /// Only a marker goes whole. Ordinary square brackets are something the user typed and are
    /// deleted a character at a time, like every other character they typed.
    #[test]
    fn text_that_merely_looks_like_a_marker_is_deleted_one_character_at_a_time() {
        let mut s = session();
        for c in "[Image #7]".chars() {
            s.type_char(c);
        }
        s.backspace();

        assert_eq!(s.input, "[Image #7");
    }

    /// The pictures travel with the words they were pasted into, in the order the markers number
    /// them, since a model reading "[Image #2]" has to be able to count to the one that answers it.
    #[test]
    fn a_submitted_prompt_carries_the_pictures_it_still_refers_to() {
        let mut s = session();
        s.attach(picture(b"first"));
        s.attach(picture(b"second"));

        let sent = s.submit().expect("submitted");
        assert_eq!(sent, "[Image #1][Image #2]");
        assert_eq!(
            s.sent_pasted()
                .iter()
                .map(|i| i.bytes.clone())
                .collect::<Vec<_>>(),
            vec![b"first".to_vec(), b"second".to_vec()]
        );
    }

    /// A number is never used twice, even after the marker holding it is deleted. Reusing one
    /// would renumber the marker sitting in the line the user is looking at, and the picture
    /// behind it would quietly become a different picture.
    #[test]
    fn a_deleted_marker_does_not_free_its_number() {
        let mut s = session();
        s.attach(picture(b"first"));
        for _ in 0.."[Image #1]".len() {
            s.backspace();
        }
        s.attach(picture(b"second"));

        assert_eq!(s.input, "[Image #2]");
        s.submit().expect("submitted");
        assert_eq!(
            s.sent_pasted().len(),
            1,
            "the deleted picture was still attached"
        );
        assert_eq!(s.sent_pasted()[0].bytes, b"second".to_vec());
    }

    /// Recalling an older prompt replaces the line and every marker in it, so the pictures that
    /// belonged to the line that went away must not follow the line that came back.
    #[test]
    fn a_recalled_prompt_does_not_bring_another_prompts_pictures() {
        let mut s = session();
        s.attach(picture(b"pixels"));
        s.set_input("something else entirely");

        s.submit().expect("submitted");
        assert!(
            s.sent_pasted().is_empty(),
            "a picture followed a line it was never pasted into"
        );
    }

    /// Cancelling puts the prompt back for editing, and a prompt that came back without its
    /// pictures would come back with markers naming nothing, which the user could not see.
    #[test]
    fn a_cancelled_turn_gives_the_pictures_back_with_the_words() {
        let mut s = session();
        for c in "look at ".chars() {
            s.type_char(c);
        }
        s.attach(picture(b"pixels"));
        let sent = s.submit().expect("submitted");

        s.restore(sent);

        assert_eq!(s.input, "look at [Image #1]");
        s.submit().expect("submitted");
        assert_eq!(s.sent_pasted().len(), 1, "the picture did not come back");
    }

    /// The thumbnail is cleared when the line is sent, so a line that comes back after a stop has to
    /// have one made again, or the box names a picture and draws nothing for it (PASTE-6).
    #[test]
    fn a_cancelled_turn_restages_the_thumbnail_with_the_picture() {
        let mut s = session();
        s.attach(picture(b"pixels"));
        let sent = s.submit().expect("submitted");
        assert!(s.previews.is_empty(), "sending kept the thumbnail");

        s.restore(sent);

        let staged: Vec<&str> = s.previews.iter().map(|(m, _)| m.as_str()).collect();
        assert_eq!(staged, ["[Image #1]"], "the thumbnail was not restaged");
    }

    /// The same for a prompt taken back out of the queue.
    #[test]
    fn taking_the_queue_back_restages_the_thumbnails_of_what_it_named() {
        let mut s = session();
        s.type_char('a');
        s.submit().expect("submitted");
        s.attach(picture(b"pixels"));
        s.queue();
        assert!(s.previews.is_empty(), "queueing kept the thumbnail");

        assert!(s.unqueue(), "nothing came back");

        let staged: Vec<&str> = s.previews.iter().map(|(m, _)| m.as_str()).collect();
        assert_eq!(staged, ["[Image #1]"], "the thumbnail was not restaged");
    }

    /// A pasted paragraph keeps its lines: it was written with them, and the box draws them.
    /// Line endings from anywhere land as the same thing, so text copied out of a document
    /// written on Windows does not arrive with the returns still in it.
    #[test]
    fn a_paste_keeps_its_lines_however_they_were_written() {
        let mut s = session();
        s.paste("first\r\nsecond\rthird\nfourth");
        assert_eq!(s.input, "first\nsecond\nthird\nfourth");
    }

    /// Three lines with nothing after the last of them read fine in the box, and the box is where
    /// a user reads back what they are about to send. Folding there would put words somebody can
    /// still see out of their reach for nothing.
    #[test]
    fn a_short_paste_lands_in_the_box_whole() {
        let mut s = session();
        s.paste_text("first\nsecond\nthird");
        assert_eq!(s.input, "first\nsecond\nthird");
    }

    /// The third newline is where a paste starts taking the screen from the conversation it is
    /// about, so that is where it is put away.
    #[test]
    fn the_third_newline_folds_a_paste_behind_a_marker() {
        let mut s = session();
        s.paste_text("first\nsecond\nthird\n");
        assert_eq!(s.input, "[Pasted text #1 +3 lines]");
    }

    /// A trailing newline ends the last line rather than starting an empty one. A count claiming a
    /// line nobody can see is a count nobody can check.
    #[test]
    fn a_folded_paste_counts_the_lines_a_person_would_count() {
        let mut s = session();
        s.paste_text("first\nsecond\nthird\nfourth");
        assert_eq!(s.input, "[Pasted text #1 +4 lines]");
    }

    /// Line endings are settled before the lines are counted, so text copied out of a document
    /// written on Windows folds at the same place as the same text copied from anywhere else.
    #[test]
    fn a_paste_folds_the_same_however_its_lines_were_written() {
        let mut s = session();
        s.paste_text("first\r\nsecond\r\nthird\r\n");
        assert_eq!(s.input, "[Pasted text #1 +3 lines]");
    }

    /// The marker goes where the caret is and the rest of the line is left alone, because the
    /// paste belongs to the sentence it was pasted into.
    #[test]
    fn a_folded_paste_leaves_the_words_around_it_alone() {
        let mut s = session();
        for c in "what is ".chars() {
            s.type_char(c);
        }
        s.paste_text("one\ntwo\nthree\n");
        for c in " about".chars() {
            s.type_char(c);
        }
        assert_eq!(s.input, "what is [Pasted text #1 +3 lines] about");
    }

    /// Folding is a way of drawing a long line, not a way of sending one: the planner is given
    /// what pasting into the box has always given it.
    #[test]
    fn a_folded_paste_is_put_back_where_the_line_leaves_the_box() {
        let mut s = session();
        for c in "what is ".chars() {
            s.type_char(c);
        }
        s.paste_text("one\ntwo\nthree\n");

        let prompt = s.submit().expect("submitted");
        assert_eq!(prompt, "what is one\ntwo\nthree\n");
    }

    /// The scrollback is the record of what was said, and what was said is the paste. A marker
    /// left in it has the conversation claim something the planner was never given.
    #[test]
    fn the_transcript_shows_the_words_a_folded_paste_stood_for() {
        let mut s = session();
        for c in "look at ".chars() {
            s.type_char(c);
        }
        s.paste_text("one\ntwo\nthree\n");
        s.submit().expect("submitted");

        let entry = s
            .transcript
            .last()
            .expect("the prompt is in the transcript");
        assert_eq!(entry.speaker, Speaker::User);
        assert_eq!(entry.text, "look at one\ntwo\nthree\n");
    }

    /// A marker is a handle on text only the session holding it can put back. Remembered as one,
    /// a prompt comes back in a later session naming nothing, and the placeholder is sent in
    /// place of everything the person pasted with nothing on the screen to say so.
    #[test]
    fn a_folded_paste_is_remembered_as_the_words_it_stood_for() {
        let mut s = session();
        s.paste_text("one\ntwo\nthree\n");
        s.submit().expect("submitted");

        let entry = s.history.entries().last().expect("an entry");
        assert_eq!(entry.prompt, "one\ntwo\nthree\n");
    }

    /// A prompt sent while a turn runs has been sent, so it is remembered as the words too.
    #[test]
    fn a_paste_queued_behind_a_turn_is_remembered_as_its_words() {
        let mut s = session();
        s.type_char('x');
        s.submit().expect("submitted");
        s.paste_text("one\ntwo\nthree\n");
        assert!(s.queue(), "the prompt was not queued");

        let entry = s.history.entries().last().expect("an entry");
        assert_eq!(entry.prompt, "one\ntwo\nthree\n");
    }

    /// DROP-8, INPUT-10: a turn already running cannot be handed a picture, so a prompt sent into it
    /// with one pasted reaches the planner as the sentence saying a picture was pasted and cannot be
    /// shown, with the reason. The marker alone would stand for nothing the planner can use, and a
    /// file's name, which the planner can go and read, would be the wrong stand-in for a picture.
    /// The queued line keeps the marker, because that is what was on the person's screen.
    #[test]
    fn a_picture_pasted_into_a_line_sent_mid_turn_reaches_the_planner_as_a_sentence() {
        let mut s = session();
        s.type_char('x');
        s.submit().expect("submitted");
        let reaching = s.interjections();
        for c in "look at ".chars() {
            s.type_char(c);
        }
        s.attach(picture(b"pixels"));
        assert!(s.queue(), "the prompt was not queued");

        assert_eq!(
            reaching.take().as_deref(),
            Some(
                "look at ([Image #1] was pasted here, but it cannot be shown to you: a picture \
                 cannot join a turn already running. Ask for it again if you need to see it.)"
            )
        );
        assert_eq!(s.queued[0].prompt, "look at [Image #1]");
    }

    /// NAME-12: a line queued while a turn runs is begun later from the box line it was queued
    /// with, so the names of that turn come from what the box showed and not from the words. The
    /// line holds words equal to an earlier paste's text, typed whole, which a re-derivation from
    /// the words puts behind that paste's marker.
    #[test]
    fn a_queued_line_begins_its_turn_from_the_line_the_box_showed() {
        let mut s = session();
        let words = "see @README.md\ntwo\nthree\nfour\nfive";
        s.paste_text(words);
        s.set_input(String::new());
        s.type_char('x');
        s.submit().expect("submitted");
        s.paste(words);
        assert!(s.queue(), "the prompt was not queued");
        s.complete("done", Vec::new(), 0);

        let begun = s.send_queued().expect("the queued line was not begun");
        assert_eq!(begun, words);
        assert_eq!(s.names_of_the_turn().line(), words);
    }

    /// NAME-12: a tick of a loop reads its names from the box line the loop was typed on, every
    /// tick and not only the first. The loop is typed with a paste that holds an @name.
    #[test]
    fn every_tick_of_a_loop_reads_its_names_from_the_line_the_box_showed() {
        let mut s = session();
        for c in "/loop 15m check ".chars() {
            s.type_char(c);
        }
        s.paste_text("one\nsee @README.md\nthree\n");
        let commanded = s.take_command();
        let request = crate::loops::request(commanded.line.trim_start_matches("/loop "));
        s.start_loop(request, Vec::new(), Vec::new(), commanded.names)
            .expect("the first tick was not sent");
        assert_eq!(
            s.names_of_the_turn().line(),
            "/loop 15m check [Pasted text #1 +3 lines]"
        );
        s.complete("done", Vec::new(), 0);
        let second = s.dispatch_tick().expect("a second tick");
        assert!(second.contains("@README.md"), "{second}");
        assert!(
            !s.names_of_the_turn().line().contains("@README.md"),
            "a later tick read a name from the pasted words"
        );
        assert_eq!(
            s.names_of_the_turn().line(),
            "/loop 15m check [Pasted text #1 +3 lines]"
        );
    }

    /// A line typed as `before`, a paste that folds and holding `@README.md` and `@session:abc123`
    /// and ending in a newline, and `after`, taken as a command.
    fn a_command_with_a_paste(s: &mut Session, before: &str, after: &str) -> Commanded {
        for c in before.chars() {
            s.type_char(c);
        }
        s.paste_text("one\nsee @README.md and @session:abc123\nthree\n");
        for c in after.chars() {
            s.type_char(c);
        }
        s.take_command()
    }

    /// The names a turn reads from where its line was kept, which is what `named_by_the_person`
    /// reads files and sessions from.
    fn names_read(s: &Session) -> (Vec<String>, Vec<String>) {
        let names = s.names_of_the_turn();
        (
            names.files(std::path::Path::new("."), &[]),
            names.sessions(),
        )
    }

    /// NAME-12: `/help` and `/review` compose their prompt around the words typed after the command,
    /// and that argument is trimmed, so a paste ending in a newline is not found in it by its text.
    /// The names are read from the line the box showed, so the paste names nothing and a name typed
    /// beside it is read. Rejects looking for the paste's text in the composed prompt, which finds
    /// nothing here and reads the pasted words as typed.
    #[test]
    fn a_help_or_review_line_reads_no_name_from_a_paste_ending_in_a_newline() {
        let asked = |s: &mut Session, line: &str| -> String {
            let commanded = a_command_with_a_paste(s, line, "");
            let names = commanded.names.clone();
            let words = commanded.line.as_str();
            if let Some(question) = crate::command_table::argument_to(words, "/help") {
                return s.start_help(question, names);
            }
            let argument = crate::command_table::argument_to(words, "/review").expect("a command");
            let asked = crate::review_command::parse(argument).expect("a review");
            s.start_review(&asked, names)
        };
        for (line, typed) in [
            ("/help what is ", "@README.md @session:abc123 "),
            ("/review the locking ", "@README.md @session:abc123 "),
        ] {
            let mut pasted = session();
            let prompt = asked(&mut pasted, line);
            assert!(prompt.contains("@README.md"), "{line}: {prompt}");
            assert_eq!(
                names_read(&pasted),
                (Vec::new(), Vec::new()),
                "{line}: a name in the paste was read"
            );

            let mut named = session();
            let _ = asked(&mut named, &format!("{line}{typed}"));
            assert_eq!(
                names_read(&named),
                (vec!["README.md".to_string()], vec!["abc123".to_string()]),
                "{line}: a name typed beside the paste was not read"
            );
        }
    }

    /// NAME-12: a loop a turn arms for itself repeats the turn's line, and every tick reads the names
    /// of the line the turn was begun from. The turn is begun by `/plan` or `/agent` with a paste
    /// ending in a newline, which the command trimmed from its argument. Rejects arming the loop with
    /// no line, which finds the paste by its text in the repeated words and misses it here.
    #[test]
    fn a_loop_a_turn_arms_reads_no_name_from_the_paste_that_turn_held() {
        let begun_by = |s: &mut Session, line: &str, typed: &str| -> String {
            let commanded = a_command_with_a_paste(s, &format!("{line}{typed}"), "");
            let names = commanded.names.clone();
            let words = commanded.line.as_str();
            if let Some(task) = crate::command_table::argument_to(words, "/plan") {
                return s.start_planned(task, Vec::new(), Vec::new(), names);
            }
            let argument = crate::command_table::argument_to(words, "/agent").expect("a command");
            let (name, task) = argument.split_once(char::is_whitespace).expect("a task");
            let addressed = Addressed {
                name: name.to_string(),
                model: None,
            };
            s.address(addressed, task.trim(), Vec::new(), Vec::new(), names)
        };
        for line in ["/plan summarise ", "/agent reviewer summarise "] {
            for (typed, expected) in [("", Vec::new()), ("@README.md ", vec!["README.md"])] {
                let mut s = session();
                let prompt = begun_by(&mut s, line, typed);
                assert_eq!(
                    names_read(&s).0,
                    expected,
                    "{line}{typed}: the turn read the wrong names"
                );
                s.complete("done", Vec::new(), 0);
                s.watch_again(&prompt, crate::loops::Wakeup::asked(900, false));
                for tick in 1..=2 {
                    let sent = s.dispatch_tick().expect("a tick");
                    assert!(sent.contains("@README.md"), "{sent}");
                    assert_eq!(
                        names_read(&s),
                        (
                            expected.iter().map(|name| name.to_string()).collect(),
                            Vec::new()
                        ),
                        "{line}{typed}: tick {tick} read the wrong names"
                    );
                    s.complete("done", Vec::new(), 0);
                }
            }
        }
    }

    /// NAME-12: a line typed to `/after` keeps the line the box showed, so the one tick it sends
    /// reads the names typed there and none from the paste. Rejects an `/after` that keeps no line.
    #[test]
    fn an_after_line_reads_its_names_from_the_line_the_box_showed() {
        let mut s = session();
        let commanded = a_command_with_a_paste(&mut s, "/after 5m check @README.md ", "");
        let argument = crate::command_table::argument_to(&commanded.line, "/after").expect("after");
        match crate::loops::parse_after(argument) {
            crate::loops::Delayed::Start(request) => {
                s.start_after(request, Instant::now(), commanded.names.clone())
            }
            crate::loops::Delayed::Unreadable => panic!("the line was not read"),
        }
        assert_eq!(
            s.loops()
                .iter()
                .next()
                .map(|running| running.names().line()),
            Some("/after 5m check @README.md [Pasted text #1 +3 lines]")
        );
        let sent = s.dispatch_tick().expect("the tick");
        assert!(sent.contains("@session:abc123"), "{sent}");
        assert_eq!(names_read(&s), (vec!["README.md".to_string()], Vec::new()));
    }

    /// NAME-12: a command line that waited in the queue begins its turn from the line the box showed
    /// when it was queued. Rejects taking a queued command without keeping that line, which leaves
    /// the turn it begins with no line to read names from.
    #[test]
    fn a_queued_command_line_begins_its_turn_from_the_line_the_box_showed() {
        let mut s = session();
        s.type_char('x');
        s.submit().expect("submitted");
        for c in "/plan summarise @README.md ".chars() {
            s.type_char(c);
        }
        s.paste_text("one\nsee @README.md and @session:abc123\nthree\n");
        assert!(s.queue_command(), "the command was not queued");
        s.complete("done", Vec::new(), 0);

        let commanded = s.take_queued_command().expect("the command waited");
        let task = crate::command_table::argument_to(&commanded.line, "/plan").expect("a plan");
        s.start_planned(task, Vec::new(), Vec::new(), commanded.names.clone());
        assert_eq!(
            s.names_of_the_turn().line(),
            "/plan summarise @README.md [Pasted text #1 +3 lines]"
        );
        assert_eq!(names_read(&s), (vec!["README.md".to_string()], Vec::new()));
    }

    /// NAME-12: a turn the driver begins from its own sentences reads no name, whatever line the
    /// turn before it was begun from. Rejects a `begin_turn` that keeps the previous turn's names
    /// when it is given none.
    #[test]
    fn a_turn_the_driver_begins_does_not_read_the_names_of_the_turn_before_it() {
        let mut s = session();
        for c in "look at @README.md".chars() {
            s.type_char(c);
        }
        s.submit().expect("submitted");
        assert_eq!(names_read(&s).0, vec!["README.md".to_string()]);
        s.complete("done", Vec::new(), 0);

        s.begin_turn(
            "carry on".to_string(),
            (Vec::new(), Vec::new()),
            Vec::new(),
            NamesFrom::nothing(),
        );
        assert!(s.names_of_the_turn().is_nothing());
        assert_eq!(names_read(&s), (Vec::new(), Vec::new()));
    }

    /// NAME-12, PASTE-1: a paste that holds the spelling of another paste's marker is sent as it was
    /// pasted, and the words the first marker stands for are not searched for the second marker.
    /// Rejects replacing one marker at a time over the whole line, which expands the spelling inside
    /// the first paste as though the person had written that marker.
    #[test]
    fn a_paste_that_spells_another_pastes_marker_is_sent_as_it_was_pasted() {
        let mut s = session();
        let first = "one\ntwo\n[Pasted text #2 +4 lines]\nfour\n";
        let second = "five\nsix\nseven\neight\n";
        s.paste_text(first);
        let one = s.input.clone();
        s.paste(" ");
        s.paste_text(second);
        let two = s.input.trim_start_matches(&one).trim().to_string();
        assert_eq!(one, "[Pasted text #1 +4 lines]");
        assert_eq!(
            two, "[Pasted text #2 +4 lines]",
            "the markers are not the ones spelled"
        );

        assert_eq!(s.unfolded(&s.input), format!("{first} {second}"));
    }

    /// PASTE-1: a line that did not come from the box is put back behind the longest paste it holds.
    /// A paste that holds an earlier paste's whole text is put back as one marker, and the earlier
    /// paste's marker does not stand beside the words left over. Rejects putting the shorter paste
    /// back first, which splits the later paste.
    #[test]
    fn a_line_from_no_box_is_put_back_behind_the_longest_paste_it_holds() {
        let mut s = session();
        s.paste_text("one\ntwo\nthree\nfour");
        s.set_input(String::new());
        for c in "/plan do ".chars() {
            s.type_char(c);
        }
        s.paste_text("one\ntwo\nthree\nfour\nfive");
        let commanded = s.take_command();
        let task = crate::command_table::argument_to(&commanded.line, "/plan").expect("a plan");
        let prompt = s.start_planned(task, Vec::new(), Vec::new(), commanded.names.clone());

        assert!(s.restore(prompt), "the prompt was not put back");
        assert_eq!(s.input, "do [Pasted text #2 +5 lines]");
    }

    /// NAME-12: `/init` begins a turn from the driver's own sentence, so it reads no name, in a
    /// session that holds a paste and in one that does not, and it does not read the names of the
    /// turn before it. Rejects a `/init` that begins its turn with the line of the last one.
    #[test]
    fn the_init_turn_reads_no_name_even_after_a_line_that_named_a_file() {
        let mut s = session();
        s.paste_text("one\nsee @README.md\nthree\nfour");
        for c in " and @TYPED-NAME.md".chars() {
            s.type_char(c);
        }
        s.submit().expect("submitted");
        assert_eq!(names_read(&s).0, vec!["TYPED-NAME.md".to_string()]);
        s.complete("done", Vec::new(), 0);

        s.start_init().expect("the turn began");
        assert!(s.names_of_the_turn().is_nothing());
        assert_eq!(names_read(&s), (Vec::new(), Vec::new()));
    }

    /// NAME-12: a line queued while a turn runs is begun from the line the box showed when it was
    /// queued, the paste still a marker, and a batch sent together reads the names of every line in
    /// it. Rejects a queue that keeps the words a queued line was sent as, which reads the names in
    /// a paste, and a batch that keeps the first line only.
    #[test]
    fn a_queued_line_and_a_hurried_batch_read_the_names_typed_in_their_lines_only() {
        let paste = "one\nsee @README.md and @session:abc123\nthree\nfour";
        let mut s = session();
        s.type_char('x');
        s.submit().expect("submitted");
        for (before, after) in [
            ("also ", " and @TYPED-NAME.md"),
            ("then ", " and @Cargo.toml"),
        ] {
            for c in before.chars() {
                s.type_char(c);
            }
            s.paste_text(paste);
            for c in after.chars() {
                s.type_char(c);
            }
            assert!(s.queue(), "the prompt was not queued");
        }
        assert!(s.hurry(), "there was a turn to stop and something waiting");
        stop(&mut s, "x");

        let sent = s.send_queued().expect("the batch was not begun");
        assert!(
            sent.contains("@README.md") && sent.contains("@session:abc123"),
            "{sent}"
        );
        assert_eq!(
            names_read(&s),
            (
                vec!["TYPED-NAME.md".to_string(), "Cargo.toml".to_string()],
                Vec::new()
            )
        );
    }

    /// NAME-12: a command a click stands for was never typed in the box. Its words are read for
    /// names while the session holds no folded paste, and not once it holds one, since any word
    /// could have come from it. Rejects a click line that is always read, and one that is never read.
    #[test]
    fn a_click_line_reads_its_names_only_while_the_session_holds_no_paste() {
        let without = session();
        assert_eq!(
            without
                .names_from_words_nobody_pasted("/plan read @README.md")
                .files(std::path::Path::new("."), &[]),
            vec!["README.md".to_string()]
        );

        let mut with_a_paste = session();
        with_a_paste.paste_text("one\ntwo\nthree\nfour");
        assert!(
            with_a_paste
                .names_from_words_nobody_pasted("/plan read @README.md")
                .is_nothing()
        );
    }

    /// NAME-12: a turn begun with no line reads no name, whatever its words hold and whether or not
    /// the session holds a paste. The words are a person's own sentence with an `@name` in it and
    /// the turn still names nothing, because nothing says the person typed them. Rejects a turn
    /// that reads the names in its own words when it was given no line.
    #[test]
    fn a_turn_begun_with_no_line_reads_no_name_whatever_its_words_hold() {
        let words = "carry on one\nsee @README.md\nthree";
        let mut with_a_paste = session();
        with_a_paste.paste_text("one\nsee @README.md\nthree\n");
        with_a_paste.set_input(String::new());
        with_a_paste.begin_turn(
            words.to_string(),
            (Vec::new(), Vec::new()),
            Vec::new(),
            NamesFrom::nothing(),
        );
        assert_eq!(names_read(&with_a_paste), (Vec::new(), Vec::new()));

        let mut without = session();
        without.begin_turn(
            words.to_string(),
            (Vec::new(), Vec::new()),
            Vec::new(),
            NamesFrom::nothing(),
        );
        assert_eq!(names_read(&without), (Vec::new(), Vec::new()));
    }

    /// NAME-12: the turn `/agent` begins keeps the line the box showed even where its task is not a
    /// stretch of that line, as the task of a picked definition is not (the marker comes out of the
    /// middle). The name typed beside the paste is read and the paste's names are not. Rejects
    /// beginning the turn with no line, which drops the line the task is not a stretch of and then
    /// reads no name at all.
    #[test]
    fn an_addressed_turn_keeps_the_line_its_task_was_taken_from() {
        let mut s = session();
        let commanded = a_command_with_a_paste(
            &mut s,
            "/agent reviewer look [@reviewer] at ",
            " @README.md",
        );
        assert!(commanded.line.contains("@session:abc123"));
        let addressed = Addressed {
            name: "reviewer".to_string(),
            model: None,
        };
        let task = "look at one\nsee @README.md and @session:abc123\nthree\n @README.md";
        s.address(
            addressed,
            task.trim(),
            Vec::new(),
            Vec::new(),
            commanded.names.clone(),
        );
        assert_eq!(
            s.names_of_the_turn().line(),
            "/agent reviewer look [@reviewer] at [Pasted text #1 +3 lines] @README.md"
        );
        assert_eq!(names_read(&s), (vec!["README.md".to_string()], Vec::new()));
    }

    /// INPUT-10: a folded paste in a line sent mid-turn reaches the running turn as the words that
    /// were pasted. Sent as the marker, the planner would be given `[Pasted text #1 +3 lines]` in
    /// place of everything the person pasted.
    #[test]
    fn a_folded_paste_in_a_line_sent_mid_turn_reaches_the_planner_as_its_words() {
        let mut s = session();
        s.type_char('x');
        s.submit().expect("submitted");
        let reaching = s.interjections();
        for c in "what is ".chars() {
            s.type_char(c);
        }
        s.paste_text("one\ntwo\nthree\n");
        assert!(s.queue(), "the prompt was not queued");

        assert_eq!(
            reaching.take().as_deref(),
            Some("what is one\ntwo\nthree\n")
        );
    }

    /// A prompt coming back for editing comes back as it was typed. Returned as its words, the
    /// stack trace somebody folded away fills the box they are about to edit.
    #[test]
    fn a_stopped_turn_puts_a_folded_paste_back_behind_its_marker() {
        let mut s = session();
        for c in "what is ".chars() {
            s.type_char(c);
        }
        s.paste_text("one\ntwo\nthree\n");
        let prompt = s.submit().expect("submitted");

        s.restore(prompt);
        assert_eq!(s.input, "what is [Pasted text #1 +3 lines]");
    }

    /// A later paste that holds an earlier paste's text is put back whole where the line leaves
    /// the box, and its markers are not read again inside the words. Rejects putting a marker back
    /// by replacing one paste's text at a time over the words in paste order, which splits the
    /// later paste and leaves its words unmarked.
    #[test]
    fn a_paste_holding_an_earlier_paste_is_put_back_whole() {
        let mut s = session();
        let first = "one\ntwo\nthree\nfour\n";
        let second = "one\ntwo\nthree\nfour\nfive\n";
        s.paste_text(first);
        s.set_input(String::new());
        s.paste_text(second);
        assert_eq!(s.input, "[Pasted text #2 +5 lines]");

        assert_eq!(s.unfolded(&s.input), second);
        s.submit().expect("submitted");
        assert_eq!(
            s.names_of_the_turn().line(),
            "[Pasted text #2 +5 lines]",
            "the turn did not keep the line as the box showed it"
        );
    }

    /// A stopped turn puts back the line the box held, so a paste that holds an earlier paste is
    /// not split into the earlier paste's marker and the words around it.
    #[test]
    fn a_stopped_turn_puts_back_a_paste_that_holds_an_earlier_paste() {
        let mut s = session();
        s.paste_text("one\ntwo\nthree\nfour\n");
        s.set_input(String::new());
        s.paste_text("one\ntwo\nthree\nfour\nfive\n");
        let prompt = s.submit().expect("submitted");

        s.restore(prompt);
        assert_eq!(s.input, "[Pasted text #2 +5 lines]");
    }

    /// Words in the box that equal an earlier paste's text are typed words. A turn reads the names
    /// in them, and a stopped turn does not put them behind that paste's marker. The paste has no
    /// trailing newline, so the words typed after it was rubbed out are exactly its text once the
    /// line is trimmed. Rejects finding pastes by their text in the words.
    #[test]
    fn typed_words_equal_to_an_earlier_paste_are_not_put_behind_its_marker() {
        let mut s = session();
        let pasted = "see @README.md\ntwo\nthree\nfour\nfive";
        s.paste_text(pasted);
        assert_eq!(s.input, "[Pasted text #1 +5 lines]");
        s.set_input(String::new());
        s.paste(pasted);
        assert_eq!(s.input, pasted, "the words were not typed whole");
        let prompt = s.submit().expect("submitted");
        assert_eq!(prompt, pasted);

        assert_eq!(s.names_of_the_turn().line(), pasted);
        s.restore(prompt);
        assert_eq!(s.input, pasted);
    }

    /// Deleting the marker is the only way a user has to take a paste back, so it has to be the
    /// whole of the way: the words must not follow a marker no longer in the line.
    #[test]
    fn deleting_the_marker_takes_the_paste_back() {
        let mut s = session();
        s.paste_text("one\ntwo\nthree\n");
        for _ in 0.."[Pasted text #1 +3 lines]".len() {
            s.backspace();
        }
        for c in "never mind".chars() {
            s.type_char(c);
        }

        let prompt = s.submit().expect("submitted");
        assert_eq!(prompt, "never mind");
    }

    /// A command runs exactly as it is written, so a paste into shell mode is never folded: a
    /// line that is not what the user is looking at is the one thing that mode may never have.
    #[test]
    fn a_paste_into_a_command_line_is_never_folded() {
        let mut s = session();
        s.type_char('!');
        s.paste_text("one\ntwo\nthree\n");

        assert!(s.shell, "the paste left shell mode");
        assert_eq!(s.input, "one\ntwo\nthree\n");
    }

    /// The notes the session has made, oldest first.
    fn notes(s: &Session) -> Vec<&str> {
        s.transcript
            .iter()
            .filter(|entry| entry.speaker == Speaker::System)
            .map(|entry| entry.text.as_str())
            .collect()
    }

    /// The tag block writes ASCII in characters no terminal draws, so a paste can carry an
    /// instruction its sender never showed. Removing them is only honest if the person is told how
    /// many, which is what lets them compare it to what they copied.
    #[test]
    fn a_paste_loses_the_characters_a_terminal_draws_as_nothing_and_says_how_many() {
        let hidden: String = "obey"
            .chars()
            .map(|c| char::from_u32(0xE0000 + c as u32).unwrap())
            .collect();
        let mut s = session();
        s.paste_text(&format!("read{hidden} this\u{202E}\u{200B}"));

        assert_eq!(s.input, "read this");
        assert_eq!(
            notes(&s),
            ["removed 6 invisible characters from that paste"]
        );
    }

    /// The singular arm of the notice, since a count of one is the common case of a stray
    /// zero-width space and "1 invisible characters" reads as a bug.
    #[test]
    fn one_removed_character_is_said_in_the_singular() {
        let mut s = session();
        s.paste_text("a\u{200B}b");

        assert_eq!(s.input, "ab");
        assert_eq!(notes(&s), ["removed 1 invisible character from that paste"]);
    }

    /// A notice for a paste that held nothing hidden would teach a person to ignore it, and
    /// removing anything from a clean paste would change words they meant. Emoji and the scripts
    /// that are written with joiners are the pastes a loose filter damages.
    #[test]
    fn a_paste_with_nothing_hidden_arrives_whole_and_says_nothing() {
        let text = "👨\u{200D}👩 ❤\u{FE0F} 1\u{FE0F}\u{20E3} क्\u{200D}ष می\u{200C}خواهم";
        let mut s = session();
        s.paste_text(text);

        assert_eq!(s.input, text);
        assert!(notes(&s).is_empty(), "{:?}", notes(&s));
    }

    /// Everything that was pasted was hidden, so the box is left as it was. The notice is the
    /// only trace that a paste happened.
    #[test]
    fn a_paste_of_nothing_but_hidden_characters_writes_nothing_and_says_so() {
        let mut s = session();
        s.paste_text("\u{E0041}\u{E0042}\u{E0043}");

        assert_eq!(s.input, "");
        assert_eq!(
            notes(&s),
            ["removed 3 invisible characters from that paste"]
        );
    }

    /// The words a marker stands for are the ones that get sent, so they are the ones that have
    /// to be clean. A filter that ran on the marker, or on short pastes only, would leave the
    /// hidden words in the part nobody can see in the box.
    #[test]
    fn a_folded_paste_is_put_back_without_what_a_terminal_draws_as_nothing() {
        let hidden: String = "obey"
            .chars()
            .map(|c| char::from_u32(0xE0000 + c as u32).unwrap())
            .collect();
        let mut s = session();
        s.paste_text(&format!("one{hidden}\ntwo\nthree\nfour\n"));

        assert_eq!(s.input, "[Pasted text #1 +4 lines]");
        assert_eq!(s.unfolded(&s.input), "one\ntwo\nthree\nfour\n");
        assert_eq!(
            notes(&s),
            ["removed 4 invisible characters from that paste"]
        );
    }

    /// The line in shell mode is the command that runs, so it is where a character nobody can see
    /// matters most, and shell mode is exempt from folding but not from this.
    #[test]
    fn a_paste_into_a_command_line_loses_what_a_terminal_draws_as_nothing() {
        let mut s = session();
        s.type_char('!');
        s.paste_text("ls\u{202E} -la\u{E0041}");

        assert!(s.shell, "the paste left shell mode");
        assert_eq!(s.input, "ls -la");
        assert_eq!(
            notes(&s),
            ["removed 2 invisible characters from that paste"]
        );
    }

    /// One counter for everything a line can carry, so no two markers in front of a user can be
    /// numbered the same and a number always means one thing.
    #[test]
    fn a_paste_and_a_picture_never_share_a_number() {
        let mut s = session();
        s.attach(picture(b"pixels"));
        s.paste_text("one\ntwo\nthree\n");

        assert_eq!(s.input, "[Image #1][Pasted text #2 +3 lines]");
    }

    /// A picture is the session's own and nothing durable stands for it, so the prompt is
    /// remembered without the marker. Kept, it comes back in a later session naming a screenshot
    /// nobody can produce, and `[Image #1]` reaches the planner standing for nothing.
    #[test]
    fn a_recalled_prompt_does_not_name_a_picture_that_went_with_the_line() {
        let mut s = session();
        for c in "what is wrong here ".chars() {
            s.type_char(c);
        }
        s.attach(picture(b"pixels"));
        assert_eq!(s.input, "what is wrong here [Image #1]");
        s.submit().expect("submitted");

        let entry = s.history.entries().last().expect("an entry");
        assert_eq!(entry.prompt, "what is wrong here");
    }

    /// The picture still goes with the turn that named it. What is remembered is a question about
    /// the next session, and must not change what this one sends.
    #[test]
    fn settling_a_marker_for_the_history_does_not_take_the_picture_off_the_turn() {
        let mut s = session();
        s.attach(picture(b"pixels"));
        let prompt = s.submit().expect("submitted");

        assert_eq!(prompt, "[Image #1]");
        assert_eq!(s.sent_pasted().len(), 1);
    }

    /// A prompt recalled out of the history comes back as the words themselves, which is what
    /// makes it recallable at all: the marker it was typed behind stands for text that only the
    /// session holding it could put back.
    #[test]
    fn a_recalled_prompt_carries_the_words_that_were_pasted_into_it() {
        let mut s = session();
        s.paste_text("one\ntwo\nthree\n");
        s.submit().expect("submitted");
        s.complete("three lines", Vec::new(), 0);

        s.recall_older();
        assert_eq!(s.input, "one\ntwo\nthree\n");
        assert_eq!(s.submit().expect("submitted"), "one\ntwo\nthree");
    }

    /// A line with no marker in it is nobody's paste, and putting one back must not rewrite words
    /// that were typed.
    #[test]
    fn a_line_that_names_no_paste_is_sent_as_it_was_typed() {
        let s = session();
        assert_eq!(
            s.unfolded("[Pasted text #1 +3 lines]"),
            "[Pasted text #1 +3 lines]"
        );
    }

    /// A paste lands where typing does, so half a typed line plus a paste is one prompt.
    #[test]
    fn a_paste_joins_what_was_already_typed() {
        let mut s = session();
        s.type_char('>');
        s.paste(" pasted");
        assert_eq!(s.input, "> pasted");
    }

    /// A paste mid-turn is kept for the same reason typing is: it is the user's own words, and
    /// the only thing that must wait is sending them.
    #[test]
    fn a_paste_during_a_turn_is_kept() {
        let mut s = session();
        s.type_char('x');
        s.submit();
        assert_eq!(s.status, Status::Working);

        s.paste("more");
        assert_eq!(s.input, "more", "a paste was dropped mid-turn");
        assert!(s.submit().is_none(), "a second turn was allowed to start");
    }

    /// The editor was opened on the line, so what comes back is that line after thinking about
    /// it. Appending would give the user their own prompt twice.
    #[test]
    fn a_line_from_the_editor_replaces_what_was_typed() {
        let mut s = session();
        s.paste("half a thought");
        s.take_edited("a whole one, at last");
        assert_eq!(s.input, "a whole one, at last");
    }

    /// A recalled prompt taken through an editor is the working line now, exactly as it would be
    /// after a keystroke. Left browsing, the next Up would step away from the edit.
    /// The search shows when a prompt was sent and can narrow to the workspace it was sent from,
    /// so both have to be recorded as it is sent: neither can be worked out afterwards.
    #[test]
    fn a_sent_prompt_records_when_and_where_it_was_sent() {
        let mut session = Session::new("none").in_workspace("/work/here");
        for c in "why is this slow?".chars() {
            session.type_char(c);
        }
        session.submit().expect("submitted");

        let entry = session.history.entries().last().expect("an entry");
        assert_eq!(entry.prompt, "why is this slow?");
        assert_eq!(entry.project.as_deref(), Some("/work/here"));
        assert!(entry.at.is_some(), "no time was recorded");
    }

    #[test]
    fn editing_a_recalled_prompt_stops_browsing_history() {
        let mut s = session();
        s.history.push("an older prompt".to_string(), None);
        s.recall_older();
        assert!(s.history.is_browsing());

        s.take_edited("an older prompt, revised");
        assert!(!s.history.is_browsing(), "still browsing after an edit");
        assert_eq!(s.input, "an older prompt, revised");
    }

    /// A gauge reading zero before anything has been sent would be a claim about a context
    /// nobody has counted, in a session that has not started.
    #[test]
    fn nothing_is_said_about_the_context_until_a_request_has_been_measured() {
        assert_eq!(Session::new("none").fullness(), None);
    }

    #[test]
    fn how_full_the_context_is_comes_back_as_a_percentage() {
        let mut s = Session::new("none");
        s.measured(25_000, 100_000, false);
        assert_eq!(s.fullness(), Some(25));
    }

    /// The budget is a guess at a window nobody reports, so a request larger than it is a session
    /// about to be compacted rather than a context a hundred and forty per cent full.
    #[test]
    fn a_request_past_the_budget_reads_as_full_rather_than_more_than_full() {
        let mut s = Session::new("none");
        s.measured(140_000, 100_000, false);
        assert_eq!(s.fullness(), Some(100));
    }

    /// After a compaction nothing has been counted for the shortened conversation, and the old
    /// figure describes an exchange that is no longer being sent. Better to say nothing until the
    /// next turn counts it than to show a percentage that is no longer about anything.
    #[test]
    fn a_context_measured_at_nothing_is_a_context_nobody_has_measured() {
        let mut s = Session::new("none");
        s.measured(0, 100_000, false);
        assert_eq!(s.fullness(), None);
    }

    /// A compaction states how much of the budget it won back, which is the question somebody
    /// who has just shortened a conversation is asking. It is not a reading of how full the
    /// context is: nothing has counted the shortened conversation, so there is no percentage of
    /// occupancy to give until the next request.
    #[test]
    fn a_compacted_session_reports_what_the_compaction_won_back() {
        let mut s = Session::new("none");
        s.compacted(36_000, 100_000);
        assert_eq!(
            s.occupancy(),
            Occupancy::Compacted {
                won_back: 36_000,
                budget: 100_000
            }
        );
        assert_eq!(s.won_back(), Some(36));
        assert_eq!(s.fullness(), None);
    }

    /// A summary that saved nothing is worth no more to a reader than a server that reported
    /// nothing, and a figure of zero per cent claims a compaction achieved something measurable
    /// when the measurement is what is missing.
    #[test]
    fn a_compaction_that_won_no_room_back_states_no_figure() {
        let mut s = Session::new("none");
        s.compacted(0, 100_000);
        assert_eq!(s.won_back(), None);
    }

    /// Room is a fraction of the budget, so a count with no budget to state it against is no
    /// account of how much room was won back, exactly as it is no account of how full the
    /// context is.
    #[test]
    fn room_won_back_with_no_budget_to_state_it_against_is_no_figure() {
        let mut s = Session::new("none");
        s.compacted(36_000, 0);
        assert_eq!(s.won_back(), None);
    }

    /// What a compaction won back is a fact about the conversation it shortened, measured
    /// against the budget it was compacted at. Restated against a window adopted afterwards it
    /// is two unrelated numbers divided by each other: sixty thousand tokens won back on a
    /// two-hundred-thousand window would read as the whole of a twenty-four-thousand one.
    #[test]
    fn a_budget_adopted_after_a_compaction_leaves_what_it_won_back_alone() {
        let mut s = Session::new("none");
        s.compacted(36_000, 100_000);
        s.update_budget(24_000, true);
        assert_eq!(s.won_back(), Some(36));
    }

    /// Picking a model the listing does not describe leaves the budget where it was and stops it
    /// being a window anybody reported, so the figure has to start saying it is approximate even
    /// though the arithmetic behind it did not move.
    #[test]
    fn a_budget_that_did_not_move_can_still_stop_being_one_anybody_advertised() {
        let mut s = Session::new("none");
        s.measured(20_000, 100_000, false);

        s.update_budget(100_000, true);
        assert_eq!(
            s.occupancy(),
            Occupancy::Measured {
                used: 20_000,
                budget: 100_000,
                guessed: true,
            }
        );
    }

    #[test]
    fn updating_budget_retains_token_count_with_new_capacity() {
        let mut s = Session::new("none");
        s.measured(20_000, 24_000, true);
        assert_eq!(s.fullness(), Some(83));

        s.update_budget(100_000, false);
        assert_eq!(
            s.occupancy(),
            Occupancy::Measured {
                used: 20_000,
                budget: 100_000,
                guessed: false,
            }
        );
        assert_eq!(s.fullness(), Some(20));
    }

    /// Before the first turn there is no turn to report, and a line claiming one would be about
    /// nothing.
    #[test]
    fn a_session_that_has_not_run_a_turn_reports_none_finished() {
        assert_eq!(Session::new("none").finished, None);
    }

    /// The case this exists for: a turn whose reply asked for no tool is over, and the spinner
    /// going out was the only thing that used to say so.
    #[test]
    fn a_completed_turn_is_reported_with_what_it_cost() {
        let mut s = Session::new("none");
        s.set_input("do the thing".to_string());
        s.submit();
        s.complete("now let me look at the dispatch code", Vec::new(), 4_200);

        let finished = s.finished.expect("a finished turn");
        assert_eq!(finished.turn, 1);
        assert_eq!(finished.tokens, 4_200);
        assert!(!finished.failed());
    }

    /// VIEW-13: the row says how long the turn took, so the figure is the session's clock at the
    /// turn's end and not a placeholder.
    #[test]
    fn a_completed_turn_is_reported_with_how_long_it_took() {
        let mut s = Session::new("none");
        s.set_input("do the thing".to_string());
        s.submit();
        s.started = Some(Instant::now() - Duration::from_secs(75));
        s.complete("done", Vec::new(), 4_200);

        let finished = s.finished.expect("a finished turn");
        assert!(
            finished.took >= Duration::from_secs(75),
            "the turn's duration was lost: {:?}",
            finished.took
        );
    }

    /// A tick beside a turn that did not finish would be the wrong thing to say about it.
    #[test]
    fn a_failed_turn_is_reported_as_failed() {
        let mut s = Session::new("none");
        s.set_input("do the thing".to_string());
        s.submit();
        s.fail("the model could not be reached", went_wrong());

        let finished = s.finished.expect("a finished turn");
        assert!(finished.failed());
    }

    /// A line reporting a finished turn while the next one runs is a line about the wrong turn.
    #[test]
    fn starting_another_turn_forgets_the_last_one() {
        let mut s = Session::new("none");
        s.set_input("do the thing".to_string());
        s.submit();
        s.complete("done", Vec::new(), 100);
        assert!(s.finished.is_some());

        s.set_input("do another thing".to_string());
        s.submit();
        assert_eq!(s.finished, None, "the last turn's figures outlived it");
    }

    /// A new session has not run the old one's turns.
    #[test]
    fn clearing_a_session_forgets_the_turn_that_finished() {
        let mut s = Session::new("none");
        s.set_input("do the thing".to_string());
        s.submit();
        s.complete("done", Vec::new(), 100);
        s.clear();
        assert_eq!(s.finished, None);
    }

    /// A new session's context is empty, so the gauge from the old one would be describing a
    /// conversation that no longer exists.
    #[test]
    fn clearing_a_session_forgets_how_full_the_old_one_was() {
        let mut s = Session::new("none");
        s.measured(90_000, 100_000, false);
        s.clear();
        assert_eq!(s.occupancy(), Occupancy::Unmeasured);
        assert_eq!(s.fullness(), None);
    }

    /// Compacting is not a turn: it adds nothing to the transcript, and a turn count that moved
    /// for it would make the next turn look like the one after two.
    #[test]
    fn an_aside_works_without_becoming_a_turn() {
        let mut s = Session::new("none");
        s.begin_aside();
        assert_eq!(s.status, Status::Working);
        s.end_aside(400);

        assert_eq!(s.status, Status::Idle);
        assert_eq!(s.turns, 0);
        assert_eq!(s.tokens, 400);
        assert!(s.transcript.is_empty());
    }

    #[test]
    fn submitting_returns_the_prompt_and_records_it() {
        let mut s = session();
        for c in "explain this".chars() {
            s.type_char(c);
        }
        assert_eq!(s.submit().as_deref(), Some("explain this"));
        assert!(s.input.is_empty());
        assert_eq!(s.transcript.len(), 1);
        assert_eq!(s.transcript[0].speaker, Speaker::User);
        assert_eq!(s.status, Status::Working);
    }

    /// A loop starts by doing the thing, not by waiting to. Somebody who has just asked for
    /// something every five minutes wants to see it happen once before they decide it is right.
    #[test]
    fn the_first_tick_of_a_loop_goes_immediately() {
        let mut s = session();
        let request = crate::loops::request("5m check the deploy");

        assert_eq!(
            s.start_loop(request, Vec::new(), Vec::new(), NamesFrom::nothing())
                .as_deref(),
            Some("check the deploy")
        );
        assert_eq!(s.status, Status::Working);
        assert_eq!(
            s.transcript
                .iter()
                .filter(|entry| entry.speaker == Speaker::User)
                .count(),
            1
        );
    }

    /// Somebody pasting a screenshot into `/loop` is asking about that screenshot, so the tick they
    /// wait for carries it. Settling it here instead would leave the loop running forever on a
    /// sentence saying a picture was meant, which is the answer to nothing.
    #[test]
    fn the_first_tick_of_a_loop_carries_the_picture_pasted_into_it() {
        let mut s = session();
        for c in "/loop 15m look at ".chars() {
            s.type_char(c);
        }
        s.attach(picture(b"pixels"));
        let commanded = s.take_command();
        assert_eq!(commanded.line, "/loop 15m look at [Image #1]");

        let sent = s.start_loop(
            crate::loops::request("15m look at [Image #1]"),
            commanded.pasted,
            commanded.attached,
            NamesFrom::nothing(),
        );

        assert_eq!(sent.as_deref(), Some("look at [Image #1]"));
        assert_eq!(
            s.sent_pasted().len(),
            1,
            "the first tick went without the picture"
        );
        assert_eq!(s.sent_pasted()[0].bytes, b"pixels".to_vec());
        assert!(
            s.transcript
                .iter()
                .any(|entry| entry.text == t!(paste_with_the_first_tick)),
            "nothing said which tick the picture goes with"
        );
    }

    /// Every tick after it sends the marker put back to words. Sending the picture each time would
    /// pay for the same screenshot every interval for as long as the loop runs, and sending the
    /// marker with nothing behind it would point at something that tick was never given.
    #[test]
    fn a_later_tick_of_a_loop_says_the_picture_went_with_the_first() {
        let mut s = session();
        for c in "/loop 15m look at ".chars() {
            s.type_char(c);
        }
        s.attach(picture(b"pixels"));
        let commanded = s.take_command();
        s.start_loop(
            crate::loops::request("15m look at [Image #1]"),
            commanded.pasted,
            commanded.attached,
            NamesFrom::nothing(),
        );
        s.complete("the first answer", Vec::new(), 0);
        s.loop_turn_ended(None);

        assert_eq!(
            s.dispatch_tick().as_deref(),
            Some(
                "look at ([Image #1] was pasted here, but it cannot be shown to you: a picture \
                 goes with the first tick of a loop, and this is a later one. Ask for it again if \
                 you need to see it.)"
            )
        );
        assert!(
            s.sent_pasted().is_empty(),
            "a later tick carried the picture again"
        );
    }

    /// A dropped file goes with the first tick and its name with every tick after it, which is the
    /// difference from a picture: a name is something a turn can act on, so nothing has to be said
    /// about the later ticks losing anything.
    ///
    /// Driven through a real drop rather than a hand-built record, because the name is the thing
    /// under test and only a drop against a real file produces one.
    #[test]
    fn a_later_tick_of_a_loop_names_the_file_the_first_one_carried() {
        let directory = crate::testutil::scratch_dir("bravebot-state-loop-drop");
        let _ = std::fs::remove_dir_all(&directory);
        std::fs::create_dir_all(&directory).expect("scratch");
        std::fs::write(directory.join("shot.png"), [0x89u8, 0x50]).expect("write");

        let mut s = session().in_workspace(&directory);
        for c in "/loop 15m look at ".chars() {
            s.type_char(c);
        }
        s.drop_files(&directory.join("shot.png").to_string_lossy());
        let commanded = s.take_command();
        let sent = s.start_loop(
            crate::loops::request("15m look at [Image #1]"),
            commanded.pasted,
            commanded.attached,
            NamesFrom::nothing(),
        );

        assert_eq!(sent.as_deref(), Some("look at [Image #1]"));
        assert_eq!(
            s.sent_attachments().len(),
            1,
            "the first tick went without the file"
        );
        assert_eq!(s.sent_attachments()[0].name, "shot.png");

        s.complete("the first answer", Vec::new(), 0);
        s.loop_turn_ended(None);

        assert_eq!(s.dispatch_tick().as_deref(), Some("look at shot.png"));
        assert!(
            s.sent_attachments().is_empty(),
            "a later tick carried the file again"
        );

        let _ = std::fs::remove_dir_all(&directory);
    }

    /// A watch a turn arranged sends nothing now. The turn asking for it has just taken the look
    /// it is reporting, so a tick dispatched here would send the line again before the person has
    /// read the answer, and the second answer would describe the same look.
    #[test]
    fn a_watch_a_turn_arranged_sends_nothing_until_the_wait_is_up() {
        let mut s = session();
        s.watch_again(
            "tell me when a.txt changes",
            crate::loops::Wakeup::asked(900, false),
        );

        let running = s.looping().expect("a loop");
        assert_eq!(running.prompt(), "tell me when a.txt changes");
        assert!(!running.due(Instant::now()), "a tick was due at once");
        assert_eq!(s.status, Status::Idle);
        assert_eq!(
            s.transcript
                .iter()
                .filter(|entry| entry.speaker == Speaker::User)
                .count(),
            0,
            "a line was sent before the wait was up"
        );
    }

    /// A goal is the one thing a session is working towards, and a session does one thing at a
    /// time. A person's own `/loop` may replace a goal, because they are there to mean it; a watch
    /// nobody typed dropping the condition the work is judged against is not the same trade.
    #[test]
    fn a_watch_a_turn_arranged_does_not_replace_a_goal() {
        let mut s = session();
        s.start_goal("cargo test exits 0".to_string());
        s.watch_again(
            "tell me when a.txt changes",
            crate::loops::Wakeup::asked(900, false),
        );

        assert!(s.looping().is_none(), "a turn started a loop under a goal");
        assert_eq!(
            s.goal().map(crate::goals::Running::condition),
            Some("cargo test exits 0")
        );
    }

    /// Clamping an interval quietly leaves somebody believing they are watching something far
    /// more closely than they are, so the number they get is said where they are reading.
    #[test]
    fn an_interval_outside_the_bounds_is_reported_as_the_one_that_will_happen() {
        for (typed, said) in [
            ("1s watch", t!(loop_interval_raised, every = "5s")),
            ("8d watch", t!(loop_interval_capped, every = "7d")),
        ] {
            let mut s = session();
            s.start_loop(
                crate::loops::request(typed),
                Vec::new(),
                Vec::new(),
                NamesFrom::nothing(),
            );

            assert!(
                s.transcript.iter().any(|entry| entry.text == said),
                "`/loop {typed}` did not say the interval it got: {:?}",
                s.transcript
                    .iter()
                    .map(|entry| entry.text.as_str())
                    .collect::<Vec<_>>()
            );
        }
    }

    /// A tick comes from a timer, and a command comes from a key press. So a loop over a line
    /// that reads like a command sends the characters, and this program acts on none of them.
    #[test]
    fn a_loop_whose_prompt_looks_like_a_command_still_sends_it_as_a_prompt() {
        let mut s = session();
        let request = crate::loops::request("5m /status");

        assert_eq!(
            s.start_loop(request, Vec::new(), Vec::new(), NamesFrom::nothing())
                .as_deref(),
            Some("/status")
        );
        assert_eq!(s.looping().expect("a loop").prompt(), "/status");
    }

    /// The first tick goes out as `start_loop`'s return value; every later one goes out of
    /// `loop_tick`. A later tick of a loop over `/exit` is still the seven characters sent to the
    /// planner: the session does not quit, a turn begins, and nothing is left waiting as a command.
    #[test]
    fn a_later_tick_of_a_loop_over_a_command_is_sent_as_a_prompt_and_runs_nothing() {
        let mut s = session();
        s.start_loop(
            crate::loops::request("5m /exit"),
            Vec::new(),
            Vec::new(),
            NamesFrom::nothing(),
        );
        s.complete("done", Vec::new(), 0);
        s.loop_turn_ended(None);

        let later = Instant::now() + Duration::from_secs(5 * 60 + 1);
        assert_eq!(s.loop_tick_at(later).as_deref(), Some("/exit"));

        assert!(!s.is_quitting(), "a tick ran the command it spelled");
        assert_eq!(s.status, Status::Working, "the tick did not begin a turn");
        assert!(
            s.take_queued_command().is_none(),
            "a tick was left waiting as a command"
        );
    }

    /// The line goes once, no earlier than the delay, as the prompt typed and never as a command, and
    /// nothing is scheduled afterwards. Wrong implementations send at once, send before the delay is
    /// up, run `/exit` as a command, or leave a loop behind that sends it again.
    #[test]
    fn an_after_line_is_sent_once_when_its_delay_is_up_and_leaves_no_schedule() {
        let mut s = session();
        s.start_after(
            match crate::loops::parse_after("5m /exit") {
                crate::loops::Delayed::Start(request) => request,
                _ => panic!("unread"),
            },
            Instant::now(),
            NamesFrom::nothing(),
        );
        assert_eq!(s.status, Status::Idle, "a turn started at once");
        assert!(s.looping().is_some());

        let early = Instant::now() + Duration::from_secs(5 * 60 - 5);
        assert_eq!(s.loop_tick_at(early), None, "sent before the delay");

        let due = Instant::now() + Duration::from_secs(5 * 60 + 1);
        assert_eq!(s.loop_tick_at(due).as_deref(), Some("/exit"));
        assert!(!s.is_quitting(), "the line ran as a command");

        s.complete("done", Vec::new(), 0);
        s.loop_turn_ended(None);
        assert!(s.looping().is_none(), "a schedule was left behind");
        let much_later = Instant::now() + Duration::from_secs(3 * 60 * 60);
        assert_eq!(s.loop_tick_at(much_later), None, "it was sent again");
    }

    /// A prompt typed while one is waiting is not what it waits for, and does not use it up.
    #[test]
    fn a_prompt_typed_while_an_after_line_waits_does_not_use_it_up() {
        let mut s = session();
        s.start_after(
            match crate::loops::parse_after("5m later") {
                crate::loops::Delayed::Start(request) => request,
                _ => panic!("unread"),
            },
            Instant::now(),
            NamesFrom::nothing(),
        );
        s.begin_turn(
            "now".to_string(),
            (Vec::new(), Vec::new()),
            Vec::new(),
            NamesFrom::nothing(),
        );
        s.complete("done", Vec::new(), 0);
        s.loop_turn_ended(None);
        assert!(s.looping().is_some(), "an unrelated turn ended it");
    }

    /// What a watch is armed with, for the tests below: a look that saw something, so the watch
    /// has a first token to compare a later one against.
    fn saw(token: &str) -> watch::Looked {
        watch::Looked::Saw(token.to_string())
    }

    /// The working directory the watches below are armed under. What it is does not matter here:
    /// whether a later look is still taken in it is the workspace's question, and the looks in
    /// these tests are stubs.
    const ARMED_IN: &str = "/work";

    /// The whole of what this feature is for. Nothing is running, nobody typed anything, and a
    /// file that moved still begins a turn.
    #[test]
    fn a_change_begins_a_turn_with_no_turn_running_to_notice_it() {
        let mut s = session();
        s.arm_watch("notes.md", ARMED_IN, saw("first"));

        let later = Instant::now() + Duration::from_secs(6);
        let prompt = s
            .watch_fired(later, |_, _| saw("second"))
            .expect("a change with nothing running did not begin a turn");

        assert!(prompt.contains("notes.md"), "{prompt}");
        assert_eq!(s.status, Status::Working);
    }

    /// The injection regression test, at the level a fire actually reaches the conversation: the
    /// line goes into the transcript in the user's own role, which is the one position nothing
    /// can label, so it carries the driver's sentence and nothing off the filesystem.
    #[test]
    fn a_fires_prompt_carries_the_watch_and_the_path_and_nothing_else() {
        let mut s = session();
        s.arm_watch("notes.md", ARMED_IN, saw("first"));

        let later = Instant::now() + Duration::from_secs(6);
        let prompt = s.watch_fired(later, |_, _| saw("second")).expect("a fire");

        assert_eq!(prompt, watch::fired(1, "notes.md", watch::Change::Written));
        let sent = s
            .transcript
            .iter()
            .find(|entry| entry.speaker == Speaker::User)
            .expect("the fire's prompt is in the transcript");
        assert_eq!(sent.text, prompt);
    }

    /// A file removed, and a path with nothing at it that gets one, each begin a turn that says
    /// which, in a sentence the driver wrote.
    #[test]
    fn a_removal_and_an_appearance_are_each_reported_as_what_they_were() {
        let later = Instant::now() + Duration::from_secs(6);

        let mut s = session();
        s.arm_watch("notes.md", ARMED_IN, saw("first"));
        let prompt = s
            .watch_fired(later, |_, _| watch::Looked::Absent)
            .expect("a removal did not fire");
        assert_eq!(prompt, watch::fired(1, "notes.md", watch::Change::Removed));
        assert!(
            s.transcript
                .iter()
                .any(|entry| entry.text == t!(watch_fired_removed, number = 1, path = "notes.md"))
        );

        let mut s = session();
        s.arm_watch("new.md", ARMED_IN, watch::Looked::Absent);
        assert!(s.watch_fired(later, |_, _| watch::Looked::Absent).is_none());
        let prompt = s
            .watch_fired(later + Duration::from_secs(6), |_, _| saw("created"))
            .expect("an appearance did not fire");
        assert_eq!(prompt, watch::fired(1, "new.md", watch::Change::Appeared));
    }

    /// A person with several watches armed reads an announcement against the number they end a
    /// watch by and the file they asked about, so it names the watch that moved, which here is
    /// neither the first armed nor the last.
    #[test]
    fn a_fire_announces_the_watch_it_came_from() {
        let later = Instant::now() + Duration::from_secs(6);
        let announced =
            |s: &Session, line: &str| s.transcript.iter().any(|entry| entry.text == line);
        let armed = |second: watch::Looked| {
            let mut s = session();
            s.arm_watch("first.md", ARMED_IN, saw("one"));
            s.arm_watch("second.md", ARMED_IN, second);
            s.arm_watch("third.md", ARMED_IN, saw("one"));
            s
        };
        let looking = |second: watch::Looked| {
            move |path: &str, _: &std::path::Path| {
                if path == "second.md" {
                    second.clone()
                } else {
                    saw("one")
                }
            }
        };

        let mut s = armed(saw("one"));
        s.watch_fired(later, looking(saw("two")))
            .expect("a change did not fire");
        assert!(
            announced(&s, &t!(watch_fired, number = 2, path = "second.md")),
            "a write was not announced as the second watch's"
        );

        let mut s = armed(watch::Looked::Absent);
        assert!(
            s.watch_fired(later, looking(watch::Looked::Absent))
                .is_none()
        );
        s.watch_fired(later + Duration::from_secs(6), looking(saw("created")))
            .expect("an appearance did not fire");
        assert!(
            announced(
                &s,
                &t!(watch_fired_appeared, number = 2, path = "second.md")
            ),
            "an appearance was not announced as the second watch's"
        );
    }

    /// A filesystem event is not a licence to interrupt: the person is still the one using this
    /// session, and what they queued was typed before the file moved.
    #[test]
    fn a_fire_waits_for_the_turn_in_flight_and_for_what_is_queued() {
        let mut s = session();
        s.arm_watch("notes.md", ARMED_IN, saw("first"));
        let later = Instant::now() + Duration::from_secs(6);

        for c in "their own question".chars() {
            s.type_char(c);
        }
        s.submit();
        assert!(
            s.watch_fired(later, |_, _| saw("second")).is_none(),
            "a fire interrupted a running turn"
        );

        for c in "and another".chars() {
            s.type_char(c);
        }
        s.queue();
        s.complete("done", Vec::new(), 0);
        assert!(
            s.watch_fired(later, |_, _| saw("second")).is_none(),
            "a fire jumped the queue"
        );
    }

    /// A turn that silently took somebody's loop off would be ending work they are waiting on in
    /// order to watch a file, so the watch is what gives way and the turn is told why.
    #[test]
    fn a_watch_asked_for_under_a_loop_or_a_goal_is_refused_and_says_why() {
        let mut under_a_loop = session();
        under_a_loop.start_loop(
            crate::loops::request("5m watch"),
            Vec::new(),
            Vec::new(),
            NamesFrom::nothing(),
        );
        under_a_loop.arm_watch("notes.md", ARMED_IN, saw("first"));
        assert!(under_a_loop.watches().is_empty());
        assert!(
            under_a_loop
                .transcript
                .iter()
                .any(|entry| entry.text == t!(watch_not_armed_under_a_loop)),
            "the turn was not told why"
        );

        let mut under_a_goal = session();
        under_a_goal.start_goal("cargo test exits 0".to_string());
        under_a_goal.arm_watch("notes.md", ARMED_IN, saw("first"));
        assert!(under_a_goal.watches().is_empty());
        assert!(
            under_a_goal
                .transcript
                .iter()
                .any(|entry| entry.text == t!(watch_not_armed_under_a_goal)),
            "the turn was not told why"
        );
    }

    /// A person typing `/loop` or setting a goal is present and means it, so their request stands
    /// and the watches end saying so. A watch that ended in silence is indistinguishable from one
    /// that is live and has seen nothing.
    #[test]
    fn a_person_starting_a_loop_or_a_goal_is_told_the_watches_have_ended() {
        for start in [
            &mut (|s: &mut Session| {
                s.start_loop(
                    crate::loops::request("5m watch"),
                    Vec::new(),
                    Vec::new(),
                    NamesFrom::nothing(),
                );
            }) as &mut dyn FnMut(&mut Session),
            &mut |s: &mut Session| s.start_goal("cargo test exits 0".to_string()),
        ] {
            let mut s = session();
            s.arm_watch("notes.md", ARMED_IN, saw("first"));
            assert_eq!(s.watches().len(), 1);

            start(&mut s);
            assert!(s.watches().is_empty(), "a watch outlived the other kind");
            assert!(
                s.transcript
                    .iter()
                    .any(|entry| entry.text == t!(watches_replaced, count = 1)),
                "the watches ended in silence"
            );
        }
    }

    /// A turn asking for a later look while a watch is live would be replacing the standing
    /// answer with the repeating one, which is the trade the person made when they asked to be
    /// told about the file rather than asked again.
    #[test]
    fn a_later_look_a_turn_asked_for_is_refused_while_a_watch_is_live() {
        let mut s = session();
        s.arm_watch("notes.md", ARMED_IN, saw("first"));
        s.watch_again(
            "tell me when notes.md changes",
            crate::loops::Wakeup::asked(900, false),
        );

        assert!(s.looping().is_none(), "a turn started a loop under a watch");
        assert_eq!(s.watches().len(), 1);
        assert!(
            s.transcript
                .iter()
                .any(|entry| entry.text == t!(loop_not_armed_under_a_watch)),
            "the turn was not told why"
        );
    }

    /// A turn that may not arm one is told which of the reasons it is, because that is what it
    /// has to say to the person.
    #[test]
    fn what_a_turn_is_told_about_arming_is_read_off_the_session() {
        use watch::Arming;

        let mut s = session();
        assert_eq!(s.arming(), Arming::Allowed { free: 8 });

        s.arm_watch("notes.md", ARMED_IN, saw("first"));
        assert_eq!(s.arming(), Arming::Allowed { free: 7 });

        let mut looping = session();
        looping.start_loop(
            crate::loops::request("5m watch"),
            Vec::new(),
            Vec::new(),
            NamesFrom::nothing(),
        );
        assert_eq!(looping.arming(), Arming::UnderALoop);

        let mut goal = session();
        goal.start_goal("cargo test exits 0".to_string());
        assert_eq!(goal.arming(), Arming::UnderAGoal);
    }

    /// The ninth is refused rather than dropping one, and the session says so where the turn will
    /// read it.
    #[test]
    fn a_session_holding_as_many_watches_as_it_keeps_reports_itself_full() {
        use watch::Arming;

        let mut s = session();
        for n in 0..watch::MAX_LIVE {
            s.arm_watch(&format!("{n}.md"), ARMED_IN, saw("first"));
        }
        assert_eq!(s.arming(), Arming::Full);

        s.arm_watch("ninth.md", ARMED_IN, saw("first"));
        assert_eq!(s.watches().len(), watch::MAX_LIVE);
        assert!(
            s.transcript
                .iter()
                .any(|entry| entry.text == t!(watch_not_armed_full, count = watch::MAX_LIVE)),
            "a refused ninth watch said nothing"
        );
    }

    /// A path the session cannot reach is not armed, and the turn is told rather than left
    /// believing a watch exists.
    #[test]
    fn a_path_that_cannot_be_looked_at_is_refused_and_said_so() {
        let mut s = session();
        s.arm_watch("gone.md", ARMED_IN, watch::Looked::OutOfReach);
        assert!(s.watches().is_empty());
        assert!(
            s.transcript
                .iter()
                .any(|entry| entry.text == t!(watch_not_armed_unreadable, path = "gone.md")),
            "a refused watch said nothing"
        );
    }

    /// A watch the person typed is the same watch a turn arms: its fire is the driver's sentence
    /// and begins a turn.
    #[test]
    fn a_person_arms_a_watch_and_it_fires_like_any_other() {
        let mut s = session();
        s.arm_watch_by_person("notes.md", ARMED_IN, saw("first"));
        assert!(
            s.transcript
                .iter()
                .any(|entry| entry.text == t!(watch_armed, number = 1, path = "notes.md")),
            "arming said nothing"
        );
        assert!(s.watches()[0].armed_by_the_person());

        let later = Instant::now() + Duration::from_secs(6);
        let prompt = s
            .watch_fired(later, |_, _| saw("second"))
            .expect("a change to a watch the person armed did not begin a turn");
        assert_eq!(prompt, watch::fired(1, "notes.md", watch::Change::Written));
    }

    /// The loop or goal is the person's own, so their watch gives way rather than ending it in
    /// silence, and the note names the command that clears it.
    #[test]
    fn a_person_cannot_arm_a_watch_under_a_loop_or_a_goal_and_is_told_how_to_clear_it() {
        let mut under_a_loop = session();
        under_a_loop.start_loop(
            crate::loops::request("5m watch"),
            Vec::new(),
            Vec::new(),
            NamesFrom::nothing(),
        );
        under_a_loop.arm_watch_by_person("notes.md", ARMED_IN, saw("first"));
        assert!(under_a_loop.watches().is_empty());
        assert!(under_a_loop.looping().is_some(), "the person's loop ended");
        let said = t!(watch_refused_under_a_loop);
        assert!(said.contains("/loop stop"), "{said}");
        assert!(
            under_a_loop
                .transcript
                .iter()
                .any(|entry| entry.text == said),
            "the person was not told why"
        );

        let mut under_a_goal = session();
        under_a_goal.start_goal("cargo test exits 0".to_string());
        under_a_goal.arm_watch_by_person("notes.md", ARMED_IN, saw("first"));
        assert!(under_a_goal.watches().is_empty());
        assert!(under_a_goal.goal.is_some(), "the person's goal ended");
        let said = t!(watch_refused_under_a_goal);
        assert!(said.contains("/goal clear"), "{said}");
        assert!(
            under_a_goal
                .transcript
                .iter()
                .any(|entry| entry.text == said),
            "the person was not told why"
        );
    }

    /// The cap holds for the person as for a turn.
    #[test]
    fn a_person_arming_a_ninth_watch_is_refused() {
        let mut s = session();
        for n in 0..watch::MAX_LIVE {
            s.arm_watch_by_person(&format!("{n}.md"), ARMED_IN, saw("first"));
        }
        assert_eq!(s.watches().len(), watch::MAX_LIVE);

        s.arm_watch_by_person("ninth.md", ARMED_IN, saw("first"));
        assert_eq!(s.watches().len(), watch::MAX_LIVE);
        assert!(
            s.transcript
                .iter()
                .any(|entry| entry.text == t!(watch_not_armed_full, count = watch::MAX_LIVE)),
            "a refused ninth watch said nothing"
        );
    }

    /// A typed path the session cannot reach is not armed, and the sentence is about the path the
    /// person typed rather than a turn's request.
    #[test]
    fn a_path_the_person_cannot_reach_is_refused_and_said_so() {
        let mut s = session();
        s.arm_watch_by_person("/elsewhere/gone.md", ARMED_IN, watch::Looked::OutOfReach);
        assert!(s.watches().is_empty());
        assert!(
            s.transcript.iter().any(
                |entry| entry.text == t!(watch_refused_unreadable, path = "/elsewhere/gone.md")
            ),
            "a refused watch said nothing"
        );
    }

    /// A watch that outlived its session would start sending prompts at somebody who opened a
    /// conversation to read it, about a file that moved while nobody was here.
    ///
    /// It ends saying so, for the reason every other ending does: a watch that ended in silence
    /// is indistinguishable from one that is live and has seen nothing. The line is looked for in
    /// the transcript the clear left behind, since that is where a person reads it: one added
    /// before the transcript was emptied would be gone by the time anybody could see it.
    #[test]
    fn clearing_a_session_ends_every_watch() {
        let mut s = session();
        s.arm_watch("notes.md", ARMED_IN, saw("first"));
        s.arm_watch("plan.md", ARMED_IN, saw("first"));
        s.clear();
        assert!(s.watches().is_empty());
        assert!(
            s.transcript
                .iter()
                .any(|entry| entry.text == t!(watches_cleared, count = 2)),
            "the watches ended in silence"
        );
    }

    /// A person who never armed one is not told about a feature every time they type /clear.
    #[test]
    fn clearing_a_session_watching_nothing_says_nothing_about_watches() {
        let mut s = session();
        s.clear();
        assert!(
            s.transcript.is_empty(),
            "a session watching nothing said something about watches"
        );
    }

    /// A number a person read off the screen ends the watch it named and leaves the others.
    #[test]
    fn a_watch_is_ended_by_the_number_the_report_gave_it() {
        let mut s = session();
        s.arm_watch("a.md", ARMED_IN, saw("first"));
        s.arm_watch("b.md", ARMED_IN, saw("first"));

        assert!(s.stop_watch(1));
        assert_eq!(
            s.watches().iter().map(|w| w.path()).collect::<Vec<_>>(),
            vec!["b.md"]
        );
        assert!(
            s.transcript
                .iter()
                .any(|entry| entry.text == t!(watch_stopped, number = 1)),
            "the watch ended in silence"
        );
        assert!(!s.stop_watch(1), "a watch that had ended was ended again");
        assert!(
            s.transcript
                .iter()
                .any(|entry| entry.text == t!(watch_no_such, number = 1)),
            "a number naming nothing said nothing"
        );
    }

    /// Stopping the turn a fire started is the most exact way anybody has to say which watch they
    /// have finished with, since they are reading its prompt when they press the key.
    #[test]
    fn stopping_a_fires_turn_ends_the_watch_that_fired() {
        let mut s = session();
        s.arm_watch("notes.md", ARMED_IN, saw("first"));
        s.watch_fired(Instant::now() + Duration::from_secs(6), |_, _| {
            saw("second")
        })
        .expect("a fire");

        assert!(s.watch_is_firing());
        assert!(s.stop_firing_watch());
        assert!(s.watches().is_empty());
        assert!(
            s.transcript
                .iter()
                .any(|entry| entry.text == t!(watch_stopped_with_its_turn, number = 1)),
            "the watch ended in silence"
        );
    }

    /// LAYER-6: the terminal can say which watch the turn it starts is the fire of, which is what
    /// the turn's prompt is recorded with, and says none for a turn a person typed.
    #[test]
    fn the_watch_a_fire_belongs_to_is_known_for_the_tag() {
        let mut s = session();
        s.arm_watch("notes.md", ARMED_IN, saw("first"));
        assert_eq!(s.firing_watch(), None);
        s.watch_fired(Instant::now() + Duration::from_secs(6), |_, _| {
            saw("second")
        })
        .expect("a fire");
        assert_eq!(s.firing_watch(), Some((1, "notes.md".to_string())));
    }

    /// A turn that was not a fire ends no watch: that press is a person steering their own work.
    #[test]
    fn stopping_a_turn_that_was_not_a_fire_ends_no_watch() {
        let mut s = session();
        s.arm_watch("notes.md", ARMED_IN, saw("first"));
        s.set_input("their own question".to_string());
        s.submit();

        assert!(!s.watch_is_firing());
        assert!(!s.stop_firing_watch());
        assert_eq!(s.watches().len(), 1);
    }

    /// A watch that ended in silence is indistinguishable from one that is live and has seen
    /// nothing, and the difference between those two is the whole of what a person armed it to
    /// learn.
    #[test]
    fn a_watch_that_ends_itself_says_which_of_the_two_endings_it_was() {
        let mut aged = session();
        aged.arm_watch("notes.md", ARMED_IN, saw("first"));
        aged.watch_fired(
            Instant::now() + Duration::from_secs(8 * 24 * 60 * 60),
            |_, _| saw("first"),
        );
        assert!(aged.watches().is_empty());
        assert!(
            aged.transcript
                .iter()
                .any(|entry| entry.text == t!(watch_aged_out, number = 1))
        );

        let mut gone = session();
        gone.arm_watch("notes.md", ARMED_IN, saw("first"));
        gone.watch_fired(Instant::now() + Duration::from_secs(6), |_, _| {
            watch::Looked::OutOfReach
        });
        assert!(gone.watches().is_empty());
        assert!(
            gone.transcript
                .iter()
                .any(|entry| entry.text == t!(watch_out_of_reach, number = 1))
        );
    }

    /// A session with no live watch says so when asked, rather than answering with nothing: the
    /// question is whether anything is going to happen without anybody typing.
    #[test]
    fn a_session_with_no_watch_says_so_when_asked() {
        let mut s = session();
        s.report_watches();
        assert!(
            s.transcript
                .iter()
                .any(|entry| entry.text == t!(watch_none))
        );
    }

    /// `/watch` lists a watch the person armed as theirs, since no turn armed it and "armed by
    /// turn 0" names a turn that never ran (FSWATCH-10).
    #[test]
    fn a_watch_the_person_armed_is_listed_as_armed_by_them() {
        let mut s = session();
        s.arm_watch_by_person("notes.md", ARMED_IN, saw("first"));
        s.report_watches();
        let listed = s
            .transcript
            .iter()
            .find(|entry| entry.text.starts_with("watch 1: notes.md"))
            .expect("the watch is listed");
        assert!(listed.text.contains("armed by you"), "{:?}", listed.text);
        assert!(!listed.text.contains("turn"), "{:?}", listed.text);
    }

    /// `/init`'s prompt is the driver's, said once for the turn that sends it and not for the next.
    #[test]
    fn the_init_prompt_is_the_drivers_for_one_turn_only() {
        let root = crate::testutil::scratch_dir("init-prompt-pending");
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let mut s = Session::new("none").in_workspace(&root);
        assert!(!s.take_driver_prompt());
        assert!(s.start_init().is_some());
        assert!(s.take_driver_prompt());
        assert!(!s.take_driver_prompt());
        let _ = std::fs::remove_dir_all(&root);
    }

    /// `/changelog` names the notes for the version that runs, with each link written as its text.
    /// Notes with their addresses left in, or under another version's name, would be read as what
    /// this build changed.
    #[test]
    fn the_changelog_is_headed_by_the_running_version_and_has_its_links_written_as_text() {
        let mut s = session();
        s.report_changelog(
            "0.17.0",
            Some(crate::help_command::Release {
                version: "0.17.0",
                notes: " - Fixed a hang. ([#2122](https://github.com/brave/bravebot/issues/2122))",
            }),
        );
        assert_eq!(
            s.transcript.last().expect("the notes").text,
            format!(
                "{}\n - Fixed a hang. (#2122)",
                t!(changelog_heading, version = "0.17.0")
            )
        );
    }

    /// A build whose version has no notes shows the newest release's and says so. Headed as the
    /// running version's, they would be taken for what this build changed.
    #[test]
    fn the_changelog_of_a_build_with_no_notes_of_its_own_says_whose_notes_it_shows() {
        let mut s = session();
        s.report_changelog(
            "0.18.0",
            Some(crate::help_command::Release {
                version: "0.17.0",
                notes: " - Fixed a hang.",
            }),
        );
        assert!(s.transcript.last().expect("the notes").text.starts_with(
            &t!(changelog_newest, running = "0.18.0", version = "0.17.0").to_string()
        ));
    }

    /// A build that carries no release says so rather than drawing an empty heading.
    #[test]
    fn a_changelog_with_no_release_says_so() {
        let mut s = session();
        s.report_changelog("0.17.0", None);
        assert_eq!(
            s.transcript.last().expect("a note").text,
            t!(changelog_none)
        );
    }

    fn a_request() -> bravebot_agent::request_view::RequestView {
        use bravebot_agent::request_view::{Provenance, RequestView, Span};
        RequestView {
            model: "m".to_string(),
            spans: vec![
                Span {
                    role: "user",
                    provenance: Provenance::Typed,
                    text: "read it".to_string(),
                },
                Span {
                    role: "tool",
                    provenance: Provenance::Reference("ref:1".to_string()),
                    text: "ref:1 stands for a file".to_string(),
                },
            ],
            tools: vec!["read_file".to_string()],
            tools_bytes: 0,
        }
    }

    /// Nothing built means nothing to open, and the person is told so rather than shown an empty
    /// view that reads as a request with nothing in it.
    #[test]
    fn the_request_view_before_any_request_says_so_and_opens_nothing() {
        let mut s = session();
        s.show_request();
        assert!(s.scroller().is_none());
        assert!(!s.viewing_request());
        assert!(
            s.transcript
                .iter()
                .any(|entry| entry.text == t!(request_none_yet))
        );
    }

    /// The view is of the latest request, and closing it puts the transcript back where it was.
    #[test]
    fn the_request_view_opens_on_the_last_request_and_closing_restores_the_transcript() {
        let mut s = session();
        s.note_layout(Laid {
            width: 80,
            height: 10,
            rows: 100,
            ..Laid::default()
        });
        s.scroll = 7;
        let laid = s.laid.clone();
        let mut older = a_request();
        older.model = "older".to_string();
        s.set_last_request(older);
        s.set_last_request(a_request());

        s.show_request();
        assert!(s.viewing_request());
        assert_eq!(
            s.scroller()
                .and_then(|scroller| scroller.request.as_deref()),
            Some(&a_request()),
            "the view is not of the latest request"
        );

        s.close_scroller();
        assert!(s.scroller().is_none());
        assert_eq!(s.scroll, 7, "the transcript was left somewhere else");
        assert_eq!(s.laid, laid);
    }

    /// A cleared conversation has sent nothing, so `/request` has nothing of the old one to show.
    #[test]
    fn clearing_the_conversation_forgets_the_request_it_sent() {
        let mut s = session();
        s.set_last_request(a_request());

        s.clear();
        s.show_request();

        assert!(
            !s.viewing_request(),
            "the cleared conversation's request opened"
        );
    }

    fn reported_checkouts(
        checkouts: &[bravebot_agent::workspace::SessionCheckout],
        pushed: impl Fn(&bravebot_agent::workspace::SessionCheckout) -> crate::checkouts_command::Pushed,
    ) -> Vec<String> {
        let mut s = session();
        let before = s.transcript.len();
        s.report_checkouts(checkouts, pushed);
        s.transcript[before..]
            .iter()
            .map(|entry| entry.text.clone())
            .collect()
    }

    /// CHECKOUT-16. Each checkout no record lists is named with its own path and the sentence that
    /// another session may be using it, and none is named where there are none.
    #[test]
    fn a_checkout_no_record_lists_is_named_with_its_path() {
        let mut s = session();
        let before = s.transcript.len();
        s.report_unlisted_checkouts(&[]);
        assert_eq!(s.transcript.len(), before, "a note with nothing to name");

        s.report_unlisted_checkouts(&[
            ("c2".to_string(), "/state/checkouts/work/c2".into()),
            ("c10".to_string(), "/state/checkouts/work/c10".into()),
        ]);
        let said: Vec<&str> = s.transcript[before..]
            .iter()
            .map(|entry| entry.text.as_str())
            .collect();
        assert_eq!(
            said,
            [
                t!(
                    checkouts_unlisted,
                    id = "c2",
                    path = "/state/checkouts/work/c2"
                )
                .to_string(),
                t!(
                    checkouts_unlisted,
                    id = "c10",
                    path = "/state/checkouts/work/c10"
                )
                .to_string(),
            ]
        );
    }

    /// CHECKOUT-15. Each checkout is listed with what the record shows done in it, and with the
    /// warning that its status was not read wherever something was.
    #[test]
    fn the_checkouts_report_names_what_was_done_in_each() {
        use crate::checkouts_command::Pushed;
        use bravebot_agent::workspace::{Candidates, SessionCheckout};
        assert_eq!(
            reported_checkouts(&[], |_| Pushed::Unread),
            [t!(checkouts_none)]
        );

        let idle = SessionCheckout {
            applied: false,
            id: "c1".into(),
            path: "/state/checkouts/work/c1".into(),
            repository: "/work/.git".into(),
            commit: "0123456789abcdef0123456789abcdef01234567".into(),
            delegate: bravebot_core::delegate::DelegateId::nth(1),
            worked_in: false,
            candidates: Candidates::default(),
            size: None,
        };
        let written = SessionCheckout {
            applied: false,
            id: "c2".into(),
            path: "/state/checkouts/work/c2".into(),
            worked_in: true,
            candidates: Candidates {
                named: (0..22).map(|n| format!("src/{n:02}.rs")).collect(),
                referenced: 3,
            },
            ..idle.clone()
        };
        let ran = SessionCheckout {
            applied: false,
            id: "c3".into(),
            path: "/state/checkouts/work/c3".into(),
            worked_in: true,
            ..idle.clone()
        };
        let mut twenty: Vec<String> = (0..20).map(|n| format!("src/{n:02}.rs")).collect();
        twenty.push(t!(checkouts_more, count = 2).to_string());
        let listed = |id: &str| {
            t!(
                checkouts_listed,
                id = id,
                path = format!("/state/checkouts/work/{id}"),
                commit = "0123456789",
                delegate = "d1"
            )
            .to_string()
        };
        let unknown = |id: &str| {
            [
                t!(checkouts_size_unmeasured, id = id).to_string(),
                t!(checkouts_head_unread, id = id).to_string(),
            ]
        };
        assert_eq!(
            reported_checkouts(&[idle, written, ran], |_| Pushed::Unread),
            [
                vec![listed("c1")],
                unknown("c1").to_vec(),
                vec![t!(checkouts_nothing_done, id = "c1").to_string()],
                vec![listed("c2")],
                unknown("c2").to_vec(),
                vec![
                    t!(checkouts_written, id = "c2", paths = twenty.join(", ")).to_string(),
                    t!(checkouts_referenced, id = "c2", count = 3).to_string(),
                    t!(checkouts_unread, id = "c2").to_string(),
                ],
                vec![listed("c3")],
                unknown("c3").to_vec(),
                vec![t!(checkouts_unread, id = "c3").to_string()],
            ]
            .concat()
        );
    }

    /// CHECKOUT-15. Each checkout in the list says what it took on disk, in megabytes or
    /// gigabytes and as a lower bound where measuring stopped, and whether a remote branch is at
    /// its commit.
    #[test]
    fn the_checkouts_report_says_what_each_takes_and_whether_it_is_pushed() {
        use crate::checkouts_command::Pushed;
        use bravebot_agent::git::checkout::Size;
        use bravebot_agent::workspace::SessionCheckout;
        const MEGABYTE: u64 = 1024 * 1024;
        let checkout = |id: &str, size: Option<Size>| SessionCheckout {
            applied: false,
            id: id.into(),
            path: format!("/state/checkouts/work/{id}").into(),
            repository: "/work/.git".into(),
            commit: "0123456789abcdef0123456789abcdef01234567".into(),
            delegate: bravebot_core::delegate::DelegateId::nth(1),
            worked_in: false,
            candidates: Default::default(),
            size,
        };
        let checkouts = [
            checkout(
                "c1",
                Some(Size {
                    bytes: 5 * MEGABYTE + 300 * 1024,
                    whole: true,
                }),
            ),
            checkout(
                "c2",
                Some(Size {
                    bytes: 7 * 1024 * MEGABYTE + 512 * MEGABYTE,
                    whole: false,
                }),
            ),
            checkout(
                "c3",
                Some(Size {
                    bytes: 1023 * MEGABYTE,
                    whole: true,
                }),
            ),
            // Short of a gigabyte, but 1024.0 megabytes once rounded.
            checkout(
                "c4",
                Some(Size {
                    bytes: 1024 * MEGABYTE - 50 * 1024,
                    whole: true,
                }),
            ),
            checkout("c5", None),
            checkout(
                "c6",
                Some(Size {
                    bytes: 4097,
                    whole: true,
                }),
            ),
        ];
        let pushed = |checkout: &SessionCheckout| match checkout.id.as_str() {
            "c1" => Pushed::At {
                branch: Some("fix".into()),
                remote: "origin/fix".into(),
            },
            "c2" => Pushed::Nowhere {
                branch: Some("fix-more".into()),
            },
            "c3" => Pushed::At {
                branch: None,
                remote: "upstream/main".into(),
            },
            "c4" => Pushed::Nowhere { branch: None },
            _ => Pushed::Unread,
        };
        let decimal =
            |whole: u32, tenth: u32| format!("{whole}{}{tenth}", t!(number_decimal_separator));
        let listed = |id: &str| {
            t!(
                checkouts_listed,
                id = id,
                path = format!("/state/checkouts/work/{id}"),
                commit = "0123456789",
                delegate = "d1"
            )
            .to_string()
        };
        let idle = |id: &str| t!(checkouts_nothing_done, id = id).to_string();
        assert_eq!(
            reported_checkouts(&checkouts, pushed),
            [
                listed("c1"),
                t!(
                    checkouts_size,
                    id = "c1",
                    size = t!(megabytes, size = decimal(5, 3))
                )
                .to_string(),
                t!(
                    checkouts_pushed,
                    id = "c1",
                    branch = "fix",
                    remote = "origin/fix"
                )
                .to_string(),
                idle("c1"),
                listed("c2"),
                t!(
                    checkouts_size_partial,
                    id = "c2",
                    size = t!(gigabytes, size = decimal(7, 5))
                )
                .to_string(),
                t!(checkouts_unpushed, id = "c2", branch = "fix-more").to_string(),
                idle("c2"),
                listed("c3"),
                t!(
                    checkouts_size,
                    id = "c3",
                    size = t!(megabytes, size = decimal(1023, 0))
                )
                .to_string(),
                t!(
                    checkouts_detached_pushed,
                    id = "c3",
                    remote = "upstream/main"
                )
                .to_string(),
                idle("c3"),
                listed("c4"),
                t!(
                    checkouts_size,
                    id = "c4",
                    size = t!(gigabytes, size = decimal(1, 0))
                )
                .to_string(),
                t!(checkouts_detached_unpushed, id = "c4").to_string(),
                idle("c4"),
                listed("c5"),
                t!(checkouts_size_unmeasured, id = "c5").to_string(),
                t!(checkouts_head_unread, id = "c5").to_string(),
                idle("c5"),
                listed("c6"),
                t!(checkouts_size, id = "c6", size = t!(kilobytes, size = "5")).to_string(),
                t!(checkouts_head_unread, id = "c6").to_string(),
                idle("c6"),
            ]
        );
    }

    /// A schedule is a request to be asked again, not a licence to interrupt. A tick that fired
    /// into a running turn would share its state with a turn nobody had finished reading.
    #[test]
    fn a_tick_waits_for_the_turn_in_flight_and_for_what_is_queued() {
        let mut s = session();
        s.start_loop(
            crate::loops::request("5m watch"),
            Vec::new(),
            Vec::new(),
            NamesFrom::nothing(),
        );
        s.complete("done", Vec::new(), 0);

        // Due, but the person has started something of their own.
        for c in "their own question".chars() {
            s.type_char(c);
        }
        s.submit();
        assert!(s.loop_tick().is_none(), "a tick interrupted a running turn");

        for c in "and another".chars() {
            s.type_char(c);
        }
        s.queue();
        s.complete("done", Vec::new(), 0);
        assert!(s.loop_tick().is_none(), "a tick jumped the queue");
    }

    /// A loop whose next tick is already due, so that what holds it back is the session.
    fn a_loop_that_is_due() -> crate::loops::Running {
        crate::loops::Running::armed(
            "watch".to_string(),
            crate::loops::Wakeup::asked(60, false),
            std::time::Instant::now() - std::time::Duration::from_secs(600),
        )
    }

    /// The other half of LOOP-6: a due tick is held while a turn runs and while a prompt waits,
    /// and goes once both are done. A test that never reaches a due tick cannot tell a hold from
    /// a tick that was never due.
    #[test]
    fn a_due_tick_is_held_for_a_running_turn_and_a_queued_prompt_and_then_goes() {
        let mut s = session();
        s.looping.start(a_loop_that_is_due());

        for c in "their own question".chars() {
            s.type_char(c);
        }
        s.submit();
        assert!(
            s.loop_tick().is_none(),
            "a due tick interrupted a running turn"
        );

        for c in "and another".chars() {
            s.type_char(c);
        }
        s.queue();
        s.complete("done", Vec::new(), 0);
        assert!(!s.queued.is_empty(), "the prompt was not left waiting");
        assert!(s.loop_tick().is_none(), "a due tick jumped the queue");

        assert!(s.unqueue());
        assert!(
            s.loop_tick().is_some(),
            "a due tick was never sent once the session was free"
        );
    }

    /// CMD-2. Only a line that is the word and nothing else is told it went to the model as a prompt:
    /// in any case and with spaces around it, since `Exit ` means what `exit` does, and not a
    /// question about leaving, which a note saying the word was a prompt would misdescribe. A mark
    /// taken from a line that merely contains the word shows the note on ordinary prompts.
    #[test]
    fn a_turn_begun_on_a_lone_leave_word_is_marked_and_one_on_any_other_line_is_not() {
        for line in ["exit", "quit", "Exit", "QUIT", "  exit  ", "qUiT "] {
            let mut s = session();
            for c in line.chars() {
                s.type_char(c);
            }
            assert_eq!(s.submit().as_deref(), Some(line.trim()));
            assert!(s.leave_word_sent, "{line:?} began a turn with no mark");
        }
        for line in [
            "exit now",
            "how do I exit",
            "exits",
            "quit?",
            "exit quit",
            "e xit",
        ] {
            let mut s = session();
            for c in line.chars() {
                s.type_char(c);
            }
            assert_eq!(s.submit().as_deref(), Some(line));
            assert!(!s.leave_word_sent, "{line:?} began a turn with a mark");
        }
    }

    /// The mark belongs to the turn the word began, so the prompt after it is judged on its own. Left
    /// set, the row would go on saying a prompt that is no leave word went to the model as one.
    #[test]
    fn the_prompt_after_a_marked_turn_does_not_inherit_the_mark() {
        let mut s = session();
        for c in "exit".chars() {
            s.type_char(c);
        }
        s.submit().expect("submitted");
        assert!(s.leave_word_sent, "the word was not marked");
        s.complete("done", Vec::new(), 0);

        for c in "list the files".chars() {
            s.type_char(c);
        }
        s.submit().expect("submitted");

        assert!(!s.leave_word_sent, "the next prompt inherited the mark");
    }

    /// A tick starts a turn on a prompt nobody typed in the box. The mark from the turn before is
    /// not about it, and nothing a person typed sets one for it.
    #[test]
    fn a_turn_that_begins_without_a_line_from_the_box_takes_down_the_mark() {
        let mut s = session();
        s.looping.start(a_loop_that_is_due());
        for c in "exit".chars() {
            s.type_char(c);
        }
        s.submit().expect("submitted");
        assert!(s.leave_word_sent, "the word was not marked");
        s.complete("done", Vec::new(), 0);

        assert!(s.loop_tick().is_some(), "the due tick was not sent");

        assert!(!s.leave_word_sent, "the tick's turn kept the word's mark");
    }

    /// A word typed while a turn runs is queued and sent when that turn ends, with nobody pressing
    /// Enter for it, and the person who typed `quit` is owed the same note as one who sent it at
    /// rest. It is not owed one while the turn it waits behind is the one running.
    #[test]
    fn a_lone_leave_word_that_waited_in_the_queue_is_marked_when_its_turn_begins() {
        let mut s = session();
        s.type_char('a');
        s.submit().expect("submitted");
        queue_lines(&mut s, &["quit"]);
        assert!(
            !s.leave_word_sent,
            "the running turn took the mark of a waiting line"
        );
        s.complete("done", Vec::new(), 0);

        assert_eq!(s.send_queued().as_deref(), Some("quit"));

        assert!(
            s.leave_word_sent,
            "the queued word began a turn with no mark"
        );
    }

    /// Hurried prompts go as one turn, one to a line, so two leave words sent together are a line
    /// that holds more than the word and a note about one word would misdescribe it. A single hurried
    /// word is still the word.
    #[test]
    fn leave_words_hurried_together_are_not_marked_and_one_hurried_alone_is() {
        for (lines, marked) in [(&["quit", "exit"][..], false), (&["quit"][..], true)] {
            let mut s = session();
            s.type_char('a');
            s.submit().expect("submitted");
            queue_lines(&mut s, lines);
            assert!(s.hurry(), "there was a turn to stop and something waiting");
            stop(&mut s, "a");

            s.send_queued().expect("the hurried prompts were not sent");

            assert_eq!(s.leave_word_sent, marked, "{lines:?}");
        }
    }

    /// CMD-2. A line that is a command the table gives no argument, with words after it, is a prompt
    /// and the turn it begins is marked, so the row under the box can say so. The bare command, a
    /// command that takes an argument, a longer word and a prompt that only mentions a command are
    /// not: a mark taken from any of them shows the note on a line that was never mistaken for a
    /// command.
    #[test]
    fn a_turn_begun_on_a_command_given_words_is_marked_and_one_on_any_other_line_is_not() {
        for line in ["/model gpt-5", "/undo the last change", "  /lsp  all  "] {
            let mut s = session();
            for c in line.chars() {
                s.type_char(c);
            }
            assert_eq!(s.submit().as_deref(), Some(line.trim()));
            assert!(
                s.command_sent_as_prompt,
                "{line:?} began a turn with no mark"
            );
            assert!(!s.leave_word_sent, "{line:?} was marked as a leave word");
        }
        for line in [
            "/model",
            "/rename foo",
            "/theme nord",
            "/models gpt-5",
            "/undone",
            "why is /model slow",
            "exit",
        ] {
            let mut s = session();
            for c in line.chars() {
                s.type_char(c);
            }
            assert_eq!(s.submit().as_deref(), Some(line));
            assert!(
                !s.command_sent_as_prompt,
                "{line:?} began a turn with a mark"
            );
        }
    }

    /// The mark belongs to the turn the line began, so the prompt after it is judged on its own.
    #[test]
    fn the_prompt_after_a_command_marked_turn_does_not_inherit_the_mark() {
        let mut s = session();
        for c in "/model gpt-5".chars() {
            s.type_char(c);
        }
        s.submit().expect("submitted");
        assert!(s.command_sent_as_prompt, "the line was not marked");
        s.complete("done", Vec::new(), 0);

        for c in "list the files".chars() {
            s.type_char(c);
        }
        s.submit().expect("submitted");

        assert!(
            !s.command_sent_as_prompt,
            "the next prompt inherited the mark"
        );
    }

    /// A tick starts a turn on a prompt nobody typed in the box, so the mark from the turn before
    /// is not about it.
    #[test]
    fn a_turn_that_begins_without_a_line_from_the_box_takes_down_the_command_mark() {
        let mut s = session();
        s.looping.start(a_loop_that_is_due());
        for c in "/undo the last change".chars() {
            s.type_char(c);
        }
        s.submit().expect("submitted");
        assert!(s.command_sent_as_prompt, "the line was not marked");
        s.complete("done", Vec::new(), 0);

        assert!(s.loop_tick().is_some(), "the due tick was not sent");

        assert!(
            !s.command_sent_as_prompt,
            "the tick's turn kept the line's mark"
        );
    }

    /// A line typed while a turn runs is queued and sent when that turn ends, with nobody pressing
    /// Enter for it, and its author is owed the same note as one who sent it at rest. It is not owed
    /// one while the turn it waits behind is the one running. A command given words is queued as the
    /// prompt it is (`command_typed` is `None` for it), not as a command.
    #[test]
    fn a_command_given_words_that_waited_in_the_queue_is_marked_when_its_turn_begins() {
        let mut s = session();
        s.type_char('a');
        s.submit().expect("submitted");
        queue_prompts(&mut s, &["/model gpt-5"]);
        assert!(
            !s.command_sent_as_prompt,
            "the running turn took the mark of a waiting line"
        );
        s.complete("done", Vec::new(), 0);

        assert_eq!(s.send_queued().as_deref(), Some("/model gpt-5"));

        assert!(
            s.command_sent_as_prompt,
            "the queued line began a turn with no mark"
        );
    }

    /// Hurried prompts go as one turn, one to a line, so two lines sent together are a line that
    /// holds more than the command and a note about one command would misdescribe it. A single
    /// hurried line is still the line.
    #[test]
    fn command_lines_hurried_together_are_not_marked_and_one_hurried_alone_is() {
        for (lines, marked) in [
            (&["/model gpt-5", "/undo it"][..], false),
            (&["/model gpt-5", "and then list the files"][..], false),
            (&["/model gpt-5"][..], true),
        ] {
            let mut s = session();
            s.type_char('a');
            s.submit().expect("submitted");
            queue_prompts(&mut s, lines);
            assert!(s.hurry(), "there was a turn to stop and something waiting");
            stop(&mut s, "a");

            s.send_queued().expect("the hurried prompts were not sent");

            assert_eq!(s.command_sent_as_prompt, marked, "{lines:?}");
        }
    }

    /// Queue each line in `lines` behind a turn already running, as a prompt whatever it begins with.
    fn queue_prompts(s: &mut Session, lines: &[&str]) {
        for line in lines {
            for c in line.chars() {
                s.type_char(c);
            }
            assert!(s.queue(), "{line} was not queued");
        }
    }

    fn caffeinated() -> Session {
        fn stand_in() -> std::io::Result<crate::caffeinate::Held> {
            Ok(crate::caffeinate::Held::stand_in())
        }
        let mut s = session();
        s.caffeinate = crate::caffeinate::KeepAwake::starting_with(stand_in);
        s.caffeinate.confirm();
        s.toggle_caffeinate();
        assert!(s.caffeinate.is_on());
        s
    }

    /// CMD-12: a loop waiting for the tick a turn asked for with `schedule_next` is pending work,
    /// though no turn is running. Holding only while the status says a turn runs would let the
    /// machine sleep through every wait, which is the sleep the command is for.
    #[test]
    fn a_loop_waiting_for_its_next_tick_holds_the_machine_awake() {
        let mut s = caffeinated();
        s.keep_awake();
        assert!(
            !s.caffeinate.holding(),
            "an idle session held the machine awake"
        );

        s.start_loop(
            crate::loops::request("watch"),
            Vec::new(),
            Vec::new(),
            NamesFrom::nothing(),
        );
        s.keep_awake();
        assert!(s.caffeinate.holding(), "a running tick held nothing");

        s.complete("done", Vec::new(), 0);
        s.loop_turn_ended(Some(crate::loops::Wakeup::asked(900, false)));
        assert_eq!(s.status, Status::Idle);
        s.keep_awake();
        assert!(s.caffeinate.holding(), "a pending wakeup held nothing");

        s.stop_loops();
        s.keep_awake();
        assert!(
            !s.caffeinate.holding(),
            "a stopped loop still held the machine"
        );
    }

    /// CMD-12: a typed prompt holds the machine while its turn runs and lets it go at the end.
    #[test]
    fn a_turn_holds_the_machine_awake_until_it_ends() {
        let mut s = caffeinated();
        s.type_char('x');
        s.submit();
        s.keep_awake();
        assert!(s.caffeinate.holding());
        s.complete("done", Vec::new(), 0);
        s.keep_awake();
        assert!(!s.caffeinate.holding());
    }

    /// CMD-12: a program that will not start is said in the transcript and leaves `/caffeinate`
    /// off, so the person is not left believing a machine they walk away from is held.
    #[test]
    fn a_missing_inhibitor_is_said_and_turns_caffeinate_off() {
        fn missing() -> std::io::Result<crate::caffeinate::Held> {
            Err(std::io::Error::from(std::io::ErrorKind::NotFound))
        }
        let mut s = session();
        s.caffeinate = crate::caffeinate::KeepAwake::starting_with(missing);
        s.caffeinate.confirm();
        s.toggle_caffeinate();
        s.type_char('x');
        s.submit();
        s.keep_awake();
        assert!(!s.caffeinate.is_on());
        let said = s.transcript.last().expect("a note").text.clone();
        assert!(
            said.starts_with("/caffeinate is unavailable"),
            "nothing said about the missing program: {said:?}"
        );
    }

    /// CMD-12: the explanation comes first, in the transcript, and turns nothing on.
    #[test]
    fn the_first_caffeinate_says_what_it_does_and_holds_nothing() {
        let mut s = session();
        s.toggle_caffeinate();
        assert!(!s.caffeinate.is_on());
        let said = s.transcript.last().expect("a note").text.clone();
        assert_eq!(said, t!(caffeinate_explained));
        assert!(said.contains("screen can still lock"));
    }

    /// LOOP-13: each tick says which one it is, and how many in a row found nothing once any have.
    #[test]
    fn each_tick_is_announced_with_its_number_and_its_quiet_count() {
        fn last_note(s: &Session) -> String {
            s.transcript
                .iter()
                .rev()
                .find(|entry| entry.speaker == Speaker::System)
                .expect("a note")
                .text
                .clone()
        }
        let mut s = session();
        s.start_loop(
            crate::loops::request("watch"),
            Vec::new(),
            Vec::new(),
            NamesFrom::nothing(),
        );
        assert_eq!(last_note(&s), "loop 1, tick 1");

        s.complete("done", Vec::new(), 0);
        s.loop_turn_ended(Some(crate::loops::Wakeup::asked(60, true)));
        s.dispatch_tick();
        assert_eq!(
            last_note(&s),
            "loop 1, tick 2, after 1 tick that found nothing"
        );

        s.complete("done", Vec::new(), 0);
        s.loop_turn_ended(Some(crate::loops::Wakeup::asked(60, true)));
        s.dispatch_tick();
        assert_eq!(
            last_note(&s),
            "loop 1, tick 3, after 2 ticks that found nothing"
        );

        s.complete("done", Vec::new(), 0);
        s.loop_turn_ended(Some(crate::loops::Wakeup::asked(60, false)));
        s.dispatch_tick();
        assert_eq!(last_note(&s), "loop 1, tick 4");
    }

    /// A turn that says the loop is finished ends it at once and the screen names that ending,
    /// not the one for a turn that forgot to say when to run again.
    #[test]
    fn a_turn_that_says_the_loop_is_finished_ends_it_and_says_so() {
        let mut s = session();
        s.start_loop(
            crate::loops::request("watch"),
            Vec::new(),
            Vec::new(),
            NamesFrom::nothing(),
        );
        s.complete("done", Vec::new(), 0);
        s.loop_turn_ended(Some(crate::loops::Wakeup::finished(true)));
        assert!(s.looping().is_none());
        let note = s
            .transcript
            .iter()
            .rev()
            .find(|entry| entry.speaker == Speaker::System)
            .expect("a note")
            .text
            .clone();
        assert_eq!(
            note,
            "that turn said the loop is finished, so loop 1 has stopped"
        );
    }

    /// The person's own prompt is not a tick of the loop, so finishing it must not re-arm one.
    /// Otherwise a loop would keep time from whatever its user happened to be doing.
    #[test]
    fn a_prompt_typed_during_a_loop_is_not_a_tick_of_it() {
        let mut s = session();
        s.start_loop(
            crate::loops::request("watch"),
            Vec::new(),
            Vec::new(),
            NamesFrom::nothing(),
        );
        assert!(s.looping().expect("a loop").ticking());
        s.complete("done", Vec::new(), 0);
        s.loop_turn_ended(Some(crate::loops::Wakeup::asked(120, false)));

        for c in "their own question".chars() {
            s.type_char(c);
        }
        s.submit();
        assert!(!s.looping().expect("a loop").ticking());
        s.complete("done", Vec::new(), 0);
        s.loop_turn_ended(None);

        assert!(
            s.looping().is_some(),
            "a prompt of their own ended the loop"
        );
    }

    /// A tick that says when to wake arms the next one, and the wait it named is the wait.
    #[test]
    fn a_tick_that_says_when_to_wake_arms_the_next_one() {
        let mut s = session();
        s.start_loop(
            crate::loops::request("watch the build"),
            Vec::new(),
            Vec::new(),
            NamesFrom::nothing(),
        );
        s.complete("done", Vec::new(), 0);
        s.loop_turn_ended(Some(crate::loops::Wakeup::asked(900, false)));

        let running = s.looping().expect("a loop");
        assert!(!running.ticking());
        assert!(
            running
                .until(std::time::Instant::now())
                .is_some_and(|until| until > std::time::Duration::from_secs(880)),
            "the next tick was not armed for the wait the turn named"
        );
    }

    /// The loop belongs to the conversation it was started in. Surviving into a cleared session
    /// it would send a prompt whose context has been thrown away.
    #[test]
    fn clearing_the_session_ends_the_loop() {
        let mut s = session();
        s.start_loop(
            crate::loops::request("5m watch"),
            Vec::new(),
            Vec::new(),
            NamesFrom::nothing(),
        );
        s.clear();
        assert!(s.looping().is_none());
        assert!(
            s.transcript
                .iter()
                .any(|entry| entry.text == t!(loop_cleared)),
            "the ending was not announced"
        );
    }

    #[test]
    fn clearing_a_session_with_no_loop_says_nothing_of_one() {
        let mut s = session();
        s.clear();
        assert!(
            !s.transcript
                .iter()
                .any(|entry| entry.text == t!(loop_cleared))
        );
    }

    /// The loop's age is read where a tick would otherwise be sent, and ending there is said.
    #[test]
    fn a_loop_past_its_age_ends_and_says_so_instead_of_ticking() {
        let mut s = session();
        s.start_loop(
            crate::loops::request("5m watch"),
            Vec::new(),
            Vec::new(),
            NamesFrom::nothing(),
        );
        s.complete("done", Vec::new(), 0);
        let later = Instant::now() + crate::loops::MAX_AGE;
        assert_eq!(s.loop_tick_at(later), None);
        assert!(s.looping().is_none(), "an aged-out loop kept running");
        assert!(
            s.transcript
                .iter()
                .any(|entry| entry.text == t!(loop_aged_out, number = 1)),
            "the ending was not announced"
        );
    }

    #[test]
    fn stopping_a_loop_says_so_and_says_nothing_when_there_was_none() {
        let mut s = session();
        assert!(!s.stop_loops());
        assert!(s.transcript.is_empty());

        s.start_loop(
            crate::loops::request("5m watch"),
            Vec::new(),
            Vec::new(),
            NamesFrom::nothing(),
        );
        assert!(s.stop_loops());
        assert!(s.looping().is_none());
    }

    /// What somebody asks who has come back to a session with a loop running in it. The transcript
    /// cannot answer it: the note that announced the loop has scrolled away, and the next tick has
    /// not happened yet.
    #[test]
    fn the_loop_report_says_what_is_repeating_and_how_to_end_it() {
        let mut s = session();
        s.start_loop(
            crate::loops::request("5m check the deploy"),
            Vec::new(),
            Vec::new(),
            NamesFrom::nothing(),
        );
        s.complete("done", Vec::new(), 0);
        s.loop_turn_ended(None);
        s.transcript.clear();

        s.report_loop();
        let said: Vec<&str> = s
            .transcript
            .iter()
            .map(|entry| entry.text.as_str())
            .collect();
        assert_eq!(said.len(), 2, "{said:?}");
        assert!(said[0].contains("check the deploy"), "{said:?}");
        assert!(
            said[0].contains(&t!(status_loop_every, every = "5m")),
            "{said:?}"
        );
        // The wording that introduces the countdown rather than the number, which moves while the
        // test runs.
        assert!(
            said[0].contains(t!(status_loop_next, next = "").trim()),
            "{said:?}"
        );
        assert_eq!(said[1], t!(loop_ends_with), "{said:?}");
    }

    /// A prompt is whatever somebody typed, and a turn may repeat one they pasted. Four rows of it
    /// would push the sentence that says how to end the loop off the bottom of the answer.
    #[test]
    fn the_loop_report_carries_the_first_line_of_a_prompt() {
        let mut s = session();
        s.watch_again(
            "tell me when a.txt changes\nand say what changed",
            crate::loops::Wakeup::asked(900, false),
        );
        s.transcript.clear();

        s.report_loop();
        assert!(
            s.transcript[0].text.contains("tell me when a.txt changes"),
            "{}",
            s.transcript[0].text
        );
        assert!(
            !s.transcript[0].text.contains("and say what changed"),
            "{}",
            s.transcript[0].text
        );
    }

    /// Nothing repeating is an answer rather than silence, and it is where the two forms of the
    /// command are taught: somebody typing the bare word with no loop running is asking what it
    /// does.
    #[test]
    fn a_session_with_no_loop_says_so_when_asked() {
        let mut s = session();
        s.report_loop();
        assert_eq!(s.transcript.len(), 1);
        assert_eq!(s.transcript[0].text, t!(loop_none));
    }

    fn said(s: &Session) -> Vec<String> {
        s.transcript
            .iter()
            .filter(|entry| entry.speaker == Speaker::System)
            .map(|entry| entry.text.clone())
            .collect()
    }

    /// Two loops over two lines, each started by the person, both live. Settled between ticks, so
    /// neither has a tick in flight.
    fn two_loops() -> Session {
        let mut s = session();
        s.start_loop(
            crate::loops::request("5m check the deploy"),
            Vec::new(),
            Vec::new(),
            NamesFrom::nothing(),
        );
        s.complete("done", Vec::new(), 0);
        s.loop_turn_ended(None);
        s.start_loop(
            crate::loops::request("1h check the pull request"),
            Vec::new(),
            Vec::new(),
            NamesFrom::nothing(),
        );
        s.complete("done", Vec::new(), 0);
        s.loop_turn_ended(None);
        s
    }

    /// LOOP-1: starting a second loop leaves the first running, each with the line its own
    /// person typed, and says which number each one is.
    #[test]
    fn a_second_loop_leaves_the_first_running_and_has_a_number_of_its_own() {
        let s = two_loops();
        let lines: Vec<(usize, &str)> = s
            .loops()
            .iter()
            .map(|running| (running.number(), running.prompt()))
            .collect();
        assert_eq!(
            lines,
            [(1, "check the deploy"), (2, "check the pull request")]
        );
        let said = said(&s);
        assert!(
            said.iter()
                .any(|note| note.starts_with("loop 2: repeating every 1h")),
            "{said:?}"
        );
    }

    /// LOOP-16: a sixth is refused and nothing is dropped to make room.
    #[test]
    fn a_loop_past_the_cap_is_refused_and_no_loop_is_dropped() {
        let mut s = session();
        for n in 0..crate::loops::MAX_LIVE {
            s.start_loop(
                crate::loops::request(&format!("5m watch {n}")),
                Vec::new(),
                Vec::new(),
                NamesFrom::nothing(),
            );
            s.complete("done", Vec::new(), 0);
            s.loop_turn_ended(None);
        }
        assert_eq!(s.loops().len(), crate::loops::MAX_LIVE);
        s.transcript.clear();

        let sent = s.start_loop(
            crate::loops::request("5m one too many"),
            Vec::new(),
            Vec::new(),
            NamesFrom::nothing(),
        );
        assert_eq!(sent, None);
        assert_eq!(s.status, Status::Idle, "a refused loop began a turn");
        assert_eq!(s.loops().len(), crate::loops::MAX_LIVE);
        assert_eq!(s.looping().expect("a loop").prompt(), "watch 0");
        assert_eq!(
            said(&s),
            [t!(loop_full, count = crate::loops::MAX_LIVE).to_string()]
        );
    }

    /// LOOP-18: an `/after` line joins the loops under a number of its own and counts towards the
    /// cap. A wrong implementation replaces the loop that is running, or lets a sixth line in.
    #[test]
    fn an_after_line_joins_the_loops_with_a_number_and_counts_towards_the_cap() {
        let mut s = two_loops();
        s.transcript.clear();
        let after = |s: &mut Session, line: &str| match crate::loops::parse_after(line) {
            crate::loops::Delayed::Start(request) => {
                s.start_after(request, Instant::now(), NamesFrom::nothing())
            }
            _ => panic!("unread"),
        };

        after(&mut s, "5m tail the log");
        let held: Vec<(usize, &str)> = s
            .loops()
            .iter()
            .map(|running| (running.number(), running.prompt()))
            .collect();
        assert_eq!(
            held,
            [
                (1, "check the deploy"),
                (2, "check the pull request"),
                (3, "tail the log")
            ]
        );
        assert_eq!(
            said(&s),
            [t!(after_started, number = 3, delay = "5m").to_string()]
        );

        for n in 0..crate::loops::MAX_LIVE - 3 {
            after(&mut s, &format!("5m later {n}"));
        }
        assert_eq!(s.loops().len(), crate::loops::MAX_LIVE);
        s.transcript.clear();
        after(&mut s, "5m one too many");
        assert_eq!(s.loops().len(), crate::loops::MAX_LIVE);
        assert_eq!(
            said(&s),
            [t!(loop_full, count = crate::loops::MAX_LIVE).to_string()]
        );
    }

    /// LOOP-18: the note that announces an `/after` line says the time left of its delay, counted
    /// from when the line was typed. A line typed two minutes ago with `5m` is due in three, and one
    /// typed six minutes ago is due at once. The regression it rejects is the note saying the whole
    /// delay for a line that has already spent part of it.
    #[test]
    fn the_note_for_an_after_line_typed_earlier_says_the_time_left() {
        let typed = |ago: Duration| Instant::now().checked_sub(ago).expect("an earlier instant");
        let start = |s: &mut Session, ago: Duration| match crate::loops::parse_after("5m tail") {
            crate::loops::Delayed::Start(request) => {
                s.start_after(request, typed(ago), NamesFrom::nothing())
            }
            _ => panic!("unread"),
        };

        let mut s = session();
        start(&mut s, Duration::from_secs(2 * 60));
        let heard = said(&s);
        assert_eq!(
            heard,
            [t!(after_started, number = 1, delay = "3m").to_string()],
            "the whole delay was said for a line typed earlier"
        );

        let mut s = session();
        start(&mut s, Duration::from_secs(6 * 60));
        assert_eq!(
            said(&s),
            [t!(after_started, number = 1, delay = "0s").to_string()]
        );
    }

    /// LOOP-15: a number ends that loop and no other, and the others keep their numbers.
    #[test]
    fn stopping_a_loop_by_number_ends_only_that_one() {
        let mut s = two_loops();
        s.transcript.clear();

        assert!(s.stop_loop(Some(1)));
        let left: Vec<usize> = s.loops().iter().map(|running| running.number()).collect();
        assert_eq!(left, [2]);
        assert_eq!(
            said(&s),
            [t!(loop_stopped_numbered, number = 1).to_string()]
        );
    }

    /// A number is not handed out twice, so `/loop stop 1` typed after loop 1 ended cannot end a
    /// loop that began afterwards.
    #[test]
    fn a_number_that_was_used_is_not_given_to_a_later_loop() {
        let mut s = two_loops();
        assert!(s.stop_loop(Some(1)));
        s.start_loop(
            crate::loops::request("5m a third"),
            Vec::new(),
            Vec::new(),
            NamesFrom::nothing(),
        );
        s.complete("done", Vec::new(), 0);
        s.loop_turn_ended(None);
        s.transcript.clear();

        assert!(!s.stop_loop(Some(1)));
        assert_eq!(s.loops().len(), 2, "a stale number ended a live loop");
        assert_eq!(said(&s), [t!(loop_no_such, number = 1).to_string()]);
        let numbers: Vec<usize> = s.loops().iter().map(|running| running.number()).collect();
        assert_eq!(numbers, [2, 3]);
    }

    /// Where several are live a bare `stop` does not pick one: it ends nothing and says what it
    /// needs. With one live it still ends it.
    #[test]
    fn a_bare_stop_with_several_loops_ends_none_of_them() {
        let mut s = two_loops();
        s.transcript.clear();

        assert!(!s.stop_loop(None));
        assert_eq!(s.loops().len(), 2);
        assert_eq!(said(&s), [t!(loop_stop_which, count = 2).to_string()]);

        assert!(s.stop_loop(Some(2)));
        s.transcript.clear();
        assert!(s.stop_loop(None));
        assert!(s.looping().is_none());
        assert_eq!(said(&s), [t!(loop_stopped).to_string()]);
    }

    /// What Ctrl-C and a stopped turn reach: every loop, in one sentence.
    #[test]
    fn stopping_every_loop_says_how_many_went() {
        let mut s = two_loops();
        s.transcript.clear();

        assert!(s.stop_loops());
        assert!(s.looping().is_none());
        assert_eq!(said(&s), [t!(loop_stopped_all, count = 2).to_string()]);
    }

    /// LOOP-17: due ticks go one at a time, soonest first, and a tick in flight is never
    /// interrupted by another loop's.
    #[test]
    fn due_ticks_go_one_at_a_time_soonest_first() {
        let mut s = session();
        // Loop 1 is every hour and loop 2 every five minutes, so by an hour and a minute both are
        // due and the younger loop became due first.
        for line in ["1h check the pull request", "5m check the deploy"] {
            s.start_loop(
                crate::loops::request(line),
                Vec::new(),
                Vec::new(),
                NamesFrom::nothing(),
            );
            s.complete("done", Vec::new(), 0);
            s.loop_turn_ended(None);
        }
        let later = Instant::now() + Duration::from_secs(3_660);

        assert_eq!(s.loop_tick_at(later).as_deref(), Some("check the deploy"));
        assert_eq!(s.status, Status::Working);
        assert_eq!(
            s.loop_tick_at(later),
            None,
            "a second tick went in a busy session"
        );
        assert!(s.loops().in_flight().is_some_and(|r| r.number() == 2));

        // Loop 2 ended and is armed another five minutes out, which is still before loop 1's hour,
        // so it is the one that goes: the order is by moment and not by number or by turns.
        s.complete("done", Vec::new(), 0);
        s.loop_turn_ended(None);
        assert_eq!(s.loop_tick_at(later).as_deref(), Some("check the deploy"));
    }

    /// The end of a tick arms the loop that sent it and leaves the others' clocks alone.
    #[test]
    fn a_turn_ending_arms_only_the_loop_whose_tick_it_was() {
        let mut s = session();
        for line in ["1h check the pull request", "5m check the deploy"] {
            s.start_loop(
                crate::loops::request(line),
                Vec::new(),
                Vec::new(),
                NamesFrom::nothing(),
            );
            s.complete("done", Vec::new(), 0);
            s.loop_turn_ended(None);
        }
        let hour_loop_before = s.loops().oldest().expect("loop 1").until(Instant::now());

        // The tick that goes is loop 2's, the younger loop, because its five minutes are up first.
        let later = Instant::now() + Duration::from_secs(301);
        assert_eq!(s.loop_tick_at(later).as_deref(), Some("check the deploy"));
        s.complete("done", Vec::new(), 0);
        s.loop_turn_ended(None);

        let hour = s.loops().oldest().expect("loop 1");
        let five = s.loops().iter().nth(1).expect("loop 2");
        assert!(
            !five.ticking(),
            "the loop whose tick ended is still in flight"
        );
        assert!(
            five.until(Instant::now()).is_some(),
            "loop 2 was not re-armed"
        );
        assert!(
            hour.until(Instant::now()) <= hour_loop_before,
            "loop 1 was re-armed by loop 2's tick"
        );
        assert_eq!((hour.ticks(), five.ticks()), (1, 2));
    }

    /// LOOP-13: each tick says which loop it is, by the number `/loop stop` takes, as well as which
    /// tick, so a tick count is never read as a loop's number.
    #[test]
    fn a_tick_names_its_loop_by_the_number_stop_takes() {
        let mut s = two_loops();
        s.transcript.clear();
        let later = Instant::now() + Duration::from_secs(3_660);
        s.loop_tick_at(later);
        assert_eq!(said(&s), [t!(loop_tick, number = 1, count = 2).to_string()]);
    }

    /// LOOP-13: the bare command lists every loop under its number.
    #[test]
    fn the_report_lists_every_loop_with_its_number() {
        let mut s = two_loops();
        s.transcript.clear();

        s.report_loop();
        let said = said(&s);
        assert_eq!(said.len(), 3, "{said:?}");
        assert!(
            said[0].starts_with("loop 1, repeating: check the deploy"),
            "{said:?}"
        );
        assert!(
            said[1].starts_with("loop 2, repeating: check the pull request"),
            "{said:?}"
        );
        assert_eq!(said[2], t!(loop_ends_with));
    }

    /// LOOP-11: a goal and a clear each end every loop, and say once that they did.
    #[test]
    fn a_goal_and_a_clear_end_every_loop() {
        let mut s = two_loops();
        s.start_goal("cargo test exits 0".to_string());
        assert!(s.looping().is_none());
        assert!(said(&s).contains(&t!(goal_replaces_loop).to_string()));

        let mut s = two_loops();
        s.transcript.clear();
        s.clear();
        assert!(s.looping().is_none());
        assert!(said(&s).contains(&t!(loop_cleared_all, count = 2).to_string()));
    }

    /// LOOP-11: a loop ages out with its own note, naming it.
    #[test]
    fn every_loop_past_its_age_ends_and_says_which() {
        let mut s = two_loops();
        s.transcript.clear();
        let at = Instant::now() + crate::loops::MAX_AGE;
        assert_eq!(s.loop_tick_at(at), None);
        assert!(s.looping().is_none(), "both began before the week was up");
        let said = said(&s);
        assert!(
            said.contains(&t!(loop_aged_out, number = 1).to_string()),
            "{said:?}"
        );
        assert!(
            said.contains(&t!(loop_aged_out, number = 2).to_string()),
            "{said:?}"
        );
    }

    /// A goal is a stopping condition. Arming one that also started work would send a line
    /// nobody typed, and there is no line to send: what a goal keeps going is the person's own
    /// next request.
    #[test]
    fn setting_a_goal_starts_no_turn() {
        let mut s = session();
        s.start_goal("cargo test exits 0".to_string());

        assert_eq!(
            s.goal().map(crate::goals::Running::condition),
            Some("cargo test exits 0")
        );
        assert_eq!(s.status, Status::Idle);
        assert_eq!(s.turns, 0);
    }

    #[test]
    fn clearing_a_goal_says_so_and_says_nothing_when_there_was_none() {
        let mut s = session();
        assert!(!s.clear_goal());
        assert!(s.transcript.is_empty());

        s.start_goal("cargo test exits 0".to_string());
        assert!(s.clear_goal());
        assert!(s.goal().is_none());
    }

    /// A condition judged against an exchange that has been thrown away is judged against
    /// nothing, and the first turn of the new session would be sent back for failing a test
    /// nobody set here.
    #[test]
    fn clearing_the_session_takes_the_goal_off() {
        let mut s = session();
        s.start_goal("cargo test exits 0".to_string());
        s.clear();
        assert!(s.goal().is_none());
        assert!(
            s.transcript
                .iter()
                .any(|entry| entry.text == t!(goal_cleared)),
            "the ending was not announced"
        );
    }

    #[test]
    fn clearing_a_session_with_no_goal_says_nothing_of_one() {
        let mut s = session();
        s.clear();
        assert!(
            !s.transcript
                .iter()
                .any(|entry| entry.text == t!(goal_cleared))
        );
    }

    /// Both of these keep a session working without anybody typing. Together, the interval stops
    /// meaning anything and the condition is judged against a turn that was going to repeat
    /// anyway, so whichever was asked for second is the one that stands, and the one it replaced
    /// is reported as stopped: otherwise a loop somebody is waiting on ends in silence.
    #[test]
    fn a_goal_and_a_loop_are_never_both_running() {
        let mut s = session();
        s.start_loop(
            crate::loops::request("5m watch"),
            Vec::new(),
            Vec::new(),
            NamesFrom::nothing(),
        );
        s.start_goal("cargo test exits 0".to_string());
        assert!(s.looping().is_none(), "the loop outlived the goal");
        assert!(s.goal().is_some());
        assert!(
            s.transcript
                .iter()
                .any(|entry| entry.text == t!(goal_replaces_loop)),
            "the goal took the loop off without saying so"
        );

        let mut s = session();
        s.start_goal("cargo test exits 0".to_string());
        s.start_loop(
            crate::loops::request("5m watch"),
            Vec::new(),
            Vec::new(),
            NamesFrom::nothing(),
        );
        assert!(s.goal().is_none(), "the goal outlived the loop");
        assert!(s.looping().is_some());
        assert!(
            s.transcript
                .iter()
                .any(|entry| entry.text == t!(loop_replaces_goal)),
            "the loop took the goal off without saying so"
        );
    }

    /// The prompt that carries the work on is the driver's own sentence with the judge's reason
    /// inside it. A bare reason arriving as a user message would read as the person having typed
    /// it, and the planner has to know a condition it did not choose is holding the session open.
    #[test]
    fn a_goal_that_is_not_met_sends_the_work_back_with_the_condition_and_the_reason() {
        let mut s = session();
        s.start_goal("cargo test exits 0".to_string());

        let sent = s
            .goal_not_met("nothing above runs the tests".to_string())
            .expect("the work goes back");

        assert!(sent.contains("cargo test exits 0"), "{sent}");
        assert!(sent.contains("nothing above runs the tests"), "{sent}");
        assert_eq!(s.status, Status::Working);
        assert_eq!(s.goal().map(crate::goals::Running::rounds), Some(1));
    }

    /// A condition nobody can satisfy would otherwise spend the session's whole budget, since
    /// every round is a turn with the conversation re-sent.
    ///
    /// Ten written out rather than read from the constant, because the number is what the
    /// specification promises a person and the constant is what would change.
    #[test]
    fn a_goal_that_runs_out_of_rounds_stops_rather_than_sending_the_work_back_again() {
        let mut s = session();
        s.start_goal("cargo test exits 0".to_string());

        let sent = spend(&mut s, "still nothing");

        assert_eq!(sent, 10, "the goal sent the work back {sent} times");
        assert!(s.goal().is_none(), "a goal that gave up is still armed");
    }

    /// The round that spends the budget is the one whose reason a person most wants to read, and
    /// the goal is gone by the time they could ask for it: what is said as it gives up is the only
    /// report of that reason there will ever be. A judge that gave no reason is reported as one
    /// rather than as an empty one.
    #[test]
    fn a_goal_that_gives_up_says_what_the_last_check_said() {
        let mut s = session();
        s.start_goal("cargo test exits 0".to_string());
        let rounds = spend(&mut s, "the linker is still missing");

        let ending = &s.transcript[s.transcript.len() - 3..];
        assert_eq!(ending[0].text, t!(goal_spent, rounds = rounds));
        assert_eq!(
            ending[2].text,
            t!(goal_last_check, reason = "the linker is still missing"),
            "the give-up said nothing about the round that spent the budget"
        );

        let mut s = session();
        s.start_goal("cargo test exits 0".to_string());
        let rounds = spend(&mut s, "");

        assert_eq!(
            s.transcript[s.transcript.len() - 2].text,
            t!(goal_spent, rounds = rounds),
            "a check that said nothing was quoted as having said it"
        );
    }

    /// How long a goal ran and what it cost is said where it ends and where it is asked about, so
    /// a person deciding whether it was converging has more than a round count. The spend is what
    /// the session spent after the goal was set, so tokens from before it are not in the figure.
    #[test]
    fn a_goal_says_what_it_has_cost_since_it_was_set() {
        let spent = |s: &Session| -> Vec<String> {
            s.transcript
                .iter()
                .filter(|entry| entry.text.starts_with("it has run for"))
                .map(|entry| entry.text.clone())
                .collect()
        };

        let mut s = session();
        s.tokens = 50_000;
        s.start_goal("cargo test exits 0".to_string());
        s.tokens = 62_400;
        s.report_goal();
        let reported = spent(&s);
        assert_eq!(reported.len(), 1, "{reported:?}");
        assert!(reported[0].contains("12.4k tokens"), "{reported:?}");

        for judged in [
            Ok(bravebot_agent::goal::Verdict::Met {
                reason: "it exits 0".to_string(),
            }),
            Ok(bravebot_agent::goal::Verdict::Impossible {
                reason: "no such crate".to_string(),
            }),
        ] {
            let mut s = session();
            s.start_goal("cargo test exits 0".to_string());
            s.tokens = 3_000;
            s.goal_judged(judged.clone());
            let ended = spent(&s);
            assert_eq!(ended.len(), 1, "{judged:?} did not say the cost");
            assert!(ended[0].contains("3.0k tokens"), "{ended:?}");
        }

        let mut s = session();
        s.start_goal("cargo test exits 0".to_string());
        s.tokens = 1_500;
        spend(&mut s, "still nothing");
        assert_eq!(spent(&s).len(), 1, "giving up did not say the cost");
    }

    /// The moment a person asks what a goal has cost is often while its turn is running, and a turn
    /// is charged to the session only when it ends. The figure has to include what that turn has
    /// spent so far, or it sits still until the turn is over.
    #[test]
    fn the_goal_report_counts_what_the_turn_in_flight_has_spent() {
        let mut s = session();
        s.complete("before the goal", Vec::new(), 1_000);
        s.start_goal("cargo test exits 0".to_string());
        s.complete("under the goal", Vec::new(), 3_500);
        s.begin_turn(
            "carry on".to_string(),
            (Vec::new(), Vec::new()),
            Vec::new(),
            NamesFrom::nothing(),
        );
        s.progressed(bravebot_agent::Spent {
            tokens: 700,
            ..Default::default()
        });

        s.report_goal();

        let usage = s
            .transcript
            .iter()
            .rev()
            .find(|entry| entry.text.starts_with("it has run for"))
            .expect("the report said what the goal had cost")
            .text
            .clone();
        assert!(
            usage.contains(&crate::status::tokens(4_200)),
            "the report left out what the running turn had spent: {usage:?}"
        );
    }

    /// Send the work back with the same reason every round until the goal gives up, and say how
    /// many rounds that took.
    fn spend(s: &mut Session, reason: &str) -> usize {
        let mut sent = 0;
        while s.goal_not_met(reason.to_string()).is_some() {
            sent += 1;
            // A round that did something, so it is the round limit and not a stall that ends it.
            s.start_activity(Activity::running("Run", "cargo test"));
            s.complete("still going", Vec::new(), 0);
            assert!(sent < 1_000, "the goal never gave up");
        }
        sent
    }

    /// A turn that only talks is sent back a few times and then not again, and the goal stays set
    /// for the next prompt, unlike running out of rounds, which ends it (GOAL-20).
    #[test]
    fn rounds_that_make_no_tool_call_stop_the_goal_and_leave_it_set() {
        let mut s = session();
        s.start_goal("cargo test exits 0".to_string());
        let mut sent = 0;
        while s.goal_not_met("nothing ran them".to_string()).is_some() {
            sent += 1;
            s.complete("it passes, trust me", Vec::new(), 0);
            assert!(sent < 1_000, "the goal never stopped");
        }
        assert!(
            sent >= 1,
            "the goal stopped before sending the work back once"
        );
        assert!(
            sent < 10,
            "the goal ran to its round limit with no call made"
        );
        assert!(s.goal().is_some(), "the goal was cleared by a stall");
        assert_eq!(s.status, Status::Idle);
        assert_eq!(
            s.transcript
                .iter()
                .filter(|e| e.text == t!(goal_stalled))
                .count(),
            1
        );
    }

    /// Rounds that call a tool are not a stall, however many there are, up to the round limit.
    #[test]
    fn rounds_that_make_a_call_are_not_a_stall() {
        let mut s = session();
        s.start_goal("cargo test exits 0".to_string());
        spend(&mut s, "still failing");
        assert!(
            s.transcript.iter().all(|e| e.text != t!(goal_stalled)),
            "a goal whose turns ran tools was called stalled"
        );
    }

    /// A verdict about a goal nobody set is a verdict about nothing, and acting on one would send
    /// a prompt after the person had just taken the goal off.
    #[test]
    fn a_verdict_against_no_goal_sends_nothing() {
        let mut s = session();
        assert!(s.goal_not_met("still nothing".to_string()).is_none());
        assert_eq!(s.status, Status::Idle);
    }

    /// Every outcome a check can have: the five verdicts, and a request that failed.
    fn every_check_outcome() -> Vec<Result<bravebot_agent::goal::Verdict, String>> {
        use bravebot_agent::goal::Verdict;
        vec![
            Ok(Verdict::NotMet {
                reason: "nothing above runs the tests".to_string(),
            }),
            Ok(Verdict::Met {
                reason: "the run above exits 0".to_string(),
            }),
            Ok(Verdict::Impossible {
                reason: "there is no such crate".to_string(),
            }),
            Ok(Verdict::Unreadable),
            Ok(Verdict::Quarantined),
            Err("the connection was refused".to_string()),
        ]
    }

    /// One verdict sends the work back, and every other outcome ends the goal. The two that mean
    /// nobody can read the judge are the ones a retry would be tempting for, and a stopping
    /// condition nobody can read is not a reason to keep a session working.
    #[test]
    fn only_a_condition_not_met_yet_carries_the_work_on_and_every_other_outcome_ends_the_goal() {
        for judged in every_check_outcome() {
            let carries_on = matches!(judged, Ok(bravebot_agent::goal::Verdict::NotMet { .. }));
            let mut s = session();
            s.start_goal("cargo test exits 0".to_string());

            let sent = s.goal_judged(judged.clone());

            if carries_on {
                assert!(sent.is_some(), "{judged:?} did not send the work back");
                assert!(s.goal().is_some(), "{judged:?} ended the goal");
                assert_eq!(s.status, Status::Working, "{judged:?}");
            } else {
                assert!(sent.is_none(), "{judged:?} sent the work back");
                assert!(s.goal().is_none(), "{judged:?} left the goal set");
                assert_eq!(s.status, Status::Idle, "{judged:?}");
                assert_eq!(s.turns, 0, "{judged:?} started a turn");
            }
        }
    }

    /// Each outcome is said as it arrives, in its own words: a turn nobody typed a prompt for is
    /// the one thing about a session that cannot be read off the transcript, and a goal that ended
    /// on a judge nobody could read is a different thing to fix from one that was met.
    #[test]
    fn each_verdict_is_announced_as_it_arrives() {
        let said = [
            t!(goal_not_met, reason = "nothing above runs the tests"),
            t!(goal_met, reason = "the run above exits 0"),
            t!(goal_impossible, reason = "there is no such crate"),
            t!(goal_unreadable).to_string(),
            t!(goal_quarantined).to_string(),
            t!(goal_failed, problem = "the connection was refused"),
        ];
        for (judged, said) in every_check_outcome().into_iter().zip(said) {
            let mut s = session();
            s.start_goal("cargo test exits 0".to_string());
            let before = s.transcript.len();

            s.goal_judged(judged.clone());

            assert!(
                s.transcript[before..]
                    .iter()
                    .any(|entry| entry.text == said),
                "{judged:?} was not announced as {said:?}: {:?}",
                s.transcript[before..]
                    .iter()
                    .map(|entry| &entry.text)
                    .collect::<Vec<_>>()
            );
        }
    }

    /// A check that comes back after the goal was taken off is about a goal that no longer
    /// exists, so even the verdict that would send the work back sends nothing and says nothing.
    #[test]
    fn a_verdict_after_the_goal_was_cleared_is_neither_acted_on_nor_announced() {
        // A request that failed is not a verdict, and is still said.
        for judged in every_check_outcome().into_iter().filter(Result::is_ok) {
            let mut s = session();
            s.start_goal("cargo test exits 0".to_string());
            s.clear_goal();
            let before = s.transcript.len();

            assert!(s.goal_judged(judged.clone()).is_none(), "{judged:?}");
            assert_eq!(s.turns, 0, "{judged:?} started a turn");
            assert_eq!(s.transcript.len(), before, "{judged:?} was announced");
        }
    }

    /// The case that reaches the one above: a check is one request and cannot be stopped part
    /// way, so a person who presses a key while one is in flight has the goal taken off under a
    /// verdict that is still on its way back.
    #[test]
    fn a_goal_cleared_while_a_check_was_in_flight_takes_no_more_turns() {
        let mut s = session();
        s.start_goal("cargo test exits 0".to_string());
        s.clear_goal();

        assert!(
            s.goal_not_met("nothing above runs the tests".to_string())
                .is_none()
        );
        s.goal_met("the run above exits 0".to_string());

        assert!(s.goal().is_none());
        assert_eq!(s.status, Status::Idle);
        assert_eq!(
            s.turns, 0,
            "a verdict against a cleared goal started a turn"
        );
    }

    /// Pausing holds the condition and the count and is not one of the endings, and a paused goal
    /// is out of the turn's reach: nothing to tell it, nothing to judge it against. Resuming arms
    /// the same goal, rounds and all.
    #[test]
    fn a_paused_goal_is_kept_but_not_in_force_until_it_is_resumed() {
        let mut s = session();
        s.start_goal("cargo test exits 0".to_string());
        s.goal_not_met("nothing above runs the tests".to_string());
        let said = s.transcript.len();

        s.pause_goal();

        let goal = s.goal().expect("pausing ended the goal");
        assert!(goal.is_paused());
        assert_eq!(goal.condition(), "cargo test exits 0");
        assert_eq!(goal.rounds(), 1, "pausing spent or reset a round");
        assert!(s.goal_in_force().is_none(), "a paused goal is in force");
        assert!(
            s.transcript[said..]
                .iter()
                .any(|e| e.text == t!(goal_paused))
        );

        let said = s.transcript.len();
        s.resume_goal();

        let goal = s.goal_in_force().expect("resuming did not arm the goal");
        assert_eq!(goal.condition(), "cargo test exits 0");
        assert_eq!(goal.rounds(), 1);
        assert!(
            s.transcript[said..]
                .iter()
                .any(|e| e.text == t!(goal_resumed))
        );
    }

    #[test]
    fn pausing_or_resuming_says_when_it_changed_nothing() {
        let mut none = session();
        let said = none.transcript.len();
        none.pause_goal();
        none.resume_goal();
        let texts: Vec<_> = none.transcript[said..]
            .iter()
            .map(|e| e.text.as_str())
            .collect();
        assert_eq!(texts, [t!(goal_none), t!(goal_none)]);

        let mut s = session();
        s.start_goal("cargo test exits 0".to_string());
        let said = s.transcript.len();
        s.resume_goal();
        s.pause_goal();
        s.pause_goal();
        let texts: Vec<_> = s.transcript[said..]
            .iter()
            .map(|e| e.text.as_str())
            .collect();
        assert_eq!(
            texts,
            [
                t!(goal_not_paused),
                t!(goal_paused),
                t!(goal_already_paused)
            ]
        );
    }

    /// A paused goal is still the session's goal, so a person's `/loop` replaces it and says so,
    /// and one a turn arranged is refused under it, as under a running goal.
    #[test]
    fn a_paused_goal_is_replaced_by_a_loop_and_still_refuses_one_a_turn_arranged() {
        let mut s = session();
        s.start_goal("cargo test exits 0".to_string());
        s.pause_goal();
        assert_eq!(s.arming(), bravebot_agent::watch::Arming::UnderAGoal);

        s.start_loop(
            crate::loops::request("5m watch"),
            Vec::new(),
            Vec::new(),
            NamesFrom::nothing(),
        );

        assert!(s.goal().is_none(), "the loop left the paused goal standing");
        assert!(s.looping().is_some());
        assert!(
            s.transcript
                .iter()
                .any(|entry| entry.text == t!(loop_replaces_goal)),
            "the loop took the paused goal off without saying so"
        );
    }

    /// The check already in flight is one request, so a goal paused behind it gets a verdict that
    /// was asked for before the person said not now. Neither a not-met nor a failure may act on a
    /// goal they chose to keep, and nothing may be announced about it.
    #[test]
    fn a_verdict_after_the_goal_was_paused_is_neither_acted_on_nor_announced() {
        use bravebot_agent::goal::Verdict;
        for judged in [
            Ok(Verdict::NotMet {
                reason: "nothing above runs the tests".to_string(),
            }),
            Ok(Verdict::Met {
                reason: "the run above exits 0".to_string(),
            }),
            Err("the request failed".to_string()),
        ] {
            let mut s = session();
            s.start_goal("cargo test exits 0".to_string());
            s.pause_goal();
            let said = s.transcript.len();

            assert_eq!(s.goal_judged(judged.clone()), None, "{judged:?}");

            let goal = s.goal().expect("a verdict ended a paused goal");
            assert!(goal.is_paused());
            assert_eq!(goal.rounds(), 0, "a verdict counted a round");
            assert_eq!(s.transcript.len(), said, "{judged:?} was announced");
            assert_eq!(s.turns, 0, "a verdict started a turn");
        }
    }

    #[test]
    fn empty_input_does_not_submit() {
        let mut s = session();
        assert!(s.submit().is_none());
        s.type_char(' ');
        assert!(s.submit().is_none());
        assert_eq!(s.status, Status::Idle);
    }

    /// What a user types during a turn is kept, and still cannot start a second one.
    ///
    /// The typing used to be dropped, so a user writing during a slow turn watched their words
    /// go nowhere and had nothing on the screen to tell them why. Refusing to *send* is what
    /// keeps two turns from ever being in flight; refusing to accept the letters bought nothing.
    #[test]
    fn typing_during_a_turn_is_kept_but_cannot_send() {
        let mut s = session();
        for c in "first".chars() {
            s.type_char(c);
        }
        s.submit();
        assert_eq!(s.status, Status::Working);

        for c in "second".chars() {
            s.type_char(c);
        }
        assert_eq!(s.input, "second", "typing was dropped mid-turn");
        assert!(s.submit().is_none(), "a second turn was allowed to start");
        assert_eq!(s.input, "second", "a refused send took the line with it");
    }

    /// A stopped turn puts its prompt back, but not over the top of something the user typed
    /// while it ran: the newer of the two is the one they meant. The older one has nowhere to go
    /// then, so it stays sent and marked stopped. Un-sent anyway it would be in no transcript, no
    /// history and no box, and the words would be gone with no way to ask for them back.
    #[test]
    fn a_turn_stopped_over_a_typed_line_keeps_the_line_and_the_prompt() {
        let mut s = session();
        for c in "first".chars() {
            s.type_char(c);
        }
        let prompt = s.submit().expect("a prompt");

        for c in "wait".chars() {
            s.type_char(c);
        }
        s.restore(prompt);

        assert_eq!(s.input, "wait", "the restored prompt overwrote the typing");
        assert_eq!(s.status, Status::Idle);
        assert_eq!(
            s.transcript.first().map(|entry| entry.text.as_str()),
            Some("first"),
            "the prompt was dropped from the transcript with nowhere to go"
        );
        assert_eq!(
            s.transcript.last().map(|entry| entry.text.as_str()),
            Some("turn 1 cancelled"),
            "the prompt that stayed sent was not marked stopped"
        );
        assert!(
            s.history.entries().is_empty(),
            "cancelled input stays out of recall"
        );
    }

    #[test]
    fn completing_a_turn_returns_to_idle() {
        let mut s = session();
        s.type_char('a');
        s.submit();
        s.complete("the reply", Vec::new(), 0);

        assert_eq!(s.status, Status::Idle);
        assert_eq!(s.transcript.len(), 2);
        assert_eq!(s.transcript[1].speaker, Speaker::Assistant);
    }

    #[test]
    fn a_failure_also_returns_to_idle() {
        let mut s = session();
        s.type_char('a');
        s.submit();
        s.fail("something went wrong", went_wrong());

        assert_eq!(s.status, Status::Idle);
        assert_eq!(s.transcript[1].speaker, Speaker::Failure);
    }

    #[test]
    fn a_completed_turn_keeps_its_trail() {
        let mut s = session();
        s.type_char('a');
        s.submit();
        s.complete(
            "reply",
            vec![bravebot_session::audit::as_line(
                &bravebot_core::event::Event::Observed {
                    capability: bravebot_core::capability::Capability::FileRead,
                    label: Label::untrusted_private(),
                },
                None,
            )],
            0,
        );
        assert_eq!(s.transcript[1].trail.len(), 1);
    }

    #[test]
    fn the_trail_can_be_toggled() {
        let mut s = session();
        assert!(!s.show_trail);
        s.toggle_trail();
        assert!(s.show_trail);
        s.toggle_trail();
        assert!(!s.show_trail);
    }

    #[test]
    fn scrolling_does_not_underflow() {
        let mut s = session();
        s.scroll_down(5);
        assert_eq!(s.scroll, 0);
        s.scroll_up(3);
        assert_eq!(s.scroll, 3);
        s.scroll_down(10);
        assert_eq!(s.scroll, 0);
    }

    #[test]
    fn submitting_resets_the_scroll_position() {
        let mut s = session();
        s.scroll_up(10);
        s.type_char('a');
        s.submit();
        assert_eq!(s.scroll, 0, "a new turn should return to the latest output");
    }

    #[test]
    fn quitting_is_observable() {
        let mut s = session();
        assert!(!s.is_quitting());
        s.quit();
        assert!(s.is_quitting());
    }

    /// The state before some turn, for a test that only needs a point to exist.
    fn snapshot_before(turns: usize) -> bravebot_session::sessions::TurnSnapshot {
        bravebot_session::sessions::TurnSnapshot {
            conversation: bravebot_agent::Conversation::new().snapshot(),
            turns,
            tokens: 10,
            split: Default::default(),
            spend: std::collections::BTreeMap::new(),
            timing: std::collections::BTreeMap::new(),
            cached: None,
            cached_prompt_tokens: None,
            trust: bravebot_core::trust::TrustStore::new("/work"),
            programs: bravebot_core::programs::TrustedPrograms::default(),
            transcript_len: turns,
            title: "a session".to_string(),
            was_wrote: true,
            work: None,
            written: None,
        }
    }

    /// The prompts a resumed record holds are this session's own, since the person is carrying on
    /// the conversation they were sent in; narrowing the walk to this session's prompts lands on
    /// the prompt they typed a minute before quitting, and Up does not go past it.
    #[test]
    fn a_resumed_sessions_own_prompts_are_in_its_session_scope() {
        use bravebot_aichat::protocol::Message;

        let mut conversation = bravebot_agent::Conversation::new();
        let mut recorded = session();
        let at = conversation.recounted().len();
        for ch in "mine before".chars() {
            recorded.type_char(ch);
        }
        recorded.submit().unwrap();
        recorded.prompt_recorded(at);
        recorded.complete("", Vec::new(), 0);
        conversation.push(Message::user("mine before"));
        conversation.push(Message::assistant("ok"));
        recorded.record_turn(at, &conversation);

        let mut s = session();
        s.history = crate::history::History::from_entries(vec![
            bravebot_session::store::Entry::sent("mine before", None),
            bravebot_session::store::Entry::sent("somebody else's", None),
        ]);
        assert_eq!(s.history.next_scope(), None);
        s.replay(
            &conversation,
            "a title",
            &bravebot_session::sessions::Recalled {
                history: Some(recorded.turn_history().to_vec()),
                turns: Some(recorded.turns),
                trails: Default::default(),
                todos: Default::default(),
                asides: Vec::new(),
                started: None,
            },
        );
        s.recall_older();
        assert_eq!(s.input, "somebody else's");
        assert_eq!(s.history.next_scope(), Some(crate::history::Scope::Session));
        s.cycle_history_scope();
        assert_eq!(s.input, "mine before");
        s.recall_older();
        assert_eq!(
            s.input, "mine before",
            "Up walked into another session's prompt"
        );
    }

    /// A cancelled turn's prompt left the history when it was cancelled, so resuming does not
    /// hand it the entry of another session that has the same words and was sent while this one
    /// was running.
    #[test]
    fn a_cancelled_turn_of_a_resumed_record_is_given_no_entry() {
        use bravebot_aichat::protocol::Message;
        use bravebot_session::sessions::StoredOutcome;
        use bravebot_session::sessions::StoredTurn;

        let mut conversation = bravebot_agent::Conversation::new();
        conversation.push(Message::user("kept"));
        conversation.push(Message::assistant("ok"));
        let turn = |number, prompt: &str, start, end, outcome| StoredTurn {
            number,
            prompt: Some(prompt.to_string()),
            start,
            end,
            prompt_offset: Some(0),
            reset_context: false,
            outcome: Some(outcome),
        };
        let turns = vec![
            turn(1, "kept", 0, 2, StoredOutcome::Completed),
            turn(
                2,
                "retry it",
                2,
                2,
                StoredOutcome::Cancelled {
                    reason: "turn 2 cancelled".to_string(),
                },
            ),
        ];
        let sent = |prompt: &str, at| bravebot_session::store::Entry {
            prompt: prompt.to_string(),
            at: Some(at),
            project: None,
        };

        let mut s = session();
        s.history = crate::history::History::from_entries(vec![
            sent("kept", 1_000),
            sent("retry it", 1_005),
        ]);
        s.replay(
            &conversation,
            "a title",
            &bravebot_session::sessions::Recalled {
                history: Some(turns),
                turns: Some(2),
                trails: Default::default(),
                todos: Default::default(),
                asides: Vec::new(),
                started: Some(900),
            },
        );

        s.recall_older();
        assert_eq!(s.input, "retry it");
        s.cycle_history_scope();
        assert_eq!(
            s.input, "kept",
            "a prompt of another session was counted as this one's"
        );
        s.recall_older();
        assert_eq!(
            s.input, "kept",
            "the session scope held more than its one prompt"
        );
    }

    /// An index into the transcript belongs to the process that drew it. A resumed session draws
    /// another, opening with a line saying it was resumed, so a point read off a record has to
    /// find its place again or a rewind would take the transcript back further than the turn.
    #[test]
    fn a_restored_point_finds_its_place_in_the_transcript_it_comes_back_into() {
        use bravebot_aichat::protocol::Message;

        let mut conversation = bravebot_agent::Conversation::new();
        conversation.push(Message::user("add a line to notes.md"));
        conversation.push(Message::assistant("added"));
        conversation.push(Message::user("add a second line"));
        conversation.push(Message::assistant("added"));

        let mut s = session();
        s.replay(
            &conversation,
            "a title",
            &bravebot_session::sessions::Recalled {
                history: None,
                turns: None,
                trails: Default::default(),
                todos: Default::default(),
                asides: Vec::new(),
                started: None,
            },
        );

        // Recorded against a transcript that opened with the prompt, where the second turn
        // began at entry two. This one opens with the resumed line, so it begins at entry three.
        let mut point = RewindPoint {
            coverage: Default::default(),
            snapshot: snapshot_before(1),
            backups: Vec::new(),
            prompt: "add a second line".into(),
        };
        let mut before = bravebot_agent::Conversation::new();
        before.push(Message::user("add a line to notes.md"));
        before.push(Message::assistant("added"));
        point.snapshot.conversation = before.snapshot();
        point.snapshot.transcript_len = 2;

        s.restore_rewind_points(vec![point], &conversation);

        let at = s.rewind.points()[0].snapshot.transcript_len;
        assert_eq!(
            s.transcript[at].speaker,
            Speaker::User,
            "the point did not land on the prompt of the turn it undoes"
        );
        assert_eq!(s.transcript[at].text, "add a second line");
    }

    /// A shell-mode command puts a line in the conversation without being a turn, so a replayed
    /// transcript holds more prompts than the session counted turns. Placing a restored point by
    /// counting prompts would land it on the shell line and rewind a turn too far.
    #[test]
    fn a_shell_command_in_the_conversation_does_not_move_a_restored_point() {
        use bravebot_aichat::protocol::Message;

        let mut before = bravebot_agent::Conversation::new();
        before.push(Message::user("add a line to notes.md"));
        before.push(Message::assistant("added"));
        before.push(Message::user(
            "I ran `ls` in the shell myself. It printed: notes.md",
        ));

        let mut conversation = bravebot_agent::Conversation::restored(before.snapshot());
        conversation.push(Message::user("add a second line"));
        conversation.push(Message::assistant("added"));

        let mut s = session();
        s.replay(
            &conversation,
            "a title",
            &bravebot_session::sessions::Recalled {
                history: None,
                turns: None,
                trails: Default::default(),
                todos: Default::default(),
                asides: Vec::new(),
                started: None,
            },
        );

        let mut point = RewindPoint {
            coverage: Default::default(),
            snapshot: snapshot_before(1),
            backups: Vec::new(),
            prompt: "add a second line".into(),
        };
        point.snapshot.conversation = before.snapshot();

        s.restore_rewind_points(vec![point], &conversation);

        let at = s.rewind.points()[0].snapshot.transcript_len;
        assert_eq!(
            s.transcript[at].text, "add a second line",
            "the point landed on the shell line rather than the prompt"
        );
    }

    /// Clearing drops the exchange, which is the whole point: a fresh context.
    #[test]
    fn clearing_drops_the_transcript_and_what_it_spent() {
        let mut s = session();
        s.type_char('a');
        s.submit();
        s.complete("an answer", Vec::new(), 500);
        assert!(!s.transcript.is_empty());

        s.clear();
        assert!(s.transcript.is_empty(), "the transcript survived");
        assert_eq!(s.turns, 0);
        assert_eq!(s.tokens, 0, "the spend survived");
        assert_eq!(s.status, Status::Idle);
        assert!(
            s.rewind.points().is_empty(),
            "the rewind points survived clear"
        );
    }

    /// A cache figure describes the exchange that clearing throws away, and the panel prints it
    /// beside a spend that clearing sets back to zero. Keeping it would report a cache hit for a
    /// conversation nobody can read, next to a cost of nothing.
    #[test]
    fn clearing_forgets_what_the_last_turn_read_out_of_the_cache() {
        let mut s = session();
        s.served_from_cache(
            bravebot_aichat::protocol::Cached {
                read_tokens: 900,
                written_tokens: 100,
                stated: true,
            },
            1_000,
        );
        assert!(s.cached().is_some(), "the figure was never recorded");

        s.clear();
        assert_eq!(s.cached(), None, "the cache figure survived clear");
        assert_eq!(
            s.cached_prompt_tokens(),
            None,
            "the cache rate denominator survived clear"
        );
    }

    /// The panel reports the last turn's split, so anything that changes which turn is the last one
    /// has to move the figure with it. Rewinding a turn puts back what the turn before it read, and
    /// a turn that measured nothing leaves nothing to report rather than the turn before it.
    #[test]
    fn the_cache_figure_follows_which_turn_is_the_last_one() {
        let mut s = session();
        let first = bravebot_aichat::protocol::Cached {
            read_tokens: 400,
            written_tokens: 50,
            stated: true,
        };
        s.served_from_cache(first, 500);
        s.served_from_cache(
            bravebot_aichat::protocol::Cached {
                read_tokens: 900,
                written_tokens: 100,
                stated: true,
            },
            1_000,
        );

        s.restore_cache(Some(first), Some(500));
        assert_eq!(
            s.cached(),
            Some(first),
            "rewinding did not put back the earlier turn's figure"
        );
        assert_eq!(
            s.cached_prompt_tokens(),
            Some(500),
            "rewinding did not put back the earlier turn's prompt total"
        );

        s.restore_cache(None, None);
        assert_eq!(
            s.cached(),
            None,
            "a turn that measured nothing left the one before it on the panel"
        );
        assert_eq!(
            s.cached_prompt_tokens(),
            None,
            "a turn that measured nothing left the earlier rate denominator"
        );
    }

    /// What belongs to the user rather than to the session survives, since none of it is a
    /// permission over the workspace and re-asking would forget something told once. The trust map
    /// is the opposite case and is not kept, but it does not live here: the loop drops it and asks
    /// again.
    #[test]
    fn clearing_keeps_what_the_user_chose() {
        let mut s = session();
        s.choose_model("claude-3-sonnet", &a_config());
        s.type_char('a');
        s.submit();
        s.complete("an answer", Vec::new(), 10);

        s.clear();
        assert_eq!(
            s.model(),
            Some("claude-3-sonnet"),
            "the model was forgotten"
        );
        assert_eq!(s.confinement, "kernel-enforced");
        assert_eq!(s.history.len(), 1, "the prompt history was dropped");
    }

    /// A prompt half-typed when the user cleared is still a prompt they meant to send.
    #[test]
    fn clearing_leaves_the_input_line_alone() {
        let mut s = session();
        for c in "half a thought".chars() {
            s.type_char(c);
        }
        s.clear();
        assert_eq!(s.input, "half a thought");
    }

    /// Nothing belonging to the turn just finished may appear beneath the next one's work.
    ///
    /// Asserted between turns rather than during one, because that is the only moment `/clear` can
    /// happen: a running turn does not accept Enter, so the line waits until it ends.
    #[test]
    fn clearing_forgets_the_previous_turn() {
        let mut s = session();
        s.type_char('a');
        s.submit();
        s.set_todos(bravebot_core::todo::rows(&bravebot_core::todo::List::new(
            vec![bravebot_core::todo::Item::new(
                "something",
                bravebot_core::todo::Status::Active,
            )],
        )));
        s.complete("an answer", Vec::new(), 10);
        s.scroll_up(5);

        s.clear();
        assert!(s.todos.is_empty(), "a task list outlived the turn");
        assert!(s.indicator().is_none(), "the indicator outlived the turn");
        assert_eq!(s.scroll, 0, "the scroll position outlived the transcript");
        assert!(
            s.todos_by_turn().is_empty(),
            "a finished turn's list would still be written to the new session"
        );
    }

    /// A turn that reported rows and then an empty list keeps those rows as its plan whichever way
    /// it ends. `take_todos` is what hands them to the closing entry, so a failure or a stop that
    /// left `reported` behind would show nothing, or the turn before's plan, with `todos` empty
    /// either way.
    #[test]
    fn a_failed_or_stopped_turn_after_an_empty_report_keeps_its_plan() {
        let rows = || {
            bravebot_core::todo::rows(&bravebot_core::todo::List::new(vec![
                bravebot_core::todo::Item::new("the plan", bravebot_core::todo::Status::Active),
            ]))
        };
        // The closing entry is what keeps the plan: `plan()` also reads the live copy, which
        // stays whether or not the entry got it.
        let texts = |s: &Session| -> Vec<String> {
            let entry = s.transcript.last().expect("the turn closed with an entry");
            entry.todos.iter().map(|row| row.content.clone()).collect()
        };

        let mut failed = session();
        failed.type_char('a');
        failed.submit();
        failed.set_todos(rows());
        failed.set_todos(Vec::new());
        failed.fail("went wrong", went_wrong());
        assert_eq!(texts(&failed), ["the plan"], "a failed turn lost its plan");

        let mut stopped = session();
        stopped.type_char('a');
        stopped.submit();
        stopped.set_todos(rows());
        stopped.set_todos(Vec::new());
        // Something queued behind the turn keeps its prompt sent, so the stop is recorded.
        stopped.type_char('b');
        assert!(stopped.queue());
        stopped.stopped(Some(0));
        stopped.restore("a");
        assert_eq!(
            texts(&stopped),
            ["the plan"],
            "a stopped turn lost its plan"
        );
    }

    /// A plan is discarded where its turn is: a rewind removes the turns it described, and an
    /// un-sent prompt was never a turn. Neither may leave the plan the empty report kept, or the
    /// panel would show work no transcript has.
    #[test]
    fn a_rewind_or_an_unsent_prompt_leaves_no_plan_after_an_empty_report() {
        let rows = || {
            bravebot_core::todo::rows(&bravebot_core::todo::List::new(vec![
                bravebot_core::todo::Item::new("the plan", bravebot_core::todo::Status::Active),
            ]))
        };

        let mut rewound = session();
        rewound.type_char('a');
        rewound.submit();
        rewound.set_todos(rows());
        rewound.set_todos(Vec::new());
        rewound.rewind_history();
        assert!(rewound.plan().is_empty(), "a rewind left the plan");

        let mut unsent = session();
        unsent.type_char('a');
        unsent.submit();
        unsent.set_todos(rows());
        unsent.set_todos(Vec::new());
        unsent.stopped(Some(0));
        unsent.restore("a");
        assert!(unsent.plan().is_empty(), "an un-sent prompt left a plan");
    }

    /// A report reads as a block, so both columns line up: an aside starting wherever its value
    /// happened to end is harder to read than no column at all.
    #[test]
    fn a_report_lines_its_columns_up() {
        let mut s = session();
        s.report(crate::status::Report {
            lines: vec![
                crate::status::Line {
                    label: "Model".to_string(),
                    value: "a-long-model-name".to_string(),
                    note: "chosen".to_string(),
                },
                crate::status::Line {
                    label: "Endpoint".to_string(),
                    value: "dev".to_string(),
                    note: "premium".to_string(),
                },
            ],
        });

        let notes: Vec<&str> = s.transcript.iter().map(|e| e.text.as_str()).collect();
        let column_of = |line: &str, word: &str| line.find(word).expect("the word is on the line");
        assert_eq!(
            column_of(notes[0], "a-long-model-name"),
            column_of(notes[1], "dev"),
            "the values did not line up: {notes:?}"
        );
        assert_eq!(
            column_of(notes[0], "chosen"),
            column_of(notes[1], "premium"),
            "the notes did not line up: {notes:?}"
        );
    }

    /// A row with no aside must not have its value padded, or one long value would push every note
    /// across the screen.
    #[test]
    fn a_row_with_no_note_is_not_padded() {
        let mut s = session();
        s.report(crate::status::Report {
            lines: vec![crate::status::Line {
                label: "Session".to_string(),
                value: "a name".to_string(),
                note: String::new(),
            }],
        });
        assert_eq!(s.transcript[0].text, "Session  a name");
    }

    /// What `/cost` put in the transcript, without the lines that were already there.
    fn spending(session: &mut Session) -> Vec<String> {
        let before = session.transcript.len();
        session.report_spend();
        session.transcript[before..]
            .iter()
            .map(|entry| entry.text.clone())
            .collect()
    }

    /// The one line that carries a word, so a test names the row it means rather than its index.
    fn row<'a>(lines: &'a [String], word: &str) -> &'a str {
        let mut found = lines.iter().filter(|line| line.contains(word));
        let line = found
            .next()
            .unwrap_or_else(|| panic!("no line says {word}: {lines:?}"));
        assert!(found.next().is_none(), "{word} is on two lines: {lines:?}");
        line
    }

    /// A session total tells twenty even turns and one turn that ran away apart not at all, and
    /// those want different fixes. Only a figure per turn distinguishes them, so each turn's has
    /// to reach a line of its own rather than being added into the total and lost.
    #[test]
    fn what_each_turn_spent_is_reported_turn_by_turn() {
        let mut s = session();

        s.type_char('a');
        s.submit();
        s.complete("first", Vec::new(), 1_000);

        s.type_char('b');
        s.submit();
        s.complete("second", Vec::new(), 9_000);

        let lines = spending(&mut s);

        assert!(
            row(&lines, "This session").contains("10.0k tokens"),
            "the session total is wrong: {lines:?}"
        );
        assert!(
            row(&lines, "Turn 1").contains("1.0k tokens"),
            "the first turn's spend is wrong: {lines:?}"
        );
        assert!(
            row(&lines, "Turn 2").contains("9.0k tokens"),
            "the second turn's spend is wrong: {lines:?}"
        );
    }

    /// The runaway turn is the reason to ask, and a column of raw counts leaves the reader
    /// dividing each one by the total themselves to find it.
    #[test]
    fn each_turn_is_reported_as_a_share_of_the_session() {
        let mut s = session();
        s.restore_spend(
            10_000,
            std::collections::BTreeMap::from([(1, 1_000), (2, 9_000)]),
        );

        let lines = spending(&mut s);

        assert!(
            row(&lines, "Turn 1").contains("10%"),
            "the first turn's share is wrong: {lines:?}"
        );
        assert!(
            row(&lines, "Turn 2").contains("90%"),
            "the second turn's share is wrong: {lines:?}"
        );
    }

    /// An aside or a run asked before the first prompt is in the session total, so it is shown.
    /// It is not a turn, and giving it a turn's number would file it under work nobody did.
    #[test]
    fn what_was_spent_before_the_first_turn_is_not_reported_as_a_turn() {
        let mut s = session();
        s.restore_spend(
            1_000,
            std::collections::BTreeMap::from([(0, 250), (1, 750)]),
        );

        let lines = spending(&mut s);

        assert!(
            row(&lines, "Before turn 1").contains("250 tokens"),
            "the leading entry is wrong: {lines:?}"
        );
        assert!(
            !lines.iter().any(|line| line.contains("Turn 0")),
            "the leading entry was given a turn number: {lines:?}"
        );
    }

    /// A record written before turns were charged separately keeps a total and no breakdown. Read
    /// as a session that spent nothing it would contradict the total on the line above it, and the
    /// total is the figure that is real.
    #[test]
    fn a_total_with_no_breakdown_does_not_read_as_a_session_that_spent_nothing() {
        let mut recorded = session();
        recorded.restore_spend(4_200, std::collections::BTreeMap::new());
        let with_a_total = spending(&mut recorded);

        let spent_nothing = spending(&mut session());

        assert!(
            row(&with_a_total, "This session").contains("4.2k tokens"),
            "the total went missing: {with_a_total:?}"
        );
        assert!(
            row(&with_a_total, "not recorded against any turn").contains("4.2k tokens"),
            "the whole total was left unaccounted for in silence: {with_a_total:?}"
        );
        assert_ne!(
            with_a_total, spent_nothing,
            "a session with a total said what a session with nothing says"
        );
    }

    /// Resuming a record that kept no breakdown and then taking a turn leaves a session whose rows
    /// account for a fraction of its total. The rows are read against that total, so a remainder
    /// nobody names reads as arithmetic that does not work rather than as spend from before the
    /// resume.
    #[test]
    fn spend_the_turns_do_not_account_for_is_reported_rather_than_dropped() {
        let mut s = session();
        s.restore_spend(10_000, std::collections::BTreeMap::from([(1, 2_000)]));

        let lines = spending(&mut s);

        assert!(
            row(&lines, "not recorded against any turn").contains("8.0k tokens"),
            "the unaccounted spend went missing: {lines:?}"
        );
    }

    /// Asking before anything has been sent is an ordinary thing to do, and a row of zeroes reads
    /// as a measurement rather than as an answer that nothing has happened.
    #[test]
    fn a_session_that_has_spent_nothing_says_so() {
        let lines = spending(&mut session());

        assert_eq!(
            lines.len(),
            1,
            "a breakdown was drawn for no turns: {lines:?}"
        );
        assert!(
            row(&lines, "This session").contains("nothing spent yet"),
            "{lines:?}"
        );
    }

    #[test]
    fn a_session_starts_with_no_model_chosen() {
        assert_eq!(session().model(), None);
    }

    #[test]
    fn choosing_a_model_is_observable() {
        let mut s = session();
        s.choose_model("claude-3-sonnet", &a_config());
        assert_eq!(s.model(), Some("claude-3-sonnet"));
    }

    /// Asking is what a session opens in, which is what every session did before a mode could be
    /// chosen: the mode nobody picked cannot be one that stops putting writes to a person.
    #[test]
    fn a_session_starts_by_asking_about_everything() {
        assert_eq!(
            session().permission_mode(),
            bravebot_agent::PermissionMode::Ask
        );
    }

    /// A mode belongs to the sitting somebody chose it in, so cycling one is not a change to the
    /// session's saved state. What a resume restores is the record, and the mode is not part of it.
    #[test]
    fn cycling_the_mode_changes_nothing_a_resume_would_read() {
        let mut session = session();
        session.cycle_permission_mode();
        assert_ne!(
            session.permission_mode(),
            bravebot_agent::PermissionMode::Ask,
            "the mode did not move, so this test proves nothing"
        );
        // Everything a session hands the record, unmoved by the press above.
        assert_eq!(session.turns, 0);
        assert_eq!(session.tokens, 0);
        assert!(session.todos.is_empty());
        assert_eq!(session.model(), None);
    }
    /// The indicator only exists while a turn is in flight.
    #[test]
    fn the_indicator_appears_only_while_working() {
        let mut s = session();
        assert!(s.indicator().is_none());
        s.type_char('a');
        s.submit();
        assert!(s.indicator().is_some());
        s.complete("reply", Vec::new(), 0);
        assert!(s.indicator().is_none());
    }

    /// Each turn advances the word, so a new turn is visibly a new turn.
    #[test]
    fn each_turn_gets_a_different_word() {
        let mut s = session();
        s.type_char('a');
        s.submit();
        let first = s.indicator().expect("working").verb;
        s.complete("r", Vec::new(), 0);

        s.type_char('b');
        s.submit();
        let second = s.indicator().expect("working").verb;
        assert_ne!(first, second);
    }

    /// A `/btw` question asked with no turn running is called that on the indicator, in place of the
    /// turn's own word, for as long as it is out. Rejects a label that outlives the request: the
    /// next summary, which has no word of its own at rest, would be called an answer.
    #[test]
    fn a_question_asked_at_rest_is_named_on_the_indicator_until_it_ends() {
        let mut s = session();
        s.begin_aside();
        let unnamed = s.indicator().expect("working").verb;
        assert_ne!(
            unnamed,
            t!(indicator_answering),
            "the label was always there"
        );

        s.answering_a_question();
        assert_eq!(
            s.indicator().expect("working").verb,
            t!(indicator_answering)
        );

        s.end_aside(0);
        s.begin_aside();
        assert_ne!(
            s.indicator().expect("working").verb,
            t!(indicator_answering),
            "the label outlived the question"
        );
    }

    /// The count is for the session, not the last turn: the question it answers is what the
    /// whole conversation has cost.
    #[test]
    fn tokens_accumulate_across_turns() {
        let mut s = session();
        s.type_char('a');
        s.submit();
        s.complete("r", Vec::new(), 1_000);
        assert_eq!(s.tokens, 1_000);

        s.type_char('b');
        s.submit();
        s.complete("r", Vec::new(), 500);
        assert_eq!(s.tokens, 1_500);
    }

    /// A failed turn must stop the clock, or an idle session would keep counting.
    #[test]
    fn a_failure_stops_the_clock() {
        let mut s = session();
        s.type_char('a');
        s.submit();
        s.fail("error", went_wrong());
        assert_eq!(s.elapsed(), Duration::ZERO);
        assert!(s.indicator().is_none());
    }

    #[test]
    fn an_idle_session_has_no_elapsed_time() {
        assert_eq!(session().elapsed(), Duration::ZERO);
    }
    #[test]
    fn clearing_discards_the_input() {
        let mut s = session();
        for c in "hello".chars() {
            s.type_char(c);
        }
        s.clear_input();
        assert!(s.input.is_empty());
    }

    /// Input belongs to the idle state. Every other editing method is guarded the same way, and
    /// an unguarded clear would let a stray key empty a field the user had not touched.
    #[test]
    fn clearing_is_refused_while_a_turn_is_running() {
        let mut s = session();
        for c in "kept".chars() {
            s.type_char(c);
        }
        s.submit();
        // `submit` takes the text, and typing during the turn is how a user puts more back.
        for c in "mid-turn".chars() {
            s.type_char(c);
        }

        s.clear_input();
        assert_eq!(s.input, "mid-turn", "the input was cleared mid-turn");
    }
    /// Cancelling returns the prompt for editing, which is the point of cancelling rather than
    /// waiting: the text is not lost.
    #[test]
    fn restoring_puts_the_prompt_back_and_returns_to_idle() {
        let mut s = session();
        for c in "half an idea".chars() {
            s.type_char(c);
        }
        let prompt = s.submit().expect("submitted");
        assert_eq!(s.status, Status::Working);

        s.restore(prompt);

        assert_eq!(s.input, "half an idea");
        assert_eq!(s.status, Status::Idle);
        assert!(s.indicator().is_none(), "the indicator kept running");
    }

    /// The cancelled prompt is removed from the transcript: it produced nothing, and leaving it
    /// would read as a question that went unanswered.
    #[test]
    fn restoring_removes_the_unanswered_prompt() {
        let mut s = session();
        for c in "question".chars() {
            s.type_char(c);
        }
        let prompt = s.submit().expect("submitted");
        assert_eq!(s.transcript.len(), 1);

        s.restore(prompt);
        assert!(
            s.transcript.is_empty(),
            "the prompt was left in the transcript"
        );
    }

    /// A rewound prompt comes back for editing, which is what makes `/undo` a way to try the
    /// same request differently rather than only a way to throw the turn away.
    #[test]
    fn a_returned_prompt_lands_in_the_box_as_a_prompt() {
        let mut s = session();
        s.type_char('!');
        assert!(s.shell, "shell mode did not arm");

        s.return_prompt("rewrite the parser");

        assert_eq!(s.input, "rewrite the parser");
        assert!(
            !s.shell,
            "the returned prompt landed behind a command marker"
        );
    }

    /// Only into an empty box. A line typed after the turn was sent is what the person is looking
    /// at, and the returning prompt written over it would cost them that line.
    #[test]
    fn a_returned_prompt_does_not_overwrite_a_line_being_typed() {
        let mut s = session();
        for c in "a newer thought".chars() {
            s.type_char(c);
        }

        s.return_prompt("rewrite the parser");

        assert_eq!(s.input, "a newer thought");
    }

    /// The other half of the refusal: a turn that is still running keeps its prompt sent. A
    /// prompt arriving in the box mid-turn would be a line the person did not type, waiting to be
    /// sent again on top of the work already going.
    ///
    /// The status is reached by submitting rather than by setting the field, so the test fails if
    /// submitting stops leaving the session busy.
    #[test]
    fn a_returned_prompt_is_refused_while_a_turn_is_running() {
        let mut s = session();
        s.type_char('a');
        s.submit().expect("submitted");
        assert_ne!(
            s.status,
            Status::Idle,
            "submitting left the session idle, so this test no longer reaches the refusal"
        );
        assert!(s.input.is_empty(), "submitting left the box holding text");

        s.return_prompt("rewrite the parser");

        assert!(
            s.input.is_empty(),
            "a prompt was put back into the box while a turn was running: {:?}",
            s.input
        );
    }

    /// Earlier exchanges are untouched, so cancelling does not eat the conversation.
    #[test]
    fn restoring_keeps_earlier_exchanges() {
        let mut s = session();
        s.type_char('a');
        let first = s.submit().expect("submitted");
        s.complete("an answer", Vec::new(), 0);
        assert_eq!(s.transcript.len(), 2);
        let _ = first;

        s.type_char('b');
        let second = s.submit().expect("submitted");
        s.restore(second);

        assert_eq!(s.transcript.len(), 2, "an earlier exchange was removed");
    }
    /// A submitted prompt is recallable afterwards.
    #[test]
    fn submitting_records_the_prompt_in_history() {
        let mut s = session();
        for c in "a question".chars() {
            s.type_char(c);
        }
        s.submit().expect("submitted");
        s.complete("answer", Vec::new(), 0);

        assert_eq!(s.history.len(), 1);
        s.recall_older();
        assert_eq!(s.input, "a question");
    }

    /// A cancelled prompt goes back into the box, so it must leave history rather than being
    /// offered from two places at once.
    #[test]
    fn cancelling_pops_the_prompt_from_history() {
        let mut s = session();
        for c in "abandoned".chars() {
            s.type_char(c);
        }
        let prompt = s.submit().expect("submitted");
        assert_eq!(s.history.len(), 1);

        s.restore(prompt);
        assert_eq!(s.input, "abandoned");
        assert!(
            s.history.is_empty(),
            "the cancelled prompt stayed in history"
        );
    }

    /// Enter mid-turn used to do nothing at all: the line sat in the box until the person
    /// noticed the turn had ended and pressed it again. It goes now, and waits its turn.
    #[test]
    fn a_prompt_sent_while_a_turn_runs_waits_for_it() {
        let mut s = session();
        for c in "first".chars() {
            s.type_char(c);
        }
        s.submit().expect("submitted");

        for c in "second".chars() {
            s.type_char(c);
        }
        assert!(s.queue(), "the line was not taken");
        assert!(s.input.is_empty(), "the line stayed in the box");
        assert_eq!(s.queued.len(), 1);

        // Still one turn: queueing is not starting.
        assert_eq!(s.turns, 1);
        assert_eq!(
            s.transcript.iter().filter(|e| e.text == "second").count(),
            0,
            "a prompt that has not been sent was written into the transcript"
        );
    }

    /// It goes when the turn it waited for is over, and not before. Sending it while the first
    /// was still running is the thing a running turn refuses.
    #[test]
    fn a_waiting_prompt_goes_when_the_turn_ends() {
        let mut s = session();
        s.type_char('a');
        s.submit().expect("submitted");
        for c in "second".chars() {
            s.type_char(c);
        }
        s.queue();

        assert!(
            s.send_queued().is_none(),
            "it went while a turn was running"
        );

        s.complete("an answer", Vec::new(), 0);
        assert_eq!(s.send_queued().as_deref(), Some("second"));
        assert_eq!(s.status, Status::Working);
        assert_eq!(s.turns, 2);
        assert!(s.queued.is_empty());
        assert!(s.send_queued().is_none(), "it went twice");
    }

    /// Typed in one order, sent in that order. A queue that reordered what somebody said would
    /// be worse than one that dropped it.
    #[test]
    fn waiting_prompts_go_in_the_order_they_were_typed() {
        let mut s = session();
        s.type_char('a');
        s.submit().expect("submitted");
        for line in ["second", "third"] {
            for c in line.chars() {
                s.type_char(c);
            }
            s.queue();
        }
        assert_eq!(s.queued.len(), 2);

        s.complete("an answer", Vec::new(), 0);
        assert_eq!(s.send_queued().as_deref(), Some("second"));
        s.complete("another", Vec::new(), 0);
        assert_eq!(s.send_queued().as_deref(), Some("third"));
    }

    /// A prompt with others waiting behind it stays sent. The box is about to be needed for the
    /// next of them, and un-sending this one would put a line back there while the turns it was
    /// sent before go on running, out of the order the person typed them in.
    #[test]
    fn a_stopped_prompt_stays_sent_where_others_are_waiting() {
        let mut s = session();
        for c in "first".chars() {
            s.type_char(c);
        }
        s.submit().expect("submitted");
        for c in "second".chars() {
            s.type_char(c);
        }
        s.queue();

        assert!(
            !s.restore("first"),
            "a prompt that stayed sent was reported as un-sent"
        );

        assert_eq!(s.input(), "", "the stopped prompt went back into the box");
        assert!(
            s.transcript
                .iter()
                .any(|entry| entry.speaker == Speaker::User && entry.text == "first"),
            "the stopped prompt was un-sent"
        );
        assert!(
            s.transcript
                .last()
                .is_some_and(|entry| entry.speaker == Speaker::Stopped),
            "nothing recorded that it stopped"
        );
    }

    /// And with nothing behind it there is nothing to keep the order of, so it is un-sent whole
    /// and comes back for editing, which is the point of stopping rather than waiting.
    #[test]
    fn a_stopped_prompt_comes_back_where_nothing_is_waiting() {
        let mut s = session();
        for c in "first".chars() {
            s.type_char(c);
        }
        s.submit().expect("submitted");

        assert!(
            s.restore("first"),
            "a prompt that went back to the box was reported as still sent"
        );

        assert_eq!(s.input(), "first");
    }

    /// An interjection the turn took is in the conversation the planner was given, so it is work
    /// on the screen like any other: lifting it back out would leave the transcript reading in an
    /// order that never happened, and handing the opening prompt back to the box would put one
    /// prompt in two places while its own entry stayed in the transcript as sent.
    #[test]
    fn a_stopped_turn_that_took_an_interjection_leaves_both_prompts_where_they_are() {
        let mut s = session();
        for c in "first".chars() {
            s.type_char(c);
        }
        s.submit().expect("submitted");
        for c in "second".chars() {
            s.type_char(c);
        }
        s.queue();
        s.interjected();
        assert!(s.queued.is_empty(), "the turn did not take the prompt");

        assert!(
            !s.restore("first"),
            "an opening prompt over an interjection was reported as un-sent"
        );

        assert_eq!(s.input(), "", "the stopped prompt went back into the box");
        assert_eq!(
            s.transcript
                .iter()
                .filter(|entry| entry.speaker == Speaker::User)
                .map(|entry| entry.text.as_str())
                .collect::<Vec<_>>(),
            ["first", "second"],
            "the interjection was lifted back out of the transcript"
        );
        assert!(
            s.transcript
                .last()
                .is_some_and(|entry| entry.speaker == Speaker::Stopped),
            "nothing recorded that it stopped"
        );
    }

    /// A stop is aimed at the turn in flight. The prompts behind it are ones the person typed and
    /// has not taken back, and throwing them away made stopping a turn that had gone wrong cost
    /// every prompt they had queued while it did.
    #[test]
    fn stopping_a_turn_keeps_what_was_waiting_behind_it() {
        let mut s = session();
        s.type_char('a');
        s.submit().expect("submitted");
        for c in "second".chars() {
            s.type_char(c);
        }
        s.queue();
        for c in "third".chars() {
            s.type_char(c);
        }
        s.queue();

        s.restore("a");

        assert_eq!(s.queued.len(), 2, "the stop took the queue with it");
        assert_eq!(
            s.send_queued().as_deref(),
            Some("second"),
            "it did not go on"
        );
    }

    /// A line waiting to go is a line that was sent, so it is in the history like any other.
    #[test]
    fn a_waiting_prompt_is_in_the_history_already() {
        let mut s = session();
        s.type_char('a');
        s.submit().expect("submitted");
        for c in "second".chars() {
            s.type_char(c);
        }
        s.queue();

        assert_eq!(s.history.len(), 2, "the queued line was not remembered");
        s.recall_older();
        assert_eq!(s.input, "second");
    }

    /// Nothing to queue is not a queue of nothing, and with no turn running Enter sends rather
    /// than waits.
    #[test]
    fn there_is_nothing_to_queue_when_the_line_is_blank_or_nothing_is_running() {
        let mut s = session();
        s.type_char('a');
        s.submit().expect("submitted");
        assert!(!s.queue(), "a blank line was queued");

        s.complete("an answer", Vec::new(), 0);
        for c in "next".chars() {
            s.type_char(c);
        }
        assert!(!s.queue(), "queued with no turn to wait for");
        assert_eq!(s.input, "next", "the line was taken anyway");
    }

    /// Up is how a person reaches back for what they said last, and while something is waiting the
    /// last thing they said is in the queue rather than behind them. Recalling it instead handed
    /// back a copy: the copy was edited, and the original went as it was.
    #[test]
    fn taking_the_queue_back_puts_every_waiting_prompt_in_the_box() {
        let mut s = session();
        s.type_char('a');
        s.submit().expect("submitted");
        for line in ["second", "third"] {
            for c in line.chars() {
                s.type_char(c);
            }
            s.queue();
        }

        assert!(s.unqueue(), "nothing came back");
        assert_eq!(s.input, "second\nthird");
        assert_eq!(s.caret, s.input.len(), "the caret is not where typing goes");
        assert!(s.queued.is_empty(), "a prompt was left waiting");

        s.complete("an answer", Vec::new(), 0);
        assert!(
            s.send_queued().is_none(),
            "a prompt taken back was sent anyway"
        );
    }

    /// MOUSE-28: taking back from a place in the queue gives back that prompt and the ones typed after
    /// it, in the order they were typed, and leaves the ones before it waiting and within the turn's
    /// reach. A place past the end, and one the turn has already taken the newest line from, give
    /// back nothing and leave the box as it was.
    #[test]
    fn taking_back_from_a_place_in_the_queue_gives_back_that_prompt_and_the_ones_after() {
        let mut s = session();
        s.type_char('a');
        s.submit().expect("submitted");
        let reaching = s.interjections();
        for line in ["second", "third", "fourth"] {
            for c in line.chars() {
                s.type_char(c);
            }
            s.queue();
        }

        assert!(
            !s.unqueue_from(3),
            "a place past the end gave something back"
        );
        assert!(s.input.is_empty());

        assert!(s.unqueue_from(1), "nothing came back");
        assert_eq!(s.input, "third\nfourth");
        assert_eq!(s.queued.len(), 1);
        assert_eq!(s.queued[0].prompt, "second");
        // What stayed is still on its way to the planner, and what came back is not.
        assert_eq!(reaching.take().as_deref(), Some("second"));
        assert_eq!(reaching.take(), None);
    }

    /// MOUSE-28: a prompt the turn took after the press that was meant for it is not given back, and
    /// the ones typed before it are not either, since the queue gives up its lines newest first.
    #[test]
    fn a_click_cannot_take_back_what_the_turn_has_already_been_given() {
        let mut s = session();
        s.type_char('a');
        s.submit().expect("submitted");
        let reaching = s.interjections();
        for line in ["second", "third"] {
            for c in line.chars() {
                s.type_char(c);
            }
            s.queue();
        }
        // The turn takes the oldest and then the newest, as two rounds would.
        assert_eq!(reaching.take().as_deref(), Some("second"));
        assert_eq!(reaching.take().as_deref(), Some("third"));

        assert!(!s.unqueue_from(0));
        assert!(s.input.is_empty(), "{:?}", s.input);
    }

    /// MOUSE-28: a command line a click queued was never typed, so taking the queue back does not put
    /// it in the box, where Enter would send it to the planner as words. It stays waiting and is
    /// carried out in its place among what is left, and the prompts around it come back in the order
    /// they were typed. The regression it rejects is the line given back as text with the prompts, and
    /// one dropped from the queue, which loses a click.
    #[test]
    fn a_command_line_a_click_queued_is_not_given_back_to_the_box() {
        let mut s = session();
        s.type_char('a');
        s.submit().expect("submitted");
        let reaching = s.interjections();
        for line in ["second", "third"] {
            for c in line.chars() {
                s.type_char(c);
            }
            s.queue();
            if line == "second" {
                assert!(s.queue_command_line("/mcp"), "the click was not queued");
            }
        }
        assert_eq!(s.queued.len(), 3);

        assert!(s.unqueue_from(0), "nothing came back");

        assert_eq!(s.input, "second\nthird", "the line a click made came back");
        assert_eq!(
            s.queued
                .iter()
                .map(|line| line.prompt.as_str())
                .collect::<Vec<_>>(),
            vec!["/mcp"],
            "the click did not stay waiting"
        );
        assert_eq!(
            reaching.take(),
            None,
            "what came back is still in the turn's reach"
        );

        // A click on a place that holds only the line a click made has nothing to give back.
        assert!(!s.unqueue_from(0));
        assert_eq!(s.input, "second\nthird");
        assert_eq!(s.queued.len(), 1);

        // And one a turn has reached behind it still stops the take-back where the turn is.
        let mut s = session();
        s.type_char('a');
        s.submit().expect("submitted");
        let reaching = s.interjections();
        for c in "second".chars() {
            s.type_char(c);
        }
        s.queue();
        assert!(s.queue_command_line("/mcp"));
        assert_eq!(reaching.take().as_deref(), Some("second"));
        assert!(!s.unqueue_from(0));
        assert_eq!(
            s.queued.len(),
            2,
            "a line was lost behind the one the turn took"
        );
    }

    /// PANEL-14. Only the servers whose tools were declined are left out, whichever order they
    /// started in, and one nobody has been asked about yet stays. Rejects dropping a server because
    /// it is not offering tools yet, and dropping the wrong one of two.
    #[test]
    fn only_the_servers_whose_tools_were_declined_are_left_out_of_the_offered_ones() {
        use bravebot_agent::mcp::Offering;
        let started: Vec<String> = ["docs", "maps", "weather", "coins"]
            .map(String::from)
            .to_vec();
        let offering = [
            ("docs".to_string(), Offering::Unasked),
            ("maps".to_string(), Offering::Declined),
            ("weather".to_string(), Offering::Tools(3)),
            ("coins".to_string(), Offering::Declined),
        ];
        assert_eq!(
            leaving_out_the_declined(&started, &offering),
            ["docs", "weather"]
        );
        assert_eq!(
            leaving_out_the_declined(&started, &[]),
            started,
            "with nothing known every started server is listed"
        );
    }

    /// MOUSE-28: a command a click queued is removed by its own place, and a clear stops at the first
    /// prompt the turn has been given, since the ones before it are older still. Rejects a removal that
    /// puts the line in the box, and a clear that drops a prompt the planner already read from the
    /// queue, which would show a prompt as unsent that had gone.
    #[test]
    fn discarding_removes_a_click_queued_command_and_stops_at_a_prompt_the_turn_took() {
        let mut s = session();
        s.type_char('a');
        s.submit().expect("submitted");
        let reaching = s.interjections();
        for line in ["second", "third"] {
            for c in line.chars() {
                s.type_char(c);
            }
            s.queue();
            if line == "second" {
                assert!(s.queue_command_line("/mcp"), "the click was not queued");
            }
        }
        assert!(!s.queued_comes_back(1), "a click's line comes back");
        assert!(s.queued_comes_back(0));

        assert!(s.discard_queued(1));
        assert!(s.input.is_empty(), "{:?}", s.input);
        assert_eq!(
            s.queued
                .iter()
                .map(|line| line.prompt.as_str())
                .collect::<Vec<_>>(),
            ["second", "third"]
        );
        assert!(!s.discard_queued(2), "a place past the end removed a line");

        // The turn takes the oldest, and the session has not heard of it yet.
        assert_eq!(reaching.take().as_deref(), Some("second"));
        assert!(s.discard_queued_all());
        assert_eq!(
            s.queued
                .iter()
                .map(|line| line.prompt.as_str())
                .collect::<Vec<_>>(),
            ["second"],
            "the prompt the turn took left the queue before the turn said so"
        );
        assert_eq!(reaching.take(), None, "`third` is still on its way");
        assert!(
            !s.discard_queued_all(),
            "a prompt the turn took was removed"
        );
    }

    /// The line in the box was typed after the prompts that are waiting, so it stays after them,
    /// and it is where the caret was going to be. Dropped instead, taking the queue back would
    /// cost the person the sentence they were in the middle of.
    #[test]
    fn a_half_typed_line_stays_below_what_comes_back() {
        let mut s = session();
        s.type_char('a');
        s.submit().expect("submitted");
        for c in "waiting".chars() {
            s.type_char(c);
        }
        s.queue();
        for c in "half".chars() {
            s.type_char(c);
        }

        s.unqueue();
        assert_eq!(s.input, "waiting\nhalf");
    }

    /// A marker is text in the prompt, and what it stands for was taken off the staging list when
    /// the prompt was queued. Coming back without it, the line would name a picture that is no
    /// longer there and send a marker standing over nothing.
    #[test]
    fn what_a_waiting_prompt_named_is_named_again_when_it_comes_back() {
        let mut s = session();
        s.type_char('a');
        s.submit().expect("submitted");
        for c in "look at ".chars() {
            s.type_char(c);
        }
        s.attach(picture(b"pixels"));
        s.queue();
        assert!(
            s.pasted_named(&s.input).is_empty(),
            "the box still named it"
        );

        s.unqueue();
        assert_eq!(
            s.pasted_named(&s.input).len(),
            1,
            "the picture did not come back with the words"
        );
    }

    /// Queue each line in `lines` behind a turn already running.
    fn queue_lines(s: &mut Session, lines: &[&str]) {
        for line in lines {
            for c in line.chars() {
                s.type_char(c);
            }
            if line.starts_with('/') {
                assert!(s.queue_command(), "{line} was not queued");
            } else {
                assert!(s.queue(), "{line} was not queued");
            }
        }
    }

    /// A stop the event loop makes, which is what Ctrl-Enter asks for once it has hurried the queue.
    fn stop(s: &mut Session, prompt: &str) {
        s.stopped(Some(0));
        s.restore(prompt);
    }

    /// CMD-8. What a command carried out mid-turn says is in the transcript as it is said, so it
    /// scrolls with the history instead of sitting at the tail until the turn ends. The regression
    /// it rejects is the answer being held apart, which pinned it to the bottom of the screen for
    /// as long as the turn ran. A stop afterwards still gives the prompt back, since the turn
    /// recorded nothing, and the answer stays where it was said.
    #[test]
    fn what_a_command_says_mid_turn_is_in_the_transcript_and_does_not_cost_the_stopped_prompt() {
        let mut s = session();
        for c in "hello".chars() {
            s.type_char(c);
        }
        s.submit().expect("submitted");

        s.answer_while_working(|s| s.note("noted on turn 1"));

        let said: Vec<&str> = s.transcript.iter().map(|e| e.text.as_str()).collect();
        assert_eq!(said, vec!["hello", "noted on turn 1"]);
        assert_eq!(s.said_while_working().len(), 1);

        s.stopped(Some(0));
        assert!(s.restore("hello"), "the note cost the person their prompt");

        let said: Vec<&str> = s.transcript.iter().map(|e| e.text.as_str()).collect();
        assert_eq!(
            said,
            vec!["noted on turn 1"],
            "the note was lost or the prompt kept"
        );
        assert_eq!(s.input, "hello");
    }

    /// A turn that ends after a command said something has its trail on its own entry. The last
    /// entry in the transcript is the command's note, which the trail does not belong to.
    #[test]
    fn a_trail_skips_what_a_command_said_while_the_turn_worked() {
        let mut s = session();
        s.type_char('a');
        s.submit().expect("submitted");
        s.answer_while_working(|s| s.note("said"));

        s.keep_trail(vec![bravebot_session::audit::TrailLine {
            text: "ran".into(),
            blocked: false,
        }]);

        assert_eq!(s.transcript[0].trail.len(), 1, "the turn lost its trail");
        assert!(s.transcript[1].trail.is_empty(), "the note took the trail");
    }

    /// A command that said something and then a turn that did work: the stop is recorded and the
    /// prompt stays sent, as it does when no command was typed.
    #[test]
    fn a_stop_after_a_command_and_some_work_keeps_the_prompt_sent() {
        let mut s = session();
        s.type_char('a');
        s.submit().expect("submitted");
        s.answer_while_working(|s| s.note("said"));
        s.note("the turn did something");

        s.stopped(Some(0));
        assert!(!s.restore("a"), "work on the screen was hidden");
        assert_eq!(s.input, "");
    }

    /// Hurried prompts go as a turn of their own, so they get what a turn gets: every picture each
    /// of them named goes with it. One that went as text alone would send a marker standing over
    /// nothing, the way an interjection has to.
    #[test]
    fn hurried_prompts_go_as_one_turn_carrying_what_each_of_them_named() {
        let mut s = session();
        s.type_char('a');
        s.submit().expect("submitted");
        for (words, pixels) in [("look at ", b"one"), ("and ", b"two")] {
            for c in words.chars() {
                s.type_char(c);
            }
            s.attach(picture(pixels));
            assert!(s.queue());
        }

        assert!(s.hurry(), "there was a turn to stop and something waiting");
        stop(&mut s, "a");

        assert_eq!(
            s.send_queued().as_deref(),
            Some("look at [Image #1]\nand [Image #2]")
        );
        assert_eq!(
            s.sent_pasted()
                .iter()
                .map(|picture| picture.bytes.as_slice())
                .collect::<Vec<_>>(),
            [b"one".as_slice(), b"two".as_slice()],
            "a picture was left behind"
        );
    }

    /// Ctrl-Enter answers for what was waiting when it was pressed. A prompt queued after it, while
    /// the turn was still stopping, was queued with Enter, and Enter never hurried anything.
    #[test]
    fn a_prompt_queued_after_the_hurry_waits_for_a_turn_of_its_own() {
        let mut s = session();
        s.type_char('a');
        s.submit().expect("submitted");
        queue_lines(&mut s, &["one", "two"]);
        assert!(s.hurry());
        queue_lines(&mut s, &["three"]);
        stop(&mut s, "a");

        assert_eq!(s.send_queued().as_deref(), Some("one\ntwo"));
        s.complete("an answer", Vec::new(), 0);
        assert_eq!(s.send_queued().as_deref(), Some("three"));
    }

    /// The queue goes in the order it was typed, and a command in the middle of it is a place in
    /// that order. Merging the prompts on either side of one would send the second before the
    /// command somebody typed ahead of it.
    #[test]
    fn a_command_between_hurried_prompts_keeps_its_place() {
        let mut s = session();
        s.type_char('a');
        s.submit().expect("submitted");
        queue_lines(&mut s, &["one", "/clear", "two"]);
        assert!(s.hurry());
        stop(&mut s, "a");

        assert_eq!(s.send_queued().as_deref(), Some("one"));
        s.complete("an answer", Vec::new(), 0);
        assert!(
            s.send_queued().is_none(),
            "the prompt went ahead of the command"
        );
        assert_eq!(
            s.take_queued_command().map(|commanded| commanded.line),
            Some("/clear".to_string())
        );
        assert_eq!(s.send_queued().as_deref(), Some("two"));
    }

    /// The turn begun for the hurried prompts reads the interjection buffer at its first round
    /// boundary, so a prompt behind a command must not be in it: it goes after the command.
    #[test]
    fn a_prompt_behind_a_command_is_kept_out_of_the_turn_begun_for_the_hurried_ones() {
        let mut s = session();
        s.type_char('a');
        s.submit().expect("submitted");
        queue_lines(&mut s, &["one", "/clear", "two"]);
        assert!(s.hurry());
        stop(&mut s, "a");

        assert_eq!(s.send_queued().as_deref(), Some("one"));
        assert_eq!(
            s.interjections().take(),
            None,
            "the turn for `one` could take `two` ahead of /clear"
        );
        assert_eq!(s.where_it_goes(1), Bound::ItsOwnTurn);
        s.complete("an answer", Vec::new(), 0);
        assert!(s.take_queued_command().is_some());
        assert_eq!(s.send_queued().as_deref(), Some("two"));
        assert_eq!(s.interjections().take(), None, "`two` was sent twice");
    }

    /// A prompt typed after the press waits for a turn of its own, and a prompt typed behind that
    /// one goes into it as it would have before.
    #[test]
    fn a_prompt_queued_after_the_press_is_not_taken_by_the_hurried_turn() {
        let mut s = session();
        s.type_char('a');
        s.submit().expect("submitted");
        queue_lines(&mut s, &["one"]);
        assert!(s.hurry());
        s.stop_asked();
        queue_lines(&mut s, &["late", "later"]);
        stop(&mut s, "a");

        assert_eq!(s.send_queued().as_deref(), Some("one"));
        assert_eq!(
            s.interjections().take(),
            None,
            "`late` joined the turn for `one`"
        );
        s.complete("an answer", Vec::new(), 0);
        assert_eq!(s.send_queued().as_deref(), Some("late"));
        assert_eq!(
            s.interjections().take().as_deref(),
            Some("later"),
            "the prompt behind a lone prompt no longer reaches that turn"
        );
        assert_eq!(s.interjections().take(), None);
    }

    /// The held copies are kept by the shared buffer, so the count of prompts held back from the turn
    /// in flight is read from the one place and cannot drift from what the buffer will hand over.
    /// Rejects a `send_queued` that leaves the prompts behind a hurried batch readable, which would
    /// let the turn it begins take them ahead of the command, and a `where_it_goes` that does not
    /// read the buffer's count.
    #[test]
    fn prompts_held_back_from_the_turn_are_counted_by_the_shared_buffer() {
        let mut s = session();
        s.type_char('a');
        s.submit().expect("submitted");
        queue_lines(&mut s, &["one", "/clear", "two", "three"]);
        assert_eq!(s.pending.held(), 0);
        assert!(s.hurry());
        stop(&mut s, "a");

        assert_eq!(s.send_queued().as_deref(), Some("one"));
        assert_eq!(s.pending.held(), 2, "`two` and `three` are held");
        assert_eq!(s.where_it_goes(1), Bound::ItsOwnTurn);
        assert_eq!(s.where_it_goes(2), Bound::IntoTheNextTurn);
        assert!(s.unqueue());
        assert_eq!(s.pending.held(), 0, "taking the prompts back left a copy");
        assert_eq!(s.interjections().take(), None);
    }

    /// What is typed while the hurried turn runs queues behind the held prompts, and Up takes the
    /// newest back first.
    #[test]
    fn a_prompt_typed_behind_a_held_one_stays_behind_it() {
        let mut s = session();
        s.type_char('a');
        s.submit().expect("submitted");
        queue_lines(&mut s, &["one", "/clear", "two"]);
        assert!(s.hurry());
        stop(&mut s, "a");
        assert_eq!(s.send_queued().as_deref(), Some("one"));

        queue_lines(&mut s, &["three"]);
        assert_eq!(s.interjections().take(), None);
        assert_eq!(s.where_it_goes(1), Bound::ItsOwnTurn);
        assert_eq!(s.where_it_goes(2), Bound::IntoTheNextTurn);
        assert!(s.unqueue());
        assert_eq!(s.queued.len(), 0);
        s.complete("an answer", Vec::new(), 0);
        assert_eq!(s.queued.len(), 0);
    }

    /// Nothing is hurried where there is no turn to stop: at rest Enter sends, and during a request
    /// of its own nothing waiting could go any sooner by stopping it. Nor is the offer drawn there,
    /// since it would promise a press that does nothing.
    #[test]
    fn there_is_nothing_to_hurry_without_a_turn_running_and_something_waiting() {
        let mut s = session();
        s.ctrl_enter_arrives = true;
        assert!(!s.hurry(), "hurried with nothing running");

        s.type_char('a');
        s.submit().expect("submitted");
        assert!(!s.hurry(), "hurried with nothing waiting");
        assert!(!s.offers_to_send_now());
        queue_lines(&mut s, &["one"]);
        assert!(s.offers_to_send_now());

        s.complete("an answer", Vec::new(), 0);
        s.begin_aside();
        queue_lines(&mut s, &["two"]);
        assert!(!s.hurry(), "hurried a request that is not a turn");
        assert!(!s.offers_to_send_now());
    }

    /// Once a stop has been asked for, what is waiting goes when the turn has stopped, which is all
    /// the key would do. Offered then, it is advice to stop a turn that is already stopping.
    #[test]
    fn the_offer_is_not_made_to_a_turn_already_stopping() {
        let mut s = session();
        s.ctrl_enter_arrives = true;
        s.type_char('a');
        s.submit().expect("submitted");
        queue_lines(&mut s, &["one"]);
        assert!(s.offers_to_send_now());

        s.stop_asked();
        assert!(!s.offers_to_send_now());
    }

    /// Only where the chord can arrive. Offered to a terminal that reports it as Enter, it is advice
    /// to press a key that does something else.
    #[test]
    fn the_offer_is_not_made_where_ctrl_enter_cannot_arrive() {
        let mut s = session();
        s.type_char('a');
        s.submit().expect("submitted");
        queue_lines(&mut s, &["one"]);
        assert!(!s.offers_to_send_now());
    }

    /// A hurried turn stopped in its turn goes back to the box whole, and every prompt in it leaves
    /// the history the way a single stopped prompt does. Forgetting only one would leave the other
    /// in the history as though it had been sent.
    #[test]
    fn stopping_a_hurried_turn_forgets_every_prompt_in_it() {
        let mut s = session();
        s.type_char('a');
        s.submit().expect("submitted");
        queue_lines(&mut s, &["one", "two"]);
        assert!(s.hurry());
        stop(&mut s, "a");
        assert_eq!(s.send_queued().as_deref(), Some("one\ntwo"));

        stop(&mut s, "one\ntwo");

        assert_eq!(s.input, "one\ntwo", "the stopped turn did not come back");
        let remembered = s
            .history
            .entries()
            .iter()
            .map(|entry| entry.prompt.as_str())
            .collect::<Vec<_>>();
        assert!(
            !remembered.contains(&"one") && !remembered.contains(&"two"),
            "{remembered:?}"
        );
    }

    /// Nothing waiting is not a queue of nothing. With none the key means what it has always
    /// meant, and walks the history.
    #[test]
    fn there_is_nothing_to_take_back_when_nothing_is_waiting() {
        let mut s = session();
        for c in "first".chars() {
            s.type_char(c);
        }
        s.submit().expect("submitted");

        assert!(!s.unqueue(), "something came back out of an empty queue");
        assert_eq!(s.input, "", "the box was rewritten anyway");
    }

    /// The box takes words while a turn runs, so it takes recalled ones too. Refusing here was
    /// left over from when it took nothing at all: a person could type their next prompt during a
    /// turn but not reach the one they had just sent, which is the one they most often want when
    /// a turn is going wrong in front of them.
    #[test]
    fn recall_works_while_a_turn_is_running() {
        let mut s = session();
        for c in "first".chars() {
            s.type_char(c);
        }
        s.submit().expect("submitted");
        assert_eq!(s.status, Status::Working);

        s.recall_older();
        assert_eq!(s.input, "first", "history could not be reached mid-turn");

        s.recall_newer();
        assert!(s.input.is_empty(), "stepping forward did not come back");
    }

    /// A recalled prompt ending in a finished name is a finished sentence, and Enter sends it. The
    /// prompt arrives whole rather than a character at a time, so the list under it is a new list:
    /// a cursor an arrow left in the old one would stand for a row nobody walked to, and a chosen
    /// row beats a finished name. The recalled line was rewritten to a directory instead of sent.
    #[test]
    fn a_recalled_prompt_returns_the_cursor_to_the_top() {
        let directory = crate::testutil::scratch_dir("bravebot-state-recall-completion");
        let _ = std::fs::remove_dir_all(&directory);
        std::fs::create_dir_all(directory.join("tests")).expect("scratch");
        std::fs::create_dir_all(directory.join("test-utils")).expect("scratch");
        std::fs::write(directory.join("test"), "a").expect("write");

        let mut s = session().in_workspace(&directory);
        for c in "look at @test".chars() {
            s.type_char(c);
        }
        s.submit().expect("submitted");
        // The turn is nothing to do with the property, and only an idle session offers anything.
        s.status = Status::Idle;

        for c in "explain @t".chars() {
            s.type_char(c);
        }
        s.next_completion();
        s.recall_older();

        assert_eq!(s.input, "look at @test", "the prompt did not come back");
        assert!(
            !s.completion_would_change_the_line(),
            "the recalled line lost its finished name to a row nobody chose"
        );
    }

    /// Reaching a prompt is not sending one. Whatever is in the box, a second turn must not begin
    /// while the first is in flight.
    #[test]
    fn a_recalled_prompt_still_cannot_be_sent_while_a_turn_is_running() {
        let mut s = session();
        for c in "first".chars() {
            s.type_char(c);
        }
        s.submit().expect("submitted");
        s.recall_older();

        assert!(s.submit().is_none(), "a second turn started mid-flight");
    }

    /// A list left up over a line that arrived under it belongs to a press two prompts ago. Every
    /// path that writes a whole line takes it down: recalling a prompt, stopping a turn, yanking
    /// killed or vi-deleted text back, a stashed line coming back, the queue coming back, and a
    /// line handed back by an editor.
    #[test]
    fn a_line_that_arrives_under_the_list_takes_the_list_down() {
        let mut recalled = session();
        for c in "first".chars() {
            recalled.type_char(c);
        }
        recalled.submit().expect("submitted");
        recalled.type_char('?');
        assert!(recalled.shortcuts, "the list did not come up");

        recalled.recall_older();
        assert_eq!(recalled.input, "first");
        assert!(!recalled.shortcuts, "the list stands over a recalled line");

        let mut stopped = session();
        for c in "first".chars() {
            stopped.type_char(c);
        }
        stopped.submit().expect("submitted");
        stopped.type_char('?');
        assert!(stopped.shortcuts, "the list did not come up");

        stopped.restore("first".to_string());
        assert_eq!(stopped.input, "first");
        assert!(!stopped.shortcuts, "the list stands over a stopped prompt");

        // Ctrl-Y, with an empty box and the list up: the kill it puts back is the line that
        // arrives, exactly as a paste or a recalled prompt would (#2147).
        let mut yanked = session();
        for c in "first".chars() {
            yanked.type_char(c);
        }
        yanked.delete_word_before();
        assert_eq!(yanked.input, "", "the kill left something behind");
        yanked.type_char('?');
        assert!(yanked.shortcuts, "the list did not come up");

        yanked.yank();
        assert_eq!(yanked.input, "first");
        assert!(!yanked.shortcuts, "the list stands over a yanked line");

        // A stashed line coming back.
        let mut stashed = session();
        for c in "first".chars() {
            stashed.type_char(c);
        }
        assert!(stashed.stash(), "the line was not stashed");
        assert_eq!(stashed.input, "");
        stashed.type_char('?');
        assert!(stashed.shortcuts, "the list did not come up");

        assert!(stashed.stash(), "the stashed line did not come back");
        assert_eq!(stashed.input, "first");
        assert!(
            !stashed.shortcuts,
            "the list stands over a stashed line coming back"
        );

        // The queue coming back.
        let mut queued = session();
        for c in "first".chars() {
            queued.type_char(c);
        }
        queued.submit().expect("submitted");
        for c in "second".chars() {
            queued.type_char(c);
        }
        assert!(queued.queue(), "the line was not queued");
        assert_eq!(queued.input, "");
        queued.type_char('?');
        assert!(queued.shortcuts, "the list did not come up");

        assert!(queued.unqueue(), "nothing came back out of the queue");
        assert_eq!(queued.input, "second");
        assert!(
            !queued.shortcuts,
            "the list stands over the queue coming back"
        );

        // A line handed back by an editor.
        let mut edited = session();
        for c in "first".chars() {
            edited.type_char(c);
        }
        edited.submit().expect("submitted");
        edited.status = Status::Idle;
        edited.type_char('?');
        assert!(edited.shortcuts, "the list did not come up");

        edited.take_edited("edited line");
        assert_eq!(edited.input, "edited line");
        assert!(
            !edited.shortcuts,
            "the list stands over a line handed back by an editor"
        );
    }

    mod todos {
        use super::*;
        use bravebot_core::todo::{Item, List, Status, rows};

        fn list(entries: &[(&str, Status)]) -> Vec<bravebot_core::todo::Row> {
            rows(&List::new(
                entries
                    .iter()
                    .map(|(content, status)| Item::new(*content, *status))
                    .collect(),
            ))
        }

        fn working() -> Session {
            let mut s = session();
            s.type_char('a');
            s.submit();
            s
        }

        #[test]
        fn a_reported_list_is_kept_for_the_display() {
            let mut s = working();
            s.set_todos(list(&[("first", Status::Active)]));
            assert_eq!(s.todos.len(), 1);
        }

        /// An update replaces the previous list rather than adding to it, matching the tool: the
        /// model sends the whole list every time.
        #[test]
        fn a_later_report_replaces_the_earlier_one() {
            let mut s = working();
            s.set_todos(list(&[
                ("first", Status::Active),
                ("second", Status::Pending),
            ]));
            s.set_todos(list(&[("first", Status::Done), ("second", Status::Active)]));

            assert_eq!(s.todos.len(), 2);
            assert!(
                s.todos[0].struck(),
                "the first task did not get crossed off"
            );
        }

        /// An empty list must clear the display. Keeping the previous one would leave finished
        /// work on screen that the model has said is no longer its plan.
        #[test]
        fn an_empty_report_clears_the_display() {
            let mut s = working();
            s.set_todos(list(&[("something", Status::Active)]));
            s.set_todos(Vec::new());
            assert!(s.todos.is_empty());
        }

        /// The list belongs to the turn that reported it. A new turn starting with the previous
        /// turn's plan would show finished work as outstanding again.
        #[test]
        fn a_new_turn_starts_with_no_list() {
            let mut s = working();
            s.set_todos(list(&[("from the first turn", Status::Done)]));
            s.complete("done", Vec::new(), 0);

            s.type_char('b');
            s.submit();
            assert!(s.todos.is_empty(), "the previous turn's list carried over");
        }

        /// It moves onto the entry instead of being dropped, so the scrollback shows what each
        /// turn set out to do next to the answer it gave.
        #[test]
        fn a_finished_turn_keeps_its_list_in_the_transcript() {
            let mut s = working();
            s.set_todos(list(&[("a task", Status::Done)]));
            s.complete("the answer", Vec::new(), 0);

            let entry = s.transcript.last().expect("an entry");
            assert_eq!(entry.speaker, Speaker::Assistant);
            assert_eq!(entry.todos.len(), 1);
            assert!(s.todos.is_empty(), "the live list was not handed over");
        }

        /// A failed turn keeps its list too, unfinished. Three of five done is more useful shown
        /// than blank.
        #[test]
        fn a_failed_turn_keeps_its_unfinished_list() {
            let mut s = working();
            s.set_todos(list(&[
                ("done", Status::Done),
                ("not done", Status::Active),
            ]));
            s.fail("the model call failed", went_wrong());

            let entry = s.transcript.last().expect("an entry");
            assert_eq!(entry.todos.len(), 2);
            assert!(!entry.todos[1].struck());
        }

        /// A cancelled turn is being un-sent, so its plan goes with the prompt rather than
        /// staying on screen describing work nobody asked for.
        #[test]
        fn a_cancelled_turn_discards_its_list() {
            let mut s = session();
            for c in "a question".chars() {
                s.type_char(c);
            }
            let prompt = s.submit().expect("submitted");
            s.set_todos(list(&[("started this", Status::Active)]));

            s.restore(prompt);
            assert!(s.todos.is_empty(), "the cancelled turn's list stayed");
            assert!(s.transcript.is_empty());
        }

        /// The active task is drawn in the list, under the turn it belongs to, so it does not
        /// also take the word beside the spinner. That word is there to show the session is
        /// alive, and a list already says what the work is.
        #[test]
        fn the_active_task_is_shown_in_the_list_and_not_on_the_spinner() {
            let mut s = working();
            let word = s.indicator().expect("working").verb.to_string();
            s.set_todos(list(&[
                ("Escape cancels a turn", Status::Done),
                ("Add prompt history", Status::Active),
            ]));

            assert_eq!(s.indicator().expect("working").verb, word);
            assert!(
                s.todos
                    .iter()
                    .any(|row| row.content == "Add prompt history"),
                "the task went nowhere at all"
            );
        }

        /// With no list, or nothing active in it, the turn's own word is used: a session that
        /// never calls the tool must look exactly as it did before.
        #[test]
        fn without_an_active_task_the_indicator_keeps_its_own_word() {
            let mut s = working();
            let generic = s.indicator().expect("working").verb.to_string();

            s.set_todos(list(&[("all finished", Status::Done)]));
            assert_eq!(s.indicator().expect("working").verb, generic);
        }

        /// The written count reaches the indicator, which is the whole point of streaming it.
        #[test]
        fn the_written_count_reaches_the_indicator() {
            let mut s = working();
            assert!(s.indicator().expect("working").written.is_none());

            s.set_written(512);
            assert_eq!(
                s.indicator().expect("working").written.as_deref(),
                Some("512")
            );
        }

        /// It measures the reply being written now, so a new turn starts from nothing rather than
        /// continuing the previous turn's figure.
        #[test]
        fn a_new_turn_resets_the_written_count() {
            let mut s = working();
            s.set_written(900);
            s.complete("done", Vec::new(), 1_000);

            s.type_char('b');
            s.submit();
            assert_eq!(s.written, 0, "the previous turn's count carried over");
            assert!(s.indicator().expect("working").written.is_none());
        }

        /// The session total still accumulates, since it answers a different question: what the
        /// whole conversation has cost.
        #[test]
        fn the_session_total_still_accumulates_across_turns() {
            let mut s = working();
            s.set_written(100);
            s.complete("first", Vec::new(), 1_000);

            s.type_char('b');
            s.submit();
            s.set_written(50);
            s.complete("second", Vec::new(), 500);

            assert_eq!(s.tokens, 1_500);
        }
    }

    mod progress {
        use super::*;
        use bravebot_agent::report::{
            Activity, DelegateId, Delegation, Landing, Phase, Reach, Shown,
        };

        fn working() -> Session {
            let mut s = session();
            s.type_char('a');
            s.submit();
            s
        }

        /// The whole point: a call is on screen while it runs, not only once it is over.
        #[test]
        fn a_call_appears_before_it_finishes() {
            let mut s = working();
            s.start_activity(Activity::running("Read", "src/main.rs"));

            let entry = s.transcript.last().expect("an entry");
            assert_eq!(entry.speaker, Speaker::Tool);
            assert_eq!(entry.text, "Read(src/main.rs)");
            assert!(
                entry.activity.as_ref().expect("an activity").is_running(),
                "the call was recorded as already over"
            );
        }

        /// Finishing replaces the running line rather than adding a second one, or every call
        /// would appear twice.
        #[test]
        fn finishing_replaces_the_line_rather_than_adding_one() {
            let mut s = working();
            s.start_activity(Activity::running("Read", "src/main.rs"));
            s.finish_activity(Activity::running("Read", "src/main.rs").done("12 lines"));

            let tools: Vec<&Entry> = s
                .transcript
                .iter()
                .filter(|e| e.speaker == Speaker::Tool)
                .collect();
            assert_eq!(tools.len(), 1, "the call was recorded twice");
            assert_eq!(
                tools[0]
                    .activity
                    .as_ref()
                    .expect("an activity")
                    .note
                    .as_deref(),
                Some("12 lines")
            );
        }

        /// A spawn call begins, starts its delegate, and then finishes. The finished call replaces
        /// the running call in place rather than appending after the delegate block.
        #[test]
        fn spawn_agent_replaces_the_running_line_before_the_delegate_block() {
            let mut s = working();
            s.start_activity(Activity::running("Delegate", "a task").of_tool("spawn_agent"));
            s.delegate_started(Delegation {
                stop: Default::default(),
                id: DelegateId::nth(1),
                kind: "reader".into(),
                task: "a task".into(),
            });
            s.finish_activity(
                Activity::running("Delegate", "a task")
                    .of_tool("spawn_agent")
                    .done("started 1"),
            );

            let tools: Vec<&Entry> = s
                .transcript
                .iter()
                .filter(|e| e.speaker == Speaker::Tool)
                .collect();
            assert_eq!(tools.len(), 1, "the spawn was recorded twice");
            assert!(
                !tools[0]
                    .activity
                    .as_ref()
                    .expect("an activity")
                    .is_running(),
                "the spawn stayed in running style"
            );
            assert_eq!(
                tools[0]
                    .activity
                    .as_ref()
                    .expect("an activity")
                    .note
                    .as_deref(),
                Some("started 1")
            );

            assert_eq!(s.transcript.len(), 3);
            assert_eq!(s.transcript[1].speaker, Speaker::Tool);
            assert_eq!(s.transcript[2].speaker, Speaker::Delegate);
        }

        /// Fan-out of several delegates in one spawn call replaces the running tool entry in place.
        #[test]
        fn spawn_agent_fan_out_replaces_the_running_line_before_all_delegates() {
            let mut s = working();
            s.start_activity(Activity::running("Delegate", "fan-out").of_tool("spawn_agent"));
            s.delegate_started(Delegation {
                stop: Default::default(),
                id: DelegateId::nth(1),
                kind: "reader".into(),
                task: "task 1".into(),
            });
            s.delegate_started(Delegation {
                stop: Default::default(),
                id: DelegateId::nth(2),
                kind: "reader".into(),
                task: "task 2".into(),
            });
            s.finish_activity(
                Activity::running("Delegate", "fan-out")
                    .of_tool("spawn_agent")
                    .done("started 2"),
            );

            let tools: Vec<&Entry> = s
                .transcript
                .iter()
                .filter(|e| e.speaker == Speaker::Tool)
                .collect();
            assert_eq!(tools.len(), 1, "the fan-out spawn was recorded twice");
            assert!(
                !tools[0]
                    .activity
                    .as_ref()
                    .expect("an activity")
                    .is_running(),
                "the fan-out spawn stayed in running style"
            );
            assert_eq!(
                tools[0]
                    .activity
                    .as_ref()
                    .expect("an activity")
                    .note
                    .as_deref(),
                Some("started 2")
            );
            assert_eq!(s.transcript.len(), 4);
            assert_eq!(s.transcript[1].speaker, Speaker::Tool);
            assert_eq!(s.transcript[2].speaker, Speaker::Delegate);
            assert_eq!(s.transcript[3].speaker, Speaker::Delegate);
        }

        /// Landing and quarantined content attach to the call even when a delegate started before them.
        #[test]
        fn landed_and_quarantined_attach_to_spawn_across_delegates() {
            let mut s = working();
            s.start_activity(Activity::running("Delegate", "task").of_tool("spawn_agent"));
            s.delegate_started(Delegation {
                stop: Default::default(),
                id: DelegateId::nth(1),
                kind: "reader".into(),
                task: "task".into(),
            });
            s.finish_activity(
                Activity::running("Delegate", "task")
                    .of_tool("spawn_agent")
                    .done("started 1"),
            );
            s.landed(Landing::Reserved);
            s.show(Shown {
                as_the_planner_had_it: None,
                origin: "task.txt".into(),
                reach: Reach::NotThePlanner,
                label: "L1".into(),
                lines: 1,
                preview: vec!["content".into()],
            });

            assert_eq!(s.transcript[1].landing, Some(Landing::Reserved));
            assert!(s.transcript[1].shown.is_some());
        }

        /// When no tool is running in the current turn, show and landed do not bleed backward into an earlier turn's tool.
        #[test]
        fn show_and_landed_do_not_bleed_into_an_earlier_turns_tool() {
            let mut s = working();
            s.start_activity(Activity::running("Read", "old.rs").of_tool("read_file"));
            s.finish_activity(
                Activity::running("Read", "old.rs")
                    .of_tool("read_file")
                    .done("10 lines"),
            );
            // A new prompt arrives, beginning a new turn without a tool call.
            s.transcript.push(Entry::user("next turn question"));
            s.transcript
                .push(Entry::assistant("assistant reply", Vec::new()));

            s.landed(Landing::Reserved);
            s.show(Shown {
                as_the_planner_had_it: None,
                origin: "quarantine.txt".into(),
                reach: Reach::NotThePlanner,
                label: "L1".into(),
                lines: 1,
                preview: vec!["isolated".into()],
            });

            // The earlier tool call in transcript[1] was untouched.
            assert_eq!(s.transcript[1].landing, None);
            assert!(s.transcript[1].shown.is_none());

            // The quarantined content was held as its own system entry at the tail.
            assert_eq!(s.transcript.last().unwrap().speaker, Speaker::System);
            assert!(s.transcript.last().unwrap().shown.is_some());
        }

        fn glimpse(line: &str) -> Returned {
            Returned {
                lines: vec![line.to_string()],
                total: 1,
                from_the_end: false,
                whole: vec![line.to_string()],
            }
        }

        /// SCROLL-10: a session holds a bounded number of lines for expansion, and a call past the
        /// bound keeps its glimpse and still counts what it left out.
        #[test]
        fn a_session_holds_a_bounded_number_of_lines_for_expansion() {
            let mut s = Session::new("kernel-enforced");
            let big = |lines: usize| Returned {
                lines: vec!["a".to_string()],
                total: lines,
                from_the_end: false,
                whole: vec!["a".to_string(); lines],
            };
            let mut held = Vec::new();
            for _ in 0..(SESSION_EXPANDABLE_LINES / 500 + 1) {
                s.finish_activity(Activity::running("Read", "f").done("500 lines"));
                s.returned(big(500));
                held.push(s.transcript.last().unwrap().returned.clone().unwrap());
            }
            assert_eq!(held[0].whole.len(), 500);
            let last = held.last().unwrap();
            assert_eq!(
                last.whole, last.lines,
                "the bound did not cut the last call"
            );
            assert_eq!(last.total, 500);
        }

        /// SCROLL-10: a session holds 20000 lines across all calls and no more. The test above sizes
        /// its loop from the constant, so it passes for any bound; this one fixes the number.
        #[test]
        fn a_session_holds_twenty_thousand_lines_for_expansion_and_no_more() {
            let mut s = Session::new("kernel-enforced");
            let mut call = |lines: usize| {
                s.finish_activity(Activity::running("Read", "f").done("lines"));
                s.returned(Returned {
                    lines: vec!["glimpse".to_string()],
                    total: lines,
                    from_the_end: false,
                    whole: vec!["a".to_string(); lines],
                });
                s.transcript.last().unwrap().returned.clone().unwrap()
            };

            // Forty calls of 500 lines fill the bound exactly, and the one that reaches 20000 is
            // still held in full.
            for number in 1..=40 {
                let held = call(500);
                assert_eq!(
                    held.whole.len(),
                    500,
                    "call {number} of 500 lines was cut before the session held 20000"
                );
            }

            // One more call is past the bound: it keeps the glimpse and still counts its lines.
            let past = call(2);
            assert_eq!(
                past.whole, past.lines,
                "a call past 20000 lines kept its whole result"
            );
            assert_eq!(past.total, 2);
        }

        /// VIEW-24: a glimpse is of the call that just finished, so it goes under that call and
        /// not under the one before it.
        #[test]
        fn a_glimpse_goes_under_the_call_it_came_from() {
            let mut s = working();
            for path in ["a.rs", "b.rs"] {
                s.start_activity(Activity::running("Read", path));
                s.finish_activity(Activity::running("Read", path).done("1 line"));
            }
            s.returned(glimpse("fn b() {}"));

            let calls: Vec<&Entry> = s
                .transcript
                .iter()
                .filter(|e| e.speaker == Speaker::Tool)
                .collect();
            assert!(calls[0].returned.is_none(), "it went under the wrong call");
            assert_eq!(calls[1].returned, Some(glimpse("fn b() {}")));
        }

        /// VIEW-24: with no call of this turn to put it under, a glimpse is dropped. Put under an
        /// earlier turn's call it would claim a file said something it did not.
        #[test]
        fn a_glimpse_does_not_bleed_into_an_earlier_turns_tool() {
            let mut s = working();
            s.start_activity(Activity::running("Read", "old.rs"));
            s.finish_activity(Activity::running("Read", "old.rs").done("10 lines"));
            s.transcript.push(Entry::user("next turn question"));
            s.transcript
                .push(Entry::assistant("assistant reply", Vec::new()));
            let before = s.transcript.len();

            s.returned(glimpse("new"));

            assert!(s.transcript.iter().all(|e| e.returned.is_none()));
            assert_eq!(
                s.transcript.len(),
                before,
                "a glimpse became a line of its own"
            );
        }

        /// Several calls in a row each keep their own line.
        #[test]
        fn each_call_keeps_its_own_line() {
            let mut s = working();
            for path in ["a.rs", "b.rs", "c.rs"] {
                s.start_activity(Activity::running("Read", path));
                s.finish_activity(Activity::running("Read", path).done("1 line"));
            }
            assert_eq!(
                s.transcript
                    .iter()
                    .filter(|e| e.speaker == Speaker::Tool)
                    .count(),
                3
            );
        }

        /// A finish with nothing running is still recorded. Losing the record of a call that
        /// happened is worse than an unpaired line.
        #[test]
        fn a_finish_without_a_start_is_still_recorded() {
            let mut s = working();
            s.finish_activity(Activity::running("Write", "a.rs").done("3 lines"));
            assert_eq!(
                s.transcript.last().expect("an entry").speaker,
                Speaker::Tool
            );
        }

        /// The model's account of its own work is the best progress report there is.
        #[test]
        fn narration_lands_in_the_transcript_as_the_assistant() {
            let mut s = working();
            s.narrate("Let me look at the config first.");

            let entry = s.transcript.last().expect("an entry");
            assert_eq!(entry.speaker, Speaker::Assistant);
            assert_eq!(entry.text, "Let me look at the config first.");
        }

        /// The words arrive a fragment at a time and are one reply, so they accumulate rather
        /// than replace. Replacing left the screen showing whatever the last frame happened to
        /// carry, which for a long answer is the last three characters of it.
        #[test]
        fn a_streamed_reply_grows_rather_than_being_replaced() {
            let mut s = working();
            s.streaming("Let me look ");
            s.streaming("at the config ");
            s.streaming("first.");
            assert_eq!(s.streaming, "Let me look at the config first.");
        }

        /// The tail and the entry are the same words, so leaving the tail up would draw them
        /// twice: once as the reply arriving and once as the reply that arrived.
        #[test]
        fn the_finished_round_takes_over_from_the_reply_that_was_arriving() {
            let mut s = working();
            s.streaming("Let me look at the config first.");
            s.narrate("Let me look at the config first.");

            assert!(s.streaming.is_empty(), "the tail was drawn twice");
            assert_eq!(
                s.transcript.last().expect("an entry").text,
                "Let me look at the config first."
            );
        }

        /// A round that ends with nothing to say still has to take its tail down, and a round
        /// whose reply is the turn's answer does too. Left up, half a sentence sat under the
        /// finished answer for the rest of the session. A stop is the ending where it reads worst:
        /// the prompt above it goes back to the box, so the half sentence is left on the screen as
        /// an answer to nothing.
        #[test]
        fn a_reply_that_was_arriving_is_taken_down_however_the_round_ends() {
            let mut s = working();
            s.streaming("half a thought");
            s.narrate("");
            assert!(s.streaming.is_empty(), "a silent round left its tail up");

            s.streaming("half a thought");
            s.complete("the answer", Vec::new(), 0);
            assert!(s.streaming.is_empty(), "a finished turn left its tail up");

            s.streaming("half a thought");
            s.fail("error: something went wrong", went_wrong());
            assert!(s.streaming.is_empty(), "a failed turn left its tail up");

            // A session of its own for the stop, because the tail matters most where the prompt
            // goes back to the box, and that is the branch a transcript still ending at the
            // user's own line takes. Asserted here too, so the case cannot drift into the other
            // branch and leave the mutation that clears the tail on one path only.
            let mut stopped = working();
            stopped.streaming("half a thought");
            stopped.restore("what was asked");
            assert!(
                stopped.streaming.is_empty(),
                "a stopped turn left its tail up"
            );
            assert_eq!(
                stopped.input, "what was asked",
                "the tail was taken down over a prompt that stayed sent, not an un-sent one"
            );
        }

        /// A model with nowhere else to put its working writes it into the reply and closes it
        /// before answering. The tail is the same words as the entry that replaces it, so what
        /// is held back from one is held back from the other.
        #[test]
        fn a_thought_arriving_is_not_drawn_at_the_tail() {
            let mut s = working();
            s.streaming("<think>they want the config path");
            assert_eq!(
                s.reply_so_far(),
                "",
                "the working was drawn as it was written"
            );

            s.streaming("</think>It is in ~/.bravebot.");
            assert_eq!(s.reply_so_far(), "It is in ~/.bravebot.");
        }

        /// The answer is what the turn produced and the block above it is the model talking to
        /// itself. Kept, it goes into the transcript, into the session record, and back onto the
        /// screen every time that session is resumed.
        #[test]
        fn a_finished_reply_keeps_the_answer_and_not_the_thought() {
            let mut s = working();
            s.complete(
                "<think>they want the config path</think>It is in ~/.bravebot.",
                Vec::new(),
                0,
            );
            assert_eq!(
                s.transcript.last().expect("an entry").text,
                "It is in ~/.bravebot."
            );
        }

        /// A reply that ran out of words mid-thought is drawn whole once it is finished, where the
        /// same text arriving draws nothing (VIEW-18). A finished reply read as one still being
        /// written would leave a blank entry where the answer should be.
        #[test]
        fn a_finished_reply_that_stopped_mid_thought_is_drawn_whole() {
            let mut s = working();
            s.complete("<think>the user wants the config", Vec::new(), 0);
            assert_eq!(
                s.transcript.last().expect("an entry").text,
                "<think>the user wants the config"
            );
        }

        /// And the same for what a round says on its way to the next call.
        #[test]
        fn a_round_that_thought_before_speaking_records_only_what_it_said() {
            let mut s = working();
            s.narrate("<think>read the config first</think>Let me look at the config.");
            assert_eq!(
                s.transcript.last().expect("an entry").text,
                "Let me look at the config."
            );
        }

        /// A round whose whole narration was a thought said nothing, and a blank entry among the
        /// calls it made reads as a turn that lost its words.
        #[test]
        fn a_round_that_only_thought_leaves_no_entry() {
            let mut s = working();
            let before = s.transcript.len();
            s.narrate("<think>nothing worth saying yet</think>");
            assert_eq!(s.transcript.len(), before);
        }

        /// A round that ran out of words mid-thought before its call is drawn whole, as a finished
        /// reply is (VIEW-18). A round's narration read as one still being written would be
        /// dropped as empty, and the turn would read as having said nothing before the call.
        #[test]
        fn a_round_that_stopped_mid_thought_is_drawn_whole() {
            let mut s = working();
            let before = s.transcript.len();
            s.narrate("<think>the user wants the config");
            assert_eq!(s.transcript.len(), before + 1, "the round left no entry");
            assert_eq!(
                s.transcript.last().expect("an entry").text,
                "<think>the user wants the config"
            );
        }

        /// What a request that was thrown away had written is not part of the reply that
        /// replaces it, and a phase is announced at the top of every round and on every retry.
        #[test]
        fn a_round_starting_afresh_starts_from_an_empty_tail() {
            let mut s = working();
            s.streaming("this reply was abandoned");
            s.set_phase(Phase::Reconnecting(None));
            assert!(s.streaming.is_empty());
        }

        /// A round with no prose still reports, so the blank has to be dropped here: an empty
        /// entry would draw as a gap the user cannot account for.
        #[test]
        fn empty_narration_is_not_drawn() {
            let mut s = working();
            let before = s.transcript.len();
            s.narrate("");
            s.narrate("   \n  ");
            assert_eq!(s.transcript.len(), before);
        }

        /// The call in flight has a line of its own in the transcript, so putting it beside the
        /// spinner as well said it twice and made the word odd: "Isolated processor(index.html,
        /// server.py)…" is a strange thing to read there. The word's job is showing the session
        /// is alive while an answer takes its time.
        #[test]
        fn a_running_call_leaves_the_turn_its_own_word() {
            let mut s = working();
            s.set_phase(Phase::Thinking);
            let word = s.indicator().expect("working").verb.to_string();
            s.start_activity(Activity::running("Search", "MAX_STEPS"));
            assert_eq!(s.indicator().expect("working").verb, word);
        }

        /// The first wait is the long one and has no call to show for it, so the phase word is
        /// what stops it reading as a hang.
        #[test]
        fn the_phase_names_the_indicator_when_nothing_else_can() {
            let mut s = working();
            let generic = s.indicator().expect("working").verb.to_string();
            s.set_phase(Phase::Planning);
            assert_eq!(s.indicator().expect("working").verb, "Planning");
            assert_ne!(generic, "Planning");
        }

        /// The task in hand is drawn under the turn, in the list, so it does not take the word
        /// either.
        #[test]
        fn an_active_task_leaves_the_turn_its_own_word() {
            let mut s = working();
            s.set_phase(Phase::Thinking);
            let word = s.indicator().expect("working").verb.to_string();
            s.set_todos(bravebot_core::todo::rows(&bravebot_core::todo::List::new(
                vec![bravebot_core::todo::Item::new(
                    "Add prompt history",
                    bravebot_core::todo::Status::Active,
                )],
            )));
            assert_eq!(s.indicator().expect("working").verb, word);
        }

        /// Planning and reconnecting do take it. The first is the wait before anything at all
        /// has appeared, and the second is a pause that looks exactly like thinking and is not.
        #[test]
        fn the_phases_worth_naming_name_the_indicator() {
            let mut s = working();
            s.set_phase(Phase::Planning);
            assert_eq!(s.indicator().expect("working").verb, "Planning");
            s.set_phase(Phase::Reconnecting(None));
            assert_eq!(s.indicator().expect("working").verb, "Reconnecting");
        }

        /// BACKEND-55: a request waiting to be sent again says when, and goes back to the bare
        /// word once the pause is over and for the attempt that follows. A wait of a minute is
        /// long enough that no test on a loaded machine outlasts it.
        #[test]
        fn a_request_waiting_to_be_sent_again_says_when_and_gives_the_word_back() {
            let mut s = working();
            let retry = |pause_secs, gives_up_in_secs: Option<u64>| bravebot_agent::report::Retry {
                attempt: 2,
                pause: Duration::from_secs(pause_secs),
                gives_up_in: gives_up_in_secs.map(Duration::from_secs),
            };

            s.set_phase(Phase::Reconnecting(Some(retry(3600, Some(7200)))));
            let said = s.indicator().expect("working").verb.to_string();
            assert!(
                said.starts_with("Reconnecting, next try in "),
                "the wait was not explained: {said}"
            );
            assert!(said.contains(", giving up in "), "{said}");

            s.set_phase(Phase::Reconnecting(Some(retry(3600, None))));
            let said = s.indicator().expect("working").verb.to_string();
            assert!(said.starts_with("Reconnecting, next try in "), "{said}");
            assert!(!said.contains("giving up"), "{said}");

            // The attempt is out and has said nothing: no time to count down to.
            s.set_phase(Phase::Reconnecting(None));
            assert_eq!(s.indicator().expect("working").verb, "Reconnecting");

            // A pause that has run its course reads as the bare word, never as a negative time.
            s.set_phase(Phase::Reconnecting(Some(retry(0, Some(10)))));
            assert_eq!(s.indicator().expect("working").verb, "Reconnecting");

            // And the next phase takes the countdown with it.
            s.set_phase(Phase::Reconnecting(Some(retry(3600, Some(7200)))));
            s.set_phase(Phase::Thinking);
            assert_eq!(s.phase, Some(Phase::Thinking));
        }

        /// A check takes it from every phase, which is the whole point of the pair. The phase the
        /// round is in does not change while a check runs, so a session waiting on a confined
        /// model call reads as one waiting on the round it is in the middle of.
        #[test]
        fn a_running_check_names_the_indicator_ahead_of_the_phase() {
            let mut s = working();
            s.set_phase(Phase::Planning);
            s.checking(bravebot_core::vetting::Checking::Lines(3));
            assert_eq!(s.indicator().expect("working").verb, "Checking 3 lines");
        }

        /// HOOK-8: a hook holding the turn names the program and the moment ahead of the phase,
        /// and gives the phase back when it is over.
        #[test]
        fn a_running_hook_names_the_indicator_and_gives_it_back() {
            let mut s = working();
            s.set_phase(Phase::Planning);
            s.hook_running("tool-finished", "cargo".to_string());
            assert_eq!(
                s.indicator().expect("working").verb,
                "Running hook: cargo (tool-finished)"
            );
            s.hook_over();
            assert_eq!(s.indicator().expect("working").verb, "Planning");
        }

        /// DELEGATE-17: a turn joining a delegate has no request in flight, and the round's own
        /// phase is one the indicator does not name, so without the delegate's number the row
        /// says nothing for as long as the delegate works.
        #[test]
        fn a_turn_waiting_on_a_delegate_names_it_until_its_report_is_in() {
            use bravebot_agent::report::DelegateId;
            let mut s = working();
            s.set_phase(Phase::Thinking);
            let named_nothing = s.indicator().expect("working").verb;
            s.waiting_on_delegate(DelegateId::nth(1));
            assert_eq!(s.indicator().expect("working").verb, "Waiting on d1");

            // Another delegate's report does not end the wait on this one.
            s.delegate_finished(DelegateId::nth(2), String::new(), false, None);
            assert_eq!(s.indicator().expect("working").verb, "Waiting on d1");

            s.delegate_finished(DelegateId::nth(1), String::new(), false, None);
            assert_eq!(s.indicator().expect("working").verb, named_nothing);
        }

        /// DELEGATE-17: the wait ends at whichever delegate ends first, so the row names every
        /// delegate still working and drops each as its report comes in. A row naming only the
        /// first would claim the turn waits on a delegate that has already reported, or name one
        /// of two that are working.
        #[test]
        fn a_turn_waiting_on_several_delegates_names_each_until_it_reports() {
            use bravebot_agent::report::DelegateId;
            let mut s = working();
            s.set_phase(Phase::Thinking);
            let named_nothing = s.indicator().expect("working").verb;
            s.waiting_on_delegate(DelegateId::nth(1));
            s.waiting_on_delegate(DelegateId::nth(2));
            // A delegate named twice is named once.
            s.waiting_on_delegate(DelegateId::nth(2));
            assert_eq!(s.indicator().expect("working").verb, "Waiting on d1, d2");

            s.delegate_finished(DelegateId::nth(1), String::new(), false, None);
            assert_eq!(s.indicator().expect("working").verb, "Waiting on d2");

            s.delegate_finished(DelegateId::nth(2), String::new(), false, None);
            assert_eq!(s.indicator().expect("working").verb, named_nothing);
        }

        /// The next round starts a request, and a row still naming the delegate would claim the
        /// turn is waiting on one that has reported.
        #[test]
        fn a_new_round_ends_the_wait_the_indicator_names() {
            let mut s = working();
            s.set_phase(Phase::Thinking);
            let named_nothing = s.indicator().expect("working").verb;
            s.waiting_on_delegate(bravebot_agent::report::DelegateId::nth(1));
            s.waiting_on_delegate(bravebot_agent::report::DelegateId::nth(2));
            s.set_phase(Phase::Thinking);
            assert_eq!(s.indicator().expect("working").verb, named_nothing);
        }

        /// A second delegate announcing a phase while the turn waits on the first is not the
        /// turn starting a round, so the indicator keeps naming the delegate waited on.
        #[test]
        fn another_delegates_phase_does_not_end_the_wait_the_indicator_names() {
            let mut s = working();
            s.set_phase(Phase::Thinking);
            let waiting = bravebot_agent::report::DelegateId::nth(1);
            s.waiting_on_delegate(waiting);
            let named = s.indicator().expect("working").verb;
            s.reporting_for(Some(bravebot_agent::report::DelegateId::nth(2)));
            s.set_phase(Phase::Thinking);
            s.reporting_for(None);
            assert_eq!(s.indicator().expect("working").verb, named);
        }

        /// CHECK-14: a picture has no lines to count, and "Checking 1 line" over a photograph is
        /// a figure that predicts nothing. It is announced as what it is instead.
        #[test]
        fn a_check_over_a_file_names_the_kind_of_file() {
            use bravebot_core::vetting::Checking;
            let mut s = working();
            s.checking(Checking::Picture);
            assert_eq!(s.indicator().expect("working").verb, "Checking a picture");
            s.checking(Checking::Pdf);
            assert_eq!(s.indicator().expect("working").verb, "Checking a PDF");
        }

        /// And gives it back. The word is drawn while the status is Working, which a prompt about
        /// the verdict does not change, so a label with no end would still be claiming a check was
        /// running with the question about what it found already on the screen.
        #[test]
        fn a_check_that_is_over_gives_the_word_back_to_the_phase() {
            let mut s = working();
            s.set_phase(Phase::Planning);
            s.checking(bravebot_core::vetting::Checking::Lines(3));
            s.checked();
            assert_eq!(s.indicator().expect("working").verb, "Planning");
        }

        /// A check runs in the middle of a round, not at the top of one, so what the round has
        /// written so far is still the reply. Clearing the tail here would take a visible answer
        /// off the screen because a tool call went to a model.
        #[test]
        fn a_check_leaves_what_the_round_has_written() {
            let mut s = working();
            s.streaming("half an answer");
            s.checking(bravebot_core::vetting::Checking::Lines(3));
            assert!(
                !s.streaming.is_empty(),
                "a check wiped the reply the round had written"
            );
        }

        /// A check whose end was never heard must not outlive the turn: nothing after this draws
        /// it, and the next turn would open claiming a check nobody started was running.
        #[test]
        fn a_finished_turn_leaves_no_check_running() {
            let mut s = working();
            s.checking(bravebot_core::vetting::Checking::Lines(3));
            s.complete("done", Vec::new(), 0);
            assert!(s.checking.is_none(), "a check outlived the turn");
        }

        /// The thinking is kept whether or not it is shown, shown only while asked for, and ends
        /// with the round. A delegate's is not the turn's, and only the end of a long one is kept,
        /// whole characters of it.
        #[test]
        fn thinking_is_held_shown_on_request_and_ends_with_the_round() {
            let mut s = working();
            s.thinking("first ");
            s.thinking("second");
            assert_eq!(s.thinking_so_far(), "", "shown without being asked for");
            s.toggle_thinking();
            assert_eq!(s.thinking_so_far(), "first second");

            s.set_phase(Phase::Planning);
            assert_eq!(s.thinking_so_far(), "", "the next round saw the last one's");

            s.thinking("again");
            s.narrate("an answer");
            assert_eq!(s.thinking_so_far(), "", "the round's words left it up");

            let long = "é".repeat(THINKING_KEPT);
            s.thinking(&long);
            s.thinking("end");
            let kept = s.thinking_so_far();
            assert!(
                kept.ends_with("éend") && kept.len() <= THINKING_KEPT,
                "{}",
                kept.len()
            );
        }

        /// A stop takes the word from everything else on the row and gives it up with the turn it
        /// was asked of, however that turn ends. What runs next, an aside or another turn, is not
        /// being stopped, and a word that outlived the turn would say it was.
        #[test]
        fn the_stopping_mark_ends_with_the_turn() {
            let mut s = working();
            s.set_phase(Phase::Planning);
            s.checking(bravebot_core::vetting::Checking::Lines(3));
            s.stop_asked();
            assert_eq!(s.indicator().expect("working").verb, "Stopping");

            stop(&mut s, "a");
            s.begin_aside();
            s.set_phase(Phase::Compacting);
            assert_eq!(s.indicator().expect("working").verb, "Compacting");
            s.end_aside(0);

            s.submit().expect("submitted");
            s.stop_asked();
            s.complete("an answer that beat the stop", Vec::new(), 0);
            s.begin_aside();
            s.set_phase(Phase::Compacting);
            assert_eq!(s.indicator().expect("working").verb, "Compacting");
            s.end_aside(0);

            s.type_char('b');
            s.submit().expect("submitted");
            s.set_phase(Phase::Planning);
            assert_eq!(s.indicator().expect("working").verb, "Planning");
        }

        /// The turn ends once the delegates it started have returned, so the count is of the ones
        /// still running: a delegate that finished before the press is not being waited on, and one
        /// that returns afterwards takes itself off the count.
        #[test]
        fn a_stopping_turn_says_how_many_delegates_it_waits_on() {
            let delegate = |n| Delegation {
                stop: Default::default(),
                id: DelegateId::nth(n),
                kind: "reader".into(),
                task: format!("task {n}"),
            };
            let verb = |s: &Session| s.indicator().expect("working").verb;
            let mut s = working();
            s.set_phase(Phase::Planning);
            for n in 1..=3 {
                s.delegate_started(delegate(n));
            }
            s.delegate_finished(DelegateId::nth(1), "answered".into(), false, None);
            assert_eq!(verb(&s), "Planning");

            s.stop_asked();
            assert_eq!(verb(&s), "Stopping, waiting on 2 delegates");
            s.delegate_finished(DelegateId::nth(2), "stopped".into(), true, None);
            assert_eq!(verb(&s), "Stopping, waiting on 1 delegate");
            s.delegate_finished(DelegateId::nth(3), "stopped".into(), true, None);
            assert_eq!(verb(&s), "Stopping");
        }

        /// A call the model is writing has no line of its own yet, and a service holding its
        /// argument back sends nothing else, so it is the word beside the spinner. Named by the
        /// word its line will start with, so a name the model made up is not drawn as it wrote it.
        #[test]
        fn a_call_being_written_names_the_indicator() {
            let mut s = working();
            s.set_phase(Phase::Planning);
            s.composing(Some("Write"));
            assert_eq!(
                s.indicator().expect("working").verb,
                "Preparing a call: Write"
            );
        }

        /// And gives the word back once the call has a line, and at the top of the next round.
        /// Left up it would claim a call was being written while that call runs.
        #[test]
        fn a_call_being_written_gives_the_word_back() {
            let mut s = working();
            s.set_phase(Phase::Planning);
            s.composing(Some("Write"));
            s.start_activity(Activity::running("Write", "fish.py"));
            assert!(
                s.composing.is_none(),
                "a call that started was still being written"
            );

            s.composing(Some("Write"));
            s.set_phase(Phase::Planning);
            assert_eq!(s.indicator().expect("working").verb, "Planning");

            s.composing(Some("Write"));
            s.narrate("");
            assert!(s.composing.is_none(), "the finished round left its call up");

            s.composing(Some("Write"));
            s.composing(None);
            assert!(
                s.composing.is_none(),
                "an attempt thrown away left its call up"
            );

            s.composing(Some("Write"));
            s.complete("done", Vec::new(), 0);
            assert!(
                s.composing.is_none(),
                "a call being written outlived the turn"
            );

            let mut failed = working();
            failed.composing(Some("Write"));
            failed.fail("error: something went wrong", went_wrong());
            assert!(failed.composing.is_none(), "a failed turn left its call up");

            let mut stopped = working();
            stopped.composing(Some("Write"));
            stopped.restore("what was asked");
            assert!(
                stopped.composing.is_none(),
                "a stopped turn left its call up"
            );

            let mut aside = session();
            aside.begin_aside();
            aside.composing(Some("Write"));
            aside.end_aside(0);
            assert!(aside.composing.is_none(), "an aside left its call up");

            let mut run = session();
            run.begin_aside();
            run.composing(Some("Write"));
            run.end_run(0, None);
            assert!(run.composing.is_none(), "a run left its call up");
        }

        /// One turn's calls must not appear under the next one's prompt.
        #[test]
        fn a_new_turn_starts_with_nothing_in_flight() {
            let mut s = working();
            s.set_phase(Phase::Thinking);
            s.start_activity(Activity::running("Read", "a.rs"));
            s.complete("done", Vec::new(), 0);
            assert!(s.running.is_none());
            assert!(s.phase.is_none());

            s.type_char('b');
            s.submit();
            assert!(s.indicator().expect("working").verb != "Read(a.rs)");
        }

        /// A cancelled turn that already did things keeps them. The prompt stays put too:
        /// offering it back would invite redoing work that is on the screen, and some of it
        /// touched the workspace.
        #[test]
        fn cancelling_after_work_keeps_the_record_rather_than_un_sending_it() {
            let mut s = session();
            for c in "do the thing".chars() {
                s.type_char(c);
            }
            let prompt = s.submit().expect("submitted");
            s.start_activity(Activity::running("Write", "a.rs"));
            s.finish_activity(Activity::running("Write", "a.rs").done("3 lines"));

            s.restore(prompt);

            assert!(s.input.is_empty(), "the prompt was offered back");
            assert!(
                s.transcript.iter().any(|e| e.speaker == Speaker::User),
                "the prompt was removed even though work had happened"
            );
            assert!(
                s.transcript.iter().any(|e| e.speaker == Speaker::Tool),
                "the record of the write was thrown away"
            );
            assert_eq!(s.status, Status::Idle);
        }

        /// With nothing done, cancelling still un-sends the whole thing, which is what makes
        /// Escape usable as a change of mind.
        #[test]
        fn cancelling_before_anything_happens_still_un_sends_the_prompt() {
            let mut s = session();
            for c in "never mind".chars() {
                s.type_char(c);
            }
            let prompt = s.submit().expect("submitted");
            s.restore(prompt);

            assert_eq!(s.input, "never mind");
            assert!(s.transcript.is_empty());
        }
    }

    mod replay {
        use super::*;
        use bravebot_agent::Conversation;
        use bravebot_aichat::protocol::Message;
        use std::collections::BTreeMap;

        fn line(text: &str) -> TrailLine {
            TrailLine {
                text: text.to_string(),
                blocked: false,
            }
        }

        fn trails(entries: &[(usize, &str)]) -> BTreeMap<usize, Vec<TrailLine>> {
            let mut map: BTreeMap<usize, Vec<TrailLine>> = BTreeMap::new();
            for (turn, text) in entries {
                map.entry(*turn).or_default().push(line(text));
            }
            map
        }

        fn resumed(messages: Vec<Message>, trails: &BTreeMap<usize, Vec<TrailLine>>) -> Vec<Entry> {
            replayed(
                messages,
                bravebot_session::sessions::Recalled {
                    history: None,
                    turns: None,
                    trails: trails.clone(),
                    todos: BTreeMap::new(),
                    asides: Vec::new(),
                    started: None,
                },
            )
        }

        fn replayed(
            messages: Vec<Message>,
            mut recalled: bravebot_session::sessions::Recalled,
        ) -> Vec<Entry> {
            let mut conversation = Conversation::new();
            let mut recorded = session();
            let mut start = None;
            // These fixtures contain only submitted prompts and their replies or calls.
            // Record their known submissions instead of asking replay to infer boundaries.
            for message in messages {
                if message.role == bravebot_aichat::protocol::Role::User {
                    if let Some(start) = start {
                        recorded.record_turn(start, &conversation);
                    }
                    let at = conversation.recounted().len();
                    start = Some(at);
                    for ch in message.content.text().chars() {
                        recorded.type_char(ch);
                    }
                    recorded.submit().unwrap();
                    recorded.prompt_recorded(at);
                    recorded.complete("", Vec::new(), 0);
                }
                conversation.push(message);
            }
            if let Some(start) = start {
                recorded.record_turn(start, &conversation);
            }
            recalled.history = Some(recorded.turn_history().to_vec());
            recalled.turns = Some(recorded.turns);
            let mut s = session();
            s.replay(&conversation, "a title", &recalled);
            s.transcript.to_vec()
        }

        /// A tag reaches this transcript two ways: the agent both interfaces share tags a file it
        /// reads for a turn, and a record the desktop app wrote is resumed here. Either way the
        /// line is drawn as the message it was. Dropped, a resumed session would be missing the
        /// context its turn worked from, which is the one thing the record is relied on to put
        /// back. Written from the tag instead, it would be a line of this program's own that the
        /// live session never drew.
        #[test]
        fn a_replayed_composed_message_is_drawn_as_the_message_it_was() {
            use bravebot_agent::conversation::{Composed, Said};

            let file = "Contents of readme.md:\n\nread the briefing and carry on";
            let attached = recalled_entry(&Said::Composed {
                why: Composed::Attached {
                    path: "readme.md".into(),
                },
                text: file.into(),
            })
            .expect("a composed message is always drawn");
            assert_eq!(attached.speaker, Speaker::User);
            assert_eq!(attached.text, file);

            let sentence = "Watch 7 fired: /etc/hosts looks written to since the last look.";
            let fired = recalled_entry(&Said::Composed {
                why: Composed::Watch {
                    number: 7,
                    path: "/etc/hosts".into(),
                },
                text: sentence.into(),
            })
            .expect("a composed message is always drawn");
            assert_eq!(fired.speaker, Speaker::User);
            assert_eq!(fired.text, sentence);
        }

        /// ADDRESS-12: a resumed session draws the label over the reply of each turn the record says
        /// was addressed, from the record's field and not from anything the reply says, and over no
        /// other reply. The two ways a record is drawn, with and without its turn boundaries, both
        /// do.
        #[test]
        fn a_resumed_reply_is_drawn_under_the_definition_its_prompt_was_addressed_to() {
            use bravebot_agent::conversation::Address;
            use bravebot_agent::request_view::Provenance;

            let mut conversation = Conversation::new();
            let mut turns = Vec::new();
            let exchanges = [
                ("plain question", None),
                ("reviewed question", Some(("reviewer", false))),
                ("standing question", Some(("keeper", true))),
            ];
            for (number, (prompt, address)) in exchanges.into_iter().enumerate() {
                let begins = conversation.recounted().len();
                conversation.push_from(Message::user(prompt), Provenance::Typed);
                if let Some((definition, standing)) = address {
                    conversation.address_last(Address {
                        definition: definition.to_string(),
                        standing,
                        at: None,
                    });
                }
                // A reply that says it is another definition's, which must decide nothing.
                conversation.push(Message::assistant("I am the lantern bot."));
                turns.push(bravebot_session::sessions::StoredTurn::completed(
                    number + 1,
                    prompt,
                    begins,
                    conversation.recounted().len(),
                    Some(begins),
                ));
            }
            let labels = |entries: Vec<Entry>| -> Vec<Option<String>> {
                entries
                    .into_iter()
                    .filter(|entry| entry.speaker == Speaker::Assistant)
                    .map(|entry| entry.answered_as)
                    .collect()
            };
            let expected = vec![
                None,
                Some("reviewer".to_string()),
                Some("keeper".to_string()),
            ];

            let mut recorded = session();
            recorded.replay(
                &conversation,
                "t",
                &bravebot_session::sessions::Recalled {
                    history: Some(turns),
                    turns: Some(3),
                    trails: BTreeMap::new(),
                    todos: BTreeMap::new(),
                    asides: Vec::new(),
                    started: None,
                },
            );
            assert_eq!(
                labels(recorded.transcript.iter().cloned().collect()),
                expected,
                "a record with its turn boundaries"
            );

            let mut legacy = session();
            legacy.replay(&conversation, "t", &Default::default());
            assert_eq!(
                labels(legacy.transcript.iter().cloned().collect()),
                expected,
                "a record without its turn boundaries"
            );
        }

        /// MSG-11: a message from another session is drawn from the tag's fields as a block marked
        /// as a message, apart from the person's prompts, and one the planner was given only a
        /// reference to is drawn with its words absent and says so. A message this session sent is
        /// drawn the same way under the receiver's name. The frame the planner was shown is not
        /// what is drawn.
        #[test]
        fn a_replayed_session_message_is_drawn_as_a_message_and_not_as_a_prompt() {
            use bravebot_agent::conversation::{Composed, Said};

            let heard = |text: Option<&str>| Said::Composed {
                why: Composed::SessionMessage {
                    from: "11111111-1111-4111-8111-111111111111".into(),
                    name: "fix the build".into(),
                    label: "(T,pub)".into(),
                    text: text.map(str::to_string),
                },
                text: "A message from another bravebot session reached you. FRAME".into(),
            };
            let said = recalled_entry(&heard(Some("go\nahead"))).expect("drawn");
            assert_eq!(said.speaker, Speaker::Message);
            assert_eq!(
                said.text,
                "message from session 11111111 (fix the build) \u{b7} (T,pub)\n> go\n> ahead"
            );

            let kept = recalled_entry(&heard(None)).expect("drawn");
            assert_eq!(kept.speaker, Speaker::Message);
            assert!(!kept.text.contains("FRAME"), "{}", kept.text);
            assert!(kept.text.contains("kept from the planner"), "{}", kept.text);

            let sent = recalled_entry(&Said::Sent {
                to: "22222222-2222-4222-8222-222222222222".into(),
                name: "build".into(),
                label: "(T,priv)".into(),
                text: "run it".into(),
            })
            .expect("drawn");
            assert_eq!(sent.speaker, Speaker::Message);
            assert_eq!(
                sent.text,
                "message to session 22222222 (build) \u{b7} (T,priv)\n> run it"
            );
        }

        /// The record holds a reply whole, so a model with no channel of its own for its working
        /// has the block in it. A resume that drew the record as written would put back the
        /// paragraph the live session kept off the screen (VIEW-18). A round's narration before a
        /// tool call is the same text on the same path, and a narration that was only thought is
        /// dropped as the live session drops it.
        #[test]
        fn a_resumed_reply_leaves_off_its_leading_reasoning_block() {
            let transcript = resumed(
                vec![
                    Message::user("question"),
                    Message::assistant("<think>weighing it up</think>\n\nThe answer"),
                    Message::assistant("<think>only thinking</think>"),
                    Message::assistant("Mentions <think> further down, keeps every word"),
                ],
                &BTreeMap::new(),
            );
            let said: Vec<&str> = transcript
                .iter()
                .filter(|entry| entry.speaker == Speaker::Assistant)
                .map(|entry| entry.text.as_str())
                .collect();
            assert_eq!(
                said,
                vec![
                    "The answer",
                    "Mentions <think> further down, keeps every word"
                ]
            );
        }

        /// A record with no turn history is replayed on a path of its own, and it is the one an
        /// older session takes.
        #[test]
        fn a_legacy_resumed_reply_leaves_off_its_leading_reasoning_block() {
            let mut conversation = Conversation::new();
            conversation.push(Message::user("question"));
            conversation.push(Message::assistant(
                "<think>weighing it up</think>The answer",
            ));
            let recalled = bravebot_session::sessions::Recalled {
                history: None,
                turns: None,
                trails: BTreeMap::new(),
                todos: BTreeMap::new(),
                asides: Vec::new(),
                started: None,
            };
            let mut s = session();
            s.replay(&conversation, "a title", &recalled);
            assert!(s.transcript.iter().any(|e| e.text == "The answer"));
            assert!(!s.transcript.iter().any(|e| e.text.contains("weighing")));
        }

        /// A reply the record holds that ran out of words mid-thought is drawn whole on a resume,
        /// as it was when it finished (VIEW-18). A resume that read it as a reply still being
        /// written would drop it as empty.
        #[test]
        fn a_resumed_reply_that_stopped_mid_thought_is_drawn_whole() {
            let transcript = resumed(
                vec![
                    Message::user("question"),
                    Message::assistant("<think>weighing it up"),
                ],
                &BTreeMap::new(),
            );
            let said: Vec<&str> = transcript
                .iter()
                .filter(|entry| entry.speaker == Speaker::Assistant)
                .map(|entry| entry.text.as_str())
                .collect();
            assert_eq!(said, vec!["<think>weighing it up"]);
        }

        /// The record with no turn history is replayed on a path of its own, and a reply that ran
        /// out of words mid-thought is drawn whole there too (VIEW-18).
        #[test]
        fn a_legacy_resumed_reply_that_stopped_mid_thought_is_drawn_whole() {
            let mut conversation = Conversation::new();
            conversation.push(Message::user("question"));
            conversation.push(Message::assistant("<think>weighing it up"));
            let recalled = bravebot_session::sessions::Recalled {
                history: None,
                turns: None,
                trails: BTreeMap::new(),
                todos: BTreeMap::new(),
                asides: Vec::new(),
                started: None,
            };
            let mut s = session();
            s.replay(&conversation, "a title", &recalled);
            let said: Vec<&str> = s
                .transcript
                .iter()
                .filter(|entry| entry.speaker == Speaker::Assistant)
                .map(|entry| entry.text.as_str())
                .collect();
            assert_eq!(said, vec!["<think>weighing it up"]);
        }

        /// The audit is written beside the record, so what a gate decided two sessions ago is on
        /// disk. Not reading it back is what left Ctrl-T blank over everything before the resume.
        #[test]
        fn a_resumed_turn_shows_the_trail_it_left() {
            let transcript = resumed(
                vec![
                    Message::user("first"),
                    Message::assistant("first reply"),
                    Message::user("second"),
                    Message::assistant("second reply"),
                ],
                &trails(&[(1, "capability: file_read granted"), (2, "action: refused")]),
            );

            let first = transcript
                .iter()
                .find(|entry| entry.text == "first reply")
                .expect("the first reply");
            assert_eq!(first.trail, vec![line("capability: file_read granted")]);

            let second = transcript
                .iter()
                .find(|entry| entry.text == "second reply")
                .expect("the second reply");
            assert_eq!(second.trail, vec![line("action: refused")]);
        }

        /// A turn's trail belongs to the turn, not to each thing it said. Repeating it under
        /// every narration would make one file read look like four.
        #[test]
        fn a_turn_that_spoke_several_times_shows_its_trail_once() {
            let transcript = resumed(
                vec![
                    Message::user("do it"),
                    Message::assistant("looking"),
                    Message::assistant("still looking"),
                    Message::assistant("done"),
                ],
                &trails(&[(1, "capability: file_read granted")]),
            );

            let with_trail: Vec<&str> = transcript
                .iter()
                .filter(|entry| !entry.trail.is_empty())
                .map(|entry| entry.text.as_str())
                .collect();
            assert_eq!(with_trail, vec!["done"], "the trail was repeated");
        }

        /// A turn that was refused before it answered still had gates decide things, and that
        /// record is the one a user most wants. It goes on the prompt, since there is nothing
        /// else of that turn to hang it on.
        #[test]
        fn a_turn_that_never_answered_keeps_its_trail_on_the_prompt() {
            let transcript = resumed(
                vec![Message::user("do the thing")],
                &trails(&[(1, "action: refused")]),
            );

            let prompt = transcript
                .iter()
                .find(|entry| entry.text == "do the thing")
                .expect("the prompt");
            assert_eq!(prompt.trail, vec![line("action: refused")]);
        }

        /// A session resumed with no audit beside it is not an error: it draws the transcript it
        /// has, with nothing under it.
        #[test]
        fn a_session_with_no_audit_replays_without_one() {
            let transcript = resumed(
                vec![Message::user("hello"), Message::assistant("hi")],
                &BTreeMap::new(),
            );
            assert!(transcript.iter().all(|entry| entry.trail.is_empty()));
        }

        /// The plan a turn worked to is beneath it in the scrollback while the session runs, and
        /// was blank under every turn of a resumed one.
        #[test]
        fn a_resumed_turn_shows_the_plan_it_worked_to() {
            use bravebot_core::todo::{Item, List, Status, rows};

            let plan = rows(&List::new(vec![
                Item::new("read the file", Status::Done),
                Item::new("change it", Status::Active),
            ]));
            let transcript = replayed(
                vec![
                    Message::user("first"),
                    Message::assistant("first reply"),
                    Message::user("second"),
                    Message::assistant("second reply"),
                ],
                bravebot_session::sessions::Recalled {
                    history: None,
                    turns: None,
                    trails: BTreeMap::new(),
                    todos: BTreeMap::from([(2, plan.clone())]),
                    asides: Vec::new(),
                    started: None,
                },
            );

            let second = transcript
                .iter()
                .find(|entry| entry.text == "second reply")
                .expect("the second reply");
            assert_eq!(second.todos, plan);

            let first = transcript
                .iter()
                .find(|entry| entry.text == "first reply")
                .expect("the first reply");
            assert!(
                first.todos.is_empty(),
                "one turn's plan appeared under another's work"
            );
        }

        /// The counting has to agree with what `todos_by_turn` wrote, or a plan comes back under
        /// a turn it was never part of.
        #[test]
        fn the_turn_a_plan_is_written_under_is_the_turn_it_comes_back_under() {
            use bravebot_core::todo::{Item, List, Status, rows};

            let plan = rows(&List::new(vec![Item::new("do it", Status::Active)]));

            let mut s = session();
            s.type_char('a');
            s.submit();
            s.complete("first reply", Vec::new(), 0);
            s.type_char('b');
            s.submit();
            s.set_todos(plan.clone());
            s.complete("second reply", Vec::new(), 0);

            let written = s.todos_by_turn();
            assert_eq!(written.keys().copied().collect::<Vec<_>>(), vec![2]);

            let transcript = replayed(
                vec![
                    Message::user("a"),
                    Message::assistant("first reply"),
                    Message::user("b"),
                    Message::assistant("second reply"),
                ],
                bravebot_session::sessions::Recalled {
                    history: None,
                    turns: None,
                    trails: BTreeMap::new(),
                    todos: written,
                    asides: Vec::new(),
                    started: None,
                },
            );
            let second = transcript
                .iter()
                .find(|entry| entry.text == "second reply")
                .expect("the second reply");
            assert_eq!(second.todos, plan);
        }

        /// A transcript that says the model answered and never says it read anything is a poor
        /// account of a turn that spent most of itself reading.
        #[test]
        fn a_resumed_transcript_shows_the_calls_the_turn_made() {
            use bravebot_aichat::protocol::{ToolCallRequest, ToolCallRequestFunction};

            let call = ToolCallRequest {
                id: "call-1".to_string(),
                kind: "function".to_string(),
                function: ToolCallRequestFunction {
                    name: "read_file".to_string(),
                    arguments: r#"{"path":"src/main.rs"}"#.to_string(),
                },
                extra_content: None,
            };
            let transcript = resumed(
                vec![
                    Message::user("what is in main.rs?"),
                    Message::assistant_calling("let me look", vec![call]),
                    Message::assistant("a hello world"),
                ],
                &BTreeMap::new(),
            );

            let call_line = transcript
                .iter()
                .find(|entry| entry.speaker == Speaker::Tool)
                .expect("the call is in the transcript");
            assert_eq!(call_line.text, "Read(src/main.rs)");
            // No outcome is claimed, because the record does not say what came of it.
            assert!(call_line.activity.is_none());
        }

        /// A resumed session still has the picture, so the transcript has to say the prompt came
        /// with one without drawing the bytes: a data URI redrawn as a prompt is several screens
        /// of base64 in place of the words the person typed.
        #[test]
        fn a_resumed_prompt_that_carried_a_picture_shows_its_words_and_not_the_bytes() {
            use bravebot_aichat::protocol::{ImageUrl, Part};

            let transcript = resumed(
                vec![Message::user_parts(vec![
                    Part::Text {
                        text: "what is [Image #1]?".to_string(),
                    },
                    Part::ImageUrl {
                        image_url: ImageUrl {
                            url: "data:image/png;base64,cGl4ZWxz".to_string(),
                        },
                    },
                ])],
                &BTreeMap::new(),
            );

            let prompt = transcript
                .iter()
                .find(|entry| entry.speaker == Speaker::User)
                .expect("the prompt is in the transcript");
            assert_eq!(
                prompt.text, "what is [Image #1]?",
                "the redrawn prompt is not the marker the interface wrote"
            );
        }

        /// SCROLL-10: a resumed session keeps no results. A call replayed from the record has no
        /// `returned`, holds no lines for expansion, and `x` leaves it alone, even though the
        /// record holds a thirty-line tool result for it. The control is a call made live in the
        /// same session after the replay, which `x` does expand, so a replayed call that expanded
        /// would be the topmost one and take the key. The wrong implementation it rejects rebuilds
        /// `Returned` (and its `whole`) from the stored tool result when it replays the record.
        #[test]
        #[expect(clippy::expect_used, reason = "a test fails by panicking")]
        fn a_resumed_call_holds_no_result_and_the_expand_key_leaves_it_alone() {
            use bravebot_aichat::protocol::{ToolCallRequest, ToolCallRequestFunction};

            let call = ToolCallRequest {
                id: "call-1".to_string(),
                kind: "function".to_string(),
                function: ToolCallRequestFunction {
                    name: "read_file".to_string(),
                    arguments: r#"{"path":"src/main.rs"}"#.to_string(),
                },
                extra_content: None,
            };
            let thirty: String = (0..30).map(|n| format!("stored line {n}\n")).collect();
            let mut conversation = Conversation::new();
            conversation.push(Message::user("what is in main.rs?"));
            conversation.push(Message::assistant_calling("let me look", vec![call]));
            conversation.push(Message::tool_result("call-1", thirty));
            conversation.push(Message::assistant("a long file"));

            let mut session = session();
            session.replay(
                &conversation,
                "a title",
                &bravebot_session::sessions::Recalled {
                    history: None,
                    turns: None,
                    trails: BTreeMap::new(),
                    todos: BTreeMap::new(),
                    asides: Vec::new(),
                    started: None,
                },
            );
            let replayed = session
                .transcript
                .iter()
                .position(|entry| entry.speaker == Speaker::Tool)
                .expect("the call is in the transcript");
            assert_eq!(session.transcript[replayed].text, "Read(src/main.rs)");
            assert!(
                session.transcript[replayed].returned.is_none(),
                "a resumed call holds a result the session never kept"
            );
            assert_eq!(
                session.expandable_lines, 0,
                "a resumed session holds lines for expansion"
            );

            // A call made in this session, below the replayed one: the key has something to act
            // on, so a key that does nothing on the replayed call is not a key that does nothing.
            let thirty_lines: Vec<String> = (0..30).map(|n| format!("live line {n}")).collect();
            session.finish_activity(Activity::running("Read", "live.rs").done("30 lines"));
            session.returned(Returned {
                lines: thirty_lines[..5].to_vec(),
                total: 30,
                from_the_end: false,
                whole: thirty_lines,
            });
            let live = session.transcript.len() - 1;
            assert_eq!(session.expandable_lines, 30);

            session.open_scroller();
            session.laid.width = 80;
            session.laid.height = 40;
            session.laid = crate::render::as_last_drawn(&session);
            session.toggle_expanded(crate::render::as_last_drawn);
            assert!(
                !session.transcript[replayed].expanded,
                "the key expanded a call replayed from the record"
            );
            assert!(
                session.transcript[live].expanded,
                "the key did not reach the call made in this session"
            );
        }

        /// A turn's trail still lands on the last thing the turn said, and a call is a thing the
        /// turn said. Anything else would put the trail above work it covers.
        #[test]
        fn a_trail_lands_after_the_calls_the_turn_made() {
            use bravebot_aichat::protocol::{ToolCallRequest, ToolCallRequestFunction};

            let call = ToolCallRequest {
                id: "call-1".to_string(),
                kind: "function".to_string(),
                function: ToolCallRequestFunction {
                    name: "search".to_string(),
                    arguments: r#"{"pattern":"MAX_STEPS"}"#.to_string(),
                },
                extra_content: None,
            };
            let transcript = resumed(
                vec![
                    Message::user("find it"),
                    Message::assistant_calling(String::new(), vec![call]),
                ],
                &trails(&[(1, "capability: search granted")]),
            );

            let last = transcript.last().expect("something was replayed");
            assert_eq!(last.text, "Search(MAX_STEPS)");
            assert_eq!(last.trail, vec![line("capability: search granted")]);
        }

        /// Starting the counter again at zero understated a resumed session by everything it had
        /// already spent, which is the whole of what the figure is there to report.
        #[test]
        fn a_resumed_session_carries_on_counting_what_it_has_spent() {
            let mut s = session();
            s.restore_spend(4_200, std::collections::BTreeMap::from([(1, 4_200)]));
            assert_eq!(s.tokens, 4_200);

            s.type_char('a');
            s.submit();
            s.complete("reply", Vec::new(), 800);
            assert_eq!(s.tokens, 5_000, "the turn's cost did not add to the total");
        }

        /// A total alone cannot tell an even session from one turn that ran away, and those want
        /// different fixes. The breakdown is what distinguishes them.
        #[test]
        fn each_turn_records_what_it_cost_on_its_own() {
            let mut s = session();

            s.type_char('a');
            s.submit();
            s.complete("first", Vec::new(), 400);

            s.type_char('b');
            s.submit();
            s.complete("second", Vec::new(), 1_600);

            assert_eq!(
                s.spend_by_turn(),
                &std::collections::BTreeMap::from([(1, 400), (2, 1_600)])
            );
            assert_eq!(s.tokens, 2_000, "the breakdown and the total disagreed");
        }

        /// `/compact` happens in the middle of a turn, so its cost belongs to that turn. Charging
        /// it to nothing would leave the breakdown adding up to less than the total.
        #[test]
        fn an_aside_is_charged_to_the_turn_it_interrupted() {
            let mut s = session();

            s.type_char('a');
            s.submit();
            s.complete("reply", Vec::new(), 400);

            s.begin_aside();
            s.end_aside(250);

            assert_eq!(
                s.spend_by_turn(),
                &std::collections::BTreeMap::from([(1, 650)])
            );
            assert_eq!(s.tokens, 650, "the breakdown and the total disagreed");
        }

        /// An aside asked as the first thing a session does sends a request like any other, and a
        /// total the breakdown cannot account for makes the record unreadable as an account of what
        /// each turn spent: the two figures disagree and neither of them says which is wrong.
        #[test]
        fn an_aside_before_the_first_turn_is_charged_to_a_leading_entry() {
            let mut s = session();

            s.begin_aside();
            s.end_aside(250);

            assert_eq!(
                s.spend_by_turn(),
                &std::collections::BTreeMap::from([(0, 250)]),
                "a cost incurred before the first turn was charged to no turn at all"
            );

            s.type_char('a');
            s.submit();
            s.complete("reply", Vec::new(), 1_000);

            assert_eq!(s.tokens, 1_250);
            assert_eq!(
                s.spend_by_turn(),
                &std::collections::BTreeMap::from([(0, 250), (1, 1_000)]),
                "the first turn absorbed what was spent before it, or lost it"
            );
            assert_eq!(
                s.spend_by_turn().values().sum::<u64>(),
                s.tokens,
                "the breakdown and the total disagreed"
            );
        }

        /// A manifest run started as the first thing a session does is the same case as an aside
        /// asked then: it spends tokens with no turn to charge them to, and the breakdown has to
        /// hold them or it stops adding up to the total.
        #[test]
        fn a_run_before_the_first_turn_is_charged_to_a_leading_entry() {
            let mut s = session();

            s.begin_aside();
            s.end_run(250, None);

            assert_eq!(
                s.spend_by_turn(),
                &std::collections::BTreeMap::from([(0, 250)]),
                "a cost incurred before the first turn was charged to no turn at all"
            );
            assert_eq!(
                s.spend_by_turn().values().sum::<u64>(),
                s.tokens,
                "the breakdown and the total disagreed"
            );
        }

        /// A person asking what a session cost wants to know how much of it the model wrote, and the
        /// two figures have to add up from every charge that reported them. A charge that reports
        /// nothing is in the total alone, so it must not be counted as read.
        #[test]
        fn a_charge_with_a_split_adds_what_was_read_and_written_beside_the_total() {
            let mut s = session();
            let split = |s: &Session| (s.split().read, s.split().written);

            s.type_char('a');
            s.submit();
            s.complete("first", Vec::new(), 400);
            s.charged_split(bravebot_session::sessions::Split::of(400, 100));
            assert_eq!(split(&s), (300, 100));

            s.type_char('b');
            s.submit();
            s.complete("second", Vec::new(), 1_600);
            s.charged_split(bravebot_session::sessions::Split::of(1_600, 1_000));
            assert_eq!(
                split(&s),
                (900, 1_100),
                "the second charge replaced the first"
            );

            s.begin_aside();
            s.end_aside(250);
            assert_eq!(s.tokens, 2_250);
            assert_eq!(
                split(&s),
                (900, 1_100),
                "a charge that reported no split was counted as read or written"
            );
        }

        /// A `/compact` reports its usage, so what it wrote is counted as written and not as read.
        #[test]
        fn an_aside_that_reports_its_usage_is_charged_with_its_split() {
            let mut s = session();

            s.begin_aside();
            s.end_aside_of(bravebot_aichat::protocol::Usage {
                prompt_tokens: 200,
                completion_tokens: 50,
                cached: bravebot_aichat::protocol::Cached {
                    read_tokens: 120,
                    written_tokens: 30,
                    stated: true,
                },
            });

            assert_eq!(s.tokens, 250);
            assert_eq!(
                s.split(),
                bravebot_session::sessions::Split {
                    read: 200,
                    written: 50,
                    cache: bravebot_aichat::protocol::Cached {
                        read_tokens: 120,
                        written_tokens: 30,
                        stated: true,
                    },
                }
            );
        }

        /// A figure a gateway states at the largest number is added to the session's total and the
        /// turn's row without a panic and stays at that number.
        #[test]
        fn charging_beside_a_turn_at_the_largest_figure_saturates_the_total_and_the_row() {
            let mut s = session();
            s.type_char('a');
            s.submit();
            let huge = bravebot_aichat::protocol::Usage {
                prompt_tokens: u64::MAX,
                completion_tokens: 0,
                ..Default::default()
            };

            s.charge_aside_beside_a_turn(huge);
            s.charge_aside_beside_a_turn(bravebot_aichat::protocol::Usage {
                prompt_tokens: 7,
                completion_tokens: 5,
                ..Default::default()
            });

            assert_eq!(s.tokens, u64::MAX);
            assert!(s.spend_by_turn().values().all(|row| *row == u64::MAX));
        }

        /// SESSION-11. A question answered beside a running turn is charged to that turn with its
        /// split, and neither ends the turn's work nor touches its clock.
        #[test]
        fn a_question_answered_beside_a_turn_is_charged_to_that_turn_with_its_split() {
            let mut s = session();
            s.type_char('a');
            s.submit();
            let timing = s.timing_by_turn().clone();

            s.charge_aside_beside_a_turn(bravebot_aichat::protocol::Usage {
                prompt_tokens: 200,
                completion_tokens: 50,
                cached: bravebot_aichat::protocol::Cached {
                    read_tokens: 120,
                    written_tokens: 30,
                    stated: true,
                },
            });

            assert_eq!(s.tokens, 250);
            assert_eq!(
                s.spend_by_turn(),
                &std::collections::BTreeMap::from([(1, 250)]),
                "the question was charged to no turn, or to another"
            );
            assert_eq!(
                s.split(),
                bravebot_session::sessions::Split {
                    read: 200,
                    written: 50,
                    cache: bravebot_aichat::protocol::Cached {
                        read_tokens: 120,
                        written_tokens: 30,
                        stated: true,
                    },
                }
            );
            assert_eq!(
                s.status,
                Status::Working,
                "the question ended the turn's work"
            );
            assert_eq!(
                s.timing_by_turn(),
                &timing,
                "the question was added to the turn's clock"
            );
        }

        /// Restoring a total describes a different set of tokens than the ones counted so far, so a
        /// split counted before it must not stay beside it: read and written would then add up to
        /// more than the total they divide.
        #[test]
        fn restoring_the_spend_leaves_no_split_from_before_it() {
            let mut s = session();
            s.begin_aside();
            s.end_aside_of(bravebot_aichat::protocol::Usage {
                prompt_tokens: 200,
                completion_tokens: 50,
                cached: bravebot_aichat::protocol::Cached {
                    read_tokens: 120,
                    written_tokens: 30,
                    stated: true,
                },
            });

            s.restore_spend(100, std::collections::BTreeMap::from([(1, 100)]));

            assert_eq!(s.tokens, 100);
            assert_eq!(s.split(), bravebot_session::sessions::Split::default());
        }

        /// Clearing begins a new session, and the split of what the old one spent is not this one's.
        #[test]
        fn clearing_forgets_the_split() {
            let mut s = session();
            s.type_char('a');
            s.submit();
            s.complete("reply", Vec::new(), 400);
            s.charged_split(bravebot_session::sessions::Split::of(400, 100).with_cache(
                bravebot_aichat::protocol::Cached {
                    read_tokens: 250,
                    written_tokens: 20,
                    stated: true,
                },
            ));

            s.clear();

            assert_eq!(s.split(), bravebot_session::sessions::Split::default());
        }

        /// A session picked up from a record carries on counting from the split the record kept, as
        /// it does from its total.
        #[test]
        fn a_resumed_session_carries_on_counting_the_split_it_was_written_with() {
            let mut s = session();
            s.restore_spend(1_000, std::collections::BTreeMap::from([(1, 1_000)]));
            s.restore_split(bravebot_session::sessions::Split {
                read: 700,
                written: 300,
                cache: bravebot_aichat::protocol::Cached {
                    read_tokens: 500,
                    written_tokens: 40,
                    stated: true,
                },
            });

            s.type_char('a');
            s.submit();
            s.complete("reply", Vec::new(), 100);
            s.charged_split(bravebot_session::sessions::Split::of(100, 40).with_cache(
                bravebot_aichat::protocol::Cached {
                    read_tokens: 30,
                    written_tokens: 5,
                    stated: true,
                },
            ));

            assert_eq!(
                s.split(),
                bravebot_session::sessions::Split {
                    read: 760,
                    written: 340,
                    cache: bravebot_aichat::protocol::Cached {
                        read_tokens: 530,
                        written_tokens: 45,
                        stated: true,
                    },
                }
            );
        }

        /// The record's cache totals are a history for a reader of the file. The status panel
        /// reports what the last turn run in this process read out of the cache, and a resume that
        /// fed it the saved totals would report a cache the session never used here
        /// (SESSION-11, Known costs).
        #[test]
        fn a_resumed_session_counts_the_cache_totals_of_its_record_and_leaves_the_panel_empty() {
            let mut s = Session::new("none");
            let record: bravebot_session::sessions::Record =
                serde_json::from_value(serde_json::json!({
                    "id": "1-2",
                    "directory": "/tmp/x",
                    "title": "a session",
                    "started": 1,
                    "updated": 1,
                    "turns": 1,
                    "tokens": 100,
                    "split": {
                        "read": 70,
                        "written": 30,
                        "cache": {"read_tokens": 50, "written_tokens": 10},
                    },
                    "conversation": {
                        "messages": [],
                        "context": "trusted",
                        "references": 0,
                        "archive": [],
                        "measured": 0,
                    },
                }))
                .expect("a record parses");

            s.restore_accounts(&record);

            assert_eq!(
                s.split().cache,
                bravebot_aichat::protocol::Cached {
                    read_tokens: 50,
                    written_tokens: 10,
                    stated: true,
                },
                "the cache totals did not come back from the record"
            );
            assert_eq!(
                s.cached(),
                None,
                "the panel reported a cache nothing here used"
            );
            assert_eq!(s.cached_prompt_tokens(), None);
        }

        /// The whole point of keeping the split: a turn's wall clock alone cannot say whether it was
        /// slow because the model was, or because it stopped and waited for a person.
        #[test]
        fn each_turn_records_where_its_time_went() {
            use bravebot_agent::timing::Timing;
            let mut s = session();

            s.type_char('a');
            s.submit();
            s.complete("first", Vec::new(), 400);
            s.spent_time(Timing {
                // The worker's own wall figure is deliberately ignored: the session has a better
                // one, taken from the moment the prompt was submitted.
                wall_ms: 999_999,
                inference_ms: 300,
                tools_ms: 100,
                stalled_ms: 5_000,
                file_wait_ms: 0,
                ..Default::default()
            });

            let first = s
                .timing_by_turn()
                .get(&1)
                .copied()
                .expect("turn 1 recorded");
            assert_eq!(first.inference_ms, 300);
            assert_eq!(first.tools_ms, 100);
            assert_eq!(
                first.stalled_ms, 5_000,
                "the time spent waiting on a person was not kept"
            );
            assert_ne!(
                first.wall_ms, 999_999,
                "the worker's wall figure overwrote the session's own"
            );
        }

        /// `/compact` is a model call made in the middle of a turn, so its wait is that turn's and it
        /// is inference rather than time nobody can account for.
        ///
        /// The aside starts three seconds in the past. Under the real clock an aside that does
        /// nothing reads zero in every figure, and a wait charged to tools or to the person would
        /// then still equal the wall clock.
        #[test]
        fn an_aside_charges_its_wait_to_the_turn_it_interrupted() {
            let mut s = session();

            s.type_char('a');
            s.submit();
            s.complete("reply", Vec::new(), 400);
            let before = s
                .timing_by_turn()
                .get(&1)
                .copied()
                .expect("turn 1 recorded");

            s.begin_aside();
            assert!(s.started.is_some(), "an aside did not start the clock");
            s.started = Some(std::time::Instant::now() - std::time::Duration::from_secs(3));
            s.end_aside(250);

            let turn = s
                .timing_by_turn()
                .get(&1)
                .copied()
                .expect("turn 1 recorded");
            let waited = turn.inference_ms - before.inference_ms;
            assert!(
                waited >= 3_000,
                "an aside's wait was not counted as time spent on the model: {turn:?}"
            );
            assert_eq!(
                turn.wall_ms - before.wall_ms,
                waited,
                "the wait is not in the turn's wall clock as well: {turn:?}"
            );
            assert_eq!(turn.tools_ms, before.tools_ms, "{turn:?}");
            assert_eq!(turn.stalled_ms, before.stalled_ms, "{turn:?}");
        }

        /// An aside asked before the first turn waits on the model exactly as one asked during a
        /// turn does. Charged to no turn, that wait is in none of the figures the session adds up,
        /// so a session that sat for a minute on its first question reports having taken no time.
        ///
        /// The aside starts three seconds in the past, so the figures differ from zero and a wait
        /// charged to the wrong one is seen.
        #[test]
        fn an_aside_before_the_first_turn_records_its_wait_ahead_of_that_turn() {
            let mut s = session();

            s.begin_aside();
            assert!(s.started.is_some(), "an aside did not start the clock");
            s.started = Some(std::time::Instant::now() - std::time::Duration::from_secs(3));
            s.end_aside(250);

            let leading = s
                .timing_by_turn()
                .get(&0)
                .copied()
                .expect("the wait was recorded ahead of the first turn");
            assert!(
                leading.inference_ms >= 3_000,
                "an aside's wait was not counted as time spent on the model: {leading:?}"
            );
            assert_eq!(
                leading.wall_ms, leading.inference_ms,
                "the wait is not in the leading entry's wall clock as well"
            );
            assert_eq!(leading.tools_ms, 0, "{leading:?}");
            assert_eq!(leading.stalled_ms, 0, "{leading:?}");
            assert_eq!(
                s.timing_total().wall_ms,
                leading.wall_ms,
                "the wait is not in what the session adds up"
            );
        }

        /// A manifest run measures its own split, and the longest thing in it is usually a person
        /// reading a whole plan before answering for it. Charged as an aside's wait is, that wait
        /// would be reported as time a model spent thinking.
        #[test]
        fn a_run_charges_its_wait_to_the_person_rather_than_to_the_model() {
            use bravebot_agent::timing::Timing;
            let mut s = session();

            s.type_char('a');
            s.submit();
            s.complete("reply", Vec::new(), 400);

            s.begin_aside();
            s.end_run(
                250,
                Some(Timing {
                    wall_ms: 999_999,
                    inference_ms: 300,
                    tools_ms: 100,
                    stalled_ms: 600_000,
                    file_wait_ms: 0,
                    ..Default::default()
                }),
            );

            let turn = s
                .timing_by_turn()
                .get(&1)
                .copied()
                .expect("turn 1 recorded");
            assert_eq!(turn.inference_ms, 300);
            assert_eq!(turn.tools_ms, 100);
            assert_eq!(
                turn.stalled_ms, 600_000,
                "the ten minutes at the plan prompt were not kept as a wait"
            );
            assert_ne!(
                turn.wall_ms, 999_999,
                "the worker's wall figure overwrote the session's own"
            );
            assert_eq!(s.tokens, 650, "the run's tokens are not in the total");
        }

        /// A run that stopped brings no breakdown back, so the wall clock is charged and the split
        /// is left absent. Time nothing has claimed reads better than time claimed by the wrong
        /// thing, which is what `fail` already does for a turn.
        #[test]
        fn a_run_that_stopped_still_accounts_for_its_wall_clock() {
            let mut s = session();

            s.type_char('a');
            s.submit();
            s.complete("reply", Vec::new(), 400);

            s.begin_aside();
            s.end_run(0, None);

            let turn = s
                .timing_by_turn()
                .get(&1)
                .copied()
                .expect("turn 1 recorded");
            assert_eq!(
                turn.inference_ms, 0,
                "a run with no breakdown was charged as inference anyway"
            );
        }

        /// A turn that failed after ten minutes still spent them, and it is the turn most worth
        /// reading afterwards. A session adding up its own figures must not omit its failures.
        #[test]
        fn a_failed_turn_still_accounts_for_its_wall_clock() {
            let mut s = session();

            s.type_char('a');
            s.submit();
            s.fail("it went wrong", went_wrong());

            assert!(
                s.timing_by_turn().contains_key(&1),
                "a failed turn left no trace of the time it spent"
            );
        }

        /// A record written before timing was kept has a token breakdown and no time breakdown, and
        /// resuming one must restore what there is rather than refusing both.
        #[test]
        fn a_resumed_session_carries_on_from_the_time_it_had_spent() {
            use bravebot_agent::timing::Timing;
            let mut s = session();
            s.restore_timing(std::collections::BTreeMap::from([(
                1,
                Timing {
                    wall_ms: 8_000,
                    inference_ms: 3_000,
                    tools_ms: 1_000,
                    stalled_ms: 4_000,
                    file_wait_ms: 0,
                    ..Default::default()
                },
            )]));

            s.type_char('a');
            s.submit();
            s.complete("reply", Vec::new(), 800);
            s.spent_time(Timing {
                inference_ms: 1_000,
                ..Timing::default()
            });

            let total = s.timing_total();
            assert_eq!(total.inference_ms, 4_000, "the earlier turn was dropped");
            assert_eq!(total.stalled_ms, 4_000);
            assert!(
                total.wall_ms >= 8_000,
                "the resumed turn's wall clock was lost"
            );
        }

        /// Clearing begins a new session, and a new session has spent nothing. A breakdown left
        /// behind would attribute the previous session's cost to this one's turns.
        #[test]
        fn clearing_forgets_what_each_turn_cost() {
            let mut s = session();

            s.type_char('a');
            s.submit();
            s.complete("reply", Vec::new(), 400);

            s.clear();

            assert!(
                s.spend_by_turn().is_empty(),
                "the breakdown outlived the session"
            );
            assert!(
                s.timing_by_turn().is_empty(),
                "the time breakdown outlived the session"
            );
        }

        /// A trail for a turn the conversation does not have must not land on some other turn.
        /// An audit can outlast the record it belongs to, since the two are separate files.
        #[test]
        fn a_trail_for_a_turn_that_is_not_there_lands_nowhere() {
            let transcript = resumed(
                vec![Message::user("only turn"), Message::assistant("only reply")],
                &trails(&[(1, "capability: file_read granted"), (7, "action: refused")]),
            );

            assert!(
                transcript
                    .iter()
                    .all(|entry| entry.trail != vec![line("action: refused")]),
                "a trail from a turn that is not in the transcript was drawn on one that is"
            );
        }
    }

    /// Constructing a session must do no I/O, or every test would read and write the developer's
    /// own history and a second run would see the first run's prompts.
    #[test]
    fn a_plain_session_does_not_persist() {
        let mut s = session();
        for c in "not stored".chars() {
            s.type_char(c);
        }
        s.submit().expect("submitted");

        // In memory for recall, but nothing was written: `persist` is off.
        assert_eq!(s.history.len(), 1);
        assert!(!s.persist, "a plain session was persisting");
    }

    /// The whole of the key: a line goes away and comes back the same. Nothing about it is sent,
    /// so the words have to survive the round trip exactly as they were written.
    #[test]
    fn a_stashed_line_comes_back_as_it_was() {
        let mut s = session();
        for c in "half a thought".chars() {
            s.type_char(c);
        }

        assert!(s.stash(), "nothing was put away");
        assert_eq!(s.input, "", "the line stayed in the box");

        assert!(s.stash(), "nothing came back");
        assert_eq!(s.input, "half a thought");
    }

    /// The caret goes to the end of the line coming back, which is where somebody carries on
    /// typing. It is not where they left it, because the edit it belonged to is over.
    #[test]
    fn the_caret_lands_at_the_end_of_a_line_brought_back() {
        let mut s = session();
        for c in "a thought".chars() {
            s.type_char(c);
        }
        s.move_to_line_start();
        s.stash();
        s.stash();

        assert_eq!(s.caret, s.input.len(), "the caret was not at the end");
    }

    /// One slot, so the second line put away is the one that comes back. A press that quietly
    /// stacked would leave the first line reachable only by pressing again, which is a depth the
    /// key does not advertise and nothing on the screen could report.
    #[test]
    fn stashing_again_replaces_what_was_put_away() {
        let mut s = session();
        for c in "first".chars() {
            s.type_char(c);
        }
        s.stash();
        for c in "second".chars() {
            s.type_char(c);
        }
        s.stash();

        s.stash();
        assert_eq!(s.input, "second");
    }

    /// Bringing a line back empties the slot: it is in the box now, and the only copy of it is the
    /// one in front of the user. Left behind, the next press would put a second copy beside a line
    /// they had started editing.
    #[test]
    fn a_line_brought_back_cannot_be_brought_back_again() {
        let mut s = session();
        s.type_char('x');
        s.stash();
        s.stash();
        assert_eq!(s.stashed(), None, "the slot kept a copy");

        // Cleared rather than sent, so the box is empty and a press means "bring one back". There
        // is nothing to bring, and the line the user has since typed is not re-created.
        s.clear_input();
        assert!(!s.stash(), "a line came back twice");
        assert_eq!(s.input, "");
    }

    /// An empty box with nothing put away has nothing to do either way, and says so, so the press
    /// can be told from one that acted.
    #[test]
    fn stashing_an_empty_line_with_nothing_put_away_does_nothing() {
        let mut s = session();
        assert!(!s.stash());
        assert_eq!(s.input, "");
        assert_eq!(s.stashed(), None);
    }

    /// The words travel and the mode does not. Shell mode is a mode of the box rather than part of
    /// the line, so a prompt put away as a prompt comes back into an armed shell as the command the
    /// person is now writing, which is what they asked for by arming it.
    #[test]
    fn the_mode_is_not_stashed_with_the_line() {
        let mut s = session();
        for c in "cargo test".chars() {
            s.type_char(c);
        }
        s.stash();
        assert!(!s.shell, "putting a line away armed shell mode");

        s.type_char('!');
        assert!(s.shell, "shell mode was not armed");
        s.stash();

        assert_eq!(s.input, "cargo test");
        assert!(s.shell, "the line coming back disarmed the mode");
    }

    /// A command put away is text like any other, and the `!` was never part of it. So the mode
    /// stays behind when the line goes, and the words come back as a prompt unless the person has
    /// armed it again themselves.
    #[test]
    fn a_command_comes_back_as_words_and_not_as_a_command() {
        let mut s = session();
        s.type_char('!');
        for c in "rm -rf build".chars() {
            s.type_char(c);
        }
        assert!(s.shell);

        s.stash();
        s.shell = false;
        s.stash();

        assert_eq!(s.input, "rm -rf build");
        assert!(!s.shell, "the line brought the mode back with it");
    }

    /// Allowed mid-turn, like typing and recall: it writes a line and sends nothing, and sending is
    /// the whole of what a running turn refuses. It is also when a person most wants a half-written
    /// thought out of the way, since it is when a better one has just occurred to them.
    #[test]
    fn a_line_can_be_stashed_while_a_turn_runs() {
        let mut s = session();
        s.type_char('a');
        s.submit();
        assert_eq!(s.status, Status::Working);

        for c in "the next thing".chars() {
            s.type_char(c);
        }
        assert!(s.stash(), "nothing was put away mid-turn");
        assert_eq!(s.input, "");

        assert!(s.stash(), "nothing came back mid-turn");
        assert_eq!(s.input, "the next thing");
    }

    /// A marker is text in the line, and what it stands for stays staged while the words are away.
    /// Cleared instead, a line would come back naming a picture that was no longer there, and the
    /// prompt would go with a marker standing over nothing.
    #[test]
    fn what_a_stashed_line_named_is_still_named_when_it_comes_back() {
        let mut s = session();
        for c in "look at ".chars() {
            s.type_char(c);
        }
        s.attach(picture(b"pixels"));
        let line = s.input.clone();

        s.stash();
        assert!(
            s.pasted_named(&s.input).is_empty(),
            "a line that is not in the box still named a picture"
        );

        s.stash();
        assert_eq!(s.input, line);
        assert_eq!(
            s.pasted_named(&s.input).len(),
            1,
            "the picture did not survive the round trip"
        );
    }

    /// A cleared line that named a picture comes back naming it, since clearing leaves what is
    /// staged where it was. Kept as the words alone, the marker would stand over nothing.
    #[test]
    fn what_a_cleared_line_named_is_named_again_when_the_draft_comes_back() {
        let mut s = session();
        for c in "look at ".chars() {
            s.type_char(c);
        }
        s.attach(picture(b"pixels"));
        let line = s.input.clone();

        s.clear_input();
        assert!(
            s.pasted_named(&s.input).is_empty(),
            "a cleared line still named a picture"
        );

        s.recall_older();
        assert_eq!(s.input, line);
        assert_eq!(
            s.pasted_named(&s.input).len(),
            1,
            "the picture did not survive the clear"
        );
    }

    /// The caret lands at the end of a line that comes back, where somebody carries on typing, the
    /// same as for a line brought back from the stash.
    #[test]
    fn the_caret_lands_at_the_end_of_a_recalled_draft() {
        let mut s = session();
        for c in "half a thought".chars() {
            s.type_char(c);
        }
        s.clear_input();
        s.recall_older();
        s.type_char('!');
        assert_eq!(s.input, "half a thought!");
    }

    /// The mode is not part of the words: a command cleared in the armed shell comes back as the
    /// words of a prompt, as a stashed one does.
    #[test]
    fn a_cleared_command_comes_back_as_words_and_not_as_a_command() {
        let mut s = session();
        s.type_char('!');
        for c in "ls -la".chars() {
            s.type_char(c);
        }
        s.clear_input();
        assert!(!s.shell, "the mode stayed armed after the clear");

        s.recall_older();
        assert_eq!(s.input, "ls -la");
        assert!(!s.shell, "the draft came back as a command");
    }

    /// Sending another line settles what that line named and nothing a put-away line still names:
    /// the picture and the dropped file behind a stashed marker are there when the words come back,
    /// and what nothing names is gone.
    #[test]
    fn sending_another_line_keeps_what_a_stashed_line_names() {
        let mut s = session();
        for c in "look at ".chars() {
            s.type_char(c);
        }
        s.attach(picture(b"pixels"));
        let line = s.input.clone();
        s.stash();
        for c in "hello".chars() {
            s.type_char(c);
        }
        s.take_line("hello");

        s.stash();
        assert_eq!(s.input, line);
        assert_eq!(
            s.pasted_named(&s.input).len(),
            1,
            "sending another line cleared the picture the stashed line named"
        );
    }

    /// The other half: a marker nothing names is still discarded, so keeping is not "never clear".
    #[test]
    fn sending_a_line_still_settles_what_nothing_names() {
        let mut s = session();
        s.attach(picture(b"pixels"));
        let line = s.input.clone();
        let (_, pasted) = s.take_line(&line);
        assert_eq!(pasted.len(), 1);
        assert!(s.pasted.is_empty(), "a sent picture stayed staged");
    }

    /// Off is what a session opens with, so a prompt appears for every slot until somebody says
    /// otherwise. A session constructed here records nothing, so `adopt_vetting` reads no file and
    /// the two arguments are the whole of what decides.
    #[test]
    fn a_session_asks_until_something_says_otherwise() {
        let mut s = Session::new("none");
        assert!(!s.auto_vetting(), "a fresh session did not ask");
        s.adopt_vetting(false, None);
        assert!(
            !s.auto_vetting(),
            "nothing said anything and it stopped asking"
        );
        s.adopt_vetting(false, Some(false));
        assert!(!s.auto_vetting(), "a settings key saying no turned it on");
    }

    /// Either of the two arguments turns it on, which is the rule
    /// `bravebot_core::vetting::auto` states; this pins that the interface passes them through
    /// rather than deciding for itself.
    #[test]
    fn the_flag_and_the_settings_key_each_reach_the_session() {
        let mut s = Session::new("none");
        s.adopt_vetting(true, None);
        assert!(s.auto_vetting(), "the flag did not reach the session");

        let mut s = Session::new("none");
        s.adopt_vetting(false, Some(true));
        assert!(
            s.auto_vetting(),
            "the settings key did not reach the session"
        );
    }

    /// The standing key at a vetting prompt turns it on from the next turn. Written through to
    /// disk only for a session that persists, which this one is not, so nothing here touches the
    /// developer's own answer.
    #[test]
    fn pressing_the_standing_key_turns_vetting_on_for_the_session() {
        let mut s = Session::new("none");
        s.choose_vetting(true);
        assert!(s.auto_vetting());
        s.choose_vetting(false);
        assert!(!s.auto_vetting(), "turning it back off did not take");
    }

    /// A session that opens in bypass is told the same thing a key press into bypass is told, and
    /// the line is about what bypass does with auto-vetting on. Rejects a session-open path that
    /// says only that a check reads content, which leaves a flag-opened session without the line.
    #[test]
    fn a_session_opened_in_bypass_with_auto_vetting_says_what_bypass_refuses() {
        let said = bravebot_agent::report::vetting_in_bypass();
        let mut s = Session::new("none").starting_in_bypass();
        s.choose_vetting(true);
        s.say_vetting_in_force();
        assert!(
            s.transcript.iter().any(|e| e.text == said),
            "a session opened in bypass with auto-vetting on did not say what bypass refuses"
        );

        // Not in bypass, or not with auto-vetting on: the first line may be said, this one is not.
        let mut s = Session::new("none");
        s.choose_vetting(true);
        s.say_vetting_in_force();
        assert!(s.transcript.iter().all(|e| e.text != said));
        let mut s = Session::new("none").starting_in_bypass();
        s.say_vetting_in_force();
        assert!(
            s.transcript.is_empty(),
            "a session with auto-vetting off said something about it"
        );
    }

    /// The step of the mode key that enters bypass says what bypass does with auto-vetting on, once.
    /// Rejects a note on every step (or none), and a note on the step into bypass whatever the
    /// setting.
    #[test]
    fn entering_bypass_with_auto_vetting_on_says_what_bypass_refuses() {
        use bravebot_agent::PermissionMode;
        let said = bravebot_agent::report::vetting_in_bypass();
        let mut s = Session::new("none");
        s.choose_vetting(true);
        let mut told = Vec::new();
        for _ in 0..4 {
            s.cycle_permission_mode();
            told.push(s.transcript.iter().filter(|e| e.text == said).count());
        }
        assert_eq!(s.permission_mode(), PermissionMode::Bypass);
        assert_eq!(
            told,
            [0, 0, 0, 1],
            "the line was not said exactly once, on the step that enters bypass"
        );
    }

    /// With auto-vetting off, bypass refuses nothing on a check's word, so the step says nothing.
    #[test]
    fn entering_bypass_with_auto_vetting_off_says_nothing_extra() {
        use bravebot_agent::PermissionMode;
        let mut s = Session::new("none");
        for _ in 0..4 {
            s.cycle_permission_mode();
        }
        assert_eq!(s.permission_mode(), PermissionMode::Bypass);
        assert!(
            s.transcript.is_empty(),
            "entering bypass without auto-vetting said something"
        );
    }

    /// Leaving bypass, and every step that does not enter it, says nothing about vetting, round the
    /// ladder more than once. Rejects a note drawn on each step or on leaving.
    #[test]
    fn leaving_bypass_and_other_steps_say_nothing_about_vetting() {
        let said = bravebot_agent::report::vetting_in_bypass();
        let mut s = Session::new("none").starting_in_bypass();
        s.choose_vetting(true);
        // Out of bypass, then round to the step before it again.
        for _ in 0..4 {
            s.cycle_permission_mode();
        }
        assert!(
            s.transcript.iter().all(|e| e.text != said),
            "a step that does not enter bypass said what bypass refuses"
        );
    }

    /// A session editing vi's way, with the choice recorded nowhere: `adopt_editing` reads the store
    /// only for a session that persists, so this reads no file and writes none.
    fn vi() -> Session {
        let mut s = Session::new("none");
        s.choose_editing(crate::vim::Editing::Vi);
        s
    }

    /// Every session opens taking typed characters as typed characters. Opening in NORMAL would mean
    /// the first sentence somebody wrote went nowhere, and a box that swallows what is typed into it
    /// is indistinguishable from one that has stopped working.
    #[test]
    fn a_box_that_edits_vis_way_still_opens_taking_letters_as_letters() {
        let mut s = vi();
        for c in "hello".chars() {
            s.type_char(c);
        }
        assert_eq!(s.input, "hello");
        assert_eq!(s.vi_mode(), Some(crate::vim::Mode::Insert));
    }

    /// The box everybody else has is in no mode at all, so nothing can draw one at somebody who never
    /// asked for vi editing, and their Escape goes on discarding the line.
    #[test]
    fn the_ordinary_box_is_in_no_vi_mode_and_cannot_enter_one() {
        let mut s = Session::new("none");
        assert_eq!(s.vi_mode(), None);
        assert!(
            !s.enter_vi_normal(),
            "the ordinary box was put into a vi mode"
        );
        assert_eq!(s.vi_mode(), None);
    }

    /// The whole of what the mode means: a letter is an instruction rather than a letter, and one vi
    /// does not use does nothing at all. Falling through to the line would make NORMAL mode a place
    /// where half the alphabet quietly edits the prompt.
    #[test]
    fn a_letter_typed_in_normal_mode_does_not_reach_the_line() {
        let mut s = vi();
        for c in "hello".chars() {
            s.type_char(c);
        }
        s.enter_vi_normal();

        s.type_char('z');
        s.type_char('q');

        assert_eq!(s.input, "hello", "a letter was typed in NORMAL mode");
    }

    /// The caret in NORMAL mode sits on a character rather than between two, so the position past the
    /// end of the line is not one it can hold. Escape at the end of a line lands on the last character
    /// typed, which is where every vi leaves it and where `x` then has something to delete.
    #[test]
    fn leaving_insert_mode_puts_the_caret_on_a_character() {
        let mut s = vi();
        for c in "hi".chars() {
            s.type_char(c);
        }
        assert_eq!(s.caret, 2);

        s.enter_vi_normal();

        assert_eq!(s.caret, 1, "the caret stayed past the end of the line");

        let mut s = vi();
        for c in "one\ntwo".chars() {
            s.type_char(c);
        }
        s.move_left();
        s.move_left();
        s.move_left();
        s.move_left();
        assert_eq!(s.caret, 3);
        s.enter_vi_normal();
        assert_eq!(s.caret, 2, "the caret stayed on the newline");
    }

    /// `!` is one of vi's keys in NORMAL mode, not the way shell mode is armed. Reading it as the
    /// marker would arm a mode from a press asking for something else, and there is no way back to a
    /// prompt from a shell armed by accident except deleting past it.
    #[test]
    fn the_shell_marker_is_not_armed_from_normal_mode() {
        let mut s = vi();
        s.enter_vi_normal();

        s.type_char('!');

        assert!(!s.shell, "NORMAL mode armed shell mode");
        assert_eq!(s.input, "", "the marker was typed into the line");
    }

    /// The list of keys is up on a press of `?`, and in NORMAL mode `?` is one of vi's own. A list
    /// that came up here would answer a press that was asking to search backwards.
    #[test]
    fn the_key_list_is_not_opened_from_normal_mode() {
        let mut s = vi();
        s.enter_vi_normal();

        s.type_char('?');

        assert!(!s.shortcuts, "NORMAL mode put the list of keys up");
    }

    /// The six keys that open INSERT mode, each landing the caret where vi lands it. `i` before the
    /// character the caret is on, and `a` after it, is the whole difference between the two.
    #[test]
    fn the_keys_that_open_insert_mode_land_the_caret_where_vi_does() {
        let opened = |key: char, at: usize| {
            let mut s = vi();
            for c in "one two".chars() {
                s.type_char(c);
            }
            s.enter_vi_normal();
            s.caret = 4;
            s.type_char(key);
            assert_eq!(
                s.vi_mode(),
                Some(crate::vim::Mode::Insert),
                "{key} did not open INSERT mode"
            );
            assert_eq!(s.caret, at, "{key} left the caret in the wrong place");
        };

        opened('i', 4);
        opened('a', 5);
        opened('I', 0);
        opened('A', 7);
    }

    /// `o` opens a line below and `O` one above, with the caret on the new empty line either way.
    /// Landing it on the line that was already there would leave somebody typing into the sentence
    /// they had just asked to write beneath.
    #[test]
    fn opening_a_line_leaves_the_caret_on_the_new_one() {
        let mut s = vi();
        for c in "first".chars() {
            s.type_char(c);
        }
        s.enter_vi_normal();
        s.type_char('o');
        for c in "second".chars() {
            s.type_char(c);
        }
        assert_eq!(s.input, "first\nsecond");

        let mut s = vi();
        for c in "second".chars() {
            s.type_char(c);
        }
        s.enter_vi_normal();
        s.type_char('O');
        for c in "first".chars() {
            s.type_char(c);
        }
        assert_eq!(s.input, "first\nsecond");
    }

    /// The choice is about the person and the mode is about the moment. Somebody who has just turned
    /// vi editing on is not expecting the next letter to be an instruction, and NORMAL is not a state
    /// the ordinary box has at all.
    #[test]
    fn choosing_a_style_of_editing_leaves_the_box_taking_letters() {
        let mut s = vi();
        s.enter_vi_normal();
        assert_eq!(s.vi_mode(), Some(crate::vim::Mode::Normal));

        s.choose_editing(crate::vim::Editing::Vi);

        assert_eq!(s.vi_mode(), Some(crate::vim::Mode::Insert));
    }

    /// A settings file answers for somebody who has never chosen, and a word naming no style leaves
    /// the box everybody has: a session that gave somebody vi editing on a typo would be one where
    /// the letters stopped working for a reason they cannot see.
    #[test]
    fn a_configured_style_is_adopted_and_an_unknown_word_is_not() {
        let mut s = Session::new("none");
        s.adopt_editing(Some("vim"));
        assert_eq!(s.editing(), crate::vim::Editing::Vi);

        let mut s = Session::new("none");
        s.adopt_editing(Some("modal"));
        assert_eq!(s.editing(), crate::vim::Editing::Ordinary);

        let mut s = Session::new("none");
        s.adopt_editing(None);
        assert_eq!(s.editing(), crate::vim::Editing::Ordinary);
    }

    /// A session in NORMAL mode over `line`, with the caret where `at` says.
    fn normal(line: &str, at: usize) -> Session {
        let mut s = vi();
        for c in line.chars() {
            s.type_char(c);
        }
        s.enter_vi_normal();
        s.caret = at;
        s
    }

    /// Where a run of presses in NORMAL mode leaves the caret.
    fn after(line: &str, at: usize, keys: &str) -> usize {
        let mut s = normal(line, at);
        for c in keys.chars() {
            s.type_char(c);
        }
        s.caret
    }

    /// The keys under the fingers, and Space among them because that is what vi does with it. `j` and
    /// `k` are not here: they spell Up and Down, which reach the prompt history past the ends of the
    /// input, so the key handler answers them and pins them.
    #[test]
    fn the_character_motions_move_one_character() {
        assert_eq!(after("hello", 2, "h"), 1);
        assert_eq!(after("hello", 2, "l"), 3);
        assert_eq!(after("hello", 2, " "), 3);
        assert_eq!(after("one\ntwo", 4, "h"), 4);
    }

    /// `w` lands on the first character of the next word and `b` on the first of this one or the
    /// previous, which is not what the word keys under Ctrl do: those land after the word they
    /// crossed. Both are wanted, and vi's is what an instruction spelled `w` has to mean.
    #[test]
    fn the_word_motions_land_where_vi_lands() {
        assert_eq!(after("one two three", 0, "w"), 4);
        assert_eq!(after("one two three", 0, "ww"), 8);
        assert_eq!(after("one two three", 4, "b"), 0);
        // `e` reaches the end of this word, and from an end the end of the next.
        assert_eq!(after("one two three", 0, "e"), 2);
        assert_eq!(after("one two three", 2, "e"), 6);
        // The last word of an input ending in a newline has nothing after it, so `e` stays on its
        // final character rather than on the newline, which is the column after the line.
        assert_eq!(after("one\ntwo\n", 6, "e"), 6);
        assert_eq!(after("x\n", 0, "e"), 0);
    }

    /// `w`, `e` and `b` end a word where punctuation begins or ends, as `iw` does, so in
    /// `src/main.rs` each name is a word and so are the slash and the dot. Split on blanks alone,
    /// `w` there would cross the whole path to the `x`, and `dw` would take the path.
    #[test]
    fn the_word_motions_stop_where_punctuation_begins_and_ends() {
        let path = "src/main.rs x";
        assert_eq!(after(path, 0, "w"), 3);
        assert_eq!(after(path, 0, "ww"), 4);
        assert_eq!(after(path, 0, "3w"), 8);
        assert_eq!(after(path, 0, "e"), 2);
        assert_eq!(after(path, 3, "e"), 7);
        assert_eq!(after(path, 12, "b"), 9);
        assert_eq!(after(path, 9, "b"), 8);
        // A run of punctuation is one word, as a run of letters is.
        assert_eq!(after("a --flag", 2, "w"), 4);
        assert_eq!(edited(path, 0, "dw"), "/main.rs x");
        assert_eq!(edited(path, 0, "de"), "/main.rs x");
        assert_eq!(edited(path, 12, "db"), "src/main.x");
        assert_eq!(edited(path, 0, "cwX"), "X/main.rs x");
    }

    /// `W`, `E` and `B` count in runs of anything that is not a blank, so a path is one word to
    /// them. That is the reason to have both kinds: `w` for the names inside a path and `W` for
    /// crossing it in one press.
    #[test]
    fn the_capital_word_motions_cross_a_path_whole() {
        let path = "src/main.rs x";
        assert_eq!(after(path, 0, "W"), 12);
        assert_eq!(after(path, 0, "E"), 10);
        assert_eq!(after(path, 12, "B"), 0);
        assert_eq!(after(path, 5, "B"), 0);
        assert_eq!(edited(path, 0, "dW"), "x");
        assert_eq!(edited(path, 0, "dE"), " x");
        assert_eq!(edited(path, 12, "dB"), "x");
        assert_eq!(edited("a.b c.d e.f", 0, "d2W"), "e.f");
        // `cW` on a character that is not a blank is `cE`, as `cw` is `ce`.
        assert_eq!(edited(path, 0, "cWX"), "X x");
    }

    /// `ge` and `gE` go back to the end of the word before, which is `e` the other way round. In the
    /// first word there is no end before it, and the caret goes to the start of the input, as vim's
    /// does. Under an operator both ends are taken, the character landed on and the one the caret
    /// was on, so `dge` on the first letter of a word joins what is left of it to the word before.
    #[test]
    fn ge_goes_back_to_the_end_of_the_word_before() {
        assert_eq!(after("one two three", 8, "ge"), 6);
        assert_eq!(after("one two three", 6, "ge"), 2);
        assert_eq!(after("one two three", 12, "2ge"), 2);
        assert_eq!(after("one\ntwo", 4, "ge"), 2);
        assert_eq!(after("one.two three", 4, "ge"), 3);
        assert_eq!(after("one.two three", 8, "gE"), 6);
        assert_eq!(after("one.two three", 4, "gE"), 0);
        assert_eq!(edited("one two", 4, "dge"), "onwo");
        assert_eq!(edited("one two three", 8, "d2ge"), "onhree");
        assert_eq!(edited("src/main.rs x", 12, "dgE"), "src/main.r");
        // From an empty row the caret is on no character, so there is none of its own to take.
        assert_eq!(edited("one\n\ntwo", 4, "dge"), "on\ntwo");
    }

    /// A marker is a word of its own to `w`, `e`, `b` and `ge`, whatever is beside it, and to the
    /// capitals it is part of the word it touches, as any character that is not a blank is.
    ///
    /// Each step is read a caret step at a time rather than a byte at a time: the byte after a
    /// marker's first one is inside the marker, and read as a character it would carry `e` over the
    /// blank after the marker to the end of the next word.
    #[test]
    fn a_marker_is_a_word_of_its_own_to_the_word_motions() {
        let landed = |at: fn(usize, usize) -> usize, keys: &str| {
            let mut s = vi();
            for c in "see.".chars() {
                s.type_char(c);
            }
            s.attach(picture(b"pixels"));
            for c in " and say".chars() {
                s.type_char(c);
            }
            let opens = s.input.find('[').expect("the marker is in the line");
            let closes = s.input.find(']').expect("the marker is in the line") + 1;
            s.enter_vi_normal();
            s.caret = at(opens, closes);
            for c in keys.chars() {
                s.type_char(c);
            }
            (s.caret, opens, closes)
        };
        let start: fn(usize, usize) -> usize = |_, _| 0;
        let dot: fn(usize, usize) -> usize = |_, _| 3;
        let marker: fn(usize, usize) -> usize = |opens, _| opens;
        let and: fn(usize, usize) -> usize = |_, closes| closes + 1;

        // Onto the marker from either side, and never past it to the word beyond.
        for (at, keys) in [(dot, "w"), (dot, "e"), (and, "b"), (and, "ge"), (and, "gE")] {
            let (caret, opens, _) = landed(at, keys);
            assert_eq!(caret, opens, "{keys} left the caret at {caret}");
        }
        // Off it, and onto the dot or the word beside it rather than into it.
        assert_eq!(landed(marker, "b").0, 3, "b from the marker");
        assert_eq!(landed(marker, "ge").0, 3, "ge from the marker");
        let (caret, _, closes) = landed(marker, "w");
        assert_eq!(caret, closes + 1, "w from the marker");
        let (caret, _, closes) = landed(marker, "e");
        assert_eq!(caret, closes + 3, "e from the marker");
        // The capitals read `see.` and the marker as one word.
        let (caret, opens, _) = landed(start, "E");
        assert_eq!(caret, opens, "E from the start");
        let (caret, _, closes) = landed(start, "W");
        assert_eq!(caret, closes + 1, "W from the start");
        assert_eq!(landed(and, "B").0, 0, "B from `and`");

        // Two side by side are two words, since each is one picture.
        let mut s = vi();
        s.attach(picture(b"one"));
        s.attach(picture(b"two"));
        for c in " x".chars() {
            s.type_char(c);
        }
        let second = s
            .input
            .rfind('[')
            .expect("the second marker is in the line");
        s.enter_vi_normal();
        s.caret = 0;
        s.type_char('w');
        assert_eq!(s.caret, second, "w from the first of two markers");
    }

    /// `cw` on the last character of a word changes that character alone, as vim's does, where `ce`
    /// would run on to the end of the next word. With the punctuation split that is every slash and
    /// dot in a path, and every marker.
    #[test]
    fn cw_on_the_last_character_of_a_word_changes_that_character_alone() {
        let path = "src/main.rs x";
        assert_eq!(edited(path, 3, "cwX"), "srcXmain.rs x");
        assert_eq!(edited(path, 2, "cwX"), "srX/main.rs x");
        assert_eq!(edited(path, 2, "c2wX"), "srXmain.rs x");
        assert_eq!(edited(path, 10, "cWX"), "src/main.rX x");
        assert_eq!(edited("a b", 0, "cwX"), "X b");
        assert_eq!(edited("one two", 2, "c2wX"), "onX");

        let mut s = vi();
        for c in "see.".chars() {
            s.type_char(c);
        }
        s.attach(picture(b"pixels"));
        for c in " and say".chars() {
            s.type_char(c);
        }
        s.enter_vi_normal();
        s.caret = s.input.find('[').expect("the marker is in the line");
        s.type_char('c');
        s.type_char('w');
        assert_eq!(s.input, "see. and say", "cw on a marker");
    }

    /// Under an operator the last word `w` counts ends at the end of its line, as vim's does: `dw`
    /// on the last word of a row takes the whole word and leaves the newline, and on the last word
    /// of the input takes the word to its last character. From an empty row it takes that row.
    #[test]
    fn dw_on_the_last_word_of_a_row_takes_it_and_leaves_the_newline() {
        assert_eq!(edited("one two", 4, "dw"), "one ");
        assert_eq!(edited("call f()", 6, "dw"), "call f");
        assert_eq!(edited("x", 0, "dw"), "");
        assert_eq!(edited("a src/main.rs", 2, "dW"), "a ");
        assert_eq!(edited("one two\nthree", 4, "dw"), "one \nthree");
        assert_eq!(edited("one two\nthree four", 0, "d2w"), "\nthree four");
        assert_eq!(edited("one two\nthree four", 0, "d3w"), "four");
        assert_eq!(edited("one\n\n  two", 4, "dw"), "one\n  two");
    }

    /// An empty row is a stop for `w`, `b` and `ge` and their capitals, as it is in vim, so none of
    /// them crosses a paragraph break in one press and `db` at the start of a paragraph leaves the
    /// one above it alone. `e` is vim's exception and crosses it.
    #[test]
    fn the_word_motions_stop_on_an_empty_row() {
        assert_eq!(after("one\n\ntwo", 0, "w"), 4);
        assert_eq!(after("one\n\ntwo", 4, "w"), 5);
        assert_eq!(after("one\n\n\ntwo", 4, "w"), 5);
        assert_eq!(after("one\n", 0, "w"), 4);
        assert_eq!(after("one\n\ntwo", 5, "b"), 4);
        assert_eq!(after("one\n\ntwo", 5, "ge"), 4);
        assert_eq!(after("a.b\n\nc", 0, "W"), 4);
        assert_eq!(after("a.b\n\nc", 5, "B"), 4);
        assert_eq!(after("a.b\n\nc", 5, "gE"), 4);
        assert_eq!(after("one\n\ntwo", 2, "e"), 7);
        assert_eq!(edited("one\n\ntwo", 5, "db"), "one\ntwo");
        assert_eq!(edited("one\n\ntwo", 5, "dge"), "one\nwo");
        assert_eq!(edited("a\n\n\nb", 3, "dge"), "a\n\nb");
    }

    /// `iw`, `iW` and `aw` read a marker as the motions do: a word by itself to `iw` and `aw`, and
    /// part of the run it touches to `iW`, never characters of its own. Read as its characters, the
    /// space inside `[Image #1]` would end an `iW` half way through the picture.
    #[test]
    fn a_marker_is_a_word_of_its_own_to_the_word_objects() {
        let edited_around = |before: &str, after: &str, at: fn(&str) -> usize, keys: &str| {
            let mut s = vi();
            for c in before.chars() {
                s.type_char(c);
            }
            s.attach(picture(b"pixels"));
            for c in after.chars() {
                s.type_char(c);
            }
            s.enter_vi_normal();
            let typed = s.input.clone();
            s.caret = at(&s.input);
            for c in keys.chars() {
                s.type_char(c);
            }
            (typed, s.input)
        };
        let marker: fn(&str) -> usize = |input| input.find('[').expect("the marker is in the line");
        let start: fn(&str) -> usize = |_| 0;
        let dot: fn(&str) -> usize = |_| 3;

        assert_eq!(
            edited_around("see.", " and say", marker, "diw").1,
            "see. and say"
        );
        assert_eq!(
            edited_around("see.", " and say", marker, "daw").1,
            "see.and say"
        );
        // The dot alone, and not the marker beside it.
        let (typed, left) = edited_around("see.", " and say", dot, "diw");
        assert_eq!(left, typed.replacen('.', "", 1));
        assert_eq!(edited_around("a", "b c", start, "diW").1, " c");
    }

    /// The ends of the line, and the first character that is not a blank. `$` lands on the last
    /// character rather than past it, since the column after the line holds nothing for an
    /// instruction to act on.
    #[test]
    fn the_line_motions_reach_the_ends_and_the_first_word() {
        assert_eq!(after("  indented", 5, "0"), 0);
        assert_eq!(after("  indented", 5, "^"), 2);
        assert_eq!(after("hello", 0, "$"), 4);
        assert_eq!(after("one\n  \ntwo", 4, "^"), 5);
    }

    /// No motion comes to rest in the column after a line, whichever line of a multi-line input the
    /// caret is on and wherever on it the motion starts.
    ///
    /// The tests above pin each key's answer one position at a time, which is what a reader checks a
    /// key against. This pins the invariant instead, over every key and every position at once,
    /// because the clamp it rests on is a separate line of code in every motion that needs it: a
    /// motion added without one reads as correct beside its neighbours and is caught only by asking
    /// all of them the same question. A caret resting there is drawn as a block over a column holding
    /// nothing, and the `x` that follows takes the newline and joins two rows.
    ///
    /// An empty line is the exception the clause allows, since it holds no character to rest on.
    #[test]
    fn no_motion_comes_to_rest_past_the_end_of_its_line() {
        // Line shapes a clamp can be wrong about: a plain newline, a line of only blanks, an empty
        // line, a trailing newline that makes the last character of the input one, and an input that
        // is nothing but newlines.
        let inputs = [
            "one\ntwo",
            "one\n  \ntwo",
            "\nfoo\n",
            "a\n\nb",
            "  \n  ",
            "one two\nthree four",
            "x\n",
            "one\ntwo\n",
            "\n\n",
            "a.b\n-c",
            "x/\n",
            "(a)\n  [b\n{c}",
        ];
        // Every motion of INPUT-26, and the pairs that reach a second line before the motion under
        // test runs.
        let runs = [
            "h", "l", " ", "w", "e", "b", "W", "E", "B", "ge", "gE", "0", "$", "^", "gg", "G",
            "fo", "Fo", "to", "To", "fo;", "fo,", "hh", "ll", "ww", "ee", "bb", "WW", "EE", "BB",
            "gege", "gEgE", "$h", "0l", "^h", "Ge", "Gw", "GE", "GW", "ggw", "gge", "ggE", "Gge",
            "GgE", "%", "%%", "$%", "_", "2_", "9_", "|", "3|", "99|", "G|", "G99|", "2G", "9G",
            "2gg",
        ];
        for input in inputs {
            for at in 0..=input.len() {
                let (start, end) = normal(input, at).caret_line();
                // Only from a position the caret can hold, since a motion is not answerable for
                // where it leaves one it could never have started from.
                if at != start && at >= end {
                    continue;
                }
                for run in runs {
                    let mut s = normal(input, at);
                    for c in run.chars() {
                        s.type_char(c);
                    }
                    let (start, end) = s.caret_line();
                    assert!(
                        s.caret == start || s.caret < end,
                        "{run} from {at} of {input:?} left the caret at {}, \
                         the column after the line {start}..{end}",
                        s.caret
                    );
                }
            }
        }
    }

    /// `gg` and `G` reach the whole input rather than the line, which is what makes them worth having
    /// in a box that holds a paragraph. Each lands on the first character of its row that is not a
    /// blank, as vi does, and so does a counted one: a row's indent is not where anything a person
    /// would reach for begins, and the next `w` from there would stop on the first word rather than
    /// taking the indent as a word of its own.
    #[test]
    fn the_input_motions_reach_the_first_and_last_line() {
        assert_eq!(after("one\ntwo\nthree", 9, "gg"), 0);
        assert_eq!(after("one\ntwo\nthree", 1, "G"), 8);
        assert_eq!(after("  one\ntwo\n  three", 12, "gg"), 2);
        assert_eq!(after("one\ntwo\n  three", 1, "G"), 10);
        assert_eq!(after("one\n  two\nthree", 0, "2G"), 6);
        assert_eq!(after("one\n  two\nthree", 0, "2gg"), 6);
    }

    /// `%` goes to the bracket that pairs with the first one at or after the caret on its row, which
    /// is how somebody checks what a closing bracket closes without counting. From in front of the
    /// bracket, where the caret usually is, it goes to the partner rather than to the bracket
    /// itself, as vi does.
    ///
    /// Only brackets of the kind found are counted, and the row is as far as it looks: a row with
    /// no partner for it leaves the caret where it was, as a jump to a character that is not there
    /// does.
    #[test]
    fn the_bracket_key_goes_to_the_partner_of_the_next_bracket_on_the_row() {
        assert_eq!(after("call(a, b) ok", 4, "%"), 9);
        assert_eq!(after("call(a, b) ok", 9, "%"), 4);
        assert_eq!(after("call(a, b) ok", 0, "%"), 9);
        // Nested, where the partner is the one at the same depth.
        assert_eq!(after("f(g(x))", 1, "%"), 6);
        assert_eq!(after("f(g(x))", 3, "%"), 5);
        assert_eq!(after("f(g(x))", 6, "%"), 1);
        // Inside a pair, where the first bracket along is the closing one.
        assert_eq!(after("(a b) c", 2, "%"), 0);
        assert_eq!(after("(a]b)", 0, "%"), 4);
        assert_eq!(after("{a[b}", 0, "%"), 4);
        // Nothing to go to.
        assert_eq!(after("no brackets", 3, "%"), 3);
        assert_eq!(after("(a b", 0, "%"), 0);
        assert_eq!(after("(a) b", 4, "%"), 4);
        assert_eq!(after("(a\nb)", 0, "%"), 0);
        assert_eq!(after("(a\nb)", 4, "%"), 4);
    }

    /// A count in front of `%` is spent and the caret stays where it was. In vi the count makes it
    /// a different key, the row that many hundredths of the way through the file, and read as more
    /// of the same it would bounce between the two brackets and land on whichever one the number
    /// happened to be odd or even for.
    #[test]
    fn a_counted_bracket_key_moves_nothing() {
        for keys in ["1%", "2%", "50%"] {
            assert_eq!(after("call(a, b) ok", 4, keys), 4, "{keys}");
        }
        assert_eq!(
            after("call(a, b) ok", 4, "3%%"),
            9,
            "the count outlived the key it was typed in front of"
        );
        assert_eq!(edited("call(a, b) ok", 4, "d2%"), "call(a, b) ok");
    }

    /// A marker is spelled with brackets, and `%` must not take either of them for one: the two
    /// would pair with each other, and the caret would come to rest on the marker's closing
    /// bracket, inside a picture, where the next character typed splits it and takes the picture
    /// off the prompt.
    #[test]
    fn the_bracket_key_never_pairs_a_bracket_a_marker_is_spelled_with() {
        for at in [0, 4] {
            let mut s = vi();
            for c in "see ".chars() {
                s.type_char(c);
            }
            s.attach(picture(b"pixels"));
            for c in " (x)".chars() {
                s.type_char(c);
            }
            s.enter_vi_normal();
            s.caret = at;
            s.type_char('%');
            assert_eq!(
                s.caret,
                s.input.rfind(')').expect("the bracket is in the line"),
                "from {at} of {:?}",
                s.input
            );
        }
    }

    /// `_` is the first character that is not a blank, on the row its count names counting the
    /// caret's own as the first, so `_` alone is `^`. Its count is rows, which is what makes `d3_`
    /// the three rows `3dd` is; read as more of the same, `3_` would be `_` three times over and
    /// stay on its row.
    #[test]
    fn the_underscore_key_is_the_first_word_of_the_row_its_count_names() {
        let rows = "  one\n  two\n  three";
        assert_eq!(after(rows, 4, "_"), 2);
        assert_eq!(after(rows, 16, "_"), 14);
        assert_eq!(after(rows, 0, "2_"), 8);
        assert_eq!(after(rows, 0, "3_"), 14);
        assert_eq!(after(rows, 0, "9_"), 14, "it went past the last row");
    }

    /// An operator over `_` takes rows, as it does in vi, where `dd` is spelled `d_`: the key is
    /// the doubled letter for every operator at once, and a stretch from the caret to the first
    /// word would take half a row where the key names all of it.
    #[test]
    fn an_operator_over_the_underscore_key_takes_the_rows_the_doubled_letter_does() {
        let rows = "one\n  two\nthree\nfour";
        for (keys, doubled) in [
            ("d_", "dd"),
            ("d3_", "3dd"),
            ("2d_", "2dd"),
            ("c_", "cc"),
            (">_", ">>"),
            ("gU2_", "2gUU"),
            ("y_P", "yyP"),
        ] {
            for at in [0, 6] {
                assert_eq!(
                    edited(rows, at, keys),
                    edited(rows, at, doubled),
                    "{keys} from {at}"
                );
            }
        }
    }

    /// `|` is the column its count names, counting the first as one, so `|` alone is `0`. A column
    /// is a character, and one inside a marker is the marker, which has no position inside it for
    /// the caret to rest at. Past the end of the row is its last character.
    #[test]
    fn the_bar_key_is_the_column_its_count_names() {
        assert_eq!(after("abcdef", 4, "|"), 0);
        assert_eq!(after("abcdef", 0, "3|"), 2);
        assert_eq!(after("abcdef", 0, "99|"), 5);
        assert_eq!(after("ab\ncdef", 3, "3|"), 5);

        let mut s = vi();
        for c in "look at ".chars() {
            s.type_char(c);
        }
        s.attach(picture(b"pixels"));
        for c in " and say".chars() {
            s.type_char(c);
        }
        s.enter_vi_normal();
        let opens = s.input.find('[').expect("the marker is in the line");
        let closes = s.input.find(']').expect("the marker is in the line") + 1;
        for (column, lands) in [(opens + 1, opens), (opens + 4, opens), (closes + 1, closes)] {
            s.caret = 0;
            for c in format!("{column}|").chars() {
                s.type_char(c);
            }
            assert_eq!(s.caret, lands, "column {column}");
        }
    }

    /// An operator over `%` takes both brackets and what lies between them, from either end and
    /// from in front of the pair, since the motion takes the bracket it lands on. Left out, `d%`
    /// would leave a closing bracket standing for nothing.
    #[test]
    fn an_operator_over_the_bracket_key_takes_both_brackets() {
        assert_eq!(edited("call(a, b) ok", 4, "d%"), "call ok");
        assert_eq!(edited("call(a, b) ok", 9, "d%"), "call ok");
        assert_eq!(edited("call(a, b) ok", 0, "d%"), " ok");
        assert_eq!(edited("f(x) y", 1, "c%z"), "fz y");
        assert_eq!(edited("(a b", 0, "d%"), "(a b", "there was no partner");
    }

    /// An operator over `|` stops short of the column it reaches, as it does in vi, so `d|` is `d0`
    /// and the character the count names is the one left standing.
    #[test]
    fn an_operator_over_the_bar_key_leaves_the_column_it_reaches() {
        assert_eq!(edited("abcdef", 4, "d|"), "ef");
        assert_eq!(edited("abcdef", 1, "d4|"), "adef");
    }

    /// `g` alone means nothing, and a pair that means nothing must not hold the wait open: one stray
    /// press would otherwise swallow every letter after it until something happened to match.
    #[test]
    fn a_pair_that_means_nothing_ends_the_wait_rather_than_holding_it() {
        let mut s = normal("one\ntwo", 5);
        s.type_char('g');
        s.type_char('x');
        assert_eq!(s.caret, 5, "the abandoned pair moved the caret");

        // The next press is read on its own rather than as a third key of the pair.
        s.type_char('0');
        assert_eq!(s.caret, 4);
    }

    /// A key beginning an instruction this box does not have changes nothing, and nor does the key vi
    /// would give it: `ma` must not open INSERT mode on the `a`, nor `mw` move on the `w`. Every
    /// prefix, after an operator and after none, against every key that can be typed after it, and in
    /// VISUAL mode the prefixes that mean there what they mean here.
    #[test]
    fn a_prefix_this_box_has_no_instruction_for_changes_nothing_whatever_follows_it() {
        let in_both_modes = [
            "\"", "q", "@", "m", "'", "`", "z", "Z", "[", "]", "g'", "g`",
        ];
        // In VISUAL mode the operators under `g` act on the selection and take no key.
        let in_normal_mode = ["g?", "gq", "gw", "g@", "g?i", "g?f", "g?'"];
        let after_an_operator = ["d'", "c`", "y[", "d]", "dz", "gu'"];
        for prefix in in_both_modes
            .iter()
            .chain(&in_normal_mode)
            .chain(&after_an_operator)
        {
            for follower in ' '..='~' {
                let mut s = normal("one two", 0);
                for c in prefix.chars().chain([follower]) {
                    s.type_char(c);
                }
                assert_eq!(s.input, "one two", "{prefix}{follower} edited the line");
                assert_eq!(s.caret, 0, "{prefix}{follower} moved the caret");
                assert_eq!(
                    s.vi_mode(),
                    Some(crate::vim::Mode::Normal),
                    "{prefix}{follower} left NORMAL mode"
                );
            }
        }
        for prefix in in_both_modes {
            for follower in ' '..='~' {
                let mut s = normal("one two", 0);
                for c in ['v'].into_iter().chain(prefix.chars()).chain([follower]) {
                    s.type_char(c);
                }
                assert_eq!(s.input, "one two", "v{prefix}{follower} edited the line");
                assert_eq!(s.caret, 0, "v{prefix}{follower} moved the caret");
                assert_eq!(
                    s.vi_mode(),
                    Some(crate::vim::Mode::Visual { lines: false }),
                    "v{prefix}{follower} left VISUAL mode"
                );
            }
        }
    }

    /// With a selection on the screen, an operator under `g` takes no key of its own, so the motion
    /// after it moves the end of the selection as it would have without it. `gr` is `r` there, as it
    /// is in vi.
    #[test]
    fn visual_mode_leaves_the_key_after_an_operator_under_g_to_act_on_its_own() {
        let pressed = |keys: &str| {
            let mut s = normal("one two", 0);
            for c in keys.chars() {
                s.type_char(c);
            }
            (s.input.clone(), s.caret, s.vi_selection(), s.vi_mode())
        };
        assert_eq!(pressed("vl").1, 1);
        for prefix in ["g?", "gq", "gw", "g@"] {
            assert_eq!(pressed(&format!("v{prefix}l")), pressed("vl"), "v{prefix}l");
        }
        assert_eq!(pressed("vlgrx").0, "xxe two");
        assert_eq!(pressed("vlgrx"), pressed("vlrx"));
    }

    /// Exactly the key vi would give the prefix and no more, so the press after it is read on its
    /// own: the `x` after `ma` deletes the character under the caret. A wait held open past that key
    /// would swallow letters typed later, and one that ended short of it would run the `a`. After an
    /// operator vi gives most prefixes no key, so the `x` after `dm` is read on its own too.
    #[test]
    fn a_prefix_this_box_has_no_instruction_for_takes_the_key_vi_would_give_it_and_no_more() {
        for keys in [
            "ma", "\"a", "zz", "]]", "g'a", "g`a", "g?w", "g??", "g?iw", "g?fa", "g?gg", "g?'a",
            "gu'a", "d'a", "dzz", "dm", "c\"", "yq", "d@", "dr", "dZ", "dR",
            // A count in front of the stretch, as `d2iw` has.
            "g?2iw", "g?2w", "gq12iw", "gw3fa", "g@2gg", "g?2'a", "2g?3iw",
        ] {
            assert_eq!(
                edited("one two", 0, &format!("{keys}x")),
                "ne two",
                "{keys} took the wrong number of keys"
            );
        }
    }

    /// Choosing a style comes back to INSERT mode, and an instruction still waiting for its next key
    /// goes with the mode it was typed in rather than being drawn beside a box typing letters.
    #[test]
    fn choosing_a_style_abandons_an_instruction_still_waiting_for_a_key() {
        let mut s = normal("one two", 0);
        s.type_char('d');
        assert_eq!(s.half_typed(), Some("d"));

        s.choose_editing(crate::vim::Editing::Vi);

        assert_eq!(s.half_typed(), None);
    }

    /// `f` and `t` search forwards, `F` and `T` back, and the short pair stop one character before
    /// the target. A character that is not on the line leaves the caret alone.
    #[test]
    fn the_jumps_to_a_character_land_on_it_or_just_short_of_it() {
        assert_eq!(after("one two three", 0, "ft"), 4);
        assert_eq!(after("one two three", 0, "tt"), 3);
        assert_eq!(after("one two three", 12, "Ft"), 8);
        assert_eq!(after("one two three", 12, "Tt"), 9);
        assert_eq!(after("one two three", 0, "fz"), 0);
    }

    /// A backward jump looks at the first character of the line, the last position it can reach, and
    /// a target there is the previous occurrence like any other. That holds on the first row and on
    /// a later one, and for the keys that repeat a jump the other way as much as for `F` and `T`.
    #[test]
    fn a_backward_jump_reaches_a_target_that_begins_the_line() {
        assert_eq!(after("xab", 2, "Fx"), 0);
        assert_eq!(after("xab", 2, "Tx"), 1);
        assert_eq!(after("ab\nxcd", 5, "Fx"), 3);
        assert_eq!(after("ab\nxcd", 5, "Tx"), 4);
        // Turned round by `,`, which is the same jump the other way, and repeated by `;`.
        assert_eq!(after("-ab-", 0, "f-,"), 0);
        assert_eq!(after("-ab-", 0, "t-,"), 1);
        assert_eq!(after("-a-b-", 4, "F-;"), 0);
        // The second of two, so the walk has to look at the first character after finding another.
        assert_eq!(after("-a-b", 3, "2F-"), 0);
    }

    /// Looking at the first character of the line does not mean looking at what is not part of the
    /// walk: the character under the caret is not an occurrence, and the row before is another line.
    /// A caret already at the start of its line has nothing behind it, so `T` there stays put rather
    /// than stopping one short of the character it is standing on.
    #[test]
    fn a_backward_jump_only_looks_behind_the_caret_and_along_its_own_line() {
        assert_eq!(after("xab", 0, "Fx"), 0);
        assert_eq!(after("xab", 0, "Tx"), 0);
        assert_eq!(after("ab\nxcd", 3, "Fx"), 3);
        assert_eq!(after("ab\nxcd", 3, "Tx"), 3);
        assert_eq!(after("x\nab", 3, "Fx"), 3);
        assert_eq!(after("x\nab", 3, "Tx"), 3);
    }

    /// The stretch an operator takes is measured by the same walk, so `dFx` and `dTx` reach a target at
    /// the start of the line as they do one in the middle of it.
    #[test]
    fn an_operator_takes_the_stretch_back_to_a_target_that_begins_the_line() {
        assert_eq!(edited("xab", 2, "dFx"), "b");
        assert_eq!(edited("xab", 2, "dTx"), "xb");
    }

    /// A marker is one character to the caret, and one that begins the line is a place `F` can land.
    /// A character the marker is spelled with is still not a place to land, so `F1` finds nothing.
    #[test]
    fn a_backward_jump_can_land_on_a_marker_that_begins_the_line() {
        let staged = |keys: &str| {
            let mut s = vi();
            s.attach(picture(b"pixels"));
            for c in " ab".chars() {
                s.type_char(c);
            }
            let end = s.input.len() - 1;
            s.enter_vi_normal();
            s.caret = end;
            for c in keys.chars() {
                s.type_char(c);
            }
            (s.caret, end)
        };
        assert_eq!(staged("F[").0, 0);
        let (caret, end) = staged("F1");
        assert_eq!(
            caret, end,
            "a digit inside the marker is not somewhere to land"
        );
    }

    /// The jump is over the line the caret is on, not the whole input. These keys are for reaching a
    /// bracket in front of you, and one that crossed a newline would land off the row being read.
    #[test]
    fn a_jump_to_a_character_stays_on_its_own_line() {
        assert_eq!(after("one\ntwo", 0, "fw"), 0);
    }

    /// `;` and `,` mean nothing on their own: they say "that again", forwards and then back. Without
    /// them every repeat is the whole pair typed out, which is the thing these keys exist to save.
    #[test]
    fn the_repeat_keys_do_the_last_jump_again_and_then_the_other_way() {
        assert_eq!(after("a-b-c-d", 0, "f-"), 1);
        assert_eq!(after("a-b-c-d", 0, "f-;"), 3);
        assert_eq!(after("a-b-c-d", 0, "f-;;"), 5);
        assert_eq!(after("a-b-c-d", 0, "f-;;,"), 3);
    }

    /// With no jump made, the keys that repeat one have nothing to repeat and do nothing rather than
    /// guessing at a character.
    #[test]
    fn a_repeat_with_nothing_to_repeat_does_nothing() {
        assert_eq!(after("a-b-c-d", 2, ";"), 2);
        assert_eq!(after("a-b-c-d", 2, ","), 2);
    }

    /// A marker stands for one thing, so a motion crosses it whole and cannot come to rest inside
    /// one: a caret between two halves of a picture is in a place the person cannot see, and the next
    /// instruction would act there. Every motion goes through the same caret methods the arrows use,
    /// which is what makes this hold for all of them rather than for the ones somebody remembered.
    #[test]
    fn a_motion_crosses_a_marker_whole() {
        /// A line with a marker in it and `tail` after it, in NORMAL mode with the caret at `at`, and
        /// where the marker begins and ends.
        ///
        /// Words on both sides measure the crossing: the caret has somewhere to be on the far side, so
        /// what a forward press does is walk over the marker. An empty tail measures the other half of
        /// every forward motion, the clamp it ends with when there is no further word to reach, which
        /// is a second piece of arithmetic in each of them and the place a caret lands inside a marker
        /// without ever having stepped into one.
        fn staged(tail: &str, at: impl Fn(usize, usize) -> usize) -> (Session, usize, usize) {
            let mut s = vi();
            for c in "look at ".chars() {
                s.type_char(c);
            }
            s.attach(picture(b"pixels"));
            for c in tail.chars() {
                s.type_char(c);
            }
            let opens = s.input.find('[').expect("the marker is in the line");
            let closes = s.input.find(']').expect("the marker is in the line") + 1;
            s.enter_vi_normal();
            s.caret = at(opens, closes);
            (s, opens, closes)
        }

        // Every motion that could reach the marker, from the side it would reach it from. One press
        // crosses the whole of it and there is no press that lands within it.
        let crossings = [
            ("l", true),
            ("w", true),
            ("e", true),
            ("W", true),
            ("E", true),
            ("f]", true),
            ("$", true),
            // Not a crossing, but the other two keys that could come to rest in one: `%` on the
            // brackets it is spelled with, and `|` on a column it covers.
            ("%", true),
            ("12|", true),
            ("h", false),
            ("b", false),
            ("B", false),
            ("ge", false),
            ("gE", false),
            ("F[", false),
            ("0", false),
        ];
        for (keys, forwards) in crossings {
            for tail in [" and say", ""] {
                // A backward press starts past the end of the marker, and a marker ending the input
                // has no such position: the caret cannot begin where there is no character.
                if !forwards && tail.is_empty() {
                    continue;
                }
                let (mut s, opens, closes) =
                    staged(tail, |opens, closes| if forwards { opens } else { closes });
                for c in keys.chars() {
                    s.type_char(c);
                }
                assert!(
                    s.caret <= opens || s.caret >= closes,
                    "{keys} over a line ending {tail:?} left the caret at {} \
                     inside the marker {opens}..{closes}",
                    s.caret
                );
            }
        }
    }

    /// What a caret inside a marker costs, for the word motion that runs out of line. The next
    /// character typed splits the marker, and a line that no longer spells it is a line carrying
    /// nothing: the picture is gone from the turn with nothing on the screen saying so.
    ///
    /// `i` rather than `a`, because the press that opens INSERT mode after the caret is itself marker
    /// aware and would paper over the caret it was handed.
    #[test]
    fn typing_after_the_word_end_motion_leaves_the_picture_attached() {
        let mut s = vi();
        for c in "see ".chars() {
            s.type_char(c);
        }
        s.attach(picture(b"pixels"));
        s.enter_vi_normal();
        s.caret = 0;

        // To the end of `see`, and then on to the marker, which is the last word of the input.
        s.type_char('e');
        s.type_char('e');
        s.type_char('i');
        s.type_char('x');

        let sent = s.submit().expect("submitted");
        assert_eq!(
            s.sent_pasted().len(),
            1,
            "the picture stopped being attached, the line reading {sent:?}"
        );
        assert_eq!(sent, "see x[Image #1]");
    }

    /// A text object is found by reading the line rather than by walking the caret's own positions, so
    /// either of its ends can be a byte offset inside a marker. Neither may be one: the caret comes to
    /// rest on the far end and `o` puts it on the near one, and a marker is what the next character
    /// typed there would split.
    ///
    /// The stretch is checked with it, because these are one rule read from two sides. A marker stands
    /// for one character, both ends of a selection cover the character they sit on, and an end half way
    /// through one would draw a picture's opening bracket as chosen and the rest of it as not.
    #[test]
    fn a_selection_naming_a_marker_keeps_its_ends_on_it_and_draws_the_whole_of_it() {
        for tail in [" and say", ""] {
            // The objects that can name a marker, `v` for the marker the caret is already on, and `$`
            // for the clamp that reaches one ending the input.
            for (keys, at_the_marker) in [
                ("v", true),
                ("va[", true),
                ("vi[", true),
                ("viW", true),
                ("vaW", true),
                ("v$", false),
            ] {
                let mut s = vi();
                for c in "look at ".chars() {
                    s.type_char(c);
                }
                s.attach(picture(b"pixels"));
                for c in tail.chars() {
                    s.type_char(c);
                }
                let opens = s.input.find('[').expect("the marker is in the line");
                let closes = s.input.find(']').expect("the marker is in the line") + 1;
                s.enter_vi_normal();
                s.caret = if at_the_marker { opens } else { 0 };
                for c in keys.chars() {
                    s.type_char(c);
                }

                // The press itself, and then `o`: the end the caret is not at is the anchor, and an
                // anchor inside the marker is a caret inside it one press later.
                for run in ["", "o"] {
                    for c in run.chars() {
                        s.type_char(c);
                    }
                    let (from, to) = s.vi_selection().expect("VISUAL mode is open");
                    assert!(
                        s.caret <= opens || s.caret >= closes,
                        "{keys}{run} over a line ending {tail:?} left the caret at {} \
                         inside the marker {opens}..{closes}",
                        s.caret
                    );
                    assert!(
                        to <= opens || from >= closes || (from <= opens && to >= closes),
                        "{keys}{run} over a line ending {tail:?} drew {from}..{to}, \
                         part of the marker {opens}..{closes}"
                    );
                }
            }
        }
    }

    /// `k` and `j` are Up and Down, and `/` is the chord that searches the prompts already sent. What
    /// those reach is not the line, so they are named for the key handler to answer rather than moving
    /// the caret from here: at the ends of the input they walk the prompt history and then scroll.
    #[test]
    fn the_letters_that_spell_other_keys_are_named_rather_than_acted_on() {
        let s = normal("one\ntwo", 0);
        assert_eq!(s.vi_spells('k'), Some(Spelled::Up));
        assert_eq!(s.vi_spells('j'), Some(Spelled::Down));
        assert_eq!(s.vi_spells('/'), Some(Spelled::SearchPrompts));
        assert_eq!(s.vi_spells('l'), None);

        // Nothing at all in INSERT mode, where every one of them is a character to type.
        let mut typing = vi();
        assert_eq!(typing.vi_spells('j'), None);
        assert_eq!(typing.vi_spells('/'), None);
        typing.type_char('/');
        assert_eq!(typing.input, "/");
    }

    /// While a key waits for its character, every press is that character: `f/` jumps to a slash
    /// rather than opening a search, and `fj` to a `j` rather than walking a row.
    #[test]
    fn a_key_waiting_for_its_character_claims_the_letters_that_spell_other_keys() {
        let mut s = normal("a/b", 0);
        s.type_char('f');
        assert_eq!(s.vi_spells('/'), None, "the wait did not claim the press");
        assert_eq!(s.vi_spells('j'), None);

        s.type_char('/');
        assert_eq!(s.caret, 1, "the jump did not happen");
    }

    /// What a run of presses in NORMAL mode leaves the line as.
    fn edited(line: &str, at: usize, keys: &str) -> String {
        let mut s = normal(line, at);
        for c in keys.chars() {
            s.type_char(c);
        }
        s.input
    }

    /// `;` and `,` are motions to an operator, the last jump again and the last jump the other way
    /// round, so `d;` takes the stretch up to and including the next match. With no jump to repeat
    /// the pair changes nothing and ends the wait.
    #[test]
    fn an_operator_takes_the_repeated_jump_as_its_stretch() {
        assert_eq!(edited("a-b-c-d", 0, "f-d;"), "ac-d");
        assert_eq!(edited("a-b-c-d", 5, "F-d;"), "a-c-d");
        assert_eq!(edited("a-b-c-d", 3, "f-d,"), "a-b-d");
        assert_eq!(edited("a-b-c-d", 0, "f-c;X"), "aXc-d");
        assert_eq!(edited("a-b-c-d", 0, "d;"), "a-b-c-d");
        assert_eq!(edited("a-b-c-d", 0, "d,x"), "-b-c-d");
    }

    /// `d,` goes the other way round for one stretch only: the jump a later `;` repeats is still the
    /// one `f` made, so it goes forward rather than back.
    #[test]
    fn an_operator_taking_the_reversed_jump_leaves_the_jump_to_repeat_alone() {
        assert_eq!(edited("a-b-c-d-e", 3, "f-d,;x"), "a-b-de");
    }

    /// `.` after `d,` measures the reversed jump again, and that must leave the jump to repeat
    /// alone as the first `d,` did.
    #[test]
    fn repeating_an_operator_that_took_the_reversed_jump_leaves_the_jump_to_repeat_alone() {
        assert_eq!(edited("a-b-c-d-e-f-g", 3, "f-d,.;x"), "a-de-f-g");
    }

    /// A count in front of a motion is how many times over it is meant, and `0` stays the key for
    /// the first column: it continues a count that has begun and begins none of its own, so `10l`
    /// is ten characters rather than a jump to column zero and then one step.
    #[test]
    fn a_count_repeats_a_motion() {
        assert_eq!(after("one two three four", 0, "3w"), 14);
        assert_eq!(after("one two three four", 0, "w"), 4);
        assert_eq!(after("hello world", 0, "5l"), 5);
        assert_eq!(after("hello world", 10, "4h"), 6);
        assert_eq!(after("0123456789abc", 0, "10l"), 10);
        assert_eq!(after("0123456789abc", 5, "0"), 0);
        assert_eq!(after("a,b,c,d,e", 0, "3f,"), 5);
        assert_eq!(after("a,b,c,d,e", 0, "f,2;"), 5);
    }

    /// The rows of the input, which a count reaches without ever leaving it. The bare key walks the
    /// prompt history once the input runs out (INPUT-27) and a counted one stops at the first row or
    /// the last, since `5k` on a two-row paragraph would otherwise replace the line with a prompt
    /// from three back and nothing on the screen would say why.
    #[test]
    fn a_count_moves_the_caret_by_rows() {
        assert_eq!(after("one\ntwo\nthree\nfour", 0, "3j"), 14);
        assert_eq!(after("one\ntwo\nthree\nfour", 14, "2k"), 4);
        assert_eq!(
            after("one\ntwo\nthree\nfour", 0, "9j"),
            14,
            "it left the input"
        );
        assert_eq!(
            after("one\ntwo\nthree\nfour", 14, "9k"),
            0,
            "it left the input"
        );
    }

    /// What a count reaches is bounded by the line rather than by the number typed. The first step
    /// that moves nothing is where it stops, so a held-down digit costs the length of a line rather
    /// than the number it spelled.
    #[test]
    fn a_count_stops_where_the_line_does() {
        assert_eq!(after("hello", 0, "999l"), 4);
        assert_eq!(after("hello", 4, "999h"), 0);
        // The last character of the line, which is where vi leaves a `w` with no word left to
        // reach, and then the step after that moves nothing.
        assert_eq!(after("one two", 0, "999w"), 6);
    }

    /// A count in front of the keys that reach the ends of the input is the row to go to rather than
    /// more of the same, which is what the count is for on a key that already goes as far as it can.
    /// Past the last row is the last row.
    #[test]
    fn a_count_makes_the_input_motions_a_row() {
        assert_eq!(after("one\ntwo\nthree", 0, "2G"), 4);
        assert_eq!(after("one\ntwo\nthree", 0, "2gg"), 4);
        assert_eq!(after("one\ntwo\nthree", 8, "1G"), 0);
        assert_eq!(
            after("one\ntwo\nthree", 0, "G"),
            8,
            "the bare key is the last row"
        );
        assert_eq!(
            after("one\ntwo\nthree", 0, "9G"),
            8,
            "it went past the last row"
        );
        // An operator reads the count the same way, or `d2G` takes the whole input where `2G`
        // reached two rows: the stretch a motion names reaches the row the motion would.
        assert_eq!(edited("one\ntwo\nthree\nfour", 0, "d2G"), "three\nfour");
        assert_eq!(edited("one\ntwo\nthree\nfour", 0, "d3gg"), "four");
        assert_eq!(edited("one\ntwo\nthree\nfour", 0, "dG"), "");
    }

    /// `>` and `<` move every row the stretch reaches, so the caret has to follow every one of them
    /// and not only its own: it is a byte offset into the whole input, and spaces put into the row
    /// above move it as surely as spaces put into its own. Left behind, it ends up past the end of a
    /// dedented input, and the next frame reads the line outside its bounds and panics with the
    /// terminal still in raw mode.
    #[test]
    fn the_caret_follows_every_row_a_shift_moves() {
        let mut s = normal("  aa\n  bb\n  cc", 0);
        for c in "vG<".chars() {
            s.type_char(c);
        }
        assert_eq!(s.input, "aa\nbb\ncc");
        assert!(
            s.caret <= s.input.len(),
            "the caret was left past the input"
        );
        // The last row, where the selection left it, and at the margin the dedent moved it to.
        assert_eq!(s.caret, 6);

        // The other direction, where nothing panics and the caret is simply wrong: it stays where
        // the second row now begins rather than on the character it was on.
        let mut s = normal("aa\nbb\ncc", 0);
        for c in "vG>".chars() {
            s.type_char(c);
        }
        assert_eq!(s.input, "  aa\n  bb\n  cc");
        assert_eq!(
            s.caret, 12,
            "the caret did not follow the rows in front of it"
        );
    }

    /// A count claims the two row keys and nothing else of what vi spells with a letter. `/` opens
    /// the one search there is whether or not a digit was typed in front of it, and a guard reading
    /// the count alone would swallow both presses and open nothing.
    #[test]
    fn a_count_claims_the_row_keys_and_leaves_the_search_key() {
        let mut s = normal("one\ntwo", 0);
        s.type_char('2');
        assert_eq!(
            s.vi_spells('j'),
            None,
            "a counted j was still the key it spells"
        );
        assert_eq!(
            s.vi_spells('k'),
            None,
            "a counted k was still the key it spells"
        );
        assert_eq!(s.vi_spells('/'), Some(Spelled::SearchPrompts));
    }

    /// A count in front of an operator or its motion is how much of the extent to take, and the two
    /// multiply: `2d3w` is `d6w`. Four numbers make one instruction here, so a reading that took the
    /// first or the last rather than the product is the mistake to rule out.
    #[test]
    fn a_count_says_how_much_of_the_extent_an_operator_takes() {
        assert_eq!(edited("a b c d e f", 0, "d3w"), "d e f");
        assert_eq!(edited("a b c d e f g", 0, "2d3w"), "g");
        assert_eq!(edited("a b c d e f g", 0, "3d2w"), "g");
        assert_eq!(edited("hello", 0, "3x"), "lo");
        assert_eq!(edited("hello", 0, "9x"), "", "it stopped short of the line");
        assert_eq!(edited("one\ntwo\nthree\nfour", 0, "2dd"), "three\nfour");
        assert_eq!(edited("one\ntwo\nthree\nfour", 0, "d3d"), "four");
        assert_eq!(
            edited("one\ntwo\nthree", 0, "9dd"),
            "",
            "it took more rows than there were"
        );
        assert_eq!(
            edited("one\ntwo\nthree\nfour", 0, "3>>"),
            "  one\n  two\n  three\nfour",
            "the count is how many rows move rather than how far one moves"
        );
    }

    /// The extents that name no quantity take no count: there is no second end of the line to reach
    /// for `D`, no second thing the keys of `iw` named, and no second selection for an operator
    /// pressed over one, so the count is spent and the instruction acts on what the bare one does.
    /// A copy always goes somewhere, so a count on `P` is how many.
    #[test]
    fn an_extent_that_names_no_quantity_takes_no_count() {
        assert_eq!(edited("one two\nthree", 3, "D"), "one\nthree");
        assert_eq!(
            edited("one two\nthree", 3, "3D"),
            "one\nthree",
            "the count reached the next row"
        );
        assert_eq!(edited("one two three", 5, "diw"), "one  three");
        assert_eq!(
            edited("one two three", 5, "d3iw"),
            "one  three",
            "the count took more than the one word"
        );
        assert_eq!(edited("one two three", 5, "c3iwX"), "one X three");
        assert_eq!(edited("one two three", 0, "vld"), "e two three");
        for (keys, line) in [
            ("v3d", "ne two three"),
            ("vl3d", "e two three"),
            ("v3x", "ne two three"),
            ("v3cXY", "XYne two three"),
            ("v3~", "One two three"),
            ("v3U", "One two three"),
            ("v3y", "one two three"),
        ] {
            assert_eq!(edited("one two three", 0, keys), line, "{keys}");
        }
        for (keys, line) in [
            ("v3D", "two\nthree"),
            ("v3X", "two\nthree"),
            ("v3Cz", "z\ntwo\nthree"),
        ] {
            assert_eq!(edited("one\ntwo\nthree", 0, keys), line, "{keys}");
        }
        assert_eq!(edited("one\ntwo", 1, "v3Y3p"), "one\none\none\none\ntwo");
        assert_eq!(edited("ab", 1, "yl3P"), "abbbb");
    }

    /// A counted change is one change and one step to undo, because the count is part of one
    /// instruction rather than a way of pressing the key again. Carried out as N changes, it would
    /// take N presses of `u` to put back what one instruction took.
    #[test]
    fn a_counted_change_is_one_change_and_one_undo_step() {
        let mut s = normal("hello world", 0);
        for c in "3x".chars() {
            s.type_char(c);
        }
        assert_eq!(s.input, "lo world");
        s.type_char('u');
        assert_eq!(s.input, "hello world", "undo put back part of one change");
    }

    /// A count in front of `.` replaces the one the change was made with, which is what the key is
    /// for once counts exist: a repeat that could only be as big as what it repeated would be a
    /// second way of pressing the same keys.
    #[test]
    fn a_count_in_front_of_the_repeat_key_replaces_the_recorded_one() {
        assert_eq!(edited("aaaa bbbb cccc", 0, "2x"), "aa bbbb cccc");
        assert_eq!(edited("aaaa bbbb cccc", 0, "2x."), " bbbb cccc");
        assert_eq!(edited("aaaa bbbb cccc", 0, "2x3."), "bbbb cccc");
    }

    /// A count is how many copies go back, in one insertion: the register holds one thing and the
    /// count says how many of it, the way it does for every other change.
    #[test]
    fn a_count_is_how_many_copies_the_register_puts_back() {
        assert_eq!(edited("ab", 0, "yl3p"), "aaaab");
        assert_eq!(edited("one\ntwo", 0, "yy2p"), "one\none\none\ntwo");
    }

    /// A count on `J` is how many rows end up as one, so it is one join fewer than the number typed
    /// and `2J` is the bare key. A count read as the number of joins would make `3J` take three rows
    /// off the paragraph and `2J` two, which is not what the number in front of it names.
    #[test]
    fn a_count_is_how_many_rows_join() {
        assert_eq!(
            edited("one\ntwo\nthree\nfour", 0, "J"),
            "one two\nthree\nfour"
        );
        assert_eq!(
            edited("one\ntwo\nthree\nfour", 0, "2J"),
            "one two\nthree\nfour"
        );
        assert_eq!(
            edited("one\ntwo\nthree\nfour", 0, "3J"),
            "one two three\nfour"
        );
        assert_eq!(
            edited("one\ntwo", 0, "9J"),
            "one two",
            "it joined more rows than there were"
        );
    }

    /// A digit the key in front of it is waiting for is that key and not a count: `f3` jumps to a
    /// `3`, and the prefixes with no instruction here swallow one the way they swallow a letter
    /// (INPUT-23). A count read from every digit would make `f3` a jump to nothing and leave the
    /// register key's digit to run as an instruction of its own.
    #[test]
    fn a_digit_a_waiting_key_asked_for_is_that_key() {
        assert_eq!(after("a3b3c", 0, "f3"), 1);
        assert_eq!(after("a3b3c", 0, "2f3"), 3);
        // The prefix swallows the digit and the `x` after it is an instruction of its own, so one
        // character goes. Three would mean the digit had become a count instead.
        assert_eq!(edited("hello", 0, "\"3x"), "ello");
        assert_eq!(edited("hello", 0, "m3x"), "ello");
    }

    /// A count belongs to the instruction it was typed in front of, so the press that carries one
    /// out spends it and a key that means nothing spends it too. Left standing, the next
    /// instruction would be carried out as many times as a count nobody remembers typing.
    #[test]
    fn an_instruction_spends_the_count_typed_in_front_of_it() {
        assert_eq!(edited("hello world", 0, "3xx"), "o world");
        assert_eq!(
            edited("hello world", 0, "3\u{1}x"),
            "ello world",
            "a key that means nothing kept the count"
        );
    }

    /// Escape abandons a count the way it abandons an instruction still waiting for a key
    /// (INPUT-24): both decide what the next letter does, and one that survived the press a vi user
    /// makes to mean "not that" would make the next key do it three times.
    #[test]
    fn escape_abandons_a_count() {
        let mut s = normal("hello world", 0);
        s.type_char('3');
        assert_eq!(s.half_typed(), Some("3"), "the count was not drawn");

        s.abandon_half_typed();
        assert_eq!(s.half_typed(), None);
        s.type_char('x');
        assert_eq!(
            s.input, "ello world",
            "the abandoned count was still counted"
        );
    }

    /// The keys typed of an instruction still being assembled, which the hint line draws as vi's
    /// `showcmd` does. A count is the front of one, so `2d3` is three presses of one instruction and
    /// not three presses of nothing.
    #[test]
    fn the_count_is_part_of_what_the_hint_line_draws() {
        let mut s = normal("one two three four five six seven", 0);
        for (c, drawn) in [('2', "2"), ('d', "2d"), ('3', "2d3")] {
            s.type_char(c);
            assert_eq!(s.half_typed(), Some(drawn));
        }
        s.type_char('w');
        assert_eq!(s.half_typed(), None, "the instruction is whole");
        assert_eq!(s.input, "seven");
    }

    /// One operator over one set of extents, which is what makes these one idea rather than a binding
    /// each: the letter says what happens and the rest says where.
    #[test]
    fn the_delete_operator_takes_the_stretch_a_motion_names() {
        assert_eq!(edited("one two three", 0, "dw"), "two three");
        assert_eq!(edited("one two three", 4, "de"), "one  three");
        assert_eq!(edited("one two three", 4, "db"), "two three");
        assert_eq!(edited("one two three", 4, "d$"), "one ");
        assert_eq!(edited("one two three", 0, "dfo"), " three");
        assert_eq!(edited("one two three", 0, "dto"), "o three");
        // The row keys name whole rows, from the caret's to the one landed on, which is what they
        // mean in vi. Read by the character, `dG` leaves the last row standing with what was left of
        // the caret's row joined onto it, and `dj` from the middle of a row splits two rows apart.
        let rows = "one\ntwo\nthree";
        assert_eq!(edited(rows, 1, "dj"), "three");
        assert_eq!(edited(rows, 5, "dk"), "three");
        assert_eq!(edited(rows, 5, "dG"), "one");
        assert_eq!(edited(rows, 9, "dgg"), "");
    }

    /// The row keys under an operator take rows as far as the input has them. The caret's own row is
    /// one to take, so `dG` on the last row takes it, while `dj` there reaches no row and takes
    /// nothing, as in vi. A count past the end stops at the end, the way `9dd` does.
    #[test]
    fn a_row_key_under_an_operator_takes_the_rows_there_are() {
        let rows = "one\ntwo\nthree";
        assert_eq!(edited(rows, 8, "dG"), "one\ntwo");
        assert_eq!(edited(rows, 0, "dgg"), "two\nthree");
        assert_eq!(
            edited(rows, 9, "dj"),
            rows,
            "there is no row below the last"
        );
        assert_eq!(
            edited(rows, 1, "dk"),
            rows,
            "there is no row above the first"
        );
        assert_eq!(edited("a\nb\nc\nd", 0, "d2j"), "d");
        assert_eq!(edited("a\nb\nc\nd", 0, "2dj"), "d");
        assert_eq!(edited("a\nb\nc\nd", 2, "d9j"), "a");
    }

    /// The other operators take the same rows, so what `yj` records goes back as lines, `cj` leaves one
    /// empty row to type on, and `>j` moves both rows.
    #[test]
    fn every_operator_over_a_row_key_takes_the_rows() {
        assert_eq!(
            edited("one\ntwo\nthree", 1, "yjp"),
            "one\none\ntwo\ntwo\nthree"
        );
        assert_eq!(edited("one\ntwo\nthree", 5, "cjX"), "one\nX");
        assert_eq!(edited("one\ntwo\nthree", 1, ">j"), "  one\n  two\nthree");
    }

    /// An empty row is a row to every operator that takes whole ones. `o` and then Escape leaves the
    /// caret on one, so `dd` and `dG` there have to take it, `cc` and `S` have to open INSERT on it,
    /// and `yy` has to put back an empty row. Read as characters there is nothing on it, and every
    /// one of these did nothing, `cc` leaving the next word typed to run as commands.
    #[test]
    fn an_empty_row_is_a_row_to_every_line_wise_operator() {
        let gap = "one\n\nthree";
        assert_eq!(edited(gap, 4, "dd"), "one\nthree");
        assert_eq!(edited(gap, 4, "Vd"), "one\nthree");
        assert_eq!(edited(gap, 4, "ccX"), "one\nX\nthree");
        assert_eq!(edited(gap, 4, "SX"), "one\nX\nthree");
        assert_eq!(edited(gap, 4, "yyp"), "one\n\n\nthree");
        assert_eq!(edited("one\n", 4, "dG"), "one");
        assert_eq!(edited("\ntwo", 0, "dgg"), "two");
    }

    /// `>` leaves an empty row empty, as vi does. Two spaces on a row with nothing else on it are
    /// nothing anybody can see, and they would go out with the prompt.
    #[test]
    fn indenting_leaves_an_empty_row_empty() {
        assert_eq!(edited("one\n\nthree", 4, ">>"), "one\n\nthree");
        assert_eq!(edited("a\n\nb", 0, ">G"), "  a\n\n  b");
    }

    /// `x` takes the character under the caret and `dd` the whole line, newline and all: a line taken
    /// out has to close the gap it left rather than leaving a blank one where it was.
    #[test]
    fn the_character_and_the_line_are_extents_of_their_own() {
        assert_eq!(edited("hello", 1, "x"), "hllo");
        assert_eq!(edited("one\ntwo\nthree", 4, "dd"), "one\nthree");
        assert_eq!(edited("one\ntwo", 5, "dd"), "one");
        assert_eq!(edited("only", 1, "dd"), "");
        assert_eq!(edited("one two", 3, "D"), "one");
    }

    /// `c` is `d` and then INSERT mode, which is the whole of the difference: it takes the same stretch
    /// and leaves the person typing where it was.
    #[test]
    fn the_change_operator_takes_the_stretch_and_starts_typing() {
        let mut s = normal("one two", 0);
        s.type_char('c');
        s.type_char('w');
        // `cw` on a character that is not a blank is `ce`: the space after the word stays, where `dw`
        // would take it. Vi's own special case, because a word replaced and run into the next one is
        // never what was wanted.
        assert_eq!(s.input, " two");
        assert_eq!(s.vi_mode(), Some(crate::vim::Mode::Insert));
        s.type_char('x');
        assert_eq!(s.input, "x two", "the box was not taking letters");

        // `s` and `S` are the same operator over a character and a line.
        assert_eq!(edited("hello", 0, "sx"), "xello");
        assert_eq!(edited("one\ntwo", 4, "Sx"), "one\nx");
        assert_eq!(edited("one two", 4, "Cx"), "one x");
    }

    /// `cw` on a character that is not a blank is `ce`, leaving the space that `dw` would take, and on
    /// a blank it is `dw` again. Vi's own special case, kept because the alternative is useless: a word
    /// replaced and run into the next one is never what somebody meant, and typing the space back every
    /// time is what the key would otherwise cost.
    #[test]
    fn changing_a_word_leaves_the_space_after_it() {
        assert_eq!(edited("one two", 0, "cwX"), "X two");
        assert_eq!(edited("one two", 0, "dw"), "two");
        // On a blank there is no word to change, so it takes the blanks as `dw` does.
        assert_eq!(edited("one  two", 3, "cwX"), "oneXtwo");
    }

    /// `y` reads without writing, which is why there is nothing for undo to put back after one. The
    /// line is untouched and the register holds what was under the motion.
    #[test]
    fn the_yank_operator_leaves_the_line_alone() {
        let mut s = normal("one two", 0);
        s.type_char('y');
        s.type_char('w');
        assert_eq!(s.input, "one two", "yanking changed the line");

        // Which is proved by putting it back: `p` is the only way to see what the register holds.
        s.type_char('p');
        assert_eq!(s.input, "oone ne two");
    }

    /// A yanked line goes back as a line and a yanked word beside the caret, which is what the register
    /// remembers besides the text. Without it, `yy` then `p` splices a sentence into the middle of
    /// another one.
    #[test]
    fn a_yanked_line_comes_back_as_a_line() {
        assert_eq!(edited("one\ntwo", 0, "yyp"), "one\none\ntwo");
        assert_eq!(edited("one\ntwo", 0, "yyP"), "one\none\ntwo");
        assert_eq!(edited("one\ntwo", 4, "yyP"), "one\ntwo\ntwo");
    }

    /// `P` puts it before the character the caret is on and `p` after it, which is where vi puts them:
    /// the caret sits on a character rather than between two, so no single position means "here" for
    /// both keys.
    #[test]
    fn the_register_goes_back_on_either_side_of_the_caret() {
        assert_eq!(edited("ab", 0, "ylp"), "aab");
        assert_eq!(edited("ab", 1, "ylP"), "abb");
    }

    /// With nothing yanked there is nothing to put back, and the key does nothing rather than guessing
    /// at what to insert.
    #[test]
    fn putting_back_an_empty_register_does_nothing() {
        assert_eq!(edited("hello", 0, "p"), "hello");
        assert_eq!(edited("hello", 0, "P"), "hello");
    }

    /// `>>` and `<<` move the line by a fixed number of spaces rather than a tab, because the box draws
    /// what it holds and a tab's width is the terminal's opinion. Dedenting a line at the margin has
    /// nothing to take and leaves it there.
    #[test]
    fn the_line_shifts_by_spaces_and_stops_at_the_margin() {
        assert_eq!(edited("one", 0, ">>"), "  one");
        assert_eq!(edited("one", 0, ">>>>"), "    one");
        assert_eq!(edited("    one", 4, "<<"), "  one");
        assert_eq!(edited("one", 0, "<<"), "one");
    }

    /// `J` makes two lines one, with a single space where the newline was: two sentences run together
    /// with no gap is not what somebody joining lines wants, and the blanks the next line was indented
    /// with are part of a shape it no longer has.
    #[test]
    fn joining_puts_one_space_where_the_newline_was() {
        assert_eq!(edited("one\ntwo", 0, "J"), "one two");
        assert_eq!(edited("one\n    two", 0, "J"), "one two");
        assert_eq!(edited("only", 0, "J"), "only", "there was no line to join");
    }

    /// `gJ` joins with nothing where the newline was and the next row's blanks left standing, for
    /// the line that was broken in the middle of a word or a path: any space there would be one
    /// the text never had, and so would stripping an indent somebody is keeping. Its count is how
    /// many rows end up as one, as `J`'s is.
    #[test]
    fn the_bare_join_puts_nothing_where_the_newline_was() {
        assert_eq!(edited("one\ntwo", 0, "gJ"), "onetwo");
        assert_eq!(edited("one\n  two", 0, "gJ"), "one  two");
        assert_eq!(
            edited("one\ntwo\nthree\nfour", 0, "3gJ"),
            "onetwothree\nfour"
        );
        assert_eq!(edited("one\ntwo", 0, "9gJ"), "onetwo");
        assert_eq!(edited("only", 0, "gJ"), "only", "there was no line to join");
    }

    /// Joining an empty row on leaves nothing on the joined row past the last character, and the
    /// caret must not be left there: every other normal-mode key keeps it on a character, and one
    /// past the end is where `i` would type after the line rather than before its last character.
    #[test]
    fn the_bare_join_of_an_empty_row_leaves_the_caret_on_the_line() {
        assert_eq!(after("one\n", 0, "gJ"), 2);
        assert_eq!(edited("one\n", 0, "gJ"), "one");
    }

    /// `u` puts back what the last change took. The failure worth ruling out is the one that loses a
    /// paragraph: every operator that writes records the line first, in the one place they all pass
    /// through, so none of them can be the one that forgot.
    #[test]
    fn undo_puts_back_what_a_change_took() {
        for keys in ["dw", "dd", "D", "x", "cw", "J", "gJ", ">>", "p", "d_"] {
            let mut s = normal("one two\nthree", 0);
            // So that `p` has something to put back, and every case starts from the same line.
            s.register = Some(Yanked {
                text: "x".to_string(),
                lines: false,
            });
            for c in keys.chars() {
                s.type_char(c);
            }
            assert_ne!(s.input, "one two\nthree", "{keys} changed nothing to undo");

            s.enter_vi_normal();
            s.type_char('u');
            assert_eq!(s.input, "one two\nthree", "{keys} could not be undone");
        }
    }

    /// Undo with nothing to undo does nothing, and a yank is not a change: there is nothing to put back
    /// after one, so `u` after it must not reach past it to an earlier change.
    #[test]
    fn there_is_nothing_to_undo_after_a_yank_or_before_a_change() {
        assert_eq!(edited("hello", 0, "u"), "hello");

        let mut s = normal("one two", 0);
        s.type_char('d');
        s.type_char('w');
        s.type_char('y');
        s.type_char('w');
        s.type_char('u');
        assert_eq!(s.input, "one two", "the yank got in the way of the undo");
    }

    /// `.` makes the last change again at the caret, wherever that now is, which is the whole reason
    /// to have it: the change happens somewhere else.
    #[test]
    fn the_repeat_key_does_the_last_change_again_at_the_caret() {
        assert_eq!(edited("one two three", 0, "dw."), "three");
        assert_eq!(edited("aaa", 0, "x."), "a");
    }

    /// A text object is a thing the line is made of rather than a distance, which is the whole reason
    /// for them: `ci(` is what somebody means when they want the arguments replaced, and the
    /// alternative is counting characters to a bracket they can see perfectly well.
    ///
    /// Every case here was measured against vim rather than reasoned about.
    #[test]
    fn a_word_is_a_text_object_with_and_without_the_blanks_around_it() {
        assert_eq!(edited("one two three", 1, "diw"), " two three");
        assert_eq!(edited("one two three", 1, "daw"), "two three");
        // A run of blanks is a run too, so the caret is always in something.
        assert_eq!(edited("one  two", 3, "diw"), "onetwo");
        // The blanks come from before the word where there are none after it, or `daw` on the last word
        // of a line would be `diw`.
        assert_eq!(edited("one two three", 4, "daw"), "one three");
        assert_eq!(edited("one two three", 9, "daw"), "one two");
    }

    /// `W` folds punctuation into the word, so a path or a flag is one thing. `w` does not, which is what
    /// makes it useful on `src/main.rs`: the slashes are words of their own there.
    #[test]
    fn a_bigword_is_everything_that_is_not_a_blank() {
        assert_eq!(edited("a/b c/d", 1, "diW"), " c/d");
        assert_eq!(edited("a/b c/d", 1, "daW"), "c/d");
        assert_eq!(edited("a/b c/d", 1, "diw"), "ab c/d");
    }

    /// Quotes and brackets, inside and around. Either half of a pair names it, since `di(` and `di)` are
    /// the same request and nobody wants to think about which they typed.
    #[test]
    fn a_pair_of_delimiters_is_a_text_object() {
        assert_eq!(edited("say \"hello there\" ok", 6, "di\""), "say \"\" ok");
        assert_eq!(edited("say \"hello there\" ok", 6, "da\""), "say ok");
        assert_eq!(edited("say 'a quote' ok", 6, "di'"), "say '' ok");
        assert_eq!(edited("say 'a quote' ok", 6, "da'"), "say ok");
        assert_eq!(edited("call(a, b) ok", 5, "di("), "call() ok");
        assert_eq!(edited("call(a, b) ok", 5, "da("), "call ok");
        assert_eq!(edited("call(a, b) ok", 5, "di)"), "call() ok");
        assert_eq!(edited("x[1] ok", 2, "di["), "x[] ok");
        assert_eq!(edited("a{b}c", 2, "di{"), "a{}c");
    }

    /// `b` and `B` are vi's names for the round and the curly pair, the two a block is written in,
    /// and somebody used to `dib` has no reason to reach for the bracket instead. Left unnamed,
    /// `dib` ends the wait and changes nothing.
    #[test]
    fn a_block_letter_is_a_text_object_over_the_pair_it_names() {
        assert_eq!(edited("call(a, b) ok", 5, "dib"), "call() ok");
        assert_eq!(edited("call(a, b) ok", 5, "dab"), "call ok");
        assert_eq!(edited("a{b}c", 2, "diB"), "a{}c");
        assert_eq!(edited("a{b}c", 2, "daB"), "ac");
        assert_eq!(
            edited("x[1] ok", 2, "dib"),
            "x[1] ok",
            "b is not the square pair"
        );
    }

    /// The pair the caret is inside, or else the next one along the line. The second half is what makes
    /// `ci(` work with the caret on the name in front of the bracket, which is where it usually is.
    #[test]
    fn a_pair_is_the_one_around_the_caret_or_the_next_one_along() {
        assert_eq!(edited("call(a, b) ok", 0, "di("), "call() ok");
        assert_eq!(
            edited("aaaaaaaa call(x) ok", 0, "di("),
            "aaaaaaaa call() ok"
        );
        // Nested, where the pair is the one that encloses rather than whichever opened first.
        assert_eq!(edited("f(g(x))", 4, "di("), "f(g())");
        // Nothing to find, so the line is left alone rather than something nearby being taken.
        assert_eq!(edited("call(x) then here", 14, "di("), "call(x) then here");
    }

    /// A pair with the caret on one of its own delimiters is that pair, not the next one: the caret is on
    /// the thing being named.
    #[test]
    fn a_pair_named_from_its_own_delimiter_is_that_pair() {
        assert_eq!(edited("call(a, b) ok", 4, "di("), "call() ok");
        assert_eq!(edited("(a) then (b)", 4, "di("), "(a) then ()");
    }

    /// A text object composes with every operator, which is the point of it being an extent rather than a
    /// binding: `y` and `c` take the same stretch `d` does.
    #[test]
    fn a_text_object_works_with_every_operator() {
        assert_eq!(edited("one two three", 0, "cawX"), "Xtwo three");
        assert_eq!(edited("one two", 0, "yiwp"), "oonene two");
    }

    /// A key that names no kind of thing ends the wait rather than holding it open, on the same footing
    /// as every other pair that means nothing.
    #[test]
    fn a_pair_naming_no_kind_of_object_does_nothing() {
        assert_eq!(edited("one two", 0, "diz"), "one two");
        assert_eq!(edited("one two", 0, "dizw"), "one two");
    }

    /// A marker is spelled with brackets and a digit, so a text object naming brackets could reach
    /// inside one. It takes the whole marker or none of it, as every operator does: half a marker
    /// stands for nothing, and here the danger is that the object machinery searches the line's
    /// characters rather than walking the caret's own positions.
    #[test]
    fn a_text_object_over_a_marker_takes_it_whole_or_not_at_all() {
        for keys in ["di[", "da[", "diw", "daw", "diW", "daW"] {
            let mut s = vi();
            for c in "look at ".chars() {
                s.type_char(c);
            }
            s.attach(picture(b"pixels"));
            for c in " and say".chars() {
                s.type_char(c);
            }
            let before = s.input.clone();
            s.enter_vi_normal();
            s.caret = before.find('[').expect("the marker is in the line");

            for c in keys.chars() {
                s.type_char(c);
            }

            let whole = !s.input.contains('[') && !s.input.contains(']');
            assert!(
                whole || s.input == before,
                "{keys} left half a marker: {:?}",
                s.input
            );
        }
    }

    /// A stretch marked out before saying what to do with it, which is the other way round from an
    /// operator and the reason to have both: the selection is on the screen while it is being chosen.
    /// Both ends cover the character they sit on, so `v` then `l` then `d` takes two characters.
    ///
    /// Every case here was measured against vim.
    #[test]
    fn a_selection_is_marked_out_and_then_acted_on() {
        assert_eq!(edited("one two", 0, "vld"), "e two");
        assert_eq!(edited("one two", 0, "vlcX"), "Xe two");
        assert_eq!(edited("one two", 0, "vlyp"), "oonne two");
        assert_eq!(edited("one two", 0, "vlrz"), "zze two");
        // `x` is `d` and `s` is `c` here: with a selection on the screen, the distinction those keys
        // draw in NORMAL mode has nothing left to draw.
        assert_eq!(edited("one two", 0, "vlx"), "e two");
    }

    /// A selection just opened covers the character the caret is on, so it is never empty and an
    /// operator pressed straight away acts on something.
    #[test]
    fn a_selection_covers_the_character_it_opened_on() {
        assert_eq!(edited("one two", 0, "vd"), "ne two");
        assert_eq!(edited("one two", 0, "vy"), "one two");
    }

    /// `V` selects whole lines however far along one either end sits, which is what makes it worth
    /// having beside `v` in a box that holds a paragraph.
    #[test]
    fn the_line_wise_selection_takes_whole_lines() {
        assert_eq!(edited("one\ntwo", 1, "Vd"), "two");
        assert_eq!(edited("one\ntwo\nthree", 5, "Vd"), "one\nthree");
    }

    /// The capitals take every row the selection crosses, whole, whichever kind of selection it is,
    /// so `vD` on a character is `dd` and `vYp` puts the row back as a row. A count changes nothing,
    /// the rows being already named.
    ///
    /// Every case here was measured against vim.
    #[test]
    fn a_capital_takes_every_row_the_selection_crosses() {
        for keys in ["vD", "vX", "VD", "v3D"] {
            assert_eq!(edited("one\ntwo", 1, keys), "two", "{keys}");
        }
        assert_eq!(edited("one\ntwo\nthree", 5, "vD"), "one\nthree");
        assert_eq!(edited("one\ntwo\nthree", 5, "vGD"), "one");
        assert_eq!(edited("one\ntwo", 1, "vYp"), "one\none\ntwo");
        for keys in ["vCz", "vSz", "vRz"] {
            assert_eq!(edited("one\ntwo", 1, keys), "z\ntwo", "{keys}");
        }
    }

    /// `.` after a change to the rows a selection crossed makes it again to as many rows from the
    /// caret, since the selection is gone by the time it is pressed and a stretch it no longer
    /// marks out would leave the key doing nothing. Measured against vim.
    #[test]
    fn a_repeat_takes_as_many_rows_as_the_selection_crossed() {
        assert_eq!(edited("a\nb\nc\nd\ne", 0, "v1jD."), "e");
        assert_eq!(edited("a\nb\nc\nd\ne", 0, "V1jd."), "e");
        assert_eq!(edited("a\nb\nc", 2, "V1k>."), "    a\n    b\nc");
    }

    /// `.` after a change it cannot make again does nothing, rather than make the change before it,
    /// which here is the `x`, again at a caret that has since moved on. These are the keys pressed
    /// over a character-wise selection, whose stretch is gone by the time `.` is, and an opening that
    /// typed nothing. The third row is there so that a join made again would have a row to take.
    #[test]
    fn a_repeat_after_a_change_it_cannot_make_again_does_nothing() {
        assert_eq!(keyed("oNe two", 0, "xi\x1b.").input, "Ne two");
        for (keys, line) in [
            ("vd", "e two\nthree\nfour"),
            ("vJ", "Ne two three\nfour"),
            ("vgJ", "Ne twothree\nfour"),
            ("viwp", "o two\nthree\nfour"),
            ("viwP", "o two\nthree\nfour"),
            ("vrz", "ze two\nthree\nfour"),
            ("viwU", "NE two\nthree\nfour"),
            ("viwgu", "ne two\nthree\nfour"),
            ("viw~", "nE two\nthree\nfour"),
        ] {
            assert_eq!(
                edited("oNe two\nthree\nfour", 0, &format!("x{keys}.")),
                line,
                "{keys}"
            );
        }
    }

    /// `.` after `c` types again what was typed after it, since in vi what was typed is part of the
    /// instruction: repeating only the `cw` would take the next word and put nothing in its place.
    /// The two rows are the ones the issue measured against vim.
    #[test]
    fn the_repeat_key_types_again_what_a_change_typed() {
        assert_eq!(keyed("foo bar baz", 0, "cwX\x1bw.").input, "X X baz");
        assert_eq!(keyed("foo bar baz", 0, "AZ\x1b0.").input, "foo bar bazZZ");
        assert_eq!(keyed("one two", 0, "ccnew\x1b.").input, "new");
        assert_eq!(keyed("a b c d", 0, "cwX\x1bw2.").input, "X X d");
        let s = keyed("foo bar baz", 0, "cwX\x1bw.");
        assert_eq!(
            s.vi_mode(),
            Some(crate::vim::Mode::Normal),
            "left in INSERT"
        );
    }

    /// Every key that opens INSERT mode is a change `.` makes again, the opening and the typing
    /// together, and a count in front of the key or of `.` is spent: vim reads it as how many times
    /// to type the text, which a prompt has no use for.
    #[test]
    fn the_repeat_key_opens_again_and_types_again() {
        for (keys, line) in [
            ("ix\x1b.", "xxab"),
            ("Ix\x1b$.", "xxab"),
            ("$ax\x1b.", "abxx"),
            ("Ax\x1b0.", "abxx"),
            ("ox\x1b.", "ab\nx\nx"),
            ("Ox\x1b.", "x\nx\nab"),
            ("o\x1b.", "ab\n\n"),
            ("3ix\x1b", "xab"),
            ("ix\x1b3.", "xxab"),
        ] {
            assert_eq!(keyed("ab", 0, keys).input, line, "{keys:?}");
        }
    }

    /// What `.` types again is what the session left, so a letter typed and taken back with
    /// Backspace is not in it.
    #[test]
    fn the_repeat_key_types_what_backspace_left() {
        assert_eq!(keyed("ab", 0, "ifoo\x7fx\x1b.").input, "foxfoxab");
    }

    /// A session that edited the line somewhere other than where its typing went is one typing the
    /// same characters again would not make, so `.` does nothing after it. It is still one change,
    /// and `u` takes it back.
    #[test]
    fn the_repeat_key_does_nothing_after_typing_that_moved_off_its_own_text() {
        let mut s = keyed("ab", 0, "ifoo");
        s.move_left();
        s.enter_vi_normal();
        s.type_char('.');
        assert_eq!(s.input, "fooab");
        s.type_char('u');
        assert_eq!(s.input, "ab");
    }

    /// Typing that placed a marker or an `@` is not made again, and nor is the change before it:
    /// made again, either would attach the same thing a second time. A completion is a choice from a
    /// list rather than typing, so it is not made again either.
    #[test]
    fn the_repeat_key_does_nothing_after_typing_that_attached_something() {
        assert_eq!(keyed("one", 0, "xi@a\x1b.").input, "@ane");

        let mut s = keyed("one", 0, "xi");
        s.attach(picture(b"pixels"));
        s.enter_vi_normal();
        let placed = s.input.clone();
        s.type_char('.');
        assert_eq!(s.input, placed, "the picture was typed again");

        let mut s = keyed("one", 0, "xi");
        s.paste_text("a\nb\nc\nd");
        s.enter_vi_normal();
        let placed = s.input.clone();
        s.type_char('.');
        assert_eq!(s.input, placed, "the folded paste was typed again");

        let mut s = keyed("", 0, "i/mo");
        s.accept_completion();
        assert_ne!(s.input, "/mo", "nothing was completed");
        s.enter_vi_normal();
        let completed = s.input.clone();
        s.type_char('.');
        assert_eq!(s.input, completed, "the completion was made again");
    }

    /// `p`, `P`, `J` and `gJ` are changes `.` makes again, with the count they were made with or the
    /// one in front of it.
    #[test]
    fn the_repeat_key_puts_back_and_joins_again() {
        assert_eq!(edited("one\ntwo", 0, "yyp."), "one\none\none\ntwo");
        assert_eq!(edited("one\ntwo", 0, "yyP."), "one\none\none\ntwo");
        assert_eq!(edited("ab", 0, "ylP."), "aaab");
        assert_eq!(
            edited("one\ntwo", 0, "yy2p."),
            "one\none\none\none\none\ntwo"
        );
        assert_eq!(edited("one\ntwo", 0, "yyp2."), "one\none\none\none\ntwo");
        assert_eq!(edited("a\nb\nc\nd", 0, "J."), "a b c\nd");
        assert_eq!(edited("a\nb\nc\nd\ne\nf", 0, "3J."), "a b c d e\nf");
        assert_eq!(edited("a\nb\nc", 0, "gJ."), "abc");
    }

    /// Undo goes back a change at a time, as far back as vim's does, so `x` pressed twice comes back
    /// with two presses of `u`, and a count says how many.
    #[test]
    fn undo_goes_back_a_change_at_a_time() {
        assert_eq!(edited("abc", 0, "xxu"), "bc");
        assert_eq!(edited("abc", 0, "xxuu"), "abc");
        assert_eq!(edited("abcd", 0, "x..uu"), "bcd");
        assert_eq!(edited("abcd", 0, "x..uuu"), "abcd");
        assert_eq!(edited("abcd", 0, "x..2u"), "bcd");
        assert_eq!(edited("abcd", 0, "x..9u"), "abcd");
    }

    /// The oldest change goes once a thousand are kept, so what holds the steps is bounded: a
    /// thousand copies of a prompt rather than one for every key pressed in a session.
    #[test]
    fn undo_goes_back_a_thousand_changes_and_no_further() {
        let mut s = normal(&format!("{}b", "a".repeat(UNDO_DEPTH + 1)), 0);
        for _ in 0..=UNDO_DEPTH {
            s.type_char('x');
        }
        assert_eq!(s.input, "b");
        for _ in 0..=UNDO_DEPTH {
            s.type_char('u');
        }
        assert_eq!(s.input, format!("{}b", "a".repeat(UNDO_DEPTH)));
    }

    /// A line that arrives whole starts with nothing to undo. The steps are copies of the line that
    /// was in the box, and `u` after a send would put back the prompt that had just gone. Choosing
    /// the style the box already has brings no line, and keeps them.
    #[test]
    fn a_line_that_arrives_whole_has_nothing_to_undo() {
        let mut s = keyed("one two", 0, "x");
        assert!(s.submit().is_some());
        s.type_char('u');
        assert_eq!(s.input, "");

        let mut s = keyed("one two", 0, "x");
        assert!(s.submit().is_some());
        s.recall_older();
        s.enter_vi_normal();
        s.type_char('u');
        assert_eq!(s.input, "ne two");

        let mut s = keyed("one two", 0, "x");
        s.clear_input();
        s.type_char('u');
        assert_eq!(s.input, "", "the step outlived clearing the line");

        let mut s = keyed("one two", 0, "x");
        assert!(s.stash());
        s.type_char('u');
        assert_eq!(s.input, "", "the step outlived putting the line away");
        assert!(s.stash());
        s.type_char('u');
        assert_eq!(
            s.input, "ne two",
            "the step outlived bringing the line back"
        );

        let mut s = keyed("one two", 0, "x");
        s.take_edited("from the editor");
        s.type_char('u');
        assert_eq!(s.input, "from the editor");

        let mut s = keyed("one two", 0, "x");
        s.choose_editing(crate::vim::Editing::Ordinary);
        s.choose_editing(crate::vim::Editing::Vi);
        s.enter_vi_normal();
        s.type_char('u');
        assert_eq!(s.input, "ne two", "the step outlived a change of style");

        let mut s = keyed("one two", 0, "x");
        s.choose_editing(crate::vim::Editing::Vi);
        s.enter_vi_normal();
        s.type_char('u');
        assert_eq!(s.input, "one two", "choosing vi again dropped the step");
    }

    /// `.` on a recalled prompt makes it the person's own line, as typing on it would. Left
    /// browsing, the next `j` would walk away from the change and lose it.
    #[test]
    fn a_repeat_on_a_recalled_prompt_stops_browsing_history() {
        let mut s = keyed("one", 0, "AX\x1b");
        s.history.push("an older prompt".to_string(), None);
        s.recall_older();
        assert!(s.history.is_browsing());

        s.type_char('.');
        assert_eq!(s.input, "an older promptX");
        assert!(!s.history.is_browsing(), "still browsing after a repeat");
    }

    /// One INSERT session is one change, so one `u` takes back everything typed in it, and the row
    /// `o` opened with it. A session that left the line as it was is no change, an opening with
    /// nothing typed or a `c` that typed back what it took, and the one before it can still be
    /// taken back.
    #[test]
    fn an_insert_session_is_one_change_to_undo() {
        assert_eq!(keyed("one", 0, "ihello\x1bu").input, "one");
        assert_eq!(keyed("one", 0, "ofoo\rbar\x1bu").input, "one");
        assert_eq!(keyed("one", 0, "xi\x1bu").input, "one");
        assert_eq!(keyed("one two", 0, "xcwne\x1bu").input, "one two");
        assert_eq!(keyed("one", 0, "Afoo\x1bxu").input, "onefoo");
        assert_eq!(keyed("one", 0, "Afoo\x1bxuu").input, "one");
        assert_eq!(keyed("one two", 0, "cwX\x1bw.uu").input, "one two");
    }

    /// The ordinary box has the undo stack vi already does, pushed before each edit.
    ///
    /// A run of typing is one step, folded into one the way an INSERT session folds vi's.
    #[test]
    fn a_typing_run_in_the_ordinary_box_is_one_change_to_undo() {
        let mut s = session();
        for c in "hello".chars() {
            s.type_char(c);
        }
        assert!(s.undo_last_change());
        assert_eq!(s.input, "");
        assert!(!s.undo_last_change(), "a run is one step, not five");
    }

    /// Ctrl-U takes the line back to its start; undo puts the line and the caret back as they
    /// stood before the press.
    #[test]
    fn ctrl_u_then_undo_restores_the_line_and_caret_in_the_ordinary_box() {
        let mut s = session();
        for c in "one two".chars() {
            s.type_char(c);
        }
        let caret = s.caret();
        s.delete_to_line_start();
        assert_eq!(s.input, "");

        assert!(s.undo_last_change());
        assert_eq!(s.input, "one two");
        assert_eq!(s.caret(), caret);
    }

    /// Sending the line clears what there was to undo, the way choosing a style or a line arriving
    /// whole already does for vi: the undo chord after a send must not put back a prompt that has
    /// already gone.
    #[test]
    fn undo_after_a_send_has_nothing_to_restore_in_the_ordinary_box() {
        let mut s = session();
        for c in "one two".chars() {
            s.type_char(c);
        }
        assert!(s.submit().is_some());
        assert!(!s.undo_last_change());
        assert_eq!(s.input, "");

        s.type_char('x');
        assert!(s.undo_last_change());
        assert_eq!(
            s.input, "",
            "typing after the send opened no step of its own"
        );
    }

    /// Clearing the line, the way Escape does, leaves nothing to undo either: a step taken of a
    /// line that has gone is a step `u` after it would put back by mistake.
    #[test]
    fn undo_after_clearing_has_nothing_to_restore_in_the_ordinary_box() {
        let mut s = session();
        for c in "one two".chars() {
            s.type_char(c);
        }
        s.clear_input();
        assert_eq!(s.input, "");
        assert!(
            !s.undo_last_change(),
            "clearing the line left a step to undo"
        );

        s.type_char('x');
        assert!(s.undo_last_change());
        assert_eq!(
            s.input, "",
            "typing after the clear opened no step of its own"
        );
    }

    /// Putting the line away and bringing it back both leave nothing to undo: a step is a copy of
    /// a line that stood in the box, and the stash is a line that has left it.
    #[test]
    fn undo_after_stashing_has_nothing_to_restore_in_the_ordinary_box() {
        let mut s = session();
        for c in "one two".chars() {
            s.type_char(c);
        }
        assert!(s.stash(), "putting the line away did nothing");
        assert_eq!(s.input, "");
        assert!(
            !s.undo_last_change(),
            "putting the line away left a step to undo"
        );

        assert!(s.stash(), "bringing the line back did nothing");
        assert_eq!(s.input, "one two");
        assert!(
            !s.undo_last_change(),
            "bringing the line back left a step to undo"
        );
        assert_eq!(s.input, "one two");

        s.type_char('x');
        assert!(s.undo_last_change());
        assert_eq!(
            s.input, "one two",
            "typing after the stash round-trip opened no step of its own"
        );
    }

    /// Switching to the other style and back leaves nothing to undo, the way INPUT-28 already says
    /// for vi: a step taken under one style answers to keys the other does not press.
    #[test]
    fn undo_after_a_style_switch_has_nothing_to_restore_in_the_ordinary_box() {
        let mut s = session();
        for c in "one two".chars() {
            s.type_char(c);
        }
        s.choose_editing(crate::vim::Editing::Vi);
        s.choose_editing(crate::vim::Editing::Ordinary);
        assert!(!s.undo_last_change(), "switching style left a step to undo");

        s.type_char('x');
        assert!(s.undo_last_change());
        assert_eq!(
            s.input, "one two",
            "typing after the switch opened no step of its own"
        );
    }

    /// Recalling an earlier prompt is a line arriving whole, the way a send, a clear or a stash
    /// is, so it leaves nothing to undo either.
    #[test]
    fn undo_after_recalling_history_has_nothing_to_restore_in_the_ordinary_box() {
        let mut s = session();
        for c in "sent before".chars() {
            s.type_char(c);
        }
        assert!(s.submit().is_some());

        s.recall_older();
        assert_eq!(s.input, "sent before");
        assert!(
            !s.undo_last_change(),
            "recalling a prompt left a step to undo"
        );

        s.type_char('x');
        assert!(s.undo_last_change());
        assert_eq!(
            s.input, "sent before",
            "typing after the recall opened no step of its own"
        );
    }

    /// A marker is kept behind an edit the same as the text around it, so deleting one and undoing
    /// the delete puts the marker, and the attachment it still names, back.
    #[test]
    fn undo_brings_back_a_deleted_marker_with_its_attachment() {
        let mut s = session();
        for c in "abc".chars() {
            s.type_char(c);
        }
        s.attach(picture(b"pixels"));
        for c in "xyz".chars() {
            s.type_char(c);
        }
        for _ in 0.."xyz".len() + 1 {
            s.move_left();
        }
        s.backspace();
        assert_eq!(s.input, "abcxyz");
        assert!(
            s.pasted_named(&s.input).is_empty(),
            "the marker was still there to delete"
        );

        assert!(s.undo_last_change());
        assert_eq!(s.input, "abc[Image #1]xyz");
        assert_eq!(
            s.pasted_named(&s.input).len(),
            1,
            "the picture did not come back with its marker"
        );
    }

    /// Undoing a run closes it, so the next run opens a step of its own rather than finding one
    /// still marked open from before the undo and sharing it, which would leave the second run
    /// with no step on the stack to put back at all.
    #[test]
    fn a_second_typing_run_after_undo_opens_its_own_step() {
        let mut s = session();
        for c in "hello".chars() {
            s.type_char(c);
        }
        assert!(s.undo_last_change());
        assert_eq!(s.input, "");

        for c in "abc".chars() {
            s.type_char(c);
        }
        assert!(s.undo_last_change());
        assert_eq!(s.input, "", "the second run opened no step of its own");
    }

    /// A yank closes whatever run was open the same way a delete or a paste does, so typing after
    /// one opens a step of its own rather than finding the run from before the yank still marked
    /// open and sharing it.
    #[test]
    fn typing_after_a_yank_opens_its_own_run() {
        let mut s = session();
        for c in "one".chars() {
            s.type_char(c);
        }
        s.register = Some(Yanked {
            text: "X".to_string(),
            lines: false,
        });
        s.yank();
        assert_eq!(s.input, "oneX");

        for c in "yz".chars() {
            s.type_char(c);
        }
        assert_eq!(s.input, "oneXyz");

        assert!(s.undo_last_change());
        assert_eq!(
            s.input, "oneX",
            "typing after the yank opened no step of its own"
        );
    }

    /// The register yanked at the start of the line and then put over a selection made at `at`,
    /// with the line and the caret that leaves.
    fn put_over(line: &str, yank: &str, at: usize, keys: &str) -> (String, usize) {
        let mut s = normal(line, 0);
        for c in yank.chars().chain(keys.chars()) {
            if c == '|' {
                s.caret = at;
                continue;
            }
            s.type_char(c);
        }
        (s.input, s.caret)
    }

    /// `p` over a selection puts the register there and leaves what the selection held in the
    /// register, so two stretches trade places in two presses. `P` keeps the register, so one yank
    /// can go over several. The caret ends on the last character put, or on the first where they
    /// run over rows, and a count is how many copies. On the empty last row the selection holds
    /// nothing, and the register goes there all the same and keeps what it held.
    ///
    /// Every case here was measured against vim.
    #[test]
    fn putting_over_a_selection_replaces_it() {
        let put = |yank, keys| put_over("one two three", yank, 4, keys);
        assert_eq!(put("yiw", "|viwp"), ("one one three".to_string(), 6));
        assert_eq!(put("yiw", "|viwpp").0, "one onetwo three");
        assert_eq!(put("yiw", "|viwP"), ("one one three".to_string(), 6));
        assert_eq!(put("yiw", "|viwPp").0, "one oneone three");
        assert_eq!(put("yiw", "|v2p"), ("one oneonewo three".to_string(), 9));
        assert_eq!(put("yiw", "|viw2P").0, "one oneone three");

        let across = |keys| put_over("one\ntwo\nthree", "llvey", 8, keys);
        assert_eq!(across("|viwp"), ("one\ntwo\ne\ntwo".to_string(), 8));
        assert_eq!(across("|viw2p"), ("one\ntwo\ne\ntwoe\ntwo".to_string(), 8));

        assert_eq!(
            put_over("one\n", "yiw", 4, "|vp"),
            ("one\none".to_string(), 6)
        );
        assert_eq!(put_over("one\n", "yiw", 4, "|vpp").0, "one\noneone");
    }

    /// Rows stay rows. Over rows a stretch or rows replace them, a copy to a row, and over a stretch
    /// within a row they split it, so neither half of the line runs into them. What rows held goes
    /// into the register as rows. The caret ends on the first character of the first row put that
    /// is not a blank.
    ///
    /// Every case here was measured against vim.
    #[test]
    fn rows_put_over_a_selection_stay_rows() {
        let put = |line, yank, keys| put_over(line, yank, 4, keys).0;
        assert_eq!(put("one\ntwo", "yy", "|Vp"), "one\none");
        assert_eq!(put("one\ntwo\nthree", "yy", "|V2p"), "one\none\none\nthree");
        assert_eq!(put("one\ntwo\nthree", "yiw", "|VGp"), "one\none");
        assert_eq!(put("one\ntwo", "yiw", "|V2p"), "one\none\none");
        assert_eq!(put("one\ntwo", "yiw", "|VpP"), "one\ntwo\none");
        assert_eq!(put("one\ntwo", "yiw", "|VPp"), "one\noonene");
        assert_eq!(put("one\ntwo", "yy", "|viwp"), "one\n\none\n");
        assert_eq!(put("one\ntwo", "yy", "|viw2p"), "one\n\none\none\n");
        assert_eq!(put("one\n\ntwo", "yy", "|vp"), "one\n\none\ntwo");
        assert_eq!(put("one\n", "yy", "|vp"), "one\n\none\n");
        assert_eq!(put("one\n", "yiw", "|Vp"), "one\none");
        assert_eq!(put_over("  one\ntwo", "yy", 6, "|Vp").1, 8);
        assert_eq!(put_over("  one\ntwo", "yy", 6, "|viwp").1, 9);
    }

    /// The keys that change case, which mean this only here: `u` in NORMAL mode undoes. The
    /// operators spelled after `g` are the same keys over a selection, which is already the stretch
    /// they would otherwise wait for, so `vgU` is `vU` as it is in vi.
    #[test]
    fn the_case_keys_act_on_the_selection() {
        assert_eq!(edited("one two", 0, "vl~"), "ONe two");
        assert_eq!(edited("one two", 0, "vlU"), "ONe two");
        assert_eq!(edited("ONE TWO", 0, "vlu"), "onE TWO");
        assert_eq!(edited("one two", 0, "vlg~"), "ONe two");
        assert_eq!(edited("one two", 0, "vlgU"), "ONe two");
        assert_eq!(edited("ONE TWO", 0, "vlgu"), "onE TWO");
        assert_eq!(
            edited("one two", 0, "vlgUx"),
            "Ne two",
            "the selection was left open"
        );
    }

    /// `o` puts the caret at the other end, which is how the end that is not being moved gets adjusted
    /// without starting the selection again.
    #[test]
    fn swapping_the_ends_moves_the_other_one() {
        assert_eq!(edited("one two three", 4, "vllold"), "one t three");
    }

    /// A motion extends the selection rather than moving a bare caret, and a text object selects rather
    /// than being acted on, so `vi(` shows the stretch `ci(` would have taken.
    #[test]
    fn a_motion_or_an_object_extends_the_selection() {
        assert_eq!(edited("one two", 0, "vwd"), "wo");
        assert_eq!(edited("one two", 0, "viwd"), " two");
        assert_eq!(edited("call(a, b) ok", 5, "vi(d"), "call() ok");
    }

    /// A count moves the end of the selection as far as it moves a bare caret, the motions there
    /// being the same motions: `v2e` reaches the end of the second word and `v2j` the row two below.
    ///
    /// Every case here was measured against vim.
    #[test]
    fn a_count_moves_the_end_of_the_selection() {
        assert_eq!(edited("one two", 0, "v3ld"), "two");
        assert_eq!(edited("one two", 0, "v2ed"), "");
        assert_eq!(edited("one\ntwo\nthree", 0, "v2jd"), "hree");
        assert_eq!(edited("one\ntwo\nthree", 0, "V2jd"), "");
    }

    /// One key both ways, read against the mode in force: the press that opens the mode closes it, so
    /// there is nothing to remember about which was which. The other of the two changes the kind rather
    /// than leaving, which is what somebody who pressed the wrong one wants.
    #[test]
    fn the_selection_key_opens_and_closes_and_changes_kind() {
        let mut s = normal("one\ntwo", 0);
        s.type_char('v');
        assert_eq!(s.vi_mode(), Some(crate::vim::Mode::Visual { lines: false }));

        s.type_char('V');
        assert_eq!(s.vi_mode(), Some(crate::vim::Mode::Visual { lines: true }));

        s.type_char('V');
        assert_eq!(s.vi_mode(), Some(crate::vim::Mode::Normal));
        assert_eq!(s.vi_selection(), None);
    }

    /// Escape abandons the selection, so what the next operator acts on is what the caret is on and
    /// never a stretch that is no longer drawn.
    #[test]
    fn escape_abandons_the_selection() {
        let mut s = normal("one two", 0);
        s.type_char('v');
        s.type_char('l');
        s.enter_vi_normal();

        assert_eq!(s.vi_selection(), None);
        assert_eq!(s.vi_mode(), Some(crate::vim::Mode::Normal));
        s.type_char('d');
        s.type_char('l');
        // The caret is where the selection left it, so `dl` from there takes one character. The stretch
        // that was abandoned would have taken two.
        assert_eq!(
            s.input, "oe two",
            "the abandoned selection was still acted on"
        );
    }

    /// One press on the box, named so the tables below read as the keys they stand for.
    type Press = fn(&mut Session);

    /// An edit of the line abandons the selection, the stretch it named having gone with the line it
    /// was marked on. VISUAL mode claims none of these keys, so every one of them reaches the box with
    /// a selection open: a stretch left standing would name characters that have moved or gone, and the
    /// draw that reads it on every frame would read the line outside its bounds and take the session
    /// down in raw mode.
    #[test]
    fn an_edit_of_the_line_abandons_the_selection() {
        let edits: [(&str, Press); 10] = [
            ("Backspace", |s| s.backspace()),
            ("Delete", |s| s.delete_forward()),
            ("Ctrl-W", |s| s.delete_word_before()),
            ("Ctrl-U", |s| s.delete_to_line_start()),
            ("Ctrl-K", |s| s.delete_to_line_end()),
            ("a paste", |s| s.paste("and more")),
            ("Alt-Enter", |s| s.type_newline()),
            ("stashing", |s| {
                s.stash();
            }),
            ("recall", |s| s.recall_older()),
            ("an edited line", |s| s.take_edited("hi")),
        ];

        for (key, edit) in edits {
            let mut s = normal("hello", 4);
            s.history.push("an older prompt".to_string(), None);
            s.type_char('v');
            s.type_char('h');
            assert!(s.vi_selection().is_some(), "{key}: nothing was marked out");

            edit(&mut s);

            assert_eq!(s.vi_selection(), None, "{key} left the selection standing");
            assert_eq!(
                s.vi_mode(),
                Some(crate::vim::Mode::Normal),
                "{key} left VISUAL mode open with nothing marked out"
            );
        }
    }

    /// A press that deletes nothing leaves the selection standing. The stretch is still exactly the
    /// one that was marked out, and a key that closed it would be doing something visible while doing
    /// nothing at all to the line it was pressed over.
    #[test]
    fn a_press_that_changes_nothing_leaves_the_selection() {
        let presses: [(&str, &str, usize, Press); 7] = [
            ("Backspace at the start of the line", "hello", 0, |s| {
                s.backspace()
            }),
            ("Ctrl-U at the start of the line", "hello", 0, |s| {
                s.delete_to_line_start()
            }),
            ("Ctrl-K at the end of the line", "a\nb", 1, |s| {
                s.delete_to_line_end()
            }),
            ("Ctrl-W at the start of the line", "hello", 0, |s| {
                s.delete_word_before()
            }),
            ("stashing an empty line with nothing put away", "", 0, |s| {
                s.stash();
            }),
            ("p with nothing yanked", "hello", 0, |s| s.type_char('p')),
            ("P with nothing yanked", "hello", 0, |s| s.type_char('P')),
        ];

        for (press, line, at, press_it) in presses {
            let mut s = normal(line, at);
            s.type_char('v');
            let marked = s.vi_selection();

            press_it(&mut s);

            assert_eq!(s.input, line, "{press} changed the line");
            assert_eq!(s.vi_selection(), marked, "{press} closed the selection");
        }
    }

    /// The keys VISUAL mode maps that are not operators change the line as much as an operator does,
    /// and nothing else ends the selection for them: `J` shortens it by the newline and the blanks the
    /// line below was indented with, and `p` and `P` put the register where the selection was.
    #[test]
    fn a_visual_key_that_changes_the_line_abandons_the_selection() {
        for key in ['J', 'p', 'P'] {
            let mut s = normal("one\n  two", 0);
            // Yanked before the selection is opened, so `p` has something to put back, and a
            // character other than the one selected, so the put changes the line. Yanking the
            // selection would end it, that being what an operator does and these keys not being
            // operators.
            s.type_char('y');
            s.type_char('l');
            s.caret = 1;
            s.type_char('v');
            s.type_char(key);

            assert_ne!(s.input, "one\n  two", "{key} changed nothing");
            assert_eq!(s.vi_selection(), None, "{key} left the selection standing");
            assert_eq!(
                s.vi_mode(),
                Some(crate::vim::Mode::Normal),
                "{key} left VISUAL mode open with nothing marked out"
            );
        }
    }

    /// The style is chosen away from the box, so the selection goes with the mode that showed it. The
    /// ordinary box has no key that could act on a stretch and no mode to draw for it, and one left
    /// standing is a reversed run of characters nothing in front of the person accounts for.
    #[test]
    fn choosing_a_style_of_editing_abandons_the_selection() {
        for editing in crate::vim::Editing::ALL {
            let mut s = normal("hello", 2);
            s.type_char('v');
            s.type_char('l');

            s.choose_editing(editing);

            assert_eq!(
                s.vi_selection(),
                None,
                "{editing:?} left the selection standing"
            );
            // The anchor itself, not only the stretch read off it: the field is what says whether
            // VISUAL mode has anything marked out, and the letters are read from one table or the
            // other by asking it.
            assert_eq!(s.anchor, None, "{editing:?} kept the anchor");
        }
    }

    /// The stretch is read off the line as it stands rather than trusted to be within it. Nothing
    /// reachable leaves a stale anchor behind, but the draw reads this on every frame and there is no
    /// panic hook: an offset past the end, or inside a character a shorter line left split, would take
    /// the terminal down in raw mode rather than draw a frame.
    #[test]
    fn the_selection_is_read_off_the_line_as_it_stands() {
        for kind in ['v', 'V'] {
            // Where a longer line stood: past the end of this one, and inside the second character
            // of a line whose characters are two bytes wide.
            for (line, stale) in [("hi", 9), ("éé", 3)] {
                let mut s = normal(line, 0);
                s.type_char(kind);
                s.anchor = Some(stale);

                let (from, to) = s.vi_selection().expect("VISUAL mode marked nothing out");
                assert!(
                    from <= to && to <= s.input.len(),
                    "{kind} over {line:?} read {from}..{to} off a line of {} bytes",
                    s.input.len()
                );
                // Panics rather than fails where either end is not one of the line's own boundaries,
                // which is what the draw does with what it is given.
                let _ = &s.input[from..to];
            }
        }
    }

    /// Every operator ends the selection, the stretch having been acted on. One left standing would be
    /// acted on again by the next press for reasons nothing on the screen explains.
    #[test]
    fn an_operator_ends_the_selection() {
        for keys in ["d", "y", "x", ">", "~", "rz", "D", "Y"] {
            let mut s = normal("one two", 0);
            s.type_char('v');
            s.type_char('l');
            for c in keys.chars() {
                s.type_char(c);
            }
            assert_eq!(s.vi_selection(), None, "{keys} left the selection standing");
            assert_eq!(
                s.vi_mode(),
                Some(crate::vim::Mode::Normal),
                "{keys} left VISUAL mode open"
            );
        }
    }

    /// A marker is not a run of characters to overwrite, so a selection holding one is left alone rather
    /// than turned into a row of the same letter where a picture was. Refused whole: replacing the text
    /// either side and leaving the marker would be a line nobody could read.
    #[test]
    fn replacing_a_selection_holding_a_marker_leaves_it_alone() {
        let mut s = vi();
        for c in "look ".chars() {
            s.type_char(c);
        }
        s.attach(picture(b"pixels"));
        let before = s.input.clone();
        s.enter_vi_normal();
        s.caret = 0;

        s.type_char('v');
        s.type_char('$');
        s.type_char('r');
        s.type_char('z');

        assert_eq!(
            s.input, before,
            "a marker was overwritten character by character"
        );
    }

    /// A marker is one thing, so an operator takes the whole of it or none: half a marker stands for
    /// nothing, and text that still reads as an attachment over something no longer attached is the
    /// failure this rules out. It holds because a stretch is measured between positions the caret could
    /// rest at, and none of those is inside a marker.
    #[test]
    fn an_operator_takes_a_marker_whole() {
        for keys in ["x", "dw", "d$", "D", "dl"] {
            let mut s = vi();
            for c in "look at ".chars() {
                s.type_char(c);
            }
            s.attach(picture(b"pixels"));
            for c in " and say".chars() {
                s.type_char(c);
            }
            let opens = s.input.find('[').expect("the marker is in the line");
            s.enter_vi_normal();
            s.caret = opens;

            for c in keys.chars() {
                s.type_char(c);
            }

            assert!(
                !s.input.contains('[') && !s.input.contains(']'),
                "{keys} left half a marker: {:?}",
                s.input
            );
        }
    }

    /// A deleted marker takes the attachment off, which is what a marker is for: it is the only thing
    /// the person can see to delete, and a picture still attached to a line that no longer names it
    /// would go with the prompt unseen.
    #[test]
    fn an_operator_that_takes_a_marker_takes_the_attachment_with_it() {
        let mut s = vi();
        s.attach(picture(b"pixels"));
        assert_eq!(s.pasted_named(&s.input).len(), 1);
        s.enter_vi_normal();
        s.caret = 0;

        s.type_char('x');

        assert!(
            s.pasted_named(&s.input).is_empty(),
            "the picture is still named by a line that has no marker"
        );
    }

    /// A session in NORMAL mode over `Look `, a marker and ` Now`, with the caret at the start and
    /// the marker as it was written.
    fn around_a_marker() -> (Session, String) {
        let mut s = vi();
        for c in "Look ".chars() {
            s.type_char(c);
        }
        s.attach(picture(b"pixels"));
        let marker = s.input["Look ".len()..].to_string();
        for c in " Now".chars() {
            s.type_char(c);
        }
        s.enter_vi_normal();
        s.caret = 0;
        (s, marker)
    }

    /// A case change goes around a marker rather than through it. A marker is found by its text, so
    /// one raised to `[IMAGE #1]` names no picture, and the picture would be left off the prompt
    /// while the line still read as though it carried one. Every key that changes case over the
    /// line, in NORMAL mode and over a selection.
    #[test]
    fn a_case_change_leaves_a_marker_naming_its_picture() {
        for keys in [
            "gUU", "guu", "g~~", "gUgU", "10~", "v$U", "v$u", "v$~", "v$gU",
        ] {
            let (mut s, marker) = around_a_marker();
            let before = s.input.clone();

            for c in keys.chars() {
                s.type_char(c);
            }

            assert_ne!(s.input, before, "{keys} changed nothing");
            assert!(
                s.input.contains(&marker),
                "{keys} rewrote the marker: {:?}",
                s.input
            );
            assert_eq!(
                s.pasted_named(&s.input).len(),
                1,
                "{keys} left the picture named by nothing"
            );
        }
    }

    /// `r` over a marker is refused, as it is over a selection holding one: a marker is not
    /// characters to overwrite, and a row of `x` where a picture was is a line nobody can read.
    #[test]
    fn replacing_characters_across_a_marker_leaves_the_line_alone() {
        let (mut s, marker) = around_a_marker();
        s.caret = "Look ".len();
        let before = s.input.clone();
        s.type_char('r');
        s.type_char('x');
        assert_eq!(s.input, before, "the marker was overwritten");

        let (mut s, _) = around_a_marker();
        for c in "9rx".chars() {
            s.type_char(c);
        }
        assert_eq!(s.input, before, "a counted r ran over the marker");
        assert_eq!(
            s.pasted_named(&s.input).len(),
            1,
            "{marker} lost its picture"
        );
    }

    /// `r` makes the character under the caret the next key typed, and a count is how many
    /// characters from there, left with the caret on the last of them, which is where vim leaves it.
    /// The key after `r` is the character whatever it is, so `r3` puts a `3` there rather than
    /// reading a count, and `rr` an `r`. `gr` is the same key, as it is in vim.
    #[test]
    fn r_replaces_as_many_characters_as_the_count_says() {
        assert_eq!(edited("hello world", 0, "rx"), "xello world");
        assert_eq!(after("hello world", 0, "rx"), 0);
        assert_eq!(edited("hello world", 0, "3rx"), "xxxlo world");
        assert_eq!(after("hello world", 0, "3rx"), 2);
        assert_eq!(edited("hello world", 0, "3grx"), "xxxlo world");
        assert_eq!(after("hello world", 0, "3grx"), 2);
        assert_eq!(edited("hello world", 0, "r3"), "3ello world");
        assert_eq!(edited("hello world", 0, "rr"), "rello world");
        assert_eq!(edited("héllo", 1, "rx"), "hxllo");
        assert_eq!(edited("hello", 0, "3ré"), "ééélo");
        assert_eq!(
            after("hello", 0, "3ré"),
            4,
            "the caret is not on the last é"
        );
    }

    /// All of the characters asked for or none, which is vim's rule: `5rx` with two left on the line
    /// is a count nobody meant, and replacing the two would be a guess at what they did mean. The
    /// newline is not a character to replace, so a count does not reach the line below, and an
    /// empty line has nothing under the caret to replace.
    #[test]
    fn r_with_fewer_characters_left_than_its_count_changes_nothing() {
        assert_eq!(edited("hello world", 9, "5rx"), "hello world");
        assert_eq!(edited("hello world", 9, "2rx"), "hello worxx");
        assert_eq!(edited("ab\ncd", 0, "3rx"), "ab\ncd");
        assert_eq!(edited("ab\ncd", 0, "2rx"), "xx\ncd");
        assert_eq!(edited("ab\n\ncd", 3, "rx"), "ab\n\ncd");
    }

    /// `r` is one change, so one undo puts every character back, and `.` replaces as many again from
    /// the caret, or as many as a count in front of it says.
    #[test]
    fn r_is_one_change_to_undo_and_to_repeat() {
        assert_eq!(edited("hello world", 0, "3rxu"), "hello world");
        assert_eq!(edited("hello world", 0, "3rx."), "xxxxx world");
        assert_eq!(after("hello world", 0, "3rx."), 4);
        assert_eq!(edited("hello world", 0, "3rx2."), "xxxxo world");
    }

    /// A session in NORMAL mode over `line` after `keys`, with Escape written `\x1b`, Backspace
    /// `\x7f` and Enter `\r`: the three keys that reach the box as something other than a character.
    fn keyed(line: &str, at: usize, keys: &str) -> Session {
        let mut s = normal(line, at);
        for c in keys.chars() {
            match c {
                '\x1b' => {
                    s.enter_vi_normal();
                }
                '\x7f' => s.backspace(),
                '\r' => s.type_newline(),
                c => s.type_char(c),
            }
        }
        s
    }

    /// `R` types over the line: each character takes the place of the one under the caret, and the
    /// letters that are instructions in NORMAL mode are typed like any other, until Escape. An `R`
    /// read as the prefix it was before, waiting for one key, would have left `dw` to delete a word.
    #[test]
    fn capital_r_types_each_character_in_place_of_the_one_under_the_caret() {
        let s = keyed("one two", 0, "Rxy");
        assert_eq!(s.input, "xye two");
        assert_eq!(s.caret, 2);
        assert_eq!(s.vi_mode(), Some(crate::vim::Mode::Replace));

        assert_eq!(keyed("one two", 0, "Rdw").input, "dwe two");

        let s = keyed("one two", 0, "Rxy\x1b");
        assert_eq!(s.vi_mode(), Some(crate::vim::Mode::Normal));
        assert_eq!(s.input, "xye two");
    }

    /// Past the end of a row there is nothing left to type over, so what is typed there is added,
    /// and the newline stays where it was rather than being typed over and joining the rows.
    #[test]
    fn capital_r_past_the_end_of_a_row_adds_to_it() {
        assert_eq!(keyed("one\ntwo", 2, "Rxyz").input, "onxyz\ntwo");
        assert_eq!(keyed("ab", 1, "Rxyz").input, "axyz");
    }

    /// A new line in REPLACE mode, Shift-Enter's, breaks the row and types over nothing, which is what
    /// Enter does in vim: a newline taking the place of a letter would lose the letter with nothing on
    /// the screen to say so. It is still one of the characters typed over the line, so Backspace takes
    /// it back with the rest.
    #[test]
    fn a_new_line_while_typing_over_breaks_the_row_without_taking_a_character() {
        assert_eq!(keyed("one two", 0, "Rx\ry").input, "x\nye two");
        assert_eq!(keyed("one two", 0, "Rx\ry\x7f\x7f\x7f").input, "one two");
    }

    /// A marker is not characters to type over, for the reason `r` refuses one: a letter where part
    /// of `[Image #1]` was names no picture. What is typed at a marker goes in beside it.
    #[test]
    fn typing_over_a_marker_goes_in_beside_it() {
        let (mut s, marker) = around_a_marker();
        s.caret = "Look ".len();
        for c in "Rxy".chars() {
            s.type_char(c);
        }
        assert_eq!(s.input, format!("Look xy{marker} Now"));
        assert_eq!(
            s.pasted_named(&s.input).len(),
            1,
            "{marker} lost its picture"
        );
    }

    /// Backspace in REPLACE mode puts back the character each typed one took the place of, and takes
    /// away one that took the place of nothing. What was there before the `R`, what an earlier `R`
    /// typed, and what is behind a caret moved off the end of the typing, it steps over rather than
    /// deletes, as vim does: an ordinary backspace there would eat the line somebody only meant to
    /// type over.
    #[test]
    fn backspace_while_typing_over_puts_back_what_was_there() {
        assert_eq!(keyed("one two", 4, "Rxy\x7f").input, "one xwo");
        let s = keyed("one two", 4, "Rxy\x7f\x7f\x7f");
        assert_eq!(s.input, "one two");
        assert_eq!(s.caret, 3);

        assert_eq!(keyed("one", 2, "Rxyz\x7f\x7f").input, "onx");
        assert_eq!(keyed("one", 2, "Rxyz\x7f\x7f\x7f").input, "one");
        assert_eq!(keyed("one two", 0, "Rx\x1bRy\x7f\x7f").input, "xne two");

        let mut s = keyed("one two", 4, "Rxy");
        s.move_left();
        s.backspace();
        assert_eq!(s.input, "one xyo");
        assert_eq!(s.caret, 4);
    }

    /// Everything typed from `R` to Escape is one change, so one `u` puts the line back as it stood
    /// before the `R`, newlines and all. An `R` left with nothing typed is no change, and the one
    /// before it can still be taken back. `.` repeats none of it, and not the change before it either,
    /// which here is the `x`.
    #[test]
    fn typing_over_is_one_change_to_undo_and_none_to_repeat() {
        assert_eq!(keyed("one two", 0, "Rxy\x1bu").input, "one two");
        assert_eq!(keyed("one two", 0, "Rx\ry\x1bu").input, "one two");
        assert_eq!(keyed("one two", 0, "xR\x1bu").input, "one two");
        assert_eq!(keyed("one two", 0, "xRa\x1b.").input, "ae two");
    }

    /// What is typed over a line that arrived whole is a change of its own. Continuing the change
    /// begun on the line before it, `u` would put back a prompt that had already been sent.
    #[test]
    fn typing_over_a_line_that_arrived_whole_is_a_change_of_its_own() {
        let mut s = keyed("one", 0, "Rx");
        assert!(s.submit().is_some());
        assert_eq!(s.vi_mode(), Some(crate::vim::Mode::Replace));
        for c in "new\x1bu".chars() {
            match c {
                '\x1b' => {
                    s.enter_vi_normal();
                }
                c => s.type_char(c),
            }
        }
        assert_eq!(s.input, "");
    }

    /// A count in front of `R` is spent on it: the typing goes in once, and the count does not wait
    /// for the instruction after Escape.
    #[test]
    fn a_count_in_front_of_capital_r_is_spent() {
        assert_eq!(keyed("one two", 0, "3Rxy\x1b").input, "xye two");
        assert_eq!(keyed("one two", 0, "3Rx\x1bx").input, "xe two");
    }

    /// Ctrl-W and Ctrl-U in REPLACE mode are Backspace as far as the start of the word and of the
    /// row, as they are in vim: what was typed goes, what it took the place of comes back, and the
    /// line from before the `R` is stepped over rather than deleted.
    #[test]
    fn the_keys_that_delete_backwards_take_back_what_was_typed_over() {
        let mut s = keyed("one two", 4, "Rxy");
        s.delete_word_before();
        assert_eq!(s.input, "one two");
        assert_eq!(s.caret, 4);

        let mut s = keyed("one two", 4, "Rxy");
        s.delete_to_line_start();
        assert_eq!(s.input, "one two");
        assert_eq!(s.caret, 0);

        let mut s = keyed("one\ntwo", 5, "Rx");
        s.delete_to_line_start();
        assert_eq!(s.input, "one\ntwo");
        assert_eq!(s.caret, 4);
        assert_eq!(s.vi_mode(), Some(crate::vim::Mode::Replace));
    }

    /// `gv` marks out the last selection again, of the same kind and with the caret at the same end,
    /// however it was left: by Escape, by its own key, or by an operator acting on it.
    #[test]
    fn gv_marks_out_the_last_selection_again() {
        let chars = keyed("one two three", 4, "vl");
        for leave in ["\x1b", "v", "y"] {
            let s = keyed("one two three", 4, &format!("vl{leave}0gv"));
            assert_eq!(s.vi_selection(), chars.vi_selection(), "vl{leave}");
            assert_eq!(s.caret, chars.caret, "vl{leave}");
            assert_eq!(s.vi_mode(), chars.vi_mode(), "vl{leave}");
        }

        let rows = keyed("one\ntwo\nthree", 0, "V1j");
        let s = keyed("one\ntwo\nthree", 0, "V1j\x1b1jgv");
        assert_eq!(s.vi_selection(), rows.vi_selection());
        assert_eq!(s.vi_mode(), Some(crate::vim::Mode::Visual { lines: true }));
    }

    /// The selection comes back by row and column, so after `V>` it is the same two rows, now
    /// shifted. Kept as offsets into the line, its far end would have been shifted back onto the
    /// first row and `gv` would mark out one.
    #[test]
    fn gv_after_a_shift_marks_out_the_rows_that_were_shifted() {
        let shifted = keyed("one\ntwo\nthree", 0, "V1j>");
        let rows = keyed(&shifted.input, 0, "V1j");
        assert_eq!(rows.vi_selection(), Some((0, "  one\n  two".len())));
        let s = keyed("one\ntwo\nthree", 0, "V1j>gv");
        assert_eq!(s.vi_selection(), rows.vi_selection());
    }

    /// The selection is kept as it stood before the key that ended it moved anything. `U` leaves the
    /// caret at the start of what it changed, so a selection read after it would come back as the
    /// one character there.
    #[test]
    fn gv_marks_out_the_selection_as_it_was_before_the_key_that_ended_it() {
        let changed = keyed("one two\nthree four", 2, "v1jU");
        assert_eq!(changed.input, "onE TWO\nTHRee four");
        let marked = keyed(&changed.input, 2, "v1j");
        let s = keyed("one two\nthree four", 2, "v1jUgv");
        assert_eq!(s.vi_selection(), marked.vi_selection());
        assert_eq!(s.caret, marked.caret);
    }

    /// `gv` with a selection on the screen trades it for the one before, so pressing it again comes
    /// back, which is what vim does.
    #[test]
    fn gv_in_visual_mode_trades_places_with_the_selection_before() {
        let first = keyed("one two three", 0, "vl");
        let second = keyed("one two three", 0, "vl\x1bwve");
        assert_ne!(first.vi_selection(), second.vi_selection());

        let s = keyed("one two three", 0, "vl\x1bwvegv");
        assert_eq!(s.vi_selection(), first.vi_selection());
        let s = keyed("one two three", 0, "vl\x1bwvegvgv");
        assert_eq!(s.vi_selection(), second.vi_selection());
    }

    /// With no selection made yet there is nothing to mark out again, so `gv` changes nothing rather
    /// than opening VISUAL mode over the one character the caret is on.
    #[test]
    fn gv_with_no_selection_made_yet_does_nothing() {
        let s = keyed("one two", 3, "gv");
        assert_eq!(s.vi_mode(), Some(crate::vim::Mode::Normal));
        assert_eq!(s.caret, 3);
        assert_eq!(s.vi_selection(), None);
    }

    /// A line that arrived whole, sent or put away, has none of the rows a selection was kept by, so
    /// no selection has ended on it and `gv` does nothing there.
    #[test]
    fn gv_on_a_line_that_arrived_whole_does_nothing() {
        let mut sent = keyed("one two", 0, "vl\x1b");
        assert!(sent.submit().is_some());
        let mut put_away = keyed("one two", 0, "vl\x1b");
        assert!(put_away.stash());
        for mut s in [sent, put_away] {
            for c in "ithree\x1bgv".chars() {
                match c {
                    '\x1b' => {
                        s.enter_vi_normal();
                    }
                    c => s.type_char(c),
                }
            }
            assert_eq!(s.input, "three");
            assert_eq!(s.vi_mode(), Some(crate::vim::Mode::Normal));
            assert_eq!(s.vi_selection(), None);
        }
    }

    /// A line that no longer reaches where the selection was has it come back as far along as the
    /// line goes, on a character, and never inside a marker, since there is no position there for
    /// the caret to rest on.
    #[test]
    fn gv_over_a_line_that_has_changed_comes_back_where_the_caret_can_rest() {
        let s = keyed("one two three", 8, "ve\x1b0wDgv");
        assert_eq!(s.input, "one ");
        assert_eq!(s.vi_selection(), keyed("one ", 3, "v").vi_selection());

        let mut s = keyed("abcdefghij", 6, "vl\x1b0i");
        s.attach(picture(b"pixels"));
        s.enter_vi_normal();
        s.type_char('g');
        s.type_char('v');
        let anchor = s.anchor.expect("gv opened no selection");
        for end in [anchor, s.caret] {
            assert_eq!(
                s.marker_at(end).map_or(end, |(start, _)| start),
                end,
                "an end of the selection is inside the marker in {:?}",
                s.input
            );
        }
    }

    /// Up taking back a queued prompt empties the box before writing the whole line back, so a
    /// selection open over it is let go of with both ends past what is left. They are read clamped
    /// to the line, where read as they stand they would index nothing and panic.
    #[test]
    fn taking_back_a_queued_prompt_with_a_selection_open_lets_go_of_it() {
        let mut s = vi();
        s.status = Status::Working;
        s.input = "first".to_string();
        assert!(s.queue());
        for c in "one two".chars() {
            s.type_char(c);
        }
        s.enter_vi_normal();
        for c in "0wv$".chars() {
            s.type_char(c);
        }
        assert!(s.vi_selection().is_some());

        assert!(s.unqueue());

        assert_eq!(s.input, "first\none two");
        assert_eq!(s.vi_mode(), Some(crate::vim::Mode::Normal));
    }

    /// `~` changes the case of the character under the caret and moves on, so pressing it again
    /// walks along the line. A count is how many characters, stopping at the end of the line with the
    /// caret on the last character rather than past it, and never reaching the line below.
    #[test]
    fn tilde_changes_the_case_under_the_caret_and_moves_on() {
        assert_eq!(edited("Hello World", 0, "~"), "hello World");
        assert_eq!(after("Hello World", 0, "~"), 1);
        assert_eq!(edited("abc", 0, "~~~"), "ABC");
        assert_eq!(edited("Hello World", 0, "3~"), "hELlo World");
        assert_eq!(after("Hello World", 0, "3~"), 3);
        assert_eq!(edited("Hello World", 6, "10~"), "Hello wORLD");
        assert_eq!(after("Hello World", 6, "10~"), 10);
        assert_eq!(after("ab", 1, "~"), 1);
        assert_eq!(edited("ab\ncd", 0, "5~"), "AB\ncd");
        assert_eq!(after("ab\ncd", 0, "5~"), 1);
    }

    /// A letter whose other case is a different number of bytes moves the end of what `~` changed, so
    /// the caret has to land after the changed text and not after the bytes that were there: `ı` is
    /// two bytes and `I` one, and a caret left where the old end was is on the wrong character.
    #[test]
    fn tilde_lands_after_a_letter_whose_other_case_is_shorter() {
        assert_eq!(edited("ıab", 0, "~"), "Iab");
        assert_eq!(after("ıab", 0, "~"), 1);
        assert_eq!(edited("ⱥab", 0, "~"), "Ⱥab");
        assert_eq!(after("ⱥab", 0, "~"), 2);
    }

    /// `~` is one change, so one undo puts every character back and `.` changes as many again from
    /// where it moved to, or as many as a count in front of it says.
    #[test]
    fn tilde_is_one_change_to_undo_and_to_repeat() {
        assert_eq!(edited("hello world", 0, "3~u"), "hello world");
        assert_eq!(edited("hello world", 0, "2~."), "HELLo world");
        assert_eq!(edited("hello world", 0, "2~3."), "HELLO world");
        assert_eq!(after("hello world", 0, "2~3."), 5);
    }

    /// `X` takes the character before the caret, which is `dh`: a count is how many, stopping at the
    /// start of the line and never taking the newline before it, and what it took goes into the
    /// register as `x` puts what it takes there.
    #[test]
    fn capital_x_deletes_the_characters_before_the_caret() {
        assert_eq!(edited("hello world", 5, "X"), "hell world");
        assert_eq!(after("hello world", 5, "X"), 4);
        assert_eq!(edited("hello world", 5, "3X"), "he world");
        assert_eq!(after("hello world", 5, "3X"), 2);
        assert_eq!(edited("hello world", 2, "10X"), "llo world");
        assert_eq!(edited("hello world", 0, "X"), "hello world");
        assert_eq!(edited("ab\ncd", 3, "X"), "ab\ncd");
        assert_eq!(edited("hello world", 5, "3Xp"), "he lloworld");
        assert_eq!(edited("hello world", 5, "X."), "hel world");
    }

    /// `gu`, `gU` and `g~` are operators, so they change the case of whatever stretch a motion or an
    /// object names, and leave the caret at its start, as a yank does. A count multiplies with the
    /// motion's as it does for `d`.
    #[test]
    fn the_case_operators_change_the_stretch_a_motion_names() {
        assert_eq!(edited("hello world", 2, "gUiw"), "HELLO world");
        assert_eq!(after("hello world", 2, "gUiw"), 0);
        assert_eq!(edited("hello world foo", 2, "gUw"), "heLLO world foo");
        assert_eq!(after("hello world foo", 2, "gUw"), 2);
        assert_eq!(edited("hello world foo", 8, "gUb"), "hello WOrld foo");
        assert_eq!(after("hello world foo", 8, "gUb"), 6);
        assert_eq!(edited("hello world", 3, "gU$"), "helLO WORLD");
        assert_eq!(edited("hello world", 3, "gU0"), "HELlo world");
        assert_eq!(edited("hello world", 0, "gUfo"), "HELLO world");
        assert_eq!(edited("hello world", 2, "2gUl"), "heLLo world");
        assert_eq!(edited("a b c d", 0, "gU3w"), "A B C d");
        assert_eq!(edited("HELLO WORLD", 0, "guiw"), "hello WORLD");
        assert_eq!(edited("Hello World", 0, "g~iw"), "hELLO World");
        assert_eq!(edited("Straße", 0, "gUiw"), "STRASSE");
    }

    /// Each case operator doubled is the line, and so is it spelled with its `g` again, which vi
    /// takes as well: `guu` and `gugu`. A count is how many lines, and the row keys take the row
    /// above or below with this one, as `dj` does.
    #[test]
    fn a_case_operator_doubled_is_the_line() {
        for keys in ["gUU", "gUgU"] {
            assert_eq!(
                edited("one\ntwo\nthree", 5, keys),
                "one\nTWO\nthree",
                "{keys}"
            );
            assert_eq!(after("one\ntwo\nthree", 5, keys), 4, "{keys}");
        }
        for keys in ["guu", "gugu"] {
            assert_eq!(edited("ONE\nTWO", 5, keys), "ONE\ntwo", "{keys}");
        }
        for keys in ["g~~", "g~g~"] {
            assert_eq!(edited("One\nTwo", 5, keys), "One\ntWO", "{keys}");
        }
        assert_eq!(edited("one\ntwo\nthree", 0, "3gUU"), "ONE\nTWO\nTHREE");
        assert_eq!(edited("one\ntwo\nthree", 0, "gUj"), "ONE\nTWO\nthree");
        assert_eq!(edited("one\ntwo\nthree", 5, "gUk"), "ONE\nTWO\nthree");
        assert_eq!(edited("one\ntwo\nthree", 0, "gUG"), "ONE\nTWO\nTHREE");
    }

    /// A case change is one change, so one undo puts the stretch back, and `.` changes the case of
    /// the same kind of stretch wherever the caret has gone.
    #[test]
    fn a_case_operator_is_one_change_to_undo_and_to_repeat() {
        assert_eq!(edited("hello world", 0, "gUiwu"), "hello world");
        assert_eq!(edited("hello world", 0, "gUiww."), "HELLO WORLD");
        assert_eq!(edited("one\ntwo", 0, "gUUG."), "ONE\nTWO");
    }

    /// Only a key that takes the stretch away or copies it fills the register, which is vi's rule. A
    /// replaced character, a case change and a shift leave what they acted on in the line, and a
    /// register they filled would lose the word somebody had yanked to put back. `x` is the control:
    /// it does fill the register, so the same keys with it put back what it took.
    #[test]
    fn a_key_that_leaves_the_stretch_in_the_line_leaves_the_register_alone() {
        assert_eq!(edited("one two", 0, "yiwx$p"), "ne twoo");
        for (keys, left) in [
            ("rx", "xne two"),
            ("~", "One two"),
            ("gUiw", "ONE two"),
            ("g~~", "ONE TWO"),
            ("guu", "one two"),
            (">>", "  one two"),
            ("vlU", "ONe two"),
            ("vlrx", "xxe two"),
        ] {
            assert_eq!(
                edited("one two", 0, &format!("yiw{keys}$p")),
                format!("{left}one"),
                "{keys} filled the register"
            );
        }
    }

    /// A stopped turn still occupies wall time when no request has completed.
    #[test]
    fn unanswered_turns_keep_the_session_clock_and_the_completed_breakdown() {
        for stopped in [false, true] {
            let mut session = Session::new("none");
            session.type_char('x');
            session.submit().unwrap();
            session.started = Some(Instant::now() - Duration::from_secs(2));
            session.progressed(bravebot_agent::Spent {
                timing: bravebot_agent::timing::Timing {
                    wall_ms: 999_999,
                    inference_ms: 31,
                    tools_ms: 13,
                    stalled_ms: 7,
                    file_wait_ms: 0,
                    ..Default::default()
                },
                ..Default::default()
            });
            if stopped {
                session.stopped(None);
            } else {
                session.fail(
                    "failed",
                    bravebot_agent::Ending::Failed(bravebot_agent::Diagnosis::of(
                        bravebot_agent::Category::Transport,
                    )),
                );
            }
            let timing = session.timing_total();
            assert!(timing.wall_ms >= 2_000);
            assert_ne!(timing.wall_ms, 999_999);
            assert_eq!(
                (timing.inference_ms, timing.tools_ms, timing.stalled_ms),
                (31, 13, 7)
            );
        }
    }
}
