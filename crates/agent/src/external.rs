//! A delegate that is another program's agent, spoken to over the Agent Client Protocol (WORKER-9,
//! WORKER-10, WORKER-11).
//!
//! The person declares the program under `acpWorkers` and names it from a definition of their own.
//! A delegate of that definition starts the program under confinement, sends it the definition's
//! instructions and the task, and answers with the text it sent back, which is untrusted. Nothing
//! here reads that text.

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

use bravebot_config::acp_workers::Worker;
use bravebot_core::ask;
use bravebot_core::cancel::Cancel;
use bravebot_core::capability::{Capability, CapabilitySet, ServerAlias};
use bravebot_core::event::Sink;
use bravebot_core::policy::{McpStanding, Policy};
use bravebot_core::value::Labelled;
use bravebot_i18n::t;
use bravebot_peer::{Asker, Bound, Client, Failure, PermissionRequest};
use bravebot_sandbox::base::{Prelude, base};
use bravebot_sandbox::network::Network;
use bravebot_sandbox::{ConfinedChild, Environment, Stream, Streams, Variables};

use crate::confirm::{Confirmer, Decision, McpCallRequest};
use crate::delegate::{Delegated, Seeded};
use crate::scratch::SessionScratch;
use crate::turn::TurnError;
use crate::workspace::leads_to_a_network_path;

/// The tool name a permission rule covers a prompt to a worker by, as `Mcp(<alias>:prompt)`.
const TOOL: &str = "prompt";

/// How often the person's stop is looked for while a worker is working.
const LOOK_EVERY: Duration = Duration::from_millis(20);

/// Run the delegate `seeded` as the worker declared under `alias`.
///
/// The person is asked before anything is started, whatever the permission mode, and a session with
/// nobody to ask starts nothing.
#[expect(
    clippy::too_many_arguments,
    reason = "each argument is a setting or collaborator of the run that hands this delegate over"
)]
#[expect(
    clippy::too_many_lines,
    reason = "the steps of one worker run, in the order they have to happen"
)]
pub(crate) fn run(
    seeded: &Seeded,
    alias: &str,
    config: &bravebot_config::Config,
    workspace: &Path,
    cancel: &Cancel,
    confirmer: &mut (dyn Confirmer + Send),
    notices: &mut Vec<String>,
    sink: &mut (dyn Sink + Send),
) -> Result<Delegated, TurnError> {
    let spec = &seeded.spec;
    let definition = spec.definition().to_string();
    let Some(worker) = config.acp_workers.get(alias) else {
        return Err(unfinished(
            notices,
            t!(
                delegate_worker_not_declared,
                definition = &definition,
                alias = alias
            )
            .to_string(),
        ));
    };

    // Only the planner starts one. A delegate may hold less than the planner does, and a program
    // started for it would reach whatever the declaration says.
    if spec.id().depth() > 1 {
        return Err(unfinished(
            notices,
            t!(
                delegate_worker_not_for_a_delegate,
                definition = &definition,
                alias = alias
            )
            .to_string(),
        ));
    }

    let not_started = |reason: String| {
        t!(
            delegate_worker_not_started,
            definition = &definition,
            alias = alias,
            reason = reason
        )
        .to_string()
    };
    // The protocol carries the directory as text, so one that is not text is refused before the
    // person is asked and before anything is started.
    let Some(cwd) = workspace.to_str() else {
        return Err(unfinished(
            notices,
            not_started(t!(delegate_worker_directory_not_text).to_string()),
        ));
    };

    let recording = crate::shared::Lent::new(sink);
    let mut lent = recording.turn();
    let mut routing = bravebot_core::policy::Routing::new();
    routing.insert_trusted("task", spec.task().to_string());
    let mut policy = Policy::begin(
        routing,
        bravebot_core::policy::ReleasePlan::new(),
        CapabilitySet::from_iter([Capability::McpCall(ServerAlias::new(alias))]),
        &mut lent,
    )
    .map_err(|d| TurnError::Precommit(d.to_string()))?
    .within(spec)
    .resuming(seeded.context)
    .with_permissions(seeded.permissions.clone());

    // The definition's instructions are the worker's role, and the task follows them.
    let text = match spec.prompt().trim() {
        "" => spec.task().to_string(),
        role => format!("{role}\n\n{}", spec.task()),
    };
    let arguments = Labelled::new(text.clone(), policy.context_label());
    let not_approved = || {
        t!(
            delegate_worker_not_approved,
            definition = &definition,
            alias = alias
        )
        .to_string()
    };
    if policy.before_mcp_call_rules(alias, TOOL).is_err() {
        return Err(unfinished(notices, not_approved()));
    }
    // Asked for every prompt: a program bravebot did not write is given the text, and no rule or
    // earlier answer stands in for the person.
    policy.mcp_call_needs_approval(alias, TOOL, arguments.label(), McpStanding::AskedEveryCall);
    let answered = confirmer.confirm_mcp_call(&McpCallRequest {
        alias: alias.to_string(),
        tool: TOOL.to_string(),
        arguments: vec![(TOOL.to_string(), text)],
        also: Vec::new(),
        description: Some(t!(delegate_worker_describes, definition = &definition).to_string()),
        may_stand: false,
        asked_for_private_arguments: !arguments.label().is_public(),
        asked_every_call: true,
        // Asked every time already, so no class is the reason the prompt gives (SERVERS-34).
        asked_by_a_class: false,
    });
    if answered.unasked {
        // A client that draws no card for a call asked every time refuses it without asking, so
        // the person is not told they refused it.
        return Err(unfinished(
            notices,
            t!(
                delegate_worker_cannot_ask,
                definition = &definition,
                alias = alias
            )
            .to_string(),
        ));
    }
    if answered.decision != Decision::Approve {
        return Err(unfinished(notices, not_approved()));
    }
    policy.endorse_mcp_call(alias, TOOL);
    let sent = policy
        .before_mcp_call(alias, TOOL, arguments)
        .map_err(|_| unfinished(notices, not_approved()))?;

    let profile = crate::home::profile();
    let state = crate::home::directory();
    let (running, mut client) = start(
        alias,
        worker,
        workspace,
        profile.as_deref(),
        state.as_deref(),
        notices,
    )
    .map_err(|reason| unfinished(notices, not_started(reason)))?;

    let stopped = AtomicBool::new(false);
    let over = AtomicBool::new(false);
    let answer = std::thread::scope(|scope| {
        scope.spawn(|| {
            while !over.load(Ordering::Relaxed) {
                if cancel.is_cancelled() || seeded.stop.is_requested() {
                    stopped.store(true, Ordering::Relaxed);
                }
                std::thread::sleep(LOOK_EVERY);
            }
        });
        let _over = Over(&over);
        // Its declared limit and not the run's deadline, which ends no delegate (CLI-38).
        let bound = Bound {
            within: worker.timeout,
            stop: &stopped,
        };
        client.open(cwd, bound)?;
        let mut asker = PutToThePerson {
            policy: &mut policy,
            confirmer,
            alias,
            closes_after: worker.timeout,
        };
        let turn = client.prompt(&sent, bound, &mut asker);
        match turn.failure {
            Some(failure) => Err(failure),
            None => Ok((turn.text, turn.cut)),
        }
    });
    // Ended before anything is made of the answer, so nothing the worker started outlives it.
    drop(running);

    let (report, cut) = answer.map_err(|failure| {
        if cancel.is_cancelled() {
            return TurnError::Cancelled { attempts: None };
        }
        if failure == Failure::Stopped {
            seeded.stop.honour();
        }
        let definition = &definition;
        let said = match failure {
            Failure::ErrorReply => t!(
                delegate_worker_error_reply,
                definition = definition,
                alias = alias
            ),
            Failure::Exited => t!(
                delegate_worker_exited,
                definition = definition,
                alias = alias
            ),
            Failure::TimedOut => t!(
                delegate_worker_timed_out,
                definition = definition,
                alias = alias
            ),
            Failure::Stopped => t!(
                delegate_worker_stopped,
                definition = definition,
                alias = alias
            ),
            Failure::Unusable => t!(
                delegate_worker_unusable,
                definition = definition,
                alias = alias
            ),
        };
        unfinished(notices, said)
    })?;
    if cut {
        notices.push(
            t!(
                delegate_worker_cut,
                alias = alias,
                limit = bravebot_peer::MAX_ANSWER_BYTES
            )
            .to_string(),
        );
    }
    Ok(Delegated {
        report,
        kind: definition,
        usage: Default::default(),
        cache_misses: Default::default(),
        budgeted_tokens: 0,
        requests: 0,
        had_goal: false,
        goal: None,
        validation: None,
        checked: None,
    })
}

/// Tell the person `said`, and end the delegate as one that did not finish. The planner is given
/// none of the words.
fn unfinished(notices: &mut Vec<String>, said: String) -> TurnError {
    notices.push(said);
    TurnError::Precommit("the external worker did not finish".to_string())
}

/// Sets the flag when it goes, so the thread watching for a stop ends however the request did.
struct Over<'a>(&'a AtomicBool);

impl Drop for Over<'_> {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

/// What a running worker's delegate is recorded as being inside. A worker runs no round of this
/// program's, so nothing overwrites it, and `job_output` reads it to answer for a worker.
const INSIDE: &str = "another program's agent";

/// Record that the delegate `stop` belongs to runs a worker. Called before its thread starts.
pub(crate) fn mark_a_worker(stop: &bravebot_core::cancel::DelegateStop) {
    stop.note_tool(Some(INSIDE));
}

/// Whether the delegate `stop` belongs to runs a worker.
pub(crate) fn is_a_worker(stop: &bravebot_core::cancel::DelegateStop) -> bool {
    stop.progress().tool == Some(INSIDE)
}

/// A started worker, ended with every program in its session when it goes.
struct Running {
    child: ConfinedChild,
    /// The only directory the worker may write, removed after it is ended.
    _own: SessionScratch,
}

impl Drop for Running {
    #[expect(
        clippy::let_underscore_must_use,
        reason = "a worker or group that has already ended needs no signal and no wait"
    )]
    fn drop(&mut self) {
        // The child leads a session of its own, so this reaches the programs it started. Signalled
        // before the child is waited for, while its number is still its own.
        #[cfg(unix)]
        if let Some(group) = i32::try_from(self.child.id())
            .ok()
            .and_then(rustix::process::Pid::from_raw)
        {
            let _ = rustix::process::kill_process_group(group, rustix::process::Signal::KILL);
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Start the declared program under confinement: it may read the workspace, its own program and
/// the files its declaration names, write one new directory, and reach the hosts it names. Where
/// this machine cannot hold it to that, it is not started.
fn start(
    alias: &str,
    worker: &Worker,
    workspace: &Path,
    profile: Option<&Path>,
    moved: Option<&Path>,
    notices: &mut Vec<String>,
) -> Result<(Running, Client), String> {
    let sandbox = bravebot_sandbox::for_current_platform().map_err(|error| error.to_string())?;
    let granted = sandbox.capabilities();
    let prelude = Prelude::current().filter(|_| !cfg!(windows));
    let Some(prelude) = prelude.filter(|_| granted.governs_sockets_with_a_path) else {
        return Err(t!(delegate_worker_not_confined_here).to_string());
    };
    let Some((program, arguments)) = worker.command.split_first() else {
        return Err(t!(delegate_worker_not_confined_here).to_string());
    };
    let program = Path::new(program);

    let own = SessionScratch::for_a_server().map_err(|error| error.to_string())?;
    let directory = own
        .path()
        .canonicalize()
        .map_err(|error| error.to_string())?;
    let workspace = workspace.to_path_buf();
    if directory.starts_with(&workspace) {
        return Err(t!(delegate_worker_workspace_holds_scratch).to_string());
    }
    // The policy below has no row refusing a location inside a directory it grants, so a
    // workspace above one is refused as one inside it is.
    if crate::confine::overlapping_credentials(prelude, profile, moved, &workspace) {
        return Err(t!(delegate_worker_workspace_holds_credentials).to_string());
    }

    let mut variables = worker
        .env
        .iter()
        .filter_map(|name| std::env::var_os(name).map(|value| (name, value)))
        .fold(Variables::new(), |held, (name, value)| {
            held.with(name.as_str(), value)
        });
    let searched: Vec<PathBuf> = variables
        .iter()
        .find(|(name, _)| name == "PATH")
        .map(|(_, path)| std::env::split_paths(path).collect())
        .unwrap_or_default();
    for name in ["HOME", "TMPDIR"] {
        if !worker.env.iter().any(|declared| declared == name) {
            variables = variables.with(name, &directory);
        }
    }

    let developer = crate::confine::developer_directory();
    // No home is given to the base, so none of the person's own configuration is readable.
    let mut policy = base(prelude, &directory, developer.as_deref(), None)
        .allow_read(&workspace)
        .starting_in(&workspace);
    for read in crate::confine::server_program_reads(program, &searched, profile, moved) {
        policy = policy.allow_read(read);
    }
    for file in declared_reads(&worker.reads, moved) {
        policy = policy.allow_read(file);
    }

    // A declaration with no hosts is a worker with no network, whatever the session's setting is.
    let network = match worker.allowed_hosts.is_empty() {
        true => Network::Closed,
        false => bravebot_config::run_network(),
    };
    let session = bravebot_config::sandbox_network::settled().map(|settled| &settled.hosts);
    let hosts = crate::confine::hosts_for_a_server(session, Some(&worker.allowed_hosts));
    // The declared hosts and no other: the registries a server's toolchain is given are not added.
    let (policy, proxied) =
        crate::confine::held_to_a_declared_list(policy, network, hosts.as_ref(), &granted)?;
    let (policy, note) = crate::servers::nameable_for_a_worker(alias, policy, &granted);
    notices.extend(note);
    crate::servers::keep_out_what_it_may_write(&policy);
    let variables = proxied
        .into_iter()
        .fold(variables, |held, (name, value)| held.with(name, value));

    let arguments: Vec<OsString> = arguments.iter().map(OsString::from).collect();
    let mut child = sandbox
        .spawn(
            OsStr::new(program),
            &arguments,
            &policy,
            Streams {
                stdin: Stream::Piped,
                stdout: Stream::Piped,
                // Discarded: it is the worker's words, and nothing here may show them unlabelled.
                stderr: Stream::Null,
            },
            Environment::Only(variables),
        )
        .map_err(|error| error.to_string())?;
    let (stdin, stdout) = (child.take_stdin(), child.take_stdout());
    let running = Running { child, _own: own };
    let (Some(stdin), Some(stdout)) = (stdin, stdout) else {
        return Err(t!(delegate_worker_not_confined_here).to_string());
    };
    Ok((running, Client::new(alias, stdin, stdout)))
}

/// The declared files a worker is granted: each the canonical name of a file, on this machine and
/// outside the state directory. That directory holds bravebot's own keys and tokens. The other
/// places a path is refused for are not refused here, since the person declared this file for this
/// program, and its own sign-in may be kept in one.
fn declared_reads<'a>(
    reads: &'a [PathBuf],
    state: Option<&Path>,
) -> impl Iterator<Item = &'a PathBuf> {
    let state = state.map(|state| state.canonicalize().unwrap_or_else(|_| state.to_path_buf()));
    reads.iter().filter(move |file| {
        !leads_to_a_network_path(file)
            && file.canonicalize().is_ok_and(|resolved| &resolved == *file)
            && file.is_file()
            && state.as_ref().is_none_or(|state| !file.starts_with(state))
    })
}

/// Puts a worker's permission request to the person (WORKER-4).
struct PutToThePerson<'a, 'sink, S: Sink> {
    policy: &'a mut Policy<'sink, S>,
    confirmer: &'a mut (dyn Confirmer + Send),
    alias: &'a str,
    closes_after: Duration,
}

impl<S: Sink> Asker for PutToThePerson<'_, '_, S> {
    fn choose(&mut self, request: PermissionRequest) -> Option<usize> {
        let asking = permission_form(self.policy, request, self.alias, self.closes_after);
        match self.confirmer.ask_user(&asking).as_slice() {
            [ask::Answer::Chosen(picked)] => match picked.as_slice() {
                [one] => Some(*one),
                _ => None,
            },
            _ => None,
        }
    }
}

/// The form a worker's permission request is drawn as: its words and its options, where picking one
/// answers the worker and skipping or closing the form refuses. The same form a server's request for
/// input is, so the worker's words are drawn behind the margin and no question is answered from
/// memory.
fn permission_form<S: Sink>(
    policy: &mut Policy<'_, S>,
    request: PermissionRequest,
    alias: &str,
    closes_after: Duration,
) -> ask::Asking {
    static ASKED: AtomicU64 = AtomicU64::new(0);
    let proof = policy.authorise_display_release("what an external worker asked permission for");
    let mut question = request.title.declassify(&proof);
    if let Some(input) = request.input {
        question.push('\n');
        question.push_str(&input.declassify(&proof));
    }
    let rows = request
        .options
        .into_iter()
        .enumerate()
        .map(|(index, label)| ask::Row {
            index,
            label: label.declassify(&proof),
            detail: None,
        })
        .collect();
    ask::Asking {
        prompts: vec![ask::Prompt {
            header: t!(delegate_worker_asks_header, alias = alias).to_string(),
            question,
            rows,
            multiple: false,
            key: format!(
                "external worker permission {}",
                ASKED.fetch_add(1, Ordering::Relaxed)
            ),
        }],
        closes_when_idle: false,
        server: Some(ask::ServerForm {
            alias: alias.to_string(),
            closes_after,
            defaults: vec![None],
            required: vec![false],
            numbers: vec![false],
            opening: None,
            confirms: false,
        }),
    }
}

#[cfg(all(test, unix))]
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
mod tests {
    use super::*;

    /// An empty directory under the scratch root, by its canonical name.
    fn scratch(name: &str) -> PathBuf {
        let path = crate::testutil::scratch_dir(name);
        #[expect(
            clippy::let_underscore_must_use,
            reason = "there is nothing to remove on a first run"
        )]
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).expect("create scratch");
        path.canonicalize().expect("scratch")
    }

    // Rejects a start that grants a workspace above a credential location, which the policy would
    // make readable with everything under it.
    #[test]
    fn a_workspace_that_holds_credentials_or_lies_among_them_starts_no_worker() {
        if !bravebot_sandbox::for_current_platform()
            .is_ok_and(|sandbox| sandbox.capabilities().governs_sockets_with_a_path)
        {
            return;
        }
        let root = scratch("external-worker-credentials");
        let home = root.join("home");
        for directory in [home.join(".ssh"), root.join("work")] {
            std::fs::create_dir_all(directory).expect("create");
        }
        let worker = Worker {
            command: vec!["/bin/cat".to_string()],
            env: Vec::new(),
            reads: Vec::new(),
            allowed_hosts: Vec::new(),
            timeout: Duration::from_secs(1),
        };
        let started = |workspace: &Path| {
            start("w", &worker, workspace, Some(&home), None, &mut Vec::new()).map(drop)
        };

        let refused = Err(t!(delegate_worker_workspace_holds_credentials).to_string());
        for workspace in [&home, &root, &home.join(".ssh")] {
            assert_eq!(started(workspace), refused, "{}", workspace.display());
        }
        assert_eq!(started(&root.join("work")), Ok(()));
        // The directory the worker may write is made in the temporary directory, so a workspace
        // above that one would hold it.
        let above = std::env::temp_dir().canonicalize().expect("temporary");
        assert_eq!(
            started(&above),
            Err(t!(delegate_worker_workspace_holds_scratch).to_string())
        );
    }

    // Rejects a start that gives the policy the person's home, which makes their git
    // configuration readable.
    #[test]
    fn a_worker_reads_no_configuration_from_the_persons_home() {
        if !bravebot_sandbox::for_current_platform()
            .is_ok_and(|sandbox| sandbox.capabilities().governs_sockets_with_a_path)
        {
            return;
        }
        let root = scratch("external-worker-home");
        let home = root.join("home");
        let work = root.join("work");
        for directory in [&home, &work] {
            std::fs::create_dir_all(directory).expect("create");
        }
        let read = |file: PathBuf| {
            std::fs::write(&file, "x").expect("write");
            let worker = Worker {
                command: vec![
                    "/bin/cat".to_string(),
                    file.to_str().expect("a UTF-8 path").to_string(),
                ],
                env: Vec::new(),
                reads: Vec::new(),
                allowed_hosts: Vec::new(),
                timeout: Duration::from_secs(1),
            };
            let (mut running, _client) =
                start("w", &worker, &work, Some(&home), None, &mut Vec::new()).expect("started");
            running.child.wait().expect("ended").success()
        };

        assert!(read(work.join("granted")));
        assert!(!read(home.join(".gitconfig")));
    }

    // Rejects a grant of a declared file that is bravebot's own, or that a link names.
    #[test]
    fn a_declared_read_in_the_state_directory_is_not_granted() {
        let root = scratch("external-worker-reads");
        let state = root.join("state");
        std::fs::create_dir_all(&state).expect("state");
        for file in [state.join("settings.json"), root.join("key")] {
            std::fs::write(file, "x").expect("write");
        }
        std::os::unix::fs::symlink(root.join("key"), root.join("link")).expect("link");
        let reads = [
            state.join("settings.json"),
            root.join("key"),
            root.join("link"),
            root.clone(),
        ];

        let granted: Vec<&PathBuf> = declared_reads(&reads, Some(&state)).collect();
        assert_eq!(granted, [&root.join("key")]);
    }
}
