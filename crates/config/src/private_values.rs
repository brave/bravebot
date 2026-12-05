//! The values `privateValues` registered as private (CRED-27).
//!
//! An entry is a string the person wrote, and it is the very thing that is to be kept out of
//! places: a transcript, a trail, a pasted report. A `Debug` of this says how many entries there
//! are and nothing of them. Every reader takes the list as a slice, which this dereferences to.

use std::fmt;

/// The entries of `privateValues`, trimmed, in the order written.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Values(Vec<String>);

impl Values {
    /// The entries, as written.
    pub fn new(entries: Vec<String>) -> Self {
        Self(entries)
    }
}

impl std::ops::Deref for Values {
    type Target = [String];

    fn deref(&self) -> &[String] {
        &self.0
    }
}

impl fmt::Debug for Values {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Values(<{} withheld>)", self.0.len())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A `Debug` of the register says how many entries it holds and prints none of them. The
    /// regression it rejects is a derived `Debug`, which writes every registered value into any
    /// log line that formats the settings.
    #[test]
    fn debug_withholds_every_entry() {
        let held = Values::new(vec!["person@example.test".to_string()]);
        let shown = format!("{held:?}");
        assert!(!shown.contains("example"), "{shown}");
        assert!(shown.contains('1'), "{shown}");
        assert_eq!(held.len(), 1);
    }
}
