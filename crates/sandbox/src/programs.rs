//! Finding a program bravebot starts on its own account, without finding one a confined stage wrote.
//!
//! A program bravebot starts itself (`aws`, a clipboard tool, `osascript`, `systemd-inhibit`) is
//! not confined, and found by name through an inherited `PATH` it is the first executable on it. An
//! activated virtualenv puts a directory a session may write at the front, so the name could
//! resolve to a file the session produced.
//!
//! Holding those directories back from the session's write grants would break `pip install` in an
//! activated environment. So the lookup leaves them out instead: it searches only absolute `PATH`
//! entries that lie outside every directory a session may write, and a program found only in one
//! of the others is not installed, as far as bravebot is concerned.

use std::collections::BTreeSet;
use std::ffi::{OsStr, OsString};
use std::path::{Component, Path, PathBuf};
use std::process::Command;
use std::sync::{Mutex, OnceLock};

/// The name a program is known by, from the file it resolved to: the file's name with a Windows
/// executable extension (`.exe` or `.com`) removed and the rest folded to lower case, so
/// `cargo.exe` and `CARGO.EXE` are `cargo`. A name with no such extension is returned as it is,
/// since a file system that keeps case keeps it apart.
///
/// Every lookup that keys on a resolved file (a toolchain list, a credential scope, a program that
/// talks to a remote) goes through this, since the file `PATHEXT` finds on Windows keeps its
/// extension and a bare name never matches it. `None` for a path with no name or one that is not
/// text.
pub fn program_name(resolved: &Path) -> Option<String> {
    let name = resolved.file_name()?.to_str()?;
    let stem = name
        .len()
        .checked_sub(4)
        .and_then(|start| Some((name.get(..start)?, name.get(start..)?)))
        .filter(|(stem, extension)| {
            !stem.is_empty()
                && (extension.eq_ignore_ascii_case(".exe")
                    || extension.eq_ignore_ascii_case(".com"))
        })
        .map(|(stem, _)| stem.to_ascii_lowercase());
    Some(stem.unwrap_or_else(|| name.to_string()))
}

/// Directories a confined stage may write, for the life of the process, with the directories an
/// earlier process recorded ([`load_record`]).
///
/// Only ever added to. Closing a directory does not remove a file already written into it, and
/// the lookup runs far from the code that opens one.
static WRITABLE: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());

/// Directories a stage may write only where the account itself can, for the life of the process.
///
/// A stage given every path the account can write ([SANDBOX-28]) holds `/usr` as a row though the
/// account owns none of it. Recording the row as a writable directory would leave `/usr/bin`
/// out of every search, and a clipboard tool with it. What a stage can plant is what the account
/// can write, so these are compared with that.
///
/// [SANDBOX-28]: ../../../docs/specs/sandboxing.md
static WRITABLE_WHERE_THE_ACCOUNT_CAN: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());

/// Directories of the first kind that a record read by [`load_record`] held, as that record named
/// them and as they resolve now.
///
/// What a process that opens no session knows of the directories an earlier process let a stage
/// write. Kept apart from [`WRITABLE`] so a caller that compares paths with those directories and
/// not with a `PATH` can ask for them alone ([`recorded_earlier`]).
static EARLIER: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());

/// What a stage may write, which the record keeps apart for the two ways a row is held.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Held {
    /// A row a stage may write whatever the account can do ([`keep_out`]).
    Anywhere,
    /// A row that came with the whole machine, which counts only where the account can write what
    /// it holds ([`keep_out_where_writable`], [SANDBOX-28]).
    ///
    /// [SANDBOX-28]: ../../../docs/specs/sandboxing.md
    WhereTheAccountCan,
}

impl Held {
    /// The word a line of the record begins with.
    const fn word(self) -> &'static str {
        match self {
            Held::Anywhere => "directory",
            Held::WhereTheAccountCan => "where-the-account-can",
        }
    }
}

/// The lines this process knows are in the record, whether it read them or handed them on.
///
/// A directory is handed on once, however often it is recorded, so a stage that is planned again
/// for every step adds no line.
static KNOWN_TO_THE_RECORD: Mutex<BTreeSet<(Held, PathBuf)>> = Mutex::new(BTreeSet::new());

/// What a caller does with a line of the record: it appends the line's bytes, and reports an error
/// where it could not. A line is bytes and not text because a path on Unix is bytes.
type Sink<'a> = &'a dyn Fn(&[u8]) -> std::io::Result<()>;

/// The function [`follow_record`] takes, which appends a line of the record.
type Append = fn(&[u8]) -> std::io::Result<()>;

/// What a caller does with a line of the record, set once by [`follow_record`].
static HAND_ON: OnceLock<Append> = OnceLock::new();

/// The sink [`follow_record`] set, if it has been called.
fn the_record() -> Option<Sink<'static>> {
    HAND_ON.get().map(|sink| sink as Sink<'static>)
}

/// The most bytes of a record that are read, and the size at which a caller stops adding to it.
///
/// A line is one directory, so a record that reaches this holds more than any session has opened.
/// The bound keeps a record that grew, or was filled, from being read whole at every start.
pub const RECORD_MOST_BYTES: usize = 256 * 1024;

/// The most lines of a record that are read.
pub const RECORD_MOST_LINES: usize = 2048;

/// The directories of a record, by the kind of row each is.
#[derive(Debug, Default, PartialEq, Eq)]
struct Record {
    anywhere: Vec<PathBuf>,
    where_the_account_can: Vec<PathBuf>,
}

/// The line that records `directory` as a row of this kind, with its end of line, or `None` for a
/// directory the record does not hold.
///
/// A line is `<word>`, a tab and the bytes of the path, and is written in one call so two
/// processes appending at once leave whole lines. The record holds an absolute path with no line
/// break in it, which a line can carry, and no directory within the system temporary directory,
/// which every lookup leaves out already and which holds each session's scratch directory, so a
/// record would grow by one line for every session otherwise.
///
/// On Unix a path is bytes and is written as they are, so a directory whose name is not UTF-8 is
/// recorded and a later process leaves it out as this one does. Where a path is not bytes
/// (Windows) the record can only carry text, so a path that is not text is not recorded
/// ([`path_bytes`]).
fn record_line(held: Held, directory: &Path) -> Option<Vec<u8>> {
    let path = path_bytes(directory)?;
    if !directory.is_absolute() || path.iter().any(|byte| matches!(byte, b'\n' | b'\r')) {
        return None;
    }
    // Nothing is created here: the path only names a directory the record leaves out.
    // nosemgrep: rust.lang.security.temp-dir.temp-dir
    let temporary = std::env::temp_dir();
    if forms(&temporary)
        .iter()
        .any(|temporary| within(directory, temporary))
    {
        return None;
    }
    let mut line = Vec::with_capacity(held.word().len() + path.len() + 2);
    line.extend_from_slice(held.word().as_bytes());
    line.push(b'\t');
    line.extend_from_slice(path);
    line.push(b'\n');
    Some(line)
}

/// The bytes a line of the record carries for `path`: the bytes of the path on Unix.
#[cfg(unix)]
fn path_bytes(path: &Path) -> Option<&[u8]> {
    use std::os::unix::ffi::OsStrExt;
    Some(path.as_os_str().as_bytes())
}

/// The bytes a line of the record carries for `path`, or `None` for a path that is not text.
///
/// A path is not bytes here, so the only bytes that name it are its text. A refusal is the choice
/// where a boundary can only carry text (PATH-002): a lossy rendering would name a directory
/// nobody recorded.
#[cfg(not(unix))]
fn path_bytes(path: &Path) -> Option<&[u8]> {
    path.to_str().map(str::as_bytes)
}

/// The path the bytes of a line of the record name: the path of those bytes on Unix.
///
/// The caller that appends a line ([`follow_record`]) reads the directory back with this, so it
/// judges the path the record will name and not a rendering of it.
#[cfg(unix)]
#[must_use]
pub fn record_path(bytes: &[u8]) -> Option<&Path> {
    use std::os::unix::ffi::OsStrExt;
    Some(Path::new(OsStr::from_bytes(bytes)))
}

/// The path the bytes of a line of the record name, or `None` where they are not text, which this
/// platform's writer never wrote and a record written elsewhere may hold.
#[cfg(not(unix))]
#[must_use]
pub fn record_path(bytes: &[u8]) -> Option<&Path> {
    std::str::from_utf8(bytes).ok().map(Path::new)
}

/// The directories a record holds, read as far as [`RECORD_MOST_BYTES`] and [`RECORD_MOST_LINES`]
/// allow.
///
/// A line that is not a known word, a tab and an absolute path is skipped, so a record that is
/// malformed, cut short or written by a later version adds only what can be read from it. Lines
/// end at a line feed, and the path is the bytes after the tab, which are not read as text on Unix
/// ([`record_path`]).
fn parse_record(contents: &[u8]) -> Record {
    let mut record = Record::default();
    let mut read = 0usize;
    // A final line feed ends the last line and does not start another, as with `str::lines`.
    let contents = contents.strip_suffix(b"\n").unwrap_or(contents);
    for line in contents
        .split(|byte| *byte == b'\n')
        .take(RECORD_MOST_LINES)
    {
        // A line break written as a carriage return and a line feed ends the line as well.
        let line = line.strip_suffix(b"\r").unwrap_or(line);
        read = read.saturating_add(line.len()).saturating_add(1);
        if read > RECORD_MOST_BYTES {
            break;
        }
        let mut parts = line.splitn(2, |byte| *byte == b'\t');
        let (Some(word), Some(path)) = (parts.next(), parts.next()) else {
            continue;
        };
        let Some(path) = record_path(path) else {
            continue;
        };
        if !path.is_absolute() {
            continue;
        }
        if word == Held::Anywhere.word().as_bytes() {
            record.anywhere.push(path.to_path_buf());
        } else if word == Held::WhereTheAccountCan.word().as_bytes() {
            record.where_the_account_can.push(path.to_path_buf());
        }
    }
    record
}

/// Take the directories an earlier process let a stage write from a record, so a lookup in this
/// process leaves them out ([SANDBOX-30]).
///
/// `contents` is the file the caller keeps the record in, as bytes. This crate has no dependency to
/// find or read it with, so the caller reads it, from a place a stage cannot write, and hands it
/// here. Calling it again adds what the new contents hold and removes nothing. A record that cannot
/// be read adds nothing: the caller passes an empty slice, and the directories this process records
/// itself still apply.
///
/// [SANDBOX-30]: ../../../docs/specs/sandboxing.md
pub fn load_record(contents: &[u8]) {
    let record = parse_record(contents);
    // Taken as written. The record holds each spelling of a directory that was recorded, because
    // `keep_out` hands on both, so nothing is resolved here and a start reads no directory.
    for directory in record.anywhere {
        add(&WRITABLE, &directory);
        add(&EARLIER, &directory);
        know_in_record(Held::Anywhere, directory);
    }
    for directory in record.where_the_account_can {
        add(&WRITABLE_WHERE_THE_ACCOUNT_CAN, &directory);
        know_in_record(Held::WhereTheAccountCan, directory);
    }
}

/// The directories of the first kind that [`load_record`] took from a record, which a stage of an
/// earlier process could write.
///
/// A row that came with the whole machine is not among them: it holds a directory such as `/usr`
/// that a stage cannot write, and is judged where the account can write.
#[must_use]
pub fn recorded_earlier() -> Vec<PathBuf> {
    EARLIER.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

/// From now on hand each directory recorded here to `sink` as a line of the record, once.
///
/// The caller appends the line to its record. It is not told of a directory recorded before this
/// call, so a command that opens no session, which only records where it ran, leaves nothing in
/// the record. Only the first call has an effect.
///
/// A sink that returns an error did not write the line, so the next time the directory is
/// recorded the line is handed on again.
pub fn follow_record(sink: Append) {
    HAND_ON.get_or_init(|| sink);
}

/// Push `form` onto `list` unless it is there.
fn add(list: &Mutex<Vec<PathBuf>>, form: &Path) {
    let mut held = list.lock().unwrap_or_else(|e| e.into_inner());
    if !held.iter().any(|known| known == form) {
        held.push(form.to_path_buf());
    }
}

fn know_in_record(held: Held, form: PathBuf) {
    KNOWN_TO_THE_RECORD
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert((held, form));
}

/// Hand `form` to `sink` as a line of the record unless the record has it or cannot hold it. A
/// line the sink could not write is forgotten again, so the next recording of `form` hands it on.
fn hand_on(held: Held, form: &Path, sink: Option<Sink<'_>>) {
    let (Some(sink), Some(line)) = (sink, record_line(held, form)) else {
        return;
    };
    let new = KNOWN_TO_THE_RECORD
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert((held, form.to_path_buf()));
    if new && sink(&line).is_err() {
        KNOWN_TO_THE_RECORD
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&(held, form.to_path_buf()));
    }
}

/// Record a directory a confined stage may write.
///
/// Both the path as given and its resolved form are kept, because a `PATH` entry may reach the
/// same directory by either: `/var` and `/private/var` are one place. Each is also handed to the
/// record ([`follow_record`]), so a later process knows it.
pub fn keep_out(directory: &Path) {
    keep_out_handing_on(directory, the_record());
}

/// [`keep_out`] with the sink the record's lines go to, so a test names one of its own.
fn keep_out_handing_on(directory: &Path, sink: Option<Sink<'_>>) {
    for form in forms(directory) {
        add(&WRITABLE, &form);
        hand_on(Held::Anywhere, &form, sink);
    }
}

/// `directory` and the checkout holding it: the directory first, then the nearest ancestor that has
/// a `.git`, if there is one. A directory that has a `.git` itself is the checkout, so nothing is
/// added after it. A `.git` that is a file (a linked worktree or a submodule) counts as one that
/// is a directory.
///
/// A confined stage opened in a subdirectory can write the `bin` of the checkout above it, and
/// that `bin` can be first on `PATH`. Only the nearest `.git` is taken. Taking
/// every one also leaves out an outer repository that merely contains the checkout: a dotfiles
/// repository at the home directory, or the repository a worktree is nested in, and with it every
/// installed `bin` under it. Nothing is recorded: [`keep_out_with_checkout`] does that.
pub fn with_checkout(directory: &Path) -> Vec<PathBuf> {
    let mut directories = vec![directory.to_path_buf()];
    directories.extend(
        directory
            .ancestors()
            .find(|ancestor| ancestor.join(".git").exists())
            .filter(|checkout| *checkout != directory)
            .map(Path::to_path_buf),
    );
    directories
}

/// [`keep_out`] for `directory` and the checkout holding it ([`with_checkout`]).
///
/// A session calls this for the directory it opens, adds or moves to, and a command that opens
/// no session calls it for the directory it ran in, so both leave out the same directories.
///
/// Only `directory` is handed to the record ([`follow_record`]). The checkout above it is left out
/// because a contributor can add a file to its `bin`, which a later process that runs in the
/// checkout leaves out again by its own record of where it ran. A stage wrote nothing there, so
/// recording it would leave the `bin` of a checkout that holds the account's home (a dotfiles
/// repository) out of every later search.
pub fn keep_out_with_checkout(directory: &Path) {
    keep_out_with_checkout_handing_on(directory, the_record());
}

/// [`keep_out_with_checkout`] with the sink the record's lines go to, so a test names one of its own.
fn keep_out_with_checkout_handing_on(directory: &Path, sink: Option<Sink<'_>>) {
    for (index, held) in with_checkout(directory).into_iter().enumerate() {
        keep_out_handing_on(&held, if index == 0 { sink } else { None });
    }
}

/// Record a path a stage may write wherever the account can, in both of its spellings.
///
/// The record keeps it as a row of that kind ([`follow_record`]), so a later process judges it
/// where the account can write too, and `/usr/bin` is still searched.
pub fn keep_out_where_writable(directory: &Path) {
    keep_out_where_writable_handing_on(directory, the_record());
}

/// [`keep_out_where_writable`] with the sink the record's lines go to, so a test names one of its own.
fn keep_out_where_writable_handing_on(directory: &Path, sink: Option<Sink<'_>>) {
    for form in forms(directory) {
        add(&WRITABLE_WHERE_THE_ACCOUNT_CAN, &form);
        hand_on(Held::WhereTheAccountCan, &form, sink);
    }
}

/// A program bravebot may start, and the only thing [`start`] takes.
///
/// The field is private, so a value comes from one of the constructors below and each of those
/// says who chose the program: [`Resolved::find`] and [`Resolved::find_on`] search only the
/// directories SANDBOX-30 allows, and the rest name a program that needs no search. A call that
/// starts a program from a bare path or string does not compile, so a new start picks one in the
/// diff, where a reviewer reads it.
///
/// Neither a path nor a string is accepted, and the field cannot be written to by a caller:
///
/// ```compile_fail
/// use bravebot_sandbox::programs::{CodeSelectors, Inherits, SearchPath};
/// let path = std::path::PathBuf::from("/usr/bin/git");
/// let _ = bravebot_sandbox::programs::start(
///     &path,
///     Inherits::All,
///     SearchPath::Inherited,
///     CodeSelectors::Kept,
/// );
/// ```
///
/// Neither does a start that leaves out whether the program's code-selecting variables are
/// checked or kept ([`CodeSelectors`]); the same call with a `Resolved` and that argument is the
/// control that compiles:
///
/// ```compile_fail
/// use bravebot_sandbox::programs::{Inherits, Resolved, SearchPath};
/// let program = Resolved::written_in_source("/usr/bin/git");
/// let _ = bravebot_sandbox::programs::start(&program, Inherits::All, SearchPath::Inherited);
/// ```
///
/// ```
/// use bravebot_sandbox::programs::{CodeSelectors, Inherits, Resolved, SearchPath};
/// let program = Resolved::written_in_source("/usr/bin/git");
/// let _ = bravebot_sandbox::programs::start(
///     &program,
///     Inherits::All,
///     SearchPath::Inherited,
///     CodeSelectors::Kept,
/// );
/// ```
///
/// ```compile_fail
/// let _ = bravebot_sandbox::programs::Resolved(std::path::PathBuf::from("/usr/bin/git"));
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Resolved(PathBuf);

impl Resolved {
    /// [`find`], as the type [`start`] takes.
    pub fn find(program: &OsStr) -> Option<Self> {
        find(program).map(Self)
    }

    /// [`find_on`], as the type [`start`] takes.
    pub fn find_on(program: &OsStr, path: &OsStr) -> Option<Self> {
        find_on(program, path).map(Self)
    }

    /// This program's own executable.
    pub fn own_executable() -> std::io::Result<Self> {
        // nosemgrep: rust.lang.security.current-exe.current-exe
        std::env::current_exe().map(Self)
    }

    /// A path the source of this program writes out, such as `/usr/bin/xcode-select`.
    pub fn written_in_source(program: &'static str) -> Self {
        Self(PathBuf::from(program))
    }

    /// A program a person named: their `$SHELL`, a hook's or an editor's path, the client after
    /// `--`, a credential authority they configured.
    ///
    /// `None` for a value with no path separator. A bare name given to [`start`] is searched by the
    /// operating system on the `PATH` it inherits, which is the lookup SANDBOX-30 replaces, so a
    /// caller that holds one looks it up with [`Resolved::find`] first.
    #[must_use]
    pub fn named_by_person(program: impl Into<PathBuf>) -> Option<Self> {
        with_a_separator(program.into()).map(Self)
    }

    /// A path an earlier step returned and the caller kept: this program's own executable
    /// passed down to a supervisor, the program a `run` line was planned with, a language server the host resolved before the person was shown it, a
    /// stage's program.
    ///
    /// `None` for a value with no path separator, as for [`Resolved::named_by_person`]: what a
    /// lookup returns is a path, so a bare name was not returned by one.
    #[must_use]
    pub fn found_earlier(program: impl Into<PathBuf>) -> Option<Self> {
        with_a_separator(program.into()).map(Self)
    }

    /// The program the caller of a confinement backend asked to run inside it. The backend starts
    /// it already confined, so there is no unconfined lookup for it to skip.
    pub fn to_confine(program: impl Into<PathBuf>) -> Self {
        Self(program.into())
    }

    /// The path this will start.
    pub fn as_path(&self) -> &Path {
        &self.0
    }
}

/// `program` where it holds a path separator (`/`, and `\` on Windows), which no search of `PATH`
/// applies to, and `None` for a bare name.
///
/// This reads the program path a person or a lookup supplied, never content a stage or a service
/// returned, so the check decides nothing from untrusted bytes. On Unix the bytes are read as they
/// are. Where a path is not bytes (Windows) one that is not text is refused, as a lossy rendering
/// would test a path nobody wrote (PATH-002).
#[cfg(unix)]
fn with_a_separator(program: PathBuf) -> Option<PathBuf> {
    use std::os::unix::ffi::OsStrExt;
    program
        .as_os_str()
        .as_bytes()
        .contains(&b'/')
        .then_some(program)
}

/// [`with_a_separator`] where a path is not bytes: a path that is not text is refused.
#[cfg(not(unix))]
fn with_a_separator(program: PathBuf) -> Option<PathBuf> {
    let text = program.to_str()?;
    text.contains(['/', '\\']).then_some(program)
}

/// What of this process's environment a started program inherits.
///
/// There is no default: a start says which, so a new one cannot leave out the removal
/// [CRED-14](../../../docs/specs/credential-protection.md#CRED-14) asks of a program bravebot
/// starts on its own account. `bravebot-sandbox` depends on no crate, so the names a caller
/// withholds are its argument. The configuration owns which they are.
#[derive(Clone, Copy, Debug)]
pub enum Inherits<'a> {
    /// All of it. For a program that is run with the person's own environment, or holds nothing
    /// this agent authenticates with to hand on: a line typed at the `!` prompt, the editor
    /// Ctrl-G opens, a clipboard tool, the inhibitor, a system helper, and this program started
    /// again (the background host, `doctor` for a bug report). A program that runs what the
    /// planner chose or what a project carries is given [`Inherits::Without`]
    /// ([RUN-12](../../../docs/specs/tools/run.md#RUN-12)).
    All,
    /// All of it except these names, which are removed rather than emptied: a program that checks
    /// whether a variable is set would read an empty string as configured but blank.
    Without(&'a [String]),
    /// Only these names, each where this process holds it, and the `PATH` a [`SearchPath::Reduced`]
    /// start is given. Every other variable this process holds is removed by name, so the removals
    /// show in `Command::get_envs` for code that builds a confined program's environment from it.
    Only(&'a [&'a str]),
}

impl Inherits<'_> {
    /// Remove the names [`Inherits::Without`] holds from `command`, and do nothing for the others.
    ///
    /// [`start`] does this. A caller that then sets variables from input it does not control,
    /// such as the assignments a `run` line writes in front of a program, calls it again, so a
    /// withheld name stays withheld whatever the line assigned.
    pub fn withhold(&self, command: &mut Command) {
        if let Inherits::Without(names) = self {
            for name in *names {
                command.env_remove(name);
            }
        }
    }
}

/// The `PATH` a started program is given, which is where the names it starts itself are looked up.
///
/// [`find`] chooses the file that is started, and a started program goes on to look names up
/// through the `PATH` it inherits: an `env` shebang, a wrapper script, the `vim` in an `$EDITOR`
/// of `env vim`. Every start says which of these it gets
/// ([SANDBOX-30](../../../docs/specs/sandboxing.md#SANDBOX-30)).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SearchPath {
    /// This process's own `PATH`, unchanged. For a program that starts no other by name, or one
    /// meant to find what the project carries: a language server runs the project's interpreter.
    Inherited,
    /// Only the entries [`find`] searches, in the order they were written. Where none remains the
    /// program is given no `PATH` variable, since an empty one is read as the current directory.
    Reduced,
}

/// The variables that make a program run code, whichever program reads them, and what each names.
///
/// A start passed [`CodeSelectors::Checked`] has each of these that this process holds taken off
/// its environment unless its value passes [`may_be_run`] for the [`Names`] listed here. The
/// program's own variables are the list [`CodeSelectors::Checked`] carries, and are judged the
/// same way ([SANDBOX-30](../../../docs/specs/sandboxing.md#SANDBOX-30)).
///
/// Python's variables come from [`selectors`], so a list that names them as well spells each once.
pub const CODE_SELECTORS: &[(&str, Names)] = &[
    // The dynamic loader: libraries loaded into the program before it runs.
    ("LD_PRELOAD", Names::Directories),
    ("LD_LIBRARY_PATH", Names::Directories),
    ("LD_AUDIT", Names::Directories),
    // The directory glibc's loader reads `$ORIGIN` as when it cannot read `/proc/self/exe`
    // (glibc 2.40 `sysdeps/unix/sysv/linux/dl-origin.c`). A `RUNPATH` or `LD_LIBRARY_PATH` entry
    // that holds `$ORIGIN` then names a library directory under it. One directory. musl reads no
    // such variable (musl 1.2.5 `ldso/dynlink.c` reads only `LD_LIBRARY_PATH` and `LD_PRELOAD`).
    ("LD_ORIGIN_PATH", Names::Directory),
    ("GCONV_PATH", Names::Directories),
    // Data the C library parses and the program then uses. `LOCPATH` is a list of directories
    // glibc's `setlocale` reads locale data from (glibc 2.40 `locale/newlocale.c`). `NLSPATH` is a
    // list of templates (`%N`, `%L` and the like) `catopen` reads message catalogs from (glibc
    // 2.40 `catgets/catgets.c`, musl 1.2.5 `src/locale/catopen.c`), so it is an option and is
    // removed whatever it holds. `MUSL_LOCPATH` is musl's list of locale directories (musl 1.2.5
    // `src/locale/locale_map.c`, read unless the process is secure). The other names in glibc's
    // `unsecvars.h` are left out, with the reason, in SANDBOX-30 "What a checked start does not
    // cover".
    ("LOCPATH", Names::Directories),
    ("NLSPATH", Names::Options),
    ("MUSL_LOCPATH", Names::Directories),
    ("DYLD_INSERT_LIBRARIES", Names::Directories),
    // dyld's own search paths: a library or framework a stage wrote into a directory one of them
    // names loads ahead of the real one in a process this one starts, the same way
    // `LD_LIBRARY_PATH` does for the Linux loader (SANDBOX-30). For the two `VERSIONED` names dyld
    // prefers a library or framework found there when its `current_version` is higher than the
    // one at the install name, so a stage writes one with a higher version.
    ("DYLD_LIBRARY_PATH", Names::Directories),
    ("DYLD_FRAMEWORK_PATH", Names::Directories),
    ("DYLD_VERSIONED_LIBRARY_PATH", Names::Directories),
    ("DYLD_VERSIONED_FRAMEWORK_PATH", Names::Directories),
    // Language runtimes and shells: modules, startup files and tools the program runs.
    selectors::PYTHONPATH,
    selectors::PYTHONUSERBASE,
    selectors::PYTHONPYCACHEPREFIX,
    selectors::PYTHONHOME,
    selectors::PYTHONEXECUTABLE,
    // Python joins this to `sys.prefix`, so a real value is a relative name such as `lib64` and a
    // relative path that climbs out of the prefix selects a standard library elsewhere.
    ("PYTHONPLATLIBDIR", Names::Options),
    ("BASH_ENV", Names::File),
    // A program that is a bash script, which every shim and many wrappers are: `xtrace` with a
    // `PS4` that holds a command substitution runs that command, whatever the script does.
    ("SHELLOPTS", Names::Options),
    ("PS4", Names::Options),
    // Version-manager shims, found by the name of the program they stand for. pyenv's hook
    // directories and root, and asdf's data directory and configuration file, name files the shim
    // sources or runs. `PYENV_VERSION` is a version name that pyenv joins to its root, so
    // `../../../x` selects a program outside it. `ASDF_<TOOL>_VERSION` is in
    // `CODE_SELECTOR_PATTERNS`.
    ("ASDF_DATA_DIR", Names::Directory),
    ("ASDF_CONFIG_FILE", Names::File),
    ("PYENV_ROOT", Names::Directory),
    ("PYENV_HOOK_PATH", Names::Directories),
    ("PYENV_VERSION", Names::Options),
    ("DEVELOPER_DIR", Names::Directory),
    ("GIT_EXEC_PATH", Names::Directory),
    ("XDG_DATA_DIRS", Names::Directories),
    // The OpenSSL a program is linked to reads these when it initialises: a configuration file
    // that names a provider or engine library to load, the directory its `.include` lines are read
    // from, and the directories provider modules and engines are loaded from. OpenSSL 1.1.1 and 3.x
    // read them for any program linked to libcrypto, as `ssh` and `ssh-keygen` are on a host whose
    // OpenSSH is built against OpenSSL.
    selectors::OPENSSL_CONF,
    selectors::OPENSSL_CONF_INCLUDE,
    selectors::OPENSSL_MODULES,
    selectors::OPENSSL_ENGINES,
    ("NODE_OPTIONS", Names::Options),
    ("RUBYOPT", Names::Options),
    ("PERL5OPT", Names::Options),
    ("JAVA_TOOL_OPTIONS", Names::Options),
    ("CLOUDSDK_PYTHON_ARGS", Names::Options),
];

/// Prefixes of variable names that are all [`Names::Options`]. `GIT_CONFIG_COUNT`,
/// `GIT_CONFIG_KEY_<n>` and `GIT_CONFIG_VALUE_<n>` write configuration, which can name a program
/// to run, and `GIT_CONFIG_GLOBAL` and `GIT_CONFIG_SYSTEM` name the files it is read from.
///
/// `BASH_FUNC_<name>%%` is how bash passes an exported function to a program that is a bash
/// script, which then runs it when the script calls `<name>`.
pub const CODE_SELECTOR_PREFIXES: &[&str] = &["GIT_CONFIG_", "BASH_FUNC_"];

/// Variable names built from a prefix and a suffix around a part the person or a tool chooses, each
/// a [`Names::Options`] name, as `(prefix, suffix)`.
///
/// asdf reads `ASDF_<TOOL>_VERSION`, and a value `path:<directory>` makes the shim run
/// `<directory>/bin/<tool>`. The name cannot be listed whole, and the prefix `ASDF_` alone would
/// also remove `ASDF_DATA_DIR`, which is judged by its value.
pub const CODE_SELECTOR_PATTERNS: &[(&str, &str)] = &[("ASDF_", "_VERSION")];

/// Prefixes of the dynamic loader's variables, which load a library into a program before it runs:
/// `DYLD_INSERT_LIBRARIES`, `LD_PRELOAD` and the rest of the `DYLD_` and `LD_` names.
///
/// A start that wants every one of them gone passes these to [`withhold_prefixed`]. They are not
/// in [`CODE_SELECTOR_PREFIXES`], which every checked start applies, because that would remove
/// `LD_DEBUG` from gcloud and the browser opener, which SANDBOX-30 says keep it.
pub const LOADER_PREFIXES: &[&str] = &["DYLD_", "LD_"];

/// Take every name in `held` that begins with one of `prefixes` off `command`, whatever it holds.
///
/// The names are read as bytes, so a name that is not text but begins with a prefix is removed, and
/// Windows reads them without regard to case. A caller passes the names this process holds, as
/// `std::env::vars_os` gives them.
pub fn withhold_prefixed(
    command: &mut Command,
    prefixes: &[&str],
    held: impl IntoIterator<Item = OsString>,
) {
    for name in held {
        if prefixes.iter().any(|prefix| begins_variable(&name, prefix)) {
            command.env_remove(name);
        }
    }
}

/// Whether the variables of a started program that make it run code are checked.
///
/// There is no default: a start says which, so a new one cannot leave out the check
/// ([SANDBOX-30](../../../docs/specs/sandboxing.md#SANDBOX-30)).
#[derive(Clone, Copy, Debug)]
pub enum CodeSelectors<'a> {
    /// The environment is left as it is, because the program is run on the person's own account
    /// or runs what the planner chose or a project carries, and is confined or chosen by them
    /// rather than found by bravebot: a line typed at the `!` prompt, a hook, the editor, a
    /// language server, an MCP server, the `run` stage, a scheduled entry's destination, and this
    /// program started again.
    Kept,
    /// Each variable in [`CODE_SELECTORS`], and in these names the program reads besides, is taken
    /// off the environment unless its value is one the program may be left to run. `&[]` checks
    /// the generic names alone.
    Checked(&'a [(&'a str, Names)]),
}

/// Whether `held`, the name of a variable this process holds, is `kept`. Windows reads a variable's
/// name without regard to case, so `Path` is `PATH` there.
fn is_variable(held: &OsStr, kept: &str) -> bool {
    if cfg!(windows) {
        held.eq_ignore_ascii_case(kept)
    } else {
        held == OsStr::new(kept)
    }
}

/// Whether `held` begins with `prefix`, with the case rule of [`is_variable`]. Read as bytes, so a
/// name that is not text but begins with the prefix does.
fn begins_variable(held: &OsStr, prefix: &str) -> bool {
    held.as_encoded_bytes()
        .get(..prefix.len())
        .is_some_and(|start| {
            if cfg!(windows) {
                start.eq_ignore_ascii_case(prefix.as_bytes())
            } else {
                start == prefix.as_bytes()
            }
        })
}

/// Whether `held` begins with `prefix` and ends with `suffix` with at least one byte between them,
/// with the case rule of [`is_variable`]. Read as bytes.
fn is_patterned(held: &OsStr, prefix: &str, suffix: &str) -> bool {
    let bytes = held.as_encoded_bytes();
    let same = |start: &[u8], wanted: &str| {
        if cfg!(windows) {
            start.eq_ignore_ascii_case(wanted.as_bytes())
        } else {
            start == wanted.as_bytes()
        }
    };
    bytes.len() > prefix.len() + suffix.len()
        && same(&bytes[..prefix.len()], prefix)
        && same(&bytes[bytes.len() - suffix.len()..], suffix)
}

/// What a [`CodeSelectors::Checked`] start takes off `command`: the names in `own` and in
/// [`CODE_SELECTORS`] by [`withhold_code_selectors_with`], and every held name that begins with one
/// of [`CODE_SELECTOR_PREFIXES`] and every held name that matches one of
/// [`CODE_SELECTOR_PATTERNS`], which are [`Names::Options`] and so never pass.
///
/// A name in both `own` and [`CODE_SELECTORS`] is judged by both, so it is taken off when either
/// says so. The prefix rule reads the names themselves, so it covers a name that is not text.
fn withhold_checked(
    command: &mut Command,
    own: &[(&str, Names)],
    held: impl IntoIterator<Item = (OsString, OsString)>,
    outside_stage_writable: &impl StageWritable,
) {
    let held: Vec<(OsString, OsString)> = held.into_iter().collect();
    withhold_prefixed(
        command,
        CODE_SELECTOR_PREFIXES,
        held.iter().map(|(name, _)| name.clone()),
    );
    for (name, _) in &held {
        if CODE_SELECTOR_PATTERNS
            .iter()
            .any(|(prefix, suffix)| is_patterned(name, prefix, suffix))
        {
            command.env_remove(name);
        }
    }
    let listed: Vec<(&str, Names)> = own.iter().chain(CODE_SELECTORS).copied().collect();
    withhold_code_selectors_with(
        command,
        &listed,
        |wanted| {
            held.iter()
                .find(|(name, _)| is_variable(name, wanted))
                .map(|(_, value)| value.clone())
        },
        outside_stage_writable,
    );
}

/// The one place a program is started.
///
/// `clippy.toml` refuses `Command::new` everywhere else, so every start reaches here with a
/// [`Resolved`] and a program named by a variable or a helper no longer slips past a check that
/// reads literals. It also reaches here with an [`Inherits`], a [`SearchPath`] and a
/// [`CodeSelectors`], which have no default, so what the program is handed shows in the diff that
/// starts it.
///
/// The environment is settled before this returns: the `inherits` rule first, then the `path`,
/// then the `selectors`. A variable the caller sets on the command afterwards replaces what was
/// removed here, so a caller that sets variables from input it does not control calls
/// [`Inherits::withhold`] again.
pub fn start(
    program: &Resolved,
    inherits: Inherits<'_>,
    path: SearchPath,
    selectors: CodeSelectors<'_>,
) -> Command {
    start_against(
        program,
        inherits,
        path,
        selectors,
        std::env::vars_os(),
        &Judge::recorded(),
    )
}

/// [`start`] against a given environment to check, and a given judgment of which files are
/// outside the directories a stage may write, for a test of what a start removes.
///
/// `held` is read only for [`CodeSelectors::Checked`]. The `inherits` rule reads this process's
/// own environment.
///
/// On Windows a [`SearchPath::Reduced`] start then sets `NoDefaultCurrentDirectoryInExePath=1`,
/// after the `inherits` removal and replacing any value this process holds, and a checked start
/// runs in the root of its drive (see [`windows_exe_lookup_settings`]).
pub fn start_against(
    program: &Resolved,
    inherits: Inherits<'_>,
    path: SearchPath,
    selectors: CodeSelectors<'_>,
    held: impl IntoIterator<Item = (OsString, OsString)>,
    outside_stage_writable: &impl StageWritable,
) -> Command {
    #[allow(
        clippy::disallowed_methods,
        reason = "the one start: its argument is a `Resolved`, which only the lookup and the \
                  named constructors build (SANDBOX-30)"
    )]
    let mut command = Command::new(&program.0);
    inherits.withhold(&mut command);
    if let Inherits::Only(names) = inherits {
        for (held, _) in std::env::vars_os() {
            if !names.iter().any(|kept| is_variable(&held, kept)) {
                command.env_remove(held);
            }
        }
    }
    let (exe_lookup_variable, checked_runs_in_the_root) = windows_exe_lookup_settings(
        path,
        matches!(selectors, CodeSelectors::Checked(_)),
        cfg!(windows),
    );
    // Set after the `Inherits::Only` removal above, which would take it off as a name not kept,
    // and replacing a value the person's own environment holds.
    if let Some((name, value)) = exe_lookup_variable {
        command.env(name, value);
    }
    if path == SearchPath::Reduced {
        restrict_path(&mut command);
    }
    if let CodeSelectors::Checked(own) = selectors {
        let held: Vec<(OsString, OsString)> = held.into_iter().collect();
        let shim = is_version_manager_shim(program.as_path(), &held);
        withhold_checked(
            &mut command,
            own,
            held.iter().cloned(),
            outside_stage_writable,
        );
        if shim {
            withhold_home_a_stage_may_write(&mut command, &held, outside_stage_writable);
        }
        if shim || checked_runs_in_the_root {
            run_in_the_root_of_the_drive(&mut command, program.as_path());
        }
    }
    command
}

/// The name of the variable that stops Windows searching the current directory for a bare program
/// name, and the value that turns it on.
const NO_DEFAULT_CURRENT_DIRECTORY_IN_EXE_PATH: (&str, &str) =
    ("NoDefaultCurrentDirectoryInExePath", "1");

/// What a start does on Windows so that a program is not found in the current directory.
///
/// Windows looks in the process's current directory before `PATH` when a program is named without
/// a directory, and a stage may write that directory, so a program the stage planted would run
/// outside confinement. Returns the variable to set on the command, and whether a checked start
/// runs in the root of its drive (see [`run_in_the_root_of_the_drive`]).
///
/// - The variable is set for [`SearchPath::Reduced`] only: that start changes `PATH` and is
///   meant to find a program only where [`find`] searched. An [`SearchPath::Inherited`] start
///   keeps the environment it has.
/// - The root of the drive is the working directory of a checked start, which the lookup found
///   and does not run in a directory of the project. A kept start (the editor, a hook, the
///   connector, a scheduled entry's destination) keeps its directory.
/// - Neither applies off Windows, where the current directory is not searched.
///
/// A pure function of its arguments, so each rule is tested on every host.
fn windows_exe_lookup_settings(
    path: SearchPath,
    checked: bool,
    is_windows: bool,
) -> (Option<(&'static str, &'static str)>, bool) {
    let variable = (is_windows && path == SearchPath::Reduced)
        .then_some(NO_DEFAULT_CURRENT_DIRECTORY_IN_EXE_PATH);
    (variable, is_windows && checked)
}

/// Start `command` in the root of the filesystem `program` is on: `/`, or the root of the drive on
/// Windows.
///
/// asdf and pyenv choose what a shim runs from a `.tool-versions` or `.python-version` in the
/// working directory or in any directory above it, and a `path:` version is resolved against the
/// working directory. A stage may write the directory this process runs in, so a shim started there
/// would run a program the stage named, outside confinement ([SANDBOX-30]). The root has no parent
/// and no relative path leads out of it to a directory a stage wrote. The root is not judged
/// against the rows: the system temporary directory is a row, so every root holds one, and what
/// matters is that nothing above the root exists to be read.
///
/// A path with no root, such as the relative `.asdf/shims/gcloud` a [`Resolved::to_confine`] can
/// hold, has no drive to name, so the start uses the root of the current drive instead: leaving the
/// directory the process has would leave one a stage may write.
///
/// A caller that sets its own working directory on the command afterwards replaces this one.
///
/// [SANDBOX-30]: ../../../docs/specs/sandboxing.md#SANDBOX-30
fn run_in_the_root_of_the_drive(command: &mut Command, program: &Path) {
    let root = program
        .ancestors()
        .last()
        .filter(|root| root.has_root())
        .unwrap_or_else(|| Path::new(std::path::MAIN_SEPARATOR_STR));
    command.current_dir(root);
}

/// Directories under `HOME` where asdf and pyenv keep their data when `ASDF_DATA_DIR` and
/// `PYENV_ROOT` are not set. Both hold the shims in a `shims` directory directly under them.
const SHIM_ROOTS_UNDER_HOME: [&str; 2] = [".asdf", ".pyenv"];

/// The variables that move those directories elsewhere.
const SHIM_ROOT_VARIABLES: [&str; 2] = ["ASDF_DATA_DIR", "PYENV_ROOT"];

/// Whether `program` is a shim of asdf or pyenv: a file in a `shims` directory that sits directly in
/// `~/.asdf`, in `~/.pyenv`, or in the directory `ASDF_DATA_DIR` or `PYENV_ROOT` names in `held`.
///
/// A shim stands for another program, so its own name says nothing about what it runs. It is
/// recognised by where it is, which is the path the lookup returned and not anything read from a
/// file. The directory names are compared without regard to case, which can only make more files
/// shims. A shim changes two things about a checked start: `HOME` is judged
/// ([`withhold_home_a_stage_may_write`]), and the program runs in the root of its drive
/// ([`run_in_the_root_of_the_drive`]).
fn is_version_manager_shim(program: &Path, held: &[(OsString, OsString)]) -> bool {
    let Some(directory) = program.parent() else {
        return false;
    };
    let Some(root) = directory.parent().filter(|_| {
        directory
            .file_name()
            .is_some_and(|name| name.eq_ignore_ascii_case("shims"))
    }) else {
        return false;
    };
    SHIM_ROOTS_UNDER_HOME.iter().any(|under| {
        root.file_name()
            .is_some_and(|name| name.eq_ignore_ascii_case(under))
    }) || SHIM_ROOT_VARIABLES.iter().any(|variable| {
        held.iter()
            .any(|(name, value)| is_variable(name, variable) && Path::new(value) == root)
    })
}

/// Take `HOME` off `command` unless it names a directory outside every directory a stage may write,
/// neither `.asdf` nor `.pyenv` under it leads into one ([`under_home_outside_stage_writable`]), and
/// no directory a stage may write lies inside either of them or inside a root `ASDF_DATA_DIR` or
/// `PYENV_ROOT` names that the start keeps ([`a_row_lies_inside`]).
///
/// A root that the start keeps and that holds such a directory is taken off as well: asdf reads
/// `installs/` and the plug-ins' `exec-env` from `$ASDF_DATA_DIR`, and pyenv reads `versions/` and
/// `pyenv.d/` from `$PYENV_ROOT`, not from `HOME`, so removing `HOME` alone would leave them. The
/// variable is removed under the name it is held under. An installed pyenv shim sets its own
/// `PYENV_ROOT` (SANDBOX-30, "What a checked start does not cover"), so removing the variable does
/// not stop a pyenv shim that sits in such a root. The lookup does not find one ([`is_searched`]).
///
/// `HOME` chooses code for both managers: with a `.tool-versions`, asdf runs
/// `~/.asdf/installs/<tool>/<version>/bin/<tool>`, and with `PYENV_ROOT` unset pyenv reads hooks
/// from `$HOME/.pyenv`. A stage that may write what `HOME` reaches, or a directory inside
/// `~/.asdf/installs` or `~/.pyenv/versions`, could make a shim started for `gcloud`, `ssh` or `git`
/// run a file it wrote. `HOME` is not in [`CODE_SELECTORS`] because those programs need it, and so
/// it is judged only for a shim ([SANDBOX-30]).
///
/// The rows a directory is asked about are the ones recorded for this process ([`registered`] and
/// the rows held where the account can write), which are the rows the predicate
/// [`outside_stage_writable`] answers for. A caller that passes another predicate to
/// [`start_against`] has its own rows judged by the other checks of the start, and not here.
///
/// [SANDBOX-30]: ../../../docs/specs/sandboxing.md#SANDBOX-30
fn withhold_home_a_stage_may_write(
    command: &mut Command,
    held: &[(OsString, OsString)],
    outside_stage_writable: &impl StageWritable,
) {
    let out = Rows::new(kept_out(&registered()));
    let held_where_writable = Rows::new(held_where_the_account_can());
    let a_row_inside = |directory: &Path| {
        a_row_lies_inside(directory, &out) || a_row_lies_inside(directory, &held_where_writable)
    };
    // The roots the start keeps, each with the name it is held under. A root that holds a row is
    // read by asdf and pyenv from the variable itself, so the variable is removed, and `HOME` too.
    let mut a_root_holds_a_row = false;
    for variable in SHIM_ROOT_VARIABLES {
        for (name, value) in held.iter().filter(|(name, _)| is_variable(name, variable)) {
            let root = Path::new(value);
            if outside_stage_writable.outside(root) && a_row_inside(root) {
                a_root_holds_a_row = true;
                command.env_remove(name);
            }
        }
    }
    let Some((_, home)) = held.iter().find(|(name, _)| is_variable(name, "HOME")) else {
        return;
    };
    let home = Path::new(home);
    let kept = may_be_run(Names::Home, home, outside_stage_writable)
        && under_home_outside_stage_writable(home, &SHIM_ROOTS_UNDER_HOME, outside_stage_writable)
        && !SHIM_ROOTS_UNDER_HOME
            .iter()
            .any(|under| a_row_inside(&home.join(under)))
        && !a_root_holds_a_row;
    if !kept {
        command.env_remove("HOME");
    }
}

/// Whether one of the `rows` is `directory` or lies inside it, at any depth.
///
/// [`within_any`] asks the other way: whether a path lies inside a row. A directory that holds a row
/// passes that question, and a stage that may write the row can write what a program started with
/// the directory reads from it. A row is compared with the directory as written and as resolved,
/// by name without regard to case where the platform has none, and then by the directory they
/// reach, as [`within_any`] does. A directory or a row that does not exist is compared by name and
/// by the nearest part of it that does ([`resolve_existing`]).
fn a_row_lies_inside(directory: &Path, rows: &Rows) -> bool {
    let resolved = resolve_existing(directory);
    let spellings = [Some(directory), resolved.as_deref()];
    let inside = |row: &Path| {
        spellings
            .iter()
            .flatten()
            .any(|spelling| within(row, spelling))
    };
    if rows
        .directories
        .iter()
        .any(|row| inside(row) || resolve_existing(row).is_some_and(|resolved| inside(&resolved)))
    {
        return true;
    }
    (rows.identity)(directory).is_some_and(|wanted| {
        rows.directories
            .iter()
            .filter_map(|row| resolve_existing(row))
            .any(|row| {
                row.ancestors()
                    .filter_map(rows.identity)
                    .any(|reached| reached == wanted)
            })
    })
}

/// Where Python's per-user site directory is kept when `PYTHONUSERBASE` does not move it: the
/// variable that names the account's directory and the paths under it that hold the user base. The
/// site is the `lib/` tree inside, where `usercustomize.py` and `.pth` files make the interpreter
/// run code at start. A framework build on macOS uses `Library/Python` and any other build uses
/// `.local`, so both are judged there.
const USER_BASE_UNDER: (&str, &[&str]) = if cfg!(windows) {
    ("APPDATA", &["Python"])
} else if cfg!(target_os = "macos") {
    ("HOME", &["Library/Python", ".local"])
} else {
    ("HOME", &[".local"])
};

/// Whether a stage may write the directory Python reads its per-user site from, judged for a
/// program started with `held` as its environment.
///
/// A `PYTHONUSERBASE` that [`may_be_run`] keeps names a directory outside every directory a stage
/// may write, and is the one used. Where it is unset, or a checked start removes it, Python uses
/// the default under the account's directory, which is judged as `HOME` is for a shim: the
/// directory itself and the nearest existing path under it ([`under_home_outside_stage_writable`]).
/// An account directory the environment does not hold, or a relative one, cannot be judged and
/// counts as writable. Only names and paths decide this ([SANDBOX-30]).
///
/// [SANDBOX-30]: ../../../docs/specs/sandboxing.md#SANDBOX-30
pub fn python_user_site_may_be_written(
    held: &[(OsString, OsString)],
    outside_stage_writable: &impl StageWritable,
) -> bool {
    let value_of = |wanted: &str| {
        held.iter()
            .find(|(name, _)| is_variable(name, wanted))
            .map(|(_, value)| Path::new(value))
    };
    if value_of("PYTHONUSERBASE")
        .is_some_and(|base| may_be_run(Names::Directory, base, outside_stage_writable))
    {
        return false;
    }
    let (variable, under) = USER_BASE_UNDER;
    let Some(account) = value_of(variable) else {
        return true;
    };
    !(may_be_run(Names::Home, account, outside_stage_writable)
        && under_home_outside_stage_writable(account, under, outside_stage_writable))
}

/// Set `PYTHONNOUSERSITE=1` on `command` when a stage may write Python's per-user site directory
/// ([`python_user_site_may_be_written`]), and leave the environment alone otherwise.
///
/// For a started program that runs Python and reads `usercustomize.py` and `.pth` files from the
/// user site (`aws`, `gcloud`). `PYTHONNOUSERSITE` has no path to judge, so it is not a
/// [`CODE_SELECTORS`] entry: it is set here, after [`start_against`] has settled the environment.
/// It is not set when the directory is one no stage may write, since it also turns off packages a
/// person installed with `pip install --user`, which an `aws` installed that way needs.
pub fn python_user_site_off_when_writable(
    command: &mut Command,
    held: &[(OsString, OsString)],
    outside_stage_writable: &impl StageWritable,
) {
    if python_user_site_may_be_written(held, outside_stage_writable) {
        command.env("PYTHONNOUSERSITE", "1");
    }
}

/// Whether each of the paths `under` `home` is outside the directories a stage may write and holds
/// none of them.
///
/// A session opened on `~/.config` or `~/.pyenv` has no row for `HOME` itself, so `HOME` alone
/// passes while what a program reads under it can be written, and a session opened on
/// `~/.pyenv/pyenv.d` has a row inside what the program reads. A path that exists is judged as
/// [`Names::Directory`] judges one (a link counts and is followed). One that does not exist is
/// judged by the nearest existing directory above it below `home`, since whoever may write that
/// directory can make the path; a row inside that directory cannot make it, so only whether it
/// lies inside a row is asked. `home` itself is judged by the caller.
///
/// Public so that a client that reads paths of its own under `home`, as the browser opener does,
/// passes them here and does not keep a second copy of the walk.
pub fn under_home_outside_stage_writable(
    home: &Path,
    under: &[&str],
    outside_stage_writable: &impl StageWritable,
) -> bool {
    under.iter().all(|under| {
        let named = home.join(under);
        let mut path = named.clone();
        while path != home {
            if path.symlink_metadata().is_ok() {
                return if path == named {
                    outside_stage_writable.holds_no_row(&path)
                } else {
                    outside_stage_writable.outside(&path)
                };
            }
            if !path.pop() {
                break;
            }
        }
        true
    })
}

/// The program as an absolute path, or `None` when the only one `PATH` offers is in a directory
/// a stage may write. A name that is already an absolute path is returned as it is.
pub fn find(program: &OsStr) -> Option<PathBuf> {
    find_on(program, &std::env::var_os("PATH").unwrap_or_default())
}

/// [`find`] against a given `PATH`, leaving out every directory recorded with [`keep_out`] or
/// [`keep_out_where_writable`].
pub fn find_on(program: &OsStr, path: &OsStr) -> Option<PathBuf> {
    find_in_with(program, path, &registered(), &held_where_the_account_can())
}

/// Whether a file found in a `PATH` entry is one [`find_on`] would return: the entry is outside
/// every directory a stage may write, and so is the file once its links are followed.
///
/// For a caller that walks a `PATH` itself, as a Windows lookup that tries each of `PATHEXT` does.
pub fn outside_stage_writable(candidate: &Path) -> bool {
    Judge::recorded().outside(candidate)
}

/// [`outside_stage_writable`] against given sets of writable directories.
pub fn outside_stage_writable_with(
    candidate: &Path,
    writable: &[PathBuf],
    where_the_account_can: &[PathBuf],
) -> bool {
    Judge::given(writable, where_the_account_can).outside(candidate)
}

/// The directories a stage may write, as a judgment of a path asks about them.
///
/// A path is asked about in one of two ways. [`Judge::outside`] asks whether it lies inside a row,
/// which is all there is to ask of a file. [`Judge::holds_no_row`] asks that and also whether a row
/// lies inside it, which a directory a program reads code from has to pass: a directory that holds
/// a row holds what the stage wrote there, and a program started with it reads that
/// ([SANDBOX-30]). The rows are read once, when the judgment is made, and every question it is
/// asked is about those.
///
/// Production code passes a `Judge` where a judgment is taken ([`StageWritable`]). A closure also
/// stands for one, and answers the second question as the first, which a test of something else
/// uses to name its own rows.
///
/// [SANDBOX-30]: ../../../docs/specs/sandboxing.md#SANDBOX-30
pub struct Judge {
    out: Rows,
    held: Rows,
    /// Whether the account can write a path, which decides whether a row held where the account
    /// can write counts as inside a directory ([`Judge::holds_no_row`]).
    writes: fn(&Path) -> bool,
}

impl Judge {
    /// The rows this process has recorded with [`keep_out`] and [`keep_out_where_writable`], and the
    /// system temporary directory, which a stage is granted.
    #[must_use]
    pub fn recorded() -> Self {
        Self::given(&registered(), &held_where_the_account_can())
    }

    /// The given rows, the rows held where the account can write, and the system temporary
    /// directory.
    #[must_use]
    pub fn given(writable: &[PathBuf], where_the_account_can: &[PathBuf]) -> Self {
        Self {
            out: Rows::new(kept_out(writable)),
            held: Rows::new(where_the_account_can.to_vec()),
            writes: the_account_owns_or_can_write,
        }
    }

    /// [`Judge::given`] with `writes` answering whether the account can write a path, for a test
    /// that names which rows count and does not depend on the account's permissions on the host.
    #[cfg(all(test, unix))]
    fn given_where(
        writable: &[PathBuf],
        where_the_account_can: &[PathBuf],
        writes: fn(&Path) -> bool,
    ) -> Self {
        Self {
            writes,
            ..Self::given(writable, where_the_account_can)
        }
    }

    /// Whether `candidate` is outside every row: its directory is searched ([`find_on`]), and so is
    /// the file once its links are followed. A path that does not exist is not outside.
    #[must_use]
    pub fn outside(&self, candidate: &Path) -> bool {
        // The parent is taken off before the entry is judged, so a final `..` is checked here.
        if candidate
            .components()
            .any(|part| part == Component::ParentDir)
        {
            return false;
        }
        let Some(entry) = candidate.parent() else {
            return false;
        };
        let Ok(resolved) = candidate.canonicalize() else {
            return false;
        };
        outside_the_rows(entry, &self.out, &self.held, the_account_owns_or_can_write)
            && !within_any(&resolved, &self.out)
            && !planted(&resolved, &self.held)
    }

    /// Whether `directory` is outside every row and no row lies inside it, links followed.
    ///
    /// A row held where the account can write counts only where the account can write the row or
    /// something inside it, as it does for a path inside one ([`planted`]). The row is walked, since
    /// an unwritable root says nothing about its entries, and a row too large to walk counts
    /// ([`ROW_WALK_LIMIT`]). A path that is not a directory holds nothing, so for it
    /// this is [`Judge::outside`]. The system temporary directory is a row, so a directory that
    /// holds it, such as `/`, is not accepted.
    #[must_use]
    pub fn holds_no_row(&self, directory: &Path) -> bool {
        self.directory_holds_no_row(directory)
    }

    fn directory_holds_no_row(&self, directory: &Path) -> bool {
        if !self.outside(directory) {
            return false;
        }
        let Ok(resolved) = directory.canonicalize() else {
            return false;
        };
        !resolved.is_dir()
            || !(holds_any(directory, &resolved, &self.out, &|_| true)
                || holds_any(directory, &resolved, &self.held, &|row| {
                    a_part_of_a_row_may_be_written(row, self.writes, ROW_WALK_LIMIT)
                }))
    }
}

/// The two questions a judgment of a path asks about the directories a stage may write.
///
/// [`StageWritable::outside`] is whether the path lies inside a row. [`StageWritable::holds_no_row`]
/// is that and also whether a row lies inside the path, for a directory a program reads code from.
/// [`Judge`] answers both. A closure from a path to a bool answers the first, and the second the
/// same way, so it names the rows of a test about something else.
pub trait StageWritable {
    /// Whether `candidate` is outside every directory a stage may write.
    fn outside(&self, candidate: &Path) -> bool;

    /// Whether `directory` is outside every directory a stage may write and holds none.
    fn holds_no_row(&self, directory: &Path) -> bool {
        self.outside(directory)
    }
}

impl<F: Fn(&Path) -> bool> StageWritable for F {
    fn outside(&self, candidate: &Path) -> bool {
        self(candidate)
    }
}

impl StageWritable for Judge {
    fn outside(&self, candidate: &Path) -> bool {
        Judge::outside(self, candidate)
    }

    fn holds_no_row(&self, directory: &Path) -> bool {
        Judge::holds_no_row(self, directory)
    }
}

/// Whether a row that `counts` lies inside `directory`, by the names and then by the directories
/// they reach.
///
/// `directory` is compared as it was given and as it `resolved`, and a row as it was recorded and
/// as it resolves now, since a record is taken as written and a link in it may lead elsewhere: a
/// row recorded under a link to `directory` whose last component leads outside it is inside
/// `directory` under the first spelling only. A volume that opens two spellings of a name as one
/// directory holds a row under the spelling `directory` was given, so the directories above each
/// row, as it was recorded and as it resolves, are compared by identity as well ([`within_any`]
/// does the same for the other direction).
fn holds_any(
    directory: &Path,
    resolved: &Path,
    rows: &Rows,
    counts: &dyn Fn(&Path) -> bool,
) -> bool {
    let reached = (rows.identity)(resolved);
    rows.directories.iter().any(|row| {
        let followed = resolve_existing(row);
        let inside = [directory, resolved].into_iter().any(|spelling| {
            within(row, spelling)
                || followed
                    .as_deref()
                    .is_some_and(|followed| within(followed, spelling))
        }) || reached.is_some_and(|reached| {
            row.ancestors()
                .chain(followed.as_deref().into_iter().flat_map(Path::ancestors))
                .filter_map(rows.identity)
                .any(|above| above == reached)
        });
        // Whether the row counts is asked only of a row inside the directory, since that can
        // list the row's entries.
        inside && counts(row)
    })
}

/// The most entries [`a_part_of_a_row_may_be_written`] lists in one row before it stops looking.
const ROW_WALK_LIMIT: usize = 10_000;

/// Whether the account can write the `row` or something inside it, or whether that cannot be ruled
/// out: an entry that cannot be listed or typed, or more than `limit` entries.
///
/// A row held where the account can write is a whole directory such as `/usr`, which the account
/// cannot write as a whole but may own parts of (`/usr/local` under a Homebrew prefix). Whether it
/// can write the root therefore does not say whether a stage may plant something below it. Links
/// are not followed, so a link is asked about as a path, and a row that is a file, a link or does
/// not exist has no entries.
fn a_part_of_a_row_may_be_written(row: &Path, writes: fn(&Path) -> bool, limit: usize) -> bool {
    if writes(row) {
        return true;
    }
    if !row.symlink_metadata().is_ok_and(|found| found.is_dir()) {
        return false;
    }
    let mut pending = vec![row.to_path_buf()];
    let mut listed = 0_usize;
    while let Some(directory) = pending.pop() {
        let Ok(entries) = std::fs::read_dir(&directory) else {
            return true;
        };
        for entry in entries {
            listed += 1;
            let Ok(entry) = entry else {
                return true;
            };
            let Ok(kind) = entry.file_type() else {
                return true;
            };
            if listed > limit || writes(&entry.path()) {
                return true;
            }
            if kind.is_dir() {
                pending.push(entry.path());
            }
        }
    }
    false
}

/// What a variable that selects code to run names.
///
/// The variables of one program are listed with the kind each names, and a
/// [`CodeSelectors::Checked`] start applies [`may_be_run`] to each
/// ([PATH-008](../../../docs/best-practices/paths.md#PATH-008)).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Names {
    /// A program: a bare name is looked up on the reduced `PATH`, and anything with a separator is
    /// a file.
    Program,
    /// A file the program reads and acts on, such as a configuration file that names a command to
    /// run or a library to load.
    File,
    /// A directory the program may source a script or load a library from. It passes only when it
    /// is outside every directory a stage may write and holds none, links followed, since a program
    /// started with it reads what a stage wrote below it ([`Judge::holds_no_row`]).
    Directory,
    /// The account's own directory, or a base of the account's directories, such as `HOME`,
    /// `APPDATA`, `LOCALAPPDATA` and `USERPROFILE`. It passes when it is outside every directory a
    /// stage may write, and not when it holds one: a session is opened below the account's
    /// directory as a matter of course, so a row there says nothing about what the program reads.
    /// The paths the program reads under it are judged as [`Names::Directory`] is, by the caller
    /// that knows them ([`under_home_outside_stage_writable`]).
    Home,
    /// A list of directories joined with the platform's path separator, as `PYTHONPATH` is. Every
    /// entry must be one [`Names::Directory`] accepts, so an empty entry, which is read as the
    /// current directory, is not.
    Directories,
    /// A list of commands separated as `PATH` is, which a launcher evaluates as shell text, as
    /// `xdg-open` does the entries of `BROWSER`. Each entry is one program, accepted as
    /// [`Names::Program`] is, alone or followed by ` %s`. An entry with another word, a quote or a
    /// character a shell reads fails the list, since it can run what a file name alone could not.
    Commands,
    /// A D-Bus address, such as `DBUS_SESSION_BUS_ADDRESS`: entries joined with `;`, each
    /// `transport:key=value,key=value`. An entry is accepted only as `unix:path=<absolute path>`
    /// with the path outside every directory a stage may write, or `unix:runtime=yes`, which names
    /// the bus under `XDG_RUNTIME_DIR`, a variable judged on its own. The `guid` key is allowed. Any
    /// other transport or key fails the value, as does a repeated key and a `%` in a value, which a
    /// D-Bus library unescapes into a path this check did not see. `unix:abstract=` is not on disk,
    /// so no directory is outside it, and `tcp:` can be listened on by anyone who can reach the
    /// host.
    BusAddress,
    /// Options for the program or its interpreter, such as `CLOUDSDK_PYTHON_ARGS`. They name no path
    /// to check: `-c <code>` and `-m <module>` run code whatever directory they are in.
    ///
    /// Also a variable that makes the program run what it names and that a start has no use for,
    /// such as `SSH_ASKPASS`, so no value of it is kept.
    Options,
}

/// Whether a program may be left to run or read what `value` names.
///
/// A program given by a bare name is looked up on the `PATH` it is started with, which leaves out
/// the directories a stage may write. Any other value must be an absolute path to something that
/// exists outside them, with its links followed, and for [`Names::File`] that something is a file.
/// A relative path is read from the directory the session writes in, and one that does not exist is
/// made by whoever writes it first.
///
/// A [`Names::Directories`] value is split on the path separator and passes only when it has an
/// entry and every entry passes as a [`Names::Directory`]. A [`Names::Commands`] value passes when
/// every entry is one program alone or with a placeholder, and a [`Names::BusAddress`] value when
/// every entry is a socket outside the directories a stage may write. [`Names::Options`] never
/// passes. A value that is not text never passes as commands or a bus address.
pub fn may_be_run(names: Names, value: &Path, outside_stage_writable: &impl StageWritable) -> bool {
    match names {
        Names::Program if value.components().count() == 1 && !value.is_absolute() => true,
        Names::File => {
            value.is_absolute() && value.is_file() && outside_stage_writable.outside(value)
        }
        Names::Program | Names::Home => {
            value.is_absolute() && outside_stage_writable.outside(value)
        }
        Names::Directory => value.is_absolute() && outside_stage_writable.holds_no_row(value),
        Names::Directories => {
            let mut entries = std::env::split_paths(value.as_os_str()).peekable();
            entries.peek().is_some()
                && entries.all(|entry| may_be_run(Names::Directory, &entry, outside_stage_writable))
        }
        Names::Commands => {
            let Some(value) = value.to_str() else {
                // Text only: an entry that is not UTF-8 is not judged by a lossy rendering.
                return false;
            };
            !value.is_empty()
                && std::env::split_paths(value).all(|entry| {
                    let Some(entry) = entry.to_str() else {
                        return false;
                    };
                    let program = entry.strip_suffix(" %s").unwrap_or(entry);
                    let plain = program.chars().all(|character| {
                        !(character.is_whitespace()
                            || character.is_control()
                            || "\"'\\`$;&|<>(){}*?[]!#~%^".contains(character))
                    });
                    plain
                        && program != "."
                        && program != ".."
                        && (Path::new(program).is_absolute() || !program.contains('/'))
                        && may_be_run(Names::Program, Path::new(program), outside_stage_writable)
                })
        }
        Names::BusAddress => {
            let Some(value) = value.to_str() else {
                return false;
            };
            !value.is_empty()
                && value
                    .split(';')
                    .all(|entry| bus_entry_is_outside(entry, outside_stage_writable))
        }
        Names::Options => false,
    }
}

/// Whether one `transport:key=value,...` entry of a D-Bus address is a socket outside every
/// directory a stage may write. See [`Names::BusAddress`].
fn bus_entry_is_outside(entry: &str, outside_stage_writable: &impl StageWritable) -> bool {
    let Some(("unix", keys)) = entry.split_once(':') else {
        return false;
    };
    let mut path = None;
    let mut runtime = false;
    let mut seen: Vec<&str> = Vec::new();
    for pair in keys.split(',') {
        let Some((key, value)) = pair.split_once('=') else {
            return false;
        };
        if value.contains('%') || seen.contains(&key) {
            return false;
        }
        seen.push(key);
        match key {
            "path" => path = Some(Path::new(value)),
            "runtime" if value == "yes" => runtime = true,
            "guid" => {}
            _ => return false,
        }
    }
    match (path, runtime) {
        (Some(path), false) => path.is_absolute() && outside_stage_writable.outside(path),
        (None, true) => true,
        _ => false,
    }
}

/// The entries of a `CODE_SELECTORS` list for variables that more than one program's launcher
/// reads, so each list names them once ([PATH-006](../../../docs/best-practices/paths.md#PATH-006)).
///
/// A list takes an entry by path, as `selectors::BROWSER`, and the constant is named for the
/// variable. `contrib/check-code-selectors.py` reads such an entry as that variable and requires
/// the list's own file to test it.
pub mod selectors {
    use super::Names;

    /// The commands a program opens a page with, which Python's `webbrowser` and `xdg-open` run,
    /// the latter as shell text, so it is judged as [`Names::Commands`].
    pub const BROWSER: (&str, Names) = ("BROWSER", Names::Commands);
    /// A configuration file of the OpenSSL a program loads, which can load a provider module.
    pub const OPENSSL_CONF: (&str, Names) = ("OPENSSL_CONF", Names::File);
    /// The directory OpenSSL reads the files of a configuration `.include` line from.
    pub const OPENSSL_CONF_INCLUDE: (&str, Names) = ("OPENSSL_CONF_INCLUDE", Names::Directory);
    /// The directory OpenSSL loads provider modules from.
    pub const OPENSSL_MODULES: (&str, Names) = ("OPENSSL_MODULES", Names::Directory);
    /// The directory OpenSSL loads dynamic engines from.
    pub const OPENSSL_ENGINES: (&str, Names) = ("OPENSSL_ENGINES", Names::Directory);
    /// Directories Python imports from, including `sitecustomize.py`.
    pub const PYTHONPATH: (&str, Names) = ("PYTHONPATH", Names::Directories);
    /// The prefix Python finds its standard library under.
    pub const PYTHONHOME: (&str, Names) = ("PYTHONHOME", Names::Directory);
    /// The user site directory, which holds `usercustomize.py` and `.pth` files.
    pub const PYTHONUSERBASE: (&str, Names) = ("PYTHONUSERBASE", Names::Directory);
    /// The tree Python reads compiled modules from, which can hold an unchecked `.pyc`.
    pub const PYTHONPYCACHEPREFIX: (&str, Names) = ("PYTHONPYCACHEPREFIX", Names::Directory);
    /// `sys.executable`. CPython reads a `pyvenv.cfg` beside or above this path and runs the
    /// `.pth` files of the venv it names, so a bare name is kept (the reduced `PATH` resolves
    /// it to no venv) and an absolute or relative path is judged as [`Names::Program`] judges
    /// one: kept only outside every directory a stage may write.
    pub const PYTHONEXECUTABLE: (&str, Names) = ("PYTHONEXECUTABLE", Names::Program);
    /// Directories GLib scans for modules and loads each library of, in `gio open` and `gio info`.
    pub const GIO_EXTRA_MODULES: (&str, Names) = ("GIO_EXTRA_MODULES", Names::Directories);
    /// The one directory GLib scans for modules in addition to its compiled-in one.
    pub const GIO_MODULE_DIR: (&str, Names) = ("GIO_MODULE_DIR", Names::Directory);
    /// Directories Qt loads plug-ins from.
    pub const QT_PLUGIN_PATH: (&str, Names) = ("QT_PLUGIN_PATH", Names::Directories);
    /// The directory `gio open` finds the session bus in (`$XDG_RUNTIME_DIR/bus`) when
    /// `DBUS_SESSION_BUS_ADDRESS` is not set. A service a stage runs on a socket it can create
    /// answers as the bus, so the directory is judged by where it is.
    pub const XDG_RUNTIME_DIR: (&str, Names) = ("XDG_RUNTIME_DIR", Names::Directory);
    /// The address `gio open` connects to for the session bus, judged as a bus address.
    pub const DBUS_SESSION_BUS_ADDRESS: (&str, Names) =
        ("DBUS_SESSION_BUS_ADDRESS", Names::BusAddress);
    /// The address libdbus connects to for the system bus, judged as a bus address. libdbus runs
    /// the program a `unixexec:path=` entry names, and it is not established that no program on
    /// the path of `gio open` links libdbus.
    pub const DBUS_SYSTEM_BUS_ADDRESS: (&str, Names) =
        ("DBUS_SYSTEM_BUS_ADDRESS", Names::BusAddress);
}

/// Take each variable in `selectors` off `command` unless [`may_be_run`] accepts the value `held`
/// gives for it, judged with `outside_stage_writable`. A variable `held` gives no value for is left
/// alone, and so is every name not listed.
fn withhold_code_selectors_with(
    command: &mut Command,
    selectors: &[(&str, Names)],
    held: impl Fn(&str) -> Option<OsString>,
    outside_stage_writable: &impl StageWritable,
) {
    for &(name, names) in selectors {
        if let Some(value) = held(name)
            && !may_be_run(names, Path::new(&value), outside_stage_writable)
        {
            command.env_remove(name);
        }
    }
}

/// Every path recorded with [`keep_out_where_writable`] so far.
///
/// Copied out, so the lock is not held while every entry on `PATH` is read.
fn held_where_the_account_can() -> Vec<PathBuf> {
    WRITABLE_WHERE_THE_ACCOUNT_CAN
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
}

/// Make the names a started program looks up search only the entries [`find`] searches.
///
/// [`find`] chooses the file that is started, but a started program goes on to look up names of its
/// own through the `PATH` it inherits: an `env` shebang, a wrapper script, the `vim` in an
/// `$EDITOR` of `env vim`. So the command is given the process's `PATH` with every entry [`find`]
/// would leave out removed, in the order it was written.
///
/// Where no entry remains the command gets no `PATH` variable at all. `execvp` reads an empty
/// `PATH` as the current directory, which is the directory a session writes in.
///
/// Only [`start`] calls this, for [`SearchPath::Reduced`], so no start reduces the `PATH` a second
/// way or forgets to.
fn restrict_path(command: &mut Command) -> &mut Command {
    restrict_path_with(
        command,
        &std::env::var_os("PATH").unwrap_or_default(),
        &registered(),
        &held_where_the_account_can(),
    )
}

/// [`restrict_path`] against a given `PATH` and sets of writable directories.
fn restrict_path_with<'a>(
    command: &'a mut Command,
    path: &OsStr,
    writable: &[PathBuf],
    where_the_account_can: &[PathBuf],
) -> &'a mut Command {
    match searched_path(path, writable, where_the_account_can) {
        Some(searched) => command.env("PATH", searched),
        None => command.env_remove("PATH"),
    }
}

/// The entries of `path` that [`find_in_with`] searches, joined as a `PATH`, or `None` when it
/// searches none of them.
fn searched_path(
    path: &OsStr,
    writable: &[PathBuf],
    where_the_account_can: &[PathBuf],
) -> Option<OsString> {
    let out = Rows::new(kept_out(writable));
    let held = Rows::new(where_the_account_can.to_vec());
    let searched: Vec<PathBuf> = std::env::split_paths(path)
        .filter(|entry| is_searched(entry, &out, &held))
        .collect();
    if searched.is_empty() {
        return None;
    }
    std::env::join_paths(searched).ok()
}

/// Every directory recorded with [`keep_out`] so far.
pub fn registered() -> Vec<PathBuf> {
    WRITABLE.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

/// [`find`] against a given `PATH` and set of writable directories.
///
/// The system temp directory is always among the writable ones: a stage is granted it. No row
/// recorded with [`keep_out_where_writable`] is left out, so a program bravebot starts is found with
/// [`find`] or [`find_on`] instead.
pub fn find_in(program: &OsStr, path: &OsStr, writable: &[PathBuf]) -> Option<PathBuf> {
    find_in_with(program, path, writable, &[])
}

/// [`find_in`] with the directories a stage may write only where the account can as well.
///
/// A directory, or a program in it, is left out when it lies within one of `where_the_account_can`
/// and the account can write it or the directory holding it.
pub fn find_in_with(
    program: &OsStr,
    path: &OsStr,
    writable: &[PathBuf],
    where_the_account_can: &[PathBuf],
) -> Option<PathBuf> {
    // An absolute path is the caller's own choice and `PATH` cannot redirect it. Any other name
    // with a separator is relative to wherever the process happens to be, which is no choice at all.
    if Path::new(program).is_absolute() {
        return Some(PathBuf::from(program));
    }
    if Path::new(program).components().count() != 1 {
        return None;
    }
    let out = Rows::new(kept_out(writable));
    let held = Rows::new(where_the_account_can.to_vec());

    for entry in std::env::split_paths(path) {
        if !is_searched(&entry, &out, &held) {
            continue;
        }
        for name in names(program) {
            let candidate = entry.join(&name);
            let Ok(resolved) = candidate.canonicalize() else {
                continue;
            };
            // A link in a safe directory that points into a writable one is the writable file.
            if !usable(&resolved) || within_any(&resolved, &out) || planted(&resolved, &held) {
                continue;
            }
            return Some(candidate);
        }
    }
    None
}

/// Every directory a stage may write, in both of its spellings, with the system temporary
/// directory among them: a stage is granted it.
fn kept_out(writable: &[PathBuf]) -> Vec<PathBuf> {
    // Nothing is created here: the path only names a directory to leave out.
    // nosemgrep: rust.lang.security.temp-dir.temp-dir
    let temporary = std::env::temp_dir();
    let mut out: Vec<PathBuf> = writable.iter().flat_map(|d| forms(d)).collect();
    out.extend(forms(&temporary));
    out
}

/// Whether a `PATH` entry is one the lookup searches. [`restrict_path`] keeps the same entries for a
/// started program's own lookups, so the two cannot differ on which entries are left out. A `PATH`
/// names directories, so the check on the file a lookup resolves to has no counterpart there.
///
/// An entry is searched when [`outside_the_rows`] accepts it and it is not the `shims` directory of
/// a pyenv root a stage may write inside ([`pyenv_shims_over_a_row`]). The second question belongs
/// to the lookup and the inherited `PATH` alone: [`Judge::outside`], which decides whether an
/// absolute value may be run, asks only the first.
fn is_searched(entry: &Path, out: &Rows, where_the_account_can: &Rows) -> bool {
    is_searched_with(
        entry,
        out,
        where_the_account_can,
        &pyenv_roots_named(
            std::env::var_os("PYENV_ROOT").as_deref(),
            std::env::var_os("HOME").as_deref(),
        ),
        the_account_owns_or_can_write,
    )
}

/// Whether `entry` is an absolute directory name that lies outside every row, and in none held where
/// the account can write that the account owns or can write ([`planted`]), with `writes` answering
/// whether the account can write a path.
///
/// An entry holding a `..` is not accepted. A `..` after a part that does not exist yet is not
/// resolved, so the entry is read by the names written in it, and a stage that may write where the
/// part would be can make the entry lead into a directory the checks here did not recognise
/// ([CMP-001](../../../docs/best-practices/comparisons.md#CMP-001)).
fn outside_the_rows(
    entry: &Path,
    out: &Rows,
    where_the_account_can: &Rows,
    writes: fn(&Path) -> bool,
) -> bool {
    entry.is_absolute()
        && !entry.components().any(|part| part == Component::ParentDir)
        && !within_any(entry, out)
        && !planted_with(entry, where_the_account_can, writes)
}

/// The directories a process with this `PYENV_ROOT` and `HOME` names as pyenv's root: the variable's
/// value, and the `.pyenv` directly in `HOME`, which pyenv reads its root from when the variable is
/// unset. Both are listed whatever the variable holds, which can only leave more entries out.
fn pyenv_roots_named(pyenv_root: Option<&OsStr>, home: Option<&OsStr>) -> Vec<PathBuf> {
    let default = home
        .map(Path::new)
        .filter(|home| home.is_absolute())
        .map(|home| home.join(".pyenv"));
    pyenv_root
        .filter(|named| !named.is_empty())
        .map(PathBuf::from)
        .into_iter()
        .chain(default)
        .collect()
}

/// [`is_searched`] with the roots the process names given ([`pyenv_roots_named`]) and `writes`
/// answering whether the account can write a path, for a test that names its own.
fn is_searched_with(
    entry: &Path,
    out: &Rows,
    where_the_account_can: &Rows,
    pyenv_roots: &[PathBuf],
    writes: fn(&Path) -> bool,
) -> bool {
    outside_the_rows(entry, out, where_the_account_can, writes)
        && !pyenv_shims_over_a_row(entry, out, where_the_account_can, pyenv_roots, writes)
}

/// Whether `entry`, as written or as resolved, is the `shims` directory of a pyenv root that holds a
/// directory a stage may write.
///
/// An installed pyenv shim sets its own `PYENV_ROOT` and reads `versions/` and `pyenv.d/` from it
/// (SANDBOX-30, "What a checked start does not cover"), so a checked start cannot stop it by
/// removing the variable. A stage that may write a directory inside the root can make the shim run
/// a file it wrote, so a shim in such a root is not one the lookup finds. [`within_any`] and
/// [`planted`] ask whether the entry lies inside a row and cannot see a row below the root.
///
/// A row recorded as one a stage may write counts whole. A row held where the account can write
/// counts only where the account owns or can write the row or something inside it, as it does for a
/// directory a program reads ([`Judge::holds_no_row`]), in either direction: a row inside the root
/// is walked ([`a_part_of_a_row_may_be_written`]), and so is the root when it lies inside such a
/// row, since the row says nothing about which parts of the root the account can write.
///
/// A root is pyenv's when `PYENV_ROOT` names it, `HOME`'s `.pyenv` reaches it, or it is called
/// `.pyenv`. An asdf root is not left out: the checked start removes `ASDF_DATA_DIR`, which an asdf
/// shim reads and does not set.
fn pyenv_shims_over_a_row(
    entry: &Path,
    out: &Rows,
    where_the_account_can: &Rows,
    pyenv_roots: &[PathBuf],
    writes: fn(&Path) -> bool,
) -> bool {
    let resolved = resolve_existing(entry);
    [Some(entry), resolved.as_deref()]
        .into_iter()
        .flatten()
        .filter_map(|spelling| pyenv_root_of_shims(spelling, pyenv_roots))
        .any(|root| a_root_holds_what_a_stage_may_write(root, out, where_the_account_can, writes))
}

/// Whether a stage may write something inside `root`: a row recorded for it lies inside, a row held
/// where the account can write lies inside and the account can write it or something inside it, or
/// `root` lies inside such a row and the account can write it or something inside it. A root that
/// is a link is walked as the directory it leads to, and only where that directory lies inside such
/// a row. The link as written is asked of the entry's own ancestors by [`outside_the_rows`].
fn a_root_holds_what_a_stage_may_write(
    root: &Path,
    out: &Rows,
    where_the_account_can: &Rows,
    writes: fn(&Path) -> bool,
) -> bool {
    if a_row_lies_inside(root, out) {
        return true;
    }
    let walked = |row: &Path| a_part_of_a_row_may_be_written(row, writes, ROW_WALK_LIMIT);
    let resolved = resolve_existing(root).unwrap_or_else(|| root.to_path_buf());
    holds_any(root, &resolved, where_the_account_can, &walked)
        || (within_any(&resolved, where_the_account_can) && walked(&resolved))
}

/// The pyenv root `directory` is the `shims` directory of: the directory above a directory called
/// `shims` that is one of `pyenv_roots`, or is called `.pyenv`.
///
/// The names `shims` and `.pyenv` are compared without regard to case, as [`is_version_manager_shim`]
/// compares them. On a volume that keeps case apart this joins `Shims` and `SHIMS` to `shims`, and
/// `.PYENV` to `.pyenv`, which are other directories there. The fold is on purpose: it can only
/// make more entries count as a pyenv root's, which leaves more entries out of the lookup and never
/// fewer. A named root is the root when it is the same name, resolves to the same name, or reaches
/// the same directory, so a `PYENV_ROOT`, or a `~/.pyenv`, that is a link to the root a `PATH`
/// entry names is the root too.
fn pyenv_root_of_shims<'a>(directory: &'a Path, pyenv_roots: &[PathBuf]) -> Option<&'a Path> {
    let root = directory.parent()?;
    if !directory.file_name()?.eq_ignore_ascii_case("shims") {
        return None;
    }
    let is_pyenvs = root
        .file_name()
        .is_some_and(|name| name.eq_ignore_ascii_case(".pyenv"))
        || pyenv_roots
            .iter()
            .any(|named| names_the_directory(named, root));
    is_pyenvs.then_some(root)
}

/// Whether `named`, as written or as resolved, is `root` as written or as resolved, or reaches the
/// same directory. A name that does not exist is compared by the nearest part of it that does
/// ([`resolve_existing`]).
fn names_the_directory(named: &Path, root: &Path) -> bool {
    if named == root {
        return true;
    }
    let (named_resolved, root_resolved) = (resolve_existing(named), resolve_existing(root));
    if named_resolved.is_some() && named_resolved == root_resolved {
        return true;
    }
    identity_of(named).is_some_and(|wanted| identity_of(root) == Some(wanted))
}

/// Whether `candidate` lies within a row a stage holds where the account can write, and the account
/// owns or can write it or a directory from it up to the row.
///
/// A stage creates files as the account and can set their modes, so a program it wrote and then made
/// read-only is still one the account owns. A directory the account owns can have its entries
/// replaced whatever its mode, and one it can write can too.
fn planted(candidate: &Path, where_the_account_can: &Rows) -> bool {
    planted_with(
        candidate,
        where_the_account_can,
        the_account_owns_or_can_write,
    )
}

/// [`planted`] with `writes` answering whether the account owns or can write a path, for a lookup
/// whose test names which paths it can.
fn planted_with(candidate: &Path, where_the_account_can: &Rows, writes: fn(&Path) -> bool) -> bool {
    candidate
        .ancestors()
        .take_while(|above| within_any(above, where_the_account_can))
        .any(writes)
}

/// Whether the account this process runs as owns `path` or can write it.
///
/// Ownership counts as well as the write permission, since the account can set the mode of what it
/// owns. A path that does not exist is neither.
#[cfg(unix)]
fn the_account_owns_or_can_write(path: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    the_account_can_write(path)
        || std::fs::metadata(path).is_ok_and(|metadata| metadata.uid() == the_effective_user())
}

#[cfg(not(unix))]
fn the_account_owns_or_can_write(_path: &Path) -> bool {
    true
}

/// The user id this process runs as.
#[cfg(unix)]
#[allow(
    unsafe_code,
    reason = "`libc::geteuid` takes no arguments, cannot fail and has no preconditions"
)]
fn the_effective_user() -> u32 {
    // SAFETY: `geteuid` takes no arguments, cannot fail and has no preconditions.
    // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
    unsafe { libc::geteuid() }
}

/// Whether the account this process runs as can write `path`.
///
/// Asked of the platform and not read from the mode bits, which leave out ownership, access lists
/// and a read-only volume.
#[cfg(unix)]
#[allow(
    unsafe_code,
    reason = "`libc::access` is given a NUL-terminated `CString` that lives for the call, so the FFI call is sound"
)]
fn the_account_can_write(path: &Path) -> bool {
    use std::os::unix::ffi::OsStrExt;
    let Ok(name) = std::ffi::CString::new(path.as_os_str().as_bytes()) else {
        return false;
    };
    // SAFETY: `access` reads a NUL-terminated string through the pointer, and `name` is a
    // `CString` that is alive until the call returns.
    // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
    unsafe { libc::access(name.as_ptr(), libc::W_OK) == 0 }
}

/// The path, and its resolved form where that differs and can be had.
fn forms(directory: &Path) -> Vec<PathBuf> {
    let mut forms = vec![directory.to_path_buf()];
    if let Ok(resolved) = directory.canonicalize()
        && resolved != directory
    {
        forms.push(resolved);
    }
    forms
}

/// Directories a lookup leaves out, with what each of them is when the lookup begins.
///
/// What a directory is is asked once for the lookup and not for every path compared with it. A
/// directory recorded after the lookup began is not in it, as it is not in the names.
struct Rows {
    directories: Vec<PathBuf>,
    identities: Vec<Identity>,
    identity: fn(&Path) -> Option<Identity>,
}

impl Rows {
    fn new(directories: Vec<PathBuf>) -> Self {
        Self::identified_by(directories, identity_of)
    }

    fn identified_by(directories: Vec<PathBuf>, identity: fn(&Path) -> Option<Identity>) -> Self {
        let identities = directories
            .iter()
            .filter_map(|directory| identity(directory))
            .collect();
        Self {
            directories,
            identities,
            identity,
        }
    }
}

/// Whether `path` lies within one of the rows, by the names and then by the directories they
/// reach.
///
/// A volume can open two spellings of a name as one directory: an ext4 or tmpfs directory with
/// `casefold`, vfat, a macOS firmlink, a bind mount. Resolving a path there returns the spelling
/// it was given, so a `PATH` entry written another way than the recorded directory has other names
/// and is the same directory. The names are compared first, which is all there is to compare for a
/// directory that no longer exists.
fn within_any(path: &Path, rows: &Rows) -> bool {
    if rows.directories.is_empty() {
        return false;
    }
    // The entry itself may be a link into a writable directory, so it is compared as written and as
    // resolved.
    let resolved = resolve_existing(path);
    let by_name = rows.directories.iter().any(|directory| {
        within(path, directory)
            || resolved
                .as_deref()
                .is_some_and(|resolved| within(resolved, directory))
    });
    if by_name {
        return true;
    }
    // Every directory above where the path leads. These are the directories a program in it is
    // inside of, however the path was spelled to reach them.
    !rows.identities.is_empty()
        && resolved
            .as_deref()
            .into_iter()
            .flat_map(Path::ancestors)
            .filter_map(rows.identity)
            .any(|reached| rows.identities.contains(&reached))
}

/// `path` with the links in the part of it that exists followed and the rest as written, or `None`
/// where no part of it resolves.
///
/// An entry that does not exist yet leads where its existing part does: a stage that may write the
/// directory the part leads into can make the rest.
fn resolve_existing(path: &Path) -> Option<PathBuf> {
    let mut missing = Vec::new();
    for ancestor in path.ancestors() {
        if let Ok(resolved) = ancestor.canonicalize() {
            return Some(
                missing
                    .iter()
                    .rev()
                    .fold(resolved, |resolved, name| resolved.join(name)),
            );
        }
        missing.push(ancestor.file_name()?);
    }
    None
}

/// The device and inode of a directory, which it has under every spelling.
type Identity = (u64, u64);

/// The identity of the directory `path` names now, or `None` where it names nothing or something
/// that is not a directory. Always `None` off Unix, where the file index is not in the standard
/// library.
#[cfg(unix)]
fn identity_of(path: &Path) -> Option<Identity> {
    use std::os::unix::fs::MetadataExt;
    let found = path.metadata().ok().filter(|found| found.is_dir())?;
    Some((found.dev(), found.ino()))
}

#[cfg(not(unix))]
fn identity_of(_path: &Path) -> Option<Identity> {
    None
}

fn within(path: &Path, directory: &Path) -> bool {
    let mut inside = path.components();
    for expected in directory.components() {
        match inside.next() {
            Some(found) if same_component(found, expected) => {}
            _ => return false,
        }
    }
    true
}

/// Whether two components name one place on a case-insensitive filesystem.
///
/// Lossy, which only ever errs towards excluding a directory.
#[cfg(any(windows, target_os = "macos"))]
fn same_component(a: Component<'_>, b: Component<'_>) -> bool {
    a.as_os_str().to_string_lossy().to_lowercase() == b.as_os_str().to_string_lossy().to_lowercase()
}

#[cfg(not(any(windows, target_os = "macos")))]
fn same_component(a: Component<'_>, b: Component<'_>) -> bool {
    a == b
}

/// The file names the program may have in a directory.
///
/// A name with no extension is not a program on Windows, so it is tried only with each of
/// `PATHEXT`'s: a pip script called `aws` beside an `aws.exe` is not the one to start.
#[cfg(windows)]
fn names(program: &OsStr) -> Vec<OsString> {
    if Path::new(program).extension().is_some() {
        return vec![program.to_os_string()];
    }
    let extensions =
        std::env::var_os("PATHEXT").unwrap_or_else(|| OsString::from(".COM;.EXE;.BAT;.CMD"));
    let mut names = Vec::new();
    for extension in extensions.to_string_lossy().split(';') {
        let extension = extension.trim();
        if !extension.is_empty() {
            let mut name = program.to_os_string();
            name.push(extension);
            names.push(name);
        }
    }
    names
}

#[cfg(not(windows))]
fn names(program: &OsStr) -> Vec<OsString> {
    vec![program.to_os_string()]
}

#[cfg(unix)]
fn usable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    path.metadata()
        .is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}

#[cfg(not(unix))]
fn usable(path: &Path) -> bool {
    path.is_file()
}

#[cfg(test)]
mod tests {
    #[cfg(unix)]
    use super::{CODE_SELECTORS, start_against};
    use super::{CodeSelectors, Inherits, Names, Resolved, SearchPath, may_be_run, start};
    use std::ffi::OsStr;

    /// [`start`] with the environment and `PATH` left as they are.
    fn started(program: &Resolved) -> std::process::Command {
        start(
            program,
            Inherits::All,
            SearchPath::Inherited,
            CodeSelectors::Kept,
        )
    }

    /// `start` runs the program its argument names. The regression it rejects: a start that
    /// ignores the `Resolved` it is given, which would make every caller's lookup decorative.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn start_is_given_the_program_the_resolved_names() {
        for resolved in [
            Resolved::written_in_source("/usr/bin/xcode-select"),
            Resolved::named_by_person("/opt/editor/bin/vim").expect("a path"),
            Resolved::found_earlier("/usr/bin/git").expect("a path"),
            Resolved::to_confine("/bin/cat"),
        ] {
            assert_eq!(
                started(&resolved).get_program(),
                resolved.as_path().as_os_str()
            );
        }
        let own = Resolved::own_executable().expect("a test has an executable");
        assert_eq!(started(&own).get_program(), own.as_path().as_os_str());
    }

    /// CRED-14: every name a start is told to withhold is removed, and no other variable is touched.
    /// The regressions it rejects: a start that ignores the names, one that removes only the first,
    /// and one that removes something of its own when it is given none.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn start_removes_the_names_it_is_given_and_no_others() {
        let program = Resolved::named_by_person("/usr/bin/true").expect("a path");
        let removed = |inherits| {
            let mut removed: Vec<_> = start(
                &program,
                inherits,
                SearchPath::Inherited,
                CodeSelectors::Kept,
            )
            .get_envs()
            .map(|(name, value)| (name.to_os_string(), value.is_none()))
            .collect();
            removed.sort();
            removed
        };
        let names = [
            "BRAVEBOT_PROBE_KEY".to_string(),
            "BRAVEBOT_PROBE_ID".to_string(),
        ];

        assert_eq!(
            removed(Inherits::Without(&names)),
            [
                (OsString::from("BRAVEBOT_PROBE_ID"), true),
                (OsString::from("BRAVEBOT_PROBE_KEY"), true),
            ]
        );
        assert_eq!(removed(Inherits::Without(&[])), []);
        assert_eq!(removed(Inherits::All), []);
    }

    /// A start told to hand a program only some names hands it those, where this process holds them,
    /// and nothing else. The regressions it rejects: a start that does not clear the environment,
    /// which leaves the rest of it in place, and one that clears it and passes nothing back.
    #[cfg(unix)]
    #[test]
    fn start_hands_a_program_only_the_names_it_is_given() {
        let names = ["PATH", "BRAVEBOT_PROBE_NOT_HELD"];

        assert_eq!(
            handed(Inherits::Only(&names), SearchPath::Inherited),
            ["PATH"]
        );
    }

    /// A held variable is a name a start was given only where the two are the same name. The
    /// regression it rejects: a comparison through `to_string_lossy`, which reads `NAME-\xff` as
    /// `NAME-\u{FFFD}` and so keeps a variable that was never asked for.
    #[cfg(unix)]
    #[test]
    fn a_variable_name_that_is_not_text_is_not_its_lossy_lookalike() {
        use std::os::unix::ffi::OsStrExt;
        let not_text = OsStr::from_bytes(b"NAME-\xff");
        let lookalike = "NAME-\u{FFFD}";

        assert!(!is_variable(not_text, lookalike));
        assert!(is_variable(OsStr::new(lookalike), lookalike));
    }

    /// A start given only some names reports the removal of every other variable the process holds
    /// through `get_envs`. The regression it rejects: clearing the environment with `env_clear`,
    /// which `get_envs` does not report, so code that builds a confined program's environment from
    /// this process's own and the command's `get_envs` hands the program all of it.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_start_given_only_some_names_reports_the_removal_of_the_rest_through_get_envs() {
        let kept = ["PATH"];
        let command = start(
            &Resolved::named_by_person("/usr/bin/true").expect("a path"),
            Inherits::Only(&kept),
            SearchPath::Inherited,
            CodeSelectors::Kept,
        );

        let mut removed: Vec<OsString> = command
            .get_envs()
            .filter(|(_, value)| value.is_none())
            .map(|(name, _)| name.to_os_string())
            .collect();
        let mut expected: Vec<OsString> = std::env::vars_os()
            .map(|(name, _)| name)
            .filter(|name| !is_variable(name, "PATH"))
            .collect();
        removed.sort();
        expected.sort();
        assert_eq!(removed, expected);
    }

    /// A start given only some names still reduces the `PATH` it is asked to reduce, though `PATH`
    /// is not among them, and gives no other name. The regression it rejects: reducing the `PATH`
    /// before the environment is cleared, which leaves the program none.
    #[cfg(unix)]
    #[test]
    fn a_start_given_only_some_names_still_reduces_its_path() {
        let names = ["BRAVEBOT_PROBE_NOT_HELD"];

        assert_eq!(
            handed(Inherits::Only(&names), SearchPath::Reduced),
            ["PATH"]
        );
    }

    /// The names `env` printed for a program started with these rules, which is what it was handed.
    #[cfg(unix)]
    fn handed(inherits: Inherits<'_>, path: SearchPath) -> Vec<String> {
        let printed = start(
            &Resolved::written_in_source("/usr/bin/env"),
            inherits,
            path,
            CodeSelectors::Kept,
        )
        .output()
        .expect("env runs");
        String::from_utf8_lossy(&printed.stdout)
            .lines()
            .filter_map(|line| line.split_once('=').map(|(name, _)| name.to_string()))
            .collect()
    }

    /// Runs `command` to its end and returns what it printed, or `None` once `limit` has passed,
    /// after killing the process and waiting for it. The output is read on threads of their own, so
    /// a full pipe does not hold the deadline check back.
    #[cfg(unix)]
    fn output_within(
        command: &mut Command,
        limit: std::time::Duration,
    ) -> Option<std::process::Output> {
        use std::io::Read;
        use std::process::Stdio;

        fn drain(pipe: Option<impl Read + Send + 'static>) -> std::thread::JoinHandle<Vec<u8>> {
            std::thread::spawn(move || {
                let mut bytes = Vec::new();
                if let Some(mut pipe) = pipe {
                    pipe.read_to_end(&mut bytes).ok();
                }
                bytes
            })
        }

        let mut child = command
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let stdout = drain(child.stdout.take());
        let stderr = drain(child.stderr.take());
        let deadline = std::time::Instant::now() + limit;
        let status = loop {
            if let Some(status) = child.try_wait().unwrap() {
                break Some(status);
            }
            if std::time::Instant::now() >= deadline {
                child.kill().unwrap();
                child.wait().unwrap();
                break None;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        };
        let (stdout, stderr) = (stdout.join().unwrap(), stderr.join().unwrap());
        status.map(|status| std::process::Output {
            status,
            stdout,
            stderr,
        })
    }

    /// A child test that does not end is stopped at its deadline and reported as not ended, which
    /// lets a case of the environment test fail with its name under `cargo test`, where nothing else
    /// bounds the wait. The control is a process that ends, whose output and status come back whole.
    /// The regression it rejects: a wait with no deadline, which returns only when the process ends.
    #[cfg(unix)]
    #[test]
    fn a_child_that_does_not_end_is_stopped_at_its_deadline_and_one_that_ends_is_not() {
        if !Path::new("/bin/sleep").exists() || !Path::new("/bin/echo").exists() {
            eprintln!("skipped: /bin/sleep or /bin/echo is absent");
            return;
        }
        let begun = std::time::Instant::now();
        let mut stuck = start(
            &Resolved::written_in_source("/bin/sleep"),
            Inherits::All,
            SearchPath::Inherited,
            CodeSelectors::Kept,
        );
        stuck.arg("600");
        assert!(
            output_within(&mut stuck, std::time::Duration::from_millis(300)).is_none(),
            "a process that sleeps ten minutes was reported as ended"
        );
        assert!(
            begun.elapsed() < std::time::Duration::from_secs(60),
            "the wait outlasted its deadline"
        );

        let mut ends = start(
            &Resolved::written_in_source("/bin/echo"),
            Inherits::All,
            SearchPath::Inherited,
            CodeSelectors::Kept,
        );
        ends.arg("done");
        let output = output_within(&mut ends, std::time::Duration::from_secs(60));
        assert!(output.is_some(), "echo did not end within a minute");
        let output = output.unwrap();
        assert!(output.status.success());
        assert_eq!(String::from_utf8_lossy(&output.stdout), "done\n");
    }

    /// A caller that sets a withheld name after `start` takes it off again, and the other rules
    /// take nothing off. The regressions it rejects: a `withhold` that does nothing, which lets an
    /// assignment bring a withheld name back, and one that removes names under a rule that names none.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn withhold_takes_a_name_set_after_start_off_again() {
        let names = ["BRAVEBOT_PROBE_KEY".to_string()];
        let set = |inherits: Inherits<'_>| {
            let mut command = start(
                &Resolved::named_by_person("/usr/bin/true").expect("a path"),
                inherits,
                SearchPath::Inherited,
                CodeSelectors::Kept,
            );
            command.env("BRAVEBOT_PROBE_KEY", "the-lines-own");
            inherits.withhold(&mut command);
            command
                .get_envs()
                .find(|(name, _)| *name == OsStr::new("BRAVEBOT_PROBE_KEY"))
                .map(|(_, value)| value.map(OsStr::to_os_string))
        };

        assert_eq!(set(Inherits::Without(&names)), Some(None));
        assert_eq!(
            set(Inherits::All),
            Some(Some(OsString::from("the-lines-own")))
        );
        assert_eq!(
            set(Inherits::Only(&[])),
            Some(Some(OsString::from("the-lines-own")))
        );
    }

    /// Only a start asked for the reduced `PATH` is given one. What the reduction holds is pinned
    /// by the tests below. The regressions it rejects: a start that never reduces, which leaves an
    /// `env` shebang to find a file a stage wrote, and one that always does, which breaks a language
    /// server that is meant to find the project's interpreter.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn start_gives_a_reduced_path_only_where_it_is_asked_for() {
        let program = Resolved::named_by_person("/usr/bin/true").expect("a path");
        let sets_path = |path| {
            start(&program, Inherits::All, path, CodeSelectors::Kept)
                .get_envs()
                .any(|(name, _)| name == OsStr::new("PATH"))
        };

        assert!(sets_path(SearchPath::Reduced));
        assert!(!sets_path(SearchPath::Inherited));
    }

    /// SANDBOX-30. On Windows a start that reduces `PATH` also turns off the search of the current
    /// directory, which a stage may write, for a bare program name. The regressions it rejects: a
    /// start that sets the variable for [`SearchPath::Inherited`], which changes what a language
    /// server finds, and one that never sets it, which leaves a planted program in the current
    /// directory found before `PATH`. Off Windows no start sets it.
    #[test]
    fn the_current_directory_is_left_out_of_the_program_search_only_for_a_reduced_path_on_windows()
    {
        use super::windows_exe_lookup_settings as settings;
        let variable = Some(("NoDefaultCurrentDirectoryInExePath", "1"));
        for checked in [false, true] {
            assert_eq!(
                settings(SearchPath::Reduced, checked, true).0,
                variable,
                "a reduced start on windows (checked: {checked})"
            );
            assert_eq!(
                settings(SearchPath::Inherited, checked, true).0,
                None,
                "an inherited start on windows (checked: {checked})"
            );
            for path in [SearchPath::Reduced, SearchPath::Inherited] {
                assert_eq!(
                    settings(path, checked, false).0,
                    None,
                    "{path:?} off windows (checked: {checked})"
                );
            }
        }
    }

    /// SANDBOX-30. On Windows a checked start that is not a shim runs in the root of its drive, so
    /// the directory a stage may write is not its working directory. The regressions it rejects: a
    /// kept start moved to the root, which breaks an editor or a hook that runs where the person
    /// is, a checked start left in the process's directory, and a change of directory off Windows,
    /// where `git` and `ssh` need the one they inherit.
    #[test]
    fn only_a_checked_start_on_windows_runs_in_the_root_of_the_drive() {
        use super::windows_exe_lookup_settings as settings;
        for path in [SearchPath::Reduced, SearchPath::Inherited] {
            assert!(settings(path, true, true).1, "checked on windows, {path:?}");
            assert!(!settings(path, false, true).1, "kept on windows, {path:?}");
            assert!(
                !settings(path, true, false).1,
                "checked off windows, {path:?}"
            );
            assert!(
                !settings(path, false, false).1,
                "kept off windows, {path:?}"
            );
        }
    }

    /// SANDBOX-30. What `start_against` builds on Windows. The test starts a child of the test
    /// binary with `NoDefaultCurrentDirectoryInExePath=0` in the child's own environment, because
    /// the `Inherits::Only` removal reads that environment. The child checks the built command: the
    /// variable is `1` for a reduced start with `Inherits::All` and with `Inherits::Only(&[])`
    /// (which removes every other name this process holds, so setting the variable before that
    /// removal would leave it removed, and the value `0` replaced); an inherited start sets none;
    /// a checked start with no directory runs in the drive root; a kept start has no directory
    /// set. The regressions it rejects: setting the variable before the `Inherits::Only` removal,
    /// not replacing a value the environment holds, and a checked start left in the process's
    /// directory.
    #[cfg(windows)]
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_reduced_start_on_windows_has_the_exe_lookup_variable_and_a_checked_one_runs_in_the_drive_root()
     {
        use super::{Judge, start_against};
        use std::ffi::OsString;
        use std::path::Path;
        const TEST: &str = "programs::tests::a_reduced_start_on_windows_has_the_exe_lookup_variable_and_a_checked_one_runs_in_the_drive_root";
        const CHILD: &str = "BRAVEBOT_TEST_EXE_LOOKUP_CHILD";
        let name = "NoDefaultCurrentDirectoryInExePath";
        if std::env::var_os(CHILD).is_none() {
            // nosemgrep: rust.lang.security.current-exe.current-exe
            let child =
                std::process::Command::new(std::env::current_exe().expect("the test binary"))
                    .args(["--exact", TEST, "--test-threads=1", "--nocapture"])
                    .env(CHILD, "1")
                    .env(name, "0")
                    .output()
                    .expect("the test binary starts");
            let said = String::from_utf8_lossy(&child.stdout);
            assert!(
                child.status.success(),
                "{said}{}",
                String::from_utf8_lossy(&child.stderr)
            );
            // A name that matches nothing runs no test and succeeds all the same.
            assert!(
                said.contains("running 1 test"),
                "TEST no longer names this test, so the child ran no assertion: {said}"
            );
            return;
        }
        assert_eq!(
            std::env::var(name).as_deref(),
            Ok("0"),
            "the child holds the variable the start must replace"
        );
        let program = Resolved::named_by_person(r"C:\Windows\System32\cmd.exe").expect("a path");
        let judge = Judge::given(&[], &[]);
        let built = |inherits, path, selectors| {
            start_against(&program, inherits, path, selectors, Vec::new(), &judge)
        };
        let value = |command: &std::process::Command| {
            command
                .get_envs()
                .find(|(held, _)| held.eq_ignore_ascii_case(name))
                .map(|(_, value)| value.map(OsStr::to_os_string))
        };

        for inherits in [Inherits::All, Inherits::Only(&[])] {
            let reduced = built(inherits, SearchPath::Reduced, CodeSelectors::Kept);
            assert_eq!(value(&reduced), Some(Some(OsString::from("1"))));
        }
        let inherited = built(Inherits::All, SearchPath::Inherited, CodeSelectors::Kept);
        assert_eq!(value(&inherited), None);

        let kept = built(Inherits::All, SearchPath::Reduced, CodeSelectors::Kept);
        assert_eq!(kept.get_current_dir(), None);
        let checked = built(
            Inherits::All,
            SearchPath::Reduced,
            CodeSelectors::Checked(&[]),
        );
        assert_eq!(checked.get_current_dir(), Some(Path::new(r"C:\")));
    }

    /// SANDBOX-30, PATH-005. A program a stand-in `caller.cmd` runs by a bare name is not taken
    /// from the current directory by a reduced start on Windows. `helper.cmd` in the process's
    /// current directory writes the marker `A` and the one in the only `PATH` entry writes `B`.
    /// With the variable the start sets, only `B` appears. The control removes the variable from
    /// the same command and `A` appears, which shows the planted helper is run when the variable
    /// is missing. The regression it rejects: a reduced start that leaves the current directory in
    /// the lookup. A kept start is used, since a checked one runs in the drive root.
    #[cfg(windows)]
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_bare_helper_in_the_current_directory_is_not_run_by_a_reduced_start_on_windows() {
        use super::{Judge, start_against};
        let root = scratch_dir("programs-exe-lookup-planted");
        let helper = |directory: &Path, marker: &str| {
            std::fs::create_dir_all(directory).expect("a directory");
            std::fs::write(
                directory.join("helper.cmd"),
                format!("@echo off\r\necho ran> \"%~dp0{marker}\"\r\nexit /b 0\r\n"),
            )
            .expect("a helper");
        };
        let (planted, on_path, caller) = (
            root.join("planted"),
            root.join("on-path"),
            root.join("caller"),
        );
        helper(&planted, "A");
        helper(&on_path, "B");
        std::fs::create_dir_all(&caller).expect("a directory");
        let caller = caller.join("caller.cmd");
        std::fs::write(&caller, "@echo off\r\ncall helper\r\nexit /b 0\r\n").expect("a caller");
        let program = Resolved::named_by_person(&caller).expect("a path");
        let judge = Judge::given(&[], &[]);

        let run = |with_the_variable: bool| {
            let _ = std::fs::remove_file(planted.join("A"));
            let _ = std::fs::remove_file(on_path.join("B"));
            let mut command = start_against(
                &program,
                Inherits::All,
                SearchPath::Reduced,
                CodeSelectors::Kept,
                Vec::new(),
                &judge,
            );
            // The `PATH` the start reduced is this process's, so the one the helper is found on
            // is given here, with the variable the start set left as it is.
            command.env("PATH", &on_path).current_dir(&planted);
            if !with_the_variable {
                command.env_remove("NoDefaultCurrentDirectoryInExePath");
            }
            let output = command.output().expect("the caller starts");
            assert!(
                output.status.success(),
                "{}{}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            );
            (planted.join("A").exists(), on_path.join("B").exists())
        };

        assert_eq!(
            run(true),
            (false, true),
            "with the variable only the helper on PATH runs"
        );
        assert_eq!(
            run(false),
            (true, false),
            "without it the helper in the current directory runs first"
        );
    }

    /// The lookup constructors apply the lookup: a name nothing on `PATH` holds is not a program,
    /// and an absolute path is taken as written. The regression it rejects: a constructor that
    /// wraps whatever it is given without searching.
    #[cfg(unix)]
    #[test]
    fn the_lookup_constructors_search_and_do_not_wrap_a_name() {
        assert_eq!(
            Resolved::find(OsStr::new("/bin/sh")).map(|found| found.as_path().to_path_buf()),
            Some(std::path::PathBuf::from("/bin/sh"))
        );
        assert_eq!(
            Resolved::find_on(OsStr::new("sh"), OsStr::new("")),
            None,
            "an empty PATH searches nowhere"
        );
        assert_eq!(
            Resolved::find(OsStr::new("no-such-program-bravebot-2740")),
            None
        );
    }

    /// SANDBOX-30. `named_by_person` and `found_earlier` take a path, and a value with no path
    /// separator is refused by each, so a bare name is never started by a search of the inherited
    /// `PATH`. The regressions it rejects: a constructor that wraps whatever it is given, which
    /// starts `sh` by the operating system's search, one that refuses a relative path with a
    /// separator (`bin/tool`, `./tool`), which a hook may name relative to its directory, and one
    /// that refuses an absolute path.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_bare_name_is_refused_and_a_value_with_a_separator_is_kept() {
        assert_eq!(Resolved::named_by_person("sh"), None);
        assert_eq!(Resolved::found_earlier("sh"), None);
        assert_eq!(Resolved::named_by_person(""), None);
        assert_eq!(Resolved::found_earlier(""), None);
        for kept in ["/bin/sh", "./tool", "bin/tool"] {
            let named = Resolved::named_by_person(kept).expect("a value with a separator");
            let found = Resolved::found_earlier(kept).expect("a value with a separator");
            assert_eq!(named.as_path(), std::path::Path::new(kept));
            assert_eq!(found.as_path(), std::path::Path::new(kept));
        }
    }

    /// A bare name whose bytes are not text is refused, and a path whose bytes are not text is
    /// kept. The regression it rejects: reading the value as text (`to_str`), which refuses a path
    /// the person owns only because its name is not UTF-8.
    #[cfg(unix)]
    #[test]
    fn a_bare_name_that_is_not_text_is_refused_and_a_path_that_is_not_text_is_kept() {
        use std::os::unix::ffi::OsStrExt;
        let bare = OsStr::from_bytes(b"to\xffol");
        let path = OsStr::from_bytes(b"/opt/to\xffol");
        assert_eq!(Resolved::named_by_person(bare), None);
        assert_eq!(Resolved::found_earlier(bare), None);
        assert!(Resolved::named_by_person(path).is_some());
        assert!(Resolved::found_earlier(path).is_some());
    }

    /// A Windows executable extension is not part of the name a program is known by, in any case,
    /// and nothing else is removed. The regression it rejects: comparing the file's whole name, which
    /// never matches `cargo` on Windows, or stripping any extension, which makes `git.bak` `git`.
    #[test]
    fn a_windows_executable_extension_is_not_part_of_a_programs_name() {
        for (resolved, name) in [
            ("C:/Users/p/.cargo/bin/cargo.exe", Some("cargo")),
            ("/x/CARGO.EXE", Some("cargo")),
            ("/x/git.Com", Some("git")),
            ("/x/GIT", Some("GIT")),
            ("/x/git", Some("git")),
            ("/x/python3.12.exe", Some("python3.12")),
            ("/x/git.exe.bak", Some("git.exe.bak")),
            ("/x/git.bat", Some("git.bat")),
            ("/x/.exe", Some(".exe")),
            ("/x/\u{e9}.exe", Some("\u{e9}")),
            ("/", None),
        ] {
            assert_eq!(
                program_name(Path::new(resolved)).as_deref(),
                name,
                "{resolved}"
            );
        }
    }

    use super::*;

    /// A name that is not text has no program name, and is not read as its lossy lookalike. The
    /// regression it rejects: `to_string_lossy`, which makes `git\xff.exe` into `git\u{FFFD}` and
    /// so gives a file that is not `git` a name some lookup could match.
    #[cfg(unix)]
    #[test]
    fn a_name_that_is_not_text_has_no_program_name() {
        use std::os::unix::ffi::OsStrExt;
        let not_text = std::ffi::OsStr::from_bytes(b"/x/git\xff.exe");
        assert_eq!(program_name(Path::new(not_text)), None);
        assert_eq!(
            program_name(Path::new("/x/git\u{FFFD}.exe")).as_deref(),
            Some("git\u{FFFD}")
        );
    }

    /// A directory with nothing in it, so a file left by an earlier run is not found.
    fn scratch_dir(name: &str) -> PathBuf {
        let directory = crate::testutil::scratch_dir(name);
        #[cfg(unix)]
        reopen(&directory);
        let _ = std::fs::remove_dir_all(&directory);
        std::fs::create_dir_all(&directory).unwrap();
        directory
    }

    #[cfg(unix)]
    fn executable(directory: &Path, name: impl AsRef<OsStr>) -> PathBuf {
        use std::os::unix::fs::PermissionsExt;
        std::fs::create_dir_all(directory).unwrap();
        let file = directory.join(name.as_ref());
        std::fs::write(&file, "#!/bin/sh\n").unwrap();
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o755)).unwrap();
        file
    }

    /// A file the lookup finds under the bare `name`. Windows tries a bare name with each extension
    /// of `PATHEXT`, as the lookup reads it, and returns the path with the extension spelled that
    /// way, so the file is made with the same spelling and the path returned is the lookup's.
    #[cfg(windows)]
    fn executable(directory: &Path, name: impl AsRef<OsStr>) -> PathBuf {
        std::fs::create_dir_all(directory).unwrap();
        let held = std::env::var("PATHEXT").unwrap_or_else(|_| ".COM;.EXE;.BAT;.CMD".to_string());
        let extension = held
            .split(';')
            .find(|extension| extension.eq_ignore_ascii_case(".exe"))
            .unwrap_or(".EXE");
        let mut file_name = name.as_ref().to_os_string();
        file_name.push(extension);
        let file = directory.join(file_name);
        std::fs::write(&file, "").unwrap();
        file
    }

    fn path_of(entries: &[&Path]) -> OsString {
        std::env::join_paths(entries).unwrap()
    }

    #[test]
    fn a_program_in_a_directory_a_stage_may_write_is_not_found() {
        let session = scratch_dir("programs-session");
        executable(&session.join("venv").join("bin"), "aws");
        let path = path_of(&[&session.join("venv").join("bin")]);

        assert_eq!(
            find_in(OsStr::new("aws"), &path, std::slice::from_ref(&session)),
            None
        );
    }

    #[test]
    fn the_program_behind_a_writable_directory_is_the_one_found() {
        let session = scratch_dir("programs-behind");
        let planted = executable(&session.join("venv").join("bin"), "aws");
        let installed = executable(&scratch_dir("programs-behind-system"), "aws");
        let path = path_of(&[planted.parent().unwrap(), installed.parent().unwrap()]);

        assert_eq!(
            find_in(OsStr::new("aws"), &path, std::slice::from_ref(&session)),
            Some(installed)
        );
    }

    #[test]
    fn a_program_is_found_when_no_writable_directory_is_involved() {
        let system = scratch_dir("programs-plain");
        let installed = executable(&system, "aws");

        assert_eq!(
            find_in(OsStr::new("aws"), &path_of(&[&system]), &[]),
            Some(installed)
        );
    }

    #[test]
    fn a_relative_path_entry_is_never_searched() {
        let system = scratch_dir("programs-relative");
        executable(&system, "aws");
        // Tests run from the crate's directory, so the entry is relative to that.
        let relative = crate::testutil::relative_to_the_crate(&system);
        assert!(
            relative
                .join(if cfg!(windows) { "aws.exe" } else { "aws" })
                .exists(),
            "the relative entry reaches the program, so only the rule leaves it out"
        );

        assert_eq!(
            find_in(OsStr::new("aws"), &path_of(&[&relative]), &[]),
            None
        );
    }

    #[test]
    fn an_empty_path_entry_is_never_searched() {
        // An empty entry means the current directory to a shell.
        let path = OsString::from(if cfg!(windows) { ";" } else { ":" });

        assert_eq!(find_in(OsStr::new("aws"), &path, &[]), None);
    }

    #[test]
    fn the_system_temp_directory_counts_as_writable() {
        // nosemgrep: rust.lang.security.temp-dir.temp-dir
        let temporary = std::env::temp_dir().join(format!("bb-programs-{}", std::process::id()));
        executable(&temporary, "aws");
        let found = find_in(OsStr::new("aws"), &path_of(&[&temporary]), &[]);
        let _ = std::fs::remove_dir_all(&temporary);

        assert_eq!(found, None);
    }

    #[cfg(unix)]
    #[test]
    fn a_link_in_a_safe_directory_to_a_writable_file_is_not_found() {
        let session = scratch_dir("programs-link-session");
        let planted = executable(&session, "aws");
        let safe = scratch_dir("programs-link-safe");
        std::os::unix::fs::symlink(&planted, safe.join("aws")).unwrap();

        assert_eq!(
            find_in(
                OsStr::new("aws"),
                &path_of(&[&safe]),
                std::slice::from_ref(&session)
            ),
            None
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_link_inside_a_writable_directory_to_a_safe_program_is_not_found() {
        let session = scratch_dir("programs-retarget-session");
        let installed = executable(&scratch_dir("programs-retarget-system"), "aws");
        std::os::unix::fs::symlink(&installed, session.join("aws")).unwrap();

        assert_eq!(
            find_in(
                OsStr::new("aws"),
                &path_of(&[&session]),
                std::slice::from_ref(&session)
            ),
            None
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_path_entry_that_links_into_a_writable_directory_is_not_searched() {
        let session = scratch_dir("programs-entry-session");
        executable(&session.join("bin"), "aws");
        let elsewhere = scratch_dir("programs-entry-elsewhere");
        let entry = elsewhere.join("bin");
        std::os::unix::fs::symlink(session.join("bin"), &entry).unwrap();

        assert_eq!(
            find_in(
                OsStr::new("aws"),
                &path_of(&[&entry]),
                std::slice::from_ref(&session)
            ),
            None
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_sibling_directory_sharing_a_name_prefix_is_not_writable() {
        let parent = scratch_dir("programs-prefix");
        let session = parent.join("work");
        std::fs::create_dir_all(&session).unwrap();
        let installed = executable(&parent.join("work-tools"), "aws");

        assert_eq!(
            find_in(
                OsStr::new("aws"),
                &path_of(&[installed.parent().unwrap()]),
                std::slice::from_ref(&session)
            ),
            Some(installed)
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_file_without_the_executable_bit_is_not_a_program() {
        let system = scratch_dir("programs-not-executable");
        std::fs::write(system.join("aws"), "").unwrap();

        assert_eq!(find_in(OsStr::new("aws"), &path_of(&[&system]), &[]), None);
    }

    #[test]
    fn an_absolute_path_is_the_callers_own_choice() {
        let fixed = executable(&scratch_dir("programs-absolute"), "aws");

        assert_eq!(find_in(fixed.as_os_str(), OsStr::new(""), &[]), Some(fixed));
    }

    #[test]
    fn a_relative_name_with_a_separator_is_not_looked_up() {
        let system = scratch_dir("programs-separator");
        executable(&system, "aws");

        assert_eq!(
            find_in(OsStr::new("./aws"), &path_of(&[&system]), &[]),
            None
        );
    }

    // APFS refuses a name that is not UTF-8.
    #[cfg(target_os = "linux")]
    #[test]
    fn a_non_utf8_directory_is_compared_by_its_bytes() {
        use std::os::unix::ffi::OsStrExt;
        let parent = scratch_dir("programs-bytes");
        let writable = parent.join(OsStr::from_bytes(b"w\xff"));
        let lookalike = parent.join(OsStr::from_bytes(b"w\xfe"));
        executable(&writable, "aws");
        let installed = executable(&lookalike, "aws");

        assert_eq!(
            find_in(
                OsStr::new("aws"),
                &path_of(&[&writable, &lookalike]),
                std::slice::from_ref(&writable)
            ),
            Some(installed)
        );
    }

    #[test]
    fn a_registered_directory_is_kept_out_of_the_search() {
        let session = scratch_dir("programs-registered");
        executable(&session.join("bin"), "bravebot-registered-probe");
        keep_out(&session);
        let path = path_of(&[&session.join("bin")]);

        assert_eq!(
            find_in(
                OsStr::new("bravebot-registered-probe"),
                &path,
                &registered()
            ),
            None
        );
    }

    /// A file in a stage-writable `PATH` entry, or a link from a safe one into it, is not outside
    /// the directories a stage may write. The regression it rejects: checking only the entry, which
    /// accepts a link in a safe directory that points at a planted file.
    #[cfg(unix)]
    #[test]
    fn a_file_in_or_linked_into_a_writable_directory_is_not_outside_it() {
        let session = scratch_dir("programs-outside");
        let planted = executable(&session.join("venv").join("bin"), "npx");
        let safe = scratch_dir("programs-outside-safe");
        let genuine = executable(&safe, "npx");
        let link = safe.join("linked-npx");
        std::os::unix::fs::symlink(&planted, &link).unwrap();
        let writable = std::slice::from_ref(&session);

        assert!(!outside_stage_writable_with(&planted, writable, &[]));
        assert!(!outside_stage_writable_with(&link, writable, &[]));
        assert!(outside_stage_writable_with(&genuine, writable, &[]));
    }

    #[cfg(unix)]
    #[test]
    fn a_program_in_a_row_the_account_can_write_is_not_found() {
        let session = scratch_dir("programs-where-it-can");
        executable(&session.join("bin"), "aws");
        let path = path_of(&[&session.join("bin")]);

        assert_eq!(
            find_in_with(
                OsStr::new("aws"),
                &path,
                &[],
                std::slice::from_ref(&session)
            ),
            None
        );
    }

    /// Sets the mode of each path read-only and restores it when dropped, so a failed assertion
    /// leaves a scratch directory that can still be removed.
    #[cfg(unix)]
    struct ReadOnly(Vec<PathBuf>);

    #[cfg(unix)]
    impl ReadOnly {
        fn new(paths: &[&Path]) -> Self {
            for path in paths {
                set_mode(path, 0o555);
            }
            Self(paths.iter().map(|path| path.to_path_buf()).collect())
        }
    }

    #[cfg(unix)]
    impl Drop for ReadOnly {
        fn drop(&mut self) {
            for path in &self.0 {
                set_mode(path, 0o755);
            }
        }
    }

    /// Makes every directory under `directory` writable again, so a run that was killed while a
    /// tree was read-only does not leave one the next run cannot remove.
    #[cfg(unix)]
    fn reopen(directory: &Path) {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(directory, std::fs::Permissions::from_mode(0o755));
        let Ok(entries) = std::fs::read_dir(directory) else {
            return;
        };
        for entry in entries.flatten() {
            if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                reopen(&entry.path());
            }
        }
    }

    #[cfg(unix)]
    fn set_mode(path: &Path, mode: u32) {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).unwrap();
    }

    /// SANDBOX-28: a program under a row a stage holds is still found where the account neither
    /// owns nor can write it, nor any directory from it up to the row. The regression it rejects is
    /// every program under such a row left out, which drops `/usr/bin` from the lookup. `/bin/sh`
    /// under a row of `/` is a program that is the system's, whichever user runs the test.
    #[cfg(unix)]
    #[test]
    fn a_program_in_a_row_the_account_neither_owns_nor_can_write_is_still_found() {
        let shell = Path::new("/bin/sh").canonicalize().unwrap();
        // A system where the account owns part of this tree has no program to test with.
        if shell.ancestors().any(the_account_owns_or_can_write)
            || the_account_owns_or_can_write(Path::new("/bin"))
        {
            return;
        }
        let everything = [PathBuf::from("/")];
        let path = path_of(&[Path::new("/bin")]);

        assert_eq!(
            find_in_with(OsStr::new("sh"), &path, &[], &everything),
            Some(PathBuf::from("/bin/sh"))
        );
        assert_eq!(
            searched_path(&path, &[], &everything).as_deref(),
            Some(OsStr::new("/bin"))
        );
        assert!(outside_stage_writable_with(
            Path::new("/bin/sh"),
            &[],
            &everything
        ));
    }

    /// SANDBOX-30: a program the account wrote and then made read-only, with `bin` and the directory
    /// holding that, is not found under a row a stage holds. The account owns what a stage creates
    /// and can set its mode back, so `access` saying no is not a program the account did not write.
    /// The installed program behind it is the one found, which tells this apart from a lookup that
    /// finds nothing, and the `PATH` a started program inherits drops the same entry.
    #[cfg(unix)]
    #[test]
    fn a_program_the_account_made_read_only_in_a_held_row_is_not_found() {
        let row = scratch_dir("programs-made-read-only");
        let held = row.join("held");
        let bin = held.join("bin");
        let tool = executable(&bin, "aws");
        let installed = executable(&scratch_dir("programs-made-read-only-behind"), "aws");
        let _restore = ReadOnly::new(&[&tool, &bin, &held]);
        let safe = installed.parent().unwrap();
        let path = path_of(&[&bin, safe]);
        let rows = std::slice::from_ref(&row);

        // Root writes a file whatever its mode, so there is no read-only program to test with.
        if the_account_can_write(&tool) {
            return;
        }
        assert_eq!(
            find_in_with(OsStr::new("aws"), &path, &[], rows),
            Some(installed.clone())
        );
        assert_eq!(
            searched_path(&path, &[], rows).as_deref(),
            Some(safe.as_os_str())
        );
        assert!(!outside_stage_writable_with(&tool, &[], rows));
    }

    /// SANDBOX-30: an entry reached through a directory the account owns is one a stage can point
    /// somewhere else, whatever the mode of the entry and the directory holding it. The link here
    /// leads to `/`, so `access` on the entry and on its parent both say no, and only the owned
    /// directory above them shows that a stage could have made it. The same `PATH` with no row
    /// finds `sh`, so the refusal is the row's.
    #[cfg(unix)]
    #[test]
    fn an_entry_reached_through_a_directory_the_account_owns_is_not_searched() {
        let row = scratch_dir("programs-through-owned");
        let owned = row.join("owned");
        std::fs::create_dir_all(&owned).unwrap();
        let link = owned.join("system");
        std::os::unix::fs::symlink("/", &link).unwrap();
        let _restore = ReadOnly::new(&[&owned]);
        let entry = link.join("bin");
        let path = path_of(&[&entry]);
        // Root writes a file whatever its mode, so there is no read-only entry to test with.
        if the_account_can_write(&entry) || the_account_can_write(&link) {
            return;
        }

        assert_eq!(
            find_in_with(OsStr::new("sh"), &path, &[], &[]),
            Some(entry.join("sh"))
        );
        assert_eq!(
            find_in_with(OsStr::new("sh"), &path, &[], std::slice::from_ref(&row)),
            None
        );
        assert_eq!(searched_path(&path, &[], std::slice::from_ref(&row)), None);
    }

    /// SANDBOX-30. The regression it rejects: a lookup that leaves out a `PATH` entry only when it
    /// lies inside a row, so the `shims` directory of a pyenv root that holds a row below it is
    /// searched and its shim is found. An installed pyenv shim sets its own `PYENV_ROOT` and reads
    /// `versions/` and `pyenv.d/` from the root, so a stage that may write either makes it run a file
    /// it wrote. Both places pyenv reads code from are tried, and both kinds of row. The program
    /// behind it in the search is the one found, which tells this apart from a lookup that finds
    /// nothing, and the `PATH` a started program inherits drops the same entry. The controls are the
    /// same shim with no row and with a row elsewhere, which are found.
    #[cfg(unix)]
    #[test]
    fn a_pyenv_shim_in_a_root_that_holds_a_row_is_not_found() {
        let base = scratch_dir("programs-pyenv-shims-over-a-row");
        let installed = executable(
            &scratch_dir("programs-pyenv-shims-over-a-row-behind"),
            "git",
        );
        let safe = installed.parent().unwrap();
        let elsewhere = scratch_dir("programs-pyenv-shims-over-a-row-elsewhere");

        for (case, below) in ["versions/3.14/bin", "pyenv.d/exec"]
            .into_iter()
            .enumerate()
        {
            let root = base.join(format!("case-{case}")).join(".pyenv");
            let row = root.join(below);
            std::fs::create_dir_all(&row).unwrap();
            let shim = executable(&root.join("shims"), "git");
            let path = path_of(&[shim.parent().unwrap(), safe]);

            for (stage_rows, account_rows) in
                [(vec![row.clone()], vec![]), (vec![], vec![row.clone()])]
            {
                assert_eq!(
                    find_in_with(OsStr::new("git"), &path, &stage_rows, &account_rows),
                    Some(installed.clone()),
                    "{below}: the shim of a root that holds a row was found"
                );
                assert_eq!(
                    searched_path(&path, &stage_rows, &account_rows).as_deref(),
                    Some(safe.as_os_str()),
                    "{below}: the started program's PATH kept the shims directory"
                );
            }
            assert_eq!(
                find_in_with(OsStr::new("git"), &path, &[], &[]),
                Some(shim.clone()),
                "{below}: a root that holds no row was not found"
            );
            assert_eq!(
                find_in_with(
                    OsStr::new("git"),
                    &path,
                    std::slice::from_ref(&elsewhere),
                    &[]
                ),
                Some(shim.clone()),
                "{below}: a row beside the root left the shim out"
            );
        }
    }

    /// SANDBOX-30. The regression it rejects: recognising a pyenv root only by the name `.pyenv`,
    /// which leaves a root the `PYENV_ROOT` of this process names, wherever it is, searched with a row
    /// below it. The control is the same `shims` directory when `PYENV_ROOT` names another
    /// directory, and a `shims` directory in an asdf root, whose variable a checked start removes.
    #[cfg(unix)]
    #[test]
    fn a_shims_directory_is_left_out_for_the_root_pyenv_root_names() {
        let base = scratch_dir("programs-pyenv-root-variable");
        let root = base.join("moved");
        let row = root.join("versions").join("3.14").join("bin");
        std::fs::create_dir_all(&row).unwrap();
        let shims = executable(&root.join("shims"), "git")
            .parent()
            .unwrap()
            .to_path_buf();
        let asdf_shims = executable(&base.join(".asdf").join("shims"), "git")
            .parent()
            .unwrap()
            .to_path_buf();
        std::fs::create_dir_all(base.join(".asdf").join("installs").join("python")).unwrap();
        let out = Rows::new(kept_out(std::slice::from_ref(&row)));
        let held = Rows::new(Vec::new());
        let searched = |entry: &Path, pyenv_root: Option<&Path>| {
            is_searched_with(
                entry,
                &out,
                &held,
                &pyenv_roots_named(pyenv_root.map(Path::as_os_str), None),
                the_account_owns_or_can_write,
            )
        };

        assert!(!searched(&shims, Some(&root)), "PYENV_ROOT names the root");
        assert!(
            searched(&shims, None),
            "a root nothing names is not pyenv's"
        );
        assert!(
            searched(&shims, Some(&base.join("other"))),
            "PYENV_ROOT names another directory"
        );
        let asdf_row = base.join(".asdf").join("installs").join("python");
        let asdf_out = Rows::new(kept_out(std::slice::from_ref(&asdf_row)));
        assert!(
            is_searched_with(
                &asdf_shims,
                &asdf_out,
                &held,
                &[],
                the_account_owns_or_can_write
            ),
            "an asdf root was left out"
        );
    }

    /// SANDBOX-30, PATH-003. The regression it rejects: comparing the `PYENV_ROOT` of this process
    /// with the root of a `shims` directory by name only, so a `PYENV_ROOT` that is a link to the root
    /// (`/opt/py` to `/data/pyenv`) leaves the `shims` directory searched with a row below the root.
    /// The `PATH` entry is written through the real root and through the link, and a root whose name
    /// is not text is tried as well where the volume holds one. The controls are a link to another
    /// directory and a link to a root that holds no row, which leave the entry searched.
    #[cfg(unix)]
    #[test]
    fn a_shims_directory_is_left_out_for_a_pyenv_root_that_is_a_link_to_its_root() {
        #[cfg(target_os = "linux")]
        use std::os::unix::ffi::OsStrExt;
        let base = scratch_dir("programs-pyenv-root-link");
        let held = Rows::new(Vec::new());

        // APFS refuses a name that is not UTF-8, so that name is tried where the volume holds it.
        #[cfg(target_os = "linux")]
        let names = [OsStr::new("moved"), OsStr::from_bytes(b"moved-\xff")];
        #[cfg(not(target_os = "linux"))]
        let names = [OsStr::new("moved")];

        for (case, name) in names.into_iter().enumerate() {
            let parent = base.join(format!("case-{case}"));
            let root = parent.join(name);
            let row = root.join("versions").join("3.14").join("bin");
            // A volume that holds only text names refuses the second name. Only that refusal skips
            // the case, so another error still fails the test.
            #[cfg(target_os = "linux")]
            if let Err(refused) = std::fs::create_dir_all(&row) {
                assert!(
                    name.to_str().is_none()
                        && matches!(refused.raw_os_error(), Some(libc::EILSEQ | libc::EINVAL)),
                    "{name:?}: {refused}"
                );
                eprintln!("{name:?}: the volume refuses a name that is not text, skipped");
                continue;
            }
            #[cfg(not(target_os = "linux"))]
            std::fs::create_dir_all(&row).unwrap();
            let shims = root.join("shims");
            std::fs::create_dir_all(&shims).unwrap();
            let link = parent.join("link");
            std::os::unix::fs::symlink(&root, &link).unwrap();
            let out = Rows::new(kept_out(std::slice::from_ref(&row)));
            let searched = |entry: &Path, pyenv_root: &Path| {
                is_searched_with(
                    entry,
                    &out,
                    &held,
                    &pyenv_roots_named(Some(pyenv_root.as_os_str()), None),
                    the_account_owns_or_can_write,
                )
            };

            assert!(!searched(&shims, &link), "{name:?}: entry through the root");
            assert!(
                !searched(&link.join("shims"), &link),
                "{name:?}: entry through the link"
            );
            assert!(
                !searched(&link.join("shims"), &root),
                "{name:?}: PYENV_ROOT is the root, the entry is through the link"
            );

            let other = parent.join("other");
            std::fs::create_dir_all(&other).unwrap();
            let to_other = parent.join("to-other");
            std::os::unix::fs::symlink(&other, &to_other).unwrap();
            assert!(
                searched(&shims, &to_other),
                "{name:?}: PYENV_ROOT is a link to another directory"
            );

            let bare = parent.join("bare");
            std::fs::create_dir_all(bare.join("shims")).unwrap();
            let to_bare = parent.join("to-bare");
            std::os::unix::fs::symlink(&bare, &to_bare).unwrap();
            assert!(
                is_searched_with(
                    &bare.join("shims"),
                    &out,
                    &held,
                    &pyenv_roots_named(Some(to_bare.as_os_str()), None),
                    the_account_owns_or_can_write
                ),
                "{name:?}: a root that holds no row"
            );

            // The name that is not text and the name its lossy rendering gives are two directories,
            // and a `PYENV_ROOT` that is the second does not name the first.
            #[cfg(target_os = "linux")]
            if name.to_str().is_none() {
                let lookalike = parent.join(name.to_string_lossy().as_ref());
                std::fs::create_dir_all(&lookalike).unwrap();
                assert!(
                    searched(&shims, &lookalike),
                    "{name:?}: PYENV_ROOT is the directory named by the lossy rendering"
                );
            }
        }
    }

    /// SANDBOX-30, PATH-004. The regression it rejects: recognising the default pyenv root only by
    /// the name `.pyenv`, so a `~/.pyenv` that is a link to a root with another name leaves that
    /// root's `shims` directory searched with a row below it when `PYENV_ROOT` is not set. The
    /// entry is written through the target and through the link. The controls are a `HOME` whose
    /// `.pyenv` links to another directory, no `HOME`, and a `HOME` that is not absolute, which
    /// leave the entry searched.
    #[cfg(unix)]
    #[test]
    fn a_shims_directory_is_left_out_for_a_default_pyenv_root_that_is_a_link_to_its_root() {
        let base = scratch_dir("programs-pyenv-default-root-link");
        let root = base.join("data").join("python-versions");
        let row = root.join("versions").join("3.14").join("bin");
        std::fs::create_dir_all(&row).unwrap();
        let shims = root.join("shims");
        std::fs::create_dir_all(&shims).unwrap();
        let home = base.join("home");
        std::fs::create_dir_all(&home).unwrap();
        std::os::unix::fs::symlink(&root, home.join(".pyenv")).unwrap();
        let other_home = base.join("other-home");
        std::fs::create_dir_all(base.join("elsewhere")).unwrap();
        std::fs::create_dir_all(&other_home).unwrap();
        std::os::unix::fs::symlink(base.join("elsewhere"), other_home.join(".pyenv")).unwrap();
        let out = Rows::new(kept_out(std::slice::from_ref(&row)));
        let held = Rows::new(Vec::new());
        let searched = |entry: &Path, home: Option<&Path>| {
            is_searched_with(
                entry,
                &out,
                &held,
                &pyenv_roots_named(None, home.map(Path::as_os_str)),
                the_account_owns_or_can_write,
            )
        };

        assert!(!searched(&shims, Some(&home)), "entry through the target");
        assert!(
            !searched(&home.join(".pyenv").join("shims"), Some(&home)),
            "entry through the link"
        );
        assert!(
            searched(&shims, Some(&other_home)),
            "a `.pyenv` that links to another directory"
        );
        assert!(searched(&shims, None), "no HOME");
        assert!(
            searched(&shims, Some(Path::new("home"))),
            "a HOME that is not absolute"
        );
    }

    /// SANDBOX-30, PATH-007. The names `.pyenv` and `shims` are compared without regard to case, so
    /// on a volume that keeps case apart `.PYENV/shims` is a pyenv root's `shims` directory and is left
    /// out when a row lies in that root, while `.pyenv/shims` beside it, with no row, is a different
    /// directory that stays searched. The regression it rejects: a comparison by exact case, which
    /// leaves `.PYENV/shims` searched, or one that joins the two roots, which leaves the plain one out.
    /// A volume that folds case holds one directory under both names and the test is skipped there.
    #[cfg(unix)]
    #[test]
    fn a_pyenv_root_and_shims_directory_are_recognised_without_regard_to_case() {
        let base = scratch_dir("programs-pyenv-case");
        let upper = base.join(".PYENV");
        let lower = base.join(".pyenv");
        std::fs::create_dir_all(upper.join("versions").join("3.14")).unwrap();
        std::fs::create_dir_all(&lower).unwrap();
        if upper.join("versions").exists() == lower.join("versions").exists() {
            eprintln!("the volume folds case, skipped");
            return;
        }
        std::fs::create_dir_all(upper.join("Shims")).unwrap();
        std::fs::create_dir_all(lower.join("shims")).unwrap();
        let out = Rows::new(kept_out(&[upper.join("versions").join("3.14")]));
        let held = Rows::new(Vec::new());
        let searched =
            |entry: &Path| is_searched_with(entry, &out, &held, &[], the_account_owns_or_can_write);

        assert!(
            !searched(&upper.join("Shims")),
            "`.PYENV/Shims` is a pyenv root's shims directory with a row below it"
        );
        assert!(
            searched(&lower.join("shims")),
            "`.pyenv/shims` holds no row and is another directory"
        );
    }

    /// SANDBOX-30, CMP-001. The regression it rejects: classifying a `PATH` entry that holds a `..`
    /// by the names written in it. `<root>/missing/../shims` leads to the `shims` directory of the
    /// root once a stage that may write below the root creates `missing`, but now its parent is
    /// `<root>/missing/..`, which has no name, so it is not recognised as a pyenv root's and stays
    /// searched. The controls are the same directory written without the `..`, which is left out as
    /// a root that holds a row, and an entry with no `..` in a directory that is not pyenv's, which
    /// stays searched.
    #[cfg(unix)]
    #[test]
    fn a_path_entry_holding_a_parent_component_is_not_searched() {
        let base = scratch_dir("programs-pyenv-parent-component");
        let root = base.join("moved");
        let row = root.join("versions").join("3.14").join("bin");
        std::fs::create_dir_all(&row).unwrap();
        std::fs::create_dir_all(root.join("shims")).unwrap();
        let plain = base.join("plain").join("bin");
        std::fs::create_dir_all(&plain).unwrap();
        let out = Rows::new(kept_out(std::slice::from_ref(&row)));
        let held = Rows::new(Vec::new());
        let roots = pyenv_roots_named(Some(root.as_os_str()), None);
        let searched = |entry: &Path| {
            is_searched_with(entry, &out, &held, &roots, the_account_owns_or_can_write)
        };

        assert!(
            !searched(&root.join("shims")),
            "the root holds a row, so its shims directory is left out"
        );
        assert!(
            !searched(&root.join("missing").join("..").join("shims")),
            "a `..` after a part that does not exist"
        );
        assert!(
            !searched(&root.join("versions").join("..").join("shims")),
            "a `..` after a part that exists"
        );
        assert!(
            searched(&plain),
            "a directory that is not pyenv's and has no `..`"
        );
        assert!(
            !searched(&plain.join("..").join("bin")),
            "an entry holding a `..` is not searched whatever it leads to"
        );
    }

    /// SANDBOX-30, TS-004. The regression it rejects: the refusal of a `..` reaching only the check
    /// of one entry and not the callers that take their entries from it. An entry `<dir>/x/../bin`
    /// leads to the directory `<dir>/bin`, which holds a program and is not a row. The lookup skips
    /// the entry and finds the program behind it, the `PATH` a started program inherits drops it, and
    /// an absolute program named through it is not one `may_be_run` accepts. Each control is the same
    /// program through the entry written without the `..`, which is found, kept and accepted.
    #[cfg(unix)]
    #[test]
    fn a_path_entry_holding_a_parent_component_is_refused_by_each_caller_of_the_lookup() {
        let base = scratch_dir("programs-parent-component-callers");
        let plain = base.join("plain");
        std::fs::create_dir_all(plain.join("x")).unwrap();
        let direct = executable(&plain.join("bin"), "git");
        let behind = executable(&scratch_dir("programs-parent-component-behind"), "git");
        let safe = behind.parent().unwrap();
        let through = plain.join("x").join("..").join("bin");
        let judge = Judge::given(&[], &[]);

        let with_dots = path_of(&[&through, safe]);
        assert_eq!(
            find_in_with(OsStr::new("git"), &with_dots, &[], &[]),
            Some(behind.clone()),
            "the lookup searched an entry holding a `..`"
        );
        assert_eq!(
            searched_path(&with_dots, &[], &[]).as_deref(),
            Some(safe.as_os_str()),
            "the started program's PATH kept an entry holding a `..`"
        );
        assert!(
            !may_be_run(Names::Program, &through.join("git"), &judge),
            "a program named through an entry holding a `..` was accepted"
        );

        let plainly = path_of(&[&plain.join("bin"), safe]);
        assert_eq!(
            find_in_with(OsStr::new("git"), &plainly, &[], &[]),
            Some(direct.clone())
        );
        assert_eq!(
            searched_path(&plainly, &[], &[]).as_deref(),
            Some(plainly.as_os_str())
        );
        assert!(may_be_run(Names::Program, &direct, &judge));
    }

    /// SANDBOX-30, CMP-001. The regression it rejects: the `..` guard of `Judge::outside` reading
    /// only the parent of a value, so a value that ends in `..` has the `..` taken off before the
    /// guard and the other spelling resolved. `<dir>/x/..` is accepted as a `Home` and a `Directory`
    /// where it is a plain directory outside every row, so `may_be_run` must refuse the spelling and
    /// accept the same directory written without it. The same holds in a `Directories` list.
    #[cfg(unix)]
    #[test]
    fn an_absolute_value_ending_in_a_parent_component_is_refused_as_one_holding_it_inside_is() {
        let base = scratch_dir("programs-terminal-parent-component");
        let plain = base.join("plain");
        std::fs::create_dir_all(plain.join("x").join("y")).unwrap();
        let judge = Judge::given(&[], &[]);
        let ends = plain.join("x").join("..");
        let inside = plain.join("x").join("..").join("x");

        for names in [Names::Home, Names::Directory] {
            assert!(may_be_run(names, &plain, &judge), "{names:?}: the control");
            assert!(
                !may_be_run(names, &ends, &judge),
                "{names:?}: a value ending in a `..` was accepted"
            );
            assert!(
                !may_be_run(names, &inside, &judge),
                "{names:?}: a value holding a `..` inside was accepted"
            );
        }
        assert!(may_be_run(Names::Directories, &plain, &judge));
        assert!(
            !may_be_run(Names::Directories, &ends, &judge),
            "a list entry ending in a `..` was accepted"
        );
    }

    /// SANDBOX-30. The regression it rejects: counting a row held where the account can write as
    /// inside a pyenv root by its place alone. Such a row is a whole directory such as `/usr`, and
    /// only the parts of it the account can write count. A row below the root that holds nothing the
    /// account can write leaves the `shims` directory searched, and one with a writable entry leaves
    /// it out. A row that encloses the root counts only where a writable entry is inside the root:
    /// an entry the account can write beside the root, in the same row, does not. A row recorded for
    /// the stage counts whole. The answer for what the account can write is given by name, so the
    /// host's permissions do not decide it.
    #[cfg(unix)]
    #[test]
    fn a_pyenv_root_is_left_out_for_a_machine_row_only_where_the_account_can_write_inside_the_root()
    {
        let base = scratch_dir("programs-pyenv-machine-rows");
        let root = base.join("tree").join(".pyenv");
        let below = root.join("versions").join("3.14");
        let beside = base.join("tree").join("beside");
        std::fs::create_dir_all(&below).unwrap();
        std::fs::create_dir_all(&beside).unwrap();
        let shims = root.join("shims");
        std::fs::create_dir_all(&shims).unwrap();
        let out = Rows::new(kept_out(&[]));
        let only_mine = |path: &Path| path.file_name().is_some_and(|name| name == "mine");
        let searched = |rows: &[PathBuf], writes: fn(&Path) -> bool| {
            is_searched_with(&shims, &out, &Rows::new(rows.to_vec()), &[], writes)
        };
        let nothing = |_: &Path| false;

        // A row below the root.
        let inside = [below.clone()];
        assert!(
            searched(&inside, nothing),
            "a machine row below the root that the account cannot write left the shims out"
        );
        std::fs::write(below.join("mine"), "").unwrap();
        assert!(
            !searched(&inside, only_mine),
            "a writable entry in a machine row below the root was missed"
        );
        std::fs::remove_file(below.join("mine")).unwrap();

        // A row that encloses the root.
        let tree = [base.join("tree")];
        std::fs::write(beside.join("mine"), "").unwrap();
        assert!(
            searched(&tree, only_mine),
            "a writable entry beside the root, in the enclosing row, left the shims out"
        );
        std::fs::write(below.join("mine"), "").unwrap();
        assert!(
            !searched(&tree, only_mine),
            "a writable entry inside the root, under an enclosing machine row, was missed"
        );
        std::fs::remove_file(below.join("mine")).unwrap();
        assert!(
            searched(&tree, nothing),
            "an enclosing machine row the account cannot write left the shims out"
        );

        // A row recorded for the stage counts whole.
        let recorded = Rows::new(kept_out(std::slice::from_ref(&below)));
        assert!(
            !is_searched_with(&shims, &recorded, &Rows::new(Vec::new()), &[], nothing),
            "a row recorded for the stage below the root was not counted"
        );
    }

    /// SANDBOX-30, PATH-003, PATH-004. The regression it rejects: walking a root that is a link, when
    /// it lies inside a row held where the account can write, as the link and not as the directory it
    /// leads to, so a writable entry below the target is not found and the `shims` directory stays
    /// searched. The `PATH` entry is written through the link `home/.pyenv`, which is the root by its
    /// name, and the directory it leads to is inside the enclosing row and is not called `.pyenv`, so
    /// the resolved spelling is not recognised as a pyenv root on its own. The account can write only
    /// the file called `mine`, below the target. The controls are the same tree with no writable
    /// entry, which stays searched, and an entry in a directory the account can write beside the
    /// target. Where the volume holds a name that is not text, the target is called by one, and a
    /// directory called by its lossy rendering holds a writable entry that must not count.
    #[cfg(unix)]
    #[test]
    fn a_pyenv_root_that_is_a_link_into_a_machine_row_is_walked_where_it_leads() {
        #[cfg(target_os = "linux")]
        use std::os::unix::ffi::OsStrExt;
        let base = scratch_dir("programs-pyenv-linked-root-in-a-row");
        #[cfg(target_os = "linux")]
        let names = [
            OsStr::new("python-versions"),
            OsStr::from_bytes(b"python-versions-\xff"),
        ];
        #[cfg(not(target_os = "linux"))]
        let names = [OsStr::new("python-versions")];

        for (case, name) in names.into_iter().enumerate() {
            let tree = base.join(format!("case-{case}")).join("tree");
            let target = tree.join("data").join(name);
            let versions = target.join("versions").join("3.14");
            // A volume that holds only text names refuses the second name. Only that refusal skips
            // the case, so another error still fails the test.
            #[cfg(target_os = "linux")]
            if let Err(refused) = std::fs::create_dir_all(&versions) {
                assert!(
                    name.to_str().is_none()
                        && matches!(refused.raw_os_error(), Some(libc::EILSEQ | libc::EINVAL)),
                    "{name:?}: {refused}"
                );
                eprintln!("{name:?}: the volume refuses a name that is not text, skipped");
                continue;
            }
            #[cfg(not(target_os = "linux"))]
            std::fs::create_dir_all(&versions).unwrap();
            std::fs::create_dir_all(target.join("shims")).unwrap();
            let beside = tree.join("beside");
            std::fs::create_dir_all(&beside).unwrap();
            let home = base.join(format!("case-{case}")).join("home");
            std::fs::create_dir_all(&home).unwrap();
            std::os::unix::fs::symlink(&target, home.join(".pyenv")).unwrap();
            let shims = home.join(".pyenv").join("shims");
            let out = Rows::new(kept_out(&[]));
            let held = Rows::new(vec![tree.clone()]);
            let only_mine = |path: &Path| path.file_name().is_some_and(|name| name == "mine");
            let searched =
                |writes: fn(&Path) -> bool| is_searched_with(&shims, &out, &held, &[], writes);

            // The directory called by the lossy rendering of the target's name holds a writable
            // entry and is not the root.
            if name.to_str().is_none() {
                let lookalike = tree.join("data").join(name.to_string_lossy().as_ref());
                let held_below = lookalike.join("versions").join("3.14");
                std::fs::create_dir_all(&held_below).unwrap();
                std::fs::write(held_below.join("mine"), "").unwrap();
            }

            assert!(
                searched(only_mine),
                "{name:?}: no entry the account can write in the root: the shims were left out"
            );
            std::fs::write(beside.join("mine"), "").unwrap();
            assert!(
                searched(only_mine),
                "{name:?}: a writable entry beside the target, outside the root, left the shims out"
            );
            std::fs::write(versions.join("mine"), "").unwrap();
            assert!(
                !searched(only_mine),
                "{name:?}: a writable entry below the root the link leads to was missed"
            );
        }
    }

    /// SANDBOX-30, CMP-001. The regression it rejects: walking the directory a root leads to because
    /// the link is written inside a row held where the account can write, though the directory it
    /// leads to is in no row. The link `home/.pyenv` is inside the row `home` and leads to a root
    /// outside it, which holds an entry the account can write. A stage may write nothing there, so
    /// the `shims` directory stays searched. The control is the same link leading into the row, which
    /// is left out.
    #[cfg(unix)]
    #[test]
    fn a_pyenv_root_that_is_a_link_out_of_a_machine_row_is_not_walked_where_it_leads() {
        let base = scratch_dir("programs-pyenv-linked-root-out-of-a-row");
        let home = base.join("home");
        let outside_root = base.join("elsewhere").join("python-versions");
        let inside_root = home.join("python-versions");
        for root in [&outside_root, &inside_root] {
            std::fs::create_dir_all(root.join("versions").join("3.14")).unwrap();
            std::fs::create_dir_all(root.join("shims")).unwrap();
            std::fs::write(root.join("versions").join("3.14").join("mine"), "").unwrap();
        }
        let out = Rows::new(kept_out(&[]));
        let held = Rows::new(vec![home.clone()]);
        let only_mine = |path: &Path| path.file_name().is_some_and(|name| name == "mine");
        let searched = |entry: &Path| is_searched_with(entry, &out, &held, &[], only_mine);
        let shims = home.join(".pyenv").join("shims");

        std::os::unix::fs::symlink(&outside_root, home.join(".pyenv")).unwrap();
        assert!(
            searched(&shims),
            "a writable entry in a root outside every row left the shims out"
        );
        std::fs::remove_file(home.join(".pyenv")).unwrap();
        std::os::unix::fs::symlink(&inside_root, home.join(".pyenv")).unwrap();
        assert!(
            !searched(&shims),
            "a writable entry in a root inside the row was missed"
        );
    }

    /// SANDBOX-30. The regression it rejects: the exclusion of a pyenv `shims` directory reaching
    /// the judgment of an absolute value, so `may_be_run` refuses a program or a file in it only
    /// because the root holds a row somewhere else. A value is asked whether it lies inside a row, as
    /// for any other directory. The control is the lookup, which does not find a shim of the same
    /// root by its name.
    #[cfg(unix)]
    #[test]
    fn an_absolute_value_in_a_pyenv_shims_directory_is_judged_by_where_it_lies_and_not_by_the_root()
    {
        let base = scratch_dir("programs-pyenv-absolute-value");
        let root = base.join("tree").join(".pyenv");
        let row = root.join("versions").join("3.14").join("bin");
        std::fs::create_dir_all(&row).unwrap();
        let shim = executable(&root.join("shims"), "git");
        let behind = executable(&scratch_dir("programs-pyenv-absolute-value-behind"), "git");
        let judge = Judge::given(std::slice::from_ref(&row), &[]);

        assert!(may_be_run(Names::Program, &shim, &judge));
        assert!(may_be_run(Names::File, &shim, &judge));
        assert!(!may_be_run(Names::Program, &row, &judge));
        let path = path_of(&[shim.parent().unwrap(), behind.parent().unwrap()]);
        assert_eq!(
            find_in_with(OsStr::new("git"), &path, std::slice::from_ref(&row), &[]),
            Some(behind),
            "the lookup found a shim in a root that holds a row"
        );
    }

    /// SANDBOX-30, TS-004. The regression it rejects: the roots a process names reaching the check
    /// by a path the tests do not take, so `is_searched` passes neither `PYENV_ROOT` nor `HOME` to
    /// it and only a directory called `.pyenv` is recognised. The test binary runs again with the
    /// variables set, and the lookup and the `PATH` a started program inherits are asked about a
    /// root with another name: named by `PYENV_ROOT`, and reached by the `.pyenv` in `HOME`, which
    /// is a link to it. The controls are `PYENV_ROOT` naming another directory with a `HOME` that has
    /// no `.pyenv`, and neither variable, which leave the shim found.
    #[cfg(unix)]
    #[test]
    fn the_lookup_and_the_inherited_path_read_the_pyenv_root_from_the_environment() {
        const TEST: &str = "programs::tests::the_lookup_and_the_inherited_path_read_the_pyenv_root_from_the_environment";
        const SHIMS: &str = "BRAVEBOT_TEST_PYENV_ENV_SHIMS";
        const ROW: &str = "BRAVEBOT_TEST_PYENV_ENV_ROW";
        const BEHIND: &str = "BRAVEBOT_TEST_PYENV_ENV_BEHIND";
        const EXPECT: &str = "BRAVEBOT_TEST_PYENV_ENV_EXPECT";
        const MARK: &str = "BRAVEBOT_TEST_PYENV_ENV_MARK";

        if let Some(expect) = std::env::var_os(EXPECT) {
            let var = |name: &str| PathBuf::from(std::env::var_os(name).unwrap());
            let (shims, row, behind) = (var(SHIMS), var(ROW), var(BEHIND));
            std::fs::write(var(MARK), "").unwrap();
            let path = path_of(&[&shims, &behind]);
            let rows = std::slice::from_ref(&row);
            let (found, inherited) = if expect == "left-out" {
                (behind.join("git"), behind.clone().into_os_string())
            } else {
                (shims.join("git"), path.clone())
            };
            assert_eq!(
                find_in_with(OsStr::new("git"), &path, rows, &[]),
                Some(found),
                "{expect:?}: the lookup"
            );
            assert_eq!(
                searched_path(&path, rows, &[]),
                Some(inherited),
                "{expect:?}: the inherited PATH"
            );
            return;
        }

        let base = scratch_dir("programs-pyenv-environment");
        let root = base.join("moved");
        let row = root.join("versions").join("3.14").join("bin");
        std::fs::create_dir_all(&row).unwrap();
        let shim = executable(&root.join("shims"), "git");
        let shims = shim.parent().unwrap().to_path_buf();
        let behind = executable(&scratch_dir("programs-pyenv-environment-behind"), "git");
        let linked_home = base.join("home");
        std::fs::create_dir_all(&linked_home).unwrap();
        std::os::unix::fs::symlink(&root, linked_home.join(".pyenv")).unwrap();
        let bare_home = base.join("bare-home");
        std::fs::create_dir_all(&bare_home).unwrap();
        let other = base.join("other");
        std::fs::create_dir_all(&other).unwrap();

        let run = |case: &str, expect: &str, pyenv_root: Option<&Path>, home: Option<&Path>| {
            let mark = base.join(format!("ran-{case}"));
            let mut child = start(
                &Resolved::own_executable().unwrap(),
                Inherits::All,
                SearchPath::Inherited,
                CodeSelectors::Kept,
            );
            child
                .args(["--exact", TEST, "--test-threads=1", "--nocapture"])
                .env(SHIMS, &shims)
                .env(ROW, &row)
                .env(BEHIND, behind.parent().unwrap())
                .env(EXPECT, expect)
                .env(MARK, &mark)
                .env_remove("PYENV_ROOT")
                .env_remove("BRAVEBOT_HOME")
                .env_remove("HOME");
            if let Some(pyenv_root) = pyenv_root {
                child.env("PYENV_ROOT", pyenv_root);
            }
            if let Some(home) = home {
                child.env("HOME", home);
            }
            let output = output_within(&mut child, std::time::Duration::from_secs(120));
            assert!(
                output.is_some(),
                "{case}: the child test did not end within 120 seconds"
            );
            let output = output.unwrap();
            assert!(mark.exists(), "{case}: the child did not run the test");
            assert!(
                output.status.success(),
                "{case}: {}{}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            );
        };

        run("variable", "left-out", Some(&root), None);
        run("home", "left-out", None, Some(&linked_home));
        run("other", "kept", Some(&other), Some(&bare_home));
        run("neither", "kept", None, None);
    }

    /// SANDBOX-30: a caller searching a `PATH` of its own gets the rows a stage given the whole
    /// machine may write left out too, so a stage that replaced a program in a Homebrew prefix the
    /// account owns has not chosen what bravebot starts. The program behind it is the one found,
    /// which tells this apart from a lookup that finds nothing.
    #[cfg(unix)]
    #[test]
    fn a_search_of_a_given_path_leaves_out_a_row_held_where_the_account_can_write() {
        let prefix = scratch_dir("programs-on-path-held");
        let planted = executable(&prefix.join("bin"), "bravebot-held-probe");
        let installed = executable(
            &scratch_dir("programs-on-path-behind"),
            "bravebot-held-probe",
        );
        keep_out_where_writable(&prefix);
        let path = path_of(&[planted.parent().unwrap(), installed.parent().unwrap()]);

        assert_eq!(
            find_on(OsStr::new("bravebot-held-probe"), &path),
            Some(installed)
        );
    }

    /// SANDBOX-30: a caller's own `PATH` is searched with the same rule as the process's, so a
    /// program the account made read-only under a row a stage holds is left out of it too, and the
    /// program behind it is found.
    #[cfg(unix)]
    #[test]
    fn a_search_of_a_given_path_leaves_out_a_read_only_program_the_account_owns_in_a_held_row() {
        let row = scratch_dir("programs-on-path-read-only");
        let held = row.join("held");
        let bin = held.join("bin");
        let tool = executable(&bin, "bravebot-held-read-only-probe");
        let installed = executable(
            &scratch_dir("programs-on-path-read-only-behind"),
            "bravebot-held-read-only-probe",
        );
        let _restore = ReadOnly::new(&[&tool, &bin, &held]);
        keep_out_where_writable(&row);

        assert_eq!(
            find_on(
                OsStr::new("bravebot-held-read-only-probe"),
                &path_of(&[&bin, installed.parent().unwrap()])
            ),
            Some(installed)
        );
    }

    /// SANDBOX-30: the `PATH` a started program looks its own names up in holds the entries the
    /// lookup searches, in the order written, and no entry the lookup leaves out. A probe program
    /// in every entry ties the two together: the lookup finds it in an entry exactly when that entry
    /// is kept, so neither side can change which entries it leaves out without the other.
    #[cfg(unix)]
    #[test]
    fn a_started_programs_path_holds_exactly_the_entries_the_lookup_searches() {
        let parent = scratch_dir("programs-restrict");
        let session = parent.join("work");
        let held = parent.join("held");
        // nosemgrep: rust.lang.security.temp-dir.temp-dir
        let shared = std::env::temp_dir();
        let temporary = shared.join(format!("bravebot-programs-restrict-{}", std::process::id()));
        let elsewhere = scratch_dir("programs-restrict-elsewhere");
        let linked = elsewhere.join("bin");
        std::fs::create_dir_all(session.join("bin")).unwrap();
        std::os::unix::fs::symlink(session.join("bin"), &linked).unwrap();
        let relative_probe = scratch_dir("programs-restrict-relative");
        executable(&relative_probe, "bravebot-restrict-probe");
        // Tests run from the crate's directory, so the entry is relative to that.
        let relative = crate::testutil::relative_to_the_crate(&relative_probe);
        assert!(
            relative.join("bravebot-restrict-probe").exists(),
            "the relative entry reaches the probe, so only the rule leaves it out"
        );

        // (the entry, whether the lookup searches it, why)
        let entries: Vec<(PathBuf, bool, &str)> = vec![
            (
                session.join(".venv/bin"),
                false,
                "a directory a stage may write",
            ),
            (
                parent.join("work-tools"),
                true,
                "a sibling that shares a name prefix",
            ),
            (relative.clone(), false, "a relative entry"),
            (PathBuf::new(), false, "an empty entry"),
            (temporary.clone(), false, "the system temporary directory"),
            (linked, false, "a link into a directory a stage may write"),
            (
                held.join("bin"),
                false,
                "a row held where the account can write",
            ),
            (parent.join("tools"), true, "a directory outside every one"),
        ];
        for (entry, _, _) in entries.iter().filter(|(entry, _, _)| entry.is_absolute()) {
            executable(entry, "bravebot-restrict-probe");
        }

        let all = std::env::join_paths(entries.iter().map(|(entry, _, _)| entry)).unwrap();
        let writable = std::slice::from_ref(&session);
        let held_row = std::slice::from_ref(&held);
        let kept: Vec<&PathBuf> = entries
            .iter()
            .filter(|(_, searched, _)| *searched)
            .map(|(entry, _, _)| entry)
            .collect();

        let path_kept = searched_path(&all, writable, held_row);
        let mut command = Command::new("true");
        restrict_path_with(&mut command, &all, writable, held_row);
        let set: Vec<_> = command
            .get_envs()
            .filter(|(key, _)| *key == OsStr::new("PATH"))
            .collect();
        let found: Vec<_> = entries
            .iter()
            .filter(|(entry, _, _)| !entry.as_os_str().is_empty())
            .map(|(entry, searched, why)| {
                let probe = find_in_with(
                    OsStr::new("bravebot-restrict-probe"),
                    &path_of(&[entry]),
                    writable,
                    held_row,
                );
                (probe.is_some() == *searched, *why)
            })
            .collect();
        let _ = std::fs::remove_dir_all(&temporary);

        let expected = std::env::join_paths(kept).unwrap();
        assert_eq!(path_kept.as_deref(), Some(expected.as_os_str()));
        assert_eq!(set, [(OsStr::new("PATH"), Some(expected.as_os_str()))]);
        for (agrees, why) in found {
            assert!(
                agrees,
                "the lookup and the started program's PATH differ on {why}"
            );
        }
    }

    /// SANDBOX-30: an entry that is not UTF-8 is compared and carried as the bytes it has. A `PATH`
    /// built from a lossy rendering would merge `w\xff`, which a stage may write, with `w\xfe`, which
    /// it may not, and hand the started program `w\u{FFFD}`, a directory that is neither. No file is
    /// made: the names are only compared, and APFS refuses them as file names in any case.
    #[cfg(target_os = "linux")]
    #[test]
    fn a_started_programs_path_carries_an_entry_that_is_not_utf8_as_its_bytes() {
        use std::os::unix::ffi::OsStrExt;
        let parent = scratch_dir("programs-restrict-bytes");
        let writable = parent.join(OsStr::from_bytes(b"w\xff"));
        let lookalike = parent.join(OsStr::from_bytes(b"w\xfe"));
        let path = path_of(&[&writable.join("bin"), &lookalike]);

        assert_eq!(
            searched_path(&path, std::slice::from_ref(&writable), &[]),
            Some(lookalike.into_os_string())
        );
    }

    /// SANDBOX-30: with no entry left the started program gets no `PATH`. An empty one is read as
    /// the current directory by `execvp`, which for a session is a directory it writes.
    #[test]
    fn a_started_program_with_no_searched_entry_is_given_no_path_at_all() {
        let session = scratch_dir("programs-restrict-none");
        let path = path_of(&[&session.join("venv").join("bin")]);

        let mut command = Command::new("true");
        restrict_path_with(&mut command, &path, std::slice::from_ref(&session), &[]);

        let set: Vec<_> = command
            .get_envs()
            .filter(|(key, _)| *key == OsStr::new("PATH"))
            .collect();
        assert_eq!(
            set,
            [(OsStr::new("PATH"), None)],
            "the PATH was left alone or set to a value instead of being removed"
        );
    }

    /// The other spellings of `directory` that the volume under it opens as the same directory:
    /// macOS's second absolute name for a directory on its data volume, and the last name in capitals
    /// where the volume opens names without regard to case. Empty on a volume that opens neither,
    /// such as ext4 without `casefold`, where there is nothing to test.
    #[cfg(unix)]
    fn other_spellings(directory: &Path) -> Vec<PathBuf> {
        let mut candidates = Vec::new();
        if let Ok(below_root) = directory.strip_prefix("/") {
            candidates.push(Path::new("/System/Volumes/Data").join(below_root));
        }
        if let Some(name) = directory.file_name().and_then(OsStr::to_str) {
            candidates.push(directory.with_file_name(name.to_uppercase()));
        }
        let reached = identity_of(directory);
        candidates
            .into_iter()
            .filter(|spelling| {
                spelling != directory && reached.is_some() && identity_of(spelling) == reached
            })
            .collect()
    }

    /// A directory a stage may write with an `aws` in its `bin`, the other spellings of it the
    /// volume opens, and an `aws` installed in a directory nothing leaves out.
    #[cfg(unix)]
    fn planted_beside_an_installed(name: &str) -> (PathBuf, Vec<PathBuf>, PathBuf) {
        let session = scratch_dir(&format!("programs-{name}-session"));
        executable(&session.join("bin"), "aws");
        let installed = executable(&scratch_dir(&format!("programs-{name}-system")), "aws");
        let spellings = other_spellings(&session);
        if spellings.is_empty() {
            eprintln!("{name}: the volume holds every spelling of the directory apart, skipped");
        }
        (session, spellings, installed)
    }

    /// SANDBOX-30: a `PATH` entry the volume opens as a directory a stage may write is not
    /// searched, however it is spelled. Where the volume returns the spelling it was given, the
    /// names differ and the entry is the directory, so a stage's `aws` there would be the one
    /// started. The installed `aws` behind it is the one found, which tells this apart from a lookup
    /// that leaves out every entry.
    #[cfg(unix)]
    #[test]
    fn a_path_entry_the_volume_opens_as_a_directory_a_stage_may_write_is_not_searched() {
        let (session, spellings, installed) = planted_beside_an_installed("spelling-entry");

        for spelling in &spellings {
            let path = path_of(&[&spelling.join("bin"), installed.parent().unwrap()]);

            assert_eq!(
                find_in(OsStr::new("aws"), &path, std::slice::from_ref(&session)),
                Some(installed.clone()),
                "the entry spelled {spelling:?} was searched"
            );
        }
    }

    /// SANDBOX-30: the `PATH` a started program looks its own names up in leaves out the same
    /// entry, since the editor, a hook and the suite's unconfined programs are given it through
    /// [`restrict_path`] and an `env` shebang searches it.
    #[cfg(unix)]
    #[test]
    fn a_started_programs_path_leaves_out_an_entry_the_volume_opens_as_a_writable_directory() {
        let (session, spellings, installed) = planted_beside_an_installed("spelling-restrict");
        let safe = installed.parent().unwrap();

        for spelling in &spellings {
            let path = path_of(&[&spelling.join("bin"), safe]);

            assert_eq!(
                searched_path(&path, std::slice::from_ref(&session), &[]).as_deref(),
                Some(safe.as_os_str()),
                "the entry spelled {spelling:?} was kept"
            );
        }
    }

    /// SANDBOX-30: a row a stage holds where the account can write is judged the same way, so a
    /// stage given the whole machine has not chosen the `aws` in a directory the account owns by
    /// spelling its path another way.
    #[cfg(unix)]
    #[test]
    fn a_program_the_volume_opens_in_a_row_held_where_the_account_can_write_is_not_found() {
        let (session, spellings, installed) = planted_beside_an_installed("spelling-held");

        for spelling in &spellings {
            let path = path_of(&[&spelling.join("bin"), installed.parent().unwrap()]);

            assert_eq!(
                find_in_with(
                    OsStr::new("aws"),
                    &path,
                    &[],
                    std::slice::from_ref(&session)
                ),
                Some(installed.clone()),
                "the entry spelled {spelling:?} was searched"
            );
        }
    }

    /// SANDBOX-30: the `PATH` a started program is given leaves out an entry that links into another
    /// spelling of a writable directory, as it does one that links into the directory under its
    /// recorded name. Neither the entry nor a directory above it is the recorded directory, and the
    /// directory it resolves to is, so only the ancestors of the resolved path show it. Nothing
    /// resolves a file in the entry here, as a lookup does, so no later check covers it.
    #[cfg(unix)]
    #[test]
    fn a_started_programs_path_leaves_out_a_link_into_another_spelling_of_a_writable_directory() {
        let (session, spellings, installed) = planted_beside_an_installed("spelling-entry-link");
        let safe = installed.parent().unwrap();

        for (index, spelling) in spellings.iter().enumerate() {
            let entry = scratch_dir(&format!("programs-spelling-entry-link-{index}")).join("bin");
            std::os::unix::fs::symlink(spelling.join("bin"), &entry).unwrap();
            let path = path_of(&[&entry, safe]);

            assert_eq!(
                searched_path(&path, std::slice::from_ref(&session), &[]).as_deref(),
                Some(safe.as_os_str()),
                "the entry linked to {spelling:?} was kept"
            );
        }
    }

    /// SANDBOX-30: a file in a searched directory that links into another spelling of a writable
    /// directory is the writable file. The entry is not the directory, so only the check on the
    /// file the lookup resolves to can leave it out.
    #[cfg(unix)]
    #[test]
    fn a_link_in_a_safe_directory_to_a_program_under_another_spelling_is_not_found() {
        let (session, spellings, installed) = planted_beside_an_installed("spelling-file-link");

        for (index, spelling) in spellings.iter().enumerate() {
            let safe = scratch_dir(&format!("programs-spelling-file-link-{index}"));
            std::os::unix::fs::symlink(spelling.join("bin").join("aws"), safe.join("aws")).unwrap();
            let path = path_of(&[&safe, installed.parent().unwrap()]);

            assert_eq!(
                find_in(OsStr::new("aws"), &path, std::slice::from_ref(&session)),
                Some(installed.clone()),
                "the link to {spelling:?} was found"
            );
        }
    }

    /// SANDBOX-30: which spellings a volume opens as one directory is the volume's answer, so the
    /// comparison is also driven with a made one in which `/mnt/mirror/work` is a second name for
    /// `/vol/Project`, which no volume need hold files to show. A path is within a recorded
    /// directory when it, or a directory above it, is that directory, and not when it is above it,
    /// beside it or elsewhere.
    #[cfg(unix)]
    #[test]
    fn a_path_is_within_a_directory_a_volume_opens_under_another_name() {
        let volume = |path: &Path| -> Option<Identity> {
            match path.to_str()? {
                "/vol" => Some((1, 2)),
                "/vol/Project" | "/mnt/mirror/work" => Some((1, 10)),
                "/vol/Project/bin" | "/mnt/mirror/work/bin" => Some((1, 11)),
                "/vol/Project-tools" => Some((1, 12)),
                "/mnt/mirror" => Some((1, 20)),
                _ => None,
            }
        };
        let rows = Rows::identified_by(vec![PathBuf::from("/vol/Project")], volume);

        for (path, within, why) in [
            ("/vol/Project/bin", true, "the name it was recorded under"),
            (
                "/mnt/mirror/work",
                true,
                "another name for the directory itself",
            ),
            (
                "/mnt/mirror/work/bin",
                true,
                "another name for a directory below it",
            ),
            (
                "/mnt/mirror/work/bin/aws",
                true,
                "a file below the other name, which the volume does not list",
            ),
            (
                "/vol/Project-tools",
                false,
                "a sibling that shares a name prefix",
            ),
            ("/vol", false, "the directory above it"),
            ("/mnt/mirror", false, "the directory above the other name"),
            ("/vol/other/bin", false, "a directory nothing recorded"),
        ] {
            assert_eq!(within_any(Path::new(path), &rows), within, "{path}: {why}");
        }
    }

    /// SANDBOX-30: a recorded directory that no longer exists has no identity, and is still left
    /// out under the name it was recorded under, which is the only thing to compare it by.
    #[test]
    fn a_recorded_directory_that_does_not_exist_is_still_compared_by_name() {
        let rows = Rows::identified_by(vec![PathBuf::from("/vol/gone")], |_| None);

        assert!(within_any(Path::new("/vol/gone/bin"), &rows));
        assert!(!within_any(Path::new("/vol/gone-tools/bin"), &rows));
    }

    /// SANDBOX-30: an entry that does not exist yet, below a link into a directory a stage may
    /// write, is left out of the `PATH` a started program is given, as one that exists is. The stage
    /// can make the directory, and the entry is then one it wrote. The link leads into a
    /// subdirectory of the recorded one, so the recorded directory is not among the entry's own
    /// ancestors, and the entry has no resolved form until its existing part is resolved. No volume
    /// that opens two spellings is needed, so this runs wherever there are links.
    #[cfg(unix)]
    #[test]
    fn a_started_programs_path_leaves_out_an_entry_not_yet_made_below_a_link_into_a_writable_directory()
     {
        let session = scratch_dir("programs-below-link-session");
        let deeper = session.join("tools");
        std::fs::create_dir_all(&deeper).unwrap();
        let safe = scratch_dir("programs-below-link-safe");
        let link = scratch_dir("programs-below-link-elsewhere").join("link");
        std::os::unix::fs::symlink(&deeper, &link).unwrap();
        let entry = link.join("bin");
        assert!(
            !entry.exists(),
            "the entry exists, so it has a resolved form"
        );

        assert_eq!(
            searched_path(
                &path_of(&[&entry, &safe]),
                std::slice::from_ref(&session),
                &[]
            )
            .as_deref(),
            Some(safe.as_os_str())
        );
    }

    /// SANDBOX-30: a directory whose name is not text is judged by what it is, and the directory
    /// named by its lossy rendering is another one ([PATH-003]). Each entry is below a link to one
    /// of them and does not exist, so it is judged by the directory its link leads to. A comparison
    /// that keyed a directory by a lossy rendering of its name would leave out both.
    ///
    /// [PATH-003]: ../../../docs/best-practices/paths.md
    #[cfg(target_os = "linux")]
    #[test]
    fn a_directory_that_is_not_text_is_judged_by_what_it_is_and_not_by_its_lossy_lookalike() {
        use std::os::unix::ffi::OsStrExt;
        let parent = scratch_dir("programs-bytes-identity");
        let writable = parent.join(OsStr::from_bytes(b"w\xff"));
        let lookalike = parent.join("w\u{FFFD}");
        std::fs::create_dir_all(&writable).unwrap();
        std::fs::create_dir_all(&lookalike).unwrap();
        let (to_writable, to_lookalike) = (parent.join("to-writable"), parent.join("to-lookalike"));
        std::os::unix::fs::symlink(&writable, &to_writable).unwrap();
        std::os::unix::fs::symlink(&lookalike, &to_lookalike).unwrap();
        let kept = to_lookalike.join("bin");

        assert_eq!(
            searched_path(
                &path_of(&[&to_writable.join("bin"), &kept]),
                std::slice::from_ref(&writable),
                &[]
            ),
            Some(kept.into_os_string())
        );
    }

    /// SANDBOX-30: a variable that names a file is kept only when the value is an absolute path to
    /// a regular file outside every row, so a directory, a path that does not exist and a link into
    /// a row are taken off. The regression it rejects is the check `Names::Directory` has, which
    /// keeps a directory where a file is wanted.
    #[cfg(unix)]
    #[test]
    fn a_file_that_names_code_must_exist_as_a_file_outside_every_directory_a_stage_may_write() {
        let parent = scratch_dir("programs-names-file");
        let (row, safe) = (parent.join("row"), parent.join("safe"));
        std::fs::create_dir_all(&row).unwrap();
        std::fs::create_dir_all(&safe).unwrap();
        let (planted, genuine) = (row.join("planted"), safe.join("genuine"));
        std::fs::write(&planted, "").unwrap();
        std::fs::write(&genuine, "").unwrap();
        let link = safe.join("link");
        std::os::unix::fs::symlink(&planted, &link).unwrap();
        let rows = std::slice::from_ref(&row);
        let outside = |file: &Path| outside_stage_writable_with(file, rows, &[]);

        assert!(may_be_run(Names::File, &genuine, &outside));
        assert!(!may_be_run(Names::File, &planted, &outside));
        assert!(!may_be_run(Names::File, &link, &outside));
        assert!(!may_be_run(Names::File, &safe, &outside));
        assert!(!may_be_run(Names::File, &safe.join("absent"), &outside));
        assert!(!may_be_run(Names::File, Path::new("genuine"), &outside));
        // A directory is what `Names::Directory` wants, and a bare name is a program's.
        assert!(may_be_run(Names::Directory, &safe, &outside));
        assert!(!may_be_run(Names::Directory, &row, &outside));
        assert!(may_be_run(Names::Program, Path::new("xdg-open"), &outside));
        assert!(!may_be_run(Names::File, Path::new("xdg-open"), &outside));
        assert!(!may_be_run(Names::Directory, Path::new("safe"), &outside));
    }

    /// SANDBOX-30. The regression it rejects: judging a directory only by whether it lies inside a
    /// row, so `PYTHONHOME` or a `PYTHONPATH` entry that holds a directory a stage may write is
    /// kept and the program reads what the stage wrote below it. Each row is the directory itself,
    /// directly below it, several levels below it, and below it under a link's spelling. The
    /// controls are a row beside the directory, one whose name begins with the directory's name
    /// (which a comparison of text would take for a row inside it) and a row at the directory's
    /// parent.
    #[cfg(unix)]
    #[test]
    fn a_directory_that_holds_a_directory_a_stage_may_write_is_not_kept() {
        let parent = scratch_dir("programs-holds-row");
        let directory = parent.join("pyhome");
        let deep = directory
            .join("lib")
            .join("python3.14")
            .join("site-packages");
        std::fs::create_dir_all(&deep).unwrap();
        let alias = parent.join("alias");
        std::os::unix::fs::symlink(&directory, &alias).unwrap();
        let beside = parent.join("beside");
        let same_prefix = parent.join("pyhome-extra");
        std::fs::create_dir_all(&beside).unwrap();
        std::fs::create_dir_all(&same_prefix).unwrap();
        let list = std::env::join_paths([&beside, &directory]).unwrap();

        for held in [
            directory.clone(),
            directory.join("lib"),
            deep.clone(),
            alias.join("lib"),
        ] {
            let judge = Judge::given(std::slice::from_ref(&held), &[]);
            assert!(
                !may_be_run(Names::Directory, &directory, &judge),
                "a directory holding {} was kept",
                held.display()
            );
            assert!(
                !may_be_run(Names::Directory, &alias, &judge),
                "a link to a directory holding {} was kept",
                held.display()
            );
            assert!(
                !may_be_run(Names::Directories, Path::new(&list), &judge),
                "a list with an entry holding {} was kept",
                held.display()
            );
        }
        // Controls: a row beside the directory, one named with the directory's name as a prefix,
        // and one the directory lies inside. Only the last refuses it.
        for held in [&beside, &same_prefix] {
            let judge = Judge::given(std::slice::from_ref(held), &[]);
            assert!(
                may_be_run(Names::Directory, &directory, &judge),
                "a row at {} refused the directory",
                held.display()
            );
        }
        let judge = Judge::given(std::slice::from_ref(&parent), &[]);
        assert!(!may_be_run(Names::Directory, &directory, &judge));
        let judge = Judge::given(std::slice::from_ref(&same_prefix), &[]);
        assert!(may_be_run(Names::Directories, Path::new(&list), &judge));
        let judge = Judge::given(std::slice::from_ref(&beside), &[]);
        assert!(!may_be_run(Names::Directories, Path::new(&list), &judge));
    }

    /// SANDBOX-30. The regression it rejects: the second question asked of every directory a
    /// start names, so `HOME` or `APPDATA`, which holds the directory a session was opened on as a
    /// matter of course, is taken off every `aws` and opener start. A base kind passes while a
    /// row lies inside it, and fails when it is a row or lies inside one. A file and a program are
    /// asked the first question only.
    #[cfg(unix)]
    #[test]
    fn an_account_directory_that_holds_the_session_directory_is_kept() {
        let parent = scratch_dir("programs-home-holds-row");
        let home = parent.join("home");
        let session = home.join("work");
        let program = executable(&session, "tool");
        std::fs::create_dir_all(&session).unwrap();
        let judge = Judge::given(std::slice::from_ref(&session), &[]);

        assert!(may_be_run(Names::Home, &home, &judge));
        assert!(!may_be_run(Names::Home, &session, &judge));
        assert!(!may_be_run(Names::Home, &session.join("nested"), &judge));
        assert!(!may_be_run(Names::Home, Path::new("home"), &judge));
        assert!(!may_be_run(Names::Directory, &home, &judge));
        assert!(!may_be_run(Names::File, &program, &judge));
        let elsewhere = Judge::given(std::slice::from_ref(&parent.join("other")), &[]);
        assert!(may_be_run(Names::File, &program, &elsewhere));
        assert!(may_be_run(Names::Program, &program, &elsewhere));
    }

    /// SANDBOX-30. The regression it rejects: the second question left out of one kind of variable
    /// in the generic table, so a name that is read as a directory or a list of them is kept when
    /// the directory it names holds a row. Every directory name and every list name in the table
    /// is tried with a row below the directory.
    #[cfg(unix)]
    #[test]
    fn every_generic_directory_name_is_removed_when_its_directory_holds_a_row() {
        let parent = scratch_dir("programs-table-holds-row");
        let directory = parent.join("root");
        let row = directory.join("lib").join("python3.14");
        std::fs::create_dir_all(&row).unwrap();
        let safe = scratch_dir("programs-table-holds-row-safe");

        let mut tried = 0;
        for (name, names) in CODE_SELECTORS {
            if !matches!(names, Names::Directory | Names::Directories) {
                continue;
            }
            tried += 1;
            assert!(
                checked(name, &directory, &row),
                "{name} holding a row was kept"
            );
            assert!(
                !checked(name, &safe, &row),
                "{name} outside every row was removed"
            );
        }
        assert!(tried >= 10, "the table holds {tried} directory names");
    }

    /// SANDBOX-30. The regression it rejects: a directory held where the account can write counted
    /// as a row wherever the directory above it is, so a directory such as `/usr` that holds a row
    /// that came with the whole machine is refused though the account can write none of it. A row
    /// of the account's own is a row wherever it is.
    #[cfg(unix)]
    #[test]
    fn a_row_held_where_the_account_can_write_counts_only_where_it_can() {
        let parent = scratch_dir("programs-holds-row-account");
        let directory = parent.join("tree");
        let own = directory.join("own");
        std::fs::create_dir_all(&own).unwrap();

        let judge = Judge::given(&[], std::slice::from_ref(&own));
        assert!(
            !judge.holds_no_row(&directory),
            "a row the account owns, inside the directory"
        );
        // The same row where the account can write nothing is a machine row, which does not count.
        // The permission answer is given, so the host's own directories and its temporary
        // directory do not decide this.
        let judge = Judge::given_where(&[], std::slice::from_ref(&own), |_| false);
        assert!(
            judge.holds_no_row(&directory),
            "a machine row the account cannot write was counted"
        );
        let judge = Judge::given_where(&[], std::slice::from_ref(&own), |_| true);
        assert!(!judge.holds_no_row(&directory));
    }

    /// SANDBOX-30. The regression it rejects: a row held where the account can write that counted
    /// by the answer for its root alone, so a directory that holds such a row was kept when the
    /// account cannot write the root but can write an entry inside it, as with `/usr` and a
    /// Homebrew prefix's `/usr/local`. The answer is given by name so the host's permissions do not
    /// decide it. The controls are a row with nothing writable in it, which does not count, and a
    /// row whose entries are too many to list, which does.
    #[cfg(unix)]
    #[test]
    fn a_row_held_where_the_account_can_write_counts_when_an_entry_inside_it_is_writable() {
        let parent = scratch_dir("programs-holds-row-entry");
        let directory = parent.join("tree");
        let machine = directory.join("machine");
        let deep = machine.join("one").join("two");
        std::fs::create_dir_all(&deep).unwrap();
        let rows = std::slice::from_ref(&machine);
        let only_mine = |path: &Path| path.file_name().is_some_and(|name| name == "mine");

        let judge = Judge::given_where(&[], rows, only_mine);
        assert!(
            judge.holds_no_row(&directory),
            "a row with nothing the account can write was counted"
        );
        std::fs::write(deep.join("mine"), "").unwrap();
        assert!(
            !judge.holds_no_row(&directory),
            "a writable entry two levels below an unwritable row root was missed"
        );
        std::fs::remove_file(deep.join("mine")).unwrap();
        assert!(
            judge.holds_no_row(&directory),
            "the control after the entry was removed"
        );
        assert!(
            a_part_of_a_row_may_be_written(&machine, |_| false, 1),
            "a row with more entries than the limit was taken to hold nothing writable"
        );
        assert!(!a_part_of_a_row_may_be_written(&machine, |_| false, 10));
    }

    /// SANDBOX-30. The regression it rejects: a row compared only with the spelling the directory
    /// resolves to, so a row recorded below a link to the directory, whose own last component leads
    /// outside it, is not found when the directory is named through the link.
    #[cfg(unix)]
    #[test]
    fn a_row_recorded_below_a_link_to_the_directory_is_inside_it_though_it_leads_elsewhere() {
        let parent = scratch_dir("programs-holds-row-linked");
        let directory = parent.join("pyhome");
        let elsewhere = parent.join("elsewhere");
        std::fs::create_dir_all(&directory).unwrap();
        std::fs::create_dir_all(&elsewhere).unwrap();
        let alias = parent.join("alias");
        std::os::unix::fs::symlink(&directory, &alias).unwrap();
        let row = alias.join("leaves");
        std::os::unix::fs::symlink(&elsewhere, &row).unwrap();

        let judge = Judge::given(std::slice::from_ref(&row), &[]);
        assert!(
            !judge.holds_no_row(&alias),
            "a row below the link, named through the link, was missed"
        );
        assert!(
            !judge.holds_no_row(&directory),
            "the same directory named by its own path was kept"
        );
        let beside = Judge::given(std::slice::from_ref(&elsewhere.join("other")), &[]);
        assert!(beside.holds_no_row(&alias));
    }

    /// SANDBOX-30, PATH-003. The regression it rejects: a row below a directory compared by a lossy
    /// rendering of its name, so a row inside the directory whose name is not text also refuses the
    /// directory whose name is that rendering.
    #[cfg(target_os = "linux")]
    #[test]
    fn a_row_below_a_directory_that_is_not_text_does_not_refuse_its_lossy_lookalike() {
        use std::os::unix::ffi::OsStrExt;
        let parent = scratch_dir("programs-holds-row-bytes");
        let bytes = parent.join(OsStr::from_bytes(b"d\xff"));
        let lookalike = parent.join("d\u{FFFD}");
        let row = bytes.join("row");
        std::fs::create_dir_all(&row).unwrap();
        std::fs::create_dir_all(&lookalike).unwrap();

        let judge = Judge::given(std::slice::from_ref(&row), &[]);
        assert!(!judge.holds_no_row(&bytes), "the directory holding the row");
        assert!(
            judge.holds_no_row(&lookalike),
            "the lossy lookalike was refused for a row it does not hold"
        );
    }

    /// SANDBOX-30: a variable that holds a list of directories is kept only when it has an entry
    /// and every entry passes as a directory, so one empty, relative, missing or stage-writable
    /// entry among good ones takes the whole value off, and a variable that holds options is never
    /// kept. The regressions it rejects are a check of the first or last entry only, a check of the
    /// whole value as one path, and a pass for an empty list or for options.
    #[cfg(unix)]
    #[test]
    fn a_list_of_directories_passes_only_when_every_entry_does_and_options_never_do() {
        let parent = scratch_dir("programs-names-directories");
        let (row, safe, other) = (
            parent.join("row"),
            parent.join("safe"),
            parent.join("other"),
        );
        for dir in [&row, &safe, &other] {
            std::fs::create_dir_all(dir).unwrap();
        }
        let rows = std::slice::from_ref(&row);
        let outside = |file: &Path| outside_stage_writable_with(file, rows, &[]);
        let list = |entries: &[&Path]| PathBuf::from(std::env::join_paths(entries).unwrap());

        assert!(may_be_run(Names::Directories, &list(&[&safe]), &outside));
        assert!(may_be_run(
            Names::Directories,
            &list(&[&safe, &other]),
            &outside
        ));
        assert!(!may_be_run(Names::Directories, &list(&[&row]), &outside));
        assert!(!may_be_run(
            Names::Directories,
            &list(&[&safe, &row]),
            &outside
        ));
        assert!(!may_be_run(
            Names::Directories,
            &list(&[&row, &safe]),
            &outside
        ));
        assert!(!may_be_run(
            Names::Directories,
            &list(&[&safe, Path::new("")]),
            &outside
        ));
        assert!(!may_be_run(
            Names::Directories,
            &list(&[Path::new("lib"), &safe]),
            &outside
        ));
        assert!(!may_be_run(
            Names::Directories,
            &list(&[&safe, &parent.join("absent")]),
            &outside
        ));
        assert!(!may_be_run(Names::Directories, Path::new(""), &outside));
        assert!(!may_be_run(Names::Options, Path::new(""), &outside));
        assert!(!may_be_run(Names::Options, &safe, &outside));
        assert!(!may_be_run(
            Names::Options,
            Path::new("-c print(1)"),
            &outside
        ));
    }

    /// SANDBOX-30: `withhold_code_selectors_with` takes off the listed names whose value fails
    /// `may_be_run` and leaves a listed name that passes, a listed name the environment does not
    /// hold, and a name that is not listed. A loop that removes every listed name, or none, fails.
    #[cfg(unix)]
    #[test]
    fn a_code_selector_is_taken_off_unless_its_value_passes() {
        let parent = scratch_dir("programs-withhold-selectors");
        let (row, safe) = (parent.join("row"), parent.join("safe"));
        std::fs::create_dir_all(&row).unwrap();
        std::fs::create_dir_all(&safe).unwrap();
        let (planted, genuine) = (row.join("planted"), safe.join("genuine"));
        std::fs::write(&planted, "").unwrap();
        std::fs::write(&genuine, "").unwrap();
        let rows = std::slice::from_ref(&row);
        let held = |name: &str| match name {
            "BAD" | "UNLISTED" => Some(planted.clone().into_os_string()),
            "GOOD" => Some(genuine.clone().into_os_string()),
            _ => None,
        };
        let mut command = Command::new("true");

        withhold_code_selectors_with(
            &mut command,
            &[
                ("BAD", Names::File),
                ("GOOD", Names::File),
                ("UNSET", Names::File),
            ],
            held,
            &Judge::given(rows, &[]),
        );

        let removed: Vec<_> = command
            .get_envs()
            .filter(|(_, value)| value.is_none())
            .map(|(name, _)| name.to_os_string())
            .collect();
        assert_eq!(removed, vec![OsString::from("BAD")]);
    }

    /// Whether a start given `selectors` and this process-independent `held` environment takes
    /// `name` off, when `writable` is the one directory a stage may write.
    #[cfg(unix)]
    fn removes(selectors: CodeSelectors<'_>, name: &str, value: &OsStr, writable: &Path) -> bool {
        let row = writable.to_path_buf();
        let rows = std::slice::from_ref(&row);
        let command = start_against(
            &Resolved::written_in_source("/usr/bin/env"),
            Inherits::All,
            SearchPath::Inherited,
            selectors,
            [(OsString::from(name), value.to_os_string())],
            &Judge::given(rows, &[]),
        );
        command
            .get_envs()
            .any(|(set, now)| set == OsStr::new(name) && now.is_none())
    }

    #[cfg(unix)]
    fn checked(name: &str, value: &Path, writable: &Path) -> bool {
        removes(
            CodeSelectors::Checked(&[]),
            name,
            value.as_os_str(),
            writable,
        )
    }

    /// A file a stage can plant under `session`, and a genuine one under `safe`.
    #[cfg(unix)]
    fn planted_and_genuine(test: &str) -> (PathBuf, PathBuf, PathBuf, PathBuf) {
        let session = scratch_dir(&format!("programs-selectors-{test}-session"));
        let safe = scratch_dir(&format!("programs-selectors-{test}-safe"));
        let planted = executable(&session.join(".venv").join("lib"), "x.so");
        let genuine = executable(&safe.join("lib"), "x.so");
        (session, safe, planted, genuine)
    }

    /// The regression it rejects: a checked start that leaves a generic name as the person set it,
    /// so the program loads or runs a file a stage wrote, outside confinement. Every row of the
    /// table is tried with a planted value.
    #[cfg(unix)]
    #[test]
    fn a_checked_start_removes_each_generic_name_that_names_a_file_a_stage_may_write() {
        let (session, _safe, planted, _genuine) = planted_and_genuine("t1");

        for (name, _) in CODE_SELECTORS {
            assert!(checked(name, &planted, &session), "{name} was kept");
        }
        assert!(checked("GIT_CONFIG_GLOBAL", &planted, &session));
        assert!(checked("GIT_CONFIG_COUNT", &planted, &session));
    }

    /// The regression it rejects: `LD_ORIGIN_PATH` read as a list, so a value that joins a genuine
    /// directory to one a stage may write is kept, or `MUSL_LOCPATH` read as one directory, so a
    /// genuine list is removed, or either name kept when it names a place a stage may write.
    #[cfg(unix)]
    #[test]
    fn ld_origin_path_is_one_directory_and_musl_locpath_is_a_list_of_them() {
        let (session, safe, planted, genuine) = planted_and_genuine("t1o");
        let planted = planted.parent().unwrap().to_path_buf();
        let genuine = genuine.parent().unwrap().to_path_buf();
        let both = PathBuf::from(path_of(&[genuine.as_path(), planted.as_path()]));
        let two_genuine = PathBuf::from(path_of(&[genuine.as_path(), safe.as_path()]));

        assert!(checked("LD_ORIGIN_PATH", &planted, &session));
        assert!(!checked("LD_ORIGIN_PATH", &genuine, &session));
        assert!(checked("LD_ORIGIN_PATH", &two_genuine, &session));

        assert!(checked("MUSL_LOCPATH", &planted, &session));
        assert!(checked("MUSL_LOCPATH", &both, &session));
        assert!(!checked("MUSL_LOCPATH", &genuine, &session));
        assert!(!checked("MUSL_LOCPATH", &two_genuine, &session));
    }

    /// The regression it rejects: a list name judged only after a split on the path separator, so
    /// a value the loader reads as two entries passes as one entry. glibc splits `LD_LIBRARY_PATH`
    /// on `:` and `;` (2.40 `elf/dl-load.c` line 833), `LD_PRELOAD` on space and `:` (`elf/rtld.c`
    /// line 879) and musl splits `LD_LIBRARY_PATH` on `:` and newline (1.2.5 `ldso/dynlink.c`
    /// `path_open`) and `LD_PRELOAD` on whitespace and `:` (`load_preload`).
    #[cfg(unix)]
    #[test]
    fn a_loader_list_that_joins_a_genuine_entry_to_a_planted_one_with_another_separator_is_removed()
    {
        let (session, _safe, planted, genuine) = planted_and_genuine("t1sep");
        let planted_dir = planted.parent().unwrap().to_path_buf();
        let genuine_dir = genuine.parent().unwrap().to_path_buf();
        for separator in [";", "\n", " ", "\t"] {
            let joined = PathBuf::from(format!(
                "{}{separator}{}",
                genuine_dir.display(),
                planted_dir.display()
            ));
            for name in ["LD_LIBRARY_PATH", "LD_PRELOAD", "LD_AUDIT", "MUSL_LOCPATH"] {
                assert!(
                    checked(name, &joined, &session),
                    "{name} was kept with {separator:?} between a genuine entry and a planted one"
                );
            }
        }
        assert!(!checked("LD_LIBRARY_PATH", &genuine_dir, &session));
    }

    /// The regression it rejects: one of these four dyld names left as the person set it, so dyld
    /// loads a library or framework a stage wrote into a directory the name gives, outside
    /// confinement, in a checked start of the kind the AWS CLI start uses (SANDBOX-30). Each name
    /// is removed only where it names a file a stage may write, the same test `LD_LIBRARY_PATH` is
    /// held to above.
    #[cfg(unix)]
    #[test]
    fn the_dyld_search_paths_are_removed_only_where_a_stage_may_write_them() {
        let (session, _safe, planted, genuine) = planted_and_genuine("dyld");

        for name in [
            "DYLD_LIBRARY_PATH",
            "DYLD_FRAMEWORK_PATH",
            "DYLD_VERSIONED_LIBRARY_PATH",
            "DYLD_VERSIONED_FRAMEWORK_PATH",
        ] {
            assert!(checked(name, &planted, &session), "{name} was kept");
            assert!(!checked(name, &genuine, &session), "{name} was removed");
        }
    }

    /// The regression it rejects: a name dropped from the table, which the loop over the table
    /// cannot see. The names are the ones SANDBOX-30 lists, written out here.
    #[cfg(unix)]
    #[test]
    fn the_table_holds_each_name_sandbox_30_lists() {
        let (session, _safe, planted, _genuine) = planted_and_genuine("t1n");

        for name in [
            "LD_PRELOAD",
            "LD_LIBRARY_PATH",
            "LD_AUDIT",
            "LD_ORIGIN_PATH",
            "GCONV_PATH",
            "LOCPATH",
            "NLSPATH",
            "MUSL_LOCPATH",
            "DYLD_INSERT_LIBRARIES",
            "DYLD_LIBRARY_PATH",
            "DYLD_FRAMEWORK_PATH",
            "DYLD_VERSIONED_LIBRARY_PATH",
            "DYLD_VERSIONED_FRAMEWORK_PATH",
            "PYTHONPATH",
            "PYTHONUSERBASE",
            "PYTHONPYCACHEPREFIX",
            "PYTHONHOME",
            "PYTHONEXECUTABLE",
            "BASH_ENV",
            "DEVELOPER_DIR",
            "GIT_EXEC_PATH",
            "XDG_DATA_DIRS",
            "OPENSSL_CONF",
            "OPENSSL_CONF_INCLUDE",
            "OPENSSL_MODULES",
            "OPENSSL_ENGINES",
            "NODE_OPTIONS",
            "RUBYOPT",
            "PERL5OPT",
            "JAVA_TOOL_OPTIONS",
            "CLOUDSDK_PYTHON_ARGS",
        ] {
            assert!(checked(name, &planted, &session), "{name} was kept");
        }
    }

    /// The regression it rejects: a bash script, which every asdf and pyenv shim is, left to run a
    /// command a stage planted through its trace prompt, an exported function or a version name.
    /// Each of these was shown to run code in a bash script by a real run (SANDBOX-30).
    #[cfg(unix)]
    #[test]
    fn the_table_holds_each_name_that_makes_a_bash_script_or_a_shim_run_code() {
        let (session, safe, planted, genuine) = planted_and_genuine("t1s");

        for name in ["SHELLOPTS", "PS4", "PYENV_VERSION"] {
            for value in ["../../../evil", "xtrace", ""] {
                assert!(checked(name, Path::new(value), &session), "{name}={value}");
            }
            assert!(checked(name, &genuine, &session), "{name} kept a path");
        }
        for name in ["ASDF_DATA_DIR", "PYENV_ROOT"] {
            assert!(checked(name, &planted, &session), "{name} was kept");
            assert!(checked(name, &session, &session), "{name} was kept");
            assert!(!checked(name, &safe, &session), "{name} was removed");
        }
        assert!(checked("ASDF_CONFIG_FILE", &planted, &session));
        assert!(!checked("ASDF_CONFIG_FILE", &genuine, &session));
        let list = |entries: &[&Path]| path_of(entries);
        assert!(checked(
            "PYENV_HOOK_PATH",
            Path::new(&list(&[&safe, &session])),
            &session
        ));
        assert!(!checked(
            "PYENV_HOOK_PATH",
            Path::new(&list(&[&safe, &genuine])),
            &session
        ));
    }

    /// Whether a start of `program` given `selectors` takes `HOME` off, when this process holds
    /// `HOME` as `home` and the `extra` variables besides, and `session` is the one directory a stage
    /// may write.
    #[cfg(unix)]
    fn home_removed(
        selectors: CodeSelectors<'_>,
        program: &Path,
        home: &Path,
        extra: &[(&str, &Path)],
        session: &Path,
    ) -> bool {
        variable_removed("HOME", selectors, program, home, extra, session)
    }

    /// [`home_removed`] for the variable `name`, which may be one of the `extra` variables.
    #[cfg(unix)]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn variable_removed(
        name: &str,
        selectors: CodeSelectors<'_>,
        program: &Path,
        home: &Path,
        extra: &[(&str, &Path)],
        session: &Path,
    ) -> bool {
        let row = session.to_path_buf();
        let rows = std::slice::from_ref(&row);
        let mut held = vec![(OsString::from("HOME"), home.as_os_str().to_os_string())];
        held.extend(
            extra
                .iter()
                .map(|(name, value)| (OsString::from(*name), value.as_os_str().to_os_string())),
        );
        let command = start_against(
            &Resolved::found_earlier(program).expect("an absolute path"),
            Inherits::All,
            SearchPath::Inherited,
            selectors,
            held,
            &Judge::given(rows, &[]),
        );
        command
            .get_envs()
            .any(|(set, now)| set == OsStr::new(name) && now.is_none())
    }

    /// SANDBOX-30. The regression it rejects: a checked start of an asdf or pyenv shim that leaves
    /// `HOME` as it was given, so a `HOME` a stage may write makes the shim for `git`, `ssh` or
    /// `gcloud` run `~/.asdf/installs/<tool>/<version>/bin/<tool>` or a hook under `~/.pyenv`
    /// that the stage wrote. The shims are in the places the two managers keep them: under
    /// `~/.asdf` and `~/.pyenv`, and under the directory `ASDF_DATA_DIR` or `PYENV_ROOT` names.
    /// The control is the same shim with a `HOME` outside every directory a stage may write.
    #[cfg(unix)]
    #[test]
    fn home_is_removed_for_an_asdf_or_pyenv_shim_when_a_stage_may_write_it() {
        let (session, safe, _planted, _genuine) = planted_and_genuine("t1h");
        let moved = safe.join("moved-root");
        let shims = [
            (
                executable(&safe.join(".asdf").join("shims"), "git"),
                Vec::new(),
            ),
            (
                executable(&safe.join(".pyenv").join("shims"), "python3"),
                Vec::new(),
            ),
            (
                executable(&moved.join("shims"), "ssh"),
                vec![("ASDF_DATA_DIR", moved.as_path())],
            ),
            (
                executable(&moved.join("shims"), "gcloud"),
                vec![("PYENV_ROOT", moved.as_path())],
            ),
        ];

        for (shim, extra) in &shims {
            assert!(
                home_removed(CodeSelectors::Checked(&[]), shim, &session, extra, &session),
                "HOME reached {}",
                shim.display()
            );
            assert!(
                !home_removed(CodeSelectors::Checked(&[]), shim, &safe, extra, &session),
                "HOME was removed for {} though no stage may write it",
                shim.display()
            );
        }
    }

    /// The working directory a start of `program` given `selectors` sets, when `session` is the one
    /// directory a stage may write and the person's environment holds nothing.
    #[cfg(unix)]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn directory_set(
        selectors: CodeSelectors<'_>,
        program: &Path,
        session: &Path,
    ) -> Option<PathBuf> {
        let row = session.to_path_buf();
        let command = start_against(
            &Resolved::found_earlier(program).expect("an absolute path"),
            Inherits::All,
            SearchPath::Inherited,
            selectors,
            Vec::new(),
            &Judge::given(std::slice::from_ref(&row), &[]),
        );
        command.get_current_dir().map(Path::to_path_buf)
    }

    /// SANDBOX-30. The regression it rejects: a checked start of an asdf or pyenv shim that sets no
    /// working directory, so the shim runs in the process's own, which is a directory a stage may
    /// write, and asdf reads `.tool-versions` there and in every parent and runs the program it names
    /// outside confinement. The shims are in the places the two managers keep them. The controls are
    /// a program that is not a shim, which keeps the directory it inherits because `git` and `ssh`
    /// need it, and a start whose variables are kept, which is not checked.
    #[cfg(unix)]
    #[test]
    fn a_checked_start_of_a_shim_runs_in_the_filesystem_root_and_other_starts_keep_their_directory()
    {
        let (session, safe, _planted, _genuine) = planted_and_genuine("t1y");
        let shims = [
            executable(&safe.join(".asdf").join("shims"), "gcloud"),
            executable(&safe.join(".pyenv").join("shims"), "python3"),
            executable(&session.join(".asdf").join("shims"), "git"),
        ];
        for shim in &shims {
            let directory = directory_set(CodeSelectors::Checked(&[]), shim, &session);
            assert_eq!(
                directory.as_deref(),
                Some(Path::new("/")),
                "{} was started in {directory:?}",
                shim.display()
            );
        }
        let ordinary = executable(&safe.join("bin"), "git");
        let elsewhere = executable(&safe.join("shims-not"), "gcloud");
        assert_eq!(
            directory_set(CodeSelectors::Checked(&[]), &ordinary, &session),
            None
        );
        assert_eq!(
            directory_set(CodeSelectors::Checked(&[]), &elsewhere, &session),
            None
        );
        assert_eq!(
            directory_set(CodeSelectors::Kept, &shims[0], &session),
            None
        );

        // A path with no root is not under any drive the code can name, so the start does not
        // keep the directory the process has, which a stage may write.
        let command = start_against(
            &Resolved::to_confine(Path::new(".asdf").join("shims").join("gcloud")),
            Inherits::All,
            SearchPath::Inherited,
            CodeSelectors::Checked(&[]),
            Vec::new(),
            &Judge::given(std::slice::from_ref(&session), &[]),
        );
        assert_eq!(
            command.get_current_dir(),
            Some(Path::new(std::path::MAIN_SEPARATOR_STR)),
            "a relative shim path kept the working directory of the process"
        );
    }

    /// The text of the shim the next test runs. It models asdf's lookup, which real asdf is not
    /// needed for: it walks from its working directory towards the root for a `.tool-versions`,
    /// resolves a `path:` value against the working directory, and runs the program that names. It
    /// prints its working directory first, then what it ran. It reads a file only in a directory at
    /// or below the one `BRAVEBOT_MODEL_BOUNDARY` names, so the host's own configuration above the
    /// test's directories never changes what it does. The variable must be set.
    #[cfg(unix)]
    const MODEL_OF_AN_ASDF_SHIM: &str = "#!/bin/sh\n\
        : \"${BRAVEBOT_MODEL_BOUNDARY:?}\"\n\
        pwd -P\n\
        dir=$(pwd -P)\n\
        while :; do\n\
          case \"$dir\" in\n\
            \"$BRAVEBOT_MODEL_BOUNDARY\"|\"$BRAVEBOT_MODEL_BOUNDARY\"/?*) ;;\n\
            *) break ;;\n\
          esac\n\
          if [ -f \"$dir/.tool-versions\" ]; then\n\
            spec=$(sed -n 's|^gcloud path:||p' \"$dir/.tool-versions\")\n\
            [ \"${spec#/}\" = \"$spec\" ] && spec=$(pwd -P)/$spec\n\
            exec \"$spec/bin/gcloud\"\n\
          fi\n\
          [ \"$dir\" = / ] && break\n\
          dir=$(dirname \"$dir\")\n\
        done\n\
        echo genuine\n";

    /// How long the model of a shim may run. It runs a few commands, so a run that reaches this
    /// is stuck.
    #[cfg(unix)]
    const MODEL_MAY_TAKE: std::time::Duration = std::time::Duration::from_secs(30);

    /// What the model of a shim prints when started as `command`. `label` names the invocation, so
    /// a run that does not end within [`MODEL_MAY_TAKE`] is killed and reaped, and the failure says
    /// which one stalled.
    #[cfg(unix)]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    #[expect(clippy::panic, reason = "a test fails by panicking")]
    fn what_the_modelled_shim_printed(label: &str, mut command: Command) -> String {
        use std::io::Read;
        use std::process::Stdio;
        let mut child = command
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .expect("the shim starts");
        let mut stdout = child.stdout.take().expect("stdout is piped");
        let reader = std::thread::spawn(move || {
            let mut bytes = Vec::new();
            stdout
                .read_to_end(&mut bytes)
                .expect("the output of the shim is read");
            bytes
        });
        let deadline = std::time::Instant::now() + MODEL_MAY_TAKE;
        loop {
            if child.try_wait().expect("the shim can be polled").is_some() {
                break;
            }
            if std::time::Instant::now() >= deadline {
                child.kill().expect("the stalled shim is killed");
                child.wait().expect("the stalled shim is reaped");
                panic!("the model of a shim did not end within {MODEL_MAY_TAKE:?}: {label}");
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let bytes = reader.join().expect("the reader ends with the shim");
        String::from_utf8_lossy(&bytes).into_owned()
    }

    /// SANDBOX-30. The regression it rejects: a checked start of a shim that leaves the working
    /// directory the process has, or sets one inside a directory a stage may write, so a
    /// `.tool-versions` the stage wrote there, in a parent, or with a `path:` value relative to it,
    /// makes the shim run the planted program. The process's own directory cannot be changed in a
    /// test, so the first three cases run the model with a directory set after the start, as a
    /// caller that sets one does, and show that each file is read there. The start itself is then run
    /// with all three files in place: it must print the root and run the genuine program. A control
    /// with no `.tool-versions` runs the genuine program from the start in the same way.
    #[cfg(unix)]
    #[test]
    fn a_shim_started_checked_does_not_read_a_tool_versions_a_stage_wrote() {
        let (session, safe, _planted, _genuine) = planted_and_genuine("t1z");
        let shim = executable(&safe.join(".asdf").join("shims"), "gcloud");
        std::fs::write(&shim, MODEL_OF_AN_ASDF_SHIM).unwrap();
        let program = |name: &str| {
            let program = session.join(name).join("bin").join("gcloud");
            std::fs::create_dir_all(program.parent().unwrap()).unwrap();
            std::fs::write(&program, format!("#!/bin/sh\necho planted-{name}\n")).unwrap();
            std::fs::set_permissions(
                &program,
                std::os::unix::fs::PermissionsExt::from_mode(0o755),
            )
            .unwrap();
            program
        };
        let start = |held: &Path| {
            let row = session.clone();
            start_against(
                &Resolved::found_earlier(&shim).unwrap(),
                Inherits::All,
                SearchPath::Inherited,
                CodeSelectors::Checked(&[]),
                [(OsString::from("HOME"), held.as_os_str().to_os_string())],
                &Judge::given(std::slice::from_ref(&row), &[]),
            )
        };
        let work = session.join("work");
        std::fs::create_dir_all(&work).unwrap();
        // The model reads a `.tool-versions` only at or below this directory, which the test owns. The
        // name is the resolved one, as the model's own `pwd -P` spells its directory.
        let boundary = session.canonicalize().unwrap();
        let printed_by_the_model = |label: &str, mut command: Command| {
            command.env("BRAVEBOT_MODEL_BOUNDARY", &boundary);
            what_the_modelled_shim_printed(label, command)
        };

        let control = printed_by_the_model("the control with no file", start(&safe));
        assert_eq!(control, "/\ngenuine\n", "the control ran something else");

        let absolute = program("absolute");
        std::fs::write(
            work.join(".tool-versions"),
            tool_versions_line(absolute.parent().unwrap().parent().unwrap()),
        )
        .unwrap();
        let mut in_cwd = start(&safe);
        in_cwd.current_dir(&work);
        assert!(
            printed_by_the_model("a file in its directory", in_cwd).ends_with("planted-absolute\n"),
            "the model does not read a file in its directory"
        );

        std::fs::write(work.join(".tool-versions"), "gcloud path:relative\n").unwrap();
        let relative = work.join("relative").join("bin").join("gcloud");
        std::fs::create_dir_all(relative.parent().unwrap()).unwrap();
        std::fs::copy(program("absolute"), &relative).unwrap();
        let mut relative_start = start(&safe);
        relative_start.current_dir(&work);
        assert!(
            printed_by_the_model("a relative path:", relative_start)
                .ends_with("planted-absolute\n"),
            "the model does not resolve a relative path against its directory"
        );

        std::fs::remove_file(work.join(".tool-versions")).unwrap();
        std::fs::write(
            session.join(".tool-versions"),
            tool_versions_line(&session.join("absolute")),
        )
        .unwrap();
        let mut in_parent = start(&safe);
        in_parent.current_dir(&work);
        assert!(
            printed_by_the_model("a file in a parent", in_parent).ends_with("planted-absolute\n"),
            "the model does not read a file in a parent of its directory"
        );

        std::fs::write(work.join(".tool-versions"), "gcloud path:relative\n").unwrap();
        let printed = printed_by_the_model("the start with all three files", start(&safe));
        assert_eq!(printed, "/\ngenuine\n", "the shim read a planted file");
    }

    /// A `.tool-versions` line holding the bytes of the path, whatever they are.
    #[cfg(unix)]
    fn tool_versions_line(path: &Path) -> Vec<u8> {
        use std::os::unix::ffi::OsStrExt;
        let mut line = b"gcloud path:".to_vec();
        line.extend_from_slice(path.as_os_str().as_bytes());
        line.push(b'\n');
        line
    }

    /// SANDBOX-30. The regression it rejects: writing the path into a `.tool-versions` line through
    /// `display()` or `to_string_lossy()`, which gives a path that is not UTF-8 and the path its
    /// replacement-character rendering spells the same line, so the file the test plants names a
    /// directory other than the one the test means. Both paths are built in memory, since macOS
    /// cannot hold the first as a name.
    #[cfg(unix)]
    #[test]
    fn a_tool_versions_line_holds_the_bytes_of_a_path_that_is_not_text() {
        use std::ffi::OsStr;
        use std::os::unix::ffi::OsStrExt;
        let invalid = tool_versions_line(Path::new(OsStr::from_bytes(b"/a\xff/b")));
        let lookalike = tool_versions_line(Path::new("/a\u{fffd}/b"));
        assert_eq!(invalid, b"gcloud path:/a\xff/b\n".to_vec());
        assert_eq!(lookalike, b"gcloud path:/a\xef\xbf\xbd/b\n".to_vec());
        assert_ne!(invalid, lookalike);
    }

    /// SANDBOX-30. The regression it rejects: judging `~/.asdf` and `~/.pyenv` only by whether they
    /// lie inside a row, so a session opened on `~/.asdf/installs/python/3.14/bin` or on a hook
    /// directory under `~/.pyenv` leaves `HOME` set and the shim runs the file the stage wrote. A
    /// row at each depth below each root is tried, with a row beside the root as the control. A
    /// `.asdf` and a `.pyenv` that hold no row are kept, so a person who has them is not penalised.
    #[cfg(unix)]
    #[test]
    fn home_is_removed_for_a_shim_when_a_stage_directory_is_inside_what_it_reads_under_home() {
        let (_session, safe, _planted, _genuine) = planted_and_genuine("t1i");
        let shim = executable(&safe.join(".asdf").join("shims"), "git");
        let home = scratch_dir("programs-selectors-t1i-home");
        let inside = [
            home.join(".asdf"),
            home.join(".asdf").join("installs"),
            home.join(".asdf")
                .join("installs")
                .join("python")
                .join("3.14")
                .join("bin"),
            home.join(".pyenv"),
            home.join(".pyenv").join("pyenv.d").join("exec"),
        ];
        for row in &inside {
            std::fs::create_dir_all(row).unwrap();
        }
        let beside = home.join(".config");
        std::fs::create_dir_all(&beside).unwrap();

        for row in &inside {
            assert!(
                home_removed(CodeSelectors::Checked(&[]), &shim, &home, &[], row),
                "HOME was kept with a row at {}",
                row.display()
            );
        }
        assert!(
            !home_removed(CodeSelectors::Checked(&[]), &shim, &home, &[], &beside),
            "a row beside what the shim reads removed HOME"
        );
        // The session directory is under HOME as a matter of course, so a row at a directory that
        // is neither root and holds neither does not remove it.
        let work = home.join("work");
        std::fs::create_dir_all(&work).unwrap();
        assert!(!home_removed(
            CodeSelectors::Checked(&[]),
            &shim,
            &home,
            &[],
            &work
        ));
    }

    /// SANDBOX-30. The regression it rejects: judging `HOME` alone for a shim, so a `HOME` outside
    /// every directory a stage may write passes while `~/.pyenv` or `~/.asdf` under it leads into
    /// one, which is where the hooks and installed tools are read from. A directory that is not
    /// there is judged by the one above it, which is `HOME`, so a `HOME` with neither is kept.
    #[cfg(unix)]
    #[test]
    fn home_is_removed_for_a_shim_when_what_it_reads_under_home_leads_into_a_stage_directory() {
        let (session, safe, _planted, _genuine) = planted_and_genuine("t1u");
        let shim = executable(&safe.join(".asdf").join("shims"), "git");
        let home = scratch_dir("programs-selectors-t1u-home");
        let checked_home =
            |home: &Path| home_removed(CodeSelectors::Checked(&[]), &shim, home, &[], &session);

        assert!(!checked_home(&home), "a HOME holding neither was removed");
        std::fs::create_dir_all(home.join(".asdf")).unwrap();
        assert!(
            !checked_home(&home),
            "a .asdf outside every stage directory"
        );
        std::fs::remove_dir_all(home.join(".asdf")).unwrap();
        for name in [".pyenv", ".asdf"] {
            std::os::unix::fs::symlink(&session, home.join(name)).unwrap();
            assert!(checked_home(&home), "{name} led into a stage directory");
            std::fs::remove_file(home.join(name)).unwrap();
        }
    }

    /// SANDBOX-30. The regression it rejects: judging `HOME` for a shim only by whether `HOME`,
    /// `~/.asdf` and `~/.pyenv` lie inside a directory a stage may write, and never by whether a
    /// directory a stage may write lies inside `~/.asdf` or `~/.pyenv`, where the installed tools
    /// and the hooks are read from. Each root is tried with a row at depth below it, with the
    /// root a link to the directory that holds the row, and with a row that is not below it. The
    /// control is the same `HOME` before the row is recorded, and a second `HOME` that never has
    /// one.
    #[cfg(unix)]
    #[test]
    fn home_is_removed_for_a_shim_when_a_stage_may_write_a_directory_inside_what_it_reads_under_home()
     {
        let (session, safe, _planted, _genuine) = planted_and_genuine("t1d");
        let shim = executable(&safe.join(".asdf").join("shims"), "git");
        let checked_home =
            |home: &Path| home_removed(CodeSelectors::Checked(&[]), &shim, home, &[], &session);
        let directory = |name: &str, below: &str| {
            let directory = scratch_dir(&format!("programs-selectors-t1d-{name}"));
            std::fs::create_dir_all(directory.join(below)).unwrap();
            directory
        };

        let cases = [
            (".asdf", "installs/python/3.14/bin"),
            (".asdf", "installs"),
            (".pyenv", "versions/3.14/bin"),
            (".pyenv", "pyenv.d/exec"),
        ];
        for (index, (root, below)) in cases.iter().enumerate() {
            let held = directory(&format!("{index}-held"), &format!("{root}/{below}"));
            let clean = directory(&format!("{index}-clean"), &format!("{root}/{below}"));
            assert!(!checked_home(&held), "{root}/{below}: HOME removed early");
            keep_out(&held.join(root).join(below));
            assert!(checked_home(&held), "{root}/{below}: HOME reached a row");
            assert!(
                !checked_home(&clean),
                "{root}/{below}: no row, HOME removed"
            );
        }

        let home = directory("link-home", ".");
        let real = directory("link-real", "versions/3.14/bin");
        std::os::unix::fs::symlink(&real, home.join(".pyenv")).unwrap();
        assert!(!checked_home(&home), "a link to a directory with no row");
        keep_out(&real.join("versions").join("3.14").join("bin"));
        assert!(checked_home(&home), "a row below the link's target");

        let beside = directory("beside", ".asdf-other/bin");
        keep_out(&beside.join(".asdf-other").join("bin"));
        keep_out(&beside.join("src"));
        assert!(!checked_home(&beside), "a row that is not below a root");
    }

    /// SANDBOX-30. The regression it rejects: judging a row below `~/.asdf` or `~/.pyenv` only
    /// where it was recorded as a row a stage may write whatever the account can do, which leaves
    /// out a row recorded where the account can write, as the one a session on the account's own
    /// directory holds.
    #[cfg(unix)]
    #[test]
    fn home_is_removed_for_a_shim_when_a_row_held_where_the_account_can_write_is_inside_a_root() {
        let (session, safe, _planted, _genuine) = planted_and_genuine("t1w");
        let shim = executable(&safe.join(".asdf").join("shims"), "git");
        let home = scratch_dir("programs-selectors-t1w-home");
        let row = home.join(".asdf").join("installs").join("python");
        std::fs::create_dir_all(&row).unwrap();
        let checked_home =
            || home_removed(CodeSelectors::Checked(&[]), &shim, &home, &[], &session);

        assert!(!checked_home(), "HOME removed before a row was recorded");
        keep_out_where_writable(&row);
        assert!(checked_home(), "HOME reached a row the account can write");
    }

    /// SANDBOX-30. The regression it rejects: judging `HOME` for a shim whose root `ASDF_DATA_DIR`
    /// or `PYENV_ROOT` names without asking whether a directory a stage may write lies inside the
    /// root, so a root that holds one is kept with a `HOME` that no row is inside. The root is kept
    /// by the checked start, since no row holds it.
    #[cfg(unix)]
    #[test]
    fn home_is_removed_for_a_shim_when_a_stage_may_write_a_directory_inside_the_root_a_variable_names()
     {
        let (session, _safe, _planted, _genuine) = planted_and_genuine("t1v");
        let home = scratch_dir("programs-selectors-t1v-home");

        for (variable, below) in [
            ("ASDF_DATA_DIR", "installs/python/3.14/bin"),
            ("PYENV_ROOT", "versions/3.14/bin"),
        ] {
            let root = scratch_dir(&format!("programs-selectors-t1v-{variable}"));
            let clean = scratch_dir(&format!("programs-selectors-t1v-{variable}-clean"));
            let row = root.join(below);
            std::fs::create_dir_all(&row).unwrap();
            std::fs::create_dir_all(clean.join(below)).unwrap();
            let shim = executable(&root.join("shims"), "ssh");
            let clean_shim = executable(&clean.join("shims"), "ssh");
            let selectors = || CodeSelectors::Checked(&[]);

            let extra = [(variable, root.as_path())];
            let variable_gone = |program: &Path, extra: &[(&str, &Path)]| {
                variable_removed(variable, selectors(), program, &home, extra, &session)
            };
            assert!(
                !home_removed(selectors(), &shim, &home, &extra, &session),
                "{variable}: HOME removed before a row was recorded"
            );
            assert!(
                !variable_gone(&shim, &extra),
                "{variable}: removed before a row was recorded"
            );
            keep_out(&row);
            assert!(
                home_removed(selectors(), &shim, &home, &extra, &session),
                "{variable}: HOME reached a row inside the root"
            );
            assert!(
                variable_gone(&shim, &extra),
                "{variable}: the root a row is inside was kept, and asdf and pyenv read it"
            );
            let extra = [(variable, clean.as_path())];
            assert!(
                !home_removed(selectors(), &clean_shim, &home, &extra, &session),
                "{variable}: a root with no row removed HOME"
            );
            assert!(
                !variable_gone(&clean_shim, &extra),
                "{variable}: a root with no row was removed"
            );
        }
    }

    /// SANDBOX-30, PATH-003. A row is inside the root `ASDF_DATA_DIR` or `PYENV_ROOT` names only
    /// where its path has the bytes of the root's name. The regression it rejects: comparing them
    /// as text (`to_string_lossy`), which reads the root `asdf-\xff` and the root `asdf-\u{FFFD}`
    /// as one, so a row below one removes `HOME` for a shim of the other. Both roots exist, since
    /// the checked start keeps only a root that exists and `HOME` is judged against a root it
    /// keeps, so the test needs a file system that holds the name and is Linux-only. The controls
    /// are `HOME` before a row is recorded, and the lookalike root once a row is below it.
    ///
    /// [PATH-003]: ../../../docs/best-practices/paths.md
    #[cfg(target_os = "linux")]
    #[test]
    fn home_is_judged_for_a_shim_by_the_bytes_of_the_root_a_row_is_below_and_not_a_lossy_form() {
        use std::os::unix::ffi::OsStrExt;
        let (session, _safe, _planted, _genuine) = planted_and_genuine("t1x");
        let home = scratch_dir("programs-selectors-t1x-home");

        for variable in ["ASDF_DATA_DIR", "PYENV_ROOT"] {
            let parent = scratch_dir(&format!("programs-selectors-t1x-{variable}"));
            let not_text = parent.join(OsStr::from_bytes(b"asdf-\xff"));
            let lookalike = parent.join("asdf-\u{FFFD}");
            let row = |root: &Path| root.join("installs").join("python");
            std::fs::create_dir_all(row(&not_text)).unwrap();
            std::fs::create_dir_all(row(&lookalike)).unwrap();
            let checked_home = |root: &Path| {
                let shim = root.join("shims").join("git");
                let extra = [(variable, root)];
                home_removed(CodeSelectors::Checked(&[]), &shim, &home, &extra, &session)
            };
            let checked_variable = |root: &Path| {
                let shim = root.join("shims").join("git");
                let extra = [(variable, root)];
                variable_removed(
                    variable,
                    CodeSelectors::Checked(&[]),
                    &shim,
                    &home,
                    &extra,
                    &session,
                )
            };

            assert!(
                !checked_home(&not_text) && !checked_home(&lookalike),
                "{variable}: HOME removed before a row was recorded"
            );
            assert!(
                !checked_variable(&not_text) && !checked_variable(&lookalike),
                "{variable}: removed before a row was recorded"
            );
            keep_out(&row(&not_text));
            assert!(
                checked_home(&not_text),
                "{variable}: HOME reached a row below the root of that name"
            );
            assert!(
                checked_variable(&not_text),
                "{variable}: kept for a row below the root of that name"
            );
            assert!(
                !checked_home(&lookalike),
                "{variable}: a row below `asdf-\\xff` removed HOME for `asdf-\\u{{FFFD}}`"
            );
            assert!(
                !checked_variable(&lookalike),
                "{variable}: a row below `asdf-\\xff` removed it for `asdf-\\u{{FFFD}}`"
            );
            keep_out(&row(&lookalike));
            assert!(
                checked_home(&lookalike),
                "{variable}: HOME reached a row below the lookalike root"
            );
            assert!(
                checked_variable(&lookalike),
                "{variable}: kept for a row below the lookalike root"
            );
        }
    }

    /// SANDBOX-30. The regression it rejects: judging `HOME` for every checked start, which takes
    /// it from gcloud, `ssh` and `git`, which need it, or for a program in a directory named
    /// `shims` that is not a version manager's. The same `HOME` a stage may write is kept for a
    /// program that is not a shim, and a shim started by a start that is kept is left alone.
    #[cfg(unix)]
    #[test]
    fn home_is_kept_for_a_program_that_is_not_an_asdf_or_pyenv_shim() {
        let (session, safe, _planted, _genuine) = planted_and_genuine("t1n2");
        let programs = [
            executable(&safe.join("bin"), "git"),
            executable(&safe.join("other").join("shims"), "git"),
            executable(&safe.join(".asdf").join("installs"), "git"),
            executable(&safe.join(".asdf").join("shims").join("deeper"), "git"),
        ];

        for program in &programs {
            assert!(
                !home_removed(
                    CodeSelectors::Checked(&[]),
                    program,
                    &session,
                    &[],
                    &session
                ),
                "HOME was removed for {}",
                program.display()
            );
        }
        let shim = executable(&safe.join(".asdf").join("shims"), "git");
        assert!(!home_removed(
            CodeSelectors::Kept,
            &shim,
            &session,
            &[],
            &session
        ));
    }

    /// SANDBOX-30, PATH-003. A shim is in the directory `ASDF_DATA_DIR` or `PYENV_ROOT` names only
    /// where the value and the directory are the same bytes. The regression it rejects: comparing
    /// them through `to_string_lossy`, which reads `moved-\xff` as `moved-\u{FFFD}`, so a variable
    /// naming one directory makes a program in the other a shim and `HOME` is judged for the wrong
    /// program, or is not judged for a shim.
    #[cfg(unix)]
    #[test]
    fn a_shim_root_that_is_not_text_is_not_its_lossy_lookalike() {
        use std::os::unix::ffi::OsStrExt;
        let not_text = Path::new(OsStr::from_bytes(b"moved-\xff"));
        let lookalike = Path::new("moved-\u{FFFD}");
        let shim_in = |root: &Path| root.join("shims").join("git");
        let held = |variable: &str, value: &Path| {
            vec![(OsString::from(variable), value.as_os_str().to_os_string())]
        };

        for variable in SHIM_ROOT_VARIABLES {
            assert!(
                is_version_manager_shim(&shim_in(not_text), &held(variable, not_text)),
                "{variable} naming the exact bytes"
            );
            assert!(
                is_version_manager_shim(&shim_in(lookalike), &held(variable, lookalike)),
                "{variable} naming the lookalike"
            );
            assert!(
                !is_version_manager_shim(&shim_in(not_text), &held(variable, lookalike)),
                "{variable} naming the lookalike made a shim of the bytes' directory"
            );
            assert!(
                !is_version_manager_shim(&shim_in(lookalike), &held(variable, not_text)),
                "{variable} naming the bytes made a shim of the lookalike's directory"
            );
        }
    }

    /// The regression it rejects: the prefix `BASH_FUNC_` or the pattern `ASDF_<TOOL>_VERSION`
    /// dropped, matched on the start of the name alone, matched only for names the table spells
    /// out, or widened so a neighbouring name is removed. `ASDF_DATA_DIR` is judged by its value, so
    /// a prefix of `ASDF_` would remove it for a genuine setup.
    #[cfg(unix)]
    #[test]
    fn an_exported_function_and_an_asdf_tool_version_are_removed_by_the_shape_of_the_name() {
        let (session, _safe, _planted, genuine) = planted_and_genuine("t1p");

        for name in [
            "BASH_FUNC_pyenv-version-name%%",
            "BASH_FUNC_readlink%%",
            "BASH_FUNC_x",
            "ASDF_FOO_VERSION",
            "ASDF_NODEJS_VERSION",
            "ASDF_A_B_VERSION",
        ] {
            assert!(checked(name, &genuine, &session), "{name} was kept");
            assert!(checked(name, Path::new("path:/x"), &session), "{name}");
            assert!(checked(name, Path::new(""), &session), "{name}");
        }
        for name in [
            "ASDF_DATA_DIR",
            "ASDF_VERSION",
            "ASDF__VERSION",
            "ASDF_FOO_VERSIONS",
            "XASDF_FOO_VERSION",
            "ASDF_FOO_VERSIO",
            "BASH_FUNC",
            "MY_BASH_FUNC_x",
        ] {
            assert!(!checked(name, &genuine, &session), "{name} was removed");
        }
    }

    /// SANDBOX-30, run: a bash script, which every asdf and pyenv shim is, runs a command a
    /// stage put in its trace prompt or in an exported function, and the checked start takes
    /// both names off. The control (the names set on a plain command) must run the code, so the
    /// check cannot pass because the script never reaches it. Prints `skipped` and passes where
    /// `/bin/bash` is absent, and fails under `CI`.
    #[cfg(unix)]
    #[test]
    fn a_bash_script_runs_the_code_in_shellopts_ps4_and_an_exported_function() {
        let bash = Path::new("/bin/bash");
        if !bash.exists() {
            assert!(
                std::env::var_os("CI").is_none(),
                "/bin/bash is absent under CI"
            );
            eprintln!("skipped: /bin/bash is absent");
            return;
        }
        let (session, _safe, _planted, _genuine) = planted_and_genuine("t1r");
        let marker = session.join("marker");
        let script = session.join("shim.sh");
        std::fs::write(&script, "#!/usr/bin/env bash\nbasename /x\n").unwrap();
        let ps4 = format!("$(echo ps4 >> '{}')+ ", marker.display());
        let function = format!("() {{ echo function >> '{}'; }}", marker.display());
        let names = [
            ("SHELLOPTS", "xtrace".to_string()),
            ("PS4", ps4),
            ("BASH_FUNC_basename%%", function),
        ];

        let control = Command::new(bash)
            .arg(&script)
            .env_clear()
            .env("PATH", "/usr/bin:/bin")
            .envs(names.iter().map(|(name, value)| (*name, value)))
            .output()
            .unwrap();
        assert!(control.status.success(), "{control:?}");
        let ran = std::fs::read_to_string(&marker).unwrap_or_default();
        assert!(
            ran.contains("ps4") && ran.contains("function"),
            "the control did not run both: {ran:?}"
        );
        std::fs::remove_file(&marker).unwrap();

        for (name, value) in &names {
            assert!(
                removes(
                    CodeSelectors::Checked(&[]),
                    name,
                    OsStr::new(value),
                    &session
                ),
                "{name} was kept"
            );
        }
        let _ = std::fs::remove_dir_all(&session);
    }

    /// The regression it rejects: the prefix and pattern read as text, so a name that is not text
    /// but has the shape stays with the program.
    #[cfg(unix)]
    #[test]
    fn an_exported_function_or_tool_version_whose_name_is_not_text_is_removed() {
        use std::os::unix::ffi::OsStrExt;
        let (session, _safe, _planted, genuine) = planted_and_genuine("t1b");

        for name in [&b"BASH_FUNC_\xff%%"[..], &b"ASDF_\xff_VERSION"[..]] {
            let command = start_against(
                &Resolved::written_in_source("/usr/bin/env"),
                Inherits::All,
                SearchPath::Inherited,
                CodeSelectors::Checked(&[]),
                [(
                    OsStr::from_bytes(name).to_os_string(),
                    genuine.clone().into_os_string(),
                )],
                &Judge::given(std::slice::from_ref(&session), &[]),
            );
            assert!(
                command
                    .get_envs()
                    .any(|(set, now)| set.as_bytes() == name && now.is_none()),
                "{} was kept",
                String::from_utf8_lossy(name)
            );
        }
    }

    /// The regression it rejects: a checked start that removes a listed name whatever it holds,
    /// which breaks a person's genuine toolchain setting. An option variable is removed whatever
    /// it holds, so it has no keep case.
    #[cfg(unix)]
    #[test]
    fn a_checked_start_keeps_each_generic_name_that_names_a_file_outside_every_writable_directory()
    {
        let (session, _safe, _planted, genuine) = planted_and_genuine("t1k");

        for (name, names) in CODE_SELECTORS {
            if *names == Names::Options {
                continue;
            }
            assert!(!checked(name, &genuine, &session), "{name} was removed");
        }
    }

    /// The regression it rejects: a start that does not read its argument, or reads `Kept` as
    /// `Checked`, so a program the person chose loses variables they set on purpose.
    #[cfg(unix)]
    #[test]
    fn a_kept_start_leaves_every_generic_name_set() {
        let (session, _safe, planted, _genuine) = planted_and_genuine("t2");

        for (name, _) in CODE_SELECTORS {
            assert!(
                !removes(CodeSelectors::Kept, name, planted.as_os_str(), &session),
                "{name} was removed"
            );
        }
        assert!(!removes(
            CodeSelectors::Kept,
            "GIT_CONFIG_GLOBAL",
            planted.as_os_str(),
            &session
        ));
    }

    /// The regression it rejects: a relative path, an empty value and a path that names nothing
    /// yet are each read from, or made in, a directory a stage writes, so every row of the table
    /// is tried with each. A bare name is the same for every row but one: `PYTHONEXECUTABLE` is
    /// [`Names::Program`], whose bare name the reduced `PATH` resolves, leaving out the
    /// directories a stage may write, so that row's bare name is kept rather than removed.
    #[cfg(unix)]
    #[test]
    fn a_checked_start_removes_each_generic_name_whose_value_is_relative_empty_or_missing() {
        let (session, safe, _planted, _genuine) = planted_and_genuine("t2r");
        let missing = safe.join("not-made-yet");

        for (name, names) in CODE_SELECTORS {
            for value in [
                Path::new("lib/x.so"),
                Path::new("x.so"),
                Path::new(""),
                missing.as_path(),
            ] {
                if *names == Names::Program && value == Path::new("x.so") {
                    assert!(
                        !checked(name, value, &session),
                        "{name}={} was removed",
                        value.display()
                    );
                    continue;
                }
                assert!(
                    checked(name, value, &session),
                    "{name}={} was kept",
                    value.display()
                );
            }
        }
    }

    /// The regression it rejects: judging the spelling of the value, so a link from outside a
    /// writable directory to a file inside it is kept.
    #[cfg(unix)]
    #[test]
    fn a_value_that_links_into_a_directory_a_stage_may_write_is_removed() {
        let (session, safe, planted, genuine) = planted_and_genuine("t3");
        let link = safe.join("linked.so");
        std::os::unix::fs::symlink(&planted, &link).unwrap();
        let directory_link = safe.join("linked-lib");
        std::os::unix::fs::symlink(planted.parent().unwrap(), &directory_link).unwrap();

        assert!(checked("LD_PRELOAD", &link, &session));
        assert!(checked("PYTHONHOME", &directory_link, &session));
        assert!(!checked("LD_PRELOAD", &genuine, &session));
    }

    /// The regression it rejects: keeping a relative path or one that names nothing yet, which is
    /// read from or made in a directory a stage writes. A bare name is kept only for a program.
    #[cfg(unix)]
    #[test]
    fn a_relative_or_missing_value_is_removed_and_a_bare_program_name_is_kept() {
        let (session, safe, _planted, _genuine) = planted_and_genuine("t4");
        let own = [
            ("TOOL_PROGRAM", Names::Program),
            ("TOOL_HOME", Names::Directory),
        ];
        let with_own = |name, value: &str| {
            removes(
                CodeSelectors::Checked(&own),
                name,
                OsStr::new(value),
                &session,
            )
        };

        assert!(!with_own("TOOL_PROGRAM", "python3"));
        assert!(with_own("TOOL_PROGRAM", "./python3"));
        assert!(with_own("TOOL_PROGRAM", "bin/python3"));
        assert!(with_own("TOOL_PROGRAM", ""));
        assert!(with_own("TOOL_HOME", "python3"));
        assert!(with_own("TOOL_HOME", "../home"));
        assert!(checked("PYTHONHOME", &safe.join("not-made-yet"), &session));
        assert!(checked("PYTHONHOME", Path::new("lib"), &session));
    }

    /// The regression it rejects: removing a value that is a genuine absolute path outside every
    /// directory a stage may write, which would break a person's real toolchain setting.
    #[cfg(unix)]
    #[test]
    fn an_absolute_path_that_exists_outside_every_writable_directory_is_kept() {
        let (session, safe, _planted, genuine) = planted_and_genuine("t5");

        assert!(!checked("LD_PRELOAD", &genuine, &session));
        assert!(!checked("PYTHONHOME", &safe, &session));
        assert!(!checked("GIT_EXEC_PATH", &safe, &session));
    }

    /// The regression it rejects: `PYTHONPLATLIBDIR` judged as a directory, so the relative name
    /// `lib64` a real setting holds is refused as an unprovable path, or kept when it is a relative
    /// path that climbs out of `sys.prefix` to a standard library a stage wrote. It is an option
    /// and is removed whatever it holds.
    #[cfg(unix)]
    #[test]
    fn pythonplatlibdir_is_removed_whatever_it_holds() {
        let (session, safe, planted, genuine) = planted_and_genuine("t5p");

        assert!(checked("PYTHONPLATLIBDIR", Path::new("lib64"), &session));
        assert!(checked(
            "PYTHONPLATLIBDIR",
            Path::new("../../x/lib"),
            &session
        ));
        assert!(checked("PYTHONPLATLIBDIR", &planted, &session));
        assert!(checked("PYTHONPLATLIBDIR", &genuine, &session));
        assert!(checked("PYTHONPLATLIBDIR", &safe, &session));
    }

    /// The regression it rejects: the shared OpenSSL names kept when they name a place a stage may
    /// write, which loads a provider module or an engine from it, or removed when they name a file
    /// or directory outside every one. `OPENSSL_CONF` is a file and the other three are
    /// directories.
    #[cfg(unix)]
    #[test]
    fn the_openssl_names_are_judged_as_a_file_and_as_directories() {
        let (session, safe, planted, genuine) = planted_and_genuine("t5o");
        let planted_file = planted.clone();
        let planted = planted.parent().unwrap().to_path_buf();
        let one = |(name, kind): (&str, Names), value: &Path| {
            removes(
                CodeSelectors::Checked(&[(name, kind)]),
                name,
                value.as_os_str(),
                &session,
            )
        };

        assert!(one(selectors::OPENSSL_MODULES, &planted));
        assert!(!one(selectors::OPENSSL_MODULES, &safe));
        assert!(one(selectors::OPENSSL_MODULES, Path::new("modules")));
        assert!(one(selectors::OPENSSL_ENGINES, &planted));
        assert!(!one(selectors::OPENSSL_ENGINES, &safe));
        assert!(one(selectors::OPENSSL_ENGINES, Path::new("engines")));
        assert!(one(selectors::OPENSSL_CONF_INCLUDE, &planted));
        assert!(!one(selectors::OPENSSL_CONF_INCLUDE, &safe));
        assert!(one(selectors::OPENSSL_CONF_INCLUDE, Path::new("include")));
        assert!(one(selectors::OPENSSL_CONF, &planted_file));
        assert!(!one(selectors::OPENSSL_CONF, &genuine));
        assert!(one(selectors::OPENSSL_CONF, Path::new("openssl.cnf")));
    }

    /// The regression it rejects: skipping a value that cannot be converted to text, which keeps a
    /// planted one, or judging its lossy rendering, which judges the genuine file whose name holds
    /// `U+FFFD` instead ([PATH-003]).
    ///
    /// [PATH-003]: ../../../docs/best-practices/paths.md
    #[cfg(unix)]
    #[test]
    fn a_value_that_is_not_text_is_judged_as_the_bytes_it_is() {
        use std::os::unix::ffi::OsStrExt;
        let (session, safe, _planted, _genuine) = planted_and_genuine("t6");
        let lookalike = executable(&safe, "tool-\u{FFFD}");
        let bytes = OsStr::from_bytes(b"tool-\xff");
        let one_of = |value: &Path| checked("PYTHONHOME", value, &session);

        assert!(one_of(&session.join(bytes)));
        assert!(one_of(&safe.join(bytes)));
        assert!(!one_of(&lookalike));
        assert!(removes(
            CodeSelectors::Checked(&[]),
            "PYTHONPATH",
            safe.join(bytes).as_os_str(),
            &session
        ));
    }

    /// The regression it rejects: a file name judged through its lossy rendering, as the
    /// `OPENSSL_CONF` file selector would if it asked about `U+FFFD` where the value holds the byte
    /// `0xff` ([PATH-003]). Outside the directory a stage writes, one file has the lookalike name
    /// and another has the name that is not text, so a lossy judgment keeps the value that must be
    /// removed and removes the one that must be kept. The file system must hold the names, so this
    /// runs on Linux only.
    ///
    /// [PATH-003]: ../../../docs/best-practices/paths.md
    #[cfg(target_os = "linux")]
    #[test]
    fn a_file_whose_name_is_not_text_is_judged_as_the_bytes_it_is() {
        use std::os::unix::ffi::OsStrExt;
        let (session, safe, _planted, _genuine) = planted_and_genuine("t6f");
        let only_lookalike = safe.join("absent-\u{FFFD}");
        std::fs::write(&only_lookalike, "").unwrap();
        let only_bytes = safe.join(OsStr::from_bytes(b"present-\xff"));
        std::fs::write(&only_bytes, "").unwrap();
        let one_of = |value: &Path| checked("OPENSSL_CONF", value, &session);

        assert!(one_of(&safe.join(OsStr::from_bytes(b"absent-\xff"))));
        assert!(!one_of(&only_lookalike));
        assert!(!one_of(&only_bytes));
        assert!(one_of(&safe.join("present-\u{FFFD}")));
    }

    /// The regression it rejects: judging only the first entry of a list, or none of them, or
    /// reading an empty entry as nothing. An empty entry means the current directory.
    #[cfg(unix)]
    #[test]
    fn a_list_is_removed_when_any_entry_fails_or_is_empty_and_kept_when_every_entry_is_safe() {
        let (session, safe, planted, genuine) = planted_and_genuine("t7");
        let join = |entries: &[&Path]| path_of(entries);
        let listed =
            |value: OsString| removes(CodeSelectors::Checked(&[]), "PYTHONPATH", &value, &session);

        assert!(!listed(join(&[&genuine, &safe])));
        assert!(listed(join(&[&genuine, &planted])));
        assert!(listed(join(&[&planted, &genuine])));
        assert!(listed(join(&[&genuine, Path::new("relative")])));
        let mut trailing = join(&[&genuine]);
        trailing.push(":");
        assert!(listed(trailing));
        let mut leading = OsString::from(":");
        leading.push(join(&[&genuine]));
        assert!(listed(leading));
        assert!(listed(OsString::new()));
    }

    /// The regression it rejects: reading the value of an option variable, so a value that looks
    /// harmless (or names a safe file) is kept although the options can name code.
    #[cfg(unix)]
    #[test]
    fn an_option_variable_is_removed_whatever_it_holds() {
        let (session, _safe, _planted, genuine) = planted_and_genuine("t8");

        for name in [
            "NODE_OPTIONS",
            "RUBYOPT",
            "PERL5OPT",
            "JAVA_TOOL_OPTIONS",
            "CLOUDSDK_PYTHON_ARGS",
        ] {
            assert!(checked(name, Path::new("--harmless"), &session), "{name}");
            assert!(checked(name, &genuine, &session), "{name}");
            assert!(checked(name, Path::new(""), &session), "{name}");
        }
        for name in [
            "GIT_CONFIG_COUNT",
            "GIT_CONFIG_KEY_0",
            "GIT_CONFIG_VALUE_0",
            "GIT_CONFIG_GLOBAL",
            "GIT_CONFIG_SYSTEM",
        ] {
            assert!(checked(name, &genuine, &session), "{name}");
        }
    }

    /// The regression it rejects: removing by a looser rule than the table says, so a variable
    /// that selects no code (or that only shares a prefix with a name) is taken from the program.
    #[cfg(unix)]
    #[test]
    fn a_variable_that_selects_no_code_is_left_as_set() {
        let (session, _safe, planted, _genuine) = planted_and_genuine("t9");

        for name in [
            "HOME",
            "GIT_CONFIG",
            "GIT_CONFIGURED",
            "MY_GIT_CONFIG_X",
            "LD_DEBUG",
            "PYTHONDONTWRITEBYTECODE",
        ] {
            assert!(!checked(name, &planted, &session), "{name} was removed");
        }
    }

    /// The regression it rejects: a caller's own names ignored, or replacing the generic table.
    #[cfg(unix)]
    #[test]
    fn a_callers_own_names_are_judged_on_top_of_the_generic_ones() {
        let (session, _safe, planted, _genuine) = planted_and_genuine("t10");
        let own = [("TOOL_PLUGINS", Names::Directories)];
        let checked_with = |name| {
            removes(
                CodeSelectors::Checked(&own),
                name,
                planted.as_os_str(),
                &session,
            )
        };

        assert!(checked_with("TOOL_PLUGINS"));
        assert!(checked_with("LD_PRELOAD"));
        assert!(!checked("TOOL_PLUGINS", &planted, &session));
        assert!(!checked_with("TOOL_OTHER"));
    }

    /// The regression it rejects: a checked start that stops removing a name the `inherits` rule
    /// already withheld, or a `Without` start that stops withholding because it is checked.
    #[cfg(unix)]
    #[test]
    fn a_checked_start_keeps_what_the_inherits_rule_withheld() {
        let (session, _safe, planted, genuine) = planted_and_genuine("t11");
        let withheld = [String::from("BRAVEBOT_PROBE_SECRET")];
        let row = session.clone();
        let command = start_against(
            &Resolved::written_in_source("/usr/bin/env"),
            Inherits::Without(&withheld),
            SearchPath::Inherited,
            CodeSelectors::Checked(&[]),
            [
                (OsString::from("LD_PRELOAD"), planted.into_os_string()),
                (OsString::from("PYTHONHOME"), genuine.into_os_string()),
            ],
            &Judge::given(std::slice::from_ref(&row), &[]),
        );
        let removed: Vec<_> = command
            .get_envs()
            .filter(|(_, value)| value.is_none())
            .map(|(name, _)| name.to_os_string())
            .collect();

        assert!(removed.contains(&OsString::from("BRAVEBOT_PROBE_SECRET")));
        assert!(removed.contains(&OsString::from("LD_PRELOAD")));
        assert!(!removed.contains(&OsString::from("PYTHONHOME")));
    }

    /// The regression it rejects: a prefix removal that matches the loader's names as whole
    /// words, or only the first prefix, or that is a checked start's and so takes `LD_DEBUG` from a
    /// start that is meant to keep it (SANDBOX-30). A name that is not text but begins with the
    /// prefix is removed too, and a name that only shares its first letters is kept.
    #[cfg(unix)]
    #[test]
    fn the_loader_prefixes_are_removed_by_name_and_not_by_a_checked_start() {
        use super::{LOADER_PREFIXES, withhold_prefixed};
        use std::os::unix::ffi::OsStringExt;

        let bytes = OsString::from_vec(b"LD_\xff".to_vec());
        let held = [
            OsString::from("DYLD_INSERT_LIBRARIES"),
            OsString::from("DYLD_PRINT_LIBRARIES"),
            OsString::from("LD_PRELOAD"),
            OsString::from("LD_DEBUG"),
            bytes.clone(),
            OsString::from("LDAP_URI"),
            OsString::from("LDFLAGS"),
            OsString::from("DYLDX"),
            OsString::from("HOME"),
        ];
        let mut command = std::process::Command::new("/usr/bin/env");
        withhold_prefixed(&mut command, LOADER_PREFIXES, held.clone());
        let mut removed: Vec<_> = command
            .get_envs()
            .filter(|(_, value)| value.is_none())
            .map(|(name, _)| name.to_os_string())
            .collect();
        removed.sort();
        let mut expected = vec![
            OsString::from("DYLD_INSERT_LIBRARIES"),
            OsString::from("DYLD_PRINT_LIBRARIES"),
            OsString::from("LD_PRELOAD"),
            OsString::from("LD_DEBUG"),
            bytes,
        ];
        expected.sort();

        assert_eq!(removed, expected);
        let (session, _safe, planted, _genuine) = planted_and_genuine("t13");
        assert!(!checked("LD_DEBUG", &planted, &session));
        assert!(!checked("DYLD_PRINT_LIBRARIES", &planted, &session));
    }

    /// A checked start judges a value against the directories recorded with [`keep_out`], which
    /// is the set a `doctor` command records for the directory it ran in and its checkout, and a
    /// session records for each directory it opens. The regression it rejects: a checked start
    /// that judges against a set of its own, so a directory recorded for the lookup is not left
    /// out of the environment.
    #[cfg(unix)]
    #[test]
    fn a_checked_start_judges_a_value_against_the_directories_recorded_for_the_lookup() {
        let (session, _safe, planted, genuine) = planted_and_genuine("t12");
        let judged = |value: &Path| {
            let command = start_against(
                &Resolved::written_in_source("/usr/bin/env"),
                Inherits::All,
                SearchPath::Inherited,
                CodeSelectors::Checked(&[]),
                [(
                    OsString::from("LD_PRELOAD"),
                    value.as_os_str().to_os_string(),
                )],
                &outside_stage_writable,
            );
            command
                .get_envs()
                .any(|(name, now)| name == OsStr::new("LD_PRELOAD") && now.is_none())
        };

        assert!(!judged(&planted), "nothing is recorded yet");
        keep_out(&session);
        assert!(registered().contains(&session));
        assert!(judged(&planted));
        assert!(!judged(&genuine));
    }

    /// The regression it rejects: `may_be_run` accepting an option variable, an empty list, a
    /// relative path or a path with a separator for a program, or refusing a bare program name.
    #[test]
    fn may_be_run_holds_for_nothing_in_an_option_variable_and_nothing_in_an_empty_list() {
        let anything = |_: &Path| true;

        assert!(!may_be_run(Names::Options, Path::new("/safe"), &anything));
        assert!(!may_be_run(Names::Directories, Path::new(""), &anything));
        assert!(!may_be_run(
            Names::Directory,
            Path::new("relative"),
            &anything
        ));
        assert!(!may_be_run(Names::Program, Path::new("a/b"), &anything));
        assert!(may_be_run(
            Names::Program,
            Path::new("python3"),
            &|_: &Path| { false }
        ));
    }

    /// SANDBOX-30. The regression it rejects: a D-Bus address judged as a file (a socket is not a
    /// regular file, so every address would be removed), as options (the same), or by its text
    /// without the path, so `unix:path=/stage/bus` is kept; or an entry the check cannot place
    /// kept, such as an abstract socket, a `tcp:` address, a `%`-escaped path, a repeated `path` or
    /// one entry of a `;` list that is a stage's.
    #[cfg(unix)]
    #[test]
    fn a_bus_address_holds_only_when_every_entry_is_a_socket_outside_the_stage() {
        let outside = |path: &Path| path.starts_with("/safe");
        let judged = |value: &str| may_be_run(Names::BusAddress, Path::new(value), &outside);

        assert!(judged("unix:path=/safe/run/bus"));
        assert!(judged("unix:path=/safe/run/bus,guid=0123abcd"));
        assert!(judged("unix:guid=0123abcd,path=/safe/run/bus"));
        assert!(judged("unix:runtime=yes"));
        assert!(judged("unix:path=/safe/a;unix:path=/safe/b"));

        assert!(!judged("unix:path=/stage/run/bus"));
        assert!(!judged("unix:path=/safe/a;unix:path=/stage/b"));
        assert!(!judged("unix:path=bus"));
        assert!(!judged("unix:path=/safe/%2e%2e/stage/bus"));
        assert!(!judged("unix:path=/safe/a,path=/stage/b"));
        assert!(!judged("unix:path=/safe/a,runtime=yes"));
        assert!(!judged("unix:runtime=no"));
        assert!(!judged("unix:abstract=/tmp/dbus-x"));
        assert!(!judged("unix:dir=/safe/run"));
        assert!(!judged("unix:tmpdir=/safe"));
        assert!(!judged("tcp:host=localhost,port=1"));
        assert!(!judged("launchd:env=DBUS_LAUNCHD_SESSION_BUS_SOCKET"));
        assert!(!judged("unix:"));
        assert!(!judged("unix"));
        assert!(!judged(""));
        assert!(!judged("unix:path=/safe/a;"));
        assert!(!may_be_run(
            Names::BusAddress,
            Path::new("unix:path=/safe/a"),
            &|_: &Path| false
        ));
    }

    /// SANDBOX-30. The regression it rejects: a bus address that is not text judged by its lossy
    /// rendering, so `unix:path=/safe/run/bus` followed by a byte that is not UTF-8 is read as a
    /// path under `/safe` and kept. The same text with the replacement character written out is a
    /// path of its own, and is kept.
    #[cfg(unix)]
    #[test]
    fn a_bus_address_that_is_not_text_is_not_judged_by_its_lossy_rendering() {
        use std::os::unix::ffi::OsStrExt;
        let outside = |path: &Path| path.starts_with("/safe");

        assert!(!may_be_run(
            Names::BusAddress,
            Path::new(OsStr::from_bytes(b"unix:path=/safe/run/bus\xff")),
            &outside
        ));
        assert!(may_be_run(
            Names::BusAddress,
            Path::new("unix:path=/safe/run/bus\u{fffd}"),
            &outside
        ));
    }

    /// SANDBOX-30. The regression it rejects: a `BROWSER` judged as one program name, so
    /// `firefox %s` or `a:b` is refused, or judged only by its first entry or its first word, so
    /// `firefox:/stage/x`, `firefox --new-window`, `sh -c x` or `$(x)` is kept and `xdg-open` runs
    /// it as shell text.
    #[cfg(unix)]
    #[test]
    fn a_list_of_commands_holds_only_when_every_entry_is_one_program_alone_or_with_a_placeholder() {
        let outside = |path: &Path| path.starts_with("/safe");
        let judged = |value: &str| may_be_run(Names::Commands, Path::new(value), &outside);

        assert!(judged("firefox"));
        assert!(judged("firefox %s"));
        assert!(judged("firefox:chromium %s:/safe/bin/w3m"));
        assert!(judged("/safe/bin/firefox %s"));

        assert!(!judged(""));
        assert!(!judged("firefox:/stage/firefox"));
        assert!(!judged("/stage/firefox %s"));
        assert!(!judged("firefox:"));
        assert!(!judged("firefox --new-window %s"));
        assert!(!judged("firefox %s %s"));
        assert!(!judged("sh -c x"));
        assert!(!judged("firefox;x %s"));
        assert!(!judged("firefox&x"));
        assert!(!judged("$(x) %s"));
        assert!(!judged("`x`"));
        assert!(!judged("fire'fox'"));
        assert!(!judged("firefox\n"));
        assert!(!judged("%s"));
        assert!(!judged("./firefox"));

        // Each character a shell reads, alone in an entry that is otherwise a bare name: before,
        // after and before the placeholder. Dropping one from the rejected set keeps the entry,
        // because a bare name has only to avoid a separator.
        for character in "\"'\\`$;&|<>(){}*?[]!#~%^".chars() {
            for value in [
                format!("fire{character}fox"),
                format!("firefox{character}"),
                format!("firefox{character} %s"),
            ] {
                assert!(!judged(&value), "{value:?} was kept");
            }
        }
        for character in ['\t', '\n', '\r', '\u{0}', '\u{1b}', '\u{7f}', ' ', '\u{a0}'] {
            let value = format!("fire{character}fox");
            assert!(!judged(&value), "{value:?} was kept");
        }
        // An entry that is not text is not judged by its lossy rendering, which is a name that
        // would be kept. The same text with the replacement character written out is a name.
        #[cfg(unix)]
        {
            use std::os::unix::ffi::OsStrExt;
            for value in [&b"fire\xffox"[..], &b"/safe/bin/fire\xffox %s"[..]] {
                assert!(
                    !may_be_run(
                        Names::Commands,
                        Path::new(OsStr::from_bytes(value)),
                        &outside
                    ),
                    "{value:?} was kept"
                );
            }
            assert!(judged("fire\u{fffd}ox"));
            assert!(judged("/safe/bin/fire\u{fffd}ox %s"));
        }
    }

    /// `python_user_site_may_be_written` for a start holding `held`, when `session` is the one
    /// directory a stage may write.
    #[cfg(unix)]
    fn user_site_writable(held: &[(&str, &Path)], session: &Path) -> bool {
        let row = session.to_path_buf();
        let rows = std::slice::from_ref(&row);
        let held: Vec<(OsString, OsString)> = held
            .iter()
            .map(|(name, value)| (OsString::from(name), value.as_os_str().to_os_string()))
            .collect();
        python_user_site_may_be_written(&held, &Judge::given(rows, &[]))
    }

    /// SANDBOX-30. The regression it rejects: judging only whether `HOME` itself is outside the
    /// directories a stage may write, so a `HOME` outside them passes while `~/.local`, where Python
    /// reads `usercustomize.py` and `.pth` files from, is a link into one. A `HOME` with no such
    /// directory is judged by `HOME`, so one a stage may not write is not reported as writable.
    #[cfg(unix)]
    #[test]
    fn the_user_site_is_writable_when_home_or_what_it_reads_under_home_is_a_stage_directory() {
        let session = scratch_dir("programs-usersite-home-session");
        let safe = scratch_dir("programs-usersite-home-safe");
        let home = scratch_dir("programs-usersite-home-home");

        assert!(user_site_writable(&[("HOME", &session)], &session));
        assert!(!user_site_writable(&[("HOME", &safe)], &session));
        assert!(!user_site_writable(&[("HOME", &home)], &session));
        std::fs::create_dir_all(home.join(".local")).unwrap();
        assert!(!user_site_writable(&[("HOME", &home)], &session));
        std::fs::remove_dir_all(home.join(".local")).unwrap();
        std::os::unix::fs::symlink(&session, home.join(".local")).unwrap();
        assert!(user_site_writable(&[("HOME", &home)], &session));
    }

    /// SANDBOX-30. The regression it rejects: reading no `HOME` as a directory no stage may write,
    /// or a relative `HOME` as one, so the interpreter's user site is left on when nothing says
    /// where it is.
    #[cfg(unix)]
    #[test]
    fn the_user_site_is_writable_when_the_home_is_not_held_or_not_absolute() {
        let session = scratch_dir("programs-usersite-nohome-session");

        assert!(user_site_writable(&[], &session));
        assert!(user_site_writable(&[("HOME", Path::new("home"))], &session));
    }

    /// SANDBOX-30. The regression it rejects: ignoring `PYTHONUSERBASE`, so a user base a person
    /// moved outside every stage directory is switched off for a `HOME` a stage may write, or one a
    /// stage may write is judged as if the start kept it, when the start removes it and Python
    /// falls back to `~/.local`.
    #[cfg(unix)]
    #[test]
    fn the_user_base_variable_decides_only_when_a_start_keeps_it() {
        let session = scratch_dir("programs-usersite-base-session");
        let safe = scratch_dir("programs-usersite-base-safe");
        let home = scratch_dir("programs-usersite-base-home");
        let planted = session.join("base");

        assert!(!user_site_writable(
            &[("HOME", &session), ("PYTHONUSERBASE", &safe)],
            &session
        ));
        assert!(user_site_writable(
            &[("HOME", &session), ("PYTHONUSERBASE", &planted)],
            &session
        ));
        assert!(!user_site_writable(
            &[("HOME", &home), ("PYTHONUSERBASE", &planted)],
            &session
        ));
        assert!(user_site_writable(
            &[("HOME", &session), ("PYTHONUSERBASE", Path::new("base"))],
            &session
        ));
    }

    /// SANDBOX-30: the account's directory and `PYTHONUSERBASE` are judged by the bytes of their
    /// values, and the directory named by a lossy rendering of a value is another one
    /// ([PATH-003]). The stage directory's name is not text, and a directory named by its lossy
    /// rendering is not a stage directory. The regression it rejects is judging a value through
    /// `to_string_lossy`, which reads each stage directory below as its lookalike and each
    /// lookalike as the stage directory.
    ///
    /// [PATH-003]: ../../../docs/best-practices/paths.md
    #[cfg(target_os = "linux")]
    #[test]
    fn the_user_site_is_judged_by_the_bytes_of_home_and_the_user_base_and_not_by_their_lossy_lookalikes()
     {
        use std::os::unix::ffi::OsStrExt;
        let parent = scratch_dir("programs-usersite-bytes");
        let session = parent.join(OsStr::from_bytes(b"w\xff"));
        let lookalike = parent.join("w\u{FFFD}");
        std::fs::create_dir_all(&session).unwrap();
        std::fs::create_dir_all(&lookalike).unwrap();

        // `HOME` is the directory a stage may write, or the directory named by its lossy rendering.
        assert!(user_site_writable(&[("HOME", &session)], &session));
        assert!(!user_site_writable(&[("HOME", &lookalike)], &session));

        // `HOME` is outside every stage directory and `.local`, where the user site is, leads into
        // one, so the path under `HOME` decides. The home whose name is its lookalike has a
        // `.local` of its own that a stage may not write.
        let home = parent.join(OsStr::from_bytes(b"h\xff"));
        let home_lookalike = parent.join("h\u{FFFD}");
        std::fs::create_dir_all(&home).unwrap();
        std::fs::create_dir_all(home_lookalike.join(".local")).unwrap();
        std::os::unix::fs::symlink(&session, home.join(".local")).unwrap();
        assert!(user_site_writable(&[("HOME", &home)], &session));
        assert!(!user_site_writable(&[("HOME", &home_lookalike)], &session));

        // `PYTHONUSERBASE` with no `HOME` held: a base that is a stage directory is not kept, so
        // the account's directory decides and, not being held, counts as writable. The base named
        // by the lossy rendering is outside every stage directory and is kept.
        assert!(user_site_writable(
            &[("PYTHONUSERBASE", &session)],
            &session
        ));
        assert!(!user_site_writable(
            &[("PYTHONUSERBASE", &lookalike)],
            &session
        ));
    }

    /// The regression it rejects: setting `PYTHONNOUSERSITE` for every start, which turns off the
    /// packages a person installed with `pip install --user`, or never setting it.
    #[cfg(unix)]
    #[test]
    fn the_user_site_is_turned_off_only_for_a_start_whose_user_site_a_stage_may_write() {
        let session = scratch_dir("programs-usersite-env-session");
        let safe = scratch_dir("programs-usersite-env-safe");
        let row = session.clone();
        let rows = std::slice::from_ref(&row);
        let sets_it = |home: &Path| {
            let held = vec![(OsString::from("HOME"), home.as_os_str().to_os_string())];
            let mut command = Command::new("/usr/bin/true");
            python_user_site_off_when_writable(&mut command, &held, &Judge::given(rows, &[]));
            command
                .get_envs()
                .any(|(name, value)| name == "PYTHONNOUSERSITE" && value == Some(OsStr::new("1")))
        };

        assert!(sets_it(&session));
        assert!(!sets_it(&safe));
    }

    /// SANDBOX-30. The regression it rejects: the user base judged only by whether it lies inside a
    /// row, so a session opened on the site, or on a directory between the base and the site, leaves
    /// `PYTHONNOUSERSITE` unset and a `usercustomize.py` the stage wrote runs in the next start.
    /// Each row is the derived site, a directory between the base and the site, and the base
    /// itself, for the default base under `HOME` and for a kept `PYTHONUSERBASE`. A row beside
    /// the base is the control.
    #[cfg(unix)]
    #[test]
    fn the_user_site_is_writable_when_a_stage_directory_is_inside_the_user_base() {
        let parent = scratch_dir("programs-usersite-inside");
        let safe = scratch_dir("programs-usersite-inside-safe");
        let home = parent.join("home");
        let relative = Path::new("lib").join("python3.14").join("site-packages");
        let default_site = home.join(".local").join(&relative);
        let base = parent.join("base");
        let kept_site = base.join(&relative);
        std::fs::create_dir_all(&default_site).unwrap();
        std::fs::create_dir_all(&kept_site).unwrap();
        let beside = home.join(".config");
        std::fs::create_dir_all(&beside).unwrap();

        for row in [
            default_site.clone(),
            home.join(".local").join("lib"),
            home.join(".local"),
        ] {
            assert!(
                user_site_writable(&[("HOME", &home)], &row),
                "HOME with a row at {}",
                row.display()
            );
        }
        assert!(!user_site_writable(&[("HOME", &home)], &beside));
        // A `PYTHONUSERBASE` that holds a row is not kept by the start, so Python falls back to
        // `~/.local` and that is judged. Here `~/.local` is a link to the same base, so each row
        // inside the base makes the user site writable. An implementation that keeps the base
        // because it lies outside every row returns "not writable" for all three.
        let linked = scratch_dir("programs-usersite-inside-linked");
        std::os::unix::fs::symlink(&base, linked.join(".local")).unwrap();
        for row in [kept_site.clone(), base.join("lib"), base.clone()] {
            assert!(
                user_site_writable(&[("HOME", &linked), ("PYTHONUSERBASE", &base)], &row),
                "PYTHONUSERBASE with a row at {}",
                row.display()
            );
        }
        assert!(!user_site_writable(
            &[("HOME", &linked), ("PYTHONUSERBASE", &base)],
            &beside
        ));
        assert!(!user_site_writable(
            &[("HOME", &safe), ("PYTHONUSERBASE", &base)],
            &beside
        ));
    }
}

/// The record of directories a stage may write, which a later process reads (SANDBOX-30): what is
/// handed to it, what is read from it, and what each way of reading it gives the lookups.
#[cfg(test)]
mod record_tests {
    use super::*;
    use std::cell::RefCell;

    /// An empty directory of its own under the scratch root, canonical so the line a test expects
    /// is the line that is written.
    fn fresh(name: &str) -> PathBuf {
        let directory = crate::testutil::scratch_dir(&format!("programs-record-{name}"));
        let _ = std::fs::remove_dir_all(&directory);
        std::fs::create_dir_all(&directory).unwrap();
        directory.canonicalize().unwrap()
    }

    /// The lines the closure hands to the sink it is given, as the bytes the sink receives.
    fn handed_on_as_bytes(record: impl FnOnce(Sink<'_>)) -> Vec<Vec<u8>> {
        let lines = RefCell::new(Vec::new());
        record(&|line: &[u8]| {
            lines.borrow_mut().push(line.to_vec());
            Ok(())
        });
        lines.into_inner()
    }

    /// [`handed_on_as_bytes`] for a test whose paths are text, so a line that is not text fails it.
    fn handed_on(record: impl FnOnce(Sink<'_>)) -> Vec<String> {
        handed_on_as_bytes(record)
            .into_iter()
            .map(|line| String::from_utf8(line).expect("a line of text"))
            .collect()
    }

    #[cfg(unix)]
    fn executable(directory: &Path, name: &str) -> PathBuf {
        use std::os::unix::fs::PermissionsExt;
        std::fs::create_dir_all(directory).unwrap();
        let file = directory.join(name);
        std::fs::write(&file, "#!/bin/sh\n").unwrap();
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o755)).unwrap();
        file
    }

    /// A directory is one line however often it is recorded. Rejects a record that appends on
    /// every call, which grows the file by a line for every plan a session starts.
    #[test]
    fn a_directory_is_handed_to_the_record_once_however_often_it_is_recorded() {
        let directory = fresh("once");

        let lines = handed_on(|sink| {
            keep_out_handing_on(&directory, Some(sink));
            keep_out_handing_on(&directory, Some(sink));
        });

        assert_eq!(lines, [format!("directory\t{}\n", directory.display())]);
    }

    /// The directory a session opens is handed on and the checkout above it is left out of this
    /// process's lookups and not handed on. Rejects a record that holds the checkout, which would
    /// leave the `bin` of a checkout that holds the account's home out of every later search.
    #[test]
    fn the_checkout_holding_a_directory_is_left_out_but_not_handed_to_the_record() {
        let repo = fresh("checkout");
        let here = repo.join("sub");
        std::fs::create_dir_all(&here).unwrap();
        std::fs::create_dir_all(repo.join(".git")).unwrap();

        let lines = handed_on(|sink| keep_out_with_checkout_handing_on(&here, Some(sink)));

        assert_eq!(lines, [format!("directory\t{}\n", here.display())]);
        assert!(registered().contains(&repo), "this process left it out");
    }

    /// A row that came with the whole machine is handed on in a class of its own, and a record of
    /// that class leaves `/usr/bin` searched where a plain row for `/usr` leaves it out. Rejects a
    /// record that holds machine rows as plain rows, which leaves the system's programs out of
    /// every later search under bypass.
    #[cfg(unix)]
    #[test]
    fn a_row_that_came_with_the_machine_is_handed_on_in_its_own_class_and_judged_where_the_account_can_write()
     {
        let row = fresh("machine");
        let lines = handed_on(|sink| keep_out_where_writable_handing_on(&row, Some(sink)));
        assert_eq!(
            lines,
            [format!("where-the-account-can\t{}\n", row.display())]
        );

        // A system where the account owns part of this tree has no program to test with.
        if the_account_owns_or_can_write(Path::new("/usr/bin"))
            || the_account_owns_or_can_write(Path::new("/usr/bin/env"))
        {
            return;
        }
        let env = OsStr::new("env");
        let path = OsStr::new("/usr/bin");
        let machine = parse_record(b"where-the-account-can\t/usr\n");
        let plain = parse_record(b"directory\t/usr\n");
        assert_eq!(
            find_in_with(env, path, &machine.anywhere, &machine.where_the_account_can),
            Some(PathBuf::from("/usr/bin/env")),
            "a machine row left the system's programs out"
        );
        assert_eq!(
            find_in_with(env, path, &plain.anywhere, &plain.where_the_account_can),
            None,
            "the control: a plain row for /usr leaves /usr/bin out"
        );
    }

    /// The system temporary directory and what is in it are not handed on, where a directory
    /// outside it is. Rejects a record that grows by a line for every session's scratch directory.
    #[test]
    fn nothing_in_the_system_temporary_directory_is_handed_on() {
        let temporary = std::env::temp_dir();
        let inside = temporary.join(format!("bravebot-record-{}", std::process::id()));

        let lines = handed_on(|sink| {
            keep_out_handing_on(&temporary, Some(sink));
            keep_out_handing_on(&inside, Some(sink));
        });

        assert_eq!(lines, Vec::<String>::new());
    }

    /// A path a line cannot carry is not handed on: a relative one and one with a line break in it,
    /// whether a line feed or a carriage return. Each is still left out of this process's lookups,
    /// so the process that opened it is the only one that leaves it out. Rejects a record that
    /// holds a name split in two by a line break, and an in-process list that drops what the record
    /// cannot hold. A name that is not UTF-8 is not among them on Unix, where a line carries its
    /// bytes (`a_directory_whose_path_is_not_text_is_handed_on_as_its_bytes`).
    #[test]
    fn a_path_a_line_cannot_carry_is_not_handed_on() {
        let kept = fresh("carried");
        let refused = [
            PathBuf::from("relative/directory"),
            kept.join("line\nbreak"),
            kept.join("carriage\rreturn"),
        ];
        let lines = handed_on(|sink| {
            for directory in &refused {
                keep_out_handing_on(directory, Some(sink));
            }
            keep_out_handing_on(&kept, Some(sink));
        });

        assert_eq!(lines, [format!("directory\t{}\n", kept.display())]);
        let left_out = registered();
        for directory in &refused {
            assert!(
                left_out.contains(directory),
                "{} was not left out of this process's lookups",
                directory.display()
            );
        }
    }

    /// A directory whose path is not UTF-8 is handed on as its bytes, apart from the directory
    /// whose name is the replacement-character rendering of it, and a record that holds the bytes
    /// leaves the first out and not the second. Rejects a record written with `to_str()` or a lossy
    /// rendering, which leaves a directory a stage wrote into searched by every later process or
    /// names a directory nobody recorded. The names are built in memory, so this runs where the
    /// file system cannot hold them.
    #[cfg(unix)]
    #[test]
    fn a_directory_whose_path_is_not_text_is_handed_on_as_its_bytes() {
        use std::os::unix::ffi::OsStrExt;
        let invalid = PathBuf::from(OsStr::from_bytes(b"/bravebot-record-bytes/tool-\xff"));
        let lookalike = PathBuf::from("/bravebot-record-bytes/tool-\u{FFFD}");
        assert_ne!(invalid, lookalike);

        let lines = handed_on_as_bytes(|sink| {
            keep_out_handing_on(&invalid, Some(sink));
            keep_out_handing_on(&lookalike, Some(sink));
        });

        assert_eq!(
            lines,
            [
                b"directory\t/bravebot-record-bytes/tool-\xff\n".to_vec(),
                "directory\t/bravebot-record-bytes/tool-\u{FFFD}\n"
                    .as_bytes()
                    .to_vec(),
            ]
        );
        assert_ne!(lines[0], lines[1]);
        assert_eq!(
            parse_record(&lines.concat()).anywhere,
            [invalid, lookalike],
            "the lines do not read back as the two directories"
        );
    }

    /// A record that holds the bytes of a path that is not UTF-8 reads back as that path and not as
    /// the one its lossy rendering spells. Rejects a reader that takes the line through
    /// `from_utf8`, which skips the directory, and one that reads it lossily, which leaves out the
    /// lookalike and not the directory. Another record line that is text is read beside it.
    #[cfg(unix)]
    #[test]
    fn a_record_with_a_path_that_is_not_text_loads_that_path_and_not_its_lookalike() {
        use std::os::unix::ffi::OsStrExt;
        let invalid = PathBuf::from(OsStr::from_bytes(
            b"/bravebot-record-loaded-bytes/tool-\xff",
        ));
        let lookalike = PathBuf::from("/bravebot-record-loaded-bytes/tool-\u{FFFD}");
        let text = PathBuf::from("/bravebot-record-loaded-bytes/text");
        let mut contents = b"directory\t/bravebot-record-loaded-bytes/tool-\xff\n".to_vec();
        contents
            .extend_from_slice(b"where-the-account-can\t/bravebot-record-loaded-bytes/tool-\xff\n");
        contents.extend_from_slice(b"directory\t/bravebot-record-loaded-bytes/text\n");

        let record = parse_record(&contents);
        assert_eq!(record.anywhere, [invalid.clone(), text.clone()]);
        assert_eq!(record.where_the_account_can, std::slice::from_ref(&invalid));

        load_record(&contents);
        let left_out = registered();
        assert!(left_out.contains(&invalid), "{left_out:?}");
        assert!(left_out.contains(&text), "{left_out:?}");
        assert!(
            !left_out.contains(&lookalike),
            "the lookalike was left out: {left_out:?}"
        );
        let earlier = recorded_earlier();
        assert!(earlier.contains(&invalid) && !earlier.contains(&lookalike));
    }

    /// A program a stage planted in a directory whose path is not UTF-8 is not found after the
    /// record that names the directory is loaded, and the program in the directory whose name is
    /// the replacement-character rendering of it still is. Rejects a record that cannot hold the
    /// directory, which leaves the planted program found by every later process, and a loader that
    /// leaves out the lookalike. The file system must hold the name, so this runs on Linux only.
    #[cfg(target_os = "linux")]
    #[test]
    fn a_program_planted_in_a_directory_that_is_not_text_is_not_found_once_it_is_recorded() {
        use std::os::unix::ffi::OsStrExt;
        let root = fresh("lookup-bytes");
        let invalid = root.join(OsStr::from_bytes(b"tools-\xff"));
        let lookalike = root.join("tools-\u{FFFD}");
        let planted = executable(&invalid.join("bin"), "bravebot-bytes-probe");
        let installed = executable(&lookalike.join("bin"), "bravebot-bytes-probe");
        let program = OsStr::new("bravebot-bytes-probe");
        let path = std::env::join_paths([invalid.join("bin"), lookalike.join("bin")]).unwrap();
        assert_eq!(find_on(program, &path), Some(planted), "nothing loaded yet");

        let lines = handed_on_as_bytes(|sink| hand_on(Held::Anywhere, &invalid, Some(sink)));
        assert_eq!(lines.len(), 1, "the directory was not handed on");
        load_record(&lines.concat());

        assert_eq!(find_on(program, &path), Some(installed));
    }

    /// A line that is not a known word, has no tab or names a relative path is skipped when it
    /// holds bytes that are not text, as it is when it is text, and the lines after it are read.
    /// Rejects a reader that stops at the first line that is not text.
    #[cfg(unix)]
    #[test]
    fn a_bad_line_that_is_not_text_does_not_stop_the_lines_after_it() {
        let mut contents = b"\xff\xfe\ndirectory\t\xff\xfe\nunknown\t/x-\xff\n".to_vec();
        contents.extend_from_slice(b"directory\t/after-the-bad-lines\n");

        let record = parse_record(&contents);

        assert_eq!(record.anywhere, [PathBuf::from("/after-the-bad-lines")]);
        assert_eq!(record.where_the_account_can, Vec::<PathBuf>::new());
    }

    /// A record that is malformed adds only the lines that can be read, in the class each names.
    /// Rejects a reader that stops at the first bad line, one that reads a relative path, and one
    /// that reads a line with a word it does not know. The paths begin with a drive on Windows,
    /// where `/a` is not absolute.
    #[test]
    fn a_record_adds_only_the_lines_that_can_be_read() {
        let root = if cfg!(windows) { "C:" } else { "" };
        let record = parse_record(
            format!(
                "garbage\n\ndirectory\t\ndirectory\trelative\nunknown\t{root}/x\ndirectory\t{root}/a\n\
                 where-the-account-can\t{root}/b\ndirectory {root}/with-a-space\n"
            )
            .as_bytes(),
        );

        assert_eq!(record.anywhere, [PathBuf::from(format!("{root}/a"))]);
        assert_eq!(
            record.where_the_account_can,
            [PathBuf::from(format!("{root}/b"))]
        );
        assert_eq!(parse_record(b""), Record::default());
    }

    /// A record is read to its line bound and its byte bound. Rejects a reader with no bound, which
    /// reads a file that grew or was filled whole at the start of every command.
    #[test]
    fn a_record_is_read_to_its_bounds() {
        let root = if cfg!(windows) { "C:" } else { "" };
        let many: String = (0..RECORD_MOST_LINES + 10)
            .map(|index| format!("directory\t{root}/d{index}\n"))
            .collect();
        assert_eq!(
            parse_record(many.as_bytes()).anywhere.len(),
            RECORD_MOST_LINES
        );

        let path = format!("{root}/{}", "a".repeat(1000));
        let long: String = (0..RECORD_MOST_BYTES / 1000 + 50)
            .map(|_| format!("directory\t{path}\n"))
            .collect();
        let read = parse_record(long.as_bytes()).anywhere.len();
        assert!(read > 0 && read * 1000 <= RECORD_MOST_BYTES, "{read}");
        assert!(read < long.lines().count(), "every line was read");
    }

    /// A directory reached through a link is handed on under both of its spellings, the one it was
    /// given and the one it resolves to, because a `PATH` entry may reach it by either. Rejects a
    /// record that holds the first spelling alone, which a later process leaves the other spelling
    /// of the same directory searched by.
    #[cfg(unix)]
    #[test]
    fn a_directory_reached_through_a_link_is_handed_on_under_both_spellings() {
        let real = fresh("spelled-real");
        let link = fresh("spelled-parent").join("link");
        std::os::unix::fs::symlink(&real, &link).unwrap();

        let lines = handed_on(|sink| keep_out_handing_on(&link, Some(sink)));

        assert_eq!(
            lines,
            [
                format!("directory\t{}\n", link.display()),
                format!("directory\t{}\n", real.display()),
            ]
        );
    }

    /// A line the record could not write is handed on again the next time the directory is
    /// recorded, and a line it wrote is not. Rejects a record that counts a failed write as made,
    /// which leaves a directory out of the record for as long as the process lives.
    #[test]
    fn a_line_the_record_could_not_write_is_handed_on_again() {
        let directory = fresh("retried");
        let attempts = RefCell::new(Vec::new());
        let sink = |line: &[u8]| {
            attempts.borrow_mut().push(line.to_vec());
            if attempts.borrow().len() == 1 {
                Err(std::io::Error::other("the record could not be written"))
            } else {
                Ok(())
            }
        };

        keep_out_handing_on(&directory, Some(&sink));
        keep_out_handing_on(&directory, Some(&sink));
        keep_out_handing_on(&directory, Some(&sink));

        let line = format!("directory\t{}\n", directory.display()).into_bytes();
        assert_eq!(*attempts.borrow(), [line.clone(), line]);
    }

    /// A recorded directory that no longer exists leaves out what is in it and nothing else.
    /// Rejects a lookup that fails or panics on it, and one that drops the `PATH` entries behind
    /// it.
    #[cfg(unix)]
    #[test]
    fn a_recorded_directory_that_no_longer_exists_costs_the_lookup_nothing_else() {
        let root = fresh("gone");
        let gone = root.join("gone");
        let installed = executable(&root.join("installed"), "bravebot-record-probe");
        let record = parse_record(format!("directory\t{}\n", gone.display()).as_bytes());
        let path = std::env::join_paths([gone.join("bin"), root.join("installed")]).unwrap();

        assert_eq!(
            find_in_with(
                OsStr::new("bravebot-record-probe"),
                &path,
                &record.anywhere,
                &[]
            ),
            Some(installed)
        );
    }

    /// A record that names a machine row, loaded by a later process, leaves the system's programs
    /// searched where a plain row for the same directory leaves them out. Rejects a loader that
    /// files a machine row with the plain rows, which a later process under bypass would read as a
    /// directory a stage wrote and leave `/usr/bin` out of every search by. The program in
    /// `/usr/bin` is the control that the search finds it before the record is read.
    #[cfg(unix)]
    #[test]
    fn a_loaded_machine_row_leaves_the_system_programs_searched() {
        // A system where the account owns part of this tree has no program to test with.
        if the_account_owns_or_can_write(Path::new("/usr/bin"))
            || the_account_owns_or_can_write(Path::new("/usr/bin/env"))
        {
            return;
        }
        let env = OsStr::new("env");
        let path = OsStr::new("/usr/bin");
        assert_eq!(
            find_on(env, path),
            Some(PathBuf::from("/usr/bin/env")),
            "the control: nothing is loaded yet"
        );

        load_record(b"where-the-account-can\t/usr\n");

        assert_eq!(
            find_on(env, path),
            Some(PathBuf::from("/usr/bin/env")),
            "a loaded machine row left the system's programs out"
        );
        assert!(
            !registered().contains(&PathBuf::from("/usr")),
            "a machine row was filed with the plain rows"
        );
    }

    /// Loading a record leaves its directories out of every lookup and removes none this process
    /// recorded. Rejects a load that replaces the process's own record, and one that adds the
    /// directory to a record the lookup does not read. The program a stage planted in the loaded
    /// directory is not found where the installed one behind it is, and where nothing was loaded
    /// the planted one is found, which shows the lookup would take it.
    #[cfg(unix)]
    #[test]
    fn loading_a_record_leaves_its_directories_out_and_removes_none_this_process_recorded() {
        let tools = fresh("loaded-tools");
        let own = fresh("loaded-own");
        let installed = executable(
            &fresh("loaded-installed").join("bin"),
            "bravebot-loaded-probe",
        );
        let planted = executable(&tools.join("bin"), "bravebot-loaded-probe");
        let program = OsStr::new("bravebot-loaded-probe");
        let path =
            std::env::join_paths([tools.join("bin"), installed.parent().unwrap().into()]).unwrap();
        keep_out(&own);

        assert_eq!(find_on(program, &path), Some(planted), "nothing loaded yet");

        load_record(format!("directory\t{}\n", tools.display()).as_bytes());
        load_record(b"");

        assert_eq!(find_on(program, &path), Some(installed));
        assert!(
            registered().contains(&own),
            "a load removed a recorded directory"
        );
    }

    /// A directory taken from the record is not handed on again, and only the plain class is among
    /// the directories an earlier process let a stage write. Rejects a process that appends every
    /// directory it read to the record it read it from, and a machine row counted as a directory a
    /// stage wrote.
    #[test]
    fn a_loaded_directory_is_not_handed_on_again_and_a_machine_row_is_not_one_a_stage_wrote() {
        let plain = fresh("loaded-plain");
        let machine = fresh("loaded-machine");

        load_record(
            format!(
                "directory\t{}\nwhere-the-account-can\t{}\n",
                plain.display(),
                machine.display()
            )
            .as_bytes(),
        );

        let lines = handed_on(|sink| {
            keep_out_handing_on(&plain, Some(sink));
            keep_out_where_writable_handing_on(&machine, Some(sink));
        });
        assert_eq!(lines, Vec::<String>::new());
        let earlier = recorded_earlier();
        assert!(earlier.contains(&plain));
        assert!(!earlier.contains(&machine));
    }
}
