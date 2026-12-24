//! The rows between the box and the hint line: what is attached, stashed and queued, and the
//! commands, skills, files and shortcuts on offer.

use bravebot_i18n::t;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};

use crate::command_table::{held_back_by, named, runs_while_working};
use crate::keybindings::Keybindings;
use crate::skills::Origin;
use crate::state::{Bound, Session, Status};
use crate::theme;
use crate::wrap;
use bravebot_agent::skills::Source;

use super::{dim, head_of, printable, tail_of};

/// How a command is written in the list: the word, and what follows it.
fn command_word(command: &crate::command_table::Command) -> String {
    if command.argument.is_empty() {
        command.name.to_string()
    } else {
        format!("{} {}", command.name, command.argument)
    }
}

/// What is attached to the line being typed, one per row.
///
/// The marker as it appears in the line, then the path it stands for. The path is shown because
/// the marker is deliberately short and a user about to send a file should be able to see which
/// file it is: `[Image #1]` alone is not enough to tell a screenshot from a private key.
///
/// A filename is content, and this is content reaching a screen rather than a model. It is the
/// user's own drop being read back to them, so nothing here is a decision and nothing is labelled.
fn attached_lines(session: &Session, width: u16) -> Vec<Line<'static>> {
    session
        .attached_to_the_line()
        .map(|attached| {
            let lead = format!("  {} ", attached.marker);
            let room = (width as usize).saturating_sub(lead.chars().count());
            Line::from(vec![
                Span::styled(lead, Style::default().fg(theme::brand_primary())),
                Span::styled(printable(&tail_of(&attached.shown, room)), dim()),
            ])
        })
        .collect()
}

/// The line put away, on one row, with the key that brings it back.
///
/// Drawn because the key took a line off the screen. Without a row saying where it went, a press
/// that emptied the box is indistinguishable from one that threw the words away, and the only way
/// to find out which it was is to press the key again and hope.
///
/// One row however long the line was: this is a reminder that something is waiting, not the line
/// itself, and a paragraph put away would push the transcript off the screen to say so.
///
/// The words come before the key where the two cannot both fit. Which line is waiting is the part
/// only this row can say; the key is also in the list `?` puts up, and cut to `ctrl-s to bring i` it
/// is worse than absent. Below the width that holds a legible few words of the line, the reminder
/// goes and the line keeps the row.
///
/// No row may run past the edge, for the reason the shortcut list may not: a row that wraps takes a
/// row the layout did not reserve and pushes the hint line off the screen.
///
/// The text is the user's own words on their way back to them, so nothing here is a decision and
/// nothing is labelled. `printable` all the same, since a line can be pasted and a paste can carry
/// anything.
pub(super) fn stashed_lines(session: &Session, width: u16) -> Vec<Line<'static>> {
    /// Enough of the line to recognise it by. Below this the reminder is dropped to make room.
    const LEGIBLE: usize = 12;

    let Some(stashed) = session.stashed() else {
        return Vec::new();
    };

    let lead = "  stashed ";
    let trail_string = format!("  {} to bring it back", session.bindings().stash_name());
    let after_lead = (width as usize).saturating_sub(lead.chars().count());
    // Nothing of the line itself would fit, so the row would say only that something is stashed
    // without saying what. A terminal this narrow has no room to spare for that.
    if after_lead == 0 {
        return Vec::new();
    }

    let with_trail = after_lead.saturating_sub(trail_string.chars().count());
    let (room, trail) = if with_trail >= LEGIBLE {
        (with_trail, trail_string)
    } else {
        (after_lead, String::new())
    };

    vec![Line::from(vec![
        Span::styled(lead, Style::default().fg(theme::brand_primary())),
        Span::styled(printable(&head_of(stashed, room)), dim()),
        Span::styled(trail, dim()),
    ])]
}

/// Lines sent while something was running, each waiting for its place in the queue.
///
/// The line as it was typed, and under it the mark saying what has happened to it. Marked rather
/// than merely indented, because a person who pressed Enter has to be able to tell at a glance
/// that the words went somewhere: a line sitting quietly under the box is what this replaced, and
/// it read as a key press that had been ignored.
///
/// The prompt is the user's own text on its way back to them, so nothing here is a decision and
/// nothing is labelled. Control characters go through `printable` all the same, since a prompt can
/// be pasted and a paste can carry anything.
///
/// A command line waiting there carries the `!` the scrollback echoes one behind, because the two
/// go to different places and the row is the only thing that says which: `echo pwned` under the
/// box with nothing in front of it reads as words on their way to the model.
///
/// Beside each mark, where the line is going: into the turn in flight, into a turn of its own or
/// the one after, or carried out rather than sent. A person deciding whether to stop a turn over a
/// correction needs to know whether the correction is about to be read, and the mark alone says
/// only that it waits. Dropped whole where the width will not hold it, since half of it could say
/// the wrong thing.
///
/// The last one's mark says how to have them all go now, where the key that does it reaches this
/// program. Beside the mark rather than on a row of its own, so the rows under the box do not grow by
/// one the moment anything is queued, and dropped whole where the width will not hold it.
///
/// A queue too long for [`MAX_QUEUE_ROWS`] or for `room` draws its oldest prompts and then one row
/// saying how many more wait ([`queue_shown`]). The offer to send now moves to that row, because the
/// last prompt's mark is not drawn.
fn queued_lines(session: &Session, width: u16, columns: u16, room: usize) -> Vec<Line<'static>> {
    let shown = queue_shown(session, width, columns, room);
    let mut lines = Vec::new();
    for (at, waiting) in session.queued.iter().enumerate().take(shown.drawn) {
        lines.push(queued_prompt_row(session, width, at, &waiting.prompt));
        lines.push(queued_mark_row(session, width, at, &waiting.prompt));
    }
    if shown.says_more {
        lines.extend(more_waiting_row(
            session,
            width,
            session.queued.len() - shown.drawn,
        ));
    }
    lines
}

/// The first row of the prompt at `at`: the line as it was typed, with the words that remove it
/// at the right where they fit.
fn queued_prompt_row(session: &Session, width: u16, at: usize, prompt: &str) -> Line<'static> {
    let words = queue_words(width, at, session.queued.len());
    // The words that act on the line take the right of its first row, and the line is cut to
    // the room left, with two blanks between.
    let room = match &words {
        Some(words) => usize::from(words.first_column()).saturating_sub(4),
        None => (width as usize).saturating_sub(4),
    };
    let lead = match session.where_it_goes(at) {
        Bound::Run => "! ",
        Bound::IntoThisTurn | Bound::ItsOwnTurn | Bound::IntoTheNextTurn | Bound::CarriedOut => {
            "  "
        }
    };
    let shown = printable(&head_of(prompt, room));
    let mut row = vec![Span::styled(
        lead,
        Style::default().fg(theme::brand_primary()),
    )];
    if let Some(words) = &words {
        let blanks =
            usize::from(words.first_column()).saturating_sub(2 + wrap::display_width(&shown));
        row.push(Span::styled(
            shown,
            Style::default().fg(theme::brand_primary()),
        ));
        row.push(Span::raw(" ".repeat(blanks)));
        if words.clear.is_some() {
            row.push(Span::styled(t!(queued_clear_all).to_string(), dim()));
            row.push(Span::raw("  "));
        }
        row.push(Span::styled(t!(queued_remove).to_string(), dim()));
    } else {
        row.push(Span::styled(
            shown,
            Style::default().fg(theme::brand_primary()),
        ));
    }
    Line::from(row)
}

/// The second row of the prompt at `at`: the mark, then where the line goes where the width holds
/// the words, then the offer to send now on the last prompt.
fn queued_mark_row(session: &Session, width: u16, at: usize, prompt: &str) -> Line<'static> {
    const BADGE: &str = " QUEUED ";

    let goes = session.where_it_goes(at);
    let mut mark = vec![
        Span::raw("  "),
        Span::styled(
            BADGE,
            Style::default()
                .fg(theme::on_primary())
                .bg(theme::brand_primary())
                .add_modifier(Modifier::BOLD),
        ),
    ];
    // The offer before the words, where both will not fit, since it is the one way to hurry
    // what is waiting and the rows above still say where theirs are going.
    let used = 2 + wrap::display_width(BADGE);
    let offer = at + 1 == session.queued.len()
        && session.offers_to_send_now()
        && used + wrap::display_width(SEND_NOW) <= width as usize;
    let offered = if offer {
        wrap::display_width(SEND_NOW)
    } else {
        0
    };
    let left = (width as usize).saturating_sub(used + offered);
    // A command that would have been carried out as it was typed, but for a line waiting ahead
    // of it, names that line (CMD-8). One that waits for the turn on its own account does not,
    // since the lines ahead of it are not why.
    let after = (goes == Bound::CarriedOut && runs_while_working(prompt))
        .then(|| held_back_by(session, at, prompt))
        .flatten();
    // Where the line goes, in the words that name what it waits behind where there are any and
    // room for them, and in the plain words where there is not.
    let plain = format!(
        "  {}",
        match goes {
            Bound::IntoThisTurn => t!(queued_into_this_turn),
            Bound::ItsOwnTurn => t!(queued_its_own_turn),
            Bound::IntoTheNextTurn => t!(queued_into_the_next_turn),
            Bound::CarriedOut => t!(queued_carried_out),
            Bound::Run => t!(queued_run),
        }
    );
    let with_name = after.map(|(ahead, line)| {
        format!(
            "  {}",
            t!(queued_carried_out_after, line = named(ahead, line))
        )
    });
    if let Some(bound) = with_name
        .into_iter()
        .chain([plain])
        .find(|bound| wrap::display_width(bound) <= left)
    {
        mark.push(Span::styled(bound, dim()));
    }
    if offer {
        mark.push(Span::styled(SEND_NOW, dim()));
    }
    Line::from(mark)
}

/// The key that has everything waiting go now, drawn after the mark or the count.
const SEND_NOW: &str = "  ctrl-enter to stop the turn and send now";

/// The most rows the queue takes beneath the box: four prompts of two rows. A longer queue draws three
/// prompts (six rows) and one row saying how many more wait, seven rows in all.
pub(super) const MAX_QUEUE_ROWS: usize = 8;

/// How much of the queue is drawn: how many of the oldest prompts, and whether a row says how many
/// more wait.
pub(super) struct QueueShown {
    /// The prompts drawn, oldest first, two rows each.
    pub drawn: usize,
    /// A row follows them saying how many of the queue are not drawn.
    pub says_more: bool,
}

/// What of the queue is drawn in `room` rows beneath the box, `width` columns wide.
///
/// The budget is what `room` leaves after the width note, what is attached, and what is put away,
/// and at most [`MAX_QUEUE_ROWS`]. The whole queue is drawn where it fits. Otherwise the oldest
/// prompts are drawn, so the key that takes everything back and the word that clears everything
/// stay on screen, and the last row says how many are left out.
pub(super) fn queue_shown(session: &Session, width: u16, columns: u16, room: usize) -> QueueShown {
    let count = session.queued.len();
    let before = width_note(session, columns) as usize
        + attached_lines(session, width).len()
        + stashed_lines(session, width).len();
    let budget = room.saturating_sub(before).min(MAX_QUEUE_ROWS);
    if 2 * count <= budget {
        return QueueShown {
            drawn: count,
            says_more: false,
        };
    }
    QueueShown {
        drawn: budget.saturating_sub(1) / 2,
        says_more: budget > 0,
    }
}

/// The row after the last prompt drawn, saying how many more wait, with the key that sends the queue
/// now where both fit. Left out whole where the width will not hold the words, like the words beside
/// a mark. It records no click target: the prompts it counts are not drawn, so nothing there is to
/// take back or remove, and a click on the row does nothing (MOUSE-28).
fn more_waiting_row(session: &Session, width: u16, count: usize) -> Option<Line<'static>> {
    let words = format!("  {}", t!(queued_more, count = count));
    let used = wrap::display_width(&words);
    if used > width as usize {
        return None;
    }
    let mut row = vec![Span::styled(words, dim())];
    if session.offers_to_send_now() && used + wrap::display_width(SEND_NOW) <= width as usize {
        row.push(Span::styled(SEND_NOW, dim()));
    }
    Some(Line::from(row))
}

/// The columns of the words on a waiting line's first row that remove lines from the queue, counted
/// from the left edge of the rows beneath the box (MOUSE-28).
pub(super) struct QueueWords {
    /// The word that removes this line.
    pub remove: std::ops::Range<u16>,
    /// The word that removes every line waiting, drawn on the oldest line's row once a second waits.
    pub clear: Option<std::ops::Range<u16>>,
}

impl QueueWords {
    /// The column of the leftmost word.
    pub fn first_column(&self) -> u16 {
        self.clear
            .as_ref()
            .map_or(self.remove.start, |clear| clear.start)
    }
}

/// Where the words that remove lines from the queue are drawn on the first row of the line at
/// `place`, of `count` waiting, in rows `width` columns wide. The words end one column short of the
/// edge, and a word that would leave less than a legible few words of the line is left out, the
/// word for every line before the word for this one.
pub(super) fn queue_words(width: u16, place: usize, count: usize) -> Option<QueueWords> {
    /// Enough of the line to recognise it by, and the lead before it. Below this the words go.
    const LEGIBLE: u16 = 12 + 2;
    /// The blanks between the line and the words, and between the words.
    const GAP: u16 = 2;

    let columns = |text: &str| u16::try_from(wrap::display_width(text)).unwrap_or(u16::MAX);
    let end = width.checked_sub(1)?;
    let remove = end.checked_sub(columns(t!(queued_remove)))?..end;
    let fits = |start: u16| start >= LEGIBLE + GAP;
    if !fits(remove.start) {
        return None;
    }
    let clear = (place == 0 && count > 1)
        .then(|| {
            let end = remove.start.checked_sub(GAP)?;
            let start = end.checked_sub(columns(t!(queued_clear_all)))?;
            fits(start).then_some(start..end)
        })
        .flatten();
    Some(QueueWords { remove, clear })
}

/// The row, among those beneath the box, where the first waiting prompt is drawn, where one waits.
///
/// Each waiting prompt takes two rows, its words and its mark, one after the other from here
/// (MOUSE-28). They come after what is attached to the line and what is put away.
pub(super) fn first_waiting_row(session: &Session, width: u16, columns: u16) -> Option<usize> {
    (!session.queued.is_empty()).then(|| {
        width_note(session, columns) as usize
            + attached_lines(session, width).len()
            + stashed_lines(session, width).len()
    })
}

fn width_note(session: &Session, columns: u16) -> u16 {
    u16::from(
        session.interface_layout() == crate::layout::Layout::Bots
            && !session.without_a_session()
            && !crate::bots_pane::drawn(columns),
    )
}

/// Everything drawn between the box and the hint line, one per row.
///
/// Returned rather than rendered, because the height the layout reserves has to be the height this
/// comes to: the shortcut list folds into as many columns as the width holds, so counting the
/// entries would not answer it.
///
/// What is offered is commands and skills or files, never a mixture, because the last word opens
/// with a slash or an `@`. Nothing labelled is involved either way: the commands are this program's
/// own words, the skills are the names and descriptions a turn would advertise and passed the same
/// trust gate, and the filenames are read out of the directory to show a person which files are in
/// it, never to decide anything and never reaching a model from here.
pub(super) fn lines_beneath_the_box(
    session: &Session,
    width: u16,
    room: usize,
    offered: &crate::state::Offered,
    columns: u16,
) -> Vec<Line<'static>> {
    // Attachments first, nearest the box, because they belong to the line still in it: they are
    // what the next Enter will carry, and a file staged mid-turn appeared below the queue, which
    // reads as belonging to a prompt already gone.
    let mut lines = Vec::new();
    if width_note(session, columns) == 1 {
        lines.push(Line::styled(
            crate::bots_pane::line_about_width(),
            Style::default().fg(theme::note()),
        ));
    }
    lines.extend(attached_lines(session, width));
    // Then the line put away, which is about the box and nothing else: it is what the next press of
    // one key puts back into it. Above the queue because those prompts have gone and this one has
    // not, and below the attachments because they belong to the line in the box now.
    lines.extend(stashed_lines(session, width));
    // Then waiting prompts, which describe something already done. Below the line they are no
    // part of, and still above what is offered, since a line the person believes they have sent
    // has to be visible without hunting for it.
    lines.extend(queued_lines(session, width, columns, room));
    lines.extend(match offered {
        crate::state::Offered::Nothing => Vec::new(),
        crate::state::Offered::Slash { commands, skills } => {
            slash_lines(session, commands, skills, width)
        }
        crate::state::Offered::Files(entries) => entry_lines(session, entries),
        crate::state::Offered::Shortcuts => shortcut_lines_in(
            session.editing(),
            session.bindings(),
            width,
            audience_of(session, width),
            PointerKeys::of(session),
        ),
    });
    lines
}

/// Which of the lines [`lines_beneath_the_box`] gives are the rows of what is offered to be taken,
/// one to an item, as a range of those lines. `None` where what is offered is not a list to choose
/// from: nothing, or the shortcuts, which are drawn in columns and have nothing to take.
fn offered_lines(
    session: &Session,
    width: u16,
    columns: u16,
    room: usize,
    offered: &crate::state::Offered,
) -> Option<std::ops::Range<usize>> {
    let items = match offered {
        crate::state::Offered::Slash { commands, skills } => commands.len() + skills.len(),
        crate::state::Offered::Files(entries) => entries.len(),
        crate::state::Offered::Nothing | crate::state::Offered::Shortcuts => return None,
    };
    let before = width_note(session, columns) as usize
        + attached_lines(session, width).len()
        + stashed_lines(session, width).len()
        + queued_lines(session, width, columns, room).len();
    Some(before..before + items)
}

/// Cut the rows beneath the box to `room` rows, scrolling the list on offer so the item under the
/// cursor is one of them (CMD-6). Returns the rows to draw and the item the list now starts at.
///
/// What is attached, put away and queued keeps the rows nearest the box, and the list gets what is
/// left. The list starts where the previous frame left it (`Laid::offered_first`) and moves only as
/// far as the cursor needs, so a press on a row picks that row without the rows sliding under the
/// pointer (MOUSE-15), and the wheel and the arrow keys walk the list to its last item (MOUSE-46).
pub(super) fn fit_to_room(
    session: &Session,
    width: u16,
    columns: u16,
    offered: &crate::state::Offered,
    mut lines: Vec<Line<'static>>,
    room: usize,
) -> (Vec<Line<'static>>, usize) {
    let Some(rows) = offered_lines(session, width, columns, room, offered) else {
        lines.truncate(room);
        return (lines, 0);
    };
    let (before, items) = (rows.start, rows.len());
    let space = room.saturating_sub(before);
    if lines.len() <= room || space == 0 || items == 0 {
        lines.truncate(room);
        return (lines, 0);
    }
    let cursor = session.completion_cursor().min(items - 1);
    let mut first = session.laid.offered_first;
    if cursor < first {
        first = cursor;
    } else if cursor >= first + space {
        first = cursor + 1 - space;
    }
    first = first.min(items - space);
    lines.drain(before..before + first);
    lines.truncate(room);
    (lines, first)
}

/// The rows of a list of what could be typed that a press can take (MOUSE-15), each as the cells of
/// the row and the item it stands for, in `pane`, which is where [`lines_beneath_the_box`] was drawn
/// and [`fit_to_room`] cut it, starting at the item `first`. Only the rows the pane had room for are
/// drawn, so only those are there to press.
pub(super) fn offered_picks(
    session: &Session,
    width: u16,
    columns: u16,
    room: usize,
    offered: &crate::state::Offered,
    first: usize,
    pane: ratatui::layout::Rect,
) -> Vec<crate::state::Target> {
    let Some(lines) = offered_lines(session, width, columns, room, offered) else {
        return Vec::new();
    };
    let before = lines.start;
    (0..lines.len().saturating_sub(first))
        .filter_map(|shown| {
            let line = u16::try_from(before + shown)
                .ok()
                .filter(|line| *line < pane.height)?;
            Some(crate::state::Target::on_screen(
                ratatui::layout::Rect::new(pane.x, pane.y + line, pane.width, 1),
                crate::state::Hit::Item(first + shown),
            ))
        })
        .collect()
}

/// One row per command and then one per skill, each with what it is for.
///
/// The description column is measured from every command and every skill held rather than from the
/// rows on screen, so it sits in the same place however far the list has narrowed. Measuring the
/// visible rows instead would slide the descriptions sideways with each letter typed.
fn slash_lines(
    session: &Session,
    commands: &[crate::command_table::Command],
    skills: &[crate::skills::Skill],
    width: u16,
) -> Vec<Line<'static>> {
    let column = crate::command_table::commands()
        .iter()
        .map(|command| command_word(command).chars().count())
        .chain(
            crate::skills::matching(session.held_skills(), "")
                .iter()
                .map(|skill| skill_word(skill).chars().count()),
        )
        .max()
        .unwrap_or(0);

    // While work runs a column between the word and its description says when Enter carries the
    // command out (CMD-8). Sized for the longest of the three so the descriptions stay in line.
    let working = session.status == Status::Working;
    let when = working.then(|| {
        [
            t!(command_when_now),
            t!(command_when_queued),
            t!(command_when_either),
        ]
        .iter()
        .map(|label| label.chars().count())
        .max()
        .unwrap_or(0)
    });

    let highlighted = session.highlighted_completion();
    let mut lines: Vec<Line<'static>> = commands
        .iter()
        .map(|command| {
            let chosen = Some(*command) == highlighted;
            let word = command_word(command);
            let padding = column.saturating_sub(word.chars().count()) + 2;
            let mut row = slash_row(chosen, word);
            row.push(Span::raw(" ".repeat(padding)));
            if let Some(room) = when {
                let label = command_when(session, command);
                row.push(Span::styled(label, dim()));
                row.push(Span::raw(
                    " ".repeat(room.saturating_sub(label.chars().count()) + 2),
                ));
            }
            row.push(Span::styled(command.description, dim()));
            Line::from(row)
        })
        .collect();

    let highlighted = session.highlighted_skill();
    lines.extend(skills.iter().map(|skill| {
        let chosen = highlighted.as_ref() == Some(skill);
        let word = skill_word(skill);
        let padding = column.saturating_sub(word.chars().count()) + 2;
        let found = match &skill.source {
            Origin::Skill(Source::Workspace) => t!(skill_from_project).to_string(),
            Origin::Skill(Source::Home) => t!(skill_from_user).to_string(),
            Origin::Skill(Source::BuiltIn) => t!(skill_from_built_in).to_string(),
            Origin::Skill(Source::Plugin) => t!(skill_from_plugin).to_string(),
            Origin::Server { alias, .. } => {
                t!(skill_from_mcp_server, alias = alias.as_str())
            }
        };
        // After where it was found, so the row says both: a skill the planner is kept from is one only
        // this line can load (SKILL-20).
        let from = match skill.person_only {
            true => format!("{found} {}", t!(skill_person_only)),
            false => found,
        };
        // Cut rather than wrapped, since nothing below the box wraps, and cut short of the width so
        // where the skill came from is still on the row.
        let used = SLASH_MARGIN + word.chars().count() + padding + 1 + from.chars().count();
        let room = usize::from(width).saturating_sub(used);
        let description = skill
            .description
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        let mut row = slash_row(chosen, word);
        row.push(Span::raw(" ".repeat(padding)));
        row.push(Span::styled(head_of(&printable(&description), room), dim()));
        row.push(Span::styled(format!(" {from}"), dim()));
        Line::from(row)
    }));
    lines
}

/// When Enter on a command carries it out, as the session stands (CMD-8).
///
/// Work that is not a turn, a compaction or an aside, holds every command back, whatever the table
/// says of one typed during a turn.
fn command_when(session: &Session, command: &crate::command_table::Command) -> &'static str {
    use crate::command_table::MidTurn;
    if !session.a_turn_is_running() {
        return t!(command_when_queued);
    }
    match command.mid_turn {
        MidTurn::Runs if crate::command_table::waits_behind_the_queue(session, command.name) => {
            t!(command_when_queued)
        }
        MidTurn::Runs => t!(command_when_now),
        MidTurn::Waits => t!(command_when_queued),
        MidTurn::Changes | MidTurn::RunsUnlessItStarts => t!(command_when_either),
    }
}

/// How wide the margin before a slash row's word is, the marker for the chosen row included.
const SLASH_MARGIN: usize = 4;

/// The margin and the word of one slash row, bold where it is the row the cursor is on.
fn slash_row(chosen: bool, word: String) -> Vec<Span<'static>> {
    let style = if chosen {
        Style::default()
            .fg(theme::brand_primary())
            .add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(theme::brand_primary())
    };
    vec![
        Span::styled(if chosen { "  ❯ " } else { "    " }, style),
        Span::styled(word, style),
    ]
}

/// A skill as it is typed.
fn skill_word(skill: &crate::skills::Skill) -> String {
    format!("/{}", printable(&skill.name))
}

/// Every key and marker, and what it does, in the order they are listed.
///
/// The one place they are written down, so a binding that changes cannot leave the list advertising
/// something that no longer works. Only what a person reaches for: the readline chords that move
/// the caret are there for the terminals that send nothing else, not because anybody looks them up.
///
/// The meanings are kept short deliberately. The longest of them sets the column, so a word saved
/// here is what lets two columns fit a terminal eighty wide, and that halves the rows the list takes
/// out of the transcript.
///
/// Taken against the style of editing, because Escape does something different in each and this is
/// the one place a binding's meaning is written down: a list that went on saying "clear the line" to
/// somebody whose Escape takes the letters as commands would advertise a binding that is not there.
/// Every other row means the same thing either way.
///
/// The chords a settings file can move are asked of the bindings rather than written here, so the
/// list names the key that answers rather than the key that used to. The seventeen the file can move
/// are the only rows that vary: nothing can take `?` or Enter, and a marker is not a chord at all.
#[cfg(test)]
pub(super) fn shortcuts(
    editing: crate::vim::Editing,
    bindings: &Keybindings,
    pointer: PointerKeys,
) -> Vec<(String, &'static str)> {
    shortcuts_in(
        editing,
        bindings,
        Audience::Session { names_panes: false },
        pointer,
    )
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Audience {
    Session { names_panes: bool },
    WithoutASession { names_panes: bool },
}

fn audience_of(session: &Session, width: u16) -> Audience {
    if session.without_a_session() {
        return Audience::WithoutASession {
            names_panes: crate::bots_pane::drawn(width),
        };
    }
    Audience::Session {
        names_panes: session.interface_layout() == crate::layout::Layout::Bots,
    }
}

fn shortcuts_in(
    editing: crate::vim::Editing,
    bindings: &Keybindings,
    audience: Audience,
    pointer: PointerKeys,
) -> Vec<(String, &'static str)> {
    let names_panes = match audience {
        Audience::WithoutASession { names_panes } => {
            let mut listed = vec![
                ("/".to_string(), "switch layout, or leave"),
                ("?".to_string(), "this list"),
                ("ctrl-c".to_string(), "clear, then exit"),
                ("ctrl-d".to_string(), "exit"),
            ];
            if names_panes {
                listed.push((bindings.panes_name(), "move between prompt and panes"));
            }
            #[cfg(unix)]
            listed.push((bindings.suspend_name(), "suspend to the shell"));
            return listed;
        }
        Audience::Session { names_panes } => names_panes,
    };
    let escape = match editing {
        crate::vim::Editing::Ordinary => "clear the line",
        crate::vim::Editing::Vi => "letters as commands, then stop",
    };
    let mut listed = vec![
        ("!".to_string(), "run a shell command"),
        ("/".to_string(), "commands and skills"),
        ("@".to_string(), "name a file"),
        ("?".to_string(), "this list"),
        ("enter".to_string(), "send"),
        ("shift-enter".to_string(), "new line, or ctrl-j"),
        ("ctrl-enter".to_string(), "stop, send what is queued"),
        ("tab".to_string(), "take what is offered"),
        ("shift-tab".to_string(), "what to ask before acting"),
        ("esc".to_string(), escape),
        ("up / down".to_string(), "earlier prompts"),
        ("left".to_string(), "every session, empty line"),
        ("pgup / pgdn".to_string(), "scroll the transcript"),
        ("ctrl-c".to_string(), "stop, clear, then exit"),
        ("ctrl-d".to_string(), "exit"),
        (bindings.editor_name(), "write prompt in $EDITOR"),
        (bindings.watch_name(), "watch a delegate work"),
        (bindings.outputs_name(), "read what a command printed"),
        (bindings.scroller_name(), "open the scroller"),
        (bindings.history_name(), "search earlier prompts"),
        (bindings.stash_name(), "stash, bring it back, or search"),
        (bindings.trail_name(), "show what a turn did"),
        (bindings.paste_name(), "paste, pictures too"),
        (bindings.background_name(), "background a running command"),
        (bindings.panel_name(), "show or hide the info panel"),
        (bindings.todos_name(), t!(shortcut_todos)),
        (bindings.peek_name(), t!(shortcut_peek)),
        (
            bindings.scope_name(),
            "earlier prompts: this session or all",
        ),
        (bindings.undo_name(), "undo the last edit"),
        (bindings.enhance_name(), "make the line more specific"),
    ];
    if names_panes {
        listed.push((bindings.panes_name(), "move between prompt and panes"));
    }
    // Where the session can be suspended, which is every platform but Windows (INPUT-47).
    #[cfg(unix)]
    listed.push((bindings.suspend_name(), "suspend to the shell"));
    // What the mouse does, only where it is reported: with capture off the terminal's own selection
    // needs no modifier, and a row for a drag the session does not read would advertise one that does
    // nothing (MOUSE-4).
    if pointer != PointerKeys::Uncaptured {
        listed.extend([
            ("drag".to_string(), "select, copy on release"),
            ("shift-drag".to_string(), "the terminal's own selection"),
            ("option-drag".to_string(), "same in macOS iTerm2, Terminal"),
        ]);
    }
    if pointer == PointerKeys::CapturedWithMenu {
        listed.push(("right-click".to_string(), "menu on a reply or selection"));
    }
    listed
}

/// What the mouse does in the session the key list is drawn for, which decides the rows that name it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum PointerKeys {
    /// `tui.mouse` is `false`: nothing is reported, and the terminal selects and scrolls.
    Uncaptured,
    /// The mouse is reported and a right click opens nothing (`tui.contextMenu` is `false`).
    Captured,
    /// The mouse is reported and a right click opens the small menu.
    CapturedWithMenu,
}

impl PointerKeys {
    pub(super) fn of(session: &Session) -> Self {
        match (session.mouse_captured(), session.context_menu_on()) {
            (false, _) => Self::Uncaptured,
            (true, false) => Self::Captured,
            (true, true) => Self::CapturedWithMenu,
        }
    }
}

/// The shortcuts in as many columns as the width will hold.
///
/// Filled down each column rather than across each row, so the markers stay together at the top of
/// the first one: read across and `!`, `/` and `@` would be split up by whatever the width happened
/// to be. One column when nothing else fits, and the meanings are cut to the width there rather
/// than drawn past the edge, where the terminal would wrap them under the keys and put the list one
/// row over the height the layout reserved for it.
#[cfg(test)]
pub(super) fn shortcut_lines(
    editing: crate::vim::Editing,
    bindings: &Keybindings,
    pointer: PointerKeys,
    width: u16,
) -> Vec<Line<'static>> {
    shortcut_lines_in(
        editing,
        bindings,
        width,
        Audience::Session { names_panes: false },
        pointer,
    )
}

fn shortcut_lines_in(
    editing: crate::vim::Editing,
    bindings: &Keybindings,
    width: u16,
    audience: Audience,
    pointer: PointerKeys,
) -> Vec<Line<'static>> {
    /// Blank columns between one column of the list and the next.
    const GUTTER: usize = 3;
    /// Where the list starts, matching the other rows drawn beneath the box.
    const INDENT: usize = 4;

    let room = (width as usize).saturating_sub(INDENT);
    // Nothing legible fits, so nothing is drawn. Every column below is measured against this, and a
    // width of nothing would leave them all at zero and every entry cut down to its ellipsis.
    if room == 0 {
        return Vec::new();
    }

    let listed = shortcuts_in(editing, bindings, audience, pointer);
    let key_column = listed
        .iter()
        .map(|(key, _)| key.chars().count())
        .max()
        .unwrap_or(0)
        .min(room);
    let widest = listed
        .iter()
        .map(|(_, meaning)| meaning.chars().count())
        .max()
        .unwrap_or(0);

    let columns = ((room + GUTTER) / (key_column + 2 + widest + GUTTER)).max(1);
    let rows = listed.len().div_ceil(columns);
    // What a meaning has to itself once the keys, the padding and the gutters are taken out. As wide
    // as the longest wherever there is room for it, which is every width but the narrowest; zero
    // where the keys alone fill the row, and then they are listed without their meanings rather than
    // with the meanings running past the edge.
    let meaning_column = widest.min(
        (room.saturating_sub(GUTTER * (columns - 1)) / columns).saturating_sub(key_column + 2),
    );

    (0..rows)
        .map(|row| {
            let mut spans = vec![Span::raw(" ".repeat(INDENT))];
            for column in 0..columns {
                let Some((key, meaning)) = listed.get(row + column * rows) else {
                    break;
                };
                // Only between columns, so no row carries trailing blanks a selection would pick up.
                if column > 0 {
                    spans.push(Span::raw(" ".repeat(GUTTER)));
                }
                let key = head_of(key, key_column);
                let gap = key_column - key.chars().count();
                spans.push(Span::styled(
                    key,
                    Style::default().fg(theme::brand_primary()),
                ));
                if meaning_column == 0 {
                    continue;
                }
                spans.push(Span::raw(" ".repeat(gap + 2)));
                let shown = head_of(meaning, meaning_column);
                let padding = meaning_column - shown.chars().count();
                spans.push(Span::styled(shown, dim()));
                // Padded only where another column follows, for the same reason as the gutter.
                if row + (column + 1) * rows < listed.len() {
                    spans.push(Span::raw(" ".repeat(padding)));
                }
            }
            Line::from(spans)
        })
        .collect()
}

/// One row per workspace entry a reference could name.
///
/// A directory is dimmer than a file and keeps its trailing slash, because the two are chosen for
/// different reasons: a file is what a reference ends at, and a directory is somewhere to keep
/// typing. Nothing here says what a file contains, only that it exists.
///
/// Drawn through [`bravebot_agent::confirm::shown_name`], the same marking a vouch prompt gives a
/// path, so two names that differ only by whitespace or a character that draws as nothing cannot
/// draw as the same row (NAME-4). A pick still writes `entry.path` itself, unmarked, which is
/// what NAME-8 governs; only the row drawn here is marked.
pub(super) fn entry_lines(
    session: &Session,
    offered: &[bravebot_mentions::Entry],
) -> Vec<Line<'static>> {
    let highlighted = session.highlighted_entry();
    offered
        .iter()
        .map(|entry| {
            let chosen = Some(entry) == highlighted.as_ref();
            let colour = if entry.is_directory {
                Style::default().fg(theme::accent())
            } else {
                Style::default().fg(theme::brand_primary())
            };
            let style = if chosen {
                colour.add_modifier(Modifier::BOLD)
            } else {
                colour
            };

            let mut spans = vec![
                Span::styled(if chosen { "  ❯ " } else { "    " }, style),
                Span::styled(
                    bravebot_agent::confirm::shown_name(entry.path.trim_end_matches('/')),
                    style,
                ),
            ];
            // A directory's trailing slash is drawn plain, outside whatever quoting marking the
            // rest of the name added (NAME-4): marking it with the slash still on would put the
            // slash inside the quotes, where the pick below does not look for it.
            if entry.is_directory {
                spans.push(Span::styled("/", style));
            }
            // A session says what it is, since its name is an id nobody chooses by.
            if let Some(note) = &entry.note {
                spans.push(Span::styled(format!("  {note}"), dim()));
            }
            Line::from(spans)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::Session;
    use ratatui::buffer::Buffer;
    use ratatui::layout::Rect;
    use ratatui::widgets::Widget;

    /// The row as a terminal actually displays it: one glyph per cell, which is what tells two
    /// names apart (or fails to) rather than the underlying bytes, which always differ.
    const WIDTH: u16 = 40;

    fn drawn_row(entry: &bravebot_mentions::Entry) -> String {
        let session = Session::new("none");
        let line = entry_lines(&session, std::slice::from_ref(entry))
            .into_iter()
            .next()
            .expect("one row");
        let area = Rect::new(0, 0, WIDTH, 1);
        let mut buffer = Buffer::empty(area);
        line.render(area, &mut buffer);
        (0..WIDTH)
            .map(|column| buffer[(column, 0)].symbol())
            .collect::<String>()
            .trim_end()
            .to_string()
    }

    fn file_entry(path: &str) -> bravebot_mentions::Entry {
        bravebot_mentions::Entry {
            path: path.to_string(),
            kind: bravebot_mentions::Kind::File,
            is_directory: false,
            note: None,
            title: None,
        }
    }

    fn dir_entry(path: &str) -> bravebot_mentions::Entry {
        bravebot_mentions::Entry {
            path: path.to_string(),
            kind: bravebot_mentions::Kind::Directory,
            is_directory: true,
            note: None,
            title: None,
        }
    }

    /// NAME-4: two entries whose names differ only by whitespace or a character that draws as
    /// nothing must not draw as the same row, the same claim PROMPT-1 already pins for a vouch
    /// prompt's own use of `shown_name`.
    #[test]
    fn two_names_that_differ_only_by_an_invisible_character_draw_differently() {
        let pairs = [
            ("ab.md", "a\u{09}b.md"),
            ("ab.md", "a\u{200b}b.md"),
            ("a\u{09}b.md", "a\u{200b}b.md"),
            ("a b.md", "a\u{a0}b.md"),
            ("a b.md", "a\u{3000}b.md"),
            ("a b.md", "a\u{202f}b.md"),
        ];
        for (one, other) in pairs {
            assert_ne!(
                drawn_row(&file_entry(one)),
                drawn_row(&file_entry(other)),
                "{one:?} and {other:?} drew the same row"
            );
        }
    }

    /// The common case, a name with nothing to mark, draws exactly as it is typed: this fix must
    /// not make an ordinary file name unrecognisable.
    #[test]
    fn a_plain_name_draws_as_it_is() {
        assert_eq!(drawn_row(&file_entry("notes.md")), "    notes.md");
    }

    /// NAME-4: a directory's trailing slash is taken off before marking and put back after,
    /// outside any quoting, the same as the window's bridge already does
    /// (`bravebot_ui_bridge::mentions::offer`). Marking the slash along with the rest of the name
    /// would put it inside the quotes, where a pick looking for it at the end would not find it.
    #[test]
    fn a_marked_directorys_trailing_slash_is_drawn_outside_any_quoting() {
        let marked = bravebot_agent::confirm::shown_name("a\u{200b}b");
        assert_eq!(
            drawn_row(&dir_entry("a\u{200b}b/")),
            format!("    {marked}/"),
            "the slash was not drawn plain, outside the marked name"
        );
    }

    /// The common case for a directory: nothing to mark, the trailing slash stays, unaffected by
    /// the split that marking a name needs.
    #[test]
    fn a_plain_directorys_name_draws_with_its_slash() {
        assert_eq!(drawn_row(&dir_entry("src/")), "    src/");
    }
}
