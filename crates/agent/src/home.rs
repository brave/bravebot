//! Where the user's own files live.
//!
//! `~/.bravebot` holds what should outlive a session: prompt history, session records, and now
//! standing instructions and skills. One definition of where that is, so the interface and the
//! agent cannot drift apart about it.
//!
//! It goes under the directory the platform states the user's profile is in, unless the person
//! names the directory itself in [`STATE_VARIABLE`]. There is deliberately no fallback past the
//! variables either of those is stated in. A machine naming nothing yields `None` and every caller
//! does without, because inventing a directory would mean reading files from somewhere the user
//! never chose, and this is the one place whose contents are trusted for being the user's own.

use std::ffi::OsString;
use std::io::Write;
use std::path::{Path, PathBuf};

/// The name of the directory inside the user's home.
const DIRECTORY: &str = bravebot_sandbox::base::STATE_DIRECTORY;

/// The variables the platform states the user's profile directory in, in the order they answer.
///
/// `HOME` on either platform: it is the one Unix sets, and a Windows shell environment that sets one
/// has been told where the profile is. `USERPROFILE` is the one stock Windows sets, and is read
/// there only, since on Unix it is not a name the platform states anything in.
#[cfg(windows)]
pub const PROFILE_VARIABLES: &[&str] = &["HOME", "USERPROFILE"];
#[cfg(not(windows))]
pub const PROFILE_VARIABLES: &[&str] = &["HOME"];

/// The variable that names the state directory itself, in place of `.bravebot` under the profile
/// directory.
///
/// A person sets it in their own environment, so it states a location the way `HOME` does, and it
/// is read from the environment alone: no settings file, which a checkout can supply, names the one
/// directory whose contents are trusted. It answers before the profile variables. A value that is
/// empty or is not an absolute path names nothing and is passed over, as an empty `HOME` is, since
/// a relative one would name a directory under wherever the session happened to start.
pub const STATE_VARIABLE: &str = "BRAVEBOT_HOME";

/// The variable that names a swarm run's record file to replay the delegates' answers from.
///
/// Set in the person's own environment and read from it alone, as [`STATE_VARIABLE`] is: no
/// settings file, flag or permission mode names it. A value that is empty or is not an absolute
/// path names nothing and is passed over. It takes effect only in a swarm run, and only for its
/// delegates: the planner still calls its model. The file is state a run wrote, so it is read as
/// data and never as an instruction.
pub const REPLAY_VARIABLE: &str = "BRAVEBOT_SWARM_REPLAY";

/// The record file [`REPLAY_VARIABLE`] names, or `None` where it is unset or names nothing.
pub fn replay_record() -> Option<PathBuf> {
    replay_stated(std::env::var_os(REPLAY_VARIABLE).as_deref())
}

/// [`replay_record`] for a value handed in, so the rule needs no process-wide variable to test.
fn replay_stated(stated: Option<&std::ffi::OsStr>) -> Option<PathBuf> {
    stated
        .filter(|stated| !stated.is_empty())
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
}

/// [`STATE_VARIABLE`] and then [`PROFILE_VARIABLES`]: every variable that can state where the state
/// directory is, in the order they answer. What `doctor` names when there is no directory.
#[cfg(windows)]
pub const STATE_VARIABLES: &[&str] = &[STATE_VARIABLE, "HOME", "USERPROFILE"];
#[cfg(not(windows))]
pub const STATE_VARIABLES: &[&str] = &[STATE_VARIABLE, "HOME"];

/// Whether [`STATE_VARIABLE`] holds something that names no directory and so is passed over.
///
/// An unset or empty variable is the ordinary case and is not reported. A value that is set and is
/// not an absolute path is somebody's attempt to move the directory that did nothing, which `doctor`
/// says, since the state directory then reads as the profile directory's and nothing else does.
pub fn passed_over() -> bool {
    holds_a_value_passed_over(std::env::var_os(STATE_VARIABLE).as_deref())
}

/// [`passed_over`] for a value handed in, so the rule needs no process-wide variable to test.
fn holds_a_value_passed_over(stated: Option<&std::ffi::OsStr>) -> bool {
    stated.is_some_and(|stated| !stated.is_empty() && !Path::new(stated).is_absolute())
}

/// The user's own directory, or `None` when nothing names where to keep it.
///
/// This is the reading answer. Anything about to write wants [`writable`] instead.
pub fn directory() -> Option<PathBuf> {
    resolved().map(|(_, directory)| directory)
}

/// The same answer with the variable that gave it, or `None` when none of them did.
///
/// `doctor` reports which one answered, because more than one can and the one in force is what
/// somebody has to change to put the directory elsewhere.
pub fn resolved() -> Option<(&'static str, PathBuf)> {
    resolve_stated(std::env::var_os(STATE_VARIABLE), from_the_environment())
}

/// The user's profile directory itself, or `None` when the platform names nowhere.
///
/// The directory [`directory`] sits inside unless [`STATE_VARIABLE`] puts it elsewhere, and the
/// only answer here that is not about what this program keeps, so [`STATE_VARIABLE`] never changes
/// it. It is what a leading `~` stands for: a home-relative path somebody writes names a file in
/// their home, and answering with the state directory would send every one of them into
/// `~/.bravebot` instead (CMDLINE-4).
pub fn profile() -> Option<PathBuf> {
    named_profile(from_the_environment()).map(|(_, profile)| profile)
}

/// The variables the platform states a profile directory in, with what each holds here.
///
/// Read directly rather than taking a dependency for two variables. Both absent in some daemon
/// and container environments, which is a case that has to be handled anyway.
fn from_the_environment() -> impl Iterator<Item = (&'static str, Option<OsString>)> {
    PROFILE_VARIABLES
        .iter()
        .map(|variable| (*variable, std::env::var_os(variable)))
}

/// The same answer from the values rather than from the variables, `stated` being what
/// [`STATE_VARIABLE`] holds.
///
/// The directory it names is the answer as it stands. Only a value that names nothing falls through
/// to the profile directory, so no location is invented where none was stated.
fn resolve_stated(
    stated: Option<OsString>,
    named: impl IntoIterator<Item = (&'static str, Option<OsString>)>,
) -> Option<(&'static str, PathBuf)> {
    stated
        .map(PathBuf::from)
        .filter(|stated| stated.is_absolute())
        .map(|stated| (STATE_VARIABLE, stated))
        .or_else(|| resolve(named))
}

/// The answer under the profile directory, from the values rather than from the variables.
///
/// Split from the read so the order they answer in is testable without a process-wide variable. A
/// test that set one would have to take a lock against every other test in the binary, restore what
/// was there, and step outside safe Rust to do it, all to check a rule that is a function of a
/// couple of strings.
fn resolve(
    named: impl IntoIterator<Item = (&'static str, Option<OsString>)>,
) -> Option<(&'static str, PathBuf)> {
    named_profile(named).map(|(variable, profile)| (variable, profile.join(DIRECTORY)))
}

/// Which variable names the profile directory, and what it names, before `DIRECTORY` is joined on.
///
/// An empty value names nothing, so it is passed over rather than joined onto: joining would put the
/// user's own files in `/.bravebot`, and stopping there would lose a profile directory the platform
/// does name to a variable some shell exported empty.
fn named_profile(
    named: impl IntoIterator<Item = (&'static str, Option<OsString>)>,
) -> Option<(&'static str, PathBuf)> {
    named
        .into_iter()
        .filter_map(|(variable, value)| Some((variable, value?)))
        .find(|(_, value)| !value.is_empty())
        .map(|(variable, value)| (variable, Path::new(&value).to_path_buf()))
}

/// The user's own directory when something may be written into it, or `None` when nothing may be.
///
/// `None` for two different reasons that callers should treat the same way: there is no home to
/// write to, or the session is [incognito] and is not going to write to it. Both mean "do not
/// persist this", and every caller already handled the first, which is what makes the second cost
/// a line rather than a redesign.
///
/// # Why a second function rather than a flag inside the first
///
/// Reads must keep working in an incognito session: the chosen model, the theme, the standing
/// instructions and the credentials all come out of this directory, and a session that could not
/// read them would not be private but crippled. Making [`directory`] itself answer `None` would
/// have taken those away too. Splitting the question in two puts the mode exactly where it belongs,
/// on the writes, and makes each call site say which it is doing.
///
/// [incognito]: bravebot_core::incognito
pub fn writable() -> Option<PathBuf> {
    if bravebot_core::incognito::engaged() {
        return None;
    }
    directory()
}

/// The directory the platform keeps this user's disposable files in, or `None` where it names none.
///
/// Where a copy goes that has to be somewhere only this user can reach and outlives no more than a
/// prompt. Not the system temporary directory, which every program a session confines may write
/// (SANDBOX-12), and not [`directory`], which an incognito session adds nothing to. macOS names
/// `~/Library/Caches`, Windows `%LOCALAPPDATA%`, and every other platform `$XDG_CACHE_HOME` where
/// it is an absolute path and `~/.cache` where it is not.
pub fn cache() -> Option<PathBuf> {
    platform_cache()
}

#[cfg(target_os = "macos")]
fn platform_cache() -> Option<PathBuf> {
    profile().map(|profile| profile.join("Library").join("Caches"))
}

#[cfg(windows)]
fn platform_cache() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA")
        .filter(|named| !named.is_empty())
        .map(PathBuf::from)
}

#[cfg(all(not(target_os = "macos"), not(windows)))]
fn platform_cache() -> Option<PathBuf> {
    // A relative value is one the XDG specification says to ignore, since it would name a
    // directory under wherever the session happened to start.
    std::env::var_os("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .filter(|named| named.is_absolute())
        .or_else(|| profile().map(|profile| profile.join(".cache")))
}

/// The most bytes a key from [`key_for`] has.
///
/// A key is one file name or one directory name, and a file system takes at most 255 bytes of a
/// name. A caller adds `.jsonl` to it, and [`replace`] adds `.<32 hex digits>.tmp` beside the file
/// while it rewrites it, which together are 43 bytes, so a key of this length leaves a name
/// with all of them under the limit. A staged write's record adds the stage's name instead, 48
/// bytes.
const MOST_KEY_BYTES: usize = 200;

/// How many bytes of the path's digest a bounded key holds, written as twice as many hex digits.
const KEY_DIGEST_BYTES: usize = 16;

/// The SHA-256 of `bytes` in hex, for a state file named or matched by what it must not spell out.
pub fn digest(bytes: &[u8]) -> String {
    use sha2::{Digest as _, Sha256};

    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// The single path segment standing for a working directory.
///
/// Separators become dashes and anything that is not a plain path character goes the same way, so
/// the name is one segment on every platform and readable in a directory listing. It is not
/// reversible, which is why a record keyed this way has to hold the real path as well, and why two
/// directories whose names reduce to the same segment are answered by one file.
///
/// A path whose name that way is longer than [`MOST_KEY_BYTES`] is cut, and the cut name ends in a
/// dash and a digest of the whole path. Without that, a path of about 250 bytes or more has no key
/// that a file system takes as a name, and a record kept for its directory could not be written.
/// A key of up to [`MOST_KEY_BYTES`] bytes is unchanged, so two such paths that reduce to the same
/// name still share one key. A key longer than [`MOST_KEY_BYTES`] bytes that a file system took
/// whole before is now cut, so a record or directory filed under that longer name is not found and
/// nothing migrates it.
/// The digest is of the path's own bytes and not of its name, so
/// two long paths that reduce to the same name, such as `/a/b/…` and `/a-b/…`, or a name that is
/// not text and the one its replacement characters spell, have two keys. Whichever form a key has,
/// the record holds the real path, and what the record says is decided by that and not by the key.
///
/// A `\\?\` prefix on a drive path is dropped first, by
/// [`bravebot_sandbox::rules::without_verbatim_prefix`], so the resolved spelling a session root has
/// on Windows, `\\?\C:\work`, and the ordinary one the shell's directory has, `C:\work`, have one
/// key. Without that, the resume line printed from the session's root names a store that the
/// shell's own directory does not find. What an earlier version filed under the prefixed key is
/// moved to this one by [`adopt_earlier_key`].
///
/// One definition rather than one per subsystem: the session store and the record of command lines
/// somebody asked to be remembered are both kept per working directory, and two spellings of the
/// same key would put a session under one name and the answers given in it under another.
pub fn key_for(project: &Path) -> String {
    key_of(&bravebot_sandbox::rules::without_verbatim_prefix(
        project.to_path_buf(),
    ))
}

/// The key an earlier version gave a Windows drive directory, which spelled it with the `\\?\`
/// prefix because every session root was resolved by the file system, or `None` for a path that
/// has no such spelling.
///
/// What a record written before [`key_for`] dropped the prefix is filed under, which
/// [`adopt_earlier_key`] moves to the key in use.
fn earlier_key_for(project: &Path) -> Option<String> {
    let plain = bravebot_sandbox::rules::without_verbatim_prefix(project.to_path_buf());
    let text = plain.to_str()?;
    let bytes = text.as_bytes();
    let a_drive_path =
        bytes.len() >= 3 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' && bytes[2] == b'\\';
    a_drive_path.then(|| key_of(Path::new(&format!(r"\\?\{text}"))))
}

/// Move what an earlier version filed for `project` under its `\\?\` key to the key in use, so a
/// session or a record made before [`key_for`] dropped the prefix is found under it.
///
/// `parent` is the directory holding one entry per working directory, and `extension` is what
/// follows the key in the entry's name: `".jsonl"` for a file, `""` for a directory. An entry that
/// is not there, or a path with no earlier key, leaves everything as it was. Where the key in use
/// has no entry the earlier one is renamed to it. Where both are directories, each item inside the
/// earlier one that the other lacks is moved across, so a session started under the new key and
/// one made before are both listed. Where both are files the earlier is left, since two records
/// cannot be joined without reading them.
///
/// Each entry names the real path it was made for, so a moved one answers for the same directory.
/// Nothing is moved in an [incognito] session, which writes nothing. Best effort: an entry that
/// cannot be moved stays where it is and is not found, which is what it was before.
///
/// [incognito]: bravebot_core::incognito
#[expect(
    clippy::let_underscore_must_use,
    reason = "a move that fails leaves the entry under the name it had, which is where it was found before the move was tried, and the lookup goes on with what is there"
)]
pub fn adopt_earlier_key(parent: &Path, project: &Path, extension: &str) {
    if bravebot_core::incognito::engaged() {
        return;
    }
    let Some(earlier) = earlier_key_for(project) else {
        return;
    };
    let from = parent.join(format!("{earlier}{extension}"));
    let to = parent.join(format!("{}{extension}", key_for(project)));
    if from == to || std::fs::symlink_metadata(&from).is_err() {
        return;
    }
    if std::fs::symlink_metadata(&to).is_err() {
        let _ = std::fs::rename(&from, &to);
        return;
    }
    if is_real_directory(&from) && is_real_directory(&to) {
        for moved in directories_in(&from).into_iter().chain(files_in(&from)) {
            let Some(name) = moved.file_name() else {
                continue;
            };
            let target = to.join(name);
            if std::fs::symlink_metadata(&target).is_err() {
                let _ = std::fs::rename(&moved, &target);
            }
        }
        let _ = std::fs::remove_dir(&from);
    }
}

/// The plain files directly inside `directory`, by their own names.
fn files_in(directory: &Path) -> Vec<PathBuf> {
    std::fs::read_dir(directory)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| std::fs::symlink_metadata(path).is_ok_and(|found| found.is_file()))
        .collect()
}

/// The key of `project` as spelled, with no prefix dropped.
fn key_of(project: &Path) -> String {
    let mangled = mangled_name(project);

    // A path of only separators would otherwise name the directory holding the keys itself.
    if mangled.trim_matches('-').is_empty() {
        return "root".to_string();
    }
    if mangled.len() <= MOST_KEY_BYTES {
        return mangled;
    }
    with_digest(&mangled, project)
}

/// The readable, lossy name of `project`: every character that is not a plain path character is a
/// dash, so the name is one path segment on every platform.
fn mangled_name(project: &Path) -> String {
    project
        .display()
        .to_string()
        .chars()
        .map(|c| match c {
            'a'..='z' | 'A'..='Z' | '0'..='9' | '.' | '_' => c,
            _ => '-',
        })
        .collect()
}

/// The first [`KEY_DIGEST_BYTES`] bytes of the SHA-256 of the path's own bytes, in hex.
fn path_digest(project: &Path) -> String {
    use sha2::{Digest as _, Sha256};
    Sha256::digest(project.as_os_str().as_encoded_bytes())
        .iter()
        .take(KEY_DIGEST_BYTES)
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// `mangled` cut to leave room for a dash and the digest of `project`, followed by both, so the
/// whole is at most [`MOST_KEY_BYTES`] bytes.
fn with_digest(mangled: &str, project: &Path) -> String {
    let digest = path_digest(project);
    // The name is ASCII, so a count of characters is a count of bytes.
    let kept = MOST_KEY_BYTES - 1 - digest.len();
    let prefix: String = mangled.chars().take(kept).collect();
    format!("{prefix}-{digest}")
}

/// The key of `project` that no other path shares, for a record that is read back by the key alone.
///
/// The readable name [`key_for`] starts from, cut where it would pass [`MOST_KEY_BYTES`], and then
/// a dash and a digest of the path's own bytes, always. [`key_for`] returns a short name as it is,
/// so `/a/b`, `/a-b` and `/a b` have one key there and three here. The `\\?\` prefix on a drive
/// path is dropped first, as [`key_for`] drops it, so the resolved and the ordinary spelling of one
/// Windows directory have one key. A record filed under this key needs no adoption of an earlier
/// one.
pub fn exact_key_for(project: &Path) -> String {
    let plain = bravebot_sandbox::rules::without_verbatim_prefix(project.to_path_buf());
    with_digest(&mangled_name(&plain), &plain)
}

/// Whether `path` is a directory by its own name, which a link to one is not.
fn is_real_directory(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok_and(|found| found.is_dir())
}

/// The plain files directly inside `directory` that were last written before `cutoff`.
///
/// What a sweep of the state directory chooses from, so the rules it keeps are written once. A link
/// standing as `directory`, or as an entry of it, is stepped over rather than followed: a sweep is
/// bounded by a comparison of names, which says where a name sits and nothing about where it leads.
/// A file whose time cannot be read, or is not before `cutoff`, stays, and a time later than now,
/// from a clock that was wrong when the file was written, is not old. Empty where `directory`
/// cannot be read.
///
/// Read-only: the caller removes what it takes from the answer, and so decides what removing one
/// means.
pub fn files_unwritten_since(
    directory: &Path,
    cutoff: std::time::SystemTime,
) -> Vec<std::fs::DirEntry> {
    if !is_real_directory(directory) {
        return Vec::new();
    }
    let Ok(entries) = std::fs::read_dir(directory) else {
        return Vec::new();
    };
    entries
        .filter_map(Result::ok)
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_file()))
        .filter(|entry| {
            entry
                .metadata()
                .and_then(|found| found.modified())
                .is_ok_and(|written| written < cutoff)
        })
        .collect()
}

/// The directories directly inside `directory`, by their own names: a link to one is not listed.
///
/// For the same reason [`files_unwritten_since`] steps over links. Empty where `directory` is not a
/// directory of its own or cannot be read.
pub fn directories_in(directory: &Path) -> Vec<PathBuf> {
    if !is_real_directory(directory) {
        return Vec::new();
    }
    let Ok(entries) = std::fs::read_dir(directory) else {
        return Vec::new();
    };
    entries
        .filter_map(Result::ok)
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
        .map(|entry| entry.path())
        .collect()
}

/// Create `path` and everything between it and the state directory, reachable only by this user.
///
/// Every writer under `~/.bravebot` goes through this rather than `create_dir_all`, because a
/// directory keeps the mode it was made with and the state directory is made by whichever
/// subsystem happens to write first. Creating one at `0700` while another creates it at the
/// umask makes the mode of a directory holding prompt history a matter of call order.
///
/// An existing directory is tightened rather than left as it was found, which is what makes this
/// fix a machine that has already run an older build.
pub fn create_directory(path: &Path) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        std::fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(path)?;
        if let Some(root) = directory() {
            tighten(&root, path);
        }
        Ok(())
    }
    #[cfg(not(unix))]
    {
        std::fs::create_dir_all(path)
    }
}

/// Narrow `path` and every directory above it as far as `root`, both included.
///
/// Stops at `root` rather than walking to `/`: the directories above the state directory are the
/// user's own home and are none of this program's business.
///
/// A link is stepped over rather than followed. `set_permissions` resolves one, and the bound above
/// is a comparison of paths, which says where a name sits and nothing about where it leads: a
/// linked `sessions` directory would otherwise have this narrowing a directory somewhere else
/// entirely, which is the thing the bound exists to prevent.
#[cfg(unix)]
fn tighten(root: &Path, path: &Path) {
    use std::os::unix::fs::PermissionsExt;
    if !path.starts_with(root) {
        return;
    }
    let mut level = Some(path);
    while let Some(here) = level {
        if !is_link(here) {
            let _ = std::fs::set_permissions(here, std::fs::Permissions::from_mode(0o700));
        }
        if here == root {
            return;
        }
        level = here.parent();
    }
}

/// Whether the name itself is a link, rather than what it may lead to.
#[cfg(unix)]
fn is_link(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok_and(|found| found.file_type().is_symlink())
}

/// Write `contents` to `path`, readable only by this user.
///
/// The mode is asked for as the file is created rather than set once it is written. Several
/// callers write a temporary file and rename it over the real one, so a mode applied afterwards
/// would leave the contents readable for the length of the write, and the rename would carry the
/// temporary file's mode onto the real name anyway.
///
/// A file that is already there is tightened too, since one written by an older build has whatever
/// the umask gave it.
pub fn write_file(path: &Path, contents: &[u8]) -> std::io::Result<()> {
    let mut file = open_private(std::fs::OpenOptions::new().write(true).truncate(true), path)?;
    file.write_all(contents)
}

/// Write `text` over `path` through a temporary file beside it, so an interrupted write leaves the
/// file as it was and a reader never sees half of it.
///
/// The temporary file is made by [`create_temporary`]: a name of its own that this write created,
/// so two sessions writing at once never write into one file and a name another process planted
/// is never written through. It is removed when the write or the rename fails.
pub fn replace(path: &Path, text: impl AsRef<[u8]>) -> std::io::Result<()> {
    replace_through(path, path, text.as_ref())
}

/// [`replace`] for a file whose temporary is named for `stem` and not for the file: `target` is
/// replaced by what is written to a file [`create_temporary`] makes beside `stem`, which has to be
/// on the same file system as `target`.
///
/// Public for a writer in another crate whose temporary is named for something other than the
/// file, such as a session's id, so that its sweep can recognise the name.
pub fn replace_through(stem: &Path, target: &Path, text: &[u8]) -> std::io::Result<()> {
    let (temporary, mut file) = create_temporary(stem)?;
    let written = file.write_all(text).and_then(|()| {
        // Closed before the rename, which Windows refuses while a handle is open on either name.
        drop(file);
        std::fs::rename(&temporary, target)
    });
    if written.is_err() {
        let _ = std::fs::remove_file(&temporary);
    }
    written
}

/// Write `text` as `name` in `directory` as [`replace`] does, where `directory` is a directory
/// somebody already judged and no link may lead the write anywhere else.
///
/// On a Unix platform `directory` is opened once, one component at a time with a link refused at
/// each, and the temporary file, the rename and the clean-up are all made relative to that open
/// directory. The temporary file is created exclusively under a name from [`temporary_name`], and
/// a taken name is replaced by another as [`create_temporary`] does. A link made at any level of
/// `directory` after the judgement therefore fails the write rather than redirecting it, and
/// nothing resolves the directory a second time. `directory` is
/// expected to be a resolved path. Elsewhere the path is resolved by each call, as [`replace`]
/// does.
pub fn replace_in(
    directory: &Path,
    name: &std::ffi::OsStr,
    text: impl AsRef<[u8]>,
) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        let held = bravebot_sandbox::beneath::directory(directory)?;
        let (temporary, file) = create_temporary_in(&held, name)?;
        let written = std::fs::File::from(file)
            .write_all(text.as_ref())
            .and_then(|()| {
                rustix::fs::renameat(&held, &temporary, &held, name).map_err(Into::into)
            });
        if written.is_err() {
            #[expect(
                clippy::let_underscore_must_use,
                reason = "the write's own error is returned, and the temporary file may not exist"
            )]
            let _ = rustix::fs::unlinkat(&held, &temporary, rustix::fs::AtFlags::empty());
        }
        written
    }
    #[cfg(not(unix))]
    {
        replace(&directory.join(name), text)
    }
}

/// [`create_temporary`] relative to the open directory `held`: a file beside `name` that no other
/// process had made, created exclusively and never through a link, readable only by this user.
#[cfg(unix)]
fn create_temporary_in(
    held: &rustix::fd::OwnedFd,
    name: &std::ffi::OsStr,
) -> std::io::Result<(std::ffi::OsString, rustix::fd::OwnedFd)> {
    create_temporary_in_named(held, || temporary_name(name))
}

/// [`create_temporary_in`] with the names to try chosen by the caller, so a test can offer names
/// that are taken.
#[cfg(unix)]
fn create_temporary_in_named(
    held: &rustix::fd::OwnedFd,
    mut next: impl FnMut() -> std::ffi::OsString,
) -> std::io::Result<(std::ffi::OsString, rustix::fd::OwnedFd)> {
    use rustix::fs::{Mode, OFlags};
    let mut last = None;
    for _ in 0..TEMPORARY_ATTEMPTS {
        let temporary = next();
        match rustix::fs::openat(
            held,
            &temporary,
            OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW | OFlags::CLOEXEC,
            Mode::RUSR | Mode::WUSR,
        ) {
            Ok(file) => return Ok((temporary, file)),
            Err(err) if err == rustix::io::Errno::EXIST => last = Some(err.into()),
            Err(err) => return Err(err.into()),
        }
    }
    Err(last.unwrap_or_else(|| std::io::Error::from(std::io::ErrorKind::AlreadyExists)))
}

/// How many names [`create_temporary`] tries before it gives up.
///
/// A name's component comes from [`unpredictable`], so a taken name is one another process
/// planted on purpose, not a collision. Giving up after a few costs a stage that fills names with
/// links a failed write and nothing else.
pub(crate) const TEMPORARY_ATTEMPTS: usize = 16;

/// Create a file beside `stem`, named `stem`, a component from [`unpredictable`] and `.tmp`, that
/// no other process had made, and return its name with the file open for writing, readable only by
/// this user.
///
/// The file is created exclusively (`O_CREAT | O_EXCL`), which refuses a name that is taken and
/// does not follow a link standing there, a dangling one included. A directory a confined stage may
/// write lets it plant names, so the name must not be one the stage can compute: a name made from
/// the process number and a counter can be, since the process number is readable from `/proc`. The
/// component is not derived from either, and the exclusive creation makes a name that was planted
/// fail the attempt rather than be written through. A taken name is replaced by another up to
/// [`TEMPORARY_ATTEMPTS`] times, and then the `AlreadyExists` is returned.
pub(crate) fn create_temporary(stem: &Path) -> std::io::Result<(PathBuf, std::fs::File)> {
    create_named(stem, exclusively)
}

/// [`create_temporary`] with the way the file is opened chosen by the caller, for a platform whose
/// private file is made another way.
fn create_named(
    stem: &Path,
    open: fn(&Path) -> std::io::Result<std::fs::File>,
) -> std::io::Result<(PathBuf, std::fs::File)> {
    create_first_free(|| PathBuf::from(temporary_name(stem.as_os_str())), open)
}

/// Create the file at the first name `next` gives that `open` creates, trying up to
/// [`TEMPORARY_ATTEMPTS`] names. `open` must refuse a taken name with `AlreadyExists`, which moves
/// on to the next name; any other error is returned. After the last name the `AlreadyExists` is
/// returned.
pub(crate) fn create_first_free(
    mut next: impl FnMut() -> PathBuf,
    mut open: impl FnMut(&Path) -> std::io::Result<std::fs::File>,
) -> std::io::Result<(PathBuf, std::fs::File)> {
    let mut last = None;
    for _ in 0..TEMPORARY_ATTEMPTS {
        let name = next();
        match open(&name) {
            Ok(file) => return Ok((name, file)),
            Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => last = Some(err),
            Err(err) => return Err(err),
        }
    }
    Err(last.unwrap_or_else(|| std::io::Error::from(std::io::ErrorKind::AlreadyExists)))
}

/// `stem`, a component from [`unpredictable`] and `.tmp`: the name of the next temporary file.
fn temporary_name(stem: &std::ffi::OsStr) -> std::ffi::OsString {
    let mut name = stem.to_owned();
    name.push(format!(".{:032x}.tmp", unpredictable()));
    name
}

/// Create `path` readable only by this user, refusing a name that is taken.
pub(crate) fn exclusively(path: &Path) -> std::io::Result<std::fs::File> {
    open_private(
        std::fs::OpenOptions::new().write(true).create_new(true),
        path,
    )
}

/// A 128-bit value for a file name, as two 64-bit hashes.
///
/// Each half is a SipHash output under the keys of a new `RandomState`, which the standard library
/// takes from the operating system once per thread and steps on each call, over a counter, the
/// clock and the process number. It is not a cryptographic random number generator and is not
/// claimed to hold against a process that reads this one's memory. It needs no dependency, and two
/// calls in one process differ. `vet::random_name` and `plugin_git::Scratch::under` each hash into
/// a 64-bit name of 16 hexadecimal digits; a name here is 128 bits, 32 digits, so it is made from
/// two hashes.
pub(crate) fn unpredictable() -> u128 {
    use std::hash::{BuildHasher as _, Hasher as _};
    static CALLS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let call = CALLS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_nanos());
    let half = |half: u64| {
        let mut hasher = std::collections::hash_map::RandomState::new().build_hasher();
        hasher.write_u64(half);
        hasher.write_u64(call);
        hasher.write_u128(nanos);
        hasher.write_u32(std::process::id());
        u128::from(hasher.finish())
    };
    (half(0) << 64) | half(1)
}

/// Write `text` to `file` and sync it to disk, then close it.
fn write_synced(mut file: std::fs::File, text: &[u8]) -> std::io::Result<()> {
    file.write_all(text)?;
    // On disk before the rename, or a crash just after it can leave the name on an empty
    // file where a filesystem orders the rename first.
    file.sync_all()
}

/// Write `text` as `file` in `directory`, for a file holding a secret, through a temporary file
/// beside it that is private to this account (STATE-1), as [`replace`] writes one. It differs from
/// [`replace`] in creating `directory` first and in syncing the temporary file to disk before the
/// rename.
///
/// The temporary file is made by [`create_temporary`] and removed when any step fails, so a failed
/// write leaves the file that was there and no copy of the secret beside it. Windows creates it
/// through [`bravebot_skus::store::create_private`], which creates the name exclusively
/// (`CREATE_NEW`) with the list that grants it to this account only in the one open, so a taken
/// name is refused there as it is on Unix.
pub(crate) fn replace_private(directory: &Path, file: &str, text: &str) -> std::io::Result<()> {
    create_directory(directory)?;
    let path = directory.join(file);
    #[cfg(unix)]
    let created = create_temporary(&path);
    #[cfg(not(unix))]
    let created = create_named(&path, bravebot_skus::store::create_private);
    let (temporary, handle) = created?;
    // The file is closed when `write_synced` returns, before the rename, which Windows refuses while
    // a handle is still open on either name.
    let written =
        write_synced(handle, text.as_bytes()).and_then(|()| std::fs::rename(&temporary, &path));
    if written.is_err() {
        std::fs::remove_file(&temporary).unwrap_or_default();
    }
    written
}

/// Write `contents` to a file that is not there yet, readable only by this user.
///
/// Refuses, with `AlreadyExists`, a name that is taken, a link included, so a writer that must
/// never replace a file asks for this and not for [`write_file`]. A write that fails removes the
/// file, so the name is not left half written. A failure of that removal is discarded, and the
/// write's error is the one returned.
pub fn create_new_file(path: &Path, contents: &[u8]) -> std::io::Result<()> {
    let file = open_private(
        std::fs::OpenOptions::new().write(true).create_new(true),
        path,
    )?;
    write_or_remove(file, path, contents)
}

fn write_or_remove(
    mut file: impl std::io::Write,
    path: &Path,
    contents: &[u8],
) -> std::io::Result<()> {
    if let Err(error) = file.write_all(contents) {
        drop(file);
        std::fs::remove_file(path).unwrap_or_default();
        return Err(error);
    }
    Ok(())
}

/// Open `path` to add to the end of it, readable only by this user.
///
/// Appending rather than rewriting is worth a second opening for: the history file is added to
/// once per prompt, and rewriting it would make that cost grow with how much history there is.
pub fn append_to_file(path: &Path) -> std::io::Result<std::fs::File> {
    open_private(std::fs::OpenOptions::new().append(true), path)
}

/// Open a file reachable only by this user.
///
/// Almost always one under the state directory. The exception is an exported transcript, which
/// SESSION-17 gives the same mode as the record it was recounted from.
fn open_private(options: &mut std::fs::OpenOptions, path: &Path) -> std::io::Result<std::fs::File> {
    options.create(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let file = options.open(path)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = file.set_permissions(std::fs::Permissions::from_mode(0o600));
    }
    Ok(file)
}

/// Which of the variables the platform states a profile directory in decides the answer.
///
/// A function of the values, so both orders are checked on every platform the resolver is compiled
/// for rather than only on the one whose variable happens to be set.
#[cfg(test)]
mod resolution {
    use super::*;

    /// A variable as the environment hands one over.
    fn named(variable: &'static str, value: &str) -> (&'static str, Option<OsString>) {
        (variable, Some(OsString::from(value)))
    }

    /// A directory a person could name in [`STATE_VARIABLE`], absolute where the test runs.
    #[cfg(windows)]
    const NAMED_DIRECTORY: &str = "C:\\srv\\ci\\state";
    #[cfg(not(windows))]
    const NAMED_DIRECTORY: &str = "/srv/ci/state";

    /// STATE-2: stock Windows sets no `HOME`, so a state directory there is the profile directory the
    /// platform does name or nothing at all. Nothing at all is a session that works once and forgets:
    /// no settings of the user's own, no session to resume, no history, and no skills.
    #[test]
    fn the_profile_directory_answers_where_no_home_is_named() {
        let profile = Path::new("C:\\Users\\someone");
        assert_eq!(
            resolve([("HOME", None), named("USERPROFILE", "C:\\Users\\someone")]),
            Some(("USERPROFILE", profile.join(DIRECTORY)))
        );
        assert_eq!(
            resolve([
                named("HOME", ""),
                named("USERPROFILE", "C:\\Users\\someone")
            ]),
            Some(("USERPROFILE", profile.join(DIRECTORY))),
            "a variable exported empty took away a profile directory the platform names"
        );
    }

    /// SANDBOX-12 refuses a stage the state directory by the name the sandbox crate holds. A second
    /// spelling here would leave the directory the files are written to unrefused.
    #[test]
    fn the_state_directory_is_the_one_the_sandbox_refuses() {
        let refused = bravebot_sandbox::base::run_base(
            bravebot_sandbox::base::Prelude::Linux,
            Path::new("/scratch"),
            Some(Path::new("/somebody")),
            None,
        )
        .unreadable;
        let (_, state) = resolve([named("HOME", "/somebody")]).expect("a home");

        assert!(refused.contains(&state), "{state:?} not in {refused:?}");
    }

    /// STATE-2: a shell environment that sets `HOME` has been told where the profile is, and every
    /// other tool run from it reads that. A state directory somewhere else would leave the settings
    /// and history of one session unreachable from the next, in whichever shell it was started from.
    #[test]
    fn a_named_home_answers_before_the_profile_directory() {
        assert_eq!(
            resolve([
                named("HOME", "/somebody"),
                named("USERPROFILE", "C:\\Users\\someone")
            ]),
            Some(("HOME", PathBuf::from("/somebody").join(DIRECTORY)))
        );
    }

    /// STATE-2: the directory a person names is the state directory, not a profile directory to put
    /// `.bravebot` under. Joining the name on would put a CI job's state in a hidden directory
    /// inside the one it was given, and the person who set the variable would not find it where
    /// they pointed.
    #[test]
    fn a_directory_named_in_the_environment_is_the_state_directory_itself() {
        assert_eq!(
            resolve_stated(
                Some(OsString::from(NAMED_DIRECTORY)),
                [named("HOME", "/somebody")]
            ),
            Some((STATE_VARIABLE, PathBuf::from(NAMED_DIRECTORY)))
        );
    }

    /// STATE-2: a person who set the variable has said where the state is, and a `HOME` that is also
    /// set is the profile directory, not the state. Reading them the other way round would leave the
    /// variable doing nothing on every machine that has a `HOME`, which is every machine this is
    /// set on.
    #[test]
    fn a_directory_named_in_the_environment_answers_before_the_profile_directory() {
        assert_eq!(
            resolve_stated(
                Some(OsString::from(NAMED_DIRECTORY)),
                [
                    named("HOME", "/somebody"),
                    named("USERPROFILE", "C:\\Users\\someone")
                ]
            ),
            Some((STATE_VARIABLE, PathBuf::from(NAMED_DIRECTORY)))
        );
    }

    /// STATE-2: a value that is empty, or that is not an absolute path, names no directory, so the
    /// profile directory answers as though it were unset. A relative one would name a directory under
    /// wherever the session started, which is a location nobody stated.
    #[test]
    fn a_value_that_names_no_directory_is_passed_over() {
        let under_home = Some(("HOME", PathBuf::from("/somebody").join(DIRECTORY)));
        for value in ["", "state", "./state", "../state", "~/state", "$HOME/state"] {
            assert_eq!(
                resolve_stated(Some(OsString::from(value)), [named("HOME", "/somebody")]),
                under_home,
                "{value:?} was taken as a directory"
            );
        }
        assert_eq!(
            resolve_stated(None, [named("HOME", "/somebody")]),
            under_home,
            "an unset variable changed the profile directory's answer"
        );
    }

    /// STATE-2: a directory a person names is the state directory byte for byte, and one whose name is
    /// not UTF-8 is not the directory its U+FFFD rendering spells. A resolver that went through text
    /// would answer with the second, or pass the first over as naming nothing and let `HOME` answer,
    /// and either way the history of a job given its own state would land in a directory it was not
    /// given.
    #[cfg(unix)]
    #[test]
    fn a_directory_that_is_not_text_is_the_state_directory_and_not_its_lookalike() {
        use std::ffi::OsStr;
        use std::os::unix::ffi::OsStrExt;

        let invalid = OsStr::from_bytes(b"/srv/state-\xff");
        let lookalike = OsStr::new("/srv/state-\u{FFFD}");
        let answer = |stated: &OsStr| {
            resolve_stated(Some(stated.to_os_string()), [named("HOME", "/somebody")])
        };

        assert_eq!(
            answer(invalid),
            Some((STATE_VARIABLE, PathBuf::from(invalid)))
        );
        assert_eq!(
            answer(lookalike),
            Some((STATE_VARIABLE, PathBuf::from(lookalike)))
        );
        assert_ne!(answer(invalid), answer(lookalike));
    }

    /// `doctor` blames a value that was passed over, so a directory the resolver takes is never
    /// blamed. One whose name is not UTF-8 is such a directory, and a report that read the value as
    /// text would call it not a directory and send its owner looking for a mistake they did not make.
    #[cfg(unix)]
    #[test]
    fn a_directory_that_is_not_text_is_not_reported_as_passed_over() {
        use std::ffi::OsStr;
        use std::os::unix::ffi::OsStrExt;

        for value in [
            OsStr::from_bytes(b"/srv/state-\xff"),
            OsStr::new("/srv/state-\u{FFFD}"),
        ] {
            assert!(
                !holds_a_value_passed_over(Some(value)),
                "{value:?} was reported as naming no directory"
            );
        }
    }

    /// STATE-2: passing a value over leaves the machine as it was, and a machine that names nothing
    /// else has no state directory. The refusal of a guessed location is the clause's reason for
    /// existing, and a working-directory or temporary fallback behind a bad value would be the case
    /// it rules out.
    #[test]
    fn a_value_that_names_no_directory_leaves_no_state_directory_to_guess() {
        for value in ["", "state", "./state", "~/state"] {
            assert_eq!(
                resolve_stated(Some(OsString::from(value)), [("HOME", None)]),
                None,
                "{value:?} produced a location nothing stated"
            );
        }
    }

    /// `doctor` says when the variable was set and named nothing, and says nothing for the ordinary
    /// cases: unset, empty, or a directory. A report that warned of an empty value would fire in every
    /// environment that exports the variable blank, and one that missed a relative value leaves the
    /// person who typed one with a state directory they did not choose and no word of why.
    #[test]
    fn a_value_that_names_no_directory_is_reported_as_passed_over() {
        let held = |value: &str| holds_a_value_passed_over(Some(std::ffi::OsStr::new(value)));
        for value in ["state", "./state", "../state", "~/state", "$HOME/state"] {
            assert!(held(value), "{value:?} was not reported");
        }
        for value in ["", NAMED_DIRECTORY] {
            assert!(!held(value), "{value:?} was reported");
        }
        assert!(
            !holds_a_value_passed_over(None),
            "an unset variable was reported"
        );
    }

    /// `doctor` names the variables that were looked at when there is no directory, so the list is
    /// the one the resolver reads, in the order it reads them: a variable the resolver consults and
    /// the report omits sends somebody to set the wrong one.
    #[test]
    fn the_variables_a_report_names_are_the_ones_read() {
        let mut read = vec![STATE_VARIABLE];
        read.extend(PROFILE_VARIABLES);
        assert_eq!(STATE_VARIABLES, read.as_slice());
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    /// A scratch directory that removes itself.
    struct Scratch {
        path: PathBuf,
    }

    impl Scratch {
        fn new(name: &str) -> Self {
            let path = crate::testutil::scratch_dir(name);
            let _ = std::fs::remove_dir_all(&path);
            std::fs::create_dir_all(&path).expect("create scratch");
            Self {
                path: path.canonicalize().expect("canonical scratch"),
            }
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.path);
        }
    }

    fn mode_of(path: &Path) -> u32 {
        std::fs::metadata(path)
            .expect("exists")
            .permissions()
            .mode()
            & 0o777
    }

    fn loosen(path: &Path, mode: u32) {
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).expect("loosen");
    }

    struct FailingWrite;

    impl std::io::Write for FailingWrite {
        fn write(&mut self, _buf: &[u8]) -> std::io::Result<usize> {
            Err(std::io::Error::other("the disk is full"))
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    /// A failed write must not leave the new name in place, or the next create refuses it as taken.
    #[test]
    fn a_failed_write_of_a_new_file_removes_the_name_and_returns_the_write_error() {
        let scratch = Scratch::new("create-new-write-fails");
        let path = scratch.path.join("partial");
        std::fs::write(&path, b"half").unwrap();

        let error = write_or_remove(FailingWrite, &path, b"more").unwrap_err();

        assert_eq!(error.kind(), std::io::ErrorKind::Other);
        assert!(!path.exists(), "the half-written file was left behind");

        let missing = scratch.path.join("missing");
        let error = write_or_remove(FailingWrite, &missing, b"more").unwrap_err();
        assert_eq!(error.kind(), std::io::ErrorKind::Other);
    }

    /// The longest a file name beside a key can get: the key, `.jsonl`, and the temporary name
    /// [`replace`] gives the file while it rewrites it.
    fn longest_name_for(key: &str) -> String {
        format!("{key}.jsonl.{:032x}.tmp", u128::MAX)
    }

    /// TRUST-23: a directory three components of 255 bytes deep has a name no file system takes as
    /// one file name, so the key stands for it in a bounded name. Nothing that is built from the key
    /// can then be refused for its length, whichever record or directory it names.
    #[test]
    fn a_path_of_any_length_has_a_key_that_fits_a_file_name() {
        let widest = format!(
            "/{}/{}/{}",
            "a".repeat(255),
            "b".repeat(255),
            "c".repeat(255)
        );
        for path in [
            widest,
            format!("/{}", "x".repeat(MOST_KEY_BYTES)),
            format!("/{}", "x".repeat(10_000)),
        ] {
            let key = key_for(Path::new(&path));
            assert!(key.len() <= MOST_KEY_BYTES, "{} bytes", key.len());
            assert!(!key.contains('/') && !key.is_empty(), "{key}");
            let name = longest_name_for(&key);
            assert!(name.len() <= 255, "{} bytes in {name}", name.len());
        }
    }

    /// A key of up to the bound is the path's name as it is, so every record and session directory a
    /// path of that length already has is found under the name it was written to. One byte over the
    /// bound is the first that is cut. A rule that cut sooner would orphan the records of paths that
    /// were working.
    #[test]
    fn a_path_whose_name_fits_keeps_it_and_the_next_byte_is_the_first_cut() {
        assert_eq!(
            key_for(Path::new("/Users/me/my project/x_y.z")),
            "-Users-me-my-project-x_y.z"
        );
        let fits = format!("/{}", "x".repeat(MOST_KEY_BYTES - 1));
        assert_eq!(key_for(Path::new(&fits)), fits.replace('/', "-"));
        let over = format!("/{}", "x".repeat(MOST_KEY_BYTES));
        let key = key_for(Path::new(&over));
        assert_ne!(key, over.replace('/', "-"));
        assert!(key.starts_with("-xxxx"), "{key}");
    }

    /// The directory a session ran in is the resolved root, which Windows spells `\\?\C:\work`, and
    /// the directory the person resumes from is read as `C:\work`. One directory has one key, so
    /// the resume line printed at the end of the session finds the session. A network path keeps its
    /// prefix and is another place than the same text without it.
    #[test]
    fn the_verbatim_and_the_ordinary_spelling_of_a_drive_path_have_one_key() {
        assert_eq!(
            key_for(Path::new(r"\\?\C:\Users\me\work")),
            key_for(Path::new(r"C:\Users\me\work"))
        );
        assert_eq!(key_for(Path::new(r"C:\Users\me\work")), "C--Users-me-work");
        assert_ne!(
            key_for(Path::new(r"\\?\UNC\server\share")),
            key_for(Path::new(r"UNC\server\share"))
        );
    }

    /// What an earlier version filed under the `\\?\` key is found under the key in use. A
    /// directory is renamed whole, a file likewise, and the entry is gone from the earlier name.
    #[test]
    fn an_entry_filed_under_the_prefixed_key_is_found_under_the_plain_one() {
        let scratch = Scratch::new("home-adopt");
        let project = Path::new(r"C:\Users\me\work");
        let earlier = key_of(Path::new(r"\\?\C:\Users\me\work"));
        assert_ne!(earlier, key_for(project), "the fixture needs two keys");

        let directories = scratch.path.join("sessions");
        std::fs::create_dir_all(directories.join(&earlier)).unwrap();
        std::fs::write(directories.join(&earlier).join("one.json"), "{}").unwrap();
        adopt_earlier_key(&directories, project, "");
        assert!(
            directories
                .join(key_for(project))
                .join("one.json")
                .is_file()
        );
        assert!(!directories.join(&earlier).exists());

        let files = scratch.path.join("remembered");
        std::fs::create_dir_all(&files).unwrap();
        std::fs::write(files.join(format!("{earlier}.jsonl")), "line\n").unwrap();
        adopt_earlier_key(&files, project, ".jsonl");
        assert_eq!(
            std::fs::read_to_string(files.join(format!("{}.jsonl", key_for(project)))).unwrap(),
            "line\n"
        );
        assert!(!files.join(format!("{earlier}.jsonl")).exists());
    }

    /// A session made under the plain key before the earlier ones were moved, and the earlier ones,
    /// are all listed afterwards. An item present under both names is left where it is.
    #[test]
    fn two_directories_for_one_project_are_merged_without_replacing_anything() {
        let scratch = Scratch::new("home-adopt-merge");
        let project = Path::new(r"C:\work");
        let earlier = key_of(Path::new(r"\\?\C:\work"));
        let now = scratch.path.join(key_for(project));
        let before = scratch.path.join(&earlier);
        std::fs::create_dir_all(&now).unwrap();
        std::fs::create_dir_all(&before).unwrap();
        std::fs::write(now.join("new.json"), "new").unwrap();
        std::fs::write(before.join("old.json"), "old").unwrap();
        std::fs::write(before.join("new.json"), "stale").unwrap();

        adopt_earlier_key(&scratch.path, project, "");

        assert_eq!(
            std::fs::read_to_string(now.join("old.json")).unwrap(),
            "old"
        );
        assert_eq!(
            std::fs::read_to_string(now.join("new.json")).unwrap(),
            "new"
        );
        assert!(
            before.join("new.json").exists(),
            "{before:?} still holds the one it could not move"
        );
    }

    /// Two files for one project cannot be joined without reading them, so neither is replaced or
    /// removed.
    #[test]
    fn two_files_for_one_project_are_each_left_as_they_were() {
        let scratch = Scratch::new("home-adopt-files");
        let project = Path::new(r"C:\work");
        let earlier = scratch
            .path
            .join(format!("{}.jsonl", key_of(Path::new(r"\\?\C:\work"))));
        let now = scratch.path.join(format!("{}.jsonl", key_for(project)));
        std::fs::write(&earlier, "before\n").unwrap();
        std::fs::write(&now, "now\n").unwrap();

        adopt_earlier_key(&scratch.path, project, ".jsonl");

        assert_eq!(std::fs::read_to_string(&earlier).unwrap(), "before\n");
        assert_eq!(std::fs::read_to_string(&now).unwrap(), "now\n");
    }

    /// A path with no prefixed spelling has no earlier key, and nothing is touched for it. Neither
    /// is a network path, whose key was never given with the prefix dropped.
    #[test]
    fn only_a_drive_path_has_an_earlier_key() {
        assert!(earlier_key_for(Path::new("/Users/me/work")).is_none());
        assert!(earlier_key_for(Path::new(r"\\?\UNC\server\share")).is_none());
        assert_eq!(
            earlier_key_for(Path::new(r"C:\work")),
            earlier_key_for(Path::new(r"\\?\C:\work")),
        );
    }

    /// An exact key ends in the digest of the path, so directories whose names reduce to one
    /// readable name have a key each. `key_for` joins `/a/b`, `/a-b` and `/a b` into one name, and a
    /// record filed under that name would be read and cleared by all three.
    #[test]
    fn directories_whose_names_reduce_to_one_name_have_three_exact_keys() {
        let keys: Vec<String> = ["/a/b", "/a-b", "/a b"]
            .iter()
            .map(|path| exact_key_for(Path::new(path)))
            .collect();
        assert_eq!(
            key_for(Path::new("/a/b")),
            key_for(Path::new("/a b")),
            "the fixture needs names the lossy key joins"
        );
        assert_ne!(keys[0], keys[1]);
        assert_ne!(keys[0], keys[2]);
        assert_ne!(keys[1], keys[2]);
        assert!(keys[0].starts_with("-a-b-"), "{}", keys[0]);
        assert_eq!(keys[0], exact_key_for(Path::new("/a/b")));
    }

    /// The exact key of a path of any length fits a file name beside its `.jsonl` and temporary
    /// suffixes, and two long paths that differ only after the kept part have two keys.
    #[test]
    fn an_exact_key_fits_a_file_name_and_keeps_long_paths_apart() {
        let stem = "a".repeat(400);
        let one = exact_key_for(Path::new(&format!("/{stem}/one")));
        let two = exact_key_for(Path::new(&format!("/{stem}/two")));
        assert!(one.len() <= MOST_KEY_BYTES, "{} bytes", one.len());
        assert!(longest_name_for(&one).len() <= 255);
        assert_ne!(one, two);
        let exactly = exact_key_for(Path::new(&format!("/{}", "x".repeat(MOST_KEY_BYTES))));
        assert!(exactly.len() <= MOST_KEY_BYTES, "{} bytes", exactly.len());
    }

    /// The exact key of the `\\?\` spelling of a drive path is the key of the ordinary spelling,
    /// and a network path keeps its prefix, as it does for `key_for`.
    #[test]
    fn the_verbatim_and_the_ordinary_spelling_of_a_drive_path_have_one_exact_key() {
        assert_eq!(
            exact_key_for(Path::new(r"\\?\C:\work")),
            exact_key_for(Path::new(r"C:\work"))
        );
        assert_ne!(
            exact_key_for(Path::new(r"\\?\UNC\server\share")),
            exact_key_for(Path::new(r"UNC\server\share"))
        );
    }

    /// The same path has the same exact key every time, and a long one stays the key `key_for`
    /// gives it, since both cut the name the same way before the digest.
    #[test]
    fn an_exact_key_is_stable_and_agrees_with_the_bounded_key_of_a_long_path() {
        let path = format!("/{}", "x".repeat(300));
        assert_eq!(
            exact_key_for(Path::new(&path)),
            exact_key_for(Path::new(&path))
        );
        assert_eq!(
            exact_key_for(Path::new(&path)),
            key_for(Path::new(&path)),
            "a long path has the one cut-and-digested key"
        );
    }

    /// The same path has the same key every time, since the record is looked for under it by a
    /// later session.
    #[test]
    fn a_long_path_has_the_same_key_each_time() {
        let path = format!("/{}", "x".repeat(600));
        assert_eq!(key_for(Path::new(&path)), key_for(Path::new(&path)));
    }

    /// The key of `/` followed by 300 `x` is 166 `x`, a dash and the first 16 bytes of the SHA-256
    /// of those 301 bytes in hex. The session-review script's selftest pins the same string, so the
    /// two implementations of the key cannot drift apart.
    #[test]
    fn the_key_of_a_long_path_is_a_fixed_string_the_session_review_script_also_pins() {
        let path = format!("/{}", "x".repeat(300));
        assert_eq!(
            key_for(Path::new(&path)),
            format!("-{}-2f2e149caf438697dcb448f24724e955", "x".repeat(166))
        );
    }

    /// PATH-007: the digest covers the whole path, so two long directories that differ only after
    /// the part of the name that is kept have two keys. A key made of the cut name alone is one
    /// record for both, which is a yes given in one answering for the other's session store.
    #[test]
    fn two_long_paths_that_differ_only_late_have_two_keys() {
        let stem = "a".repeat(400);
        let one = format!("/{stem}/one");
        let two = format!("/{stem}/two");
        assert_ne!(key_for(Path::new(&one)), key_for(Path::new(&two)));
    }

    /// PATH-007: a long path and its lookalike under the lossy mangling, which turns `/` and `-`
    /// alike into a dash, are two paths a volume holds apart, so they have two keys. Short ones
    /// still share one, as they did, and that is what the record's own path settles.
    #[test]
    fn long_paths_the_mangling_would_join_have_two_keys() {
        let tail = "z".repeat(400);
        let nested = format!("/a/b/{tail}");
        let flat = format!("/a-b/{tail}");
        assert_ne!(key_for(Path::new(&nested)), key_for(Path::new(&flat)));
        assert_eq!(
            key_for(Path::new("/a/b")),
            key_for(Path::new("/a-b")),
            "short names are joined as before"
        );
    }

    /// PATH-003: a long name that is not UTF-8 and the long name its replacement character spells
    /// have two keys. The digest is of the bytes, so a lossy rendering ahead of it would give both
    /// the same one.
    #[test]
    fn a_long_name_that_is_not_text_and_its_lossy_lookalike_have_two_keys() {
        use std::ffi::OsStr;
        use std::os::unix::ffi::OsStrExt;

        let mut invalid = b"/".to_vec();
        invalid.extend(b"d".repeat(300));
        invalid.push(0xff);
        let lookalike = format!("/{}\u{FFFD}", "d".repeat(300));

        let from_bytes = key_for(Path::new(OsStr::from_bytes(&invalid)));
        let from_text = key_for(Path::new(&lookalike));
        assert_ne!(from_bytes, from_text);
        assert!(from_bytes.len() <= MOST_KEY_BYTES);
    }

    /// A key that has a digest in it is still one path segment, so it makes a file and a directory
    /// of the name it gives, which is what the record and the session store do with it.
    #[test]
    fn the_key_of_a_long_path_can_name_a_file_and_a_directory() {
        let scratch = Scratch::new("home-long-key");
        let key = key_for(Path::new(&format!(
            "/{}/{}/{}",
            "a".repeat(255),
            "b".repeat(255),
            "c".repeat(255)
        )));

        let file = scratch.path.join(format!("{key}.jsonl"));
        write_file(&file, b"{}\n").expect("a file named by the key");
        replace(&file, "{}\n{}\n").expect("rewritten beside a temporary file of its own");
        let directory = scratch.path.join(&key);
        create_directory(&directory).expect("a directory named by the key");
        append_to_file(&directory.join("an-id.audit.jsonl")).expect("a file inside it");

        assert!(file.is_file() && directory.is_dir());
    }

    /// The prompt history is every path, branch name and pasted fragment somebody has typed. On a
    /// shared machine the umask decides who else can read it, and the umask is not this program's
    /// to rely on.
    #[test]
    fn a_directory_is_created_reachable_only_by_its_owner() {
        let scratch = Scratch::new("home-create");
        let made = scratch.path.join("state");
        create_directory(&made).expect("created");

        assert_eq!(mode_of(&made), 0o700);
    }

    /// A machine that has already run an older build has the directory at whatever the umask gave
    /// it, and creating it again would leave it there: `create_dir_all` succeeds without touching
    /// the mode of something that already exists.
    #[test]
    fn a_directory_left_open_by_an_older_build_is_narrowed() {
        let scratch = Scratch::new("home-tighten");
        let state = scratch.path.join("state");
        let inside = state.join("sessions");
        std::fs::create_dir_all(&inside).expect("create");
        loosen(&state, 0o755);
        loosen(&inside, 0o755);

        tighten(&state, &inside);

        assert_eq!(mode_of(&inside), 0o700);
        assert_eq!(
            mode_of(&state),
            0o700,
            "the directory above it was left open"
        );
    }

    /// Whose home this is, and what else is in it, is the user's business. Walking past the state
    /// directory would have this program narrowing directories it was never asked about.
    #[test]
    fn narrowing_stops_at_the_state_directory() {
        let scratch = Scratch::new("home-stops");
        let state = scratch.path.join("state");
        std::fs::create_dir_all(&state).expect("create");
        loosen(&scratch.path, 0o755);

        tighten(&state, &state);

        assert_eq!(mode_of(&state), 0o700);
        assert_eq!(
            mode_of(&scratch.path),
            0o755,
            "a directory above the state directory"
        );
    }

    /// The bound is a comparison of paths, so it says where a name sits and nothing about where it
    /// leads. Somebody who keeps their sessions on a synced volume and links the directory into
    /// place would otherwise have this program setting the mode of a directory outside the one it
    /// was given.
    #[test]
    fn narrowing_does_not_follow_a_link_out_of_the_state_directory() {
        let scratch = Scratch::new("home-link");
        let state = scratch.path.join("state");
        let elsewhere = scratch.path.join("elsewhere");
        std::fs::create_dir_all(&state).expect("create");
        std::fs::create_dir_all(&elsewhere).expect("create");
        let linked = state.join("sessions");
        std::os::unix::fs::symlink(&elsewhere, &linked).expect("link");
        loosen(&elsewhere, 0o755);

        tighten(&state, &linked);

        assert_eq!(
            mode_of(&elsewhere),
            0o755,
            "a directory outside the state directory was narrowed through a link"
        );
        assert_eq!(mode_of(&state), 0o700, "the state directory itself");
    }

    #[test]
    fn a_file_is_written_readable_only_by_its_owner() {
        let scratch = Scratch::new("home-write");
        let file = scratch.path.join("history");
        write_file(&file, b"a prompt\n").expect("written");

        assert_eq!(mode_of(&file), 0o600);
        assert_eq!(std::fs::read_to_string(&file).expect("read"), "a prompt\n");
    }

    /// A write relative to a directory refuses a link at any level of it, so the directory a caller
    /// judged is the one written, and it writes whole, private and leaves nothing beside it where
    /// the rename fails. A write that resolves the directory by name follows the link.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_replacement_in_a_judged_directory_follows_no_link_to_it() {
        let scratch = Scratch::new("home-replace-in");
        let real = scratch.path.join("real");
        std::fs::create_dir_all(&real).expect("directory");
        let name = std::ffi::OsStr::new("settings.json");
        replace_in(&real, name, "one\n").expect("written");
        replace_in(&real, name, "two\n").expect("replaced");
        assert_eq!(std::fs::read_to_string(real.join(name)).unwrap(), "two\n");
        assert_eq!(mode_of(&real.join(name)), 0o600);
        assert_eq!(std::fs::read_dir(&real).unwrap().count(), 1);

        let elsewhere = scratch.path.join("elsewhere");
        std::fs::create_dir_all(&elsewhere).expect("directory");
        std::fs::write(elsewhere.join(name), "theirs\n").expect("file");
        let last = scratch.path.join("last");
        let above = scratch.path.join("above");
        std::os::unix::fs::symlink(&elsewhere, &last).expect("link");
        std::os::unix::fs::symlink(&scratch.path, &above).expect("link");
        for through in [last, above.join("elsewhere")] {
            assert!(replace_in(&through, name, "mine\n").is_err(), "{through:?}");
        }
        assert_eq!(
            std::fs::read_to_string(elsewhere.join(name)).unwrap(),
            "theirs\n"
        );
        assert_eq!(std::fs::read_dir(&elsewhere).unwrap().count(), 1);

        // A directory in the way makes the rename fail, after the temporary file was written.
        std::fs::create_dir_all(real.join("blocked").join("inside")).expect("blocker");
        assert!(replace_in(&real, std::ffi::OsStr::new("blocked"), "x").is_err());
        assert_eq!(std::fs::read_dir(&real).unwrap().count(), 2);
    }

    /// A name that is not UTF-8 and the name its lossy rendering spells are two files, and a
    /// replacement writes the one it was given (PATH-003). Rejects a name rendered lossily on its
    /// way to the directory. Linux only, because other hosts refuse the bytes.
    #[cfg(target_os = "linux")]
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_replacement_writes_the_name_given_and_not_its_lossy_rendering() {
        use std::os::unix::ffi::OsStrExt;

        let scratch = Scratch::new("home-replace-in-bytes");
        let bytes = std::ffi::OsStr::from_bytes(b"settings-\xff");
        let lookalike = std::ffi::OsStr::new("settings-\u{FFFD}");
        replace_in(&scratch.path, bytes, "bytes\n").expect("written");
        replace_in(&scratch.path, lookalike, "lookalike\n").expect("written");
        replace_in(&scratch.path, bytes, "bytes again\n").expect("replaced");
        assert_eq!(
            std::fs::read_to_string(scratch.path.join(bytes)).expect("read"),
            "bytes again\n"
        );
        assert_eq!(
            std::fs::read_to_string(scratch.path.join(lookalike)).expect("read"),
            "lookalike\n"
        );
        assert_eq!(std::fs::read_dir(&scratch.path).expect("listed").count(), 2);
    }

    #[test]
    fn a_replaced_file_is_whole_and_private_and_a_failed_one_leaves_nothing_beside_it() {
        let scratch = Scratch::new("home-replace");
        let file = scratch.path.join("model");
        replace(&file, "one\n").expect("written");
        replace(&file, "two\n").expect("replaced");

        assert_eq!(std::fs::read_to_string(&file).expect("read"), "two\n");
        assert_eq!(mode_of(&file), 0o600);

        // A directory in the way makes the rename fail, after the temporary file was written.
        let blocked = scratch.path.join("blocked");
        std::fs::create_dir_all(blocked.join("inside")).expect("blocker");
        assert!(replace(&blocked, "x").is_err());
        let mut names: Vec<_> = std::fs::read_dir(&scratch.path)
            .expect("listed")
            .map(|entry| {
                entry
                    .expect("entry")
                    .file_name()
                    .into_string()
                    .expect("utf8")
            })
            .collect();
        names.sort();
        assert_eq!(names, ["blocked", "model"]);
    }

    /// A key file holds a bearer token (STATE-1): it is private from creation, written into a
    /// directory made for it, and a write whose rename fails leaves no copy of the key beside it.
    #[test]
    fn a_private_replacement_is_whole_and_private_and_a_failed_one_leaves_nothing_beside_it() {
        let scratch = Scratch::new("home-replace-private");
        let directory = scratch.path.join("state");
        replace_private(&directory, "key", "one\n").expect("written");
        replace_private(&directory, "key", "two\n").expect("replaced");

        let file = directory.join("key");
        assert_eq!(std::fs::read_to_string(&file).expect("read"), "two\n");
        assert_eq!(mode_of(&file), 0o600);

        // A directory in the way makes the rename fail, after the temporary file was written.
        std::fs::create_dir_all(directory.join("blocked").join("inside")).expect("blocker");
        assert!(replace_private(&directory, "blocked", "secret").is_err());
        let mut names: Vec<_> = std::fs::read_dir(&directory)
            .expect("listed")
            .map(|entry| {
                entry
                    .expect("entry")
                    .file_name()
                    .into_string()
                    .expect("utf8")
            })
            .collect();
        names.sort();
        assert_eq!(names, ["blocked", "key"]);
    }

    /// The file an older build left is the one holding the history worth protecting, so writing it
    /// again has to narrow it rather than keep the mode it was found with.
    #[test]
    fn a_file_left_readable_by_an_older_build_is_narrowed() {
        let scratch = Scratch::new("home-rewrite");
        let file = scratch.path.join("history");
        std::fs::write(&file, "old").expect("write");
        loosen(&file, 0o644);

        write_file(&file, b"new").expect("written");

        assert_eq!(mode_of(&file), 0o600);
    }

    #[test]
    fn an_appended_file_is_readable_only_by_its_owner() {
        let scratch = Scratch::new("home-append");
        let file = scratch.path.join("history");
        let mut opened = append_to_file(&file).expect("opened");
        opened.write_all(b"one\n").expect("written");

        assert_eq!(mode_of(&file), 0o600);
    }
    /// STATE-4: a sweep chooses from plain files by their own names and times. A file written inside
    /// the period, a directory as old as the file and a link all stay out of the answer, so a caller
    /// that removes what it is given cannot remove any of them.
    #[test]
    fn only_old_plain_files_are_named_as_unwritten() {
        let scratch = Scratch::new("home-unwritten");
        let old = scratch.path.join("old");
        let new = scratch.path.join("new");
        std::fs::write(&old, "old").expect("write");
        std::fs::write(&new, "new").expect("write");
        let then = std::time::SystemTime::now() - std::time::Duration::from_secs(40 * 86_400);
        std::fs::OpenOptions::new()
            .write(true)
            .open(&old)
            .expect("open")
            .set_modified(then)
            .expect("age the file");
        let directory = scratch.path.join("directory");
        std::fs::create_dir(&directory).expect("a directory");
        std::fs::File::open(&directory)
            .expect("open the directory")
            .set_modified(then)
            .expect("age the directory");
        std::os::unix::fs::symlink(&old, scratch.path.join("linked")).expect("link");

        let cutoff = std::time::SystemTime::now() - std::time::Duration::from_secs(30 * 86_400);
        let named: Vec<_> = files_unwritten_since(&scratch.path, cutoff)
            .into_iter()
            .map(|entry| entry.path())
            .collect();

        assert_eq!(named, [old]);
    }

    /// STATE-1: a link standing as the directory itself leads outside what a sweep was given.
    #[test]
    fn a_link_standing_as_the_directory_names_nothing() {
        let scratch = Scratch::new("home-linked-directory");
        let elsewhere = scratch.path.join("elsewhere");
        std::fs::create_dir_all(elsewhere.join("inside")).expect("create");
        let old = elsewhere.join("old");
        std::fs::write(&old, "old").expect("write");
        let linked = scratch.path.join("linked");
        std::os::unix::fs::symlink(&elsewhere, &linked).expect("link");

        let cutoff = std::time::SystemTime::now() + std::time::Duration::from_secs(60);
        assert!(files_unwritten_since(&linked, cutoff).is_empty());
        assert!(directories_in(&linked).is_empty());
        assert_eq!(directories_in(&elsewhere), [elsewhere.join("inside")]);
    }

    /// STATE-1: a link standing as an entry is not a directory of its own.
    #[test]
    fn a_link_standing_as_an_entry_is_not_listed_as_a_directory() {
        let scratch = Scratch::new("home-linked-entry");
        let elsewhere = scratch.path.join("elsewhere");
        let held = scratch.path.join("held");
        std::fs::create_dir_all(&elsewhere).expect("create");
        std::fs::create_dir_all(&held).expect("create");
        std::os::unix::fs::symlink(&elsewhere, held.join("linked")).expect("link");

        assert!(directories_in(&held).is_empty());
    }

    /// STATE-1: a link another process planted where the temporary file of a replacement could be
    /// named from the process number and the write count is not written through. A process that can
    /// read this one's number from `/proc` and guess the write count would otherwise have the
    /// replacement truncate any file this account can write, and leave the real name as a link to it.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_replacement_writes_through_no_link_planted_at_a_guessable_temporary_name() {
        let scratch = Scratch::new("home-replace-planted");
        let victim = scratch.path.join("victim");
        std::fs::write(&victim, "keep").expect("victim");
        loosen(&victim, 0o644);
        for write in 0..4096 {
            let name = format!("file.{}.{write}.tmp", std::process::id());
            std::os::unix::fs::symlink(&victim, scratch.path.join(name)).expect("plant");
        }
        let file = scratch.path.join("file");

        replace(&file, "new").expect("written");

        assert_eq!(std::fs::read_to_string(&victim).expect("read"), "keep");
        assert_eq!(
            mode_of(&victim),
            0o644,
            "the mode of the file the link led to"
        );
        assert!(!is_link(&file), "the real name became a link");
        assert_eq!(std::fs::read_to_string(&file).expect("read"), "new");
    }

    /// STATE-1: the same for a key file, at a name made from the process number alone.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_private_replacement_writes_through_no_link_planted_at_a_predictable_temporary_name() {
        let scratch = Scratch::new("home-replace-private-planted");
        let directory = scratch.path.join("state");
        std::fs::create_dir_all(&directory).expect("directory");
        let victim = scratch.path.join("victim");
        std::fs::write(&victim, "keep").expect("victim");
        loosen(&victim, 0o644);
        let name = format!("key.{}.tmp", std::process::id());
        std::os::unix::fs::symlink(&victim, directory.join(name)).expect("plant");

        replace_private(&directory, "key", "secret").expect("written");

        assert_eq!(std::fs::read_to_string(&victim).expect("read"), "keep");
        assert_eq!(
            mode_of(&victim),
            0o644,
            "the mode of the file the link led to"
        );
        let file = directory.join("key");
        assert!(!is_link(&file), "the key became a link");
        assert_eq!(std::fs::read_to_string(&file).expect("read"), "secret");
    }

    /// STATE-1: a temporary file is created exclusively. A link standing at the name, whether it
    /// leads to a file or to nothing, makes the creation fail and the file it leads to is not
    /// opened. A creation that followed it would truncate the first and make the second.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_temporary_file_is_not_created_through_a_link_standing_at_its_name() {
        let scratch = Scratch::new("home-exclusive");
        let victim = scratch.path.join("victim");
        std::fs::write(&victim, "keep").expect("victim");
        let to_a_file = scratch.path.join("to-a-file");
        let to_nothing = scratch.path.join("to-nothing");
        std::os::unix::fs::symlink(&victim, &to_a_file).expect("link");
        std::os::unix::fs::symlink(scratch.path.join("absent"), &to_nothing).expect("link");

        for planted in [&to_a_file, &to_nothing] {
            let refused = exclusively(planted).expect_err("a taken name was opened");
            assert_eq!(refused.kind(), std::io::ErrorKind::AlreadyExists);
        }

        assert_eq!(std::fs::read_to_string(&victim).expect("read"), "keep");
        assert!(!scratch.path.join("absent").exists(), "a link was followed");
    }

    /// STATE-1: a name that is taken makes the write try another, and a stage that takes every name
    /// it is offered costs a failed write with `AlreadyExists` after a bounded number of tries.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_taken_temporary_name_is_replaced_by_another_up_to_a_bound() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        static TAKEN_ONCE: AtomicUsize = AtomicUsize::new(0);
        static TAKEN_ALWAYS: AtomicUsize = AtomicUsize::new(0);
        let scratch = Scratch::new("home-retry");
        let stem = scratch.path.join("file");

        let (name, _) = create_named(&stem, |path| {
            if TAKEN_ONCE.fetch_add(1, Ordering::Relaxed) == 0 {
                return Err(std::io::ErrorKind::AlreadyExists.into());
            }
            exclusively(path)
        })
        .expect("a second name was not tried");
        assert_eq!(TAKEN_ONCE.load(Ordering::Relaxed), 2);
        assert!(name.exists());

        let refused = create_named(&stem, |_| {
            TAKEN_ALWAYS.fetch_add(1, Ordering::Relaxed);
            Err(std::io::ErrorKind::AlreadyExists.into())
        })
        .expect_err("every name was taken");
        assert_eq!(refused.kind(), std::io::ErrorKind::AlreadyExists);
        assert_eq!(TAKEN_ALWAYS.load(Ordering::Relaxed), TEMPORARY_ATTEMPTS);
    }

    /// STATE-1 and MCP-SERVERS: the temporary file of a write relative to a judged directory is
    /// created exclusively there. A name that is taken, whether by a link to a file, a link to
    /// nothing or a plain file, makes the creation fail and is not opened, truncated or made, and
    /// the write goes on to the next name. A creation that opened a taken name for writing would
    /// truncate the file at a link's end, make the file a dangling link names, or write over a plain
    /// file another process made.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_temporary_file_in_a_judged_directory_is_not_created_at_a_taken_name() {
        let scratch = Scratch::new("home-exclusive-in");
        let victim = scratch.path.join("victim");
        std::fs::write(&victim, "keep").expect("victim");
        let plain = scratch.path.join("plain");
        std::fs::write(&plain, "theirs").expect("plain");
        std::os::unix::fs::symlink(&victim, scratch.path.join("to-a-file")).expect("link");
        std::os::unix::fs::symlink(scratch.path.join("absent"), scratch.path.join("to-nothing"))
            .expect("link");
        let held = bravebot_sandbox::beneath::directory(&scratch.path).expect("directory");

        let mut offered = ["to-a-file", "to-nothing", "plain", "fresh"].into_iter();
        let (name, file) = create_temporary_in_named(&held, || {
            std::ffi::OsString::from(offered.next().expect("a name was offered"))
        })
        .expect("a fresh name was not tried after the taken ones");
        assert_eq!(name, "fresh");
        drop(file);

        assert_eq!(std::fs::read_to_string(&victim).expect("read"), "keep");
        assert_eq!(std::fs::read_to_string(&plain).expect("read"), "theirs");
        assert!(!scratch.path.join("absent").exists(), "a link was followed");
        assert!(scratch.path.join("fresh").exists());
    }

    /// STATE-1: a stage that takes every name offered costs a failed write with `AlreadyExists`
    /// after [`TEMPORARY_ATTEMPTS`] names, with the file at the taken name untouched.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_judged_directory_with_every_temporary_name_taken_fails_the_write() {
        let scratch = Scratch::new("home-exclusive-in-bound");
        let victim = scratch.path.join("victim");
        std::fs::write(&victim, "keep").expect("victim");
        std::os::unix::fs::symlink(&victim, scratch.path.join("taken")).expect("link");
        let held = bravebot_sandbox::beneath::directory(&scratch.path).expect("directory");

        let mut tried = 0;
        let refused = create_temporary_in_named(&held, || {
            tried += 1;
            std::ffi::OsString::from("taken")
        })
        .expect_err("a taken name was opened");

        assert_eq!(refused.kind(), std::io::ErrorKind::AlreadyExists);
        assert_eq!(tried, TEMPORARY_ATTEMPTS);
        assert_eq!(std::fs::read_to_string(&victim).expect("read"), "keep");
    }

    /// STATE-1 and MCP-SERVERS: the replacement `mcp enable` and `mcp disable` make is not written
    /// through a link planted at a name made from the process number and a count. Rejects a
    /// temporary in a judged directory that is named for the process and opened without
    /// `O_EXCL`, which truncates the file at the link's end and renames the link over the file.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_replacement_in_a_judged_directory_writes_through_no_link_planted_at_a_guessable_name() {
        let scratch = Scratch::new("home-replace-in-planted");
        let victim = scratch.path.join("victim");
        std::fs::write(&victim, "keep").expect("victim");
        loosen(&victim, 0o644);
        for write in 0..4096 {
            let name = format!("file.{}.{write}.tmp", std::process::id());
            std::os::unix::fs::symlink(&victim, scratch.path.join(name)).expect("plant");
        }
        let name = std::ffi::OsStr::new("file");

        replace_in(&scratch.path, name, "new").expect("written");

        assert_eq!(std::fs::read_to_string(&victim).expect("read"), "keep");
        assert_eq!(
            mode_of(&victim),
            0o644,
            "the mode of the file the link led to"
        );
        let file = scratch.path.join(name);
        assert!(!is_link(&file), "the real name became a link");
        assert_eq!(std::fs::read_to_string(&file).expect("read"), "new");
        assert_eq!(mode_of(&file), 0o600);
    }

    /// STATE-1: no name of a temporary file is made from the process number and a count, which
    /// another process can compute. Many temporaries for one file are all distinct, each is `.tmp`
    /// after 32 hexadecimal digits, and none starts with the process number.
    ///
    /// The regression it rejects is a component built from the process number, a clock reading or a
    /// counter and padded to 32 digits: each is a value another process computes, and the format
    /// alone passes it. Read as two 64-bit halves, such a component has a half that is zero,
    /// constant or a few steps from the same half of the one before it, and a random component has
    /// none of those but with a probability of about 2^-28.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    #[expect(clippy::panic, reason = "a test fails by panicking")]
    fn a_temporary_name_is_not_derived_from_the_process_number() {
        let scratch = Scratch::new("home-random-name");
        let stem = scratch.path.join("file");
        let pid = std::process::id().to_string();
        let mut seen = std::collections::HashSet::new();
        let mut halves: Vec<(u64, u64)> = Vec::new();
        for _ in 0..64 {
            let (name, _) = create_temporary(&stem).expect("a temporary");
            let name = name
                .file_name()
                .expect("a name")
                .to_string_lossy()
                .into_owned();
            let component = name
                .strip_prefix("file.")
                .and_then(|rest| rest.strip_suffix(".tmp"))
                .unwrap_or_else(|| panic!("{name} is not file.<component>.tmp"));
            assert_eq!(component.len(), 32, "{name}");
            assert!(
                component.bytes().all(|byte| byte.is_ascii_hexdigit()),
                "{name} is not 32 hexadecimal digits"
            );
            assert!(
                !name.starts_with(&format!("file.{pid}.")),
                "{name} is made from the process number"
            );
            assert!(seen.insert(name.clone()), "{name} was made twice");
            let (first, second) = component.split_at(16);
            halves.push((
                u64::from_str_radix(first, 16).expect("hexadecimal"),
                u64::from_str_radix(second, 16).expect("hexadecimal"),
            ));
        }
        for pair in halves[..8].windows(2) {
            let (first, second) = (pair[0], pair[1]);
            assert!(
                first.0.abs_diff(second.0) > 1 << 32,
                "two names in a row share their first half or step it: {first:x?} {second:x?}"
            );
            assert!(
                first.1.abs_diff(second.1) > 1 << 32,
                "two names in a row share their second half or step it: {first:x?} {second:x?}"
            );
        }
    }

    #[test]
    fn two_writers_never_leave_a_torn_file() {
        let scratch = Scratch::new("home-atomic");
        let path = scratch.path.join("file");
        let payloads = [vec![b'a'; 10_000], vec![b'b'; 10_000]];
        replace(&path, &payloads[0]).expect("first write");

        std::thread::scope(|scope| {
            for payload in &payloads {
                let path = &path;
                scope.spawn(move || {
                    for _ in 0..200 {
                        replace(path, payload).expect("write");
                    }
                });
            }
            for _ in 0..400 {
                let read = std::fs::read(&path).expect("read");
                assert!(payloads.contains(&read), "torn: {} bytes", read.len());
            }
        });
    }

    /// An unset, empty or relative value of the replay variable names no file, so nothing is
    /// replayed from a path that depends on where the session started. An absolute one is taken.
    #[test]
    fn an_empty_or_relative_replay_value_means_no_replay() {
        use std::ffi::OsStr;
        assert_eq!(replay_stated(None), None);
        assert_eq!(replay_stated(Some(OsStr::new(""))), None);
        assert_eq!(replay_stated(Some(OsStr::new("run.jsonl"))), None);
        assert_eq!(replay_stated(Some(OsStr::new("./run.jsonl"))), None);
        assert_eq!(
            replay_stated(Some(OsStr::new("/state/swarm-runs/run.jsonl"))),
            Some(PathBuf::from("/state/swarm-runs/run.jsonl"))
        );
    }

    /// The path is the bytes the environment holds, so a name that is not UTF-8 is not the path of
    /// the name with its bad byte shown as U+FFFD.
    #[cfg(unix)]
    #[test]
    fn a_replay_value_that_is_not_utf8_is_kept_as_it_is() {
        use std::ffi::OsStr;
        use std::os::unix::ffi::OsStrExt as _;
        let stated = replay_stated(Some(OsStr::from_bytes(b"/state/swarm-runs/run-\xff.jsonl")));
        let lossy = replay_stated(Some(OsStr::new("/state/swarm-runs/run-\u{FFFD}.jsonl")));
        assert_eq!(
            stated.as_deref().map(|path| path.as_os_str().as_bytes()),
            Some(&b"/state/swarm-runs/run-\xff.jsonl"[..])
        );
        assert_ne!(stated, lossy);
    }
}
