//! Where the AWS credentials that sign a request come from.
//!
//! The `aws` CLI is asked, rather than the credential files being read here. `~/.aws/config` is an
//! INI file describing SSO sessions, assumed roles, credential processes and chains between them,
//! and the tool that already resolves all of that correctly is installed on any machine configured
//! to reach Bedrock. Reimplementing it would mean an INI parser, the OIDC device-authorization flow,
//! and a cache format that is AWS's to change.
//!
//! # The first-use flow
//!
//! An SSO session expires, and the first request after that fails. The remedy is a browser: `aws sso
//! login` opens one, the person approves the session, and it closes. So a failure to resolve
//! credentials is not final here. The login is run once, and the export retried once, which turns
//! an expired session into a pause rather than an error.
//!
//! # What is trusted, and what is not
//!
//! The subprocess is fixed argv: the program is `aws`, the subcommands are constants in this file,
//! and the only value that varies is the profile name, which comes from the user's own settings and
//! arrives as a separate argument rather than inside a string a shell would split. No model output
//! and no workspace content reaches any of it, and there is no shell. Which file `aws` is can be
//! workspace content, since an activated virtualenv puts a directory a stage may write on `PATH`,
//! so the lookup leaves those directories out (see `installed`).
//!
//! What comes back is a credential, and it is treated as one: [`Secret`] keeps it out of a `Debug`
//! render, and nothing logs it. It is not workspace content, so it carries no label; it never enters
//! a turn, and the only thing it is ever used for is computing a signature.

use bravebot_config::{Held, Secret};
use bravebot_sandbox::programs::{Names, Resolved, selectors};
use std::ffi::{OsStr, OsString};
use std::io::BufRead;
use std::process::{Command, Stdio};
use std::sync::mpsc;

/// The program asked for credentials.
///
/// A bare name, looked for on `PATH` like any other command a person runs. An absolute path would
/// be wrong on the several platforms that install it somewhere different.
const AWS: &str = "aws";

/// Where that program is, or nowhere.
///
/// Not left to the operating system's own search of `PATH`: this is a program bravebot starts on its
/// own account, unconfined and with the person's access to `~/.aws`, and an activated virtualenv
/// puts a directory a confined stage may write at the front of `PATH`. A stage given every path the
/// account can write may also replace the `aws` in a Homebrew prefix the account owns. An `aws`
/// written in either place would be the one run. [`bravebot_sandbox::programs::find_on`] leaves
/// those directories out, so a person whose only `aws` is in one has none, as far as this is
/// concerned.
///
/// `None` when there is none, so nothing is started and every caller reports the CLI as not
/// installed. What a platform says on being asked to start a program that is not there is not the
/// same everywhere. The value is the absolute path the lookup returned, never a bare name, so the
/// operating system's own search of `PATH` does not run.
fn installed() -> Option<Resolved> {
    installed_in(&std::env::var_os("PATH").unwrap_or_default())
}

fn installed_in(path: &OsStr) -> Option<Resolved> {
    Resolved::find_on(OsStr::new(AWS), path)
}

/// The variables a program the CLI starts or loads reads to choose code to run, and what each
/// names ([PATH-008](../../../docs/best-practices/paths.md#PATH-008)).
///
/// A value is kept only when it passes [`bravebot_sandbox::programs::may_be_run`], which leaves out
/// every directory a stage may write ([SANDBOX-30](../../../docs/specs/sandboxing.md#SANDBOX-30)).
/// The CLI is started unconfined, so a file a stage wrote and one of these names would run with the
/// person's access.
///
/// - `AWS_CONFIG_FILE` and `AWS_SHARED_CREDENTIALS_FILE` replace `~/.aws/config` and
///   `~/.aws/credentials`. A profile in either can name a `credential_process` command, and a
///   `[plugins]` section in the first loads a Python module from `cli_legacy_plugin_path`.
/// - `BROWSER` is the command `aws sso login` opens the sign-in page with, judged as a list of
///   commands. Python's `webbrowser` runs each entry and, with a display, `xdg-open`, which reads
///   the four `XDG_` directories to choose the handler it runs. Those names and kinds are those of
///   the browser opener (`crates/tui/src/opener.rs`). `XDG_DATA_DIRS` is also in the generic list
///   and is repeated here so this list reads as complete.
/// - `XDG_RUNTIME_DIR` and `DBUS_SESSION_BUS_ADDRESS` are where `gio open`, which `xdg-open` runs
///   under a GNOME session, finds the session bus (`$XDG_RUNTIME_DIR/bus` when the address is not
///   set). A service a stage runs on a socket it can create answers as the bus. They are judged as
///   the opener judges them: the directory as one directory and the address as a
///   [`Names::BusAddress`]. Whether a service on such a socket can make `gio open` run code or
///   choose a handler was not shown ([SANDBOX-30](../../../docs/specs/sandboxing.md#SANDBOX-30)).
/// - `OPENSSL_CONF` is a configuration file of the OpenSSL the CLI bundles, which can load an
///   engine or a provider module, and `OPENSSL_CONF_INCLUDE` is where its `.include` lines are read
///   from. `OPENSSL_ENGINES` and `OPENSSL_MODULES` are where those engines and providers are loaded
///   from.
/// - `HOME` selects `~/.aws/config`, `~/.aws/credentials` and `~/.aws/cli/alias`, in which a
///   `credential_process` or a `!` alias runs a command. It is also where asdf (`~/.asdf`) and pyenv
///   (`~/.pyenv`) look for the installation an `aws` shim runs.
/// - `PAGER` and `MANPAGER` are the commands `aws <command> help` pipes its text through
///   (`MANPAGER` first), judged as a list of commands, so a value with arguments such as
///   `less -R` is removed. `PYTHONWARNINGS` can import a module by name, and
///   `BOTOCORE_EXPERIMENTAL__PLUGINS` is read by botocore 1 for the plug-ins a client loads (no
///   run loaded a module through it); both are options and are removed whatever they hold.
/// - `AWS_DATA_PATH` is a list of directories the CLI reads service models from before it reads its
///   packaged ones. It runs nothing, and a `sso/2019-06-10/endpoint-rule-set-1.json` in one of them
///   chooses the host that receives the SSO bearer token, the account and the role of the
///   credential request, which the unconfined CLI sends with the person's access to
///   `~/.aws/sso/cache`. It is judged entry by entry, as a [`Names::Directories`], so one entry a
///   stage may write removes the whole variable.
///
/// An `aws` that is the frozen executable does not read `PYTHONPATH` or the other `PYTHON*`
/// variables. An `aws` that is a script (pip, Homebrew) does: the generic names cover
/// `PYTHONPATH`, `PYTHONHOME`, `PYTHONUSERBASE` and `PYTHONPYCACHEPREFIX`, and `BASH_ENV`,
/// `SHELLOPTS`, `PS4`, the `BASH_FUNC_` prefix and the pyenv and asdf names cover a shim. The
/// frozen executable runs `AWS_PAGER` and `PAGER` only for output on a terminal, which every start
/// here has piped.
///
/// - `AWS_CA_BUNDLE` and `SSL_CERT_FILE` name a file and `SSL_CERT_DIR` a directory of certificate
///   authorities that the CLI trusts for the HTTPS requests that carry the person's SSO bearer
///   token and signed credentials. They run nothing, and a file a stage wrote there is not an
///   authority the person chose, so each is kept only when it names an existing file, or a
///   directory, outside every directory a stage may write
///   ([PATH-008](../../../docs/best-practices/paths.md#PATH-008)).
///
/// `AWS_WEB_IDENTITY_TOKEN_FILE` names a token the CLI reads and sends, which is not the person's
/// credential, and is not listed.
const CODE_SELECTORS: [(&str, Names); 22] = [
    ("AWS_CONFIG_FILE", Names::File),
    ("AWS_SHARED_CREDENTIALS_FILE", Names::File),
    selectors::BROWSER,
    selectors::OPENSSL_CONF,
    selectors::OPENSSL_CONF_INCLUDE,
    selectors::OPENSSL_ENGINES,
    selectors::OPENSSL_MODULES,
    ("XDG_DATA_HOME", Names::Directory),
    ("XDG_DATA_DIRS", Names::Directories),
    ("XDG_CONFIG_HOME", Names::Directory),
    ("XDG_CONFIG_DIRS", Names::Directories),
    selectors::XDG_RUNTIME_DIR,
    selectors::DBUS_SESSION_BUS_ADDRESS,
    ("HOME", Names::Home),
    ("PAGER", Names::Commands),
    ("MANPAGER", Names::Commands),
    ("PYTHONWARNINGS", Names::Options),
    ("BOTOCORE_EXPERIMENTAL__PLUGINS", Names::Options),
    ("AWS_DATA_PATH", Names::Directories),
    ("AWS_CA_BUNDLE", Names::File),
    ("SSL_CERT_FILE", Names::File),
    ("SSL_CERT_DIR", Names::Directory),
];

/// A command for that program, with this agent's own credentials taken off it.
///
/// Every `aws` this crate starts is built here, because the CLI is a program the agent started and
/// [CRED-14](../../../docs/specs/credential-protection.md#CRED-14) puts what this agent
/// authenticates with out of reach of one. What a person approving a session read was a model
/// request, not a handover of the signing key, and `aws sso login` goes on to open a browser, so
/// the reach of an inherited environment does not stop at the CLI.
///
/// Which names those are is the configuration surface's rather than this file's: a second list
/// written down here would be a list one name out of date the first time the real one changed.
/// This agent's own and no more, rather than the wider set a program somebody asked for is held
/// to: nobody asked for this program, so there is no answer of theirs to apply, and what the
/// machine holds for AWS is what the CLI is being run to resolve. `AWS_PROFILE`, `AWS_REGION` and
/// the rest of the user's environment are exactly what the clause leaves in place.
///
/// The program is a [`Resolved`], which is an absolute path and never a bare name, so the
/// operating system's own search of `PATH` does not choose it.
fn command_for(program: &Resolved) -> Command {
    command_for_with(
        program,
        std::env::vars_os(),
        &bravebot_sandbox::programs::Judge::recorded(),
    )
}

/// [`command_for`] against a given environment and a given judgment of which files are outside the
/// directories a stage may write.
fn command_for_with(
    program: &Resolved,
    held: impl IntoIterator<Item = (OsString, OsString)>,
    outside_stage_writable: &impl bravebot_sandbox::programs::StageWritable,
) -> Command {
    // The names the CLI starts itself (an `env` shebang, a `credential_process` command) search
    // only the entries the lookup above searches (SANDBOX-30). The rest of the environment stays:
    // `AWS_PROFILE`, `AWS_REGION` and the credentials the person keeps there are what the CLI is
    // run to resolve.
    let held: Vec<(OsString, OsString)> = held.into_iter().collect();
    let mut command = bravebot_sandbox::programs::start_against(
        program,
        bravebot_sandbox::programs::Inherits::Without(&bravebot_config::scrub::own_credentials()),
        bravebot_sandbox::programs::SearchPath::Reduced,
        bravebot_sandbox::programs::CodeSelectors::Checked(&CODE_SELECTORS),
        held.iter().cloned(),
        outside_stage_writable,
    );
    // An `aws` that is a script runs `usercustomize.py` from Python's user site, which a stage may
    // be able to write (SANDBOX-30).
    bravebot_sandbox::programs::python_user_site_off_when_writable(
        &mut command,
        &held,
        outside_stage_writable,
    );
    command
}

/// The export, as a command, so what it is handed can be read without running it.
///
/// `None` where the CLI is not installed.
fn export_command(profile: Option<&str>) -> Option<Command> {
    Some(export_command_for(&installed()?, profile))
}

/// [`export_command`] for a program already found.
fn export_command_for(program: &Resolved, profile: Option<&str>) -> Command {
    // `--format process` is the documented, stable shape for exactly this: a program asking another
    // program for credentials. The alternative, `--format env`, returns shell assignments that would
    // have to be parsed as such.
    let mut command = command_for(program);
    command.args(["configure", "export-credentials", "--format", "process"]);
    if let Some(profile) = profile {
        command.args(["--profile", profile]);
    }
    command
}

/// The profile listing, as a command, for the same reason.
///
/// `None` where the CLI is not installed.
fn profiles_command() -> Option<Command> {
    Some(profiles_command_for(&installed()?))
}

/// [`profiles_command`] for a program already found.
fn profiles_command_for(program: &Resolved) -> Command {
    let mut command = command_for(program);
    command.args(["configure", "list-profiles"]);
    command
}

/// The sign-in, as a command, for the same reason.
///
/// `None` where the CLI is not installed.
fn login_command(profile: Option<&str>) -> Option<Command> {
    Some(login_command_for(&installed()?, profile))
}

/// [`login_command`] for a program already found.
fn login_command_for(program: &Resolved, profile: Option<&str>) -> Command {
    let mut command = command_for(program);
    command.args(["sso", "login"]);
    if let Some(profile) = profile {
        command.args(["--profile", profile]);
    }
    command
}

/// Credentials for signing, as the CLI reported them.
pub struct Credentials {
    pub access_key_id: String,
    pub secret_access_key: Secret,
    /// Present for temporary credentials, which is what an SSO or assumed-role session gives.
    pub session_token: Option<Secret>,
    /// Seconds since the epoch at which these stop working, where the CLI said.
    ///
    /// Absent for a long-lived access key, which does not expire, and absent when the field is
    /// there but unreadable: both mean "nothing here says when to ask again".
    pub expires_at: Option<u64>,
}

impl Credentials {
    /// What would end these, which is what CRED-25 asks a held credential to record.
    ///
    /// The session token decides, not the expiry. `expires_at` is absent for a long-lived key and
    /// absent again where the CLI stated a date this could not read, so a rule written over it
    /// would report an unreadable session credential as a key in a file and answer a leak of one
    /// with `aws iam delete-access-key`, for a key that does not exist. A session token is present
    /// only for a credential STS issued, which is exactly the distinction being drawn.
    ///
    /// Which arrangement, and not which tier. Both stand at Held, and
    /// [`Held::tier`](bravebot_config::Held::tier) is what says so: the export
    /// above renews a session without asking anybody, and nothing here reads the profile chain
    /// that would say how long it can keep doing that, so a tier read off the session token
    /// would report a value this agent renews unaided as a bounded one. CRED-9.
    ///
    /// `'static` because neither arm names a host: the lifetime on [`Held`] is for the gateway
    /// arrangement, whose record borrows the endpoint the block stated.
    pub fn held(&self) -> Held<'static> {
        match self.session_token {
            Some(_) => Held::AwsSession,
            None => Held::AwsAccessKey,
        }
    }
}

/// Redacting rather than derived: two of these three fields are live credentials, and printing a
/// request while working out why a signature was rejected is the obvious first move.
impl std::fmt::Debug for Credentials {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Credentials")
            .field("access_key_id", &"<redacted>")
            .field("secret_access_key", &self.secret_access_key)
            .field("session_token", &self.session_token)
            .finish()
    }
}

#[derive(Debug)]
pub enum CredentialError {
    /// The `aws` CLI is not installed, or not on `PATH`.
    ///
    /// Separate from a failed run because the remedy is different and the message has to say so:
    /// no amount of signing in fixes a missing program.
    NotInstalled,
    /// The CLI ran and refused, after a login attempt if one was possible.
    Refused { detail: String },
    /// The settings name a profile the CLI does not have.
    ///
    /// Separate from a refusal because no sign-in fixes it: `aws sso login` against a profile that
    /// is not configured fails for the same reason the export did, so attempting one spends a
    /// browser on a certainty and replaces the diagnosis with "the sign-in did not complete".
    NoSuchProfile {
        profile: String,
        /// What the CLI does list, so the message can name the alternatives rather than leave
        /// somebody to go and look.
        available: Vec<String>,
    },
    /// The CLI answered with something that was not a set of credentials.
    Undecodable { detail: String },
}

impl std::fmt::Display for CredentialError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotInstalled => f.write_str(
                "the AWS CLI is not installed, and Bedrock credentials come from it. Install it, or \
                 unset BRAVEBOT_USE_BEDROCK to use the Brave backend",
            ),
            Self::Refused { detail } => write!(
                f,
                "AWS credentials could not be resolved: {detail}. Run `aws sso login` and try again"
            ),
            Self::NoSuchProfile { profile, available } if available.is_empty() => write!(
                f,
                "there is no AWS profile named {profile}, and this machine has none configured at \
                 all. Run `aws configure sso` to add one, or unset BRAVEBOT_USE_BEDROCK to use the \
                 Brave backend"
            ),
            Self::NoSuchProfile { profile, available } => write!(
                f,
                "there is no AWS profile named {profile}. This machine has {}. Name one of those, \
                 or unset BRAVEBOT_USE_BEDROCK to use the Brave backend",
                available.join(", ")
            ),
            Self::Undecodable { detail } => write!(f, "unexpected credentials from the AWS CLI: {detail}"),
        }
    }
}

impl std::error::Error for CredentialError {}

/// Resolve credentials for a profile, signing in first if the session has expired.
///
/// The fallback is a last resort rather than the way a person is meant to sign in: what the sign-in
/// prints goes nowhere, because by the time this runs the caller is usually a worker thread with
/// nothing to draw on. Callers that can ask beforehand call [`sign_in_if_needed`], which reports
/// those lines to somebody, and reach here with nothing left to fix.
pub fn resolve(profile: Option<&str>) -> Result<Credentials, CredentialError> {
    resolve_with(known_good(), profile, export, |profile| {
        login(profile, |_| {})
    })
}

/// [`resolve`] for a caller that shows the sign-in itself (BACKEND-83): a refused export drops the
/// kept answer and is reported, and no browser opens here. A profile the machine
/// does not have is still named as one, since no sign-in mends it.
pub fn resolve_without_signing_in(profile: Option<&str>) -> Result<Credentials, CredentialError> {
    resolve_with(known_good(), profile, export, |profile| {
        Err(unsigned(profile, profiles()))
    })
}

/// What [`resolve_without_signing_in`] answers in place of a sign-in. [`resolve_with`] reports the
/// export's own refusal for anything but an unknown profile, so the detail here is never read.
fn unsigned(profile: Option<&str>, known: Option<Vec<String>>) -> CredentialError {
    absent_from(profile, known).unwrap_or(CredentialError::Refused {
        detail: String::new(),
    })
}

/// [`resolve`] with the kept answers and the two commands passed in, so the order of what it does
/// can be tested without an AWS CLI.
fn resolve_with(
    known: &KnownGood,
    profile: Option<&str>,
    export: impl Fn(Option<&str>) -> Result<Credentials, CredentialError>,
    login: impl FnOnce(Option<&str>) -> Result<(), CredentialError>,
) -> Result<Credentials, CredentialError> {
    match export(profile) {
        Ok(credentials) => Ok(credentials),
        // The common cause of a failed export is a session that has expired, and the remedy is a
        // browser. Attempted once: a second login would open a second window for whatever the first
        // one failed to fix.
        Err(CredentialError::Refused { detail }) => {
            // Whatever a cached answer said about this session, an export has just proved it wrong.
            // Forgotten here so the next check before a turn asks the CLI rather than repeating the
            // stale yes, which is what puts the sign-in back in front of the person: the login
            // below reports to nobody.
            known.forget(profile);
            login(profile).map_err(|failure| match failure {
                // The whole diagnosis, and it must not be replaced by the export's account of the
                // same thing or by a sign-in that never had a chance.
                absent @ CredentialError::NoSuchProfile { .. } => absent,
                _ => CredentialError::Refused { detail },
            })?;
            export(profile)
        }
        Err(other) => Err(other),
    }
}

/// Whether a session is already good, without touching a browser or a terminal.
///
/// For a caller deciding whether it is about to need one. Any failure reads as "a sign-in would
/// help", because the alternative is inspecting the CLI's wording to tell an expired session from a
/// misconfigured profile, and being wrong that way costs a sign-in that explains itself while being
/// wrong the other way leaves somebody staring at a stalled turn.
///
/// Answered from the last successful export while that credential is still good for long enough to
/// sign what follows, because the CLI takes most of a second to run and a caller asks this before
/// every turn: paid on each one it is a visible pause between pressing Enter and seeing the line
/// land. Only a good answer is kept, so a session needing a sign-in is never told it has one.
pub fn is_signed_in(profile: Option<&str>) -> bool {
    checked(profile).is_ok()
}

/// [`is_signed_in`] with the reason a session is not good, for a report rather than a turn.
///
/// A report has to tell the cases apart, because signing in fixes only one of them: a missing CLI
/// or a profile the CLI does not have fails the sign-in the same way the export failed. The profile
/// list is asked only after a refusal, so a good session still costs one export or none.
pub fn session(profile: Option<&str>) -> Result<(), CredentialError> {
    checked(profile).map_err(|failure| match failure {
        CredentialError::Refused { .. } => absent_from(profile, profiles()).unwrap_or(failure),
        other => other,
    })
}

/// [`session`] asked of the CLI now, dropping any kept answer first: for a server that outlives a
/// sign-out made outside it, which a report from a new process would see.
pub fn session_now(profile: Option<&str>) -> Result<(), CredentialError> {
    known_good().forget(profile);
    session(profile)
}

/// One export, or none while a kept answer holds, and the good answer kept.
fn checked(profile: Option<&str>) -> Result<(), CredentialError> {
    if known_good().holds(profile, now()) {
        return Ok(());
    }
    let credentials = export(profile)?;
    known_good().keep(profile, credentials.expires_at);
    Ok(())
}

/// The sessions an export has already shown to be good, and until when.
///
/// Per profile, because a session is signed in to one and not another, and a single slot would have
/// one profile's answer stand for the next one asked about.
#[derive(Default)]
struct KnownGood(std::sync::Mutex<std::collections::HashMap<Option<String>, u64>>);

impl KnownGood {
    /// Whether this profile was shown to be good and has not run out.
    ///
    /// A poisoned lock reads as "nothing is known", which costs a CLI run rather than trusting a
    /// map another thread was part way through.
    fn holds(&self, profile: Option<&str>, now: u64) -> bool {
        let Ok(known) = self.0.lock() else {
            return false;
        };
        known
            .get(&profile.map(str::to_string))
            .is_some_and(|&until| now < until)
    }

    /// Keep a good export, so the next caller need not run the CLI to hear the same thing.
    ///
    /// An export that did not say when it expires is not kept at all, and is re-asked every time.
    /// That is the long-lived-key case, where the CLI answers from a file rather than a network, so
    /// it is the cheap one, and a lifetime invented for it would be a guess with nothing behind it.
    fn keep(&self, profile: Option<&str>, expires_at: Option<u64>) {
        let Some(expires_at) = expires_at else { return };
        if let Ok(mut known) = self.0.lock() {
            // Held back from the stated expiry, because this decides whether to sign in before a
            // turn that then has to run: told yes in the credential's last second, the request that
            // follows is signed with one that has expired by the time it arrives.
            known.insert(
                profile.map(str::to_string),
                expires_at.saturating_sub(MARGIN),
            );
        }
    }

    /// Drop what was kept for a profile, because it has since been shown to be wrong.
    ///
    /// A credential can stop working before the expiry it stated: revoked, a session ended
    /// elsewhere, a role that no longer grants what it did. Without this the kept answer goes on
    /// saying the session is good until that expiry passes, so the check before each turn never
    /// asks again and the sign-in a person can see never runs.
    fn forget(&self, profile: Option<&str>) {
        if let Ok(mut known) = self.0.lock() {
            known.remove(&profile.map(str::to_string));
        }
    }
}

/// How long before a stated expiry a credential stops counting as usable.
///
/// Long enough for the turn that follows the check to be signed and sent.
const MARGIN: u64 = 300;

fn known_good() -> &'static KnownGood {
    static KNOWN: std::sync::OnceLock<KnownGood> = std::sync::OnceLock::new();
    KNOWN.get_or_init(KnownGood::default)
}

/// Seconds since the Unix epoch.
fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|since| since.as_secs())
        .unwrap_or(0)
}

/// Sign in for a profile, if that is what is missing, reporting what the sign-in says.
///
/// Separated from [`resolve`] so an interface can do the interactive part at a moment of its own
/// choosing, and put the URL and the code where a person is already looking. `say` is called per
/// line as the CLI writes it, while the command is still waiting: that is the whole of the flow, so
/// a caller that discards them leaves somebody with a browser open and no code to type into it.
///
/// Quiet when the session is already good: `say` is never called and no browser opens, so this is
/// safe to call before every turn.
pub fn sign_in_if_needed(
    profile: Option<&str>,
    say: impl FnMut(String),
) -> Result<(), CredentialError> {
    if is_signed_in(profile) {
        return Ok(());
    }
    login(profile, say)
}

/// A way to end a sign-in started by [`sign_in_if_needed_until`] from another thread.
///
/// Holds the CLI's process while it runs, so [`Stop::stop`] ends it at once and nothing is
/// signalled by number once it has been waited for, when the number may belong to another program.
#[derive(Default)]
pub struct Stop {
    state: std::sync::Mutex<Stopping>,
}

#[derive(Default)]
struct Stopping {
    stopped: bool,
    child: Option<std::process::Child>,
}

impl Stop {
    pub fn new() -> Self {
        Self::default()
    }

    /// End the sign-in. The CLI is killed now, and one not started yet never starts.
    pub fn stop(&self) {
        let mut state = self.lock();
        state.stopped = true;
        if let Some(child) = state.child.as_mut() {
            kill(child);
        }
    }

    pub fn stopped(&self) -> bool {
        self.lock().stopped
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Stopping> {
        self.state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

/// The CLI and every program in the group it leads. A browser the CLI opens is started in a session
/// of its own by Python's `webbrowser`, so it is not in the group and stays open.
fn kill(child: &mut std::process::Child) {
    #[cfg(unix)]
    if let Some(group) = rustix::process::Pid::from_raw(child.id().cast_signed()) {
        rustix::process::kill_process_group(group, rustix::process::Signal::KILL)
            .unwrap_or_default();
    }
    child.kill().unwrap_or_default();
}

/// How a sign-in [`sign_in_if_needed_until`] ran did not end signed in.
#[derive(Debug)]
pub enum Stopped {
    /// [`Stop::stop`] was called before the CLI finished.
    Cancelled,
    Failed(CredentialError),
}

/// [`sign_in_if_needed`], for a caller that may end it before the person has finished in the
/// browser: a window, which has no Ctrl-C for the program it started.
///
/// The CLI leads a process group of its own, so the worker the installed CLI forks goes with it on
/// a stop. A CLI that finished signed in before the stop reached it is reported signed in, since it
/// is.
pub fn sign_in_if_needed_until(
    profile: Option<&str>,
    say: impl FnMut(String),
    stop: &Stop,
) -> Result<(), Stopped> {
    if is_signed_in(profile) {
        return Ok(());
    }
    if let Some(absent) = absent_from(profile, profiles()) {
        return Err(Stopped::Failed(absent));
    }
    let Some(command) = login_command(profile) else {
        return Err(Stopped::Failed(CredentialError::NotInstalled));
    };
    login_until(command, say, stop)
}

fn login_until(
    mut command: Command,
    mut say: impl FnMut(String),
    stop: &Stop,
) -> Result<(), Stopped> {
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut command, 0);

    let mut state = stop.lock();
    if state.stopped {
        return Err(Stopped::Cancelled);
    }
    let mut child = start_piped(&mut command)
        .map_err(|e| started_badly(&e))
        .map_err(Stopped::Failed)?;
    let arriving = read_lines_of(&mut child);
    state.child = Some(child);
    drop(state);

    // Not until the streams close, as `login` waits: a program the CLI started may hold them open
    // after it has gone, and a stop has to end the wait without them.
    let status = loop {
        match arriving.recv_timeout(std::time::Duration::from_millis(100)) {
            Ok(line) => {
                say(line);
                continue;
            }
            Err(mpsc::RecvTimeoutError::Timeout | mpsc::RecvTimeoutError::Disconnected) => {}
        }
        let mut state = stop.lock();
        let Some(child) = state.child.as_mut() else {
            return Err(Stopped::Cancelled);
        };
        match child.try_wait() {
            Ok(Some(status)) => {
                state.child = None;
                break status;
            }
            Ok(None) => {}
            Err(e) => {
                kill(child);
                child.wait().ok();
                state.child = None;
                return Err(Stopped::Failed(CredentialError::Refused {
                    detail: e.to_string(),
                }));
            }
        }
    };
    // The readers may not have passed on the last lines yet; a program still holding the streams
    // open is waited for no longer than this.
    let drained = std::time::Instant::now() + std::time::Duration::from_millis(500);
    while let Ok(line) =
        arriving.recv_timeout(drained.saturating_duration_since(std::time::Instant::now()))
    {
        say(line);
    }

    if status.success() {
        Ok(())
    } else if stop.stopped() {
        Err(Stopped::Cancelled)
    } else {
        Err(Stopped::Failed(CredentialError::Refused {
            detail: "the sign-in did not complete".to_string(),
        }))
    }
}

fn started_badly(e: &std::io::Error) -> CredentialError {
    match e.kind() {
        std::io::ErrorKind::NotFound => CredentialError::NotInstalled,
        _ => CredentialError::Refused {
            detail: e.to_string(),
        },
    }
}

/// Both of the child's output streams, drained on a thread apiece and merged over one channel, so
/// neither blocks against a pipe nobody is reading and the lines arrive in the order they were
/// written. The channel closes once both streams have.
fn read_lines_of(child: &mut std::process::Child) -> mpsc::Receiver<String> {
    let (lines, arriving) = mpsc::channel::<String>();
    for stream in [
        child.stdout.take().map(Reading::Out),
        child.stderr.take().map(Reading::Err),
    ]
    .into_iter()
    .flatten()
    {
        let lines = lines.clone();
        std::thread::spawn(move || stream.read_lines_into(&lines));
    }
    arriving
}

/// Start `command` with no input and both output streams piped, under the spawn gate. The wait for
/// the program to finish belongs to the caller and is taken outside the gate, so a slow CLI holds up
/// no other start.
fn start_piped(command: &mut Command) -> std::io::Result<std::process::Child> {
    bravebot_sandbox::process::starting_a_program(|| {
        command
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
    })
}

/// Run `command` to its end and collect what it printed, as `Command::output` does. It sets the
/// standard streams the way `output` does by default and replaces any set before, which is harmless
/// while `export_command` and `profiles_command` set none.
fn output_of(command: &mut Command) -> std::io::Result<std::process::Output> {
    start_piped(command)?.wait_with_output()
}

/// Ask the CLI for credentials, without trying to fix anything.
fn export(profile: Option<&str>) -> Result<Credentials, CredentialError> {
    let Some(mut command) = export_command(profile) else {
        return Err(CredentialError::NotInstalled);
    };
    let mut output = output_of(&mut command).map_err(|e| match e.kind() {
        std::io::ErrorKind::NotFound => CredentialError::NotInstalled,
        _ => CredentialError::Refused {
            detail: e.to_string(),
        },
    })?;

    if !output.status.success() {
        // A CLI that printed a credential and then failed printed it all the same, and `decode`,
        // which is where the clearing otherwise happens, is not reached on this path.
        bravebot_config::scrub_bytes(&mut output.stdout);
        return Err(CredentialError::Refused {
            detail: first_line(&output.stderr),
        });
    }

    decode(&mut output.stdout)
}

/// The profiles the CLI is configured with, or `None` where it could not say.
///
/// A list rather than a reading of the error text an export failed with. The wording of that text
/// is the CLI's to change and telling a missing profile from an expired session by it would be
/// guessing; this asks the question directly and gets a name per line.
///
/// Run only after something has already failed, so the check before every turn still costs one
/// export and no more.
fn profiles() -> Option<Vec<String>> {
    let output = output_of(&mut profiles_command()?).ok()?;
    if !output.status.success() {
        return None;
    }
    Some(
        String::from_utf8_lossy(&output.stdout)
            .lines()
            .map(|line| line.trim().to_string())
            .filter(|line| !line.is_empty())
            .collect(),
    )
}

/// The error for a profile the CLI does not list, or `None` where there is nothing to say.
///
/// Nothing to say covers three cases, and all of them mean the sign-in should go ahead: no profile
/// was named, so the default chain applies and no list describes it; the CLI could not be asked,
/// which is not the same as an answer; and the profile is there, which is the ordinary case of an
/// expired session.
///
/// Separated from the two subprocesses so the rule is testable without either.
fn absent_from(profile: Option<&str>, known: Option<Vec<String>>) -> Option<CredentialError> {
    let named = profile?;
    let known = known?;
    if known.iter().any(|it| it == named) {
        return None;
    }
    Some(CredentialError::NoSuchProfile {
        profile: named.to_string(),
        available: known,
    })
}

/// Open a browser and wait for the person to approve the session, reporting what the CLI says.
///
/// `say` is called once per line as it arrives, because those lines are the sign-in: a URL and a
/// confirmation code, printed while the command waits for them to be used. Output is piped rather
/// than inherited so a caller drawing its own display can put them where a person is already
/// looking, instead of underneath it. The CLI flushes them immediately when piped, which is what
/// makes that safe: buffered until exit, a code would arrive after it had stopped being useful.
///
/// The browser is still opened. `--no-browser` would suppress the one step that needs no typing at
/// all, and the URL is printed either way for a machine that cannot open one.
///
/// Nothing here is labelled. The lines are a program's own prompt to the person at the keyboard, not
/// workspace content and not model output, and they reach a screen rather than a planner.
fn login(profile: Option<&str>, mut say: impl FnMut(String)) -> Result<(), CredentialError> {
    if let Some(absent) = absent_from(profile, profiles()) {
        return Err(absent);
    }

    let Some(mut command) = login_command(profile) else {
        return Err(CredentialError::NotInstalled);
    };
    // Both output streams are piped, because which one carries the code is the CLI's business and a
    // person who cannot see it is stuck either way. Nothing is typed at this: the code goes into a
    // browser, and the terminal belongs to whoever called, so a program left able to read stdin
    // would fight for the keys.
    let mut child = start_piped(&mut command).map_err(|e| started_badly(&e))?;

    // Every line is passed on as it arrives. The loop ends when both readers have finished, which
    // is when the command has closed its streams.
    for line in read_lines_of(&mut child) {
        say(line);
    }

    let status = child.wait().map_err(|e| CredentialError::Refused {
        detail: e.to_string(),
    })?;

    if status.success() {
        Ok(())
    } else {
        Err(CredentialError::Refused {
            detail: "the sign-in did not complete".to_string(),
        })
    }
}

/// One of the child's two streams, so both can be read by the same code.
enum Reading {
    Out(std::process::ChildStdout),
    Err(std::process::ChildStderr),
}

impl Reading {
    /// Send every line this stream produces, dropping a trailing newline.
    ///
    /// Lines rather than chunks, because a caller is putting them into a transcript one entry at a
    /// time and a chunk boundary is not a place a person would break a sentence.
    fn read_lines_into(self, lines: &mpsc::Sender<String>) {
        let reader: Box<dyn std::io::Read> = match self {
            Self::Out(stream) => Box::new(stream),
            Self::Err(stream) => Box::new(stream),
        };
        for line in std::io::BufReader::new(reader).lines() {
            // A stream that stopped mid-line is a command that has finished or died, and either way
            // there is nothing further to report from it.
            let Ok(line) = line else { return };
            if lines.send(line).is_err() {
                return;
            }
        }
    }
}

/// The reply, parsed, holding the copy of the credential the parse made.
///
/// The parse puts the secret access key and the session token into `String`s of its own, which
/// the caller never sees and so cannot clear. Held behind this so that every way out of a read
/// clears them, which is what [CRED-23](../../../docs/specs/credential-protection.md#CRED-23)
/// asks of a buffer this program owns a credential in.
struct Parsed(serde_json::Value);

impl Parsed {
    /// What the CLI stated for a name, or `None` where it stated nothing usable.
    ///
    /// An empty string counts as nothing said, which is what makes half an answer a refusal here
    /// rather than a signature the service rejects a long way from the cause.
    fn field(&self, name: &str) -> Option<String> {
        self.0
            .get(name)
            .and_then(serde_json::Value::as_str)
            .map(str::to_string)
            .filter(|found| !found.is_empty())
    }

    /// Overwrite every value the parse made, in place.
    ///
    /// Assigning `Value::Null` over the credential is the mistake available here: it drops the
    /// string, which is the thing that leaves the bytes where the allocator can hand them on.
    fn scrub(&mut self) {
        bravebot_config::scrub_value(&mut self.0);
    }
}

impl Drop for Parsed {
    fn drop(&mut self) {
        self.scrub();
    }
}

/// Read the credential JSON the CLI's process format emits.
///
/// The bytes are cleared as this is answered for, whatever it answered. They are the CLI's reply
/// and hold a live session credential in plain text, and a reply this could not read holds it
/// just as a good one does, so the clearing cannot sit on the success path.
pub fn decode(bytes: &mut [u8]) -> Result<Credentials, CredentialError> {
    let parsed = serde_json::from_slice(&*bytes).map(Parsed);
    bravebot_config::scrub_bytes(bytes);
    let parsed = parsed.map_err(|e| CredentialError::Undecodable {
        detail: e.to_string(),
    })?;

    // Into a `Secret` as it is read rather than at the end: the refusal below drops whatever was
    // read before it, and a plain `String` dropped there is the credential handed back intact.
    let (Some(access_key_id), Some(secret_access_key)) = (
        parsed.field("AccessKeyId"),
        parsed.field("SecretAccessKey").map(Secret::new),
    ) else {
        // Deliberately does not quote the body: on the success path it holds a live secret, and an
        // error message is the most likely thing to be pasted somewhere public.
        return Err(CredentialError::Undecodable {
            detail: "no access key in the response".to_string(),
        });
    };

    Ok(Credentials {
        access_key_id,
        secret_access_key,
        session_token: parsed.field("SessionToken").map(Secret::new),
        expires_at: parsed
            .field("Expiration")
            .as_deref()
            .and_then(expiry_seconds),
    })
}

/// The epoch seconds in an `Expiration`, or `None` if it is not an RFC 3339 time.
///
/// The CLI emits RFC 3339 in UTC, read by [`bravebot_config::time::rfc3339`], which applies a zone
/// offset where one is written and refuses a value with no zone or with text after it. An
/// unparsable value is not an error anywhere: it means a caller re-asks the CLI rather than
/// trusting a date it could not read.
fn expiry_seconds(text: &str) -> Option<u64> {
    bravebot_config::time::rfc3339(text).and_then(|(seconds, _)| u64::try_from(seconds).ok())
}

/// The first line of a program's stderr, bounded.
///
/// One line because the CLI's failures start with the useful sentence and continue with a stack of
/// context, and bounded because this ends up in a message on someone's screen.
fn first_line(stderr: &[u8]) -> String {
    let text = String::from_utf8_lossy(stderr);
    let line = text
        .lines()
        .find(|line| !line.trim().is_empty())
        .unwrap_or("the AWS CLI gave no reason");
    line.chars().take(200).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::{Path, PathBuf};

    /// SANDBOX-30. On Windows the AWS CLI start stops the search of the current directory for the
    /// bare name of a `credential_process`, and does not run in a directory a stage may write. The
    /// regression it rejects: a start that changes `PATH` only, which finds a program a stage
    /// planted in the process's current directory before any `PATH` entry.
    #[cfg(windows)]
    #[test]
    fn the_aws_cli_start_on_windows_leaves_the_current_directory_out_of_the_search() {
        let command = command_for_with(
            &aws_at(r"C:\tools\aws.exe"),
            std::iter::empty(),
            &|_: &Path| true,
        );
        assert!(
            command.get_envs().any(|(name, value)| {
                name == OsStr::new("NoDefaultCurrentDirectoryInExePath")
                    && value == Some(OsStr::new("1"))
            }),
            "the current directory is still searched"
        );
        assert_eq!(command.get_current_dir(), Some(Path::new(r"C:\")));
    }

    /// SANDBOX-30. The AWS CLI start runs in the root of the filesystem whatever program it starts,
    /// so a version manager does not read a `.tool-versions` or `mise.toml` in a directory a stage
    /// may write. The regression it rejects: the root taken only for a recognised asdf or pyenv
    /// shim, which leaves an ordinary `aws` and a mise shim, which the recogniser does not know, in
    /// the directory the process runs in. The paths are an ordinary install, the asdf shim and the
    /// mise shim, so a start that takes the root for the shim the recogniser knows still fails on
    /// the other two.
    #[cfg(unix)]
    #[test]
    fn the_aws_cli_start_runs_in_the_filesystem_root_whether_or_not_it_is_a_shim() {
        for program in [
            "/usr/local/bin/aws",
            "/home/person/.asdf/shims/aws",
            "/home/person/.local/share/mise/shims/aws",
        ] {
            let command = command_for_with(
                &aws_at(program),
                [(OsString::from("HOME"), OsString::from("/home/person"))],
                &|_: &Path| true,
            );
            assert_eq!(
                command.get_current_dir(),
                Some(Path::new("/")),
                "{program} was started in {:?}",
                command.get_current_dir()
            );
        }
    }

    /// The program at an absolute path, as a lookup that found it would give it.
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn aws_at(path: impl Into<PathBuf>) -> Resolved {
        Resolved::found_earlier(path).expect("an absolute path")
    }

    /// A reply in a buffer of its own, since reading one clears the bytes it was read from.
    fn reply(body: &[u8]) -> Vec<u8> {
        body.to_vec()
    }

    /// What a command was told to unset, which is how `env_remove` reads back: a name a child will
    /// not be handed is present here with no value, and one left alone is absent altogether.
    fn withheld_from(command: &Command) -> Vec<String> {
        command
            .get_envs()
            .filter(|(_, value)| value.is_none())
            .map(|(name, _)| name.to_string_lossy().into_owned())
            .collect()
    }

    /// Every `aws` this crate starts, not only the export. The weakness this closes is that a
    /// person approving a model request approved a request, and a credential travelling in the
    /// environment of the CLI that signs it was handed over without having been seen; `aws sso
    /// login` then opens a browser, so the environment does not stop at a program AWS wrote.
    ///
    /// Against what the configuration surface says rather than against a list spelled again here:
    /// a copy is what stops agreeing with the original the first time either is edited, and the
    /// comparison holds on a machine that has switched the withholding off, where handing the
    /// credential over is what was asked for.
    ///
    /// The set is read from the start in an environment holding no variable that selects code, so
    /// what the SANDBOX-30 check takes off for this process, such as an `LD_LIBRARY_PATH` it was
    /// started with, is not read as a credential. Each command is then held to that start as this
    /// process's environment makes it, so none of them is started another way.
    #[test]
    fn this_agents_own_credentials_reach_none_of_the_aws_cli_this_crate_starts() {
        let mut expected = bravebot_config::scrub::own_credentials();
        expected.sort();
        let mut withheld = withheld_from(&command_for_with(
            &aws_at("/usr/bin/aws"),
            std::iter::empty(),
            &|_: &Path| true,
        ));
        withheld.sort();
        assert_eq!(
            withheld, expected,
            "the start was handed a different set from the one the configuration names"
        );

        let program = aws_at("/usr/bin/aws");
        let mut started = withheld_from(&command_for(&program));
        started.sort();
        assert!(
            expected.iter().all(|name| started.contains(name)),
            "the start in this environment was handed a credential: {started:?}"
        );
        for (what, command) in [
            ("the export", export_command_for(&program, None)),
            (
                "the export for a profile",
                export_command_for(&program, Some("work")),
            ),
            ("the profile listing", profiles_command_for(&program)),
            ("the sign-in", login_command_for(&program, None)),
            (
                "the sign-in for a profile",
                login_command_for(&program, Some("work")),
            ),
        ] {
            let mut withheld = withheld_from(&command);
            withheld.sort();
            assert_eq!(withheld, started, "{what} was not started as every aws is");
        }
    }

    /// Every start of the CLI, whether its output is collected or its lines are streamed as they
    /// arrive, is taken under the spawn gate, so it cannot overlap the creation of a control channel.
    #[cfg(unix)]
    #[test]
    fn a_start_of_the_cli_waits_for_a_channel_being_created() {
        bravebot_sandbox::process::start_waits_at_the_gate(|| {
            let mut command = Command::new("/bin/sh");
            command.args(["-c", "true"]);
            let output = output_of(&mut command).expect("the program runs");
            assert!(output.status.success());
        });
    }

    /// A directory outside the temp directory that starts empty, because one under it is a
    /// directory a stage may write and the lookup would leave it out for that reason alone.
    fn fresh_directory(name: &str) -> PathBuf {
        let directory = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/test-scratch")
            .join(name);
        let _ = std::fs::remove_dir_all(&directory);
        std::fs::create_dir_all(&directory).unwrap();
        directory.canonicalize().unwrap()
    }

    fn executable_aws(directory: &Path) -> PathBuf {
        let file = directory.join(if cfg!(windows) { "aws.exe" } else { "aws" });
        std::fs::write(&file, "").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        file
    }

    /// Whether the AWS start takes `name` off, when the person's environment holds `name` set to
    /// `value` and only a path under `/safe` is outside the directories a stage may write.
    fn withheld_value(name: &str, value: &str) -> bool {
        withheld_bytes(name, OsStr::new(value))
    }

    /// [`withheld_value`] for a value that need not be text.
    fn withheld_bytes(name: &str, value: &OsStr) -> bool {
        let command = command_for_with(
            &aws_at("/usr/bin/aws"),
            [(OsString::from(name), value.to_os_string())],
            &|path: &Path| path.starts_with("/safe"),
        );
        command
            .get_envs()
            .any(|(set, now)| set == OsStr::new(name) && now.is_none())
    }

    /// SANDBOX-30. `aws sso login` opens a browser with Python's `webbrowser`, which runs each entry
    /// of `BROWSER`, and `xdg-open` reads the `XDG_` directories to choose the handler it runs. The
    /// regression it rejects: the AWS start left as `Checked(&[])`, so a value a stage wrote is run
    /// by the sign-in.
    #[test]
    fn the_aws_start_removes_a_browser_or_xdg_directory_that_names_a_file_a_stage_may_write() {
        assert!(withheld_value("BROWSER", "/stage/browser.sh %s"));
        assert!(withheld_value(
            "BROWSER",
            "/safe/bin/firefox:/stage/browser.sh"
        ));
        assert!(withheld_value("BROWSER", "firefox --new-window %s"));
        assert!(!withheld_value("BROWSER", "firefox"));
        assert!(!withheld_value("BROWSER", "/safe/bin/firefox %s"));

        assert!(withheld_value("XDG_DATA_HOME", "/stage/share"));
        assert!(!withheld_value("XDG_DATA_HOME", "/safe/share"));
        assert!(withheld_value("XDG_DATA_DIRS", "/safe/share:/stage/share"));
        assert!(!withheld_value("XDG_DATA_DIRS", "/safe/share"));
        assert!(withheld_value("XDG_CONFIG_HOME", "/stage/config"));
        assert!(!withheld_value("XDG_CONFIG_HOME", "/safe/config"));
        assert!(withheld_value("XDG_CONFIG_DIRS", "/safe/etc:/stage/etc"));
        assert!(!withheld_value("XDG_CONFIG_DIRS", "/safe/etc/xdg"));
    }

    /// A variable the sign-in reads that selects no code is left as the person set it. `HOME` is
    /// not here: it is in the list and is kept only for a directory outside every stage's.
    #[test]
    fn the_aws_start_keeps_the_variables_a_sign_in_is_run_to_read() {
        for name in ["AWS_PROFILE", "AWS_REGION", "DISPLAY", "WAYLAND_DISPLAY"] {
            assert!(
                !withheld_value(name, "/stage/anything"),
                "{name} was removed"
            );
        }
    }

    /// SANDBOX-30, `gio open` under `aws sso login`: the session bus it connects to. The
    /// regressions it rejects: neither name in the AWS list (a start that keeps both whatever they
    /// hold), a name removed whatever it holds, which takes the person's own bus from
    /// the sign-in, and `DBUS_SESSION_BUS_ADDRESS` judged as a path, which no address is.
    #[test]
    fn the_aws_start_removes_a_runtime_directory_or_bus_address_that_leads_to_a_socket_a_stage_may_write()
     {
        assert!(withheld_value("XDG_RUNTIME_DIR", "/stage/run"));
        assert!(withheld_value("XDG_RUNTIME_DIR", "run"));
        assert!(!withheld_value("XDG_RUNTIME_DIR", "/safe/run"));

        assert!(withheld_value(
            "DBUS_SESSION_BUS_ADDRESS",
            "unix:path=/stage/run/bus"
        ));
        assert!(withheld_value(
            "DBUS_SESSION_BUS_ADDRESS",
            "unix:path=/safe/run/bus;unix:path=/stage/run/bus"
        ));
        assert!(withheld_value(
            "DBUS_SESSION_BUS_ADDRESS",
            "unix:abstract=/tmp/dbus-x"
        ));
        assert!(!withheld_value(
            "DBUS_SESSION_BUS_ADDRESS",
            "unix:path=/safe/run/bus"
        ));
        assert!(!withheld_value(
            "DBUS_SESSION_BUS_ADDRESS",
            "unix:runtime=yes"
        ));
    }

    /// A runtime directory or bus address that is not text is judged as the bytes it is. The
    /// regressions it rejects: `unix:path=/safe/run/bus` followed by a byte that is not UTF-8 read
    /// as the path under `/safe` and kept, `/stage/run\xff` read as a path outside `/stage`, and a
    /// value judged by its lossy rendering: the only path judged outside is the one spelled with
    /// `U+FFFD`, which the bytes `\xff` render as but are not.
    #[cfg(unix)]
    #[test]
    fn an_aws_runtime_directory_or_bus_address_that_is_not_text_is_judged_by_its_bytes() {
        use std::os::unix::ffi::OsStrExt;

        assert!(withheld_bytes(
            "DBUS_SESSION_BUS_ADDRESS",
            OsStr::from_bytes(b"unix:path=/safe/run/bus\xff")
        ));
        assert!(withheld_bytes(
            "XDG_RUNTIME_DIR",
            OsStr::from_bytes(b"/stage/run\xff")
        ));

        let only_the_lookalike = |path: &Path| {
            path == Path::new("/safe/run\u{FFFD}") || path == Path::new("/safe/run/bus\u{FFFD}")
        };
        let withheld_where_only_the_lookalike_is_outside = |name: &str, value: &OsStr| {
            command_for_with(
                &aws_at("/usr/bin/aws"),
                [(OsString::from(name), value.to_os_string())],
                &only_the_lookalike,
            )
            .get_envs()
            .any(|(set, now)| set == OsStr::new(name) && now.is_none())
        };
        for (name, bytes, text) in [
            (
                "XDG_RUNTIME_DIR",
                &b"/safe/run\xff"[..],
                "/safe/run\u{FFFD}",
            ),
            (
                "DBUS_SESSION_BUS_ADDRESS",
                &b"unix:path=/safe/run/bus\xff"[..],
                "unix:path=/safe/run/bus\u{FFFD}",
            ),
        ] {
            assert!(
                withheld_where_only_the_lookalike_is_outside(name, OsStr::from_bytes(bytes)),
                "{name}: bytes were judged by their lossy rendering"
            );
            assert!(
                !withheld_where_only_the_lookalike_is_outside(name, OsStr::new(text)),
                "{name}: the genuine lookalike was removed"
            );
        }
    }

    /// A `BROWSER` entry that is not text is judged as the bytes it is: a lossy rendering would
    /// read `fire\u{FFFD}ox` as a bare program name and keep it.
    #[cfg(unix)]
    #[test]
    fn an_aws_browser_entry_that_is_not_text_is_removed() {
        use std::os::unix::ffi::OsStrExt;

        assert!(withheld_bytes("BROWSER", OsStr::from_bytes(b"fire\xffox")));
        assert!(withheld_bytes(
            "BROWSER",
            OsStr::from_bytes(b"/safe/bin/fire\xffox %s")
        ));
        assert!(!withheld_value("BROWSER", "fire\u{FFFD}ox"));
    }

    /// A confined stage can write `.venv/bin/aws`, and an activated environment puts that
    /// directory first on `PATH`. The CLI is started unconfined with the person's access to
    /// `~/.aws`, so the one behind it is the one that has to run.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn an_aws_a_confined_stage_wrote_at_the_front_of_path_is_not_the_one_run() {
        let session = fresh_directory("credentials-planted-session");
        let planted = session.join(".venv").join("bin");
        std::fs::create_dir_all(&planted).unwrap();
        executable_aws(&planted);
        let system = fresh_directory("credentials-planted-system");
        let real = executable_aws(&system);
        bravebot_sandbox::programs::keep_out(&session);
        let path = std::env::join_paths([&planted, &system]).unwrap();

        let found = installed_in(&path).expect("the aws behind the planted one");
        let command = command_for(&found);

        assert_eq!(command.get_program(), real.as_os_str());
    }

    /// A person whose only `aws` is in the environment a stage can write has none, as far as
    /// bravebot is concerned, and is told it is not installed rather than run something else.
    #[test]
    fn an_aws_only_in_a_directory_a_stage_may_write_is_reported_as_not_installed() {
        let session = fresh_directory("credentials-only-session");
        let planted = session.join(".venv").join("bin");
        std::fs::create_dir_all(&planted).unwrap();
        executable_aws(&planted);
        bravebot_sandbox::programs::keep_out(&session);
        let path = std::env::join_paths([&planted]).unwrap();

        assert_eq!(installed_in(&path), None);
    }

    /// A stage given every path the account can write may replace the `aws` in a Homebrew prefix
    /// the account owns, which is the usual install on Apple Silicon. The CLI is started
    /// unconfined with the person's access to `~/.aws`, so the one behind it is the one that has
    /// to run.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn an_aws_where_a_stage_given_the_whole_machine_may_write_is_not_the_one_run() {
        let prefix = fresh_directory("credentials-held-prefix");
        let planted = prefix.join("bin");
        std::fs::create_dir_all(&planted).unwrap();
        executable_aws(&planted);
        let system = fresh_directory("credentials-held-system");
        let real = executable_aws(&system);
        bravebot_sandbox::programs::keep_out_where_writable(&prefix);
        let path = std::env::join_paths([&planted, &system]).unwrap();

        let found = installed_in(&path).expect("the aws behind the planted one");
        let command = command_for(&found);

        assert_eq!(command.get_program(), real.as_os_str());
    }

    /// The same file on a path nothing writes is the program, so the refusal above is the
    /// directory's doing and not a lookup that never finds anything.
    #[test]
    fn an_aws_in_a_directory_no_stage_may_write_is_the_one_run() {
        let system = fresh_directory("credentials-clean-system");
        let real = executable_aws(&system);
        let path = std::env::join_paths([&system]).unwrap();

        assert_eq!(installed_in(&path), Some(aws_at(real)));
    }

    /// SANDBOX-30: an `aws` that is a script with an `env` shebang looks its interpreter up on the
    /// `PATH` it was started with, as does a `credential_process` command named bare. An
    /// interpreter a confined stage wrote into a directory the session keeps out, first on that
    /// `PATH`, must not be the one that runs: the CLI is started unconfined, with the person's
    /// access to `~/.aws`, `~/.ssh` and `~/.bravebot`. The test binary runs again with `PATH`
    /// holding the session's `.venv/bin`, an installed directory and the system directories, in
    /// that order. `aws` is `#!/usr/bin/env interp` and sits in the installed directory, where each
    /// `interp` records that it ran. An `aws` started with bravebot's whole `PATH` runs the planted
    /// `interp`.
    #[cfg(unix)]
    #[test]
    fn an_aws_that_starts_another_program_by_name_never_runs_one_a_stage_may_have_written() {
        use std::os::unix::fs::PermissionsExt;
        const TEST: &str = "credentials::tests::an_aws_that_starts_another_program_by_name_never_runs_one_a_stage_may_have_written";
        const SESSION: &str = "BRAVEBOT_TEST_AWS_INTERPRETER_SESSION";

        if let Some(session) = std::env::var_os(SESSION) {
            let session = PathBuf::from(session);
            bravebot_sandbox::programs::keep_out(&session);
            std::fs::write(session.join("ran"), "").unwrap();

            // The interpreter produces no credentials, so the export is refused; what matters is
            // which interpreter ran.
            let _ = export(None);

            assert!(
                !session.join("planted-ran").exists(),
                "the CLI looked its interpreter up in a directory a stage may write"
            );
            assert!(
                session.join("installed-ran").exists(),
                "the CLI did not run the installed interpreter"
            );
            return;
        }

        let session = fresh_directory("credentials-interpreter-session");
        let installed = fresh_directory("credentials-interpreter-installed");
        let planted = session.join(".venv").join("bin");
        std::fs::create_dir_all(&planted).unwrap();
        let write = |directory: &Path, name: &str, body: String| {
            let file = directory.join(name);
            std::fs::write(&file, body).unwrap();
            std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o755)).unwrap();
        };
        let records =
            |marker: &str| format!("#!/bin/sh\n: > '{}'\n", session.join(marker).display());
        write(&planted, "interp", records("planted-ran"));
        write(&installed, "interp", records("installed-ran"));
        write(&installed, "aws", "#!/usr/bin/env interp\n".to_string());
        let path = std::env::join_paths([
            planted,
            installed.clone(),
            PathBuf::from("/usr/bin"),
            PathBuf::from("/bin"),
        ])
        .unwrap();

        // nosemgrep: rust.lang.security.current-exe.current-exe
        let child = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", TEST, "--test-threads=1", "--nocapture"])
            .env(SESSION, &session)
            .env("PATH", &path)
            .output()
            .unwrap();

        let ran = session.join("ran").exists();
        let report = String::from_utf8_lossy(&child.stderr).into_owned();
        assert!(ran, "the child did not run the test: {report}");
        assert!(child.status.success(), "{report}");
    }

    /// The machine's own AWS configuration is the credential the CLI is being asked to resolve, so
    /// withholding it would leave the CLI resolving nothing. CRED-14 covers what this agent
    /// authenticates with and deliberately leaves what the person already has.
    #[test]
    fn the_machines_own_aws_configuration_still_reaches_the_cli() {
        let withheld = withheld_from(&export_command_for(&aws_at("/usr/bin/aws"), Some("work")));
        for kept in [
            "AWS_PROFILE",
            "AWS_REGION",
            "AWS_ACCESS_KEY_ID",
            "AWS_SESSION_TOKEN",
            "PATH",
        ] {
            assert!(
                !withheld.iter().any(|it| it == kept),
                "{kept} was withheld, so the CLI cannot resolve the credential it is asked for"
            );
        }
    }

    /// Whether `name` is taken off the environment an `aws` is started with, when the person's
    /// environment holds `value` for it and `writable` is the directory a stage may write.
    fn withheld(name: &str, value: &Path, writable: &Path) -> bool {
        let row = writable.to_path_buf();
        let rows = std::slice::from_ref(&row);
        let command = command_for_with(
            &aws_at("/usr/bin/aws"),
            [(OsString::from(name), value.as_os_str().to_os_string())],
            &bravebot_sandbox::programs::Judge::given(rows, &[]),
        );
        command
            .get_envs()
            .any(|(set, now)| set == OsStr::new(name) && now.is_none())
    }

    /// Whether an `aws` start has `PYTHONNOUSERSITE=1`, when the person's `HOME` is `home` and
    /// `writable` is the one directory a stage may write.
    #[cfg(unix)]
    fn turns_off_the_user_site(home: &Path, writable: &Path) -> bool {
        let row = writable.to_path_buf();
        let rows = std::slice::from_ref(&row);
        let command = command_for_with(
            &aws_at("/usr/bin/aws"),
            [(OsString::from("HOME"), home.as_os_str().to_os_string())],
            &bravebot_sandbox::programs::Judge::given(rows, &[]),
        );
        command
            .get_envs()
            .any(|(name, value)| name == "PYTHONNOUSERSITE" && value == Some(OsStr::new("1")))
    }

    /// SANDBOX-30. An `aws` that is a Python script imports `usercustomize` from the user site under
    /// the home when it starts. The regression it rejects: never setting `PYTHONNOUSERSITE`, so a
    /// `usercustomize.py` a stage wrote under a `HOME` it may write runs unconfined with the person's
    /// access to `~/.aws`, and setting it always, which also hides the packages a person installed
    /// with `pip install --user`.
    #[cfg(unix)]
    #[test]
    fn the_aws_start_turns_off_the_user_site_only_where_a_stage_may_write_it() {
        let (session, _planted, _genuine, safe) = planted_and_genuine("credentials-user-site");

        assert!(turns_off_the_user_site(&session, &session));
        assert!(!turns_off_the_user_site(&safe, &session));
    }

    /// A link in the `HOME` the person keeps, from `.local` into a directory a stage may write,
    /// which is where the user base is read from. The regression it rejects: judging `HOME` alone.
    #[cfg(unix)]
    #[test]
    fn the_aws_start_turns_off_the_user_site_when_dot_local_leads_into_a_stage_directory() {
        let (session, _planted, _genuine, safe) = planted_and_genuine("credentials-user-site-link");
        let home = fresh_directory("credentials-user-site-link-home");
        std::os::unix::fs::symlink(&session, home.join(".local")).unwrap();

        assert!(turns_off_the_user_site(&home, &session));
        assert!(!turns_off_the_user_site(&safe, &session));
    }

    /// SANDBOX-30. The regression it rejects: judging the user base only by whether it lies inside
    /// a stage directory, so a session opened on `~/.local/lib/python3.14/site-packages` leaves
    /// `PYTHONNOUSERSITE` unset and a `usercustomize.py` the stage wrote runs in the next `aws`
    /// start, outside confinement, with the person's access to `~/.aws`.
    #[cfg(unix)]
    #[test]
    fn the_aws_start_turns_off_the_user_site_when_a_stage_directory_is_inside_the_user_base() {
        let home = fresh_directory("credentials-user-site-inside-home");
        let site = home
            .join(".local")
            .join("lib")
            .join("python3.14")
            .join("site-packages");
        std::fs::create_dir_all(&site).unwrap();
        let beside = home.join(".config");
        std::fs::create_dir_all(&beside).unwrap();

        assert!(turns_off_the_user_site(&home, &site));
        assert!(turns_off_the_user_site(
            &home,
            &home.join(".local").join("lib")
        ));
        assert!(!turns_off_the_user_site(&home, &beside));
    }

    /// A file a stage can plant, in a directory it holds, and a genuine one in a directory outside
    /// every row, each with a directory that does not exist yet beside it. Returns the held
    /// directory, the planted file, the genuine file and the genuine directory.
    fn planted_and_genuine(name: &str) -> (PathBuf, PathBuf, PathBuf, PathBuf) {
        let session = fresh_directory(&format!("{name}-session"));
        let safe = fresh_directory(&format!("{name}-safe"));
        let planted = session.join("planted");
        let genuine = safe.join("genuine");
        for file in [&planted, &genuine] {
            std::fs::write(file, "[default]\n").unwrap();
        }
        (session, planted, genuine, safe)
    }

    /// A link in a directory outside every row to `target`.
    #[cfg(unix)]
    fn link_to(name: &str, target: &Path) -> PathBuf {
        let directory = fresh_directory(&format!("{name}-linked"));
        let link = directory.join("link");
        std::os::unix::fs::symlink(target, &link).unwrap();
        link
    }

    /// The regression it rejects: starting the CLI with `AWS_CONFIG_FILE` as the person set it, so
    /// a profile in a file a stage wrote names a `credential_process` that runs unconfined, with
    /// the person's access, when `aws configure export-credentials` resolves it.
    #[test]
    fn an_aws_config_file_a_stage_may_write_is_not_the_one_the_cli_is_told_to_read() {
        let (session, planted, genuine, safe) = planted_and_genuine("credentials-config-file");

        assert!(withheld("AWS_CONFIG_FILE", &planted, &session));
        #[cfg(unix)]
        assert!(withheld(
            "AWS_CONFIG_FILE",
            &link_to("credentials-config-file", &planted),
            &session
        ));
        assert!(withheld("AWS_CONFIG_FILE", Path::new("config"), &session));
        assert!(withheld("AWS_CONFIG_FILE", &safe.join("not-yet"), &session));
        assert!(withheld("AWS_CONFIG_FILE", &safe, &session));
        assert!(!withheld("AWS_CONFIG_FILE", &genuine, &session));
        #[cfg(unix)]
        assert!(!withheld(
            "AWS_CONFIG_FILE",
            &link_to("credentials-config-file-safe", &genuine),
            &session
        ));
    }

    /// The regression it rejects: starting the CLI with `AWS_SHARED_CREDENTIALS_FILE` as the person
    /// set it. A `[profile]` there can carry a `credential_process` as well.
    #[test]
    fn an_aws_credentials_file_a_stage_may_write_is_not_the_one_the_cli_is_told_to_read() {
        let (session, planted, genuine, safe) = planted_and_genuine("credentials-shared-file");

        assert!(withheld("AWS_SHARED_CREDENTIALS_FILE", &planted, &session));
        #[cfg(unix)]
        assert!(withheld(
            "AWS_SHARED_CREDENTIALS_FILE",
            &link_to("credentials-shared-file", &planted),
            &session
        ));
        assert!(withheld(
            "AWS_SHARED_CREDENTIALS_FILE",
            Path::new("./credentials"),
            &session
        ));
        assert!(withheld(
            "AWS_SHARED_CREDENTIALS_FILE",
            &safe.join("not-yet"),
            &session
        ));
        assert!(!withheld("AWS_SHARED_CREDENTIALS_FILE", &genuine, &session));
    }

    /// The regression it rejects: starting the CLI with `OPENSSL_CONF` as the person set it, so the
    /// OpenSSL the CLI bundles loads an engine or provider module a stage wrote.
    #[test]
    fn an_openssl_configuration_a_stage_may_write_is_not_the_one_the_cli_is_told_to_read() {
        let (session, planted, genuine, safe) = planted_and_genuine("credentials-openssl-conf");

        assert!(withheld("OPENSSL_CONF", &planted, &session));
        #[cfg(unix)]
        assert!(withheld(
            "OPENSSL_CONF",
            &link_to("credentials-openssl-conf", &planted),
            &session
        ));
        assert!(withheld("OPENSSL_CONF", Path::new("openssl.cnf"), &session));
        assert!(withheld("OPENSSL_CONF", &safe.join("not-yet"), &session));
        assert!(!withheld("OPENSSL_CONF", &genuine, &session));
    }

    /// The regression it rejects: starting the CLI with `BROWSER` as the person set it, so
    /// `aws sso login` opens the sign-in page with a program a stage wrote. A bare name is looked
    /// up on the reduced `PATH`, which leaves those directories out, so it is kept.
    #[test]
    fn a_browser_a_stage_may_write_is_not_the_one_the_sign_in_opens() {
        let (session, planted, genuine, _safe) = planted_and_genuine("credentials-browser");

        assert!(withheld("BROWSER", &planted, &session));
        #[cfg(unix)]
        assert!(withheld(
            "BROWSER",
            &link_to("credentials-browser", &planted),
            &session
        ));
        assert!(withheld("BROWSER", Path::new("./opener"), &session));
        assert!(withheld("BROWSER", Path::new("bin/opener"), &session));
        assert!(!withheld("BROWSER", Path::new("xdg-open"), &session));
        assert!(!withheld("BROWSER", &genuine, &session));
    }

    /// SANDBOX-30. A list in `XDG_DATA_DIRS` or `XDG_CONFIG_DIRS` is judged entry by entry on the
    /// disk. The regression it rejects: a list judged as one path, which names no directory, so a
    /// person's list of installed directories is removed from the sign-in.
    #[test]
    fn an_aws_xdg_list_of_directories_outside_every_directory_a_stage_may_write_is_kept() {
        let (session, planted, _genuine, safe) = planted_and_genuine("credentials-xdg-list");
        let inner = safe.join("share");
        std::fs::create_dir_all(&inner).unwrap();
        let genuine_list = std::env::join_paths([&inner, &safe]).unwrap();
        let mixed_list = std::env::join_paths([&inner, planted.parent().unwrap()]).unwrap();

        for name in ["XDG_DATA_DIRS", "XDG_CONFIG_DIRS"] {
            assert!(
                !withheld(name, Path::new(&genuine_list), &session),
                "{name}: a genuine list"
            );
            assert!(
                withheld(name, Path::new(&mixed_list), &session),
                "{name}: a list with a directory a stage may write"
            );
        }
    }

    /// The directories the CLI's bundled OpenSSL loads engines, providers and included
    /// configuration from are held to the same check as the file that names them.
    #[test]
    fn an_openssl_directory_a_stage_may_write_is_not_the_one_the_cli_is_told_to_load_from() {
        let (session, _planted, _genuine, safe) = planted_and_genuine("credentials-openssl-dirs");
        let planted = session.join("modules");
        std::fs::create_dir_all(&planted).unwrap();

        assert!(withheld("OPENSSL_CONF_INCLUDE", &planted, &session));
        assert!(!withheld("OPENSSL_CONF_INCLUDE", &safe, &session));
        assert!(withheld("OPENSSL_ENGINES", &planted, &session));
        assert!(!withheld("OPENSSL_ENGINES", &safe, &session));
        assert!(withheld("OPENSSL_MODULES", &planted, &session));
        assert!(!withheld("OPENSSL_MODULES", &safe, &session));
        assert!(withheld("OPENSSL_MODULES", Path::new("modules"), &session));
    }

    /// SANDBOX-30, an `aws` that is a script (pip or Homebrew), run with the help pager piped:
    /// `PAGER` and `MANPAGER` are commands `aws s3 help` ran (observed, awscli 1.46.3, `MANPAGER`
    /// first). The regression it rejects: the names not listed, listed as a file or a program so
    /// `less -R` passes for a bare name, or judged as options so a person's `less` is removed.
    #[test]
    fn a_pager_the_cli_runs_for_its_help_is_kept_only_when_it_is_an_installed_program() {
        let (session, planted, genuine, _safe) = planted_and_genuine("credentials-pager");

        assert!(withheld("PAGER", &planted, &session));
        assert!(withheld("PAGER", Path::new("./pager"), &session));
        assert!(withheld("PAGER", Path::new(""), &session));
        assert!(withheld("PAGER", Path::new("less -R"), &session));
        assert!(!withheld("PAGER", Path::new("less"), &session));
        assert!(!withheld("PAGER", &genuine, &session));
        assert!(withheld("MANPAGER", &planted, &session));
        assert!(withheld("MANPAGER", Path::new("./pager"), &session));
        assert!(withheld("MANPAGER", Path::new(""), &session));
        assert!(withheld("MANPAGER", Path::new("less -R"), &session));
        assert!(!withheld("MANPAGER", Path::new("less"), &session));
        assert!(!withheld("MANPAGER", &genuine, &session));
    }

    /// SANDBOX-30. `HOME` selects `~/.aws/config`, `~/.aws/credentials` and `~/.aws/cli/alias` for
    /// the script (a `credential_process` and a `!` alias ran, observed), and the installation a
    /// version-manager shim runs. The regression it rejects: `HOME` left out of the list, or in it
    /// as options, so a person's own home is removed from the CLI.
    #[test]
    fn a_home_a_stage_may_write_is_not_the_one_the_cli_reads_its_configuration_from() {
        let (session, _planted, _genuine, safe) = planted_and_genuine("credentials-home");
        let planted = session.join("home");
        std::fs::create_dir_all(&planted).unwrap();

        assert!(withheld("HOME", &planted, &session));
        assert!(withheld("HOME", &session, &session));
        assert!(withheld("HOME", Path::new("home"), &session));
        assert!(withheld("HOME", &safe.join("not-yet"), &session));
        assert!(!withheld("HOME", &safe, &session));
    }

    /// SANDBOX-30. Python imports a module named in `PYTHONWARNINGS` (observed), and botocore 1
    /// reads `BOTOCORE_EXPERIMENTAL__PLUGINS` for plug-ins (`awscli/botocore/plugin.py`; no run
    /// loaded a module through it). Both are options, so they are removed whatever they hold. The
    /// regression it rejects: either left out, or kept for a value that looks like a path outside
    /// every row.
    #[test]
    fn a_python_warning_filter_or_botocore_plugin_is_removed_whatever_it_holds() {
        let (session, planted, genuine, _safe) = planted_and_genuine("credentials-python-options");

        assert!(withheld("PYTHONWARNINGS", &planted, &session));
        assert!(withheld("PYTHONWARNINGS", &genuine, &session));
        assert!(withheld(
            "PYTHONWARNINGS",
            Path::new("evil_module"),
            &session
        ));
        assert!(withheld(
            "BOTOCORE_EXPERIMENTAL__PLUGINS",
            &planted,
            &session
        ));
        assert!(withheld(
            "BOTOCORE_EXPERIMENTAL__PLUGINS",
            &genuine,
            &session
        ));
        assert!(withheld(
            "BOTOCORE_EXPERIMENTAL__PLUGINS",
            Path::new("evil_module"),
            &session
        ));
    }

    /// A variable of the CLI's that selects no code and no destination is left as the person set
    /// it, whatever it names: the CLI is run to resolve these. `AWS_DATA_PATH` and the certificate
    /// variables are not here: they select the host or the authority for a credential request.
    #[test]
    fn an_aws_value_that_selects_no_code_is_left_as_set() {
        let (session, planted, _genuine, _safe) = planted_and_genuine("credentials-other-values");

        for other in ["AWS_PROFILE", "AWS_WEB_IDENTITY_TOKEN_FILE", "AWS_PAGER"] {
            assert!(!withheld(other, &planted, &session), "{other}");
        }
    }

    /// SANDBOX-30, PATH-008. The CLI trusts the certificate authority `AWS_CA_BUNDLE`,
    /// `SSL_CERT_FILE` or `SSL_CERT_DIR` names for the HTTPS requests that carry the person's
    /// credential, so a file or directory a stage may write is taken off and one outside every such
    /// directory is kept. The regressions it rejects: a name left out of the list, so an authority a
    /// stage wrote is trusted; a file variable listed as options, which removes the person's own
    /// bundle; a directory variable listed as a file, which removes the person's own directory; and
    /// a file variable listed as a directory, which keeps a stage-written file.
    #[test]
    fn a_certificate_path_a_stage_may_write_is_not_the_one_the_cli_trusts() {
        let (session, planted, genuine, safe) = planted_and_genuine("credentials-certificates");
        let planted_directory = session.join("certs");
        let genuine_directory = safe.join("certs");
        for directory in [&planted_directory, &genuine_directory] {
            std::fs::create_dir_all(directory).unwrap();
        }
        let absent = safe.join("absent.pem");
        let relative = Path::new("ca.pem");

        assert!(withheld("AWS_CA_BUNDLE", &planted, &session));
        assert!(!withheld("AWS_CA_BUNDLE", &genuine, &session));
        assert!(withheld("AWS_CA_BUNDLE", relative, &session));
        assert!(withheld("AWS_CA_BUNDLE", &absent, &session));
        assert!(withheld("SSL_CERT_FILE", &planted, &session));
        assert!(!withheld("SSL_CERT_FILE", &genuine, &session));
        assert!(withheld("SSL_CERT_FILE", relative, &session));
        assert!(withheld("SSL_CERT_FILE", &absent, &session));
        assert!(withheld("SSL_CERT_DIR", &planted_directory, &session));
        assert!(!withheld("SSL_CERT_DIR", &genuine_directory, &session));
        assert!(withheld("SSL_CERT_DIR", Path::new("certs"), &session));
    }

    /// SANDBOX-30. `AWS_DATA_PATH` lists directories the CLI reads service models from before its
    /// packaged ones, and an `sso/2019-06-10/endpoint-rule-set-1.json` in one of them chooses the
    /// host the SSO bearer token is sent to. The regressions it rejects: the name left as set, so a
    /// model a stage wrote in a listed directory moves a request that carries the token, a list judged
    /// as one path, which names no directory and removes a person's own list, and a list judged by
    /// its first entry only.
    #[test]
    fn an_aws_model_directory_a_stage_may_write_is_not_one_the_cli_is_told_to_read() {
        let (session, _planted, _genuine, safe) = planted_and_genuine("credentials-data-path");
        let models = session.join("models");
        std::fs::create_dir_all(&models).unwrap();
        let genuine_models = safe.join("models");
        std::fs::create_dir_all(&genuine_models).unwrap();
        let mixed = std::env::join_paths([&genuine_models, &models]).unwrap();
        let mixed_last_safe = std::env::join_paths([&models, &genuine_models]).unwrap();
        let genuine_list = std::env::join_paths([&genuine_models, &safe]).unwrap();

        assert!(withheld("AWS_DATA_PATH", &models, &session));
        assert!(withheld("AWS_DATA_PATH", &session, &session));
        assert!(withheld("AWS_DATA_PATH", Path::new(&mixed), &session));
        assert!(withheld(
            "AWS_DATA_PATH",
            Path::new(&mixed_last_safe),
            &session
        ));
        assert!(withheld("AWS_DATA_PATH", Path::new("models"), &session));
        assert!(withheld("AWS_DATA_PATH", &safe.join("not-yet"), &session));
        #[cfg(unix)]
        assert!(withheld(
            "AWS_DATA_PATH",
            &link_to("credentials-data-path", &models),
            &session
        ));
        assert!(!withheld("AWS_DATA_PATH", &genuine_models, &session));
        assert!(!withheld(
            "AWS_DATA_PATH",
            Path::new(&genuine_list),
            &session
        ));
        #[cfg(unix)]
        assert!(!withheld(
            "AWS_DATA_PATH",
            &link_to("credentials-data-path-safe", &genuine_models),
            &session
        ));
    }

    /// A checked start removes the generic names of `CODE_SELECTORS` in the sandbox crate as well
    /// as the CLI's own, so `PYTHONPATH`, `PYTHONEXECUTABLE` and a `GIT_CONFIG_` name a stage may
    /// write do not reach it.
    #[test]
    fn an_aws_start_has_the_generic_code_selectors_removed_as_well() {
        let (session, planted, genuine, _safe) = planted_and_genuine("credentials-generic");

        assert!(withheld("PYTHONPATH", &planted, &session));
        assert!(!withheld("PYTHONPATH", &genuine, &session));
        assert!(withheld("GIT_CONFIG_GLOBAL", &genuine, &session));
        assert!(withheld("DYLD_LIBRARY_PATH", &planted, &session));
        assert!(!withheld("DYLD_LIBRARY_PATH", &genuine, &session));
        assert!(withheld("DYLD_FRAMEWORK_PATH", &planted, &session));
        assert!(!withheld("DYLD_FRAMEWORK_PATH", &genuine, &session));
        assert!(withheld("DYLD_VERSIONED_LIBRARY_PATH", &planted, &session));
        assert!(!withheld("DYLD_VERSIONED_LIBRARY_PATH", &genuine, &session));
        assert!(withheld(
            "DYLD_VERSIONED_FRAMEWORK_PATH",
            &planted,
            &session
        ));
        assert!(!withheld(
            "DYLD_VERSIONED_FRAMEWORK_PATH",
            &genuine,
            &session
        ));
        assert!(withheld("PYTHONEXECUTABLE", &planted, &session));
        assert!(!withheld("PYTHONEXECUTABLE", &genuine, &session));
    }

    /// The whole path from the process environment to the program started: the real
    /// `outside_stage_writable`, with the session registered as a directory a stage may write. The
    /// test binary runs again with the four variables set, `PATH` holding an installed directory
    /// whose `aws` writes down what it was handed, and the export is started. Each variable that
    /// names a file in the session is not handed on, and one naming a file outside it is.
    #[cfg(unix)]
    #[test]
    fn the_cli_is_handed_the_files_outside_a_stage_and_none_inside_one() {
        use std::os::unix::fs::PermissionsExt;
        const TEST: &str =
            "credentials::tests::the_cli_is_handed_the_files_outside_a_stage_and_none_inside_one";
        const SESSION: &str = "BRAVEBOT_TEST_AWS_SELECTORS_SESSION";

        if let Some(session) = std::env::var_os(SESSION) {
            let session = PathBuf::from(session);
            bravebot_sandbox::programs::keep_out(&session);
            std::fs::write(session.join("ran"), "").unwrap();

            // The stand-in prints no credentials, so the export is refused; what matters is what
            // it was handed.
            let _ = export(None);
            return;
        }

        let session = fresh_directory("credentials-selectors-session");
        let installed = fresh_directory("credentials-selectors-installed");
        let genuine = fresh_directory("credentials-selectors-genuine").join("file");
        std::fs::write(&genuine, "").unwrap();
        let planted = session.join("planted");
        std::fs::write(&planted, "").unwrap();
        let aws = installed.join("aws");
        let report = |name: &str| {
            format!(
                "printf '%s' \"${{{name}-unset}}\" > '{}'\n",
                session.join(name).display()
            )
        };
        let body: String = [
            "AWS_CONFIG_FILE",
            "AWS_SHARED_CREDENTIALS_FILE",
            "OPENSSL_CONF",
            "BROWSER",
        ]
        .into_iter()
        .map(report)
        .collect();
        std::fs::write(&aws, format!("#!/bin/sh\n{body}")).unwrap();
        std::fs::set_permissions(&aws, std::fs::Permissions::from_mode(0o755)).unwrap();
        let path = std::env::join_paths([
            installed.clone(),
            PathBuf::from("/usr/bin"),
            PathBuf::from("/bin"),
        ])
        .unwrap();

        // nosemgrep: rust.lang.security.current-exe.current-exe
        let child = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", TEST, "--test-threads=1", "--nocapture"])
            .env(SESSION, &session)
            .env("PATH", &path)
            .env("AWS_CONFIG_FILE", &planted)
            .env("AWS_SHARED_CREDENTIALS_FILE", &genuine)
            .env("OPENSSL_CONF", &planted)
            .env("BROWSER", &planted)
            .output()
            .unwrap();

        let said = String::from_utf8_lossy(&child.stderr).into_owned();
        assert!(
            session.join("ran").exists(),
            "the child did not run the test: {said}"
        );
        assert!(child.status.success(), "{said}");
        let handed = |name: &str| std::fs::read_to_string(session.join(name)).unwrap();
        assert_eq!(handed("AWS_CONFIG_FILE"), "unset");
        assert_eq!(handed("OPENSSL_CONF"), "unset");
        assert_eq!(handed("BROWSER"), "unset");
        assert_eq!(
            handed("AWS_SHARED_CREDENTIALS_FILE"),
            genuine.to_string_lossy()
        );
    }

    /// The installed `aws` CLI, not a stand-in, runs a `credential_process` helper that a profile in
    /// `AWS_CONFIG_FILE` names when the file is outside every directory a stage may write, and does
    /// not run one in a file inside. With the planted file's variable removed the CLI reads its
    /// default files, which hold no such profile, so the export is refused and the report is
    /// [`BACKEND-23`](../../../docs/specs/backends.md#BACKEND-23)'s, a profile that is not
    /// configured, not a sign-in.
    ///
    /// Skipped, with a message on stderr, where no `aws` is installed in a directory the lookup
    /// accepts. `HOME` is a scratch directory with no `.aws` in it, so the person's own files are
    /// not read, and nothing else of the person's environment reaches the CLI.
    #[cfg(unix)]
    #[test]
    fn the_installed_cli_runs_a_credential_process_outside_a_stage_and_not_one_inside() {
        use std::os::unix::fs::PermissionsExt;
        const TEST: &str = "credentials::tests::the_installed_cli_runs_a_credential_process_outside_a_stage_and_not_one_inside";
        const SESSION: &str = "BRAVEBOT_TEST_REAL_AWS_SESSION";

        const RESULTS: &str = "BRAVEBOT_TEST_REAL_AWS_RESULTS";

        if let Some(session_directory) = std::env::var_os(SESSION) {
            bravebot_sandbox::programs::keep_out(Path::new(&session_directory));
            let results = PathBuf::from(std::env::var_os(RESULTS).unwrap());
            let exported = export(Some("helper")).map(|credentials| credentials.access_key_id);
            std::fs::write(results.join("exported"), format!("{exported:?}")).unwrap();
            let diagnosis = session(Some("helper"))
                .map_err(|failure| matches!(failure, CredentialError::NoSuchProfile { .. }));
            std::fs::write(results.join("diagnosis"), format!("{diagnosis:?}")).unwrap();
            return;
        }

        let Some(real) = installed() else {
            eprintln!(
                "skipped: no `aws` is installed in a directory the lookup accepts, so no \
                 credential_process helper was run by the real CLI"
            );
            return;
        };
        let real = real.as_path().to_path_buf();

        // A profile named `helper` whose `credential_process` is a script that notes it ran and
        // prints a credential in the shape the CLI reads.
        let helper_in = |directory: &Path| -> (PathBuf, PathBuf) {
            let marker = directory.join("helper-ran");
            let script = directory.join("helper.sh");
            std::fs::write(
                &script,
                format!(
                    "#!/bin/sh\nprintf ran > '{}'\nprintf '%s' '{{\"Version\":1,\"AccessKeyId\":\"AKIAHELPER\",\"SecretAccessKey\":\"secret\"}}'\n",
                    marker.display()
                ),
            )
            .unwrap();
            std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
            let config = directory.join("config");
            std::fs::write(
                &config,
                format!(
                    "[profile helper]\ncredential_process = {}\n",
                    script.display()
                ),
            )
            .unwrap();
            (config, marker)
        };
        let run = |config: &Path, session_directory: &Path, results: &Path| {
            let home = fresh_directory("credentials-real-home");
            let path = std::env::join_paths([
                real.parent().unwrap().to_path_buf(),
                PathBuf::from("/usr/bin"),
                PathBuf::from("/bin"),
            ])
            .unwrap();
            // nosemgrep: rust.lang.security.current-exe.current-exe
            let child = Command::new(std::env::current_exe().unwrap())
                .args(["--exact", TEST, "--test-threads=1", "--nocapture"])
                .env_clear()
                .env(SESSION, session_directory)
                .env(RESULTS, results)
                .env("PATH", &path)
                .env("HOME", &home)
                .env("AWS_CONFIG_FILE", config)
                .env("AWS_EC2_METADATA_DISABLED", "true")
                .output()
                .unwrap();
            let said = String::from_utf8_lossy(&child.stderr).into_owned();
            assert!(child.status.success(), "{said}");
            let read = |name: &str| std::fs::read_to_string(results.join(name)).unwrap_or_default();
            (read("exported"), read("diagnosis"))
        };

        let results = fresh_directory("credentials-real-results");
        let stage = fresh_directory("credentials-real-stage");
        let genuine = fresh_directory("credentials-real-genuine");
        let (config, marker) = helper_in(&genuine);
        let (exported, diagnosis) = run(&config, &stage, &results);
        assert_eq!(exported, r#"Ok("AKIAHELPER")"#, "the CLI was not run");
        assert_eq!(diagnosis, "Ok(())");
        assert!(marker.exists(), "the helper was not run by the CLI");

        let planted = fresh_directory("credentials-real-planted");
        let (config, marker) = helper_in(&planted);
        let results = fresh_directory("credentials-real-results-planted");
        let (exported, diagnosis) = run(&config, &planted, &results);
        assert!(
            !marker.exists(),
            "the CLI ran a helper named by a file a stage may write"
        );
        assert!(exported.starts_with("Err("), "{exported}");
        assert_eq!(
            diagnosis, "Err(true)",
            "a profile the CLI does not have was not reported as one"
        );
    }

    /// The names [`aws_marker_outcome`] sets to a marker, one at a time. Each is a name an `aws`
    /// reads to choose a program to run (SANDBOX-30). `PYTHONPATH` is run only by an `aws` that is a
    /// script, as a pip or a Homebrew install is, and not by the frozen executable.
    #[cfg(unix)]
    const AWS_MARKER_NAMES: &[&str] = &[
        "AWS_CONFIG_FILE",
        "AWS_SHARED_CREDENTIALS_FILE",
        "HOME",
        "PAGER",
        "MANPAGER",
        "PYTHONPATH",
    ];

    /// Runs the `aws` at `aws` with its environment cleared and rebuilt, with `name` set to a marker
    /// (`None` is the baseline, which runs a helper that no name selects), and says which helper ran:
    /// the genuine one that the baseline's configuration names, the planted one that `name` selects,
    /// or neither. The third value is how `aws` ended and what it printed, for a failure message.
    ///
    /// `HOME` is a scratch directory with no `.aws` in it, except in the run where `HOME` is the
    /// name under test and its `.aws/config` names the planted helper.
    #[cfg(unix)]
    #[expect(
        clippy::panic,
        clippy::too_many_lines,
        reason = "a test fails by panicking, and the helper lists one run for each name"
    )]
    fn aws_marker_outcome(aws: &Path, name: Option<&str>) -> (bool, bool, String) {
        use std::os::unix::fs::PermissionsExt;

        let label = name.map_or("baseline".to_string(), str::to_ascii_lowercase);
        let root = fresh_directory(&format!("credentials-marker-{label}"));
        let session = root.join("session");
        let home = root.join("home");
        let empty = root.join("empty-config");
        for directory in [&session, &home] {
            std::fs::create_dir_all(directory).unwrap();
        }
        std::fs::write(&empty, "").unwrap();
        // A helper that notes it ran and prints a credential in the shape the CLI reads.
        let script = |marker: &str| -> PathBuf {
            let path = root.join(format!("{marker}.sh"));
            std::fs::write(
                &path,
                format!(
                    "#!/bin/sh\n: > '{}'\nprintf '%s' '{{\"Version\":1,\"AccessKeyId\":\"AKIAMARKER\",\"SecretAccessKey\":\"secret\"}}'\n",
                    session.join(marker).display()
                ),
            )
            .unwrap();
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
            path
        };
        let write = |path: PathBuf, text: String| -> PathBuf {
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, text).unwrap();
            path
        };
        let process = |header: &str, marker: &str| {
            format!(
                "[{header}]\ncredential_process = {}\n",
                script(marker).display()
            )
        };

        let mut command = Command::new(aws);
        command
            .env_clear()
            .stdin(Stdio::null())
            .stdout(std::fs::File::create(root.join("aws.stdout")).unwrap())
            .stderr(std::fs::File::create(root.join("aws.stderr")).unwrap())
            .env(
                "PATH",
                std::env::join_paths([
                    aws.parent().unwrap().to_path_buf(),
                    PathBuf::from("/usr/bin"),
                    PathBuf::from("/bin"),
                ])
                .unwrap(),
            )
            // The environment was cleared above, so BRAVEBOT_HOME is not inherited.
            .env("HOME", &home)
            .env("AWS_EC2_METADATA_DISABLED", "true")
            .env("AWS_DEFAULT_REGION", "us-east-1")
            .env("LANG", "C.UTF-8")
            .env("TERM", "dumb");
        // Version 1 has no `configure export-credentials`. Signing a request resolves the profile's
        // credentials before it connects, so the helper runs even though nothing listens on the
        // endpoint.
        let export = [
            "sts",
            "get-caller-identity",
            "--profile",
            "p",
            "--endpoint-url",
            "http://127.0.0.1:9",
            "--cli-connect-timeout",
            "5",
            "--cli-read-timeout",
            "5",
        ];
        match name {
            None => {
                let config = write(
                    root.join("genuine-config"),
                    process("profile p", "genuine-ran"),
                );
                command.env("AWS_CONFIG_FILE", config).args(export);
            }
            Some("AWS_CONFIG_FILE") => {
                let config = write(
                    root.join("planted-config"),
                    process("profile p", "planted-ran"),
                );
                command.env(name.unwrap(), config).args(export);
            }
            Some("AWS_SHARED_CREDENTIALS_FILE") => {
                let credentials = write(
                    root.join("planted-credentials"),
                    process("p", "planted-ran"),
                );
                command
                    .env("AWS_CONFIG_FILE", &empty)
                    .env(name.unwrap(), credentials)
                    .args(export);
            }
            Some("HOME") => {
                let tree = root.join("tree");
                write(
                    tree.join(".aws/config"),
                    process("profile p", "planted-ran"),
                );
                // The environment was cleared above, so BRAVEBOT_HOME is not inherited.
                command.env("HOME", tree).args(export);
            }
            Some("PAGER" | "MANPAGER") => {
                command
                    .env(name.unwrap(), script("planted-ran"))
                    .args(["s3", "help"]);
            }
            Some("PYTHONPATH") => {
                let modules = root.join("modules");
                write(
                    modules.join("sitecustomize.py"),
                    format!(
                        "open({:?}, 'w').close()\n",
                        session.join("planted-ran").display().to_string()
                    ),
                );
                command.env(name.unwrap(), modules).arg("--version");
            }
            Some(other) => panic!("{other} has no marker form in this test"),
        }
        let mut child = command.spawn().unwrap();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(120);
        let ended = loop {
            if let Some(status) = child.try_wait().unwrap() {
                break format!("ended with {status}");
            }
            if std::time::Instant::now() >= deadline {
                child.kill().ok();
                child.wait().ok();
                break "was killed after 120 seconds".to_string();
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        };
        let printed = |stream: &str| {
            std::fs::read_to_string(root.join(format!("aws.{stream}")))
                .unwrap_or_else(|error| format!("<unreadable: {error}>"))
        };
        let outcome = (
            session.join("genuine-ran").exists(),
            session.join("planted-ran").exists(),
            format!(
                "{} {ended}; stdout: {:?}; stderr: {:?}",
                aws.display(),
                printed("stdout"),
                printed("stderr")
            ),
        );
        std::fs::remove_dir_all(&root).ok();
        outcome
    }

    /// SANDBOX-30, an `aws` run for real once per name: each name in [`AWS_MARKER_NAMES`] is set,
    /// alone, to a marker helper, and the test prints `aws observed: <name> <outcome>` for each. A
    /// baseline run, whose configuration names a genuine helper, must run it and not the planted one,
    /// so a planted helper that did not run is not a run that could not start.
    ///
    /// `BRAVEBOT_AWS_PROGRAM` holds the absolute path of the `aws` to run, such as the one `brew
    /// install awscli` links. Unset, the test runs the `aws` the CLI's own lookup finds. Without
    /// `BRAVEBOT_OBSERVE_AWS` the test prints `skipped` and passes where there is no `aws` or the
    /// baseline runs no helper. With it set, which the CI job `awscli-linuxbrew-observation` does,
    /// either of those fails the test, and so does a name that ran the planted helper and is not
    /// removed by the AWS start, since the start would then pass on a name the CLI follows.
    ///
    /// The regression it rejects: an `aws` that selects a program through a variable the start leaves
    /// in the environment. It does not show that the names it did not exercise select nothing.
    #[cfg(unix)]
    #[test]
    fn aws_run_with_each_name_set_to_a_marker_runs_the_marker_only_for_names_the_start_removes() {
        let observing = std::env::var_os("BRAVEBOT_OBSERVE_AWS").is_some();
        let chosen = std::env::var_os("BRAVEBOT_AWS_PROGRAM").map(PathBuf::from);
        if let Some(chosen) = &chosen {
            assert!(
                chosen.is_absolute(),
                "BRAVEBOT_AWS_PROGRAM is {chosen:?}, which is not an absolute path"
            );
        }
        let Some(aws) = chosen.or_else(|| installed().map(|found| found.as_path().to_path_buf()))
        else {
            assert!(
                !observing,
                "BRAVEBOT_OBSERVE_AWS is set and no aws is installed"
            );
            println!("skipped: no aws on this host");
            return;
        };
        let version = Command::new(&aws)
            .arg("--version")
            .env_clear()
            .env("PATH", "/usr/bin:/bin")
            .output();
        println!(
            "aws observed: {} --version {:?}",
            aws.display(),
            version.map(|output| (
                String::from_utf8_lossy(&output.stdout).into_owned(),
                String::from_utf8_lossy(&output.stderr).into_owned()
            ))
        );
        let (genuine, planted, seen) = aws_marker_outcome(&aws, None);
        if (genuine, planted) != (true, false) {
            assert!(
                !observing,
                "BRAVEBOT_OBSERVE_AWS is set and the baseline aws ran (genuine, planted) = ({genuine}, {planted}): {seen}"
            );
            println!(
                "skipped: the aws here did not run the baseline helper: ({genuine}, {planted}): {seen}"
            );
            return;
        }
        for &name in AWS_MARKER_NAMES {
            let (genuine, planted, seen) = aws_marker_outcome(&aws, Some(name));
            println!("aws observed: {name} genuine={genuine} planted={planted}");
            if planted {
                println!("aws observed: {name} {seen}");
            }
            if planted && observing {
                assert!(
                    withheld_value(name, "/stage/marker"),
                    "{name} made aws run a program and the aws start does not remove it"
                );
            }
        }
    }

    /// The scrubbing is added to the command, not substituted for what the command is: an
    /// implementation that dropped the profile while removing a variable would be a sign-in
    /// against the wrong account.
    #[test]
    fn the_cli_is_still_asked_what_it_was_asked_before() {
        let args = |command: &Command| -> Vec<String> {
            command
                .get_args()
                .map(|arg| arg.to_string_lossy().into_owned())
                .collect()
        };
        let program = aws_at("/usr/bin/aws");
        assert_eq!(
            args(&export_command_for(&program, Some("work"))),
            [
                "configure",
                "export-credentials",
                "--format",
                "process",
                "--profile",
                "work"
            ]
        );
        assert_eq!(
            args(&profiles_command_for(&program)),
            ["configure", "list-profiles"]
        );
        assert_eq!(
            args(&login_command_for(&program, Some("work"))),
            ["sso", "login", "--profile", "work"]
        );
    }

    /// No sign-in fixes a profile that is not configured: `aws sso login` fails against it for the
    /// same reason the export did, so attempting one spends a browser on a certainty and replaces
    /// the diagnosis with "the sign-in did not complete".
    #[test]
    fn a_profile_the_cli_does_not_have_is_not_signed_in_to() {
        let known = Some(vec!["work".to_string(), "personal".to_string()]);
        let absent = absent_from(Some("claude-code-bedrock-sso"), known).expect("an error");

        assert!(matches!(absent, CredentialError::NoSuchProfile { .. }));
        let said = absent.to_string();
        assert!(said.contains("claude-code-bedrock-sso"), "{said}");
        // The alternatives, so nobody has to go and look them up to act on this.
        assert!(said.contains("work") && said.contains("personal"), "{said}");
    }

    /// The ordinary expired-session case, which is what a sign-in is for.
    #[test]
    fn a_profile_the_cli_does_have_still_gets_a_sign_in() {
        let known = Some(vec!["work".to_string()]);
        assert!(absent_from(Some("work"), known).is_none());
    }

    /// A CLI that could not be asked has not said the profile is missing, and a guess either way
    /// would be worse than the sign-in that explains itself.
    #[test]
    fn a_listing_that_could_not_be_read_does_not_withhold_a_sign_in() {
        assert!(absent_from(Some("work"), None).is_none());
    }

    /// With no profile named the default chain applies, and no list of profiles describes it.
    #[test]
    fn naming_no_profile_is_not_naming_a_missing_one() {
        assert!(absent_from(None, Some(vec!["work".to_string()])).is_none());
    }

    /// A machine with nothing configured needs different advice: there is no profile to name.
    #[test]
    fn a_machine_with_no_profiles_at_all_says_so() {
        let absent = absent_from(Some("work"), Some(Vec::new())).expect("an error");
        let said = absent.to_string();
        assert!(said.contains("none configured"), "{said}");
        assert!(said.contains("aws configure sso"), "{said}");
    }

    /// Set in a run of the test binary that has a stand-in `aws` first on `PATH`, to the directory
    /// the stand-in writes its calls into.
    #[cfg(unix)]
    const STAND_IN_SESSION: &str = "BRAVEBOT_TEST_STAND_IN_AWS_SESSION";

    /// What the stand-in prints for an export it refuses and for an export that succeeds.
    #[cfg(unix)]
    const EXPORT_REFUSED: &str = "echo refused >&2; exit 255";
    #[cfg(unix)]
    const EXPORT_GOOD: &str =
        "echo '{\"Version\":1,\"AccessKeyId\":\"AKIA\",\"SecretAccessKey\":\"x\"}'";

    /// What the stand-in prints for the profile listing: two profiles, or a failure.
    #[cfg(unix)]
    const LISTS_WORK_AND_PERSONAL: &str = "printf 'work\\npersonal\\n'";
    #[cfg(unix)]
    const LISTING_FAILS: &str = "echo no listing >&2; exit 1";

    /// Runs the test binary again as `test`, with an `aws` first on `PATH` that appends the
    /// arguments of each call to `calls` in the session directory and answers an export, the
    /// listing and a sign-in as given (a sign-in always succeeds). The run writes what each call
    /// under test returned to `results`. Returns the session directory.
    #[cfg(unix)]
    fn run_again_under_stand_in_aws(
        test: &str,
        name: &str,
        export: &str,
        listing: &str,
    ) -> PathBuf {
        use std::os::unix::fs::PermissionsExt;

        let session = fresh_directory(&format!("{name}-session"));
        let installed = fresh_directory(&format!("{name}-installed"));
        let aws = installed.join("aws");
        let script = format!(
            "#!/bin/sh\necho \"$*\" >> '{calls}'\ncase \"$1 $2\" in\n\
             \"configure export-credentials\") {export};;\n\
             \"configure list-profiles\") {listing};;\n\
             \"sso login\") : ;;\nesac\n",
            calls = session.join("calls").display()
        );
        std::fs::write(&aws, script).unwrap();
        std::fs::set_permissions(&aws, std::fs::Permissions::from_mode(0o755)).unwrap();
        let path = std::env::join_paths([
            installed.clone(),
            PathBuf::from("/usr/bin"),
            PathBuf::from("/bin"),
        ])
        .unwrap();

        // nosemgrep: rust.lang.security.current-exe.current-exe
        let child = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", test, "--test-threads=1", "--nocapture"])
            .env(STAND_IN_SESSION, &session)
            .env("PATH", &path)
            .output()
            .unwrap();

        let said = String::from_utf8_lossy(&child.stderr).into_owned();
        assert!(
            session.join("results").exists(),
            "the child did not finish the test: {said}"
        );
        assert!(child.status.success(), "{said}");
        session
    }

    #[cfg(unix)]
    fn calls_and_results(session: &Path) -> (String, String) {
        let read = |name: &str| std::fs::read_to_string(session.join(name)).unwrap();
        (read("calls"), read("results"))
    }

    /// A report on a profile the CLI does not list says so and names the ones it has, and the
    /// list comes from asking the CLI for it after the export is refused. An implementation that
    /// reports every refusal as a missing profile, one that never asks, and one that reads the
    /// export's error text instead of asking all fail: the stand-in's refusal says nothing about
    /// a profile, and the profile it lists is reported as refused.
    #[cfg(unix)]
    #[test]
    fn a_report_on_a_profile_the_cli_does_not_list_names_the_profiles_it_has() {
        const TEST: &str = "credentials::tests::a_report_on_a_profile_the_cli_does_not_list_names_the_profiles_it_has";

        if let Some(directory) = std::env::var_os(STAND_IN_SESSION) {
            let results = [
                format!("missing: {:?}", session(Some("missing"))),
                format!("work: {:?}", session(Some("work"))),
            ];
            std::fs::write(PathBuf::from(directory).join("results"), results.join("\n")).unwrap();
            return;
        }

        let directory = run_again_under_stand_in_aws(
            TEST,
            "credentials-report-profile",
            EXPORT_REFUSED,
            LISTS_WORK_AND_PERSONAL,
        );
        let (calls, results) = calls_and_results(&directory);
        assert_eq!(
            results,
            "missing: Err(NoSuchProfile { profile: \"missing\", available: [\"work\", \"personal\"] })\n\
             work: Err(Refused { detail: \"refused\" })"
        );
        // The listing follows each refused export and nothing is asked before one.
        assert_eq!(
            calls,
            "configure export-credentials --format process --profile missing\n\
             configure list-profiles\n\
             configure export-credentials --format process --profile work\n\
             configure list-profiles\n"
        );
    }

    /// No sign-in starts for a profile the CLI does not list, by either way in: the one a window
    /// can stop and the plain one, which reaches the sign-in itself. The profile the CLI lists
    /// does get its sign-in. An implementation that lists the profiles and then signs in anyway
    /// starts `sso login --profile missing`, which the recorded calls show.
    #[cfg(unix)]
    #[test]
    fn a_sign_in_for_a_profile_the_cli_does_not_list_never_runs_the_login() {
        const TEST: &str = "credentials::tests::a_sign_in_for_a_profile_the_cli_does_not_list_never_runs_the_login";

        if let Some(directory) = std::env::var_os(STAND_IN_SESSION) {
            let results = [
                format!(
                    "until missing: {:?}",
                    sign_in_if_needed_until(Some("missing"), |_| {}, &Stop::new())
                ),
                format!("login missing: {:?}", login(Some("missing"), |_| {})),
                format!(
                    "sign in missing: {:?}",
                    sign_in_if_needed(Some("missing"), |_| {})
                ),
                format!(
                    "until work: {:?}",
                    sign_in_if_needed_until(Some("work"), |_| {}, &Stop::new())
                ),
            ];
            std::fs::write(PathBuf::from(directory).join("results"), results.join("\n")).unwrap();
            return;
        }

        let directory = run_again_under_stand_in_aws(
            TEST,
            "credentials-sign-in-profile",
            EXPORT_REFUSED,
            LISTS_WORK_AND_PERSONAL,
        );
        let (calls, results) = calls_and_results(&directory);
        let absent = "NoSuchProfile { profile: \"missing\", available: [\"work\", \"personal\"] }";
        assert_eq!(
            results,
            format!(
                "until missing: Err(Failed({absent}))\n\
                 login missing: Err({absent})\n\
                 sign in missing: Err({absent})\n\
                 until work: Ok(())"
            )
        );
        assert_eq!(
            calls,
            "configure export-credentials --format process --profile missing\n\
             configure list-profiles\n\
             configure list-profiles\n\
             configure export-credentials --format process --profile missing\n\
             configure list-profiles\n\
             configure export-credentials --format process --profile work\n\
             configure list-profiles\n\
             sso login --profile work\n"
        );
    }

    /// A session the export shows to be good costs that export and nothing else, whether it is
    /// asked about for a report or before a sign-in. An implementation that lists the profiles
    /// before it exports, or on every check, adds a `configure list-profiles` call.
    #[cfg(unix)]
    #[test]
    fn a_good_session_costs_the_export_and_no_listing() {
        const TEST: &str = "credentials::tests::a_good_session_costs_the_export_and_no_listing";

        if let Some(directory) = std::env::var_os(STAND_IN_SESSION) {
            let results = [
                format!("report: {:?}", session(Some("good-report"))),
                format!(
                    "sign in: {:?}",
                    sign_in_if_needed_until(Some("good-sign-in"), |_| {}, &Stop::new())
                ),
            ];
            std::fs::write(PathBuf::from(directory).join("results"), results.join("\n")).unwrap();
            return;
        }

        let directory = run_again_under_stand_in_aws(
            TEST,
            "credentials-good-session",
            EXPORT_GOOD,
            LISTS_WORK_AND_PERSONAL,
        );
        let (calls, results) = calls_and_results(&directory);
        assert_eq!(results, "report: Ok(())\nsign in: Ok(())");
        assert_eq!(
            calls,
            "configure export-credentials --format process --profile good-report\n\
             configure export-credentials --format process --profile good-sign-in\n"
        );
    }

    /// A CLI that fails to list its profiles has not said any is missing, so the sign-in goes
    /// ahead and a report keeps the refusal it already had. An implementation that reads a failed
    /// listing as an empty one withholds the sign-in and reports no profiles configured.
    #[cfg(unix)]
    #[test]
    fn a_listing_the_cli_fails_to_give_does_not_withhold_the_sign_in() {
        const TEST: &str =
            "credentials::tests::a_listing_the_cli_fails_to_give_does_not_withhold_the_sign_in";

        if let Some(directory) = std::env::var_os(STAND_IN_SESSION) {
            let results = [
                format!("report: {:?}", session(Some("unlisted-one"))),
                format!(
                    "until: {:?}",
                    sign_in_if_needed_until(Some("unlisted-two"), |_| {}, &Stop::new())
                ),
                format!("login: {:?}", login(Some("unlisted-three"), |_| {})),
            ];
            std::fs::write(PathBuf::from(directory).join("results"), results.join("\n")).unwrap();
            return;
        }

        let directory = run_again_under_stand_in_aws(
            TEST,
            "credentials-listing-fails",
            EXPORT_REFUSED,
            LISTING_FAILS,
        );
        let (calls, results) = calls_and_results(&directory);
        assert_eq!(
            results,
            "report: Err(Refused { detail: \"refused\" })\nuntil: Ok(())\nlogin: Ok(())"
        );
        assert_eq!(
            calls,
            "configure export-credentials --format process --profile unlisted-one\n\
             configure list-profiles\n\
             configure export-credentials --format process --profile unlisted-two\n\
             configure list-profiles\n\
             sso login --profile unlisted-two\n\
             configure list-profiles\n\
             sso login --profile unlisted-three\n"
        );
    }

    /// A credential can stop working before the expiry it stated. Kept anyway, the check before
    /// every turn goes on answering yes from that stale note, so the sign-in a person can see never
    /// runs and each turn fails to a login reporting to nobody.
    #[test]
    fn a_session_shown_to_be_bad_is_no_longer_remembered_as_good() {
        let known = KnownGood::default();
        known.keep(Some("work"), Some(now() + 3_600));
        assert!(
            known.holds(Some("work"), now()),
            "a good export was not kept"
        );

        known.forget(Some("work"));
        assert!(
            !known.holds(Some("work"), now()),
            "a session proved bad was still remembered as good"
        );
    }

    fn a_credential() -> Credentials {
        Credentials {
            access_key_id: "AKIDEXAMPLE".to_string(),
            secret_access_key: Secret::new("example-secret".to_string()),
            session_token: None,
            expires_at: None,
        }
    }

    /// A request that proves a kept answer wrong has to drop it on the production path, not only
    /// through `KnownGood::forget`: without the call in `resolve_with` the next check repeats the
    /// stale yes and the sign-in never runs.
    #[test]
    fn a_refused_export_drops_the_kept_answer_before_the_sign_in() {
        let known = KnownGood::default();
        known.keep(Some("work"), Some(now() + 3_600));
        let held_at_sign_in = std::cell::Cell::new(true);

        let result = resolve_with(
            &known,
            Some("work"),
            |_| {
                Err(CredentialError::Refused {
                    detail: "expired".to_string(),
                })
            },
            |_| {
                held_at_sign_in.set(known.holds(Some("work"), now()));
                Err(CredentialError::Refused {
                    detail: "no browser".to_string(),
                })
            },
        );

        assert!(result.is_err());
        assert!(!held_at_sign_in.get(), "the answer outlived the refusal");
        assert!(!known.holds(Some("work"), now()));
    }

    /// Only the profile the request used is dropped, and a good export leaves the kept answer be.
    #[test]
    fn a_good_export_and_another_profiles_refusal_leave_a_kept_answer_alone() {
        let known = KnownGood::default();
        known.keep(Some("work"), Some(now() + 3_600));
        known.keep(Some("personal"), Some(now() + 3_600));

        let refused = resolve_with(
            &known,
            Some("work"),
            |_| {
                Err(CredentialError::Refused {
                    detail: "expired".to_string(),
                })
            },
            |_| {
                Err(CredentialError::Refused {
                    detail: String::new(),
                })
            },
        );
        assert!(refused.is_err());
        assert!(known.holds(Some("personal"), now()));

        let good = resolve_with(
            &known,
            Some("personal"),
            |_| Ok(a_credential()),
            |_| panic!("signed in though the export worked"),
        );
        assert!(good.is_ok());
        assert!(known.holds(Some("personal"), now()));
    }

    /// BACKEND-83: a profile the machine does not have is reported as unknown. Reported as a
    /// refused sign-in, it would hold the turn for a sign-in that cannot mend a mistyped name.
    #[test]
    fn an_unknown_profile_is_not_reported_as_a_refused_sign_in() {
        let known = || Some(vec!["work".to_string()]);
        assert!(matches!(
            unsigned(Some("wrok"), known()),
            CredentialError::NoSuchProfile { profile, .. } if profile == "wrok"
        ));
        assert!(matches!(
            unsigned(Some("work"), known()),
            CredentialError::Refused { .. }
        ));
    }

    /// Forgetting one profile must not forget another: a session is signed in to one and not the
    /// next, and they are asked about separately.
    #[test]
    fn forgetting_one_profile_leaves_the_others_alone() {
        let known = KnownGood::default();
        known.keep(Some("work"), Some(now() + 3_600));
        known.keep(Some("personal"), Some(now() + 3_600));

        known.forget(Some("work"));
        assert!(known.holds(Some("personal"), now()));
    }

    /// The shape the CLI's `--format process` actually emits, which is what this has to read.
    #[test]
    fn credentials_are_read_from_the_process_format() {
        let credentials = decode(&mut reply(
            br#"{"Version":1,"AccessKeyId":"AKIA","SecretAccessKey":"secret","SessionToken":"token"}"#,
        ))
        .expect("decoded");
        assert_eq!(credentials.access_key_id, "AKIA");
        assert_eq!(credentials.secret_access_key.expose(), "secret");
        assert_eq!(
            credentials.session_token.as_ref().map(Secret::expose),
            Some("token")
        );
    }

    /// Long-lived keys have no session token, and that is not a failure: it is what a plain access
    /// key in a credentials file looks like.
    #[test]
    fn long_lived_credentials_have_no_session_token() {
        let credentials = decode(&mut reply(
            br#"{"AccessKeyId":"AKIA","SecretAccessKey":"secret"}"#,
        ))
        .expect("decoded");
        assert!(credentials.session_token.is_none());
    }

    /// CRED-25: what would end a resolved credential, which the expiry does not say. The session
    /// token is what separates the two arrangements, and an expiry cannot stand in for it: the
    /// field is absent both for a long-lived key and for a session credential whose stated date
    /// this could not read, so a rule written over the expiry answers a leaked SSO credential with
    /// `aws iam delete-access-key`, for a key that does not exist, and leaves the live session
    /// running at its issuer.
    #[test]
    fn a_session_token_is_what_says_what_would_end_a_credential() {
        let session = decode(&mut reply(
            br#"{"AccessKeyId":"ASIA","SecretAccessKey":"secret","SessionToken":"token","Expiration":"not a date"}"#,
        ))
        .expect("decoded");
        assert!(
            session.expires_at.is_none(),
            "the fixture needs an expiry the decode could not read"
        );
        assert_eq!(session.held(), Held::AwsSession);

        let long_lived = decode(&mut reply(
            br#"{"AccessKeyId":"AKIA","SecretAccessKey":"secret"}"#,
        ))
        .expect("decoded");
        assert_eq!(long_lived.held(), Held::AwsAccessKey);

        // Deleting the key is the move somebody makes after a leak, and it is the one that leaves
        // a credential behind: STS has already handed out sessions under it that run to their own
        // expiry. The session credential has nothing under it in turn.
        assert!(long_lived.held().outlives_revocation());
        assert!(!session.held().outlives_revocation());
    }

    /// CRED-9: a session credential the CLI resolved is recorded at Held, because the export
    /// that renews it asks nobody. A session token and a stated expiry are what a record reading
    /// the value takes for a bounded credential, so the fixture carries both: what the clause
    /// asks is whether renewing needs authority this agent lacks, and the expiry does not answer
    /// it. Read at the site that decides the tier, so a record that turned on the session token
    /// fails here rather than at the line a person reads.
    #[test]
    fn a_session_this_program_re_mints_unaided_is_recorded_at_held() {
        let session = decode(&mut reply(
            br#"{"AccessKeyId":"ASIA","SecretAccessKey":"secret","SessionToken":"token","Expiration":"2026-09-05T03:04:02+00:00"}"#,
        ))
        .expect("decoded");
        assert!(
            session.expires_at.is_some(),
            "the fixture needs the stated lifetime the clause says does not decide the tier"
        );
        assert_eq!(
            session.held().tier(),
            bravebot_config::Tier::Held,
            "a session this program re-mints for itself is recorded above Held"
        );
    }

    /// The expiry is what lets a caller answer "is this still good" without running the CLI again,
    /// so it has to survive the decode rather than being dropped with the rest of the envelope.
    #[test]
    fn the_expiry_the_cli_reports_is_read_from_the_process_format() {
        let credentials = decode(&mut reply(
            br#"{"AccessKeyId":"AKIA","SecretAccessKey":"secret","Expiration":"2026-09-05T03:04:02+00:00"}"#,
        ))
        .expect("decoded");
        assert_eq!(credentials.expires_at, Some(1_788_577_442));
    }

    /// A credential with no stated expiry is the long-lived case, and saying so is not the same as
    /// saying it expired at the epoch: a caller reads `None` as "nothing here says when to re-ask".
    #[test]
    fn credentials_with_no_stated_expiry_report_none() {
        let credentials = decode(&mut reply(
            br#"{"AccessKeyId":"AKIA","SecretAccessKey":"secret"}"#,
        ))
        .expect("decoded");
        assert!(credentials.expires_at.is_none());
    }

    /// Checked against the dates the arithmetic gets wrong: the epoch itself, a leap day in a century
    /// year that is one, a leap day in an ordinary leap year, a year end, and the day after February
    /// in a century year that is not a leap year. A conversion error here hands back a credential
    /// after it stopped working, or re-runs the CLI every turn, and neither surfaces near this code.
    #[test]
    fn an_expiry_is_converted_to_the_instant_it_names() {
        for (text, seconds) in [
            ("1970-01-01T00:00:00Z", 0),
            ("2000-02-29T12:00:00Z", 951_825_600),
            ("2024-02-29T00:00:00Z", 1_709_164_800),
            ("2026-09-05T03:04:02+00:00", 1_788_577_442),
            ("2026-09-05T12:04:02+09:00", 1_788_577_442),
            ("2026-09-04T22:04:02-05:00", 1_788_577_442),
            ("2026-12-31T23:59:59Z", 1_798_761_599),
            ("2100-03-01T23:59:59Z", 4_107_628_799),
        ] {
            assert_eq!(expiry_seconds(text), Some(seconds), "{text}");
        }
    }

    /// The point of keeping the answer: a caller asking before every turn pays for the CLI once,
    /// rather than waiting most of a second between pressing Enter and seeing the line land.
    #[test]
    fn a_session_already_shown_to_be_good_is_not_asked_about_again() {
        let known = KnownGood::default();
        known.keep(Some("work"), Some(10_000));
        assert!(known.holds(Some("work"), 5_000));
    }

    /// The whole risk of keeping it. A session that has run out must send the next caller back to the
    /// CLI, or a turn is signed with a credential that expired and fails at the far end.
    #[test]
    fn a_session_that_has_run_out_is_asked_about_again() {
        let known = KnownGood::default();
        known.keep(Some("work"), Some(10_000));
        assert!(!known.holds(Some("work"), 10_000));
        assert!(!known.holds(Some("work"), 20_000));
    }

    /// Credentials handed over in their last moment are signed with after this returns, so the answer
    /// has to stop being yes before the expiry rather than at it.
    #[test]
    fn a_session_about_to_run_out_is_treated_as_already_gone() {
        let known = KnownGood::default();
        known.keep(Some("work"), Some(10_000));
        assert!(!known.holds(Some("work"), 10_000 - MARGIN));
        assert!(known.holds(Some("work"), 10_000 - MARGIN - 1));
    }

    /// One profile's session says nothing about another's. Answered from a single slot, signing in to
    /// one account would report every other one as good and skip the sign-in they need.
    #[test]
    fn one_profile_being_good_says_nothing_about_another() {
        let known = KnownGood::default();
        known.keep(Some("work"), Some(10_000));
        assert!(!known.holds(Some("personal"), 5_000));
        assert!(!known.holds(None, 5_000));
    }

    /// A default profile is a profile, and gets its own answer rather than sharing a named one's.
    #[test]
    fn the_default_profile_is_remembered_like_any_other() {
        let known = KnownGood::default();
        known.keep(None, Some(10_000));
        assert!(known.holds(None, 5_000));
        assert!(!known.holds(Some("work"), 5_000));
    }

    /// Nothing is kept for an export that did not say when it expires, so those callers re-ask. A
    /// stand-in lifetime here would be a guess reported as the credential's own word.
    #[test]
    fn a_session_with_no_stated_expiry_is_not_kept() {
        let known = KnownGood::default();
        known.keep(Some("work"), None);
        assert!(!known.holds(Some("work"), 0));
    }

    /// The CLI states UTC, but a value in another zone names a different instant. Read as UTC, a
    /// `+09:00` expiry is nine hours late and keeps a session marked good after it ran out. A value
    /// that states no zone is not read, so the CLI is asked again.
    #[test]
    fn an_expiry_in_another_zone_is_read_as_the_instant_it_names() {
        assert_eq!(
            expiry_seconds("2026-09-05T12:04:02+09:00"),
            Some(1_788_577_442)
        );
        assert_eq!(expiry_seconds("2026-09-05T03:04:02"), None);
    }

    /// An unreadable expiry must not become a confident date. Read as one, a garbled value either
    /// pins a session as good long after it expired or forces the CLI on every turn.
    #[test]
    fn an_expiry_that_is_not_the_expected_shape_is_not_guessed_at() {
        for text in [
            "",
            "not a date",
            "2026-09-05",
            "2026/09/05T03:04:02Z",
            "2026-09-05 03:04:02Z",
            "2026-13-05T03:04:02Z",
            "2026-09-32T03:04:02Z",
            "2026-09-05T24:04:02Z",
            "2026-09-05T03:60:02Z",
            "xxxx-09-05T03:04:02Z",
            "2026-09-05T03:04:02",
        ] {
            assert_eq!(expiry_seconds(text), None, "{text} was read as a date");
        }
    }

    /// Signing with half a credential produces a signature that is rejected far from the cause, so
    /// an incomplete answer has to fail here instead.
    #[test]
    fn an_incomplete_answer_is_refused() {
        for body in [
            &br#"{}"#[..],
            &br#"{"AccessKeyId":"AKIA"}"#[..],
            &br#"{"SecretAccessKey":"secret"}"#[..],
            &br#"{"AccessKeyId":"","SecretAccessKey":"secret"}"#[..],
            &br#"{"AccessKeyId":"AKIA","SecretAccessKey":""}"#[..],
        ] {
            assert!(
                matches!(
                    decode(&mut reply(body)),
                    Err(CredentialError::Undecodable { .. })
                ),
                "{} was read as credentials",
                String::from_utf8_lossy(body)
            );
        }
    }

    #[test]
    fn output_that_is_not_json_is_refused() {
        assert!(matches!(
            decode(&mut reply(b"could not connect to the endpoint")),
            Err(CredentialError::Undecodable { .. })
        ));
    }

    /// The decode error is the one most likely to be pasted into an issue, and on the success path
    /// the same bytes hold a live secret. It must not quote what it was given.
    #[test]
    fn a_decode_failure_does_not_quote_the_credentials_it_was_given() {
        let body = br#"{"AccessKeyId":"AKIA","SecretAccessKey":"a-live-secret","Oops":}"#;
        let message = match decode(&mut reply(body)) {
            Err(e) => e.to_string(),
            Ok(_) => panic!("should not have decoded"),
        };
        assert!(!message.contains("a-live-secret"), "leaked: {message}");
    }

    /// Printing a resolved credential is the reflex when a signature is rejected, and these are
    /// live keys.
    #[test]
    fn debugging_resolved_credentials_does_not_leak_them() {
        let credentials = decode(&mut reply(
            br#"{"AccessKeyId":"AKIAREAL","SecretAccessKey":"a-live-secret","SessionToken":"a-live-token"}"#,
        ))
        .expect("decoded");
        let shown = format!("{credentials:?}");
        assert!(!shown.contains("a-live-secret"), "leaked: {shown}");
        assert!(!shown.contains("a-live-token"), "leaked: {shown}");
        assert!(!shown.contains("AKIAREAL"), "leaked: {shown}");
    }

    /// The reply is the credential in plain text, in a buffer this program owns for as long as it
    /// holds it, and a reply that could not be read holds the credential just as a good one does.
    ///
    /// Both directions, because clearing on the way out of a successful read is the arrangement
    /// that looks finished and is not: the CLI answers with the key whether or not what follows
    /// it parses, and a truncated answer is the ordinary case for a pipe that closed early.
    #[test]
    fn the_bytes_a_reply_was_read_from_are_cleared_whatever_the_read_answered() {
        let mut good = reply(br#"{"AccessKeyId":"AKIA","SecretAccessKey":"a-live-secret"}"#);
        let length = good.len();
        decode(&mut good).expect("decoded");
        assert_eq!(
            good,
            vec![0u8; length],
            "the reply is still in the buffer it was read from"
        );

        let mut truncated = reply(br#"{"AccessKeyId":"AKIA","SecretAccessKey":"a-live-secret"#);
        let length = truncated.len();
        decode(&mut truncated).expect_err("should not have decoded");
        assert_eq!(
            truncated,
            vec![0u8; length],
            "a reply the read refused is still in the buffer it was read from"
        );
    }

    /// The parse makes a second copy of the credential, in a string the caller never sees.
    ///
    /// The value has to stay a string of the same length for the bytes to have been written over:
    /// assigning null over it drops the string instead, and dropping it is what leaves the
    /// credential where the allocator can hand it on.
    #[test]
    fn scrubbing_a_parsed_reply_overwrites_the_credential_rather_than_dropping_it() {
        let secret = "a-live-secret";
        let mut parsed = Parsed(serde_json::json!({
            "AccessKeyId": "AKIA",
            "SecretAccessKey": secret,
        }));

        parsed.scrub();

        assert_eq!(
            parsed.0["SecretAccessKey"].as_str().expect("a string"),
            "\0".repeat(secret.len()),
            "the credential is still in the buffer the parse put it in"
        );
    }

    /// A missing CLI cannot be fixed by signing in, so it says something different. Reporting it as
    /// an expired session would send someone to a browser that cannot help.
    #[test]
    fn a_missing_cli_is_reported_as_a_missing_cli() {
        let message = CredentialError::NotInstalled.to_string();
        assert!(message.contains("not installed"), "{message}");
        assert!(!message.contains("sso login"), "{message}");
    }

    /// The remedy for an expired session is a browser, and the message is where someone finds that
    /// out.
    #[test]
    fn a_refusal_names_the_command_that_fixes_it() {
        let message = CredentialError::Refused {
            detail: "the SSO session has expired".to_string(),
        }
        .to_string();
        assert!(message.contains("aws sso login"), "{message}");
    }

    /// Failures arrive with the useful sentence first and a stack of context after it, and this
    /// ends up on someone's screen.
    #[test]
    fn only_the_first_line_of_a_failure_is_reported() {
        let reported = first_line(b"the session has expired\nplus a long trace\nand more");
        assert_eq!(reported, "the session has expired");
    }

    #[test]
    fn a_silent_failure_still_says_something() {
        assert!(!first_line(b"").is_empty());
        assert!(!first_line(b"   \n  \n").is_empty());
    }

    /// A single line of runaway output must not become the whole message.
    #[test]
    fn a_very_long_failure_is_bounded() {
        assert!(first_line("x".repeat(10_000).as_bytes()).chars().count() <= 200);
    }

    /// A shell standing in for the CLI: it prints what the CLI prints, then waits, with a worker of
    /// its own holding the same output open, as the installed CLI's forked worker does.
    #[cfg(unix)]
    fn a_waiting_cli(pid_file: &Path) -> Command {
        let mut command = Command::new("/bin/sh");
        command.args([
            "-c",
            "echo 'https://device.sso.us-east-1.amazonaws.com/'; echo 'ABCD-EFGH'; sleep 60 & echo $! > \"$0\"; wait",
        ]);
        command.arg(pid_file);
        command
    }

    #[cfg(unix)]
    fn alive(pid: i32) -> bool {
        rustix::process::Pid::from_raw(pid)
            .is_some_and(|pid| rustix::process::test_kill_process(pid).is_ok())
    }

    /// A stop while the CLI waits for the browser ends the sign-in cancelled, and ends the CLI and
    /// what it started along with it, without waiting for either to close its output.
    #[cfg(unix)]
    #[test]
    fn a_stop_while_the_cli_waits_kills_it_and_its_worker() {
        let directory = fresh_directory("credentials-stop-waiting");
        let pid_file = directory.join("worker");
        let stop = std::sync::Arc::new(Stop::new());
        let (said, heard) = mpsc::channel();
        let running = {
            let stop = std::sync::Arc::clone(&stop);
            let command = a_waiting_cli(&pid_file);
            std::thread::spawn(move || login_until(command, |line| drop(said.send(line)), &stop))
        };
        let lines: Vec<String> = heard.iter().take(2).collect();
        assert_eq!(
            lines,
            ["https://device.sso.us-east-1.amazonaws.com/", "ABCD-EFGH"]
        );
        let worker = loop {
            if let Some(pid) = std::fs::read_to_string(&pid_file)
                .ok()
                .and_then(|text| text.trim().parse::<i32>().ok())
            {
                break pid;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        };
        assert!(alive(worker));

        let asked = std::time::Instant::now();
        stop.stop();
        let ended = running.join().unwrap();

        assert!(matches!(ended, Err(Stopped::Cancelled)), "{ended:?}");
        assert!(asked.elapsed() < std::time::Duration::from_secs(5));
        let gone = (0..200).any(|_| {
            std::thread::sleep(std::time::Duration::from_millis(10));
            !alive(worker)
        });
        assert!(gone, "the worker outlived the stop");
        assert!(stop.lock().child.is_none(), "the CLI was not waited for");
    }

    /// A stop that came first starts nothing.
    #[cfg(unix)]
    #[test]
    fn a_stop_before_the_cli_starts_starts_nothing() {
        let directory = fresh_directory("credentials-stop-first");
        let pid_file = directory.join("worker");
        let stop = Stop::new();
        stop.stop();
        let ended = login_until(a_waiting_cli(&pid_file), |_| {}, &stop);
        assert!(matches!(ended, Err(Stopped::Cancelled)), "{ended:?}");
        std::thread::sleep(std::time::Duration::from_millis(200));
        assert!(!pid_file.exists());
    }

    /// A CLI that finishes is the sign-in's answer, every line it wrote is passed on, and a stop
    /// after that changes nothing.
    #[cfg(unix)]
    #[test]
    fn a_cli_that_finishes_is_the_answer_whether_or_not_it_succeeded() {
        let mut lines = Vec::new();
        let stop = Stop::new();
        let mut finishing = Command::new("/bin/sh");
        finishing.args(["-c", "echo one; echo two >&2"]);
        assert!(login_until(finishing, |line| lines.push(line), &stop).is_ok());
        lines.sort();
        assert_eq!(lines, ["one", "two"]);
        stop.stop();

        let mut failing = Command::new("/bin/sh");
        failing.args(["-c", "exit 3"]);
        let ended = login_until(failing, |_| {}, &Stop::new());
        assert!(
            matches!(ended, Err(Stopped::Failed(CredentialError::Refused { .. }))),
            "{ended:?}"
        );
    }
}
