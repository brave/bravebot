//! Where a server runs in an NVIDIA OpenShell sandbox: the record of the sandboxes this machine
//! made, the directory their policy files are written in, and the start of one.

use super::Home;
use bravebot_i18n::t;
use bravebot_mcp::{McpResult, StdioServer};
use bravebot_sandbox::{Stream, Variables};
use std::path::PathBuf;

/// The file in the state directory that records the OpenShell sandboxes this machine made.
#[cfg(unix)]
pub(super) const OPENSHELL_LEDGER: &str = "openshell-sandboxes";

/// The directory in the state directory that holds the policy files `openshell` is given.
#[cfg(unix)]
const OPENSHELL_POLICIES: &str = "openshell-policies";

/// The record of the OpenShell sandboxes this machine made, in `home` where it may be written.
/// Nowhere to write, as in an incognito session, means nothing recorded or swept.
#[cfg(unix)]
fn openshell_ledger(home: &Home) -> Option<bravebot_sandbox::openshell::Ledger> {
    home.directory
        .as_ref()
        .filter(|_| home.writable)
        .map(|directory| bravebot_sandbox::openshell::Ledger::at(directory.join(OPENSHELL_LEDGER)))
}

/// The directory the OpenShell policy files are written in, under `home` where it may be written.
///
/// A directory of its own inside the state directory and not under `sessions/`, so a confined
/// stage, which is refused the state directory except `sessions/`, cannot write it (SANDBOX-12).
/// `None` where there is nowhere to write.
#[cfg(unix)]
pub(super) fn openshell_policy_directory(home: &Home) -> Option<PathBuf> {
    home.directory
        .as_ref()
        .filter(|_| home.writable)
        .map(|directory| directory.join(OPENSHELL_POLICIES))
}

/// Once a process, before its first sandbox: delete the recorded sandboxes a process killed by a
/// signal left behind, since the session that made them never will, and say which.
#[cfg(unix)]
pub(super) fn sweep_openshell(home: &Home, notes: &mut Vec<String>) {
    static SWEPT: std::sync::Once = std::sync::Once::new();
    SWEPT.call_once(|| {
        if let Some(Ok(removed)) = openshell_ledger(home).map(|ledger| ledger.remove_left_behind())
            && !removed.is_empty()
        {
            notes.push(t!(servers_openshell_removed, names = removed.join(", ")).to_string());
        }
    });
}

/// What an OpenShell sandbox keeps in the state directory: the record of the sandboxes made and
/// the directory its policy files are written in. Each is `None` where there is nowhere to write.
#[cfg(unix)]
pub(super) struct OpenShellPlaces {
    pub(super) ledger: Option<bravebot_sandbox::openshell::Ledger>,
    pub(super) policy_directory: Option<PathBuf>,
}

#[cfg(unix)]
impl OpenShellPlaces {
    pub(super) fn of(home: &Home) -> Self {
        Self {
            ledger: openshell_ledger(home),
            policy_directory: openshell_policy_directory(home),
        }
    }
}

/// Start `program` in a new OpenShell sandbox made from `image`, reaching `hosts` alone, and give
/// back the server, the sandbox it holds and the sandbox's name. Run on the server's own thread:
/// creating a sandbox and confirming its policy take seconds, which the declaration's startup bound
/// covers and no other server waits on. A sandbox that cannot be recorded or made is refused as a
/// confinement that failed.
#[cfg(unix)]
pub(super) fn start_in_openshell(
    alias: &str,
    program: &str,
    arguments: &[String],
    image: &str,
    hosts: &[String],
    diagnostics: Stream,
    places: &OpenShellPlaces,
) -> McpResult<(StdioServer, Box<dyn std::any::Any + Send + Sync>, String)> {
    let name = bravebot_sandbox::openshell::next_name();
    if let Some(ledger) = &places.ledger {
        ledger.record(&name).map_err(|error| {
            bravebot_mcp::McpError::Confinement(format!(
                "the sandbox could not be recorded: {error}"
            ))
        })?;
    }
    let sandbox = bravebot_sandbox::openshell::OpenShell::new(
        &name,
        image,
        hosts,
        places.policy_directory.as_deref(),
    )
    .map_err(|error| bravebot_mcp::McpError::Confinement(error.to_string()))?;
    let server = StdioServer::launch(
        alias,
        program,
        arguments,
        Variables::new(),
        &sandbox,
        &bravebot_sandbox::policy::SandboxPolicy::strict(),
        diagnostics,
    )?;
    Ok((server, Box::new(sandbox), name))
}
