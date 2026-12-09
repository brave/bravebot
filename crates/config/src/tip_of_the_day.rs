//! Curated "Tip of the day" entries highlighting capabilities a person might otherwise miss.
//!
//! Shared between the terminal interface (`bravebot-tui`) and the desktop bridge
//! (`bravebot-ui-bridge`) so both front ends show the same tips, rotate on the same UTC day
//! schedule, and obey the same `tipOfTheDay` setting (default on).

use std::time::{SystemTime, UNIX_EPOCH};

/// Base URL of the Bravebot documentation site.
pub const DOCS_BASE_URL: &str = "https://brave.github.io/bravebot/";

/// Seconds in one UTC day, used for daily tip rotation.
const SECONDS_PER_DAY: u64 = 86_400;

/// One curated tip shown on startup when `tipOfTheDay` is enabled.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tip {
    /// Stable identifier for this tip.
    pub id: &'static str,
    /// Short title naming the capability.
    pub title: &'static str,
    /// Concise description of what the feature does and how to use it.
    pub body: &'static str,
    /// Optional documentation URL for readers who want more detail.
    pub doc_url: Option<&'static str>,
}

/// Curated list of non-obvious, high-value Bravebot features.
const TIPS: &[Tip] = &[
    Tip {
        id: "shell-mode",
        title: "Run your own shell commands with !",
        body: "Start a line with ! in the terminal to run a shell command directly without giving the model a shell. Its output stays out of the model's context unless you choose to share it.",
        doc_url: Some("https://brave.github.io/bravebot/using/shell-mode"),
    },
    Tip {
        id: "rewind-and-hunks",
        title: "Undo full turns or individual diff hunks",
        body: "Use /undo or /rewind to step back to an earlier turn, or /hunks to revert individual diff hunks without discarding the rest of an edit.",
        doc_url: Some("https://brave.github.io/bravebot/using/rewind"),
    },
    Tip {
        id: "manifest-mode",
        title: "Plan once and run safely with Manifest Mode",
        body: "For batch work over untrusted inputs, Manifest Mode lets the model plan every step before anything is read. You approve the plan once and it runs without further model decisions.",
        doc_url: Some("https://brave.github.io/bravebot/using/manifest-mode"),
    },
    Tip {
        id: "vetting",
        title: "Vet quarantined content before promoting it",
        body: "When web pages, PDFs, or untrusted files are quarantined, a separate vetting model can inspect them for prompt injection before you promote anything into context.",
        doc_url: Some("https://brave.github.io/bravebot/security/vetting"),
    },
    Tip {
        id: "file-watches",
        title: "Arm file watches for automatic turns",
        body: "Set up a watch so matching file changes automatically trigger a new turn, useful for continuous code review, doc checks, or test loops.",
        doc_url: Some("https://brave.github.io/bravebot/using/watches"),
    },
    Tip {
        id: "audit-trail",
        title: "Inspect every trust and approval decision",
        body: "Every read, write, fetch, and approval in a session is recorded in an audit trail you can review to see why an action ran or was refused.",
        doc_url: Some("https://brave.github.io/bravebot/security/audit-trail"),
    },
    Tip {
        id: "permission-modes",
        title: "Switch permission modes to match your task",
        body: "Cycle between Ask, Accept Edits, and Plan modes. Plan mode lets the model explore your repository and propose changes without modifying files.",
        doc_url: Some("https://brave.github.io/bravebot/security/permission-modes"),
    },
    Tip {
        id: "permission-rules",
        title: "Pre-approve or block actions with permission rules",
        body: "Add permission rules in settings.json to allow trusted test commands or block sensitive paths automatically across sessions.",
        doc_url: Some("https://brave.github.io/bravebot/security/permission-rules"),
    },
    Tip {
        id: "sandbox-controls",
        title: "Confine commands and scrub credentials",
        body: "Commands executed by the run tool run inside an OS sandbox with scrubbed environment variables and host-level network controls so secrets stay out of subprocesses.",
        doc_url: Some("https://brave.github.io/bravebot/security/sandbox"),
    },
    Tip {
        id: "custom-agents",
        title: "Create specialized bots and delegates",
        body: "Define reusable agents with standing instructions, tool limits, model choices, and isolated checkouts, then summon them with @ when you need a specialist.",
        doc_url: Some("https://brave.github.io/bravebot/customize/agents"),
    },
    Tip {
        id: "hooks",
        title: "Automate checks with lifecycle hooks",
        body: "Attach your own commands to session, turn, tool, or approval hooks to run formatters, linters, or notifications automatically.",
        doc_url: Some("https://brave.github.io/bravebot/customize/hooks"),
    },
    Tip {
        id: "incognito",
        title: "Use incognito mode for sensitive sessions",
        body: "Start an incognito session when you want no prompt history, session records, or audit files written to disk.",
        doc_url: Some("https://brave.github.io/bravebot/using/incognito"),
    },
    Tip {
        id: "context-attachments",
        title: "Attach files and images with @, paste, or drop",
        body: "Type @path to attach workspace files, paste images straight from your clipboard, or drag and drop files—each enters with an explicit trust label.",
        doc_url: Some("https://brave.github.io/bravebot/using/context"),
    },
    Tip {
        id: "session-fork",
        title: "Fork a session to explore another approach",
        body: "Fork any conversation from an earlier prompt to try an alternative direction without losing your original thread, or hand off a summary to a fresh chat.",
        doc_url: Some("https://brave.github.io/bravebot/using/sessions"),
    },
    Tip {
        id: "mcp-connectors",
        title: "Connect Brave Browser, GitHub, Gmail, or Calendar",
        body: "Add scoped MCP servers with per-tool approval and confinement so you can read browser tabs, issues, or mail without exposing untrusted content to the planner.",
        doc_url: Some("https://brave.github.io/bravebot/customize/mcp-servers"),
    },
    Tip {
        id: "plugins",
        title: "Install bundled skills, hooks, and agents as plugins",
        body: "Install a plugin from a folder or git URL and review every skill, hook, and MCP server it declares before enabling it.",
        doc_url: Some("https://brave.github.io/bravebot/customize/plugins"),
    },
    Tip {
        id: "skills-and-instructions",
        title: "Keep team conventions in AGENTS.md and skills",
        body: "Add an AGENTS.md file in your repository for standing instructions, or package multi-step workflows as reusable skills invoked on demand.",
        doc_url: Some("https://brave.github.io/bravebot/customize/skills"),
    },
    Tip {
        id: "reasoning-effort",
        title: "Tune reasoning effort with /effort",
        body: "Raise reasoning effort for hard debugging or architecture work, or lower it for fast, routine edits.",
        doc_url: Some("https://brave.github.io/bravebot/customize/effort"),
    },
    Tip {
        id: "local-models",
        title: "Run locally with Ollama, LM Studio, or llama-server",
        body: "Point Bravebot at a local model server to keep every prompt and source file on your own machine.",
        doc_url: Some("https://brave.github.io/bravebot/customize/providers/ollama"),
    },
    Tip {
        id: "prompt-queue-and-vi",
        title: "Queue follow-ups and edit in vi mode",
        body: "Queue follow-up prompts while a turn is still running, or switch to vi keybindings in /config for modal prompt editing.",
        doc_url: Some("https://brave.github.io/bravebot/using/interactive-mode"),
    },
    Tip {
        id: "headless-automation",
        title: "Script Bravebot in headless mode or from editors",
        body: "Pipe tasks into bravebot with structured JSON output for CI checks, scheduled runs, or editor integrations over ACP.",
        doc_url: Some("https://brave.github.io/bravebot/using/headless"),
    },
    Tip {
        id: "how-it-works",
        title: "Structural prompt-injection protection",
        body: "Untrusted content from web fetches, files, or MCP servers is carried by the driver without ever entering the planner's context.",
        doc_url: Some("https://brave.github.io/bravebot/how-it-works"),
    },
];

/// Every curated tip, in rotation order.
pub fn all() -> &'static [Tip] {
    TIPS
}

/// Whether Tip of the Day is enabled given the optional `tipOfTheDay` setting (default on).
pub fn enabled(setting: Option<bool>) -> bool {
    setting.unwrap_or(true)
}

/// The tip index for the UTC day containing `now`.
pub fn day_index(now: SystemTime) -> usize {
    let day = now.duration_since(UNIX_EPOCH).unwrap_or_default().as_secs() / SECONDS_PER_DAY;
    (day as usize) % TIPS.len()
}

/// The tip for a given UTC day number since the Unix epoch.
pub fn for_day(day: u64) -> &'static Tip {
    at(day as usize)
}

/// The tip at `index`, wrapping around the catalog length.
pub fn at(index: usize) -> &'static Tip {
    &TIPS[index % TIPS.len()]
}

/// Today's tip index (UTC).
pub fn today_index() -> usize {
    day_index(SystemTime::now())
}

/// Today's tip (UTC).
pub fn today() -> &'static Tip {
    at(today_index())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;
    use std::time::Duration;

    #[test]
    fn default_is_enabled_and_explicit_false_disables() {
        assert!(enabled(None));
        assert!(enabled(Some(true)));
        assert!(!enabled(Some(false)));
    }

    #[test]
    fn catalog_entries_are_well_formed_and_unique() {
        let tips = all();
        assert!(!tips.is_empty());
        let mut ids = HashSet::new();
        for tip in tips {
            assert!(!tip.id.is_empty(), "tip id must not be empty");
            assert!(ids.insert(tip.id), "duplicate tip id: {}", tip.id);
            assert!(!tip.title.is_empty(), "empty title for {}", tip.id);
            assert!(!tip.body.is_empty(), "empty body for {}", tip.id);
            if let Some(url) = tip.doc_url {
                assert!(
                    url.starts_with(DOCS_BASE_URL),
                    "doc url for {} must point under {}: {}",
                    tip.id,
                    DOCS_BASE_URL,
                    url
                );
            }
        }
    }

    #[test]
    fn daily_rotation_advances_once_per_utc_day_and_wraps() {
        let count = all().len() as u64;
        assert_ne!(for_day(0).id, for_day(1).id);
        assert_eq!(for_day(0).id, for_day(count).id);

        let morning = UNIX_EPOCH + Duration::from_secs(10 * SECONDS_PER_DAY + 3_600);
        let evening = UNIX_EPOCH + Duration::from_secs(10 * SECONDS_PER_DAY + 80_000);
        let next_day = UNIX_EPOCH + Duration::from_secs(11 * SECONDS_PER_DAY + 60);
        assert_eq!(day_index(morning), day_index(evening));
        assert_ne!(day_index(morning), day_index(next_day));
    }
}
