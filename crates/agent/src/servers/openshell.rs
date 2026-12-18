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

/// The fields of an OpenShell server's plan that its start and handshake read.
#[cfg(unix)]
pub(super) struct OpenShellFields {
    pub(super) program: String,
    pub(super) arguments: Vec<String>,
    pub(super) image: String,
    pub(super) declared: bravebot_config::mcp::Digest,
    pub(super) tools: Vec<String>,
    pub(super) exclude_tools: Vec<String>,
    pub(super) ask_every_call: bool,
    pub(super) choice_arguments: bravebot_config::mcp::ChoiceArguments,
    pub(super) apply_arguments: bravebot_config::mcp::ApplyArguments,
    pub(super) covered_tools: bravebot_config::mcp::CoveredTools,
}

/// Start the server `fields` describes in a new sandbox and handshake with it, within `timeouts`.
/// Run on the server's own thread, as [`start_in_openshell`] is.
///
/// A server in a sandbox is never told it may ask for input (SERVERS-28), and its declaration's
/// event senders are not passed on (SERVERS-29): nothing an OpenShell server writes between
/// requests is read for an event.
#[cfg(unix)]
pub(super) fn start_and_handshake_in_openshell(
    alias: &str,
    fields: OpenShellFields,
    hosts: Vec<String>,
    bindings: Vec<bravebot_sandbox::openshell::Binding>,
    places: &OpenShellPlaces,
    timeouts: bravebot_config::mcp::Timeouts,
    diagnostics: Stream,
) -> McpResult<crate::mcp::Reached> {
    let OpenShellFields {
        program,
        arguments,
        image,
        declared,
        tools,
        exclude_tools,
        ask_every_call,
        choice_arguments,
        apply_arguments,
        covered_tools,
    } = fields;
    // The sandbox is held by the server from here, so a start or a handshake that fails drops it,
    // and the sandbox goes with it.
    start_in_openshell(
        alias,
        &program,
        &arguments,
        &image,
        &hosts,
        &bindings,
        diagnostics,
        places,
    )
    .and_then(|(server, sandbox, name)| {
        let started = t!(
            servers_openshell_started,
            alias = alias,
            name = &name,
            image = &image
        )
        .to_string();
        let bound = bindings
            .into_iter()
            .map(|binding| (binding.provider, binding.hosts))
            .collect();
        let shown = crate::mcp::Sandboxed {
            name,
            image,
            hosts,
            bound,
        };
        super::handshake_local(
            server,
            declared,
            None,
            timeouts,
            &tools,
            &exclude_tools,
            false,
            Vec::new(),
        )
        .map(|reached| {
            reached
                .in_a_sandbox_for_manifest_runs(sandbox, shown)
                .asking_every_call(ask_every_call)
                .choosing(choice_arguments)
                .applying(apply_arguments)
                .covered(covered_tools)
                .noting(vec![started])
        })
    })
}

/// Start `program` in a new OpenShell sandbox made from `image`, reaching `hosts` alone, with each
/// provider of `bindings` attached and bound to its token hosts (SERVERS-32), and give back the
/// server, the sandbox it holds and the sandbox's name. Run on the server's own thread:
/// creating a sandbox and confirming its policy take seconds, which the declaration's startup bound
/// covers and no other server waits on. A sandbox that cannot be recorded or made is refused as a
/// confinement that failed.
#[cfg(unix)]
#[expect(
    clippy::too_many_arguments,
    reason = "what the sandbox is made from, reaches and binds, each a separate input of OpenShell::new"
)]
pub(super) fn start_in_openshell(
    alias: &str,
    program: &str,
    arguments: &[String],
    image: &str,
    hosts: &[String],
    bindings: &[bravebot_sandbox::openshell::Binding],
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
        bindings,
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
