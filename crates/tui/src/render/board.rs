//! Presentation of the driver's read-only board. No transcript or delegate content.

use bravebot_core::board::{Snapshot, Status, Wait};
use bravebot_i18n::t;
use ratatui::Frame;
use ratatui::layout::{Constraint, Layout};
use ratatui::style::Style;
use ratatui::text::Line;
use ratatui::widgets::Paragraph;
use std::time::Duration;

use crate::state::Laid;

fn name(status: Status) -> String {
    match status {
        Status::Waiting => t!(board_waiting),
        Status::Running => t!(board_running),
        Status::Finished => t!(board_finished),
        Status::Failed => t!(board_failed),
        Status::Stopped => t!(board_stopped),
    }
    .to_string()
}

#[expect(
    clippy::too_many_lines,
    reason = "one pass drawing each part of the board"
)]
pub(super) fn draw(
    frame: &mut Frame,
    snapshot: &Snapshot,
    age: Duration,
    top: u16,
    session: &crate::state::Session,
) -> Laid {
    let [title, body, footer] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Min(1),
        Constraint::Length(1),
    ])
    .areas(frame.area());
    let heading = Style::default().fg(crate::theme::accent());
    let target = snapshot.target.get();
    let mut summary = t!(
        board_target,
        running = snapshot.groups[1].count().to_string(),
        target = target.to_string()
    );
    if target == 0 {
        summary.push_str(&format!(" · {}", t!(board_hold)));
    }
    frame.render_widget(
        Line::styled(format!("{}  ·  {summary}", t!(board_title)), heading),
        title,
    );
    if !session.a_turn_is_running()
        && target != 0
        && let Some(choice) = &session.board_choice
    {
        let affected = snapshot.affected(choice);
        let question = t!(
            board_retry_question,
            id = choice.id(),
            status = name(choice.status())
        );
        let waiting = if affected.is_empty() {
            t!(board_retry_none).to_string()
        } else {
            t!(board_retry_affected, ids = affected.join(", "))
        };
        let marked = |text: &str| {
            crate::peek_mode::wrapped(text, usize::from(body.width.saturating_sub(2)))
                .into_iter()
                .map(|line| Line::from(format!("│ {line}")))
                .collect::<Vec<_>>()
        };
        let question = marked(&question);
        let lines = marked(&waiting);
        let warning = marked(t!(board_retry_warning));
        let question_rows = u16::try_from(question.len()).unwrap_or(u16::MAX);
        let warning_rows = u16::try_from(warning.len()).unwrap_or(u16::MAX);
        let [prompt, list, risk] = Layout::vertical([
            Constraint::Length(question_rows),
            Constraint::Min(1),
            Constraint::Length(warning_rows),
        ])
        .areas(body);
        frame.render_widget(Paragraph::new(question), prompt);
        frame.render_widget(Paragraph::new(warning), risk);
        let rows = u16::try_from(lines.len()).unwrap_or(u16::MAX);
        let last = rows.saturating_sub(list.height);
        let confirm = Line::styled(t!(board_retry_confirm).to_string(), heading);
        let retry_shown = top >= last
            && prompt.height == question_rows
            && risk.height == warning_rows
            && list.height > 0
            && footer.height > 0
            && confirm.width() <= usize::from(footer.width);
        let keys = if retry_shown {
            confirm
        } else {
            Line::styled(t!(board_retry_next).to_string(), heading)
        };
        frame.render_widget(keys, footer);
        frame.render_widget(Paragraph::new(lines).scroll((top.min(last), 0)), list);
        return Laid {
            retry_shown,
            height: list.height,
            rows,
            ..Laid::default()
        };
    }
    let keys = if !session.a_turn_is_running() && snapshot.retries().next().is_some() {
        format!("{}  ·  {}", t!(board_retry_key), t!(board_keys))
    } else {
        t!(board_keys).to_string()
    };
    let keys = if session.board_digits.is_empty() {
        format!("{}  ·  {keys}", t!(board_target_keys))
    } else {
        t!(board_target_entry, digits = session.board_digits.as_str())
    };
    frame.render_widget(Line::styled(keys, super::dim()), footer);
    let wrap = |text: &str| {
        crate::peek_mode::wrapped(text, usize::from(body.width))
            .into_iter()
            .map(Line::from)
    };
    let mut lines = Vec::new();
    for group in &snapshot.groups {
        lines.extend(
            wrap(&format!("{} ({})", name(group.status), group.count()))
                .map(|line| line.style(heading)),
        );
        for task in &group.tasks {
            let mut parts = vec![format!("  {}", task.id)];
            if let Some(delegate) = task.delegate {
                parts.push(t!(board_delegate, id = delegate.to_string()));
            }
            let mut elapsed = task.elapsed;
            if group.status == Status::Running {
                elapsed = elapsed.saturating_add(age);
            }
            parts.push(t!(board_elapsed, seconds = elapsed.as_secs().to_string()));
            match &task.waiting {
                Some(Wait::Slot) => parts.push(t!(board_slot).to_string()),
                Some(Wait::Dependencies { unfinished, .. }) => {
                    parts.push(t!(board_dependencies, ids = unfinished.join(", ")))
                }
                None => {}
            }
            lines.extend(wrap(&parts.join("  ·  ")));
            if !task.previous.is_empty() {
                let statuses = task
                    .previous
                    .iter()
                    .copied()
                    .map(name)
                    .collect::<Vec<_>>()
                    .join(", ");
                lines.extend(wrap(&t!(board_retry_history, statuses = statuses)));
            }
        }
    }
    // One page ahead lets Page Down reach the next paths without enumerating an
    // exponential number of them. Keep every task above that list.
    let limit = usize::from(top) + 2 * usize::from(body.height);
    let mut first = true;
    for task in snapshot
        .groups
        .iter()
        .flat_map(|group| &group.tasks)
        .filter(|task| task.waiting.is_some())
    {
        if lines.len() >= limit {
            break;
        }
        snapshot.blocked_paths(&task.id, |path, root| {
            if first {
                lines.push(Line::styled(t!(board_paths).to_string(), heading));
                first = false;
            }
            lines.extend(wrap(&format!("  {} ({})", path.join(" → "), name(root))));
            lines.len() < limit
        });
    }
    let rows = u16::try_from(lines.len()).unwrap_or(u16::MAX);
    let scroll = top.min(rows.saturating_sub(body.height));
    frame.render_widget(Paragraph::new(lines).scroll((scroll, 0)), body);
    Laid {
        height: body.height,
        rows,
        ..Laid::default()
    }
}
