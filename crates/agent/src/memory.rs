//! A definition's memory: one file in the working directory, and the record of the ones a write
//! left untrusted.
//!
//! A definition with `memory: project` or `memory: local` keeps its memory in
//! `.bravebot/memory/<name>.md` under the working directory ([MEMORY-2]). A run is told where that
//! file is and what the trust map says of it, and reads it itself ([MEMORY-4]): nothing here reads
//! its bytes.
//!
//! # The record
//!
//! The map belongs to the session, so a fresh one forgets what an earlier session's writes left
//! untrusted. For a memory that does not hold, since every run under its definition is told to read
//! it ([MEMORY-5]). A write that leaves a memory's path untrusted is therefore recorded before it
//! lands, in `~/.bravebot/untrusted`, one file per directory keyed as the remembered answers to the
//! startup question are ([`crate::trusted`]). Every turn distrusts each path the record names, and a
//! path leaves it when a session trusts it again.
//!
//! The record can only distrust. It is kept with the person's own configuration rather than in the
//! checkout, so nothing in the checkout can take a line out of it, and a line this build cannot read
//! names nothing. It is kept in an incognito session too, since it names a path and nothing a person
//! typed ([INCOG-8]).
//!
//! [MEMORY-2]: ../../../docs/specs/definition-memory.md
//! [MEMORY-4]: ../../../docs/specs/definition-memory.md
//! [MEMORY-5]: ../../../docs/specs/definition-memory.md
//! [INCOG-8]: ../../../docs/specs/incognito.md

pub mod records;

use crate::granted::WrittenPath;
use crate::workspace::Workspace;
use bravebot_core::event::Sink;
use bravebot_core::policy::Policy;
use bravebot_core::trust::CaseSource;
use std::borrow::Cow;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

/// The directory a memory is kept in, under the working directory.
const MEMORY: &str = ".bravebot/memory";

/// The directory the desktop kept a bot's memory in before bots had definitions, under the bot's
/// folder ([MEMORY-11]).
///
/// [MEMORY-11]: ../../../docs/specs/definition-memory.md
const LEGACY: &str = ".bravebot-ui/bots";

/// The directory the record lives in, inside the state directory, beside the kept answers.
const UNTRUSTED: &str = "untrusted";

/// The directory the memories a person withdrew are recorded in, beside the record of untrusted
/// paths ([MEMORY-15]).
///
/// [MEMORY-15]: ../../../docs/specs/definition-memory.md
const WITHDRAWN: &str = "withdrawn";

/// The longest name a memory may be kept under.
pub(crate) const LONGEST: usize = 64;

/// Held across every change to a record. A run and its delegates record and trust again at once,
/// and a rewrite taking one path out would otherwise drop a line appended while it ran.
static CHANGING: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Whether `name` may name a memory ([MEMORY-3]).
///
/// Lowercase letters and digits, in runs joined by single hyphens, at most 64 characters. A name
/// that cannot traverse is the floor, and lowercase is for a filesystem that folds case, where two
/// definitions differing only in case would share one file.
///
/// [MEMORY-3]: ../../../docs/specs/definition-memory.md
pub fn is_a_slug(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= LONGEST
        && name.split('-').all(|run| {
            !run.is_empty()
                && run
                    .bytes()
                    .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit())
        })
}

/// The memory of the definition `name`, relative to the working directory.
pub fn relative(name: &str) -> String {
    format!("{MEMORY}/{name}.md")
}

/// The memory the map key `key` is, where it is one: the directory it is kept under, as the key
/// spells it, and the memory's name.
///
/// A key spelled `<directory>/.bravebot/memory/<slug>.md`. Read off the key rather than off the
/// session's own directory, so a write into a subdirectory's memory is recorded against the
/// directory a session there reads it from.
///
/// Each of the `.bravebot` and `memory` directories and the file name is compared with case
/// folded where the answer of `case` for the directory it is looked up in restricts, as the map
/// folds them (TRUST-2). There `.Bravebot/memory/NOTES.md` opens the memory `notes`, and where
/// that directory keeps case it does not.
fn memory_at<'a>(key: &'a str, case: &CaseSource) -> Option<(&'a str, String)> {
    kept_at(key, case, ".bravebot", "memory")
}

/// The desktop's old memory the map key `key` is, where it is one: the directory it is kept under
/// and the bot's slug. A key spelled `<directory>/.bravebot-ui/bots/<slug>.md`, compared as
/// [`memory_at`] compares.
fn legacy_at<'a>(key: &'a str, case: &CaseSource) -> Option<(&'a str, String)> {
    kept_at(key, case, ".bravebot-ui", "bots")
}

/// A key spelled `<directory>/<first>/<second>/<slug>.md`, as [`memory_at`] reads one.
fn kept_at<'a>(
    key: &'a str,
    case: &CaseSource,
    first: &str,
    second: &str,
) -> Option<(&'a str, String)> {
    let (in_second, file) = key.rsplit_once('/')?;
    let (in_first, memory) = in_second.rsplit_once('/')?;
    let (directory, bravebot) = in_first.rsplit_once('/')?;
    let directory = if directory.is_empty() { "/" } else { directory };
    // Each name is read under the answer for the directory it is looked up in, as the key spells it.
    if spelled(bravebot, case, directory) != first || spelled(memory, case, in_first) != second {
        return None;
    }
    let file = spelled(file, case, in_second);
    let slug = file.strip_suffix(".md").filter(|name| is_a_slug(name))?;
    Some((directory, slug.to_string()))
}

/// `written`, looked up in `directory`, as the map compares it: folded where the answer of `case`
/// for `directory` restricts.
fn spelled<'a>(written: &'a str, case: &CaseSource, directory: &str) -> Cow<'a, str> {
    match case.folding_in(directory).restricts() {
        true => Cow::Owned(bravebot_core::trust::fold_case(written)),
        false => Cow::Borrowed(written),
    }
}

/// The record a memory named `name` kept under `directory` belongs in, and the key it is
/// recorded under.
///
/// The directory as the volume spells it and through every link, which is how a session there
/// keys its own working directory, and the rest as [`relative`] spells it, which is how that
/// session asks the map about the memory. Recorded as written, a write naming the directory or
/// the memory another way would name a path no later session asks about.
fn recorded_as(home: &Path, directory: &str, name: &str) -> (Record, String) {
    recorded_under(home, directory, &relative(name))
}

/// The same for the file `relative` under `directory`, whichever memory it is.
fn recorded_under(home: &Path, directory: &str, relative: &str) -> (Record, String) {
    let directory = crate::workspace::on_disk(directory).unwrap_or_else(|| directory.to_string());
    let memory = format!("{}/{relative}", directory.trim_end_matches('/'));
    (Record::new(home, &directory), memory)
}

/// Where the desktop kept a bot's memory before bots had definitions, relative to the bot's
/// folder.
fn legacy_relative(slug: &str) -> String {
    format!("{LEGACY}/{slug}.md")
}

/// Record the desktop's old memory of the bot `slug` in `directory` as untrusted ([MEMORY-11]).
///
/// Only the path is recorded. The file is not opened, so it need not exist, and nothing of what
/// it holds reaches the driver. The path is recorded as a session in `directory` keys it, so every
/// later session there distrusts it until a person's yes, or naming it, takes it out again.
///
/// An error is a record that was not written, in which case the bot is not migrated.
///
/// [MEMORY-11]: ../../../docs/specs/definition-memory.md
pub(crate) fn record_legacy(home: &Path, directory: &Path, slug: &str) -> std::io::Result<()> {
    if !is_a_slug(slug) {
        return Err(std::io::Error::other("the bot's name is not a slug"));
    }
    let workspace = Workspace::new(directory).map_err(std::io::Error::other)?;
    let key = crate::workspace::key_of(workspace.root());
    let (record, path) = recorded_under(home, &key, &legacy_relative(slug));
    record.keep(&path)
}

/// Whether a memory kept under `root` would be inside the person's own directory, `home`.
///
/// As it is for a session in the home directory. The map does not govern that directory, so a file
/// there is trusted for being the person's and neither a write nor the record could leave a memory
/// there untrusted. Each path as given and as resolved, since a working directory is resolved
/// through links and the state directory often is not.
pub(crate) fn kept_in_home(root: &Path, home: Option<&Path>) -> bool {
    let Some(home) = home else {
        return false;
    };
    let forms = |path: &Path| {
        let mut forms = vec![path.to_path_buf()];
        forms.extend(std::fs::canonicalize(path).ok());
        forms
    };
    let mut kept: Vec<PathBuf> = forms(root)
        .into_iter()
        .map(|root| root.join(MEMORY))
        .collect();
    kept.extend(
        forms(&root.join(".bravebot"))
            .into_iter()
            .map(|parent| parent.join("memory")),
    );
    kept.extend(forms(&root.join(MEMORY)));
    let homes = forms(home);
    kept.iter()
        .any(|kept| homes.iter().any(|home| kept.starts_with(home)))
}

/// Record the memory at the map key `key` before a write that can leave it untrusted lands.
///
/// Nothing to do where `key` is no memory's. Where it is one, an error is a write that must not
/// land: with no state directory, or one the record cannot be written to, the next session would
/// read the bytes as trusted.
///
/// `case` here and in the functions below is [`crate::workspace::volume_case`] for the working
/// directory: the answer is asked for the directory each name is looked up in.
pub(crate) fn record_before_write(
    home: Option<&Path>,
    key: &str,
    case: &CaseSource,
) -> std::io::Result<()> {
    let Some((directory, name)) = memory_at(key, case) else {
        return Ok(());
    };
    let Some(home) = home else {
        return Err(std::io::Error::other(
            "there is no state directory to record an untrusted memory in",
        ));
    };
    let (record, memory) = recorded_as(home, directory, &name);
    record.keep(&memory)
}

/// Take the memory at the map key `key` out of the record, now that the session trusts it again.
///
/// Under a spelling of the memory's own name, or one the volume opens as the file now kept there.
/// A spelling that only folds to the memory's need not open it: NTFS holds `cla\u{df}.md` and
/// `class.md` apart, and trusting one is no yes for the other.
///
/// Best effort: a line left behind distrusts the path on the next turn, which is the direction
/// that trusts nothing.
pub(crate) fn trusted_again(home: Option<&Path>, key: &str, case: &CaseSource) {
    let Some(home) = home else {
        return;
    };
    let Some((directory, kept)) = memory_at(key, case)
        .map(|(directory, name)| (directory, relative(&name)))
        .or_else(|| legacy_at(key, case).map(|(d, slug)| (d, legacy_relative(&slug))))
    else {
        return;
    };
    let (record, memory) = recorded_under(home, directory, &kept);
    let named = key.ends_with(&format!("/{kept}"));
    if named || crate::workspace::one_file(key, &memory) {
        let _ = record.forget(&memory);
    }
}

/// Bring the record into line with what the map says of the memory at `key` once a write to it
/// completed.
///
/// Trusted, and the path leaves the record. Untrusted, and it is recorded where it is not already:
/// a write whose data was trusted can still end untrusted when another changed the path meanwhile,
/// and that one was not recorded before it landed. Best effort both ways, since the bytes are
/// already there.
pub(crate) fn after_write<S: Sink>(
    policy: &Policy<'_, S>,
    home: Option<&Path>,
    key: &str,
    case: &CaseSource,
) {
    settle(home, key, !policy.read_is_quarantined(key), case);
}

/// Vouch for `path`, which the person named, dropped or attached, and bring the record into line.
///
/// That is a grant as a yes is, so a memory it trusts leaves the record: a line left there would
/// take the grant back when the next run started, a delegate of this turn's included.
pub(crate) fn vouch_for_named<S: Sink>(
    policy: &mut Policy<'_, S>,
    workspace: &Workspace,
    path: &str,
) {
    let named = workspace.trust_key(path);
    policy.vouch_for_named_path(&named);
    after_write(
        policy,
        workspace.memories(),
        &policy.file_authority().key(&named),
        &crate::workspace::volume_case(workspace.root()),
    );
}

/// `trust` with every memory the record names under the working directory distrusted.
///
/// The map a turn works from once its record has been read, for a rewind point to hold. A rewind
/// meets the map it goes back to, so one that lacked these rules would keep a yes the undone turn
/// gave, and the path that yes took out of the record would stay out.
pub fn with_recorded(
    trust: &bravebot_core::trust::TrustStore,
    workspace: &Workspace,
    home: Option<&Path>,
) -> bravebot_core::trust::TrustStore {
    let mut trust = trust.clone();
    for path in recorded(workspace, home)
        .into_iter()
        .chain(left_stages(workspace, home))
    {
        trust.distrust(&path);
    }
    trust
}

/// Bring the record into line with the session's map once a rewind has put files back.
///
/// Each memory the rewind put bytes back into is settled as a write is. So is every memory the map
/// now holds a rule distrusting: the rewind takes the map back to what it was before the turns it
/// undid, and a yes one of them gave, which took a path out of the record, is undone with them.
pub(crate) fn after_rewind(
    home: Option<&Path>,
    current: &bravebot_core::trust::TrustStore,
    restored: &[String],
    case: &CaseSource,
) {
    for key in restored {
        settle(home, key, current.is_trusted(key), case);
    }
    for (key, integrity) in current.keyed() {
        if integrity == Some(bravebot_core::label::Integrity::Untrusted) {
            settle(home, key, false, case);
        }
    }
}

/// Record the memory at `key`, or take it out, as the map now trusts it or not. Best effort, and
/// nothing where `key` is no memory's.
fn settle(home: Option<&Path>, key: &str, trusted: bool, case: &CaseSource) {
    if trusted {
        trusted_again(home, key, case);
    } else {
        record_before_write(home, key, case).ok();
    }
}

/// Distrust, in this session's map, every memory the record names under the working directory.
///
/// Before every turn, since a session's map is made at a start, a clear and a resume and moved by
/// `/cd`, and a record read only as a session opened would reach the first of those alone.
pub(crate) fn distrust_recorded<S: Sink>(
    policy: &mut Policy<'_, S>,
    workspace: &Workspace,
    home: Option<&Path>,
) {
    for path in recorded(workspace, home) {
        policy.distrust_remembered(&path);
    }
    for path in left_stages(workspace, home) {
        policy.distrust_remembered(&path);
    }
}

/// The directory inside the state directory that names the stages of untrusted bodies which are
/// on disk, or were when a process stopped (WRITE-10).
const STAGED: &str = "staged";

/// Record the stage at `path`, for the working directory whose key is `directory`, and answer the
/// file that says so, open and locked. A record that is locked belongs to a writer still at work,
/// so the caller keeps the file for as long as the stage lives.
///
/// One file for each stage, so no two writers rewrite a line of each other's, named for the
/// working directory and the stage, so no directory named for a project is left behind (INCOG-3).
/// Written in an incognito session too, as [`Record::keep`] is.
pub(crate) fn record_stage(
    home: &Path,
    directory: &str,
    path: &Path,
) -> std::io::Result<(PathBuf, std::fs::File)> {
    let parent = home.join(STAGED);
    crate::home::create_directory(&parent)?;
    let mut name = std::ffi::OsString::from(crate::home::key_for(Path::new(directory)));
    name.push(
        path.file_name()
            .ok_or_else(|| std::io::Error::other("the stage has no name"))?,
    );
    let line = parent.join(name);
    let text = serde_json::to_vec(&WrittenPath::of(path))?;
    // Not opened to append: Windows refuses a lock on a file opened that way.
    let mut file = crate::home::exclusively(&line)?;
    // Locked before a byte is in it, and a reader reads only under a lock of its own, so none sees
    // the stage named by a writer that is still at work and takes it for one left behind.
    let written = file
        .lock()
        .and_then(|()| file.write_all(&text))
        .and_then(|()| file.sync_all());
    if let Err(error) = written {
        std::fs::remove_file(&line).ok();
        return Err(error);
    }
    Ok((line, file))
}

/// The stage a record names, or `None` for a record that is empty, cut short or names something
/// else. An empty name applied would distrust the whole working directory.
fn recorded_stage(record: &[u8]) -> Option<PathBuf> {
    serde_json::from_slice::<WrittenPath>(record)
        .ok()?
        .to_path()
        .filter(|path| bravebot_core::trust::is_stage(path))
}

/// The recorded stages of this working directory that a stopped writer left on disk.
///
/// A stage still being written is left out, and so is a record whose file is gone. Either, applied,
/// would leave every question about the directory answered as untrusted for the rest of the
/// session, over a file that is no longer there.
pub(crate) fn left_stages(workspace: &Workspace, home: Option<&Path>) -> Vec<String> {
    let Some(home) = home else {
        return Vec::new();
    };
    let key = crate::home::key_for(Path::new(&crate::workspace::key_of(workspace.root())));
    let Ok(entries) = std::fs::read_dir(home.join(STAGED)) else {
        return Vec::new();
    };
    entries
        .filter_map(|entry| {
            let entry = entry.ok()?;
            let name = entry.file_name();
            let stage = name.to_str()?.strip_prefix(&key)?;
            if !bravebot_core::trust::is_stage(stage) {
                return None;
            }
            left_stage(&entry.path())
        })
        .map(|path| workspace.trust_key(&path.display().to_string()))
        .collect()
}

/// The stage the record at `line` names, where no writer holds the record and the stage is on disk.
/// A record no writer holds whose stage is gone from a directory that is there is removed.
fn left_stage(line: &Path) -> Option<PathBuf> {
    let mut record = std::fs::File::open(line).ok()?;
    // Shared, so two readers at once do not take each other for a writer.
    let lock = record.try_lock_shared();
    if matches!(lock, Err(std::fs::TryLockError::WouldBlock)) {
        return None;
    }
    let mut text = Vec::new();
    record.read_to_end(&mut text).ok()?;
    let path = recorded_stage(&text)?;
    if !matches!(
        std::fs::symlink_metadata(&path),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound
    ) {
        return Some(path);
    }
    // A stage whose directory is missing too may be on a volume that is not mounted now, and comes
    // back with it. Without the lock nothing says the writer has stopped.
    if lock.is_ok() && path.parent().is_some_and(Path::is_dir) {
        std::fs::remove_file(line).ok();
    }
    None
}

/// Every memory the record names under the working directory.
pub(crate) fn recorded(workspace: &Workspace, home: Option<&Path>) -> Vec<String> {
    let Some(home) = home else {
        return Vec::new();
    };
    Record::new(home, &crate::workspace::key_of(workspace.root())).paths()
}

/// The withdrawal record for the memory `name` under the directory of `workspace`, and the key
/// the memory is recorded under there.
fn withdrawal_for(home: &Path, workspace: &Workspace, name: &str) -> (Record, String) {
    withdrawal_at(home, workspace.root(), name)
}

/// The withdrawal record and the memory path of `name` for the working directory `root`.
fn withdrawal_at(home: &Path, root: &Path, name: &str) -> (Record, String) {
    let directory = crate::workspace::key_of(root);
    let (_, memory) = recorded_as(home, &directory, name);
    let directory = crate::workspace::on_disk(&directory).unwrap_or(directory);
    (Record::withdrawn(home, &directory), memory)
}

/// Whether the person withdrew the memory of the definition `name` for the working directory of
/// `workspace` ([MEMORY-15]).
///
/// Read from the state directory `home` and by the path alone, so nothing in the checkout can say
/// it. A line this build cannot read names nothing, and no `home` is no withdrawal.
///
/// [MEMORY-15]: ../../../docs/specs/definition-memory.md
pub fn is_withdrawn(workspace: &Workspace, home: Option<&Path>, name: &str) -> bool {
    withdrawn_at(workspace.root(), home, name)
}

/// [`is_withdrawn`] for the working directory `folder`, which is not yet a workspace: the bot
/// turns that bring a memory up to date ask it before they are sent (BOT-16). A folder that
/// cannot be resolved has no withdrawal.
pub fn is_withdrawn_in_folder(folder: &Path, home: Option<&Path>, name: &str) -> bool {
    folder
        .canonicalize()
        .is_ok_and(|root| withdrawn_at(&root, home, name))
}

fn withdrawn_at(root: &Path, home: Option<&Path>, name: &str) -> bool {
    let Some(home) = home.filter(|_| is_a_slug(name) && is_text(root)) else {
        return false;
    };
    let (record, memory) = withdrawal_at(home, root, name);
    record.paths().contains(&memory)
}

/// Whether the working directory's name is text. The record is keyed by a lossy rendering of the
/// name, so two directories whose names differ in bytes that are not text would share one record.
/// A directory whose name is not text has no withdrawal.
fn is_text(root: &Path) -> bool {
    root.to_str().is_some()
}

fn not_text() -> std::io::Error {
    std::io::Error::other(
        "the working directory's name is not text, so a withdrawal would be shared",
    )
}

/// Record that the person withdrew the memory of the definition `name` ([MEMORY-15]).
///
/// Only the path is recorded. The file is not opened and need not exist, and no map rule changes,
/// so a path the map distrusts stays withheld. An error is a withdrawal that was not recorded.
///
/// [MEMORY-15]: ../../../docs/specs/definition-memory.md
pub fn withdraw(workspace: &Workspace, home: &Path, name: &str) -> std::io::Result<()> {
    if !is_a_slug(name) {
        return Err(std::io::Error::other("the name is not a slug"));
    }
    if !is_text(workspace.root()) {
        return Err(not_text());
    }
    let (record, memory) = withdrawal_for(home, workspace, name);
    record.keep(&memory)
}

/// Take the withdrawal of the memory of the definition `name` back ([MEMORY-15]).
///
/// Only the withdrawal leaves. The map and the record of untrusted paths are not touched, so a
/// memory a write left untrusted is still withheld.
///
/// [MEMORY-15]: ../../../docs/specs/definition-memory.md
pub fn restore(workspace: &Workspace, home: &Path, name: &str) -> std::io::Result<()> {
    if !is_a_slug(name) {
        return Err(std::io::Error::other("the name is not a slug"));
    }
    if !is_text(workspace.root()) {
        return Err(not_text());
    }
    let (record, memory) = withdrawal_for(home, workspace, name);
    record.forget(&memory)
}

/// What the map says of a memory's path, which is what the run is told of it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Standing {
    /// The map does not trust the path, so whatever is or is not there is withheld.
    Withheld,
    /// The path is trusted and the person withdrew the memory, so it is not offered as live.
    Withdrawn,
    /// The path is trusted, and is a link, is reached through one, or is not a file.
    NotRead,
    /// The path is trusted and nothing is there.
    Empty,
    /// The path is trusted and a file is there.
    Kept,
}

/// Where the memory of the definition `name` stands, asked of the map first and by the path alone.
///
/// Whether a file is at a path nobody vouched for is something that directory decides, so the
/// filesystem is asked only once the map trusts the path. Nothing is read out of the file: what it
/// is, and whether it is there, is all the filesystem is asked.
pub(crate) fn standing<S: Sink>(
    policy: &Policy<'_, S>,
    workspace: &Workspace,
    home: Option<&Path>,
    name: &str,
) -> Standing {
    // Under every name the file has, as a read of it is (TRUST-4): a hard link to it that the map
    // distrusts makes a read of it untrusted, so it is withheld here too. Names from the file
    // system's metadata, never from the file's bytes.
    let typed = relative(name);
    let others = workspace.other_trust_keys(&typed);
    if policy.read_is_quarantined_under_names(
        &workspace.trust_key(&typed),
        &others.keys,
        others.complete,
    ) {
        return Standing::Withheld;
    }
    if is_withdrawn(workspace, home, name) {
        return Standing::Withdrawn;
    }
    let file = format!("{name}.md");
    let mut at = workspace.root().to_path_buf();
    let parts = [".bravebot", "memory", file.as_str()];
    for (index, part) in parts.iter().enumerate() {
        at.push(part);
        let last = index + 1 == parts.len();
        match std::fs::symlink_metadata(&at) {
            Ok(meta) if meta.file_type().is_symlink() => return Standing::NotRead,
            Ok(meta) if last && meta.is_file() => return Standing::Kept,
            Ok(meta) if !last && meta.is_dir() => {}
            Ok(_) => return Standing::NotRead,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Standing::Empty,
            Err(_) => return Standing::NotRead,
        }
    }
    Standing::NotRead
}

/// One definition's memory as `/memory` lists it ([MEMORY-12]).
///
/// A path and a standing, and whether the record names the path. Nothing the file holds.
///
/// [MEMORY-12]: ../../../docs/specs/definition-memory.md
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Listed {
    /// The definition's name, which names the file.
    pub name: String,
    /// Where the memory is kept, as a run under the definition is told.
    pub path: PathBuf,
    /// What the map says of the path.
    pub standing: Standing,
    /// Whether the record of paths a write left untrusted names this one.
    pub recorded: bool,
    /// Whether the definition keeps it as dated records, which is what `/memory show` and
    /// `/memory delete` read ([MEMORY-16]).
    pub records: bool,
}

/// Where the memory of the definition `name` stands, for a caller that has a workspace and a map
/// and no policy of its own.
///
/// The map is the one a turn starting now works from: `trust`, with every path the record under
/// `home` names distrusted. The filesystem is asked only once the map trusts the path, and nothing
/// is read out of the file.
pub fn standing_of(
    workspace: &Workspace,
    home: Option<&Path>,
    trust: &bravebot_core::trust::TrustStore,
    name: &str,
) -> Standing {
    let trust = with_recorded(trust, workspace, home);
    let mut sink = bravebot_core::event::NullSink;
    let Some(policy) = discovery_for_standing(workspace, trust, &mut sink) else {
        return Standing::Withheld;
    };
    standing(&policy, workspace, home, name)
}

fn discovery_for_standing<'a>(
    workspace: &Workspace,
    trust: bravebot_core::trust::TrustStore,
    sink: &'a mut bravebot_core::event::NullSink,
) -> Option<Policy<'a, bravebot_core::event::NullSink>> {
    let mut routing = bravebot_core::policy::Routing::new();
    routing.insert_trusted("memory", "view");
    Policy::begin(
        routing,
        bravebot_core::policy::ReleasePlan::new(),
        bravebot_core::capability::CapabilitySet::from_iter([
            bravebot_core::capability::Capability::FileRead,
        ]),
        sink,
    )
    .ok()
    .map(|policy| policy.with_trust(trust).with_root(workspace.root()))
}

/// The listing of the memory of the definition `name`, where `recorded` is [`recorded`]'s answer.
pub(crate) fn listed<S: Sink>(
    policy: &Policy<'_, S>,
    workspace: &Workspace,
    home: Option<&Path>,
    name: &str,
    recorded: &[String],
    records: bool,
) -> Listed {
    Listed {
        records,
        name: name.to_string(),
        path: workspace.root().join(MEMORY).join(format!("{name}.md")),
        standing: standing(policy, workspace, home, name),
        recorded: recorded.contains(
            &policy
                .file_authority()
                .key(&workspace.trust_key(&relative(name))),
        ),
    }
}

/// The sentence a run under a definition keeping a memory is told, in the driver's words.
///
/// The path is made from the working directory and the definition's name, which the driver
/// already holds, so it is said even when nothing else is: a run told nothing would take a withheld
/// memory for an empty one and write over it.
pub(crate) fn told<S: Sink>(
    policy: &Policy<'_, S>,
    workspace: &Workspace,
    name: &str,
    records: bool,
) -> String {
    let path = workspace.root().join(MEMORY).join(format!("{name}.md"));
    let path = path.display();
    let standing = standing(policy, workspace, workspace.memories(), name);
    // The words describing the format are the driver's own, and nothing about them depends on
    // what the file holds. A memory that is not offered to be read is not described.
    let format = match standing {
        Standing::Kept | Standing::Empty if records => RECORDS_TOLD,
        _ => "",
    };
    let what = match standing {
        Standing::Withheld => format!(
            "{path}, which is not trusted, so it is withheld: a read of it is quarantined as a \
             read of any file nobody vouched for is"
        ),
        Standing::Withdrawn => format!(
            "{path}, which the person withdrew, so it is not offered as live: do not read it or \
             write to it unless the person asks"
        ),
        Standing::NotRead => format!(
            "{path}, which is a link, is reached through one or is not a file, so it is not to \
             be read"
        ),
        Standing::Empty => format!(
            "{path}. Nothing is kept there yet, and what is written there is what a later run \
             under it reads"
        ),
        Standing::Kept => format!(
            "{path}. Its notes are there for you to read, and what is written there is what a \
             later run under it reads"
        ),
    };
    format!("\n\nThe definition you run under keeps its memory in {what}.{format}")
}

/// What a run under a definition keeping its memory as records is told of the format
/// ([MEMORY-16]).
const RECORDS_TOLD: &str = " It is kept as dated records. Add to it at the end and leave what is \
     already there as it is. A record starts with a line of its own, \
     `<!-- record valid_from=YYYY-MM-DD -->`, and its text follows on the next lines. The date is \
     the first day it holds. The same line can also carry `invalid_at=YYYY-MM-DD`, the first day \
     it no longer holds, and `supersedes=N`, which replaces the record started by the Nth record \
     line of the file, counting from 1. A line `<!-- deleted id=N -->` means the person deleted \
     record N. To answer for a day, use the records that had started by then, had not reached \
     their `invalid_at`, are not deleted and are not superseded by a record that is not deleted \
     and had started, together with any text before the first record line, after a deletion \
     line, or from a line like either that is not written this way, which always holds.";

/// The record for one directory, inside the state directory.
pub struct Record {
    path: PathBuf,
    /// The directory's map key, which every line about it names in full, since the file name is
    /// lossy and two directories can share one.
    directory: String,
}

impl Record {
    /// The record for the directory whose map key is `directory`, inside `home`.
    pub fn new(home: &Path, directory: &str) -> Self {
        Self::kept_in(UNTRUSTED, home, directory)
    }

    /// The record of the memories a person withdrew for the directory whose map key is
    /// `directory`, inside `home` ([MEMORY-15]). It has the lines the record of untrusted paths
    /// has, and a different meaning: it never changes what the map trusts.
    ///
    /// [MEMORY-15]: ../../../docs/specs/definition-memory.md
    pub fn withdrawn(home: &Path, directory: &str) -> Self {
        Self::kept_in(WITHDRAWN, home, directory)
    }

    fn kept_in(kind: &str, home: &Path, directory: &str) -> Self {
        crate::home::adopt_earlier_key(&home.join(kind), Path::new(directory), ".jsonl");
        Self {
            path: home.join(kind).join(format!(
                "{}.jsonl",
                crate::home::key_for(Path::new(directory))
            )),
            directory: directory.to_string(),
        }
    }

    /// Where the record is.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Every path the record names under this directory.
    ///
    /// A line that is not an entry, or that names another directory, names nothing here. Unknown
    /// fields are passed over rather than refusing the line, because a line can only distrust.
    pub fn paths(&self) -> Vec<String> {
        let Ok(contents) = std::fs::read(&self.path) else {
            return Vec::new();
        };
        let mut paths = Vec::new();
        for line in contents.split(|byte| *byte == b'\n') {
            let Some(path) = self.named_by(line) else {
                continue;
            };
            if !paths.contains(&path) {
                paths.push(path);
            }
        }
        paths
    }

    /// Record `path`, appended, where it is not recorded already.
    ///
    /// Written whether or not the session is incognito, since without it the next session would
    /// read what that one left untrusted as trusted.
    pub fn keep(&self, path: &str) -> std::io::Result<()> {
        let _changing = CHANGING.lock().unwrap_or_else(|error| error.into_inner());
        if self.paths().iter().any(|kept| kept == path) {
            return Ok(());
        }
        let parent = self
            .path
            .parent()
            .ok_or_else(|| std::io::Error::other("the record has no directory"))?;
        crate::home::create_directory(parent)?;
        let mut encoded = serde_json::to_string(&serde_json::json!({
            "directory": self.directory,
            "path": path,
        }))
        .map_err(std::io::Error::other)?;
        encoded.push('\n');
        // After a line a full disk cut short, this one starts a line of its own, so it is not
        // appended to that one and unreadable with it.
        let cut_short = std::fs::read(&self.path)
            .is_ok_and(|written| written.last().is_some_and(|last| *last != b'\n'));
        if cut_short {
            encoded.insert(0, '\n');
        }
        let mut file = crate::home::append_to_file(&self.path)?;
        file.write_all(encoded.as_bytes())?;
        file.sync_all()
    }

    /// Take `path` out, keeping every other line as it was found, and removing a file left empty.
    pub fn forget(&self, path: &str) -> std::io::Result<()> {
        let _changing = CHANGING.lock().unwrap_or_else(|error| error.into_inner());
        let contents = match std::fs::read(&self.path) {
            Ok(contents) => contents,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(error) => return Err(error),
        };
        let mut left = Vec::new();
        let mut forgot = false;
        for line in contents.split(|byte| *byte == b'\n') {
            if self.named_by(line).is_some_and(|named| named == path) {
                forgot = true;
            } else if !line.trim_ascii().is_empty() {
                left.extend_from_slice(line);
                left.push(b'\n');
            }
        }
        if !forgot {
            return Ok(());
        }
        if left.is_empty() {
            return std::fs::remove_file(&self.path);
        }
        crate::home::replace(&self.path, left)
    }

    /// The path one line names under this directory, where it names one.
    fn named_by(&self, line: &[u8]) -> Option<String> {
        let entry = serde_json::from_slice::<serde_json::Value>(line).ok()?;
        if entry.get("directory")?.as_str()? != self.directory {
            return None;
        }
        Some(entry.get("path")?.as_str()?.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// WRITE-10: the record holds the stage's path as the bytes it has. A rendering of a name that
    /// is not UTF-8 names another file, which a later session would find missing and skip.
    #[cfg(unix)]
    #[test]
    fn a_stage_record_keeps_a_path_that_is_not_utf8() {
        use std::os::unix::ffi::OsStringExt;
        let home = crate::testutil::scratch_dir("bravebot-stage-record-bytes");
        // A record is a new file, so one a failed run left would refuse this one.
        std::fs::remove_dir_all(&home).ok();
        let path = PathBuf::from(std::ffi::OsString::from_vec(
            b"/work/\xff/.bravebot-stage-1".to_vec(),
        ));

        let (line, _held) = record_stage(&home, "/work", &path).unwrap();

        let record = std::fs::read(line).unwrap();
        assert_eq!(recorded_stage(&record), Some(path));
        std::fs::remove_dir_all(home).unwrap();
    }

    /// One answer for every directory, as a map made with a bool has.
    fn fixed(folds: bool) -> CaseSource {
        CaseSource::fixed(folds.into())
    }

    /// A state directory of this test's own, removed with it.
    struct Scratch {
        path: PathBuf,
    }

    impl Scratch {
        fn new(name: &str) -> Self {
            let path = crate::testutil::scratch_dir(name);
            let _ = std::fs::remove_dir_all(&path);
            std::fs::create_dir_all(&path).expect("a scratch state directory");
            Self { path }
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.path);
        }
    }

    /// MEMORY-3: the name becomes a path segment, so only a slug keeps a memory. A name that could
    /// climb out of the directory, or one a folding filesystem would share with another, is not one.
    #[test]
    fn only_a_lowercase_hyphenated_name_of_64_characters_or_fewer_is_a_slug() {
        for slug in ["notes", "rule-reviewer", "a1-b2-c3", &"a".repeat(64)] {
            assert!(is_a_slug(slug), "{slug} is a slug");
        }
        for not in [
            "",
            "Notes",
            "rule_reviewer",
            "-notes",
            "notes-",
            "rule--reviewer",
            "../notes",
            "notes/x",
            "notes.md",
            "n\u{f6}tes",
            &"a".repeat(65),
        ] {
            assert!(!is_a_slug(not), "{not:?} is not a slug");
        }
    }

    /// MEMORY-11: a person's yes, or naming the old notes, takes them out of the record as it does
    /// a memory, and only the path that is the bot's old memory is taken out.
    #[test]
    fn a_persons_yes_to_the_old_notes_takes_them_out_of_the_record() {
        let scratch = Scratch::new("memory-record-legacy");
        let home = Some(scratch.path.as_path());
        let record = Record::new(&scratch.path, "/work");
        record.keep("/work/.bravebot-ui/bots/rev.md").unwrap();
        record.keep("/work/.bravebot-ui/bots/other.md").unwrap();
        record.keep("/work/.bravebot/memory/rev.md").unwrap();

        trusted_again(home, "/work/.bravebot-ui/bots/rev.md", &fixed(false));

        assert_eq!(
            record.paths(),
            vec![
                "/work/.bravebot-ui/bots/other.md".to_string(),
                "/work/.bravebot/memory/rev.md".to_string()
            ]
        );
        assert_eq!(
            legacy_at("/work/.bravebot-ui/bots/rev.md", &fixed(false)),
            Some(("/work", "rev".to_string()))
        );
        for not in [
            "/work/.bravebot-ui/bots/Rev.md",
            "/work/.bravebot-ui/memory/rev.md",
            "/work/.bravebot/bots/rev.md",
            "/work/.bravebot-ui/bots/sub/rev.md",
        ] {
            assert_eq!(legacy_at(not, &fixed(false)), None, "{not}");
        }
    }

    /// MEMORY-5: a write is recorded against the directory whose memory it is, read off the path,
    /// and a path that is no memory's is recorded nowhere. On a volume that keeps two spellings
    /// apart, `Notes.md` is another file.
    #[test]
    fn a_memory_path_names_the_directory_it_is_kept_under() {
        for (key, directory) in [
            ("/work/.bravebot/memory/notes.md", "/work"),
            ("/work/sub/.bravebot/memory/notes.md", "/work/sub"),
            ("C:/work/.bravebot/memory/notes.md", "C:/work"),
            ("/.bravebot/memory/notes.md", "/"),
        ] {
            assert_eq!(
                memory_at(key, &fixed(false)),
                Some((directory, "notes".to_string())),
                "{key}"
            );
        }
        for not in [
            "/work/.bravebot/memory/Notes.md",
            "/work/.Bravebot/memory/notes.md",
            "/work/.bravebot/memory/notes.txt",
            "/work/.bravebot/memory/sub/notes.md",
            "/work/.bravebot/agents/notes.md",
            "/work/x.bravebot/memory/notes.md",
            "/work/notes.md",
            ".bravebot/memory/notes.md",
        ] {
            assert_eq!(
                memory_at(not, &fixed(false)),
                None,
                "{not} is no memory's path"
            );
        }
    }

    /// MEMORY-5 and TRUST-2: on a volume that folds case, every spelling that opens a memory is
    /// that memory. The fold is the map's, so `\u{17f}`, which APFS opens as `s`, is one too.
    #[test]
    fn on_a_volume_that_folds_case_a_memory_in_any_case_is_that_memory() {
        for key in [
            "/work/.bravebot/memory/notes.md",
            "/work/.Bravebot/memory/notes.md",
            "/work/.bravebot/Memory/notes.md",
            "/work/.bravebot/memory/NOTES.md",
            "/work/.bravebot/memory/notes.MD",
            "/work/.BRAVEBOT/MEMORY/Notes.Md",
            "/work/.bravebot/memory/note\u{17f}.md",
        ] {
            assert_eq!(
                memory_at(key, &fixed(true)),
                Some(("/work", "notes".to_string())),
                "{key}"
            );
        }
        assert_eq!(
            memory_at("/.Bravebot/memory/notes.md", &fixed(true)),
            Some(("/", "notes".to_string()))
        );
        for not in [
            "/work/.bravebot/memory/notes.txt",
            "/work/.bravebot/memory/sub/notes.md",
            "/work/.Bravebot/agents/notes.md",
            "/work/x.Bravebot/memory/notes.md",
            "/work/.bravebot/memory/N\u{f6}tes.md",
            ".Bravebot/memory/notes.md",
        ] {
            assert_eq!(
                memory_at(not, &fixed(true)),
                None,
                "{not} is no memory's path"
            );
        }
    }

    /// MEMORY-5: on a volume that folds case, a write under another spelling records the memory
    /// as a session asks about it, and trusting it again under that spelling takes the line out.
    #[test]
    fn a_memory_written_in_another_case_is_recorded_as_a_session_asks_about_it() {
        let scratch = Scratch::new("memory-record-folded");
        let home = Some(scratch.path.as_path());
        let record = Record::new(&scratch.path, "/work");
        for written in [
            "/work/.Bravebot/memory/notes.md",
            "/work/.bravebot/memory/NOTES.md",
        ] {
            record_before_write(home, written, &fixed(true)).unwrap();
            assert_eq!(
                record.paths(),
                vec!["/work/.bravebot/memory/notes.md".to_string()],
                "{written}"
            );
            trusted_again(home, "/work/.bravebot/memory/notes.md", &fixed(true));
            assert!(record.paths().is_empty(), "{written}");
        }
    }

    /// MEMORY-5: a yes under a spelling that folds to a memory's name, where the volume opens no
    /// one file for the two, takes nothing out of the record. NTFS holds `cla\u{df}.md` apart from
    /// `class.md`, and nothing is kept under either spelling here.
    #[test]
    fn a_spelling_the_volume_does_not_open_as_the_memory_leaves_it_recorded() {
        let scratch = Scratch::new("memory-record-folded-apart");
        let home = Some(scratch.path.as_path());
        let record = Record::new(&scratch.path, "/work");
        record_before_write(home, "/work/.bravebot/memory/class.md", &fixed(true)).unwrap();
        for other in [
            "/work/.bravebot/memory/cla\u{df}.md",
            "/work/.Bravebot/memory/CLASS.md",
        ] {
            trusted_again(home, other, &fixed(true));
            assert_eq!(
                record.paths(),
                vec!["/work/.bravebot/memory/class.md".to_string()],
                "a yes for {other} took class.md out of the record"
            );
        }
    }

    /// MEMORY-5: what one session records the next one reads back, for that directory alone, and
    /// a path is recorded once however often it is written.
    #[test]
    fn a_recorded_memory_is_read_back_for_its_directory_alone() {
        let scratch = Scratch::new("memory-record-read-back");
        let home = Some(scratch.path.as_path());
        record_before_write(home, "/work/.bravebot/memory/notes.md", &fixed(false)).unwrap();
        record_before_write(home, "/work/.bravebot/memory/notes.md", &fixed(false)).unwrap();
        record_before_write(home, "/other/.bravebot/memory/notes.md", &fixed(false)).unwrap();

        assert_eq!(
            Record::new(&scratch.path, "/work").paths(),
            vec!["/work/.bravebot/memory/notes.md".to_string()]
        );
        assert_eq!(
            Record::new(&scratch.path, "/other").paths(),
            vec!["/other/.bravebot/memory/notes.md".to_string()]
        );
        let written = std::fs::read_to_string(Record::new(&scratch.path, "/work").path()).unwrap();
        assert_eq!(written.lines().count(), 1, "{written}");
    }

    /// MEMORY-5: the file name is lossy, so two directories can share one. A line about the other
    /// distrusts nothing here.
    #[test]
    fn a_directory_sharing_a_record_file_reads_none_of_the_other_s_lines() {
        let scratch = Scratch::new("memory-record-shared-key");
        let one = Record::new(&scratch.path, "/work/a b");
        let two = Record::new(&scratch.path, "/work/a-b");
        assert_eq!(one.path(), two.path(), "the two share a file");
        one.keep("/work/a b/.bravebot/memory/notes.md").unwrap();
        assert!(two.paths().is_empty());
    }

    /// MEMORY-5: a write is recorded before it lands or it does not land, so with no state
    /// directory to record it in, an untrusted write to a memory is refused. One to any other path
    /// asks nothing of the record.
    #[test]
    fn an_untrusted_memory_write_with_nowhere_to_record_it_is_refused() {
        assert!(
            record_before_write(None, "/work/.bravebot/memory/notes.md", &fixed(false)).is_err()
        );
        assert!(record_before_write(None, "/work/notes.md", &fixed(false)).is_ok());
    }

    /// MEMORY-5: the record is a file under the state directory, and one that cannot be written
    /// there refuses the write rather than letting it land unrecorded.
    #[test]
    fn a_record_that_cannot_be_written_refuses_the_write() {
        let scratch = Scratch::new("memory-record-unwritable");
        std::fs::write(
            scratch.path.join(UNTRUSTED),
            "a file where the directory goes",
        )
        .unwrap();
        assert!(
            record_before_write(
                Some(&scratch.path),
                "/work/.bravebot/memory/notes.md",
                &fixed(false)
            )
            .is_err()
        );
    }

    /// MEMORY-5: a path leaves the record when a session trusts it again, and every other line
    /// stays as it was, a line this build cannot read included.
    #[test]
    fn a_path_trusted_again_leaves_the_record_and_the_rest_stays() {
        let scratch = Scratch::new("memory-record-forget");
        let home = Some(scratch.path.as_path());
        record_before_write(home, "/work/.bravebot/memory/notes.md", &fixed(false)).unwrap();
        record_before_write(home, "/work/.bravebot/memory/plans.md", &fixed(false)).unwrap();
        let record = Record::new(&scratch.path, "/work");
        let mut written = std::fs::read(record.path()).unwrap();
        written.extend_from_slice(b"not an entry\n");
        std::fs::write(record.path(), &written).unwrap();

        trusted_again(home, "/work/.bravebot/memory/notes.md", &fixed(false));

        assert_eq!(
            record.paths(),
            vec!["/work/.bravebot/memory/plans.md".to_string()]
        );
        let left = std::fs::read_to_string(record.path()).unwrap();
        assert!(left.contains("not an entry"), "{left}");
    }

    /// MEMORY-5: once the last path is trusted again, nothing is left to name the directory.
    #[test]
    fn trusting_the_last_recorded_path_again_removes_the_record() {
        let scratch = Scratch::new("memory-record-forget-last");
        let home = Some(scratch.path.as_path());
        record_before_write(home, "/work/.bravebot/memory/notes.md", &fixed(false)).unwrap();
        trusted_again(home, "/work/.bravebot/memory/notes.md", &fixed(false));
        assert!(!Record::new(&scratch.path, "/work").path().exists());
    }

    /// MEMORY-5: a line a full disk cut short does not swallow the next one, which would leave a
    /// write the session recorded read back as never recorded.
    #[test]
    fn a_path_recorded_after_a_half_written_line_is_read_back() {
        let scratch = Scratch::new("memory-record-cut-short");
        let record = Record::new(&scratch.path, "/work");
        std::fs::create_dir_all(record.path().parent().unwrap()).unwrap();
        std::fs::write(record.path(), b"{\"directory\":\"/work\",\"pa").unwrap();
        record.keep("/work/.bravebot/memory/notes.md").unwrap();
        assert_eq!(
            record.paths(),
            vec!["/work/.bravebot/memory/notes.md".to_string()]
        );
    }

    /// MEMORY-5: a run and its delegates record and trust again at once, and a rewrite taking one
    /// path out keeps every path another recorded while it ran.
    #[test]
    fn a_path_recorded_while_another_is_trusted_again_stays_recorded() {
        let scratch = Scratch::new("memory-record-concurrent");
        let record = Record::new(&scratch.path, "/work");
        let churned = "/work/.bravebot/memory/churned.md";
        let kept: Vec<String> = (0..200)
            .map(|n| format!("/work/.bravebot/memory/n{n}.md"))
            .collect();

        std::thread::scope(|scope| {
            scope.spawn(|| {
                for _ in 0..200 {
                    record.keep(churned).unwrap();
                    record.forget(churned).unwrap();
                }
            });
            for path in &kept {
                record.keep(path).unwrap();
            }
        });

        let paths = record.paths();
        for path in &kept {
            assert!(paths.contains(path), "{path} was lost: {paths:?}");
        }
    }

    /// MEMORY-5: the map a rewind point holds distrusts every memory the record names, and the
    /// session's own map is left as it was.
    #[test]
    fn the_map_a_rewind_point_holds_distrusts_every_recorded_memory() {
        use bravebot_core::label::Integrity;
        let scratch = Scratch::new("memory-with-recorded");
        let root = scratch.path.join("work");
        std::fs::create_dir_all(&root).unwrap();
        let workspace = Workspace::new(&root).expect("a workspace");
        let directory = crate::workspace::key_of(workspace.root());
        let memory = format!("{directory}/.bravebot/memory/notes.md");
        Record::new(&scratch.path, &directory)
            .keep(&memory)
            .unwrap();
        let mut trust = bravebot_core::trust::TrustStore::new(workspace.root());
        trust.trust(".");
        trust.trust(&memory);

        let held = with_recorded(&trust, &workspace, Some(&scratch.path));

        assert_eq!(held.integrity_of(&memory), Some(Integrity::Untrusted));
        assert_eq!(trust.integrity_of(&memory), Some(Integrity::Trusted));
        assert_eq!(
            with_recorded(&trust, &workspace, None).integrity_of(&memory),
            Some(Integrity::Trusted),
            "a session with no state directory has no record"
        );
    }

    /// Where the memory of `notes` stands in `root`, under a map made by `rules`.
    fn standing_in(
        root: &Path,
        rules: impl FnOnce(&mut bravebot_core::trust::TrustStore),
    ) -> Standing {
        asked_in(root, rules, |policy, workspace| {
            standing(policy, workspace, None, "notes")
        })
    }

    /// What a run under a definition keeping the memory `notes` in `root` is told of it, under a
    /// map made by `rules`.
    fn told_in(root: &Path, rules: impl FnOnce(&mut bravebot_core::trust::TrustStore)) -> String {
        asked_in(root, rules, |policy, workspace| {
            told(policy, workspace, "notes", false)
        })
    }

    /// MEMORY-16. A definition keeping records is told the format after the sentence naming its
    /// memory, where the memory is offered to it, and a definition that does not is told only the
    /// sentence naming its memory. Neither sentence holds anything the file does.
    ///
    /// Rejects: the format told to a definition that did not ask for it, told of a memory that is
    /// withheld, left out for an empty memory that is about to be written, a sentence that
    /// differs with the file's bytes, and a selection rule other than the one
    /// [`records::Parsed::holding_on`] applies, under which a deleted correction would still hide
    /// the record it replaced or the text after a deletion line would not count.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn only_an_offered_memory_kept_as_records_is_told_the_format() {
        let scratch = Scratch::new("bravebot-memory-told-records");
        let root = &scratch.path;
        std::fs::create_dir_all(root.join(".bravebot/memory")).expect("a memory directory");
        let said = |records: bool, trusted: bool| {
            asked_in(
                root,
                |trust| {
                    if trusted {
                        trust.trust(".");
                    }
                },
                |policy, workspace| told(policy, workspace, "notes", records),
            )
        };

        let memory = root.join(".bravebot/memory/notes.md");
        for text in [
            None,
            Some("<!-- record valid_from=2026-01-01 -->\na secret\n"),
        ] {
            if let Some(text) = text {
                std::fs::write(&memory, text).expect("a memory");
            }
            let plain = said(false, true);
            let records = said(true, true);
            assert!(!plain.contains("valid_from"), "{plain}");
            assert_eq!(records, format!("{plain}{RECORDS_TOLD}"));
            assert!(!records.contains("a secret"), "{records}");
            assert!(
                records.contains("not superseded by a record that is not deleted and had started"),
                "{records}"
            );
            assert!(records.contains("after a deletion line"), "{records}");
        }
        assert_eq!(said(true, false), said(false, false));
        assert!(!said(true, false).contains("valid_from"));

        // A memory that is not read: the path is a directory.
        std::fs::remove_file(&memory).expect("the memory");
        std::fs::create_dir(&memory).expect("a directory at the memory's path");
        assert_eq!(said(true, true), said(false, true));
        assert!(!said(true, true).contains("valid_from"));
        std::fs::remove_dir(&memory).expect("the directory");

        // A memory the person withdrew.
        let home = Scratch::new("bravebot-memory-told-records-home");
        std::fs::write(&memory, "a note").expect("a memory");
        let workspace = Workspace::new(root).expect("a workspace");
        withdraw(&workspace, &home.path, "notes").expect("a withdrawal");
        let withdrawn = |records: bool| {
            asked_with(
                root,
                Some(&home.path),
                |trust| trust.trust("."),
                |policy, workspace| told(policy, workspace, "notes", records),
            )
        };
        assert!(withdrawn(true).contains("which the person withdrew"));
        assert_eq!(withdrawn(true), withdrawn(false));
        assert!(!withdrawn(true).contains("valid_from"));
    }

    /// `ask`ed of a policy over `root`, under a map made by `rules`.
    fn asked_in<R>(
        root: &Path,
        rules: impl FnOnce(&mut bravebot_core::trust::TrustStore),
        ask: impl FnOnce(&Policy<'_, bravebot_core::event::RecordingSink>, &Workspace) -> R,
    ) -> R {
        asked_with(root, None, rules, ask)
    }

    /// `asked_in` for a session whose state directory is `home`.
    fn asked_with<R>(
        root: &Path,
        home: Option<&Path>,
        rules: impl FnOnce(&mut bravebot_core::trust::TrustStore),
        ask: impl FnOnce(&Policy<'_, bravebot_core::event::RecordingSink>, &Workspace) -> R,
    ) -> R {
        let workspace = Workspace::new(root)
            .expect("a workspace")
            .keeping_memories(home.map(Path::to_path_buf));
        let mut trust = bravebot_core::trust::TrustStore::new(workspace.root());
        rules(&mut trust);
        let mut sink = bravebot_core::event::RecordingSink::new();
        let mut routing = bravebot_core::policy::Routing::new();
        routing.insert_trusted("task", "remember");
        let policy = Policy::begin(
            routing,
            bravebot_core::policy::ReleasePlan::new(),
            bravebot_core::capability::CapabilitySet::from_iter([
                bravebot_core::capability::Capability::FileRead,
            ]),
            &mut sink,
        )
        .expect("a policy")
        .with_trust(trust)
        .with_root(workspace.root());
        ask(&policy, &workspace)
    }

    /// MEMORY-4: a trusted memory is empty where nothing is there and kept where a file is, and a
    /// link or a directory where the file goes is not to be read, since a run reading it would read
    /// whatever the link names.
    #[test]
    fn a_trusted_memory_stands_as_what_is_at_its_path() {
        let scratch = Scratch::new("memory-standing-trusted");
        let root = scratch.path.join("work");
        let memory = root.join(".bravebot/memory");
        std::fs::create_dir_all(&root).unwrap();
        let trusted = |trust: &mut bravebot_core::trust::TrustStore| trust.trust(".");

        assert_eq!(standing_in(&root, trusted), Standing::Empty, "no .bravebot");
        std::fs::create_dir_all(&memory).unwrap();
        assert_eq!(standing_in(&root, trusted), Standing::Empty, "no file");
        std::fs::write(memory.join("notes.md"), "a note").unwrap();
        assert_eq!(standing_in(&root, trusted), Standing::Kept);

        std::fs::remove_file(memory.join("notes.md")).unwrap();
        std::fs::create_dir(memory.join("notes.md")).unwrap();
        assert_eq!(
            standing_in(&root, trusted),
            Standing::NotRead,
            "a directory"
        );
        std::fs::remove_dir(memory.join("notes.md")).unwrap();

        #[cfg(unix)]
        {
            let outside = scratch.path.join("outside.md");
            std::fs::write(&outside, "somebody else's").unwrap();
            std::os::unix::fs::symlink(&outside, memory.join("notes.md")).unwrap();
            assert_eq!(
                standing_in(&root, trusted),
                Standing::NotRead,
                "a linked file"
            );
            std::fs::remove_file(memory.join("notes.md")).unwrap();

            std::fs::remove_dir(&memory).unwrap();
            let elsewhere = scratch.path.join("elsewhere");
            std::fs::create_dir(&elsewhere).unwrap();
            std::fs::write(elsewhere.join("notes.md"), "a note").unwrap();
            std::os::unix::fs::symlink(&elsewhere, &memory).unwrap();
            assert_eq!(
                standing_in(&root, trusted),
                Standing::NotRead,
                "a linked directory"
            );
        }
    }

    /// MEMORY-4, TRUST-4: a memory that is a hard link to a file the map distrusts is withheld, as
    /// a read of it is, and a hard link to a file nobody distrusts is not.
    #[cfg(unix)]
    #[test]
    fn a_memory_that_is_another_name_of_a_distrusted_file_is_withheld() {
        let scratch = Scratch::new("memory-standing-hard-link");
        let root = scratch.path.join("work");
        let memory = root.join(".bravebot/memory");
        std::fs::create_dir_all(&memory).unwrap();
        std::fs::write(root.join("secret.txt"), "from elsewhere").unwrap();
        std::fs::write(root.join("plain.txt"), "plain").unwrap();
        std::fs::hard_link(root.join("secret.txt"), memory.join("notes.md")).unwrap();
        let distrusted = |trust: &mut bravebot_core::trust::TrustStore| {
            trust.trust(".");
            trust.distrust("secret.txt");
        };
        assert_eq!(
            standing_in(&root, distrusted),
            Standing::Withheld,
            "a hard link to a distrusted file was read as trusted"
        );

        std::fs::remove_file(memory.join("notes.md")).unwrap();
        std::fs::hard_link(root.join("plain.txt"), memory.join("notes.md")).unwrap();
        assert_eq!(
            standing_in(&root, distrusted),
            Standing::Kept,
            "a hard link to a file no rule is about was withheld"
        );
    }

    /// MEMORY-4: a run that is told its memory is a link, or a directory, is told so and not that
    /// nothing is kept or that notes are there to read. A run told either would write over the path
    /// or read what the link names, which the map never vouched for.
    #[test]
    fn a_run_is_told_a_memory_that_is_not_a_file_is_not_to_be_read() {
        let scratch = Scratch::new("memory-told-not-read");
        let root = scratch.path.join("work");
        let memory = root.join(".bravebot/memory");
        std::fs::create_dir_all(memory.join("notes.md")).unwrap();
        let trusted = |trust: &mut bravebot_core::trust::TrustStore| trust.trust(".");
        // As the run is told it, which is from the working directory the workspace resolved.
        let at = Workspace::new(&root)
            .expect("a workspace")
            .root()
            .join(".bravebot/memory/notes.md")
            .display()
            .to_string();
        let told_of = |shape: &str, said: String| {
            assert!(
                said.contains(&at),
                "{shape}: the path is not in what the run is told: {said}"
            );
            assert!(
                said.contains(
                    "is a link, is reached through one or is not a file, so it is not to be read"
                ),
                "{shape}: the run is not told it is not to be read: {said}"
            );
            assert!(
                !said.contains("Nothing is kept there yet")
                    && !said.contains("Its notes are there"),
                "{shape}: the run is told of a memory it is not to read as one it can: {said}"
            );
        };

        told_of("a directory", told_in(&root, trusted));
        #[cfg(unix)]
        {
            std::fs::remove_dir(memory.join("notes.md")).unwrap();
            let outside = scratch.path.join("outside.md");
            std::fs::write(&outside, "somebody else's").unwrap();
            std::os::unix::fs::symlink(&outside, memory.join("notes.md")).unwrap();
            told_of("a linked file", told_in(&root, trusted));
        }
    }

    /// MEMORY-4: a memory the map does not trust is withheld whether or not a file is there, so
    /// the filesystem of a directory nobody vouched for decides nothing a run is told.
    #[test]
    fn a_memory_the_map_does_not_trust_is_withheld_whatever_is_there() {
        let scratch = Scratch::new("memory-standing-untrusted");
        let root = scratch.path.join("work");
        std::fs::create_dir_all(&root).unwrap();
        let distrusted = |trust: &mut bravebot_core::trust::TrustStore| {
            trust.trust(".");
            trust.distrust(".bravebot/memory/notes.md");
        };

        assert_eq!(
            standing_in(&root, |_| {}),
            Standing::Withheld,
            "nobody vouched"
        );
        assert_eq!(
            standing_in(&root, distrusted),
            Standing::Withheld,
            "no file"
        );
        std::fs::create_dir_all(root.join(".bravebot/memory")).unwrap();
        std::fs::write(root.join(".bravebot/memory/notes.md"), "a note").unwrap();
        assert_eq!(standing_in(&root, distrusted), Standing::Withheld, "a file");
    }

    /// MEMORY-15: a withdrawal is the person's record for one working directory and one name, it
    /// is not the record of untrusted paths, and restoring takes it back. A withdrawal read
    /// across directories or names, or one that landed in the record of untrusted paths, would
    /// hide another definition's memory or distrust this one's.
    #[test]
    fn a_withdrawal_is_recorded_for_one_directory_and_one_name() {
        let scratch = Scratch::new("memory-withdrawal");
        let home = scratch.path.join("home");
        let (here, there) = (scratch.path.join("here"), scratch.path.join("there"));
        for directory in [&home, &here, &there] {
            std::fs::create_dir_all(directory).unwrap();
        }
        let here = Workspace::new(&here).unwrap();
        let there = Workspace::new(&there).unwrap();
        let withdrawn =
            |workspace: &Workspace, name: &str| is_withdrawn(workspace, Some(&home), name);

        assert!(
            !withdrawn(&here, "keeper"),
            "withdrawn before anyone said so"
        );
        withdraw(&here, &home, "keeper").unwrap();
        withdraw(&here, &home, "keeper").unwrap();
        assert!(withdrawn(&here, "keeper"));
        assert!(!withdrawn(&here, "other"), "another name was withdrawn");
        assert!(
            !withdrawn(&there, "keeper"),
            "another directory was withdrawn"
        );
        assert!(
            !is_withdrawn(&here, None, "keeper"),
            "a session with no state directory read a withdrawal"
        );
        assert!(
            recorded(&here, Some(&home)).is_empty(),
            "a withdrawal distrusted a path"
        );

        withdraw(&there, &home, "other").unwrap();
        restore(&here, &home, "keeper").unwrap();
        assert!(!withdrawn(&here, "keeper"), "restoring left it withdrawn");
        assert!(
            withdrawn(&there, "other"),
            "restoring touched another directory"
        );
        restore(&here, &home, "keeper").unwrap();
        assert!(
            withdraw(&here, &home, "../keeper").is_err(),
            "a name that is no slug"
        );
    }

    /// MEMORY-15, MEMORY-4: a memory the person withdrew is told as withdrawn once the map trusts
    /// it, a path the map does not trust stays withheld whether or not it is withdrawn, and
    /// restoring puts back what the filesystem says. A run told a withdrawn memory is `Kept` would
    /// read it, and one told `Withdrawn` for a distrusted path would hide that the map withheld it.
    #[test]
    fn a_withdrawn_memory_is_told_as_withdrawn_and_a_distrusted_one_stays_withheld() {
        let scratch = Scratch::new("memory-withdrawn-told");
        let root = scratch.path.join("work");
        let home = scratch.path.join("home");
        std::fs::create_dir_all(root.join(".bravebot/memory")).unwrap();
        std::fs::create_dir_all(&home).unwrap();
        std::fs::write(root.join(".bravebot/memory/notes.md"), "a note").unwrap();
        let trusted = |trust: &mut bravebot_core::trust::TrustStore| trust.trust(".");
        let distrusted = |trust: &mut bravebot_core::trust::TrustStore| {
            trust.trust(".");
            trust.distrust(".bravebot/memory/notes.md");
        };
        let stands = |rules: fn(&mut bravebot_core::trust::TrustStore)| {
            asked_with(&root, Some(&home), rules, |policy, workspace| {
                standing(policy, workspace, Some(&home), "notes")
            })
        };
        let told = |rules: fn(&mut bravebot_core::trust::TrustStore)| {
            asked_with(&root, Some(&home), rules, |policy, workspace| {
                told(policy, workspace, "notes", false)
            })
        };
        assert_eq!(stands(trusted), Standing::Kept);

        let workspace = Workspace::new(&root).unwrap();
        withdraw(&workspace, &home, "notes").unwrap();
        assert_eq!(stands(trusted), Standing::Withdrawn);
        assert_eq!(stands(distrusted), Standing::Withheld);
        let said = told(trusted);
        assert!(
            said.contains("which the person withdrew") && !said.contains("Its notes are there"),
            "a withdrawn memory is not told as withdrawn: {said}"
        );
        assert!(
            told(distrusted).contains("which is not trusted, so it is withheld"),
            "a distrusted memory that is withdrawn is not told as withheld"
        );

        restore(&workspace, &home, "notes").unwrap();
        assert_eq!(stands(trusted), Standing::Kept);
        assert_eq!(stands(distrusted), Standing::Withheld);
    }

    /// MEMORY-15: a line of the withdrawal record this build cannot read, or one that names another
    /// directory, withdraws nothing, so a damaged or copied record cannot hide a memory.
    #[test]
    fn a_withdrawal_line_this_build_cannot_read_withdraws_nothing() {
        let scratch = Scratch::new("memory-withdrawal-malformed");
        let home = scratch.path.join("home");
        let root = scratch.path.join("work");
        std::fs::create_dir_all(&home).unwrap();
        std::fs::create_dir_all(&root).unwrap();
        let workspace = Workspace::new(&root).unwrap();
        let (record, memory) = withdrawal_for(&home, &workspace, "keeper");
        std::fs::create_dir_all(record.path.parent().unwrap()).unwrap();
        let elsewhere = serde_json::json!({"directory": "/elsewhere", "path": memory});
        let truncated = r#"{"directory": "/x", "pa"#;
        std::fs::write(
            &record.path,
            format!("not json\n{truncated}\n[1]\n{elsewhere}\n{{\"path\": 4}}\n"),
        )
        .unwrap();
        assert!(
            !is_withdrawn(&workspace, Some(&home), "keeper"),
            "a line this build cannot read withdrew the memory"
        );
        withdraw(&workspace, &home, "keeper").unwrap();
        assert!(is_withdrawn(&workspace, Some(&home), "keeper"));
    }

    /// MEMORY-12: what `/memory` lists for a directory holding one definition that keeps a memory
    /// and one that does not.
    fn listed_in(root: &Path, home: &Path, distrusting: bool) -> Vec<Listed> {
        let workspace = Workspace::new(root).unwrap();
        let mut trust = bravebot_core::trust::TrustStore::new(workspace.root());
        trust.trust(".");
        if distrusting {
            trust.distrust(".bravebot/memory/keeper.md");
        }
        crate::agents::memories(
            &workspace,
            Some(home),
            &trust,
            bravebot_core::permissions::Permissions::default(),
            &mut bravebot_core::event::RecordingSink::new(),
        )
    }

    /// MEMORY-12, MEMORY-15: a memory the person withdrew is listed as withdrawn by the function
    /// `/memory` and `memory.list` call, and a restore lists it as kept again.
    #[test]
    fn a_withdrawn_memory_is_listed_as_withdrawn_through_the_listing() {
        let scratch = Scratch::new("memory-listing-withdrawn");
        let root = scratch.path.join("work");
        let home = scratch.path.join("home");
        let agents = root.join(".bravebot/agents");
        std::fs::create_dir_all(&agents).unwrap();
        std::fs::create_dir_all(&home).unwrap();
        std::fs::write(
            agents.join("keeper.md"),
            "---\nname: keeper\ndescription: d\nkind: worker\nmemory: project\n---\n\nbody\n",
        )
        .unwrap();
        std::fs::create_dir_all(root.join(".bravebot/memory")).unwrap();
        std::fs::write(root.join(".bravebot/memory/keeper.md"), "a note").unwrap();
        let standing = || {
            listed_in(&root, &home, false)
                .first()
                .map(|one| one.standing)
        };
        assert_eq!(standing(), Some(Standing::Kept), "before");
        let workspace = Workspace::new(&root).unwrap();
        withdraw(&workspace, &home, "keeper").unwrap();
        assert_eq!(standing(), Some(Standing::Withdrawn), "after a withdrawal");
        restore(&workspace, &home, "keeper").unwrap();
        assert_eq!(standing(), Some(Standing::Kept), "after a restore");
    }

    /// PATH-003, MEMORY-15: a working directory whose name is not text shares a lossy key with
    /// its lookalike, so nothing is recorded for it and nothing is read for it. Linux only: other
    /// hosts' file systems cannot hold the name.
    #[cfg(target_os = "linux")]
    #[test]
    fn a_withdrawal_is_refused_where_the_root_is_not_text_and_does_not_reach_its_lookalike() {
        use std::os::unix::ffi::OsStrExt;
        let scratch = Scratch::new("memory-withdrawal-bytes");
        let home = scratch.path.join("home");
        let invalid = scratch.path.join(std::ffi::OsStr::from_bytes(b"w-\xff"));
        let lookalike = scratch.path.join("w-\u{FFFD}");
        for directory in [&home, &invalid, &lookalike] {
            std::fs::create_dir_all(directory).unwrap();
        }
        let invalid = Workspace::new(&invalid).unwrap();
        let lookalike = Workspace::new(&lookalike).unwrap();
        assert!(withdraw(&invalid, &home, "keeper").is_err(), "recorded");
        withdraw(&lookalike, &home, "keeper").unwrap();
        assert!(is_withdrawn(&lookalike, Some(&home), "keeper"));
        assert!(
            !is_withdrawn(&invalid, Some(&home), "keeper"),
            "the lookalike's withdrawal reached the directory whose name is not text"
        );
        assert!(restore(&invalid, &home, "keeper").is_err(), "restored");
        assert!(
            is_withdrawn(&lookalike, Some(&home), "keeper"),
            "a restore in the directory whose name is not text removed the lookalike's withdrawal"
        );
    }

    /// BOT-16, MEMORY-15: the folder-based check the bot turns use sees a withdrawal made for the
    /// same folder and no other.
    #[test]
    fn a_withdrawal_is_seen_by_the_folder_check_of_the_bot_turns() {
        let scratch = Scratch::new("memory-withdrawal-folder");
        let home = scratch.path.join("home");
        let (here, there) = (scratch.path.join("here"), scratch.path.join("there"));
        for directory in [&home, &here, &there] {
            std::fs::create_dir_all(directory).unwrap();
        }
        withdraw(&Workspace::new(&here).unwrap(), &home, "keeper").unwrap();
        assert!(is_withdrawn_in_folder(&here, Some(&home), "keeper"));
        assert!(!is_withdrawn_in_folder(&there, Some(&home), "keeper"));
        assert!(!is_withdrawn_in_folder(&here, None, "keeper"));
        assert!(!is_withdrawn_in_folder(
            &scratch.path.join("gone"),
            Some(&home),
            "keeper"
        ));
    }

    /// MEMORY-12: only a definition that keeps a memory is listed, with the path a run under it is
    /// told and the standing the map gives it. A path the map does not trust is withheld whatever is
    /// on disk, and one a write left untrusted says the record is why.
    #[test]
    fn a_listed_memory_is_withheld_when_the_map_does_not_trust_it_whatever_is_on_disk() {
        let scratch = Scratch::new("memory-listing");
        let root = scratch.path.join("work");
        let home = scratch.path.join("home");
        let agents = root.join(".bravebot/agents");
        std::fs::create_dir_all(&agents).unwrap();
        std::fs::create_dir_all(&home).unwrap();
        for (name, line) in [("keeper", "memory: project\n"), ("plain", "")] {
            std::fs::write(
                agents.join(format!("{name}.md")),
                format!("---\nname: {name}\ndescription: d\nkind: worker\n{line}---\n\nbody\n"),
            )
            .unwrap();
        }
        let path = root
            .canonicalize()
            .unwrap()
            .join(".bravebot/memory/keeper.md");
        let only = |listed: Vec<Listed>| {
            assert_eq!(listed.len(), 1, "a definition keeping none was listed");
            let [one] = <[Listed; 1]>::try_from(listed).unwrap();
            assert_eq!(one.name, "keeper");
            assert_eq!(one.path, path);
            (one.standing, one.recorded)
        };

        assert_eq!(
            only(listed_in(&root, &home, false)),
            (Standing::Empty, false),
            "no file"
        );
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, "a note").unwrap();
        assert_eq!(
            only(listed_in(&root, &home, false)),
            (Standing::Kept, false),
            "a file"
        );
        assert_eq!(
            only(listed_in(&root, &home, true)),
            (Standing::Withheld, false),
            "a file the map does not trust"
        );

        record_before_write(Some(&home), &crate::workspace::key_of(&path), &fixed(false)).unwrap();
        assert_eq!(
            only(listed_in(&root, &home, false)),
            (Standing::Withheld, true),
            "a path the record names"
        );
    }
}
