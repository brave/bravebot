//! An inline interactive list selector drawn directly on stderr without taking an alternate screen.
//!
//! Used where a person chooses one option from a list before a session opens, such as `bravebot auth
//! login`, `bravebot auth login gateway`, and first-run onboarding. The selector moves the cursor
//! with arrows or `j`/`k`, confirms with Enter, and cancels with Esc, `q`, Ctrl-C or Ctrl-D. When
//! the terminal cannot enter raw mode, `TERM=dumb`, or the terminal is too small to fit the
//! highlighted entry, it returns [`SelectOutcome::Unavailable`] so the caller can fall back to
//! line-based prompting.
//!
//! Nothing labelled is involved: options are fixed catalog strings, provider ids, or model names
//! shown to the person at the terminal.

use ratatui::crossterm::cursor::{Hide, MoveToColumn, MoveUp, Show};
use ratatui::crossterm::event::{
    self, Event as TermEvent, KeyCode, KeyEvent, KeyEventKind, KeyModifiers,
};
use ratatui::crossterm::style::{Attribute, Color, ResetColor, SetAttribute, SetForegroundColor};
use ratatui::crossterm::terminal::{
    Clear, ClearType, disable_raw_mode, enable_raw_mode, size as terminal_size,
};
use ratatui::crossterm::{execute, queue};
use std::io::{self, Write};
use unicode_width::UnicodeWidthStr;

use crate::wrap::wrap;

/// Minimum terminal width required for the inline selector to render legibly.
const MIN_WIDTH: usize = 12;

/// One selectable entry in an inline list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SelectOption {
    /// The primary name of this option, drawn in the left column.
    pub label: String,
    /// A concise explanation shown beside or under the label.
    pub description: String,
    /// Optional status shown after the description, such as `"signed in"` or `"recommended"`.
    pub badge: Option<String>,
}

/// Configuration for an inline list prompt.
#[derive(Debug, Clone)]
pub struct SelectPrompt<'a> {
    /// Heading shown above the list.
    pub title: &'a str,
    /// Optional explanatory line shown under the heading.
    pub subtitle: Option<&'a str>,
    /// Options offered in order.
    pub options: &'a [SelectOption],
    /// Index highlighted when the list opens, clamped to `options`.
    pub initial: usize,
    /// Key hint line shown under the list.
    pub footer: &'a str,
}

/// What the inline selector ended with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SelectOutcome {
    /// The person confirmed the option at this index.
    Selected(usize),
    /// The person cancelled with Esc, `q`, Ctrl-C or Ctrl-D.
    Cancelled,
    /// Raw mode could not be enabled, `TERM=dumb`, the terminal is too small, or the list is empty.
    Unavailable,
}

/// Result of handling one key event in [`InlineSelectState`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Action {
    /// Selection moved; redraw.
    Moved,
    /// Confirmed the option at this index.
    Confirm(usize),
    /// Cancelled selection.
    Cancel,
    /// Key did not change state.
    Ignore,
}

/// Navigation state for an inline list, kept independent of terminal I/O so tests can drive it
/// directly.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct InlineSelectState {
    selected: usize,
    scroll: usize,
    len: usize,
}

impl InlineSelectState {
    pub(crate) fn new(len: usize, initial: usize) -> Self {
        let selected = if len == 0 { 0 } else { initial.min(len - 1) };
        Self {
            selected,
            scroll: 0,
            len,
        }
    }

    pub(crate) fn selected(&self) -> usize {
        self.selected
    }

    /// Apply a key event and update the selected index.
    pub(crate) fn handle_key(&mut self, code: KeyCode, modifiers: KeyModifiers) -> Action {
        if self.len == 0 {
            return Action::Cancel;
        }
        let ctrl = modifiers.contains(KeyModifiers::CONTROL);
        match code {
            KeyCode::Char('c') | KeyCode::Char('d') if ctrl => Action::Cancel,
            KeyCode::Esc => Action::Cancel,
            KeyCode::Char('q') if !ctrl => Action::Cancel,
            KeyCode::Enter => Action::Confirm(self.selected),
            KeyCode::Char('j') if ctrl => Action::Confirm(self.selected),
            KeyCode::Up => self.move_to(self.selected.saturating_sub(1)),
            KeyCode::Down => self.move_to((self.selected + 1).min(self.len - 1)),
            KeyCode::Char('k') if !ctrl => self.move_to(self.selected.saturating_sub(1)),
            KeyCode::Char('j') if !ctrl => self.move_to((self.selected + 1).min(self.len - 1)),
            KeyCode::Char('p') if ctrl => self.move_to(self.selected.saturating_sub(1)),
            KeyCode::Char('n') if ctrl => self.move_to((self.selected + 1).min(self.len - 1)),
            KeyCode::Home => self.move_to(0),
            KeyCode::End => self.move_to(self.len - 1),
            KeyCode::PageUp => self.move_to(self.selected.saturating_sub(5)),
            KeyCode::PageDown => self.move_to((self.selected + 5).min(self.len - 1)),
            KeyCode::Char(digit @ '1'..='9') if !ctrl => {
                let target = usize::from(digit as u8 - b'1');
                if target < self.len {
                    self.move_to(target)
                } else {
                    Action::Ignore
                }
            }
            _ => Action::Ignore,
        }
    }

    fn move_to(&mut self, target: usize) -> Action {
        if target == self.selected {
            return Action::Ignore;
        }
        self.selected = target;
        Action::Moved
    }

    /// Choose a contiguous slice of options containing `self.selected` whose physical rendered
    /// height (including scroll hints) fits inside `available_rows`, updating `self.scroll`.
    /// Returns `None` if even the highlighted option alone cannot fit.
    pub(crate) fn fit_window(
        &mut self,
        option_heights: &[usize],
        available_rows: usize,
    ) -> Option<std::ops::Range<usize>> {
        let len = option_heights.len().min(self.len);
        if len == 0 || self.selected >= len {
            return None;
        }
        let selected_height = option_heights[self.selected];
        let hint_for =
            |start: usize, end: usize| -> usize { usize::from(start > 0) + usize::from(end < len) };
        let min_hints = hint_for(self.selected, self.selected + 1);
        if selected_height + min_hints > available_rows {
            return None;
        }

        // Start from `self.scroll` clamped to `self.selected` so downward motion scrolls smoothly.
        let mut start = self.scroll.min(self.selected);
        let mut end = self.selected + 1;

        // Shrink `start` forward until `start..end` (with its scroll hints) fits.
        loop {
            let body: usize = option_heights[start..end].iter().sum();
            if body + hint_for(start, end) <= available_rows {
                break;
            }
            if start < self.selected {
                start += 1;
            } else {
                return None;
            }
        }

        // Grow downward as far as physical rows allow.
        while end < len {
            let next_end = end + 1;
            let body: usize = option_heights[start..next_end].iter().sum();
            if body + hint_for(start, next_end) <= available_rows {
                end = next_end;
            } else {
                break;
            }
        }

        // Then fill any remaining space upward.
        while start > 0 {
            let prev_start = start - 1;
            let body: usize = option_heights[prev_start..end].iter().sum();
            if body + hint_for(prev_start, end) <= available_rows {
                start = prev_start;
            } else {
                break;
            }
        }

        self.scroll = start;
        Some(start..end)
    }
}

/// Restores raw mode and cursor visibility when dropped, including on early return or panic.
struct RawModeGuard;

impl RawModeGuard {
    fn enter(out: &mut impl Write) -> io::Result<Self> {
        enable_raw_mode()?;
        if let Err(err) = execute!(out, Hide) {
            drop(disable_raw_mode());
            return Err(err);
        }
        Ok(Self)
    }
}

impl Drop for RawModeGuard {
    fn drop(&mut self) {
        let mut stderr = io::stderr();
        drop(execute!(stderr, Show));
        drop(disable_raw_mode());
    }
}

/// Whether `TERM` says the terminal cannot move the cursor or render an interactive list.
fn is_dumb_terminal() -> bool {
    std::env::var_os("TERM").is_some_and(|term| term == "dumb")
}

/// Whether the environment can run the inline selector before any expensive discovery work begins.
pub fn is_available() -> bool {
    !is_dumb_terminal()
}

/// Resolve terminal dimensions, falling back to 80x24 when the PTY reports 0x0 (e.g. unsized `script`).
fn effective_size(reported: Option<(u16, u16)>) -> (u16, u16) {
    match reported {
        Some((cols, rows)) => (
            if cols == 0 { 80 } else { cols },
            if rows == 0 { 24 } else { rows },
        ),
        None => (80, 24),
    }
}

/// One pre-formatted visual line ready to be written to the terminal, with its style role.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct RenderedLine {
    pub(crate) kind: LineKind,
    pub(crate) plain: String,
    pub(crate) label_part: Option<String>,
    pub(crate) desc_part: Option<String>,
    pub(crate) badge_part: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum LineKind {
    Title,
    Subtitle,
    Blank,
    SelectedOption,
    Option,
    SelectedContinuation,
    Continuation,
    ScrollHint,
    Footer,
}

impl RenderedLine {
    fn simple(kind: LineKind, text: impl Into<String>) -> Self {
        Self {
            kind,
            plain: text.into(),
            label_part: None,
            desc_part: None,
            badge_part: None,
        }
    }
}

/// Column geometry shared across all options in a single layout pass.
struct OptionLayout {
    width: usize,
    max_label: usize,
    inline_desc_col: usize,
    can_inline_desc: bool,
}

impl OptionLayout {
    fn for_prompt(prompt: &SelectPrompt<'_>, width: usize) -> Self {
        let max_label = prompt
            .options
            .iter()
            .map(|opt| opt.label.width())
            .max()
            .unwrap_or(0)
            .min(26);
        let prefix_width = 4usize;
        let inline_desc_col = prefix_width + max_label + 2;
        let can_inline_desc = width >= inline_desc_col + 18;
        Self {
            width,
            max_label,
            inline_desc_col,
            can_inline_desc,
        }
    }
}

fn header_lines(prompt: &SelectPrompt<'_>, width: usize) -> Vec<RenderedLine> {
    let mut lines = Vec::new();
    for row in wrap(prompt.title, width, 0).rows {
        lines.push(RenderedLine::simple(LineKind::Title, row));
    }
    if let Some(subtitle) = prompt.subtitle
        && !subtitle.is_empty()
    {
        for row in wrap(subtitle, width, 0).rows {
            lines.push(RenderedLine::simple(LineKind::Subtitle, row));
        }
    }
    lines.push(RenderedLine::simple(LineKind::Blank, String::new()));
    lines
}

fn footer_lines(prompt: &SelectPrompt<'_>, width: usize) -> Vec<RenderedLine> {
    let mut lines = vec![RenderedLine::simple(LineKind::Blank, String::new())];
    if !prompt.footer.is_empty() {
        let footer = format!("  {}", prompt.footer);
        for row in wrap(&footer, width, 0).rows {
            lines.push(RenderedLine::simple(LineKind::Footer, row));
        }
    }
    lines
}

fn format_desc_with_badge(opt: &SelectOption) -> String {
    match &opt.badge {
        Some(badge) if !badge.is_empty() => {
            if opt.description.is_empty() {
                format!("({badge})")
            } else {
                format!("{} ({badge})", opt.description)
            }
        }
        _ => opt.description.clone(),
    }
}

fn option_lines(opt: &SelectOption, is_selected: bool, layout: &OptionLayout) -> Vec<RenderedLine> {
    let prefix = if is_selected { "  ▸ " } else { "    " };
    if opt.description.is_empty() && opt.badge.is_none() {
        return label_only_lines(opt, prefix, is_selected, layout.width);
    }
    let desc_with_badge = format_desc_with_badge(opt);
    let badge_suffix = opt.badge.as_ref().filter(|b| !b.is_empty());
    if layout.can_inline_desc && opt.label.width() <= layout.max_label {
        inline_option_lines(
            opt,
            prefix,
            is_selected,
            &desc_with_badge,
            badge_suffix,
            layout,
        )
    } else {
        stacked_option_lines(
            opt,
            prefix,
            is_selected,
            &desc_with_badge,
            badge_suffix,
            layout.width,
        )
    }
}

fn label_only_lines(
    opt: &SelectOption,
    prefix: &str,
    is_selected: bool,
    width: usize,
) -> Vec<RenderedLine> {
    let text = format!("{prefix}{}", opt.label);
    let mut lines = Vec::new();
    for (i, row) in wrap(&text, width, 0).rows.into_iter().enumerate() {
        if i == 0 {
            lines.push(RenderedLine {
                kind: if is_selected {
                    LineKind::SelectedOption
                } else {
                    LineKind::Option
                },
                plain: row.clone(),
                label_part: Some(row),
                desc_part: None,
                badge_part: None,
            });
        } else {
            lines.push(RenderedLine::simple(
                if is_selected {
                    LineKind::SelectedContinuation
                } else {
                    LineKind::Continuation
                },
                row,
            ));
        }
    }
    lines
}

fn inline_option_lines(
    opt: &SelectOption,
    prefix: &str,
    is_selected: bool,
    desc_with_badge: &str,
    badge_suffix: Option<&String>,
    layout: &OptionLayout,
) -> Vec<RenderedLine> {
    let pad = layout.max_label.saturating_sub(opt.label.width()) + 2;
    let label_part = format!("{prefix}{}{}", opt.label, " ".repeat(pad));
    let desc_width = layout.width.saturating_sub(layout.inline_desc_col).max(1);
    let wrapped_desc = wrap(desc_with_badge, desc_width, 0).rows;
    let mut lines = Vec::with_capacity(wrapped_desc.len());

    for (i, row) in wrapped_desc.iter().enumerate() {
        let is_last = i + 1 == wrapped_desc.len();
        let (desc_part, badge_part) = split_trailing_badge(row, badge_suffix, is_last);
        if i == 0 {
            lines.push(RenderedLine {
                kind: if is_selected {
                    LineKind::SelectedOption
                } else {
                    LineKind::Option
                },
                plain: format!("{label_part}{row}"),
                label_part: Some(label_part.clone()),
                desc_part: Some(desc_part),
                badge_part,
            });
        } else {
            let indent = " ".repeat(layout.inline_desc_col);
            lines.push(RenderedLine {
                kind: if is_selected {
                    LineKind::SelectedContinuation
                } else {
                    LineKind::Continuation
                },
                plain: format!("{indent}{row}"),
                label_part: Some(indent),
                desc_part: Some(desc_part),
                badge_part,
            });
        }
    }
    lines
}

fn stacked_option_lines(
    opt: &SelectOption,
    prefix: &str,
    is_selected: bool,
    desc_with_badge: &str,
    badge_suffix: Option<&String>,
    width: usize,
) -> Vec<RenderedLine> {
    let mut lines = Vec::new();
    let label_line = format!("{prefix}{}", opt.label);
    for row in wrap(&label_line, width, 0).rows {
        lines.push(RenderedLine {
            kind: if is_selected {
                LineKind::SelectedOption
            } else {
                LineKind::Option
            },
            plain: row.clone(),
            label_part: Some(row),
            desc_part: None,
            badge_part: None,
        });
    }
    let indent = if width > 10 { "      " } else { "  " };
    let desc_width = width.saturating_sub(indent.len()).max(1);
    let wrapped_desc = wrap(desc_with_badge, desc_width, 0).rows;
    for (i, row) in wrapped_desc.iter().enumerate() {
        let is_last = i + 1 == wrapped_desc.len();
        let (desc_part, badge_part) = split_trailing_badge(row, badge_suffix, is_last);
        lines.push(RenderedLine {
            kind: if is_selected {
                LineKind::SelectedContinuation
            } else {
                LineKind::Continuation
            },
            plain: format!("{indent}{row}"),
            label_part: Some(indent.to_string()),
            desc_part: Some(desc_part),
            badge_part,
        });
    }
    lines
}

/// Build the exact visual lines for `prompt` fitting inside `(width, height)`, or `None` when the
/// terminal is too small to display the highlighted entry alongside the heading and footer.
pub(crate) fn layout_for_viewport(
    prompt: &SelectPrompt<'_>,
    state: &mut InlineSelectState,
    width: usize,
    height: usize,
) -> Option<Vec<RenderedLine>> {
    if width < MIN_WIDTH || height == 0 || prompt.options.is_empty() {
        return None;
    }
    let header = header_lines(prompt, width);
    let footer = footer_lines(prompt, width);
    let chrome_rows = header.len() + footer.len();
    if chrome_rows >= height {
        return None;
    }
    let available_rows = height - chrome_rows;
    let layout = OptionLayout::for_prompt(prompt, width);

    let per_option: Vec<Vec<RenderedLine>> = prompt
        .options
        .iter()
        .enumerate()
        .map(|(idx, opt)| option_lines(opt, idx == state.selected(), &layout))
        .collect();
    let heights: Vec<usize> = per_option.iter().map(Vec::len).collect();
    let range = state.fit_window(&heights, available_rows)?;

    let mut lines = header;
    if range.start > 0 {
        let hint = format!("    ↑ {} more", range.start);
        for row in wrap(&hint, width, 0).rows {
            lines.push(RenderedLine::simple(LineKind::ScrollHint, row));
        }
    }
    for idx in range.clone() {
        if let Some(opt_lines) = per_option.get(idx) {
            lines.extend(opt_lines.iter().cloned());
        }
    }
    let remaining = prompt.options.len().saturating_sub(range.end);
    if remaining > 0 {
        let hint = format!("    ↓ {remaining} more");
        for row in wrap(&hint, width, 0).rows {
            lines.push(RenderedLine::simple(LineKind::ScrollHint, row));
        }
    }
    lines.extend(footer);

    if lines.len() > height {
        return None;
    }
    Some(lines)
}

/// If `is_last` and `row` ends with ` (<badge>)` or `(<badge>)`, split it out so the badge can be
/// styled distinctly.
fn split_trailing_badge(
    row: &str,
    badge: Option<&String>,
    is_last: bool,
) -> (String, Option<String>) {
    if !is_last {
        return (row.to_string(), None);
    }
    let Some(badge) = badge else {
        return (row.to_string(), None);
    };
    let with_space = format!(" ({badge})");
    if let Some(prefix) = row.strip_suffix(&with_space) {
        return (prefix.to_string(), Some(with_space));
    }
    let bare = format!("({badge})");
    if let Some(prefix) = row.strip_suffix(&bare) {
        return (prefix.to_string(), Some(bare));
    }
    (row.to_string(), None)
}

/// Write `lines` to `out` in raw mode (`\r\n` line endings), returning how many lines were drawn.
fn draw_lines(out: &mut impl Write, lines: &[RenderedLine], color: bool) -> io::Result<u16> {
    for (idx, line) in lines.iter().enumerate() {
        if idx > 0 {
            out.write_all(b"\r\n")?;
        }
        write_rendered_line(out, line, color)?;
    }
    out.flush()?;
    Ok(u16::try_from(lines.len()).unwrap_or(u16::MAX))
}

fn write_rendered_line(out: &mut impl Write, line: &RenderedLine, color: bool) -> io::Result<()> {
    if !color {
        match line.kind {
            LineKind::Title | LineKind::SelectedOption => {
                queue!(out, SetAttribute(Attribute::Bold))?;
                out.write_all(line.plain.as_bytes())?;
                queue!(out, SetAttribute(Attribute::Reset))?;
            }
            _ => {
                out.write_all(line.plain.as_bytes())?;
            }
        }
        return Ok(());
    }

    match line.kind {
        LineKind::Title => {
            queue!(out, SetAttribute(Attribute::Bold))?;
            out.write_all(line.plain.as_bytes())?;
            queue!(out, SetAttribute(Attribute::Reset))?;
        }
        LineKind::Subtitle | LineKind::ScrollHint | LineKind::Footer => {
            queue!(out, SetAttribute(Attribute::Dim))?;
            out.write_all(line.plain.as_bytes())?;
            queue!(out, SetAttribute(Attribute::Reset))?;
        }
        LineKind::Blank => {}
        LineKind::SelectedOption => {
            if let Some(label) = &line.label_part {
                queue!(
                    out,
                    SetAttribute(Attribute::Bold),
                    SetForegroundColor(Color::Cyan)
                )?;
                out.write_all(label.as_bytes())?;
                queue!(out, ResetColor, SetAttribute(Attribute::Reset))?;
            }
            if let Some(desc) = &line.desc_part {
                out.write_all(desc.as_bytes())?;
            }
            if let Some(badge) = &line.badge_part {
                queue!(out, SetForegroundColor(Color::Green))?;
                out.write_all(badge.as_bytes())?;
                queue!(out, ResetColor)?;
            }
        }
        LineKind::Option => {
            if let Some(label) = &line.label_part {
                out.write_all(label.as_bytes())?;
            }
            if let Some(desc) = &line.desc_part {
                queue!(out, SetAttribute(Attribute::Dim))?;
                out.write_all(desc.as_bytes())?;
                queue!(out, SetAttribute(Attribute::Reset))?;
            }
            if let Some(badge) = &line.badge_part {
                queue!(out, SetForegroundColor(Color::Green))?;
                out.write_all(badge.as_bytes())?;
                queue!(out, ResetColor)?;
            }
        }
        LineKind::SelectedContinuation | LineKind::Continuation => {
            if let Some(indent) = &line.label_part {
                out.write_all(indent.as_bytes())?;
            }
            if let Some(desc) = &line.desc_part {
                if line.kind == LineKind::Continuation {
                    queue!(out, SetAttribute(Attribute::Dim))?;
                    out.write_all(desc.as_bytes())?;
                    queue!(out, SetAttribute(Attribute::Reset))?;
                } else {
                    out.write_all(desc.as_bytes())?;
                }
            } else if line.label_part.is_none() {
                out.write_all(line.plain.as_bytes())?;
            }
            if let Some(badge) = &line.badge_part {
                queue!(out, SetForegroundColor(Color::Green))?;
                out.write_all(badge.as_bytes())?;
                queue!(out, ResetColor)?;
            }
        }
    }
    Ok(())
}

/// Move back to the top of the previously drawn block and erase it.
fn clear_drawn(out: &mut impl Write, drawn_lines: u16) -> io::Result<()> {
    if drawn_lines > 1 {
        queue!(out, MoveUp(drawn_lines - 1))?;
    }
    queue!(out, MoveToColumn(0), Clear(ClearType::FromCursorDown))?;
    Ok(())
}

/// Write the compact confirmation line after clearing the inline selector.
fn write_confirmed_selection(out: &mut impl Write, label: &str, color: bool) {
    if color {
        drop(queue!(
            out,
            SetForegroundColor(Color::Green),
            SetAttribute(Attribute::Bold)
        ));
        drop(out.write_all(b"  \xe2\x9c\x93 "));
        drop(queue!(out, ResetColor, SetAttribute(Attribute::Reset)));
        drop(out.write_all(label.as_bytes()));
        drop(out.write_all(b"\r\n"));
    } else {
        drop(write!(out, "  > {label}\r\n"));
    }
}

/// Clear the drawn menu and flush `out`, returning `outcome`.
fn finish_inline(out: &mut impl Write, drawn_lines: u16, outcome: SelectOutcome) -> SelectOutcome {
    drop(clear_drawn(out, drawn_lines));
    drop(out.flush());
    outcome
}

/// Run an inline interactive selector on stderr and return what the person chose.
///
/// Returns [`SelectOutcome::Unavailable`] when `prompt.options` is empty, `TERM=dumb`, raw mode
/// cannot be entered, or the terminal is too small to display the highlighted entry, so callers
/// can fall back to line-based prompting.
pub fn select_inline(prompt: &SelectPrompt<'_>) -> SelectOutcome {
    if prompt.options.is_empty() || !is_available() {
        return SelectOutcome::Unavailable;
    }

    let (mut cols, mut rows) = effective_size(terminal_size().ok());
    let mut state = InlineSelectState::new(prompt.options.len(), prompt.initial);
    // Verify the initial viewport fits before entering raw mode so tiny panes fall back cleanly.
    let Some(mut pending_lines) =
        layout_for_viewport(prompt, &mut state, usize::from(cols), usize::from(rows))
    else {
        return SelectOutcome::Unavailable;
    };

    let mut stderr = io::stderr();
    let Ok(_guard) = RawModeGuard::enter(&mut stderr) else {
        return SelectOutcome::Unavailable;
    };

    let color = !crate::asked_for(std::env::var_os("NO_COLOR").as_deref());
    let mut drawn_lines = 0u16;
    let mut needs_redraw = true;

    loop {
        if needs_redraw {
            if drawn_lines > 0 && clear_drawn(&mut stderr, drawn_lines).is_err() {
                return SelectOutcome::Cancelled;
            }
            match draw_lines(&mut stderr, &pending_lines, color) {
                Ok(n) => drawn_lines = n,
                Err(_) => return SelectOutcome::Cancelled,
            }
            needs_redraw = false;
        }

        let Ok(term_event) = event::read() else {
            return finish_inline(&mut stderr, drawn_lines, SelectOutcome::Cancelled);
        };

        match term_event {
            TermEvent::Key(KeyEvent {
                code,
                modifiers,
                kind,
                ..
            }) if kind != KeyEventKind::Release => match state.handle_key(code, modifiers) {
                Action::Moved => {
                    let Some(lines) = layout_for_viewport(
                        prompt,
                        &mut state,
                        usize::from(cols),
                        usize::from(rows),
                    ) else {
                        return finish_inline(&mut stderr, drawn_lines, SelectOutcome::Unavailable);
                    };
                    pending_lines = lines;
                    needs_redraw = true;
                }
                Action::Ignore => {}
                Action::Confirm(idx) => {
                    drop(clear_drawn(&mut stderr, drawn_lines));
                    if let Some(option) = prompt.options.get(idx) {
                        write_confirmed_selection(&mut stderr, &option.label, color);
                    }
                    drop(stderr.flush());
                    return SelectOutcome::Selected(idx);
                }
                Action::Cancel => {
                    return finish_inline(&mut stderr, drawn_lines, SelectOutcome::Cancelled);
                }
            },
            TermEvent::Resize(new_cols, new_rows) => {
                (cols, rows) = effective_size(Some((new_cols, new_rows)));
                let Some(lines) =
                    layout_for_viewport(prompt, &mut state, usize::from(cols), usize::from(rows))
                else {
                    return finish_inline(&mut stderr, drawn_lines, SelectOutcome::Unavailable);
                };
                pending_lines = lines;
                needs_redraw = true;
            }
            _ => {}
        }
    }
}

#[cfg(test)]
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
mod tests {
    use super::*;

    fn sample_options() -> Vec<SelectOption> {
        vec![
            SelectOption {
                label: "import".into(),
                description: "Import from Claude Code or Ollama".into(),
                badge: Some("recommended".into()),
            },
            SelectOption {
                label: "chatgpt".into(),
                description: "A ChatGPT Plus or Pro account".into(),
                badge: Some("signed in".into()),
            },
            SelectOption {
                label: "xai".into(),
                description: "An xAI SuperGrok subscription".into(),
                badge: None,
            },
        ]
    }

    #[test]
    fn navigation_moves_clamps_and_confirms() {
        let mut state = InlineSelectState::new(3, 0);
        assert_eq!(state.selected(), 0);

        assert_eq!(
            state.handle_key(KeyCode::Up, KeyModifiers::NONE),
            Action::Ignore
        );
        assert_eq!(state.selected(), 0);

        assert_eq!(
            state.handle_key(KeyCode::Down, KeyModifiers::NONE),
            Action::Moved
        );
        assert_eq!(state.selected(), 1);
        assert_eq!(
            state.handle_key(KeyCode::Char('j'), KeyModifiers::NONE),
            Action::Moved
        );
        assert_eq!(state.selected(), 2);

        assert_eq!(
            state.handle_key(KeyCode::Down, KeyModifiers::NONE),
            Action::Ignore
        );
        assert_eq!(state.selected(), 2);

        assert_eq!(
            state.handle_key(KeyCode::Char('k'), KeyModifiers::NONE),
            Action::Moved
        );
        assert_eq!(state.selected(), 1);
        assert_eq!(
            state.handle_key(KeyCode::Char('p'), KeyModifiers::CONTROL),
            Action::Moved
        );
        assert_eq!(state.selected(), 0);

        assert_eq!(
            state.handle_key(KeyCode::End, KeyModifiers::NONE),
            Action::Moved
        );
        assert_eq!(state.selected(), 2);
        assert_eq!(
            state.handle_key(KeyCode::Enter, KeyModifiers::NONE),
            Action::Confirm(2)
        );
        assert_eq!(
            state.handle_key(KeyCode::Char('j'), KeyModifiers::CONTROL),
            Action::Confirm(2)
        );
        assert_eq!(
            state.handle_key(KeyCode::Home, KeyModifiers::NONE),
            Action::Moved
        );
        assert_eq!(state.selected(), 0);

        // Digit shortcuts jump to the 1-based entry when in range, and ignore out-of-range digits.
        assert_eq!(
            state.handle_key(KeyCode::Char('3'), KeyModifiers::NONE),
            Action::Moved
        );
        assert_eq!(state.selected(), 2);
        assert_eq!(
            state.handle_key(KeyCode::Char('1'), KeyModifiers::NONE),
            Action::Moved
        );
        assert_eq!(state.selected(), 0);
        assert_eq!(
            state.handle_key(KeyCode::Char('9'), KeyModifiers::NONE),
            Action::Ignore
        );
        assert_eq!(state.selected(), 0);
    }

    #[test]
    fn cancel_keys_cancel_selection() {
        for (code, mods) in [
            (KeyCode::Esc, KeyModifiers::NONE),
            (KeyCode::Char('q'), KeyModifiers::NONE),
            (KeyCode::Char('c'), KeyModifiers::CONTROL),
            (KeyCode::Char('d'), KeyModifiers::CONTROL),
        ] {
            let mut state = InlineSelectState::new(3, 1);
            assert_eq!(state.handle_key(code, mods), Action::Cancel);
        }
    }

    #[test]
    fn viewport_window_budgets_physical_rows_and_keeps_selected_visible() {
        let mut state = InlineSelectState::new(5, 0);
        // Multi-line options (3 physical rows each) in an 8-row body budget:
        // at most 2 options fit (6 rows + 1 bottom hint = 7 <= 8).
        let heights = [3, 3, 3, 3, 3];
        assert_eq!(state.fit_window(&heights, 8), Some(0..2));

        // Moving to index 2 scrolls so index 2 stays inside the physical budget
        // (1 top hint + 3 + 3 + 1 bottom hint = 8 <= 8).
        state.handle_key(KeyCode::Down, KeyModifiers::NONE);
        state.handle_key(KeyCode::Down, KeyModifiers::NONE);
        let range = state.fit_window(&heights, 8).expect("fits");
        assert!(range.contains(&2), "{range:?}");
        let total: usize = heights[range.clone()].iter().sum::<usize>()
            + usize::from(range.start > 0)
            + usize::from(range.end < heights.len());
        assert!(total <= 8, "exceeded 8 physical rows: {total}");
    }

    #[test]
    fn layout_wraps_to_terminal_width_and_marks_selected_option() {
        let options = sample_options();
        let prompt = SelectPrompt {
            title: "Ways to sign in",
            subtitle: Some("Choose an option below:"),
            options: &options,
            initial: 1,
            footer: "↑↓ choose · Enter select · Esc cancel",
        };
        let mut state = InlineSelectState::new(options.len(), 1);
        let lines = layout_for_viewport(&prompt, &mut state, 60, 24).expect("fits");
        assert!(lines.len() <= 24);
        for line in &lines {
            assert!(
                line.plain.width() <= 60,
                "line exceeded width 60 ({}): {:?}",
                line.plain.width(),
                line.plain
            );
        }
        let selected_line = lines
            .iter()
            .find(|l| l.kind == LineKind::SelectedOption)
            .expect("selected line");
        assert!(
            selected_line.plain.contains("▸ chatgpt"),
            "{selected_line:?}"
        );
        assert_eq!(
            selected_line.badge_part.as_deref(),
            Some(" (signed in)"),
            "{selected_line:?}"
        );
    }

    #[test]
    fn layout_handles_narrow_terminal_without_overflow_and_caps_height() {
        let options = sample_options();
        let prompt = SelectPrompt {
            title: "Welcome to bravebot",
            subtitle: Some("No model service is configured yet."),
            options: &options,
            initial: 0,
            footer: "↑↓ choose · Enter select · Esc cancel",
        };
        let mut state = InlineSelectState::new(options.len(), 0);
        let lines = layout_for_viewport(&prompt, &mut state, 28, 16).expect("fits");
        assert!(lines.len() <= 16, "exceeded height 16: {}", lines.len());
        for line in &lines {
            assert!(
                line.plain.width() <= 28,
                "line exceeded width 28 ({}): {:?}",
                line.plain.width(),
                line.plain
            );
        }
        assert!(
            lines.iter().any(|l| l.kind == LineKind::SelectedOption),
            "highlighted option was scrolled off screen"
        );
    }

    #[test]
    fn layout_returns_none_when_selected_entry_cannot_fit_in_short_or_tiny_pane() {
        let options = sample_options();
        let prompt = SelectPrompt {
            title: "Welcome to bravebot",
            subtitle: Some("No model service is configured yet."),
            options: &options,
            initial: 0,
            footer: "↑↓ choose · Enter select · Esc cancel",
        };
        let mut state = InlineSelectState::new(options.len(), 0);
        // Too short for header + selected option + footer.
        assert!(layout_for_viewport(&prompt, &mut state, 40, 4).is_none());
        // Too narrow for the selector.
        assert!(layout_for_viewport(&prompt, &mut state, 10, 24).is_none());
    }

    #[test]
    fn layout_returns_none_when_chrome_fits_but_wrapped_selected_entry_exceeds_remaining_rows() {
        // Short title and footer fit in 4 chrome rows at width 24 (title + blank + blank + footer),
        // leaving 2 body rows at height 6. The highlighted option wraps to > 2 physical rows, so
        // `fit_window` (not the chrome/width guard) must reject it.
        let options = vec![
            SelectOption {
                label: "gateway".into(),
                description: "A long description that wraps across several lines at width 24"
                    .into(),
                badge: Some("key stored".into()),
            },
            SelectOption {
                label: "brave".into(),
                description: "Short".into(),
                badge: None,
            },
        ];
        let prompt = SelectPrompt {
            title: "Pick one",
            subtitle: None,
            options: &options,
            initial: 0,
            footer: "Enter",
        };
        let mut state = InlineSelectState::new(options.len(), 0);
        assert!(header_lines(&prompt, 24).len() + footer_lines(&prompt, 24).len() == 4);
        assert!(
            layout_for_viewport(&prompt, &mut state, 24, 6).is_none(),
            "wrapped highlighted option exceeding the 2 remaining body rows should not fit"
        );
        // With enough height for the wrapped option + bottom scroll hint, it fits.
        let lines = layout_for_viewport(&prompt, &mut state, 24, 14).expect("fits at height 14");
        assert!(lines.len() <= 14);
        assert!(lines.iter().any(|l| l.kind == LineKind::SelectedOption));
    }

    #[test]
    fn empty_options_returns_unavailable() {
        let prompt = SelectPrompt {
            title: "Empty",
            subtitle: None,
            options: &[],
            initial: 0,
            footer: "",
        };
        assert_eq!(select_inline(&prompt), SelectOutcome::Unavailable);
    }

    #[test]
    fn zero_reported_terminal_size_falls_back_to_default() {
        assert_eq!(effective_size(Some((0, 0))), (80, 24));
        assert_eq!(effective_size(Some((120, 0))), (120, 24));
        assert_eq!(effective_size(Some((0, 40))), (80, 40));
        assert_eq!(effective_size(Some((100, 30))), (100, 30));
        assert_eq!(effective_size(None), (80, 24));
    }
}
