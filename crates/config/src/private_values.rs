//! The values `privateValues` registered as private (CRED-27).
//!
//! An entry is a string the person wrote, and it is the very thing that is to be kept out of
//! places: a transcript, a trail, a pasted report. [`Values`] is the withheld list of
//! [`crate::withheld`], whose `Debug` says how many entries there are and nothing of them.

/// The entries of `privateValues`, trimmed, in the order written.
pub type Values = crate::withheld::Withheld;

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
