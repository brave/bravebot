//! A stand-in for the casefold flag of each directory, so the tests of a workspace with one
//! directory below it that answers differently run on every host.
//!
//! It answers as the `per_directory` filesystem of `workspace.rs` does: the directories listed
//! fold the names looked up directly inside them, every other directory keeps case. The two layouts
//! of issue 4829 are [`ROOT_KEEPS_D_FOLDS`] and [`ROOT_FOLDS_D_KEEPS`], where `D` is the directory
//! `D` directly below the workspace root.

use bravebot_core::CaseFolding;
use bravebot_core::trust::{CaseSource, DirectoryCase};

/// An ordinary workspace with a casefold directory `D` below it.
pub const ROOT_KEEPS_D_FOLDS: Layout = Layout {
    name: "ordinary workspace, casefold D",
    root_folds: false,
    d_folds: true,
};

/// A casefold workspace with an ordinary directory `D` below it.
pub const ROOT_FOLDS_D_KEEPS: Layout = Layout {
    name: "casefold workspace, ordinary D",
    root_folds: true,
    d_folds: false,
};

/// Whether the workspace root folds the names looked up in it, and whether `D` does.
#[derive(Clone, Copy)]
pub struct Layout {
    pub name: &'static str,
    pub root_folds: bool,
    pub d_folds: bool,
}

impl Layout {
    /// The answer for each directory of a workspace at `root`: `root` itself and `root/D`.
    pub fn source(self, root: &str) -> CaseSource {
        CaseSource::asked(PerDirectory {
            root: root.trim_end_matches('/').to_string(),
            root_folds: self.root_folds,
            d_folds: self.d_folds,
        })
    }
}

struct PerDirectory {
    root: String,
    root_folds: bool,
    d_folds: bool,
}

impl DirectoryCase for PerDirectory {
    fn folding_in(&self, directory: &str) -> CaseFolding {
        let below = match directory.strip_prefix(self.root.as_str()) {
            Some(rest) => rest.trim_start_matches('/'),
            None if directory.starts_with('/') => return CaseFolding::Keeps,
            None => directory,
        };
        match below {
            "" => self.root_folds.into(),
            "D" => self.d_folds.into(),
            _ => CaseFolding::Keeps,
        }
    }
}
