//! Localized Tip of the Day titles and bodies (LOCALE-1).
//!
//! Indexed in lockstep with `bravebot_config::tip_of_the_day::all()`, so every tip's text comes
//! from the active message catalog while rotation and documentation URLs stay shared in
//! `bravebot-config`.

use crate::messages;

/// Number of localized tips in the catalog.
pub const COUNT: usize = 22;

/// Stable identifier of the tip at `index` (wrapping around [`COUNT`]), for asserting alignment
/// with `bravebot_config::tip_of_the_day::all()`.
pub fn id(index: usize) -> &'static str {
    match index % COUNT {
        0 => "shell-mode",
        1 => "rewind-and-hunks",
        2 => "manifest-mode",
        3 => "vetting",
        4 => "file-watches",
        5 => "audit-trail",
        6 => "permission-modes",
        7 => "permission-rules",
        8 => "sandbox-controls",
        9 => "custom-agents",
        10 => "hooks",
        11 => "incognito",
        12 => "context-attachments",
        13 => "session-fork",
        14 => "mcp-connectors",
        15 => "plugins",
        16 => "skills-and-instructions",
        17 => "reasoning-effort",
        18 => "local-models",
        19 => "prompt-queue-and-vi",
        20 => "headless-automation",
        _ => "how-it-works",
    }
}

/// Localized `(title, body)` for the tip at `index` (wrapping around [`COUNT`]).
pub fn text(index: usize) -> (&'static str, &'static str) {
    match index % COUNT {
        0 => (
            messages::tip_shell_mode_title(),
            messages::tip_shell_mode_body(),
        ),
        1 => (
            messages::tip_rewind_and_hunks_title(),
            messages::tip_rewind_and_hunks_body(),
        ),
        2 => (
            messages::tip_manifest_mode_title(),
            messages::tip_manifest_mode_body(),
        ),
        3 => (messages::tip_vetting_title(), messages::tip_vetting_body()),
        4 => (
            messages::tip_file_watches_title(),
            messages::tip_file_watches_body(),
        ),
        5 => (
            messages::tip_audit_trail_title(),
            messages::tip_audit_trail_body(),
        ),
        6 => (
            messages::tip_permission_modes_title(),
            messages::tip_permission_modes_body(),
        ),
        7 => (
            messages::tip_permission_rules_title(),
            messages::tip_permission_rules_body(),
        ),
        8 => (
            messages::tip_sandbox_controls_title(),
            messages::tip_sandbox_controls_body(),
        ),
        9 => (
            messages::tip_custom_agents_title(),
            messages::tip_custom_agents_body(),
        ),
        10 => (messages::tip_hooks_title(), messages::tip_hooks_body()),
        11 => (
            messages::tip_incognito_title(),
            messages::tip_incognito_body(),
        ),
        12 => (
            messages::tip_context_attachments_title(),
            messages::tip_context_attachments_body(),
        ),
        13 => (
            messages::tip_session_fork_title(),
            messages::tip_session_fork_body(),
        ),
        14 => (
            messages::tip_mcp_connectors_title(),
            messages::tip_mcp_connectors_body(),
        ),
        15 => (messages::tip_plugins_title(), messages::tip_plugins_body()),
        16 => (
            messages::tip_skills_and_instructions_title(),
            messages::tip_skills_and_instructions_body(),
        ),
        17 => (
            messages::tip_reasoning_effort_title(),
            messages::tip_reasoning_effort_body(),
        ),
        18 => (
            messages::tip_local_models_title(),
            messages::tip_local_models_body(),
        ),
        19 => (
            messages::tip_prompt_queue_and_vi_title(),
            messages::tip_prompt_queue_and_vi_body(),
        ),
        20 => (
            messages::tip_headless_automation_title(),
            messages::tip_headless_automation_body(),
        ),
        _ => (
            messages::tip_how_it_works_title(),
            messages::tip_how_it_works_body(),
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_tip_has_non_empty_localized_title_and_body() {
        for index in 0..COUNT {
            let (title, body) = text(index);
            assert!(!title.is_empty(), "empty title at {index}");
            assert!(!body.is_empty(), "empty body at {index}");
        }
    }
}
