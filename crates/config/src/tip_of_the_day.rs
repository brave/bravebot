//! Curated "Tip of the day" schedule and documentation links.
//!
//! Shared between the terminal interface (`bravebot-tui`) and the desktop bridge
//! (`bravebot-ui-bridge`) so both front ends rotate on the same UTC day schedule and obey the same
//! `tipOfTheDay` setting (default on). Localized titles and bodies live in `bravebot-i18n::tips`
//! and are found by [`Tip::id`] (LOCALE-1).

use std::time::{SystemTime, UNIX_EPOCH};

/// Base URL of the Bravebot documentation site.
pub const DOCS_BASE_URL: &str = "https://brave.github.io/bravebot/";

/// Seconds in one UTC day, used for daily tip rotation.
const SECONDS_PER_DAY: u64 = 86_400;

/// Metadata for one curated tip shown on startup when `tipOfTheDay` is enabled.
///
/// The localized title and body for each entry live in `bravebot_i18n::tips`, found by `id`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tip {
    /// Stable identifier for this tip.
    pub id: &'static str,
    /// Optional documentation URL for readers who want more detail.
    pub doc_url: Option<&'static str>,
}

/// Curated list of non-obvious, high-value Bravebot features, in rotation order.
const TIPS: &[Tip] = &[
    Tip {
        id: "shell-mode",
        doc_url: Some("https://brave.github.io/bravebot/using/shell-mode"),
    },
    Tip {
        id: "rewind-and-hunks",
        doc_url: Some("https://brave.github.io/bravebot/using/rewind"),
    },
    Tip {
        id: "manifest-mode",
        doc_url: Some("https://brave.github.io/bravebot/using/manifest-mode"),
    },
    Tip {
        id: "vetting",
        doc_url: Some("https://brave.github.io/bravebot/security/vetting"),
    },
    Tip {
        id: "file-watches",
        doc_url: Some("https://brave.github.io/bravebot/using/watches"),
    },
    Tip {
        id: "audit-trail",
        doc_url: Some("https://brave.github.io/bravebot/security/audit-trail"),
    },
    Tip {
        id: "permission-modes",
        doc_url: Some("https://brave.github.io/bravebot/security/permission-modes"),
    },
    Tip {
        id: "permission-rules",
        doc_url: Some("https://brave.github.io/bravebot/security/permission-rules"),
    },
    Tip {
        id: "sandbox-controls",
        doc_url: Some("https://brave.github.io/bravebot/security/sandbox"),
    },
    Tip {
        id: "custom-agents",
        doc_url: Some("https://brave.github.io/bravebot/customize/agents"),
    },
    Tip {
        id: "hooks",
        doc_url: Some("https://brave.github.io/bravebot/customize/hooks"),
    },
    Tip {
        id: "incognito",
        doc_url: Some("https://brave.github.io/bravebot/using/incognito"),
    },
    Tip {
        id: "context-attachments",
        doc_url: Some("https://brave.github.io/bravebot/using/context"),
    },
    Tip {
        id: "session-fork",
        doc_url: Some("https://brave.github.io/bravebot/using/sessions"),
    },
    Tip {
        id: "mcp-connectors",
        doc_url: Some("https://brave.github.io/bravebot/customize/mcp-servers"),
    },
    Tip {
        id: "plugins",
        doc_url: Some("https://brave.github.io/bravebot/customize/plugins"),
    },
    Tip {
        id: "skills-and-instructions",
        doc_url: Some("https://brave.github.io/bravebot/customize/skills"),
    },
    Tip {
        id: "reasoning-effort",
        doc_url: Some("https://brave.github.io/bravebot/customize/effort"),
    },
    Tip {
        id: "local-models",
        doc_url: Some("https://brave.github.io/bravebot/customize/providers/ollama"),
    },
    Tip {
        id: "prompt-queue-and-vi",
        doc_url: Some("https://brave.github.io/bravebot/using/interactive-mode"),
    },
    Tip {
        id: "headless-automation",
        doc_url: Some("https://brave.github.io/bravebot/using/headless"),
    },
    Tip {
        id: "how-it-works",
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

/// The tip index for a given UTC day number since the Unix epoch.
fn index_for_day(day: u64) -> usize {
    let count = u64::try_from(TIPS.len()).unwrap_or(1);
    usize::try_from(day % count).unwrap_or(0)
}

/// The tip index for the UTC day containing `now`.
pub fn day_index(now: SystemTime) -> usize {
    let day = now.duration_since(UNIX_EPOCH).unwrap_or_default().as_secs() / SECONDS_PER_DAY;
    index_for_day(day)
}

/// The tip for a given UTC day number since the Unix epoch.
pub fn for_day(day: u64) -> &'static Tip {
    at(index_for_day(day))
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

    /// A missing key must leave tips on, and only an explicit false turns them off.
    #[test]
    fn default_is_enabled_and_explicit_false_disables() {
        assert!(enabled(None));
        assert!(enabled(Some(true)));
        assert!(!enabled(Some(false)));
    }

    /// Ids key the localized copy and links must stay under the docs site, so a duplicate id or a
    /// stray URL would pair a tip with the wrong text or send a reader elsewhere.
    #[test]
    fn catalog_entries_are_well_formed_and_unique() {
        let tips = all();
        assert!(!tips.is_empty());
        let mut ids = HashSet::new();
        for tip in tips {
            assert!(!tip.id.is_empty(), "tip id must not be empty");
            assert!(ids.insert(tip.id), "duplicate tip id: {}", tip.id);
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

    /// Every front end must show the same tip on a given UTC day, so the index moves once per day
    /// and wraps at the end of the catalog.
    #[test]
    fn daily_rotation_advances_once_per_utc_day_and_wraps() {
        let count = u64::try_from(all().len()).unwrap_or(0);
        assert!(count > 0);
        assert_ne!(for_day(0).id, for_day(1).id);
        assert_eq!(for_day(0).id, for_day(count).id);

        let morning = UNIX_EPOCH + Duration::from_secs(10 * SECONDS_PER_DAY + 3_600);
        let evening = UNIX_EPOCH + Duration::from_secs(10 * SECONDS_PER_DAY + 80_000);
        let next_day = UNIX_EPOCH + Duration::from_secs(11 * SECONDS_PER_DAY + 60);
        assert_eq!(day_index(morning), day_index(evening));
        assert_ne!(day_index(morning), day_index(next_day));
    }
}
