//! The watching view: the list of delegates, asides and command outputs, and the one opened
//! from it.

use bravebot_i18n::t;
use ratatui::Frame;
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Borders, Clear, Paragraph, Wrap};
use unicode_width::UnicodeWidthStr;

use crate::state::{Delegate, Hit, Laid, Output, Session, Target, WatchScope, Watched};
use crate::theme;

use super::transcript::{assistant_lines, draw_transcript, link_references};
use super::{
    QUARANTINE_BAR, TURN_MARKER, dim, head_of, highlight_selection, marked_rows, one_line,
};
use crate::text_links::Marks;

/// Draw the delegate view: the list of them, or the one somebody opened.
///
/// Two screens rather than one with a panel, because they answer different questions. The list
/// answers which delegate, and is read once; the delegate answers what it is doing, and is read
/// for as long as it runs.
pub(super) fn draw_watching(frame: &mut Frame, session: &Session) -> Laid {
    if session.listing_delegates() {
        return draw_delegate_list(frame, session);
    }
    if let Some(aside) = session.watched_aside() {
        return draw_aside(frame, session, aside);
    }
    if let Some(output) = session.watched_output() {
        return draw_output(frame, session, output);
    }

    let areas = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(2), // which delegate, and what it was asked
            Constraint::Min(1),    // its own lines
            Constraint::Length(1), // footer
        ])
        .split(frame.area());

    let back = draw_delegate_head(frame, areas[0], session);
    let mut laid = draw_transcript(frame, areas[1], session);
    draw_watching_footer(frame, areas[2], session);
    laid.hint_row = Some(crate::state::HintRow {
        area: areas[2],
        taken: false,
    });
    // The label is the interface's own and not text of the view, so a copy leaves it out.
    if let Some(back) = back {
        laid.targets
            .push(Target::on_screen(back.clickable, Hit::Back));
        laid.chrome.push(back.label);
    }

    highlight_selection(frame, session, &laid);

    laid
}

/// Draw a question asked beside the work, and the answer it came back with.
///
/// The same shape as a delegate's view and a command's: a header saying what this is, the thing
/// itself, and a footer with the way out. What differs is that both halves are drawn, because a
/// question with no answer under it is half of what a person came here to read, and the answer
/// alone stops making sense the moment there is more than one aside in the list.
///
/// The question is drawn the way a prompt is drawn in the transcript and the answer the way a
/// reply is, so somebody arriving here reads it as the exchange it is. That it is an exchange the
/// conversation never had is what the header says.
fn draw_aside(
    frame: &mut Frame,
    session: &Session,
    aside: &bravebot_session::sessions::Aside,
) -> Laid {
    let areas = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(2), // what this is, and whether the record keeps it
            Constraint::Min(1),    // the question and the answer
            Constraint::Length(1), // footer
        ])
        .split(frame.area());

    frame.render_widget(
        Paragraph::new(vec![
            Line::from(vec![
                Span::styled(
                    format!("{TURN_MARKER} "),
                    Style::default().fg(theme::brand_primary()),
                ),
                Span::styled(
                    t!(watching_aside_head),
                    Style::default().add_modifier(Modifier::BOLD),
                ),
            ]),
            // Said here as well as on the row, because the row is a line in a list and this is
            // the screen somebody reads the answer on. An answer the record will not keep is
            // worth knowing about while it is still on the screen to copy.
            Line::from(Span::styled(
                match aside.kept {
                    true => format!("  {}", t!(watching_aside_answer)),
                    false => format!("  {}", t!(watching_aside_not_kept)),
                },
                match aside.kept {
                    true => dim(),
                    false => Style::default().fg(theme::running()),
                },
            )),
        ]),
        areas[0],
    );

    let mut lines: Vec<Line> = Vec::new();
    lines.push(Line::from(Span::styled(
        format!("  {}", t!(watching_aside_question)),
        dim(),
    )));
    for (index, text) in aside.question.lines().enumerate() {
        let prefix = if index == 0 { "> " } else { "  " };
        lines.push(Line::from(Span::styled(
            format!("{prefix}{text}"),
            Style::default().fg(theme::brand_primary()),
        )));
    }
    lines.push(Line::raw(""));
    match &aside.answer {
        Some(answer) => lines.extend(assistant_lines(
            answer,
            areas[1].width,
            Marks::references(session.repository().is_some()),
        )),
        // A resumed aside whose answer the record could not hold. Said rather than drawn as an
        // empty screen, which reads as an answer that was never given.
        None => lines.push(Line::from(Span::styled(
            format!("  {}", t!(watching_aside_gone)),
            dim(),
        ))),
    }

    // Counted back from the end, the way the transcript is, so the same keys walk back through a
    // long answer. Counted in drawn rows, because the paragraph wraps: an answer that is one long
    // line would otherwise be clipped at the edge of the screen.
    let paragraph = Paragraph::new(lines).wrap(Wrap { trim: false });
    let total = paragraph.line_count(areas[1].width) as u16;
    let offset = offset_from_end(total, areas[1].height, session.scroll);
    frame.render_widget(paragraph.scroll((offset, 0)), areas[1]);
    link_references(frame, areas[1], session);

    draw_watching_footer(frame, areas[2], session);
    highlight_selection(frame, session, &Laid::default());
    Laid::default()
}

/// Draw what one command printed, in full as far as it is kept.
///
/// The same shape as a delegate's view, because a person arriving here has already learned it:
/// a header saying what they are looking at, the lines, and a footer with the way out. What
/// differs is the header, which says which kind of view this is, because the agents list and the
/// outputs list share one view and one set of keys.
fn draw_output(frame: &mut Frame, session: &Session, output: &Output) -> Laid {
    let areas = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(2), // which command, and whether the model read it
            Constraint::Min(1),    // what it printed
            Constraint::Length(1), // footer
        ])
        .split(frame.area());

    // A job that has printed nothing makes no claim either way; the line below says where it is.
    let (standing, colour) = match output.read() {
        Some(true) => (format!("  {}", t!(watching_output_read)), theme::ok()),
        Some(false) => (format!("  {}", t!(watching_output_kept)), theme::running()),
        None => (String::new(), mark_for(&output.outcome).1),
    };
    frame.render_widget(
        Paragraph::new(vec![
            Line::from(vec![
                Span::styled(format!("{TURN_MARKER} "), Style::default().fg(colour)),
                Span::styled(
                    match &output.job {
                        Some(job) => t!(watching_output_job_head, name = job.label()),
                        None => t!(watching_output_head).to_string(),
                    },
                    Style::default().add_modifier(Modifier::BOLD),
                ),
                Span::styled(standing, Style::default().fg(colour)),
            ]),
            // The command and how it ended, both the driver's own record of what ran rather than
            // anything read out of what it printed. How it ended is here as well as on the row
            // because a view opened on a long log shows its last lines, and the verdict of a build
            // is not always in them.
            Line::from(vec![
                Span::styled(format!("  {}", one_line(&output.command)), dim()),
                // A job's from its state and this end's clock, which is what tells one still
                // running apart from a run stopped at its deadline: both carry the same mark.
                Span::styled(
                    format!(
                        "  {}",
                        match &output.job {
                            Some(job) => job.standing(&output.outcome),
                            None => output.outcome.summary(),
                        }
                    ),
                    Style::default().fg(mark_for(&output.outcome).1),
                ),
            ]),
        ]),
        areas[0],
    );

    // Marked on every row where the planner was kept from it, the way every other block of
    // content it was kept from is marked, and marked structurally rather than by a line of text
    // the content could imitate: the bar is in the margin on the next row too.
    let width = areas[1].width as usize;
    let margin = Span::styled(
        format!("  {QUARANTINE_BAR} "),
        Style::default().fg(theme::running()),
    );
    let mut lines: Vec<Line> = Vec::new();
    for line in &output.lines {
        let spans = [Span::styled(line.clone(), dim())];
        if output.read_by_the_planner {
            lines.extend(marked_rows(&Span::raw("  "), &spans, width));
        } else {
            lines.extend(marked_rows(&margin, &spans, width));
        }
    }
    // Said rather than silently dropped, for the same reason a truncated diff says so.
    if output.total > output.lines.len() {
        lines.push(Line::raw(""));
        lines.push(Line::from(Span::styled(
            format!(
                "  {}",
                t!(
                    watching_output_more,
                    count = output.total - output.lines.len()
                )
            ),
            dim(),
        )));
    }

    // What a running job has printed that no look has returned, behind the lines a look did,
    // always under the margin: the planner has not read these.
    for line in &output.live {
        let spans = [Span::styled(line.clone(), dim())];
        lines.extend(marked_rows(&margin, &spans, width));
    }
    if output.live_total > output.live.len() {
        lines.push(Line::from(Span::styled(
            format!(
                "  {}",
                t!(
                    watching_output_live_more,
                    count = output.live_total - output.live.len()
                )
            ),
            dim(),
        )));
    }

    // Counted back from the end, the way the transcript is, so a view opened on a long log starts
    // at the last thing the command said and the same keys walk back through it.
    let total = lines.len() as u16;
    let offset = offset_from_end(total, areas[1].height, session.scroll);
    frame.render_widget(Paragraph::new(lines).scroll((offset, 0)), areas[1]);

    draw_watching_footer(frame, areas[2], session);
    highlight_selection(frame, session, &Laid::default());
    Laid::default()
}

/// The first row to draw so that the last of `total` rows lands on the bottom row of `height`,
/// moved `scroll` rows back towards the start and never past it.
fn offset_from_end(total: u16, height: u16, scroll: u16) -> u16 {
    let max_offset = total.saturating_sub(height);
    max_offset.saturating_sub(scroll.min(max_offset))
}

/// Which delegate this is, and what it was asked to do.
///
/// Above its lines rather than in them, so it stays put while somebody reads back through a
/// delegate that has made hundreds of calls. The question a reader has at every row is which run
/// they are looking at, and a header that scrolled away would answer it only at the top.
///
/// The way back out is drawn at the right of the first row, where there is room for it beside the
/// words, and says where the cells it was drawn in are.
fn draw_delegate_head(frame: &mut Frame, area: Rect, session: &Session) -> Option<Back> {
    let delegate = session.watched_delegate()?;

    let head = if delegate.is_running() {
        Style::default().fg(theme::running())
    } else if delegate.failed() {
        Style::default().fg(theme::fail())
    } else {
        Style::default().fg(theme::ok())
    };

    frame.render_widget(
        Paragraph::new(vec![
            Line::from(vec![
                Span::styled(format!("{TURN_MARKER} "), head),
                Span::styled(
                    t!(
                        watching_footer,
                        kind = delegate.kind.clone(),
                        number = delegate.id.to_string()
                    ),
                    Style::default().add_modifier(Modifier::BOLD),
                ),
            ]),
            // What the planner asked for, released for a screen exactly as the target of any
            // other call is, and read by nothing.
            Line::from(Span::styled(
                format!("  {}", one_line(&delegate.task)),
                dim(),
            )),
        ]),
        area,
    );

    let words = TURN_MARKER.width()
        + 1
        + t!(
            watching_footer,
            kind = delegate.kind.clone(),
            number = delegate.id.to_string()
        )
        .width();
    let label = t!(watching_back);
    let wide = u16::try_from(label.width()).unwrap_or(u16::MAX);
    // Two blank cells either side of the words and one after the label, so that it is not read as
    // part of them. Where the mouse is not reported nothing reaches it, and it is not drawn.
    if !session.mouse_captured()
        || area.height == 0
        || (area.width as usize) < words + 2 + usize::from(wide) + 1
    {
        return None;
    }
    let drawn = Rect::new(area.right() - wide - 1, area.y, wide, 1);
    frame.render_widget(
        Paragraph::new(Span::styled(
            label.to_string(),
            Style::default().fg(theme::brand_primary()),
        )),
        drawn,
    );
    // A blank cell either side is part of what a click answers, which is a small target.
    let clickable = Rect::new(drawn.x - 1, drawn.y, wide + 2, 1).intersection(area);
    Some(Back {
        label: drawn,
        clickable,
    })
}

/// Where the way back out of a delegate's view is drawn.
struct Back {
    label: Rect,
    clickable: Rect,
}

/// The footer of one delegate's view: which one, how it is going, and the way out.
///
/// Nothing a model wrote is quoted here. The footer is the one row the interface speaks in its
/// own voice, and what the delegate was asked is above it where content belongs.
#[expect(
    clippy::too_many_lines,
    reason = "one footer for each state of the watch view"
)]
fn draw_watching_footer(frame: &mut Frame, area: Rect, session: &Session) {
    if let Some(draft) = &session.guidance {
        let hint = draft
            .warning
            .clone()
            .unwrap_or_else(|| t!(watching_guidance).to_string());
        let prefix = format!("{hint} › ");
        let room = usize::from(area.width)
            .saturating_sub(prefix.width())
            .max(1);
        let text = super::tail_of(&draft.line.text(), room);
        frame.render_widget(
            Paragraph::new(Line::from(vec![
                Span::styled(prefix, dim()),
                Span::raw(text),
            ])),
            area,
        );
        return;
    }
    let Some(watching) = session.watching() else {
        return;
    };

    // Which kind of view this is, said in the footer as well as in the header, because the agents
    // list holds asides and delegates and the row somebody stepped onto may not be the kind they
    // came from.
    let (name, standing, colour) = match session.watched() {
        Some(Watched::Delegate(delegate)) => {
            let (standing, colour) = if delegate.is_stopping() {
                (t!(watching_stopping), theme::running())
            } else if delegate.is_running() {
                (t!(watching_working), theme::running())
            } else if delegate.failed() {
                (t!(watching_failed), theme::fail())
            } else {
                (t!(watching_answered), theme::ok())
            };
            (
                t!(
                    watching_footer,
                    kind = delegate.kind.clone(),
                    number = delegate.id.to_string()
                ),
                standing.to_string(),
                colour,
            )
        }
        Some(Watched::Output(output)) => {
            let (standing, colour) = match output.read() {
                Some(true) => (t!(watching_output_read).to_string(), theme::ok()),
                Some(false) => (t!(watching_output_kept).to_string(), theme::running()),
                None => (
                    output
                        .job
                        .as_ref()
                        .map(|job| job.standing(&output.outcome))
                        .unwrap_or_default(),
                    mark_for(&output.outcome).1,
                ),
            };
            let name = match &output.job {
                Some(job) => t!(watching_footer_job, name = job.label()),
                None => t!(watching_list_command).to_string(),
            };
            (name, standing, colour)
        }
        // An aside is answered by the time it is a row, so what the standing says is whether the
        // record keeps it, which is the one thing about it a person cannot work out from the bytes.
        Some(Watched::Aside(aside)) => {
            let (standing, colour) = if aside.kept {
                (t!(watching_row_kept_answer), theme::ok())
            } else {
                (t!(watching_row_screen_only), theme::running())
            };
            (
                t!(watching_list_aside).to_string(),
                standing.to_string(),
                colour,
            )
        }
        None => return,
    };

    let mut spans = vec![
        Span::styled(
            format!("  {name}"),
            Style::default().fg(theme::brand_primary()),
        ),
        Span::styled(format!("  ·  {standing}"), Style::default().fg(colour)),
    ];

    // Where it sits among the others, and the keys for moving, only where there are others. One
    // row has no position to be in and nowhere to move to. `q` goes back only to a list the row
    // was opened from, and closes a row the view opened straight onto.
    let total = session.watchable().len();
    if total > 1 {
        spans.push(Span::styled(
            format!(
                "  ·  {}",
                t!(watching_position, at = watching.at + 1, total = total)
            ),
            dim(),
        ));
        let keys = if watching.from_list {
            t!(watching_keys_back)
        } else {
            t!(watching_keys)
        };
        spans.push(Span::styled(format!("  ·  {keys}"), dim()));
    } else {
        spans.push(Span::styled(
            format!("  ·  {}", t!(watching_keys_one)),
            dim(),
        ));
    }
    if let Some(Watched::Delegate(delegate)) = session.watched()
        && delegate.is_running()
        && !delegate.is_stopping()
    {
        spans.push(Span::styled(
            format!("  ·  {}", t!(watching_keys_stop)),
            dim(),
        ));
    }

    frame.render_widget(Paragraph::new(Line::from(spans)), area);
}

/// Draw the list of delegates: a panel over the session, and the highlight on the one that would
/// open.
///
/// Every delegate the session has spawned, in the order they were spawned, whether it is working
/// or finished. A list that dropped the finished ones would lose exactly the runs somebody comes
/// looking for after the fact.
///
/// A panel rather than the screen, because the list is a question with a handful of answers and
/// the transcript behind it is what a person picking one is reading. The box is still not drawn
/// and no key reaches it: what stands behind the panel is the session, not something to type at.
fn draw_delegate_list(frame: &mut Frame, session: &Session) -> Laid {
    let laid = draw_transcript(frame, frame.area(), session);

    let watchable = session.watchable();
    // The session is the first row, so the panel is one taller than what it lists and the
    // highlight is counted over the rows rather than over the things.
    let rows = watchable.len() + 1;
    let at = session.list_highlight();
    let area = delegate_panel(frame.area(), rows);
    frame.render_widget(Clear, area);

    // The theme's own colours rather than the terminal's, the way every other panel here is
    // painted. `Clear` only empties the cells, so without this the panel is drawn on whatever the
    // terminal's default background is and a theme chosen for readability stops applying.
    let title = match session.watch_scope() {
        WatchScope::Agents => t!(watching_list_title),
        WatchScope::Outputs => t!(watching_outputs_title),
    };
    let block = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(theme::brand_primary()))
        .title(Span::styled(
            format!(" {title} "),
            Style::default()
                .fg(theme::brand_primary())
                .add_modifier(Modifier::BOLD),
        ))
        .style(Style::default().bg(theme::background()).fg(theme::text()));
    let inside = block.inner(area);
    frame.render_widget(block, area);

    let layout = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Min(1),    // the delegates
            Constraint::Length(1), // blank
            Constraint::Length(1), // keys
        ])
        .split(inside);

    // The window follows the highlight, so a session that has spawned more delegates than the
    // panel is tall still opens on the one the cursor is on.
    let visible = (layout[0].height as usize).max(1);
    let first = window_start(rows, at, visible);
    let width = layout[0].width as usize;
    let drawn: Vec<Line> = std::iter::once(session_row(at == 0, width))
        .chain(watchable.iter().enumerate().map(|(index, row)| {
            let highlighted = at == index + 1;
            match row {
                Watched::Aside(aside) => aside_row(aside, highlighted, width),
                Watched::Delegate(delegate) => delegate_row(delegate, highlighted, width),
                Watched::Output(output) => output_row(output, highlighted, width),
            }
        }))
        .skip(first)
        .take(visible)
        .collect();
    frame.render_widget(Paragraph::new(drawn), layout[0]);

    frame.render_widget(
        Paragraph::new(Line::from(Span::styled(
            format!(" {}", t!(watching_list_keys)),
            Style::default().fg(theme::muted()),
        ))),
        layout[2],
    );

    highlight_selection(frame, session, &laid);

    laid
}

/// A centred panel sized to the delegates, never larger than the terminal.
///
/// Sized to what it holds rather than to the screen: a session with two delegates gets a panel
/// two rows tall, and the transcript behind it stays readable.
fn delegate_panel(area: Rect, rows: usize) -> Rect {
    let available = area.width.saturating_sub(4);
    let width = available.min(76).max(available.min(32));
    // Borders, the blank above the key row, and the key row.
    let outside = area.height.saturating_sub(2).max(1);
    let height = (rows as u16)
        .saturating_add(4)
        .min(outside)
        .max(outside.min(5));

    Rect {
        x: area.x + (area.width.saturating_sub(width)) / 2,
        y: area.y + (area.height.saturating_sub(height)) / 2,
        width,
        height,
    }
}

/// Where a window of `visible` rows starts with the cursor inside it.
fn window_start(rows: usize, cursor: usize, visible: usize) -> usize {
    if rows <= visible {
        return 0;
    }
    cursor
        .saturating_sub(visible.saturating_sub(1))
        .min(rows - visible)
}

/// The first row of the list: the conversation the delegates were spawned from.
///
/// Here because the way back was the one destination the list did not offer. Somebody comparing
/// two delegates could reach either, and reaching the thing they were reading before meant
/// leaving the mode by a key that is not on any row.
///
/// Drawn in the same columns as a delegate's row, and with no count, because it is a place to go
/// rather than a run that has done any work.
fn session_row(highlighted: bool, width: usize) -> Line<'static> {
    let (mark_style, name_style, detail) =
        row_styles(highlighted, Style::default().fg(theme::brand_primary()));

    let name = t!(watching_list_session);
    let about = t!(watching_list_session_detail);
    let spent = 4 + NAME_COLUMN + 2;
    let room = width.saturating_sub(spent);
    let about: String = match about.chars().count() > room {
        true => about.chars().take(room).collect(),
        false => about.to_string(),
    };

    let line = Line::from(vec![
        Span::styled(format!("  {TURN_MARKER} "), mark_style),
        Span::styled(format!("{name:<NAME_COLUMN$}"), name_style),
        Span::styled(about, detail),
    ]);
    picked(line, highlighted)
}

/// Wide enough for the longest kind and a two-digit number, so every task starts in one column
/// and the rows read as a table rather than as a ragged list.
const NAME_COLUMN: usize = 14;

/// One row for a question asked beside the work: what was asked, and whether the answer is kept.
///
/// The question is on the row for the reason a delegate's task is on its own: two asides are
/// otherwise identical, and which one somebody wants is the whole question the list is answering.
///
/// The mark is the one a delegate that answered carries, because that is what happened: the
/// question was asked and came back. What the word beside it says is whether the answer outlives
/// the session, which is the one thing about an aside a person cannot see by reading it.
fn aside_row(
    aside: &bravebot_session::sessions::Aside,
    highlighted: bool,
    width: usize,
) -> Line<'static> {
    let (standing, standing_colour) = if aside.kept {
        (t!(watching_row_kept_answer), theme::ok())
    } else {
        (t!(watching_row_screen_only), theme::running())
    };

    let name = t!(watching_list_aside);

    let column = standing_column();
    let spent = 4 + NAME_COLUMN + column + 4;
    let room = width.saturating_sub(spent);
    let question = padded(&one_line(&aside.question), room);

    let (mark_style, name_style, detail) =
        row_styles(highlighted, Style::default().fg(theme::ok()));
    let standing_style = if highlighted {
        detail
    } else {
        Style::default().fg(standing_colour)
    };

    let line = Line::from(vec![
        Span::styled("  ✓ ".to_string(), mark_style),
        Span::styled(format!("{name:<NAME_COLUMN$}"), name_style),
        Span::styled(format!("{question}  "), detail),
        Span::styled(in_cells(standing, column), standing_style),
    ]);
    picked(line, highlighted)
}

/// One delegate on the list: how it is going, what it is, what it was asked, and how much it has
/// done.
///
/// The task is on the row because two delegates of the same kind are otherwise identical, and
/// which one somebody wants is the whole question the list is answering.
///
/// The row that would open is filled edge to edge rather than pointed at. A mark beside a short
/// name reads as decoration on the text; a bar reads as the row being chosen, which is what it is.
fn delegate_row(delegate: &Delegate, highlighted: bool, width: usize) -> Line<'static> {
    // The glyph carries the standing on the bar as well as off it, so the row under the cursor
    // does not have to spend a colour the highlight has already taken.
    let (mark, colour) = if delegate.is_running() {
        ("●", theme::running())
    } else if delegate.failed() {
        ("✗", theme::fail())
    } else {
        ("✓", theme::ok())
    };

    let name = format!("{} {}", delegate.kind, delegate.id);
    let calls = t!(watching_calls, count = delegate.calls);

    // The task takes whatever the row has left, so a narrow terminal loses the end of a sentence
    // rather than the count saying how much the run has done. Padded as well as cut, so the
    // counts line up down the right edge and read as a column.
    let spent = 4 + NAME_COLUMN + calls.chars().count() + 4;
    let room = width.saturating_sub(spent);
    let task = padded(&one_line(&delegate.task), room);

    let (mark_style, name_style, detail) = row_styles(highlighted, Style::default().fg(colour));

    let line = Line::from(vec![
        Span::styled(format!("  {mark} "), mark_style),
        Span::styled(format!("{name:<NAME_COLUMN$}"), name_style),
        Span::styled(format!("{task}  "), detail),
        Span::styled(calls, detail),
    ]);
    picked(line, highlighted)
}

/// How wide the word saying where a row's record stands is drawn, so the column after it still
/// lines up down the right edge.
///
/// The widest of the words a row can draw in this language, in terminal cells: whether an aside's
/// answer is kept or on the screen only, and whether the planner read a command's output. The
/// words differ in length between languages, so the width is taken from them and is not a
/// constant.
fn standing_column() -> usize {
    [
        t!(watching_row_kept_answer),
        t!(watching_row_screen_only),
        t!(watching_row_read),
        t!(watching_row_kept),
    ]
    .into_iter()
    .map(|word| word.width())
    .max()
    .unwrap_or(0)
}

/// `word` padded with spaces to `cells` terminal cells. Never cut: a word wider than the column
/// is drawn whole.
fn in_cells(word: &str, cells: usize) -> String {
    let padding = cells.saturating_sub(word.width());
    format!("{word}{}", " ".repeat(padding))
}

/// One row for what a command printed: how the run ended, what ran, whether the planner read it,
/// and how much it printed.
///
/// The glyph says how it ended, in the same three marks a delegate's row uses, because a row that
/// gives only the line count leaves a person unable to tell the build that passed from the one
/// that failed. Whether the planner read the output is beside the count, in a word:
/// it is the thing the whole design turns on, and a second glyph competing with the first says it
/// to nobody who has not been told what the glyphs mean.
fn output_row(output: &Output, highlighted: bool, width: usize) -> Line<'static> {
    let (mark, colour) = mark_for(&output.outcome);
    let (standing, standing_colour) = match output.read() {
        Some(true) => (t!(watching_row_read).to_string(), theme::ok()),
        Some(false) => (t!(watching_row_kept).to_string(), theme::running()),
        None => (String::new(), theme::muted()),
    };

    // A job says so in the column a delegate's kind goes in, and leads its line with the name the
    // planner reads it by, which is what tells two runs of the same line apart.
    let (name, command) = match &output.job {
        Some(job) => (
            t!(watching_list_job).to_string(),
            format!("{}  {}", job.label(), one_line(&output.command)),
        ),
        None => (
            t!(watching_list_command).to_string(),
            one_line(&output.command),
        ),
    };
    let count = t!(watching_lines, count = output.total);

    let column = standing_column();
    let spent = 4 + NAME_COLUMN + column + count.chars().count() + 6;
    let room = width.saturating_sub(spent);
    let command = padded(&command, room);

    let (mark_style, name_style, detail) = row_styles(highlighted, Style::default().fg(colour));
    let standing_style = if highlighted {
        detail
    } else {
        Style::default().fg(standing_colour)
    };

    let line = Line::from(vec![
        Span::styled(format!("  {mark} "), mark_style),
        Span::styled(format!("{name:<NAME_COLUMN$}"), name_style),
        Span::styled(format!("{command}  "), detail),
        Span::styled(format!("{}  ", in_cells(&standing, column)), standing_style),
        Span::styled(count, detail),
    ]);
    picked(line, highlighted)
}

/// A column of a list row cut to `room` with an ellipsis, or padded to it with spaces, so the
/// column after it starts at the same place on every row. With no room the ellipsis alone is
/// drawn. `text` is one line already: [`head_of`] cuts whatever follows a line break as overflow.
pub(super) fn padded(text: &str, room: usize) -> String {
    let cut = head_of(text, room);
    let padding = room.saturating_sub(cut.chars().count());
    cut + &" ".repeat(padding)
}

/// The mark, name and detail styles of a list row, for the row that would open or any other.
fn row_styles(highlighted: bool, plain_mark: Style) -> (Style, Style, Style) {
    if highlighted {
        let on_bar = Style::default().fg(theme::on_primary());
        (on_bar, on_bar.add_modifier(Modifier::BOLD), on_bar)
    } else {
        (plain_mark, Style::default().fg(theme::text()), dim())
    }
}

/// The row filled edge to edge where it is the one that would open.
fn picked(line: Line<'static>, highlighted: bool) -> Line<'static> {
    match highlighted {
        true => line.style(theme::picked_out()),
        false => line,
    }
}

/// The mark and the colour for how a command ended.
///
/// A run stopped at the wall-clock limit, or by the person, keeps the mark and the colour of one
/// still working, because that is what it was doing when it was stopped: a server told to serve a
/// page prints as it goes and never exits, and drawing that as a failure would say something about
/// the program that is not true.
fn mark_for(outcome: &bravebot_agent::report::Outcome) -> (&'static str, ratatui::style::Color) {
    use bravebot_agent::report::Outcome;
    match outcome {
        // The mark of how the program ended: the capture is a separate fact the line's words carry.
        Outcome::Incomplete { ended, .. } => mark_for(ended),
        Outcome::Succeeded | Outcome::Closed { .. } | Outcome::Handled { .. } => ("✓", theme::ok()),
        Outcome::Failed { .. } | Outcome::StoppedBySignal { .. } => ("✗", theme::fail()),
        Outcome::Stopped(_)
        | Outcome::StoppedAtTheCeiling(_)
        | Outcome::StoppedByTheUser(_)
        | Outcome::Running { .. } => ("●", theme::running()),
    }
}
