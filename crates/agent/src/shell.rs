//! Running a command line the user typed themselves.
//!
//! This is the one place in the repository that hands a string to a shell, and it exists for
//! exactly one caller: shell mode, where the person at the keyboard typed the line and pressed
//! Enter. Nothing the planner produces may reach here.
//!
//! # Why a shell is admissible here and nowhere else
//!
//! [`crate::exec`] takes an argument vector and never builds a command line, because the argv it
//! runs was chosen by the planner and a planner can be steered into choosing it. The exclusion of
//! shell strings is about that: a shell string fuses the destination with the payload, so there is
//! no separable routing field for a person to endorse, and endorsement is what makes planner-chosen
//! argv safe to run.
//!
//! A line the user typed has no such problem, because there is nothing left to endorse. The person
//! who would have been asked to approve the routing is the person who wrote it. Globs, `$VAR`,
//! redirection and `&&` are the reason someone opens a shell at all, and refusing them would make
//! shell mode a worse terminal than the one the user already has in the next window.
//!
//! So the exclusion still holds where it was always aimed: the planner has no shell, and
//! [`crate::exec`] must stay argv-only. Do not add a caller here that passes along anything a model
//! wrote, anything read from a file, or anything a processor produced. The provenance of the string
//! is the whole justification, and it cannot be checked from the bytes.
//!
//! # Not confined, like every other program
//!
//! Commands run with the access the user's own shell would give them, for the reason
//! [`crate::exec`] documents: `git push` needs `~/.ssh`, and the set of programs someone might ask
//! for cannot be enumerated. Shell mode changes nothing about that, since a user who wants to run
//! `rm -rf` in their own workspace is entitled to.

use crate::conversation::Conversation;
use bravebot_aichat::protocol::Message;
use bravebot_core::cancel::Cancel;
use bravebot_core::capability::{Capability, CapabilitySet};
use bravebot_core::event::Sink;
use bravebot_core::policy::{Policy, ReleasePlan, Routing};
use std::fmt;
use std::io::{ErrorKind, Read};
use std::process::{Child, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

/// How long a command may run before it is given up on.
///
/// Longer than [`crate::exec::LIMIT`], and deliberately: a user watching their own command run can
/// see that it is slow and stop it themselves, where a turn's pipeline runs behind a spinner with
/// nobody watching. A build someone kicked off by hand is a normal thing to wait ten minutes for.
pub const LIMIT: Duration = Duration::from_secs(600);

/// How often the wait loop looks up to see whether it should stop.
const TICK: Duration = Duration::from_millis(50);

/// How long to wait, once the shell itself has exited, for its pipes to reach their end.
///
/// A line that backgrounds a process with `&`, such as `sleep 12 &`, hands that process the same
/// stdout and stderr the shell was given. The shell returns at once, but the pipe's write end
/// stays open in the backgrounded process until it exits on its own, so waiting for the pipe to
/// close waits for that process rather than for the command the user typed. This bounds that wait:
/// once it elapses, what each pipe had delivered so far is kept. Unlike a pipe whose read fails
/// outright, this is not marked incomplete: the grace period running out is the expected way a
/// backgrounded pipe ends, not a failure. The backgrounded process is not reached by this or by
/// cancellation, which matches a shell's own `&`: it is independent of the line once started.
const DRAIN_GRACE: Duration = Duration::from_secs(2);

/// What running a command produced.
///
/// Plain strings, because this module labels nothing. The caller wraps them through
/// [`bravebot_core::policy::Policy::label_user_command_output`], which is where the decision that
/// they are the user's own belongs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ran {
    /// What the command printed to standard output.
    pub stdout: String,
    /// What it printed to standard error.
    ///
    /// Kept apart from stdout so the person reading the result can tell an explanation from an
    /// answer, and so a caller can show a failure differently.
    pub stderr: String,
    /// The exit status, or `None` where the shell was killed by a signal.
    pub code: Option<i32>,
    /// Whether a read on the standard output pipe failed before the pipe reached its own end, so
    /// `stdout` holds only what arrived before that read failed and not the whole of what the
    /// command printed.
    ///
    /// Distinct from the pipe simply reaching the end of its output (`Ok(0)`), and distinct from
    /// the grace period a backgrounded process's still-open pipe is given: neither of those is a
    /// failure, and neither sets this.
    pub stdout_incomplete: bool,
    /// The same as `stdout_incomplete`, for standard error.
    pub stderr_incomplete: bool,
}

impl Ran {
    /// Whether the command reported success.
    pub fn succeeded(&self) -> bool {
        self.code == Some(0)
    }

    /// Whether either stream could not be read to its own end, so what this holds is less than
    /// what the command actually printed.
    pub fn incomplete(&self) -> bool {
        self.stdout_incomplete || self.stderr_incomplete
    }
}

#[derive(Debug)]
pub enum ShellError {
    /// The shell itself could not be started, which means the system has no usable one.
    NotStarted { shell: String, detail: String },
    /// Still running when the limit ran out, and killed.
    TookTooLong { after: Duration },
    /// The user asked it to stop, and it was killed.
    Cancelled,
    /// The plumbing failed: a pipe that could not be created or read.
    Io(String),
}

impl fmt::Display for ShellError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotStarted { shell, detail } => {
                write!(f, "'{shell}' could not be started: {detail}")
            }
            Self::TookTooLong { after } => write!(
                f,
                "still running after {} seconds, so it was stopped",
                after.as_secs()
            ),
            Self::Cancelled => f.write_str("stopped"),
            Self::Io(detail) => write!(f, "it could not be run: {detail}"),
        }
    }
}

impl std::error::Error for ShellError {}

/// Which shell to run the line through.
///
/// `$SHELL` so the line behaves the way it would in the user's own terminal, since that is the
/// expectation shell mode sets: their aliases are not loaded, but their syntax is theirs. `/bin/sh`
/// where the variable is unset or empty, which is the one shell a POSIX system is required to have.
pub fn shell() -> String {
    shell_named(std::env::var("SHELL").ok())
}

/// [`shell`] given the value of `$SHELL`, so the fallback can be reached without changing the
/// environment of a process that runs other tests.
pub fn shell_named(variable: Option<String>) -> String {
    match variable {
        Some(shell) if !shell.trim().is_empty() => shell,
        _ => "/bin/sh".to_string(),
    }
}

/// Run `line` through the user's shell in `directory`, and collect what it printed.
///
/// `cancel` is checked while waiting, so a slow command can be stopped. Like
/// [`crate::exec::run_plan_observed`] this kills rather than detaching: a command still running is an effect in
/// progress, and asking it to stop is asking for it to end.
///
/// The line is passed as a single argument after `-c`, so the shell parses it and nothing here
/// does. There is no quoting to get wrong because nothing is interpolated: the string the user
/// typed is the string the shell receives.
pub fn run(line: &str, directory: &std::path::Path, cancel: &Cancel) -> Result<Ran, ShellError> {
    run_sending(line, directory, cancel, None)
}

/// [`run`], and each piece of what the command prints is sent to `live` as the command writes it,
/// from either stream, in the order the pieces were read.
///
/// For the person watching a command that has not ended. The pieces are text for the screen alone:
/// they are not labelled, and nothing is released through the gate for them. What reaches the
/// planner is what [`record`] releases from the returned [`Ran`], which is built from the same bytes
/// and is the whole of them. A piece is whole characters, since a read can stop inside one and the
/// rest of it is held for the next piece. A receiver that has gone away stops the sending and
/// nothing else: the command runs on and the result is the same.
pub fn run_live(
    line: &str,
    directory: &std::path::Path,
    cancel: &Cancel,
    live: &mpsc::Sender<String>,
) -> Result<Ran, ShellError> {
    run_sending(line, directory, cancel, Some(live))
}

/// The program to start for `shell`, or `None` when its bare name is found only where a confined
/// stage may write.
///
/// A name with a separator in it is the person's own path and is started as given. A bare name is
/// looked up as every program bravebot starts unconfined is (SANDBOX-30), so a `bash` a stage wrote
/// into a `PATH` directory is not the shell that runs. The shell is not replaced by another one
/// when nothing is found: the person asked for that shell, so it is reported as not started.
fn program_to_start(shell: &str) -> Option<bravebot_sandbox::programs::Resolved> {
    use bravebot_sandbox::programs::Resolved;

    if crate::programs::has_separator(shell) {
        return Resolved::named_by_person(shell);
    }
    Resolved::find(std::ffi::OsStr::new(shell))
}

fn run_sending(
    line: &str,
    directory: &std::path::Path,
    cancel: &Cancel,
    live: Option<&mpsc::Sender<String>>,
) -> Result<Ran, ShellError> {
    use bravebot_sandbox::programs::{CodeSelectors, Inherits, SearchPath};

    if line.trim().is_empty() {
        return Err(ShellError::Io("there was no command to run".to_string()));
    }

    let shell = shell();
    let Some(program) = program_to_start(&shell) else {
        return Err(ShellError::NotStarted {
            shell,
            detail: std::io::Error::from(ErrorKind::NotFound).to_string(),
        });
    };
    let mut command = bravebot_sandbox::programs::start(
        &program,
        Inherits::All,
        SearchPath::Inherited,
        // The person's own shell, run with the environment they set (SANDBOX-30).
        CodeSelectors::Kept,
    );
    // Nothing is typed at a command bravebot started: the terminal belongs to the TUI, which is
    // still drawing. A program that reads stdin gets nothing rather than fighting for the keys.
    command
        .arg("-c")
        .arg(line)
        .current_dir(directory)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = match bravebot_sandbox::process::starting_a_program(|| command.spawn()) {
        Ok(child) => child,
        Err(e) => {
            return Err(ShellError::NotStarted {
                shell,
                detail: e.to_string(),
            });
        }
    };

    // Drained on threads of their own, started before the wait. A command writing more than a pipe
    // holds would otherwise block forever against a buffer nobody is reading.
    let out = drain(child.stdout.take(), live.cloned());
    let err = drain(child.stderr.take(), live.cloned());

    let started = Instant::now();
    let code = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status.code(),
            // Not a reason to keep waiting on something we can no longer ask about.
            Err(_) => break None,
            Ok(None) => {}
        }

        if cancel.is_cancelled() {
            stop(&mut child);
            return Err(ShellError::Cancelled);
        }
        let waited = started.elapsed();
        if waited >= LIMIT {
            stop(&mut child);
            return Err(ShellError::TookTooLong { after: waited });
        }

        std::thread::sleep(TICK);
    };

    // The shell has exited, so the command is over; a process it backgrounded with `&` is not
    // waited for here (see DRAIN_GRACE). Each pipe is given that long to reach its own end, which
    // is all the ordinary case needs: a shell that exited closed both when it did.
    let drain_until = Instant::now() + DRAIN_GRACE;
    while Instant::now() < drain_until
        && !(out.as_ref().is_none_or(Drain::finished) && err.as_ref().is_none_or(Drain::finished))
    {
        std::thread::sleep(TICK);
    }

    // What each pipe had delivered by then, whether or not it had reached its end. A pipe still
    // held open by a backgrounded process contributes only what arrived before the grace ran out,
    // which is not a failure and is not marked as one. A pipe whose read itself failed is marked,
    // in `ran_from`, below.
    Ok(ran_from(out, err, code))
}

/// Build the result from what each pipe delivered and whether its read ended in a failure.
///
/// Separate from [`run_sending`] so a test can hand it drains built over a pipe that fails on
/// command, without starting a real process.
fn ran_from(out: Option<Drain>, err: Option<Drain>, code: Option<i32>) -> Ran {
    let stdout_incomplete = out.as_ref().is_some_and(Drain::failed);
    let stderr_incomplete = err.as_ref().is_some_and(Drain::failed);
    Ran {
        stdout: out.map(|drain| drain.text()).unwrap_or_default(),
        stderr: err.map(|drain| drain.text()).unwrap_or_default(),
        code,
        stdout_incomplete,
        stderr_incomplete,
    }
}

/// What a command the user ran left behind.
pub struct Recorded {
    /// What it printed, stdout and stderr together, for the screen.
    pub text: String,
    /// Whether it succeeded, for saying so when it did not.
    pub succeeded: bool,
    /// Whether it was standard output's read that failed before the pipe reached its own end,
    /// so `text` holds less than the command actually printed. The exit code `succeeded` is read
    /// from is unaffected. Named apart from `stderr_incomplete` so a note can say which stream is
    /// short rather than only that one is.
    pub stdout_incomplete: bool,
    /// Whether it was standard error's read that failed, for the same reason.
    pub stderr_incomplete: bool,
}

impl Recorded {
    /// Whether a read on either pipe failed before it reached its own end.
    pub fn incomplete(&self) -> bool {
        self.stdout_incomplete || self.stderr_incomplete
    }
}

/// Put a command the user ran, and what it printed, into the conversation.
///
/// The planner reads both on its next turn, which is the point: someone who runs `git status` in
/// shell mode and then says "commit that" is relying on the agent having seen it.
///
/// Separate from [`run`] so the process runs on a worker thread while this stays with whoever owns
/// the conversation. Handing a `Conversation` to a thread means getting it back, and a thread that
/// panicked returns nothing, so the caller would have to substitute a fresh one: that would reset
/// context integrity to trusted, which is a label upgrade and is never allowed.
///
/// # Why this is not a hole
///
/// The bytes are labelled `(T,priv)` by [`Policy::label_user_command_output`], from provenance this
/// function is the sole witness to: a human typed the command. That is the same assertion the
/// trusted-programs list records when a user answers a run prompt with "remember this", and it is
/// justified the same way, by the user's say-so rather than by anything inspecting the output.
///
/// So this must only ever be called with a line a person typed at the prompt. It takes `line` as a
/// plain `&str` because there is no label that could carry that fact: provenance here is which
/// keystrokes produced the string, which is a property of the call site. Passing anything a model
/// wrote, anything read from a file, or anything a processor produced would launder it.
///
/// The command is recorded as a [`Message::user`] rather than a tool result, because that is what it
/// was: the user did something, and describing it as a call the planner made would credit the
/// planner with an action it did not take and could not have taken.
pub fn record<S: Sink>(
    line: &str,
    ran: &Ran,
    conversation: &mut Conversation,
    sink: &mut S,
) -> Result<Recorded, ShellError> {
    let released = released(line, ran, sink)?;

    // Said in the driver's own words, from the exit code, which is structure rather than content.
    let outcome = outcome(ran);
    // Said from `Ran::stdout_incomplete` and `Ran::stderr_incomplete`, bools the driver computed
    // from whether each read failed, and nothing a byte of either stream decides.
    let incomplete = incomplete_note(ran);

    let said = if released.trim().is_empty() {
        format!("I ran `{line}` in the shell myself{outcome}. It printed nothing.{incomplete}")
    } else {
        format!(
            "I ran `{line}` in the shell myself{outcome}. It printed:\n\n{released}{incomplete}"
        )
    };
    conversation.push_composed_from(
        Message::user(said),
        crate::conversation::Composed::Written,
        crate::request_view::Provenance::Trusted("shell output"),
    );

    Ok(Recorded {
        text: released,
        succeeded: ran.succeeded(),
        stdout_incomplete: ran.stdout_incomplete,
        stderr_incomplete: ran.stderr_incomplete,
    })
}

/// What a command the user ran printed, for the screen alone: nothing is put into the conversation.
///
/// The private form of [`record`], for a person who wants to read a log or an `.env` in their own
/// shell without it going to the model service. It takes no `Conversation`, so there is nothing for
/// it to push into, and the output still passes the gate [`record`] passes it through, so what is
/// drawn when the command has ended is what the gate released.
///
/// Under the same call-site rule as [`record`]: `line` is only ever a line a person typed.
pub fn show<S: Sink>(line: &str, ran: &Ran, sink: &mut S) -> Result<Recorded, ShellError> {
    Ok(Recorded {
        text: released(line, ran, sink)?,
        succeeded: ran.succeeded(),
        stdout_incomplete: ran.stdout_incomplete,
        stderr_incomplete: ran.stderr_incomplete,
    })
}

/// What a command printed, labelled and released by the gate, with the line as its routing.
fn released<S: Sink>(line: &str, ran: &Ran, sink: &mut S) -> Result<String, ShellError> {
    // Under the same label a run's output carries, since the planner reads this the same way and a
    // diagnostic run together with the output reads as something the command produced.
    let text = crate::exec::both_streams(&ran.stdout, &ran.stderr);

    // A policy for the labelling alone. This is not a turn: nothing is read from the workspace, no
    // model is called, and the routing is the command the user typed, which anchors it to the one
    // trusted input there is.
    let mut routing = Routing::new();
    routing.insert_trusted("command", line.to_string());
    let mut policy = Policy::begin(
        routing,
        ReleasePlan::new(),
        CapabilitySet::from_iter([Capability::ShellExec]),
        sink,
    )
    .map_err(|denial| ShellError::Io(denial.to_string()))?;

    let labelled = policy.label_user_command_output(line, text);

    // Everything downstream uses what the gate returned, never the string that went in, so the gate
    // decides whether these bytes go anywhere at all. Were a later change to label a command's
    // output untrusted, this refuses and neither the planner nor the entry the screen keeps for a
    // command that ended with a result has it (what [`run_live`] sent while it ran is the screen's
    // alone). Reading the label and then using a copy taken beforehand would make the check
    // decorative.
    policy
        .read_trusted_content("shell", &labelled)
        .map_err(|denial| ShellError::Io(denial.to_string()))
}

/// The exit status in the driver's own words, empty for a command that succeeded.
fn outcome(ran: &Ran) -> String {
    if ran.succeeded() {
        String::new()
    } else {
        match ran.code {
            Some(code) => format!(" (exited {code})"),
            None => " (killed)".to_string(),
        }
    }
}

/// A sentence saying a stream's read failed partway, from `Ran::stdout_incomplete` and
/// `Ran::stderr_incomplete`, empty where neither did. Named which stream, since what is missing
/// from one is not missing from the other.
fn incomplete_note(ran: &Ran) -> &'static str {
    match (ran.stdout_incomplete, ran.stderr_incomplete) {
        (false, false) => "",
        (true, false) => {
            " Reading what it printed to standard output failed partway through, so this is not all of it."
        }
        (false, true) => {
            " Reading what it printed to standard error failed partway through, so this is not all of it."
        }
        (true, true) => {
            " Reading what it printed failed partway through on both standard output and standard error, so this is not all of it."
        }
    }
}

/// Read a pipe on a thread, lossily, so output that is not UTF-8 does not fail the run.
///
/// Where `live` is given, what each read returned is also sent on as text as it is read.
///
/// What has been read so far is kept in a buffer the caller can look at, and ask whether the pipe
/// has reached its end, at any time, rather than waiting for this thread to finish: the pipe may
/// never close on its own, held open by a process the command backgrounded with `&` long after
/// the command itself has returned. [`crate::exec::Background`] reads its own pipes the same way,
/// for the same reason.
fn drain<R: Read + Send + 'static>(
    pipe: Option<R>,
    mut live: Option<mpsc::Sender<String>>,
) -> Option<Drain> {
    let mut pipe = pipe?;
    let read = Arc::new(Mutex::new(Vec::new()));
    let done = Arc::new(AtomicBool::new(false));
    let failed = Arc::new(AtomicBool::new(false));
    let into = Arc::clone(&read);
    let ended = Arc::clone(&done);
    let errored = Arc::clone(&failed);
    std::thread::spawn(move || {
        let mut decoder = Utf8Pieces::default();
        let mut buffer = [0u8; READ];
        loop {
            match pipe.read(&mut buffer) {
                Ok(0) => break,
                Ok(count) => {
                    into.lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .extend_from_slice(&buffer[..count]);
                    if live.is_some() {
                        send(&mut live, decoder.push(&buffer[..count]));
                    }
                }
                Err(error) if error.kind() == ErrorKind::Interrupted => {}
                // Distinct from `Ok(0)`: the pipe did not reach its own end, a read on it failed.
                // What was read up to here is kept, and the failure is recorded rather than
                // treated as if the command's output had simply ended.
                Err(_) => {
                    errored.store(true, Ordering::Release);
                    break;
                }
            }
        }
        if live.is_some() {
            send(&mut live, decoder.finish());
        }
        ended.store(true, Ordering::Release);
    });
    Some(Drain { read, done, failed })
}

const READ: usize = 8192;

/// A pipe being read on a thread of its own, and what has been read so far.
///
/// What was read is kept rather than handed over only when the thread ends, because the thread may
/// never end: the pipe can be held open by a process the command backgrounded with `&` long after
/// the command itself has returned.
struct Drain {
    read: Arc<Mutex<Vec<u8>>>,
    done: Arc<AtomicBool>,
    failed: Arc<AtomicBool>,
}

impl Drain {
    /// Whether the pipe has reached its end, so there is nothing further to wait for.
    fn finished(&self) -> bool {
        self.done.load(Ordering::Acquire)
    }

    /// Whether a read on the pipe failed before the pipe reached its own end, so [`Drain::text`]
    /// holds less than the command actually printed on this stream.
    fn failed(&self) -> bool {
        self.failed.load(Ordering::Acquire)
    }

    /// What has been read so far, decoded lossily so bytes that are not UTF-8 do not fail the run.
    fn text(&self) -> String {
        let read = self.read.lock().unwrap_or_else(|e| e.into_inner());
        String::from_utf8_lossy(&read).into_owned()
    }
}

/// A receiver that has gone away means the screen has, and the command still has to run to its end
/// with the result it would have had, so a failed send turns sending off and does nothing else.
fn send(live: &mut Option<mpsc::Sender<String>>, piece: String) {
    if piece.is_empty() {
        return;
    }
    if live.as_ref().is_some_and(|live| live.send(piece).is_err()) {
        *live = None;
    }
}

/// Text decoded from bytes that arrive in pieces, where a piece can end inside a character.
///
/// The end of an incomplete character is held until the next piece completes it, so no piece draws
/// as the replacement character what the next one makes whole. Bytes that are not UTF-8 at all
/// become the replacement character as [`String::from_utf8_lossy`] makes them, so the pieces put
/// together read the same as the whole decoded at once.
#[derive(Default)]
struct Utf8Pieces {
    held: Vec<u8>,
}

impl Utf8Pieces {
    /// The text `bytes` complete, with the end of an unfinished character kept for the next call.
    fn push(&mut self, bytes: &[u8]) -> String {
        self.held.extend_from_slice(bytes);
        let mut text = String::new();
        let mut at = 0;
        loop {
            match std::str::from_utf8(&self.held[at..]) {
                Ok(valid) => {
                    text.push_str(valid);
                    at = self.held.len();
                    break;
                }
                Err(error) => {
                    let valid = at + error.valid_up_to();
                    text.push_str(&String::from_utf8_lossy(&self.held[at..valid]));
                    match error.error_len() {
                        Some(length) => {
                            text.push(char::REPLACEMENT_CHARACTER);
                            at = valid + length;
                        }
                        None => {
                            at = valid;
                            break;
                        }
                    }
                }
            }
        }
        self.held.drain(..at);
        text
    }

    /// What is left when the stream has ended: an unfinished character is the replacement character.
    fn finish(&mut self) -> String {
        let text = String::from_utf8_lossy(&self.held).into_owned();
        self.held.clear();
        text
    }
}

/// Kill the shell and reap it, so nothing is left behind.
///
/// Only the shell itself, which is the honest limit of what this can promise: a command that
/// forked, or a pipeline the shell built, may leave children this never sees. A user who stops
/// something and finds a straggler is in the same position they would be in with a Ctrl-C, and
/// pretending otherwise would need a process group this does not manage.
fn stop(child: &mut Child) {
    let _ = child.kill();
    let _ = child.wait();
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Poll `done` until it is true, panicking with `what` instead of hanging forever if a
    /// `Drain`'s reader thread never sets it within 10 seconds.
    fn wait_for(what: &str, mut done: impl FnMut() -> bool) {
        let deadline = Instant::now() + Duration::from_secs(10);
        while !done() {
            assert!(Instant::now() < deadline, "timed out waiting for {what}");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// A pipe that delivers some bytes and then fails.
    struct FailsAfter(Option<&'static [u8]>);

    impl Read for FailsAfter {
        fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
            match self.0.take() {
                Some(bytes) => {
                    buffer[..bytes.len()].copy_from_slice(bytes);
                    Ok(bytes.len())
                }
                None => Err(std::io::Error::other("the pipe failed")),
            }
        }
    }

    /// What was read before a pipe failed is what the result holds, because it is what was sent on
    /// and drawn while the command ran. A result that said nothing was printed would contradict
    /// what a person watched.
    #[test]
    fn what_was_read_before_a_pipe_failed_is_kept() {
        let (live, pieces) = mpsc::channel();

        let out =
            drain(Some(FailsAfter(Some(b"before the failure\n"))), Some(live)).expect("a reader");
        wait_for("the stdout drain to finish", || out.finished());

        assert_eq!(out.text(), "before the failure\n");
        assert_eq!(
            pieces.try_iter().collect::<String>(),
            "before the failure\n"
        );
    }

    /// A pipe that ends normally, for the half of a result a fault-injection test leaves alone.
    struct EndsAtOnce;

    impl Read for EndsAtOnce {
        fn read(&mut self, _buffer: &mut [u8]) -> std::io::Result<usize> {
            Ok(0)
        }
    }

    /// A read that fails outright, distinct from a pipe simply reaching the end of its output, is
    /// recorded as a failure once the thread reading it has stopped.
    ///
    /// Rejects treating `Err` the same as `Ok(0)`: a `Drain` that did not distinguish them would
    /// report `failed() == false` here, the same as the ordinary end of a stream.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_failed_read_is_recorded_as_failed_once_the_drain_ends() {
        let out = drain(Some(FailsAfter(Some(b"partial\n"))), None).expect("a reader");
        wait_for("the stdout drain to finish", || out.finished());

        assert!(out.failed(), "a read that returned Err was not recorded");
    }

    /// A pipe that reaches its own end is not recorded as failed.
    ///
    /// Rejects a `Drain` that reports every stream as failed regardless of how it ended, which
    /// would make every command's output look incomplete.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_pipe_that_ends_normally_is_not_recorded_as_failed() {
        let out = drain(Some(EndsAtOnce), None).expect("a reader");
        wait_for("the stdout drain to finish", || out.finished());

        assert!(
            !out.failed(),
            "a pipe that read Ok(0) was marked incomplete"
        );
    }

    /// A pipe that fails partway through reading marks its stream incomplete in the built
    /// [`Ran`], the bytes read before the failure are kept rather than dropped, and the
    /// command's real exit code is carried through unchanged. The other stream, which ended
    /// normally, is not marked.
    ///
    /// Rejects a `drain`/`ran_from` pair that reports a failed read the same as a normal end of
    /// file (`Ran` built with no sign that `stdout` is short), and rejects one that lets a read
    /// failure anywhere touch the exit code.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_pipes_read_failure_marks_its_stream_incomplete_and_keeps_the_exit_code() {
        let out = drain(Some(FailsAfter(Some(b"before the failure\n"))), None).expect("a reader");
        let err = drain(Some(EndsAtOnce), None).expect("a reader");
        wait_for("the stdout and stderr drains to finish", || {
            out.finished() && err.finished()
        });

        let ran = ran_from(Some(out), Some(err), Some(0));

        assert!(ran.stdout_incomplete, "the failed stream was not marked");
        assert!(
            !ran.stderr_incomplete,
            "the stream that ended normally was marked incomplete"
        );
        assert!(ran.incomplete());
        assert_eq!(
            ran.stdout, "before the failure\n",
            "bytes read before the failure were dropped"
        );
        assert_eq!(
            ran.code,
            Some(0),
            "a read failure on one pipe changed the exit code"
        );
    }

    /// CRED-11: "a person putting one somewhere is theirs to do and this does not reach it". A line
    /// the person typed in shell mode is run as typed, even where it writes what looks like a
    /// credential into a file, because nothing is left to endorse: the person who would be asked is
    /// the person who wrote it. The regression it rejects is the planner's scan of a command line
    /// (CRED-11's first paragraph) applied to this road too, which would refuse the person's own
    /// line and leave the file unwritten. The value is built from pieces so that no line of this
    /// file is one.
    #[cfg(unix)]
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_line_the_person_typed_is_run_though_it_writes_what_looks_like_a_credential() {
        let directory = crate::testutil::scratch_dir("shell-person-credential");
        std::fs::remove_dir_all(&directory).ok();
        std::fs::create_dir_all(&directory).expect("scratch");
        let value = ["AKIA", "IOSFODNN7", "EXAMPLE"].concat();
        let line = format!("printf 'AWS_ACCESS_KEY_ID={value}\\n' > person.env");

        let ran = run(&line, &directory, &Cancel::new()).expect("the line ran");

        assert!(ran.succeeded(), "{ran:?}");
        assert_eq!(
            std::fs::read_to_string(directory.join("person.env")).ok(),
            Some(format!("AWS_ACCESS_KEY_ID={value}\n")),
            "the person's own line was not run as typed"
        );
        std::fs::remove_dir_all(&directory).ok();
    }
}
