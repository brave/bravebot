//! Localized Tip of the Day titles and bodies (LOCALE-1).
//!
//! Each tip's text is found by the stable identifier `bravebot_config::tip_of_the_day::Tip::id`
//! gives it, so the order and the wrap rule of the rotation belong to `bravebot-config` alone and a
//! tip added or moved there cannot be paired with another tip's copy. Both front ends select a
//! tip there and ask for its text here by that identifier.

use crate::messages;

/// A tip's identifier with the functions that read its title and body from the active catalog.
type Entry = (&'static str, fn() -> &'static str, fn() -> &'static str);

/// Every localized tip. The order here carries no meaning.
const ENTRIES: &[Entry] = &[
    (
        "shell-mode",
        messages::tip_shell_mode_title,
        messages::tip_shell_mode_body,
    ),
    (
        "rewind-and-hunks",
        messages::tip_rewind_and_hunks_title,
        messages::tip_rewind_and_hunks_body,
    ),
    (
        "manifest-mode",
        messages::tip_manifest_mode_title,
        messages::tip_manifest_mode_body,
    ),
    (
        "vetting",
        messages::tip_vetting_title,
        messages::tip_vetting_body,
    ),
    (
        "file-watches",
        messages::tip_file_watches_title,
        messages::tip_file_watches_body,
    ),
    (
        "audit-trail",
        messages::tip_audit_trail_title,
        messages::tip_audit_trail_body,
    ),
    (
        "permission-modes",
        messages::tip_permission_modes_title,
        messages::tip_permission_modes_body,
    ),
    (
        "permission-rules",
        messages::tip_permission_rules_title,
        messages::tip_permission_rules_body,
    ),
    (
        "sandbox-controls",
        messages::tip_sandbox_controls_title,
        messages::tip_sandbox_controls_body,
    ),
    (
        "custom-agents",
        messages::tip_custom_agents_title,
        messages::tip_custom_agents_body,
    ),
    ("hooks", messages::tip_hooks_title, messages::tip_hooks_body),
    (
        "incognito",
        messages::tip_incognito_title,
        messages::tip_incognito_body,
    ),
    (
        "context-attachments",
        messages::tip_context_attachments_title,
        messages::tip_context_attachments_body,
    ),
    (
        "session-fork",
        messages::tip_session_fork_title,
        messages::tip_session_fork_body,
    ),
    (
        "mcp-connectors",
        messages::tip_mcp_connectors_title,
        messages::tip_mcp_connectors_body,
    ),
    (
        "plugins",
        messages::tip_plugins_title,
        messages::tip_plugins_body,
    ),
    (
        "skills-and-instructions",
        messages::tip_skills_and_instructions_title,
        messages::tip_skills_and_instructions_body,
    ),
    (
        "reasoning-effort",
        messages::tip_reasoning_effort_title,
        messages::tip_reasoning_effort_body,
    ),
    (
        "local-models",
        messages::tip_local_models_title,
        messages::tip_local_models_body,
    ),
    (
        "prompt-queue-and-vi",
        messages::tip_prompt_queue_and_vi_title,
        messages::tip_prompt_queue_and_vi_body,
    ),
    (
        "headless-automation",
        messages::tip_headless_automation_title,
        messages::tip_headless_automation_body,
    ),
    (
        "how-it-works",
        messages::tip_how_it_works_title,
        messages::tip_how_it_works_body,
    ),
];

/// The identifier of every tip that has localized text, in no particular order.
pub fn ids() -> impl Iterator<Item = &'static str> {
    ENTRIES.iter().map(|(id, _, _)| *id)
}

/// Localized `(title, body)` for the tip with stable identifier `id`, or `None` where no tip has
/// that identifier.
pub fn text(id: &str) -> Option<(&'static str, &'static str)> {
    ENTRIES
        .iter()
        .find(|(entry, _, _)| *entry == id)
        .map(|(_, title, body)| (title(), body()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    /// An empty title or body would draw a blank tip on the opening screen.
    #[test]
    fn every_tip_has_non_empty_localized_title_and_body() {
        for id in ids() {
            let (title, body) = text(id).unwrap();
            assert!(!title.is_empty(), "empty title for {id}");
            assert!(!body.is_empty(), "empty body for {id}");
        }
    }

    /// A duplicate identifier or title would pair a tip with another tip's copy.
    #[test]
    fn identifiers_are_unique_and_each_finds_its_own_text() {
        let found: Vec<&str> = ids().collect();
        assert_eq!(found.len(), found.iter().collect::<HashSet<_>>().len());
        let titles: HashSet<&str> = found.iter().map(|id| text(id).unwrap().0).collect();
        assert_eq!(titles.len(), found.len(), "two tips share a title");
    }

    /// An unknown identifier must find no text, so the caller falls back instead of drawing the
    /// wrong copy.
    #[test]
    fn an_identifier_no_tip_has_finds_no_text() {
        assert_eq!(text("no-such-tip"), None);
        assert_eq!(text(""), None);
    }
}
