//! OS-level confinement for untrusted subprocesses.
//!
//! One boundary, several backends. The confined process is whatever acts on model
//! output: a processor sub-agent, or a stdio MCP server we launch. Trusted code that
//! performs already-authorised effects is guarded by information-flow gates instead;
//! sandboxing it would confine our own code while leaving the untrusted part free.
//!
//! # Fail closed
//!
//! If confinement cannot be established, [`Sandbox::spawn`] refuses rather than
//! running the process unconfined. Silently degrading is worse than an error: the
//! caller believes it has a guarantee it does not have, and the audit trail records a
//! sandbox that was never applied.

#![deny(unsafe_code)]
#![deny(clippy::undocumented_unsafe_blocks)]
#![cfg_attr(
    test,
    allow(clippy::disallowed_methods, reason = "the test names its program")
)]
#![cfg_attr(
    test,
    allow(
        clippy::unwrap_used,
        reason = "a test that unwraps fails at the line that did"
    )
)]

pub mod address;
pub mod agent;
// Pins that what runs between the fork and the exec of a confined program calls no allocator. The
// harness is built under test on any Unix and the tests of the work itself are the Linux
// backend's.
#[cfg(all(test, unix))]
mod alloc_probe;
pub mod base;
pub mod beneath;
mod canonical;
pub mod crash;
pub mod hosts;
pub mod inspection;
#[cfg(target_os = "linux")]
pub mod linux;
// Compiled under test on any Unix as well as on the platform it confines, so what this
// backend decides before a process starts, the argument vector that carries the caller's
// environment past `sandbox-exec`, is pinned by every job that runs the suite rather
// than by the one job that has Seatbelt. The tests that start a confined process are
// gated to macOS inside the module. Unix rather than every platform, because the spawn
// this backend reaches is itself a Unix one.
#[cfg(any(target_os = "macos", all(test, unix)))]
pub mod macos;
pub mod mode;
#[cfg(target_os = "linux")]
pub(crate) mod netns;
pub mod network;
#[cfg(unix)]
pub mod openshell;
pub mod policy;
#[cfg(unix)]
pub mod private;
pub mod process;
pub mod programs;
pub mod proxy;
pub mod rules;
pub mod scope;
pub mod signing;
pub mod swap;
// Compiled under test on every platform as well as on the one it confines, so what this
// backend decides before a process starts is pinned by every job that runs the suite
// rather than by the one job that lints this target: the capability the policy asks for,
// what each grant permits, which policies are refused, and how an argument is written onto
// a command line. The Win32 calls applying those decisions are compiled only where they
// exist.
#[cfg(test)]
mod testutil;
pub mod toolchain;
#[cfg(any(windows, test))]
pub mod windows;

pub use mode::SandboxMode;
use policy::{Capabilities, ConfinementLevel, SandboxPolicy};
#[cfg(windows)]
pub use process::Attached;
pub use process::{
    ConfinedChild, ConfinedStderr, ConfinedStdin, ConfinedStdout, Environment, Stream, Streams,
    Variables,
};
use std::ffi::{OsStr, OsString};
use std::fmt;

/// Whether this platform's backend can refuse writes to one named file beneath a write row
/// (SANDBOX-14). The macOS profile can. Landlock and the Windows backend grant a directory or
/// nothing, so a file inside a writable directory is writable (#2599).
///
/// The one place the platform split is written, so a caller that depends on it takes the answer as
/// a value and a test can pass either.
#[must_use]
pub const fn holds_one_file_back() -> bool {
    cfg!(target_os = "macos")
}

#[derive(Debug)]
pub enum SandboxError {
    /// No confinement mechanism is available on this platform or kernel.
    ///
    /// A refusal, not a warning: the process does not run.
    Unavailable {
        platform: &'static str,
        detail: String,
    },
    /// A mechanism exists but could not be applied.
    SetupFailed {
        mechanism: &'static str,
        detail: String,
    },
    /// The policy would not confine anything.
    PolicyTooPermissive,
    /// The process could not be started.
    SpawnFailed(std::io::Error),
}

impl fmt::Display for SandboxError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unavailable { platform, detail } => write!(
                f,
                "no confinement available on {platform} ({detail}); refusing to run \
                 untrusted code unconfined"
            ),
            Self::SetupFailed { mechanism, detail } => write!(
                f,
                "{mechanism} could not be applied ({detail}); refusing to run untrusted \
                 code unconfined"
            ),
            Self::PolicyTooPermissive => f.write_str(
                "the requested policy would not confine anything; refusing to present it \
                 as a sandbox",
            ),
            Self::SpawnFailed(e) => write!(f, "failed to spawn the confined process: {e}"),
        }
    }
}

impl std::error::Error for SandboxError {}

/// Refuses a program that is not an absolute path.
///
/// A bare or relative program is found after the confinement is installed, by a search the
/// caller's `PATH` and the directory the process starts in decide, so the file that runs is one
/// nobody named. It is refused before a command, a grant or a process exists, with the same error
/// on every backend that confines a program the caller names.
#[cfg(any(target_os = "linux", target_os = "macos", windows))]
pub(crate) fn require_absolute_program(
    mechanism: &'static str,
    program: &OsStr,
) -> Result<(), SandboxError> {
    if std::path::Path::new(program).is_absolute() {
        return Ok(());
    }
    Err(SandboxError::SetupFailed {
        mechanism,
        detail: format!(
            "the program {} is not an absolute path, so the file that runs would be whichever \
             one a search finds once the confinement is installed; refusing rather than \
             starting a program nobody named",
            program.to_string_lossy()
        ),
    })
}

/// A platform confinement backend.
pub trait Sandbox: Send {
    /// What this backend can enforce here, on this kernel.
    fn capabilities(&self) -> Capabilities;

    /// Start a confined process, or refuse.
    ///
    /// For a backend that runs the program on this machine, `program` is an absolute path and the
    /// backend refuses one that is not, with [`SandboxError::SetupFailed`], before it creates a
    /// command, writes a grant or starts a process, since a name left to a search is resolved
    /// after the confinement is installed. The OpenShell backend runs the program inside an image
    /// and takes the name as the image spells it (SANDBOX-1).
    ///
    /// The backend starts the process rather than handing back a command for the caller
    /// to spawn, because confinement can be carried by an argument to the call that
    /// creates the process: there is no command a caller could spawn itself on such a
    /// platform and still be confined. The stdio and the environment are therefore
    /// decided here, and [`process`] applies both, so they mean the same thing whichever
    /// backend this is.
    fn spawn(
        &self,
        program: &OsStr,
        args: &[OsString],
        policy: &SandboxPolicy,
        streams: Streams,
        environment: Environment,
    ) -> Result<ConfinedChild, SandboxError>;

    /// A command that is confined when it is spawned, or refuse.
    ///
    /// `program` is an absolute path, and a backend that runs the program on this machine refuses
    /// one that is not, as it does for [`Sandbox::spawn`].
    ///
    /// For a caller that runs the process itself, a pipeline wiring one stage's output to the
    /// next and watching every stage, which [`Sandbox::spawn`]'s streams cannot describe. Only
    /// where confinement travels with the command: Landlock is installed between the fork and
    /// the exec, and Seatbelt wraps the program in `sandbox-exec`. The command carries the
    /// environment named here and the directory the policy starts in; its standard streams are
    /// the caller's to set. A platform where confinement is an argument to process creation has
    /// no such command, so there is no method there, and a caller cannot reach one unconfined
    /// by asking.
    ///
    /// On Linux and macOS the process the command starts leads a session of its own, and so a
    /// process group of its own, with no controlling terminal. A caller that stops the process by
    /// signalling its group relies on that, and must not ask for a group as well: `setsid` fails
    /// in a process that already leads one.
    #[cfg(unix)]
    fn command(
        &self,
        program: &OsStr,
        args: &[OsString],
        policy: &SandboxPolicy,
        environment: &Environment,
    ) -> Result<std::process::Command, SandboxError>;

    /// Start a confined process on handles the caller made, or refuse.
    ///
    /// The counterpart of [`Sandbox::command`] where confinement is an argument to process
    /// creation: the pipeline the caller runs cannot be described by [`Streams`], and there is
    /// no command to hand back, so the caller hands over the three handles instead and watches
    /// the process it gets back. Only on the platform that has no `command`.
    ///
    /// `program` is an absolute path, and a backend that runs the program on this machine refuses
    /// one that is not, as it does for [`Sandbox::spawn`].
    ///
    /// A backend that does not provide it refuses, so a caller cannot reach an unconfined
    /// process by asking a backend that never wrote one.
    #[cfg(windows)]
    fn spawn_attached(
        &self,
        _program: &OsStr,
        _args: &[OsString],
        _policy: &SandboxPolicy,
        _attached: Attached,
        _environment: Environment,
    ) -> Result<ConfinedChild, SandboxError> {
        Err(SandboxError::Unavailable {
            platform: std::env::consts::OS,
            detail: "this backend starts no process on handles the caller made".into(),
        })
    }
}

/// The backend for the current platform.
///
/// Returns [`SandboxError::Unavailable`] where no backend is implemented, so an
/// unsupported platform is a refusal rather than an unconfined process.
pub fn for_current_platform() -> Result<Box<dyn Sandbox>, SandboxError> {
    #[cfg(target_os = "macos")]
    {
        Ok(Box::new(macos::SeatbeltSandbox::new()?))
    }

    #[cfg(target_os = "linux")]
    {
        Ok(Box::new(linux::LandlockSandbox::new()?))
    }

    #[cfg(windows)]
    {
        Ok(Box::new(windows::AppContainerSandbox::new()?))
    }

    #[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
    {
        Err(SandboxError::Unavailable {
            platform: std::env::consts::OS,
            detail: "no confinement backend is implemented for this platform yet".into(),
        })
    }
}

/// Whether a process can be confined from here, which [`for_current_platform`] returning a
/// backend does not say.
///
/// Seatbelt cannot be applied from inside a seatbelt, so a suite run by a command that
/// bravebot's own `run` tool started on macOS has a backend and cannot start a confined
/// process. Answering by behaviour needs nothing from the caller: this starts a trivial
/// program under the narrowest policy it can run in and reports whether it ran and
/// exited successfully. A test that needs a confined process skips on `false`; code that
/// starts one for a person does not call this and still fails closed.
pub fn confinement_works_here() -> bool {
    let Ok(sandbox) = for_current_platform() else {
        return false;
    };
    // Only the directories this machine has: naming one it does not is a policy some
    // backends refuse.
    let policy = ["/usr", "/lib", "/lib64", "/bin"]
        .into_iter()
        .filter(|path| std::path::Path::new(path).exists())
        .fold(
            SandboxPolicy::strict()
                .allow_network_egress()
                .allow_subprocesses(),
            SandboxPolicy::allow_read,
        );
    let program = if cfg!(target_os = "macos") {
        "/usr/bin/true"
    } else {
        "/bin/true"
    };
    let nothing = Streams {
        stdin: Stream::Null,
        stdout: Stream::Null,
        stderr: Stream::Null,
    };
    sandbox
        .spawn(
            OsStr::new(program),
            &[],
            &policy,
            nothing,
            Environment::Inherited,
        )
        .and_then(|mut child| child.wait().map_err(SandboxError::SpawnFailed))
        .is_ok_and(|status| status.success())
}

/// A backend that always refuses.
///
/// Not a fallback: it exists so tests can assert that callers propagate a refusal
/// rather than continuing without confinement.
#[derive(Debug, Default)]
pub struct Unavailable;

impl Sandbox for Unavailable {
    fn capabilities(&self) -> Capabilities {
        Capabilities {
            level: ConfinementLevel::None,
            mechanisms: Vec::new(),
            network_denial_enforced: false,
            egress_limited_to_a_port: false,
            // Nothing is granted here at all, so claiming a kind of grant it installs
            // would be a claim about a process this backend never starts.
            grants_paths_that_do_not_exist: false,
            subtracts_from_a_grant: true,
            governs_sockets_with_a_path: false,
        }
    }

    fn spawn(
        &self,
        _program: &OsStr,
        _args: &[OsString],
        _policy: &SandboxPolicy,
        _streams: Streams,
        _environment: Environment,
    ) -> Result<ConfinedChild, SandboxError> {
        Err(SandboxError::Unavailable {
            platform: std::env::consts::OS,
            detail: "confinement is unavailable".into(),
        })
    }

    #[cfg(unix)]
    fn command(
        &self,
        _program: &OsStr,
        _args: &[OsString],
        _policy: &SandboxPolicy,
        _environment: &Environment,
    ) -> Result<std::process::Command, SandboxError> {
        Err(SandboxError::Unavailable {
            platform: std::env::consts::OS,
            detail: "confinement is unavailable".into(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::nothing_attached;

    #[test]
    fn an_unavailable_backend_refuses_to_spawn() {
        let sandbox = Unavailable;
        let result = sandbox.spawn(
            OsStr::new("echo"),
            &[],
            &SandboxPolicy::strict(),
            nothing_attached(),
            Environment::Inherited,
        );
        assert!(matches!(result, Err(SandboxError::Unavailable { .. })));
    }

    /// The property the whole module exists for: no confinement means no process, not
    /// an unconfined one.
    #[test]
    fn refusal_is_not_a_silent_fallback() {
        let sandbox = Unavailable;
        let err = sandbox
            .spawn(
                OsStr::new("echo"),
                &[],
                &SandboxPolicy::strict(),
                nothing_attached(),
                Environment::Inherited,
            )
            .expect_err("must refuse");
        assert!(err.to_string().contains("refusing to run"));
    }

    #[test]
    fn an_unavailable_backend_reports_no_confinement() {
        let caps = Unavailable.capabilities();
        assert_eq!(caps.level, ConfinementLevel::None);
        assert!(!caps.network_denial_enforced);
        assert!(!caps.grants_paths_that_do_not_exist);
    }

    /// Either a real backend is returned, or the lookup refuses. It must never hand
    /// back something that reports no confinement.
    #[test]
    fn the_platform_lookup_never_returns_an_unconfined_backend() {
        match for_current_platform() {
            Ok(sandbox) => assert_ne!(
                sandbox.capabilities().level,
                ConfinementLevel::None,
                "a backend was returned that confines nothing"
            ),
            Err(SandboxError::Unavailable { .. }) => {}
            Err(other) => panic!("unexpected error: {other}"),
        }
    }

    /// The probe answers by starting a process, so it is true exactly where one starts, and
    /// never where the lookup refuses. A probe that only repeated the lookup would be true on
    /// a macOS host inside a seatbelt, which is the case it exists for.
    #[cfg(unix)]
    #[test]
    fn the_confinement_probe_is_true_only_where_a_confined_process_starts() {
        let started = for_current_platform().is_ok_and(|sandbox| {
            let policy = SandboxPolicy::strict()
                .allow_network_egress()
                .allow_subprocesses()
                .allow_read("/usr")
                .allow_read("/bin");
            let program = if cfg!(target_os = "macos") {
                "/usr/bin/true"
            } else {
                "/bin/true"
            };
            sandbox
                .spawn(
                    OsStr::new(program),
                    &[],
                    &policy,
                    nothing_attached(),
                    Environment::Inherited,
                )
                .is_ok_and(|mut child| child.wait().is_ok_and(|status| status.success()))
        });
        assert_eq!(confinement_works_here(), started);
    }

    /// A caller ends the programs a confined process started by signalling its group, which reaches
    /// them only where the process leads a group of its own.
    #[cfg(unix)]
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_confined_process_leads_a_process_group_of_its_own() {
        if !confinement_works_here() {
            return;
        }
        let sandbox = for_current_platform().expect("confinement works here");
        let policy = SandboxPolicy::strict()
            .allow_network_egress()
            .allow_subprocesses()
            .allow_read("/usr")
            .allow_read("/bin");
        let mut child = sandbox
            .spawn(
                OsStr::new("/bin/sleep"),
                &["30".into()],
                &policy,
                nothing_attached(),
                Environment::Inherited,
            )
            .expect("a confined sleep starts");
        let id = i32::try_from(child.id())
            .ok()
            .and_then(rustix::process::Pid::from_raw)
            .expect("a process number");
        let group = rustix::process::getpgid(Some(id));
        child.kill().expect("the sleep can be ended");
        child.wait().expect("the sleep can be waited for");
        assert_eq!(group.expect("a running process has a group"), id);
    }

    #[test]
    fn errors_explain_the_refusal() {
        let err = SandboxError::PolicyTooPermissive;
        assert!(err.to_string().contains("would not confine anything"));
    }

    /// An absolute path passes. A bare name, a relative path, the empty string and the Windows
    /// forms `\cmd.exe` (rooted, no drive) and `C:cmd.exe` (drive, no root) are refused, each with
    /// the mechanism the caller named.
    #[cfg(any(target_os = "linux", target_os = "macos", windows))]
    #[test]
    fn only_an_absolute_program_passes_the_check_every_backend_makes() {
        let absolute = if cfg!(windows) {
            r"C:\Windows\System32\cmd.exe"
        } else {
            "/usr/bin/cat"
        };
        assert!(require_absolute_program("test", OsStr::new(absolute)).is_ok());

        for named in [
            "cat",
            "cat.exe",
            "./cat",
            "bin/cat",
            "../bin/cat",
            ".",
            "",
            r"\cmd.exe",
            "C:cmd.exe",
        ] {
            let refused = require_absolute_program("test", OsStr::new(named));
            assert!(
                matches!(
                    refused,
                    Err(SandboxError::SetupFailed {
                        mechanism: "test",
                        ..
                    })
                ),
                "{named:?}: {refused:?}"
            );
        }
    }
}
