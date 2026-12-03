//! A program started in a job of its own, so that ending it ends every program it started.
//!
//! `Child::kill` ends the one process it was started for. On Windows a program that a process
//! starts is not tied to it, so a hook stopped that way leaves the programs it started running.
//! The job is what ties them: a process created in a job, and everything it creates after that,
//! belong to it, and [`JobChild::kill`] ends them all.
//!
//! The process is created suspended, put in the job, and only then allowed to run, so it cannot
//! start a program before it is in the job and no program escapes by being started first.
//!
//! This is not the job a confined stage is in ([`crate::windows`]). That one ends its processes
//! when the last handle to it closes and carries limits. This one carries none and ends nothing
//! when it is dropped, because the program is one the person wrote for themselves and a program
//! it left running on purpose after it exited is that person's choice, as it is on Unix where
//! ending a process group is something the caller does and not something dropping a child does.

use std::io::{Error, ErrorKind, Result};
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle, RawHandle};
use std::os::windows::process::CommandExt;
use std::process::{Child, ChildStderr, ChildStdin, ChildStdout, Command, ExitStatus};
use windows_sys::Win32::Foundation::{HANDLE, INVALID_HANDLE_VALUE};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, TH32CS_SNAPTHREAD, THREADENTRY32, Thread32First, Thread32Next,
};
use windows_sys::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, TerminateJobObject,
};
use windows_sys::Win32::System::Threading::{
    CREATE_SUSPENDED, OpenThread, ResumeThread, THREAD_SUSPEND_RESUME,
};

/// A process that is in a job of its own, with the pipes it was started with.
///
/// Dropping it leaves the process and whatever it started running, as dropping a
/// [`Child`](std::process::Child) does. A caller that needs them gone calls [`kill`](Self::kill)
/// and then [`wait`](Self::wait).
#[derive(Debug)]
pub struct JobChild {
    child: Child,
    job: OwnedHandle,
    /// The pipe to the process's standard input, where one was asked for.
    pub stdin: Option<ChildStdin>,
    /// The pipe from the process's standard output, where one was asked for.
    pub stdout: Option<ChildStdout>,
    /// The pipe from the process's standard error, where one was asked for.
    pub stderr: Option<ChildStderr>,
}

impl JobChild {
    /// The operating system's identifier for the process.
    pub fn id(&self) -> u32 {
        self.child.id()
    }

    /// The process's exit status if it has exited, without waiting for it to.
    pub fn try_wait(&mut self) -> Result<Option<ExitStatus>> {
        self.child.try_wait()
    }

    /// Wait for the process to exit, closing the pipe to its standard input first as
    /// [`Child::wait`] does.
    pub fn wait(&mut self) -> Result<ExitStatus> {
        drop(self.stdin.take());
        self.child.wait()
    }

    /// End the process and every program in its job, which is every program it started.
    ///
    /// Where the job cannot be ended, the process alone is, so a failure of the job is not a
    /// process left running. Reaping it is [`wait`](Self::wait)'s.
    #[allow(unsafe_code, reason = "calls `TerminateJobObject`")]
    pub fn kill(&mut self) -> Result<()> {
        // The code an ended process reports. One rather than zero, so a caller reading the status
        // cannot mistake a process this ended for one that succeeded.
        const KILLED: u32 = 1;

        // SAFETY: the handle is the job `self.job` owns, which stays open until `self` is dropped.
        // The call takes the handle and an integer and reads no memory.
        // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
        let ended = unsafe { TerminateJobObject(self.job.as_raw_handle() as HANDLE, KILLED) };
        if ended == 0 {
            let reason = Error::last_os_error();
            return self.child.kill().map_err(|_| reason);
        }
        Ok(())
    }
}

/// Start `command` in a job of its own, or say why it could not be.
///
/// Nothing the program does is seen before it is in the job. A process that could not be put in the
/// job or let run is ended before this returns, so an error leaves no program behind.
///
/// Taken under the gate every start of a program takes ([`super::starting_a_program`]), which this
/// enters itself, so a caller must not be inside it already.
pub fn spawn_in_a_job(command: &mut Command) -> Result<JobChild> {
    let job = make_job()?;
    command.creation_flags(CREATE_SUSPENDED);
    let mut child = super::starting_a_program(|| command.spawn())?;
    let contained = assign(&job, &child).and_then(|()| resume(child.id()));
    if let Err(problem) = contained {
        let _ = child.kill();
        let _ = child.wait();
        return Err(problem);
    }
    let (stdin, stdout, stderr) = (child.stdin.take(), child.stdout.take(), child.stderr.take());
    Ok(JobChild {
        child,
        job,
        stdin,
        stdout,
        stderr,
    })
}

/// A job with no limit, which only holds the processes put in it.
#[allow(unsafe_code, reason = "calls `CreateJobObjectW`")]
fn make_job() -> Result<OwnedHandle> {
    // SAFETY: both arguments are null, so the job is unnamed and has default security. The call
    // reads no memory.
    // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
    let job = unsafe { CreateJobObjectW(std::ptr::null(), std::ptr::null()) };
    if job.is_null() {
        return Err(Error::last_os_error());
    }
    // SAFETY: the call reported success, which means it returned a handle nothing else owns, so
    // the `OwnedHandle` is its only owner and closes it once.
    // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
    Ok(unsafe { OwnedHandle::from_raw_handle(job as RawHandle) })
}

/// Put `child` in `job`.
#[allow(unsafe_code, reason = "calls `AssignProcessToJobObject`")]
fn assign(job: &OwnedHandle, child: &Child) -> Result<()> {
    // SAFETY: both handles are open: the job is owned by the caller, and the process handle is the
    // one `child` owns, which stays open while `child` is alive. The call reads no memory.
    // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
    let assigned = unsafe {
        AssignProcessToJobObject(
            job.as_raw_handle() as HANDLE,
            child.as_raw_handle() as HANDLE,
        )
    };
    if assigned == 0 {
        return Err(Error::last_os_error());
    }
    Ok(())
}

/// Let the process `process_id` run, which was created suspended and has one thread.
///
/// The standard library keeps the handle of the process and drops the one of its thread, so the
/// thread is found by asking which threads belong to the process. The process is this process's
/// child that has not been waited for, so its identifier cannot be another process's.
#[allow(
    unsafe_code,
    reason = "calls `CreateToolhelp32Snapshot`, `Thread32First`, `Thread32Next`, `OpenThread` and `ResumeThread`"
)]
fn resume(process_id: u32) -> Result<()> {
    // SAFETY: the flag asks for a snapshot of every thread, and the process identifier is ignored
    // for it. The call reads no memory.
    // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
    let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0) };
    if snapshot == INVALID_HANDLE_VALUE {
        return Err(Error::last_os_error());
    }
    // SAFETY: the call reported success, which means it returned a handle nothing else owns, so
    // the `OwnedHandle` is its only owner and closes it once.
    // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
    let snapshot = unsafe { OwnedHandle::from_raw_handle(snapshot as RawHandle) };
    let snapshot = snapshot.as_raw_handle() as HANDLE;

    let mut entry = THREADENTRY32 {
        dwSize: size_of::<THREADENTRY32>() as u32,
        ..THREADENTRY32::default()
    };
    // SAFETY: `snapshot` is the handle owned above, still open, and `entry` is a local of the size
    // it says in `dwSize`, alive for the call, which writes only to it.
    // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
    let mut more = unsafe { Thread32First(snapshot, &mut entry) };
    while more != 0 {
        if entry.th32OwnerProcessID == process_id {
            // SAFETY: the access is one right and the identifier is a number. The call reads no
            // memory.
            // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
            let thread = unsafe { OpenThread(THREAD_SUSPEND_RESUME, 0, entry.th32ThreadID) };
            if thread.is_null() {
                return Err(Error::last_os_error());
            }
            // SAFETY: the call reported success, which means it returned a handle nothing else
            // owns, so the `OwnedHandle` is its only owner and closes it once.
            // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
            let thread = unsafe { OwnedHandle::from_raw_handle(thread as RawHandle) };
            // SAFETY: the handle is the thread opened above with the right to resume it, still
            // open. The call reads no memory.
            // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
            let was = unsafe { ResumeThread(thread.as_raw_handle() as HANDLE) };
            if was == u32::MAX {
                return Err(Error::last_os_error());
            }
            return Ok(());
        }
        // SAFETY: as for `Thread32First` above.
        // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
        more = unsafe { Thread32Next(snapshot, &mut entry) };
    }
    Err(Error::new(
        ErrorKind::NotFound,
        "the process that was started suspended has no thread to run",
    ))
}
