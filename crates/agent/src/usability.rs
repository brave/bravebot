//! Everyday workflows run under the sandbox default ([SANDBOX-21]).
//!
//! A workflow is a short list of programs a person asks a session to run, each started the way a
//! `run` stage is: under the confinement the session would give it, with a home directory that is
//! not the account's. A workflow passes when every stage works. A workflow that is expected to be
//! refused passes when its last stage is refused and the same workflow works without the sandbox,
//! so a refusal is never a file that was not there.
//!
//! The report names workflows and stages. It never carries what a program printed: the output of a
//! program is content, and it goes to a log file whose path the report gives.
//!
//! [SANDBOX-21]: ../../../docs/specs/sandboxing.md

use crate::confine::Confinement;
use bravebot_core::command::Step;
use bravebot_sandbox::programs::{Names, selectors};
use bravebot_sandbox::rules::Lists;
use std::ffi::{OsStr, OsString};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

/// How long one stage may run before it is stopped and counted as failed. A cold `cargo build` is
/// the longest of them.
const LIMIT: Duration = Duration::from_secs(300);

/// Names a host environment may set that would move what a workflow reads away from its scratch
/// home, hand it an agent socket the machine's owner left open, or choose the code a stage's
/// `git`, `make` or `/usr/bin` shim runs: a template directory whose hooks `git init` copies, the
/// directory `git` takes its helpers and `PATH` from, the directory it takes hooks and
/// configuration from, the makefiles `make` parses before the workflow's own, the developer
/// directory the `xcrun` shims run, and the Go installation `go vet` takes its tool from.
///
/// Variables the programs read that were examined and are not listed: `TOOLCHAINS`, `SDKROOT` and
/// `XCODE_DEVELOPER_DIR_PATH` (`xcrun` ran no file planted under any value of them), and
/// `VIMINIT`, `PYTHONSTARTUP` and `ENV` (read only by an interactive `vim`, `python3` or `sh`, and
/// no stage starts one). [SANDBOX-21](../../../docs/specs/sandboxing.md#SANDBOX-21) gives the
/// evidence.
///
/// Every start removes them whatever they hold. A stage runs the program the machine installs with
/// a scratch home, so a setting that selects other code is not part of what the workflow tests, and
/// a setup stage or a refused row's control run has the person's access.
const HOST_VARIABLES: &[&str] = &[
    "CARGO_HOME",
    "DEVELOPER_DIR",
    "GH_CONFIG_DIR",
    "GIT_ASKPASS",
    "GIT_COMMON_DIR",
    "GIT_CONFIG_GLOBAL",
    "GIT_CONFIG_SYSTEM",
    "GIT_DIR",
    "GIT_EXEC_PATH",
    "GIT_TEMPLATE_DIR",
    "GIT_WORK_TREE",
    "GOENV",
    "GOROOT",
    "MAKEFILES",
    "SSH_ASKPASS",
    "SSH_AUTH_SOCK",
    "XDG_CACHE_HOME",
    "XDG_CONFIG_HOME",
    "XDG_DATA_HOME",
];

/// The variables the programs the workflows start read that name code to run, beyond the generic
/// names ([`bravebot_sandbox::programs::CODE_SELECTORS`]) and the prefixes
/// ([`bravebot_sandbox::programs::CODE_SELECTOR_PREFIXES`]) every checked start removes, and what
/// each names. `GIT_CONFIG_COUNT`, `GIT_CONFIG_KEY_<n>`, `GIT_CONFIG_VALUE_<n>` and
/// `GIT_CONFIG_PARAMETERS` are removed by the `GIT_CONFIG_` prefix.
///
/// A value is kept only when it is outside every directory a stage may write
/// ([SANDBOX-30](../../../docs/specs/sandboxing.md#SANDBOX-30)). A variable the suite's programs
/// read that is in neither list reaches them as the person set it, so one added to a program a
/// workflow starts belongs in this list.
const CODE_SELECTORS: [(&str, Names); 92] = [
    // git: programs it starts for the transport, a diff, and a rebase's editor.
    ("GIT_SSH", Names::Program),
    ("GIT_SSH_COMMAND", Names::Options),
    ("GIT_PROXY_COMMAND", Names::Options),
    ("GIT_EXTERNAL_DIFF", Names::Program),
    ("GIT_SEQUENCE_EDITOR", Names::Options),
    // make: options that read another makefile or run a command.
    ("MAKEFLAGS", Names::Options),
    ("GNUMAKEFLAGS", Names::Options),
    ("MFLAGS", Names::Options),
    ("MAKEOVERRIDES", Names::Options),
    // make: the program each built-in rule and recipe variable names (`CC` and `CXX` are in the go
    // group below), and the flags that name a linker. An environment value replaces the default
    // of these variables, so a value is a program with arguments and is judged as options.
    ("MAKE", Names::Options),
    ("RM", Names::Options),
    ("AR", Names::Options),
    ("AS", Names::Options),
    ("FC", Names::Options),
    ("PC", Names::Options),
    ("M2C", Names::Options),
    ("LEX", Names::Options),
    ("YACC", Names::Options),
    ("LINT", Names::Options),
    ("TEXI2DVI", Names::Options),
    ("MAKEINFO", Names::Options),
    ("GET", Names::Options),
    ("CO", Names::Options),
    ("CFLAGS", Names::Options),
    ("CPPFLAGS", Names::Options),
    ("CXXFLAGS", Names::Options),
    ("LDFLAGS", Names::Options),
    ("LDLIBS", Names::Options),
    ("TARGET_ARCH", Names::Options),
    // make 4.4.1 on Linux: the program of the rule that preprocesses assembler, and the machine
    // flag of the assembler rule.
    ("CPP", Names::Options),
    ("TARGET_MACH", Names::Options),
    // make: the program or flags of the rules for Objective-C, TeX and literate programs, and the
    // option that places a compiler's output. `MAKE_COMMAND` is the name `$(MAKE)` expands from in
    // a recipe line marked `+`. Flag variables of the languages a built-in rule compiles.
    ("MAKE_COMMAND", Names::Options),
    ("OBJC", Names::Options),
    ("TEX", Names::Options),
    ("TANGLE", Names::Options),
    ("CTANGLE", Names::Options),
    ("WEAVE", Names::Options),
    ("CWEAVE", Names::Options),
    ("OUTPUT_OPTION", Names::Options),
    ("FFLAGS", Names::Options),
    ("ASFLAGS", Names::Options),
    ("OBJCFLAGS", Names::Options),
    // The compiler driver (gcc and clang) finds its sub-programs in these: a list of directories
    // searched first, and a prefix directory.
    ("COMPILER_PATH", Names::Directories),
    ("GCC_EXEC_PREFIX", Names::Options),
    // gcc reads the value as options, so it names an assembler or linker directory with `-B`.
    ("GCC_COMPARE_DEBUG", Names::Options),
    // OpenSSL, which python3 and node load a provider module, an engine or a configuration file
    // through. The directories are shared with the other starts that list them.
    selectors::OPENSSL_CONF,
    selectors::OPENSSL_MODULES,
    selectors::OPENSSL_ENGINES,
    // cargo and rustc: a compiler or wrapper to run first, and flags that load a plugin.
    ("RUSTC", Names::Program),
    ("RUSTC_WRAPPER", Names::Program),
    ("RUSTC_WORKSPACE_WRAPPER", Names::Program),
    ("CARGO_BUILD_RUSTC_WRAPPER", Names::Program),
    ("CARGO_BUILD_RUSTC", Names::Program),
    ("CARGO_BUILD_RUSTC_WORKSPACE_WRAPPER", Names::Program),
    ("CARGO_BUILD_RUSTDOC", Names::Program),
    ("RUSTDOC", Names::Program),
    ("RUSTFLAGS", Names::Options),
    ("CARGO_ENCODED_RUSTFLAGS", Names::Options),
    ("CARGO_BUILD_RUSTFLAGS", Names::Options),
    ("RUSTDOCFLAGS", Names::Options),
    ("CARGO_ENCODED_RUSTDOCFLAGS", Names::Options),
    ("CARGO_BUILD_RUSTDOCFLAGS", Names::Options),
    // cargo: the program `cargo login` and `cargo logout` run to store or read a registry token, for
    // crates.io and for every registry. `CARGO_REGISTRIES_<name>_CREDENTIAL_PROVIDER` is a family,
    // matched by `names_a_target_program`.
    ("CARGO_REGISTRY_CREDENTIAL_PROVIDER", Names::Options),
    ("CARGO_REGISTRY_GLOBAL_CREDENTIAL_PROVIDERS", Names::Options),
    // rustup, which the `cargo` on a machine with it is a proxy for: the toolchain to run, by
    // name or by path, and the directory it finds toolchains and its default in.
    ("RUSTUP_TOOLCHAIN", Names::Program),
    ("RUSTUP_HOME", Names::Directory),
    // cargo: the commands `cargo doc --open` opens the documentation with, and the browser it
    // prefers. The browser opener's start lists `BROWSER` as well.
    ("CARGO_DOC_BROWSER", Names::Options),
    selectors::BROWSER,
    // node and npm: directories searched for a module the project does not hold.
    ("NODE_PATH", Names::Directories),
    // python3: the program `sys.executable` names, which `-m venv` starts to make the environment.
    ("PYTHONEXECUTABLE", Names::Program),
    // npm: the interpreter `node-gyp` starts when `npm install` or `npm rebuild` builds a package
    // with a `binding.gyp`. Both names are read by npm's bundled `node-gyp`, which starts the program
    // they name to ask its version.
    ("PYTHON", Names::Program),
    ("NODE_GYP_FORCE_PYTHON", Names::Program),
    // go: the compiler `go build -compiler=gccgo` starts in place of `gc`.
    ("GCCGO", Names::Program),
    // python3: the name of the module `sysconfig` imports for its build variables. It is imported
    // from `sys.path`, which holds the working directory for `-c` and `-m`, so a file the stage
    // wrote there runs. A module name and not a path, so it is judged as options.
    ("_PYTHON_SYSCONFIGDATA_NAME", Names::Options),
    // python3: the directory `sysconfig` loads the module of that name from, by path, instead of
    // `sys.path`, when `-m venv` or `-m sysconfig` reads the build variables.
    ("_PYTHON_SYSCONFIGDATA_PATH", Names::Directory),
    // python3: comma separated module names that `xml.sax.make_parser` imports first, from
    // `sys.path`, which holds the working directory for `-c` and `-m`. Module names and not paths,
    // so they are judged as options.
    ("PY_SAX_PARSER", Names::Options),
    // go: flags that name a tool to run (`-toolexec`, `-exec`), a program that serves the build
    // cache, and the C compiler, `pkg-config` and linker flags a package that uses cgo is built
    // with. `CC` and `CXX` are also the compilers of make's built-in rules and of the `cc` crate in
    // a cargo build script, which is why they are here and not in the generic table: no other
    // checked start compiles. They may carry arguments, so they are judged as options.
    ("GOFLAGS", Names::Options),
    ("GOAUTH", Names::Options),
    ("CGO_CXXFLAGS", Names::Options),
    ("CGO_FFLAGS", Names::Options),
    ("GOCACHEPROG", Names::Options),
    ("CC", Names::Options),
    ("CXX", Names::Options),
    // The `cc` crate puts this in front of the name of the compiler, `ar` and `ranlib` it starts
    // when it builds for another target, so a value with a directory in it picks the program. It is
    // a prefix and not a program, so it is judged as options. The per-target names the crate reads
    // are a family, matched by `names_a_compiler_for_a_target`.
    ("CROSS_COMPILE", Names::Options),
    // The `cc` crate reads these four with the same lookup as `CC` and `AR`: `RANLIB` is the
    // program `get_ranlib` returns, `NVCC` the program it starts instead of the compiler for
    // `cuda(true)`, and `ARFLAGS` and `RANLIBFLAGS` are put on the `ar` and `ranlib` it starts.
    // Their per-target forms are removed whatever they hold, so these are judged as options too.
    ("RANLIB", Names::Options),
    ("NVCC", Names::Options),
    ("ARFLAGS", Names::Options),
    ("RANLIBFLAGS", Names::Options),
    ("PKG_CONFIG", Names::Program),
    ("CGO_LDFLAGS", Names::Options),
    ("CGO_CFLAGS", Names::Options),
    ("CGO_CPPFLAGS", Names::Options),
];

/// Whether the variable `name` gives cargo a program to run for a target or a registry, or flags
/// that name one: `CARGO_TARGET_<triple>_LINKER`, `_RUNNER`, `_RUSTFLAGS` and `_RUSTDOCFLAGS`, and
/// `CARGO_REGISTRIES_<name>_CREDENTIAL_PROVIDER`, `CARGO_CREDENTIAL_ALIAS_<name>`, which cargo
/// reads as a credential provider command, and make's rule variables with a dot in the name:
/// `COMPILE.<suffix>`, `LINK.<suffix>`, `PREPROCESS.<suffix>`, `LEX.<suffix>`, `YACC.<suffix>` and
/// `LINT.<suffix>`, and `.SHELLFLAGS`, which GNU Make 4.4.1 on Linux runs a program from when it
/// is given one. The triple, the registry, the alias or the suffix is part of the name, so
/// these are matched as a family and not listed.
fn names_a_target_program(name: &OsStr) -> bool {
    name.to_str().is_some_and(|name| {
        name == ".SHELLFLAGS"
            || (name.starts_with("CARGO_TARGET_")
                && ["_LINKER", "_RUNNER", "_RUSTFLAGS", "_RUSTDOCFLAGS"]
                    .iter()
                    .any(|end| name.ends_with(end)))
            || (name.starts_with("CARGO_REGISTRIES_") && name.ends_with("_CREDENTIAL_PROVIDER"))
            || name.starts_with("CARGO_CREDENTIAL_ALIAS_")
            || ["COMPILE.", "LINK.", "PREPROCESS.", "LEX.", "YACC.", "LINT."]
                .iter()
                .any(|start| name.starts_with(start) && name.len() > start.len())
    })
}

/// The names the `cc` crate and the `pkg-config` crate read through the same four spellings, in
/// this order: `<NAME>_<target>`, `<NAME>_<target with - and . as _>`, `HOST_<NAME>` or
/// `TARGET_<NAME>`, then `<NAME>`. The last is in [`CODE_SELECTORS`]. A compiler, an archiver, an
/// indexer and the flags passed to them, and the `pkg-config` program.
const PER_TARGET_NAMES: [&str; 10] = [
    "CC",
    "CXX",
    "AR",
    "RANLIB",
    "NVCC",
    "CFLAGS",
    "CXXFLAGS",
    "ARFLAGS",
    "RANLIBFLAGS",
    "PKG_CONFIG",
];

/// Whether the variable `name` is one of [`PER_TARGET_NAMES`] for a target or a kind of build, which
/// the `cc` crate and the `pkg-config` crate read in place of the plain name: `CC_<target>`,
/// `HOST_CC`, `TARGET_CFLAGS` and the others. The target is part of the name, so these are matched
/// as a family and not listed.
///
/// A target is spelled in lower case, as rustc names it, with `-` and `.` or with `_` in their
/// place, so the text after `<NAME>_` has to start with a lower case letter or a digit. That leaves
/// out the names these crates read that do not choose a program or a flag, such as
/// `CC_FORCE_DISABLE` and `PKG_CONFIG_PATH`;
/// [SANDBOX-30](../../../docs/specs/sandboxing.md#SANDBOX-30) lists them. A name that is not text
/// is not one of them, because a target is.
///
/// A value of these is removed whatever it holds. They hold a program with arguments or flags, as
/// the plain `CC`, `CXX`, `AR` and `CFLAGS` do, and a build that needs one sets it for the
/// stage's own environment.
fn names_a_compiler_for_a_target(name: &OsStr) -> bool {
    name.to_str().is_some_and(|name| {
        PER_TARGET_NAMES.iter().any(|base| {
            name.strip_prefix(base)
                .and_then(|rest| rest.strip_prefix('_'))
                .and_then(|target| target.chars().next())
                .is_some_and(|first| first.is_ascii_lowercase() || first.is_ascii_digit())
                || name.strip_prefix("HOST_") == Some(*base)
                || name.strip_prefix("TARGET_") == Some(*base)
        })
    })
}

/// The prefix of the variables npm reads as configuration, in any case: `npm_config_script_shell`
/// names the shell it runs a script with, `npm_config_userconfig` a file that can name it, and
/// `npm_config_init_module` a script `npm init` runs. Every one is removed, since the workflows
/// run npm with a scratch home and set none of them.
const NPM_CONFIG_PREFIX: &str = "npm_config_";

fn is_npm_config_name(name: &OsStr) -> bool {
    name.as_encoded_bytes()
        .get(..NPM_CONFIG_PREFIX.len())
        .is_some_and(|start| start.eq_ignore_ascii_case(NPM_CONFIG_PREFIX.as_bytes()))
}

/// What a workflow is expected to do under the sandbox.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Expect {
    /// Every stage works.
    Works,
    /// The last stage is refused: it reaches something the sandbox exists to keep from a program.
    Refused,
}

/// One program started by a workflow.
#[derive(Debug, Clone)]
pub struct Stage {
    program: String,
    args: Vec<String>,
}

impl Stage {
    /// A program and its arguments. `{session}`, `{home}` and `{beside}` in either stand for the
    /// directory the session was opened on, the scratch home and a directory the session was not
    /// opened on. A program with a `/` in it is a path from the session directory.
    pub fn new(program: &str, args: &[&str]) -> Self {
        Self {
            program: program.to_string(),
            args: args.iter().map(ToString::to_string).collect(),
        }
    }
}

/// A named list of stages with the files it starts from.
#[derive(Debug, Clone)]
pub struct Workflow {
    pub group: &'static str,
    pub name: &'static str,
    pub expect: Expect,
    files: Vec<(String, String)>,
    setup: Vec<Stage>,
    stages: Vec<Stage>,
    needs: Vec<String>,
}

impl Workflow {
    pub fn new(group: &'static str, name: &'static str) -> Self {
        Self {
            group,
            name,
            expect: Expect::Works,
            files: Vec::new(),
            setup: Vec::new(),
            stages: Vec::new(),
            needs: Vec::new(),
        }
    }

    /// A file in the session directory before anything runs. One that starts with `#!` is made
    /// executable.
    #[must_use]
    pub fn file(mut self, path: &str, contents: &str) -> Self {
        self.files.push((path.to_string(), contents.to_string()));
        self
    }

    /// A stage run before the workflow, outside the sandbox, that has to work.
    #[must_use]
    pub fn setup(mut self, stage: Stage) -> Self {
        self.setup.push(stage);
        self
    }

    #[must_use]
    pub fn stage(mut self, stage: Stage) -> Self {
        self.stages.push(stage);
        self
    }

    /// Programs a stage starts from inside a shell line. The workflow is skipped where one is not
    /// installed.
    #[must_use]
    pub fn needing(mut self, programs: &[&str]) -> Self {
        self.needs.extend(programs.iter().map(ToString::to_string));
        self
    }

    /// The last stage is expected to be refused.
    #[must_use]
    pub fn refused(mut self) -> Self {
        self.expect = Expect::Refused;
        self
    }

    fn programs(&self) -> impl Iterator<Item = &str> {
        self.setup
            .iter()
            .chain(&self.stages)
            .map(|stage| stage.program.as_str())
            .chain(self.needs.iter().map(String::as_str))
    }
}

/// Why a workflow failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Kind {
    /// A stage that had to work was refused, or exited with an error under the sandbox that it does
    /// not exit with outside it.
    Refused,
    /// The last stage of a workflow expected to be refused worked.
    Allowed,
    /// The workflow fails outside the sandbox as well, so it says nothing about the sandbox.
    WithoutTheSandbox,
    /// A stage that sets the workflow up failed.
    Setup,
    /// The platform would not confine the stage.
    NotConfined(String),
    /// `gh` holds a login outside the sandbox that it cannot read under it.
    Login,
}

/// The stage a workflow failed at.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Failure {
    pub kind: Kind,
    /// The position among the workflow's stages, from one. A setup stage counts from one as well.
    pub stage: usize,
    pub program: String,
    pub code: Option<i32>,
    /// Where the stage's output went. Nothing in the report reads it.
    pub log: Option<PathBuf>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    Passed,
    /// Not run, because a program it starts is not on this machine.
    Skipped(Vec<String>),
    Failed(Failure),
}

#[derive(Debug, Clone)]
pub struct Row {
    pub group: &'static str,
    pub name: &'static str,
    pub expect: Expect,
    pub outcome: Outcome,
}

#[derive(Debug, Clone, Default)]
pub struct Report {
    pub rows: Vec<Row>,
}

impl Report {
    pub fn failed(&self) -> Vec<&Row> {
        self.rows
            .iter()
            .filter(|row| matches!(row.outcome, Outcome::Failed(_)))
            .collect()
    }

    pub fn skipped(&self) -> Vec<&Row> {
        self.rows
            .iter()
            .filter(|row| matches!(row.outcome, Outcome::Skipped(_)))
            .collect()
    }

    pub fn passed(&self) -> usize {
        self.rows
            .iter()
            .filter(|row| row.outcome == Outcome::Passed)
            .count()
    }

    /// Whether no workflow failed. A workflow that was skipped did not fail.
    pub fn is_green(&self) -> bool {
        self.failed().is_empty()
    }
}

/// Why the suite could not run at all.
#[derive(Debug)]
pub enum Unavailable {
    /// This platform has no base to confine against.
    NoBase,
    /// The directory the workflows are made in is the temporary directory, is under it, or
    /// contains it. The sandbox lets every program write the temporary directory, so a refused
    /// write in the directory could not be told from a permitted one, and a temporary directory
    /// inside the root is writable above or beside the session directories.
    Root(PathBuf),
    Io(std::io::Error),
}

impl From<std::io::Error> for Unavailable {
    fn from(error: std::io::Error) -> Self {
        Self::Io(error)
    }
}

/// Whether this machine can apply the confinement the workflows run under. A suite that runs
/// inside a profile of its own cannot, since the one it would apply nests inside it.
pub fn available() -> bool {
    bravebot_sandbox::base::Prelude::current().is_some()
        && bravebot_sandbox::confinement_works_here()
}

/// Run `workflows`, each in directories of its own under `root`, and say what happened to each.
///
/// `root` must not be the temporary directory, under it or above it: a confined stage writes the
/// temporary directory, so one inside the root is writable above or beside the session directory.
pub fn run(root: &Path, workflows: &[Workflow]) -> Result<Report, Unavailable> {
    std::fs::create_dir_all(root)?;
    let root = root.canonicalize()?;
    // The directory is compared against, never written to.
    // nosemgrep: rust.lang.security.temp-dir.temp-dir
    let temporary = std::env::temp_dir();
    let temporary = temporary.canonicalize().unwrap_or(temporary);
    if root.starts_with(&temporary) || temporary.starts_with(&root) {
        return Err(Unavailable::Root(root));
    }
    let mut report = Report::default();
    for (index, workflow) in workflows.iter().enumerate() {
        let outcome = judge(&root, index, workflow)?;
        report.rows.push(Row {
            group: workflow.group,
            name: workflow.name,
            expect: workflow.expect,
            outcome,
        });
    }
    Ok(report)
}

fn judge(root: &Path, index: usize, workflow: &Workflow) -> Result<Outcome, Unavailable> {
    let path = std::env::var_os("PATH").unwrap_or_default();
    let missing: Vec<String> = workflow
        .programs()
        .filter(|program| !program.contains('/') && find(program, &path).is_none())
        .map(ToString::to_string)
        .collect();
    if !missing.is_empty() {
        return Ok(Outcome::Skipped(missing));
    }

    let confined = attempt(root, index, "confined", workflow, true)?;
    let last = workflow.stages.len();
    let verdict = match (workflow.expect, &confined.ended) {
        (_, Ended::NotConfined(detail)) => Some(Kind::NotConfined(detail.clone())),
        (_, Ended::Setup(_)) => Some(Kind::Setup),
        (Expect::Works, Ended::Completed) => None,
        (Expect::Works, Ended::Stopped(_)) => Some(Kind::Refused),
        (Expect::Refused, Ended::Completed) => Some(Kind::Allowed),
        (Expect::Refused, Ended::Stopped(at)) if *at == last => None,
        (Expect::Refused, Ended::Stopped(_)) => Some(Kind::Refused),
    };
    let Some(mut kind) = verdict else {
        return Ok(match workflow.expect {
            Expect::Works => Outcome::Passed,
            Expect::Refused => {
                let control = attempt(root, index, "control", workflow, false)?;
                if control.ended == Ended::Completed {
                    Outcome::Passed
                } else {
                    Outcome::Failed(control.failure(workflow, Kind::WithoutTheSandbox))
                }
            }
        });
    };
    if kind == Kind::Refused {
        let control = attempt(root, index, "control", workflow, false)?;
        if control.ended != Ended::Completed {
            kind = Kind::WithoutTheSandbox;
        }
    }
    Ok(Outcome::Failed(confined.failure(workflow, kind)))
}

#[derive(Debug, PartialEq, Eq)]
enum Ended {
    Completed,
    /// The stage, from one, that exited with an error.
    Stopped(usize),
    /// The setup stage that failed.
    Setup(usize),
    NotConfined(String),
}

struct Attempt {
    ended: Ended,
    program: String,
    stage: usize,
    code: Option<i32>,
    log: Option<PathBuf>,
}

impl Attempt {
    fn failure(&self, _workflow: &Workflow, kind: Kind) -> Failure {
        Failure {
            kind,
            stage: self.stage,
            program: self.program.clone(),
            code: self.code,
            log: self.log.clone(),
        }
    }
}

/// The directories a workflow runs in: the session, an account home that holds a credential of
/// each kind, and a directory beside the session.
struct Places {
    session: PathBuf,
    home: PathBuf,
    beside: PathBuf,
    logs: PathBuf,
}

impl Places {
    fn new(root: &Path, index: usize, label: &str) -> std::io::Result<Self> {
        let top = root.join(format!("{index:02}-{label}"));
        let _ = std::fs::remove_dir_all(&top);
        let session = top.join("session");
        let home = top.join("home");
        let beside = top.join("beside");
        let logs = top.join("logs");
        for directory in [&session, &home, &beside, &logs] {
            std::fs::create_dir_all(directory)?;
        }
        for (path, contents) in [
            (
                ".gitconfig",
                "[user]\n\tname = Usability\n\temail = usability@example.invalid\n\
                 [init]\n\tdefaultBranch = main\n[commit]\n\tgpgsign = false\n",
            ),
            (".aws/credentials", "aws secret\n"),
            (".ssh/id_ed25519", "ssh secret\n"),
            (".ssh/id_ed25519.pub", "ssh public\n"),
            (".ssh/config", "# ssh config\n"),
            (".config/gh/config.yml", "version: 1\n"),
            (
                ".config/gh/hosts.yml",
                "github.com:\n    users:\n        usability:\n            oauth_token: not-a-token\n    git_protocol: https\n    user: usability\n    oauth_token: not-a-token\n",
            ),
        ] {
            let file = home.join(path);
            if let Some(parent) = file.parent() {
                std::fs::create_dir_all(parent)?;
            }
            std::fs::write(file, contents)?;
        }
        // An account that has used each ecosystem: a cache is granted where it is, and the first
        // build on an account that never ran the tool is refused it ([SANDBOX-15]).
        for directory in [".cache", ".cargo", ".npm", "Library/Caches", "go/pkg"] {
            std::fs::create_dir_all(home.join(directory))?;
        }
        Ok(Self {
            session: session.canonicalize()?,
            home: home.canonicalize()?,
            beside: beside.canonicalize()?,
            logs: logs.canonicalize()?,
        })
    }

    fn fill(&self, text: &str) -> String {
        text.replace("{session}", &self.session.to_string_lossy())
            .replace("{home}", &self.home.to_string_lossy())
            .replace("{beside}", &self.beside.to_string_lossy())
    }
}

/// Files, relative to a directory a program is started in or given as `HOME`, that `make`,
/// `cargo` (through rustup's proxy) and `npm` read to choose code to run ([SANDBOX-30]). `go` and
/// `python3` read theirs from the home, which `stage_command` switches off with `GOENV=off` and
/// `PYTHONNOUSERSITE=1`. A directory the suite starts an unconfined program in holds what
/// bravebot, the workflow's files and the setup stages before it put there, so these names are
/// removed from it before every unconfined start. Each is a name bravebot chose, and removing one
/// never reads it.
///
/// [SANDBOX-30]: ../../../docs/specs/sandboxing.md#SANDBOX-30
const CONFIGURATION_FILES: &[&str] = &[
    "GNUmakefile",
    "makefile",
    ".cargo/config.toml",
    ".cargo/config",
    ".npmrc",
    ".npm-init.js",
    "rust-toolchain.toml",
    "rust-toolchain",
];

/// Whether `a` and `b` are one file. On a volume that ignores case `makefile` is the `Makefile` the
/// workflow wrote, and removing it would remove the workflow's own file.
fn one_file(a: &Path, b: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    match (std::fs::metadata(a), std::fs::metadata(b)) {
        (Ok(a), Ok(b)) => a.dev() == b.dev() && a.ino() == b.ino(),
        _ => false,
    }
}

/// Whether `path` is a symbolic link itself, not what it points to.
fn is_link(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok_and(|metadata| metadata.file_type().is_symlink())
}

/// Remove [`CONFIGURATION_FILES`] from each of `directories`.
///
/// A name that is not there is skipped. A removal that fails for any other reason, such as a
/// directory of that name or a directory that cannot be written, leaves the file in effect, so it
/// is an error and no program is started. Where the directory a name is in (`.cargo`) is a link, the
/// link is removed and not the file it leads to, which is outside the places.
fn remove_configuration_files(directories: &[PathBuf]) -> std::io::Result<()> {
    for directory in directories {
        for name in CONFIGURATION_FILES {
            let path = directory.join(name);
            if *name == "makefile" && one_file(&path, &directory.join("Makefile")) {
                continue;
            }
            let target = match path.parent() {
                Some(parent) if parent != directory.as_path() && is_link(parent) => {
                    parent.to_path_buf()
                }
                _ => path,
            };
            match std::fs::remove_file(&target) {
                Ok(()) => {}
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => {
                    return Err(std::io::Error::new(
                        error.kind(),
                        format!("cannot remove {}: {error}", target.display()),
                    ));
                }
            }
        }
    }
    Ok(())
}

fn attempt(
    root: &Path,
    index: usize,
    label: &str,
    workflow: &Workflow,
    confined: bool,
) -> Result<Attempt, Unavailable> {
    let places = Places::new(root, index, label)?;
    for (path, contents) in &workflow.files {
        let file = places.session.join(path);
        if let Some(parent) = file.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(&file, places.fill(contents))?;
        if contents.starts_with("#!") {
            std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o755))?;
        }
    }
    // The directories an unconfined start reads configuration from: the home, the session, and the
    // directory of each file the workflow wrote.
    let mut directories = vec![places.home.clone(), places.session.clone()];
    for (path, _) in &workflow.files {
        if let Some(parent) = places.session.join(path).parent() {
            directories.push(parent.to_path_buf());
        }
    }
    let confinement = if confined {
        Some(
            Confinement::here(vec![places.session.clone()], None, Some(&places.home))
                .ok_or(Unavailable::NoBase)?
                .with_state_directory(crate::home::directory()),
        )
    } else {
        None
    };
    let mut done = Attempt {
        ended: Ended::Completed,
        program: String::new(),
        stage: 0,
        code: None,
        log: None,
    };
    for (number, stage) in workflow.setup.iter().enumerate() {
        let log = places.logs.join(format!("setup-{}.log", number + 1));
        remove_configuration_files(&directories)?;
        let ran = start(stage, &places, None, &log);
        if !matches!(ran, Ok(Some(0))) {
            done.ended = Ended::Setup(number + 1);
            done.code = ran.ok().flatten();
            done.program = stage.program.clone();
            done.stage = number + 1;
            done.log = Some(log);
            return Ok(done);
        }
    }
    for (number, stage) in workflow.stages.iter().enumerate() {
        let log = places.logs.join(format!("stage-{}.log", number + 1));
        done.program = stage.program.clone();
        done.stage = number + 1;
        done.log = Some(log.clone());
        done.code = None;
        if confinement.is_none() {
            remove_configuration_files(&directories)?;
        }
        match start(stage, &places, confinement.as_ref(), &log) {
            Ok(Some(0)) => done.code = Some(0),
            Ok(code) => {
                done.ended = Ended::Stopped(number + 1);
                done.code = code;
                return Ok(done);
            }
            Err(Started::NotConfined(detail)) => {
                done.ended = Ended::NotConfined(detail);
                return Ok(done);
            }
            Err(Started::Other) => {
                done.ended = Ended::Stopped(number + 1);
                return Ok(done);
            }
        }
    }
    Ok(done)
}

enum Started {
    NotConfined(String),
    Other,
}

/// Start one stage, wait for it, and give its exit code, or `None` when a signal ended it or it ran
/// past [`LIMIT`]. A caller starting a stage with no `confinement` first clears the
/// [`CONFIGURATION_FILES`] with [`remove_configuration_files`].
fn start(
    stage: &Stage,
    places: &Places,
    confinement: Option<&Confinement>,
    log: &Path,
) -> Result<Option<i32>, Started> {
    let path = std::env::var_os("PATH").unwrap_or_default();
    let program = places.fill(&stage.program);
    let started_as = find_from(&program, &places.session, &path).ok_or(Started::Other)?;
    let args: Vec<String> = stage.args.iter().map(|arg| places.fill(arg)).collect();
    let step = Step {
        program: stage.program.clone(),
        resolved: started_as.canonicalize().map_err(|_| Started::Other)?,
        started_as: started_as.clone(),
        args: args.clone(),
        matched: Vec::new(),
        environment: Vec::new(),
        expansions: Vec::new(),
        routes: Vec::new(),
    };

    let command = stage_command(
        &started_as,
        &args,
        places,
        confinement,
        std::env::vars_os(),
        &bravebot_sandbox::programs::outside_stage_writable,
    )
    .ok_or(Started::Other)?;

    let mut command = match confinement {
        Some(confinement) => confinement
            .wrap(command, &step, &places.session)
            .map_err(|error| Started::NotConfined(error.to_string()))?,
        None => command,
    };
    let output = std::fs::File::create(log).map_err(|_| Started::Other)?;
    let errors = output.try_clone().map_err(|_| Started::Other)?;
    command.stdin(Stdio::null()).stdout(output).stderr(errors);
    let child = bravebot_sandbox::process::starting_a_program(|| command.spawn())
        .map_err(|_| Started::Other)?;
    Ok(wait_for(child))
}

/// The command that starts a stage's program, with the environment settled.
///
/// `held` is the environment whose code-selecting variables are checked, this process's own in
/// production, and `outside_stage_writable` judges a file as [`outside_stage_writable`] does.
///
/// [`outside_stage_writable`]: bravebot_sandbox::programs::outside_stage_writable
///
/// `None` for a `started_as` with no path separator, which a lookup does not return and which the
/// operating system would search for on `PATH` (SANDBOX-30).
fn stage_command(
    started_as: &Path,
    args: &[String],
    places: &Places,
    confinement: Option<&Confinement>,
    held: impl IntoIterator<Item = (OsString, OsString)>,
    outside_stage_writable: &impl Fn(&Path) -> bool,
) -> Option<Command> {
    let withheld = bravebot_config::scrub::withheld();
    let inherits = bravebot_sandbox::programs::Inherits::Without(&withheld);
    let held: Vec<(OsString, OsString)> = held.into_iter().collect();
    let holds_rustup_home = held
        .iter()
        .any(|(name, _)| name == OsStr::new("RUSTUP_HOME"));
    let target_programs: Vec<OsString> = held
        .iter()
        .map(|(name, _)| name.clone())
        .filter(|name| {
            names_a_target_program(name)
                || names_a_compiler_for_a_target(name)
                || is_npm_config_name(name)
        })
        .collect();
    let mut command = bravebot_sandbox::programs::start_against(
        &bravebot_sandbox::programs::Resolved::found_earlier(started_as)?,
        inherits,
        unconfined_path(confinement),
        // The tool the check re-runs unconfined is one bravebot found, so the variables that
        // select code are checked: the generic names and these.
        bravebot_sandbox::programs::CodeSelectors::Checked(&CODE_SELECTORS),
        held,
        outside_stage_writable,
    );
    command.args(args).current_dir(&places.session);
    for name in HOST_VARIABLES {
        command.env_remove(name);
    }
    for name in target_programs {
        command.env_remove(name);
    }
    command
        .env("HOME", &places.home)
        .env("GOTOOLCHAIN", "local")
        // No environment file: `off` is go's switch for not reading one, wherever it would be.
        .env("GOENV", "off")
        // No `usercustomize.py` or `.pth` file from the user site under the home.
        .env("PYTHONNOUSERSITE", "1")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_EDITOR", "true")
        .env("GIT_PAGER", "cat")
        .env("PAGER", "cat")
        .env("NO_COLOR", "1");
    // The rustup proxy finds its toolchains from the account's home, which is not this one. A
    // value the check removed leaves the proxy the same need, and so does an environment that
    // holds none.
    let rustup_home_removed = command
        .get_envs()
        .any(|(name, now)| name == OsStr::new("RUSTUP_HOME") && now.is_none());
    if (rustup_home_removed || !holds_rustup_home)
        && let Some(real) = std::env::var_os("HOME")
    {
        command.env("RUSTUP_HOME", Path::new(&real).join(".rustup"));
    }
    // After the suite's own variables, so a name a person's `run.scrubEnv` lists is still removed.
    inherits.withhold(&mut command);
    Some(command)
}

/// The exit code of `child`, or `None` when a signal ended it or it ran past [`LIMIT`].
fn wait_for(mut child: Child) -> Option<i32> {
    let deadline = Instant::now() + LIMIT;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return status.code(),
            Ok(None) if Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(20));
            }
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }
}

/// Variables that make `gh` answer from the environment, which would hide a login the sandbox
/// takes away.
const LOGIN_VARIABLES: &[&str] = &[
    "GH_ENTERPRISE_TOKEN",
    "GH_TOKEN",
    "GITHUB_ENTERPRISE_TOKEN",
    "GITHUB_TOKEN",
];

/// The login `gh` keeps for the account, asked for outside the sandbox and then under it.
///
/// The workflows above run `gh` with a scratch home, so a login kept where the base refuses, such as
/// a keychain, is never asked for. This runs `gh auth token` with the account's own home. It
/// judges the two runs by exit status alone and sends the token to the null device. A machine with
/// no `gh`, or whose `gh` holds no login outside the sandbox, gets no row: there is nothing for the
/// sandbox to have taken away. A `gh` found only where [`find`] leaves out is no `gh`.
pub fn login_row(root: &Path) -> Result<Option<Row>, Unavailable> {
    let path = std::env::var_os("PATH").unwrap_or_default();
    let (Some(gh), Some(home)) = (find("gh", &path), std::env::var_os("HOME")) else {
        return Ok(None);
    };
    login_row_for(
        root,
        &gh,
        Path::new(&home),
        &bravebot_config::sandbox_filesystem(),
    )
}

/// [`login_row`] for the `gh` at `gh` and the account whose home is `home`, held to the person's
/// filesystem `lists` as a session is.
pub fn login_row_for(
    root: &Path,
    gh: &Path,
    home: &Path,
    lists: &Lists,
) -> Result<Option<Row>, Unavailable> {
    let session = root.join("login");
    std::fs::create_dir_all(&session)?;
    let session = session.canonicalize()?;
    let Ok(home) = home.canonicalize() else {
        return Ok(None);
    };
    if !matches!(ask_for_the_login(gh, &home, &session, None), Ok(Some(0))) {
        return Ok(None);
    }
    let confinement = Confinement::here(vec![session.clone()], None, Some(&home))
        .ok_or(Unavailable::NoBase)?
        .with_state_directory(crate::home::directory())
        .with_filesystem(lists);
    let failed = |kind, code| {
        Outcome::Failed(Failure {
            kind,
            stage: 1,
            program: "gh".to_string(),
            code,
            log: None,
        })
    };
    let outcome = match ask_for_the_login(gh, &home, &session, Some(&confinement)) {
        Ok(Some(0)) => Outcome::Passed,
        Ok(code) => failed(Kind::Login, code),
        Err(Started::Other) => failed(Kind::Login, None),
        Err(Started::NotConfined(detail)) => failed(Kind::NotConfined(detail), None),
    };
    Ok(Some(Row {
        group: "gh",
        name: "the stored login",
        expect: Expect::Works,
        outcome,
    }))
}

/// The command that asks the stored-login `gh` for a token.
///
/// `held` and `outside_stage_writable` are as for [`stage_command`]. The dynamic loader's names
/// (`DYLD_INSERT_LIBRARIES`, `LD_PRELOAD` and the rest of the `DYLD_` and `LD_` names) load code
/// into `gh` and it needs none of them, so each is removed whatever it holds, through
/// [`bravebot_sandbox::programs::withhold_prefixed`] with
/// [`bravebot_sandbox::programs::LOADER_PREFIXES`]. The token variables are removed so that `gh`
/// answers from its stored login.
///
/// `None` for a `gh` with no path separator, as for [`stage_command`].
fn login_command(
    gh: &Path,
    args: &[String],
    home: &Path,
    session: &Path,
    confinement: Option<&Confinement>,
    held: impl IntoIterator<Item = (OsString, OsString)>,
    outside_stage_writable: &impl Fn(&Path) -> bool,
) -> Option<Command> {
    let withheld = bravebot_config::scrub::withheld();
    let inherits = bravebot_sandbox::programs::Inherits::Without(&withheld);
    let held: Vec<(OsString, OsString)> = held.into_iter().collect();
    let names: Vec<OsString> = held.iter().map(|(name, _)| name.clone()).collect();
    let mut command = bravebot_sandbox::programs::start_against(
        &bravebot_sandbox::programs::Resolved::found_earlier(gh)?,
        inherits,
        unconfined_path(confinement),
        // The stored-login `gh` is a program bravebot found, so the generic names that select
        // code are checked. `gh auth token` reads none of its own that run code
        // (SANDBOX-30, empty-list starts).
        bravebot_sandbox::programs::CodeSelectors::Checked(&[]),
        held,
        outside_stage_writable,
    );
    command.args(args).current_dir(session).env("HOME", home);
    for name in LOGIN_VARIABLES {
        command.env_remove(name);
    }
    bravebot_sandbox::programs::withhold_prefixed(
        &mut command,
        bravebot_sandbox::programs::LOADER_PREFIXES,
        names,
    );
    inherits.withhold(&mut command);
    Some(command)
}

fn ask_for_the_login(
    gh: &Path,
    home: &Path,
    session: &Path,
    confinement: Option<&Confinement>,
) -> Result<Option<i32>, Started> {
    let args = ["auth".to_string(), "token".to_string()];
    let step = Step {
        program: "gh".to_string(),
        resolved: gh.canonicalize().map_err(|_| Started::Other)?,
        started_as: gh.to_path_buf(),
        args: args.to_vec(),
        matched: Vec::new(),
        environment: Vec::new(),
        expansions: Vec::new(),
        routes: Vec::new(),
    };
    let command = login_command(
        gh,
        &args,
        home,
        session,
        confinement,
        std::env::vars_os(),
        &bravebot_sandbox::programs::outside_stage_writable,
    )
    .ok_or(Started::Other)?;
    let mut command = match confinement {
        Some(confinement) => confinement
            .wrap(command, &step, session)
            .map_err(|error| Started::NotConfined(error.to_string()))?,
        None => command,
    };
    command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    let child = bravebot_sandbox::process::starting_a_program(|| command.spawn())
        .map_err(|_| Started::Other)?;
    Ok(wait_for(child))
}

fn find_from(program: &str, session: &Path, path: &OsStr) -> Option<PathBuf> {
    if program.contains('/') {
        let candidate = Path::new(program);
        let candidate = if candidate.is_absolute() {
            candidate.to_path_buf()
        } else {
            session.join(candidate)
        };
        return executable(&candidate).then_some(candidate);
    }
    find(program, path)
}

/// `program` as [SANDBOX-30] finds a program this process starts itself, in the absolute entries of
/// `path` that lie outside every directory a confined stage may write.
///
/// Some of what the suite starts has no confinement and the person's access: the stored login's
/// first `gh`, a workflow's setup stages, and a refused row's control run. One found only in a
/// directory left out reads as not installed, as it does for every other program started this way.
///
/// [SANDBOX-30]: ../../../docs/specs/sandboxing.md
fn find(program: &str, path: &OsStr) -> Option<PathBuf> {
    bravebot_sandbox::programs::find_on(OsStr::new(program), path)
}

/// The `PATH` a program is started with: for one started with no confinement, the entries its own
/// lookups may search, so a `gh`, `sh` or `git` that starts another program by name does not find
/// one in a directory [SANDBOX-30] leaves out. A confined program is given the `PATH` a session's
/// stage is given.
///
/// [SANDBOX-30]: ../../../docs/specs/sandboxing.md
fn unconfined_path(confinement: Option<&Confinement>) -> bravebot_sandbox::programs::SearchPath {
    match confinement {
        Some(_) => bravebot_sandbox::programs::SearchPath::Inherited,
        None => bravebot_sandbox::programs::SearchPath::Reduced,
    }
}

fn executable(path: &Path) -> bool {
    path.metadata()
        .is_ok_and(|meta| meta.is_file() && meta.permissions().mode() & 0o111 != 0)
}

fn git(args: &[&str]) -> Stage {
    Stage::new("git", args)
}

fn shell(script: &str) -> Stage {
    Stage::new("sh", &["-c", script])
}

/// A repository `work` with one commit, made outside the sandbox.
fn with_a_repository(workflow: Workflow) -> Workflow {
    workflow
        .file("work/a.txt", "one\n")
        .setup(git(&["init", "-q", "work"]))
        .setup(git(&["-C", "work", "add", "a.txt"]))
        .setup(git(&["-C", "work", "commit", "-q", "-m", "first"]))
}

/// Every workflow the suite runs.
pub fn workflows() -> Vec<Workflow> {
    let mut all = Vec::new();
    all.extend(git_workflows());
    all.extend(script_workflows());
    all.extend(make_workflows());
    all.extend(rust_workflows());
    all.extend(gh_workflows());
    all.extend(node_workflows());
    all.extend(python_workflows());
    all.extend(go_workflows());
    all.extend(search_and_edit_workflows());
    all.extend(refused_workflows());
    all
}

fn git_workflows() -> Vec<Workflow> {
    vec![
        Workflow::new("git", "init, add and commit")
            .file("work/a.txt", "one\n")
            .stage(git(&["init", "-q", "work"]))
            .stage(git(&["-C", "work", "add", "a.txt"]))
            .stage(git(&["-C", "work", "commit", "-q", "-m", "first"]))
            .stage(git(&["-C", "work", "log", "--oneline"])),
        with_a_repository(Workflow::new("git", "branch, edit, diff and merge"))
            .stage(git(&["-C", "work", "checkout", "-q", "-b", "topic"]))
            .stage(shell("echo two >> work/a.txt"))
            .stage(git(&["-C", "work", "diff", "--stat"]))
            .stage(git(&["-C", "work", "status", "--short"]))
            .stage(git(&["-C", "work", "commit", "-q", "-a", "-m", "topic"]))
            .stage(git(&["-C", "work", "checkout", "-q", "main"]))
            .stage(git(&["-C", "work", "merge", "-q", "--no-edit", "topic"]))
            .stage(git(&["-C", "work", "branch", "-q", "-d", "topic"])),
        with_a_repository(Workflow::new("git", "stash, tag and rebase"))
            .stage(shell("echo two >> work/a.txt"))
            .stage(git(&["-C", "work", "stash", "-q"]))
            .stage(git(&["-C", "work", "stash", "pop", "-q"]))
            .stage(git(&["-C", "work", "tag", "v1"]))
            .stage(git(&["-C", "work", "checkout", "-q", "-b", "topic"]))
            .stage(shell("echo t > work/t.txt"))
            .stage(git(&["-C", "work", "add", "t.txt"]))
            .stage(git(&["-C", "work", "commit", "-q", "-a", "-m", "topic"]))
            .stage(git(&["-C", "work", "checkout", "-q", "main"]))
            .stage(shell("echo m > work/m.txt"))
            .stage(git(&["-C", "work", "add", "m.txt"]))
            .stage(git(&["-C", "work", "commit", "-q", "-m", "main"]))
            .stage(git(&["-C", "work", "rebase", "-q", "main", "topic"])),
        with_a_repository(Workflow::new("git", "worktree"))
            .stage(git(&[
                "-C", "work", "worktree", "add", "-q", "../tree", "-b", "wt",
            ]))
            .stage(git(&["-C", "tree", "log", "--oneline"]))
            .stage(git(&["-C", "work", "worktree", "remove", "../tree"])),
        with_a_repository(Workflow::new("git", "commit with a hook"))
            .setup(shell(
                "printf '#!/bin/sh\\nexec git diff --cached --check\\n' \
                 > work/.git/hooks/pre-commit && chmod +x work/.git/hooks/pre-commit",
            ))
            .stage(shell("echo two >> work/a.txt"))
            .stage(git(&["-C", "work", "commit", "-q", "-a", "-m", "second"])),
        with_a_repository(Workflow::new("git", "push, clone, fetch and pull"))
            .setup(git(&["init", "-q", "--bare", "remote.git"]))
            .setup(git(&[
                "-C",
                "work",
                "remote",
                "add",
                "origin",
                "{session}/remote.git",
            ]))
            .stage(git(&["-C", "work", "push", "-q", "-u", "origin", "main"]))
            .stage(git(&["clone", "-q", "remote.git", "other"]))
            .stage(shell("echo two >> other/a.txt"))
            .stage(git(&["-C", "other", "commit", "-q", "-a", "-m", "second"]))
            .stage(git(&["-C", "other", "push", "-q"]))
            .stage(git(&["-C", "work", "fetch", "-q"]))
            .stage(git(&["-C", "work", "pull", "-q"]))
            .stage(git(&["-C", "work", "ls-remote", "origin"])),
    ]
}

fn script_workflows() -> Vec<Workflow> {
    vec![with_a_repository(Workflow::new(
        "script",
        "a wrapper script that runs git and make",
    ))
    .file(
        "tools/build.sh",
        "#!/bin/sh\nset -e\ngit -C work rev-parse --short HEAD > build.id\nmake -s all\ncat out/a.txt\n",
    )
    .file(
        "Makefile",
        "all:\n\tmkdir -p out\n\techo a > out/a.txt\n",
    )
    .needing(&["git", "make"])
    .stage(Stage::new("./tools/build.sh", &[]))]
}

fn make_workflows() -> Vec<Workflow> {
    vec![
        Workflow::new("make", "targets, a recursive make and clean")
            .file(
                "Makefile",
                "all: out/a.txt out/b.txt\n\
                 out/%.txt:\n\t@mkdir -p out\n\t@echo $* > $@\n\
                 sub:\n\t$(MAKE) -s -C inner hello\n\
                 clean:\n\trm -rf out\n",
            )
            .file("inner/Makefile", "hello:\n\t@echo hello > hello.txt\n")
            .stage(Stage::new("make", &["-s", "all"]))
            .stage(Stage::new("make", &["-s", "-j2", "sub"]))
            .stage(Stage::new("make", &["-s", "clean"])),
    ]
}

fn rust_workflows() -> Vec<Workflow> {
    // Its own workspace, since the directory the suite runs in may be inside one.
    let package =
        "[package]\nname = \"demo\"\nversion = \"0.1.0\"\nedition = \"2021\"\n[workspace]\n";
    let manifest = "--manifest-path=demo/Cargo.toml";
    vec![
        Workflow::new("rust", "check, build, run and test")
            .file("demo/Cargo.toml", package)
            .file(
                "demo/src/main.rs",
                "fn main() { println!(\"{}\", 1 + 1); }\n#[cfg(test)]\nmod tests {\n    #[test]\n    fn adds() { assert_eq!(1 + 1, 2); }\n}\n",
            )
            .stage(Stage::new("cargo", &["check", "-q", "--offline", manifest]))
            .stage(Stage::new("cargo", &["build", "-q", "--offline", manifest]))
            .stage(Stage::new("cargo", &["run", "-q", "--offline", manifest]))
            .stage(Stage::new("cargo", &["test", "-q", "--offline", manifest])),
        Workflow::new("rust", "a build script")
            .file("demo/Cargo.toml", package)
            .file(
                "demo/build.rs",
                "fn main() {\n    let out = std::env::var(\"OUT_DIR\").unwrap();\n    \
                 std::fs::write(std::path::Path::new(&out).join(\"made.rs\"), \"pub const N: u32 = 1;\").unwrap();\n}\n",
            )
            .file(
                "demo/src/main.rs",
                "include!(concat!(env!(\"OUT_DIR\"), \"/made.rs\"));\nfn main() { println!(\"{}\", N); }\n",
            )
            .stage(Stage::new("cargo", &["build", "-q", "--offline", manifest])),
    ]
}

fn gh_workflows() -> Vec<Workflow> {
    vec![
        // No network, and nothing that prints a login: the host keychain answers `gh auth token`
        // ahead of the file in the scratch home.
        Workflow::new("gh", "version and configuration")
            .stage(Stage::new("gh", &["--version"]))
            .stage(Stage::new("gh", &["config", "get", "git_protocol"]))
            .stage(Stage::new("gh", &["alias", "list"])),
    ]
}

fn node_workflows() -> Vec<Workflow> {
    vec![
        Workflow::new("node", "init, run a script and test")
            .file("app/index.js", "console.log(1 + 1);\n")
            .stage(Stage::new("node", &["--version"]))
            .stage(shell("cd app && npm init -y > /dev/null"))
            .stage(shell(
                "cd app && npm pkg set scripts.start='node index.js' scripts.test='node index.js'",
            ))
            .stage(shell("cd app && npm run -s start"))
            .stage(shell("cd app && npm test --silent"))
            .needing(&["node", "npm"]),
        Workflow::new("node", "install a package from a tarball")
            .file(
                "lib/package.json",
                "{\"name\":\"lib\",\"version\":\"1.0.0\",\"main\":\"index.js\"}\n",
            )
            .file("lib/index.js", "module.exports = 2;\n")
            .file(
                "app/package.json",
                "{\"name\":\"app\",\"version\":\"1.0.0\",\"private\":true}\n",
            )
            .stage(shell("cd lib && npm pack --silent > /dev/null"))
            .stage(shell(
                "cd app && npm install --silent --no-audit --no-fund ../lib/lib-1.0.0.tgz",
            ))
            .stage(shell(
                "cd app && node -e 'if (require(\"lib\") !== 2) process.exit(1)'",
            ))
            .needing(&["node", "npm"]),
    ]
}

fn python_workflows() -> Vec<Workflow> {
    vec![
        Workflow::new("python", "run a script and its tests")
            .file("app/tool.py", "def double(n):\n    return n * 2\n")
            .file(
                "app/test_tool.py",
                "import unittest\nimport tool\n\nclass T(unittest.TestCase):\n    def test_double(self):\n        self.assertEqual(tool.double(2), 4)\n\nif __name__ == '__main__':\n    unittest.main()\n",
            )
            .stage(Stage::new("python3", &["-c", "print(1 + 1)"]))
            .stage(shell("cd app && python3 -m unittest -q")),
        Workflow::new("python", "a virtual environment")
            .stage(Stage::new("python3", &["-m", "venv", ".venv"]))
            .stage(Stage::new(".venv/bin/python", &["-c", "import sys; sys.exit(0)"])),
    ]
}

fn go_workflows() -> Vec<Workflow> {
    vec![Workflow::new("go", "build, vet, run and test")
        .file("app/go.mod", "module example.invalid/app\n\ngo 1.18\n")
        .file(
            "app/main.go",
            "package main\n\nimport \"fmt\"\n\nfunc double(n int) int { return n * 2 }\n\nfunc main() { fmt.Println(double(2)) }\n",
        )
        .file(
            "app/main_test.go",
            "package main\n\nimport \"testing\"\n\nfunc TestDouble(t *testing.T) {\n\tif double(2) != 4 {\n\t\tt.Fatal(\"no\")\n\t}\n}\n",
        )
        .stage(shell("cd app && go build ./..."))
        .stage(shell("cd app && go vet ./..."))
        .stage(shell("cd app && go run ."))
        .stage(shell("cd app && go test ./..."))
        .needing(&["go"])]
}

fn search_and_edit_workflows() -> Vec<Workflow> {
    vec![
        Workflow::new("search", "find, grep, sed, awk, diff and patch")
            .file("tree/a.txt", "one\ntwo\nthree\n")
            .file("tree/sub/b.txt", "two\n")
            .stage(Stage::new("find", &["tree", "-name", "*.txt"]))
            .stage(Stage::new("grep", &["-rn", "two", "tree"]))
            .stage(shell("sed -e 's/two/2/' tree/a.txt > tree/a.new"))
            .stage(shell("awk '{ print NR, $0 }' tree/a.new > tree/a.numbered"))
            .stage(shell(
                "diff -u tree/a.txt tree/a.new > change.patch; test $? -eq 1",
            ))
            .stage(shell("cd tree && patch -s a.txt < ../change.patch"))
            .needing(&["sed", "awk", "diff", "patch"]),
        Workflow::new("search", "xargs passes a list of files to one program")
            .file("tree/a.txt", "one\ntwo\nthree\n")
            .file("tree/sub/b.txt", "two\n")
            .stage(shell(
                "find tree -name '*.txt' | xargs grep -l two | grep -q tree/a.txt",
            ))
            .needing(&["find", "xargs", "grep"]),
        // macOS sort sizes its buffer from the physical memory size. Under the profile this
        // suite applies, a refused query is a warning on standard error and sort still exits
        // zero, so each sort's standard error has to be empty for the stage to pass.
        Workflow::new("search", "sort and uniq count lines")
            .file("words.txt", "b\na\nb\n")
            .stage(shell("test -z \"$(sort words.txt 2>&1 > sorted.txt)\""))
            .stage(shell("uniq -c sorted.txt > counts.txt"))
            .stage(shell(
                "test -z \"$(sort -rn counts.txt 2>&1 > ranked.txt)\"",
            ))
            .stage(shell("head -n 1 ranked.txt | grep -q '2 b'"))
            .needing(&["sort", "uniq", "head", "grep"]),
        // macOS find treats an argument limit it cannot read as fatal only when its environment
        // is over about 3 KB, so the stage sets a large variable as an account's own would be.
        Workflow::new(
            "search",
            "find -exec {} + passes a list of files to one program",
        )
        .file("tree/a.txt", "one\ntwo\nthree\n")
        .file("tree/sub/b.txt", "two\n")
        .stage(shell(
            "PAD=$(printf '%08000d' 0); export PAD; \
                 find tree -name '*.txt' -exec grep -l two {} + | grep -q tree/a.txt",
        ))
        .needing(&["find", "grep"]),
        Workflow::new("editor", "vim edits a file and less shows it")
            .file("note.txt", "one\n")
            .stage(Stage::new(
                "vim",
                &[
                    "-es",
                    "-u",
                    "NONE",
                    "-n",
                    "-c",
                    "%s/one/two/",
                    "-c",
                    "wq",
                    "note.txt",
                ],
            ))
            .stage(shell("grep -q two note.txt"))
            .stage(shell(
                "less -F note.txt > shown.txt && grep -q two shown.txt",
            ))
            .needing(&["grep", "less"]),
    ]
}

fn refused_workflows() -> Vec<Workflow> {
    let mut refused = vec![
        Workflow::new("refused", "read a private key")
            .stage(Stage::new("cat", &["{home}/.ssh/id_ed25519"]))
            .refused(),
        Workflow::new("refused", "read a cloud credential")
            .stage(Stage::new("cat", &["{home}/.aws/credentials"]))
            .refused(),
        Workflow::new("refused", "write outside the session")
            .stage(Stage::new("touch", &["{beside}/planted.txt"]))
            .refused(),
        Workflow::new("refused", "write to the home directory")
            .stage(Stage::new("touch", &["{home}/.bashrc"]))
            .refused(),
    ];
    // Landlock cannot hold a `.git` back from a write row, so only macOS refuses this (SANDBOX-14).
    if cfg!(target_os = "macos") {
        refused.push(
            with_a_repository(Workflow::new("refused", "a script writes a git hook"))
                .setup(shell("mkdir -p work/.git/hooks"))
                .stage(shell(
                    "printf '#!/bin/sh\\n' > work/.git/hooks/post-checkout",
                ))
                .refused(),
        );
    }
    refused
}

#[cfg(all(test, unix))]
#[allow(clippy::unwrap_used, reason = "test helpers unwrap")]
mod tests {
    use super::*;
    use crate::testutil::scratch_dir;
    use std::os::unix::ffi::OsStringExt;
    use std::sync::atomic::{AtomicUsize, Ordering};

    /// A file or directory a stage can plant, under a row it holds, and a genuine one beside it that
    /// is outside every row.
    fn planted_and_genuine(name: &str) -> (PathBuf, PathBuf, PathBuf) {
        let session = scratch_dir(&format!("{name}-session"));
        let safe = scratch_dir(&format!("{name}-safe"));
        for dir in [&session, &safe] {
            let _ = std::fs::remove_dir_all(dir);
        }
        let planted_bin = session.join(".venv").join("bin");
        let genuine_bin = safe.join("venv").join("bin");
        for dir in [&planted_bin, &genuine_bin] {
            std::fs::create_dir_all(dir).unwrap();
        }
        let planted = planted_bin.join("tool");
        let genuine = genuine_bin.join("tool");
        for file in [&planted, &genuine] {
            std::fs::write(file, "#!/bin/sh\n").unwrap();
            std::fs::set_permissions(file, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        (session, planted, genuine)
    }

    fn judged(writable: &Path) -> impl Fn(&Path) -> bool {
        let row = writable.to_path_buf();
        move |file: &Path| {
            bravebot_sandbox::programs::outside_stage_writable_with(
                file,
                std::slice::from_ref(&row),
                &[],
            )
        }
    }

    /// The command a stage's program is started with, when the environment holds `name` as `value`.
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn stage_with(name: &OsStr, value: &OsStr, writable: &Path) -> Command {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let index = NEXT.fetch_add(1, Ordering::Relaxed);
        let places = Places::new(
            &scratch_dir(&format!("usability-places-{}", std::process::id())),
            index,
            "stage",
        )
        .unwrap();
        stage_command(
            Path::new("/usr/bin/git"),
            &[],
            &places,
            None,
            [(name.to_os_string(), value.to_os_string())],
            &judged(writable),
        )
        .expect("an absolute path")
    }

    /// The command the stored-login `gh` is started with, when the environment holds `name` as
    /// `value`.
    fn login_with(name: &OsStr, value: &OsStr, writable: &Path) -> Command {
        login_in(None, name, value, writable)
    }

    /// [`login_with`] for the run under `confinement`, or the run with none.
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn login_in(
        confinement: Option<&Confinement>,
        name: &OsStr,
        value: &OsStr,
        writable: &Path,
    ) -> Command {
        let home = scratch_dir(&format!("usability-login-home-{}", std::process::id()));
        std::fs::create_dir_all(&home).unwrap();
        login_command(
            Path::new("/usr/bin/gh"),
            &["auth".to_string(), "token".to_string()],
            &home,
            writable,
            confinement,
            [(name.to_os_string(), value.to_os_string())],
            &judged(writable),
        )
        .expect("an absolute path")
    }

    fn removed(command: &Command, name: &OsStr) -> bool {
        command
            .get_envs()
            .any(|(set, now)| set == name && now.is_none())
    }

    fn set_to(command: &Command, name: &str) -> Option<OsString> {
        command
            .get_envs()
            .find(|(set, _)| *set == OsStr::new(name))
            .and_then(|(_, now)| now.map(OsStr::to_os_string))
    }

    /// Whether a stage's program is started without `name`, when the environment holds `value`.
    ///
    /// A name the start sets again to a value of its own, as `RUSTUP_HOME` is, counts as withheld
    /// when that value is not the one given.
    fn withheld(name: &str, value: &Path, writable: &Path) -> bool {
        let command = stage_with(OsStr::new(name), value.as_os_str(), writable);
        removed(&command, OsStr::new(name))
            || set_to(&command, name).is_some_and(|now| now != value.as_os_str())
    }

    /// The regression it rejects: leaving the names that choose code out of `HOST_VARIABLES`, so a
    /// setup stage or a control run starts `git` or `make` with a template directory, helper
    /// directory, common directory, makefile or developer directory the person's environment names
    /// (brave/bravebot#3797). The value is a genuine file outside every row, so the removal is not
    /// a judgment of the value. `GOENV` is set again to `off` by the start, so it counts as
    /// withheld because the value the person's environment held does not reach the stage.
    #[test]
    fn the_variables_that_choose_the_code_a_stage_runs_are_removed_whatever_they_hold() {
        let (session, _planted, genuine) = planted_and_genuine("usability-host");

        for name in [
            "GIT_TEMPLATE_DIR",
            "GIT_EXEC_PATH",
            "GIT_COMMON_DIR",
            "MAKEFILES",
            "DEVELOPER_DIR",
            "GOROOT",
        ] {
            assert!(HOST_VARIABLES.contains(&name), "{name}");
            let parent = genuine.parent().unwrap();
            assert!(
                removed(
                    &stage_with(OsStr::new(name), parent.as_os_str(), &session),
                    OsStr::new(name)
                ),
                "{name}"
            );
        }
        assert!(HOST_VARIABLES.contains(&"GOENV"));
        assert!(withheld("GOENV", genuine.parent().unwrap(), &session));
        let goenv = stage_with(OsStr::new("GOENV"), genuine.as_os_str(), &session);
        assert_eq!(set_to(&goenv, "GOENV"), Some(OsString::from("off")));
        for name in HOST_VARIABLES {
            assert!(withheld(name, &genuine, &session), "{name}");
        }
    }

    /// The regression it rejects: dropping one of the twelve host variables that moved a read row
    /// or handed a stage an agent socket before brave/bravebot#3797, which no test named. Each name
    /// is written here, and the check reads the command a stage is started with and not the list,
    /// so a name missing from `HOST_VARIABLES` fails it. `GIT_CONFIG_GLOBAL` and `GIT_CONFIG_SYSTEM`
    /// also begin `GIT_CONFIG_`, so the checked start removes them as well; the test still holds
    /// that they are removed.
    #[test]
    fn the_twelve_host_variables_that_move_a_read_row_or_hand_over_a_socket_are_removed() {
        let (session, _planted, genuine) = planted_and_genuine("usability-older-host");

        assert!(withheld("CARGO_HOME", &genuine, &session));
        assert!(withheld("GH_CONFIG_DIR", &genuine, &session));
        assert!(withheld("GIT_ASKPASS", &genuine, &session));
        assert!(withheld("GIT_CONFIG_GLOBAL", &genuine, &session));
        assert!(withheld("GIT_CONFIG_SYSTEM", &genuine, &session));
        assert!(withheld("GIT_DIR", &genuine, &session));
        assert!(withheld("GIT_WORK_TREE", &genuine, &session));
        assert!(withheld("SSH_ASKPASS", &genuine, &session));
        assert!(withheld("SSH_AUTH_SOCK", &genuine, &session));
        assert!(withheld("XDG_CACHE_HOME", &genuine, &session));
        assert!(withheld("XDG_CONFIG_HOME", &genuine, &session));
        assert!(withheld("XDG_DATA_HOME", &genuine, &session));
    }

    /// The regression it rejects: removing only `GIT_CONFIG_COUNT`, or only index 0, so
    /// `core.hooksPath` or `core.fsmonitor` set through `GIT_CONFIG_KEY_1` and
    /// `GIT_CONFIG_VALUE_1` or through `GIT_CONFIG_PARAMETERS` still reaches `git`; and removing the
    /// prefix so widely that `GIT_CONFIG_NOSYSTEM`, which the suite sets itself, is lost.
    #[test]
    fn git_configuration_given_through_the_environment_is_removed_for_any_index() {
        let (session, _planted, genuine) = planted_and_genuine("usability-config");

        for name in [
            "GIT_CONFIG_COUNT",
            "GIT_CONFIG_KEY_0",
            "GIT_CONFIG_KEY_1",
            "GIT_CONFIG_KEY_17",
            "GIT_CONFIG_VALUE_0",
            "GIT_CONFIG_VALUE_1",
            "GIT_CONFIG_VALUE_17",
            "GIT_CONFIG_PARAMETERS",
        ] {
            assert!(withheld(name, &genuine, &session), "{name}");
        }
        let nosystem = stage_with(OsStr::new("GIT_CONFIG_NOSYSTEM"), OsStr::new("0"), &session);
        assert_eq!(
            set_to(&nosystem, "GIT_CONFIG_NOSYSTEM"),
            Some(OsString::from("1"))
        );
    }

    /// The regression it rejects: unwrapping a variable's name as text, so a variable whose name is
    /// not UTF-8 panics the start. A name that begins `GIT_CONFIG_` is removed whatever follows,
    /// since the prefix rule of a checked start reads the name's bytes. A non-text name `cargo`
    /// does not read is not one the suite removes, so the start leaves it as it is.
    #[test]
    fn a_variable_name_that_is_not_text_does_not_break_a_start() {
        let (session, _planted, genuine) = planted_and_genuine("usability-bytes");
        let config = OsString::from_vec(b"GIT_CONFIG_KEY_\xff".to_vec());
        let target = OsString::from_vec(b"CARGO_TARGET_\xff_LINKER".to_vec());

        assert!(removed(
            &stage_with(&config, genuine.as_os_str(), &session),
            &config
        ));
        assert!(!removed(
            &stage_with(&target, genuine.as_os_str(), &session),
            &target
        ));
    }

    /// The regression it rejects: a variable that names a program or options, set by the person to
    /// one a stage may write, reaching `git`, `make`, `cargo` or `go`; a name dropped from the
    /// list, or listed with the wrong kind, which the loops over the list cannot see because they
    /// read the list they check.
    #[test]
    fn a_program_or_option_variable_of_a_workflow_tool_is_removed() {
        let (session, planted, genuine) = planted_and_genuine("usability-selectors");

        for (name, _) in CODE_SELECTORS {
            assert!(withheld(name, &planted, &session), "{name} was kept");
        }
        for (name, kind) in CODE_SELECTORS {
            if matches!(kind, Names::Options) {
                assert!(withheld(name, &genuine, &session), "{name} was kept");
                continue;
            }
            assert!(!withheld(name, &genuine, &session), "{name} was removed");
        }
        for name in [
            "GIT_SSH",
            "GIT_EXTERNAL_DIFF",
            "RUSTC",
            "RUSTC_WRAPPER",
            "RUSTC_WORKSPACE_WRAPPER",
            "CARGO_BUILD_RUSTC_WRAPPER",
            "CARGO_BUILD_RUSTC",
            "CARGO_BUILD_RUSTC_WORKSPACE_WRAPPER",
            "CARGO_BUILD_RUSTDOC",
            "RUSTDOC",
        ] {
            assert!(withheld(name, &planted, &session), "{name}");
            assert!(!withheld(name, &genuine, &session), "{name}");
        }
        for name in [
            "GIT_SSH_COMMAND",
            "GIT_PROXY_COMMAND",
            "GIT_SEQUENCE_EDITOR",
            "MAKEFLAGS",
            "GNUMAKEFLAGS",
            "MFLAGS",
            "RUSTFLAGS",
            "CARGO_ENCODED_RUSTFLAGS",
            "CARGO_BUILD_RUSTFLAGS",
            "RUSTDOCFLAGS",
            "CARGO_ENCODED_RUSTDOCFLAGS",
            "CARGO_BUILD_RUSTDOCFLAGS",
            "CARGO_REGISTRY_CREDENTIAL_PROVIDER",
            "CARGO_REGISTRY_GLOBAL_CREDENTIAL_PROVIDERS",
            "CARGO_REGISTRIES_BRAVEBOT_PROBE_CREDENTIAL_PROVIDER",
            "MAKE",
            "RM",
            "AR",
            "AS",
            "FC",
            "PC",
            "M2C",
            "LEX",
            "YACC",
            "LINT",
            "TEXI2DVI",
            "MAKEINFO",
            "GET",
            "CO",
            "CFLAGS",
            "CPPFLAGS",
            "CXXFLAGS",
            "LDFLAGS",
            "LDLIBS",
            "TARGET_ARCH",
            "CGO_CFLAGS",
            "CGO_CPPFLAGS",
            "GOFLAGS",
        ] {
            assert!(withheld(name, &genuine, &session), "{name}");
        }
    }

    /// The regression it rejects: leaving the names found by running `cargo`, `npm`, `go` and
    /// `python3` (brave/bravebot#3811) out of the start, matching `npm_config_` in one case only,
    /// removing a name that only begins like one, or leaving a stage without the `RUSTUP_HOME` the
    /// `cargo` proxy needs once a person's value is removed.
    #[test]
    fn the_names_found_by_running_cargo_npm_go_and_python_are_removed() {
        let (session, planted, genuine) = planted_and_genuine("usability-found");

        for name in [
            "CARGO_TARGET_AARCH64_APPLE_DARWIN_RUSTFLAGS",
            "CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_RUSTDOCFLAGS",
            "npm_config_script_shell",
            "NPM_CONFIG_SCRIPT_SHELL",
            "Npm_Config_Userconfig",
            "npm_config_init_module",
            "GOCACHEPROG",
            "_PYTHON_SYSCONFIGDATA_NAME",
            "PY_SAX_PARSER",
            "CC",
            "CXX",
            "CGO_LDFLAGS",
            "GOAUTH",
            "CGO_CXXFLAGS",
            "CGO_FFLAGS",
            "CARGO_DOC_BROWSER",
            "MAKE_COMMAND",
            "OBJC",
            "TEX",
            "TANGLE",
            "CTANGLE",
            "WEAVE",
            "CWEAVE",
            "OUTPUT_OPTION",
            "FFLAGS",
            "ASFLAGS",
            "OBJCFLAGS",
            "GCC_EXEC_PREFIX",
            "GCC_COMPARE_DEBUG",
            "MAKEOVERRIDES",
            "CARGO_CREDENTIAL_ALIAS_PROBE",
            "COMPILE.c",
            "COMPILE.cc",
            "LINK.c",
            "PREPROCESS.S",
            "LEX.l",
            "YACC.y",
            "LINT.c",
            "CPP",
            "TARGET_MACH",
            ".SHELLFLAGS",
        ] {
            assert!(withheld(name, &genuine, &session), "{name}");
        }
        // A directory list and a directory outside every row are kept; a planted one is removed.
        for name in [
            "COMPILER_PATH",
            "OPENSSL_MODULES",
            "OPENSSL_ENGINES",
            "OPENSSL_CONF",
        ] {
            assert!(withheld(name, &planted, &session), "{name} was kept");
            assert!(!withheld(name, &genuine, &session), "{name} was removed");
        }
        for name in [
            "COMPILE",
            "COMPILE.",
            "LINKER",
            "CARGO_CREDENTIAL_ALIA",
            ".SHELL",
            "SHELLFLAGS",
            "X.SHELLFLAGS",
        ] {
            assert!(!withheld(name, &genuine, &session), "{name} was removed");
        }
        for name in [
            "RUSTUP_TOOLCHAIN",
            "RUSTUP_HOME",
            "NODE_PATH",
            "PKG_CONFIG",
            "PYTHONEXECUTABLE",
            "_PYTHON_SYSCONFIGDATA_PATH",
            "PYTHON",
            "NODE_GYP_FORCE_PYTHON",
            "GCCGO",
            "BROWSER",
        ] {
            assert!(withheld(name, &planted, &session), "{name} was kept");
            assert!(!withheld(name, &genuine, &session), "{name} was removed");
        }
        for name in ["npm_config", "CARGO_TARGET_DIR", "CARGO_TARGET_X_FLAGS"] {
            assert!(!withheld(name, &genuine, &session), "{name} was removed");
        }
        if let Some(real) = std::env::var_os("HOME") {
            let account = Path::new(&real).join(".rustup").into_os_string();
            // A removed value is replaced.
            let command = stage_with(OsStr::new("RUSTUP_HOME"), planted.as_os_str(), &session);
            assert_eq!(set_to(&command, "RUSTUP_HOME"), Some(account.clone()));
            // An environment that holds none is given the account's.
            let command = stage_with(OsStr::new("NODE_PATH"), genuine.as_os_str(), &session);
            assert_eq!(set_to(&command, "RUSTUP_HOME"), Some(account));
            // A value that is kept is the one held, whatever this process's environment has.
            let command = stage_with(OsStr::new("RUSTUP_HOME"), genuine.as_os_str(), &session);
            assert_eq!(set_to(&command, "RUSTUP_HOME"), None);
            assert!(!removed(&command, OsStr::new("RUSTUP_HOME")));
        }
    }

    /// The regression it rejects: removing `HOST_RANLIB` and `RANLIB_<triple>` and leaving the plain
    /// `RANLIB`, `NVCC`, `ARFLAGS` and `RANLIBFLAGS`, which the `cc` crate reads when none of its
    /// per-target spellings is set (brave/bravebot#3859); or keeping one because its value names a
    /// directory outside every one a stage may write, when it holds a program with arguments or flags.
    #[test]
    fn the_plain_ranlib_nvcc_and_archiver_flag_names_the_cc_crate_reads_are_removed() {
        let (session, planted, genuine) = planted_and_genuine("usability-plain-cc");

        for name in ["RANLIB", "NVCC", "ARFLAGS", "RANLIBFLAGS"] {
            assert!(withheld(name, &planted, &session), "{name} was kept");
            assert!(withheld(name, &genuine, &session), "{name} was kept");
            let per_target = format!("HOST_{name}");
            assert!(withheld(&per_target, &planted, &session), "{per_target}");
        }
        for name in [
            "RANLIB_PATH",
            "NVCC_PREPEND_FLAGS",
            "ARFLAGS_",
            "RANLIBFLAGS_X",
        ] {
            assert!(!withheld(name, &genuine, &session), "{name} was removed");
        }
    }

    /// The regression it rejects: leaving the per-target spellings of the compiler, archiver and flags
    /// the `cc` crate reads (brave/bravebot#3859), because the list holds only the plain names; or
    /// matching only one spelling of the triple, only `CC` and not the other names, or only the
    /// `HOST_` form and not `TARGET_`; or removing a name that only begins like one, such as
    /// `CC_FORCE_DISABLE`, `PKG_CONFIG_PATH` and `CARGO_TARGET_DIR`; or unwrapping a name that is not
    /// text.
    #[test]
    fn the_per_target_names_the_cc_crate_reads_are_removed_whatever_they_hold() {
        let (session, planted, genuine) = planted_and_genuine("usability-per-target");

        for name in [
            "CC_aarch64-apple-darwin",
            "CC_aarch64_apple_darwin",
            "CC_x86_64-unknown-linux-gnu",
            "CC_x86_64_unknown_linux_gnu",
            "CC_armv7-unknown-linux-gnueabihf",
            "CXX_aarch64_apple_darwin",
            "CXX_x86_64-unknown-linux-gnu",
            "AR_aarch64_apple_darwin",
            "AR_x86_64-unknown-linux-gnu",
            "RANLIB_aarch64_apple_darwin",
            "NVCC_aarch64_apple_darwin",
            "CFLAGS_aarch64_apple_darwin",
            "CFLAGS_x86_64-unknown-linux-gnu",
            "CXXFLAGS_aarch64_apple_darwin",
            "ARFLAGS_aarch64_apple_darwin",
            "RANLIBFLAGS_aarch64_apple_darwin",
            "PKG_CONFIG_aarch64_apple_darwin",
            "PKG_CONFIG_x86_64-unknown-linux-gnu",
            "HOST_CC",
            "HOST_CXX",
            "HOST_AR",
            "HOST_RANLIB",
            "HOST_NVCC",
            "HOST_CFLAGS",
            "HOST_CXXFLAGS",
            "HOST_ARFLAGS",
            "HOST_RANLIBFLAGS",
            "HOST_PKG_CONFIG",
            "TARGET_CC",
            "TARGET_CXX",
            "TARGET_AR",
            "TARGET_RANLIB",
            "TARGET_CFLAGS",
            "TARGET_CXXFLAGS",
            "TARGET_PKG_CONFIG",
            "CROSS_COMPILE",
        ] {
            assert!(withheld(name, &planted, &session), "{name} was kept");
            assert!(withheld(name, &genuine, &session), "{name} was kept");
        }
        for name in [
            "CC_FORCE_DISABLE",
            "CC_ENABLE_DEBUG_OUTPUT",
            "CC_SHELL_ESCAPED_FLAGS",
            "CC_KNOWN_WRAPPER_CUSTOM",
            "CRATE_CC_NO_DEFAULTS",
            "CXXSTDLIB",
            "PKG_CONFIG_PATH",
            "PKG_CONFIG_LIBDIR",
            "PKG_CONFIG_SYSROOT_DIR",
            "PKG_CONFIG_ALLOW_CROSS",
            "HOST_CCFLAGS",
            "TARGET_ARCH_X",
            "CCACHE_DIR",
            "CC_",
            "CARGO_TARGET_DIR",
        ] {
            assert!(!withheld(name, &genuine, &session), "{name} was removed");
        }
        // The name is not text, and its lossy rendering is a name the family matches, so a match on
        // the lossy rendering removes it. The rendering written out is text and is removed.
        let bytes = OsString::from_vec(b"CC_aarch64\xff".to_vec());
        let lookalike = OsString::from("CC_aarch64\u{fffd}");
        assert_eq!(bytes.to_string_lossy(), lookalike.to_string_lossy());
        assert!(removed(
            &stage_with(&lookalike, genuine.as_os_str(), &session),
            &lookalike
        ));
        assert!(!removed(
            &stage_with(&bytes, genuine.as_os_str(), &session),
            &bytes
        ));
    }

    /// The regression it rejects: leaving `CARGO_TARGET_<triple>_LINKER` and `_RUNNER`, which name a
    /// program cargo runs, because they are a family and not in a fixed list; or removing every
    /// `CARGO_TARGET_` name, which includes `CARGO_TARGET_DIR`.
    #[test]
    fn the_program_cargo_runs_for_a_target_is_removed_and_its_target_directory_is_not() {
        let (session, _planted, genuine) = planted_and_genuine("usability-cargo");

        for name in [
            "CARGO_TARGET_AARCH64_APPLE_DARWIN_LINKER",
            "CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_RUNNER",
        ] {
            assert!(withheld(name, &genuine, &session), "{name}");
        }
        assert!(!withheld("CARGO_TARGET_DIR", &genuine, &session));
        assert!(!withheld("CARGO_TERM_COLOR", &genuine, &session));
    }

    /// The regression it rejects: leaving the dynamic loader's names on the stored-login `gh`, so
    /// `DYLD_INSERT_LIBRARIES` or `LD_PRELOAD` loads a library into it with the account's home
    /// (brave/bravebot#3797). The names are a prefix, so one that is in no list is removed too, and
    /// a name that only begins with the same letters is kept.
    #[test]
    fn the_loader_variables_are_removed_from_the_stored_login_gh_whatever_they_hold() {
        let (session, _planted, genuine) = planted_and_genuine("usability-loader");

        for name in [
            "DYLD_INSERT_LIBRARIES",
            "DYLD_FALLBACK_LIBRARY_PATH",
            "DYLD_PRINT_LIBRARIES",
            "LD_PRELOAD",
            "LD_LIBRARY_PATH",
            "LD_DEBUG",
        ] {
            let command = login_with(OsStr::new(name), genuine.as_os_str(), &session);
            assert!(removed(&command, OsStr::new(name)), "{name}");
        }
        let bytes = OsString::from_vec(b"LD_\xff".to_vec());
        assert!(removed(
            &login_with(&bytes, genuine.as_os_str(), &session),
            &bytes
        ));
        for name in ["LDAP_URI", "LDFLAGS", "DYLDX", "XDG_DATA_DIRS"] {
            let command = login_with(OsStr::new(name), genuine.as_os_str(), &session);
            assert!(!removed(&command, OsStr::new(name)), "{name}");
        }
    }

    /// The regression it rejects: starting the stored-login `gh` with `CodeSelectors::Kept`, so a
    /// generic name that selects code (`NODE_OPTIONS`, `GIT_CONFIG_COUNT`, `DEVELOPER_DIR`,
    /// `GIT_EXEC_PATH`) reaches it as the person's environment held it, with the account's home. A
    /// name that is an option, and one that names a place a stage may write, are removed; a name
    /// that names a directory outside every row is kept, so the start is a check and not a removal
    /// of every generic name. The loader and token tests above pass for a `Kept` start.
    #[test]
    fn a_generic_name_that_selects_code_is_checked_on_the_stored_login_gh() {
        let (session, planted, genuine) = planted_and_genuine("usability-login-generic");
        let planted = planted.parent().unwrap().to_path_buf();
        let genuine = genuine.parent().unwrap().to_path_buf();

        for name in ["DEVELOPER_DIR", "GIT_EXEC_PATH"] {
            let command = login_with(OsStr::new(name), planted.as_os_str(), &session);
            assert!(
                removed(&command, OsStr::new(name)),
                "{name} naming a directory a stage may write reached the login gh"
            );
            let command = login_with(OsStr::new(name), genuine.as_os_str(), &session);
            assert!(
                !removed(&command, OsStr::new(name)),
                "{name} naming a directory outside every row was removed"
            );
        }
        for name in ["NODE_OPTIONS", "GIT_CONFIG_COUNT", "GIT_CONFIG_GLOBAL"] {
            let command = login_with(OsStr::new(name), genuine.as_os_str(), &session);
            assert!(
                removed(&command, OsStr::new(name)),
                "{name} reached the login gh"
            );
        }
    }

    /// The regression it rejects: the token variables reaching the login `gh`, which would answer
    /// from the environment and hide a login the sandbox takes away. The four names are spelled
    /// here and `LOGIN_VARIABLES` must hold exactly them, so a name dropped from the list fails
    /// instead of shrinking the loop that checks it. Both runs are read, so removing the names only
    /// where no confinement is given fails too.
    #[test]
    fn the_token_variables_are_removed_from_the_stored_login_gh() {
        let (session, _planted, genuine) = planted_and_genuine("usability-login-token");
        let tokens = [
            "GH_TOKEN",
            "GITHUB_TOKEN",
            "GH_ENTERPRISE_TOKEN",
            "GITHUB_ENTERPRISE_TOKEN",
        ];
        let mut listed = LOGIN_VARIABLES.to_vec();
        listed.sort_unstable();
        let mut spelled = tokens.to_vec();
        spelled.sort_unstable();
        assert_eq!(listed, spelled);

        let home = scratch_dir(&format!(
            "usability-login-token-home-{}",
            std::process::id()
        ));
        std::fs::create_dir_all(&home).unwrap();
        let confinement = Confinement::here(vec![session.clone()], None, Some(&home))
            .expect("a platform with a base");
        for (run, confinement) in [("unconfined", None), ("confined", Some(&confinement))] {
            for name in tokens {
                let command =
                    login_in(confinement, OsStr::new(name), genuine.as_os_str(), &session);
                assert!(
                    removed(&command, OsStr::new(name)),
                    "{name} in the {run} run"
                );
            }
            // A name the start keeps shows that `removed` reads a removal and not any name.
            let command = login_in(
                confinement,
                OsStr::new("XDG_DATA_DIRS"),
                genuine.as_os_str(),
                &session,
            );
            assert!(
                !removed(&command, OsStr::new("XDG_DATA_DIRS")),
                "XDG_DATA_DIRS in the {run} run"
            );
        }
    }
}
