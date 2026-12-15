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

pub(super) fn draw(frame: &mut Frame, snapshot: &Snapshot, age: Duration, top: u16) -> Laid {
    let [title, body, footer] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Min(1),
        Constraint::Length(1),
    ])
    .areas(frame.area());
    let heading = Style::default().fg(crate::theme::accent());
    frame.render_widget(Line::styled(t!(board_title).to_string(), heading), title);
    frame.render_widget(
        Line::styled(t!(board_keys).to_string(), super::dim()),
        footer,
    );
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
