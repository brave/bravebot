//! Where a name lands: expanding `~`, following a relative name up or down from the root,
//! confining the result, and refusing a spelling that is not the file it appears to be. These work
//! on typed names and the file system's answers about where a name lands (`canonicalize`,
//! `symlink_metadata`, `read_link`). None of it reads a file's bytes or gives anything a label.

use super::{Remedy, Workspace, WorkspaceError, names, within_stores};
use bravebot_core::spelling::to_key;
use bravebot_core::trust::is_absolute_key;
use std::ffi::OsString;
use std::path::{Component, Path, PathBuf};

/// Whether `path` is a network path, or a link on the way to it has one as its target, read one
/// link at a time and without following any of them (TRUST-18).
///
/// Asked before a call that follows a link: on Windows `canonicalize`, `metadata`, `is_file`,
/// `read_dir` and `open` on a link whose target is `\\host\share` connect to that host, and a
/// cloned repository chooses the target. Reads `read_link` and no file's bytes.
pub(crate) fn leads_to_a_network_path(path: &Path) -> bool {
    bravebot_filetype::network_path::reaches_a_network_path(path, |link| {
        std::fs::read_link(link).ok()
    })
}

/// Where a name lands once every link on the way is followed ([`Workspace::landing`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum LandsOn {
    /// The name it was typed as, or a name the workspace refuses, which a file tool refuses itself.
    Itself,
    /// Another name, spelled as [`Workspace::relative_display`] spells it.
    Elsewhere(String),
    /// A name that is not text. No rule can be written about it, and its lossy rendering is the
    /// name of a different file (PATH-001).
    NotText,
}

// Names a test has declared to land on a name that is not text, for a host whose volume cannot
// hold one (macOS refuses the bytes). Per thread, so tests that run side by side do not see each
// other's. Read only by `Workspace::landing`. Used by tests that run on unix only.
#[cfg(all(test, unix))]
thread_local! {
    static NOT_TEXT_FOR: std::cell::RefCell<Vec<String>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

/// Makes [`Workspace::landing`] answer [`LandsOn::NotText`] for `named` on this thread until the
/// returned value is dropped.
#[cfg(all(test, unix))]
pub(crate) fn landing_is_not_text_for(named: &str) -> NotTextFor {
    NOT_TEXT_FOR.with(|names| names.borrow_mut().push(named.to_string()));
    NotTextFor(named.to_string())
}

/// What [`landing_is_not_text_for`] returns.
#[cfg(all(test, unix))]
pub(crate) struct NotTextFor(String);

#[cfg(all(test, unix))]
impl Drop for NotTextFor {
    fn drop(&mut self) {
        NOT_TEXT_FOR.with(|names| {
            let mut names = names.borrow_mut();
            if let Some(at) = names.iter().position(|forced| *forced == self.0) {
                names.remove(at);
            }
        });
    }
}

impl LandsOn {
    /// The other name a rule is asked about, where there is one.
    pub(crate) fn name(&self) -> Option<&str> {
        match self {
            LandsOn::Elsewhere(name) => Some(name),
            LandsOn::Itself | LandsOn::NotText => None,
        }
    }

    /// Whether the landing is a name no rule can be written about.
    pub(crate) fn is_not_text(&self) -> bool {
        matches!(self, LandsOn::NotText)
    }
}

/// Whether the first component of `named` is exactly `~`.
pub(super) fn named_home(named: &str) -> bool {
    Path::new(named).components().next() == Some(Component::Normal(std::ffi::OsStr::new("~")))
}

/// `named` with a leading `~` replaced by `home`, or `None` where it does not start with one.
///
/// Only a whole first component counts, so `~notes/x` stays a relative path (CMD-5). A machine
/// naming no home refuses the `~` rather than reading it as a directory named `~` (CMDLINE-4).
///
/// Exported for a caller outside this crate that wants the same reading of `~` a file tool gets,
/// such as the terminal's `/cd` and `/add-dir` (CMDLINE-4): one function, so a `~` the person
/// types and a `~` the planner writes in a command line cannot come to resolve apart.
pub fn expand_home(named: &str, home: Option<&Path>) -> Result<Option<PathBuf>, &'static str> {
    if !named_home(named) {
        return Ok(None);
    }
    let path = Path::new(named);
    let home = home.ok_or("`~` stands for the home directory and this user has none")?;
    let rest = path.components().skip(1).collect::<PathBuf>();
    Ok(Some(match rest.as_os_str().is_empty() {
        true => home.to_path_buf(),
        false => home.join(rest),
    }))
}

/// Refuse a directory whose resolved name the trust map cannot key a rule under.
///
/// A directory is opened by handing the map the name it resolved to, and the map reads a name
/// without a leading slash as a path under the working directory (TRUST-18), where the rule
/// covering the project covers it. So a rule about a directory named any other way would be keyed
/// inside the project, and the answer given about the project at startup would decide files in a
/// directory nobody vouched for. Refusing is the fail-closed half of that clause, and it is here
/// rather than in the map because canonicalising a name is filesystem work.
///
/// Every door that opens a directory by name has to refuse it, `/cd` as much as `/add-dir`: the
/// working directory a map reads its relative names under is replaced by the destination, so one
/// the map cannot key would read every one of them under a name inside the project instead.
///
/// The name is spelled the way [`key_of`] spells it for the caller building the key, so the two
/// cannot disagree about whether the directory has one. A drive letter has one and a share does
/// not ([`bravebot_core::spelling::to_key`]).
pub(super) fn refuse_unkeyable(
    canonical: &Path,
    named: &str,
    backslash_separates: bool,
) -> Result<(), WorkspaceError> {
    match is_absolute_key(&to_key(&canonical.to_string_lossy(), backslash_separates)) {
        true => Ok(()),
        false => Err(WorkspaceError::Invalid {
            path: named.to_string(),
            reason: "is not spelled from '/', so no trust rule can be keyed under it",
        }),
    }
}

/// The most symlinks one path may be followed through by name before it is treated as a cycle.
///
/// A link the operating system can resolve is resolved by it, under a limit of its own. Only the
/// ones it will not resolve are followed here, and two of those in a row is already pathological.
pub(super) const MAX_LINKS_FOLLOWED: usize = 8;

/// Refuse a name Windows would read as something other than the one file it spells, on a host
/// that does: a stream, a device, a trailing dot or space, an 8.3 short name.
///
/// Asked about each name as typed, so the rules see the file the operation will open and not a
/// spelling of it. A short name is accepted in a root, which is a directory a person chose. The
/// host is a parameter so the refusal is exercised everywhere.
pub(super) fn refuse_misleading_names(
    path: &Path,
    named: &str,
    root: bool,
    windows: bool,
) -> Result<(), WorkspaceError> {
    if !windows {
        return Ok(());
    }
    let misleading = path.components().any(|component| match component {
        Component::Normal(name) => names::misleads(&name.to_string_lossy(), root),
        _ => false,
    });
    match misleading {
        true => Err(WorkspaceError::Invalid {
            path: named.to_string(),
            reason: "names something other than the file it spells on Windows",
        }),
        false => Ok(()),
    }
}

/// Where an operation on `path` would land, with every symlink on the way already followed.
///
/// A path that does not exist cannot be canonicalised, so the deepest ancestor that can is, and
/// the components that do not exist yet are appended to it. Those components are created by the
/// operation itself, so nothing can redirect them; the ones that already exist are resolved
/// before the comparison rather than after, which is what catches a directory symlink leaving
/// the tree. A link the operating system will not resolve is followed by name instead, since a
/// write follows a dangling one too and creates its target.
///
/// `None` where no destination can be named: a cycle, or an entry that is there and will not
/// resolve, including one whose directory cannot be searched. A caller confining an operation
/// refuses that, because it cannot say where the operation would go. So is a path that is a
/// network path, or goes through a link whose target is one, which Windows would connect to the
/// host of when the link is followed (TRUST-18). It is decided from the text of each target, read
/// one link at a time before any call follows it.
///
/// Says where an operation goes now, not where it goes when it happens. A caller that reads,
/// writes or removes at the answer opens it with [`bravebot_sandbox::beneath`], so on Unix a directory on
/// the way replaced by a link since the answer is refused rather than followed; elsewhere it is
/// followed (TRUST-10, Known costs).
pub(crate) fn destination(path: &Path) -> Option<PathBuf> {
    if leads_to_a_network_path(path) {
        return None;
    }
    let mut missing: Vec<OsString> = Vec::new();
    let mut existing = path.to_path_buf();
    let mut followed = 0usize;

    loop {
        // Asked about the entry rather than what it points at, so that a link with nothing at
        // the other end is not taken for a name nothing occupies.
        match existing.symlink_metadata() {
            Ok(entry) => {
                if let Ok(canonical) = existing.canonicalize() {
                    let mut resolved = canonical;
                    resolved.extend(missing.iter().rev());
                    return Some(resolved);
                }
                if !entry.is_symlink() || followed >= MAX_LINKS_FOLLOWED {
                    return None;
                }
                followed += 1;
                let target = existing.read_link().ok()?;
                existing = if target.is_absolute() {
                    target
                } else {
                    existing.parent()?.join(target)
                };
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                missing.push(existing.file_name()?.to_os_string());
                existing = existing.parent()?.to_path_buf();
            }
            // A component whose directory cannot be searched is not a free name either, and
            // treating it as one would name a destination for a link this cannot see.
            Err(_) => return None,
        }
    }
}

/// The path itself where something is there, else the nearest ancestor that exists, which is what a
/// path that is made later is judged by. `None` where no ancestor exists, so nothing can be said
/// about where the path would be.
pub(crate) fn nearest_existing(path: &Path) -> Option<&Path> {
    let mut judged = path;
    while !judged.exists() {
        judged = judged.parent()?;
    }
    Some(judged)
}

/// The part of `named` written below `opened`, for a name that reaches it through an ancestor.
///
/// The ancestor is matched on where it lands, so any spelling of the open directory is found, and
/// the shallowest one is taken: as much of the name as possible is left as it was written, since
/// what is under it is a name the map may hold a rule of its own about. Walking `ancestors` rather
/// than counted components is what keeps a Windows prefix whole, since `C:` alone names the current
/// directory on that drive and not its root.
///
/// `None` where no ancestor lands there, which is a link straight into the middle of the tree. Such
/// a name has no spelling under the recorded one, and taking the destination's instead is the
/// resolution [`Workspace::trust_key`] rules out.
pub(super) fn written_below(named: &Path, opened: &Path) -> Option<PathBuf> {
    let mut ancestors: Vec<&Path> = named.ancestors().collect();
    ancestors.reverse();
    for walked in ancestors {
        // A prefix that cannot be resolved is skipped rather than ending the search, since it is
        // this walk's own question and not the caller's.
        let Some(reached) = destination(walked) else {
            continue;
        };
        if reached == opened {
            return named.strip_prefix(walked).ok().map(PathBuf::from);
        }
    }
    None
}

impl Workspace {
    /// Whether a resolved path lands in a directory reached by its absolute name.
    ///
    /// The directories the user opened and the session's own. They are reached the same way and
    /// differ in who asked for them, so every test of where a path lands has to cover both or the
    /// session would be handed a directory it cannot write to.
    /// A directory a person opened counts for nothing where the settings keep the tools inside the
    /// root (PERM-16). Resolution is where that has to hold rather than only the door a directory is
    /// opened at: one already open when the restriction was read, which a resume reopening its own
    /// record is, would otherwise stay reachable for the rest of the session.
    pub(super) fn is_opened(&self, resolved: &Path) -> bool {
        let added = !self.reads_stay_inside()
            && self
                .added_directories()
                .iter()
                .any(|dir| resolved.starts_with(dir));
        added || self.scratch().is_some_and(|dir| resolved.starts_with(dir))
    }

    /// Whether a resolved path lands in the root or a directory reached by its absolute name.
    ///
    /// Reach only: the person's fact, rule and record stores can lie inside it and are refused separately
    /// ([`Workspace::in_the_stores`]) by the callers that stand for a file tool.
    pub(crate) fn lands_in_reach(&self, resolved: &Path) -> bool {
        resolved.starts_with(&self.root) || self.is_opened(resolved)
    }

    /// Whether an absolute path is one this workspace may touch.
    ///
    /// For a destination something else opens, which is what a redirection in a command line is:
    /// the plan names the file and the run opens it directly, so the confinement every other write
    /// goes through has to be applied to the path rather than to a call through here.
    ///
    /// The file need not exist yet, so the destination is what is tested rather than the name:
    /// the same test every write through this workspace gets, so the two cannot come apart.
    pub fn confines(&self, path: &Path) -> Result<(), WorkspaceError> {
        self.confines_as(path, None)
    }

    /// [`Workspace::confines`] for a destination the line writes, which is what a redirection is:
    /// where the permission mode reaches a path outside the workspace, a write is judged by the
    /// refusals that hold for one (PATHREQ-7).
    pub fn confines_writing(&self, path: &Path) -> Result<(), WorkspaceError> {
        self.confines_as(path, Some(true))
    }

    fn confines_as(&self, path: &Path, write: Option<bool>) -> Result<(), WorkspaceError> {
        let escapes = |remedy| WorkspaceError::Escapes {
            path: path.display().to_string(),
            remedy,
        };
        let resolved = destination(path).ok_or_else(|| escapes(Remedy::Nothing))?;
        if self.in_the_stores(&resolved) {
            return Err(escapes(self.state_directory_remedy(&resolved)));
        }
        if self.lands_in_reach(&resolved) || self.bypass_reaches(&resolved, write) {
            return Ok(());
        }
        Err(escapes(self.remedy_for_destination(path, &resolved)))
    }

    /// What a person can do so that `path`, which lands on `resolved` outside every opened
    /// directory, is reached: the remedy the file tools give for an absolute path
    /// ([`Workspace::remedy_outside`]), since the destination is tested where it lands and opening
    /// that directory makes the same path pass (TRUST-10, CMDLINE-5).
    ///
    /// [`Remedy::Nothing`] where the path, with each `..` taken out of the text, is written inside
    /// the root or an opened directory and still lands outside them: a link carries it out, and the
    /// directory a sentence would name is not the one the path is written in. Also where a `..`
    /// climbs off the top of the file system, which the kernel reads as the top itself, or the path
    /// lands on a name that is not UTF-8, which a sentence cannot spell, as the file tools do.
    /// Decided from the path the line spelled and where the file system says it leads, never from
    /// what a file holds.
    fn remedy_for_destination(&self, path: &Path, resolved: &Path) -> Remedy {
        if resolved.to_str().is_none() {
            return Remedy::Nothing;
        }
        if self.written_in_reach(path) != Some(false) {
            return Remedy::Nothing;
        }
        self.remedy_outside(resolved)
    }

    /// Whether `path`, with each `..` taken out of the text, is written inside the root or an
    /// opened directory, whatever it lands on. `None` where a `..` climbs off the top of the file
    /// system, which the kernel reads as the top itself.
    ///
    /// The one test of what a path says, as opposed to where it lands, that a refusal for a link
    /// reads: the redirection route ([`Workspace::remedy_for_destination`]) and the file tools'
    /// absolute route ([`Workspace::remedy_for_absolute`]) both ask it, so the two cannot disagree
    /// about which paths a link carried out. Decided from the text of the path and the directories
    /// that are open, never from the file system below them or from what a file holds.
    fn written_in_reach(&self, path: &Path) -> Option<bool> {
        let mut written = PathBuf::new();
        for component in path.components() {
            match component {
                Component::ParentDir => {
                    if !written.pop() {
                        return None;
                    }
                }
                Component::CurDir => {}
                other => written.push(other),
            }
        }
        Some(self.lands_in_reach(&written))
    }

    /// Other names of the file something else opens at the absolute `path`, spelled as
    /// [`Workspace::relative_display`] spells them.
    ///
    /// [`Workspace::landing`] resolves a name as the file tools do, which refuses a `..` inside
    /// the root, so it gives no second name for `config/sub/../app.env`. A rule is about the file
    /// (PERM-7), and it can be written in either of two names here. One is the spelling with each
    /// `..` taken out ([`Workspace::climbed`]), which is the rule's own name where a link is on
    /// the way (`config` a link, or `app.env` one). The other is where the path lands once
    /// everything is followed, as [`Workspace::confines`] tests it, which is the only name there is
    /// where a `..` leaves a link.
    pub(crate) fn names_reached(&self, path: &Path) -> Vec<String> {
        self.paths_reached(path)
            .iter()
            .map(|reached| self.relative_display(reached))
            .collect()
    }

    /// The paths [`Workspace::names_reached`] spells, before they are spelled. A caller that
    /// decides on a name checks each with `to_str` first, since the spelling of one that is not
    /// UTF-8 is the name of a different file (PATH-001).
    pub(crate) fn paths_reached(&self, path: &Path) -> Vec<PathBuf> {
        self.climbed(path)
            .into_iter()
            .chain(destination(path))
            .collect()
    }

    /// Refuse an absolute path something else opens where Windows would read a name in it as
    /// another file (PERM-7), the names [`Workspace::resolve`] refuses in a file tool's path.
    ///
    /// A redirection in a command line is such a path, read or written. The open directory it
    /// lands in may be spelled by a short name, which names that one directory, and the rules are
    /// asked about the file under the name it reaches as well ([`Workspace::names_reached`]). What
    /// is written below that directory may not be, and a path that reaches no open directory
    /// through an ancestor of its own, because it lands in none or arrives through a link into the
    /// middle of one, is exempt nowhere.
    pub(crate) fn refuse_misleading(&self, path: &Path) -> Result<(), WorkspaceError> {
        self.refuse_misleading_on(path, self.windows_names)
    }

    /// [`Workspace::refuse_misleading`] with the host supplied, so either answer is exercised.
    pub(super) fn refuse_misleading_on(
        &self,
        path: &Path,
        windows: bool,
    ) -> Result<(), WorkspaceError> {
        if !windows {
            return Ok(());
        }
        let named = path.display().to_string();
        let below = destination(path)
            .and_then(|resolved| self.landed_in(&resolved))
            .and_then(|opened| written_below(path, &opened));
        let Some(below) = below else {
            return refuse_misleading_names(path, &named, false, windows);
        };
        refuse_misleading_names(path, &named, true, windows)?;
        refuse_misleading_names(&below, &named, false, windows)
    }

    /// Resolve a path against the workspace.
    ///
    /// A relative path always means the primary root. An absolute path is legal only inside a
    /// directory the user added by name, and is refused otherwise: an absolute path was refused
    /// outright before `/add-dir` existed, and naming a directory is what makes one reachable.
    ///
    /// A `..` is resolved only into a directory that is open, and then as the absolute path it
    /// lands on, which is checked as any other ([`Workspace::climb_lands`]). A `..` through a link,
    /// or that lands inside the root, is refused: taking it out there would admit a path that
    /// climbs out of the root and back in by its own name, which lands inside and would pass a
    /// test on where it lands.
    ///
    /// Containment is then decided against where the path lands and not against how it is spelled,
    /// so it holds for a path that does not exist yet: a write creates what it names, and a
    /// directory symlink on the way out of the tree would otherwise carry the bytes outside a
    /// lexical test that saw nothing wrong. What comes back is that destination, so a caller that
    /// needs the file rather than the name has it.
    pub(crate) fn resolve(&self, relative: &str) -> Result<PathBuf, WorkspaceError> {
        let resolved = self.resolve_with_home(relative, self.home.as_deref())?;
        let store_path = match self.in_the_stores(&resolved) {
            true => Some(resolved.clone()),
            false => self.spelled_in_the_stores(relative),
        };
        if let Some(store_path) = store_path {
            return Err(WorkspaceError::Escapes {
                path: relative.to_string(),
                remedy: self.state_directory_remedy(&store_path),
            });
        }
        Ok(resolved)
    }

    /// The remedy for a path in the person's facts, rules, condition records, procedure records or
    /// home rules file, or in the session records specifically, which get their own wording since a
    /// program a `run` starts still reads them (RECALL-8, SANDBOX-12). Chosen only to word a refusal [`Workspace::in_the_stores`]
    /// already decided; it never widens or narrows what is refused.
    pub(super) fn state_directory_remedy(&self, resolved: &Path) -> Remedy {
        match self.in_the_sessions_store(resolved) {
            true => Remedy::StateDirectorySessions,
            false => Remedy::StateDirectory,
        }
    }

    /// Whether a resolved path is in the session records specifically, as opposed to the facts,
    /// rules or home rules file [`Workspace::in_the_stores`] also refuses. Asked only to choose the
    /// wording of a refusal already decided.
    fn in_the_sessions_store(&self, resolved: &Path) -> bool {
        self.state
            .as_deref()
            .is_some_and(|state| within_stores(&[Self::sessions_store(state)], resolved))
    }

    /// The directory under `state` that holds session records, as a path lands on it (SANDBOX-12).
    fn sessions_store(state: &Path) -> PathBuf {
        destination(&state.join("sessions")).unwrap_or_else(|| state.join("sessions"))
    }

    /// `relative`, as it is spelled and before any link in it is followed, joined to the root,
    /// where that is in a store or is the home rules file under some spelling of its name
    /// (RECALL-8). `None` otherwise.
    ///
    /// [`Workspace::in_the_stores`] is asked of where a name lands, so a link named `agents.md`
    /// that leads elsewhere lands outside the stores on a volume that tells `agents.md` and
    /// `AGENTS.md` apart. The spec refuses the link by its name, and this is that test. Only the
    /// typed name is compared with the store names, so nothing a file holds is read.
    fn spelled_in_the_stores(&self, relative: &str) -> Option<PathBuf> {
        let expanded = self.spelled(relative, self.home.as_deref()).ok()?;
        let candidate = expanded.as_deref().unwrap_or_else(|| Path::new(relative));
        let joined = self.root.join(candidate);
        self.in_the_stores(&joined).then_some(joined)
    }

    /// The directories under `state` that hold the person's facts, rules and condition records, as
    /// a path lands on them: the facts, `projects`, which holds each project's `rules.md`, facts
    /// and records, and `ctr`, the records kept for every project.
    pub(crate) fn stores_in(state: &Path) -> Vec<PathBuf> {
        ["facts", "projects", "ctr"]
            .into_iter()
            .map(|name| destination(&state.join(name)).unwrap_or_else(|| state.join(name)))
            .collect()
    }

    /// What under `state` the file tools refuse, as a path lands on it: the fact, rule and
    /// condition record stores of
    /// [`Workspace::stores_in`], `procedures`, which holds the person's procedure records and their
    /// decisions on them, the one file `~/.bravebot/AGENTS.md` that holds the person's rules for
    /// every project, `sessions`, which holds every session's record (RECALL-8, PROCMEM-2),
    /// `recipes`, which holds the plans a person wrote to be run as they are (RECIPE-2), and the
    /// answers about the other agents' skill directories (INSTR-18). A rewind writes back into
    /// `stores_in` alone, since nothing in bravebot writes a procedure record.
    pub(crate) fn refused_in(state: &Path) -> Vec<PathBuf> {
        let mut refused = Self::stores_in(state);
        refused.extend(
            [
                "procedures",
                crate::preamble::AGENTS_FILE,
                "sessions",
                crate::recipe::DIRECTORY,
                crate::shared_skills::FILE,
            ]
            .into_iter()
            .map(|name| destination(&state.join(name)).unwrap_or_else(|| state.join(name))),
        );
        refused
    }

    /// Whether a resolved path is in the person's fact, rule, condition record or procedure record
    /// stores, is their home rules file, or is in the session records (RECALL-8).
    pub(crate) fn in_the_stores(&self, resolved: &Path) -> bool {
        within_stores(&self.stores, resolved)
    }

    /// The stores [`Self::in_the_stores`] asks about, for a mark of the tree taken after this
    /// borrow of the workspace has ended (a background job's, GROUND-1).
    pub(crate) fn stores(&self) -> &[std::path::PathBuf] {
        &self.stores
    }

    /// Stand in for the state directory, so a test does not depend on whose machine it runs on.
    #[cfg(test)]
    #[must_use]
    pub(crate) fn with_state(mut self, state: &Path) -> Self {
        self.stores = Self::refused_in(state);
        self.state = Some(state.to_path_buf());
        self
    }

    /// `named` with a leading `~` spelled out as the home directory, and as given otherwise,
    /// including where no home is known, which [`Workspace::resolve`] refuses.
    ///
    /// For a caller that hands a path to something that does not resolve it as the file tools do:
    /// a `deny` rule is anchored at the home directory and never matches the spelling `~/x`, and
    /// a watch is looked at later from a working directory that may have moved, where `~/x` reads
    /// as relative and the watch is ended.
    #[must_use]
    pub fn expanded(&self, named: &str) -> String {
        match self.spelled(named, self.home.as_deref()) {
            Ok(Some(path)) => path.to_string_lossy().into_owned(),
            _ => named.to_string(),
        }
    }

    /// `named` as the absolute path it is resolved as, where that is not how it was written: a
    /// leading `~` spelled out, or the `..` of a path that climbs out of the root taken out
    /// ([`Workspace::climb_lands`]). `None` where the name stands as written.
    pub(super) fn spelled(
        &self,
        named: &str,
        home: Option<&Path>,
    ) -> Result<Option<PathBuf>, &'static str> {
        let expanded = expand_home(named, home)?;
        let candidate = expanded.as_deref().unwrap_or_else(|| Path::new(named));
        Ok(self.climb_lands(candidate).or(expanded))
    }

    /// `named` as the absolute path of the open directory a `..` in it lands in, where the call
    /// is to be reported under that spelling, and `None` for any other name, including a `~`
    /// with no `..` (whose messages keep the spelling that was written) and a `..` that is
    /// refused.
    pub(crate) fn climbed_to(&self, named: &str) -> Option<String> {
        let expanded = expand_home(named, self.home.as_deref()).ok()?;
        let candidate = expanded.as_deref().unwrap_or_else(|| Path::new(named));
        let lands = self.climb_lands(candidate)?;
        self.is_opened(&destination(&lands)?)
            .then(|| lands.to_string_lossy().into_owned())
    }

    /// Stand in for the environment's home directory, so a test does not depend on whose machine
    /// it runs on. The directory set is what every leading `~` stands for, what a `~` in a shared
    /// skill directory resolves against (INSTR-17), and what the refusal of a credential location
    /// in `/add-dir` reads (SANDBOX-18).
    #[doc(hidden)]
    #[must_use]
    pub fn with_home(mut self, home: Option<PathBuf>) -> Self {
        self.home = home;
        self
    }

    /// [`Workspace::resolve`] with the home directory a leading `~` stands for supplied, so the
    /// rule is testable without whose machine the test runs on.
    ///
    /// A first component that is exactly `~` is the person's home directory, expanded before any
    /// check is made so what follows sees an absolute path like any other: reachable only inside
    /// an opened directory, and refused otherwise. A `..` that lands in an opened directory is
    /// taken out the same way. Messages keep the spelling that was written.
    pub(super) fn resolve_with_home(
        &self,
        relative: &str,
        home: Option<&Path>,
    ) -> Result<PathBuf, WorkspaceError> {
        // Before `spelled`, which asks the file system about a name that climbs, and before
        // anything else does: Windows connects to the host a network path names when it is asked
        // about it, so the name is refused from its text alone.
        if bravebot_filetype::network_path::is_network_path(relative) {
            return Err(WorkspaceError::Escapes {
                path: relative.to_string(),
                remedy: Remedy::Nothing,
            });
        }
        let expanded = self
            .spelled(relative, home)
            .map_err(|reason| WorkspaceError::Invalid {
                path: relative.to_string(),
                reason,
            })?;
        let candidate = expanded.as_deref().unwrap_or_else(|| Path::new(relative));

        if candidate.is_absolute() {
            return self.resolve_added(candidate, relative);
        }

        for component in candidate.components() {
            match component {
                Component::ParentDir => {
                    return Err(self.refuse_climb(candidate, relative));
                }
                Component::Prefix(_) | Component::RootDir => {
                    return Err(WorkspaceError::Invalid {
                        path: relative.to_string(),
                        reason: "must not name a root or drive",
                    });
                }
                Component::CurDir | Component::Normal(_) => {}
            }
        }

        refuse_misleading_names(candidate, relative, false, cfg!(windows))?;

        let escapes = || WorkspaceError::Escapes {
            path: relative.to_string(),
            remedy: Remedy::Nothing,
        };
        let resolved = destination(&self.root.join(candidate)).ok_or_else(escapes)?;
        if !resolved.starts_with(&self.root) {
            return Err(escapes());
        }
        Ok(resolved)
    }

    /// Where `named` lands, as [`LandsOn`] says: on itself, on another name spelled as
    /// [`Workspace::relative_display`] spells it, or on a name that is not text.
    ///
    /// A permission rule is written about a file (PERM-7), and a name reaches the file it lands on
    /// by more routes than its own spelling: a symbolic link, a case variant on a volume that
    /// ignores case, an 8.3 short name. A landing that is not text has no spelling a rule can be
    /// written about, and a lossy spelling would give the rules of its lookalike (PATH-003), so it
    /// is [`LandsOn::NotText`] and not a name. The caller treats it as it treats a walk for other
    /// names that gave up: a call is refused while a rule about a path is in force, a write asks,
    /// and the trust map reads the file as untrusted. [`LandsOn::Itself`] is also the answer where
    /// [`Workspace::resolve`] refuses the name. A file tool resolves the name and so refuses it on
    /// its own; a path something else opens has to be held to [`Workspace::confines`] and
    /// [`Workspace::refuse_misleading`] instead.
    ///
    /// Asked of the file system, not of any file's contents, and it is only ever used to ask the
    /// rules a second question, so the answer can add a refusal or an approval and can never
    /// remove one.
    pub(crate) fn landing(&self, named: &str) -> LandsOn {
        #[cfg(all(test, unix))]
        if NOT_TEXT_FOR.with(|names| names.borrow().iter().any(|forced| forced == named)) {
            return LandsOn::NotText;
        }
        match self.resolve(named) {
            Ok(resolved) => self.landing_on(named, &resolved),
            Err(_) => LandsOn::Itself,
        }
    }

    /// [`Workspace::landing`] for a name that resolved to `resolved`, so a test can give it a
    /// destination that is not text on a host whose file system cannot hold one.
    pub(super) fn landing_on(&self, named: &str, resolved: &Path) -> LandsOn {
        if resolved.to_str().is_none() {
            return LandsOn::NotText;
        }
        let landed = self.relative_display(resolved);
        let typed = Path::new(named)
            .components()
            .filter(|component| !matches!(component, Component::CurDir));
        if Path::new(&landed).components().eq(typed) {
            LandsOn::Itself
        } else {
            LandsOn::Elsewhere(landed)
        }
    }

    /// `named` spelled relative to the workspace root, without asking the file system: `./docs/a.md`
    /// and `<root>/docs/a.md` are `docs/a.md`, and a link is not followed.
    ///
    /// `None` for an absolute name that is not under the root as written, which has no
    /// workspace-relative spelling; [`Workspace::landing`] is the name it reaches.
    ///
    /// The comparison is of the bytes of the name and the root, by design and unlike
    /// [`Workspace::below_root`], so an absolute name that spells the root in another Unicode form
    /// is `None` as well. The one caller, the write walk of `refuse_denied_path_as`, then judges
    /// such a name as the absolute name it is, which a definition's `writes:` limit does not cover,
    /// so the write is refused (DELEGATE-28). The answer can only add a refusal there.
    pub(crate) fn spelled_in_workspace(&self, named: &str) -> Option<String> {
        let expanded = self.expanded(named);
        let path = Path::new(&expanded);
        if path.is_absolute() && !path.starts_with(&self.root) {
            return None;
        }
        let plain: PathBuf = path
            .components()
            .filter(|component| !matches!(component, Component::CurDir))
            .collect();
        Some(self.relative_display(&plain))
    }

    /// Resolve an absolute path, which is legal only inside a directory reached by its absolute
    /// name: one the user added, or the session's own.
    ///
    /// The containment test is against where the path lands, so a symlink inside an added
    /// directory pointing elsewhere is refused exactly as one in the primary root is, whether or
    /// not the file it names exists yet.
    ///
    /// The remedy is chosen from the path as written as well as from where it lands
    /// ([`Workspace::remedy_for_absolute`]): a path written inside the root or an opened directory
    /// that a link carries out is refused with [`Remedy::Nothing`] whatever the link leads to.
    ///
    /// A path that lands in the state directory's stores is worded by [`Workspace::in_the_stores`]
    /// and [`Workspace::state_directory_remedy`] before [`Workspace::remedy_for_absolute`] is asked,
    /// the same as [`Workspace::resolve`] words it for a relative path: typed as an absolute path,
    /// `~/.bravebot/sessions/...` would otherwise read the generic credential-location wording
    /// `remedy_for_absolute` falls back to, which says nothing of `run` still reaching it.
    fn resolve_added(&self, candidate: &Path, named: &str) -> Result<PathBuf, WorkspaceError> {
        if candidate
            .components()
            .any(|c| matches!(c, Component::ParentDir))
        {
            return Err(self.refuse_climb(candidate, named));
        }

        refuse_misleading_names(candidate, named, true, cfg!(windows))?;

        let escapes = |remedy| WorkspaceError::Escapes {
            path: named.to_string(),
            remedy,
        };
        let resolved = destination(candidate).ok_or_else(|| escapes(Remedy::Nothing))?;
        if !self.is_opened(&resolved) && !self.bypass_reaches(&resolved, None) {
            let remedy = if self.in_the_stores(&resolved) {
                self.state_directory_remedy(&resolved)
            } else {
                self.remedy_for_absolute(candidate, &resolved)
            };
            return Err(escapes(remedy));
        }
        if let Some(below) = self
            .landed_in(&resolved)
            .and_then(|opened| written_below(candidate, &opened))
        {
            refuse_misleading_names(&below, named, false, cfg!(windows))?;
        }
        Ok(resolved)
    }

    /// [`Workspace::resolve`], and for a read alone also a file under the directory of a skill of the
    /// user's own that was loaded this turn.
    ///
    /// Only where the name is absolute and lands, once links are followed, inside one of `skills`:
    /// a file beside the loaded `SKILL.md`, which is the reach `load_skill` offers. Never for a
    /// write, an edit or a listing, which resolve through [`Workspace::resolve`] and refuse the
    /// directory as before, since a file there is the user's own configuration and an instruction
    /// the next session trusts. Never where a settings layer kept the file tools inside the
    /// workspace (PERM-16). The directories are the driver's, named by a load that already
    /// happened, so nothing a file or a planner said widens this.
    pub(super) fn resolve_for_reading(
        &self,
        relative: &str,
        skills: &[PathBuf],
    ) -> Result<PathBuf, WorkspaceError> {
        let refused = match self.resolve(relative) {
            Ok(resolved)
                if Self::leaves_loaded_skill(relative, &resolved, skills, self.home.as_deref()) =>
            {
                WorkspaceError::Escapes {
                    path: relative.to_string(),
                    remedy: Remedy::Nothing,
                }
            }
            Ok(resolved) => return Ok(resolved),
            Err(refused) => refused,
        };
        if self.reads_stay_inside() || skills.is_empty() {
            return Err(refused);
        }
        let Ok(expanded) = expand_home(relative, self.home.as_deref()) else {
            return Err(refused);
        };
        let candidate = expanded.as_deref().unwrap_or_else(|| Path::new(relative));
        if !candidate.is_absolute()
            || candidate
                .components()
                .any(|part| matches!(part, Component::ParentDir))
        {
            return Err(refused);
        }
        let Some(resolved) = destination(candidate) else {
            return Err(refused);
        };
        let inside = skills.iter().any(|directory| {
            destination(directory).is_some_and(|landed| resolved.starts_with(landed))
        });
        if inside { Ok(resolved) } else { Err(refused) }
    }

    /// Whether `named`, spelled inside the directory of a loaded skill, lands outside it once links
    /// are followed.
    ///
    /// The policy labels such a name by provenance, from its spelling alone (LOAD-5), so a link
    /// from the directory into one this workspace opened would hand a file the trust map has not
    /// vouched for to the planner as the user's own. `resolved` is where [`Workspace::resolve`]
    /// says the name lands, and it accepts any opened directory.
    fn leaves_loaded_skill(
        named: &str,
        resolved: &Path,
        skills: &[PathBuf],
        home: Option<&Path>,
    ) -> bool {
        let Ok(expanded) = expand_home(named, home) else {
            return false;
        };
        let candidate = expanded.as_deref().unwrap_or_else(|| Path::new(named));
        if !candidate.is_absolute()
            || candidate
                .components()
                .any(|part| matches!(part, Component::ParentDir))
        {
            return false;
        }
        let mut spelled_in = skills
            .iter()
            .filter(|directory| candidate.starts_with(directory))
            .peekable();
        spelled_in.peek().is_some()
            && !spelled_in.any(|directory| {
                destination(directory).is_some_and(|landed| resolved.starts_with(landed))
            })
    }

    /// The remedy for an absolute `candidate`, with no `..` in it, that lands on `resolved`, which no
    /// opened directory holds (TRUST-10).
    ///
    /// [`Remedy::Nothing`] where the path is written inside the root or an opened directory and
    /// still lands outside the opened ones: a link carries it out, and the directory a sentence
    /// would name is not the one the path is written in, so opening it would not make this path
    /// work. That holds whatever the link leads to, so no sentence is chosen from the landing for
    /// such a path, and a link planted in a directory cannot pick the advice the planner reads. A
    /// path written inside the root that lands inside it is the exception, since it is told so
    /// ([`Remedy::Inside`]) and the relative path reaches the file.
    ///
    /// Every other path is written outside every directory that is reached, and is given
    /// [`Workspace::remedy_outside`]. Decided from the path as written and from where the file
    /// system says it leads, never from what a file holds.
    fn remedy_for_absolute(&self, candidate: &Path, resolved: &Path) -> Remedy {
        let written_in_reach = self.written_in_reach(candidate) == Some(true);
        let stays_in_root = candidate.starts_with(&self.root) && resolved.starts_with(&self.root);
        if written_in_reach && !stays_in_root {
            return Remedy::Nothing;
        }
        self.remedy_outside(resolved)
    }

    /// What a person can do so that `resolved`, which no opened directory holds, is reached.
    /// Inside the root a directory cannot be opened, and the relative path reaches the file.
    ///
    /// For a path written outside every directory that is reached, so that the directory it lands
    /// in is the one it names. A path a link carries out of one is given
    /// [`Workspace::remedy_for_absolute`] instead, which offers nothing.
    ///
    /// The directory to open is `resolved` itself where it is a directory, and the directory it is
    /// in for a file or for a name nothing is at yet. A directory that is or lies inside a
    /// credential location or a persistence location is refused by
    /// [`Workspace::resolve_directory`], so none is offered, and the remedy says which of the two
    /// it is, and whether `resolved` names the location itself ([`Remedy::Credential`],
    /// [`Remedy::CredentialItself`], [`Remedy::Persistence`], [`Remedy::PersistenceItself`]). The
    /// warning about checkouts is asked of that directory.
    fn remedy_outside(&self, resolved: &Path) -> Remedy {
        if resolved.starts_with(&self.root) {
            return Remedy::Inside;
        }
        if self.reads_stay_inside() {
            return Remedy::Kept;
        }
        let itself = resolved.is_dir();
        let to_open = if itself {
            Some(resolved)
        } else {
            resolved.parent()
        };
        if let (Some(directory), Some(home)) = (to_open, self.home.as_deref()) {
            let held_back = if bravebot_sandbox::rules::inside_a_credential_location(
                directory,
                home,
                self.state.as_deref(),
            ) {
                Some(if itself {
                    Remedy::CredentialItself
                } else {
                    Remedy::Credential
                })
            } else if bravebot_sandbox::rules::inside_a_persistence_location(directory, home) {
                Some(if itself {
                    Remedy::PersistenceItself
                } else {
                    Remedy::Persistence
                })
            } else {
                None
            };
            if let Some(held_back) = held_back {
                return held_back;
            }
        }
        let ends_checkouts = to_open.is_some_and(|directory| self.ends_checkouts(directory));
        match (itself, ends_checkouts) {
            (false, false) => Remedy::Open,
            (false, true) => Remedy::OpenEndsCheckouts,
            (true, false) => Remedy::OpenItself,
            (true, true) => Remedy::OpenItselfEndsCheckouts,
        }
    }

    /// Where a path with a `..` in it lands once each `..` is taken out, for a path that leaves
    /// the root: the absolute spelling its file is reached by, which is then resolved and confined
    /// as any other absolute path, so this decides how a name is spelled and nothing more.
    ///
    /// `None` for a path [`Workspace::climbed`] leaves alone, for one that lands inside the root,
    /// which the relative spelling reaches, and for one that lands on a name that is not UTF-8.
    /// The key, the rules and the result carry the absolute spelling as text, and a lossy one would
    /// name a different file.
    fn climb_lands(&self, candidate: &Path) -> Option<PathBuf> {
        let lands = self.climbed(candidate)?;
        (!lands.starts_with(&self.root) && lands.to_str().is_some()).then_some(lands)
    }

    /// `candidate`, against the root, with each `..` taken out of the text against the entry
    /// before it, which is what the kernel does with it wherever that entry is not a link.
    ///
    /// `None` for a path with no `..`, for one whose `..` leaves a link (where the kernel would
    /// follow the link and the text would not), and for one that climbs off the top of the file
    /// system. `None` as well for a network path, which is judged from its text: asking the file
    /// system about one connects to its host on Windows, and `expanded`, `climbed_to`,
    /// `paths_reached` and `resolve` all come through here.
    fn climbed(&self, candidate: &Path) -> Option<PathBuf> {
        if bravebot_filetype::network_path::is_network_path(candidate) {
            return None;
        }
        if !candidate
            .components()
            .any(|component| matches!(component, Component::ParentDir))
        {
            return None;
        }
        let mut lands = PathBuf::new();
        for component in self.root.join(candidate).components() {
            match component {
                Component::ParentDir => {
                    let through_a_link = lands
                        .symlink_metadata()
                        .is_ok_and(|found| found.file_type().is_symlink());
                    if through_a_link || !lands.pop() {
                        return None;
                    }
                }
                Component::CurDir => {}
                other => lands.push(other.as_os_str()),
            }
        }
        Some(lands)
    }

    /// The refusal of a path with a `..` that [`Workspace::climb_lands`] does not take out.
    ///
    /// A path whose `..` is taken out of the text and lands inside the root does not leave the
    /// workspace, and the relative spelling without the `..` reaches its file, so the planner is
    /// told that ([`Remedy::InsideClimb`]). Any other is offered nothing, since no directory a
    /// person opens makes such a path reach its file.
    fn refuse_climb(&self, candidate: &Path, named: &str) -> WorkspaceError {
        let remedy = if self
            .climbed(candidate)
            .is_some_and(|lands| lands.starts_with(&self.root))
        {
            Remedy::InsideClimb
        } else {
            Remedy::Nothing
        };
        WorkspaceError::Escapes {
            path: named.to_string(),
            remedy,
        }
    }
}
