//! The memory of the selected bot, drawn in the bots layout (BOT-13).
//!
//! The bytes come from `bravebot-ui-files`. The margin comes from the standing
//! [`bravebot_agent::memory::standing_of`] gives the path, which is the standing `/memory` and
//! the run use. A save goes through the same helper's replace, and it writes the memory file
//! alone.

use bravebot_agent::Workspace;
use bravebot_agent::bots::Row;
use bravebot_agent::memory::{self, Standing};
use bravebot_core::trust::TrustStore;
use bravebot_i18n::t;
use ratatui::style::Style;
use ratatui::text::{Line, Span};
use std::path::Path;

use crate::editor::{self, Failure};
use crate::render::{self, QUARANTINE_BAR};

const MARGIN: &str = "  ";

/// Where the selected memory is, and what the map says of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Shown {
    pub folder: String,
    pub path: String,
    pub text: String,
    pub standing: Standing,
    pub missing: bool,
}

/// The memory file of `row` in `folder`, relative to that folder.
pub fn relative_path(row: &Row) -> Option<String> {
    let name = row
        .definition
        .as_deref()
        .filter(|name| memory::is_a_slug(name))?;
    Some(memory::relative(name))
}

/// Read the memory and ask the map where it stands.
///
/// `trust` is the live map when a session in `folder` is open, the conversation's saved map
/// otherwise, and a map that trusts nothing when there is none. `home` is the state directory,
/// which is where a write the run left untrusted is recorded.
pub fn load(row: &Row, folder: &Path, trust: &TrustStore, home: Option<&Path>) -> Option<Shown> {
    let path = relative_path(row)?;
    let root = folder.to_str()?;
    let name = row.definition.clone().unwrap_or_default();
    let read = bravebot_ui_files::read_text(root, &path, bravebot_ui_files::TEXT_MAX);
    let (text, missing) = match read {
        Ok((text, _)) => (text, false),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => (String::new(), true),
        Err(_) => return None,
    };
    Some(Shown {
        folder: root.to_string(),
        path,
        text,
        standing: stand(folder, &name, trust, home),
        missing,
    })
}

fn stand(folder: &Path, name: &str, trust: &TrustStore, home: Option<&Path>) -> Standing {
    let Ok(workspace) = Workspace::new(folder) else {
        return Standing::Withheld;
    };
    let workspace = workspace.keeping_memories(home.map(Path::to_path_buf));
    memory::standing_of(&workspace, home, trust, name)
}

/// The rows the pane draws. Control characters are replaced. The margin is drawn unless the
/// standing is `Kept`, and the bytes are not asked which.
pub fn lines(shown: &Shown, width: usize) -> Vec<Line<'static>> {
    let body = if shown.missing {
        String::new()
    } else {
        shown.text.clone()
    };
    let inside = shown.standing != Standing::Kept;
    let margin = if inside {
        Span::styled(
            format!("  {QUARANTINE_BAR} "),
            Style::default().fg(crate::theme::running()),
        )
    } else {
        Span::raw(MARGIN)
    };
    let mut rows = Vec::new();
    if body.is_empty() {
        rows.extend(render::marked_rows(&margin, &[Span::raw("")], width));
        return rows;
    }
    for line in body.split_inclusive('\n') {
        let line = line.trim_end_matches(['\n', '\r']);
        rows.extend(render::marked_rows(
            &margin,
            &[Span::raw(line.to_string())],
            width,
        ));
    }
    rows
}

/// Put the file's text in the person's editor and save what comes back.
///
/// A turn of this bot in progress is refused here. The size, the null and a file that moved are
/// refused by [`bravebot_ui_files::replace_memory`]. A refusal names the file.
pub fn save_from_editor(
    shown: &Shown,
    turn_in_progress: bool,
    open: impl FnOnce(&str) -> Result<String, Failure>,
) -> Result<(), String> {
    if turn_in_progress {
        return Err(t!(bots_memory_while_running).to_string());
    }
    let saved = open(&shown.text).map_err(|failure| refusal(&shown.path, &failure.to_string()))?;
    let expected = (!shown.missing).then_some(shown.text.as_str());
    bravebot_ui_files::replace_memory(&shown.folder, &shown.path, &saved, expected)
        .map(|_| ())
        .map_err(|error| refusal(&shown.path, &error.to_string()))
}

fn refusal(path: &str, reason: &str) -> String {
    t!(bots_memory_refused, path = path, reason = reason).to_string()
}

/// The hand-off Ctrl-G makes, with the file's text as the starting text.
pub fn edit(text: &str) -> Result<String, Failure> {
    editor::edit_body(text, "md")
}
