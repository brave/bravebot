//! An inline interactive list selector drawn directly on stderr without taking an alternate screen.
//!
//! Used where a person chooses one option from a list before a session opens, such as `bravebot auth
//! login`, `bravebot auth login gateway`, model selection at startup, and first-run onboarding. The
//! selector moves the cursor with arrows or `j`/`k`, confirms with Enter, and cancels with Esc, `q`,
//! Ctrl-C or Ctrl-D. When the terminal cannot enter raw mode or `TERM=dumb`, it returns
//! [`SelectOutcome::Unavailable`] so the caller can fall back to line-based prompting.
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
    /// Raw mode could not be enabled, `TERM=dumb`, or the list was empty.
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

/// Navigation and viewport state for an inline list, kept independent of terminal I/O so tests can
/// drive it directly.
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

    /// Keep the selected row inside `[scroll, scroll + visible)` and return the visible range.
    pub(crate) fn window(&mut self, visible: usize) -> std::ops::Range<usize> {
        let visible = visible.max(1).min(self.len);
        if self.selected < self.scroll {
            self.scroll = self.selected;
        } else if self.selected >= self.scroll + visible {
            self.scroll = self.selected + 1 - visible;
        }
        let max_scroll = self.len.saturating_sub(visible);
        if self.scroll > max_scroll {
            self.scroll = max_scroll;
        }
        self.scroll..(self.scroll + visible)
    }
}

/// Restores raw mode and cursor visibility when dropped, including on early return or panic.
struct RawModeGuard;

impl RawModeGuard {
    fn enter(out: &mut impl Write) -> io::Result<Self> {
        enable_raw_mode()?;
        if let Err(err) = execute!(out, Hide) {
            let _ = disable_raw_mode();
            return Err(err);
        }
        Ok(Self)
    }
}

impl Drop for RawModeGuard {
    fn drop(&mut self) {
        let mut stderr = io::stderr();
        let _ = execute!(stderr, Show);
        let _ = disable_raw_mode();
    }
}

/// Whether `TERM` says the terminal cannot move the cursor or render an interactive list.
fn is_dumb_terminal() -> bool {
    std::env::var_os("TERM").is_some_and(|term| term == "dumb")
}

/// Resolve terminal dimensions, falling back to 80x24 when the PTY reports 0x0 (e.g. unsized `script`).
fn effective_size(reported: io::Result<(u16, u16)>) -> (u16, u16) {
    match reported {
        Ok((cols, rows)) => (
            if cols == 0 { 80 } else { cols },
            if rows == 0 { 24 } else { rows },
        ),
        Err(_) => (80, 24),
    }
}

/// Maximum number of option rows shown at once for a terminal of `rows` height.
fn max_visible_options(rows: u16) -> usize {
    usize::from(rows).saturating_sub(8).clamp(4, 14)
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

/// Build the exact visual lines for `prompt` at `width` columns and `visible_range`, so every line
/// fits within `width` display columns and cursor-up math stays exact.
pub(crate) fn layout_lines(
    prompt: &SelectPrompt<'_>,
    selected: usize,
    visible_range: std::ops::Range<usize>,
    width: usize,
) -> Vec<RenderedLine> {
    let width = width.max(20);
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

    if visible_range.start > 0 {
        lines.push(RenderedLine::simple(
            LineKind::ScrollHint,
            format!("    ↑ {} more", visible_range.start),
        ));
    }

    let max_label = prompt
        .options
        .iter()
        .map(|opt| opt.label.width())
        .max()
        .unwrap_or(0)
        .min(26);
    // Prefix is 4 columns: "  ▸ " or "    ". Gap after label is 2 columns.
    let prefix_width = 4usize;
    let inline_desc_col = prefix_width + max_label + 2;
    let can_inline_desc = width >= inline_desc_col + 18;

    for idx in visible_range.clone() {
        let opt = &prompt.options[idx];
        let is_selected = idx == selected;
        let prefix = if is_selected { "  ▸ " } else { "    " };
        let desc_with_badge = match &opt.badge {
            Some(badge) if !badge.is_empty() => {
                if opt.description.is_empty() {
                    format!("({badge})")
                } else {
                    format!("{} ({badge})", opt.description)
                }
            }
            _ => opt.description.clone(),
        };

        if opt.description.is_empty() && opt.badge.is_none() {
            let text = format!("{prefix}{}", opt.label);
            let wrapped = wrap(&text, width, 0).rows;
            for (i, row) in wrapped.into_iter().enumerate() {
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
            continue;
        }

        if can_inline_desc && opt.label.width() <= max_label {
            let pad = max_label.saturating_sub(opt.label.width()) + 2;
            let label_part = format!("{prefix}{}{}", opt.label, " ".repeat(pad));
            let desc_width = width.saturating_sub(inline_desc_col).max(10);
            let wrapped_desc = wrap(&desc_with_badge, desc_width, 0).rows;
            let badge_suffix = opt.badge.as_ref().filter(|b| !b.is_empty());

            for (i, row) in wrapped_desc.iter().enumerate() {
                if i == 0 {
                    // Split badge out only if it sits cleanly at the end of this single-line row.
                    let (desc_part, badge_part) =
                        split_trailing_badge(row, badge_suffix, wrapped_desc.len() == 1);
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
                    let indent = " ".repeat(inline_desc_col);
                    let is_last = i + 1 == wrapped_desc.len();
                    let (desc_part, badge_part) = split_trailing_badge(row, badge_suffix, is_last);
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
        } else {
            // Narrow terminal or long label: label on first line, wrapped description indented below.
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
            let indent = "      ";
            let desc_width = width.saturating_sub(indent.len()).max(10);
            let wrapped_desc = wrap(&desc_with_badge, desc_width, 0).rows;
            let badge_suffix = opt.badge.as_ref().filter(|b| !b.is_empty());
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
        }
    }

    let remaining = prompt.options.len().saturating_sub(visible_range.end);
    if remaining > 0 {
        lines.push(RenderedLine::simple(
            LineKind::ScrollHint,
            format!("    ↓ {remaining} more"),
        ));
    }

    lines.push(RenderedLine::simple(LineKind::Blank, String::new()));
    if !prompt.footer.is_empty() {
        let footer = format!("  {}", prompt.footer);
        for row in wrap(&footer, width, 0).rows {
            lines.push(RenderedLine::simple(LineKind::Footer, row));
        }
    }

    lines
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

/// Run an inline interactive selector on stderr and return what the person chose.
///
/// Returns [`SelectOutcome::Unavailable`] when `prompt.options` is empty, `TERM=dumb`, or raw mode
/// cannot be entered, so callers can fall back to line-based prompting.
pub fn select_inline(prompt: &SelectPrompt<'_>) -> SelectOutcome {
    if prompt.options.is_empty() || is_dumb_terminal() {
        return SelectOutcome::Unavailable;
    }

    let mut stderr = io::stderr();
    let Ok(_guard) = RawModeGuard::enter(&mut stderr) else {
        return SelectOutcome::Unavailable;
    };

    let color = !crate::asked_for(std::env::var_os("NO_COLOR").as_deref());
    let mut state = InlineSelectState::new(prompt.options.len(), prompt.initial);
    let (mut cols, mut rows) = effective_size(terminal_size());
    let mut drawn_lines = 0u16;

    let mut needs_redraw = true;

    loop {
        if needs_redraw {
            if drawn_lines > 0 && clear_drawn(&mut stderr, drawn_lines).is_err() {
                return SelectOutcome::Cancelled;
            }
            let visible = max_visible_options(rows);
            let range = state.window(visible);
            let lines = layout_lines(prompt, state.selected(), range, usize::from(cols));
            match draw_lines(&mut stderr, &lines, color) {
                Ok(n) => drawn_lines = n,
                Err(_) => return SelectOutcome::Cancelled,
            }
            needs_redraw = false;
        }

        let Ok(term_event) = event::read() else {
            let _ = clear_drawn(&mut stderr, drawn_lines);
            let _ = stderr.flush();
            return SelectOutcome::Cancelled;
        };

        match term_event {
            TermEvent::Key(KeyEvent {
                code,
                modifiers,
                kind,
                ..
            }) if kind != KeyEventKind::Release => match state.handle_key(code, modifiers) {
                Action::Moved => needs_redraw = true,
                Action::Ignore => {}
                Action::Confirm(idx) => {
                    let _ = clear_drawn(&mut stderr, drawn_lines);
                    let label = &prompt.options[idx].label;
                    if color {
                        let _ = queue!(
                            stderr,
                            SetForegroundColor(Color::Green),
                            SetAttribute(Attribute::Bold)
                        );
                        let _ = stderr.write_all(b"  \xe2\x9c\x93 ");
                        let _ = queue!(stderr, ResetColor, SetAttribute(Attribute::Reset));
                        let _ = stderr.write_all(label.as_bytes());
                        let _ = stderr.write_all(b"\r\n");
                    } else {
                        let _ = write!(stderr, "  > {label}\r\n");
                    }
                    let _ = stderr.flush();
                    return SelectOutcome::Selected(idx);
                }
                Action::Cancel => {
                    let _ = clear_drawn(&mut stderr, drawn_lines);
                    let _ = stderr.flush();
                    return SelectOutcome::Cancelled;
                }
            },
            TermEvent::Resize(new_cols, new_rows) => {
                (cols, rows) = effective_size(Ok((new_cols, new_rows)));
                needs_redraw = true;
            }
            _ => {}
        }
    }
}

#[cfg(test)]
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

        // Moving up at the top stays at 0.
        assert_eq!(
            state.handle_key(KeyCode::Up, KeyModifiers::NONE),
            Action::Ignore
        );
        assert_eq!(state.selected(), 0);

        // Down and j move down; k and Ctrl-P move up.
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

        // Clamps at the last item.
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

        // End / Home jump to bounds.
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
    fn viewport_window_scrolls_to_keep_selection_visible() {
        let mut state = InlineSelectState::new(10, 0);
        assert_eq!(state.window(4), 0..4);

        for _ in 0..5 {
            state.handle_key(KeyCode::Down, KeyModifiers::NONE);
        }
        assert_eq!(state.selected(), 5);
        assert_eq!(state.window(4), 2..6);

        state.handle_key(KeyCode::Home, KeyModifiers::NONE);
        assert_eq!(state.window(4), 0..4);
    }

    #[test]
    fn layout_wraps_to_terminal_width_and_marks_selected_option() {
        let options = sample_options();
        let prompt = SelectPrompt {
            title: "Ways to sign in",
            subtitle: Some("Choose an option below:"),
            options: &options,
            initial: 0,
            footer: "↑↓ choose · Enter select · Esc cancel",
        };
        let lines = layout_lines(&prompt, 1, 0..3, 60);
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
    fn layout_handles_narrow_terminal_without_overflow() {
        let options = sample_options();
        let prompt = SelectPrompt {
            title: "Welcome to bravebot",
            subtitle: Some("No model service is configured yet."),
            options: &options,
            initial: 0,
            footer: "↑↓ choose · Enter select · Esc cancel",
        };
        let lines = layout_lines(&prompt, 0, 0..3, 28);
        for line in &lines {
            assert!(
                line.plain.width() <= 28,
                "line exceeded width 28 ({}): {:?}",
                line.plain.width(),
                line.plain
            );
        }
    }

    #[test]
    fn layout_shows_scroll_hints_when_window_is_subset() {
        let options = sample_options();
        let prompt = SelectPrompt {
            title: "Pick one",
            subtitle: None,
            options: &options,
            initial: 1,
            footer: "Enter select",
        };
        let lines = layout_lines(&prompt, 1, 1..2, 80);
        assert!(lines.iter().any(|l| l.plain.contains("↑ 1 more")));
        assert!(lines.iter().any(|l| l.plain.contains("↓ 1 more")));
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
        assert_eq!(effective_size(Ok((0, 0))), (80, 24));
        assert_eq!(effective_size(Ok((120, 0))), (120, 24));
        assert_eq!(effective_size(Ok((0, 40))), (80, 40));
        assert_eq!(effective_size(Ok((100, 30))), (100, 30));
    }
}
