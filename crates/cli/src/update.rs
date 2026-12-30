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
use std::process::{Command, ExitCode, Stdio};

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
        let answer = probe_command(program, args).output().ok()?;
        if !answer.status.success() {
            return None;
        }
        String::from_utf8(answer.stdout).ok()
    })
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

/// A question for a package database. It is given no variable but `PATH`, since `DPKG_ADMINDIR`,
/// `HOME` and their like choose which database or configuration answers.
fn probe_command(program: &'static str, args: &[&str]) -> Command {
    let mut command = start(
        &Resolved::written_in_source(program),
        Inherits::Only(&[]),
        SearchPath::Reduced,
        // Kept: the environment holds `PATH` alone, so there is no variable left to check.
        CodeSelectors::Kept,
    );
    command.args(args).current_dir("/").stdin(Stdio::null());
    command
}

/// One command of an update, on the person's terminal so `sudo` and the manager can ask them.
fn update_command(step: Step) -> Command {
    let mut command = start(
        &Resolved::written_in_source(SUDO),
        Inherits::Only(&UPDATE_KEEPS),
        SearchPath::Reduced,
        // Kept: the environment holds the names in `UPDATE_KEEPS` and `PATH`, none of which makes
        // a program run code.
        CodeSelectors::Kept,
    );
    command.args(step).current_dir("/");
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
