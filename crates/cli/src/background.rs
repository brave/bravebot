//! `bravebot sessions`, `--bg`, `attach`, `reply` and `logs`: the sessions that keep running after
//! the terminal closes (BG-1, BG-2, BG-5, BG-9, BG-10, BG-11, BG-16, BG-19).
//!
//! Everything *decided* here is a thing the person typed, a fact about a process, or a word from a
//! fixed set. The roster has no field for anything else (BG-4), so there is nothing in it to
//! decide from that a model or a tool wrote. `logs` is the one place that *carries* content past
//! that line without deciding anything from it: what a session wrote is read off its socket and
//! given to standard output, with its control characters pictured when that is a terminal, and
//! never read back as a word to act on (BG-19).

use crate::exit::{Ending, fail};
use bravebot_i18n::t;
use bravebot_session::jobs::{
    Lookup, Mode, Removed, Roster, STOP_GRACE, Seen, StartError, State, Stopped,
};
use bravebot_session::listing::{Reader, Task};
use bravebot_tui::sessions_view::{Choice, Row};
use std::io::{IsTerminal, Write};
use std::path::{Component, Path, PathBuf};
use std::process::ExitCode;

/// The characters of an id a line shows, which is enough to name it to `attach` and `reply`.
const ID_SHOWN: usize = 8;

/// `bravebot sessions [--json] [--cwd <path>]` and `bravebot sessions stop <id>`.
///
/// The bare word is the roster of background sessions, which is what it has always been. The
/// sessions recorded for a directory are a separate listing under `list` (CLI-32).
pub(crate) fn sessions(args: &[String]) -> ExitCode {
    if wants_the_view(
        args,
        std::io::stdin().is_terminal(),
        std::io::stdout().is_terminal(),
        std::io::stderr().is_terminal(),
    ) {
        return match filter_of(args) {
            Ok(under) => view(under.as_deref()),
            Err(code) => code,
        };
    }
    if let Some(request) = request_of(args) {
        return match filter_of(args) {
            Ok(under) => list(request.as_json, under.as_deref()),
            Err(code) => code,
        };
    }
    match args {
        [word, id] if word == "stop" => stop(id),
        [word, id] if word == "rm" => rm(id),
        [word, rest @ ..] if word == "import" => crate::session_import::command(rest),
        [word, rest @ ..] if word == "search" => crate::session_search::command(rest),
        [word, rest @ ..] if word == "list" => crate::sessions_list::command(rest),
        [word, rest @ ..] if word == "delete" => crate::session_delete::delete(rest),
        [word, rest @ ..] if word == "purge" => crate::session_delete::purge(rest),
        _ => fail(Ending::Argument, t!(sessions_usage)),
    }
}

/// The directory `sessions import`, `sessions search`, `sessions list`, `sessions delete` and
/// `sessions purge` look in: the one the person typed, or the current one. It has to exist and be a directory; a path that is not one is
/// an argument error.
pub(crate) fn project_directory(named: Option<PathBuf>) -> Result<PathBuf, ExitCode> {
    let directory = match named {
        Some(path) => path,
        None => match std::env::current_dir() {
            Ok(here) => here,
            Err(_) => return Err(fail(Ending::Failed, t!(cli_directory_unknown))),
        },
    };
    directory
        .canonicalize()
        .and_then(|resolved| {
            resolved
                .is_dir()
                .then_some(resolved)
                .ok_or(std::io::ErrorKind::NotADirectory.into())
        })
        .map_err(|_| {
            fail(
                Ending::Argument,
                // Drawn: the directory is a name the person's checkout is under (LAYER-3).
                t!(
                    sessions_import_no_project,
                    path = crate::progress::printable_path(&directory)
                ),
            )
        })
}

/// What `bravebot sessions` was asked to list: whether as JSON, and the directory the sessions are
/// limited to, as typed (BG-5).
#[derive(Debug, Default, PartialEq, Eq)]
struct Request {
    as_json: bool,
    under: Option<PathBuf>,
}

/// `--json` and `--cwd <path>`, each at most once and in either order, or none. Any other word, a
/// repeated flag and a `--cwd` with no path (or one that is empty or another flag) give `None`, so
/// they are refused and never guessed at.
fn request_of(words: &[String]) -> Option<Request> {
    let mut request = Request::default();
    let mut rest = words.iter();
    while let Some(word) = rest.next() {
        match word.as_str() {
            "--json" if !request.as_json => request.as_json = true,
            "--cwd" if request.under.is_none() => {
                let path = rest.next().filter(|path| !path.is_empty())?;
                if path.starts_with("--") {
                    return None;
                }
                request.under = Some(PathBuf::from(path));
            }
            _ => return None,
        }
    }
    Some(request)
}

/// The typed `--cwd` path made absolute and free of `.` and `..`, which is all the comparison of
/// BG-5 needs. Nothing is read from disk, so a link is not followed and a path that does not exist
/// is a directory no session started in.
fn resolved(typed: &Path, here: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for part in here.join(typed).components() {
        match part {
            Component::ParentDir => {
                out.pop();
            }
            Component::CurDir => {}
            other => out.push(other),
        }
    }
    out
}

/// The directory `--cwd` limits the list to, made absolute against the current directory, or the
/// ending when that cannot be found.
fn filter_of(args: &[String]) -> Result<Option<PathBuf>, ExitCode> {
    let Some(typed) = request_of(args).and_then(|request| request.under) else {
        return Ok(None);
    };
    match std::env::current_dir() {
        Ok(here) => Ok(Some(resolved(&typed, &here))),
        Err(_) => Err(fail(Ending::Failed, t!(cli_directory_unknown))),
    }
}

/// Whether `bravebot sessions` opens the list rather than printing lines (BG-16).
///
/// Standard error is checked as well: an attach from the list needs it to say why it cannot start.
/// `--cwd <path>` limits the list and opens it as the bare word does; `--json` and any other word
/// do not.
fn wants_the_view(
    args: &[String],
    input_is_terminal: bool,
    output_is_terminal: bool,
    error_is_terminal: bool,
) -> bool {
    request_of(args).is_some_and(|request| !request.as_json)
        && input_is_terminal
        && output_is_terminal
        && error_is_terminal
}

/// The rows now, for the sessions started under `under` where one is given. The roster is read and
/// filtered each time it is called, so the list on screen is refreshed with the same limit it was
/// opened with (BG-16).
fn rows_under(
    reader: &mut Reader,
    root: &Path,
    roster: Option<&Roster>,
    under: Option<&Path>,
) -> Vec<Row> {
    rows_of(&tasks_under(reader, root, roster, under))
}

/// What the list settled on, or the ending of the command where it settled nothing to attach to.
enum Opened {
    Attach(String),
    Done(ExitCode),
}

/// How an attachment ended. Only a line the person typed is `Detached`: the end of their input, a
/// session that ended and a connection that closed are `Left`, and a session that could not be
/// attached to is `Refused` with the ending that was already given for it.
#[derive(Debug)]
#[cfg_attr(
    not(unix),
    allow(dead_code, reason = "only the unix attachment ends so")
)]
enum Attachment {
    Detached,
    Left,
    Refused(ExitCode),
}

impl Attachment {
    /// The ending of `bravebot attach`, which leaves in each case.
    fn code(self) -> ExitCode {
        match self {
            Self::Detached | Self::Left => ExitCode::SUCCESS,
            Self::Refused(code) => code,
        }
    }
}

/// The list, and after each `/detach` typed in an attachment made from it the list again, with the
/// cursor on the session just left (BG-16). Any other ending of an attachment ends the command.
///
/// What decides to open the list again is `Attachment::Detached`, which only the person's typed
/// line sets; nothing the session sent is looked at.
fn browse(
    mut open: impl FnMut(Option<&str>) -> Opened,
    mut attach: impl FnMut(&str) -> Attachment,
) -> ExitCode {
    let mut left: Option<String> = None;
    loop {
        let id = match open(left.as_deref()) {
            Opened::Attach(id) => id,
            Opened::Done(code) => return code,
        };
        match attach(&id) {
            Attachment::Detached => left = Some(id),
            ended => return ended.code(),
        }
    }
}

/// The list grouped by state; Enter on a row attaches as `bravebot attach` does, and `/detach` there
/// opens the list again (BG-16).
fn view(under: Option<&Path>) -> ExitCode {
    let roster = Roster::readable();
    let mut reader = Reader::new();
    let root = bravebot_session::sessions::sessions_root().unwrap_or_default();
    let mut read = || rows_under(&mut reader, &root, roster.as_ref(), under);
    browse(
        |left| {
            let rows = read();
            if rows.is_empty() {
                return Opened::Done(list(false, under));
            }
            match bravebot_tui::sessions_view::run(rows, left, &mut read) {
                Ok(Choice::Attach(id)) => Opened::Attach(id),
                Ok(Choice::Leave) => Opened::Done(ExitCode::SUCCESS),
                Err(problem) => {
                    eprintln!("{}", t!(sessions_view_failed, problem = problem));
                    Opened::Done(list(false, under))
                }
            }
        },
        |id| attach_to(&[id.to_string()]),
    )
}

/// The sessions the roster knows, from the listing the Sessions screen is built from, so the two
/// agree on which sessions there are, what state each is in and what it is called (SCREEN-16).
///
/// With `under`, only the sessions whose roster entry says they started in that directory or
/// beneath it (BG-5). The entry's directory decides, as it does for `--json`, so the rows, the
/// lines and the JSON hold the same sessions for one directory.
fn tasks_under(
    reader: &mut Reader,
    root: &Path,
    roster: Option<&Roster>,
    under: Option<&Path>,
) -> Vec<Task> {
    let Some(roster) = roster else {
        return Vec::new();
    };
    let mut tasks = reader.roster(root, roster);
    if let Some(under) = under {
        let kept: std::collections::HashSet<String> =
            bravebot_session::jobs::only_under(roster.list(), under)
                .into_iter()
                .map(|seen| seen.job.id)
                .collect();
        tasks.retain(|task| kept.contains(&task.id));
    }
    tasks
}

/// The lines, or with `--json` the roster's own fields, limited to `under` where one is given. The
/// JSON is the roster as it is written (BG-4) with the state names of BG-6, which scripts read, and
/// not a view of the listing.
fn list(as_json: bool, under: Option<&Path>) -> ExitCode {
    let roster = Roster::readable();
    let mut out = std::io::stdout().lock();
    if as_json {
        let mut seen = roster
            .as_ref()
            .map(|roster| roster.list())
            .unwrap_or_default();
        if let Some(under) = under {
            seen = bravebot_session::jobs::only_under(seen, under);
        }
        let _ = writeln!(out, "{}", bravebot_session::jobs::as_json(&seen));
        return ExitCode::SUCCESS;
    }
    let root = bravebot_session::sessions::sessions_root().unwrap_or_default();
    let tasks = tasks_under(&mut Reader::new(), &root, roster.as_ref(), under);
    if tasks.is_empty() {
        let _ = writeln!(out, "{}", t!(sessions_none));
    } else {
        for line in lines_of(&tasks) {
            let _ = writeln!(out, "{line}");
        }
    }
    ExitCode::SUCCESS
}

fn stop(typed: &str) -> ExitCode {
    let Some(roster) = Roster::writable() else {
        return fail(Ending::Failed, t!(sessions_no_home));
    };
    let seen = match roster.find(typed) {
        Ok(seen) => seen,
        Err(Lookup::Missing) => {
            return fail(Ending::Argument, t!(sessions_missing, id = shown(typed)));
        }
        Err(Lookup::Ambiguous) => {
            return fail(Ending::Argument, t!(sessions_ambiguous, id = shown(typed)));
        }
    };
    match roster.stop(&seen.job.id, STOP_GRACE) {
        Ok(Stopped::Stopped) => {
            println!("{}", t!(sessions_stopped, name = shown(&seen.job.name)));
            ExitCode::SUCCESS
        }
        Ok(Stopped::AlreadyNotRunning) => {
            println!("{}", t!(sessions_not_running, name = shown(&seen.job.name)));
            ExitCode::SUCCESS
        }
        Ok(Stopped::Missing) => fail(Ending::Argument, t!(sessions_missing, id = shown(typed))),
        Err(err) => fail(Ending::Failed, t!(sessions_stop_failed, problem = err)),
    }
}

/// `bravebot sessions rm <id>`: drop a session's roster entry, leaving its record where
/// `--resume` still finds it (BG-18).
fn rm(typed: &str) -> ExitCode {
    let Some(roster) = Roster::writable() else {
        return fail(Ending::Failed, t!(sessions_no_home));
    };
    let seen = match roster.find(typed) {
        Ok(seen) => seen,
        Err(Lookup::Missing) => {
            return fail(Ending::Argument, t!(sessions_missing, id = shown(typed)));
        }
        Err(Lookup::Ambiguous) => {
            return fail(Ending::Argument, t!(sessions_ambiguous, id = shown(typed)));
        }
    };
    match roster.remove(&seen.job.id) {
        Ok(Removed::Removed) => {
            println!("{}", t!(sessions_removed, name = shown(&seen.job.name)));
            ExitCode::SUCCESS
        }
        Ok(Removed::Running) => fail(
            Ending::Failed,
            t!(
                sessions_remove_running,
                name = shown(&seen.job.name),
                id = short_id(&seen.job.id)
            ),
        ),
        Ok(Removed::Missing) => fail(Ending::Argument, t!(sessions_missing, id = shown(typed))),
        Err(err) => fail(Ending::Failed, t!(sessions_remove_failed, problem = err)),
    }
}

/// `bravebot --bg [--model <name>] [--effort <level>] <prompt>`: start a session that keeps running
/// after this terminal closes.
///
/// Only a terminal can start one (BG-2). The prompt is handed to the new process through a file only
/// that process can take, so a process that was merely run has none to start with. `choice` is what
/// the person typed before the prompt and is taken only from their command line.
pub(crate) fn start(words: &[String], choice: &bravebot_session::jobs::LaunchChoice) -> ExitCode {
    let prompt = words
        .join(" ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    if prompt.is_empty() {
        return fail(Ending::Argument, t!(bg_needs_a_prompt));
    }
    if !std::io::stdin().is_terminal() || !std::io::stderr().is_terminal() {
        return fail(Ending::Argument, t!(bg_needs_a_terminal));
    }
    // Asked here, in the process a person is looking at, because the host runs with nothing to say
    // a refusal to: a session it opened on a machine with no service configured would send the
    // prompt to Brave's endpoint and the answer would read as the agent being poor (BACKEND-39).
    // What an import writes is read back by the host from disk.
    let mut config = match bravebot_config::Config::from_env() {
        Ok(config) => config,
        Err(err) => {
            // Drawn: the problem can quote an endpoint value an environment variable or a
            // settings file chose (LAYER-3).
            return fail(
                Ending::Configuration,
                crate::progress::printable_lines(&t!(cli_configuration_problem, problem = err)),
            );
        }
    };
    let Some(roster) = Roster::writable() else {
        return fail(Ending::Failed, t!(sessions_no_home));
    };
    launch(&mut config, &roster, &prompt, choice)
}

/// Start a new session on `prompt`. `choice` is left in the session's own directory before the
/// process starts, where every process that hosts the session reads it again, so the session
/// started again by `reply`, `attach` or the supervisor runs under the same model and level
/// (BG-2). It is not left in the roster entry or in any stored pick.
///
/// The start is asked about the model the session will request, which is the one typed where there
/// is one, before anything is left in the roster: a model the machine-level layer refuses, or that
/// no service serves, ends the start here and starts no process (BACKEND-39, BACKEND-48).
fn launch(
    config: &mut bravebot_config::Config,
    roster: &Roster,
    prompt: &str,
    choice: &bravebot_session::jobs::LaunchChoice,
) -> ExitCode {
    launch_through(config, roster, choice, |id| {
        start_host(roster, id, prompt, None, Mode::Ask)
    })
}

/// [`launch`], starting the process with `start`, which is given the new session's id after the
/// choice has been left in its directory.
fn launch_through(
    config: &mut bravebot_config::Config,
    roster: &Roster,
    choice: &bravebot_session::jobs::LaunchChoice,
    start: impl FnOnce(&str) -> Result<(), ExitCode>,
) -> ExitCode {
    if let Some(ended) = crate::import::before_the_session(config, choice.model.as_deref()) {
        return ended;
    }
    let id = bravebot_session::jobs::new_id();
    if let Err(problem) = roster.leave_launch_choice(&id, choice) {
        return fail(Ending::Failed, t!(bg_spawn_failed, problem = problem));
    }
    match start(&id) {
        Ok(()) => {
            println!("{}", t!(bg_started, id = short_id(&id)));
            ExitCode::SUCCESS
        }
        Err(code) => {
            roster.forget_launch_choice(&id);
            code
        }
    }
}

/// Start the process for `id` and wait until it is live and listening.
///
/// `first` is the line the process starts with, left where only it can take it (BG-2); an empty
/// one starts the session idle. A session started again runs in the directory it worked in, since
/// its record is found from there. The process runs in `mode` for as long as it runs (BG-8).
///
/// The host is this program started again, through [`bravebot_session::jobs::start_host`], and
/// each way that can fail is said in the words `--bg` has always used.
fn start_host(
    roster: &Roster,
    id: &str,
    first: &str,
    directory: Option<&std::path::Path>,
    mode: Mode,
) -> Result<(), ExitCode> {
    if cfg!(not(unix)) {
        return Err(fail(Ending::Failed, t!(bg_unsupported)));
    }
    let Ok(me) = bravebot_sandbox::programs::Resolved::own_executable() else {
        return Err(fail(Ending::Failed, t!(bg_not_started)));
    };
    bravebot_session::jobs::start_host(&me, roster, id, first, directory, mode).map_err(|err| {
        fail(
            Ending::Failed,
            match err {
                StartError::Spawn(problem) => t!(bg_spawn_failed, problem = problem),
                StartError::NotStarted => t!(bg_not_started).to_string(),
                StartError::Unsupported => t!(bg_unsupported).to_string(),
            },
        )
    })
}

/// The command that runs the process for `id`, which the supervisor starts again (BG-12).
#[cfg(unix)]
pub(crate) use bravebot_session::jobs::host_command;
#[cfg(all(unix, test))]
use bravebot_session::jobs::supervisor_command;

/// The hidden command a started session runs under, with the mode word it was started with.
#[cfg(unix)]
pub(crate) fn host(id: &str, mode: Mode) -> ExitCode {
    crate::host::host(id, mode)
}

#[cfg(not(unix))]
pub(crate) fn host(_id: &str, _mode: Mode) -> ExitCode {
    ExitCode::FAILURE
}

/// The hidden command the supervisor runs under (BG-11).
#[cfg(unix)]
pub(crate) fn supervise() -> ExitCode {
    crate::supervisor::supervise()
}

#[cfg(not(unix))]
pub(crate) fn supervise() -> ExitCode {
    ExitCode::FAILURE
}

/// `/bg`: hand the foreground session `left` to a background process, which resumes its record in
/// `mode` and opens idle. Said on the terminal the foreground session leaves (BG-2).
///
/// Called after the interface has handed the terminal back, from the process the person ran, so
/// the start of the session is still a thing a terminal did. The failure is the exit status to end
/// with, and the record is still there to resume.
pub(crate) fn hand_over(
    left: &bravebot_session::sessions::Resumable,
    mode: Mode,
) -> Result<(), ExitCode> {
    let Some(roster) = Roster::writable() else {
        return Err(fail(Ending::Failed, t!(sessions_no_home)));
    };
    start_host(&roster, &left.id, "", Some(&left.directory), mode)?;
    println!("{}", t!(bg_handed_over, id = short_id(&left.id)));
    Ok(())
}

/// The sentence that says the mode a background session runs in, to the person attached to it
/// (BG-8). The session says it in its opening lines and `attach` says it again on joining.
pub(crate) fn mode_line(mode: Mode) -> String {
    let words = match mode {
        Mode::Ask => t!(mode_ask),
        Mode::AcceptEdits => t!(mode_accept_edits),
        Mode::Plan => t!(mode_plan),
    };
    t!(bg_mode, mode = words)
}

/// Whether a background session is running under `id`, the id of a session record (BG-9).
pub(crate) fn is_running(id: &str) -> bool {
    bravebot_session::jobs::is_running(id)
}

/// The refusal for `--resume` and `--continue` naming a record a running background session holds,
/// which says how to join it instead.
pub(crate) fn refuse_to_resume(id: &str) -> ExitCode {
    // Drawn: the id and the job's name come from stored records (LAYER-3).
    fail(
        Ending::Failed,
        crate::progress::printable_lines(&held_by_a_background_session(id)),
    )
}

/// Why a session a background process is running cannot be resumed by a second one.
pub(crate) fn held_by_a_background_session(id: &str) -> String {
    bravebot_session::jobs::held_refusal(id, usize::MAX)
}

/// What a terminal does for a session that is not running.
#[derive(Clone, Copy)]
enum Wake<'a> {
    /// Join it: it starts idle.
    Attach,
    /// Send it a prompt: it starts with that prompt.
    Reply(&'a str),
}

/// The session `typed` names, running, or the complaint to give.
///
/// One that is `stopped` or `interrupted` is started again first, asking (BG-9, BG-10), and only from a terminal: the start of a session is a thing a person did
/// (BG-2). For `interrupted` the terminal says first that the turn it was in is not repeated, and
/// the new process tells the planner that turn ended (BG-12). The prompt a reply carries is the
/// line the new process starts with, so it is not sent again, and the third value is true.
fn running(typed: &str, wake: Wake<'_>) -> Result<(Roster, Seen, bool), ExitCode> {
    let Some(roster) = Roster::writable() else {
        return Err(fail(Ending::Failed, t!(sessions_no_home)));
    };
    match roster.find(typed) {
        Ok(seen) if seen.live => Ok((roster, seen, false)),
        Ok(seen) if matches!(seen.state(), State::Stopped | State::Interrupted) => {
            // A terminal that resumed the record while the session was stopped still holds it, and
            // a process started now would write it as well (SESSION-38). Said before anything is
            // started, and whether or not this is a terminal.
            if bravebot_session::sessions::is_open_elsewhere(
                std::path::Path::new(&seen.job.directory),
                &seen.job.id,
            ) {
                // Drawn: the id is read from the roster file (LAYER-3).
                return Err(fail(
                    Ending::Failed,
                    crate::progress::printable_lines(
                        &bravebot_session::sessions::Held::Open {
                            id: seen.job.id.clone(),
                        }
                        .refusal(),
                    ),
                ));
            }
            let name = shown(&seen.job.name);
            let interrupted = seen.state() == State::Interrupted;
            if !std::io::stdin().is_terminal() || !std::io::stderr().is_terminal() {
                return Err(fail(
                    Ending::Argument,
                    if interrupted {
                        t!(bg_interrupted_needs_a_terminal, name = name)
                    } else {
                        t!(bg_restart_needs_a_terminal, name = name)
                    },
                ));
            }
            if interrupted {
                eprintln!("{}", t!(bg_interrupted_not_repeated, name = name));
            }
            let first = match wake {
                Wake::Attach => String::new(),
                Wake::Reply(text) => one_line(text),
            };
            start_host(
                &roster,
                &seen.job.id,
                &first,
                Some(std::path::Path::new(&seen.job.directory)),
                Mode::Ask,
            )?;
            match roster.get(&seen.job.id) {
                Some(started) => Ok((roster, started, true)),
                None => Err(fail(Ending::Failed, t!(bg_not_started))),
            }
        }
        Ok(seen) => Err(fail(
            Ending::Failed,
            t!(attach_not_running, name = shown(&seen.job.name)),
        )),
        Err(Lookup::Missing) => Err(fail(
            Ending::Argument,
            t!(sessions_missing, id = shown(typed)),
        )),
        Err(Lookup::Ambiguous) => Err(fail(
            Ending::Argument,
            t!(sessions_ambiguous, id = shown(typed)),
        )),
    }
}

/// `text` as the one line the socket reads: a break in it would end the prompt early.
fn one_line(text: &str) -> String {
    text.chars()
        .map(|c| if matches!(c, '\n' | '\r') { ' ' } else { c })
        .collect()
}

/// What `bravebot --plain` does about a session already running in the directory it was started
/// in (BG-20): `None` where it goes on to start one of its own, and otherwise how it ended.
///
/// `not_taken` is a flag the line carried that joining would not apply, so a line holding one says
/// the running session is not joined and starts its own. An incognito session reads no
/// roster, and a line with no terminal on standard input is left to the start, which refuses it.
/// Where no session runs in the background (BG-1) there is none to join.
pub(crate) fn attach_in_this_directory(not_taken: Option<&str>) -> Option<ExitCode> {
    if !cfg!(unix) || bravebot_core::incognito::engaged() || !std::io::stdin().is_terminal() {
        return None;
    }
    let roster = Roster::readable()?;
    let ids = roster.live_in(&std::env::current_dir().ok()?);
    let id = match ids.as_slice() {
        [] => return None,
        [only] => only,
        several => {
            let ids: Vec<String> = several.iter().map(|id| short_id(id)).collect();
            return Some(fail(
                Ending::Argument,
                t!(plain_several_running, ids = ids.join(", ")),
            ));
        }
    };
    // Read once more, and not started again where it has ended since: this joins a running
    // session, and where there is none any more the start below is what was asked for.
    let seen = roster.get(id).filter(|seen| seen.live)?;
    if let Some(flag) = not_taken {
        eprintln!(
            "{}",
            t!(plain_running_not_joined, id = short_id(id), flag = flag)
        );
        return None;
    }
    eprintln!("{}", t!(plain_joining, id = short_id(id)));
    Some(talk(&roster, &seen).code())
}

/// `bravebot attach <id>`: the terminal of a background session, for as long as this one stays.
///
/// What the session wrote is drawn the way a listing is: control characters pictured, so the
/// session cannot move the cursor or recolour the screen of the terminal it is read in.
pub(crate) fn attach(args: &[String]) -> ExitCode {
    attach_to(args).code()
}

/// [`attach`], saying how the attachment ended.
fn attach_to(args: &[String]) -> Attachment {
    let [typed] = args else {
        return Attachment::Refused(fail(Ending::Argument, t!(attach_usage)));
    };
    let (roster, seen, _) = match running(typed, Wake::Attach) {
        Ok(found) => found,
        Err(code) => return Attachment::Refused(code),
    };
    // Lines on standard input are offered to the session as the person's answers, so a pipe or a
    // file there would be a script answering for them.
    if !std::io::stdin().is_terminal() {
        return Attachment::Refused(fail(Ending::Argument, t!(attach_needs_a_terminal)));
    }
    talk(&roster, &seen)
}

/// What the first line a session answers an attach with comes to: nothing to say where it took
/// the terminal, and the failure to give for each word that says it did not (BG-13).
#[cfg(unix)]
fn attach_answered(answer: Option<&str>, name: &str) -> Result<(), String> {
    match answer {
        Some("ok") => Ok(()),
        Some("attached") => Err(t!(attach_taken, name = name.to_string()).to_string()),
        Some("stopping") => Err(t!(attach_stopping, name = name.to_string()).to_string()),
        _ => Err(t!(attach_not_running, name = name.to_string()).to_string()),
    }
}

/// How long a session has to answer an attach, from before the secret is sent until a whole first
/// line has come back (BG-9). It is the wait `reply` allows for its answer.
#[cfg(unix)]
const ATTACH_ANSWER_WITHIN: std::time::Duration = std::time::Duration::from_secs(10);

/// Read the first line a session answers an attach with, which has to be whole by `deadline`, and
/// say what it comes to. `Ok` is the session taking the terminal, and from then on a read of its
/// output waits at most `ATTACH_POLL`.
///
/// A failure to read the answer without waiting, or to move the wait to `ATTACH_POLL`, is a failure to
/// attach: the terminal is never left waiting with no bound, and never attached under a stream in a
/// mode the handshake chose. macOS refuses to set a wait on a socket the session already closed, so
/// a session that answers `ok` and ends at once can fail an attach this way.
#[cfg(unix)]
fn hear_the_attach_answer<S: std::io::Read + crate::host::Waits>(
    from: &mut std::io::BufReader<S>,
    name: &str,
    deadline: std::time::Instant,
) -> Result<(), String> {
    use crate::host::{Heard, line_before};
    let unreachable = |problem: std::io::Error| {
        t!(
            attach_unreachable,
            name = name.to_string(),
            problem = problem
        )
        .to_string()
    };
    match line_before(from, deadline).map_err(unreachable)? {
        Heard::Line(line) => attach_answered(Some(&line), name)?,
        Heard::Closed => attach_answered(None, name)?,
        Heard::TimedOut => return Err(t!(attach_not_answered, name = name.to_string()).to_string()),
    }
    from.get_ref()
        .limit_wait(Some(ATTACH_POLL))
        .map_err(unreachable)
}

#[cfg(unix)]
fn talk(roster: &Roster, seen: &Seen) -> Attachment {
    talk_within(roster, seen, ATTACH_ANSWER_WITHIN)
}

/// [`talk`], where the session has `answer_within` to answer the attach.
#[cfg(unix)]
fn talk_within(roster: &Roster, seen: &Seen, answer_within: std::time::Duration) -> Attachment {
    use std::io::BufReader;

    let name = shown(&seen.job.name);
    let Some(mut stream) = roster
        .socket_of(&seen.job.id)
        .and_then(|socket| crate::host::reach(&socket).ok())
    else {
        return Attachment::Refused(fail(
            Ending::Failed,
            t!(
                attach_unreachable,
                name = name,
                problem = t!(attach_not_running, name = shown(&seen.job.name))
            ),
        ));
    };
    let Some(token) = roster.attach_token(&seen.job.id) else {
        return Attachment::Refused(fail(Ending::Failed, t!(attach_not_running, name = name)));
    };
    // The deadline for the answer is counted from here, before the secret is sent. It bounds the
    // read of the answer and not the write. A deadline too far off to represent is no time at all.
    let now = std::time::Instant::now();
    let deadline = now.checked_add(answer_within).unwrap_or(now);
    if writeln!(stream, "{token}\nattach").is_err() {
        return Attachment::Refused(fail(Ending::Failed, t!(attach_not_running, name = name)));
    }
    let Ok(listening) = stream.try_clone() else {
        return Attachment::Refused(fail(Ending::Failed, t!(attach_not_running, name = name)));
    };
    let mut from = BufReader::new(listening);
    if let Err(told) = hear_the_attach_answer(&mut from, &name, deadline) {
        return Attachment::Refused(fail(Ending::Failed, told));
    }
    eprintln!("{}", t!(attach_joined, name = name.clone()));
    eprintln!("{}", mode_line(seen.job.mode));

    attached(
        &mut from,
        stream,
        || std::io::stdin().lock(),
        &mut std::io::stdout().lock(),
        &name,
    )
}

/// An attachment the session has answered: what the person types goes to the session, what the
/// session sends is drawn to `out`, and the attachment ends as [`Attachment::Detached`] only where
/// a typed line `/detach` ended it. The end of the input and a socket the session closed are
/// [`Attachment::Left`]. `input` opens the person's input on the thread that reads it, since the
/// lock on the standard input cannot move between threads.
#[cfg(unix)]
fn attached<R: std::io::BufRead>(
    from: &mut impl std::io::Read,
    sending: std::os::unix::net::UnixStream,
    input: impl FnOnce() -> R + Send + 'static,
    out: &mut impl Write,
    name: &str,
) -> Attachment {
    let detached = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let typed_detach = std::sync::Arc::clone(&detached);
    let finished = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let input_finished = std::sync::Arc::clone(&finished);
    let typing = std::thread::spawn(move || {
        let mut sending = sending;
        for line in input().lines().map_while(Result::ok) {
            if leaves(&line) {
                typed_detach.store(true, std::sync::atomic::Ordering::SeqCst);
                break;
            }
            if writeln!(sending, "{line}").is_err() {
                return;
            }
        }
        // The read below looks at this each time its wait passes. The shutdown is for the session
        // to see the end; the read does not depend on it.
        input_finished.store(true, std::sync::atomic::Ordering::SeqCst);
        let _ = sending.shutdown(std::net::Shutdown::Both);
    });

    draw_until_finished(from, out, &finished);
    if detached.load(std::sync::atomic::Ordering::SeqCst) {
        // The thread ends right after it sets the flag, so this wait is for it to have gone and
        // given up the standard input before the list reads the terminal.
        typing.join().ok();
        eprintln!("{}", t!(attach_detached, name = name.to_string()));
        Attachment::Detached
    } else {
        eprintln!("{}", t!(attach_left));
        Attachment::Left
    }
}

/// How long the attached terminal waits in one read of the session's socket before it looks at
/// whether the person's input has ended. It bounds how long the terminal stays attached after
/// `/detach` or the end of its input if the shutdown of the socket does not wake the read.
#[cfg(unix)]
const ATTACH_POLL: std::time::Duration = std::time::Duration::from_millis(250);

/// Draw what the session sends until it closes its end, or until `finished` is set and a read of
/// the socket has waited out its timeout. What came of a character cut by a read is kept for the
/// next.
#[cfg(unix)]
fn draw_until_finished(
    from: &mut impl std::io::Read,
    out: &mut impl Write,
    finished: &std::sync::atomic::AtomicBool,
) {
    use std::io::ErrorKind;
    let mut pending: Vec<u8> = Vec::new();
    let mut chunk = [0u8; 4096];
    loop {
        match from.read(&mut chunk) {
            Err(err) if err.kind() == ErrorKind::Interrupted => {}
            Err(err) if matches!(err.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {
                if finished.load(std::sync::atomic::Ordering::SeqCst) {
                    break;
                }
            }
            Ok(0) | Err(_) => break,
            Ok(read) => {
                pending.extend_from_slice(&chunk[..read]);
                let drawn = drawable(&mut pending);
                if out
                    .write_all(drawn.as_bytes())
                    .and_then(|()| out.flush())
                    .is_err()
                {
                    break;
                }
            }
        }
    }
}

/// Whether a line typed in an attached terminal leaves the session running and goes no further
/// than this process (BG-9).
#[cfg_attr(
    not(unix),
    allow(dead_code, reason = "only the unix attach loop calls it")
)]
fn leaves(line: &str) -> bool {
    line.trim() == "/detach"
}

#[cfg(not(unix))]
fn talk(_roster: &Roster, _seen: &Seen) -> Attachment {
    Attachment::Refused(fail(Ending::Failed, t!(bg_unsupported)))
}

/// The text in `pending` that is whole, drawn with control characters pictured except the line
/// break, which stays one. An incomplete character at the end is kept for the next read.
#[cfg_attr(
    not(unix),
    allow(dead_code, reason = "only the unix attach loop calls it")
)]
fn drawable(pending: &mut Vec<u8>) -> String {
    let whole = match std::str::from_utf8(pending) {
        Ok(text) => text.len(),
        Err(err) if err.error_len().is_none() => err.valid_up_to(),
        // Bytes that are no character: the replacement for each, so nothing is kept waiting.
        Err(_) => pending.len(),
    };
    let text = String::from_utf8_lossy(&pending[..whole]).into_owned();
    pending.drain(..whole);
    text.split('\n').map(shown).collect::<Vec<_>>().join("\n")
}

/// `bravebot reply <id> <prompt>`: send a prompt to a session that is idle, and only then (BG-10).
pub(crate) fn reply(args: &[String]) -> ExitCode {
    let [typed, words @ ..] = args else {
        return fail(Ending::Argument, t!(reply_usage));
    };
    let text = words.join(" ");
    if text.trim().is_empty() {
        return fail(Ending::Argument, t!(reply_usage));
    }
    let (roster, seen, started_with_it) = match running(typed, Wake::Reply(text.trim())) {
        Ok(found) => found,
        Err(code) => return code,
    };
    if started_with_it {
        println!("{}", t!(reply_sent, name = shown(&seen.job.name)));
        return ExitCode::SUCCESS;
    }
    send(&roster, &seen, text.trim())
}

/// How long a session has to answer a reply, from before the secret is sent until a whole first
/// line has come back (BG-10). It is the wait `attach` allows for its answer.
#[cfg(unix)]
const REPLY_ANSWER_WITHIN: std::time::Duration = ATTACH_ANSWER_WITHIN;

#[cfg(unix)]
fn send(roster: &Roster, seen: &Seen, text: &str) -> ExitCode {
    send_within(roster, seen, text, REPLY_ANSWER_WITHIN)
}

/// [`send`], where the session has `answer_within` to answer the reply.
#[cfg(unix)]
fn send_within(
    roster: &Roster,
    seen: &Seen,
    text: &str,
    answer_within: std::time::Duration,
) -> ExitCode {
    let name = shown(&seen.job.name);
    let Some(stream) = roster
        .socket_of(&seen.job.id)
        .and_then(|socket| crate::host::reach(&socket).ok())
    else {
        return fail(Ending::Failed, t!(attach_not_running, name = name));
    };
    let Some(token) = roster.attach_token(&seen.job.id) else {
        return fail(Ending::Failed, t!(attach_not_running, name = name));
    };
    match reply_over(
        stream,
        &token,
        text,
        &name,
        &short_id(&seen.job.id),
        answer_within,
    ) {
        Ok(said) => {
            println!("{said}");
            ExitCode::SUCCESS
        }
        Err(told) => fail(Ending::Failed, told),
    }
}

/// Send `text` as a reply over `stream`, and say what the session answered: the sentence to print
/// where it took the prompt, and the failure to give where it did not.
///
/// The answer's first line has to be whole by `answer_within` of before the secret is sent, however
/// its bytes arrive (BG-10). It bounds the read and not the write, as it does for an attach. A stream
/// that cannot be made to return at once fails the reply as unreachable and nothing is read, so no
/// read is made with no bound. A session that does not answer in time fails it as not having
/// answered, and one that closes without a whole line is told as `reply_not_sent`. The stream is not
/// put back to waiting after the line, because it is closed next, so a socket that refuses that
/// (macOS, for a session that answered `ok` and closed) never turns a prompt that was taken into a
/// failure.
#[cfg(unix)]
fn reply_over<S: std::io::Read + Write + crate::host::Waits>(
    mut stream: S,
    token: &str,
    text: &str,
    name: &str,
    id: &str,
    answer_within: std::time::Duration,
) -> Result<String, String> {
    use crate::host::{Heard, last_line_before};
    // The deadline is counted from here, before the secret is sent. A deadline too far off to
    // represent is no time at all.
    let now = std::time::Instant::now();
    let deadline = now.checked_add(answer_within).unwrap_or(now);
    // One line, as the socket reads it: a break in the text would end the reply early.
    let text = one_line(text);
    if writeln!(stream, "{token}\nreply\n{text}").is_err() {
        return Err(t!(reply_not_sent, name = name.to_string()).to_string());
    }
    let mut from = std::io::BufReader::new(stream);
    match last_line_before(&mut from, deadline) {
        Err(problem) => Err(t!(
            reply_unreachable,
            name = name.to_string(),
            problem = problem
        )
        .to_string()),
        Ok(Heard::Line(line)) => reply_answered(Some(&line), name, id),
        Ok(Heard::Closed) => reply_answered(None, name, id),
        Ok(Heard::TimedOut) => Err(t!(reply_not_answered, name = name.to_string()).to_string()),
    }
}

/// What the line a session answers a reply with comes to: the sentence to print where it took the
/// prompt, and the failure to give for each word that says it did not (BG-13).
#[cfg(unix)]
fn reply_answered(answer: Option<&str>, name: &str, id: &str) -> Result<String, String> {
    let name = name.to_string();
    match answer {
        Some("ok") => Ok(t!(reply_sent, name = name).to_string()),
        Some("working") => Err(t!(reply_working, name = name).to_string()),
        Some("stopping") => Err(t!(reply_stopping, name = name).to_string()),
        Some("needs-input") => {
            Err(t!(reply_needs_input, name = name, id = id.to_string()).to_string())
        }
        _ => Err(t!(reply_not_sent, name = name).to_string()),
    }
}

#[cfg(not(unix))]
fn send(_roster: &Roster, _seen: &Seen, _text: &str) -> ExitCode {
    fail(Ending::Failed, t!(bg_unsupported))
}

/// `bravebot logs <id>`: what a running session kept of what it wrote, without attaching to it,
/// starting it or sending it anything (BG-19).
///
/// Only two things decide what happens: the id the person typed, which names one roster entry or
/// none, and `seen.live`, a fact the process itself reports. Neither is a byte the session wrote.
/// A `stopped` or `interrupted` entry (`live` is false for both, BG-6) is answered in this process
/// and nothing is started to ask it again, unlike `attach` and `reply` (BG-9, BG-10).
pub(crate) fn logs(args: &[String]) -> ExitCode {
    let [typed] = args else {
        return fail(Ending::Argument, t!(logs_usage));
    };
    let Some(roster) = Roster::readable() else {
        return fail(Ending::Failed, t!(sessions_no_home));
    };
    let seen = match roster.find(typed) {
        Ok(seen) => seen,
        Err(Lookup::Missing) => {
            return fail(Ending::Argument, t!(sessions_missing, id = shown(typed)));
        }
        Err(Lookup::Ambiguous) => {
            return fail(Ending::Argument, t!(sessions_ambiguous, id = shown(typed)));
        }
    };
    if !seen.live {
        return fail(
            Ending::Failed,
            t!(logs_not_running, name = shown(&seen.job.name)),
        );
    }
    print_logs(&roster, &seen)
}

/// How long a session has to answer `logs`, from before the secret is sent until the connection
/// closes with everything it kept (BG-19). It is the wait `attach` and `reply` allow for their
/// first answer.
#[cfg(unix)]
const LOGS_ANSWER_WITHIN: std::time::Duration = ATTACH_ANSWER_WITHIN;

#[cfg(unix)]
fn print_logs(roster: &Roster, seen: &Seen) -> ExitCode {
    let name = shown(&seen.job.name);
    let Some(stream) = roster
        .socket_of(&seen.job.id)
        .and_then(|socket| crate::host::reach(&socket).ok())
    else {
        return fail(Ending::Failed, t!(logs_not_running, name = name));
    };
    let Some(token) = roster.attach_token(&seen.job.id) else {
        return fail(Ending::Failed, t!(logs_not_running, name = name));
    };
    match logs_over(stream, &token, &name, LOGS_ANSWER_WITHIN) {
        Ok(bytes) => {
            write_logs(
                &bytes,
                std::io::stdout().is_terminal(),
                &mut std::io::stdout().lock(),
            );
            ExitCode::SUCCESS
        }
        Err(told) => fail(Ending::Failed, told),
    }
}

/// Ask `stream` for what a session kept and return it, or say why it could not be read (BG-19).
///
/// The acknowledgement and every byte that follows have to be whole within `answer_within` of
/// before the secret is sent, one deadline for the whole exchange, as the first line of an attach
/// or a reply is read under one deadline (BG-9, BG-10). A session that closes before acknowledging
/// is read as not running: the only other reason to close this early, a secret that did not match,
/// never reaches this function, because the socket is connected and the token read from the
/// roster first ([`print_logs`]).
#[cfg(unix)]
fn logs_over<S: std::io::Read + Write + crate::host::Waits>(
    mut stream: S,
    token: &str,
    name: &str,
    answer_within: std::time::Duration,
) -> Result<Vec<u8>, String> {
    use crate::host::Heard;
    let now = std::time::Instant::now();
    let deadline = now.checked_add(answer_within).unwrap_or(now);
    if writeln!(stream, "{token}\nlogs").is_err() {
        return Err(t!(logs_not_running, name = name.to_string()).to_string());
    }
    let mut from = std::io::BufReader::new(stream);
    match crate::host::line_before(&mut from, deadline) {
        Ok(Heard::Line(line)) if line == "ok" => {}
        Ok(Heard::Line(_) | Heard::Closed) => {
            return Err(t!(logs_not_running, name = name.to_string()).to_string());
        }
        Ok(Heard::TimedOut) => {
            return Err(t!(logs_not_answered, name = name.to_string()).to_string());
        }
        Err(problem) => {
            return Err(t!(
                attach_unreachable,
                name = name.to_string(),
                problem = problem
            )
            .to_string());
        }
    }
    match crate::host::bytes_before(&mut from, deadline) {
        Ok(Some(bytes)) => Ok(bytes),
        Ok(None) => Err(t!(logs_not_answered, name = name.to_string()).to_string()),
        Err(problem) => Err(t!(
            attach_unreachable,
            name = name.to_string(),
            problem = problem
        )
        .to_string()),
    }
}

/// Write what a session kept to `out`: pictured, with its line breaks kept, where `pictured` is
/// true, so nothing a session wrote can move the cursor or recolour the terminal it is read on
/// (BG-16); the exact bytes otherwise, so a script that pipes or redirects `logs` gets back what
/// the session wrote and not a copy of it (CLI-5). `pictured` is read from the stream `out` stands
/// for, never from `bytes`, so nothing a session wrote decides how it is written.
#[cfg(unix)]
#[expect(
    clippy::let_underscore_must_use,
    reason = "a pipe closed on the far end (`logs | head`) leaves nothing to report the write failing to, and the process exits either way"
)]
fn write_logs(bytes: &[u8], pictured: bool, out: &mut impl Write) {
    if pictured {
        let text = String::from_utf8_lossy(bytes);
        let _ = write!(out, "{}", pictured_lines(&text));
    } else {
        let _ = out.write_all(bytes);
    }
    let _ = out.flush();
}

/// `text` with every control character pictured and each line break kept (BG-16).
#[cfg(unix)]
fn pictured_lines(text: &str) -> String {
    text.split('\n').map(shown).collect::<Vec<_>>().join("\n")
}

#[cfg(not(unix))]
fn print_logs(_roster: &Roster, _seen: &Seen) -> ExitCode {
    fail(Ending::Failed, t!(bg_unsupported))
}

/// Text the person typed, as it can be drawn: control characters pictured, and a tab a space, so
/// nothing typed can move the cursor, recolour the line or start another one.
fn shown(typed: &str) -> String {
    crate::progress::printable(typed).replace('\t', " ")
}

/// The start of `id` a line shows, drawn: an id is read from the roster or a record's file name.
fn short_id(id: &str) -> String {
    shown(&id.chars().take(ID_SHOWN).collect::<String>())
}

/// One row for each session: the start of its id, its name, its state, where it works, how long
/// since it was last written, and the last prompt the person typed.
///
/// The state is the Sessions screen's word for the session's status, and a prompt that is held
/// shows as needing input and the one word for its kind, and nothing of what it asks (BG-5,
/// SCREEN-16). The list (BG-16) is drawn from these.
fn rows_of(tasks: &[Task]) -> Vec<Row> {
    bravebot_session::listing::roster_rows(tasks)
        .into_iter()
        .zip(tasks)
        .map(|(row, task)| Row {
            id: row.id,
            short: row.short,
            name: row.name,
            state: row.state,
            state_words: bravebot_tui::sessions_screen::status_in_words(task.status, task.held),
            since: bravebot_session::sessions::how_long_ago(row.updated),
            directory: row.directory,
            prompt: row.prompt,
        })
        .collect()
}

/// The same sessions as lines for a pipe or a file. A line names the state in the words of BG-6,
/// which a script reads, where the list says the Sessions screen's word for the same status.
fn lines_of(tasks: &[Task]) -> Vec<String> {
    rows_of(tasks)
        .iter()
        .zip(tasks)
        .map(|(row, task)| {
            format!(
                "{}  {}  {}  {}  {}  {}",
                row.short,
                row.name,
                state_in_words(task),
                row.directory,
                row.since,
                row.prompt
            )
        })
        .collect()
}

/// The state of a session in the words of BG-6, with the kind of prompt held where one is.
fn state_in_words(task: &Task) -> String {
    match (task.status.process_state(), task.held) {
        (Some(State::Working), _) => t!(sessions_state_working).to_string(),
        (Some(State::NeedsInput), Some(held)) => {
            t!(sessions_state_needs_input, kind = held.label())
        }
        (Some(State::NeedsInput), None) => t!(sessions_state_needs_input_unnamed).to_string(),
        (Some(State::Idle), _) => t!(sessions_state_idle).to_string(),
        (Some(State::Interrupted), _) => t!(sessions_state_interrupted).to_string(),
        (Some(State::Stopped) | None, _) => t!(sessions_state_stopped).to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bravebot_session::jobs::Held;

    /// BG-19: `logs` with no id or with more than one word is refused by its shape alone, before
    /// anything is read from the roster, as the usage of `attach` and `reply` is.
    #[test]
    fn logs_is_refused_without_exactly_one_id() {
        for args in [Vec::new(), vec!["one".to_string(), "two".to_string()]] {
            assert_eq!(
                format!("{:?}", logs(&args)),
                format!("{:?}", Ending::Argument.code())
            );
        }
    }

    /// BG-8: the person attached is told the mode in words, one for each mode a background
    /// session can run in, and never the mode a session cannot be in.
    #[test]
    fn the_mode_line_names_each_mode_a_background_session_runs_in() {
        for (mode, words) in [
            (Mode::Ask, "asking before it acts"),
            (Mode::AcceptEdits, "accept edits on"),
            (Mode::Plan, "plan mode on"),
        ] {
            let line = mode_line(mode);
            assert!(line.contains(words), "{line}");
            assert!(!line.contains("bypass"), "{line}");
        }
    }

    /// BG-8: the process is started with the word for the mode it runs in, in the directory the
    /// session worked in, and a start that names no mode asks.
    #[cfg(unix)]
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn the_host_is_started_with_the_mode_it_runs_in() {
        let command = host_command(
            &bravebot_sandbox::programs::Resolved::found_earlier("/bin/bravebot")
                .expect("an absolute path"),
            "3f2a9c1e",
            Some(std::path::Path::new("/work")),
            Mode::AcceptEdits,
        );
        let arguments: Vec<_> = command.get_args().collect();
        assert_eq!(arguments, ["__bg-host", "3f2a9c1e", "accept-edits"]);
        assert_eq!(
            command.get_current_dir(),
            Some(std::path::Path::new("/work"))
        );
    }
    /// BG-11: the supervisor is started as the hidden command, away from any directory a terminal
    /// is in, so closing the terminal that started it does not hold a directory open.
    #[cfg(unix)]
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn the_supervisor_is_started_as_the_hidden_command_from_the_root() {
        let command = supervisor_command(
            &bravebot_sandbox::programs::Resolved::found_earlier("/bin/bravebot")
                .expect("an absolute path"),
        );
        let arguments: Vec<_> = command.get_args().collect();
        assert_eq!(arguments, ["__bg-supervisor"]);
        assert_eq!(command.get_current_dir(), Some(std::path::Path::new("/")));
    }
    use bravebot_session::jobs::{Job, Mode};
    use std::path::Path;

    /// The tasks of roster entries with no record, which is all the fields a test of the words and
    /// of what a row may hold needs.
    fn entry_tasks(seen: &[Seen]) -> Vec<Task> {
        seen.iter()
            .map(bravebot_session::listing::task_of_entry)
            .collect()
    }

    fn rows_of(seen: &[Seen]) -> Vec<Row> {
        super::rows_of(&entry_tasks(seen))
    }

    fn lines_of(seen: &[Seen]) -> Vec<String> {
        super::lines_of(&entry_tasks(seen))
    }

    /// BG-13: the word a session answers a reply with when it has run out its idle time is a
    /// failure with the sentence that says to reply again, and the word for a prompt taken is the
    /// only one that is not.
    ///
    /// It rejects a client that reads `stopping` as `ok` (a prompt reported as sent to a process that
    /// will not read it) and one that gives the generic sentence.
    #[cfg(unix)]
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_reply_answered_stopping_is_a_failure_and_only_ok_is_not() {
        let stopping = reply_answered(Some("stopping"), "build", "3f2a9c1e")
            .expect_err("a prompt a stopping session will not read was not sent");
        assert_eq!(
            stopping,
            t!(reply_stopping, name = "build".to_string()).to_string()
        );
        assert!(stopping.contains("Reply again to start it"), "{stopping}");

        assert_eq!(
            reply_answered(Some("ok"), "build", "3f2a9c1e"),
            Ok(t!(reply_sent, name = "build".to_string()).to_string())
        );
        for other in [Some("working"), Some("needs-input"), Some("unknown"), None] {
            let told =
                reply_answered(other, "build", "3f2a9c1e").expect_err("only ok is a prompt taken");
            assert_ne!(told, stopping, "{other:?}");
        }
    }

    /// BG-13: the same for an attach: `stopping` is a failure that says to attach again, not the
    /// terminal joined and not the generic not-running sentence.
    #[cfg(unix)]
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn an_attach_answered_stopping_is_a_failure_and_only_ok_joins() {
        let stopping = attach_answered(Some("stopping"), "build")
            .expect_err("a terminal is not joined to a stopping session");
        assert_eq!(
            stopping,
            t!(attach_stopping, name = "build".to_string()).to_string()
        );
        assert!(stopping.contains("Attach again to start it"), "{stopping}");

        assert_eq!(attach_answered(Some("ok"), "build"), Ok(()));
        for other in [Some("attached"), Some("working"), None] {
            let told = attach_answered(other, "build").expect_err("only ok joins");
            assert_ne!(told, stopping, "{other:?}");
        }
    }

    /// BG-9: `/detach` leaves, with space around it too, and nothing that only contains it does,
    /// so a prompt that mentions the word is still sent to the session.
    #[test]
    fn only_a_line_of_detach_leaves() {
        assert!(leaves("/detach"));
        assert!(leaves("  /detach \t"));
        assert!(!leaves("/detach now"));
        assert!(!leaves("please /detach"));
        assert!(!leaves("detach"));
        assert!(!leaves(""));
    }

    /// What `browse` does with the list and the attachments it is given: the ids the list was
    /// opened after, and the ids attached to.
    fn browsed(
        chosen: &[&str],
        ends: Vec<Attachment>,
    ) -> (ExitCode, Vec<Option<String>>, Vec<String>) {
        let mut chosen = chosen.iter().map(|id| id.to_string()).collect::<Vec<_>>();
        chosen.reverse();
        let mut ends = ends;
        ends.reverse();
        let mut opened = Vec::new();
        let mut attached = Vec::new();
        let code = browse(
            |left| {
                opened.push(left.map(str::to_string));
                match chosen.pop() {
                    Some(id) => Opened::Attach(id),
                    None => Opened::Done(ExitCode::from(7)),
                }
            },
            |id| {
                attached.push(id.to_string());
                ends.pop().unwrap_or(Attachment::Left)
            },
        );
        (code, opened, attached)
    }

    /// BG-16: a `/detach` typed in an attachment made from the list opens the list again on the
    /// session just left, and does so each time, so two attachments in a row work.
    /// Rejects: leaving for the shell after the first attachment; opening the list with no cursor
    /// on the session left.
    #[test]
    fn a_detach_from_a_session_chosen_in_the_list_opens_the_list_on_that_session_again() {
        let (code, opened, attached) = browsed(
            &["aaaa", "bbbb"],
            vec![Attachment::Detached, Attachment::Detached],
        );
        assert_eq!(attached, ["aaaa", "bbbb"]);
        assert_eq!(
            opened,
            [None, Some("aaaa".to_string()), Some("bbbb".to_string())]
        );
        assert_eq!(format!("{code:?}"), format!("{:?}", ExitCode::from(7)));
    }

    /// BG-16: the end of the person's input, a session that ended or a connection that closed, and
    /// an attachment that could not be made each end the command, and the list is not opened again.
    /// Rejects: treating every return from an attachment as a `/detach`.
    #[test]
    fn an_attachment_that_did_not_end_in_a_typed_detach_ends_the_command() {
        for ended in [Attachment::Left, Attachment::Refused(ExitCode::from(3))] {
            let shown = format!("{ended:?}");
            let (code, opened, attached) = browsed(&["aaaa", "bbbb"], vec![ended]);
            assert_eq!(attached, ["aaaa"], "{shown}");
            assert_eq!(opened, [None], "{shown}");
            let wanted = if shown.starts_with("Left") {
                ExitCode::SUCCESS
            } else {
                ExitCode::from(3)
            };
            assert_eq!(format!("{code:?}"), format!("{wanted:?}"), "{shown}");
        }
    }

    /// BG-16: a list that settles on nothing to attach to, as Escape does or an empty roster, ends
    /// the command after a detach as it does at the start. Rejects: looping on a list that left.
    #[test]
    fn a_list_left_after_a_detach_ends_the_command() {
        let (code, opened, attached) = browsed(&["aaaa"], vec![Attachment::Detached]);
        assert_eq!(attached, ["aaaa"]);
        assert_eq!(opened, [None, Some("aaaa".to_string())]);
        assert_eq!(format!("{code:?}"), format!("{:?}", ExitCode::from(7)));
    }

    /// BG-9: `bravebot attach <id>` leaves for the shell however the attachment ended.
    #[test]
    fn bravebot_attach_leaves_after_a_detach_and_keeps_the_refusal_code() {
        assert_eq!(
            format!("{:?}", Attachment::Detached.code()),
            format!("{:?}", ExitCode::SUCCESS)
        );
        assert_eq!(
            format!("{:?}", Attachment::Refused(ExitCode::from(3)).code()),
            format!("{:?}", ExitCode::from(3))
        );
    }

    fn seen(prompt: &str, state: State, held: Option<Held>, live: bool) -> Seen {
        let mut job = Job::starting(
            "11111111-1111-4111-8111-111111111111".to_string(),
            Path::new("/work/project"),
            prompt,
            Mode::Ask,
        );
        job.is(state, held);
        Seen { job, live }
    }

    /// BG-5: a name, a prompt or a directory with a control character in it cannot start another
    /// line, move the cursor or recolour the screen.
    #[test]
    fn a_control_character_in_what_was_typed_cannot_write_a_row() {
        let mut one = seen("fix\x1b[31m the\nbuild\r\x07", State::Idle, None, true);
        one.job.directory = "/work/\x1b]0;title\x07/pro\nject".to_string();
        let rows = lines_of(&[one]);
        assert_eq!(rows.len(), 1, "{rows:?}");
        for row in &rows {
            assert!(!row.contains('\n'), "{row:?}");
            assert!(!row.chars().any(|c| c.is_control()), "{row:?}");
        }
        assert!(rows[0].contains('\u{241b}'), "{rows:?}");
    }

    /// BG-5: a held prompt shows as needing input and the word for its kind.
    #[test]
    fn a_held_prompt_shows_its_kind_and_nothing_else() {
        let rows = lines_of(&[seen(
            "fix the build",
            State::NeedsInput,
            Some(Held::Run),
            true,
        )]);
        assert!(
            rows[0].contains(&t!(sessions_held_run).to_string()),
            "{rows:?}"
        );
        assert!(rows[0].contains("fix the build"), "{rows:?}");
    }

    /// BG-5: a session holding the question of whether to send a message is listed as needing input
    /// and with the word for that kind, which is not the word for a question the planner asked.
    #[test]
    fn a_session_holding_a_message_to_send_is_listed_with_that_kind() {
        let rows = lines_of(&[seen(
            "fix the build",
            State::NeedsInput,
            Some(Held::Message),
            true,
        )]);
        assert!(
            rows[0].contains(&t!(sessions_held_message).to_string()),
            "{rows:?}"
        );
        assert!(
            !rows[0].contains(&t!(sessions_held_question).to_string()),
            "{rows:?}"
        );
    }

    /// BG-6: the list says what is true of the process now. An entry that said it was working and
    /// has no process is listed as interrupted, and its kind is not listed at all.
    #[test]
    fn a_session_with_no_process_is_not_listed_as_working() {
        let working = t!(sessions_state_working).to_string();
        let held = t!(sessions_held_run).to_string();
        let gone = seen("fix the build", State::Working, None, false);
        let row = &lines_of(&[gone])[0];
        assert!(!row.contains(&working), "{row}");
        assert!(
            row.contains(&t!(sessions_state_interrupted).to_string()),
            "{row}"
        );

        let gone = seen("fix the build", State::NeedsInput, Some(Held::Run), false);
        let row = &lines_of(&[gone])[0];
        assert!(!row.contains(&held), "{row}");
    }

    /// BG-9: what a session wrote reaches the terminal with its control characters pictured and its
    /// line breaks kept, and a character split across two reads is drawn whole.
    #[test]
    fn what_a_session_wrote_is_drawn_without_its_control_characters() {
        let mut pending = b"red \x1b[31mtext\x07\nnext".to_vec();
        let drawn = drawable(&mut pending);
        assert_eq!(drawn, "red \u{241b}[31mtext\u{2407}\nnext");
        assert!(pending.is_empty());

        let mut pending = "caf\u{e9}".as_bytes()[..4].to_vec();
        assert_eq!(drawable(&mut pending), "caf");
        pending.extend_from_slice(&"caf\u{e9}".as_bytes()[4..]);
        assert_eq!(drawable(&mut pending), "\u{e9}");
    }

    /// BG-9: an attached terminal whose input has ended stops drawing without the session's socket
    /// being woken: the read waits out its timeout and looks at the flag the input thread set. A
    /// loop that reads until the session closes its end stays in the read while the session sends
    /// nothing, and one that stops at the first timeout leaves while the input is still open.
    #[cfg(unix)]
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn an_attached_terminal_whose_input_ended_stops_though_the_session_sends_nothing() {
        use std::io::Write as _;
        use std::sync::atomic::{AtomicBool, Ordering};
        use std::sync::{Arc, mpsc};
        use std::time::Duration;

        let (mut from, mut session) = std::os::unix::net::UnixStream::pair().unwrap();
        from.set_read_timeout(Some(Duration::from_millis(20)))
            .unwrap();
        session.write_all(b"drawn").unwrap();
        let finished = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&finished);
        let (done, ended) = mpsc::channel();
        std::thread::spawn(move || {
            let mut out = Vec::new();
            draw_until_finished(&mut from, &mut out, &flag);
            done.send(out).ok();
        });

        assert!(
            ended.recv_timeout(Duration::from_millis(300)).is_err(),
            "the terminal left while its input was still open"
        );
        finished.store(true, Ordering::SeqCst);
        let out = ended
            .recv_timeout(Duration::from_secs(10))
            .expect("the terminal stayed attached to a session that sent nothing");
        assert_eq!(out, b"drawn");
        drop(session);
    }

    /// BG-5, BG-16: `--json` and `--cwd <path>` are read in either order, once each. A missing or
    /// empty path, a path that is another flag, a repeat and any other word are refused.
    #[test]
    fn the_flags_of_sessions_are_read_in_either_order_once_each() {
        let words = |words: &[&str]| words.iter().map(|w| w.to_string()).collect::<Vec<_>>();
        let asked = |as_json, under: Option<&str>| {
            Some(Request {
                as_json,
                under: under.map(PathBuf::from),
            })
        };
        assert_eq!(request_of(&words(&[])), asked(false, None));
        assert_eq!(request_of(&words(&["--json"])), asked(true, None));
        assert_eq!(
            request_of(&words(&["--cwd", "/a"])),
            asked(false, Some("/a"))
        );
        assert_eq!(
            request_of(&words(&["--cwd", "/a", "--json"])),
            asked(true, Some("/a"))
        );
        assert_eq!(
            request_of(&words(&["--json", "--cwd", "/a"])),
            asked(true, Some("/a"))
        );
        for refused in [
            &["--cwd"][..],
            &["--cwd", ""],
            &["--cwd", "--json"],
            &["--cwd", "/a", "--cwd", "/b"],
            &["--json", "--json"],
            &["--cwd", "/a", "stop", "3f2a9c1e"],
            &["stop", "3f2a9c1e"],
            &["--cwd=/a"],
        ] {
            assert_eq!(request_of(&words(refused)), None, "{refused:?}");
        }
    }

    /// BG-5: a typed path is made absolute against the current directory, with `.` and `..` and a
    /// trailing slash settled and nothing read from disk.
    #[test]
    fn a_typed_directory_is_made_absolute_without_reading_the_disk() {
        let here = Path::new("/work/app");
        assert_eq!(resolved(Path::new("/other/"), here), Path::new("/other"));
        assert_eq!(resolved(Path::new("sub"), here), Path::new("/work/app/sub"));
        assert_eq!(resolved(Path::new("."), here), Path::new("/work/app"));
        assert_eq!(
            resolved(Path::new("../x/./y"), here),
            Path::new("/work/x/y")
        );
        assert_eq!(
            resolved(Path::new("/does/not/exist"), here),
            Path::new("/does/not/exist")
        );
    }

    /// A roster in a scratch directory holding one entry for each of `directories`, with ids that
    /// start with the position of the directory.
    fn a_roster_in(directories: &[&str]) -> (Roster, Vec<String>) {
        use std::sync::atomic::{AtomicUsize, Ordering};
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let roster = Roster::at(
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../target/test-scratch")
                .join(format!(
                    "background-under-{}-{}",
                    std::process::id(),
                    NEXT.fetch_add(1, Ordering::Relaxed)
                )),
        );
        let ids = add_to(&roster, directories, 0);
        (roster, ids)
    }

    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn add_to(roster: &Roster, directories: &[&str], first: usize) -> Vec<String> {
        directories
            .iter()
            .enumerate()
            .map(|(at, directory)| {
                let id = format!(
                    "{0}{0}{0}{0}{0}{0}{0}{0}-1111-4111-8111-111111111111",
                    first + at
                );
                let mut job = Job::starting(id.clone(), Path::new(directory), "p", Mode::Ask);
                job.is(State::Working, None);
                roster.publish(&job).expect("an entry written");
                id
            })
            .collect()
    }

    /// BG-5, BG-16: the directory limit holds sessions started in that directory or beneath it, by
    /// path component. A sibling that shares the start of the name is out, and the rows, the lines
    /// and the JSON hold the same sessions.
    #[test]
    fn the_directory_limit_keeps_the_directory_and_beneath_it_and_not_a_sibling_by_name() {
        let (roster, ids) = a_roster_in(&["/work/app", "/work/app/sub", "/work/app-two", "/work"]);
        let under = Path::new("/work/app");
        let mut reader = Reader::new();
        let root = PathBuf::from("/no/such/store");

        let tasks = tasks_under(&mut reader, &root, Some(&roster), Some(under));
        let mut in_tasks: Vec<_> = tasks.iter().map(|task| task.id.clone()).collect();
        in_tasks.sort();
        assert_eq!(in_tasks, [ids[0].clone(), ids[1].clone()]);

        let mut in_rows: Vec<_> = super::rows_of(&tasks)
            .into_iter()
            .map(|row| row.id)
            .collect();
        in_rows.sort();
        let mut in_lines: Vec<_> = super::lines_of(&tasks)
            .iter()
            .map(|line| {
                line.split_whitespace()
                    .next()
                    .unwrap_or_default()
                    .to_string()
            })
            .collect();
        in_lines.sort();
        let mut in_json: Vec<String> =
            serde_json::from_str::<Vec<serde_json::Value>>(&bravebot_session::jobs::as_json(
                &bravebot_session::jobs::only_under(roster.list(), under),
            ))
            .unwrap_or_default()
            .iter()
            .map(|job| job["id"].as_str().unwrap_or_default().to_string())
            .collect();
        in_json.sort();
        assert_eq!(in_rows, in_tasks);
        assert_eq!(in_json, in_tasks);
        assert_eq!(
            in_lines,
            in_tasks
                .iter()
                .map(|id| id.chars().take(8).collect::<String>())
                .collect::<Vec<_>>()
        );

        // With no limit every session is there.
        assert_eq!(
            tasks_under(&mut reader, &root, Some(&roster), None).len(),
            4
        );
        // Nothing started under a path that no session started in.
        assert!(
            tasks_under(
                &mut reader,
                &root,
                Some(&roster),
                Some(Path::new("/work/ap"))
            )
            .is_empty()
        );
    }

    /// BG-16: the rows the open list reads are limited again on each read, so a session that
    /// starts under the directory while the list is open appears, and one beside it never does.
    #[test]
    fn the_rows_of_an_open_list_are_limited_again_on_each_read() {
        let (roster, _) = a_roster_in(&["/work/app", "/work/app-two"]);
        let under = Path::new("/work/app");
        let mut reader = Reader::new();
        let root = PathBuf::from("/no/such/store");
        let mut read = || rows_under(&mut reader, &root, Some(&roster), Some(under));
        assert_eq!(read().len(), 1);
        add_to(&roster, &["/work/app/other", "/work/app-three"], 5);
        let rows = read();
        assert_eq!(rows.len(), 2);
        assert!(
            rows.iter()
                .all(|row| row.directory.starts_with("/work/app"))
        );
        assert!(rows.iter().all(|row| !row.directory.contains("app-")));
    }

    /// BG-16: `bravebot sessions` opens the list only for no other word, with standard input,
    /// output and error all terminals, so a pipe or a redirect, `--json` or `stop` is not taken over.
    /// A directory limit opens it too, since the list is what the limit is for.
    #[test]
    fn the_list_opens_only_for_no_other_word_on_three_terminals() {
        let words = |words: &[&str]| words.iter().map(|w| w.to_string()).collect::<Vec<_>>();
        assert!(wants_the_view(
            &words(&["--cwd", "/work/app"]),
            true,
            true,
            true
        ));
        assert!(!wants_the_view(
            &words(&["--cwd", "/work/app"]),
            false,
            true,
            true
        ));
        assert!(!wants_the_view(
            &words(&["--cwd", "/work/app"]),
            true,
            false,
            true
        ));
        assert!(!wants_the_view(
            &words(&["--cwd", "/work/app"]),
            true,
            true,
            false
        ));
        assert!(!wants_the_view(
            &words(&["--cwd", "/w", "--json"]),
            true,
            true,
            true
        ));
        assert!(!wants_the_view(&words(&["--cwd"]), true, true, true));
        assert!(!wants_the_view(
            &words(&["--cwd", "/w", "stop", "3f2a9c1e"]),
            true,
            true,
            true
        ));
        assert!(wants_the_view(&words(&[]), true, true, true));
        assert!(!wants_the_view(&words(&[]), false, true, true));
        assert!(!wants_the_view(&words(&[]), true, false, true));
        assert!(!wants_the_view(&words(&[]), true, true, false));
        assert!(!wants_the_view(&words(&["--json"]), true, true, true));
        assert!(!wants_the_view(
            &words(&["stop", "3f2a9c1e"]),
            true,
            true,
            true
        ));
        assert!(!wants_the_view(
            &words(&["search", "ledger"]),
            true,
            true,
            true
        ));
    }

    /// BG-16, BG-6: a session is grouped by the state of its process now. An entry that said it
    /// was working or holding a prompt and has no process is in the interrupted group, and an idle
    /// one with no process is in the stopped group, so the list never offers a dead session under
    /// "working" or "needs input".
    #[test]
    fn a_session_is_grouped_by_the_state_of_its_process_and_not_the_one_it_last_wrote() {
        let state_of =
            |written, held, live| rows_of(&[seen("fix the build", written, held, live)])[0].state;
        assert_eq!(state_of(State::Working, None, false), State::Interrupted);
        assert_eq!(
            state_of(State::NeedsInput, Some(Held::Run), false),
            State::Interrupted
        );
        assert_eq!(state_of(State::Idle, None, false), State::Stopped);
        assert_eq!(state_of(State::Working, None, true), State::Working);
        assert_eq!(
            state_of(State::NeedsInput, Some(Held::Run), true),
            State::NeedsInput
        );
        assert_eq!(state_of(State::Idle, None, true), State::Idle);
    }

    /// BG-16: a row holds the whole id for `attach`, the start of it for the screen, and the kind of
    /// a held prompt as a word and nothing of what it asks.
    #[test]
    fn a_row_holds_the_whole_id_and_the_start_of_it_and_names_the_kind_of_a_held_prompt() {
        let row = &rows_of(&[seen(
            "fix the build",
            State::NeedsInput,
            Some(Held::Fetch),
            true,
        )])[0];
        assert_eq!(row.id, "11111111-1111-4111-8111-111111111111");
        assert_eq!(row.short, "11111111");
        assert!(
            row.state_words
                .contains(&t!(sessions_held_fetch).to_string()),
            "{row:?}"
        );
    }

    /// BG-5, BG-16: no field of a row the list draws holds a control character, whichever field
    /// the person's typing reached.
    #[test]
    fn a_control_character_in_what_was_typed_cannot_reach_any_field_of_a_row() {
        let mut one = seen("fix\x1b[31m the\nbuild\r\x07", State::Idle, None, true);
        one.job.name = "na\x1b]0;me\x07\tx".to_string();
        one.job.directory = "/work/\x1b[2J/pro\nject".to_string();
        let row = &rows_of(&[one])[0];
        for field in [
            &row.name,
            &row.directory,
            &row.prompt,
            &row.state_words,
            &row.since,
            &row.short,
        ] {
            assert!(!field.chars().any(|c| c.is_control()), "{field:?}");
        }
        assert!(
            row.name.contains('\u{241b}') && row.directory.contains('\u{241b}'),
            "{row:?}"
        );
    }

    /// BG-5, BG-16, LAYER-3: a bidirectional control or a zero-width character in a name a session
    /// chose is written out as its code point, since it is not a control character and would
    /// otherwise reorder or hide the text around it on the terminal.
    #[test]
    fn a_bidirectional_control_in_a_session_name_or_directory_is_written_out() {
        let mut one = seen("fix", State::Idle, None, true);
        one.job.name = "inv\u{202e}oice\u{200b}".to_string();
        one.job.directory = "/work/\u{2066}pro\u{2069}ject".to_string();
        let row = &rows_of(&[one])[0];
        for field in [&row.name, &row.directory] {
            assert!(
                !field
                    .chars()
                    .any(|c| matches!(c, '\u{202e}' | '\u{200b}' | '\u{2066}' | '\u{2069}')),
                "{field:?}"
            );
        }
        assert!(row.name.contains("U+202E"), "{:?}", row.name);
        assert!(row.directory.contains("U+2066"), "{:?}", row.directory);
        assert!(
            super::shown("a\u{202e}b").contains("U+202E"),
            "the helper every message site uses leaves a bidirectional control raw"
        );
    }

    /// LAYER-3: the start of an id a line shows (`bg_started`, `bg_handed_over`,
    /// `reply_needs_input`, a list row) is drawn, since the id of a roster entry or a record is read
    /// from a file. The fault this rejects is taking the first characters of the id as they are.
    #[test]
    fn the_start_of_an_id_a_line_shows_is_drawn() {
        let shown = short_id("ab\u{1b}[2J\u{202e}cdef");
        assert!(
            !shown.chars().any(|c| c.is_control() || c == '\u{202e}'),
            "{shown:?}"
        );
        assert!(shown.starts_with("ab\u{241b}[2J"), "{shown:?}");
        assert_eq!(short_id("11111111-1111-4111"), "11111111");
        let mut one = seen("fix", State::Idle, None, true);
        one.job.id = "\u{1b}[2Jab\u{202e}cdefgh".to_string();
        let row = &rows_of(&[one])[0];
        assert!(
            !row.short.chars().any(|c| c.is_control() || c == '\u{202e}'),
            "{:?}",
            row.short
        );
        assert_eq!(
            row.id, "\u{1b}[2Jab\u{202e}cdefgh",
            "the id attach looks up stays as it is"
        );
    }

    /// SCREEN-16: a session is the same task for the list, the lines and the Sessions screen. The
    /// list and the screen say the screen's word for its status, and the lines say the word of BG-6,
    /// which a script reads: `idle` where the screen says `Ready`.
    #[test]
    fn the_list_and_the_screen_say_one_word_and_the_lines_say_the_word_of_bg_6() {
        let held = Some(Held::Write);
        let sessions = [
            seen("a", State::Working, None, true),
            seen("b", State::NeedsInput, held, true),
            seen("c", State::Idle, None, true),
            seen("d", State::Stopped, None, false),
            seen("e", State::Working, None, false),
        ];
        let tasks = entry_tasks(&sessions);
        let rows = super::rows_of(&tasks);
        let lines = super::lines_of(&tasks);
        let words = [
            ("Working", "working"),
            ("Needs input (write)", "needs input (write)"),
            ("Ready", "idle"),
            ("Stopped", "stopped"),
            ("Interrupted", "interrupted"),
        ];
        for (((task, row), line), (screen, script)) in
            tasks.iter().zip(&rows).zip(&lines).zip(words)
        {
            assert_eq!(row.state_words, screen, "the list");
            assert_eq!(
                row.state_words,
                bravebot_tui::sessions_screen::status_in_words(task.status, task.held),
                "the list and the screen disagree"
            );
            assert!(line.contains(&format!("  {script}  ")), "{line:?}");
            let screen_row = bravebot_tui::sessions_screen::Row::of(task.clone());
            assert_eq!(row.name, screen_row.title, "the name");
            assert_eq!(row.id, screen_row.task.id);
        }
    }

    /// BG-2, BACKEND-48 (R5, R8): a model typed for a background session that the machine-level
    /// layer refuses ends the start in the terminal, with the code of a configuration problem, before
    /// anything is left in the roster: no entry, no directory, no launch choice. The same start on a
    /// model the layer allows is not ended by the check, so the refusal is the layer's and not the
    /// fixture's.
    ///
    /// Rejects a start that asks about the default model and not the typed one (the typed model is
    /// never refused), and one that leaves the choice in the roster before asking (the refused start
    /// leaves a session directory behind).
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_typed_model_the_managed_layer_refuses_starts_nothing_and_leaves_the_roster_empty() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/test-scratch")
            .join(format!("bg-launch-refused-{}", std::process::id()));
        std::fs::remove_dir_all(&root).ok();
        std::fs::create_dir_all(&root).expect("a scratch directory");
        let file = root.join("managed.json");
        std::fs::write(&file, r#"{"models": {"deny": ["a-denied-pick"]}}"#)
            .expect("a managed file");
        let mut config = bravebot_config::Config::from_lookup(|name| match name {
            bravebot_config::env_var::ENDPOINT => Some("https://example.invalid".into()),
            bravebot_config::env_var::KEY_ID => Some("a-key-id".into()),
            bravebot_config::env_var::SIGNING_KEY => Some("a-signing-key".into()),
            _ => None,
        })
        .expect("a configured gateway");
        config.models = bravebot_config::Managed::at(&file).models().clone();
        let jobs = root.join("jobs");
        let roster = Roster::at(jobs.clone());
        let choice = bravebot_session::jobs::LaunchChoice {
            model: Some("a-denied-pick".into()),
            effort: None,
        };

        let ended = launch(&mut config, &roster, "fix the build", &choice);

        assert_eq!(ended, Ending::Configuration.code());
        assert!(roster.list().is_empty(), "a refused start is in the roster");
        assert!(
            std::fs::read_dir(&jobs).is_err_and(|err| err.kind() == std::io::ErrorKind::NotFound),
            "a refused start left something in the roster's directory: {:?}",
            std::fs::read_dir(&jobs).map(|found| found.count())
        );
        assert!(
            crate::import::before_the_session(&mut config, Some("an-allowed-pick")).is_none(),
            "the fixture refuses a model the layer allows"
        );
        std::fs::remove_dir_all(&root).ok();
    }

    /// BG-2 (R6): the model and level typed for a background start are left in the new session's
    /// directory before the process is started, and are the ones read back from it, so the process
    /// and each later one that hosts the session run under them. The start is given the session's
    /// id and sees the choice already there.
    ///
    /// Rejects a start that does not leave the choice (the roster reads back the default), one that
    /// leaves it after starting the process, and one that leaves a different choice.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_background_start_leaves_the_typed_choice_before_it_starts_the_process() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/test-scratch")
            .join(format!("bg-launch-choice-{}", std::process::id()));
        std::fs::remove_dir_all(&root).ok();
        std::fs::create_dir_all(&root).expect("a scratch directory");
        let mut config = bravebot_config::Config::from_lookup(|name| match name {
            bravebot_config::env_var::ENDPOINT => Some("https://example.invalid".into()),
            bravebot_config::env_var::KEY_ID => Some("a-key-id".into()),
            bravebot_config::env_var::SIGNING_KEY => Some("a-signing-key".into()),
            _ => None,
        })
        .expect("a configured gateway");
        let roster = Roster::at(root.join("jobs"));
        let choice = bravebot_session::jobs::LaunchChoice {
            model: Some("an-allowed-pick".into()),
            effort: Some(bravebot_session::store::Effort::Low),
        };
        let mut seen_by_the_start = None;

        let ended = launch_through(&mut config, &roster, &choice, |id| {
            seen_by_the_start = Some((id.to_string(), roster.launch_choice(id)));
            Ok(())
        });

        assert_eq!(ended, ExitCode::SUCCESS);
        let (id, at_the_start) = seen_by_the_start.expect("the process was never started");
        assert_eq!(at_the_start.expect("a choice"), choice);
        assert_eq!(roster.launch_choice(&id).expect("a choice"), choice);
        std::fs::remove_dir_all(&root).ok();
    }
}

/// BG-9: the first line a session answers an attach with has to be whole by one deadline.
#[cfg(all(test, unix))]
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
mod the_attach_answer {
    use super::*;
    use crate::host::Waits;
    use std::cell::RefCell;
    use std::io::{BufReader, Cursor, ErrorKind, Read};
    use std::os::unix::net::UnixStream;
    use std::rc::Rc;
    use std::time::{Duration, Instant};

    /// What was done to a [`Scripted`] stream, which the test reads after the call.
    #[derive(Default)]
    struct Wire {
        /// Every wait asked for, in order, including the ones that were refused.
        asked: Vec<Option<Duration>>,
        /// The wait a read is bounded by now.
        wait: Option<Duration>,
        polling: bool,
        /// A read had nothing to return and no wait to bound it, which on a socket never returns.
        read_unbounded: bool,
    }

    /// A stream with its answer written, open or ended after it, that refuses the waits `refuses`
    /// names and never blocks: a read with nothing to return fails at once, and the wire says
    /// whether a real one would have had no bound.
    struct Scripted {
        unread: Cursor<Vec<u8>>,
        open: bool,
        refuses: fn(Option<Duration>) -> bool,
        /// Whether a move into (`true`) or out of (`false`) reading without waiting is refused.
        refuses_polling: fn(bool) -> bool,
        wire: Rc<RefCell<Wire>>,
    }

    fn scripted(
        written: &str,
        open: bool,
        refuses: fn(Option<Duration>) -> bool,
    ) -> (BufReader<Scripted>, Rc<RefCell<Wire>>) {
        scripted_polling(written, open, refuses, |_| false)
    }

    fn scripted_polling(
        written: &str,
        open: bool,
        refuses: fn(Option<Duration>) -> bool,
        refuses_polling: fn(bool) -> bool,
    ) -> (BufReader<Scripted>, Rc<RefCell<Wire>>) {
        let wire = Rc::new(RefCell::new(Wire::default()));
        let stream = Scripted {
            unread: Cursor::new(written.as_bytes().to_vec()),
            open,
            refuses,
            refuses_polling,
            wire: Rc::clone(&wire),
        };
        (BufReader::new(stream), wire)
    }

    fn refused() -> std::io::Error {
        std::io::Error::new(ErrorKind::InvalidInput, "the wait was refused")
    }

    fn mode_refused() -> std::io::Error {
        std::io::Error::new(ErrorKind::PermissionDenied, "the mode was refused")
    }

    impl Read for Scripted {
        fn read(&mut self, into: &mut [u8]) -> std::io::Result<usize> {
            let read = self.unread.read(into)?;
            if read > 0 || !self.open {
                return Ok(read);
            }
            let mut wire = self.wire.borrow_mut();
            if wire.polling {
                return Err(ErrorKind::WouldBlock.into());
            }
            wire.read_unbounded |= wire.wait.is_none();
            Err(ErrorKind::TimedOut.into())
        }
    }

    impl Waits for Scripted {
        fn limit_wait(&self, wait: Option<Duration>) -> std::io::Result<()> {
            let mut wire = self.wire.borrow_mut();
            wire.asked.push(wait);
            if (self.refuses)(wait) {
                return Err(refused());
            }
            wire.wait = wait;
            Ok(())
        }

        fn set_polling(&self, polling: bool) -> std::io::Result<()> {
            if (self.refuses_polling)(polling) {
                return Err(mode_refused());
            }
            self.wire.borrow_mut().polling = polling;
            Ok(())
        }
    }

    /// Refuses no wait.
    fn none(_: Option<Duration>) -> bool {
        false
    }

    /// Refuses the move to the wait attached traffic runs under.
    fn the_poll_wait(wait: Option<Duration>) -> bool {
        wait == Some(ATTACH_POLL)
    }

    /// Refuses every wait, as macOS does for a socket the session closed.
    fn every_wait(_: Option<Duration>) -> bool {
        true
    }

    /// Refuses the move into reading without waiting.
    fn entering_polling(polling: bool) -> bool {
        polling
    }

    /// Refuses the move back to waiting.
    fn leaving_polling(polling: bool) -> bool {
        !polling
    }

    const LONG: Duration = Duration::from_secs(20);

    /// How long a test waits for the handshake to end before it closes the peer and fails.
    const WATCHDOG: Duration = Duration::from_secs(10);

    /// Runs the handshake on a thread of its own, so a read that is never bounded fails the test
    /// at `WATCHDOG` and not by hanging. The result comes with the instant the handshake ended, and
    /// is `None` where it did not end in time. The caller closes the peer before it asserts, which
    /// ends a read that is still waiting.
    fn heard_on_a_thread(
        from: BufReader<UnixStream>,
        deadline: Instant,
    ) -> Option<(Result<(), String>, Instant)> {
        let (done, ended) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let mut from = from;
            let told = hear_the_attach_answer(&mut from, "build", deadline);
            done.send((told, Instant::now())).ok();
        });
        ended.recv_timeout(WATCHDOG).ok()
    }

    fn not_answered() -> String {
        t!(attach_not_answered, name = "build".to_string()).to_string()
    }

    fn not_running() -> String {
        t!(attach_not_running, name = "build".to_string()).to_string()
    }

    fn unreachable() -> String {
        t!(
            attach_unreachable,
            name = "build".to_string(),
            problem = refused()
        )
        .to_string()
    }

    /// BG-9: a session that accepts the attach and never answers fails it at the deadline with the
    /// sentence that names the session and says it did not answer, and not with the sentence for a
    /// session that is not running, which the roster contradicts.
    ///
    /// It rejects a read with no bound (the test would not end) and one that reports the silence as
    /// `attach_not_running`.
    #[test]
    fn a_session_that_never_answers_fails_the_attach_at_the_deadline() {
        let (client, session) = UnixStream::pair().expect("a pair");
        let from = BufReader::new(client);
        let started = Instant::now();
        let heard = heard_on_a_thread(from, started + Duration::from_millis(300));
        drop(session);
        let (told, ended) = heard.expect("the handshake ended with no answer from the peer");
        let told = told.expect_err("no answer is a failed attach");
        let took = ended.duration_since(started);
        assert_eq!(told, not_answered());
        assert!(told.contains("build"), "{told}");
        assert_ne!(told, not_running());
        assert!(took >= Duration::from_millis(300), "{took:?}");
        assert!(took < Duration::from_secs(5), "{took:?}");
    }

    /// BG-9: a session that sends a byte at a time and never a newline fails the attach at the same
    /// deadline as one that sends nothing, so the deadline is of the whole line and not of each read.
    ///
    /// It rejects a timeout that restarts with every byte, which the writer outruns until the 64 KiB
    /// bound or its own end, long after the deadline.
    #[test]
    fn a_session_that_trickles_bytes_without_a_newline_fails_at_the_same_deadline() {
        use std::io::Write;
        use std::sync::Arc;
        use std::sync::atomic::{AtomicBool, Ordering};

        let (client, mut session) = UnixStream::pair().expect("a pair");
        let stop = Arc::new(AtomicBool::new(false));
        let trickle = {
            let stop = Arc::clone(&stop);
            std::thread::spawn(move || {
                for _ in 0..100 {
                    if stop.load(Ordering::Relaxed) || session.write_all(b"o").is_err() {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(50));
                }
                session
            })
        };
        let from = BufReader::new(client);
        let started = Instant::now();
        let heard = heard_on_a_thread(from, started + Duration::from_millis(300));
        stop.store(true, Ordering::Relaxed);
        let session = trickle.join().expect("the writer ended");
        drop(session);
        let (told, ended) = heard.expect("the handshake ended while bytes kept arriving");
        let took = ended.duration_since(started);
        assert_eq!(told, Err(not_answered()));
        assert!(took >= Duration::from_millis(300), "{took:?}");
        assert!(
            took < Duration::from_millis(1500),
            "the deadline restarted with the bytes: {took:?}"
        );
    }

    /// BG-9: a session that ends without answering is a session that is not running, whatever the
    /// socket does when asked for a wait. macOS refuses the wait on a closed peer, and the answer is
    /// still `attach_not_running`.
    ///
    /// It rejects reporting the refused wait as the session being unreachable, and treating the end
    /// of the stream as the deadline passing.
    #[test]
    fn a_session_that_closes_without_answering_is_not_running() {
        let (client, session) = UnixStream::pair().expect("a pair");
        drop(session);
        let mut from = BufReader::new(client);
        let told = hear_the_attach_answer(&mut from, "build", Instant::now() + LONG);
        assert_eq!(told, Err(not_running()));

        let (mut from, wire) = scripted("", false, every_wait);
        let told = hear_the_attach_answer(&mut from, "build", Instant::now() + LONG);
        assert_eq!(told, Err(not_running()));
        assert!(!wire.borrow().read_unbounded);
    }

    /// BG-9: where the stream cannot be changed to read without waiting, or cannot be changed back
    /// to waiting afterwards, the attach fails as unreachable with the problem.
    /// The stream is not reported as a session that is not running, because it was not seen to end.
    ///
    /// It rejects reading a failure to change the stream's mode as the end of the stream, which would
    /// tell the person the session is not running when nothing showed it.
    #[test]
    fn a_stream_whose_mode_cannot_be_changed_for_the_read_fails_the_attach_as_unreachable() {
        for refuses_polling in [entering_polling, leaving_polling] {
            let (mut from, wire) = scripted_polling("", false, every_wait, refuses_polling);
            let told = hear_the_attach_answer(&mut from, "build", Instant::now() + LONG);
            let told = told.expect_err("a mode that cannot be changed is a failed attach");
            assert_ne!(told, not_running());
            assert_eq!(
                told,
                t!(
                    attach_unreachable,
                    name = "build".to_string(),
                    problem = mode_refused()
                )
                .to_string()
            );
            assert!(!wire.borrow().read_unbounded);
        }
    }

    /// BG-9: a stream that cannot be made to return at once fails the attach, naming the problem,
    /// and no read is made that a silent session could hold for ever.
    ///
    /// It rejects ignoring the failure of the change of mode, which reads with whatever mode the
    /// socket had.
    #[test]
    fn a_stream_that_cannot_be_read_without_waiting_fails_the_attach_and_makes_no_read() {
        let (mut from, wire) = scripted_polling("", true, none, entering_polling);
        let told = hear_the_attach_answer(&mut from, "build", Instant::now() + LONG);
        assert_eq!(
            told,
            Err(t!(
                attach_unreachable,
                name = "build".to_string(),
                problem = mode_refused()
            )
            .to_string())
        );
        let wire = wire.borrow();
        assert!(!wire.read_unbounded, "a read had no bound");
        assert!(wire.wait.is_none(), "{:?}", wire.wait);
        assert!(wire.asked.is_empty(), "{:?}", wire.asked);
    }

    /// BG-9: a session that answered `ok` and whose wait cannot then be moved to the one attached
    /// traffic runs under fails the attach. The terminal is not joined with no read timeout set,
    /// which would leave its look at its own input waiting on a silent session.
    ///
    /// It rejects ignoring the failure to install the poll wait, which joins with no wait on the
    /// socket.
    #[test]
    fn a_wait_that_cannot_be_moved_after_ok_fails_the_attach() {
        let (mut from, wire) = scripted("ok\n", true, the_poll_wait);
        let told = hear_the_attach_answer(&mut from, "build", Instant::now() + LONG);
        assert_eq!(told, Err(unreachable()));
        let wire = wire.borrow();
        assert_eq!(wire.asked.last(), Some(&Some(ATTACH_POLL)));
        assert!(!wire.read_unbounded);
    }

    /// BG-9: where macOS refuses every wait, a session that answered `ok` and closed fails the
    /// attach as unreachable, with the answer read from what it had already sent.
    #[test]
    fn a_session_that_answers_ok_and_closes_fails_where_no_wait_can_be_set() {
        let (mut from, wire) = scripted("ok\n", false, every_wait);
        let told = hear_the_attach_answer(&mut from, "build", Instant::now() + LONG);
        assert_eq!(told, Err(unreachable()));
        assert!(!wire.borrow().read_unbounded);
    }

    /// BG-9: after `ok` the only wait set is the one attached traffic polls with, so a session idle
    /// for longer than the deadline is not cut off by it.
    ///
    /// It rejects installing no wait after `ok`, which would stop the terminal looking at its own
    /// input, and a wait other than the poll.
    #[test]
    fn after_ok_the_only_wait_left_is_the_poll_and_idle_time_is_not_bounded_by_the_deadline() {
        let (mut from, wire) = scripted("ok\n", true, none);
        assert_eq!(
            hear_the_attach_answer(&mut from, "build", Instant::now() + LONG),
            Ok(())
        );
        {
            let wire = wire.borrow();
            assert_eq!(wire.wait, Some(ATTACH_POLL));
            assert_eq!(wire.asked.last(), Some(&Some(ATTACH_POLL)));
            let handshake = &wire.asked[..wire.asked.len() - 1];
            assert!(
                handshake.iter().all(|wait| *wait != Some(ATTACH_POLL)),
                "{:?}",
                wire.asked
            );
        }

        let (client, mut session) = UnixStream::pair().expect("a pair");
        std::io::Write::write_all(&mut session, b"ok\n").expect("the answer");
        let mut from = BufReader::new(client);
        let deadline = Instant::now() + Duration::from_millis(100);
        assert_eq!(hear_the_attach_answer(&mut from, "build", deadline), Ok(()));
        let mut one = [0u8; 1];
        let (idled, heard) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let mut one = [0u8; 1];
            let began = Instant::now();
            let idle = from.read(&mut one);
            let waited = began.elapsed();
            idled.send((idle, waited, from)).ok();
        });
        // The watchdog only ends the test when the read never returns. The wait itself is the
        // time the worker measured around the read.
        let heard = heard.recv_timeout(WATCHDOG).ok();
        if heard.is_none() {
            session.shutdown(std::net::Shutdown::Both).ok();
        }
        let (idle, waited, mut from) =
            heard.expect("the idle read was left waiting for ever after the answer");
        let idle = idle.expect_err("an idle session has sent nothing");
        assert!(
            matches!(idle.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut),
            "{idle:?}"
        );
        // The read waits about `ATTACH_POLL`. A read left nonblocking returns at once, and one
        // bounded by the 100 ms deadline or left unbounded falls outside this range. The range is
        // wide on both sides because platforms round and schedule socket timeouts differently.
        let least = ATTACH_POLL - Duration::from_millis(50);
        let most = ATTACH_POLL * 8;
        assert!(
            waited >= least,
            "the idle read returned before the poll: {waited:?}"
        );
        assert!(
            waited <= most,
            "the idle read waited longer than the poll: {waited:?}"
        );
        std::io::Write::write_all(&mut session, b"x").expect("output after the deadline");
        assert_eq!(from.read(&mut one).expect("output"), 1);
    }

    /// BG-13: `ok` joins, `attached` and `stopping` are failures with their own sentences, a word
    /// that is none of them is not-running, and a failed attach leaves no ATTACH_POLL set.
    ///
    /// It rejects reading a first line that is not `ok` as joined, and `stopping` as `attached`.
    #[test]
    fn the_words_a_session_answers_with_are_told_as_they_were_before_the_deadline() {
        for (written, told) in [
            ("ok\n", Ok(())),
            (
                "attached\r\n",
                Err(t!(attach_taken, name = "build".to_string()).to_string()),
            ),
            (
                "stopping\n",
                Err(t!(attach_stopping, name = "build".to_string()).to_string()),
            ),
            ("working\n", Err(not_running())),
        ] {
            let (mut from, wire) = scripted(written, true, none);
            assert_eq!(
                hear_the_attach_answer(&mut from, "build", Instant::now() + LONG),
                told,
                "{written:?}"
            );
            let joined = told.is_ok();
            assert_eq!(
                wire.borrow().asked.contains(&Some(ATTACH_POLL)),
                joined,
                "{written:?}"
            );
        }
    }
}

/// BG-10: the first line a session answers a reply with has to be whole by one deadline.
#[cfg(all(test, unix))]
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
mod the_reply_answer {
    use super::*;
    use crate::host::Waits;
    use std::cell::RefCell;
    use std::io::{Cursor, ErrorKind, Read};
    use std::os::unix::net::UnixStream;
    use std::rc::Rc;
    use std::time::{Duration, Instant};

    /// What was done to an [`Answering`] stream, which the test reads after the call.
    #[derive(Default)]
    struct Traffic {
        /// How many reads were made.
        reads: usize,
        /// Everything written to the stream.
        written: Vec<u8>,
        polling: bool,
        /// A read had nothing to return and was not polling, which on a socket may never return.
        read_that_could_wait_for_ever: bool,
    }

    /// A stream with its answer written, open or ended after it. It never blocks: a read with
    /// nothing to return and no polling mode fails at once and is recorded.
    struct Answering {
        unread: Cursor<Vec<u8>>,
        open: bool,
        /// Whether the move into reading without waiting is refused.
        refuses_polling: bool,
        /// Whether the move back to waiting is refused, as macOS does for a peer that closed.
        refuses_waiting: bool,
        traffic: Rc<RefCell<Traffic>>,
    }

    fn answering(
        written: &str,
        open: bool,
        refuses_polling: bool,
    ) -> (Answering, Rc<RefCell<Traffic>>) {
        let traffic = Rc::new(RefCell::new(Traffic::default()));
        let stream = Answering {
            unread: Cursor::new(written.as_bytes().to_vec()),
            open,
            refuses_polling,
            refuses_waiting: false,
            traffic: Rc::clone(&traffic),
        };
        (stream, traffic)
    }

    impl Read for Answering {
        fn read(&mut self, into: &mut [u8]) -> std::io::Result<usize> {
            let mut traffic = self.traffic.borrow_mut();
            traffic.reads += 1;
            let read = self.unread.read(into)?;
            if read > 0 || !self.open {
                return Ok(read);
            }
            if traffic.polling {
                return Err(ErrorKind::WouldBlock.into());
            }
            traffic.read_that_could_wait_for_ever = true;
            Err(ErrorKind::TimedOut.into())
        }
    }

    impl Write for Answering {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.traffic.borrow_mut().written.extend_from_slice(bytes);
            Ok(bytes.len())
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    impl Waits for Answering {
        fn limit_wait(&self, _: Option<Duration>) -> std::io::Result<()> {
            Ok(())
        }

        fn set_polling(&self, polling: bool) -> std::io::Result<()> {
            if (polling && self.refuses_polling) || (!polling && self.refuses_waiting) {
                return Err(std::io::Error::new(
                    ErrorKind::PermissionDenied,
                    "the mode was refused",
                ));
            }
            self.traffic.borrow_mut().polling = polling;
            Ok(())
        }
    }

    const LONG: Duration = Duration::from_secs(20);

    /// How long a test waits for the reply to end before it fails. A reply that is never bounded
    /// fails the test here and does not hang it.
    const WATCHDOG: Duration = Duration::from_secs(10);

    fn reply_over_answering(stream: Answering) -> Result<String, String> {
        reply_over(stream, "secret", "hello", "build", "3f2a9c1e", LONG)
    }

    /// Runs the reply on a thread of its own and says when it ended, `None` where it did not end by
    /// `WATCHDOG`.
    fn replied_on_a_thread(
        stream: UnixStream,
        answer_within: Duration,
    ) -> Option<(Result<String, String>, Instant)> {
        let (done, ended) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let told = reply_over(
                stream,
                "secret",
                "hello",
                "build",
                "3f2a9c1e",
                answer_within,
            );
            done.send((told, Instant::now())).ok();
        });
        ended.recv_timeout(WATCHDOG).ok()
    }

    fn not_answered() -> String {
        t!(reply_not_answered, name = "build".to_string()).to_string()
    }

    fn not_sent() -> String {
        t!(reply_not_sent, name = "build".to_string()).to_string()
    }

    fn sent() -> String {
        t!(reply_sent, name = "build".to_string()).to_string()
    }

    /// BG-10: a session that takes the reply and never answers fails it at the deadline with the
    /// sentence that names the session and says it did not answer, and not with `reply_not_sent`.
    ///
    /// It rejects a read with no bound (the test would not end), a read that gives up before the
    /// deadline, and reporting the silence as `reply_not_sent`.
    #[test]
    fn a_session_that_takes_the_reply_and_stays_silent_fails_at_the_deadline_and_says_so() {
        let (client, mut session) = UnixStream::pair().expect("a pair");
        session
            .set_read_timeout(Some(WATCHDOG))
            .expect("a bound on the read");
        let started = Instant::now();
        let heard = replied_on_a_thread(client, Duration::from_millis(300));
        // The watchdog result comes first, so a reply that never wrote fails here and the read of
        // the request below is not left waiting for bytes that were never sent.
        let (told, ended) = heard.expect("the reply ended with no answer from the peer");
        let mut asked = [0u8; 19];
        session.read_exact(&mut asked).expect("the request");
        drop(session);
        let told = told.expect_err("no answer is a failed reply");
        let took = ended.duration_since(started);
        assert_eq!(&asked, b"secret\nreply\nhello\n");
        assert_eq!(told, not_answered());
        assert!(told.contains("build"), "{told}");
        assert_ne!(told, not_sent());
        assert!(took >= Duration::from_millis(300), "{took:?}");
        assert!(took < Duration::from_secs(5), "{took:?}");
    }

    /// BG-10: a session that sends a byte at a time and never a newline fails the reply at the same
    /// deadline as one that sends nothing, so the deadline is of the whole line and not of each read.
    ///
    /// It rejects a timeout that restarts with every byte, which the writer outruns until its own
    /// end, long after the deadline.
    #[test]
    fn a_session_that_trickles_bytes_without_a_newline_fails_the_reply_at_the_same_deadline() {
        use std::io::Write;
        use std::sync::Arc;
        use std::sync::atomic::{AtomicBool, Ordering};

        let (client, mut session) = UnixStream::pair().expect("a pair");
        let stop = Arc::new(AtomicBool::new(false));
        let trickle = {
            let stop = Arc::clone(&stop);
            std::thread::spawn(move || {
                for _ in 0..100 {
                    if stop.load(Ordering::Relaxed) || session.write_all(b"o").is_err() {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(50));
                }
                session
            })
        };
        let started = Instant::now();
        let heard = replied_on_a_thread(client, Duration::from_millis(300));
        stop.store(true, Ordering::Relaxed);
        let session = trickle.join().expect("the writer ended");
        drop(session);
        let (told, ended) = heard.expect("the reply ended while bytes kept arriving");
        let took = ended.duration_since(started);
        assert_eq!(told, Err(not_answered()));
        assert!(took >= Duration::from_millis(300), "{took:?}");
        assert!(
            took < Duration::from_millis(1500),
            "the deadline restarted with the bytes: {took:?}"
        );
    }

    /// BG-10: a stream that cannot be made to return at once fails the reply as unreachable, naming
    /// the problem, and no read is made that a silent session could hold for ever.
    ///
    /// It rejects ignoring the failure of the change of mode, which reads with whatever mode the
    /// socket had, and reporting it as `reply_not_sent` or as no answer.
    #[test]
    fn a_stream_that_cannot_be_read_without_waiting_fails_the_reply_and_makes_no_read() {
        let (stream, traffic) = answering("", true, true);
        let told = reply_over_answering(stream);
        let problem = std::io::Error::new(ErrorKind::PermissionDenied, "the mode was refused");
        assert_eq!(
            told,
            Err(t!(
                reply_unreachable,
                name = "build".to_string(),
                problem = problem
            )
            .to_string())
        );
        let told = told.expect_err("a mode that cannot be changed is a failed reply");
        assert_ne!(told, not_sent());
        assert_ne!(told, not_answered());
        let traffic = traffic.borrow();
        assert_eq!(traffic.reads, 0, "a read was made");
        assert!(!traffic.read_that_could_wait_for_ever);

        // With the mode allowed, the same stream is read and its answer heard.
        let (stream, traffic) = answering("ok\n", true, false);
        assert_eq!(reply_over_answering(stream), Ok(sent()));
        assert_eq!(traffic.borrow().reads, 1);
    }

    /// BG-10: a session that closes without a whole line is `reply_not_sent` at once, and not the
    /// failure for a session that did not answer in time.
    ///
    /// It rejects reporting the end of the stream as the deadline passing.
    #[test]
    fn a_session_that_closes_without_a_whole_answer_is_told_as_not_sent_and_not_as_silent() {
        for written in ["", "ok"] {
            let (stream, traffic) = answering(written, false, false);
            assert_eq!(reply_over_answering(stream), Err(not_sent()), "{written:?}");
            assert!(!traffic.borrow().read_that_could_wait_for_ever);
        }

        let (client, mut session) = UnixStream::pair().expect("a pair");
        // The peer reads the request and closes with no answer.
        let host = std::thread::spawn(move || {
            let mut asked = [0u8; 19];
            session.read_exact(&mut asked).expect("the request");
        });
        let started = Instant::now();
        let told = reply_over(client, "secret", "hello", "build", "3f2a9c1e", LONG);
        host.join().expect("the host ended");
        assert_eq!(told, Err(not_sent()));
        assert!(started.elapsed() < Duration::from_secs(5));
    }

    /// BG-10: a session that answers `ok` and closes at once, as the host does, is heard as having
    /// taken the prompt, including where the stream cannot then be put back to waiting.
    ///
    /// It rejects failing the reply because of what the socket does after the answer is read.
    #[test]
    fn a_session_that_answers_ok_and_closes_has_taken_the_reply() {
        let (mut stream, traffic) = answering("ok\n", false, false);
        stream.refuses_waiting = true;
        assert_eq!(reply_over_answering(stream), Ok(sent()));
        assert_eq!(traffic.borrow().written, b"secret\nreply\nhello\n");

        let (client, mut session) = UnixStream::pair().expect("a pair");
        // As the host does: read the request, write the word and drop the stream.
        let host = std::thread::spawn(move || {
            session
                .set_read_timeout(Some(WATCHDOG))
                .expect("a bound on the read");
            let mut asked = [0u8; 19];
            session.read_exact(&mut asked).expect("the request");
            std::io::Write::write_all(&mut session, b"ok\n").expect("the answer");
            asked.to_vec()
        });
        let told = reply_over(client, "secret", "hello", "build", "3f2a9c1e", LONG);
        assert_eq!(
            host.join().expect("the host ended"),
            b"secret\nreply\nhello\n"
        );
        assert_eq!(told, Ok(sent()));
    }
}

/// BG-19: `logs_over` reads an acknowledgement and then the bytes a session kept, under one
/// deadline for the whole exchange, and never writes anything after the request.
#[cfg(all(test, unix))]
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
mod the_logs_answer {
    use super::*;
    use std::io::Read;
    use std::os::unix::net::UnixStream;
    use std::time::{Duration, Instant};

    const LONG: Duration = Duration::from_secs(20);

    /// How long a test waits for `logs_over` to end before it fails. A call that is never bounded
    /// fails the test here and does not hang it.
    const WATCHDOG: Duration = Duration::from_secs(10);

    fn logs_over_on_a_thread(
        stream: UnixStream,
        answer_within: Duration,
    ) -> Option<(Result<Vec<u8>, String>, Instant)> {
        let (done, ended) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let told = logs_over(stream, "secret", "build", answer_within);
            done.send((told, Instant::now())).ok();
        });
        ended.recv_timeout(WATCHDOG).ok()
    }

    fn not_answered() -> String {
        t!(logs_not_answered, name = "build".to_string()).to_string()
    }

    fn not_running() -> String {
        t!(logs_not_running, name = "build".to_string()).to_string()
    }

    /// BG-19: a session that takes the request and never answers fails `logs` at the deadline with
    /// the sentence that says it did not answer, and not with `logs_not_running`, which the open
    /// connection contradicts.
    ///
    /// It rejects a read with no bound (the test would not end) and reporting the silence as the
    /// session not running.
    #[test]
    fn a_session_that_never_answers_the_logs_request_fails_at_the_deadline_and_says_so() {
        let (client, mut session) = UnixStream::pair().expect("a pair");
        session
            .set_read_timeout(Some(WATCHDOG))
            .expect("a bound on the read");
        let started = Instant::now();
        let heard = logs_over_on_a_thread(client, Duration::from_millis(300));
        let (told, ended) = heard.expect("logs ended with no answer from the peer");
        let mut asked = [0u8; 12];
        session.read_exact(&mut asked).expect("the request");
        drop(session);
        let told = told.expect_err("no answer is a failed logs request");
        let took = ended.duration_since(started);
        assert_eq!(&asked, b"secret\nlogs\n");
        assert_eq!(told, not_answered());
        assert_ne!(told, not_running());
        assert!(took >= Duration::from_millis(300), "{took:?}");
        assert!(took < Duration::from_secs(5), "{took:?}");
    }

    /// BG-19: a session that closes without acknowledging is read as not running, whatever it sent
    /// before closing, and not as having kept nothing. The wrong implementation this rejects is one
    /// that reads whatever bytes arrived before the close as the backlog: closed-and-empty would
    /// then read the same as a session that opened, acknowledged and genuinely kept nothing.
    #[test]
    fn a_session_that_closes_without_acknowledging_is_not_running() {
        let (client, session) = UnixStream::pair().expect("a pair");
        drop(session);
        assert_eq!(
            logs_over(client, "secret", "build", LONG),
            Err(not_running())
        );

        let (client, mut session) = UnixStream::pair().expect("a pair");
        let host = std::thread::spawn(move || {
            let mut asked = [0u8; 12];
            session.read_exact(&mut asked).expect("the request");
            // Closes without the "ok" acknowledgement, as a secret that did not match would.
        });
        let told = logs_over(client, "secret", "build", LONG);
        host.join().expect("the host ended");
        assert_eq!(told, Err(not_running()));
    }

    /// BG-19: a session that acknowledges and then has nothing kept closes right after the
    /// acknowledgement, and that is read as an empty answer, not as a failure. Read beside the
    /// test above, the two together are what tells an empty backlog apart from a connection that
    /// was never accepted.
    #[test]
    fn a_session_that_acknowledges_and_kept_nothing_answers_with_nothing() {
        let (client, mut session) = UnixStream::pair().expect("a pair");
        let host = std::thread::spawn(move || {
            let mut asked = [0u8; 12];
            session.read_exact(&mut asked).expect("the request");
            std::io::Write::write_all(&mut session, b"ok\n").expect("the acknowledgement");
        });
        let told = logs_over(client, "secret", "build", LONG);
        host.join().expect("the host ended");
        assert_eq!(told, Ok(Vec::new()));
    }

    /// BG-19: a session that acknowledges and then sends what it kept gives the whole of it, and
    /// the request it reads is `logs`, never a line that could be taken for a reply or an attach.
    #[test]
    fn a_session_that_kept_something_gives_the_whole_of_it() {
        let (client, mut session) = UnixStream::pair().expect("a pair");
        let host = std::thread::spawn(move || {
            let mut asked = [0u8; 12];
            session.read_exact(&mut asked).expect("the request");
            std::io::Write::write_all(&mut session, b"ok\nall done\n").expect("the answer");
            asked.to_vec()
        });
        let told = logs_over(client, "secret", "build", LONG);
        let asked = host.join().expect("the host ended");
        assert_eq!(asked, b"secret\nlogs\n");
        assert_eq!(told, Ok(b"all done\n".to_vec()));
    }

    /// BG-19: a session that acknowledges and then trickles the rest without ever closing fails at
    /// the deadline, so a late or silent peer cannot hold the request open forever.
    #[test]
    fn a_session_that_trickles_the_backlog_without_closing_fails_at_the_deadline() {
        use std::sync::Arc;
        use std::sync::atomic::{AtomicBool, Ordering};

        let (client, mut session) = UnixStream::pair().expect("a pair");
        let stop = Arc::new(AtomicBool::new(false));
        let trickle = {
            let stop = Arc::clone(&stop);
            std::thread::spawn(move || {
                let mut asked = [0u8; 12];
                session.read_exact(&mut asked).expect("the request");
                std::io::Write::write_all(&mut session, b"ok\n").expect("the acknowledgement");
                for _ in 0..100 {
                    if stop.load(Ordering::Relaxed)
                        || std::io::Write::write_all(&mut session, b"o").is_err()
                    {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(50));
                }
                session
            })
        };
        let started = Instant::now();
        let heard = logs_over_on_a_thread(client, Duration::from_millis(300));
        stop.store(true, Ordering::Relaxed);
        let session = trickle.join().expect("the writer ended");
        drop(session);
        let (told, ended) = heard.expect("logs ended while bytes kept arriving");
        let took = ended.duration_since(started);
        assert_eq!(told, Err(not_answered()));
        assert!(took >= Duration::from_millis(300), "{took:?}");
        assert!(
            took < Duration::from_millis(1500),
            "the deadline restarted with the bytes: {took:?}"
        );
    }
}

/// BG-19: what `write_logs` sends to standard output is decided by a fact about the stream, never
/// by a byte of what a session wrote.
#[cfg(all(test, unix))]
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
mod the_logs_written_to_standard_output {
    use super::*;

    /// BG-16, CLI-5: bytes a session wrote are pictured, with their line breaks kept, when they are
    /// written to a terminal, so a control character in them cannot move the cursor or recolour the
    /// screen it is read on.
    #[test]
    fn control_characters_are_pictured_on_a_terminal() {
        let mut out = Vec::new();
        write_logs(b"a\x1b[2Jb\nc\td", true, &mut out);
        let shown = String::from_utf8(out).expect("pictured text is text");
        assert!(!shown.contains('\x1b'), "{shown}");
        assert!(!shown.contains('\t'), "{shown}");
        assert!(shown.contains('\n'), "the line break was not kept: {shown}");
        assert!(
            shown.contains('a')
                && shown.contains('b')
                && shown.contains('c')
                && shown.contains('d')
        );
    }

    /// BG-16, CLI-5: written to a pipe or a file, a script reading `bravebot logs` gets back the
    /// exact bytes a session wrote, not a copy of them with the control characters replaced.
    #[test]
    fn a_pipe_or_a_file_gets_the_exact_bytes() {
        let kept = b"a\x1b[2Jb\nc\td".to_vec();
        let mut out = Vec::new();
        write_logs(&kept, false, &mut out);
        assert_eq!(out, kept);
    }
}

/// BG-9: what ends an attachment decides whether the list opens again, so a typed `/detach` is
/// `Detached` and every other ending is `Left`. The input is a reader handed to the attachment, and
/// the session is a socket pair end the test holds.
#[cfg(all(test, unix))]
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
mod the_ending_of_an_attachment {
    use super::*;
    use std::io::{BufRead, BufReader, Cursor};
    use std::os::unix::net::UnixStream;
    use std::sync::mpsc::{Receiver, channel};
    use std::time::Duration;

    /// How long a test waits for an ending or for what the session read before it fails.
    const WATCHDOG: Duration = Duration::from_secs(10);

    /// The terminal's end and the session's end of a connection. Each read of the terminal's end
    /// waits 20 ms, as the poll of an attached terminal does, and the bound is set here because a
    /// socket the session has closed refuses it on macOS.
    fn a_connection() -> (UnixStream, UnixStream) {
        let (client, session) = UnixStream::pair().expect("a pair");
        client
            .set_read_timeout(Some(Duration::from_millis(20)))
            .expect("a bound on each read");
        (client, session)
    }

    /// Attaches the terminal end `client` with `input` as what the person types, on a thread of its
    /// own so an attachment that never ends fails at `WATCHDOG` and not by hanging. Gives how it
    /// ended and what it drew.
    fn attached_with<R: BufRead + Send + 'static>(
        client: UnixStream,
        input: R,
    ) -> (Attachment, Vec<u8>) {
        let mut from = client.try_clone().expect("a second handle");
        let (done, ended) = channel();
        std::thread::spawn(move || {
            let mut drawn = Vec::new();
            let ending = attached(&mut from, client, move || input, &mut drawn, "build");
            done.send((ending, drawn)).ok();
        });
        ended
            .recv_timeout(WATCHDOG)
            .expect("the attachment did not end")
    }

    /// The session end: collects the lines it is sent until the terminal closes its end, and gives
    /// them on the returned channel when it has.
    fn session_reading(session: UnixStream) -> Receiver<Vec<String>> {
        session
            .set_read_timeout(Some(WATCHDOG))
            .expect("a bound on the read");
        let (done, heard) = channel();
        std::thread::spawn(move || {
            let lines = BufReader::new(session)
                .lines()
                .map_while(Result::ok)
                .collect();
            done.send(lines).ok();
        });
        heard
    }

    fn heard(lines: &Receiver<Vec<String>>) -> Vec<String> {
        lines
            .recv_timeout(WATCHDOG)
            .expect("the terminal never closed its end")
    }

    /// A typed `/detach` is `Detached` and is not sent to the session, and a line written before
    /// it is. The line may have spaces around it.
    #[test]
    fn a_typed_detach_ends_the_attachment_as_detached_and_is_not_sent() {
        let (client, session) = a_connection();
        let lines = session_reading(session);
        let (ending, _) =
            attached_with(client, Cursor::new(b"hello\n  /detach  \nlater\n".to_vec()));
        assert!(matches!(ending, Attachment::Detached), "{ending:?}");
        assert_eq!(heard(&lines), ["hello"]);
    }

    /// The end of the person's input without `/detach` is `Left`, and what was typed was sent.
    #[test]
    fn the_end_of_input_without_a_detach_ends_the_attachment_as_left() {
        let (client, session) = a_connection();
        let lines = session_reading(session);
        let (ending, _) = attached_with(client, Cursor::new(b"hello\n".to_vec()));
        assert!(matches!(ending, Attachment::Left), "{ending:?}");
        assert_eq!(heard(&lines), ["hello"]);
    }

    /// A session that closes its socket while the person's input is still open is `Left`, and what
    /// it sent before is drawn.
    #[test]
    fn a_session_that_closes_its_socket_ends_the_attachment_as_left() {
        use std::io::Write as _;
        let (client, mut session) = a_connection();
        // The person's input stays open: the end of it is held by the test until the result is in.
        let (typing, input) = UnixStream::pair().expect("a pair");
        session.write_all(b"from the session\n").expect("a write");
        drop(session);
        let (ending, drawn) = attached_with(client, BufReader::new(input));
        drop(typing);
        assert!(matches!(ending, Attachment::Left), "{ending:?}");
        assert_eq!(drawn, b"from the session\n");
    }

    /// Only the line `/detach` detaches. A line that contains it or has more on it is sent on, and
    /// the attachment, which ends by the end of the input, is `Left`.
    #[test]
    fn a_line_that_is_not_only_a_detach_is_sent_on_and_does_not_detach() {
        let (client, session) = a_connection();
        let lines = session_reading(session);
        let typed = b"/detach now\nx /detach\n/detach!\n//detach\n".to_vec();
        let (ending, _) = attached_with(client, Cursor::new(typed));
        assert!(matches!(ending, Attachment::Left), "{ending:?}");
        assert_eq!(
            heard(&lines),
            ["/detach now", "x /detach", "/detach!", "//detach"]
        );
    }
}
