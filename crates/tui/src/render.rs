//! Drawing the session.
//!
//! Untrusted content, whether model replies or tool output, is shown, but the interface makes its
//! provenance visible rather than presenting everything as equally authoritative. That is
//! the point of showing labels in the trail: a user can see which text the system trusted
//! and which it merely carried.
//!
//! The layout is deliberately quiet: the transcript has no frame so replies read as text
//! rather than as boxed output, and only the input keeps a border, since that is the one
//! place the cursor needs locating.

use bravebot_agent::diff::Change;
use bravebot_agent::report::{Activity, Landing, Reported, Returned, Shown};
use bravebot_i18n::t;
use ratatui::Frame;
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Paragraph};

use crate::colour_codes;
use crate::editor;
use crate::state::{Delegate, Laid, Session};
use crate::syntax;
use crate::theme;
use crate::wrap;

mod beneath;
mod export;
mod hint;
mod hover;
mod menu;
mod prompt;
mod scroller;
mod sessions_screen;
pub(crate) use sessions_screen::{
    status_in_words as session_status_in_words, status_word as session_status_word,
};
mod board;
mod transcript;
mod watching;

pub use self::export::{as_drawn_at, as_last_drawn, as_markdown, as_text};
pub(crate) use self::hint::{cache_hit_rate, context_reading, noted_at_the_right};
pub(crate) use self::transcript::{
    EntryLines, ReplyLines, Rows, links_of_the_latest_reply, opening_screen, place_top_of_view,
    plan_item_row, reply_as_text, rows_of, top_of_view,
};

use self::beneath::{
    first_waiting_row, fit_to_room, lines_beneath_the_box, offered_picks, queue_shown, queue_words,
};
use self::hint::{draw_hint, draw_line_beside_the_note};
use self::prompt::{draw_input, draw_status, input_height, status_height};
use self::scroller::draw_scroller;
use self::transcript::draw_transcript;
use self::watching::draw_watching;

#[cfg(test)]
use self::beneath::{PointerKeys, entry_lines, shortcut_lines, shortcuts, stashed_lines};
#[cfg(test)]
use self::hint::{COMPACTED_CONTEXT, SHORTCUTS_HINT, UNMEASURED_CONTEXT, loop_part};
#[cfg(test)]
use self::prompt::input_text_width;
#[cfg(test)]
use self::scroller::needle_that_fits;
#[cfg(test)]
use self::transcript::{counted, lay_out, transcript_lines};
#[cfg(test)]
use self::watching::padded;
#[cfg(test)]
use crate::keybindings::Keybindings;
#[cfg(test)]
use crate::state::Status;
#[cfg(test)]
use ratatui::widgets::Wrap;

/// Marks a turn boundary in the transcript.
const TURN_MARKER: &str = "⏺";

/// Columns the transcript's own lead occupies before a reply's text.
///
/// A table is budgeted against what is left after it. Given the full width it would be two
/// columns too wide on every row, and the paragraph would soft-wrap the columns it just aligned.
const LEAD: usize = 2;
/// Marks a detail belonging to the entry above it.
const DETAIL_MARKER: &str = "⎿";
/// Joins the first task to the line above it, so the list reads as belonging to that turn.
const BRANCH_MARKER: &str = "└";

fn dim() -> Style {
    Style::default().fg(theme::muted())
}

/// The inks of a task's mark and of its text.
///
/// Tasks no longer outstanding are struck through and dimmed, which is what makes progress legible
/// at a glance: the eye finds the unstruck lines. A cancelled one is struck too, with its marker in
/// the muted colour rather than the success one, so dropped work does not read as finished work.
/// Shared by the plan under a turn and the plan `/todos` prints, so the two read alike.
fn task_inks(row: &bravebot_core::todo::Row) -> (Style, Style) {
    if row.status == bravebot_core::todo::Status::Cancelled {
        (dim(), dim().add_modifier(Modifier::CROSSED_OUT))
    } else if row.struck() {
        (
            Style::default().fg(theme::ok()),
            dim().add_modifier(Modifier::CROSSED_OUT),
        )
    } else if row.status == bravebot_core::todo::Status::Waiting {
        // Open on purpose: neither the ink and bold of work being done nor the dim of work nobody
        // is doing. Its own mark keeps it apart from both under `NO_COLOR`.
        (Style::default(), Style::default())
    } else {
        (
            Style::default().fg(theme::running()),
            Style::default().add_modifier(Modifier::BOLD),
        )
    }
}

/// Whether `row` is drawn hollow and dim: it is outstanding, no turn is running, and it is not
/// waiting, which is open on purpose and keeps its own mark whether or not a turn runs (PANEL-10).
fn drawn_left_open(row: &bravebot_core::todo::Row, left_open: bool) -> bool {
    left_open && !row.struck() && row.status != bravebot_core::todo::Status::Waiting
}

/// Draw a task list beneath whatever it belongs to.
///
/// The first row carries a branch so the block attaches to the line above rather than floating.
///
/// `left_open` is whether the list is drawn for a turn that has already ended: a row still
/// outstanding is then drawn hollow and dim rather than filled, running and bold, so it reads as
/// work nobody is doing rather than work the turn above it is still going through, the way the
/// panel draws the same row (PANEL-10).
fn todo_lines(todos: &[bravebot_core::todo::Row], left_open: bool) -> Vec<Line<'static>> {
    todos
        .iter()
        .enumerate()
        .map(|(index, row)| {
            let lead = if index == 0 {
                format!("  {BRANCH_MARKER} ")
            } else {
                "    ".to_string()
            };
            let (glyph, marker, text) = if drawn_left_open(row, left_open) {
                (crate::panel::LEFT_OPEN_MARKER, dim(), dim())
            } else {
                let (marker, text) = task_inks(row);
                (row.marker, marker, text)
            };
            Line::from(vec![
                Span::styled(lead, dim()),
                Span::styled(format!("{glyph} "), marker),
                Span::styled(row.content.clone(), text),
            ])
        })
        .collect()
}

fn status_word(status: bravebot_core::todo::Status) -> &'static str {
    use bravebot_core::todo::Status;
    match status {
        Status::Pending => t!(todos_status_pending),
        Status::Active => t!(todos_status_active),
        Status::Waiting => t!(todos_status_waiting),
        Status::Done => t!(todos_status_done),
        Status::Cancelled => t!(todos_status_cancelled),
    }
}

/// The columns every mark of a task takes, the hollow one a row left open has included.
const MARK_COLUMNS: usize = 1;

/// The columns of blank before the mark of a printed task.
const INDENT_COLUMNS: usize = 2;

/// The columns of blank between the mark of a printed task and its status word.
const SPACE_COLUMNS: usize = 1;

/// The columns of blank between the status word of a printed task and its text.
const GAP_COLUMNS: usize = 2;

/// The columns of the margin of a printed task that are not its status word.
pub(crate) const MARGIN_BESIDE_THE_STATUS: usize =
    INDENT_COLUMNS + MARK_COLUMNS + SPACE_COLUMNS + GAP_COLUMNS;

/// The columns a printed task's text keeps at the least, so that a character two columns wide
/// still fits a row.
const LEAST_TEXT_COLUMNS: usize = 2;

fn status_column() -> usize {
    use bravebot_core::todo::Status;
    [
        Status::Pending,
        Status::Active,
        Status::Waiting,
        Status::Done,
        Status::Cancelled,
    ]
    .into_iter()
    .map(|status| wrap::display_width(status_word(status)))
    .max()
    .unwrap_or(0)
}

/// The columns the margin of a printed plan takes at `width` (VIEW-37).
///
/// The indent, the mark, a space, the status column and the gap before the text. A width that would
/// leave the text fewer than [`LEAST_TEXT_COLUMNS`] shortens it, and it is never less than the
/// column the mark takes.
pub(crate) fn printed_margin(width: usize) -> usize {
    let whole = MARGIN_BESIDE_THE_STATUS + status_column();
    whole
        .min(width.saturating_sub(LEAST_TEXT_COLUMNS))
        .max(MARK_COLUMNS)
}

/// The margin of the first row of a printed task, `margin` columns wide: its mark and, where the
/// margin has room beyond the mark, the indent, the status in words and the gap.
///
/// A status word wider than the room the margin has for it is cut with an ellipsis. A margin with
/// room for a single column of it, which an ellipsis alone would fill, holds the mark and blanks.
fn first_margin(
    row: &bravebot_core::todo::Row,
    mark: Span<'static>,
    margin: usize,
) -> Vec<Span<'static>> {
    if margin <= MARGIN_BESIDE_THE_STATUS + 1 {
        return vec![mark, Span::raw(" ".repeat(margin - MARK_COLUMNS))];
    }
    let column = margin - MARGIN_BESIDE_THE_STATUS;
    let word = crate::status::cut(status_word(row.status), column);
    let padding = " ".repeat(column - wrap::display_width(&word));
    vec![
        Span::raw(" ".repeat(INDENT_COLUMNS)),
        mark,
        Span::raw(" ".repeat(SPACE_COLUMNS)),
        Span::styled(format!("{word}{padding}"), dim()),
        Span::raw(" ".repeat(GAP_COLUMNS)),
    ]
}

/// `text` with each character wider than `room` columns drawn as a replacement character, so that
/// no row built from it is wider than `room`. `text` has been through [`printable`].
fn fitting(text: &str, room: usize) -> String {
    let mut fitted = String::with_capacity(text.len());
    let mut at = 0;
    for (bytes, columns) in wrap::clusters(text) {
        if columns > room {
            fitted.push('\u{fffd}');
        } else {
            fitted.push_str(text.get(at..at + bytes).unwrap_or_default());
        }
        at += bytes;
    }
    fitted
}

/// The whole plan, as `/todos` and its key print it (VIEW-37): a mark and the status in words for
/// each task, then the task wrapped to `width`.
///
/// A row that is neither completed nor cancelled is drawn as work being done, as the plan under a
/// turn is, or, where `left_open` says no turn is running, hollow and dim as the panel draws it
/// (PANEL-10). The status word is the planner's either way.
///
/// The task is the planner's text, so it is laid out by [`marked_rows`] as the lines of a call's
/// result are: control characters are drawn as visible characters, and every row the task breaks
/// into begins with a margin drawn here. The first row's margin holds the mark and the status the
/// task carries and the others' are blank, so no task can draw a mark, a status or a margin of its
/// own.
///
/// No row is wider than `width`, so the transcript does not wrap one again and a continuation never
/// starts outside the margin. The margin is shortened to leave the text [`LEAST_TEXT_COLUMNS`]
/// (see [`printed_margin`]). Where `width` leaves the text a single column, a character that does
/// not fit it is drawn as a replacement character, and at a single column there is room for the
/// margin alone, so a task is drawn as its mark.
pub(crate) fn plan_lines(
    plan: &[bravebot_core::todo::Row],
    left_open: bool,
    width: usize,
) -> Vec<Line<'static>> {
    if plan.is_empty() {
        return Vec::new();
    }
    let margin = printed_margin(width);
    let room = width.saturating_sub(margin);
    plan.iter()
        .flat_map(|row| {
            let (glyph, mark_ink, text_ink) = if drawn_left_open(row, left_open) {
                (crate::panel::LEFT_OPEN_MARKER, dim(), dim())
            } else {
                let (mark_ink, text_ink) = task_inks(row);
                (row.marker, mark_ink, text_ink)
            };
            let first = first_margin(row, Span::styled(glyph, mark_ink), margin);
            if room == 0 {
                return vec![Line::from(first)];
            }
            let blank = Span::raw(" ".repeat(margin));
            let text = fitting(&printable(&row.content), room);
            let mut rows = marked_rows(&blank, &[Span::styled(text, text_ink)], width);
            if let Some(head) = rows.first_mut() {
                head.spans.splice(0..1, first);
            }
            rows
        })
        .collect()
}

/// How many diff lines a finished write shows before the rest is summarised away.
///
/// Enough to see what happened, not so much that a large edit pushes everything before it off
/// the screen. The approval prompt showed the whole thing; this is the record afterwards.
const MAX_DIFF_LINES: usize = 12;

/// Drawn down the margin of everything the model was not allowed to read.
///
/// One glyph, on every line of the block, so the mark cannot be ended by anything written inside
/// it. A caption could be imitated; a margin cannot.
pub const QUARANTINE_BAR: &str = "\u{2503}";

/// What the box says when there is nothing in it.
///
/// Drawn rather than typed, so it is never part of a prompt and never has to be deleted: the
/// first character typed takes its place, because the line it was standing in for now exists.
fn placeholder() -> &'static str {
    t!(input_placeholder)
}

/// Draw text so it can neither act on the terminal nor hide or reorder part of a row.
///
/// The interface's structure is drawn by this module: the margin down a quarantine block, the `!`
/// before a command, the colour that says which is which. An escape sequence in the text would let
/// the text draw those instead, and a forged margin is worse than no margin, since the whole point
/// of drawing one is that content cannot.
///
/// Every control character becomes its picture, so what is on the screen stays a faithful record
/// of the bytes without being able to act. A tab is replaced like the rest, since ratatui drops it
/// without drawing anything. Callers that lay a tab out as width do so before this, and lines are
/// already split, so no newline reaches it.
///
/// Then each character [`bravebot_core::invisible::draws_as_nothing`] holds (a bidirectional
/// control, a zero-width character, a variation selector, a tag character) is written out as
/// `‹U+XXXX›` by [`bravebot_core::invisible::spelled`]. None of them is a control character, so
/// without this a bidirectional control in a name would reorder the row and a zero-width or tag
/// character would hide in it (LAYER-3). Both steps are
/// [`bravebot_agent::confirm::printable_spelled_with_tab_pictured`], the tab variant of what the
/// command line's `progress::printable` and the desktop bridge draw through. An emoji's joiner and
/// variation selector are written out too.
///
/// A map from characters to characters: no branch is taken on the text.
pub(crate) fn printable(text: &str) -> String {
    bravebot_agent::confirm::printable_spelled_with_tab_pictured(text)
}

/// Lay styled text out behind a margin, one drawn row at a time.
///
/// The bar goes at the head of every row the terminal draws, rather than at the head of every
/// logical line. Everything built here is handed to a wrapping paragraph, and ratatui prefixes
/// nothing to the rows its own wrapping produces: a line wider than the screen used to continue at
/// column 0 with no margin at all, which is the one thing the marking exists to make impossible,
/// and with the right padding the content could paint a bar of its own in the margin column.
/// Breaking the text here means no row can begin with content.
///
/// Control characters are replaced on the way in, for the same reason they are anywhere else the
/// margin means something: a row the renderer laid out is still a row the content could otherwise
/// move the cursor off.
pub(crate) fn marked_rows(
    margin: &Span<'static>,
    spans: &[Span<'static>],
    width: usize,
) -> Vec<Line<'static>> {
    // One column at least. A terminal too narrow for the margin still gets the margin, and the
    // content is broken a character at a time rather than drawn outside it.
    let room = width.saturating_sub(margin.width()).max(1);
    let mut rows: Vec<Line<'static>> = Vec::new();
    let mut row: Vec<Span<'static>> = Vec::new();
    let mut used = 0usize;

    for span in spans {
        for piece in pieces(&printable(&span.content)) {
            let mut piece = piece;
            loop {
                let reached = wrap::display_width(&piece);
                if used + reached <= room {
                    used += reached;
                    row.push(Span::styled(piece, span.style));
                    break;
                }
                if used > 0 {
                    rows.push(behind(margin, std::mem::take(&mut row)));
                    used = 0;
                    // The break falls between words, so the spaces that ended a row stay on it.
                    piece = piece.trim_start().to_string();
                    continue;
                }
                // A word wider than the row itself. There is nowhere better to break it, and
                // dropping the tail would lose bytes the person is being shown on purpose. It is
                // cut into rows in one pass, since measuring what is left after each cut takes
                // time that grows with the square of the word.
                let (heads, tail) = cut_to_width(&piece, room);
                for head in heads {
                    row.push(Span::styled(head.to_string(), span.style));
                    rows.push(behind(margin, std::mem::take(&mut row)));
                }
                piece = tail.to_string();
            }
        }
    }

    // Always a row, so an empty line is a marked one rather than a gap in the block.
    rows.push(behind(margin, row));
    rows
}

/// One row, with the margin in front of it.
fn behind(margin: &Span<'static>, mut spans: Vec<Span<'static>>) -> Line<'static> {
    spans.insert(0, margin.clone());
    Line::from(spans)
}

/// Text split into words carrying the spaces that follow them, which is where a row may break.
fn pieces(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut current = String::new();
    let mut spacing = false;
    for c in text.chars() {
        if c == ' ' {
            spacing = true;
        } else if spacing {
            out.push(std::mem::take(&mut current));
            spacing = false;
        }
        current.push(c);
    }
    if !current.is_empty() {
        out.push(current);
    }
    out
}

/// `text` cut into rows of at most `width` display columns, each taking at least one grapheme
/// cluster, and what is left after them.
///
/// What is left is the last row when it fits in `width`, so the caller can go on filling it. When
/// the last row is a single cluster wider than `width` it is one of the rows and nothing is left.
/// The rows and what is left are what cutting [`split_at_width`] off `text` over and over gives,
/// found without measuring the remainder each time.
fn cut_to_width(text: &str, width: usize) -> (Vec<&str>, &str) {
    let mut rows = Vec::new();
    // What has not been cut off yet, of which the first `taken` bytes are the row being filled.
    let mut rest = text;
    let mut taken = 0usize;
    let mut used = 0usize;
    for (bytes, reached) in wrap::clusters(text) {
        if taken > 0 && used + reached > width {
            let (row, after) = rest.split_at(taken);
            rows.push(row);
            rest = after;
            taken = 0;
            used = 0;
        }
        used += reached;
        taken += bytes;
    }
    if used > width {
        rows.push(rest);
        return (rows, "");
    }
    (rows, rest)
}

/// `text` cut where it reaches `width` display columns, taking at least one grapheme cluster.
///
/// At least one, or a wide character in a one-column row would cut nothing and the caller would
/// break the same word forever. Cut between clusters and measured as the paragraph measures them,
/// so a row built from the head is never wider than `width` when it is drawn.
fn split_at_width(text: &str, width: usize) -> (String, String) {
    let mut used = 0usize;
    let mut index = 0usize;
    for (bytes, reached) in wrap::clusters(text) {
        if index > 0 && used + reached > width {
            return (text[..index].to_string(), text[index..].to_string());
        }
        used += reached;
        index += bytes;
    }
    (text.to_string(), String::new())
}

/// One delegate, with the last of its own work under it.
///
/// The block is a live view of something working rather than a second transcript. While it runs
/// it shows what it is doing now, and when it finishes it collapses to the sentence the turn was
/// told: what it read and what it ran ended with it, which is the whole point of delegating.
///
/// The task is drawn because it is the only thing telling two delegates of the same kind apart.
/// It is what the planner wrote, released for a screen exactly as the target of any call is, and
/// nothing here reads it.
fn delegate_lines(delegate: &Delegate, width: usize) -> Vec<Line<'static>> {
    let head = if delegate.is_running() {
        Style::default().fg(theme::running())
    } else if delegate.failed() {
        Style::default().fg(theme::fail())
    } else {
        Style::default().fg(theme::ok())
    };

    let mut lines = vec![Line::from(vec![
        Span::styled(format!("{TURN_MARKER} "), head),
        Span::styled(
            format!("{} delegate", delegate.kind),
            Style::default().add_modifier(Modifier::BOLD),
        ),
        Span::styled(format!("  {}", one_line(&delegate.task)), dim()),
    ])];

    match &delegate.note {
        // Finished, so the sentence it ended on and what it reported are the block. Its own lines
        // are behind it, and what anybody acts on is what it concluded.
        Some(note) => {
            lines.push(Line::from(Span::styled(
                format!("  {DETAIL_MARKER} {}", one_line(note)),
                if delegate.failed() {
                    Style::default().fg(theme::fail())
                } else {
                    dim()
                },
            )));
            lines.extend(delegate_result_lines(delegate, "    ", width));
        }
        // Still working, so what it is doing now, indented under it. Indented rather than drawn
        // flat, because several delegates and the turn all report at once and the indent is what
        // says which of them a row belongs to.
        None => {
            let latest = delegate.latest();
            for entry in &latest {
                if let Some(activity) = &entry.activity {
                    for line in
                        activity_lines(activity, entry.landing, false, width.saturating_sub(2))
                    {
                        lines.push(indented(line));
                    }
                }
            }
            // Said only where there were more than are drawn, since "3 calls" over three rows is
            // a row spent saying what the reader can already see. Against the calls drawn rather
            // than the lines held, so a delegate whose lines also hold a preview still says how
            // many calls the block left out.
            if delegate.calls > latest.len() {
                lines.push(Line::from(Span::styled(
                    format!(
                        "  {DETAIL_MARKER} {}",
                        t!(delegate_more_calls, count = delegate.calls)
                    ),
                    dim(),
                )));
            }
        }
    }

    lines
}

/// The person sees any unread lines separately, even if the delegate failed without a report.
fn delegate_result_lines(delegate: &Delegate, indent: &str, width: usize) -> Vec<Line<'static>> {
    let mut lines = delegate
        .reported
        .as_ref()
        .map(|report| reported_lines(report, indent, width))
        .unwrap_or_default();
    for line in &delegate.unread_guidance {
        let text = format!("{} {}", t!(watching_guidance_unread), line.text());
        lines.extend(marked_rows(
            &Span::raw(indent.to_owned()),
            &[Span::raw(text)],
            width.max(1),
        ));
    }
    lines
}

/// What a delegate handed back, under the sentence saying how its run ended.
///
/// The only thing on the screen that says what a run was for. Everything a delegate read and ran
/// ends with it, so a report drawn nowhere leaves a person with a round count for work done in a
/// directory they own: a delegate asked to pick a file said which one here and nowhere else.
///
/// Wrapped here rather than left to the paragraph that draws it, so the rows a long report
/// continues onto keep the indent that says which block they belong to.
fn reported_lines(reported: &Reported, indent: &str, width: usize) -> Vec<Line<'static>> {
    match reported {
        // Marked, because the planner was handed a reference and these are the bytes behind it.
        // The same block any quarantined result is drawn in, for the same reason: the person owns
        // the directory, and a screen is not a context.
        Reported::Kept(shown) => quarantined_lines(shown, width),
        // Plain, because the planner read exactly this. Dressing it as quarantined would say the
        // opposite of what is true.
        Reported::Said(text) => {
            let margin = Span::raw(indent.to_string());
            text.lines()
                .flat_map(|line| marked_rows(&margin, &[Span::raw(line.to_string())], width.max(1)))
                .collect()
        }
    }
}

/// Move a line two columns right, so it reads as belonging to the block above it.
fn indented(line: Line<'static>) -> Line<'static> {
    let mut spans = vec![Span::raw("  ")];
    spans.extend(line.spans);
    Line::from(spans)
}

/// The first line of something, for a place with one row to spend on it.
///
/// A task is a paragraph and a report is several sentences, and either drawn whole would push the
/// rest of the screen out of the way.
pub(crate) fn one_line(text: &str) -> String {
    text.lines().next().unwrap_or_default().trim().to_string()
}

/// The rows naming one call: what it is for as the headline, and the call itself under it.
///
/// The planner's reason says what is happening, which is what a person scanning a run of calls
/// wants to read; `Read(tests/test_scripts.py)` is the detail behind it. A call that gave no
/// reason is headed by the call, as before. Only the reason's first line is drawn, since the
/// headline is one row of a transcript and not a paragraph.
fn call_rows(marker: Span<'static>, call: String, style: Style, why: &str) -> Vec<Line<'static>> {
    let why = one_line(why);
    if why.is_empty() {
        return vec![Line::from(vec![marker, Span::styled(call, style)])];
    }
    vec![
        Line::from(vec![marker, Span::styled(why, style)]),
        Line::from(Span::styled(format!("  {DETAIL_MARKER} {call}"), dim())),
    ]
}

/// Draw one tool call: what it is, and what came of it.
///
/// The shape mirrors a turn's own: a marker, then the detail indented beneath it, so a call
/// and its result read as one thing rather than two unrelated lines.
fn activity_lines(
    activity: &Activity,
    landing: Option<Landing>,
    expanded: bool,
    width: usize,
) -> Vec<Line<'static>> {
    let head = if activity.is_running() {
        // Hollow while it runs, filled when it is over, so the eye finds the live one.
        Style::default().fg(theme::running())
    } else if activity.failed {
        Style::default().fg(theme::fail())
    } else {
        Style::default().fg(theme::ok())
    };

    let mut lines = call_rows(
        Span::styled(format!("{TURN_MARKER} "), head),
        activity.line(),
        Style::default().add_modifier(Modifier::BOLD),
        &activity.why,
    );

    if let Some(note) = &activity.note {
        lines.push(Line::from(Span::styled(
            format!(
                "  {DETAIL_MARKER} {note}{}",
                crate::indicator::format_waited(activity.waited)
            ),
            if activity.failed {
                Style::default().fg(theme::fail())
            } else {
                dim()
            },
        )));
    }

    // Where it went, which is the thing "Read(index.html)" does not say. Only where that is
    // worth a row: a read landing in the planner's context is what nearly every call does, and a
    // line under nearly every call is a line that distinguishes nothing while crowding out the
    // ones that do. What the design turns on is the exception, and the exception still says so,
    // here and again in the marked block the content itself is drawn in.
    if let Some(landing) = landing.filter(|l| *l != Landing::Context) {
        // Blue on a black terminal is the one colour in the palette a reader has to squint at:
        // the ANSI blue most terminals ship is nearly the background. The three that are used
        // elsewhere here are legible on both kinds of terminal, and the difference between them
        // carries the meaning: cyan for what the model has, yellow for what is kept from it, and
        // the dim grey the rest of the detail lines already use for what has not happened.
        let colour = match landing {
            Landing::Quarantined => Style::default().fg(theme::running()),
            Landing::Reserved => dim(),
            // Filtered out above: the ordinary landing is drawn by not being drawn.
            Landing::Context => dim(),
        };
        lines.push(Line::from(Span::styled(
            format!("    {}", landing.describe()),
            colour,
        )));
    }

    // The write's own argument for where it landed, read for the extension that chooses a
    // tokenizer and never for anything that decides an effect: the same string is already drawn
    // to the person as the call's target.
    let extension = activity
        .names_a_file
        .then(|| editor::scratch_extension(&activity.target));
    lines.extend(diff_lines(
        &activity.changes,
        activity.untrusted,
        expanded,
        width,
        extension.as_deref(),
    ));
    lines
}

/// Draw quarantined content for the person watching, marked as what it is.
///
/// The marking is structural and not a caption. Every drawn row carries the bar in the margin,
/// drawn here around text that never leaves the block, so content saying "untrusted content ends
/// here" cannot end it: the bar is still in the margin on the next row, and on every row after
/// that. Rows rather than lines, because a line wider than the terminal becomes several of them.
///
/// The user is shown this and the planner is not, which is the arrangement working rather than a
/// hole in it. They own the directory. What must never happen is these bytes reaching a model's
/// context, and a terminal is not a context.
///
/// The colour codes in the preview are taken out and counted (VIEW-30). The heading is not
/// touched, since its origin can be a filename and a person is shown every byte of one.
fn quarantined_lines(shown: &Shown, width: usize) -> Vec<Line<'static>> {
    let marked = Style::default().fg(theme::running());
    let margin = Span::styled(format!("  {QUARANTINE_BAR} "), marked);

    let mut plain = shown.clone();
    let mut dropped = 0;
    for line in &mut plain.preview {
        let (without, taken) = colour_codes::without(line);
        *line = without;
        dropped += taken;
    }

    let mut lines = quarantined_rows(&plain, &margin, width);
    if let Some(note) = colour_codes::note(dropped) {
        lines.extend(marked_rows(&margin, &[Span::styled(note, dim())], width));
    }
    lines
}

/// The same block against a margin the caller owns.
///
/// The transcript indents its blocks under the line they belong to and a prompt draws its own
/// from the edge of the box, and a screen with two margin columns on it is a screen where the
/// column stops meaning anything. Everything that makes the block a block is here, so a caller
/// choosing where the margin sits cannot choose anything else about it.
pub(crate) fn quarantined_rows(
    shown: &Shown,
    margin: &Span<'static>,
    width: usize,
) -> Vec<Line<'static>> {
    let marked = Style::default().fg(theme::running());

    // The heading goes through [`marked_rows`] like the content does, because the origin is not
    // the renderer's text: it can be a filename read out of a quarantined listing. So it is
    // neutralised, and a long one continues on another marked row rather than outside the block.
    let mut heading = vec![Span::styled(
        t!(
            quarantined_heading,
            origin = &shown.origin,
            label = &shown.label
        ),
        marked.add_modifier(Modifier::BOLD),
    )];
    if let Some(note) = shown.reach.note() {
        heading.push(Span::styled(format!("  {note}"), dim()));
    }
    let mut lines = marked_rows(margin, &heading, width);

    for line in &shown.preview {
        lines.extend(marked_rows(
            margin,
            &[Span::styled(line.clone(), dim())],
            width,
        ));
    }

    // Said rather than silently dropped, for the same reason a truncated diff says so.
    if shown.lines > shown.preview.len() {
        lines.extend(marked_rows(
            margin,
            &[Span::styled(
                t!(
                    transcript_more_lines,
                    count = shown.lines - shown.preview.len()
                ),
                dim(),
            )],
            width,
        ));
    }

    lines
}

/// A few lines of what a call handed the planner, under the call.
///
/// Behind a plain margin rather than the bar, because the planner read exactly this, and through
/// [`marked_rows`] all the same, because a file the planner may read can still hold an escape.
/// One row a line, cut rather than wrapped, so a glimpse stays the size it says it is.
fn returned_lines(returned: &Returned, expanded: bool, width: usize) -> Vec<Line<'static>> {
    let drawn = if expanded {
        &returned.whole
    } else {
        &returned.lines
    };
    let margin = Span::raw("    ");
    let room = width.saturating_sub(margin.width()).max(1);
    let mut dropped = 0;
    let mut rows: Vec<Line<'static>> = drawn
        .iter()
        .flat_map(|line| {
            let (line, taken) = colour_codes::without(line);
            dropped += taken;
            // Measured as drawn: an escape is no column wide until it is made visible.
            let line = printable(&line.replace('\t', "    "));
            let cut = if wrap::display_width(&line) <= room {
                line
            } else {
                format!(
                    "{}…",
                    split_at_width(&line, room.saturating_sub(1).max(1)).0
                )
            };
            marked_rows(&margin, &[Span::styled(cut, dim())], width)
        })
        .collect();

    // Said rather than silently dropped, and at the end the glimpse was taken from the other side of.
    let left_out = returned.total.saturating_sub(drawn.len());
    if left_out > 0 {
        let count = if returned.from_the_end {
            t!(transcript_earlier_lines, count = left_out)
        } else {
            t!(transcript_more_lines, count = left_out)
        };
        let said = marked_rows(&margin, &[Span::styled(count, dim())], width);
        if returned.from_the_end {
            rows.splice(0..0, said);
        } else {
            rows.extend(said);
        }
    }

    // Last, whichever side the glimpse was taken from, since it is about the lines above it.
    if let Some(note) = colour_codes::note(dropped) {
        rows.extend(marked_rows(&margin, &[Span::styled(note, dim())], width));
    }
    rows
}

/// The hunks of a write, trimmed to what fits without burying the rest of the transcript.
///
/// An added or a removed line is tokenized by `extension`, VIEW-47: the sign that opens it keeps
/// the same ink the whole line used to draw in, so that ink carries the add-or-remove meaning on
/// its own, and the body beside it is coloured within that same ink the way a fenced block is.
/// Kept and elided lines are never tokenized: they are already the quiet half of a hunk, there to
/// be skimmed past rather than read, and colouring their tokens would work against that. A write
/// nobody vouched for is not tokenized either, matching the plain hunks the desktop window already
/// draws for one: the margin bar is what marks it, and nothing here gives a colour a chance to be
/// read as standing for that bar.
fn diff_lines(
    changes: &[Change],
    untrusted: bool,
    expanded: bool,
    width: usize,
    extension: Option<&str>,
) -> Vec<Line<'static>> {
    let cap = if expanded { usize::MAX } else { MAX_DIFF_LINES };
    // The same margin the transcript draws down everything the model was not allowed to read. A
    // body that came out of a quarantined file is that, and the person reading the hunks should
    // not have to work out which kind of change they are looking at.
    let margin = if untrusted {
        Span::styled(
            format!("  {QUARANTINE_BAR}  "),
            Style::default().fg(theme::running()),
        )
    } else {
        Span::raw("     ")
    };
    let mut lines: Vec<Line> = changes
        .iter()
        .take(cap)
        .flat_map(|change| {
            // Neutralised and broken to the width by [`marked_rows`]: a hunk of a file an attacker
            // wrote is the same bytes as a quarantine preview, and here they sit beside a margin
            // that means something.
            let body: Vec<Span<'static>> = match change {
                Change::Added(text) if !untrusted => {
                    sign_and_body("+ ", text, theme::ok(), extension)
                }
                Change::Added(text) => {
                    vec![Span::styled(
                        format!("+ {text}"),
                        Style::default().fg(theme::ok()),
                    )]
                }
                Change::Removed(text) if !untrusted => {
                    sign_and_body("- ", text, theme::fail(), extension)
                }
                Change::Removed(text) => {
                    vec![Span::styled(
                        format!("- {text}"),
                        Style::default().fg(theme::fail()),
                    )]
                }
                Change::Kept(text) => vec![Span::styled(format!("  {text}"), dim())],
                Change::Elided(count) => {
                    vec![Span::styled(
                        t!(transcript_unchanged, count = *count),
                        dim(),
                    )]
                }
            };
            marked_rows(&margin, &body, width)
        })
        .collect();

    // Said rather than silently dropped: a change that stops without saying so reads as the
    // whole change, which is how a reviewer misses half of it. Worded for both kinds of write,
    // since a new file's lines were never a diff of anything.
    if changes.len() > cap {
        lines.extend(marked_rows(
            &margin,
            &[Span::styled(
                t!(transcript_more_lines, count = changes.len() - cap),
                dim(),
            )],
            width,
        ));
    }

    lines
}

/// The sign of a changed line, in `colour`, and its text tokenized by `extension` in that same
/// colour: an unrecognised extension, or none, leaves the whole line in `colour` exactly as it
/// drew before tokenizing existed.
fn sign_and_body(
    sign: &str,
    text: &str,
    colour: Color,
    extension: Option<&str>,
) -> Vec<Span<'static>> {
    let ink = Style::default().fg(colour);
    let mut spans = vec![Span::styled(sign.to_string(), ink)];
    spans.extend(syntax::by_extension(extension.unwrap_or(""), text, ink));
    spans
}

/// Draw the whole interface, and say what the transcript came to.
///
/// The measurements go back to the session, because a key pressed next is answered against them
/// and none of them exist before a frame: how tall the transcript is, and where in it the rows
/// worth jumping to are, are both answers about a paragraph wrapped at a particular width.
pub fn draw(frame: &mut Frame, session: &Session) -> Laid {
    let (columns, lines) = (frame.area().width, frame.area().height);
    let mut laid = Laid {
        columns,
        lines,
        ..draw_frame(frame, session)
    };
    // Over whatever the frame holds, as it is at rest: the panel is a question about the session
    // behind it, and a turn goes on being drawn there. Recorded, so a press that lands on it is
    // the panel's and not the frame's (MOUSE-45).
    if let Some(picking) = session.picking() {
        // What it covers of the box has not been shown (LINK-4).
        laid.box_shown = None;
        picking.draw(frame);
        laid.targets.extend(picking.popup(frame.area()).recorded());
    }
    // The menu a right click opened is drawn over the picker as over the frame, and holds the input
    // as a picker does (MOUSE-52).
    if let Some(open) = session.menu() {
        laid.box_shown = None;
        laid.targets.extend(menu::draw_menu(frame, open).recorded());
    }
    // Last, over everything, where the pointer is over a target that says what a click on it does
    // (MOUSE-51).
    hover::mark_the_hovered(frame, session, &laid);
    hover::say_what_a_click_does(frame, session, &laid);
    // Last, so pictures and every shade drawn above are covered.
    crate::depth::reduce(frame.buffer_mut());
    laid
}

#[expect(
    clippy::too_many_lines,
    reason = "one function draws each mode of the session, and each mode is one early return"
)]
fn draw_frame(frame: &mut Frame, session: &Session) -> Laid {
    // A named theme paints the frame so chrome and text share one background. `brave` leaves the
    // terminal's own colours alone. It is painted before the mode is chosen, since the scroller
    // covers the same frame.
    if theme::paints_background() {
        frame.render_widget(
            Block::default().style(Style::default().bg(theme::background()).fg(theme::text())),
            frame.area(),
        );
    }

    if let (Some(top), Some((snapshot, sampled))) = (session.board_top, &session.board) {
        return board::draw(frame, snapshot, sampled.elapsed(), top, session);
    }
    if session.without_a_session() {
        return draw_without_a_session(frame, session);
    }

    // A different screen rather than the same one with a different footer: nothing below the
    // transcript is reachable while the scroller is open, so nothing below it is drawn.
    if session.scrolling() {
        return draw_scroller(frame, session);
    }

    // A delegate's own work, on the same footing: while it is open no key reaches the box, so the
    // box is not drawn and what it cost goes to the lines somebody opened the mode to read.
    if session.watching().is_some() {
        return draw_watching(frame, session);
    }

    // The Sessions screen takes the screen in the same way: while it is open no key reaches
    // the box, so the box is not drawn (SCREEN-1).
    if session.showing_sessions() {
        return sessions_screen::draw_sessions_screen(frame, session);
    }

    // The same shape for the same reason: while the history is being searched the box takes no
    // keys, and the rows it would have had go to the list of prompts standing in for it. The
    // transcript stays, because a prompt is recognised by what it was asked about.
    if session.searching_history() {
        return draw_history_search(frame, session);
    }

    // The hint line keeps the whole width, and the panel takes the right of everything above it
    // (PANEL-6). Everything in the left column is measured against the left column's width.
    let [body, hint_row] = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Min(1), Constraint::Length(1)])
        .areas(frame.area());
    let (left, panel, panes) = match session
        .interface_layout()
        .right_column(session, frame.area().width)
    {
        Some(crate::layout::RightColumn::InfoPanel { columns }) => {
            let [left, panel] = Layout::default()
                .direction(Direction::Horizontal)
                .constraints([Constraint::Min(1), Constraint::Length(columns)])
                .areas(body);
            (left, Some(panel), None)
        }
        Some(crate::layout::RightColumn::Panes { columns }) => {
            let [left, border, panes] = Layout::default()
                .direction(Direction::Horizontal)
                .constraints([
                    Constraint::Min(1),
                    Constraint::Length(1),
                    Constraint::Length(columns.saturating_sub(1)),
                ])
                .areas(body);
            (left, None, Some((border, panes)))
        }
        None => (body, None, None),
    };
    let width = left.width;

    // What is running sits above the box rather than in place of it, so the two are measured
    // together: whatever the indicator takes is height the input no longer has.
    let status_height = status_height(session, width, frame.area().height);

    // The input's height depends on how far the text wraps, so it is measured before the layout
    // rather than fixed: a fixed height is what made typing past the edge disappear.
    let input_height = input_height(
        session,
        width,
        frame.area().height.saturating_sub(status_height),
    );

    // Beneath the box while something is being typed towards, and gone otherwise. Built rather
    // than counted, so a session offering nothing gives the whole height to the transcript and the
    // rows reserved are the rows drawn: the shortcut list folds into as many columns as the width
    // holds, so its height is not something a count of the entries can know. Bounded, so neither a
    // directory of many files nor a narrow terminal can push the transcript off the screen.
    let offered = session.offered();
    let room = frame
        .area()
        .height
        .saturating_sub(status_height)
        .saturating_sub(input_height + 1)
        .saturating_sub(1);
    let beneath = lines_beneath_the_box(
        session,
        width,
        usize::from(room),
        &offered,
        frame.area().width,
    );
    let (beneath, offered_first) = fit_to_room(
        session,
        width,
        frame.area().width,
        &offered,
        beneath,
        usize::from(room),
    );
    let offered_height = (beneath.len() as u16).min(room);

    // Thumbnails of the pictures the line carries, between the box and the rows that describe
    // them. Only as many rows as the screen can spare after everything above, so a small terminal
    // loses the thumbnail before it loses the transcript.
    let thumbs = session.previews_on_the_line();
    let spare = room.saturating_sub(offered_height);
    let preview_height = thumbs
        .iter()
        .map(|thumb| thumb.height())
        .max()
        .unwrap_or(0)
        .min(spare);

    let areas = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Min(1),                 // transcript
            Constraint::Length(status_height),  // what is running
            Constraint::Length(input_height),   // input
            Constraint::Length(preview_height), // pictures the line carries
            Constraint::Length(offered_height), // what is being offered
        ])
        .split(left);

    let mut laid = draw_transcript(frame, areas[0], session);
    laid.offered_first = offered_first;
    laid.panes = [
        (
            crate::select::Pane::Transcript,
            text_beside_the_bar(&laid, areas[0]),
        ),
        (crate::select::Pane::Status, areas[1]),
        (crate::select::Pane::Input, inside_the_border(areas[2])),
        (crate::select::Pane::Offered, areas[4]),
        (crate::select::Pane::Hint, hint_row),
    ]
    .into_iter()
    .chain(panel.map(|rect| (crate::select::Pane::Panel, rect)))
    .chain(panes.map(|(_, rect)| (crate::select::Pane::Bots, rect)))
    .filter(|(_, rect)| !rect.is_empty())
    .collect();
    laid.targets.extend(draw_status(frame, areas[1], session));
    let (input_targets, box_shown) = draw_input(frame, areas[2], session);
    laid.targets.extend(input_targets);
    laid.box_shown = box_shown;
    draw_previews(frame, areas[3], &thumbs);
    frame.render_widget(Paragraph::new(beneath), areas[4]);
    laid.targets.extend(queued_prompts(
        session,
        width,
        frame.area().width,
        usize::from(room),
        offered_height,
        areas[4],
    ));
    // Where the frame drew the button that returns to the tail it took a row from the transcript, which
    // is a row more below the view than the session counted before the frame, so the line says the
    // count the button does and the two never differ (VIEW-27, VIEW-45).
    let below = match (laid.jump, laid.window) {
        (Some(_), Some(window)) => laid.rows.saturating_sub(window.top + window.area.height),
        _ => session.rows_below(),
    };
    let (hints, taken) = draw_hint(frame, hint_row, session, below, laid.box_shown.as_ref());
    laid.targets.extend(hints);
    laid.hint_row = Some(crate::state::HintRow {
        area: hint_row,
        taken,
    });
    laid.targets.extend(offered_picks(
        session,
        width,
        frame.area().width,
        usize::from(room),
        &offered,
        offered_first,
        areas[4],
    ));
    if let Some(panel) = panel {
        laid.targets
            .extend(crate::panel::draw(frame.buffer_mut(), panel, session));
    }
    if let Some((border, panes)) = panes {
        frame.render_widget(
            Block::default()
                .borders(ratatui::widgets::Borders::LEFT)
                .border_style(Style::default().fg(theme::muted())),
            border,
        );
        crate::bots_pane::draw(
            frame.buffer_mut(),
            panes,
            session.bots(),
            session.panes_have_the_keys(),
        );
    }

    // Last, over everything: the selection is of the screen rather than of any one widget, and
    // the user swept it over whatever happened to be there.
    highlight_selection(frame, session, &laid);

    laid
}

/// The rows a click on a waiting prompt answers on. Each waiting prompt is two rows, and a click on
/// either takes it back, with the words on the first that remove it (MOUSE-28). Only the prompts
/// drawn are recorded, and the row saying how many more wait records none.
fn queued_prompts(
    session: &Session,
    width: u16,
    columns: u16,
    room: usize,
    offered_height: u16,
    area: Rect,
) -> Vec<crate::state::Target> {
    let Some(first) = first_waiting_row(session, width, columns) else {
        return Vec::new();
    };
    let mut recorded = Vec::new();
    for place in 0..queue_shown(session, width, columns, room).drawn {
        let top = first + 2 * place;
        let Some(rows) = usize::from(offered_height)
            .checked_sub(top)
            .filter(|rows| *rows > 0)
        else {
            break;
        };
        let y = area.y + u16::try_from(top).unwrap_or(u16::MAX);
        recorded.push(crate::state::Target::on_screen(
            Rect::new(
                area.x,
                y,
                area.width,
                u16::try_from(rows.min(2)).unwrap_or(2),
            ),
            crate::state::Hit::Queued(place),
        ));
        // Over the row's own target, since the last one recorded is the one found.
        if let Some(words) = queue_words(width, place, session.queued.len()) {
            for (cells, which) in [
                (words.clear, crate::state::Discard::All),
                (Some(words.remove), crate::state::Discard::One(place)),
            ] {
                if let Some(cells) = cells {
                    recorded.push(crate::state::Target::on_screen(
                        Rect::new(area.x + cells.start, y, cells.end - cells.start, 1),
                        crate::state::Hit::Discard(which),
                    ));
                }
            }
        }
    }
    recorded
}

fn draw_without_a_session(frame: &mut Frame, session: &Session) -> Laid {
    let columns = frame.area().width;
    let [body, hint_row] = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Min(1), Constraint::Length(1)])
        .areas(frame.area());
    let input_height = input_height(session, body.width, body.height);
    let offered = session.offered();
    let room = body.height.saturating_sub(input_height + 1);
    let beneath = lines_beneath_the_box(session, body.width, usize::from(room), &offered, columns);
    let (beneath, offered_first) = fit_to_room(
        session,
        body.width,
        columns,
        &offered,
        beneath,
        usize::from(room),
    );
    let offered_height = u16::try_from(beneath.len()).unwrap_or(room).min(room);
    let [list, input, offered_area] = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Min(1),
            Constraint::Length(input_height),
            Constraint::Length(offered_height),
        ])
        .areas(body);

    let list_pane = crate::bots_pane::drawn(columns).then_some(list);
    match list_pane {
        Some(area) => crate::bots_pane::draw(
            frame.buffer_mut(),
            area,
            session.bots(),
            session.panes_have_the_keys(),
        ),
        None => frame.render_widget(
            Paragraph::new(crate::bots_pane::lines_without_the_list(
                session.bots(),
                usize::from(list.width),
            )),
            list,
        ),
    }
    let (input_targets, box_shown) = draw_input(frame, input, session);
    frame.render_widget(Paragraph::new(beneath), offered_area);
    let hint = if list_pane.is_some() {
        t!(bots_hint, chord = session.bindings().panes_name())
    } else {
        t!(bots_hint_without_panes).to_string()
    };
    let hint_targets = draw_line_beside_the_note(frame, hint_row, session, &hint);

    let mut laid = Laid {
        columns,
        panes: [
            (crate::select::Pane::Bots, list_pane.unwrap_or_default()),
            (crate::select::Pane::Input, input),
            (crate::select::Pane::Offered, offered_area),
            (crate::select::Pane::Hint, hint_row),
        ]
        .into_iter()
        .filter(|(_, rect)| !rect.is_empty())
        .collect(),
        ..Laid::default()
    };
    laid.offered_first = offered_first;
    laid.box_shown = box_shown;
    laid.targets.extend(input_targets);
    laid.targets.extend(hint_targets);
    laid.targets.extend(offered_picks(
        session,
        body.width,
        columns,
        usize::from(room),
        &offered,
        offered_first,
        offered_area,
    ));
    highlight_selection(frame, session, &laid);
    laid
}

/// Paint the selection, where there is one, over what the frame already holds, passing over the
/// cells drawn for a click.
///
/// A selection of the transcript is placed by the view this frame drew, which can have scrolled
/// since the frame the session last recorded. Placed by the old one, the frame that moved the view
/// would mark the rows its text was on before it moved (MOUSE-34). Where the frame is not drawing
/// the rows the selection counts, or the text on them is not what it was put on, it marks nothing.
fn highlight_selection(frame: &mut Frame, session: &Session, laid: &Laid) {
    let Some(mut selection) = session.selection else {
        return;
    };
    if selection.scrolls()
        && !(laid
            .window
            .is_some_and(|window| selection.follow(window, laid.rows))
            && laid.marks.is_none_or(|now| selection.keep_marks(now)))
    {
        return;
    }
    crate::select::highlight(
        frame.buffer_mut(),
        &selection,
        &laid.chrome,
        &laid.continued,
        |row| laid.paragraph_bounds(row),
    );
}

/// Draw the thumbnails side by side, leftmost first, each only where it fits whole.
///
/// A picture is drawn at the size it was made at or not at all: a half-drawn image protocol is
/// worse than none, and the marker row beneath still says the picture is there.
fn draw_previews(frame: &mut Frame, area: Rect, thumbs: &[&crate::preview::Thumb]) {
    let mut x = area.x + 2;
    for thumb in thumbs {
        let (width, height) = (thumb.width(), thumb.height());
        if height > area.height || x + width > area.x + area.width {
            break;
        }
        thumb.draw(frame, Rect::new(x, area.y, width, height));
        x += width + 2;
    }
}

/// The cells inside a box's border, which are the ones with text in them: a selection of the box
/// takes no border (MOUSE-1).
fn inside_the_border(area: Rect) -> Rect {
    Block::default().borders(Borders::ALL).inner(area)
}

/// The part of the transcript's pane a selection can reach. The scrollbar is chrome and not text, so
/// the column it is in is left out (VIEW-39), and so are the row of a prompt drawn above the view
/// (VIEW-44) and the row of the button that returns to the tail (VIEW-45), which are no rows of the
/// transcript.
fn text_beside_the_bar(laid: &Laid, pane: Rect) -> Rect {
    let pane = match laid.bar {
        Some(_) => Rect {
            width: pane.width.saturating_sub(1),
            ..pane
        },
        None => pane,
    };
    let pane = match laid.pinned {
        Some(row) => Rect {
            y: row.bottom(),
            height: pane.bottom().saturating_sub(row.bottom()),
            ..pane
        },
        None => pane,
    };
    match laid.jump {
        Some(row) => Rect {
            height: row.y.saturating_sub(pane.y),
            ..pane
        },
        None => pane,
    }
}

/// Draw the history search: the transcript, and the list of prompts where the box was.
fn draw_history_search(frame: &mut Frame, session: &Session) -> Laid {
    let panel = crate::history_search::height(session, frame.area());
    let areas = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Min(1),        // transcript
            Constraint::Length(panel), // the search
        ])
        .split(frame.area());

    let mut laid = draw_transcript(frame, areas[0], session);
    crate::history_search::draw(frame, areas[1], session);
    // The search holds the input where the box was, so a press is its own (MOUSE-15, MOUSE-47).
    laid.targets.extend(
        crate::state::Popup {
            panel: crate::state::Panel::HistorySearch,
            area: areas[1],
            list: None,
        }
        .recorded(),
    );
    laid.targets
        .extend(crate::history_search::picks(session, areas[1]));
    // What a release copies is what is marked, here as in every other view.
    highlight_selection(frame, session, &laid);
    laid
}

/// The opening of a line, with an ellipsis where it was cut.
///
/// The opposite end from [`tail_of`], and for the opposite reason: a path is identified by its
/// end and a sentence by its beginning. A queued prompt runs to one row, and the words that say
/// which prompt it is are the first ones.
pub(crate) fn head_of(line: &str, room: usize) -> String {
    // A prompt may be a paragraph; it is one row here, so the rest is not shown at all.
    let first = line.lines().next().unwrap_or("");
    // Measured as drawn: a control character is replaced by a mark that takes more columns than the
    // character itself, which a count of the raw text misses.
    let shown = printable(first);
    if wrap::display_width(&shown) <= room && first.len() == line.len() {
        return shown;
    }
    // Cut by the columns the row draws each cluster in, so what is kept and the ellipsis never come
    // to more than the room, whatever the characters are.
    let mut kept = String::new();
    let mut used = 0;
    for (cluster, columns) in wrap::cluster_strs(&shown) {
        if used + columns > room.saturating_sub(1) {
            break;
        }
        kept.push_str(cluster);
        used += columns;
    }
    format!("{kept}…")
}

/// A path shortened from the left, keeping as much of the end as will fit.
///
/// From the left because the end is the part that identifies the file. Cutting the other way is
/// what a plain truncation does, and it leaves every attachment in a deep directory reading as the
/// same long prefix with the filename gone, which is the one thing the row exists to show.
fn tail_of(path: &str, room: usize) -> String {
    // Measured as drawn, as in `head_of`.
    let shown = printable(path);
    if wrap::display_width(&shown) <= room || room == 0 {
        return shown;
    }

    // One column for the ellipsis that says something was cut, and the rest cut by the columns the row
    // draws each cluster in.
    let mut tail = Vec::new();
    let mut used = 0;
    for (cluster, columns) in wrap::cluster_strs(&shown).into_iter().rev() {
        if used + columns > room.saturating_sub(1) {
            break;
        }
        tail.push(cluster);
        used += columns;
    }
    tail.reverse();
    format!("…{}", tail.concat())
}

#[cfg(test)]
mod tests;
