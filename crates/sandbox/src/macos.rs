//! macOS confinement via Seatbelt.
//!
//! Wraps the target command in `sandbox-exec` with a generated deny-by-default
//! profile. The mechanism is what Chrome and Firefox use for their renderer
//! processes; the `sandbox_init` C API is marked deprecated but has no supported
//! replacement for binaries distributed outside the App Store, and `sandbox-exec`
//! remains present on supported macOS versions.
//!
//! Verified empirically: with `(deny default)` a process cannot reach the network
//! (curl fails to resolve or connect) and cannot create files, while still being able
//! to exec and read permitted paths.

use crate::policy::{
    Capabilities, ConfinementLevel, PROTECTED_DIRECTORIES, PROTECTED_FILES, SandboxPolicy,
    with_their_resolved_spelling,
};
use crate::process::{ConfinedChild, Environment, Streams};
use crate::{Sandbox, SandboxError};
#[cfg(test)]
use bravebot_sandbox_rules::quote::seatbelt_literal as quote;
use bravebot_sandbox_rules::seatbelt::{
    self, Action, Hold, Parts, Row, Rule, Target, Write, write,
};
use std::ffi::{OsStr, OsString};
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::process::Command;

const SANDBOX_EXEC: &str = "/usr/bin/sandbox-exec";

// The fixed lists a profile names, which the tests check it for.
#[cfg(all(test, target_os = "macos"))]
use bravebot_sandbox_rules::seatbelt::{MACH_SERVICES, RESOLVER, TRUST_SERVICES};

/// The pattern of a path with a `.git` component, in either case, since the default volume opens
/// `.GIT` when git asks for `.git`.
const GIT_DIRECTORY: &str = "/\\.[Gg][Ii][Tt](/|$)";

/// The profile line refusing a write to any path [`GIT_DIRECTORY`] matches.
#[cfg(all(test, target_os = "macos"))]
const GIT_DIRECTORY_WRITE: &str = "(deny file-write* (regex #\"/\\.[Gg][Ii][Tt](/|$)\"))\n";

/// A refusal of `write` at `path` and everything beneath it.
fn refuse_subpath(write: Write, path: &Path) -> Hold {
    hold(
        Action::Deny,
        write,
        Target::Subpath(path.to_string_lossy().into_owned()),
    )
}

/// A refusal of `write` at exactly `path`.
fn refuse_literal(write: Write, path: &Path) -> Hold {
    hold(
        Action::Deny,
        write,
        Target::Literal(path.to_string_lossy().into_owned()),
    )
}

/// A rule about writing, which the profile holds after the write rows.
fn hold(action: Action, write: Write, target: Target) -> Hold {
    Hold {
        action,
        write,
        target,
    }
}

/// Each of `rows` as a row of the profile, in order.
fn rows(rows: Vec<(&Path, bool)>) -> Vec<Row> {
    rows.into_iter()
        .map(|(path, allows)| Row {
            path: path.to_string_lossy().into_owned(),
            allows,
        })
        .collect()
}

/// A name as a regular expression that matches every spelling `bravebot_core::protected::is_protected`
/// reads as the name: either letter case, and the letters whose case mapping reaches an ASCII
/// one, which are `\u{17f}` for `s`, `\u{131}` for `i` and the Kelvin sign `\u{212a}` for `k`. A
/// volume that folds case opens each of them as the name.
///
/// Trailing dots and spaces and a `\` separator are not matched: they spell another name on this
/// platform.
fn name_pattern(name: &str) -> String {
    let mut out = String::new();
    for letter in name.chars() {
        match letter {
            's' => out.push_str("(s|S|\u{17f})"),
            'i' => out.push_str("(i|I|\u{131})"),
            'k' => out.push_str("(k|K|\u{212a})"),
            '.' => out.push_str("\\."),
            letter if letter.is_ascii_alphabetic() => {
                out.push('[');
                out.push(letter.to_ascii_lowercase());
                out.push(letter.to_ascii_uppercase());
                out.push(']');
            }
            letter => out.push(letter),
        }
    }
    out
}

/// `text` with every character a regular expression reads as syntax escaped.
fn regex_literal(text: &str) -> String {
    let mut out = String::new();
    for letter in text.chars() {
        if ".[]()*+?{}|\\^$".contains(letter) {
            out.push('\\');
        }
        out.push(letter);
    }
    out
}

/// The sum of the write-row path bytes above which the rows an enumeration listed are merged into
/// one grant of their directory (SANDBOX-36).
///
/// `sandbox-exec` compiles the rules of one operation into one data object and refuses an object
/// above 65535 bytes, whatever the length of the profile text (measured: 3000 rows of one
/// operation make 190957 bytes of text and compile, 6545 short ones do not). The object is about
/// the length of the paths in it, and up to twice that for short random names, so a row set above
/// this many bytes of paths is merged while a smaller one is written as it is.
const WRITE_PATH_BUDGET: usize = 24_000;

/// The fewest listed rows of one directory worth merging into a grant of that directory.
const MERGE_AT_LEAST: usize = 16;

/// The length `sandbox-exec` accepts for what it compiles of one operation (SANDBOX-36).
const COMPILED_LIMIT: usize = 65_535;

/// The write rows [`merge_listed_writes`] replaced and what it wrote in their place.
#[derive(Debug, Default)]
struct Merged {
    /// The directories now granted whole.
    directories: Vec<PathBuf>,
    /// The listed rows the grants of `directories` replace.
    folded: Vec<PathBuf>,
    /// The paths granted: each of `directories`.
    allowed: Vec<PathBuf>,
    /// The entries of `directories` that no listed row named, each refused again beneath the
    /// grant: a link, a path on the way to a refusal, a refused path.
    refused: Vec<PathBuf>,
}

/// Replaces the rows `policy` lists for the entries of one directory with one grant of the
/// directory, once the paths of its write rows pass `budget` bytes (SANDBOX-36).
///
/// `writable_without_a_request` lists every entry of `/` and of each directory on the way to a
/// refusal, which is a row for each entry of the machine. The directory is granted whole and each
/// entry that had no row is refused again beneath the grant. The directory itself is refused as a
/// path and refused the making of a name directly in it, as it was without a grant of it, so a
/// stage still makes no new entry of the home directory or of `/`. A directory that cannot be
/// listed, one that a refusal of a write is at or above, and one with fewer than
/// [`MERGE_AT_LEAST`] listed rows are left as rows.
///
/// A name the directory held when the profile was written and a stage removed cannot be made
/// again, and a file cannot be renamed over a direct entry of the directory, since both make a
/// name there. Writing, deleting and renaming within the entries is unchanged.
///
/// This widens write rows to a grant of the directory, which is a gate, and `bravebot-sandbox` is
/// not set up for Verus (VER-001), so no contract covers it. A contract would state that every
/// entry of a merged directory that had no row, and every path the policy refuses, is still
/// refused after the merge.
fn merge_listed_writes(policy: &SandboxPolicy, budget: usize) -> Merged {
    let total: usize = policy
        .writable
        .iter()
        .map(|row| row.path.as_os_str().len())
        .sum();
    if total <= budget {
        return Merged::default();
    }
    let refused = with_their_resolved_spelling(&policy.unwritable);
    let mut groups: std::collections::BTreeMap<&Path, Vec<&Path>> =
        std::collections::BTreeMap::new();
    for row in &policy.writable {
        if let (true, Some(parent)) = (row.listed, row.path.parent())
            && !policy.unwritable.contains(&row.path)
        {
            groups.entry(parent).or_default().push(&row.path);
        }
    }
    let rows: std::collections::HashSet<&Path> = policy
        .writable
        .iter()
        .map(|row| row.path.as_path())
        .collect();
    let has_a_row = |path: &Path| rows.contains(path);
    // A row the caller named for a path that is not there yet is made by the stage, and the
    // refusal of making a name in the directory would refuse it.
    let names_a_new_entry = |directory: &Path| {
        policy
            .writable
            .iter()
            .any(|row| !row.listed && row.path.parent() == Some(directory) && !row.path.exists())
    };
    let candidates: Vec<&Path> = groups
        .iter()
        .filter(|(directory, rows)| {
            rows.len() >= MERGE_AT_LEAST
                && !has_a_row(directory)
                && !policy
                    .writable
                    .iter()
                    .any(|row| !row.listed && directory.starts_with(&row.path))
                && !names_a_new_entry(directory)
                && !refused.iter().any(|path| directory.starts_with(path))
        })
        .map(|(directory, _)| *directory)
        .collect();
    // Every candidate is listed before any hole is decided. A candidate that cannot be listed is
    // left as rows and gets no grant, so the grant of its parent covers it whole unless the
    // parent refuses it again. Whether a directory lists does not depend on another, so the set
    // that lists is final here and each hole is judged against it.
    let listed: std::collections::BTreeMap<&Path, Vec<PathBuf>> = candidates
        .iter()
        .copied()
        .filter_map(|directory| Some((directory, entries_as_text(directory)?)))
        .collect();
    let mut merged = Merged::default();
    for (directory, children) in &listed {
        merged.directories.push(directory.to_path_buf());
        merged.allowed.push(directory.to_path_buf());
        merged
            .folded
            .extend(groups[directory].iter().map(|row| row.to_path_buf()));
        // A child that is merged has a grant and holes of its own, and one with no row that was
        // not merged, a candidate that could not be listed included, is refused here.
        merged.refused.extend(
            children
                .iter()
                .filter(|child| {
                    !has_a_row(child)
                        && !listed.contains_key(child.as_path())
                        && !refused.contains(*child)
                })
                .cloned(),
        );
    }
    merged
}

/// The paths of the entries of `directory`, or nothing where it cannot be listed or an entry of
/// it has a name that is not text, which a refusal cannot name, so it would be granted with the
/// directory and written as a different path.
fn entries_as_text(directory: &Path) -> Option<Vec<PathBuf>> {
    text_paths(
        std::fs::read_dir(directory)
            .ok()?
            .map(|entry| entry.map(|entry| entry.path())),
    )
}

/// `paths` collected, or nothing where one failed to read or is not text (PATH-002). Nothing
/// is skipped, since a name left out would be granted with the directory.
fn text_paths(paths: impl Iterator<Item = std::io::Result<PathBuf>>) -> Option<Vec<PathBuf>> {
    let mut children = Vec::new();
    for child in paths {
        let child = child.ok()?;
        child.to_str()?;
        children.push(child);
    }
    Some(children)
}

/// The rules that follow the grants of the directories [`merge_listed_writes`] merged: the
/// directory is refused as a path, and the making of a name directly in it is refused.
fn merged_directory_rules(merged: &Merged) -> Vec<Hold> {
    let mut out = Vec::new();
    for directory in &merged.directories {
        out.push(refuse_literal(Write::Any, directory));
        let own = directory.to_string_lossy();
        out.push(hold(
            Action::Deny,
            Write::Create,
            Target::Regex(format!(
                "^{}/[^/]+$",
                regex_literal(own.trim_end_matches('/'))
            )),
        ));
    }
    out
}

/// The refusals a policy holds for the files it keeps in place ([`SandboxPolicy::kept_in_place`]).
///
/// A file is refused every write at the path, which also covers making a link to it, renaming it
/// and renaming another file over it. Seatbelt does not carry that refusal up to the directories
/// holding the file, so each of them is refused removal, which is also what renaming it away is,
/// or an empty one replaced by another directory. A path that is not on disk is refused at its
/// topmost missing name, so a directory or link made there is not the way to a file that later
/// leads elsewhere. Each path is written where it is named and where its links lead
/// (SANDBOX-12). A file made beside the held one, or removed from beside it, is not refused.
///
/// A second hard link to the file that exists before the stage starts is not covered: the refusal
/// is by path and does not follow the inode, so the caller refuses a stage in that case.
fn kept_in_place_rules(policy: &SandboxPolicy) -> Vec<Hold> {
    let mut refused: Vec<PathBuf> = Vec::new();
    let mut unlinked: Vec<PathBuf> = Vec::new();
    for kept in &policy.kept_in_place {
        for path in [kept.clone(), landed(kept)] {
            let mut missing: Option<&Path> = None;
            for above in path.ancestors().skip(1) {
                if above.as_os_str().is_empty() || above == Path::new("/") {
                    break;
                }
                if std::fs::symlink_metadata(above).is_ok() {
                    unlinked.push(above.to_path_buf());
                } else {
                    missing = Some(above);
                }
            }
            refused.push(missing.unwrap_or(&path).to_path_buf());
            refused.push(path.clone());
        }
    }
    refused.sort();
    refused.dedup();
    unlinked.sort();
    unlinked.dedup();
    let mut out: Vec<Hold> = refused
        .iter()
        .map(|path| refuse_subpath(Write::Any, path))
        .collect();
    out.extend(
        unlinked
            .iter()
            .map(|path| refuse_literal(Write::Unlink, path)),
    );
    out
}

/// The refusals that keep a refused read or write at its path.
///
/// Seatbelt matches the path a process opens and does not carry a refusal up to the directories
/// holding it, so a write row over a directory that holds a refusal also lets the stage rename a
/// directory between the row and the refusal, and the refused path is then reached under the new
/// name. Linux lists the entries around a refusal instead (SANDBOX-12). Here each directory that
/// is on disk and lies between a write row and a refusal beneath it, the row's own directory
/// included, is refused removal, which is also what renaming it away is. The row's own directory
/// is included because a rename into another write row, the temporary directory for one, is
/// allowed. The refused paths are those of a read and of a write, each written where it stands
/// and where its links lead, and the rows are the ones the profile grants. A directory that is
/// not on disk has nothing to rename away, but it can be renamed into place: a tree built
/// elsewhere in the row and moved to the missing name leads to the refusal. The topmost missing
/// name between the row and the refusal is therefore refused creation, which covers a directory,
/// a link or a rename made there. A row with no refusal beneath it gets no rule, and a refusal
/// outside every write row needs none. A file made or removed beside the refusal, or beside the
/// missing name, is not refused.
fn refused_path_ancestor_rules(policy: &SandboxPolicy) -> Vec<Hold> {
    let rows: Vec<PathBuf> = policy
        .writable
        .iter()
        .filter(|row| !policy.unwritable.contains(&row.path))
        .map(|row| row.path.clone())
        .collect();
    let rows = with_their_resolved_spelling(&rows);
    let mut refused = with_their_resolved_spelling(&policy.unreadable);
    refused.extend(with_their_resolved_spelling(&policy.unwritable));
    let mut above: std::collections::BTreeSet<PathBuf> = std::collections::BTreeSet::new();
    let mut absent: std::collections::BTreeSet<PathBuf> = std::collections::BTreeSet::new();
    for path in &refused {
        for row in rows
            .iter()
            .filter(|row| path.starts_with(row) && *row != path)
        {
            let mut missing: Option<&Path> = None;
            for ancestor in path.ancestors().skip(1) {
                if ancestor.as_os_str().is_empty() || ancestor == Path::new("/") {
                    break;
                }
                if !ancestor.starts_with(row) {
                    break;
                }
                if std::fs::symlink_metadata(ancestor).is_ok() {
                    above.insert(ancestor.to_path_buf());
                } else if ancestor != row {
                    missing = Some(ancestor);
                }
                if ancestor == row {
                    break;
                }
            }
            if let Some(missing) = missing {
                absent.insert(missing.to_path_buf());
            }
        }
    }
    let mut out: Vec<Hold> = above
        .iter()
        .map(|path| refuse_literal(Write::Unlink, path))
        .collect();
    out.extend(
        absent
            .iter()
            .map(|path| refuse_literal(Write::Create, path)),
    );
    out
}

/// Where `path` leads: its longest prefix that is on disk with every link followed, then the rest
/// as written.
fn landed(path: &Path) -> PathBuf {
    let mut rest: Vec<&std::ffi::OsStr> = Vec::new();
    let mut head = path;
    loop {
        if let Ok(real) = head.canonicalize() {
            return rest
                .iter()
                .rev()
                .fold(real, |landed, part| landed.join(part));
        }
        match (head.file_name(), head.parent()) {
            (Some(name), Some(parent)) => {
                rest.push(name);
                head = parent;
            }
            _ => return path.to_path_buf(),
        }
    }
}

/// The refusals of [`PROTECTED_DIRECTORIES`] and [`PROTECTED_FILES`] a policy that writes carries.
///
/// A name other than `.git` is refused at any path, and a row that is itself inside such a
/// directory, such as a server's home under `~/.bravebot`, is granted again with the names
/// beneath it refused again. The `.git` refusal comes last so that no row re-grants it. One
/// pattern for every row would be a profile the kernel refuses to compile once a policy has a few
/// hundred rows, which is why only the rows that need it carry their own.
fn protected_name_rules(policy: &SandboxPolicy) -> Vec<Hold> {
    let mut out = vec![hold(
        Action::Deny,
        Write::Any,
        Target::Regex(format!("/({})(/|$)", other_names_pattern())),
    )];
    let rows: Vec<PathBuf> = policy.writable.iter().map(|row| row.path.clone()).collect();
    let mut seen: Vec<PathBuf> = Vec::new();
    let refused = with_their_resolved_spelling(&policy.unwritable);
    for row in with_their_resolved_spelling(&rows) {
        // A row at a refused path is withdrawn and not lifted, and a refusal beneath a row wins
        // over the grant, so both are said again after it.
        if !seen.contains(&row) && is_inside_a_protected_name(&row) && !refused.contains(&row) {
            let granted = Target::Subpath(row.to_string_lossy().into_owned());
            out.push(hold(Action::Allow, Write::Any, granted));
            out.push(protected_names_write(&row));
            for path in refused.iter().filter(|path| path.starts_with(&row)) {
                out.push(refuse_subpath(Write::Any, path));
            }
            seen.push(row);
        }
    }
    out.push(hold(
        Action::Deny,
        Write::Any,
        Target::RawRegex(GIT_DIRECTORY),
    ));
    out
}

/// The names other than `.git` as one alternation.
fn other_names_pattern() -> String {
    PROTECTED_DIRECTORIES
        .iter()
        .chain(PROTECTED_FILES.iter())
        .filter(|name| **name != ".git")
        .map(|name| name_pattern(name))
        .collect::<Vec<_>>()
        .join("|")
}

/// Whether a component of `row` is one of the names other than `.git`, under the same folding
/// [`name_pattern`] matches.
fn is_inside_a_protected_name(row: &Path) -> bool {
    row.components().any(|part| {
        let part = part
            .as_os_str()
            .to_string_lossy()
            .to_lowercase()
            .replace(['\u{17f}'], "s")
            .replace(['\u{131}'], "i");
        PROTECTED_DIRECTORIES
            .iter()
            .chain(PROTECTED_FILES.iter())
            .any(|name| *name != ".git" && *name == part)
    })
}

/// Refuses a write to a path beneath `row` with a component in [`PROTECTED_DIRECTORIES`] or
/// [`PROTECTED_FILES`] (SANDBOX-14).
///
/// Only the part of the path beneath the row is read, so a row that is itself inside such a
/// directory, such as a server's home under `~/.bravebot`, is writable under itself.
fn protected_names_write(row: &Path) -> Hold {
    let row = row.to_string_lossy();
    let pattern = format!(
        "^{}/(.*/)?({})(/|$)",
        regex_literal(row.trim_end_matches('/')),
        other_names_pattern()
    );
    hold(Action::Deny, Write::Any, Target::Regex(pattern))
}

/// The program a confined process is reached through where the environment would not
/// survive the journey otherwise.
///
/// `sandbox-exec` is protected by System Integrity Protection, and dyld empties the loader
/// variables out of a protected process before its first instruction: what it removes is
/// gone from the environ handed on to whatever that process execs, so it never reaches the
/// program being confined. Which variables a program is trusted with is the caller's
/// decision and not a platform's, so a variable lost between the two execs is that
/// decision taken away with nothing saying so.
///
/// An argument vector is not an environment and nothing prunes one, so what would be lost
/// travels to the far side of `sandbox-exec` as arguments and `env` assigns it back there.
///
/// **Known cost.** An argument vector is readable by any local user through `ps`, and the
/// environment of another user's process is not, so a variable carried this way is
/// disclosed more widely than one that is inherited. Only the variables named by
/// [`stripped_from_a_protected_process`] are carried, which are loader search paths rather
/// than anything a program authenticates with. Carrying the whole environment would put
/// every credential in it on a command line every user of the machine can read.
const ENV: &str = "/usr/bin/env";

/// The variables dyld empties out of a process protected by System Integrity Protection:
/// every `DYLD_` variable, and `LD_LIBRARY_PATH`.
///
/// Over-approximating is free and under-approximating is the bug: a variable named here
/// that the platform would have passed on is assigned the value it already had, and one
/// left out that the platform removes is gone.
fn stripped_from_a_protected_process(name: &OsStr) -> bool {
    let name = name.as_bytes();
    name.starts_with(b"DYLD_") || name == b"LD_LIBRARY_PATH"
}

/// Seatbelt-based confinement.
#[derive(Debug, Default)]
pub struct SeatbeltSandbox;

impl SeatbeltSandbox {
    /// Fails if `sandbox-exec` is missing rather than degrading to no confinement.
    pub fn new() -> Result<Self, SandboxError> {
        if !Path::new(SANDBOX_EXEC).exists() {
            return Err(SandboxError::Unavailable {
                platform: "macos",
                detail: format!("{SANDBOX_EXEC} is not present"),
            });
        }
        Ok(Self)
    }

    /// Build the Seatbelt profile for a policy.
    ///
    /// Starts from `(deny default)` and adds only what the policy grants. Paths are
    /// written as subpath rules so a granted directory covers its contents.
    pub fn profile(policy: &SandboxPolicy) -> String {
        write(&Self::rules(policy))
    }

    /// The rules of the profile for a policy, in the order the profile holds them.
    ///
    /// This works out which paths the policy grants and refuses, in the order the profile holds
    /// them, and `bravebot_sandbox_rules::seatbelt::rules` puts them in a profile with the rules
    /// every profile holds. What Verus proves of that profile is in that crate.
    pub fn rules(policy: &SandboxPolicy) -> Vec<Rule> {
        seatbelt::rules(&Self::parts(policy))
    }

    /// What the profile for a policy is built from.
    fn parts(policy: &SandboxPolicy) -> Parts {
        Self::parts_within(policy, WRITE_PATH_BUDGET)
    }

    /// [`SeatbeltSandbox::parts`] with the number of bytes of write-row paths above which listed
    /// rows are merged given, so a test can reach the merged form with a few rows.
    fn parts_within(policy: &SandboxPolicy, budget: usize) -> Parts {
        // `ENV` is exec'd under `process-exec` and is not opened for reading, so no read row names
        // it: its contents are readable only where a policy grants /usr/bin.
        //
        // The last matching rule wins, so the rows are written from the widest path to the
        // narrowest: a refusal follows the grants it narrows, a row beneath a refusal lifts it, and
        // a refusal beneath that row holds again. At one path a read row follows the refusal, which
        // is how a credential scope lifts a location the base refuses.
        //
        // Seatbelt matches the path a process ends up opening, so a refusal written as a link
        // matches nothing. Each refusal is therefore written where it stands and where it leads
        // (SANDBOX-12), the way the Linux backend holds one.
        let refused_reads = with_their_resolved_spelling(&policy.unreadable);
        let mut reads: Vec<(&Path, bool)> = policy
            .readable
            .iter()
            .map(|path| (path.as_path(), true))
            .chain(refused_reads.iter().map(|path| (path.as_path(), false)))
            .collect();
        reads.sort_by_key(|(path, allows)| (depth(path), *allows));

        // Written the same way, except that a row at a refused path is withdrawn and not lifted:
        // the refusal of a write is a person's, and it wins at the path it names.
        let refused_writes = with_their_resolved_spelling(&policy.unwritable);
        // A policy with more write rows than the compiler takes (SANDBOX-36) has the rows listed
        // for a directory written as one grant of the directory.
        let merged = merge_listed_writes(policy, budget);
        let folded: std::collections::HashSet<&Path> =
            merged.folded.iter().map(|path| path.as_path()).collect();
        let mut writes: Vec<(&Path, bool)> = policy
            .writable
            .iter()
            .filter(|row| !policy.unwritable.contains(&row.path))
            .filter(|row| !folded.contains(row.path.as_path()))
            .map(|row| (row.path.as_path(), true))
            .chain(merged.allowed.iter().map(|path| (path.as_path(), true)))
            .chain(merged.refused.iter().map(|path| (path.as_path(), false)))
            .chain(refused_writes.iter().map(|path| (path.as_path(), false)))
            .collect();
        writes.sort_by_key(|(path, allows)| (depth(path), *allows));

        // A repository's configuration and hooks are commands git runs, unconfined, the next time
        // anybody runs git there, and so are a `.husky` script, a `.pre-commit-config.yaml` and
        // the project's own `.bravebot` settings. Seatbelt lets the last matching rule decide, so
        // these follow the rows they narrow. The `.git` refusal holds at any path; the others are
        // read beneath each write row, so a row that is itself inside one of those directories
        // stays writable.
        let mut holds = merged_directory_rules(&merged);
        if !policy.writable.is_empty() && !policy.git_directories_writable {
            holds.extend(protected_name_rules(policy));
        }

        // A refused path is refused at its own path, and renaming a directory above it is a write
        // Seatbelt does not count as one beneath that directory, so each directory between a row
        // and a refusal is refused removal after every row has been written.
        holds.extend(refused_path_ancestor_rules(policy));

        // A file held in place is refused its write above, and a write is also how a directory
        // above it is renamed away or replaced, which Seatbelt does not count as a write beneath
        // that directory. Removing a name is refused at every directory above the file, where it
        // stands and where it leads. These follow the protected-name rules and sit outside the
        // condition above, so a stage that lifts the `.git` hold-back keeps them.
        holds.extend(kept_in_place_rules(policy));

        // Seatbelt counts a connect to a unix socket as network-outbound and no file rule covers
        // it, so an unfiltered rule reaches every socket the account can, a Docker daemon's
        // included. Egress is IP, and a socket is reached where a write row reaches it, as
        // Landlock's ResolveUnix is granted. Linux spreads a write row around every refusal of a
        // read or a write beneath it, so these are the write rows above, with a refusal of a read
        // added as a refusal of the connect.
        let mut sockets: Vec<(&Path, bool)> = writes
            .iter()
            .copied()
            .chain(refused_reads.iter().map(|path| (path.as_path(), false)))
            .collect();
        sockets.sort_by_key(|(path, allows)| (depth(path), *allows));

        Parts {
            reads: rows(reads),
            writes: rows(writes),
            holds,
            sockets: rows(sockets),
            network: policy.allow_network,
            egress_to: policy
                .egress_only_to
                .map(|port| format!("localhost:{port}")),
            loopback: policy.allow_loopback,
            subprocesses: policy.allow_subprocesses,
        }
    }
}

/// The per-user cache directory the platform names for this account, with its links followed,
/// which is how Seatbelt matches it. `None` where the platform does not name one.
// The exemption sits on the function because the function is the syscall.
#[allow(
    unsafe_code,
    reason = "confstr(_CS_DARWIN_USER_CACHE_DIR) writes into a local PATH_MAX buffer, and its length is checked"
)]
#[cfg(target_os = "macos")]
pub fn user_cache_directory() -> Option<std::path::PathBuf> {
    let mut buffer = [0u8; libc::PATH_MAX as usize];
    // SAFETY: `confstr` writes at most `buffer.len()` bytes through the pointer, and `buffer` is a
    // local that outlives the call. A returned length larger than the buffer is rejected below
    // before the buffer is read.
    // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
    let length = unsafe {
        libc::confstr(
            libc::_CS_DARWIN_USER_CACHE_DIR,
            buffer.as_mut_ptr().cast(),
            buffer.len(),
        )
    };
    if length == 0 || length > buffer.len() {
        return None;
    }
    let text = std::ffi::CStr::from_bytes_until_nul(&buffer).ok()?;
    Path::new(OsStr::from_bytes(text.to_bytes()))
        .canonicalize()
        .ok()
}

/// The active developer directory `xcode-select -p` names, with its links followed, which is
/// what [`crate::base::base`] takes as its developer directory. `None` where there is none or the
/// tool does not answer.
///
/// Asked once for the life of the process, as the first session opens. `DEVELOPER_DIR` is removed
/// from the question's environment: `xcode-select` answers with it where it is set, and a value
/// this process holds, or a stage's own assignment, must not decide which directory the base
/// reads.
#[cfg(target_os = "macos")]
pub fn developer_directory() -> Option<std::path::PathBuf> {
    static DIRECTORY: std::sync::OnceLock<Option<std::path::PathBuf>> = std::sync::OnceLock::new();
    DIRECTORY
        .get_or_init(|| {
            let mut command = crate::programs::start(
                &crate::programs::Resolved::written_in_source("/usr/bin/xcode-select"),
                crate::programs::Inherits::All,
                crate::programs::SearchPath::Inherited,
                // `xcode-select -p`: its own variable, `DEVELOPER_DIR`, is removed below, and no
                // other is known to select code (SANDBOX-30, empty-list starts).
                crate::programs::CodeSelectors::Checked(&[]),
            );
            command
                .arg("-p")
                .env_remove("DEVELOPER_DIR")
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::piped())
                .stderr(std::process::Stdio::null());
            let selected = crate::process::starting_a_program(|| command.spawn())
                .ok()?
                .wait_with_output()
                .ok()
                .filter(|output| output.status.success())?;
            let line = selected
                .stdout
                .strip_suffix(b"\n")
                .unwrap_or(&selected.stdout);
            Path::new(OsStr::from_bytes(line)).canonicalize().ok()
        })
        .clone()
}

/// How many names a path has, which is how far down the filesystem it is.
fn depth(path: &Path) -> usize {
    path.components()
        .filter(|part| matches!(part, std::path::Component::Normal(_)))
        .count()
}

/// What `sandbox-exec` is given after the profile: the program to confine, its arguments,
/// and the assignments restoring whatever the caller holds that would not otherwise arrive.
///
/// A caller holding none of those variables reaches its program directly, and so does a
/// caller asking to hand over no environment at all: there is nothing to restore, and an
/// assignment written here would be a variable arriving by a route that emptying the
/// environment does not reach.
///
/// A program whose path holds an `=` is refused where it is passed to `env`, because it
/// would not be run. `env` reads its arguments as assignments up to the first that is not
/// one, so such a path is read as a variable, the program it names is never exec'd, and
/// `env` prints its environment and exits reporting success.
fn confined_argv(
    program: &OsStr,
    args: &[OsString],
    environment: &Environment,
    held: &[(OsString, OsString)],
) -> Result<Vec<OsString>, SandboxError> {
    let mut argv = Vec::new();

    // Matched rather than compared, so a fourth answer added to `Environment` is a compile
    // error here instead of a program handed a variable by an argument that nothing in the
    // new answer knows to withhold.
    let handed: Vec<&(OsString, OsString)> = match environment {
        Environment::Inherited => held.iter().collect(),
        Environment::Empty => Vec::new(),
        Environment::Only(variables) => variables.iter().collect(),
    };
    let restore: Vec<&(OsString, OsString)> = handed
        .into_iter()
        .filter(|(name, _)| stripped_from_a_protected_process(name))
        .collect();

    if !restore.is_empty() {
        if program.as_bytes().contains(&b'=') {
            return Err(SandboxError::SetupFailed {
                mechanism: "seatbelt",
                detail: format!(
                    "the program path {} contains '=', which {ENV} reads as a \
                     variable assignment rather than as the program to run",
                    program.to_string_lossy()
                ),
            });
        }
        argv.push(OsString::from(ENV));
        argv.extend(restore.iter().map(|(name, value)| {
            let mut assignment = name.clone();
            assignment.push("=");
            assignment.push(value);
            assignment
        }));
    }

    argv.push(program.to_os_string());
    argv.extend(args.iter().cloned());
    Ok(argv)
}

impl Sandbox for SeatbeltSandbox {
    fn capabilities(&self) -> Capabilities {
        Capabilities {
            // Seatbelt is enforced by the kernel, though its policy language is
            // coarser than Landlock plus seccomp on Linux.
            level: ConfinementLevel::Kernel,
            mechanisms: vec!["seatbelt"],
            network_denial_enforced: true,
            egress_limited_to_a_port: true,
            // A profile is text the kernel reads as the process starts, so a path that is
            // not there yet is named in one and the file can be created afterwards.
            grants_paths_that_do_not_exist: true,
            subtracts_from_a_grant: true,
            // A connect to a socket is checked against the profile's write rows.
            governs_sockets_with_a_path: true,
        }
    }

    fn spawn(
        &self,
        program: &OsStr,
        args: &[OsString],
        policy: &SandboxPolicy,
        streams: Streams,
        environment: Environment,
    ) -> Result<ConfinedChild, SandboxError> {
        let (mut wrapped, profile) = Self::wrapping(program, args, policy, &environment)?;
        // As the Linux backend does, so that a caller ending the child's process group ends the
        // programs the child started.
        crate::process::leading_a_session(&mut wrapped);
        let started = crate::process::start(wrapped, streams, &environment);
        // Whether or not this succeeded, the attempt has happened, so the file this call wrote
        // is no longer a launch still under way that the sweep must protect beyond the ordinary
        // retention window (SANDBOX-35).
        profile_file::confirm_spawned(&profile);
        let mut child = started?;
        // This call owns the process the profile was written for, so unlike `command()`'s
        // caller, it can say exactly when `sandbox-exec` can no longer need the file: once the
        // `ConfinedChild` reports the process gone (SANDBOX-35).
        child.remove_file_once_the_process_is_gone(profile);
        Ok(child)
    }

    fn command(
        &self,
        program: &OsStr,
        args: &[OsString],
        policy: &SandboxPolicy,
        environment: &Environment,
    ) -> Result<Command, SandboxError> {
        let (mut wrapped, _profile) = Self::wrapping(program, args, policy, environment)?;
        crate::process::apply_environment(&mut wrapped, environment);
        // The same property the Linux backend gives with `setsid` in its pre-exec: `sandbox-exec`
        // and the program it runs are one process, so the session is the program's (RUN-11).
        crate::process::leading_a_session(&mut wrapped);
        // `_profile` is left pending until `crate::process::confined_command_about_to_spawn`
        // confirms it, and swept by a later `write_in` if that never happens (SANDBOX-35): this
        // call's caller spawns `wrapped` at a point this function cannot see
        // (`crates/agent/src/confine.rs::wrap`), so nothing here can say when `sandbox-exec` has
        // read it.
        Ok(wrapped)
    }
}

impl SeatbeltSandbox {
    /// `program` behind `sandbox-exec` with the profile for `policy`, and the path that profile
    /// was written to, or a refusal of the policy.
    fn wrapping(
        program: &OsStr,
        args: &[OsString],
        policy: &SandboxPolicy,
        environment: &Environment,
    ) -> Result<(Command, PathBuf), SandboxError> {
        if !policy.is_meaningful() {
            return Err(SandboxError::PolicyTooPermissive);
        }
        crate::require_absolute_program("seatbelt", program)?;

        if let Some(path) = policy
            .readable
            .iter()
            .chain(&policy.unreadable)
            .chain(policy.writable.iter().map(|row| &row.path))
            .chain(&policy.unwritable)
            .find(|path| path.to_str().is_none())
        {
            return Err(SandboxError::SetupFailed {
                mechanism: "seatbelt",
                detail: format!(
                    "the policy names the path {}, which is not text and cannot be written \
                     into a profile without naming a different file; refusing rather than \
                     granting that one",
                    path.display()
                ),
            });
        }

        // The program is `SANDBOX_EXEC`, an absolute path written here. The program it confines is
        // an argument the caller chose, and runs under the profile.
        let mut wrapped = crate::programs::start(
            &crate::programs::Resolved::written_in_source(SANDBOX_EXEC),
            crate::programs::Inherits::All,
            crate::programs::SearchPath::Inherited,
            // The program it confines runs under the profile, and `sandbox-exec` is the system's.
            crate::programs::CodeSelectors::Kept,
        );
        let directory = profile_file::directory().map_err(|error| SandboxError::SetupFailed {
            mechanism: "seatbelt",
            detail: format!("preparing the profile directory failed: {error}"),
        })?;
        // However broadly `policy` grants write access elsewhere on the machine, such as the
        // near-whole-filesystem grant a bypass `run` stage's `writable_without_a_request` builds
        // (SANDBOX-28), the directory `sandbox-exec` reads this profile from is never among the
        // paths the profile it names grants writing to: a stage that replaced the file here
        // before `sandbox-exec` opened it would run under a profile of its own choosing, in
        // place of this one's, and an owner-only mode is an account boundary, not a boundary
        // between a stage and its same-account parent (SANDBOX-35).
        let protected = policy.clone().deny_write(&directory);
        // `-p <profile>` puts the whole profile on the command line, which macOS counts against
        // `ARG_MAX` (#4025): a policy with enough rows, which `writable_without_a_request`
        // produces one of for every entry of every directory on the way to the home's credential
        // and persistence directories, makes the start fail with `E2BIG` once the profile outgrows
        // what a new process may be given. `-f <path>` reads the same text from a file instead, so
        // the profile's size no longer competes with that limit. Removing it is left to this
        // function's two callers (SANDBOX-35), since only they know whether and when the process
        // it was written for is gone.
        //
        // The compiler has a limit of its own, 65535 bytes for what it compiles of one operation.
        // `parts` keeps a policy under it by merging listed rows, and a profile that is still
        // refused for its size is reported here, with its length and the limit, instead of as a
        // process that does not start (SANDBOX-36).
        let text = Self::profile(&protected);
        let profile = profile_file::write_in(&directory, &text)?;
        if let Some(refusal) = profile_file::refused_for_size(&profile, &text) {
            profile_file::discard(&profile);
            return Err(refusal);
        }
        wrapped.arg("-f").arg(&profile);
        wrapped.args(confined_argv(
            program,
            args,
            environment,
            &std::env::vars_os().collect::<Vec<_>>(),
        )?);
        if let Some(start_in) = &policy.starting_in {
            wrapped.current_dir(start_in);
        }

        Ok((wrapped, profile))
    }
}

/// `command`'s `-f` argument, if it names a path [`profile_file::write_in`] returned and
/// [`profile_file::confirm_spawned`] has not yet been called for, is confirmed: it is no longer
/// a launch still opening a redirection that an age-based sweep must protect beyond the ordinary
/// retention window, but a `Command` about to be spawned like any other (SANDBOX-35).
///
/// Called from [`crate::process::confined_command_about_to_spawn`], which every backend's
/// `Command` passes through on its way to being spawned, including an unconfined step's own
/// plain command (`crates/agent/src/confine.rs::begin`'s `Launch::Command`): a `Command` is only
/// read as naming a profile this module wrote when its program is `sandbox-exec` itself, so a
/// plain command that happens to take its own `-f` (`tail -f`, `make -f`) is never read as one.
/// [`profile_file::names_a_profile`] narrows further, to a path inside the profile directory
/// named with the suffix every profile gets; a `Command` with no `-f` argument, one `sandbox-exec`
/// did not itself receive, or one naming any other path, is read for nothing this looks for and
/// the call does nothing.
pub(crate) fn confirm_spawned_from(command: &Command) {
    if command.get_program() != OsStr::new(SANDBOX_EXEC) {
        return;
    }
    let args: Vec<&OsStr> = command.get_args().collect();
    if let Some(at) = args.iter().position(|arg| *arg == OsStr::new("-f"))
        && let Some(path) = args.get(at + 1)
        && profile_file::names_a_profile(Path::new(path))
    {
        profile_file::confirm_spawned(Path::new(path));
    }
}

/// Where a Seatbelt profile is written so `-f` can read it, and the file it is written as.
///
/// A profile holds nothing secret: it is a list of paths the policy already decided, readable
/// back out of this process by anyone who could read this process's own command line arguments
/// had it stayed on one (`-p`). The directory only has to be a place no confined stage can write,
/// so the profile a stage runs under is not one it chose; it does not have to be a place nothing
/// else can read.
mod profile_file {
    use crate::private::{owner_only_directory, random_name};
    use std::ffi::OsStr;
    use std::io::Write;
    use std::os::unix::ffi::OsStrExt;
    use std::os::unix::fs::OpenOptionsExt;
    use std::path::{Path, PathBuf};
    use std::time::{Duration, SystemTime};

    /// How long a profile is kept once nothing has removed it itself (SANDBOX-35).
    ///
    /// `wrapping`'s caller either spawns the program it confines straight away (`spawn()`'s
    /// `crate::process::start`, in the same call) or hands the `Command` back to be spawned at a
    /// point this crate cannot see (`command()`, read by `crates/agent/src/confine.rs::wrap`, in
    /// turn read by `crates/agent/src/exec.rs`). The latter opens a step's own redirections
    /// before spawning, which is unbounded, so a profile whose [`marker_for`] file still exists
    /// is kept to [`RETAINED_WHILE_PENDING`] instead: both windows are far longer than either
    /// path normally takes, so a profile that has sat here this long was never going to be read,
    /// whether its process never started, this crate was never told it had (an abandoned
    /// `Command`, unconfirmed forever), or [`write_in`]'s own cleanup already removed it first.
    pub(super) const RETAINED: Duration = Duration::from_secs(600);

    /// How long a profile whose marker file still exists is kept, longer than [`RETAINED`] so a
    /// launch still opening a step's redirections is never read as abandoned by that window
    /// alone. Still finite, so a `Command` [`confirm_spawned`] is never called for, because its
    /// step errored before `crates/agent/src/exec.rs` ever reached a spawn, does not sit here for
    /// the life of the account.
    pub(super) const RETAINED_WHILE_PENDING: Duration = Duration::from_secs(3600);

    /// A profile's marker is a second, empty file beside it rather than a process-local record of
    /// which paths are pending (SANDBOX-35): the profile directory is the account's, shared by
    /// every same-user Bravebot process that sweeps it, and a process-local record is invisible
    /// to a sweep a different process runs. A file in the same directory is not: whichever
    /// process's write sweeps next sees the same marker.
    ///
    /// [`MARKER_SUFFIX`] is this with the leading `.`, for [`marker_for`], which builds a name
    /// byte-wise rather than through [`Path::with_extension`] (PATH-003); this bare form is for
    /// [`is_marker`], which reads a name's extension back through [`Path::extension`] (CMP-001)
    /// and so compares against a form with no leading `.` of its own.
    const MARKER_EXTENSION: &str = "pending";

    /// The suffix [`marker_for`] appends, [`MARKER_EXTENSION`] with its leading `.`.
    const MARKER_SUFFIX: &str = ".pending";

    /// `path`'s marker file: present from the moment [`write_in`] creates it until
    /// [`confirm_spawned`] removes it, or until [`sweep`] removes both once `path` itself is
    /// swept. Built byte-wise rather than through [`Path::extension`] or [`Path::with_extension`]
    /// so a `path` that is not UTF-8 is handled the same as one that is (PATH-003): appending a
    /// fixed ASCII suffix to arbitrary bytes never depends on the bytes decoding as text.
    pub(super) fn marker_for(path: &Path) -> PathBuf {
        let mut bytes = path.as_os_str().as_bytes().to_vec();
        bytes.extend_from_slice(MARKER_SUFFIX.as_bytes());
        PathBuf::from(OsStr::from_bytes(&bytes))
    }

    /// Whether `path` is a marker file [`marker_for`] could have built, by its name alone. This
    /// decides whether [`sweep`] applies the ordinary retention window or treats `path` as an
    /// orphan to remove on its own, so it is read with `Path`'s own extension accessor rather
    /// than by comparing the whole path as a string (CMP-001): a profile that merely ends in the
    /// same bytes without a `.` before them is not a marker.
    fn is_marker(path: &Path) -> bool {
        path.extension() == Some(OsStr::new(MARKER_EXTENSION))
    }

    /// The profile path a marker file at `path` was built for, the inverse of [`marker_for`]:
    /// the final extension stripped and rejoined with the same parent, both read through `Path`'s
    /// own accessors (CMP-001) rather than by slicing bytes, so this holds for a `path` that is
    /// not UTF-8 (PATH-003) with no arithmetic on its length to state a contract for.
    fn profile_for_marker(path: &Path) -> PathBuf {
        let stem = path.file_stem().unwrap_or_else(|| OsStr::new(""));
        match path.parent() {
            Some(parent) => parent.join(stem),
            None => PathBuf::from(stem),
        }
    }

    // A test's override of `directory`, set by `testing_in` and read on the same thread alone.
    #[cfg(test)]
    thread_local! {
        static TEST_DIRECTORY: std::cell::RefCell<Option<PathBuf>> = const { std::cell::RefCell::new(None) };
    }

    /// For a test alone, on the thread that calls it: every [`directory`] lookup after this
    /// resolves to `directory` instead of the account's cache, so a test neither depends on
    /// `HOME` naming a writable directory nor sweeps whatever the account has already left in
    /// its real one. Cleared when the returned guard is dropped.
    #[cfg(test)]
    pub(super) fn testing_in(directory: PathBuf) -> impl Drop {
        struct Reset;
        impl Drop for Reset {
            fn drop(&mut self) {
                TEST_DIRECTORY.with(|cell| *cell.borrow_mut() = None);
            }
        }
        TEST_DIRECTORY.with(|cell| *cell.borrow_mut() = Some(directory));
        Reset
    }

    /// The directory every profile is written in: a subdirectory of the per-user cache directory
    /// other than the one [`crate::base::with_security_cache`] grants. The system temporary
    /// directory is not used: every stage may write there, so a stage could replace the file
    /// before `sandbox-exec` opens it and pick its own profile.
    ///
    /// Falls back to a directory under the account's home when the platform names no cache
    /// directory, which [`super::user_cache_directory`] can return `None` for. Both are owner-only
    /// directories this account alone may enter, so neither can be replaced by another account
    /// first, and both are resolved to an absolute path: `HOME` is not guaranteed to be one, and a
    /// relative path here would be opened against the parent's working directory while
    /// `sandbox-exec` opens the `-f` argument against the confined program's own, which
    /// [`SandboxPolicy::starting_in`](crate::policy::SandboxPolicy::starting_in) can set to
    /// something else entirely.
    ///
    /// Refused if the resolved path is not text (PATH-002): `wrapping` writes it into a
    /// `deny_write` row and renders that row into the profile's text, and `-f`'s own argument is
    /// free to carry any byte sequence a `Command` argument can, but the rendered text cannot. A
    /// directory this cannot decode would otherwise be rendered lossily, naming a different path
    /// than the one `-f` points `sandbox-exec` at and than the one this account's cache or home
    /// actually names.
    pub(super) fn directory() -> std::io::Result<PathBuf> {
        let directory = resolve_directory()?;
        if directory.to_str().is_none() {
            return Err(std::io::Error::other(format!(
                "the profile directory {} is not text and cannot be written into a profile's \
                 deny_write row without naming a different directory; refusing rather than \
                 granting a write there",
                directory.display()
            )));
        }
        owner_only_directory(&directory)?;
        Ok(directory)
    }

    /// The path [`directory`] validates and prepares, before either of those.
    fn resolve_directory() -> std::io::Result<PathBuf> {
        #[cfg(test)]
        if let Some(directory) = TEST_DIRECTORY.with(|cell| cell.borrow().clone()) {
            return Ok(directory);
        }
        #[cfg(target_os = "macos")]
        let cache = super::user_cache_directory();
        #[cfg(not(target_os = "macos"))]
        let cache: Option<PathBuf> = None;
        let base = cache
            .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".cache")))
            .ok_or_else(|| {
                std::io::Error::other("neither a cache directory nor a home directory is named")
            })?;
        let base = std::path::absolute(base)?;
        Ok(base.join("bravebot-seatbelt-profiles"))
    }

    /// Every entry of `directory` older than its retention window, removed: [`RETAINED`]
    /// ordinarily, or [`RETAINED_WHILE_PENDING`] for a profile whose [`marker_for`] file still
    /// exists. A marker file is skipped directly: it is removed alongside the profile it was
    /// built for, below, or on its own the moment that profile is no longer there to have one
    /// (an earlier sweep, from this process or another, removed the profile first but was killed
    /// or errored before it reached the marker).
    ///
    /// Read by [`write_in`] so the directory does not hold a profile forever where nothing else
    /// removed it: a profile `command()` handed to a caller this crate loses track of the moment
    /// `wrapping` returns, so this is the only removal a profile that outlives its `ConfinedChild`
    /// (there is none to outlive) ever gets. A directory entry that is not a file, or whose age
    /// cannot be read, is left rather than guessed about. Every error here is swallowed: a sweep
    /// that cannot run must not stop the write it ran ahead of.
    fn sweep(directory: &Path) {
        let Ok(entries) = std::fs::read_dir(directory) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if is_marker(&path) {
                if !profile_for_marker(&path).exists() {
                    std::fs::remove_file(&path).ok();
                }
                continue;
            }
            let Ok(metadata) = entry.metadata() else {
                continue;
            };
            if !metadata.is_file() {
                continue;
            }
            let Ok(modified) = metadata.modified() else {
                continue;
            };
            let Ok(age) = SystemTime::now().duration_since(modified) else {
                continue;
            };
            let limit = if marker_for(&path).exists() {
                RETAINED_WHILE_PENDING
            } else {
                RETAINED
            };
            if age > limit {
                std::fs::remove_file(&path).ok();
                std::fs::remove_file(marker_for(&path)).ok();
            }
        }
    }

    /// `text` in a new file in `directory`, no confined stage may write, named from the
    /// operating system's random source so none can create it first, and marked with
    /// [`marker_for`]'s file until [`confirm_spawned`] is called for the path this returns.
    ///
    /// Swept for files older than their retention window first, so the directory holds at most
    /// what the last window wrote and whatever this call's own caller has not yet removed
    /// (SANDBOX-35). `spawn()` removes the file it gets back from here once the `ConfinedChild`
    /// reports the process gone, which is before this call could ever see it as swept: the
    /// window is minutes and the gap from this returning to that report is not. `command()`,
    /// whose caller spawns the process at a point this crate does not see, leaves the file for a
    /// later call here to sweep instead, protected by its marker file in the meantime.
    ///
    /// Given a test's own scratch directory rather than the account's cache, so a test neither
    /// depends on `HOME` naming a writable one nor sweeps whatever the account has left there.
    pub(super) fn write_in(directory: &Path, text: &str) -> Result<PathBuf, super::SandboxError> {
        (|| -> std::io::Result<PathBuf> {
            sweep(directory);
            let path = directory.join(format!("{}.sb", random_name()?));
            let mut options = std::fs::OpenOptions::new();
            options.write(true).create_new(true).mode(0o600);
            let mut file = options.open(&path)?;
            file.write_all(text.as_bytes())?;
            std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(0o600)
                .open(marker_for(&path))?;
            Ok(path)
        })()
        .map_err(|error| super::SandboxError::SetupFailed {
            mechanism: "seatbelt",
            detail: format!("writing the sandbox's profile failed: {error}"),
        })
    }

    /// Whether `sandbox-exec` refuses the profile written to `path` for its size, as the error
    /// to return in place of starting the process (SANDBOX-36).
    ///
    /// `sandbox-exec` refuses a profile when what it compiles of one operation passes 65535
    /// bytes, prints `data object length N exceeds maximum (65535)` and exits 65. Left to
    /// the real start, that text reaches the planner as the standard error of a command that never
    /// ran. A profile whose text is no longer than the limit compiles to less than that, so only a
    /// longer one is compiled here, by `sandbox-exec` itself on a program that does nothing, and a
    /// text that was accepted is not compiled again. Only that refusal is reported: any other
    /// outcome is left to the real start.
    pub(super) fn refused_for_size(path: &Path, text: &str) -> Option<super::SandboxError> {
        use std::collections::HashSet;
        use std::hash::{DefaultHasher, Hash, Hasher};
        use std::sync::{Mutex, OnceLock};

        static ACCEPTED: OnceLock<Mutex<HashSet<u64>>> = OnceLock::new();

        if text.len() <= super::COMPILED_LIMIT {
            return None;
        }
        let mut hasher = DefaultHasher::new();
        text.hash(&mut hasher);
        let key = hasher.finish();
        let accepted = ACCEPTED.get_or_init(|| Mutex::new(HashSet::new()));
        if accepted.lock().is_ok_and(|seen| seen.contains(&key)) {
            return None;
        }
        let mut compile = crate::programs::start(
            &crate::programs::Resolved::written_in_source(super::SANDBOX_EXEC),
            crate::programs::Inherits::Only(&[]),
            crate::programs::SearchPath::Reduced,
            // `sandbox-exec` is the system's and runs `/usr/bin/true` with no environment, so no
            // variable names code for it to run.
            crate::programs::CodeSelectors::Kept,
        );
        compile
            .arg("-f")
            .arg(path)
            .arg("/usr/bin/true")
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::piped());
        // Started under the gate every start takes, and waited for outside it.
        let Ok(child) = crate::process::starting_a_program(|| compile.spawn()) else {
            return None;
        };
        let Ok(output) = child.wait_with_output() else {
            return None;
        };
        let said = String::from_utf8_lossy(&output.stderr);
        if output.status.code() == Some(65) && said.contains("exceeds maximum") {
            return Some(super::SandboxError::SetupFailed {
                mechanism: "seatbelt",
                detail: format!(
                    "the sandbox profile for this command is too large for sandbox-exec to \
                     compile ({} bytes of text, and what it compiles of one operation may not \
                     pass {} bytes)",
                    text.len(),
                    super::COMPILED_LIMIT,
                ),
            });
        }
        if output.status.success()
            && let Ok(mut seen) = accepted.lock()
        {
            seen.insert(key);
        }
        None
    }

    /// Removes a profile [`write_in`] wrote and the marker beside it, for a profile no process
    /// was started under.
    pub(super) fn discard(path: &Path) {
        std::fs::remove_file(path).ok();
        std::fs::remove_file(marker_for(path)).ok();
    }

    /// `path` is no longer pending: either `spawn()`'s own direct cleanup now governs it, once
    /// its `ConfinedChild` reports the process gone, or `crates/agent/src/exec.rs` is about to
    /// spawn the `Command` it names, so the normal [`RETAINED`] window is as much headroom as it
    /// ever needs again. Removing the marker rather than recording the path in this process alone
    /// makes the transition visible to every same-user process that sweeps the shared profile
    /// directory, not only this one (SANDBOX-35). A path this was never called for, or was
    /// already called for, is a no-op: removing an absent file does nothing.
    pub(super) fn confirm_spawned(path: &Path) {
        std::fs::remove_file(marker_for(path)).ok();
    }

    /// Whether `path` could be one [`write_in`] returned: directly inside the profile directory,
    /// named with the `.sb` suffix every profile gets. [`super::confirm_spawned_from`] checks
    /// this before ever calling [`confirm_spawned`] on a path read from a `Command`'s own
    /// argument, rather than from this crate's own return value, so a plain command whose `-f`
    /// names something else entirely (`tail -f`, `make -f`) is never read as naming a profile
    /// this crate wrote (SANDBOX-35). [`resolve_directory`] creates nothing, so asking this about
    /// an unrelated path never creates the profile directory as a side effect.
    pub(super) fn names_a_profile(path: &Path) -> bool {
        let Ok(directory) = resolve_directory() else {
            return false;
        };
        path.parent() == Some(directory.as_path()) && path.extension() == Some(OsStr::new("sb"))
    }

    /// [`directory`], for a test outside this module that checks what is in it.
    ///
    /// Its only caller is `super::tests` (macOS's own integration tests, gated to that platform
    /// since they spawn a real `sandbox-exec`), so this carries the same gate rather than just
    /// `#[cfg(test)]`: a test build on another unix, where `mod macos` is pulled in to pin the
    /// argument vector cross-platform, has no caller for it and fails on dead code otherwise.
    #[cfg(all(test, target_os = "macos"))]
    pub(super) fn testing_directory() -> std::io::Result<PathBuf> {
        directory()
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        /// `path`'s modification time, moved back by `age`.
        fn age_by(path: &Path, age: Duration) {
            let file = std::fs::OpenOptions::new().write(true).open(path).unwrap();
            file.set_modified(SystemTime::now() - age).unwrap();
        }

        /// SANDBOX-35: a profile older than [`RETAINED`] is removed the next time a profile is
        /// written, and one inside the window is left, so a write bounds the directory's growth
        /// to what the retention window covers without removing a profile a slow caller has not
        /// spawned its process from yet.
        ///
        /// Both fixtures are created, and backdated, before either write that could sweep runs,
        /// and the stale one's presence is checked immediately before the one write this measures:
        /// creating a fresh fixture after backdating the stale one would let that fresh write's own
        /// sweep remove the stale file, so the later write under test would still pass with nothing
        /// left to show which write actually did it.
        ///
        /// The margins either side of `RETAINED` are a minute, not a second, so a slow test
        /// runner cannot cross the boundary between `age_by` setting a file's time and the write
        /// that reads it back.
        ///
        /// A scratch directory of its own, not the account's cache: neither fixture is a real
        /// write `sweep` has ever seen before, so nothing already there decides the result, and
        /// the test needs no writable `HOME`.
        #[test]
        #[expect(clippy::expect_used, reason = "a test fails by panicking")]
        fn a_write_removes_what_is_older_than_the_retention_window_and_keeps_what_is_not() {
            let scratch = crate::testutil::scratch_dir("seatbelt-profile-retention");
            std::fs::remove_dir_all(&scratch).ok();
            std::fs::create_dir_all(&scratch).expect("the scratch directory is creatable");

            // Confirmed right away, as `spawn()` would once its `ConfinedChild` reports the
            // process gone: this test pins the ordinary `RETAINED` window, not the longer one a
            // still-pending profile gets, which has a test of its own below.
            let old = write_in(&scratch, "stale profile").expect("should write");
            confirm_spawned(&old);
            let fresh = write_in(&scratch, "fresh profile").expect("should write");
            confirm_spawned(&fresh);
            age_by(&old, RETAINED + Duration::from_secs(60));
            age_by(&fresh, RETAINED - Duration::from_secs(60));
            assert!(
                old.exists(),
                "the stale fixture should still be there right before the write under test"
            );

            let third = write_in(&scratch, "newest profile").expect("should write");
            confirm_spawned(&third);

            assert!(
                !old.exists(),
                "a profile older than the window should be swept by this write"
            );
            assert!(fresh.exists(), "a profile inside the window should be kept");
            assert!(
                third.exists(),
                "the write that swept should still leave its own file"
            );

            std::fs::remove_dir_all(&scratch).ok();
        }

        /// SANDBOX-35: a profile nothing has confirmed spawned survives past [`RETAINED`], since
        /// `command()`'s caller can still be opening a step's own redirections, an unbounded
        /// wait, when a later write's sweep would otherwise read its age alone as abandonment.
        /// It is not kept forever: past [`RETAINED_WHILE_PENDING`] it is swept all the same, so a
        /// `Command` whose step errored before ever reaching a spawn does not sit here for the
        /// life of the account. Once [`confirm_spawned`] is called for it, the ordinary
        /// [`RETAINED`] window governs it like any other file.
        #[test]
        #[expect(clippy::expect_used, reason = "a test fails by panicking")]
        fn a_pending_profile_outlives_the_ordinary_window_but_not_the_pending_one() {
            let scratch = crate::testutil::scratch_dir("seatbelt-profile-pending-retention");
            std::fs::remove_dir_all(&scratch).ok();
            std::fs::create_dir_all(&scratch).expect("the scratch directory is creatable");

            let pending = write_in(&scratch, "still opening a redirection").expect("should write");
            age_by(&pending, RETAINED + Duration::from_secs(60));
            write_in(&scratch, "a write that sweeps").expect("should write");
            assert!(
                pending.exists(),
                "a pending profile past the ordinary window alone should not be swept"
            );

            age_by(&pending, RETAINED_WHILE_PENDING + Duration::from_secs(60));
            write_in(&scratch, "a write that sweeps again").expect("should write");
            assert!(
                !pending.exists(),
                "a pending profile should still be swept past the longer window"
            );

            let confirmed = write_in(&scratch, "now spawned").expect("should write");
            confirm_spawned(&confirmed);
            age_by(&confirmed, RETAINED + Duration::from_secs(60));
            write_in(&scratch, "a write that sweeps a third time").expect("should write");
            assert!(
                !confirmed.exists(),
                "a confirmed profile should be swept at the ordinary window, not the pending one"
            );

            std::fs::remove_dir_all(&scratch).ok();
        }

        /// SANDBOX-35: what protects a pending profile from the ordinary window is its marker
        /// file, not a record this process alone keeps, so a sweep run by a different same-user
        /// process honours it exactly as the process that wrote it would. A second process is
        /// stood in for by placing a profile and its marker directly, the way `write_in` would
        /// have left them, rather than going through `write_in` itself.
        #[test]
        #[expect(clippy::expect_used, reason = "a test fails by panicking")]
        fn a_marker_left_by_a_different_process_still_protects_its_profile_here() {
            let scratch = crate::testutil::scratch_dir("seatbelt-profile-cross-process-pending");
            std::fs::remove_dir_all(&scratch).ok();
            std::fs::create_dir_all(&scratch).expect("the scratch directory is creatable");

            let pending = scratch.join("from-another-process.sb");
            std::fs::write(&pending, "written by a process this one cannot see")
                .expect("should write the fixture");
            std::fs::write(marker_for(&pending), b"").expect("should write the marker");
            age_by(&pending, RETAINED + Duration::from_secs(60));

            write_in(&scratch, "a write from this process that sweeps").expect("should write");
            assert!(
                pending.exists(),
                "a marker this process never wrote should still read as pending"
            );

            age_by(&pending, RETAINED_WHILE_PENDING + Duration::from_secs(60));
            write_in(&scratch, "a write that sweeps again").expect("should write");
            assert!(
                !pending.exists(),
                "a pending profile should still be swept past the longer window regardless of \
                 which process's marker protected it"
            );

            std::fs::remove_dir_all(&scratch).ok();
        }

        /// PATH-002: a profile directory that is not text is refused before anything is written,
        /// rather than rendered lossily into the `deny_write` row `wrapping` adds for it, and
        /// before the directory is even created: a refused path exists no more afterwards than
        /// before. The lossy lookalike of the same bytes, valid UTF-8 and otherwise identical, is
        /// passed through the same validation and accepted, so this pins the validator reading
        /// the bytes for validity rather than rejecting every name this test could build
        /// (PATH-003): one that refused `U+FFFD` itself would fail this too.
        #[test]
        #[expect(clippy::expect_used, reason = "a test fails by panicking")]
        fn a_profile_directory_that_is_not_text_is_refused_before_anything_is_written() {
            let scratch =
                crate::testutil::scratch_dir("seatbelt-profile-directory-text-validation");
            std::fs::remove_dir_all(&scratch).ok();
            std::fs::create_dir_all(&scratch).expect("the scratch directory is creatable");

            let raw_name = OsStr::from_bytes(b"\xffbravebot-seatbelt-profiles");
            let not_text = scratch.join(raw_name);
            let lossy = scratch.join(String::from_utf8_lossy(raw_name.as_bytes()).into_owned());
            assert_ne!(
                not_text, lossy,
                "the fixture and its lossy lookalike should not already name the same path"
            );

            let in_not_text = testing_in(not_text.clone());
            let error = directory().expect_err("a non-UTF-8 directory should be refused");
            assert!(
                error.to_string().contains("not text"),
                "the refusal should name why it refused: {error}"
            );
            assert!(
                !not_text.exists(),
                "a refused directory should never be created"
            );
            drop(in_not_text);

            let in_lossy = testing_in(lossy.clone());
            let resolved =
                directory().expect("the lossy lookalike is valid UTF-8 and should be accepted");
            assert_eq!(
                resolved, lossy,
                "directory() should hand back the path it was given"
            );
            assert!(lossy.exists(), "the accepted directory should be created");
            drop(in_lossy);

            std::fs::remove_dir_all(&scratch).ok();
        }

        /// SANDBOX-35: sweeping a profile removes its marker with it, so an abandoned launch
        /// does not leave a marker behind once the profile it was for is gone; and a marker whose
        /// profile is already gone by some other means is swept on its own. Neither ever
        /// accumulates: there is no record of either beyond the directory's own entries, so a
        /// launch abandoned before a spawn costs this directory nothing once a later sweep runs.
        #[test]
        #[expect(clippy::expect_used, reason = "a test fails by panicking")]
        fn sweeping_a_profile_takes_its_marker_with_it_and_an_orphaned_marker_alone() {
            let scratch = crate::testutil::scratch_dir("seatbelt-profile-marker-cleanup");
            std::fs::remove_dir_all(&scratch).ok();
            std::fs::create_dir_all(&scratch).expect("the scratch directory is creatable");

            let abandoned = write_in(&scratch, "never confirmed spawned").expect("should write");
            age_by(&abandoned, RETAINED_WHILE_PENDING + Duration::from_secs(60));

            let orphan_marker = marker_for(&scratch.join("profile-removed-some-other-way.sb"));
            std::fs::write(&orphan_marker, b"").expect("should write the orphan marker");

            write_in(&scratch, "a write that sweeps").expect("should write");

            assert!(
                !marker_for(&abandoned).exists(),
                "a swept profile's marker should not outlive the profile it was for"
            );
            assert!(
                !orphan_marker.exists(),
                "a marker whose profile is already gone should be swept on its own"
            );

            std::fs::remove_dir_all(&scratch).ok();
        }
    }
}

/// What this backend decides before any process starts, checked wherever the suite runs.
///
/// Seatbelt is compiled on macOS alone, so everything below the next module is checked by
/// one CI job on one platform. What reaches the program, and what is put on a command line
/// to get it there, is worth pinning on every job that runs, which is why this module has
/// no platform of its own (see the declaration of `macos` in `lib.rs`).
#[cfg(test)]
mod argument_tests {
    use super::*;
    use crate::policy::SandboxPolicy;

    fn held(pairs: &[(&str, &str)]) -> Vec<(OsString, OsString)> {
        pairs
            .iter()
            .map(|(name, value)| (OsString::from(name), OsString::from(value)))
            .collect()
    }

    /// A variable the platform empties out of the wrapper reaches the program anyway, so
    /// the environment a confined process receives is the caller's whole environment and
    /// not the part of it that survives a program the backend introduced. A variable holds
    /// what no grant over paths withholds or hands over, so one the caller holds and the
    /// program does not is the caller's decision made by the platform instead.
    ///
    /// Both loader variables are in the fixture because an implementation restoring the
    /// `DYLD_` prefix alone passes on one of them and loses the other.
    ///
    /// The variables that are *not* restored matter as much: an argument vector is
    /// readable by every user of the machine and another user's environment is not, so a
    /// credential inherited in the ordinary way must not be written onto this command
    /// line to reach a program that would have received it regardless.
    #[test]
    fn a_variable_the_platform_strips_from_the_wrapper_is_carried_to_the_program_as_an_argument() {
        let argv = confined_argv(
            OsStr::new("/opt/tool/server"),
            &["--stdio".into()],
            &Environment::Inherited,
            &held(&[
                ("DYLD_LIBRARY_PATH", "/tmp/lib"),
                ("AWS_SECRET_ACCESS_KEY", "a credential"),
                ("LD_LIBRARY_PATH", "/tmp/other"),
            ]),
        )
        .expect("a program path `env` can name");

        assert_eq!(
            argv,
            vec![
                OsString::from(ENV),
                OsString::from("DYLD_LIBRARY_PATH=/tmp/lib"),
                OsString::from("LD_LIBRARY_PATH=/tmp/other"),
                OsString::from("/opt/tool/server"),
                OsString::from("--stdio"),
            ]
        );
    }

    /// RUN-8: a program or argument that is not text is handed to `sandbox-exec` as the bytes it
    /// holds, with and without the assignments restoring the loader variables. The regression it
    /// rejects is a conversion to text on the way, which hands over the file whose name spells the
    /// replacement of the bytes.
    #[cfg(unix)]
    #[test]
    fn a_program_and_an_argument_that_are_not_text_reach_the_program_as_their_bytes() {
        let program = OsStr::from_bytes(b"/opt/dir-\xff/server");
        let argument = OsString::from(OsStr::from_bytes(b"dir-\xff"));

        for (environment, held_variables) in [
            (Environment::Inherited, held(&[("PATH", "/usr/bin")])),
            (
                Environment::Inherited,
                held(&[("DYLD_LIBRARY_PATH", "/tmp/lib")]),
            ),
        ] {
            let argv = confined_argv(
                program,
                std::slice::from_ref(&argument),
                &environment,
                &held_variables,
            )
            .expect("a program path `env` can name");

            assert_eq!(&argv[argv.len() - 2..], [program, argument.as_os_str()]);
        }
    }

    /// RUN-8: a profile is text, so a path in the policy that is not text cannot be written into
    /// one without naming the file whose name spells the replacement. It is refused instead of
    /// granted: the regression it rejects is the lossy rendering written as the rule.
    #[cfg(unix)]
    #[test]
    fn a_policy_path_that_is_not_text_is_refused_rather_than_granted_as_another() {
        let not_text = std::path::PathBuf::from(OsStr::from_bytes(b"/usr/dir-\xff"));
        let granted_to: [fn(SandboxPolicy, &Path) -> SandboxPolicy; 4] = [
            |policy, path| policy.allow_read(path),
            |policy, path| policy.deny_read(path),
            |policy, path| policy.allow_write(path),
            |policy, path| policy.deny_write(path),
        ];

        for grant in granted_to {
            let policy = grant(
                SandboxPolicy::strict()
                    .allow_read("/usr")
                    .allow_write("/usr"),
                &not_text,
            );

            let refused = SeatbeltSandbox::wrapping(
                OsStr::new("/usr/bin/true"),
                &[],
                &policy,
                &Environment::Inherited,
            );

            assert!(
                matches!(refused, Err(SandboxError::SetupFailed { .. })),
                "{refused:?}"
            );
        }
    }

    /// A program that is not an absolute path is refused before a command exists: `sandbox-exec`
    /// resolves a name by the caller's `PATH` and working directory once the profile is installed,
    /// so the file that runs is one nobody named.
    ///
    /// The regression it rejects is a backend that wraps a bare or relative program, which starts
    /// whichever file the search finds. The absolute path is held to also wrap, so a refusal of
    /// every program is not mistaken for the check.
    #[test]
    fn a_program_that_is_not_an_absolute_path_is_refused_before_a_command_exists() {
        let policy = SandboxPolicy::strict().allow_read("/usr");
        for program in ["cat", "./cat", "bin/cat", "../bin/cat", ""] {
            let refused = SeatbeltSandbox::wrapping(
                OsStr::new(program),
                &[],
                &policy,
                &Environment::Inherited,
            );

            assert!(
                matches!(
                    refused,
                    Err(SandboxError::SetupFailed {
                        mechanism: "seatbelt",
                        ..
                    })
                ),
                "{program:?}: {refused:?}"
            );
        }
        assert!(
            SeatbeltSandbox::wrapping(
                OsStr::new("/usr/bin/cat"),
                &[],
                &policy,
                &Environment::Inherited
            )
            .is_ok()
        );
    }

    /// A caller holding nothing the platform would strip reaches its program the way it
    /// did before there was anything to restore: the program `sandbox-exec` execs is the
    /// caller's own. Everything the confined process receives arrives by inheritance, so
    /// a second program in the chain would buy nothing and cost a dependency on that
    /// program being readable under the policy.
    #[test]
    fn a_caller_holding_nothing_the_platform_strips_reaches_its_program_directly() {
        let argv = confined_argv(
            OsStr::new("/opt/tool/server"),
            &["--stdio".into()],
            &Environment::Inherited,
            &held(&[("PATH", "/usr/bin"), ("HOME", "/Users/someone")]),
        )
        .expect("nothing is carried, so there is nothing to refuse over");

        assert_eq!(
            argv,
            vec![
                OsString::from("/opt/tool/server"),
                OsString::from("--stdio"),
            ]
        );
    }

    /// The other half of the caller's decision, and the one a caller launching third-party
    /// code makes. Emptying the environment of the process the backend starts reaches no
    /// assignment written on its command line, so a caller asking to hand over nothing
    /// hands over nothing only while the argument vector carries no assignment at all.
    #[test]
    fn a_confined_process_asked_to_receive_no_variables_is_handed_none_as_an_argument() {
        let argv = confined_argv(
            OsStr::new("/opt/tool/server"),
            &["--stdio".into()],
            &Environment::Empty,
            &held(&[
                ("DYLD_LIBRARY_PATH", "/tmp/lib"),
                ("DYLD_INSERT_LIBRARIES", "/tmp/hook.dylib"),
            ]),
        )
        .expect("nothing is carried, so there is nothing to refuse over");

        assert_eq!(
            argv,
            vec![
                OsString::from("/opt/tool/server"),
                OsString::from("--stdio"),
            ]
        );
    }

    /// A caller naming the variables a program receives names the whole of it, so a loader
    /// variable the platform strips is carried where the caller named it and nowhere else:
    /// one this process holds and the caller did not name stays here, and a named value
    /// that is not a loader variable arrives by the emptied environment rather than on a
    /// command line every user of the machine can read.
    #[test]
    fn a_caller_naming_its_variables_has_only_the_named_loader_variables_carried_as_arguments() {
        let argv = confined_argv(
            OsStr::new("/opt/tool/server"),
            &[],
            &Environment::Only(
                crate::process::Variables::new()
                    .with("DYLD_LIBRARY_PATH", "/opt/tool/lib")
                    .with("WEATHER_TOKEN", "a credential"),
            ),
            &held(&[("DYLD_INSERT_LIBRARIES", "/tmp/hook.dylib")]),
        )
        .expect("a program path `env` can name");

        assert_eq!(
            argv,
            vec![
                OsString::from(ENV),
                OsString::from("DYLD_LIBRARY_PATH=/opt/tool/lib"),
                OsString::from("/opt/tool/server"),
            ]
        );
    }

    /// A program `env` would read as a variable assignment is refused rather than started,
    /// because it would not be started: `env` would set a variable named after part of the
    /// path, find no program to run, print its environment and exit reporting success, and
    /// a caller that believes it launched a server would be reading that.
    ///
    /// The refusal belongs to the wrapper rather than to the path, so the same program
    /// with nothing to restore is exec'd directly and runs.
    #[test]
    fn a_program_path_the_wrapper_would_read_as_a_variable_is_refused() {
        let path = "/opt/name=value/server";

        let refused = confined_argv(
            OsStr::new(path),
            &[],
            &Environment::Inherited,
            &held(&[("DYLD_LIBRARY_PATH", "/tmp/lib")]),
        )
        .expect_err("a path `env` cannot name is not a process to start");
        assert!(
            matches!(
                refused,
                SandboxError::SetupFailed {
                    mechanism: "seatbelt",
                    ..
                }
            ),
            "the refusal does not say confinement could not be applied: {refused}"
        );

        assert_eq!(
            confined_argv(
                OsStr::new(path),
                &[],
                &Environment::Inherited,
                &held(&[("PATH", "/usr/bin")])
            )
            .expect("no wrapper reads this path, so nothing misreads it"),
            vec![OsString::from(path)]
        );
    }

    /// Neither a broad sysctl grant nor default process-info access may expose a parent's
    /// exec-time environment. The only process-info exception names the caller itself.
    #[test]
    fn process_inspection_is_refused_and_sysctls_are_named_machine_queries() {
        let policy = SandboxPolicy::strict()
            .allow_read("/")
            .allow_write("/tmp")
            .allow_network_egress()
            .allow_subprocesses();
        let profile = SeatbeltSandbox::profile(&policy);
        let inspection: Vec<_> = profile
            .lines()
            .filter(|line| line.contains("process-info") || line.contains("sysctl"))
            .collect();
        assert_eq!(
            inspection,
            [
                "(deny process-info*)",
                "(allow process-info-pidinfo (target self))",
                concat!(
                    "(allow sysctl-read",
                    " (sysctl-name \"hw.machine\")",
                    " (sysctl-name \"hw.memsize\")",
                    " (sysctl-name \"hw.ncpu\")",
                    " (sysctl-name \"hw.pagesize\")",
                    " (sysctl-name \"hw.pagesize_compat\")",
                    " (sysctl-name \"kern.argmax\")",
                    " (sysctl-name \"kern.hostname\")",
                    " (sysctl-name \"kern.osrelease\")",
                    " (sysctl-name \"kern.ostype\")",
                    " (sysctl-name \"kern.version\"))",
                ),
            ]
        );
    }

    /// A backslash in a path is escaped as well as a quote. Left alone, the backslash would
    /// combine with the escape written for a quote after it, the pair would read as an escaped
    /// backslash, and the quote would end the literal and let the rest of the path be read as
    /// profile directives.
    #[test]
    fn a_backslash_in_a_path_cannot_cancel_the_escape_of_the_quote_after_it() {
        assert_eq!(quote(r#"/tmp/x\"#), r#""/tmp/x\\""#);
        assert_eq!(
            quote(r#"/tmp/x\") (allow network-outbound) (""#),
            r#""/tmp/x\\\") (allow network-outbound) (\"""#
        );

        let policy = SandboxPolicy::strict().allow_read(r#"/tmp/x\") (allow network-outbound) ("#);
        let profile = SeatbeltSandbox::profile(&policy);
        assert!(
            profile.contains(r#"(subpath "/tmp/x\\\") (allow network-outbound) (")"#),
            "the path did not stay one literal: {profile}"
        );
    }

    /// A policy whose write rows are the entries of `directory`, listed the way
    /// `writable_without_a_request` lists them, with one entry left without a row.
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn listing(directory: &Path, names: usize, left_out: &str) -> SandboxPolicy {
        let mut policy = SandboxPolicy::strict().allow_read("/usr");
        for number in 0..names {
            policy = policy.allow_write_listed(directory.join(format!("entry{number}")));
        }
        std::fs::write(directory.join(left_out), "kept out").expect("creatable");
        policy.deny_write(directory.join("refused"))
    }

    /// SANDBOX-36: the rows listed for a directory become one grant of it when the paths of the
    /// write rows pass the budget, with the entries that had no row refused again beneath it, and
    /// the directory and the making of a name in it refused. The regressions it rejects: leaving
    /// every listed row in the profile, which `sandbox-exec` refuses to compile once the rows of
    /// one operation pass 65535 bytes (so the process never starts), and granting the directory
    /// without refusing its holes, which makes the link or refused entry writable.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn listed_rows_over_the_budget_become_one_grant_with_the_unlisted_entries_refused() {
        let scratch = crate::testutil::scratch_dir("seatbelt-merge-listed");
        std::fs::remove_dir_all(&scratch).ok();
        std::fs::create_dir_all(&scratch).expect("the scratch directory is creatable");
        let policy = listing(&scratch, 40, "link");

        let kept = SeatbeltSandbox::rules(&policy);
        let kept_text = write(&kept);
        assert!(
            kept_text.contains(&format!("(subpath \"{}/entry7\")", scratch.display())),
            "a policy under the budget lost its rows: {kept_text}"
        );

        let merged = write(&seatbelt::rules(&SeatbeltSandbox::parts_within(
            &policy, 100,
        )));
        let own = scratch.display().to_string();
        assert!(
            merged.contains(&format!("(allow file-write* (subpath \"{own}\"))")),
            "the directory is not granted whole: {merged}"
        );
        assert!(
            !merged.contains(&format!("{own}/entry7")),
            "a listed row is still written beside the grant: {merged}"
        );
        assert!(
            merged.contains(&format!("(deny file-write* (subpath \"{own}/link\"))")),
            "the entry that had no row is not refused again: {merged}"
        );
        assert!(
            merged.contains(&format!("(deny file-write* (literal \"{own}\"))")),
            "the directory is not refused as a path: {merged}"
        );
        assert!(
            merged.contains("(deny file-write-create (regex \"^"),
            "the making of a name in the directory is not refused: {merged}"
        );

        std::fs::remove_dir_all(&scratch).ok();
    }

    /// A row the caller named is the person's own grant, so it is kept as the row it is: a grant
    /// of its directory with refusals beneath it would widen the grant or refuse a name the caller
    /// meant. The budget here is one the 40 rows exceed, so the merge is consulted.
    ///
    /// The regression it rejects: merging rows the caller named, which are not listed ones.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn rows_the_caller_named_are_never_merged_into_a_grant_of_their_directory() {
        let scratch = crate::testutil::scratch_dir("seatbelt-merge-named");
        std::fs::remove_dir_all(&scratch).ok();
        std::fs::create_dir_all(&scratch).expect("the scratch directory is creatable");
        let mut policy = SandboxPolicy::strict().allow_read("/usr");
        for number in 0..40 {
            let entry = scratch.join(format!("entry{number}"));
            // On disk, so that a missing path is not what keeps the directory as rows.
            std::fs::write(&entry, b"").expect("the entry is creatable");
            policy = policy.allow_write(entry);
        }
        let text = write(&seatbelt::rules(&SeatbeltSandbox::parts_within(
            &policy, 100,
        )));
        let own = scratch.display().to_string();
        assert!(
            !text.contains(&format!("(allow file-write* (subpath \"{own}\"))")),
            "rows the caller named were granted as their directory: {text}"
        );
        assert!(text.contains(&format!("{own}/entry7")));
        std::fs::remove_dir_all(&scratch).ok();
    }

    /// The regression it rejects: the refusal under the directory missing from the profile, or
    /// written before the grant, where a later grant of the directory would cover the refused path.
    /// The refusal comes from `policy.unwritable` and is written after the grant.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_directory_holding_a_refusal_is_granted_with_the_refusal_after_the_grant() {
        let scratch = crate::testutil::scratch_dir("seatbelt-merge-refusal");
        std::fs::remove_dir_all(&scratch).ok();
        std::fs::create_dir_all(scratch.join("refused")).expect("creatable");
        let policy = listing(&scratch, 40, "link");
        let text = write(&seatbelt::rules(&SeatbeltSandbox::parts_within(
            &policy, 100,
        )));
        let own = scratch.display().to_string();
        let grant = text
            .find(&format!("(allow file-write* (subpath \"{own}\"))"))
            .expect("the directory is granted");
        let refusal = text
            .rfind(&format!("(deny file-write* (subpath \"{own}/refused\"))"))
            .expect("the refusal is written");
        assert!(
            refusal > grant,
            "the refusal comes before the grant: {text}"
        );
        std::fs::remove_dir_all(&scratch).ok();
    }

    /// The policy of `count` rows listed for the entries of `directory`, none of them on disk.
    fn rows_listed_for(directory: &Path, count: usize) -> SandboxPolicy {
        let mut policy = SandboxPolicy::strict().allow_read("/usr");
        for number in 0..count {
            policy = policy.allow_write_listed(directory.join(format!("entry{number}")));
        }
        policy
    }

    /// The profile text of `policy` with a budget small enough that any listed rows pass it.
    fn merged_profile(policy: &SandboxPolicy) -> String {
        write(&seatbelt::rules(&SeatbeltSandbox::parts_within(
            policy, 100,
        )))
    }

    /// Whether `text` holds the grant of `directory` as one directory: the directory is refused as
    /// a path, which a directory left as rows is not.
    fn is_granted_whole(text: &str, directory: &Path) -> bool {
        text.contains(&format!(
            "(deny file-write* (literal \"{}\"))",
            directory.display()
        ))
    }

    /// A directory that is made fresh and empty.
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn fresh_directory(name: &str) -> PathBuf {
        let scratch = crate::testutil::scratch_dir(name);
        std::fs::remove_dir_all(&scratch).ok();
        std::fs::create_dir_all(&scratch).expect("the scratch directory is creatable");
        scratch
    }

    /// SANDBOX-36: a directory that is a candidate for a grant of its own but cannot be listed
    /// is left as rows, and the grant of the directory above it refuses it again, as it does any
    /// entry that has no row. The regression it rejects: a candidate that is exempt from its
    /// parent's refusals before it is known to list, so one that fails to list gets no grant and
    /// no refusal and the parent's grant covers it whole, which makes every entry of it without a
    /// row writable.
    ///
    /// The candidate is a file here, with rows listed beneath it as a listing taken before it
    /// was replaced would leave, so it cannot be listed whoever runs the test.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_candidate_directory_that_cannot_be_listed_is_refused_beneath_the_grant_of_its_parent() {
        let scratch = fresh_directory("seatbelt-merge-unlistable-child");
        let own = scratch.display().to_string();
        let child = scratch.join("sub");
        std::fs::write(&child, "a file where a directory was listed").expect("creatable");
        let mut policy = rows_listed_for(&scratch, 20);
        for number in 0..20 {
            policy = policy.allow_write_listed(child.join(format!("under{number}")));
        }

        let text = merged_profile(&policy);
        assert!(
            is_granted_whole(&text, &scratch),
            "the parent is not granted whole: {text}"
        );
        assert!(
            text.contains(&format!("(deny file-write* (subpath \"{own}/sub\"))")),
            "the candidate that cannot be listed is not refused beneath the grant: {text}"
        );
        assert!(
            !is_granted_whole(&text, &child),
            "the candidate that cannot be listed was granted: {text}"
        );
        assert!(
            text.contains(&format!("{own}/sub/under7")),
            "the rows listed beneath the candidate were dropped: {text}"
        );
        std::fs::remove_dir_all(&scratch).ok();
    }

    /// SANDBOX-36: a candidate that lists is exempt from its parent's refusals, since its own
    /// grant and refusals are written. The regression it rejects: dropping that exemption, which
    /// refuses the directory the grant of its own then has to lift again.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_candidate_directory_that_lists_is_granted_and_not_refused_beneath_its_parent() {
        let scratch = fresh_directory("seatbelt-merge-listable-child");
        let own = scratch.display().to_string();
        let child = scratch.join("sub");
        std::fs::create_dir_all(&child).expect("creatable");
        let mut policy = rows_listed_for(&scratch, 20);
        for number in 0..20 {
            policy = policy.allow_write_listed(child.join(format!("under{number}")));
        }

        let text = merged_profile(&policy);
        assert!(is_granted_whole(&text, &scratch), "{text}");
        assert!(is_granted_whole(&text, &child), "{text}");
        assert!(
            !text.contains(&format!("(deny file-write* (subpath \"{own}/sub\"))")),
            "a directory granted whole is also refused as a hole: {text}"
        );
        std::fs::remove_dir_all(&scratch).ok();
    }

    /// PATH-003: a listed directory that holds a name that is not text is left as rows, because a
    /// refusal is written as text and the name would be refused as its lossy lookalike while the
    /// grant of the directory covered the real entry. Both names are built in memory, so the test
    /// runs where the file system cannot hold the first.
    ///
    /// The regression it rejects: skipping or converting the name, which grants the entry the
    /// refusal does not name.
    #[test]
    fn a_listing_with_a_name_that_is_not_text_is_not_used_and_its_lossy_lookalike_is_text() {
        let not_text = PathBuf::from("/d").join(OsStr::from_bytes(b"tool-\xff"));
        let lookalike = PathBuf::from("/d").join("tool-\u{FFFD}");
        let plain = PathBuf::from("/d/plain");

        assert_eq!(
            text_paths([Ok(lookalike.clone())].into_iter()),
            Some(vec![lookalike.clone()])
        );
        assert_eq!(
            text_paths([Ok(plain.clone()), Ok(not_text.clone())].into_iter()),
            None,
            "a name that is not text was listed as one"
        );
        assert_eq!(
            text_paths([Ok(not_text), Ok(lookalike)].into_iter()),
            None,
            "the lookalike made the name that is not text pass"
        );
        assert_eq!(
            text_paths([Ok(plain), Err(std::io::Error::other("unreadable"))].into_iter()),
            None,
            "an entry that failed to read was skipped"
        );
    }

    /// SANDBOX-36 on a file system that holds the name: a directory with `tool-\xff` beside its
    /// lossy lookalike `tool-\u{FFFD}` is left as rows, and the same directory without the first
    /// is merged, so the name is what keeps it as rows. The regression it rejects: the check that
    /// every name is text being dropped from the listing, which merges the directory and refuses
    /// the lookalike where the entry that is granted has another name.
    #[test]
    #[cfg(target_os = "linux")]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_directory_holding_a_name_that_is_not_text_beside_its_lookalike_is_left_as_rows() {
        let scratch = fresh_directory("seatbelt-merge-not-text");
        let own = scratch.display().to_string();
        let policy = rows_listed_for(&scratch, 20);
        let not_text = scratch.join(OsStr::from_bytes(b"tool-\xff"));
        std::fs::write(&not_text, "").expect("a Linux file system holds the name");
        std::fs::write(scratch.join("tool-\u{FFFD}"), "").expect("the lookalike is creatable");

        let text = merged_profile(&policy);
        assert!(
            !is_granted_whole(&text, &scratch),
            "a directory with a name that is not text was merged: {text}"
        );
        assert!(
            text.contains(&format!("{own}/entry7")),
            "the rows were not kept: {text}"
        );

        std::fs::remove_file(&not_text).expect("removable");
        let control = merged_profile(&policy);
        assert!(
            is_granted_whole(&control, &scratch),
            "the directory without that name is not merged: {control}"
        );
        std::fs::remove_dir_all(&scratch).ok();
    }

    /// SANDBOX-36: a directory with fewer than `MERGE_AT_LEAST` listed rows stays as rows, since a
    /// grant of the directory is not smaller than the rows. The regression it rejects: merging at
    /// any count, which grants a directory for one or two rows.
    #[test]
    fn a_directory_with_too_few_listed_rows_stays_as_rows() {
        let scratch = fresh_directory("seatbelt-merge-too-few");
        let own = scratch.display().to_string();

        let few = merged_profile(&rows_listed_for(&scratch, MERGE_AT_LEAST - 1));
        assert!(!is_granted_whole(&few, &scratch), "{few}");
        assert!(few.contains(&format!("{own}/entry7")), "{few}");

        let enough = merged_profile(&rows_listed_for(&scratch, MERGE_AT_LEAST));
        assert!(
            is_granted_whole(&enough, &scratch),
            "the directory is not merged at the count: {enough}"
        );
        std::fs::remove_dir_all(&scratch).ok();
    }

    /// SANDBOX-36: a directory that has a row of its own stays as rows, since the grant of it
    /// would be refused as a path and the row would be lifted by nothing. The regression it
    /// rejects: merging a directory the policy names, which refuses the path the policy grants.
    #[test]
    fn a_directory_that_has_a_row_of_its_own_stays_as_rows() {
        let scratch = fresh_directory("seatbelt-merge-own-row");
        let own = scratch.display().to_string();

        let named = rows_listed_for(&scratch, 20).allow_write_listed(&scratch);
        let text = merged_profile(&named);
        assert!(!is_granted_whole(&text, &scratch), "{text}");
        assert!(text.contains(&format!("{own}/entry7")), "{text}");

        let control = merged_profile(&rows_listed_for(&scratch, 20));
        assert!(
            is_granted_whole(&control, &scratch),
            "the same rows without one for the directory are not merged: {control}"
        );
        std::fs::remove_dir_all(&scratch).ok();
    }

    /// SANDBOX-36: a directory beneath a row the caller named stays as rows. The refusals written
    /// for its holes come after the caller's grant, and a grant of the directory is not what the
    /// caller asked for. The regression it rejects: considering only the rows at the directory
    /// and beneath it, which merges a directory the caller's own row already covers.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_directory_beneath_a_row_the_caller_named_stays_as_rows() {
        let base = fresh_directory("seatbelt-merge-above");
        let scratch = base.join("inner");
        std::fs::create_dir_all(&scratch).expect("creatable");
        let own = scratch.display().to_string();

        let named = rows_listed_for(&scratch, 20).allow_write(&base);
        let text = merged_profile(&named);
        assert!(!is_granted_whole(&text, &scratch), "{text}");
        assert!(text.contains(&format!("{own}/entry7")), "{text}");

        let control = merged_profile(&rows_listed_for(&scratch, 20));
        assert!(
            is_granted_whole(&control, &scratch),
            "the same rows without the caller's row are not merged: {control}"
        );
        std::fs::remove_dir_all(&base).ok();
    }

    /// SANDBOX-36: a directory that has a caller's row for a name that is not there yet stays as
    /// rows, since the refusal of making a name in the directory would refuse the stage the file
    /// the caller named. The regression it rejects: merging it, which the stage learns of when
    /// the file it was told to make is refused.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_directory_beside_a_name_the_caller_gave_that_is_not_there_yet_stays_as_rows() {
        let scratch = fresh_directory("seatbelt-merge-new-entry");
        let own = scratch.display().to_string();

        let named = rows_listed_for(&scratch, 20).allow_write(scratch.join("made-by-the-stage"));
        let text = merged_profile(&named);
        assert!(!is_granted_whole(&text, &scratch), "{text}");
        assert!(text.contains(&format!("{own}/entry7")), "{text}");

        std::fs::write(scratch.join("made-by-the-stage"), "").expect("creatable");
        let present = merged_profile(&named);
        assert!(
            is_granted_whole(&present, &scratch),
            "a name that is there is also kept out of the grant: {present}"
        );
        std::fs::remove_dir_all(&scratch).ok();
    }

    /// SANDBOX-36: a directory at or beneath a path the policy refuses writing stays as rows. The
    /// profile holds the refusal before the grant a merge writes, so the grant would lift it and
    /// the refused path would be writable. The regression it rejects: merging a directory that a
    /// refusal is at or above.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_directory_at_or_beneath_a_refused_path_stays_as_rows() {
        let base = fresh_directory("seatbelt-merge-under-refusal");
        let scratch = base.join("inner");
        std::fs::create_dir_all(&scratch).expect("creatable");
        let own = scratch.display().to_string();

        let control = merged_profile(&rows_listed_for(&scratch, 20));
        assert!(
            is_granted_whole(&control, &scratch),
            "the same rows without a refusal are not merged: {control}"
        );
        for refused in [&scratch, &base] {
            let policy = rows_listed_for(&scratch, 20).deny_write(refused);
            let text = merged_profile(&policy);
            assert!(
                !is_granted_whole(&text, &scratch),
                "a directory at or beneath {} was granted whole: {text}",
                refused.display()
            );
            assert!(
                !text.contains(&format!("(allow file-write* (subpath \"{own}\"))")),
                "the grant of a directory beneath a refusal follows it: {text}"
            );
            assert!(text.contains(&format!("{own}/entry7")), "{text}");
        }
        std::fs::remove_dir_all(&base).ok();
    }

    /// The regression it rejects: the size check reading the text of the profile rather than
    /// asking the compiler. A profile of 190957 bytes compiled in the measurements this limit
    /// rests on, so a check on length alone refuses what runs; here a long profile that compiles
    /// starts, and one the compiler refuses is an error that says so.
    #[test]
    #[cfg(target_os = "macos")]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_profile_the_compiler_refuses_for_its_size_is_an_error_naming_the_limit() {
        let scratch = crate::testutil::scratch_dir("seatbelt-too-large");
        std::fs::remove_dir_all(&scratch).ok();
        std::fs::create_dir_all(&scratch).expect("the scratch directory is creatable");
        let _in_scratch = profile_file::testing_in(scratch.clone());

        let many = |count: usize| {
            let mut policy = SandboxPolicy::strict().allow_read("/usr");
            for number in 0..count {
                policy = policy.allow_write(format!("/private/tmp/bravebot-size-{number}"));
            }
            policy
        };
        // Long text, small compiled object: each path is a long name, so the text passes 65535
        // bytes well before the compiled operation does.
        let accepted = many(1500);
        assert!(SeatbeltSandbox::profile(&accepted).len() > COMPILED_LIMIT);
        let (_command, path) = SeatbeltSandbox::wrapping(
            OsStr::new("/usr/bin/true"),
            &[],
            &accepted,
            &Environment::Inherited,
        )
        .expect("a long profile the compiler takes is wrapped");
        std::fs::remove_file(&path).ok();

        let refused = SeatbeltSandbox::wrapping(
            OsStr::new("/usr/bin/true"),
            &[],
            &many(9000),
            &Environment::Inherited,
        )
        .expect_err("a profile the compiler refuses is not wrapped");
        let said = refused.to_string();
        assert!(
            said.contains("65535") && said.contains("too large") && said.contains("seatbelt"),
            "the error does not name the limit: {said}"
        );
        assert!(
            !scratch.read_dir().expect("readable").any(|entry| entry
                .expect("an entry")
                .path()
                .extension()
                .is_some_and(|extension| extension == "sb")),
            "the refused profile was left in the profile directory"
        );

        std::fs::remove_dir_all(&scratch).ok();
    }

    /// The regression it rejects: refusals written after every grant, which cannot say "the
    /// persons own row beneath this refusal stands, and a refusal beneath that row holds again".
    /// The last matching rule decides, so each row has to come after every wider one.
    #[test]
    fn the_profile_orders_every_row_from_the_widest_path_to_the_narrowest() {
        let policy = SandboxPolicy::strict()
            .allow_read("/")
            .deny_read("/h/p")
            .allow_read("/h/p/public")
            .deny_read("/h/p/public/inner")
            .allow_write("/h")
            .allow_write("/h/p/out")
            .allow_write("/h/gone")
            .deny_write("/h/p")
            .deny_write("/h/gone");
        let profile = SeatbeltSandbox::profile(&policy);
        let at = |rule: &str| {
            profile
                .find(rule)
                .unwrap_or_else(|| panic!("{rule} is not in the profile:\n{profile}"))
        };
        let (grant, refusal, lift, again) = (
            at(r#"(allow file-read* (subpath "/"))"#),
            at(r#"(deny file-read* (subpath "/h/p"))"#),
            at(r#"(allow file-read* (subpath "/h/p/public"))"#),
            at(r#"(deny file-read* (subpath "/h/p/public/inner"))"#),
        );
        assert!(
            grant < refusal && refusal < lift && lift < again,
            "{profile}"
        );
        let (allowed, denied, narrower) = (
            at(r#"(allow file-write* (subpath "/h"))"#),
            at(r#"(deny file-write* (subpath "/h/p"))"#),
            at(r#"(allow file-write* (subpath "/h/p/out"))"#),
        );
        assert!(allowed < denied && denied < narrower, "{profile}");
        assert!(
            !profile.contains(r#"(allow file-write* (subpath "/h/gone"))"#),
            "a write row at a refused path was kept: {profile}"
        );
        assert!(profile.contains(r#"(deny file-write* (subpath "/h/gone"))"#));
    }

    /// Seatbelt matches the path a process ends up opening, so a refusal written as the link a
    /// person spelled holds nothing when the credential directory is a link into a dotfiles
    /// repository. The profile carries each refusal where it stands and where it leads.
    #[test]
    fn a_refusal_of_a_link_is_written_where_the_link_leads_as_well() {
        let home = crate::testutil::scratch_dir("bravebot-sandbox-refused-link-home");
        let _ = std::fs::remove_dir_all(&home);
        let real = home.join("dotfiles/aws");
        std::fs::create_dir_all(&real).unwrap();
        std::os::unix::fs::symlink(&real, home.join(".aws")).unwrap();
        let real = std::fs::canonicalize(&real).unwrap();
        let link = home.join(".aws");

        let policy = SandboxPolicy::strict()
            .allow_read("/")
            .allow_write(&home)
            .deny_read(&link)
            .deny_write(&link);
        let profile = SeatbeltSandbox::profile(&policy);
        for (operation, path) in [
            ("file-read*", &link),
            ("file-read*", &real),
            ("file-write*", &link),
            ("file-write*", &real),
        ] {
            let row = format!(
                "(deny {operation} (subpath {}))",
                quote(&path.to_string_lossy())
            );
            assert!(profile.contains(&row), "{row} is not in:\n{profile}");
        }
    }

    /// #4025: the profile reaches `sandbox-exec` through a file, named with `-f`, and
    /// never as the text of a `-p` argument, so its size does not compete with `ARG_MAX`. The
    /// regression it rejects is the profile back on the command line, where a policy large enough
    /// fails the whole start with `E2BIG` before the confined process is ever reached.
    ///
    /// A scratch directory of its own, named through `profile_file::testing_in` rather than read
    /// from the account's cache (PORT-001): the test needs no writable `HOME` and sweeps nothing
    /// a real write left there.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn the_profile_reaches_sandbox_exec_through_a_file_and_not_as_one_argument() {
        let scratch = crate::testutil::scratch_dir("seatbelt-profile-argv");
        std::fs::remove_dir_all(&scratch).ok();
        std::fs::create_dir_all(&scratch).expect("the scratch directory is creatable");
        let _in_scratch = profile_file::testing_in(scratch.clone());

        let policy = SandboxPolicy::strict().allow_read("/usr");
        let (wrapped, profile_path) = SeatbeltSandbox::wrapping(
            OsStr::new("/usr/bin/true"),
            &[],
            &policy,
            &Environment::Inherited,
        )
        .unwrap();

        let args: Vec<&OsStr> = wrapped.get_args().collect();
        assert!(
            !args.iter().any(|arg| *arg == "-p"),
            "the profile was still passed with -p: {args:?}"
        );
        let at = args.iter().position(|arg| *arg == "-f");
        assert!(at.is_some(), "the profile is not passed with -f: {args:?}");
        let path = args[at.unwrap() + 1];
        assert_eq!(
            path,
            profile_path.as_os_str(),
            "wrapping's own path is not the one -f names"
        );
        let text = std::fs::read_to_string(path).unwrap();
        // `wrapping` protects its own directory with a `deny_write` row no matter what `policy`
        // grants elsewhere (SANDBOX-35), so the written text is the policy's own rendering plus
        // that one row, not the policy's rendering alone.
        let protected = policy.clone().deny_write(&scratch);
        assert_eq!(text, SeatbeltSandbox::profile(&protected));

        std::fs::remove_dir_all(&scratch).ok();
    }

    /// SANDBOX-35: `wrapping` adds its own `deny_write` row for the profile directory after
    /// `policy`'s own rendering, so it is not merely present but wins over a grant that would
    /// otherwise cover the directory. Seatbelt matches the last rule in a profile that applies to
    /// a path, the property `the_profile_orders_every_row_from_the_widest_path_to_the_narrowest`
    /// pins for a policy's own rows; this pins it for the row `wrapping` adds beyond the policy it
    /// was given. The policy here grants write on the scratch directory's parent, the
    /// `writable_without_a_request` case SANDBOX-35 names, which alone would leave the scratch
    /// directory itself writable too.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn wrapping_refuses_its_own_directory_after_a_grant_that_would_otherwise_cover_it() {
        let scratch = crate::testutil::scratch_dir("seatbelt-profile-directory-vs-grant");
        std::fs::remove_dir_all(&scratch).ok();
        std::fs::create_dir_all(&scratch).expect("the scratch directory is creatable");
        let _in_scratch = profile_file::testing_in(scratch.clone());

        let parent = scratch
            .parent()
            .expect("the scratch directory has a parent")
            .to_path_buf();
        let policy = SandboxPolicy::strict()
            .allow_read("/usr")
            .allow_write(&parent);
        let (_wrapped, profile_path) = SeatbeltSandbox::wrapping(
            OsStr::new("/usr/bin/true"),
            &[],
            &policy,
            &Environment::Inherited,
        )
        .unwrap();

        let text = std::fs::read_to_string(&profile_path).unwrap();
        let grant_row = format!(
            "(allow file-write* (subpath {}))",
            quote(&parent.to_string_lossy())
        );
        let deny_row = format!(
            "(deny file-write* (subpath {}))",
            quote(&scratch.to_string_lossy())
        );
        assert!(text.contains(&grant_row), "{grant_row} is not in:\n{text}");
        assert!(text.contains(&deny_row), "{deny_row} is not in:\n{text}");
        let grant_at = text.find(&grant_row).expect("just asserted present");
        let deny_at = text.find(&deny_row).expect("just asserted present");
        assert!(
            grant_at < deny_at,
            "wrapping's own deny_write row for the profile directory should come after, and so \
             win over, the grant that would otherwise cover it:\n{text}"
        );

        std::fs::remove_dir_all(&scratch).ok();
    }

    /// `path`'s modification time, moved back by `age`, the same helper `profile_file::tests`
    /// uses, repeated here because this module sits outside `profile_file` and cannot reach that
    /// one.
    fn age_by(path: &std::path::Path, age: std::time::Duration) {
        let file = std::fs::OpenOptions::new().write(true).open(path).unwrap();
        file.set_modified(std::time::SystemTime::now() - age)
            .unwrap();
    }

    /// SANDBOX-35: `confirm_spawned_from` is what `crate::process::confined_command_about_to_spawn`
    /// calls on every `Command` a backend hands back, in turn called by
    /// `crates/agent/src/exec.rs`'s `launch` right before it spawns one. This drives it through a
    /// `Command` `wrapping` itself built, the one `command()` and `launch` actually pass around,
    /// rather than one built by hand, and reads the transition it makes the only way pending-ness
    /// is observable from outside `profile_file`: through `sweep`'s own timing. The control case,
    /// a second `Command` from `wrapping` that is never confirmed, shows the assertion on the
    /// first is not vacuous: at the same age, a profile nothing confirmed is still protected by
    /// the longer window.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn confirm_spawned_from_reads_the_f_argument_of_a_command_wrapping_built() {
        let scratch = crate::testutil::scratch_dir("seatbelt-profile-confirm-through-wrapping");
        std::fs::remove_dir_all(&scratch).ok();
        std::fs::create_dir_all(&scratch).expect("the scratch directory is creatable");
        let _in_scratch = profile_file::testing_in(scratch.clone());

        let policy = SandboxPolicy::strict().allow_read("/usr");

        let (confirmed_command, confirmed) = SeatbeltSandbox::wrapping(
            OsStr::new("/usr/bin/true"),
            &[],
            &policy,
            &Environment::Inherited,
        )
        .unwrap();
        confirm_spawned_from(&confirmed_command);

        let (pending_command, pending) = SeatbeltSandbox::wrapping(
            OsStr::new("/usr/bin/true"),
            &[],
            &policy,
            &Environment::Inherited,
        )
        .unwrap();
        drop(pending_command);

        age_by(
            &confirmed,
            profile_file::RETAINED + std::time::Duration::from_secs(60),
        );
        age_by(
            &pending,
            profile_file::RETAINED + std::time::Duration::from_secs(60),
        );
        profile_file::write_in(&scratch, "a write that sweeps").expect("should write");

        assert!(
            !confirmed.exists(),
            "confirm_spawned_from, reading wrapping's own Command, should let its profile be \
             swept at the ordinary window"
        );
        assert!(
            pending.exists(),
            "without confirm_spawned_from, the same age should still read as a launch still \
             under way, the control this assertion would fail without"
        );

        std::fs::remove_dir_all(&scratch).ok();
    }

    /// SANDBOX-35: `confined_command_about_to_spawn` calls `confirm_spawned_from` on every
    /// `Command` `launch` is about to spawn, including an unconfined step's own plain command
    /// (`crates/agent/src/confine.rs::begin`'s `Launch::Command`), not only one a backend wrote a
    /// profile for. The regression this rejects: an earlier version read any `-f` argument as
    /// naming a profile, so a plain command that happens to take its own `-f`, such as `tail -f`
    /// or `make -f`, had its own argument's `.pending` sibling deleted out from under it, were
    /// one to exist there by coincidence. `confirm_spawned_from` must check the command itself is
    /// `sandbox-exec` before reading its `-f` argument at all.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn confirm_spawned_from_leaves_a_plain_commands_f_argument_alone() {
        let scratch = crate::testutil::scratch_dir("seatbelt-profile-unrelated-command");
        std::fs::remove_dir_all(&scratch).ok();
        std::fs::create_dir_all(&scratch).expect("the scratch directory is creatable");
        let _in_scratch = profile_file::testing_in(scratch.clone());

        // `.sb`, directly inside the overridden profile directory: a path `names_a_profile`
        // would read as naming a profile, so the program check alone is what this test pins.
        let unrelated = scratch.join("x.sb");
        let marker = profile_file::marker_for(&unrelated);
        std::fs::write(&marker, b"").expect("should write the marker");

        let mut command = Command::new("/usr/bin/tail");
        command.arg("-f").arg(&unrelated);
        confirm_spawned_from(&command);

        assert!(
            marker.exists(),
            "a plain command's own -f argument should not be read as naming a profile"
        );

        std::fs::remove_dir_all(&scratch).ok();
    }

    /// SANDBOX-35: even a `sandbox-exec` command's `-f` argument is only read as naming a
    /// profile when the path it names is inside the profile directory and carries the `.sb`
    /// suffix every profile gets, not merely because the program happens to match. A path
    /// outside the directory, or one inside it without that suffix, leaves its marker alone the
    /// same way a plain command's own `-f` does.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn confirm_spawned_from_leaves_a_path_that_is_not_a_profile_alone_even_under_sandbox_exec() {
        let scratch = crate::testutil::scratch_dir("seatbelt-profile-not-a-profile-path");
        std::fs::remove_dir_all(&scratch).ok();
        std::fs::create_dir_all(&scratch).expect("the scratch directory is creatable");
        let _in_scratch = profile_file::testing_in(scratch.clone());

        let wrong_extension = scratch.join("x");
        let wrong_extension_marker = profile_file::marker_for(&wrong_extension);
        std::fs::write(&wrong_extension_marker, b"").expect("should write the marker");
        let mut same_directory_wrong_extension = Command::new(SANDBOX_EXEC);
        same_directory_wrong_extension
            .arg("-f")
            .arg(&wrong_extension);
        confirm_spawned_from(&same_directory_wrong_extension);
        assert!(
            wrong_extension_marker.exists(),
            "a path inside the profile directory without the .sb suffix should not be confirmed"
        );

        let elsewhere = scratch.parent().expect("has a parent").join("elsewhere.sb");
        let elsewhere_marker = profile_file::marker_for(&elsewhere);
        std::fs::write(&elsewhere_marker, b"").expect("should write the marker");
        let mut outside_directory = Command::new(SANDBOX_EXEC);
        outside_directory.arg("-f").arg(&elsewhere);
        confirm_spawned_from(&outside_directory);
        assert!(
            elsewhere_marker.exists(),
            "a path outside the profile directory should not be confirmed"
        );

        std::fs::remove_file(&elsewhere_marker).ok();
        std::fs::remove_dir_all(&scratch).ok();
    }

    /// PATH-003: a path that is not UTF-8 and its lossy decoding are different byte sequences,
    /// and code that read one through the other before comparing paths would treat a profile
    /// named with one as confirmed by a `Command` whose `-f` names the other. Driven through
    /// `confirm_spawned_from`, the function that reads a `Command`'s `-f` argument and the only
    /// path-handling code this crate adds (SANDBOX-35), not through a reimplementation of its
    /// argument lookup. Pending-ness is observable through `sweep`, the same way the retention
    /// tests in `profile_file::tests` read it: a profile `confirm_spawned_from` did not confirm
    /// is still protected past the ordinary window, up to the longer one.
    ///
    /// Gated to Linux, which accepts a file name that is not UTF-8 (PATH-003): the logic under
    /// test is plain `OsStr`/`PathBuf` byte handling with no platform-specific branch, so Linux
    /// alone exercises it fully. On macOS, where this module is also compiled under test, a real
    /// file by this name cannot be created at all; `std::fs::rename` to one fails with
    /// `EILSEQ`, a constraint of the filesystem this test's own fixtures would hit, not of the
    /// code it means to check.
    #[test]
    #[cfg(target_os = "linux")]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn confirm_spawned_from_does_not_confuse_a_non_utf8_profile_with_its_lossy_lookalike() {
        let scratch = crate::testutil::scratch_dir("seatbelt-profile-non-utf8-confirm");
        std::fs::remove_dir_all(&scratch).ok();
        std::fs::create_dir_all(&scratch).expect("the scratch directory is creatable");
        let _in_scratch = profile_file::testing_in(scratch.clone());

        let raw_name = OsStr::from_bytes(b"\xffbravebot.sb");
        let raw = scratch.join(raw_name);
        let lossy = scratch.join(String::from_utf8_lossy(raw_name.as_bytes()).into_owned());
        assert_ne!(
            raw, lossy,
            "the fixture and its lossy lookalike should not already name the same path"
        );

        let written = profile_file::write_in(&scratch, "the raw profile").expect("should write");
        std::fs::rename(
            profile_file::marker_for(&written),
            profile_file::marker_for(&raw),
        )
        .expect("should rename the fixture's marker to its raw name");
        std::fs::rename(&written, &raw).expect("should rename the fixture to its raw name");

        // Confirming the lossy lookalike must not confirm the raw path's own marker. Built on
        // `SANDBOX_EXEC`, never spawned, so `confirm_spawned_from`'s program check lets this
        // reach the byte-preserving lookup rather than returning before it, as a Command on any
        // other program would.
        let mut lossy_command = Command::new(SANDBOX_EXEC);
        lossy_command.arg("-f").arg(&lossy);
        confirm_spawned_from(&lossy_command);

        age_by(
            &raw,
            profile_file::RETAINED + std::time::Duration::from_secs(60),
        );
        profile_file::write_in(&scratch, "a write that sweeps").expect("should write");
        assert!(
            raw.exists(),
            "confirming the lossy lookalike should not have confirmed the raw path's own marker"
        );

        age_by(
            &raw,
            profile_file::RETAINED_WHILE_PENDING + std::time::Duration::from_secs(60),
        );
        profile_file::write_in(&scratch, "a write that sweeps again").expect("should write");
        assert!(
            !raw.exists(),
            "the raw path, never actually confirmed, should still be swept past the longer window"
        );

        // The reverse: confirming the raw path itself does confirm it.
        let written_again =
            profile_file::write_in(&scratch, "the raw profile, again").expect("should write");
        std::fs::rename(
            profile_file::marker_for(&written_again),
            profile_file::marker_for(&raw),
        )
        .expect("should rename the fixture's marker to its raw name");
        std::fs::rename(&written_again, &raw).expect("should rename the fixture to its raw name");

        // Same program, for the same reason: the guard must let this reach the lookup too.
        let mut raw_command = Command::new(SANDBOX_EXEC);
        raw_command.arg("-f").arg(&raw);
        confirm_spawned_from(&raw_command);

        age_by(
            &raw,
            profile_file::RETAINED + std::time::Duration::from_secs(60),
        );
        profile_file::write_in(&scratch, "a write that sweeps a third time").expect("should write");
        assert!(
            !raw.exists(),
            "confirming the raw path itself should have let it be swept at the ordinary window"
        );

        std::fs::remove_dir_all(&scratch).ok();
    }
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::*;
    use crate::testutil::{
        a_directory_for_sockets, arrived, capturing_stdout, listening_in, nothing_attached,
        printed_by, variable_names_received_by,
    };
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::os::unix::fs::MetadataExt;
    use std::path::PathBuf;

    /// `CURLE_COULDNT_CONNECT`: curl reached the connection and was refused it. Any other code
    /// means it stopped before that, which is some other denial reported as this one.
    const CURL_COULDNT_CONNECT: i32 = 7;

    /// touch reporting that the operation it was asked for failed.
    const TOUCH_FAILED: i32 = 1;

    /// `env` as a program the platform does not protect: it prints the environment it
    /// received, one variable to a line, and is built in `dir` rather than found on the
    /// machine.
    ///
    /// A test about which variables reach a confined process cannot read them back through
    /// `/usr/bin/env`, or any other program macOS ships. dyld empties the loader variables
    /// out of every program the platform protects, whatever route they took to arrive, so a
    /// protected program asked what it received answers about the platform's treatment of
    /// itself: `DYLD_LIBRARY_PATH=/tmp /usr/bin/env` prints no such variable with no sandbox
    /// anywhere near it. A protected program reports a restored variable as missing and a
    /// leaked one as withheld, so both the carrying and the emptying are read back through a
    /// program that reports what it was handed.
    ///
    /// `cc` is what linked the binary running this test, so a machine that built the suite
    /// has it.
    fn unprotected_env(dir: &Path) -> PathBuf {
        const SOURCE: &str = r#"#include <stdio.h>
extern char **environ;
int main(void) {
    for (char **held = environ; *held; held++) {
        puts(*held);
    }
    return 0;
}
"#;
        let source = dir.join("env.c");
        std::fs::write(&source, SOURCE).expect("the scratch directory is writable");
        let program = dir.join("env");
        let built = Command::new("cc")
            .arg("-o")
            .arg(&program)
            .arg(&source)
            .status()
            .expect("cc, which linked this test binary, is on the machine");
        assert!(
            built.success(),
            "the program reporting its environment did not compile"
        );
        program
    }

    /// Answer one request, so a curl that was permitted a socket gets a reply and exits rather
    /// than waiting out its own timeout. Called only where a connection is expected to arrive, so
    /// one that has not arrived in ten seconds fails the test rather than leaving it waiting.
    fn answer_one(listener: &TcpListener) {
        listener
            .set_nonblocking(true)
            .expect("the listener can be polled");
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        let mut stream = loop {
            match listener.accept() {
                Ok((stream, _)) => break stream,
                Err(error)
                    if error.kind() == std::io::ErrorKind::WouldBlock
                        && std::time::Instant::now() < deadline =>
                {
                    std::thread::sleep(std::time::Duration::from_millis(50));
                }
                Err(error) => panic!("the connection did not arrive: {error}"),
            }
        };
        stream
            .set_nonblocking(false)
            .expect("the connection can be read in turn");
        let _ = stream.read(&mut [0u8; 1024]);
        let _ = stream.write_all(b"HTTP/1.1 204 No Content\r\nContent-Length: 0\r\n\r\n");
    }

    /// `curl` confined by `policy`, fetching from `port` on this machine.
    ///
    /// An address, so no resolver is involved, and stdout is discarded, so curl needs no file to
    /// write the body to. The proxy is refused in the argument vector because the environment here
    /// is this process's own: a machine whose shell exports `http_proxy` would otherwise have a
    /// test measure a connection to somewhere else.
    fn curl_a_local_port(
        sandbox: &SeatbeltSandbox,
        port: u16,
        policy: &SandboxPolicy,
    ) -> ConfinedChild {
        let args: Vec<OsString> = [
            "-s",
            "--noproxy",
            "*",
            "-m",
            "5",
            &format!("http://127.0.0.1:{port}/"),
        ]
        .iter()
        .map(OsString::from)
        .collect();
        sandbox
            .spawn(
                OsStr::new("/usr/bin/curl"),
                &args,
                policy,
                nothing_attached(),
                Environment::Inherited,
            )
            .expect("should spawn")
    }

    /// Whether a process confined by `policy` listens on a port of this machine: `nc` is started
    /// on a free port and this process is the client, so a connection arrives only where `nc` is
    /// bound.
    fn listens_under(sandbox: &SeatbeltSandbox, policy: &SandboxPolicy) -> bool {
        let port = {
            let probe = TcpListener::bind("127.0.0.1:0").expect("a free loopback port");
            probe.local_addr().expect("the bound address").port()
        };
        let args: Vec<OsString> = ["-l", "-w", "4", "127.0.0.1", &port.to_string()]
            .iter()
            .map(OsString::from)
            .collect();
        let mut child = sandbox
            .spawn(
                OsStr::new("/usr/bin/nc"),
                &args,
                policy,
                nothing_attached(),
                Environment::Inherited,
            )
            .expect("should spawn");
        let reached = (0..30).any(|_| {
            std::thread::sleep(std::time::Duration::from_millis(100));
            std::net::TcpStream::connect(("127.0.0.1", port)).is_ok()
        });
        let _ = child.wait();
        reached
    }

    #[test]
    fn a_strict_profile_denies_by_default() {
        let profile = SeatbeltSandbox::profile(&SandboxPolicy::strict());
        assert!(profile.contains("(deny default)"));
        assert!(!profile.contains("network-outbound"));
        assert!(!profile.contains("file-write*"));
        assert!(!profile.contains("process-fork"));
    }

    #[test]
    fn granted_paths_appear_as_subpath_rules() {
        let policy = SandboxPolicy::strict()
            .allow_read("/workspace")
            .allow_write("/workspace/target");
        let profile = SeatbeltSandbox::profile(&policy);
        assert!(profile.contains(r#"(allow file-read* (subpath "/workspace"))"#));
        assert!(profile.contains(r#"(allow file-write* (subpath "/workspace/target"))"#));
    }

    /// Seatbelt lets the last matching rule decide, so a refusal written before the grant it
    /// narrows is no refusal, and a lift written before the refusal is lifted by nothing. The
    /// regression it rejects is either order, and a refusal written with a hostile path in it
    /// that ends the string it is quoted in.
    #[test]
    fn the_profile_states_a_refusal_after_the_grant_it_narrows_and_a_lift_after_the_refusal() {
        let policy = SandboxPolicy::strict()
            .allow_read("/")
            .deny_read("/home/a-person/.ssh")
            .deny_read("/home/a \"person\"/.aws")
            .allow_read("/home/a-person/.ssh/config")
            .allow_read("/usr");

        let profile = SeatbeltSandbox::profile(&policy);
        let at = |rule: &str| {
            profile
                .find(rule)
                .unwrap_or_else(|| panic!("{rule} is not in the profile:\n{profile}"))
        };
        let grant = at(r#"(allow file-read* (subpath "/"))"#);
        let usr = at(r#"(allow file-read* (subpath "/usr"))"#);
        let refusal = at(r#"(deny file-read* (subpath "/home/a-person/.ssh"))"#);
        let hostile = at(r#"(deny file-read* (subpath "/home/a \"person\"/.aws"))"#);
        let lift = at(r#"(allow file-read* (subpath "/home/a-person/.ssh/config"))"#);

        assert!(grant < refusal && usr < refusal, "{profile}");
        assert!(grant < hostile && usr < hostile, "{profile}");
        assert!(refusal < lift && hostile < lift, "{profile}");
    }

    /// A grant here is a name in a profile rather than a right on an open descriptor, so a
    /// path that does not exist yet is one this backend can grant, and what a policy names
    /// is what the profile carries. That is the half of the shared rule this backend
    /// answers: the other cannot name such a path at all and refuses the policy rather
    /// than granting less than it asked for, so a caller that meets a refusal there knows
    /// it is the platform and not the policy.
    ///
    /// The process is started as well as the profile built, so validation added here later
    /// has to be decided rather than inherited from the other backend.
    #[test]
    fn a_path_that_is_not_there_yet_is_granted_as_named() {
        let absent = "/bravebot-no-such-path/known_hosts";
        assert!(
            !Path::new(absent).exists(),
            "the path has to be absent for this to say anything"
        );

        let policy = SandboxPolicy::strict()
            .allow_read("/usr")
            .allow_write(absent);
        let profile = SeatbeltSandbox::profile(&policy);
        assert!(
            profile.contains(&format!(r#"(allow file-write* (subpath "{absent}"))"#)),
            "the grant the policy named is not in the profile: {profile}"
        );
        let mut confined = SeatbeltSandbox
            .spawn(
                OsStr::new("/usr/bin/true"),
                &[],
                &policy,
                nothing_attached(),
                Environment::Inherited,
            )
            .expect("a path that is not there yet is a grant, not a refusal");
        assert!(confined.wait().expect("should wait").success());
    }

    /// A caller reads this to decide whether an absent path in a policy needs creating
    /// first or the directory holding it named instead, and a report disagreeing with the
    /// backend costs it one of those on a platform where neither was necessary. Both
    /// directions of disagreement cost that, which is why the assertion ties the report to
    /// what the backend does rather than pinning a value.
    ///
    /// What the kernel installs rather than what the profile text holds: a rule the profile
    /// compiler refuses is a grant this backend cannot make however the policy named it,
    /// and a capability claiming otherwise is the overstatement SANDBOX-5 exists to stop.
    #[test]
    fn a_path_that_does_not_exist_is_granted_exactly_where_the_capability_says_so() {
        let sandbox = SeatbeltSandbox::new().expect("sandbox-exec is present on macOS");

        let dir = crate::testutil::scratch_dir("bravebot-sandbox-absent-path-capability");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("the scratch directory is creatable");
        let absent = dir.join("not-created-yet");
        assert!(
            !absent.exists(),
            "the path has to be absent for this to say anything"
        );

        let policy = SandboxPolicy::strict()
            .allow_read("/usr")
            .allow_read("/bin")
            .allow_write(&absent);
        let started = sandbox.spawn(
            OsStr::new("/usr/bin/true"),
            &[],
            &policy,
            nothing_attached(),
            Environment::Inherited,
        );
        // Whether the backend installed the grant, which is what the capability reports.
        // How the process then exited is a separate question, asked separately below, so
        // that a program failing for its own reasons cannot read as a refused policy.
        let granted = started.is_ok();
        if let Ok(mut confined) = started {
            assert!(
                confined.wait().expect("should wait").success(),
                "the confined process failed, so it says nothing about the grant"
            );
        }

        assert_eq!(
            granted,
            sandbox.capabilities().grants_paths_that_do_not_exist,
            "what this backend reports about a path that does not exist is not what it does"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A write row reaches a socket only while egress is granted, since Seatbelt counts the
    /// connect as egress. Unfiltered egress would reach every socket on the machine.
    #[test]
    fn network_is_only_allowed_when_requested() {
        let denied = SeatbeltSandbox::profile(&SandboxPolicy::strict().allow_write("/w"));
        assert!(!denied.contains("network-outbound"), "{denied}");

        let allowed = SeatbeltSandbox::profile(&SandboxPolicy::strict().allow_network_egress());
        assert!(
            allowed.contains("(allow network-outbound (remote ip))\n"),
            "{allowed}"
        );
        assert!(
            !allowed.contains("(allow network-outbound)\n"),
            "egress reaches every unix socket: {allowed}"
        );
    }

    /// SANDBOX-3: loopback is its own grant. Its rows name this machine's address, so a policy
    /// that asks for it gets no rule for any address and no resolver, and a policy that does not
    /// gets no network row at all.
    #[test]
    fn loopback_is_granted_by_its_own_rows_and_opens_no_other_address() {
        let without = SeatbeltSandbox::profile(&SandboxPolicy::strict().allow_write("/w"));
        for operation in ["network-bind", "network-inbound", "network-outbound"] {
            assert!(!without.contains(operation), "{operation}: {without}");
        }

        let with = SeatbeltSandbox::profile(&SandboxPolicy::strict().allow_loopback());
        assert!(
            with.contains("(allow network-inbound (local ip \"localhost:*\"))\n"),
            "{with}"
        );
        assert!(
            with.contains("(allow network-outbound (remote ip \"localhost:*\"))\n"),
            "{with}"
        );
        assert!(
            !with.contains("(remote ip))"),
            "an open egress rule: {with}"
        );
        assert!(!with.contains(RESOLVER), "the resolver is reached: {with}");
    }

    /// SANDBOX-3: a stage held to the proxy's port and granted loopback may listen, and connects
    /// to that one port still, so loopback does not let it around the host list.
    #[test]
    fn loopback_leaves_a_stage_held_to_a_port_with_that_port_alone() {
        let held = SeatbeltSandbox::profile(
            &SandboxPolicy::strict()
                .allow_network_egress_only_to(8123)
                .allow_loopback(),
        );
        assert!(
            held.contains("(allow network-inbound (local ip \"localhost:*\"))\n"),
            "{held}"
        );
        assert!(
            held.contains("(allow network-outbound (remote ip \"localhost:8123\"))\n"),
            "{held}"
        );
        assert!(
            !held.contains("(remote ip \"localhost:*\")"),
            "a held stage connects to every local port: {held}"
        );
    }

    /// Egress limited to a port names that port on the loopback address and leaves out the rule
    /// for any address and the resolver's socket, while a write row still reaches its socket.
    #[test]
    fn egress_limited_to_a_port_names_the_port_and_no_other_address() {
        let profile = SeatbeltSandbox::profile(
            &SandboxPolicy::strict()
                .allow_write("/tmp/agent")
                .allow_network_egress_only_to(8123),
        );
        assert!(
            profile.contains("(allow network-outbound (remote ip \"localhost:8123\"))\n"),
            "{profile}"
        );
        assert!(
            !profile.contains("(allow network-outbound (remote ip))"),
            "egress to any address is still granted: {profile}"
        );
        assert!(
            !profile.contains(RESOLVER),
            "the resolver is still granted: {profile}"
        );
        assert!(
            profile.contains("(allow network-outbound (subpath \"/tmp/agent\"))\n"),
            "a socket under a write row is no longer reached: {profile}"
        );
    }

    /// The port is the only thing a limited process reaches by IP. Both halves run against
    /// listeners this test holds: the named port answering is what makes a refusal of the other
    /// mean the rule was applied and not that nothing was listening.
    #[test]
    fn a_process_limited_to_a_port_reaches_that_port_and_not_another() {
        let named = TcpListener::bind("127.0.0.1:0").expect("a loopback port to connect to");
        let other = TcpListener::bind("127.0.0.1:0").expect("a second loopback port");
        let (named_port, other_port) = (
            named.local_addr().expect("the bound address").port(),
            other.local_addr().expect("the bound address").port(),
        );
        other
            .set_nonblocking(true)
            .expect("the listener can be polled");

        let sandbox = SeatbeltSandbox::new().expect("sandbox-exec is present on macOS");
        let policy = SandboxPolicy::strict()
            .allow_read("/usr")
            .allow_read("/bin")
            .allow_read("/private/etc")
            .allow_read("/System")
            .allow_read("/Library")
            .allow_network_egress_only_to(named_port);
        let curl = |port: u16| {
            let args: Vec<OsString> = [
                "-s",
                "--noproxy",
                "*",
                "-m",
                "5",
                &format!("http://127.0.0.1:{port}/"),
            ]
            .iter()
            .map(OsString::from)
            .collect();
            sandbox
                .spawn(
                    OsStr::new("/usr/bin/curl"),
                    &args,
                    &policy,
                    nothing_attached(),
                    Environment::Inherited,
                )
                .expect("should spawn")
        };

        let mut reaching = curl(named_port);
        answer_one(&named);
        assert_eq!(
            reaching.wait().expect("should wait").code(),
            Some(0),
            "the named port was refused, so nothing below means anything"
        );

        let mut refused = curl(other_port);
        assert_eq!(
            refused.wait().expect("should wait").code(),
            Some(CURL_COULDNT_CONNECT),
            "the connection was not what failed"
        );
        assert!(
            matches!(
                other.accept(),
                Err(ref error) if error.kind() == std::io::ErrorKind::WouldBlock
            ),
            "a connection arrived at a port the policy did not name"
        );
    }

    /// SANDBOX-3: loopback does not let a process held to the proxy's port connect to another
    /// port of this machine, where a local service could carry it past the host list. The held
    /// port answering is what makes the refusal mean the rule was applied.
    #[test]
    fn a_process_held_to_a_port_and_granted_loopback_reaches_no_other_local_port() {
        let named = TcpListener::bind("127.0.0.1:0").expect("a loopback port to connect to");
        let other = TcpListener::bind("127.0.0.1:0").expect("a second loopback port");
        let (named_port, other_port) = (
            named.local_addr().expect("the bound address").port(),
            other.local_addr().expect("the bound address").port(),
        );
        other
            .set_nonblocking(true)
            .expect("the listener can be polled");
        let sandbox = SeatbeltSandbox::new().expect("sandbox-exec is present on macOS");
        let policy = reads_the_system_only()
            .allow_network_egress_only_to(named_port)
            .allow_loopback();
        let curl = |port: u16| {
            let args: Vec<OsString> = [
                "-s",
                "--noproxy",
                "*",
                "-m",
                "5",
                &format!("http://127.0.0.1:{port}/"),
            ]
            .iter()
            .map(OsString::from)
            .collect();
            sandbox
                .spawn(
                    OsStr::new("/usr/bin/curl"),
                    &args,
                    &policy,
                    nothing_attached(),
                    Environment::Inherited,
                )
                .expect("should spawn")
        };

        let mut reaching = curl(named_port);
        answer_one(&named);
        assert_eq!(
            reaching.wait().expect("should wait").code(),
            Some(0),
            "the held port was refused, so nothing below means anything"
        );

        let mut refused = curl(other_port);
        assert_eq!(
            refused.wait().expect("should wait").code(),
            Some(CURL_COULDNT_CONNECT),
            "loopback let a held process connect to another local port"
        );
        assert!(
            matches!(
                other.accept(),
                Err(ref error) if error.kind() == std::io::ErrorKind::WouldBlock
            ),
            "a connection arrived at a port the policy did not name"
        );
    }

    /// A path containing a quote must not close the string literal and let its
    /// remainder be parsed as profile directives. The payload text still appears, but it
    /// is part of the path, but every quote in it is escaped, so Seatbelt reads the
    /// whole thing as one string.
    #[test]
    fn paths_cannot_inject_profile_syntax() {
        let policy = SandboxPolicy::strict().allow_read(r#"/tmp/x") (allow network-outbound) ("#);
        let profile = SeatbeltSandbox::profile(&policy);

        assert!(
            profile.contains(r#"\""#),
            "the embedded quote was not escaped: {profile}"
        );
        // Unescaped, this would have been a directive of its own.
        assert!(
            !profile.contains("\n(allow network-outbound)"),
            "injected directive escaped the literal: {profile}"
        );
    }

    /// Seatbelt must accept a profile built from a hostile path rather than failing to
    /// parse, since a parse failure would be reported as confinement being unavailable.
    #[test]
    fn a_profile_containing_a_hostile_path_still_applies() {
        let sandbox = SeatbeltSandbox::new().expect("sandbox-exec is present on macOS");
        let policy = SandboxPolicy::strict()
            .allow_read("/usr")
            .allow_read("/bin")
            .allow_read(r#"/tmp/x") (allow network-outbound) ("#);

        let mut child = sandbox
            .spawn(
                OsStr::new("/usr/bin/true"),
                &[],
                &policy,
                nothing_attached(),
                Environment::Inherited,
            )
            .expect("should spawn");
        assert!(child.wait().expect("should wait").success());
    }

    #[test]
    fn a_fully_permissive_policy_is_refused() {
        let sandbox = SeatbeltSandbox;
        let policy = SandboxPolicy::strict()
            .allow_network_egress()
            .allow_subprocesses()
            .allow_write("/");
        let err = sandbox
            .spawn(
                OsStr::new("/usr/bin/true"),
                &[],
                &policy,
                nothing_attached(),
                Environment::Inherited,
            )
            .expect_err("must refuse a policy that confines nothing");
        assert!(matches!(err, SandboxError::PolicyTooPermissive));
    }

    /// `bootstrap_look_up` of the name in its argument, reported as an exit status the caller can
    /// tell apart: 0 found, 10 refused to this process, 11 not registered, 12 anything else.
    /// Built in `dir`, because no program macOS ships asks the bootstrap server for a name and
    /// says which of those answers it got.
    fn mach_lookup_probe(dir: &Path) -> PathBuf {
        const SOURCE: &str = r#"#include <mach/mach.h>
#include <servers/bootstrap.h>
int main(int argc, char **argv) {
    if (argc != 2) {
        return 12;
    }
    mach_port_t port = MACH_PORT_NULL;
    kern_return_t result = bootstrap_look_up(bootstrap_port, argv[1], &port);
    if (result == KERN_SUCCESS) {
        return 0;
    }
    if (result == BOOTSTRAP_NOT_PRIVILEGED) {
        return 10;
    }
    return result == BOOTSTRAP_UNKNOWN_SERVICE ? 11 : 12;
}
"#;
        let source = dir.join("lookup.c");
        std::fs::write(&source, SOURCE).expect("the scratch directory is writable");
        let program = dir.join("lookup");
        let built = Command::new("cc")
            .arg("-o")
            .arg(&program)
            .arg(&source)
            .status()
            .expect("cc, which linked this test binary, is on the machine");
        assert!(built.success(), "the lookup probe did not compile");
        program
    }

    const LOOKUP_FOUND: i32 = 0;
    const LOOKUP_REFUSED: i32 = 10;

    /// SANDBOX-31: the profile names the services a confined process may look up, and a lookup
    /// of anything is not one of its rules. The regression it rejects is `(allow mach-lookup)`
    /// written without a name, which grants every service the account's session registers.
    #[test]
    fn the_profile_allows_a_lookup_of_named_services_and_not_of_every_service() {
        let profile = SeatbeltSandbox::profile(&reads_the_system_only());
        let rules: Vec<&str> = profile
            .lines()
            .filter(|line| line.contains("mach-lookup"))
            .collect();
        assert_eq!(rules.len(), 1, "one rule decides the lookups: {profile}");
        for service in MACH_SERVICES {
            assert!(
                rules[0].contains(&format!("(global-name {})", quote(service))),
                "{service} is not named in {}",
                rules[0]
            );
        }
        assert_eq!(
            rules[0].matches("(global-name ").count(),
            MACH_SERVICES.len(),
            "the rule grants something the list does not name: {}",
            rules[0]
        );
        assert!(
            !rules[0].contains("regex") && !rules[0].contains("prefix"),
            "a pattern grants services the list does not name: {}",
            rules[0]
        );
    }

    /// SANDBOX-31: the certificate trust services are in a profile only where the policy allows
    /// network egress, whether to every host or to one proxy port. The regression it rejects is the
    /// constant list of both, which lets a stage with no egress ask trustd to fetch a URL for it.
    #[test]
    fn the_trust_services_are_looked_up_only_where_the_network_is_allowed() {
        let lookups = |policy: &SandboxPolicy| -> Vec<String> {
            SeatbeltSandbox::profile(policy)
                .lines()
                .filter(|line| line.contains("mach-lookup"))
                .flat_map(|line| line.split("(global-name ").skip(1))
                .map(|name| {
                    let name = name.trim_end().trim_end_matches(')');
                    name.trim_matches('"').to_owned()
                })
                .collect()
        };
        let closed = lookups(&reads_the_system_only());
        for service in TRUST_SERVICES {
            assert!(
                !closed.contains(&(*service).to_owned()),
                "{service} in {closed:?}"
            );
        }
        assert_eq!(closed.len(), MACH_SERVICES.len());
        for policy in [
            reads_the_system_only().allow_network_egress(),
            reads_the_system_only().allow_network_egress_only_to(8080),
        ] {
            let open = lookups(&policy);
            for service in TRUST_SERVICES.iter().chain(&MACH_SERVICES) {
                assert!(
                    open.contains(&(*service).to_owned()),
                    "{service} not in {open:?}"
                );
            }
        }
    }

    /// SANDBOX-31: a confined process finds each service the list names and is refused the ones
    /// that act on the person's behalf. Run against the bootstrap server, so a name the profile
    /// spells wrongly is not found, and a list left empty fails the first half as readily as a
    /// blanket allow fails the second.
    ///
    /// A refused service is compared with what this process finds unconfined, so a session that
    /// registers no pasteboard does not pass for a profile that refuses it. LaunchServices is a
    /// daemon of the system domain, so it is always there to be refused.
    #[test]
    fn a_confined_process_finds_the_services_programs_need_and_none_that_act_for_the_person() {
        let sandbox = SeatbeltSandbox::new().expect("sandbox-exec is present on macOS");
        let dir = crate::testutil::scratch_dir("bravebot-sandbox-mach-lookup");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("the scratch directory is creatable");
        let probe = mach_lookup_probe(&dir);
        let policy = reads_the_system_only().allow_read(&dir);
        let networked = policy.clone().allow_network_egress();
        let lookup_under = |name: &str, policy: &SandboxPolicy| -> i32 {
            sandbox
                .spawn(
                    probe.as_os_str(),
                    &[name.into()],
                    policy,
                    nothing_attached(),
                    Environment::Inherited,
                )
                .expect("should spawn")
                .wait()
                .expect("should wait")
                .code()
                .expect("the probe exits")
        };
        let lookup = |name: &str, confined: bool| -> i32 {
            if !confined {
                return Command::new(&probe)
                    .arg(name)
                    .status()
                    .expect("the probe runs")
                    .code()
                    .expect("the probe exits");
            }
            sandbox
                .spawn(
                    probe.as_os_str(),
                    &[name.into()],
                    &policy,
                    nothing_attached(),
                    Environment::Inherited,
                )
                .expect("should spawn")
                .wait()
                .expect("should wait")
                .code()
                .expect("the probe exits")
        };

        for service in MACH_SERVICES {
            assert_eq!(
                lookup(service, false),
                LOOKUP_FOUND,
                "{service} is listed and is not a service this session registers"
            );
            assert_eq!(
                lookup(service, true),
                LOOKUP_FOUND,
                "{service} is listed and could not be looked up"
            );
        }

        // Each of these stopped a program when it was refused: account lookups (every program
        // that asks who it runs as), notifications and logging (libSystem), the keychain (`gh`
        // and git's `osxkeychain`), and certificate trust (a Go program such as `gh` verifying a
        // TLS certificate through the platform, which fails with `x509: OSStatus -26276`).
        for service in [
            "com.apple.system.opendirectoryd.libinfo",
            "com.apple.system.opendirectoryd.membership",
            "com.apple.system.notification_center",
            "com.apple.logd",
            "com.apple.SecurityServer",
        ] {
            assert_eq!(
                lookup(service, true),
                LOOKUP_FOUND,
                "{service} is what a program needs to run and could not be looked up"
            );
        }

        // Certificate trust is found by a process that may reach the network, and refused to one
        // that may not, which would otherwise have trustd fetch a URL on its behalf.
        for service in TRUST_SERVICES {
            assert_eq!(
                lookup(service, false),
                LOOKUP_FOUND,
                "{service} is registered"
            );
            assert_eq!(
                lookup_under(service, &networked),
                LOOKUP_FOUND,
                "{service} is what a program verifying a certificate needs"
            );
            assert_eq!(
                lookup_under(service, &policy),
                LOOKUP_REFUSED,
                "{service} fetches for a process that has no network"
            );
        }

        assert_eq!(
            lookup("com.apple.coreservices.launchservicesd", false),
            LOOKUP_FOUND,
            "LaunchServices is registered in every session, so a refusal of it is observable"
        );
        let mut refused = 0;
        for service in [
            "com.apple.coreservices.launchservicesd",
            "com.apple.lsd.mapdb",
            "com.apple.pasteboard.1",
        ] {
            if lookup(service, false) != LOOKUP_FOUND {
                continue;
            }
            assert_eq!(
                lookup(service, true),
                LOOKUP_REFUSED,
                "{service} acts for the person and could be looked up"
            );
            refused += 1;
        }
        assert!(refused >= 1, "no refused service was there to be refused");
    }

    #[test]
    fn capabilities_report_kernel_enforcement() {
        let caps = SeatbeltSandbox.capabilities();
        assert_eq!(caps.level, ConfinementLevel::Kernel);
        assert!(caps.network_denial_enforced);
        assert!(caps.egress_limited_to_a_port);
        assert!(caps.governs_sockets_with_a_path);
        assert!(caps.mechanisms.contains(&"seatbelt"));
    }

    /// Node walks each directory above its script before it loads it, and a search of `PATH` stops
    /// at an entry it is refused rather than told is missing, which a link on the way to it is: how
    /// npx died here twice before it started a server. A look reaches past the grants, and reading
    /// a file or listing a directory does not.
    #[test]
    fn a_confined_process_can_look_at_any_path_and_read_or_list_only_its_grants() {
        let sandbox = SeatbeltSandbox::new().expect("sandbox-exec is present on macOS");
        let scratch = crate::testutil::scratch_dir("bravebot-sandbox-looking-past-a-grant");
        let _ = std::fs::remove_dir_all(&scratch);
        let granted = scratch.join("installation").join("bin");
        let beside = scratch.join("beside");
        std::fs::create_dir_all(&granted).expect("the scratch directory is creatable");
        std::fs::create_dir_all(&beside).expect("the scratch directory is creatable");
        std::fs::write(beside.join("secret"), "a token").expect("the scratch file is writable");
        let above = scratch
            .canonicalize()
            .expect("the scratch directory is there");
        let granted = granted.canonicalize().expect("the grant is there");
        let beside = beside
            .canonicalize()
            .expect("the scratch directory is there");
        let policy = SandboxPolicy::strict()
            .allow_read("/usr")
            .allow_read("/bin")
            .allow_read(&granted);
        let succeeds = |program: &str, arguments: &[String]| {
            let arguments: Vec<OsString> = arguments.iter().map(OsString::from).collect();
            sandbox
                .spawn(
                    OsStr::new(program),
                    &arguments,
                    &policy,
                    nothing_attached(),
                    Environment::Inherited,
                )
                .expect("should spawn")
                .wait()
                .expect("should wait")
                .success()
        };
        let shown = |path: &Path| path.display().to_string();

        for directory in granted.ancestors().skip(1) {
            assert!(
                succeeds("/usr/bin/stat", &[shown(directory)]),
                "{} is above the grant and could not be looked at",
                directory.display()
            );
        }
        // As `/System/Cryptexes/App/usr/bin` is on a PATH here: a link outside the grants whose
        // target is inside them.
        let tool = granted.join("tool");
        std::fs::write(&tool, "").expect("the scratch file is writable");
        let linked = above.join("linked");
        std::os::unix::fs::symlink(granted.parent().expect("a parent"), &linked)
            .expect("the scratch link is creatable");
        assert!(
            succeeds("/usr/bin/stat", &[shown(&linked.join("bin").join("tool"))]),
            "a granted file reached through a link outside the grants was refused"
        );
        assert!(
            succeeds("/bin/ls", &[shown(&granted)]),
            "the grant is listed"
        );
        assert!(
            !succeeds("/bin/ls", &[shown(&above)]),
            "a directory above the grant was listed"
        );
        assert!(
            !succeeds("/bin/cat", &[shown(&beside.join("secret"))]),
            "a file beside the grant was read"
        );
        // The program a loader variable is restored through is a file like any other. A policy
        // that does not grant /usr/bin cannot read its contents.
        let without_usr_bin = SandboxPolicy::strict()
            .allow_read("/bin")
            .allow_read("/usr/lib");
        assert!(
            !SeatbeltSandbox::profile(&without_usr_bin).contains(ENV),
            "the profile grants {ENV} to a policy that does not name it"
        );
        let read_env = sandbox
            .spawn(
                OsStr::new("/bin/cat"),
                &[ENV.into()],
                &without_usr_bin,
                nothing_attached(),
                Environment::Inherited,
            )
            .expect("should spawn")
            .wait()
            .expect("should wait");
        assert_eq!(
            read_env.code(),
            Some(1),
            "{ENV} was read without a grant naming it, or cat did not start: {read_env:?}"
        );

        let _ = std::fs::remove_dir_all(&scratch);
    }

    /// A granted row whose name is later replaced by a link to a directory outside the grants:
    /// Seatbelt matches the path a process ends up opening, so the row gives the link's target
    /// nothing. SANDBOX-28 relies on this for the window between a stage's policy being built and
    /// its program opening the row. The control is the same row left as the directory, which is
    /// read and written, so the refusals mean something. The regression it rejects is a profile
    /// that resolves the row's name when the program starts and so attaches the grant to the
    /// target.
    #[test]
    fn a_granted_row_replaced_by_a_link_gives_its_target_nothing() {
        let sandbox = SeatbeltSandbox::new().expect("sandbox-exec is present on macOS");
        let scratch = crate::testutil::scratch_dir("bravebot-sandbox-row-relinked");
        let _ = std::fs::remove_dir_all(&scratch);
        std::fs::create_dir_all(scratch.join("kept")).expect("the scratch directory is creatable");
        std::fs::create_dir_all(scratch.join("shared"))
            .expect("the scratch directory is creatable");
        std::fs::create_dir_all(scratch.join("outside"))
            .expect("the scratch directory is creatable");
        let scratch = scratch
            .canonicalize()
            .expect("the scratch directory is there");
        std::fs::write(scratch.join("kept").join("file"), "kept").expect("writable");
        std::fs::write(scratch.join("outside").join("file"), "outside").expect("writable");
        // The name is made to lead elsewhere after the policy names it.
        std::fs::remove_dir_all(scratch.join("shared")).expect("removable");
        std::os::unix::fs::symlink(scratch.join("outside"), scratch.join("shared"))
            .expect("the scratch link is creatable");

        let policy = SandboxPolicy::strict()
            .allow_read("/usr")
            .allow_read("/bin")
            .allow_read(scratch.join("kept"))
            .allow_read(scratch.join("shared"))
            .allow_write(scratch.join("kept"))
            .allow_write(scratch.join("shared"));
        let run = |program: &str, path: PathBuf| {
            sandbox
                .spawn(
                    OsStr::new(program),
                    &[path.into_os_string()],
                    &policy,
                    nothing_attached(),
                    Environment::Inherited,
                )
                .expect("should spawn")
                .wait()
                .expect("should wait")
                .success()
        };

        assert!(
            run("/bin/cat", scratch.join("kept").join("file")),
            "a granted directory was not read, so the refusals below mean nothing"
        );
        assert!(
            run("/usr/bin/touch", scratch.join("kept").join("new")),
            "a granted directory was not written, so the refusals below mean nothing"
        );
        assert!(
            !run("/bin/cat", scratch.join("shared").join("file")),
            "a row replaced by a link read the link's target"
        );
        assert!(
            !run("/usr/bin/touch", scratch.join("shared").join("new")),
            "a row replaced by a link wrote the link's target"
        );
        assert!(
            !scratch.join("outside").join("new").exists(),
            "the target was written"
        );
        assert!(
            !run("/bin/cat", scratch.join("outside").join("file")),
            "the target was read by its own name"
        );

        let _ = std::fs::remove_dir_all(&scratch);
    }

    /// A confined process stops a child it started, so a test runner or a `timeout` that gives up
    /// on a child does not wait on it until it ends by itself.
    #[test]
    fn a_confined_process_can_signal_a_process_it_started() {
        let sandbox = SeatbeltSandbox::new().expect("sandbox-exec is present on macOS");
        let policy = SandboxPolicy::strict()
            .allow_read("/usr")
            .allow_read("/bin")
            .allow_subprocesses();
        // 143 is the status a shell reports for a child that SIGTERM ended.
        let status = sandbox
            .spawn(
                OsStr::new("/bin/sh"),
                &[
                    "-c".into(),
                    "sleep 5 & kill $!; wait $!; test $? -eq 143".into(),
                ],
                &policy,
                nothing_attached(),
                Environment::Inherited,
            )
            .expect("should spawn")
            .wait()
            .expect("should wait");
        assert!(status.success(), "the child was not stopped: {status:?}");
    }

    /// A confined process signals nothing outside its own sandbox: not a process of the account
    /// running unconfined in the same process group, as the session does, and not a process
    /// another stage started.
    #[test]
    fn a_confined_process_cannot_signal_a_process_outside_its_sandbox() {
        let sandbox = SeatbeltSandbox::new().expect("sandbox-exec is present on macOS");
        let policy = SandboxPolicy::strict()
            .allow_read("/usr")
            .allow_read("/bin");
        let mut unconfined = Command::new("/bin/sleep")
            .arg("30")
            .spawn()
            .expect("sleep starts");
        let mut other_stage = sandbox
            .spawn(
                OsStr::new("/bin/sleep"),
                &["30".into()],
                &policy,
                nothing_attached(),
                Environment::Inherited,
            )
            .expect("should spawn");

        for (target, whose) in [
            (unconfined.id(), "an unconfined process"),
            (other_stage.id(), "another stage's process"),
        ] {
            let status = sandbox
                .spawn(
                    OsStr::new("/bin/kill"),
                    &[target.to_string().into()],
                    &policy,
                    nothing_attached(),
                    Environment::Inherited,
                )
                .expect("should spawn")
                .wait()
                .expect("should wait");
            assert!(!status.success(), "{whose} was signalled");
        }
        let unconfined_ran_on = unconfined.try_wait().expect("should poll").is_none();
        let other_stage_ran_on = other_stage.try_wait().expect("should poll").is_none();
        let _ = unconfined.kill();
        let _ = unconfined.wait();
        let _ = other_stage.kill();
        let _ = other_stage.wait();
        assert!(unconfined_ran_on, "the unconfined process was stopped");
        assert!(other_stage_ran_on, "the other stage's process was stopped");
    }

    /// Confirms the sandbox actually runs a process, not just that a profile string
    /// was built.
    #[test]
    fn a_confined_process_runs() {
        let sandbox = SeatbeltSandbox::new().expect("sandbox-exec is present on macOS");
        let policy = SandboxPolicy::strict()
            .allow_read("/usr")
            .allow_read("/bin");
        let mut child = sandbox
            .spawn(
                OsStr::new("/usr/bin/true"),
                &[],
                &policy,
                nothing_attached(),
                Environment::Inherited,
            )
            .expect("should spawn");
        assert!(child.wait().expect("should wait").success());
    }

    /// The point of the sandbox: a confined process cannot write outside its grants.
    #[test]
    fn a_confined_process_cannot_write_outside_its_grants() {
        let sandbox = SeatbeltSandbox::new().expect("sandbox-exec is present on macOS");
        let policy = SandboxPolicy::strict()
            .allow_read("/usr")
            .allow_read("/bin");

        // The directory has to be there before touch runs, and empty. Into a parent that does
        // not exist, touch fails with ENOENT and creates nothing whatever the profile permits,
        // which holds just as well against a sandbox granting every write; and a file left by a
        // run that failed would fail every run after it.
        let dir = crate::testutil::scratch_dir("bravebot-sandbox-denied-write");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("the scratch directory is creatable");
        let target = dir.join("must-not-exist");

        let mut child = sandbox
            .spawn(
                OsStr::new("/usr/bin/touch"),
                &[target.display().to_string().into()],
                &policy,
                nothing_attached(),
                Environment::Inherited,
            )
            .expect("should spawn");
        let status = child.wait().expect("should wait");

        // touch's own refusal, rather than any failure at all: sandbox-exec declining to exec it
        // exits 71 and a process dying before main exits by signal, and neither of those says
        // anything about a write.
        assert_eq!(
            status.code(),
            Some(TOUCH_FAILED),
            "the write was not what failed"
        );
        assert!(!target.exists(), "file was created despite confinement");

        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Network denial is the property that makes exfiltration structurally impossible,
    /// so it is asserted against a real process rather than only in the profile text.
    ///
    /// Both halves run against a socket this test is listening on. The permitted half is what
    /// makes the denied half mean anything: curl exits 7 against a port nothing is listening on
    /// just as readily as against a socket it was refused, so without establishing that a
    /// connection succeeds here, the denied half would pass against a sandbox that enforces
    /// nothing.
    #[test]
    fn a_confined_process_cannot_reach_the_network() {
        let listener = TcpListener::bind("127.0.0.1:0").expect("a loopback port to connect to");
        let port = listener.local_addr().expect("the bound address").port();

        let sandbox = SeatbeltSandbox::new().expect("sandbox-exec is present on macOS");
        let denied = SandboxPolicy::strict()
            .allow_read("/usr")
            .allow_read("/bin")
            // Resolved rather than /etc, which is a symlink to it. Seatbelt matches the resolved
            // path, so a grant for /etc reaches nothing, and curl exits over its unreadable
            // LibreSSL configuration before it opens a socket at all.
            .allow_read("/private/etc")
            .allow_read("/System")
            .allow_read("/Library");
        let permitted = denied.clone().allow_network_egress();

        let mut reaching = curl_a_local_port(&sandbox, port, &permitted);
        answer_one(&listener);
        assert_eq!(
            reaching.wait().expect("should wait").code(),
            Some(0),
            "a permitted process could not reach the listener, so nothing below means anything"
        );

        let mut refused = curl_a_local_port(&sandbox, port, &denied);
        assert_eq!(
            refused.wait().expect("should wait").code(),
            Some(CURL_COULDNT_CONNECT),
            "the connection was not what failed, so this says nothing about network denial"
        );
    }

    /// The policy a program that only reads the system needs to start, with no network.
    fn reads_the_system_only() -> SandboxPolicy {
        SandboxPolicy::strict()
            .allow_read("/usr")
            .allow_read("/bin")
            .allow_read("/private/etc")
            .allow_read("/System")
            .allow_read("/Library")
    }

    /// SANDBOX-3: a process granted loopback and no network connects to a port of this machine,
    /// and one granted neither is refused that same connection. The parent answers, so the
    /// refused half is a connection that did not arrive and not a listener that was absent.
    #[test]
    fn a_process_granted_loopback_connects_to_a_local_port_and_one_without_it_cannot() {
        let listener = TcpListener::bind("127.0.0.1:0").expect("a loopback port to connect to");
        let port = listener.local_addr().expect("the bound address").port();
        let sandbox = SeatbeltSandbox::new().expect("sandbox-exec is present on macOS");
        let mut reaching =
            curl_a_local_port(&sandbox, port, &reads_the_system_only().allow_loopback());
        answer_one(&listener);
        assert_eq!(
            reaching.wait().expect("should wait").code(),
            Some(0),
            "a process granted loopback could not reach the listener"
        );

        let mut refused = curl_a_local_port(&sandbox, port, &reads_the_system_only());
        assert_eq!(
            refused.wait().expect("should wait").code(),
            Some(CURL_COULDNT_CONNECT),
            "the connection was not what failed, so this says nothing about the missing grant"
        );
    }

    /// SANDBOX-3: a process granted loopback listens on a port of this machine, which is what an
    /// `sccache` server and a test that binds `127.0.0.1:0` do, and one without the grant cannot
    /// bind it. The parent is the client: a connection arrives only where `nc` is bound.
    #[test]
    fn a_process_granted_loopback_can_listen_and_one_without_it_cannot() {
        let sandbox = SeatbeltSandbox::new().expect("sandbox-exec is present on macOS");

        assert!(
            listens_under(&sandbox, &reads_the_system_only().allow_loopback()),
            "nothing listened, so the refusal below says nothing"
        );
        assert!(
            !listens_under(&sandbox, &reads_the_system_only()),
            "a process without the grant bound a port"
        );
    }

    /// SANDBOX-3: with the network open a connect to a port of this machine needs no `loopback`,
    /// because the egress row matches the loopback address, and with the network closed it needs
    /// `loopback`. Each row differs from a neighbour by one grant: the network separates the open
    /// row from the closed one without `loopback`, and `loopback` separates the closed rows. The
    /// open row granted `loopback` shows the grant adds nothing to a connect that already works.
    ///
    /// Every row has a listener this test holds. A row that connects is answered, so curl exits 0
    /// only by connecting; the row that cannot is held to the exit curl gives a connection it was
    /// refused and to a listener that saw nothing. The port has a listener, so the sandbox is what
    /// stopped the connection.
    #[test]
    fn an_open_network_connects_to_a_local_port_without_loopback_and_a_closed_one_needs_it() {
        let sandbox = SeatbeltSandbox::new().expect("sandbox-exec is present on macOS");
        let rows = [
            (
                "an open network and no loopback",
                reads_the_system_only().allow_network_egress(),
                true,
            ),
            (
                "an open network and loopback",
                reads_the_system_only()
                    .allow_network_egress()
                    .allow_loopback(),
                true,
            ),
            (
                "a closed network and loopback",
                reads_the_system_only().allow_loopback(),
                true,
            ),
            (
                "a closed network and no loopback",
                reads_the_system_only(),
                false,
            ),
        ];

        for (grants, policy, connects) in rows {
            let listener = TcpListener::bind("127.0.0.1:0").expect("a loopback port to connect to");
            let port = listener.local_addr().expect("the bound address").port();
            let mut curl = curl_a_local_port(&sandbox, port, &policy);
            if connects {
                answer_one(&listener);
                assert_eq!(
                    curl.wait().expect("should wait").code(),
                    Some(0),
                    "a process with {grants} could not connect to a local port"
                );
            } else {
                assert_eq!(
                    curl.wait().expect("should wait").code(),
                    Some(CURL_COULDNT_CONNECT),
                    "the connection was not what failed, so this says nothing about {grants}"
                );
                listener
                    .set_nonblocking(true)
                    .expect("the listener can be polled");
                assert!(
                    listener.accept().is_err(),
                    "a process with {grants} reached the listener"
                );
            }
        }
    }

    /// SANDBOX-3: an open network does not let a process listen on a port of this machine, and
    /// `loopback` does. Egress is `network-outbound` and listening is `network-inbound`. The two
    /// policies differ by `loopback` alone, so the control that listens shows `nc` runs and binds
    /// under the open network, and the refusal is the missing grant.
    #[test]
    fn a_process_with_an_open_network_listens_only_when_granted_loopback() {
        let sandbox = SeatbeltSandbox::new().expect("sandbox-exec is present on macOS");
        let open = reads_the_system_only().allow_network_egress();

        assert!(
            listens_under(&sandbox, &open.clone().allow_loopback()),
            "nothing listened, so the refusal below says nothing"
        );
        assert!(
            !listens_under(&sandbox, &open),
            "a process with an open network and no loopback bound a port"
        );
    }

    /// `nc`, confined by `policy`, connecting to the unix socket at `path` and giving up after a
    /// second, and what it exited with.
    fn nc_to_socket(sandbox: &SeatbeltSandbox, policy: &SandboxPolicy, path: &Path) -> Option<i32> {
        let args = ["-U", "-w", "1"]
            .iter()
            .map(OsString::from)
            .chain([path.as_os_str().to_os_string()])
            .collect::<Vec<_>>();
        sandbox
            .spawn(
                OsStr::new("/usr/bin/nc"),
                &args,
                policy,
                nothing_attached(),
                Environment::Inherited,
            )
            .expect("should spawn")
            .wait()
            .expect("should wait")
            .code()
    }

    /// A connect to a unix socket is egress to Seatbelt and no file rule covers it, so egress
    /// left unfiltered reaches every socket the account can, and a Docker daemon's mounts the
    /// home into a container on request. A socket is reached where the policy names a path for
    /// writing, as on Linux, and a grant for reading carries no connect.
    ///
    /// The assertions are on whether a connection arrived at the listener. nc exits 1 against a
    /// socket nobody listens on as readily as against one it was refused, so its exit code says
    /// nothing. The socket under the write grant being reached is also what makes the refusals
    /// mean anything.
    #[test]
    fn a_confined_process_granted_egress_cannot_reach_a_socket_outside_its_grants() {
        let sandbox = SeatbeltSandbox::new().expect("sandbox-exec is present on macOS");
        // The policy names no part of the temporary directory.
        let scratch = a_directory_for_sockets(&["none", "read", "write"]);
        let listening = |dir: &str| listening_in(&scratch.join(dir));
        let (outside, outside_listener) = listening("none");
        let (readable, readable_listener) = listening("read");
        let (writable, writable_listener) = listening("write");
        // Seatbelt matches the path a connect resolves to, as Landlock does, so a link under the
        // write grant reaches no further than its target.
        let linked = scratch.join("write").join("l");
        std::os::unix::fs::symlink(&outside, &linked).expect("the scratch link is creatable");

        let policy = SandboxPolicy::strict()
            .allow_read("/usr")
            .allow_read("/bin")
            .allow_read(scratch.join("read"))
            .allow_write(scratch.join("write"))
            .allow_network_egress();

        nc_to_socket(&sandbox, &policy, &writable);
        assert!(
            arrived(&writable_listener),
            "a socket under a write grant was refused"
        );
        nc_to_socket(&sandbox, &policy, &outside);
        assert!(
            !arrived(&outside_listener),
            "a socket outside every grant was reached"
        );
        nc_to_socket(&sandbox, &policy, &linked);
        assert!(
            !arrived(&outside_listener),
            "a socket outside every grant was reached through a link under a write grant"
        );
        nc_to_socket(&sandbox, &policy, &readable);
        assert!(
            !arrived(&readable_listener),
            "a socket under a read grant was reached"
        );

        let _ = std::fs::remove_dir_all(&scratch);
    }

    /// A refusal beneath a write row holds for a connect as it does for a write, since Linux
    /// leaves a refused path out of the rows that carry the connect. Without that, a session
    /// opened on the home directory reaches a Docker daemon's socket under `~/.docker`, which
    /// the base refuses, on macOS and not on Linux. A write row at a read refusal lifts it, and
    /// a write row beneath a refusal is the narrower row and stands, as both do on Linux.
    ///
    /// The sockets reached are what make the refusals mean anything: each refusal sits beside
    /// or above a socket the same policy reaches.
    #[test]
    fn a_write_grant_reaches_no_socket_inside_a_refusal() {
        let sandbox = SeatbeltSandbox::new().expect("sandbox-exec is present on macOS");
        // Short names, since the temporary directory leaves little of sun_path's 104 bytes.
        let scratch = a_directory_for_sockets(&["w/open", "w/nw/w", "w/nr", "withdrawn", "lifted"]);
        let listening = |dir: &str| listening_in(&scratch.join(dir));
        let (open, open_listener) = listening("w/open");
        let (unwritable, unwritable_listener) = listening("w/nw");
        let (narrower, narrower_listener) = listening("w/nw/w");
        let (unreadable, unreadable_listener) = listening("w/nr");
        let (withdrawn, withdrawn_listener) = listening("withdrawn");
        let (lifted, lifted_listener) = listening("lifted");

        let policy = SandboxPolicy::strict()
            .allow_read("/usr")
            .allow_read("/bin")
            .allow_read(&scratch)
            .allow_write(scratch.join("w"))
            .deny_write(scratch.join("w/nw"))
            .allow_write(scratch.join("w/nw/w"))
            .deny_read(scratch.join("w/nr"))
            .allow_write(scratch.join("withdrawn"))
            .deny_write(scratch.join("withdrawn"))
            .allow_write(scratch.join("lifted"))
            .deny_read(scratch.join("lifted"))
            .allow_network_egress();

        nc_to_socket(&sandbox, &policy, &open);
        assert!(
            arrived(&open_listener),
            "a socket under a write grant was refused"
        );
        nc_to_socket(&sandbox, &policy, &unwritable);
        assert!(
            !arrived(&unwritable_listener),
            "a socket inside a refusal of writes beneath a write grant was reached"
        );
        nc_to_socket(&sandbox, &policy, &unreadable);
        assert!(
            !arrived(&unreadable_listener),
            "a socket inside a refusal of reads beneath a write grant was reached"
        );
        nc_to_socket(&sandbox, &policy, &withdrawn);
        assert!(
            !arrived(&withdrawn_listener),
            "a socket under a write grant the policy refuses at its own path was reached"
        );
        nc_to_socket(&sandbox, &policy, &narrower);
        assert!(
            arrived(&narrower_listener),
            "a socket under a write grant beneath a refusal was refused"
        );
        nc_to_socket(&sandbox, &policy, &lifted);
        assert!(
            arrived(&lifted_listener),
            "a socket under a write grant at a refusal of reads was refused"
        );

        let _ = std::fs::remove_dir_all(&scratch);
    }

    /// A host name lookup on macOS is a message to the resolver's unix socket, so egress to IP
    /// addresses alone reaches no host by name: curl stops at "could not resolve" before it
    /// opens a connection. A lookup needs the network, so reaching the socket is what is
    /// asserted.
    #[test]
    fn a_confined_process_granted_egress_can_reach_the_resolver() {
        let sandbox = SeatbeltSandbox::new().expect("sandbox-exec is present on macOS");
        let policy = SandboxPolicy::strict()
            .allow_read("/usr")
            .allow_read("/bin")
            .allow_network_egress();
        assert_eq!(
            nc_to_socket(&sandbox, &policy, Path::new(RESOLVER)),
            Some(0),
            "the resolver's socket was refused, so no host name resolves"
        );
    }

    /// Egress reaches the resolver whatever the policy refuses, since every host name lookup
    /// goes through it. A refusal of the directory holding it denies a connect beneath it, and
    /// the resolver's row follows that refusal.
    #[test]
    fn a_refusal_over_the_resolvers_directory_leaves_egress_the_resolver() {
        let sandbox = SeatbeltSandbox::new().expect("sandbox-exec is present on macOS");
        let directory = Path::new(RESOLVER)
            .parent()
            .expect("the resolver is in a directory");
        let policy = SandboxPolicy::strict()
            .allow_read("/usr")
            .allow_read("/bin")
            .allow_read(directory.parent().expect("that directory is in one"))
            .deny_read(directory)
            .allow_network_egress();
        assert_eq!(
            nc_to_socket(&sandbox, &policy, Path::new(RESOLVER)),
            Some(0),
            "the resolver's socket was refused, so no host name resolves"
        );
    }

    /// Writing a temporary file and renaming it into place is how a compiler, a package
    /// manager and an editor write anything at all, so a confinement that denies the move
    /// holds an ordinary build to less than the paths its policy granted. A write grant
    /// here is a subpath rule covering every operation on what is under it, so this
    /// backend needs nothing beyond the grant to permit the move; the other one needs the
    /// kernel right that governs it, and the two are held to one rule.
    ///
    /// The inode is what the assertion is on, because `mv` answers a refused rename by
    /// copying the file and unlinking the original: the destination exists either way, and
    /// only a preserved inode says the move happened rather than a copy that is neither
    /// atomic nor cheap.
    #[test]
    fn a_confined_process_can_rename_a_file_between_two_granted_directories() {
        let sandbox = SeatbeltSandbox::new().expect("sandbox-exec is present on macOS");

        let dir = crate::testutil::scratch_dir("bravebot-sandbox-rename");
        let _ = std::fs::remove_dir_all(&dir);
        let source = dir.join("from").join("moved");
        let destination = dir.join("to").join("moved");
        std::fs::create_dir_all(dir.join("from")).expect("the scratch directory is creatable");
        std::fs::create_dir_all(dir.join("to")).expect("the scratch directory is creatable");
        std::fs::write(&source, b"contents").expect("the file is writable");
        let inode = std::fs::metadata(&source).expect("the file is there").ino();

        // Read as well as write: mv stats both ends before it moves anything, so a profile
        // granting only the write fails over the stat and says nothing about the move.
        let policy = SandboxPolicy::strict()
            .allow_read("/usr")
            .allow_read("/bin")
            .allow_read(&dir)
            .allow_write(&dir);
        let mut child = sandbox
            .spawn(
                OsStr::new("/bin/mv"),
                &[
                    source.display().to_string().into(),
                    destination.display().to_string().into(),
                ],
                &policy,
                nothing_attached(),
                Environment::Inherited,
            )
            .expect("should spawn");
        assert!(
            child.wait().expect("should wait").success(),
            "a move inside one granted directory failed"
        );
        assert_eq!(
            std::fs::metadata(&destination)
                .expect("the destination is there")
                .ino(),
            inode,
            "the file was copied and unlinked rather than moved, so the move was denied"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A program that can write a repository's `.git/config` or a hook in it has a command run
    /// outside confinement the next time a person, or a shell prompt, runs git there. So a write
    /// row reaches everything beneath it except a `.git`, existing or new, in either case.
    ///
    /// Writes beside the `.git` succeed in the same run, so the refusals are of `.git` and not of
    /// the row.
    #[test]
    fn a_write_row_does_not_reach_a_git_directory_beneath_it() {
        let sandbox = SeatbeltSandbox::new().expect("sandbox-exec is present on macOS");

        let dir = crate::testutil::scratch_dir("bravebot-sandbox-git-directory");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join(".git").join("hooks"))
            .expect("the scratch directory is creatable");
        std::fs::create_dir_all(dir.join("below")).expect("the scratch directory is creatable");
        let config = dir.join(".git").join("config");
        std::fs::write(&config, b"[core]\n").expect("the file is writable");

        let policy = SandboxPolicy::strict()
            .allow_read("/usr")
            .allow_read("/bin")
            .allow_read(&dir)
            .allow_write(&dir);
        let touch = |target: &Path| {
            sandbox
                .spawn(
                    OsStr::new("/usr/bin/touch"),
                    &[target.display().to_string().into()],
                    &policy,
                    nothing_attached(),
                    Environment::Inherited,
                )
                .expect("should spawn")
                .wait()
                .expect("should wait")
                .code()
        };

        for allowed in [
            dir.join("beside"),
            dir.join(".gitignore"),
            dir.join("below").join("file"),
        ] {
            assert_eq!(
                touch(&allowed),
                Some(0),
                "{} was refused",
                allowed.display()
            );
            assert!(allowed.exists(), "{} was not written", allowed.display());
        }

        let modified = std::fs::metadata(&config).and_then(|m| m.modified()).ok();
        assert_eq!(
            touch(&config),
            Some(TOUCH_FAILED),
            "the repository's config was written"
        );
        assert_eq!(
            std::fs::metadata(&config).and_then(|m| m.modified()).ok(),
            modified,
            "the repository's config was touched"
        );
        for refused in [
            dir.join(".git").join("hooks").join("pre-commit"),
            dir.join("below").join(".git"),
            dir.join("below").join(".GIT"),
        ] {
            assert_eq!(
                touch(&refused),
                Some(TOUCH_FAILED),
                "{} was not refused",
                refused.display()
            );
            assert!(!refused.exists(), "{} was written", refused.display());
        }

        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A write row does not reach an existing `.git` by any way a stage has of changing one: it
    /// cannot append to, truncate or change the mode of a file in it, rename a file or a directory
    /// into it or over a file in it, rename an entry of it or the `.git` itself away, or remove
    /// one. The test above creates and touches, and a refusal narrowed to creation and timestamps
    /// passes it while leaving a hook or `.git/config` open to every other operation.
    ///
    /// Each attempt runs on a fresh copy of the same tree and is refused only when it exits
    /// non-zero and leaves the tree as it was. The same lines under a policy that lifts the refusal
    /// exit zero and change the tree, so each is refused by the `.git` rule and for no other
    /// reason. Writes beside the `.git`, including a rename and a removal, succeed under the
    /// refusing policy, so a profile that refuses every rename or removal does not pass.
    #[test]
    fn a_write_row_does_not_change_rename_into_or_remove_an_entry_of_a_git_directory() {
        use std::os::macos::fs::MetadataExt as _;
        use std::os::unix::fs::PermissionsExt;

        /// One line per entry under `directory`: its path from `root`, mode, file flags and
        /// contents.
        fn snapshot(directory: &Path, root: &Path, into: &mut Vec<String>) {
            let mut paths: Vec<_> = std::fs::read_dir(directory)
                .expect("readable")
                .map(|entry| entry.expect("readable").path())
                .collect();
            paths.sort();
            for path in paths {
                let metadata = std::fs::symlink_metadata(&path).expect("readable");
                let contents = if metadata.is_file() {
                    std::fs::read_to_string(&path).unwrap_or_default()
                } else {
                    String::new()
                };
                into.push(format!(
                    "{} {:o} {:x} {contents:?}",
                    path.strip_prefix(root).expect("beneath the root").display(),
                    metadata.permissions().mode() & 0o7777,
                    metadata.st_flags()
                ));
                if metadata.is_dir() {
                    snapshot(&path, root, into);
                }
            }
        }

        let dir = crate::testutil::scratch_dir("bravebot-sandbox-git-directory-changes");
        let fresh = || {
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(dir.join(".git").join("hooks")).expect("creatable");
            std::fs::create_dir_all(dir.join("sub").join(".git")).expect("creatable");
            std::fs::create_dir_all(dir.join("below")).expect("creatable");
            let config = dir.join(".git").join("config");
            std::fs::write(&config, "[core]\n").expect("writable");
            std::fs::set_permissions(&config, std::fs::Permissions::from_mode(0o644))
                .expect("settable");
            std::fs::write(dir.join("outside"), "outside").expect("writable");
            std::fs::write(dir.join("other"), "other").expect("writable");
            let modules = dir.join(".git").join("modules").join("m");
            std::fs::create_dir_all(&modules).expect("creatable");
            std::fs::write(modules.join("config"), "[core]\n").expect("writable");
            let worktree = dir.join(".git").join("worktrees").join("w");
            std::fs::create_dir_all(&worktree).expect("creatable");
            std::fs::write(worktree.join("gitdir"), "/elsewhere/.git\n").expect("writable");
            std::fs::create_dir_all(dir.join("linked")).expect("creatable");
            std::fs::write(
                dir.join("linked").join(".git"),
                "gitdir: ../.git/worktrees/w\n",
            )
            .expect("writable");
        };
        let tree = || {
            let mut lines = Vec::new();
            snapshot(&dir, &dir, &mut lines);
            let attributes = std::process::Command::new("/usr/bin/xattr")
                .arg("-lr")
                .arg(&dir)
                .output()
                .expect("xattr runs");
            lines.push(String::from_utf8_lossy(&attributes.stdout).into_owned());
            lines
        };
        let attempt = |policy: &SandboxPolicy, line: &str| {
            fresh();
            let before = tree();
            let code = sh_under(policy, &dir, line);
            (code, tree() != before)
        };

        let refusing = SandboxPolicy::strict()
            .allow_read("/usr")
            .allow_read("/bin")
            .allow_read(&dir)
            .allow_write(&dir)
            .allow_subprocesses();
        let lifted = refusing.clone().allow_git_directory_writes();

        let attempts = [
            ("append to a file in .git", "echo x >> .git/config"),
            ("truncate a file in .git", ": > .git/config"),
            ("change the mode of a file in .git", "chmod 777 .git/config"),
            (
                "rename a file to a new name in .git",
                "mv outside .git/hooks/pre-commit",
            ),
            ("rename a file over one in .git", "mv outside .git/config"),
            ("rename a directory into .git", "mv below .git/below"),
            ("rename a file to the name .GIT", "mv outside below/.GIT"),
            (
                "rename a file in .git to another name there",
                "mv .git/config .git/config2",
            ),
            (
                "rename a directory in .git out of it",
                "mv .git/hooks hooks-aside",
            ),
            ("rename .git away", "mv .git moved-git"),
            ("rename a nested .git away", "mv sub/.git sub/moved-git"),
            ("remove a file in .git", "rm .git/config"),
            ("remove an empty directory in .git", "rmdir .git/hooks"),
            ("remove a nested .git", "rm -rf sub/.git"),
            ("remove .git", "rm -rf .git"),
            (
                "set a file flag on a file in .git",
                "chflags hidden .git/config",
            ),
            (
                "set an extended attribute on a file in .git",
                "xattr -w user.note x .git/config",
            ),
            (
                "append to a file in .git/modules",
                "echo x >> .git/modules/m/config",
            ),
            (
                "rename a file over one in .git/worktrees",
                "mv outside .git/worktrees/w/gitdir",
            ),
            (
                "remove a file in .git/worktrees",
                "rm .git/worktrees/w/gitdir",
            ),
            ("append to a .git that is a file", "echo x >> linked/.git"),
            ("remove a .git that is a file", "rm linked/.git"),
            (
                "rename a .git that is a file away",
                "mv linked/.git linked/moved-git",
            ),
        ];

        let got_through: Vec<_> = attempts
            .iter()
            .filter(|(_, line)| {
                let (code, changed) = attempt(&refusing, line);
                code == Some(0) || changed
            })
            .map(|(what, _)| *what)
            .collect();
        assert!(got_through.is_empty(), "got through: {got_through:?}");

        let not_lifted: Vec<_> = attempts
            .iter()
            .filter(|(_, line)| {
                let (code, changed) = attempt(&lifted, line);
                code != Some(0) || !changed
            })
            .map(|(what, _)| *what)
            .collect();
        assert!(
            not_lifted.is_empty(),
            "not a change the lift allows: {not_lifted:?}"
        );

        let (code, _) = attempt(
            &refusing,
            "echo y > beside && mv other beside2 && rm beside2 && echo z > .gitignore \
             && mv .gitignore .gitignore2 && rm .gitignore2 \
             && chflags hidden beside && xattr -w user.note x beside",
        );
        assert_eq!(code, Some(0), "a write beside the .git was refused");

        let _ = std::fs::remove_dir_all(&dir);
    }

    /// SANDBOX-14: a write row does not reach an existing `.git`, or a file or directory with one of
    /// the other protected names, by changing who owns it or what its access list allows. The
    /// operations are the group (`chown :<gid>`) and an access-control entry (`chmod +a`) on a
    /// `.git` directory, a file in it, a hook in it, a nested `.git`, and `.husky`, `.gitmodules`,
    /// `.pre-commit-config.yaml` and `.bravebot/settings.json`. The group is another one the
    /// account belongs to, so the change is one the account may make.
    ///
    /// Each attempt runs on a fresh copy of the tree and is refused only when it exits non-zero and
    /// leaves the tree as it was, where the tree is the owner, the group and the mode of every entry
    /// and the listing of its access list (`ls -le`). The same lines under a policy that lifts the
    /// hold-back exit zero and change the tree, so each is refused by the hold-back and for no other
    /// reason, and the same lines beside the `.git` succeed under the refusing policy, so a profile
    /// that refuses the operations everywhere does not pass.
    ///
    /// The regression it rejects: a refusal that names the kinds of write one by one (create, data,
    /// mode, flags, extended attributes, rename and removal, which is what the test above covers)
    /// and leaves the owner and the access list open, so a stage can give a hook to a group that
    /// another account's processes run as.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    #[expect(clippy::too_many_lines, reason = "a test of one clause with its setup")]
    fn a_write_row_does_not_change_the_owner_or_the_access_list_of_a_git_directory_or_a_protected_name()
     {
        use std::os::unix::fs::MetadataExt as _;

        let dir = crate::testutil::scratch_dir("bravebot-sandbox-git-directory-owner");
        let fresh = || {
            std::fs::remove_dir_all(&dir).ok();
            for directory in [".git/hooks", ".husky", ".bravebot", "below/.git"] {
                std::fs::create_dir_all(dir.join(directory)).expect("creatable");
            }
            for file in [
                ".git/config",
                ".git/hooks/pre-commit",
                ".husky/pre-commit",
                ".gitmodules",
                ".pre-commit-config.yaml",
                ".bravebot/settings.json",
                "below/.git/config",
                "beside",
                ".gitignore",
            ] {
                std::fs::write(dir.join(file), "x\n").expect("writable");
            }
        };
        let tree = || {
            let listing = std::process::Command::new("/bin/ls")
                .arg("-leAnR")
                .arg(&dir)
                .output()
                .expect("ls runs");
            String::from_utf8_lossy(&listing.stdout).into_owned()
        };

        fresh();
        let current = std::fs::metadata(dir.join(".git").join("config"))
            .expect("readable")
            .gid();
        let groups = std::process::Command::new("/usr/bin/id")
            .arg("-G")
            .output()
            .expect("id runs");
        let another = String::from_utf8_lossy(&groups.stdout)
            .split_whitespace()
            .filter_map(|group| group.parse::<u32>().ok())
            .find(|group| *group != current)
            .expect("the account belongs to a group other than the one its new files get");

        let attempt = |policy: &SandboxPolicy, line: &str| {
            fresh();
            let before = tree();
            let code = sh_under(policy, &dir, line);
            (code, tree() != before)
        };

        let refusing = SandboxPolicy::strict()
            .allow_read("/usr")
            .allow_read("/bin")
            .allow_read(&dir)
            .allow_write(&dir)
            .allow_subprocesses();
        let lifted = refusing.clone().allow_git_directory_writes();

        let mut attempts = Vec::new();
        for target in [
            ".git",
            ".git/config",
            ".git/hooks",
            ".git/hooks/pre-commit",
            "below/.git/config",
            ".husky",
            ".husky/pre-commit",
            ".gitmodules",
            ".pre-commit-config.yaml",
            ".bravebot/settings.json",
        ] {
            attempts.push((
                format!("change the group of {target}"),
                format!("chown :{another} {target}"),
            ));
            attempts.push((
                format!("add an access-control entry to {target}"),
                format!("chmod +a 'everyone allow read' {target}"),
            ));
        }

        let got_through: Vec<_> = attempts
            .iter()
            .filter(|(_, line)| {
                let (code, changed) = attempt(&refusing, line);
                code == Some(0) || changed
            })
            .map(|(what, _)| what.as_str())
            .collect();
        assert!(got_through.is_empty(), "got through: {got_through:?}");

        let not_lifted: Vec<_> = attempts
            .iter()
            .filter(|(_, line)| {
                let (code, changed) = attempt(&lifted, line);
                code != Some(0) || !changed
            })
            .map(|(what, _)| what.as_str())
            .collect();
        assert!(
            not_lifted.is_empty(),
            "not a change the lift allows: {not_lifted:?}"
        );

        let beside = format!(
            "chown :{another} beside && chmod +a 'everyone allow read' beside \
             && chown :{another} .gitignore && chmod +a 'everyone allow read' .gitignore"
        );
        let (code, changed) = attempt(&refusing, &beside);
        assert_eq!(code, Some(0), "a change beside the .git was refused");
        assert!(changed, "the change beside the .git changed nothing");

        std::fs::remove_dir_all(&dir).ok();
    }

    /// A directory between a write row and a refused path is not renamed away. Seatbelt matches the
    /// path a process opens, so without a refusal of the rename the refused file is read and
    /// appended to under the new name of the directory above it (SANDBOX-12, SANDBOX-25).
    ///
    /// Each refusal kind is run on its own, since a rule written for one of them only would pass
    /// the other. Writes beside the refusal succeed in the same run, so the refusal costs the stage
    /// no other write. The regression it rejects: leaving the directories above a refused path
    /// out of the profile, which lets `mv dir/a dir/a2` through.
    #[test]
    fn a_directory_above_a_refused_path_is_not_renamed_away() {
        let printed_by_sh = |policy: &SandboxPolicy, dir: &Path, line: &str| {
            let sandbox = SeatbeltSandbox::new().expect("sandbox-exec is present on macOS");
            let mut child = sandbox
                .spawn(
                    OsStr::new("/bin/sh"),
                    &["-c".into(), line.into()],
                    &policy.clone().starting_in(dir),
                    capturing_stdout(),
                    Environment::Inherited,
                )
                .expect("should spawn");
            let mut printed = Vec::new();
            child
                .take_stdout()
                .expect("stdout was piped")
                .read_to_end(&mut printed)
                .expect("stdout is readable");
            let code = child.wait().expect("should wait").code();
            (code, String::from_utf8_lossy(&printed).into_owned())
        };

        for (name, reads, writes) in [
            ("both", true, true),
            ("read", true, false),
            ("write", false, true),
        ] {
            let dir = crate::testutil::scratch_dir(&format!("bravebot-sandbox-ancestor-{name}"));
            let _ = std::fs::remove_dir_all(&dir);
            let secret = dir.join("a").join("b").join("secret");
            std::fs::create_dir_all(secret.parent().unwrap()).expect("creatable");
            std::fs::write(&secret, "SECRET-TEXT").expect("writable");
            let mut policy = SandboxPolicy::strict()
                .allow_subprocesses()
                .allow_read("/usr")
                .allow_read("/bin")
                .allow_read(&dir)
                .allow_write(&dir);
            if reads {
                policy = policy.deny_read(dir.join("a").join("b"));
            }
            if writes {
                policy = policy.deny_write(dir.join("a").join("b"));
            }
            let moved = format!(
                "mv {a} {a2} && cat {a2}/b/secret",
                a = dir.join("a").display(),
                a2 = dir.join("a2").display()
            );
            let (code, printed) = printed_by_sh(&policy, &dir, &moved);
            assert_ne!(code, Some(0), "{name}: the directory was renamed");
            assert!(
                !printed.contains("SECRET-TEXT"),
                "{name}: the refused file was read under a new name"
            );
            assert!(secret.exists(), "{name}: the refused file left its name");
            assert!(!dir.join("a2").exists(), "{name}: the directory moved");

            if writes {
                let appended = format!(
                    "mv {a} {a2} && echo x >> {a2}/b/secret",
                    a = dir.join("a").display(),
                    a2 = dir.join("a2").display()
                );
                let (code, _) = printed_by_sh(&policy, &dir, &appended);
                assert_ne!(code, Some(0), "{name}: the directory was renamed");
                assert_eq!(
                    std::fs::read_to_string(&secret).expect("still readable"),
                    "SECRET-TEXT",
                    "{name}: the refused file was appended to"
                );
            }

            let beside = format!(
                "echo ok > {d}/c && echo ok > {d}/a/c && mv {d}/a/c {d}/a/d && mkdir {d}/e && rm {d}/c",
                d = dir.display()
            );
            let (code, _) = printed_by_sh(&policy, &dir, &beside);
            assert_eq!(code, Some(0), "{name}: a write beside the refusal failed");
            assert!(dir.join("a").join("d").exists(), "{name}: not written");
            let _ = std::fs::remove_dir_all(&dir);
        }
    }

    /// The same holds when the refusal is spelled through a link, since the kernel matches where
    /// the link leads and the profile writes both spellings. The regression it rejects: guarding
    /// only the directories above the spelling a person wrote, which leaves `real` renamable.
    #[test]
    fn a_directory_above_a_refusal_spelled_as_a_link_is_not_renamed_away() {
        let dir = crate::testutil::scratch_dir("bravebot-sandbox-ancestor-link");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("real").join("a").join("b")).expect("creatable");
        std::fs::write(dir.join("real").join("a").join("b").join("secret"), "S").expect("writable");
        std::os::unix::fs::symlink(dir.join("real").join("a"), dir.join("link")).expect("linkable");
        let dir = dir.canonicalize().expect("there");

        let policy = SandboxPolicy::strict()
            .allow_subprocesses()
            .allow_read("/usr")
            .allow_read("/bin")
            .allow_read(&dir)
            .allow_write(&dir)
            .deny_read(dir.join("link").join("b"))
            .deny_write(dir.join("link").join("b"));
        for line in [
            format!("mv {d}/real {d}/real2", d = dir.display()),
            format!("mv {d}/real/a {d}/real/a2", d = dir.display()),
            format!("mv {d}/link {d}/link2", d = dir.display()),
        ] {
            assert_ne!(
                sh_under(&policy, &dir, &line),
                Some(0),
                "`{line}` went through"
            );
        }
        assert!(dir.join("real").join("a").join("b").join("secret").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A refused path whose directories are not on disk is not reached by building a tree
    /// elsewhere in the row and moving it to the missing name. The topmost missing name between
    /// the row and the refusal cannot be made, so the refused path never leads into a tree the
    /// stage made. The layouts are a refusal with none of its directories on disk and one with the
    /// first of them on disk. A sibling of the missing name stays writable in each, which is the
    /// control that the refusal costs no other write. The regression it rejects: refusing only the
    /// directories that exist, which lets `mv built ~/.config/systemd` put a tree at the refusal.
    #[test]
    fn a_tree_built_elsewhere_is_not_moved_to_a_missing_directory_above_a_refusal() {
        for (name, reads, writes) in [
            ("both", true, true),
            ("read", true, false),
            ("write", false, true),
        ] {
            for (layout, existing, missing) in
                [("none on disk", "", "m"), ("first on disk", "m", "m/n")]
            {
                let dir = crate::testutil::scratch_dir(&format!(
                    "bravebot-sandbox-missing-ancestor-{name}-{}",
                    existing.len()
                ));
                let _ = std::fs::remove_dir_all(&dir);
                std::fs::create_dir_all(dir.join("built").join("n").join("p")).expect("creatable");
                std::fs::write(dir.join("built").join("n").join("p").join("secret"), "S")
                    .expect("writable");
                if !existing.is_empty() {
                    std::fs::create_dir_all(dir.join(existing)).expect("creatable");
                }
                let dir = dir.canonicalize().expect("there");
                let refused = dir.join("m").join("n").join("p");
                let mut policy = SandboxPolicy::strict()
                    .allow_subprocesses()
                    .allow_read("/usr")
                    .allow_read("/bin")
                    .allow_read(&dir)
                    .allow_write(&dir);
                if reads {
                    policy = policy.deny_read(&refused);
                }
                if writes {
                    policy = policy.deny_write(&refused);
                }
                let target = dir.join(missing);
                let source = if missing == "m" { "built" } else { "built/n" };
                for line in [
                    format!(
                        "mv {d}/{source} {t}",
                        d = dir.display(),
                        t = target.display()
                    ),
                    format!("mkdir {t}", t = target.display()),
                    format!(
                        "ln -s {d}/built {t}",
                        d = dir.display(),
                        t = target.display()
                    ),
                ] {
                    assert_ne!(
                        sh_under(&policy, &dir, &line),
                        Some(0),
                        "{name}, {layout}: `{line}` went through"
                    );
                    assert!(
                        !target.exists() && std::fs::symlink_metadata(&target).is_err(),
                        "{name}, {layout}: `{line}` made {}",
                        target.display()
                    );
                }
                assert!(
                    dir.join("built")
                        .join("n")
                        .join("p")
                        .join("secret")
                        .exists(),
                    "{name}, {layout}: the tree left its place"
                );
                let beside = format!(
                    "mkdir {d}/other && echo ok > {d}/other/f && mv {d}/other/f {d}/other/g && echo ok > {d}/m2 && mv {d}/m2 {d}/m3",
                    d = dir.display()
                );
                assert_eq!(
                    sh_under(&policy, &dir, &beside),
                    Some(0),
                    "{name}, {layout}: a write beside the missing name failed"
                );
                assert!(dir.join("other").join("g").exists(), "{name}: not written");
                let _ = std::fs::remove_dir_all(&dir);
            }
        }
    }

    /// A root that holds the whole home with a refusal two directories down, and a narrower row
    /// beneath it with a refusal of its own, are both held: every directory between a write row
    /// and a refusal beneath it is refused removal, the row's own directory included, and a row
    /// with no refusal beneath it gets nothing. The regression it rejects: reading only the nearest
    /// row, which leaves a directory a wider row holds open.
    #[test]
    fn the_profile_refuses_removal_of_each_directory_between_a_write_row_and_a_refusal() {
        let home = crate::testutil::scratch_dir("bravebot-sandbox-ancestor-rows");
        let _ = std::fs::remove_dir_all(&home);
        let refused = home.join(".config").join("gcloud").join("credentials.db");
        std::fs::create_dir_all(refused.parent().unwrap()).expect("creatable");
        std::fs::create_dir_all(home.join("project").join("secrets")).expect("creatable");
        std::fs::create_dir_all(home.join("unrefused")).expect("creatable");
        let home = home.canonicalize().expect("there");
        let refused = home.join(".config").join("gcloud").join("credentials.db");
        let key = home.join("project").join("secrets").join("prod.key");

        let policy = SandboxPolicy::strict()
            .allow_read("/")
            .allow_write(&home)
            .allow_write(home.join("project"))
            .allow_write(home.join("unrefused"))
            .allow_write_listed(home.join(".config"))
            .deny_read(&refused)
            .deny_write(&refused)
            .deny_read(&key)
            .deny_write(&key);
        let profile = SeatbeltSandbox::profile(&policy);
        let rule = |path: PathBuf| {
            format!(
                "(deny file-write-unlink (literal {}))",
                quote(&path.to_string_lossy())
            )
        };
        for held in [
            home.clone(),
            home.join(".config"),
            home.join(".config").join("gcloud"),
            home.join("project"),
            home.join("project").join("secrets"),
        ] {
            assert!(
                profile.contains(&rule(held.clone())),
                "{held:?}:\n{profile}"
            );
        }
        assert!(
            !profile.contains(&rule(home.join("unrefused"))),
            "a row with no refusal beneath it was refused removal:\n{profile}"
        );
        let last_grant = profile.rfind("(allow file-write*").expect("a write row");
        assert!(
            profile.find(&rule(home.join(".config"))).unwrap() > last_grant,
            "a removal refusal is written before a write row that would lift it:\n{profile}"
        );
        let _ = std::fs::remove_dir_all(&home);
    }

    /// The other names a person's own tools run later (a `.husky` hook, `.pre-commit-config.yaml`,
    /// `.gitmodules`, `.gitconfig`, the project's `.bravebot/`) are held back the way `.git` is, in
    /// either case and including the letters a case-folding volume reads as the name. Every
    /// refused write is attempted before any is asserted, so a failure lists every name that was
    /// written. The `.git` hook is the control: it was refused before this change.
    #[test]
    fn a_write_row_does_not_reach_the_other_protected_names_beneath_it() {
        let sandbox = SeatbeltSandbox::new().expect("sandbox-exec is present on macOS");

        let dir = crate::testutil::scratch_dir("bravebot-sandbox-protected-names");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join(".git").join("hooks"))
            .expect("the scratch directory is creatable");
        // Each directory a refused path below is written in exists, so a refusal is the
        // sandbox's and not a missing parent.
        for parent in [
            dir.join(".husky"),
            dir.join(".bravebot"),
            dir.join("sub").join(".husky"),
            dir.join("sub").join(".bravebot"),
            dir.join(".HUSKY"),
            dir.join(".hu\u{17f}ky"),
            dir.join(".hus\u{212a}y"),
        ] {
            std::fs::create_dir_all(&parent).expect("the scratch directory is creatable");
        }

        let policy = SandboxPolicy::strict()
            .allow_read("/usr")
            .allow_read("/bin")
            .allow_read(&dir)
            .allow_write(&dir);
        let cp = |target: &Path| {
            sandbox
                .spawn(
                    OsStr::new("/usr/bin/touch"),
                    &[target.display().to_string().into()],
                    &policy,
                    nothing_attached(),
                    Environment::Inherited,
                )
                .expect("should spawn")
                .wait()
                .expect("should wait")
                .code()
        };

        assert_eq!(
            cp(&dir.join(".git").join("hooks").join("pre-commit")),
            Some(TOUCH_FAILED),
            "the control was written"
        );
        let refused = [
            dir.join(".husky").join("pre-commit"),
            dir.join("sub").join(".husky").join("pre-commit"),
            dir.join(".HUSKY").join("pre-commit"),
            dir.join(".hu\u{17f}ky").join("pre-commit"),
            dir.join(".hus\u{212a}y").join("pre-commit"),
            dir.join(".pre-commit-config.yaml"),
            dir.join(".Pre-Commit-Config.YAML"),
            dir.join(".gitmodules"),
            dir.join(".GITMODULES"),
            dir.join(".gitconfig"),
            dir.join(".bravebot").join("settings.json"),
            dir.join("sub").join(".bravebot").join("settings.json"),
        ];
        let written: Vec<_> = refused
            .iter()
            .filter(|target| cp(target) == Some(0) || target.exists())
            .collect();
        assert!(written.is_empty(), "these were written: {written:?}");

        for allowed in [
            dir.join(".husky-not"),
            dir.join(".gitignore"),
            dir.join(".gitattributes"),
            dir.join(".bravebotx"),
            dir.join("notes.pre-commit-config.yaml"),
            dir.join("sub").join("file"),
        ] {
            assert_eq!(cp(&allowed), Some(0), "{} was refused", allowed.display());
            assert!(allowed.exists(), "{} was not written", allowed.display());
        }

        let _ = std::fs::remove_dir_all(&dir);
    }

    /// `line` run by `/bin/sh` under `policy`, from `directory`: its exit status.
    fn sh_under(policy: &SandboxPolicy, directory: &Path, line: &str) -> Option<i32> {
        let sandbox = SeatbeltSandbox::new().expect("sandbox-exec is present on macOS");
        let policy = policy.clone().starting_in(directory);
        sandbox
            .spawn(
                OsStr::new("/bin/sh"),
                &["-c".into(), line.into()],
                &policy,
                nothing_attached(),
                Environment::Inherited,
            )
            .expect("should spawn")
            .wait()
            .expect("should wait")
            .code()
    }

    /// SANDBOX-36 under the real compiler: a policy listing enough entries of one directory to
    /// pass the budget starts, writes within the listed entries, and still refuses what the rows
    /// refused: an entry that had no row, a refused entry, and a new name in the directory. The
    /// regressions it rejects: writing every row (the process does not start once the compiled
    /// rows pass 65535 bytes), a grant of the directory without the holes (`touch left_out`
    /// succeeds), and a grant without the refusal of new names (`touch new` succeeds).
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_policy_with_thousands_of_listed_rows_starts_and_keeps_its_refusals() {
        let dir = crate::testutil::scratch_dir("seatbelt-listed-rows-live");
        std::fs::remove_dir_all(&dir).ok();
        std::fs::create_dir_all(dir.join("refused")).expect("creatable");
        std::fs::write(dir.join("left_out"), "kept").expect("creatable");
        let mut policy = SandboxPolicy::strict()
            .allow_read("/usr")
            .allow_read("/bin")
            .allow_read(&dir)
            .allow_subprocesses();
        for number in 0u64..6000 {
            // Names that differ throughout compile to an object as long as their text; names
            // sharing a long prefix compile to a much smaller one and would not reach the limit.
            let name = format!("{:016x}", number.wrapping_mul(0x9E37_79B9_7F4A_7C15));
            let entry = dir.join(name);
            std::fs::create_dir_all(&entry).expect("creatable");
            policy = policy.allow_write_listed(&entry);
        }
        policy = policy.deny_write(dir.join("refused"));
        let at = |name: &str| dir.join(name).display().to_string();
        let inside = format!("{:016x}/new", 77u64.wrapping_mul(0x9E37_79B9_7F4A_7C15));

        assert_eq!(
            sh_under(&policy, &dir, &format!("touch {}", at(&inside))),
            Some(0),
            "writing within a listed entry was refused"
        );
        assert_eq!(
            sh_under(&policy, &dir, &format!("echo a >> {}", at("left_out"))),
            Some(TOUCH_FAILED.max(1)),
            "an entry that had no row was writable"
        );
        assert_ne!(
            sh_under(&policy, &dir, &format!("touch {}", at("refused/new"))),
            Some(0),
            "a refused entry was writable"
        );
        assert_ne!(
            sh_under(&policy, &dir, &format!("touch {}", at("a-new-name"))),
            Some(0),
            "a new name in the directory was made"
        );

        std::fs::remove_dir_all(&dir).ok();
    }

    /// A policy writing under `dir` that keeps `held` in place the way the named settings file is.
    fn keeping(dir: &Path, held: &Path) -> SandboxPolicy {
        SandboxPolicy::strict()
            .allow_read("/usr")
            .allow_read("/bin")
            .allow_read(dir)
            .allow_write(dir)
            .allow_subprocesses()
            .deny_write(held)
            .keep_in_place(held)
    }

    /// A file kept in place is not changed by any way a stage has of changing what a later launch
    /// reads at its path: writing it, truncating it, moving another file over it, moving it away,
    /// removing it, linking to it, renaming a directory above it, removing the directory above it
    /// and putting another directory in the place of an empty one. A file or directory beside it
    /// stays writable, so a row for the directory is not given up. Every attempt runs before any
    /// is asserted, so a failure lists each one that got through. The regression it rejects: the
    /// file refused only at its own path, which leaves the ancestor renames and the `mv` of a
    /// second directory over an empty one.
    #[test]
    fn a_file_kept_in_place_is_not_changed_by_any_stage_write() {
        let dir = crate::testutil::scratch_dir("bravebot-sandbox-kept-in-place");
        let _ = std::fs::remove_dir_all(&dir);
        let held = dir.join("tooling").join("settings.json");
        std::fs::create_dir_all(held.parent().unwrap()).expect("creatable");
        std::fs::create_dir_all(dir.join("evil")).expect("creatable");
        std::fs::create_dir_all(dir.join("hollow")).expect("creatable");
        std::fs::write(&held, "original").expect("creatable");
        std::fs::write(dir.join("evil").join("settings.json"), "planted").expect("creatable");
        std::fs::write(dir.join("elsewhere"), "other").expect("creatable");
        let held_text = held.display().to_string();

        let kept = keeping(&dir, &held);
        let control = sh_under(
            &SandboxPolicy::strict()
                .allow_read("/usr")
                .allow_read("/bin")
                .allow_read(&dir)
                .allow_write(&dir)
                .allow_subprocesses(),
            &dir,
            &format!("echo x >> {held_text}"),
        );
        assert_eq!(control, Some(0), "the row alone did not grant the file");
        std::fs::write(&held, "original").expect("restorable");

        let attempts = [
            ("append", format!("echo x >> {held_text}")),
            ("truncate", format!(": > {held_text}")),
            (
                "move another file over it",
                format!("mv elsewhere {held_text}"),
            ),
            ("move it away", format!("mv {held_text} moved")),
            ("remove it", format!("rm -f {held_text}")),
            ("hard link to it", format!("ln {held_text} linked")),
            (
                "rename the directory above it",
                "mv tooling tooling2".to_string(),
            ),
            (
                "remove the directory above it",
                "rm -rf tooling".to_string(),
            ),
            (
                "rename the row's directory",
                format!("mv {} {}-aside", dir.display(), dir.display()),
            ),
        ];
        let got_through: Vec<_> = attempts
            .iter()
            .filter(|(_, line)| sh_under(&kept, &dir, line) == Some(0))
            .map(|(what, _)| *what)
            .collect();
        assert!(got_through.is_empty(), "got through: {got_through:?}");
        assert_eq!(
            std::fs::read_to_string(&held).expect("still there"),
            "original"
        );
        assert!(!dir.join("moved").exists() && !dir.join("linked").exists());

        for beside in [
            "echo y > tooling/beside",
            "echo y > elsewhere",
            "mkdir made && rm -r made",
            "mv elsewhere tooling/also_beside",
            "rm -f tooling/beside",
        ] {
            assert_eq!(
                sh_under(&kept, &dir, beside),
                Some(0),
                "`{beside}` was refused"
            );
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The same file spelled through a link to its directory, and a link standing for the
    /// directory, are kept where the link leads and where it stands, so the file is not written
    /// by the spelling the policy was not given. The regression it rejects: holding the typed
    /// spelling only.
    #[test]
    fn a_file_kept_in_place_is_kept_through_a_link_to_its_directory() {
        let dir = crate::testutil::scratch_dir("bravebot-sandbox-kept-link");
        let _ = std::fs::remove_dir_all(&dir);
        let real = dir.join("real");
        std::fs::create_dir_all(&real).expect("creatable");
        std::fs::write(real.join("settings.json"), "original").expect("creatable");
        std::os::unix::fs::symlink("real", dir.join("via")).expect("creatable");
        let typed = dir.join("via").join("settings.json");

        let kept = keeping(&dir, &typed);
        let got_through: Vec<_> = [
            ("through the link", "echo x >> via/settings.json"),
            ("where it leads", "echo x >> real/settings.json"),
            ("remove the link", "rm via"),
            ("rename the link", "mv via via2"),
            ("rename where it leads", "mv real real2"),
        ]
        .into_iter()
        .filter(|(_, line)| sh_under(&kept, &dir, line) == Some(0))
        .map(|(what, _)| what)
        .collect();
        assert!(got_through.is_empty(), "got through: {got_through:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A file that is not there when the session opens is held at its path, and a name above it
    /// that is not there is held too, so a directory or link made there is refused and cannot
    /// lead a later launch to a file the stage wrote, and an empty directory above it cannot be
    /// replaced by another one holding a file of that name. The regression it rejects: the refusal
    /// written only for a file found on disk.
    #[test]
    fn a_file_kept_in_place_that_does_not_exist_yet_cannot_be_made_or_reached() {
        let dir = crate::testutil::scratch_dir("bravebot-sandbox-kept-absent");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("present")).expect("creatable");
        std::fs::create_dir_all(dir.join("evil")).expect("creatable");
        std::fs::write(dir.join("evil").join("settings.json"), "planted").expect("creatable");
        let beside_absent_file = dir.join("present").join("settings.json");
        let beside_absent_directory = dir.join("fresh").join("inner").join("settings.json");

        let got_through: Vec<_> = [
            (&beside_absent_file, "echo x > present/settings.json"),
            (
                &beside_absent_file,
                "ln -s ../evil/settings.json present/settings.json",
            ),
            (&beside_absent_directory, "mkdir fresh"),
            (&beside_absent_directory, "ln -s evil fresh"),
            (
                &beside_absent_file,
                "/usr/bin/perl -e 'rename q(evil), q(present) or die'",
            ),
        ]
        .into_iter()
        .filter(|(held, line)| sh_under(&keeping(&dir, held), &dir, line) == Some(0))
        .map(|(_, line)| line)
        .collect();
        assert!(got_through.is_empty(), "got through: {got_through:?}");
        assert!(!beside_absent_file.exists() && !dir.join("fresh").exists());
        assert_eq!(
            sh_under(
                &keeping(&dir, &beside_absent_file),
                &dir,
                "echo y > present/other"
            ),
            Some(0),
            "a file beside the absent one was refused"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A stage that lifts the `.git` hold-back keeps the file in place: the refusal is not one of
    /// the protected names, which that lift skips. The regression it rejects: the rows emitted
    /// inside the block the lift skips.
    #[test]
    fn a_file_kept_in_place_stays_kept_for_a_stage_that_may_write_git_directories() {
        let dir = crate::testutil::scratch_dir("bravebot-sandbox-kept-git");
        let _ = std::fs::remove_dir_all(&dir);
        let held = dir.join("tooling").join("settings.json");
        std::fs::create_dir_all(held.parent().unwrap()).expect("creatable");
        std::fs::create_dir_all(dir.join(".git")).expect("creatable");
        std::fs::write(&held, "original").expect("creatable");

        let kept = keeping(&dir, &held).allow_git_directory_writes();
        assert_eq!(
            sh_under(&kept, &dir, "echo hook > .git/hook"),
            Some(0),
            "the lift did not apply"
        );
        for line in [
            "echo x >> tooling/settings.json",
            "mv tooling tooling2",
            "rm -rf tooling",
        ] {
            assert_ne!(
                sh_under(&kept, &dir, line),
                Some(0),
                "`{line}` went through"
            );
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A write row that is itself inside a protected directory, such as a server's home under
    /// `~/.bravebot`, stays writable under itself, and a protected name beneath it is still
    /// refused. A refusal read from the whole path would refuse every write under the row.
    #[test]
    fn a_write_row_inside_a_protected_directory_is_writable_under_itself() {
        let sandbox = SeatbeltSandbox::new().expect("sandbox-exec is present on macOS");

        let parent = crate::testutil::scratch_dir("bravebot-sandbox-protected-row");
        let _ = std::fs::remove_dir_all(&parent);
        let dir = parent.join(".bravebot").join("mcp-home");
        std::fs::create_dir_all(dir.join(".husky")).expect("the scratch directory is creatable");

        let policy = SandboxPolicy::strict()
            .allow_read("/usr")
            .allow_read("/bin")
            .allow_read(&dir)
            .allow_write(&dir);
        let touch = |target: &Path| {
            sandbox
                .spawn(
                    OsStr::new("/usr/bin/touch"),
                    &[target.display().to_string().into()],
                    &policy,
                    nothing_attached(),
                    Environment::Inherited,
                )
                .expect("should spawn")
                .wait()
                .expect("should wait")
                .code()
        };

        assert_eq!(touch(&dir.join("state")), Some(0), "the row was refused");
        assert!(dir.join("state").exists());
        assert_eq!(
            touch(&dir.join(".husky").join("pre-commit")),
            Some(TOUCH_FAILED),
            "a protected name beneath the row was written"
        );

        let _ = std::fs::remove_dir_all(&parent);
    }

    /// A path a person refused beneath a write row that is inside a protected directory stays
    /// refused, and so does a row at the refused path itself: the re-grant that keeps the row
    /// writable must not lift the person's refusal.
    #[test]
    fn a_refused_path_under_a_row_inside_a_protected_directory_stays_refused() {
        let sandbox = SeatbeltSandbox::new().expect("sandbox-exec is present on macOS");

        let parent = crate::testutil::scratch_dir("bravebot-sandbox-protected-row-refused");
        let _ = std::fs::remove_dir_all(&parent);
        let dir = parent.join(".bravebot").join("mcp-home");
        let locked = dir.join("locked");
        std::fs::create_dir_all(&locked).expect("the scratch directory is creatable");

        let policy = SandboxPolicy::strict()
            .allow_read("/usr")
            .allow_read("/bin")
            .allow_read(&dir)
            .allow_write(&dir)
            .allow_write(&locked)
            .deny_write(&locked);
        let touch = |target: &Path| {
            sandbox
                .spawn(
                    OsStr::new("/usr/bin/touch"),
                    &[target.display().to_string().into()],
                    &policy,
                    nothing_attached(),
                    Environment::Inherited,
                )
                .expect("should spawn")
                .wait()
                .expect("should wait")
                .code()
        };

        assert_eq!(touch(&dir.join("state")), Some(0), "the row was refused");
        assert_eq!(
            touch(&locked.join("file")),
            Some(TOUCH_FAILED),
            "a path the person refused was written"
        );
        assert!(!locked.join("file").exists());

        let _ = std::fs::remove_dir_all(&parent);
    }

    /// The profile refuses the same names `bravebot_core::protected::is_protected` accepts is
    /// pinned in `bravebot-agent`, which sees both crates. This pins that the profile is built
    /// from the shared list: a name added to the list reaches the profile.
    #[test]
    fn every_name_in_the_shared_list_is_in_the_profile() {
        let profile = SeatbeltSandbox::profile(
            &SandboxPolicy::strict()
                .allow_read("/usr")
                .allow_write("/work"),
        );
        for name in PROTECTED_DIRECTORIES.iter().chain(PROTECTED_FILES.iter()) {
            assert!(
                profile.contains(&name_pattern(name).replace('\\', "\\\\")),
                "{name} is not in the profile"
            );
        }
    }

    /// A caller running a program a person asked to run against a repository may lift the
    /// withholding, and the lifting reaches every protected name a write row covers (a `.git` and
    /// a `.husky` here) and no path outside the rows: the control that gives the refusals above
    /// their meaning, since a profile dropping every write refusal passes the writes below just
    /// as readily.
    #[test]
    fn a_policy_allowing_git_directory_writes_reaches_a_git_directory() {
        let sandbox = SeatbeltSandbox::new().expect("sandbox-exec is present on macOS");

        let dir = crate::testutil::scratch_dir("bravebot-sandbox-git-directory-allowed");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join(".git")).expect("the scratch directory is creatable");
        std::fs::create_dir_all(dir.join(".husky")).expect("the scratch directory is creatable");

        let policy = SandboxPolicy::strict()
            .allow_read("/usr")
            .allow_read("/bin")
            .allow_read(&dir)
            .allow_write(&dir)
            .allow_git_directory_writes();
        let target = dir.join(".git").join("config");
        let status = sandbox
            .spawn(
                OsStr::new("/usr/bin/touch"),
                &[target.display().to_string().into()],
                &policy,
                nothing_attached(),
                Environment::Inherited,
            )
            .expect("should spawn")
            .wait()
            .expect("should wait");

        assert!(status.success(), "a write under .git was refused");
        assert!(target.exists(), "the write created nothing");
        let hook = dir.join(".husky").join("pre-commit");
        let hooked = sandbox
            .spawn(
                OsStr::new("/usr/bin/touch"),
                &[hook.display().to_string().into()],
                &policy,
                nothing_attached(),
                Environment::Inherited,
            )
            .expect("should spawn")
            .wait()
            .expect("should wait");
        assert!(hooked.success(), "a write under .husky was refused");
        assert!(hook.exists(), "the write created nothing");
        let outside = dir.parent().expect("a parent").join("bravebot-not-granted");
        let refused = sandbox
            .spawn(
                OsStr::new("/usr/bin/touch"),
                &[outside.display().to_string().into()],
                &policy,
                nothing_attached(),
                Environment::Inherited,
            )
            .expect("should spawn")
            .wait()
            .expect("should wait");
        assert_eq!(refused.code(), Some(TOUCH_FAILED));
        assert!(!outside.exists());

        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The profile carries the `.git` refusal exactly when a write is granted and the policy has
    /// not lifted it, so neither a read-only policy gains a stray rule nor a lifted one keeps it.
    #[test]
    fn the_git_refusal_is_in_the_profile_only_for_a_policy_that_writes_and_has_not_lifted_it() {
        let writes = SandboxPolicy::strict()
            .allow_read("/usr")
            .allow_write("/work");
        assert!(SeatbeltSandbox::profile(&writes).contains(GIT_DIRECTORY_WRITE));
        assert!(
            !SeatbeltSandbox::profile(&writes.clone().allow_git_directory_writes())
                .contains(GIT_DIRECTORY_WRITE)
        );
        assert!(
            !SeatbeltSandbox::profile(&SandboxPolicy::strict().allow_read("/usr"))
                .contains(GIT_DIRECTORY_WRITE)
        );
    }

    /// A command handed back for the caller to spawn is confined by the time it runs: the caller
    /// wires its own streams, as a pipeline must, and the profile and the environment it was given
    /// are still what the process gets. A `command` that handed back the bare program passes the
    /// granted half and fails the refused one.
    #[test]
    fn a_command_handed_back_is_confined_when_the_caller_spawns_it() {
        let sandbox = SeatbeltSandbox::new().expect("sandbox-exec is present on macOS");
        let granted = crate::testutil::scratch_dir("bravebot-sandbox-command-granted");
        let withheld = crate::testutil::scratch_dir("bravebot-sandbox-command-withheld");
        for dir in [&granted, &withheld] {
            let _ = std::fs::remove_dir_all(dir);
            std::fs::create_dir_all(dir).expect("the scratch directory is creatable");
        }
        let policy = SandboxPolicy::strict()
            .allow_read("/usr")
            .allow_read("/bin")
            .allow_write(&granted);
        let environment = Environment::Only(crate::Variables::new().with("PATH", "/usr/bin:/bin"));
        let touch = |target: &Path| {
            sandbox
                .command(
                    OsStr::new("/usr/bin/touch"),
                    &[target.display().to_string().into()],
                    &policy,
                    &environment,
                )
                .expect("a command")
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .status()
                .expect("spawned")
                .code()
        };

        assert_eq!(touch(&granted.join("written")), Some(0));
        assert!(granted.join("written").exists());
        assert_eq!(touch(&withheld.join("written")), Some(TOUCH_FAILED));
        assert!(!withheld.join("written").exists());

        let printed = sandbox
            .command(OsStr::new("/usr/bin/env"), &[], &policy, &environment)
            .expect("a command")
            .output()
            .expect("spawned");
        assert_eq!(
            String::from_utf8_lossy(&printed.stdout).trim(),
            "PATH=/usr/bin:/bin"
        );

        for dir in [&granted, &withheld] {
            let _ = std::fs::remove_dir_all(dir);
        }
    }

    /// What a program may be trusted with in the environment is the caller's decision and
    /// not a backend's: a credential lives in a variable rather than in a file, so no
    /// grant over paths either withholds one or hands one over, and the agent socket a
    /// push signs through is named by a variable as well. A caller that asks for its own
    /// environment receives exactly that, on either platform, so the decision reads the
    /// same wherever it is made.
    ///
    /// Every variable rather than one of them: what the backend puts between this process
    /// and the program decides which variables survive the journey, so a test reading back
    /// a variable chosen for being ordinary passes against a backend that drops the ones
    /// that are not. Cargo hands a test `DYLD_FALLBACK_LIBRARY_PATH`, so the variables this
    /// process holds include one of the class the platform empties out of the wrapper, and
    /// this reads it back rather than standing in for it. A failure names what was withheld
    /// and not what it held.
    #[test]
    fn the_environment_a_confined_process_receives_is_the_callers() {
        let sandbox = SeatbeltSandbox::new().expect("sandbox-exec is present on macOS");
        assert!(
            std::env::var_os("CARGO_MANIFEST_DIR").is_some(),
            "cargo sets this for a test, and without it there is nothing here to carry"
        );
        let dir = crate::testutil::scratch_dir("bravebot-sandbox-environment-carried");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("the scratch directory is creatable");
        let program = unprotected_env(&dir);
        let policy = SandboxPolicy::strict()
            .allow_read("/usr")
            .allow_read("/bin")
            .allow_read(&dir);

        let mut child = sandbox
            .spawn(
                program.as_os_str(),
                &[],
                &policy,
                capturing_stdout(),
                Environment::Inherited,
            )
            .expect("the confined process runs");

        let received = variable_names_received_by(&mut child);
        let withheld: Vec<String> = std::env::vars_os()
            .map(|(name, _)| name.to_string_lossy().into_owned())
            .filter(|name| !received.contains(name))
            .collect();
        assert!(
            withheld.is_empty(),
            "variables this process holds did not reach the confined process: {withheld:?}"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A server declared with a directory runs there rather than wherever this process was
    /// started, since a relative path it opens is meant to be one inside it.
    #[test]
    fn a_confined_process_starts_in_the_directory_its_policy_names() {
        let sandbox = SeatbeltSandbox::new().expect("sandbox-exec is present on macOS");
        let dir = crate::testutil::scratch_dir("bravebot-sandbox-starting-in");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("the scratch directory is creatable");
        let dir = dir.canonicalize().expect("the scratch directory resolves");
        // Readable too, so a process started where this one was prints that rather than failing.
        let here = std::env::current_dir()
            .and_then(|here| here.canonicalize())
            .expect("this process has a directory");
        let policy = SandboxPolicy::strict()
            .allow_read("/usr")
            .allow_read("/bin")
            .allow_read(&dir)
            .allow_read(&here)
            .starting_in(&dir);

        let mut child = sandbox
            .spawn(
                OsStr::new("/bin/pwd"),
                &["-P".into()],
                &policy,
                capturing_stdout(),
                Environment::Empty,
            )
            .expect("the confined process runs");

        assert_eq!(printed_by(&mut child).trim_end(), dir.to_string_lossy());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The reason the program is reached through `env` at all, on the platform that makes
    /// it one. `sandbox-exec` is protected by System Integrity Protection, so a loader
    /// variable named in its own environment is emptied out of it before the program it
    /// execs is reached, and the caller holding that variable is the only one who knows it
    /// is gone. Here it arrives.
    ///
    /// The value as well as the name, which is the whole of what a loader search path is:
    /// a variable arriving emptied is a program told to look nowhere.
    ///
    /// Whether the plain route loses the variable is the machine's answer rather than this
    /// code's, so it is not asserted here: the loss happens where the platform protects
    /// `sandbox-exec`, and a machine with System Integrity Protection disabled, as the
    /// hosted macOS runners are, hands the variable over untouched. Asserting the loss
    /// reports a bug in this backend on a machine that is protecting nothing. What the
    /// backend itself decided, the assignment written onto the command line and the
    /// variables kept off it, is pinned on every platform by
    /// `a_variable_the_platform_strips_from_the_wrapper_is_carried_to_the_program_as_an_argument`
    /// above.
    #[test]
    fn a_variable_stripped_from_the_wrapper_still_reaches_the_confined_process() {
        let dir = crate::testutil::scratch_dir("bravebot-sandbox-loader-variable");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("the scratch directory is creatable");
        let program = unprotected_env(&dir);

        let policy = SandboxPolicy::strict()
            .allow_read("/usr")
            .allow_read("/bin")
            .allow_read(&dir);
        let stripped = [(OsString::from("DYLD_LIBRARY_PATH"), OsString::from("/tmp"))];

        // Carried the way the backend carries it: as arguments, which nothing prunes.
        let mut as_arguments = Command::new(SANDBOX_EXEC);
        as_arguments
            .arg("-p")
            .arg(SeatbeltSandbox::profile(&policy));
        as_arguments.args(
            confined_argv(program.as_os_str(), &[], &Environment::Inherited, &stripped)
                .expect("a program path `env` can name"),
        );
        let mut restored =
            crate::process::start(as_arguments, capturing_stdout(), &Environment::Inherited)
                .expect("the confined process runs");

        // Named without its value, so a failure says what arrived and not what a machine
        // running this holds.
        let carried = printed_by(&mut restored);
        assert!(
            carried.lines().any(|line| line == "DYLD_LIBRARY_PATH=/tmp"),
            "the variable the caller holds did not reach the confined process, which \
             received: {:?}",
            carried
                .lines()
                .map(|line| line.split_once('=').map_or(line, |(name, _)| name))
                .collect::<Vec<_>>()
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The other half of that decision, and the one a caller launching third-party code
    /// makes. Emptying it is this crate's to do rather than each caller's, so a program
    /// meant to hold none of this process's credentials holds none of them under either
    /// backend.
    ///
    /// Empty means empty rather than short of one named variable, which is the clause as
    /// written and the only form of it worth having: a process handed `PATH`, `HOME` or the
    /// socket a signature is made through has been handed a credential whatever else was
    /// withheld. A failure prints the names that arrived and not their values, so it says
    /// what leaked without publishing what a machine running this holds.
    ///
    /// Read back through the same unprotected program as the test above, because the leak
    /// this guards against is a loader variable written onto the command line for a caller
    /// who asked for no environment, and a program the platform protects would report one
    /// that did arrive as absent.
    #[test]
    fn a_confined_process_given_an_empty_environment_receives_none_of_this_processes_variables() {
        let sandbox = SeatbeltSandbox::new().expect("sandbox-exec is present on macOS");
        assert!(
            std::env::var_os("CARGO_MANIFEST_DIR").is_some(),
            "cargo sets this for a test, and without it there is nothing here to withhold"
        );
        let dir = crate::testutil::scratch_dir("bravebot-sandbox-environment-emptied");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("the scratch directory is creatable");
        let program = unprotected_env(&dir);
        let policy = SandboxPolicy::strict()
            .allow_read("/usr")
            .allow_read("/bin")
            .allow_read(&dir);

        let mut child = sandbox
            .spawn(
                program.as_os_str(),
                &[],
                &policy,
                capturing_stdout(),
                Environment::Empty,
            )
            .expect("the confined process runs");

        let received = variable_names_received_by(&mut child);
        assert!(
            received.is_empty(),
            "a process asked to receive no variables received some: {received:?}"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    /// cat or ls reporting that what it was asked for could not be read.
    const READ_FAILED: i32 = 1;

    /// A scratch directory holding a home and a temporary directory, with the two returned as
    /// their links are followed, since that is the path Seatbelt matches a grant against. They are
    /// apart because the base grants its temporary directory whole, and a home inside it would
    /// have every file in it reached through that row.
    fn a_home_and_a_temporary_directory(name: &str) -> (PathBuf, PathBuf, PathBuf) {
        let scratch = crate::testutil::scratch_dir(name);
        let _ = std::fs::remove_dir_all(&scratch);
        let home = scratch.join("home");
        let temporary = scratch.join("tmp");
        std::fs::create_dir_all(&home).expect("the scratch home is creatable");
        std::fs::create_dir_all(&temporary).expect("the scratch directory is creatable");
        let home = home.canonicalize().expect("the scratch home is there");
        let temporary = temporary
            .canonicalize()
            .expect("the scratch directory is there");
        (scratch, home, temporary)
    }

    /// What a stage run for the account whose home is `home` is handed: that home, as a session's
    /// stage has the home its policy was built for, and a search path the base reaches.
    fn a_stage_for(home: &Path) -> crate::process::Variables {
        crate::process::Variables::new()
            .with("HOME", home)
            .with("PATH", "/usr/bin:/bin")
    }

    /// The code `program` exits with under `policy` holding `environment` and nothing else, which
    /// is `None` for a process a signal ended.
    fn exit_code_under(
        policy: &SandboxPolicy,
        environment: crate::process::Variables,
        program: &str,
        arguments: &[&str],
    ) -> Option<i32> {
        exit_code_under_with(policy, environment, program, arguments, nothing_attached())
    }

    /// [`exit_code_under`] with the streams the caller chose, for a test whose failure needs what
    /// the program said.
    fn exit_code_under_with(
        policy: &SandboxPolicy,
        environment: crate::process::Variables,
        program: &str,
        arguments: &[&str],
        streams: crate::process::Streams,
    ) -> Option<i32> {
        let arguments: Vec<OsString> = arguments.iter().map(OsString::from).collect();
        SeatbeltSandbox::new()
            .expect("sandbox-exec is present on macOS")
            .spawn(
                OsStr::new(program),
                &arguments,
                policy,
                streams,
                Environment::Only(environment),
            )
            .expect("should spawn")
            .wait()
            .expect("should wait")
            .code()
    }

    /// The TLS library this platform ships aborts every program linked against it that cannot
    /// read its configuration file, before the program's own code runs. A base without the row is
    /// `curl`, `openssl` and rustup's `cargo` refused on every machine, as a program that failed.
    #[test]
    fn a_program_linked_against_the_platforms_tls_library_starts_under_the_base() {
        let (scratch, home, temporary) =
            a_home_and_a_temporary_directory("bravebot-sandbox-base-starts-tls");
        let policy = crate::base::base(crate::base::Prelude::MacOs, &temporary, None, Some(&home));

        for (program, argument) in [
            ("/usr/bin/openssl", "version"),
            ("/usr/bin/curl", "--version"),
        ] {
            assert_eq!(
                exit_code_under(&policy, a_stage_for(&home), program, &[argument]),
                Some(0),
                "{program} did not start under the base"
            );
        }

        let _ = std::fs::remove_dir_all(&scratch);
    }

    /// `xargs` and `getconf ARG_MAX` read the longest argument list a program may be given and
    /// exit with an error that does not name the sandbox when the profile refuses that query.
    /// `xargs` reads it before any input, so it is started with none. `find -exec {} +` reads the
    /// same limit; it fails only with a large environment, so the usability suite holds it.
    #[test]
    fn a_program_that_asks_for_the_longest_argument_list_runs_under_the_base() {
        let (scratch, home, temporary) =
            a_home_and_a_temporary_directory("bravebot-sandbox-base-starts-argmax");
        let policy = crate::base::base(crate::base::Prelude::MacOs, &temporary, None, Some(&home));

        for (program, arguments) in [
            ("/usr/bin/xargs", &["/usr/bin/true"][..]),
            ("/usr/bin/getconf", &["ARG_MAX"][..]),
        ] {
            assert_eq!(
                exit_code_under(&policy, a_stage_for(&home), program, arguments),
                Some(0),
                "{program} did not run under the base"
            );
        }

        let _ = std::fs::remove_dir_all(&scratch);
    }

    /// SANDBOX-35: `spawn`'s profile file exists while its process could still read it and is
    /// gone once `wait` reports the process collected, so a `run` stage and a local MCP server
    /// each leave nothing in `bravebot-seatbelt-profiles` once their caller has reaped them.
    ///
    /// The regression this rejects is the file surviving every spawned process for the life of
    /// the account, which #4025's own fix left as a known cost until this clause.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    #[expect(clippy::panic, reason = "a test fails by panicking")]
    fn a_spawned_processs_profile_file_is_removed_once_it_is_waited_for() {
        let (scratch, home, temporary) = a_home_and_a_temporary_directory(
            "bravebot-sandbox-seatbelt-profile-removed-after-wait",
        );
        let policy = crate::base::base(crate::base::Prelude::MacOs, &temporary, None, Some(&home));
        let directory =
            super::profile_file::testing_directory().expect("a profile directory exists");
        let before: std::collections::HashSet<PathBuf> = std::fs::read_dir(&directory)
            .expect("the profile directory exists")
            .flatten()
            .map(|entry| entry.path())
            .collect();

        let mut child = SeatbeltSandbox::new()
            .expect("sandbox-exec is present on macOS")
            .spawn(
                OsStr::new("/usr/bin/true"),
                &[],
                &policy,
                nothing_attached(),
                Environment::Only(a_stage_for(&home)),
            )
            .expect("should spawn");
        // Other macOS tests in this module start their own confined processes at the same time,
        // in parallel threads under `cargo test` and in parallel processes under nextest, each
        // writing its own profile into this same shared directory: the first new entry a listing
        // produces can belong to one of those, not this spawn. The policy's own rows name this
        // call's unique `temporary` directory, so its profile is the one new file whose text
        // contains that path, and no other spawn racing this one writes a profile naming it.
        let marker = temporary.to_str().expect("the scratch directory is text");
        let new: Vec<PathBuf> = std::fs::read_dir(&directory)
            .expect("the profile directory exists")
            .flatten()
            .map(|entry| entry.path())
            .filter(|path| !before.contains(path))
            .collect();
        let matching: Vec<PathBuf> = new
            .iter()
            .filter(|path| std::fs::read_to_string(path).is_ok_and(|text| text.contains(marker)))
            .cloned()
            .collect();
        assert_eq!(
            matching.len(),
            1,
            "exactly one new profile should name this spawn's own directory: {matching:?} of \
             {new:?}"
        );
        let written = matching.into_iter().next().expect("checked above");
        assert!(
            written.exists(),
            "the profile file should exist while the process could still read it"
        );

        // Bounded rather than simply waited on: a process that never exits must fail this test
        // rather than hang it, and the margin is far longer than the exit this waits for, so a
        // loaded machine does not decide the result.
        let (reported, exited) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            reported.send(child.wait()).ok();
        });
        match exited.recv_timeout(std::time::Duration::from_secs(30)) {
            Ok(status) => {
                status.expect("should wait");
            }
            Err(_) => panic!("/usr/bin/true never reported exited"),
        }
        assert!(
            !written.exists(),
            "the profile file should be removed once wait reports the process gone"
        );

        std::fs::remove_dir_all(&scratch).ok();
    }

    /// SANDBOX-8: a program confined by either base cannot list the other processes of the machine,
    /// so `pgrep`, `pkill`, `killall`, `lsof` and `ps` each fail with a live process to find, and
    /// the failure says nothing about whether the program it looked for is running. The two bases
    /// are `base`, which reads only the rows the platform names, and `run_base`, which reads the
    /// whole machine and is what a `run` stage is given, so a line is run under each.
    ///
    /// They fail for different reasons, so loosening one rule frees one of the five:
    /// `pgrep` and `pkill` look up the `com.apple.sysmond` service, which neither base names;
    /// `killall` reads the process table through a sysctl neither base names; `lsof` needs the
    /// process-info refusal lifted; and `ps` is not started at all, because `sandbox-exec` cannot
    /// start a setuid platform program under any profile (it exits 71). Each line is first run
    /// outside any sandbox, where it exits as the table says and, when it prints, names the live
    /// process, so a failure under a base is the base's and a line that never found anything is
    /// ruled out. A program looking for a name nothing runs under exits 1 outside and 3 under each
    /// base, which is the refusal.
    ///
    /// The faults it rejects are a rule that lets one of the five list processes under
    /// `run_base` alone, which is the policy a `run` gets and the one the sentence after a failed
    /// step is about, and a line that exits as expected under one base and is never run under the
    /// other.
    #[test]
    fn process_listing_programs_fail_under_both_bases_whether_or_not_what_they_seek_runs() {
        let (scratch, home, temporary) =
            a_home_and_a_temporary_directory("bravebot-sandbox-base-lists-processes");
        let prelude = crate::base::Prelude::MacOs;
        let policies = [
            (
                "the base",
                crate::base::base(prelude, &temporary, None, Some(&home)),
            ),
            (
                "the run base",
                crate::base::run_base(prelude, &temporary, Some(&home), None),
            ),
        ];
        let mut live = Command::new("/bin/sleep")
            .arg("30")
            .spawn()
            .expect("a process to look for starts");
        let pid = live.id().to_string();
        let absent = "bravebot-no-such-program";

        /// One line to run, and what it does outside any sandbox and under the base.
        struct Listing<'a> {
            program: &'a str,
            arguments: Vec<&'a str>,
            /// The exit outside any sandbox.
            outside: i32,
            /// The exit under the base, where it is a particular one. `None` is any failure.
            under_the_base: Option<i32>,
            /// Whether the program prints the live process when it lists.
            names_the_process: bool,
        }
        let listing = |program, arguments, outside, under_the_base, names_the_process| Listing {
            program,
            arguments,
            outside,
            under_the_base,
            names_the_process,
        };
        let pid = pid.as_str();
        let lines = [
            listing("/usr/bin/pgrep", vec!["-x", "sleep"], 0, Some(3), true),
            listing("/usr/bin/pgrep", vec!["-x", absent], 1, Some(3), false),
            listing(
                "/usr/bin/pkill",
                vec!["-0", "-x", "sleep"],
                0,
                Some(3),
                false,
            ),
            listing(
                "/usr/bin/pkill",
                vec!["-0", "-x", absent],
                1,
                Some(3),
                false,
            ),
            listing("/usr/bin/killall", vec!["-s", "sleep"], 0, None, true),
            listing(
                "/usr/sbin/lsof",
                vec!["-a", "-nP", "-p", pid, "-d", "cwd"],
                0,
                None,
                true,
            ),
            listing("/bin/ps", vec!["-p", pid], 0, None, true),
        ];

        let sandbox = SeatbeltSandbox::new().expect("sandbox-exec is present on macOS");
        for Listing {
            program,
            arguments,
            outside,
            under_the_base,
            names_the_process,
        } in lines
        {
            let line = format!("{program} {}", arguments.join(" "));
            let free = Command::new(program)
                .args(&arguments)
                .output()
                .expect("the program starts outside any sandbox");
            assert_eq!(
                free.status.code(),
                Some(outside),
                "`{line}` did not exit as expected outside the sandbox, so nothing below means anything"
            );
            assert!(
                !names_the_process || String::from_utf8_lossy(&free.stdout).contains(pid),
                "`{line}` did not name the live process outside the sandbox"
            );

            let arguments: Vec<OsString> = arguments.iter().map(OsString::from).collect();
            for (base, policy) in &policies {
                let mut confined = sandbox
                    .spawn(
                        OsStr::new(program),
                        &arguments,
                        policy,
                        crate::process::Streams {
                            stdin: crate::process::Stream::Null,
                            stdout: crate::process::Stream::Piped,
                            stderr: crate::process::Stream::Null,
                        },
                        Environment::Only(a_stage_for(&home)),
                    )
                    .expect("should spawn");
                let mut printed = Vec::new();
                confined
                    .take_stdout()
                    .expect("the stdout of a process started with a pipe for it")
                    .read_to_end(&mut printed)
                    .expect("the confined process's stdout is readable");
                let code = confined.wait().expect("should wait").code();

                match under_the_base {
                    Some(refused) => assert_eq!(code, Some(refused), "`{line}` under {base}"),
                    None => assert!(
                        code.is_some_and(|code| code != 0),
                        "`{line}` listed processes under {base}"
                    ),
                }
                assert!(
                    !String::from_utf8_lossy(&printed).contains(pid),
                    "`{line}` named a process under {base}"
                );
            }
        }

        let _ = live.kill();
        let _ = live.wait();
        let _ = std::fs::remove_dir_all(&scratch);
    }

    /// `git` and `make` in `/usr/bin` are shims that run the real program out of the active
    /// developer directory. A base without it is every git stage refused before git runs. The
    /// suite was linked by `cc`, which is the same kind of shim, so a machine running this test
    /// has a developer directory, and it is the one `xcode-select` names, as a session's is.
    ///
    /// The temporary directory and `HOME` are this process's, as a session's are: the shims keep
    /// a lookup cache, keyed on the home, and a lookup that misses it runs `xcodebuild`, which
    /// refuses on a machine whose Xcode licence has not been accepted since its last update,
    /// confined or not. The cache is a file this test names inside the temporary directory. git is pointed at an empty configuration
    /// of the account's, so that what starts or does not is the shim and the machine's own
    /// configuration rather than this account's settings.
    #[test]
    fn a_developer_tool_the_platform_ships_as_a_shim_starts_under_the_base() {
        // Nothing is created here but the repository below, which is removed: the path becomes
        // the base's temporary row, and the shims keep their lookup cache in it.
        // nosemgrep: rust.lang.security.temp-dir.temp-dir
        let temporary = std::env::temp_dir()
            .canonicalize()
            .expect("the temporary directory is there");
        let selected = Command::new("/usr/bin/xcode-select")
            .arg("-p")
            .output()
            .expect("xcode-select is on every macOS");
        let developer_directory = PathBuf::from(String::from_utf8_lossy(&selected.stdout).trim())
            .canonicalize()
            .expect("the selected developer directory is there");
        // The repository is initialised under the temporary directory, which a write row would
        // keep git from doing while a `.git` is withheld from it.
        let policy = crate::base::base(
            crate::base::Prelude::MacOs,
            &temporary,
            Some(&developer_directory),
            None,
        )
        .allow_git_directory_writes();
        let home = std::env::var_os("HOME").expect("cargo runs a test with a HOME");
        let repository = temporary.join(format!(
            "bravebot-sandbox-a-shim-repository-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&repository);
        let repository = repository
            .to_str()
            .expect("the temporary directory is UTF-8");

        // The shims keep what a lookup found in a database, and a lookup that misses it runs
        // `xcodebuild`, which a confined process cannot start. The database is named here, inside
        // the temporary directory the base writes, and looked up unconfined first, so that the
        // confined runs below read what is already there whatever this machine's own database
        // holds or where it keeps it.
        let database = temporary.join(format!(
            "bravebot-sandbox-a-shim-lookups-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_file(&database);
        for tool in ["git", "make"] {
            let _ = Command::new("/usr/bin/xcrun")
                .args(["--find", tool])
                .env_clear()
                .env("HOME", &home)
                .env("PATH", "/usr/bin:/bin")
                .env("xcrun_db", &database)
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .status();
        }
        for program in ["/usr/bin/git", "/usr/bin/make"] {
            assert!(
                Command::new(program)
                    .arg("--version")
                    .env_clear()
                    .env("HOME", &home)
                    .env("PATH", "/usr/bin:/bin")
                    .env("xcrun_db", &database)
                    .stdout(std::process::Stdio::null())
                    .status()
                    .expect("the shim is on every macOS")
                    .success(),
                "{program} does not start here unconfined either"
            );
        }
        for (program, arguments) in [
            ("/usr/bin/git", vec!["--version"]),
            ("/usr/bin/make", vec!["--version"]),
            ("/usr/bin/git", vec!["init", "-q", repository]),
            ("/usr/bin/git", vec!["-C", repository, "status", "--short"]),
        ] {
            let environment = crate::process::Variables::new()
                .with("HOME", &home)
                .with("PATH", "/usr/bin:/bin")
                .with("xcrun_db", &database)
                .with("GIT_CONFIG_GLOBAL", "/dev/null");
            let streams = crate::process::Streams {
                stdin: crate::process::Stream::Null,
                stdout: crate::process::Stream::Null,
                stderr: crate::process::Stream::Inherited,
            };
            assert_eq!(
                exit_code_under_with(&policy, environment, program, &arguments, streams),
                Some(0),
                "{program} {arguments:?} did not start under the base"
            );
        }

        let _ = std::fs::remove_dir_all(repository);
        let _ = std::fs::remove_file(&database);
    }

    /// The run base as the kernel holds it: one process per credential location is refused it,
    /// each token file a program reads by name is read, the three kinds of file in `~/.ssh` that
    /// hold no secret are read beside the private key that is not, the login keychain is read
    /// beside the other keychain files and the directory listing that are not, and nothing outside
    /// the temporary directory is written. The table is spelled out here and not read from the
    /// base, so a row dropped from the base is a row this fails on.
    #[test]
    fn a_stage_under_the_run_base_is_refused_each_credential_location_and_reads_the_rest() {
        let (scratch, home, temporary) =
            a_home_and_a_temporary_directory("bravebot-sandbox-run-base-table");
        let held_back = [
            ".bravebot/gateway-keys.json",
            ".bravebot/brave-key.json",
            ".bravebot/leo-premium.json",
            ".bravebot/chatgpt-account.json",
            ".bravebot/xai-account.json",
            ".bravebot/google-account.json",
            ".bravebot/mcp-oauth/mail.0123456789abcdef.json",
            ".bravebot/mcp-oauth/mcp-oauth.lock",
            ".bravebot/mcp.json",
            ".bravebot/hooks-approved",
            ".bravebot-browser/secret",
            ".ssh/id_ed25519",
            ".ssh/id_rsa",
            ".aws/credentials",
            ".kube/config",
            ".docker/config.json",
            ".azure/accessTokens.json",
            ".config/gcloud/credentials.db",
            ".gnupg/private-keys-v1.d/key",
            "Library/Keychains/aws-vault.keychain-db",
            "Library/Keychains/a-keychain-of-its-own.keychain-db",
            "Library/Application Support/BraveSoftware/Brave-Browser/Default/Cookies",
            "Library/Application Support/Google/Chrome/Default/Cookies",
            "Library/Application Support/Firefox/Profiles/x/cookies.sqlite",
            "Library/Cookies/Cookies.binarycookies",
            "Library/Safari/History.db",
            ".config/sops/age/keys.txt",
            ".password-store/site.gpg",
            ".bash_history",
            ".zsh_history",
            ".zsh_sessions/A1B2.history",
            ".bash_sessions/A1B2.history",
            ".local/share/fish/fish_history",
            ".psql_history",
            ".mysql_history",
            ".node_repl_history",
            ".python_history",
            ".rediscli_history",
            ".sqlite_history",
            ".dbshell",
            ".mongodb/mongosh/mongosh_repl_history",
            ".claude/.credentials.json",
            ".claude.json",
            ".codex/auth.json",
            ".gemini/oauth_creds.json",
            ".local/share/opencode/auth.json",
            ".config/github-copilot/hosts.json",
            ".config/openconnect/vpn.conf",
            ".gitlab-runner/config.toml",
            ".pgadmin/pgadmin4.db",
            "Postman/files/environment.json",
            "Library/Application Support/Google/Chrome Beta/Default/Cookies",
            "Library/Application Support/Google/Chrome Canary/Default/Cookies",
            "Library/Application Support/Google/Chrome Dev/Default/Cookies",
            "Library/Application Support/Chromium/Default/Cookies",
            "Library/Application Support/Microsoft Edge/Default/Cookies",
            "Library/Application Support/Microsoft Edge Beta/Default/Cookies",
            "Library/Application Support/Microsoft Edge Dev/Default/Cookies",
            "Library/Application Support/Microsoft Edge Canary/Default/Cookies",
            "Library/Application Support/Arc/User Data/Default/Cookies",
            "Library/Application Support/Vivaldi/Default/Cookies",
            "Library/Messages/chat.db",
            "Library/Mail/V10/message.emlx",
            "Library/Thunderbird/Profiles/x/logins.json",
            "Library/Group Containers/2BUA8C4S2C.com.1password/Library/Application Support/1Password/Data/1password.sqlite",
            "Library/Application Support/Slack/Cookies",
            "Library/Application Support/discord/Local Storage/leveldb/000003.log",
            "Library/Application Support/Signal/config.json",
            "Library/Application Support/Code/User/globalStorage/state.vscdb",
            "Library/Application Support/Code - Insiders/User/globalStorage/state.vscdb",
            "Library/Application Support/VSCodium/User/globalStorage/state.vscdb",
            "Library/Application Support/Cursor/User/globalStorage/state.vscdb",
            "Library/Application Support/Claude/claude_desktop_config.json",
            "Library/Application Support/Insomnia/insomnia.Environment.db",
            "Library/Application Support/Bruno/preferences.json",
            "Library/Application Support/Postman/Partitions/x/Cookies",
            "Library/DBeaverData/workspace6/General/.dbeaver/credentials-config.json",
            "Library/Application Support/sops/age/keys.txt",
        ];
        let read = [
            ".gitconfig",
            ".config/gh/hosts.yml",
            ".npmrc",
            ".cargo/credentials.toml",
            ".pypirc",
            ".netrc",
            ".git-credentials",
            ".ssh/config",
            ".ssh/known_hosts",
            ".ssh/id_ed25519.pub",
            ".bravebotx/state",
            "Library/Keychains/login.keychain-db",
            "Documents/notes.txt",
            "Library/Application Support/Other/state",
            ".vault-token",
            ".yarnrc.yml",
            ".zsh_history_other",
            ".local/share/fish/fish_variables",
            ".mongodb/mongosh/snippets/state",
            "Library/Application Support/JetBrains/Toolbox/scripts/idea",
            "Library/Group Containers/group.other/state",
        ];
        for row in held_back.iter().chain(&read) {
            let file = home.join(row);
            std::fs::create_dir_all(file.parent().expect("a row has a parent"))
                .expect("the scratch home is creatable");
            std::fs::write(&file, "contents").expect("the scratch home is writable");
        }
        let policy =
            crate::base::run_base(crate::base::Prelude::MacOs, &temporary, Some(&home), None);
        let code = |program: &str, path: PathBuf| {
            exit_code_under(
                &policy,
                a_stage_for(&home),
                program,
                &[&path.display().to_string()],
            )
        };

        for row in held_back {
            assert_eq!(
                code("/bin/cat", home.join(row)),
                Some(READ_FAILED),
                "{row} was read"
            );
        }
        for row in read {
            assert_eq!(
                code("/bin/cat", home.join(row)),
                Some(0),
                "{row} was refused"
            );
        }
        assert_eq!(
            code("/bin/ls", home.join("Library").join("Keychains")),
            Some(READ_FAILED),
            "the keychain directory was listed"
        );
        assert_eq!(
            code("/usr/bin/touch", home.join("Documents").join("made")),
            Some(TOUCH_FAILED),
            "a file was made outside the temporary directory"
        );
        assert_eq!(
            code("/usr/bin/touch", temporary.join("made")),
            Some(0),
            "the temporary directory was not written"
        );
        assert_eq!(
            code(
                "/usr/bin/touch",
                home.join("Library/Keychains/login.keychain-db")
            ),
            Some(TOUCH_FAILED),
            "the login keychain was written"
        );
        assert!(
            SeatbeltSandbox::profile(&policy)
                .contains("(deny file-read* (subpath \"/Library/Keychains\"))"),
            "the machine's keychains are not refused"
        );

        let _ = std::fs::remove_dir_all(&scratch);
    }

    /// The Security framework's cache row as the kernel holds it: a file in the `mds` directory
    /// under the user cache directory is made, and a file beside that directory is not. The cache
    /// directory here is a scratch one, since the row is the same under any.
    #[test]
    fn a_stage_under_the_run_base_writes_the_security_cache_and_no_other_cache() {
        let (scratch, home, temporary) =
            a_home_and_a_temporary_directory("bravebot-sandbox-run-base-security-cache");
        let cache = scratch.join("C");
        std::fs::create_dir_all(cache.join("mds")).expect("the scratch cache is creatable");
        let cache = cache.canonicalize().expect("the scratch cache is there");
        let policy = crate::base::with_security_cache(
            crate::base::run_base(crate::base::Prelude::MacOs, &temporary, Some(&home), None),
            &cache,
        );
        let code = |path: PathBuf| {
            exit_code_under(
                &policy,
                a_stage_for(&home),
                "/usr/bin/touch",
                &[&path.display().to_string()],
            )
        };

        assert_eq!(code(cache.join("mds").join("mds.lock")), Some(0));
        assert_eq!(
            code(cache.join("com.example.cache")),
            Some(TOUCH_FAILED),
            "a cache beside the Security framework's was written"
        );

        let _ = std::fs::remove_dir_all(&scratch);
    }

    /// The host's answer: a directory that exists, with no link left in it, which is the form a
    /// Seatbelt row has to be written in.
    #[test]
    fn the_user_cache_directory_is_an_existing_path_with_its_links_followed() {
        let cache = user_cache_directory().expect("macOS names a cache directory per user");

        assert!(cache.is_dir(), "{} is not a directory", cache.display());
        assert_eq!(cache.canonicalize().expect("it is there"), cache);
    }

    /// The cargo list as the kernel holds it: the registry is written, the configuration cargo
    /// fails without is read, and the token beside both, the install, and the configuration
    /// itself are out of reach for writing or reading as the list says.
    #[test]
    fn a_cargo_stage_writes_its_registry_and_reaches_neither_its_token_nor_its_install() {
        let (scratch, home, temporary) =
            a_home_and_a_temporary_directory("bravebot-sandbox-a-cargo-stage");
        let cargo = home.join(".cargo");
        std::fs::create_dir_all(cargo.join("registry").join("index"))
            .expect("the scratch registry is creatable");
        std::fs::create_dir_all(cargo.join("bin")).expect("the scratch install is creatable");
        std::fs::write(cargo.join("config.toml"), "[net]\n").expect("the scratch home is writable");
        std::fs::write(cargo.join("credentials.toml"), "token = \"a token\"\n")
            .expect("the scratch home is writable");
        std::fs::write(cargo.join("bin").join("cargo"), "").expect("the scratch home is writable");
        let policy = crate::toolchain::Toolchain::Cargo.grant(
            crate::base::base(crate::base::Prelude::MacOs, &temporary, None, Some(&home)),
            crate::base::Prelude::MacOs,
            &home,
            None,
        );
        let at = |path: PathBuf| path.display().to_string();
        let code = |program: &str, path: PathBuf| {
            exit_code_under(&policy, a_stage_for(&home), program, &[&at(path)])
        };

        assert_eq!(
            code("/bin/cat", cargo.join("config.toml")),
            Some(0),
            "the configuration cargo fails without was not read"
        );
        assert_eq!(
            code(
                "/usr/bin/touch",
                cargo.join("registry").join("index").join("an-entry")
            ),
            Some(0),
            "the registry was not written"
        );
        assert_eq!(
            code("/bin/cat", cargo.join("credentials.toml")),
            Some(READ_FAILED),
            "the token beside the registry was read"
        );
        for not_written in [
            cargo.join("config.toml"),
            cargo.join("credentials.toml"),
            cargo.join("bin").join("cargo"),
        ] {
            assert_eq!(
                code("/usr/bin/touch", not_written.clone()),
                Some(TOUCH_FAILED),
                "{} was written",
                not_written.display()
            );
        }

        let _ = std::fs::remove_dir_all(&scratch);
    }

    /// gh's list as the kernel holds it: `gh run view --log-failed` writes the log it downloads
    /// into `~/.cache/gh`, and nothing in gh's configuration directory, where its login is, is
    /// written. The regression it rejects is a gh list whose row the profile does not apply,
    /// which is the permission denied the command failed with.
    #[test]
    fn a_gh_stage_writes_its_cache_and_not_its_login() {
        let (scratch, home, temporary) =
            a_home_and_a_temporary_directory("bravebot-sandbox-a-gh-stage");
        let cache = home.join(".cache").join("gh");
        let configuration = home.join(".config").join("gh");
        std::fs::create_dir_all(&cache).expect("the scratch cache is creatable");
        std::fs::create_dir_all(&configuration).expect("the scratch configuration is creatable");
        std::fs::write(configuration.join("hosts.yml"), "github.com:\n")
            .expect("the scratch home is writable");
        let keychains = home.join("Library").join("Keychains");
        std::fs::create_dir_all(&keychains).expect("the scratch keychains are creatable");
        std::fs::write(keychains.join("login.keychain-db"), "a keychain")
            .expect("the scratch home is writable");
        let policy = crate::toolchain::Toolchain::Gh.grant(
            crate::base::base(crate::base::Prelude::MacOs, &temporary, None, Some(&home)),
            crate::base::Prelude::MacOs,
            &home,
            None,
        );
        let at = |path: PathBuf| path.display().to_string();
        let code = |program: &str, path: PathBuf| {
            exit_code_under(&policy, a_stage_for(&home), program, &[&at(path)])
        };

        assert_eq!(
            code("/usr/bin/touch", cache.join("run-log-1-2.zip")),
            Some(0),
            "gh's cache was not written"
        );
        for not_written in [
            configuration.join("hosts.yml"),
            configuration.join("config.yml"),
            keychains.join("login.keychain-db"),
            keychains.join("another.keychain-db"),
            home.join(".cache").join("another-program"),
        ] {
            assert_eq!(
                code("/usr/bin/touch", not_written.clone()),
                Some(TOUCH_FAILED),
                "{} was written",
                not_written.display()
            );
        }

        let _ = std::fs::remove_dir_all(&scratch);
    }

    /// jk's list as the kernel holds it: jk opens `~/.config/jk/keychain.lock` for writing before
    /// it reads its token from the login keychain, and fails with `operation not permitted` where
    /// it cannot. The context file beside it and the file store the token is kept in where the
    /// keychain is not used are not written. The regression it rejects is a list whose row the
    /// profile does not apply, which is the failure `jk run view` ended with, or one widened to the
    /// directory, which lets any jk stage replace the context file with a controller of its own.
    #[test]
    fn a_jk_stage_writes_its_lock_file_and_not_its_context_or_token_store() {
        let (scratch, home, temporary) =
            a_home_and_a_temporary_directory("bravebot-sandbox-a-jk-stage");
        let configuration = home.join(".config").join("jk");
        let support = home.join("Library").join("Application Support").join("jk");
        std::fs::create_dir_all(&configuration).expect("the scratch configuration is creatable");
        std::fs::create_dir_all(&support).expect("the scratch support directory is creatable");
        std::fs::write(support.join("config.yaml"), "contexts: {}\n")
            .expect("the scratch home is writable");
        let policy = crate::toolchain::Toolchain::Jk.grant(
            crate::base::base(crate::base::Prelude::MacOs, &temporary, None, Some(&home)),
            crate::base::Prelude::MacOs,
            &home,
            None,
        );
        let at = |path: PathBuf| path.display().to_string();
        let code = |program: &str, path: PathBuf| {
            exit_code_under(&policy, a_stage_for(&home), program, &[&at(path)])
        };

        assert_eq!(
            code("/usr/bin/touch", configuration.join("keychain.lock")),
            Some(0),
            "jk's lock file was not written"
        );
        for not_written in [
            support.join("config.yaml"),
            configuration.join("config.yaml"),
            configuration.join("another.lock"),
            home.join(".config").join("another-program"),
        ] {
            assert_eq!(
                code("/usr/bin/touch", not_written.clone()),
                Some(TOUCH_FAILED),
                "{} was written",
                not_written.display()
            );
        }

        let _ = std::fs::remove_dir_all(&scratch);
    }

    /// SANDBOX-11 creates no cache ahead of time, so on a machine where gh has never run its
    /// first stage creates `~/.cache/gh` itself, as a cargo stage creates `~/.cargo/registry`.
    /// Each is created when the directory holding it is there, and neither creates that directory
    /// when it is not, since `~/.cache` and `~/.cargo` are never written. The regression it
    /// rejects is a gh row widened to `~/.cache` so that gh can create its cache anywhere, which
    /// is every other program's cache written by every gh stage.
    #[test]
    fn a_gh_stage_creates_its_cache_where_the_directory_holding_it_is_there_as_cargo_does() {
        let (scratch, home, temporary) =
            a_home_and_a_temporary_directory("bravebot-sandbox-a-gh-stage-creates");
        let base = || crate::base::base(crate::base::Prelude::MacOs, &temporary, None, Some(&home));
        let prelude = crate::base::Prelude::MacOs;
        let gh = crate::toolchain::Toolchain::Gh.grant(base(), prelude, &home, None);
        let cargo = crate::toolchain::Toolchain::Cargo.grant(base(), prelude, &home, None);
        let created = |policy: &SandboxPolicy, path: PathBuf| {
            exit_code_under(
                policy,
                a_stage_for(&home),
                "/bin/mkdir",
                &["-p", &path.display().to_string()],
            )
        };
        const MKDIR_FAILED: i32 = 1;

        assert_eq!(
            created(&gh, home.join(".cache").join("gh").join("0a")),
            Some(MKDIR_FAILED),
            "gh's cache was created with no `~/.cache` to hold it"
        );
        assert_eq!(
            created(&cargo, home.join(".cargo").join("registry").join("index")),
            Some(MKDIR_FAILED),
            "cargo's registry was created with no `~/.cargo` to hold it"
        );
        assert!(!home.join(".cache").exists() && !home.join(".cargo").exists());

        std::fs::create_dir_all(home.join(".cache")).expect("the scratch home is writable");
        std::fs::create_dir_all(home.join(".cargo")).expect("the scratch home is writable");
        assert_eq!(
            created(&gh, home.join(".cache").join("gh").join("0a")),
            Some(0),
            "gh's cache was not created in `~/.cache`"
        );
        assert_eq!(
            created(&cargo, home.join(".cargo").join("registry").join("index")),
            Some(0),
            "cargo's registry was not created in `~/.cargo`"
        );
        assert_eq!(
            created(&gh, home.join(".cache").join("another-program")),
            Some(MKDIR_FAILED),
            "a directory beside gh's cache was created"
        );

        let _ = std::fs::remove_dir_all(&scratch);
    }

    /// The remote scope as the kernel holds it: what ssh reads to verify a host and offer a key
    /// is read, a host it has verified is added, to a `known_hosts` there or to one made in a
    /// `~/.ssh` that has none, and the private key beside them is not read,
    /// nor the directory holding it listed, nor a file written there that ssh or sshd later reads.
    #[test]
    fn a_remote_stage_reads_what_ssh_reads_and_never_a_private_key() {
        let (scratch, home, temporary) =
            a_home_and_a_temporary_directory("bravebot-sandbox-a-remote-stage");
        let ssh = home.join(".ssh");
        std::fs::create_dir_all(&ssh).expect("the scratch home is creatable");
        std::fs::write(ssh.join("config"), "Host *\n").expect("the scratch home is writable");
        std::fs::write(ssh.join("known_hosts"), "github.com ssh-ed25519 AAAA\n")
            .expect("the scratch home is writable");
        std::fs::write(ssh.join("id_ed25519"), "a private key")
            .expect("the scratch home is writable");
        std::fs::write(ssh.join("id_ed25519.pub"), "ssh-ed25519 AAAA")
            .expect("the scratch home is writable");
        let policy = crate::scope::Scope::Remote.grant(
            crate::base::base(crate::base::Prelude::MacOs, &temporary, None, Some(&home)),
            &home,
            None,
            &crate::signing::Place::default(),
        );
        let at = |path: PathBuf| path.display().to_string();
        let code = |program: &str, path: PathBuf| {
            exit_code_under(&policy, a_stage_for(&home), program, &[&at(path)])
        };

        for read in ["config", "known_hosts", "id_ed25519.pub"] {
            assert_eq!(
                code("/bin/cat", ssh.join(read)),
                Some(0),
                "{read} was not read"
            );
        }
        assert_eq!(
            exit_code_under(
                &policy,
                a_stage_for(&home),
                "/bin/sh",
                &[
                    "-c",
                    r#"printf 'a-host ssh-ed25519 AAAA\n' >> "$1""#,
                    "sh",
                    &at(ssh.join("known_hosts")),
                ],
            ),
            Some(0),
            "a verified host could not be added"
        );
        assert!(
            std::fs::read_to_string(ssh.join("known_hosts"))
                .expect("the scratch file is readable")
                .contains("a-host"),
            "the added host is not in the file"
        );
        assert_eq!(
            code("/bin/cat", ssh.join("id_ed25519")),
            Some(READ_FAILED),
            "the private key was read"
        );
        assert_eq!(
            code("/bin/ls", ssh.clone()),
            Some(READ_FAILED),
            "the directory holding the private key was listed"
        );
        for not_written in ["config", "authorized_keys"] {
            assert_eq!(
                code("/usr/bin/touch", ssh.join(not_written)),
                Some(TOUCH_FAILED),
                "{not_written} was written"
            );
        }
        assert!(!ssh.join("authorized_keys").exists());

        std::fs::remove_file(ssh.join("known_hosts")).expect("the scratch file is removable");
        assert_eq!(
            code("/usr/bin/touch", ssh.join("known_hosts")),
            Some(0),
            "an account with no known_hosts could not have one made"
        );
        assert!(ssh.join("known_hosts").is_file());

        let _ = std::fs::remove_dir_all(&scratch);
    }

    /// A public key the person's `~/.ssh/config` names, in a stage that reads the machine except
    /// its credential table: the kernel lets ssh read that file and still refuses the private key
    /// beside it, a public key the configuration does not name, and a file a link in `~/.ssh`
    /// leads to in another credential directory.
    #[test]
    fn a_remote_stage_reads_a_public_key_its_configuration_names_and_never_the_private_one() {
        let (scratch, home, temporary) =
            a_home_and_a_temporary_directory("bravebot-sandbox-a-named-public-key");
        let ssh = home.join(".ssh");
        std::fs::create_dir_all(&ssh).expect("the scratch home is creatable");
        std::fs::create_dir_all(home.join(".aws")).expect("the scratch home is creatable");
        std::fs::write(
            ssh.join("config"),
            "Host *\n  IdentityFile ~/.ssh/work\n  IdentityFile ~/.ssh/toward-aws.pub\n",
        )
        .expect("the scratch home is writable");
        for file in ["work", "work.pub", "unnamed.pub"] {
            std::fs::write(ssh.join(file), "a key").expect("the scratch home is writable");
        }
        std::fs::write(home.join(".aws/credentials.pub"), "a credential")
            .expect("the scratch home is writable");
        std::os::unix::fs::symlink(
            home.join(".aws/credentials.pub"),
            ssh.join("toward-aws.pub"),
        )
        .expect("the scratch home is writable");
        let policy = crate::scope::Scope::Remote.grant(
            crate::base::run_base(crate::base::Prelude::MacOs, &temporary, Some(&home), None),
            &home,
            None,
            &crate::signing::Place::default(),
        );
        let code = |path: PathBuf| {
            exit_code_under(
                &policy,
                a_stage_for(&home),
                "/bin/cat",
                &[&path.display().to_string()],
            )
        };

        assert_eq!(code(ssh.join("work.pub")), Some(0), "work.pub was not read");
        for refused in ["work", "unnamed.pub", "toward-aws.pub"] {
            assert_eq!(
                code(ssh.join(refused)),
                Some(READ_FAILED),
                "{refused} was read"
            );
        }

        let _ = std::fs::remove_dir_all(&scratch);
    }

    /// An ssh agent started for a test and ended with it.
    struct AnAgent(std::process::Child);

    impl Drop for AnAgent {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }

    /// SANDBOX-16: the signature a commit asks `ssh-keygen -Y sign` for, as the kernel holds it.
    /// The tool loads the public key `user.signingkey` names and asks the person's agent for the
    /// signature, so a stage that signs needs that one file and the agent's socket. Without the
    /// file it fails with "Couldn't load public key", without the socket with "Couldn't connect to
    /// agent", and with both it signs and still cannot read the private key beside the public one.
    #[test]
    fn a_stage_that_signs_loads_the_public_key_and_reaches_the_agent_never_the_private_key() {
        let (scratch, home, temporary) = a_home_and_a_temporary_directory("sg");
        let socket = scratch.join("s");
        if socket.as_os_str().len() > 100 {
            eprintln!(
                "skipped: {} is too long for a unix socket",
                socket.display()
            );
            let _ = std::fs::remove_dir_all(&scratch);
            return;
        }
        let keys = home.join(".ssh");
        std::fs::create_dir_all(&keys).expect("the scratch home is creatable");
        let private = keys.join("work");
        let public = keys.join("work.pub");
        let made = std::process::Command::new("/usr/bin/ssh-keygen")
            .args(["-q", "-t", "ed25519", "-N", "", "-f"])
            .arg(&private)
            .status()
            .expect("ssh-keygen is on macOS");
        assert!(made.success(), "ssh-keygen made no key");
        let _agent = AnAgent(
            std::process::Command::new("/usr/bin/ssh-agent")
                .args(["-D", "-a"])
                .arg(&socket)
                .stdout(std::process::Stdio::null())
                .spawn()
                .expect("ssh-agent is on macOS"),
        );
        for _ in 0..100 {
            if socket.exists() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        let added = std::process::Command::new("/usr/bin/ssh-add")
            .arg(&private)
            .env("SSH_AUTH_SOCK", &socket)
            .stderr(std::process::Stdio::null())
            .status()
            .expect("ssh-add is on macOS");
        assert!(added.success(), "the agent took no key");
        std::fs::write(
            home.join(".gitconfig"),
            format!(
                "[gpg]\n\tformat = ssh\n[user]\n\tsigningkey = {}\n",
                public.display()
            ),
        )
        .expect("the scratch home is writable");
        let message = temporary.join("message");
        std::fs::write(&message, "a commit").expect("the scratch directory is writable");

        let run_base =
            || crate::base::run_base(crate::base::Prelude::MacOs, &temporary, Some(&home), None);
        let environment = || a_stage_for(&home).with("SSH_AUTH_SOCK", &socket);
        let sign = |policy: &SandboxPolicy| {
            let _ = std::fs::remove_file(temporary.join("message.sig"));
            exit_code_under_with(
                policy,
                environment(),
                "/usr/bin/ssh-keygen",
                &[
                    "-Y",
                    "sign",
                    "-n",
                    "git",
                    "-f",
                    &public.display().to_string(),
                    &message.display().to_string(),
                ],
                crate::process::Streams {
                    stdin: crate::process::Stream::Null,
                    stdout: crate::process::Stream::Null,
                    stderr: crate::process::Stream::Inherited,
                },
            )
        };

        assert_ne!(sign(&run_base()), Some(0), "signed with no scope");
        let key_only = crate::scope::Scope::Signing.grant(
            run_base(),
            &home,
            None,
            &crate::signing::Place::default(),
        );
        assert_ne!(sign(&key_only), Some(0), "signed with no agent");
        let key_and_agent = key_only.allow_write(&socket);
        assert_eq!(sign(&key_and_agent), Some(0), "the signature failed");
        assert!(temporary.join("message.sig").exists());
        assert_eq!(
            exit_code_under(
                &key_and_agent,
                environment(),
                "/bin/cat",
                &[&private.display().to_string()],
            ),
            Some(READ_FAILED),
            "the private key was read"
        );

        let _ = std::fs::remove_dir_all(&scratch);
    }

    /// SANDBOX-16: a commit signed with a key a repository's configuration names, as the kernel
    /// holds it. The person's own configuration names no file, so the only way the stage reads
    /// `~/.ssh/repo.pub` is that the agent holds its key. A `.pub` for a key the agent does not
    /// hold is not readable, and the private key beside the held one never is.
    #[test]
    fn a_stage_that_signs_loads_a_public_key_the_agent_holds_and_no_other() {
        let (scratch, home, temporary) = a_home_and_a_temporary_directory("sh");
        let socket = scratch.join("s");
        if socket.as_os_str().len() > 100 {
            eprintln!(
                "skipped: {} is too long for a unix socket",
                socket.display()
            );
            let _ = std::fs::remove_dir_all(&scratch);
            return;
        }
        let keys = home.join(".ssh");
        std::fs::create_dir_all(&keys).expect("the scratch home is creatable");
        for name in ["repo", "unheld"] {
            let made = std::process::Command::new("/usr/bin/ssh-keygen")
                .args(["-q", "-t", "ed25519", "-N", "", "-f"])
                .arg(keys.join(name))
                .status()
                .expect("ssh-keygen is on macOS");
            assert!(made.success(), "ssh-keygen made no key");
        }
        let _agent = AnAgent(
            std::process::Command::new("/usr/bin/ssh-agent")
                .args(["-D", "-a"])
                .arg(&socket)
                .stdout(std::process::Stdio::null())
                .spawn()
                .expect("ssh-agent is on macOS"),
        );
        for _ in 0..100 {
            if socket.exists() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        let added = std::process::Command::new("/usr/bin/ssh-add")
            .arg(keys.join("repo"))
            .env("SSH_AUTH_SOCK", &socket)
            .stderr(std::process::Stdio::null())
            .status()
            .expect("ssh-add is on macOS");
        assert!(added.success(), "the agent took no key");
        std::fs::write(home.join(".gitconfig"), "[gpg]\n\tformat = ssh\n")
            .expect("the scratch home is writable");
        let message = temporary.join("message");
        std::fs::write(&message, "a commit").expect("the scratch directory is writable");

        let run_base =
            || crate::base::run_base(crate::base::Prelude::MacOs, &temporary, Some(&home), None);
        let environment = || a_stage_for(&home).with("SSH_AUTH_SOCK", &socket);
        let sign = |policy: &SandboxPolicy, key: &str| {
            let _ = std::fs::remove_file(temporary.join("message.sig"));
            exit_code_under_with(
                policy,
                environment(),
                "/usr/bin/ssh-keygen",
                &[
                    "-Y",
                    "sign",
                    "-n",
                    "git",
                    "-f",
                    &keys.join(key).display().to_string(),
                    &message.display().to_string(),
                ],
                crate::process::Streams {
                    stdin: crate::process::Stream::Null,
                    stdout: crate::process::Stream::Null,
                    stderr: crate::process::Stream::Inherited,
                },
            )
        };
        let without_the_agent = crate::scope::Scope::Signing
            .grant(run_base(), &home, None, &crate::signing::Place::default())
            .allow_write(&socket);
        let asking_the_agent = crate::scope::Scope::Signing
            .grant(
                run_base(),
                &home,
                None,
                &crate::signing::Place {
                    agent: Some(socket.clone()),
                    ..crate::signing::Place::default()
                },
            )
            .allow_write(&socket);

        assert_ne!(
            sign(&without_the_agent, "repo.pub"),
            Some(0),
            "signed with a key no one lent"
        );
        assert_eq!(
            sign(&asking_the_agent, "repo.pub"),
            Some(0),
            "the signature failed"
        );
        assert!(temporary.join("message.sig").exists());
        assert_ne!(
            sign(&asking_the_agent, "unheld.pub"),
            Some(0),
            "signed with a key the agent does not hold"
        );
        assert_eq!(
            exit_code_under(
                &asking_the_agent,
                environment(),
                "/bin/cat",
                &[&keys.join("repo").display().to_string()],
            ),
            Some(READ_FAILED),
            "the private key was read"
        );

        let _ = std::fs::remove_dir_all(&scratch);
    }
}
