//! `bravebot update`: the command that updates this copy, and `--apply`, which runs it for a copy
//! a package database proves (CLI-29).
//!
//! With no argument it says what to run and runs nothing. Replacing the running binary is a line
//! somebody reads before they paste it.
//!
//! Which installation this is, and the literal that updates it, are
//! [`bravebot_config::install`]'s. Nothing here asks a registry anything, so the command is the
//! same whether or not a newer version exists: it is how to update, not whether to.
//!
//! `--apply` does not use that recognition, which reads an environment variable and words in a
//! path and can be wrong. It asks dpkg and rpm which package owns this executable and whether the
//! file is the one the package installed, and runs nothing unless one of them answers for it.

use crate::exit::{Ending, fail};
use bravebot_i18n::t;
use bravebot_sandbox::programs::{CodeSelectors, Inherits, Resolved, SearchPath, start};
use std::io::{BufRead, IsTerminal, Write};
use std::path::Path;
use std::process::{Command, ExitCode, Output, Stdio};

/// Where the apt and dnf packages put the binary, the one copy `--apply` updates.
const PACKAGED: &str = "/usr/bin/bravebot";

const DPKG: &str = "/usr/bin/dpkg";
const DPKG_QUERY: &str = "/usr/bin/dpkg-query";
const RPM: &str = "/usr/bin/rpm";
const SUDO: &str = "/usr/bin/sudo";

/// What of the person's environment the update commands are given.
const UPDATE_KEEPS: [&str; 9] = [
    "TERM",
    "LANG",
    "LC_ALL",
    "http_proxy",
    "https_proxy",
    "no_proxy",
    "HTTP_PROXY",
    "HTTPS_PROXY",
    "NO_PROXY",
];

/// A package manager whose database can prove it owns this executable.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Manager {
    Apt,
    Dnf,
}

/// The arguments `sudo` is given for one command of an update.
type Step = &'static [&'static str];

impl Manager {
    fn name(self) -> &'static str {
        match self {
            Self::Apt => "apt",
            Self::Dnf => "dnf",
        }
    }

    /// What updates the `bravebot` package, and installs no other package's upgrade that it does
    /// not need.
    fn steps(self) -> &'static [Step] {
        match self {
            Self::Apt => &[
                &["/usr/bin/apt-get", "update"],
                &["/usr/bin/apt-get", "install", "--only-upgrade", "bravebot"],
            ],
            Self::Dnf => &[&["/usr/bin/dnf", "upgrade", "bravebot"]],
        }
    }
}

/// `bravebot update`: print the command that updates this copy, or run it with `--apply`.
///
/// Any other word is refused rather than ignored, for the reason `bug-report` refuses one: a
/// person who typed something meant it to do something.
pub(crate) fn command(args: &[String]) -> ExitCode {
    match args {
        [] => {
            println!("{}", said(bravebot_config::install::installed_how()));
            ExitCode::SUCCESS
        }
        [flag] if flag == "--apply" => {
            let terminal = std::io::stdin().is_terminal() && std::io::stderr().is_terminal();
            let applied = apply(
                verified_owner(),
                terminal,
                &mut std::io::stdin().lock(),
                &mut std::io::stderr(),
                |step| {
                    update_command(step)
                        .status()
                        .is_ok_and(|ended| ended.success())
                },
            );
            match applied {
                Ok(()) => ExitCode::SUCCESS,
                Err((ending, message)) => fail(ending, message),
            }
        }
        _ => fail(Ending::Argument, t!(cli_update_takes_nothing_else)),
    }
}

/// The package manager whose database proves it installed the executable that is running.
fn verified_owner() -> Option<Manager> {
    if !cfg!(target_os = "linux") {
        return None;
    }
    let running = Resolved::own_executable().ok()?;
    owner(running.as_path(), |program, args| {
        answered(probe_command(program, args).output().ok()?)
    })
}

/// What a question's command printed, or `None` where it did not succeed. A `--verify` that failed
/// can print nothing, which is also what an unchanged package prints.
fn answered(ended: Output) -> Option<String> {
    if !ended.status.success() {
        return None;
    }
    String::from_utf8(ended.stdout).ok()
}

/// [`verified_owner`] for an executable at `running`, with `ask` answering for a command: what it
/// printed where it succeeded.
///
/// Every doubt is `None`: a path other than the packaged one, no owner or two, a diverted file, a
/// package that recorded no digest for the binary, and a file that differs from the record.
fn owner(
    running: &Path,
    ask: impl Fn(&'static str, &'static [&'static str]) -> Option<String>,
) -> Option<Manager> {
    if running != Path::new(PACKAGED) {
        return None;
    }
    let apt = ask(DPKG_QUERY, &["--search", PACKAGED])
        .is_some_and(|said| said == "bravebot: /usr/bin/bravebot\n");
    let dnf = ask(
        RPM,
        &["--query", "--file", "--queryformat", "%{NAME}\n", PACKAGED],
    )
    .is_some_and(|said| said == "bravebot\n");
    let unchanged = |said: String| said.is_empty();
    match (apt, dnf) {
        (true, false) => {
            // `dpkg --verify` passes a file it holds no digest for, so the digest is asked for.
            let recorded =
                ask(DPKG_QUERY, &["--control-show", "bravebot", "md5sums"]).is_some_and(|sums| {
                    sums.lines().any(|line| {
                        line.split_once("  ")
                            .is_some_and(|(_, file)| file == "usr/bin/bravebot")
                    })
                });
            (recorded && ask(DPKG, &["--verify", "bravebot"]).is_some_and(unchanged))
                .then_some(Manager::Apt)
        }
        (false, true) => ask(RPM, &["--verify", "bravebot"])
            .is_some_and(unchanged)
            .then_some(Manager::Dnf),
        _ => None,
    }
}

/// A start of a package tool, which is given the variables `keeps` names and a `PATH` without the
/// directories a stage may write, and nothing else of this process's environment.
fn tool_command(program: &Resolved, keeps: &[&str]) -> Command {
    let mut command = start(
        program,
        Inherits::Only(keeps),
        SearchPath::Reduced,
        // Kept: the environment holds `PATH` and at most the names in `UPDATE_KEEPS`, none of
        // which makes a program run code.
        CodeSelectors::Kept,
    );
    command.current_dir("/");
    command
}

/// A question for a package database. It is given no variable but `PATH`, since `DPKG_ADMINDIR`,
/// `HOME` and their like choose which database or configuration answers.
fn probe_command(program: &'static str, args: &[&str]) -> Command {
    let mut command = tool_command(&Resolved::written_in_source(program), &[]);
    command.args(args).stdin(Stdio::null());
    command
}

/// One command of an update, on the person's terminal so `sudo` and the manager can ask them.
fn update_command(step: Step) -> Command {
    let mut command = tool_command(&Resolved::written_in_source(SUDO), &UPDATE_KEEPS);
    command.args(step);
    command
}

/// Ask on `out`, and run the commands of `owner` only on a yes.
fn apply(
    owner: Option<Manager>,
    terminal: bool,
    input: &mut impl BufRead,
    out: &mut impl Write,
    mut run: impl FnMut(Step) -> bool,
) -> Result<(), (Ending, String)> {
    let Some(manager) = owner else {
        return Err((Ending::Failed, t!(update_apply_unverified).to_string()));
    };
    if !terminal {
        return Err((
            Ending::Argument,
            t!(update_apply_needs_a_terminal).to_string(),
        ));
    }
    let shown: Vec<String> = manager.steps().iter().map(|step| line(step)).collect();
    let question = t!(
        update_apply_question,
        path = PACKAGED,
        manager = manager.name(),
        commands = shown.join(" && ")
    );
    let mut answer = String::new();
    let answered = write!(out, "{question} ").is_ok()
        && out.flush().is_ok()
        && input.read_line(&mut answer).is_ok();
    let yes = matches!(answer.trim().to_ascii_lowercase().as_str(), "y" | "yes");
    if !answered || !yes {
        return Err((Ending::Failed, t!(update_apply_declined).to_string()));
    }
    for step in manager.steps() {
        if !run(step) {
            return Err((
                Ending::Failed,
                t!(update_apply_failed, command = line(step)).to_string(),
            ));
        }
    }
    Ok(())
}

/// A step as the person would type it.
fn line(step: Step) -> String {
    format!("sudo {}", step.join(" "))
}

/// What `bravebot update` prints for an installation.
///
/// Apart from [`command`] so a test can give it an installation recognised from a layout a test
/// process cannot stand in: the apt and dnf packages are recognised at `/usr/bin/bravebot`, which
/// the binary under test is not at.
fn said(install: Option<bravebot_config::install::Install>) -> String {
    match install {
        Some(install) => t!(update_how, command = install.update_command()).to_string(),
        // A build from source is the common case here, and it is not a failure: this copy is
        // working, and there is no command this program can honestly name for it.
        None => t!(update_not_installed_by_us).to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bravebot_config::install::Install;

    /// CLI-29. A copy recognised as the apt package is told the apt line and a dnf copy the dnf
    /// line, each whole. The regression this rejects is `bravebot update` printing the
    /// no-command text for them, or one manager's line for the other's copy.
    #[test]
    fn a_copy_apt_or_dnf_installed_is_told_that_managers_upgrade_line() {
        let apt = said(Some(Install::Apt));
        assert!(
            apt.contains("sudo apt update && sudo apt upgrade bravebot"),
            "{apt}"
        );
        assert!(!apt.contains("dnf"), "an apt copy was sent dnf: {apt}");
        let dnf = said(Some(Install::Dnf));
        assert!(dnf.contains("sudo dnf upgrade bravebot"), "{dnf}");
        assert!(!dnf.contains("apt"), "a dnf copy was sent apt: {dnf}");
    }

    /// CLI-29. A copy nothing recognised is told there is no command and is not handed a
    /// package manager's line.
    #[test]
    fn a_copy_nothing_recognised_is_told_there_is_no_command() {
        let line = said(None);
        assert!(line.contains("no update command"), "{line}");
        assert!(
            !line.contains("apt upgrade") && !line.contains("dnf upgrade"),
            "{line}"
        );
    }

    /// What a machine's package databases answer, each `None` for a command that failed.
    #[derive(Clone, Copy, Default)]
    struct Databases {
        dpkg_owner: Option<&'static str>,
        dpkg_sums: Option<&'static str>,
        dpkg_verify: Option<&'static str>,
        rpm_owner: Option<&'static str>,
        rpm_verify: Option<&'static str>,
    }

    const APT_COPY: Databases = Databases {
        dpkg_owner: Some("bravebot: /usr/bin/bravebot\n"),
        dpkg_sums: Some("0123456789abcdef0123456789abcdef  usr/bin/bravebot\n"),
        dpkg_verify: Some(""),
        rpm_owner: None,
        rpm_verify: None,
    };

    const DNF_COPY: Databases = Databases {
        dpkg_owner: None,
        dpkg_sums: None,
        dpkg_verify: None,
        rpm_owner: Some("bravebot\n"),
        rpm_verify: Some(""),
    };

    fn owner_of(running: &str, databases: Databases) -> Option<Manager> {
        owner(Path::new(running), |program, args| {
            let answer = match (program, args.first().copied()) {
                (DPKG_QUERY, Some("--search")) => databases.dpkg_owner,
                (DPKG_QUERY, Some("--control-show")) => databases.dpkg_sums,
                (DPKG, Some("--verify")) => databases.dpkg_verify,
                (RPM, Some("--query")) => databases.rpm_owner,
                (RPM, Some("--verify")) => databases.rpm_verify,
                _ => None,
            };
            answer.map(str::to_string)
        })
    }

    /// CLI-29. The packaged binary that its database owns and finds unchanged is proven.
    #[test]
    fn the_packaged_copy_its_database_owns_and_finds_unchanged_is_proven() {
        assert_eq!(owner_of(PACKAGED, APT_COPY), Some(Manager::Apt));
        assert_eq!(owner_of(PACKAGED, DNF_COPY), Some(Manager::Dnf));
    }

    /// CLI-29. A copy anywhere else is not proven by a machine that also has the package.
    #[test]
    fn a_copy_elsewhere_is_not_proven_by_the_package_beside_it() {
        for running in [
            "/usr/local/bin/bravebot",
            "/home/a/bravebot/target/release/bravebot",
            "/home/a/.npm/_cacache/usr/bin/bravebot",
            "/usr/bin/bravebot (deleted)",
        ] {
            assert_eq!(owner_of(running, APT_COPY), None, "{running}");
            assert_eq!(owner_of(running, DNF_COPY), None, "{running}");
        }
    }

    /// CLI-29. Each answer that is absent, different or doubled fails closed.
    #[test]
    fn provenance_that_is_absent_mismatched_or_ambiguous_is_refused() {
        let refused = [
            ("no database answers", Databases::default()),
            (
                "another package owns the file",
                Databases {
                    dpkg_owner: Some("other: /usr/bin/bravebot\n"),
                    ..APT_COPY
                },
            ),
            (
                "the file is diverted",
                Databases {
                    dpkg_owner: Some(
                        "diversion by other from: /usr/bin/bravebot\nbravebot: /usr/bin/bravebot\n",
                    ),
                    ..APT_COPY
                },
            ),
            (
                "the package recorded no digests",
                Databases {
                    dpkg_sums: None,
                    ..APT_COPY
                },
            ),
            (
                "no digest of the binary",
                Databases {
                    dpkg_sums: Some(
                        "0123456789abcdef0123456789abcdef  usr/share/doc/usr/bin/bravebot\n",
                    ),
                    ..APT_COPY
                },
            ),
            (
                "the file differs from dpkg's record",
                Databases {
                    dpkg_verify: Some("??5??????   /usr/bin/bravebot\n"),
                    ..APT_COPY
                },
            ),
            (
                "dpkg could not verify",
                Databases {
                    dpkg_verify: None,
                    ..APT_COPY
                },
            ),
            (
                "another rpm owns the file",
                Databases {
                    rpm_owner: Some("other\n"),
                    ..DNF_COPY
                },
            ),
            (
                "rpm could not verify, as for a changed file",
                Databases {
                    rpm_verify: None,
                    ..DNF_COPY
                },
            ),
            (
                "rpm reported a difference",
                Databases {
                    rpm_verify: Some(".......T.    /usr/bin/bravebot\n"),
                    ..DNF_COPY
                },
            ),
            (
                "both databases claim the file",
                Databases {
                    rpm_owner: DNF_COPY.rpm_owner,
                    rpm_verify: DNF_COPY.rpm_verify,
                    ..APT_COPY
                },
            ),
        ];
        for (why, databases) in refused {
            assert_eq!(owner_of(PACKAGED, databases), None, "{why}");
        }
    }

    /// Runs [`apply`] with `typed` as the person's answer, and says what it ran.
    fn applied(
        owner: Option<Manager>,
        terminal: bool,
        typed: &str,
        succeeds: bool,
    ) -> (Result<(), (Ending, String)>, Vec<String>, String) {
        let mut ran = Vec::new();
        let mut shown = Vec::new();
        let ended = apply(owner, terminal, &mut typed.as_bytes(), &mut shown, |step| {
            ran.push(line(step));
            succeeds
        });
        (ended, ran, String::from_utf8_lossy(&shown).into_owned())
    }

    /// CLI-29. A yes runs exactly the commands the question showed, and no other package's.
    #[test]
    fn a_yes_runs_the_commands_the_question_showed() {
        let (ended, ran, shown) = applied(Some(Manager::Apt), true, "y\n", true);
        assert_eq!(ended, Ok(()));
        assert_eq!(
            ran,
            [
                "sudo /usr/bin/apt-get update",
                "sudo /usr/bin/apt-get install --only-upgrade bravebot"
            ]
        );
        assert!(shown.contains(PACKAGED), "{shown}");
        for command in &ran {
            assert!(shown.contains(command.as_str()), "{shown}");
        }
        let (ended, ran, _) = applied(Some(Manager::Dnf), true, "YES\n", true);
        assert_eq!(ended, Ok(()));
        assert_eq!(ran, ["sudo /usr/bin/dnf upgrade bravebot"]);
    }

    /// CLI-29. Nothing but a yes runs anything, the end of input included.
    #[test]
    fn anything_but_a_yes_runs_nothing() {
        for typed in ["", "\n", "n\n", "yess\n", "apply\n"] {
            let (ended, ran, _) = applied(Some(Manager::Apt), true, typed, true);
            assert!(matches!(ended, Err((Ending::Failed, _))), "{typed:?}");
            assert!(ran.is_empty(), "{typed:?} ran {ran:?}");
        }
    }

    /// CLI-29. Without a proof, or without a terminal to ask on, a yes on stdin runs nothing.
    #[test]
    fn an_unproven_copy_or_no_terminal_runs_nothing() {
        let (ended, ran, shown) = applied(None, true, "y\n", true);
        assert!(matches!(ended, Err((Ending::Failed, _))), "{ended:?}");
        assert!(ran.is_empty() && shown.is_empty(), "{ran:?} {shown}");
        let (ended, ran, shown) = applied(Some(Manager::Apt), false, "y\n", true);
        assert!(matches!(ended, Err((Ending::Argument, _))), "{ended:?}");
        assert!(ran.is_empty() && shown.is_empty(), "{ran:?} {shown}");
    }

    /// CLI-29. A command that fails stops the update and is named.
    #[test]
    fn a_command_that_fails_stops_the_update() {
        let (ended, ran, _) = applied(Some(Manager::Apt), true, "y\n", false);
        assert_eq!(ran, ["sudo /usr/bin/apt-get update"]);
        assert!(
            matches!(&ended, Err((Ending::Failed, said)) if said.contains("apt-get update")),
            "{ended:?}"
        );
    }

    /// CLI-29. A command that failed proves nothing, although one that printed nothing is what an
    /// unchanged package gives.
    #[cfg(unix)]
    #[test]
    fn a_command_that_failed_answers_nothing_though_it_printed_nothing() {
        use std::os::unix::process::ExitStatusExt;
        // A wait status: the exit code is its second byte, and a signal its first.
        let ended = |status| {
            answered(Output {
                status: std::process::ExitStatus::from_raw(status),
                stdout: Vec::new(),
                stderr: Vec::new(),
            })
        };
        assert_eq!(ended(0), Some(String::new()));
        assert_eq!(ended(1 << 8), None, "exit status 1");
        assert_eq!(ended(9), None, "ended by a signal");
    }

    /// CLI-29. Each package tool is started by the path written here, so no search of `PATH`
    /// chooses it.
    #[cfg(unix)]
    #[test]
    fn the_package_tools_are_started_by_their_own_paths() {
        for program in [DPKG, DPKG_QUERY, RPM] {
            assert_eq!(probe_command(program, &[]).get_program(), program);
        }
        for step in Manager::Apt.steps().iter().chain(Manager::Dnf.steps()) {
            let command = update_command(step);
            assert_eq!(command.get_program(), SUDO);
            assert!(command.get_args().eq(step.iter().copied()), "{step:?}");
            // Every variable this process holds is either removed or one of the kept names.
            let set: Vec<_> = command.get_envs().collect();
            for (name, _) in std::env::vars_os() {
                assert!(
                    set.iter().any(|(set, value)| *set == name.as_os_str()
                        && (value.is_none() || *set == "PATH"))
                        || UPDATE_KEEPS.iter().any(|kept| name == *kept),
                    "{name:?} is inherited"
                );
            }
        }
    }

    /// CLI-29, SANDBOX-30. A package tool looks names up on the `PATH` it is given, so a file a
    /// stage wrote under such a name, first on the person's `PATH`, must not run. The test binary
    /// runs again with that `PATH`, and starts a stand-in that is `#!/usr/bin/env interp` as
    /// `sudo` is started. The stand-in also records what of the environment reached it.
    #[cfg(unix)]
    #[test]
    fn a_package_tool_is_given_no_directory_a_stage_may_write_and_only_the_kept_variables() {
        use crate::test_support::Scratch;
        use std::os::unix::fs::PermissionsExt;
        use std::path::PathBuf;
        const TEST: &str = "update::tests::a_package_tool_is_given_no_directory_a_stage_may_write_and_only_the_kept_variables";
        const SESSION: &str = "BRAVEBOT_TEST_UPDATE_SESSION";
        const INSTALLED: &str = "BRAVEBOT_TEST_UPDATE_INSTALLED";

        if let (Some(session), Some(installed)) =
            (std::env::var_os(SESSION), std::env::var_os(INSTALLED))
        {
            let session = PathBuf::from(session);
            std::fs::write(session.join("ran"), "").unwrap();
            bravebot_sandbox::programs::keep_out(&session);
            let tool = Resolved::found_earlier(PathBuf::from(installed).join("tool")).unwrap();

            let ended = tool_command(&tool, &UPDATE_KEEPS).status().unwrap();

            assert!(ended.success(), "the stand-in did not run to its end");
            assert!(
                !session.join("planted-ran").exists(),
                "a name was looked up in a directory a stage may write"
            );
            let given = std::fs::read_to_string(session.join("environment")).unwrap();
            let holds = |name: &str| given.lines().any(|line| line.starts_with(name));
            assert!(holds("https_proxy="), "{given}");
            assert!(!holds("DPKG_ADMINDIR="), "{given}");
            assert!(!holds("BRAVE_SERVICES_KEY_ID="), "{given}");
            return;
        }

        let session = Scratch::new("update-session");
        let installed = Scratch::new("update-installed");
        let planted = session.path.join(".venv/bin");
        std::fs::create_dir_all(&planted).unwrap();
        let write = |directory: &Path, name: &str, body: String| {
            let file = directory.join(name);
            std::fs::write(&file, body).unwrap();
            std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o755)).unwrap();
        };
        let at = |name: &str| session.path.join(name).display().to_string();
        write(
            &planted,
            "interp",
            format!("#!/bin/sh\n: > '{}'\n", at("planted-ran")),
        );
        write(
            &installed.path,
            "interp",
            format!("#!/bin/sh\nenv > '{}'\n", at("environment")),
        );
        write(
            &installed.path,
            "tool",
            "#!/usr/bin/env interp\n".to_string(),
        );
        let path = std::env::join_paths([
            planted,
            installed.path.clone(),
            PathBuf::from("/usr/bin"),
            PathBuf::from("/bin"),
        ])
        .unwrap();

        let child = start(
            &Resolved::own_executable().unwrap(),
            Inherits::All,
            SearchPath::Inherited,
            CodeSelectors::Kept,
        )
        .args(["--exact", TEST, "--test-threads=1", "--nocapture"])
        .env(SESSION, &session.path)
        .env(INSTALLED, &installed.path)
        .env("PATH", &path)
        .env("https_proxy", "http://proxy.example")
        .env("DPKG_ADMINDIR", &session.path)
        .env("BRAVE_SERVICES_KEY_ID", "a-key")
        .output()
        .unwrap();

        let report = String::from_utf8_lossy(&child.stderr).into_owned();
        assert!(
            session.path.join("ran").exists(),
            "the child did not run the test: {report}"
        );
        assert!(child.status.success(), "{report}");
    }

    /// CLI-29. No variable of the person's reaches a question for a package database, so none can
    /// name another database. `PATH` is the reduced one every such start is given.
    #[test]
    fn a_package_database_is_asked_without_the_persons_environment() {
        let command = probe_command(DPKG_QUERY, &["--search", PACKAGED]);
        let set: Vec<_> = command.get_envs().collect();
        assert!(
            set.iter()
                .all(|(name, value)| value.is_none() || *name == "PATH"),
            "{set:?}"
        );
        for (name, _) in std::env::vars_os() {
            assert!(
                set.iter().any(|(removed, _)| *removed == name.as_os_str()),
                "{name:?} is inherited"
            );
        }
    }
}
