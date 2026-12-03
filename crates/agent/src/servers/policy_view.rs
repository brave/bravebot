//! The view of a local server's sandbox policy that every front end shows (SERVERS-20).
//!
//! The view is made from the policy value a server is launched with and from nothing the server
//! said, so it holds no content and reads no label.

use crate::mcp::shown;
use bravebot_i18n::t;
use bravebot_sandbox::policy::{Capabilities, SandboxPolicy};
use std::path::PathBuf;

/// How a started server may use the network, as its policy states it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PolicyEgress {
    /// No connection to any address.
    Closed,
    /// Connections to this machine alone, which only macOS grants a policy that has no network.
    Loopback,
    /// Connections to any address.
    Open,
    /// Connections to the proxy that applies the session's host list, and nothing else by address.
    Hosts,
}

/// What a server's policy lets it do at a path.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Access {
    Read,
    Write,
    ReadWrite,
}

impl Access {
    /// What two rows for one path grant together.
    fn with(self, other: Access) -> Access {
        match self == other {
            true => self,
            false => Access::ReadWrite,
        }
    }
}

/// One path a server's policy lets it read, write, or both.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PolicyRow {
    pub path: PathBuf,
    pub access: Access,
}

/// What a local server was started under (SERVERS-20): the rows of the policy its backend was
/// handed, what that policy says of the network and of starting programs, where the server starts,
/// and the paths the policy was resolved without.
///
/// Taken from the policy value the server is launched with and from nothing the server said, so a
/// row shown here is a row granted, and no content decides what it contains. Paths are kept as
/// paths and are drawn by whoever shows them: a lossy rendering made here would join two rows a
/// volume holds apart.
///
/// A server's policy holds no refusal of a path beneath a row, and none is shown: the rows
/// [`confinement`] builds carry no `unreadable` or `unwritable` entry, which a test holds it to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EffectivePolicy {
    /// Every path the policy lets the server read or write, each once, in the order the policy
    /// names them with the read rows first.
    pub rows: Vec<PolicyRow>,
    pub egress: PolicyEgress,
    /// Whether the server may start programs of its own.
    pub children: bool,
    /// The directory the server starts in, where the policy names one.
    pub starts_in: Option<PathBuf>,
    /// Every path that was wanted and is not in `rows` because this platform names no path that is
    /// not on disk, and this one was not (SANDBOX-9).
    pub left_out: Vec<PathBuf>,
    /// Whether a write row stops short of the protected names beneath it, which macOS does for a
    /// policy that grants any write and does not lift it (SANDBOX-14). A row says `write` and a
    /// write to a `.git`, `.bravebot`, `.husky`, `.gitmodules`, `.gitconfig` or
    /// `.pre-commit-config.yaml` there is still refused, so this is part of what the rows mean.
    pub git_held_back: bool,
}

impl EffectivePolicy {
    /// The view of `policy`, which was resolved without `left_out`, as this platform's backend
    /// applies it.
    pub fn of(policy: &SandboxPolicy, left_out: Vec<PathBuf>) -> Self {
        Self::on(policy, left_out, cfg!(target_os = "macos"))
    }

    /// [`EffectivePolicy::of`] on a platform that is, or is not, macOS: the things only macOS's
    /// backend does differently are loopback, the `.git` hold-back, and a write row that does not
    /// carry the right to read beneath it.
    pub(super) fn on(policy: &SandboxPolicy, left_out: Vec<PathBuf>, macos: bool) -> Self {
        debug_assert!(
            policy.unreadable.is_empty() && policy.unwritable.is_empty(),
            "a server's policy refuses a path beneath a row, which the view does not list: {policy:?}"
        );
        let mut rows: Vec<PolicyRow> = Vec::new();
        let mut grant =
            |path: &PathBuf, access: Access| match rows.iter_mut().find(|row| row.path == *path) {
                Some(row) => row.access = row.access.with(access),
                None => rows.push(PolicyRow {
                    path: path.clone(),
                    access,
                }),
            };
        for path in &policy.readable {
            grant(path, Access::Read);
        }
        for row in &policy.writable {
            grant(
                &row.path,
                match macos {
                    true => Access::Write,
                    false => Access::ReadWrite,
                },
            );
        }
        Self {
            rows,
            egress: match (policy.allow_network, policy.egress_only_to) {
                (true, Some(_)) => PolicyEgress::Hosts,
                (true, None) => PolicyEgress::Open,
                (false, _) if macos && policy.allow_loopback => PolicyEgress::Loopback,
                (false, _) => PolicyEgress::Closed,
            },
            children: policy.allow_subprocesses,
            starts_in: policy.starting_in.clone(),
            left_out,
            git_held_back: macos && !policy.writable.is_empty() && !policy.git_directories_writable,
        }
    }
}

impl EffectivePolicy {
    /// The policy as lines of a label and what it says, for every front end that shows one
    /// (SERVERS-20): what it says of the network and of subprocesses, where the server starts, a
    /// `.git` line where a write row stops short of one, one line for each row labelled with what
    /// it grants, and the paths left out one to a line under a label that gives the reason, with
    /// no label of their own.
    ///
    /// A path is drawn in full, as the prompts that name one draw it.
    pub fn described(&self) -> Vec<(String, String)> {
        let mut lines = vec![
            (
                t!(status_server_policy_egress).to_string(),
                match self.egress {
                    PolicyEgress::Closed => t!(status_server_policy_egress_closed),
                    PolicyEgress::Loopback => t!(status_server_policy_egress_loopback),
                    PolicyEgress::Open => t!(status_server_policy_egress_open),
                    PolicyEgress::Hosts => t!(status_server_policy_egress_hosts),
                }
                .to_string(),
            ),
            (
                t!(status_server_policy_subprocesses).to_string(),
                match self.children {
                    true => t!(status_server_policy_subprocesses_allowed),
                    false => t!(status_server_policy_subprocesses_refused),
                }
                .to_string(),
            ),
        ];
        if let Some(directory) = &self.starts_in {
            lines.push((
                t!(status_server_policy_starts_in).to_string(),
                crate::confirm::shown_path(directory),
            ));
        }
        if self.git_held_back {
            lines.push((
                t!(status_server_policy_git).to_string(),
                t!(status_server_policy_git_held_back).to_string(),
            ));
        }
        for row in &self.rows {
            lines.push((
                match row.access {
                    Access::Read => t!(status_server_policy_read),
                    Access::Write => t!(status_server_policy_write),
                    Access::ReadWrite => t!(status_server_policy_read_write),
                }
                .to_string(),
                crate::confirm::shown_path(&row.path),
            ));
        }
        if !self.left_out.is_empty() {
            lines.push((
                t!(status_server_policy_left_out).to_string(),
                t!(status_server_policy_left_out_reason).to_string(),
            ));
            lines.extend(
                self.left_out
                    .iter()
                    .map(|path| (String::new(), crate::confirm::shown_path(path))),
            );
        }
        lines
    }
}

/// The part of `policy` this backend can be asked for, the view of exactly that part, and the note
/// saying what that left out.
///
/// A backend that cannot name a path missing from the disk is asked for the rest of the policy
/// rather than refusing the server over a toolchain the machine never had (SANDBOX-9), so the
/// server starts holding fewer paths than were granted it. The note is how that is said: without
/// it, a person reading a refusal from the server cannot tell a path it was refused from one it
/// was never granted, and neither can the person who declared it.
///
/// Every path it left out, rather than how many. The prelude names spellings a distribution may
/// lack, so the list is long and usually of no interest, and a count hides the one path somebody
/// is looking for, which is the whole of what this is for. Each is drawn as a word from a
/// declaration is drawn, since a `PATH` the declaration names is granted as written and is left
/// out here where it is not on disk.
///
/// The view is made here, from the policy that is returned, so that it cannot describe a policy
/// other than the one the server is launched with.
pub(super) fn nameable(
    alias: &str,
    policy: SandboxPolicy,
    capabilities: &Capabilities,
) -> (SandboxPolicy, EffectivePolicy, Option<String>) {
    let resolved = policy.nameable_under(capabilities);
    let note = (!resolved.omitted.is_empty()).then(|| {
        let paths: Vec<String> = resolved
            .omitted
            .iter()
            .map(|path| shown(&path.display().to_string()))
            .collect();
        t!(
            servers_paths_left_out,
            alias = alias,
            paths = paths.join(", ")
        )
    });
    let view = EffectivePolicy::of(&resolved.policy, resolved.omitted);
    (resolved.policy, view, note)
}
