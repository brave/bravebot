//! A list of strings the person wrote, whose entries a `Debug` never prints.
//!
//! An entry may be the very thing that is to be kept out of places: a transcript, a trail, a
//! pasted report. A variable name pasted into the wrong field is the key itself, and a registered
//! private value is the text to be withheld. A `Debug` of the list says how many entries there are
//! and nothing of them. Every reader takes the list as a slice, which this dereferences to, so what
//! is read is the same as for a `Vec`.

use std::fmt;

/// The entries of a list a person wrote, in the order written.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Withheld(Vec<String>);

impl Withheld {
    /// The entries, as written.
    pub fn new(entries: Vec<String>) -> Self {
        Self(entries)
    }
}

impl std::ops::Deref for Withheld {
    type Target = [String];

    fn deref(&self) -> &[String] {
        &self.0
    }
}

impl fmt::Debug for Withheld {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Withheld(<{} withheld>)", self.0.len())
    }
}
