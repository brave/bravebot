//! The `file-changed` entries of a session the desktop interface, an editor or the local host
//! holds, looked at on a thread of their own for as long as the session is open (HOOK-2).
//!
//! [`bravebot_agent::hooks::Looking`] does the looking, runs the commands and collects what a hook
//! said when it went wrong. This holds it until the next turn that ends says it in its notices
//! (HOOK-7). It decides nothing from a hook's output (HOOK-6): the sentences are the
//! driver's own and are carried as they are.

use std::sync::{Arc, Mutex};

/// The sentences held for the next turn that ends, shared with the thread that collects them.
///
/// A turn holds the session's state for as long as it runs, so this is read through a clone of the
/// handle and never through the state.
pub(crate) type Held = Arc<Mutex<Vec<String>>>;

/// The most sentences held. A hook that fails at every look would otherwise grow what is held for
/// as long as no turn ends, so the sentences past this are dropped, the newest first.
const MOST_HELD: usize = 64;

/// Hold what the hooks said for the next turn that ends, in the order it was said, up to
/// [`MOST_HELD`] sentences in all.
fn hold(held: &Held, said: Vec<String>) {
    let mut held = held
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let room = MOST_HELD.saturating_sub(held.len());
    held.extend(said.into_iter().take(room));
}

/// Take what is held, leaving nothing.
pub(crate) fn take(held: &Held) -> Vec<String> {
    let mut held = held
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    std::mem::take(&mut *held)
}

/// A session's [`bravebot_agent::hooks::FileChanged`] entries, looked at while no turn is running.
///
/// Dropping it asks the looks to stop and waits for the collector, which hands over what was left.
/// It does not wait for a hook that is running: that ends at its own bound (HOOK-7), and a pass
/// already under way may finish.
pub(crate) struct Looking {
    held: Held,
    _looking: bravebot_agent::hooks::Looking,
}

impl Looking {
    /// Begin looking, or `None` where `watched` keeps no entry.
    pub(crate) fn begin(watched: bravebot_agent::hooks::FileChanged) -> Option<Self> {
        let held: Held = Arc::default();
        let into = Arc::clone(&held);
        let looking = bravebot_agent::hooks::Looking::begin(watched, move |said| {
            hold(&into, said);
        })?;
        Some(Self {
            held,
            _looking: looking,
        })
    }

    /// The handle a turn reads what is held through, without the session's state.
    pub(crate) fn handle(&self) -> Held {
        Arc::clone(&self.held)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn taking_what_is_held_leaves_nothing_and_keeps_the_order() {
        let held: Held = Arc::default();
        held.lock()
            .unwrap()
            .extend(["one".to_string(), "two".to_string()]);
        assert_eq!(take(&held), vec!["one".to_string(), "two".to_string()]);
        assert!(take(&held).is_empty());
    }

    /// HOOK-7: a hook that fails at every look cannot grow what is held without bound. The
    /// regression it rejects is a list that keeps every sentence until a turn ends.
    #[test]
    fn a_flood_of_sentences_is_held_up_to_a_bound_and_in_order() {
        let held: Held = Arc::default();
        let flood =
            |from: usize, to: usize| -> Vec<String> { (from..to).map(|n| n.to_string()).collect() };

        hold(&held, flood(0, MOST_HELD - 1));
        hold(&held, flood(MOST_HELD - 1, MOST_HELD * 3));
        hold(&held, flood(MOST_HELD * 3, MOST_HELD * 4));

        let taken = take(&held);
        assert_eq!(taken.len(), MOST_HELD);
        let kept: Vec<String> = (0..MOST_HELD).map(|n| n.to_string()).collect();
        assert_eq!(taken, kept, "the first sentences are kept, in order");
        hold(&held, vec!["after".to_string()]);
        assert_eq!(take(&held), vec!["after".to_string()]);
    }

    #[test]
    fn no_entry_keeps_no_looking() {
        let scratch = tempfile::tempdir().unwrap();
        let nowhere = scratch.path().join("no-such-directory");
        let watched = bravebot_agent::hooks::FileChanged::read(
            Some(&nowhere),
            &nowhere,
            std::time::Instant::now(),
        );
        assert!(Looking::begin(watched).is_none());
    }
}
