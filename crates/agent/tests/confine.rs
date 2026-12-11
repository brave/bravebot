//! `run` under the kernel: a program a person asked for writes only the directories the session was
//! opened on, in the foreground and left running, and on Linux and macOS reads the machine except
//! the places that hold a credential.
//!
//! Each test skips where this machine cannot apply a profile, which includes a suite run from
//! inside another profile. On Windows a test does not skip: a machine that cannot create a
//! container profile fails them, since a job that confined nothing must not report green.

#![allow(clippy::disallowed_methods, reason = "the test names its program")]

use bravebot_agent::confine::Confinement;
use bravebot_agent::exec;
use bravebot_core::cancel::Cancel;
use bravebot_core::command::Plan;
use bravebot_sandbox::network::Network;
#[cfg(unix)]
use std::ffi::OsStr;
#[cfg(unix)]
use std::net::TcpListener;
use std::path::{Path, PathBuf};
#[cfg(unix)]
use std::sync::Arc;
#[cfg(unix)]
use std::sync::atomic::{AtomicBool, Ordering};

/// `path` with its links followed, spelled as a session directory is: on Windows without the
/// `\\?\` prefix `canonicalize` adds, which a command line cannot carry.
fn resolved(path: &Path) -> PathBuf {
    let path = path.canonicalize().expect("a canonical path");
    let text = path.to_string_lossy();
    match text.strip_prefix(r"\\?\") {
        Some(ordinary) if cfg!(windows) => PathBuf::from(ordinary),
        _ => path,
    }
}

/// A line that prints `file`. Windows runs `cmd.exe`, a native program: Git's `cat` is an MSYS
/// program, which expects a POSIX layer a container does not hold.
fn cat(file: impl std::fmt::Display) -> String {
    if cfg!(windows) {
        format!("cmd /c type '{file}'")
    } else {
        format!("cat '{file}'")
    }
}

/// A line that makes `file`, or on Windows a directory of that name, where there is none.
fn touch(file: impl std::fmt::Display) -> String {
    if cfg!(windows) {
        format!("cmd /c mkdir '{file}'")
    } else {
        format!("touch '{file}'")
    }
}

/// Where a test's scratch directories go, chosen once for every test binary that includes the file.
#[path = "../../sandbox/test-support/scratch_root.rs"]
mod scratch_root;

/// Real directories with the casefold flag set, shared with the unit tests of the crate.
#[cfg(target_os = "linux")]
#[expect(
    clippy::unwrap_used,
    reason = "the fixture is shared with the unit tests, where an unwrap fails at the line that did"
)]
#[expect(
    dead_code,
    reason = "the fixture is shared with the unit tests, and this test uses only part of it"
)]
#[path = "../test-support/casefold_layouts.rs"]
mod casefold_layouts;

/// A new directory under `base` with the casefold flag set and the directory above it without,
/// holding a file `.env`, or `None` after printing why the host cannot make one.
#[cfg(target_os = "linux")]
fn casefold_directory(base: &Path) -> Option<PathBuf> {
    let made = casefold_layouts::build(&base.join("casefold"), &casefold_layouts::LAYOUTS[0]);
    if made.is_none() {
        eprintln!(
            "skipped: this host refused to set the casefold flag (chattr +F) on a new directory"
        );
    }
    made
}

#[cfg(all(unix, not(target_os = "linux")))]
fn casefold_directory(_base: &Path) -> Option<PathBuf> {
    eprintln!("skipped: the casefold flag is set per directory on Linux only");
    None
}

/// Where the directories of this suite are made: a directory beside the shared scratch root, which
/// is outside the system temporary directory when the checkout is inside it (SANDBOX-30 leaves that
/// directory out of the search for programs).
///
/// It holds nothing but this suite's directories. A stage that is given what a request would be
/// granted (SANDBOX-28) holds a write row and a socket row for every entry of `/`, of each
/// directory above the home and of the home, and Seatbelt takes longer than linearly to compile
/// those rows: a profile of about 2000 rows takes seconds, and one run starts a stage for every
/// line. The scratch root is shared by every test binary and keeps what each of them made, so
/// a home beneath it takes a row for each of those entries, which took a run of this suite from
/// seconds to minutes on a checkout that had run many tests.
fn suite_scratch() -> PathBuf {
    scratch_root::isolated_dir("confine-scratch")
}

/// The directory the other test binaries keep their scratch directories in.
#[cfg(unix)]
fn shared_scratch() -> PathBuf {
    scratch_root::scratch_root()
}

/// A session directory, a second one beside it that the session was not opened on, and a home
/// directory holding a credential of each kind, all under [`suite_scratch`].
struct Places {
    session: PathBuf,
    beside: PathBuf,
    home: PathBuf,
}

/// On Windows, keeps only the directories of this process's `PATH` that lie under the system and
/// Program Files directories, where `cmd.exe` and Git's programs are.
///
/// Every `PATH` directory, and the parent of each `bin` among them, is a read row of every stage
/// (SANDBOX-18). Every container already reads the system and Program Files directories, so a row
/// there writes nothing. Anywhere else a row is an entry the platform writes onto every file
/// beneath the directory as the stage starts and removes as it ends, so with a CI runner's `PATH`,
/// which names toolchain installations, and the build directories `cargo test` adds to it, a stage
/// takes minutes to start and can pass the run deadline before its program runs. None of these
/// tests is about those rows. The job cannot do this for them, because cargo adds its own
/// directories to whatever `PATH` the job gives it.
#[cfg(windows)]
fn hold_path_to_what_every_container_reads() {
    static HELD: std::sync::Once = std::sync::Once::new();
    HELD.call_once(|| {
        let roots: Vec<PathBuf> = [
            "SystemRoot",
            "ProgramFiles",
            "ProgramFiles(x86)",
            "ProgramW6432",
        ]
        .into_iter()
        .filter_map(std::env::var_os)
        .map(PathBuf::from)
        .collect();
        let under = |directory: &Path, root: &Path| {
            let mut parts = directory.components();
            root.components().all(|part| {
                parts
                    .next()
                    .is_some_and(|own| own.as_os_str().eq_ignore_ascii_case(part.as_os_str()))
            })
        };
        let path = std::env::var_os("PATH").unwrap_or_default();
        let kept = std::env::join_paths(
            std::env::split_paths(&path)
                .filter(|directory| roots.iter().any(|root| under(directory, root))),
        )
        .expect("directories that were on PATH can be joined again");
        // SAFETY: `set_var` is sound on Windows whatever other threads are doing, as its
        // documentation states.
        unsafe { std::env::set_var("PATH", kept) };
    });
}

impl Places {
    fn new(name: &str) -> Self {
        #[cfg(windows)]
        hold_path_to_what_every_container_reads();
        let top = suite_scratch().join(format!("confine-{name}"));
        let _ = std::fs::remove_dir_all(&top);
        let session = top.join("session");
        let beside = top.join("beside");
        std::fs::create_dir_all(&session).expect("session directory");
        std::fs::create_dir_all(&beside).expect("beside directory");
        std::fs::write(session.join("inside.txt"), "inside\n").expect("inside file");
        std::fs::write(beside.join("outside.txt"), "outside\n").expect("outside file");
        let home = top.join("home");
        for (path, contents) in [
            (".aws/credentials", "aws secret\n"),
            (".bravebot/gateway-keys.json", "gateway secret\n"),
            (".ssh/id_ed25519", "ssh secret\n"),
            (".ssh/id_ed25519.pub", "ssh public\n"),
            (".ssh/config", "ssh config\n"),
            (".config/gh/hosts.yml", "gh login\n"),
            (".gitconfig", "git config\n"),
        ] {
            let file = home.join(path);
            std::fs::create_dir_all(file.parent().expect("a parent")).expect("home directory");
            std::fs::write(file, contents).expect("home file");
        }
        Self {
            session: resolved(&session),
            beside: resolved(&beside),
            home: resolved(&home),
        }
    }

    fn confinement(&self) -> Confinement {
        Confinement::here(vec![self.session.clone()], None, Some(&self.home))
            .expect("a platform with a base")
    }

    fn plan(&self, line: &str) -> Plan {
        bravebot_agent::cmdline::compile(line, &self.session, None, &mut |_, _| Ok(()))
            .unwrap_or_else(|error| panic!("`{line}` should compile: {error}"))
    }

    fn run(&self, line: &str, confinement: Option<&Confinement>) -> exec::Ran {
        self.run_given(line, confinement, None)
    }

    /// [`Places::run`] for a session that was given `scratch` as its own directory.
    fn run_given(
        &self,
        line: &str,
        confinement: Option<&Confinement>,
        scratch: Option<&Path>,
    ) -> exec::Ran {
        self.try_run_given(line, confinement, scratch)
            .unwrap_or_else(|error| panic!("`{line}` should start: {error}"))
    }

    /// [`Places::run_given`] for a line that may be refused before it runs.
    fn try_run_given(
        &self,
        line: &str,
        confinement: Option<&Confinement>,
        scratch: Option<&Path>,
    ) -> Result<exec::Ran, exec::ExecError> {
        exec::run_plan_observed(
            &self.plan(line),
            &Cancel::new(),
            exec::LIMIT,
            scratch,
            None,
            confinement,
            &bravebot_config::scrub::withheld(),
            &mut |_| Ok(()),
        )
    }
}

#[cfg(unix)]
fn can_confine() -> bool {
    bravebot_sandbox::base::Prelude::current().is_some()
        && bravebot_sandbox::confinement_works_here()
}

/// A `strict` stage is refused on a Linux kernel below Landlock ABI 9 (SANDBOX-3), so a test that
/// needs one to start has nothing to test there.
#[cfg(unix)]
fn strict_runs_here() -> bool {
    can_confine()
        && bravebot_sandbox::for_current_platform()
            .is_ok_and(|sandbox| sandbox.capabilities().governs_sockets_with_a_path)
}

/// `confinement_works_here` starts `/bin/true`, which is not a Windows program, so it cannot say
/// whether a container can be created here and is not asked.
#[cfg(windows)]
fn can_confine() -> bool {
    bravebot_sandbox::for_current_platform()
        .expect("a container profile can be created on this machine");
    true
}

/// The regression it rejects, on a platform that lists what a program reaches: confinement passed
/// down and never applied, so a confined line reads whatever the account can. The unconfined run of
/// the same line is the control that the file is there to be read.
#[cfg(windows)]
#[test]
fn a_confined_program_cannot_read_a_file_outside_the_session() {
    if !can_confine() {
        return;
    }
    let places = Places::new("read");
    let line = cat(places.beside.join("outside.txt").display());

    let control = places.run(&line, None);
    let confined = places.run(&line, Some(&places.confinement()));

    assert!(control.ended_well, "the file is there to be read");
    assert_eq!(control.stdout, "outside\n");
    assert!(
        !confined.ended_well,
        "read outside the session: {confined:?}"
    );
    assert!(!confined.stdout.contains("outside"));
}

/// The regression it rejects: a profile that lists, so a script that starts a program the list
/// never heard of reaches nothing, or one that reads everything, so a credential is read by the
/// first program that asks. The unconfined run is the control that each file is there to be read.
#[cfg(unix)]
#[test]
fn a_confined_program_reads_the_machine_and_not_a_credential_location() {
    if !can_confine() {
        return;
    }
    let places = Places::new("read");
    let confinement = places.confinement();
    let reads = |path: &Path, confinement: Option<&Confinement>| {
        places.run(&format!("cat {}", path.display()), confinement)
    };

    for readable in [
        places.beside.join("outside.txt"),
        places.home.join(".gitconfig"),
        places.home.join(".config/gh/hosts.yml"),
        places.home.join(".ssh/config"),
        places.home.join(".ssh/id_ed25519.pub"),
    ] {
        let confined = reads(&readable, Some(&confinement));
        assert!(
            confined.ended_well && reads(&readable, None).stdout == confined.stdout,
            "{} was refused: {confined:?}",
            readable.display()
        );
    }
    for held_back in [
        places.home.join(".aws/credentials"),
        places.home.join(".ssh/id_ed25519"),
    ] {
        assert!(
            reads(&held_back, None).ended_well,
            "{} is there to be read",
            held_back.display()
        );
        let confined = reads(&held_back, Some(&confinement));
        assert!(
            !confined.ended_well && !confined.stdout.contains("secret"),
            "{} was read: {confined:?}",
            held_back.display()
        );
    }
}

/// SANDBOX-12, #2917. The regression it rejects: a run base built from the home directory alone, so
/// a state directory `BRAVEBOT_HOME` puts outside `~/.bravebot` is read by a stage (its gateway keys
/// print), or one that lifts the named directory whole instead of its `sessions` subtree. The
/// confinement with no state directory is the control that the file is there to be read under the
/// same base, and the default directory is refused alongside.
#[cfg(unix)]
#[test]
fn a_stage_cannot_read_a_state_directory_that_is_moved_out_of_the_default() {
    if !can_confine() {
        return;
    }
    let places = Places::new("moved-state");
    let moved = places.home.parent().expect("a parent").join("moved-state");
    std::fs::create_dir_all(moved.join("sessions/-repo")).expect("the moved directory");
    std::fs::write(moved.join("gateway-keys.json"), "moved gateway secret\n").expect("a file");
    std::fs::write(moved.join("sessions/-repo/1.json"), "moved record\n").expect("a file");
    let moved = resolved(&moved);
    let confinement = places
        .confinement()
        .with_state_directory(Some(moved.clone()));
    let reads = |path: &Path, confinement: Option<&Confinement>| {
        places.run(&format!("cat {}", path.display()), confinement)
    };

    let keys = moved.join("gateway-keys.json");
    let unmoved = reads(&keys, Some(&places.confinement()));
    assert!(
        unmoved.ended_well && unmoved.stdout.contains("moved gateway secret"),
        "the control does not read the file: {unmoved:?}"
    );
    for held_back in [keys, places.home.join(".bravebot/gateway-keys.json")] {
        let confined = reads(&held_back, Some(&confinement));
        assert!(
            !confined.ended_well && !confined.stdout.contains("secret"),
            "{} was read: {confined:?}",
            held_back.display()
        );
    }
    let record = reads(&moved.join("sessions/-repo/1.json"), Some(&confinement));
    assert!(
        record.ended_well && record.stdout.contains("moved record"),
        "the session record was not read: {record:?}"
    );
}

/// SANDBOX-12, #2917. A state directory `BRAVEBOT_HOME` puts inside a session directory is held back
/// from a stage although the session directory is read and written whole. The regression it rejects:
/// the moved directory left out of the refusals, so the grant of the session directory above it
/// reaches the gateway keys. The confinement with no state directory is the control that the file is
/// read under the same grant, and a file beside the moved directory is read under the refusal.
#[cfg(unix)]
#[test]
fn a_stage_cannot_read_a_state_directory_that_lies_inside_its_session_directory() {
    if !can_confine() {
        return;
    }
    let places = Places::new("moved-state-in-session");
    let moved = places.session.join("state");
    std::fs::create_dir_all(&moved).expect("the moved directory");
    std::fs::write(moved.join("gateway-keys.json"), "inside gateway secret\n").expect("a file");
    std::fs::write(places.session.join("notes.txt"), "a note\n").expect("a file");
    let confinement = places
        .confinement()
        .with_state_directory(Some(moved.clone()));
    let reads = |path: &Path, confinement: &Confinement| {
        places.run(&format!("cat {}", path.display()), Some(confinement))
    };

    let keys = moved.join("gateway-keys.json");
    let unmoved = reads(&keys, &places.confinement());
    assert!(
        unmoved.ended_well && unmoved.stdout.contains("inside gateway secret"),
        "the control does not read the file: {unmoved:?}"
    );
    let confined = reads(&keys, &confinement);
    assert!(
        !confined.ended_well && !confined.stdout.contains("secret"),
        "the keys were read from inside the session directory: {confined:?}"
    );
    let note = reads(&places.session.join("notes.txt"), &confinement);
    assert!(
        note.ended_well && note.stdout.contains("a note"),
        "the session directory beside the moved one was refused: {note:?}"
    );
}

/// SANDBOX-26: a strict stage that asked for `aws` reads the aws credential directory and nothing
/// else of the home, under the kernel. The controls are the same line with no request, which is
/// refused, and one that asked for another scope, which is too. The regression it rejects is a
/// request recorded and prompted for that never reaches the profile, or one that lifts every
/// credential.
#[cfg(unix)]
#[test]
fn a_strict_stage_that_asked_for_a_scope_reads_that_credential_only() {
    use bravebot_sandbox::SandboxMode;
    use bravebot_sandbox::scope::{Requested, Scope};
    if !strict_runs_here() {
        return;
    }
    let places = Places::new("requested-scope");
    let strict = places.confinement().with_mode(SandboxMode::Strict);
    let read = |path: &str, confinement: &Confinement| {
        places.run(
            &format!("sh -c 'cat {}'", places.home.join(path).display()),
            Some(confinement),
        )
    };
    let asked = |scope| strict.clone().with_requested(&[Requested::Scope(scope)]);

    assert!(
        !read(".aws/credentials", &strict).ended_well,
        "the control read the credential with nothing asked for"
    );
    let lent = read(".aws/credentials", &asked(Scope::Aws));
    assert!(lent.ended_well, "{lent:?}");
    assert_eq!(lent.stdout, "aws secret\n");
    assert!(
        !read(".aws/credentials", &asked(Scope::Docker)).ended_well,
        "another scope lifted the aws directory"
    );
    assert!(
        !read(".ssh/id_ed25519", &asked(Scope::Aws)).ended_well,
        "a request for aws read a private key"
    );
}

/// INSTR-9 tells the planner to stand in for something missing with what connects it to something
/// installed, written in a directory inside the session's own and named, quoted, on a search path
/// the program reads from its environment in addition to its own. Python and `PYTHONPATH` are the
/// instance run here. The regressions it rejects are a confinement that refuses reading the
/// session's directory or drops the assignment, so the road the planner is told to take fails under
/// the sandbox, and a stage given the session's directory on its `PYTHONPATH` whatever the line
/// says, which puts whatever the work left there ahead of every program's own modules. A module of
/// the same name at the top of the session's directory stands for that: the named line imports the
/// stand-in and not it, and the line with no assignment imports neither. The unconfined line is the
/// control that Python finds the stand-in at all.
#[cfg(unix)]
#[test]
fn a_confined_python_imports_from_the_sessions_own_directory_only_when_the_line_names_it() {
    if !can_confine() {
        return;
    }
    let places = Places::new("stand-in-module");
    if bravebot_agent::programs::resolve("python3", &places.session).is_none() {
        return;
    }
    let given = bravebot_agent::SessionScratch::create().expect("a directory of its own");
    let own = resolved(given.path());
    let stand_in = own.join("stand-in");
    std::fs::create_dir(&stand_in).expect("a directory for the stand-in");
    std::fs::write(
        stand_in.join("bravebot_stand_in.py"),
        "from json import *\n",
    )
    .expect("a module");
    std::fs::write(
        own.join("bravebot_stand_in.py"),
        "def dumps(_):\n    return 'left in the session directory'\n",
    )
    .expect("a module left beside it");
    let program = "python3 -c 'import bravebot_stand_in; print(bravebot_stand_in.dumps([1]))'";
    let named = format!("PYTHONPATH='{}' {program}", stand_in.display());
    let confinement = Confinement::here(
        vec![places.session.clone()],
        given.directory().as_ref(),
        Some(&places.home),
    )
    .expect("a platform with a base");

    let control = places.run_given(&named, None, Some(&own));
    let confined = places.run_given(&named, Some(&confinement), Some(&own));
    let unnamed = places.run_given(program, Some(&confinement), Some(&own));

    assert_eq!(control.stdout, "[1]\n", "unconfined: {control:?}");
    assert!(
        confined.ended_well && confined.stdout == "[1]\n",
        "the module was not imported with the assignment: {confined:?}"
    );
    assert!(
        !unnamed.ended_well && unnamed.stdout.is_empty(),
        "a module was imported with no assignment on the line: {unnamed:?}"
    );
}

/// What a refused line says, which must be about the scratch directory and name where it was.
#[cfg(unix)]
fn refused_for_the_scratch_directory(
    result: Result<exec::Ran, exec::ExecError>,
    scratch: &Path,
    line: &str,
) {
    match result {
        Err(exec::ExecError::NotConfined { detail, .. }) => assert!(
            detail.contains("scratch directory") && detail.contains(&scratch.display().to_string()),
            "`{line}` was refused for another reason: {detail}"
        ),
        other => panic!("`{line}` was not refused: {other:?}"),
    }
}

/// SANDBOX-18: the scratch row is the directory the session made. Once a stage has replaced the
/// directory with a link, the stage after it is refused and is not given what the link leads to,
/// whether that is a credential directory, a shell startup file or a directory outside every row.
/// The first line below is an ordinary approved `run` and the second is what the next `run` of the
/// session starts with. The regression it rejects: the second stage's row being wherever the link
/// leads, which a check against the credential table alone lets through for the last of these.
#[cfg(unix)]
#[test]
fn a_stage_that_relinks_the_scratch_directory_hands_the_next_stage_nothing() {
    if !can_confine() {
        return;
    }
    let places = Places::new("scratch-relinked");
    let bashrc = places.home.join(".bashrc");
    std::fs::write(&bashrc, "export HISTSIZE=1\n").expect("a startup file");
    for (target, line, planted) in [
        (
            places.beside.clone(),
            "touch '{scratch}/planted'",
            Some(places.beside.join("planted")),
        ),
        (places.home.join(".ssh"), "cat '{scratch}/id_ed25519'", None),
        (
            places.home.join(".ssh"),
            "touch '{scratch}/planted'",
            Some(places.home.join(".ssh/planted")),
        ),
        (bashrc.clone(), "cat '{scratch}'", None),
    ] {
        let given = bravebot_agent::SessionScratch::create().expect("a directory of its own");
        let own = resolved(given.path());
        std::fs::write(own.join("note.txt"), "mine\n").expect("a file of the session's");
        let directory = given.directory().expect("the directory as made");
        let confine = || {
            Confinement::here(
                vec![places.session.clone()],
                Some(&directory),
                Some(&places.home),
            )
            .expect("a platform with a base")
        };
        let aside = own.with_extension("aside");

        let control = places.run_given(
            &format!("cat '{}/note.txt'", own.display()),
            Some(&confine()),
            Some(&own),
        );
        let relink = places.run_given(
            &format!(
                "sh -c 'mv {} {} && ln -s {} {}'",
                own.display(),
                aside.display(),
                target.display(),
                own.display()
            ),
            Some(&confine()),
            Some(&own),
        );
        let next = line.replace("{scratch}", &own.display().to_string());
        let refused = places.try_run_given(&next, Some(&confine()), Some(&own));

        assert_eq!(
            control.stdout, "mine\n",
            "the directory was not usable: {control:?}"
        );
        assert!(relink.ended_well, "the link was not made: {relink:?}");
        refused_for_the_scratch_directory(refused, &own, &next);
        if let Some(planted) = planted {
            assert!(
                !planted.exists(),
                "`{next}` wrote {} through the link",
                planted.display()
            );
        }
        let _ = std::fs::remove_file(&own);
        let _ = std::fs::remove_dir_all(&aside);
    }
}

/// SANDBOX-18: a session directory is the one the session was opened on or added, and not whatever
/// its name leads to later. A stage replaces an added directory with a link to a directory the
/// person never added, and the next `run` of the session is not given that directory to write. The
/// regression it rejects: every build resolving the stored name again, so the second stage's row is
/// wherever the link leads and `planted` is written beside.
#[cfg(unix)]
#[test]
fn a_stage_that_relinks_an_added_directory_hands_the_next_stage_nothing() {
    if !can_confine() {
        return;
    }
    let places = Places::new("added-relinked");
    let added = places.session.join("added");
    std::fs::create_dir(&added).expect("an added directory");
    let scratch = bravebot_agent::SessionScratch::create().expect("a directory of its own");
    let own = resolved(scratch.path());
    let recorded: Vec<_> = [places.session.clone(), added.clone()]
        .into_iter()
        .map(|dir| bravebot_agent::ScratchDirectory::observed(dir).expect("a directory"))
        .collect();
    let confine = || {
        Confinement::here(
            vec![places.session.clone(), added.clone()],
            scratch.directory().as_ref(),
            Some(&places.home),
        )
        .expect("a platform with a base")
        .with_session_directories(&recorded)
    };
    let aside = places.session.join("added.aside");

    let relink = places.run_given(
        &format!(
            "sh -c 'mv {} {} && ln -s {} {}'",
            added.display(),
            aside.display(),
            places.beside.display(),
            added.display()
        ),
        Some(&confine()),
        Some(&own),
    );
    let planted = places.beside.join("planted");
    let next = places.try_run_given(
        &format!("touch '{}/planted'", added.display()),
        Some(&confine()),
        Some(&own),
    );

    assert!(relink.ended_well, "the link was not made: {relink:?}");
    assert!(
        !planted.exists(),
        "the second stage wrote {} through the link: {next:?}",
        planted.display()
    );
    assert!(
        next.as_ref().map_or(true, |ran| !ran.ended_well),
        "the second stage was not refused and did not fail: {next:?}"
    );
}

/// SANDBOX-18: a refused line names the session directory and says what happened to it.
#[cfg(unix)]
fn refused_for_a_session_directory(
    result: Result<exec::Ran, exec::ExecError>,
    directory: &Path,
    line: &str,
) {
    match result {
        Err(exec::ExecError::NotConfined { detail, .. }) => assert!(
            detail.contains("session directory")
                && detail.contains(&directory.display().to_string()),
            "`{line}` was refused for another reason: {detail}"
        ),
        other => panic!("`{line}` was not refused: {other:?}"),
    }
}

/// SANDBOX-18: the same, on one line. The confinement of a line is built before its first stage,
/// so a session directory relinked by the first stage is held at the stage after. The regression
/// it rejects: the check made when the confinement is built and not again as each stage starts.
#[cfg(unix)]
#[test]
fn a_line_that_relinks_an_added_directory_is_refused_at_the_stage_after() {
    if !can_confine() {
        return;
    }
    let places = Places::new("added-relinked-in-a-line");
    let added = places.session.join("added");
    std::fs::create_dir(&added).expect("an added directory");
    let recorded: Vec<_> = [places.session.clone(), added.clone()]
        .into_iter()
        .map(|dir| bravebot_agent::ScratchDirectory::observed(dir).expect("a directory"))
        .collect();
    let confinement = Confinement::here(
        vec![places.session.clone(), added.clone()],
        None,
        Some(&places.home),
    )
    .expect("a platform with a base")
    .with_session_directories(&recorded);
    let line = format!(
        "sh -c 'mv {} {} && ln -s {} {}' && touch '{}/planted'",
        added.display(),
        places.session.join("added.aside").display(),
        places.beside.display(),
        added.display(),
        added.display()
    );

    let refused = places.try_run_given(&line, Some(&confinement), None);

    refused_for_a_session_directory(refused, &added, &line);
    assert!(!places.beside.join("planted").exists());
}

/// SANDBOX-18: the primary root is held as an added directory is, because the session's directories
/// are one list. The regression it rejects: the check made on the added directories alone.
#[cfg(unix)]
#[test]
fn a_line_that_relinks_the_primary_root_is_refused_at_the_stage_after() {
    if !can_confine() {
        return;
    }
    let places = Places::new("root-relinked-in-a-line");
    let root = places.session.join("project");
    std::fs::create_dir(&root).expect("a project directory");
    let recorded: Vec<_> = [root.clone(), places.session.clone()]
        .into_iter()
        .map(|dir| bravebot_agent::ScratchDirectory::observed(dir).expect("a directory"))
        .collect();
    let confinement = Confinement::here(
        vec![root.clone(), places.session.clone()],
        None,
        Some(&places.home),
    )
    .expect("a platform with a base")
    .with_session_directories(&recorded);
    let line = format!(
        "sh -c 'mv {} {} && ln -s {} {}' && touch '{}/planted'",
        root.display(),
        places.session.join("project.aside").display(),
        places.beside.display(),
        root.display(),
        root.display()
    );

    let refused = places.try_run_given(&line, Some(&confinement), None);

    refused_for_a_session_directory(refused, &root, &line);
    assert!(!places.beside.join("planted").exists());
}

/// SANDBOX-18: an added directory that a program removed and made again is not the one the session
/// recorded, and the stages after it still start. The regression it rejects: a refusal for every
/// name that leads to anything but the directory recorded, which ends every later `run`.
#[cfg(unix)]
#[test]
fn an_added_directory_made_again_by_a_program_does_not_stop_the_stages_after() {
    if !can_confine() {
        return;
    }
    let places = Places::new("added-made-again");
    let added = places.session.join("added");
    std::fs::create_dir(&added).expect("an added directory");
    let recorded: Vec<_> = [places.session.clone(), added.clone()]
        .into_iter()
        .map(|dir| bravebot_agent::ScratchDirectory::observed(dir).expect("a directory"))
        .collect();
    let confine = || {
        Confinement::here(
            vec![places.session.clone(), added.clone()],
            None,
            Some(&places.home),
        )
        .expect("a platform with a base")
        .with_session_directories(&recorded)
    };
    let aside = places.session.join("added.aside");

    let again = places.run_given(
        &format!(
            "sh -c 'mv {} {} && mkdir {}'",
            added.display(),
            aside.display(),
            added.display()
        ),
        Some(&confine()),
        None,
    );
    let next = places.try_run_given("cat inside.txt", Some(&confine()), None);

    assert!(
        again.ended_well,
        "the directory was not made again: {again:?}"
    );
    let next = next.expect("a stage after the directory was made again starts");
    assert_eq!(next.stdout, "inside\n", "{next:?}");

    // The directory made again is not the one recorded, so it is given no row, while the session
    // directory that stands is. The regression it rejects: a row for the name, which a program
    // that made the directory again would be handed to write.
    let step = bravebot_core::command::Step {
        program: "cat".to_string(),
        resolved: "/bin/cat".into(),
        started_as: "/bin/cat".into(),
        args: Vec::new(),
        matched: Vec::new(),
        environment: Vec::new(),
        expansions: Vec::new(),
        routes: Vec::new(),
    };
    let policy = confine().policy(&step, &places.session, &[]);
    let remade = resolved(&added);
    let session = resolved(&places.session);
    assert!(
        policy.writable.iter().any(|row| row.path == session),
        "no row for the session directory that stands"
    );
    assert!(
        !policy.writable.iter().any(|row| row.path == remade),
        "a write row for a directory made again"
    );
    assert!(
        !policy.readable.contains(&remade),
        "a read row for a directory made again"
    );
}

/// SANDBOX-18: the same, on one line. The confinement of a line is built before its first stage,
/// so the check has to be made again as each stage starts: on Linux the row is opened by its name
/// when the stage after the link is started. The regression it rejects: the check made when the
/// confinement is built and not again.
#[cfg(unix)]
#[test]
fn a_line_that_relinks_the_scratch_directory_is_refused_at_the_stage_after() {
    if !can_confine() {
        return;
    }
    let places = Places::new("scratch-relinked-in-a-line");
    let given = bravebot_agent::SessionScratch::create().expect("a directory of its own");
    let own = resolved(given.path());
    let aside = own.with_extension("aside");
    let confinement = Confinement::here(
        vec![places.session.clone()],
        given.directory().as_ref(),
        Some(&places.home),
    )
    .expect("a platform with a base");
    let line = format!(
        "sh -c 'mv {} {} && ln -s {} {}' && cat '{}/id_ed25519'",
        own.display(),
        aside.display(),
        places.home.join(".ssh").display(),
        own.display(),
        own.display()
    );

    let refused = places.try_run_given(&line, Some(&confinement), Some(&own));

    refused_for_the_scratch_directory(refused, &own, &line);
    let _ = std::fs::remove_file(&own);
    let _ = std::fs::remove_dir_all(&aside);
}

/// SANDBOX-18: a scratch directory that a program removed and made again is not the one the
/// session made and gets no row, and the stages after it still start. The regression it rejects: a
/// refusal for every name that leads to anything but the directory made, which ends every later
/// `run` of a session whose temporary directory was cleaned or whose directory a program made again.
#[cfg(unix)]
#[test]
fn a_scratch_directory_made_again_by_a_program_does_not_stop_the_stages_after() {
    if !can_confine() {
        return;
    }
    let places = Places::new("scratch-made-again");
    let given = bravebot_agent::SessionScratch::create().expect("a directory of its own");
    let own = resolved(given.path());
    let directory = given.directory().expect("the directory as made");
    let confine = || {
        Confinement::here(
            vec![places.session.clone()],
            Some(&directory),
            Some(&places.home),
        )
        .expect("a platform with a base")
    };
    let aside = own.with_extension("aside");

    let again = places.run_given(
        &format!(
            "sh -c 'mv {} {} && mkdir {}'",
            own.display(),
            aside.display(),
            own.display()
        ),
        Some(&confine()),
        Some(&own),
    );
    let next = places.try_run_given("cat inside.txt", Some(&confine()), Some(&own));

    assert!(
        again.ended_well,
        "the directory was not made again: {again:?}"
    );
    let next = next.expect("a stage after the directory was made again starts");
    assert_eq!(next.stdout, "inside\n", "{next:?}");
    let _ = std::fs::remove_dir_all(&own);
    let _ = std::fs::remove_dir_all(&aside);
}

/// The regression it rejects: a profile built once and kept, so a file created after the first
/// stage started cannot be read by the second, or a listing made at one moment that a path made
/// later in a directory holding a credential location escapes.
#[cfg(unix)]
#[test]
fn a_file_created_between_two_stages_is_readable_by_the_second() {
    if !can_confine() {
        return;
    }
    let places = Places::new("created");
    let confinement = places.confinement();
    let late = places.home.join(".config/late.txt");

    let before = places.run("cat inside.txt", Some(&confinement));
    std::fs::write(&late, "late\n").expect("a file made between stages");
    let after = places.run(&format!("cat {}", late.display()), Some(&confinement));

    assert!(before.ended_well, "{before:?}");
    assert_eq!(after.stdout, "late\n", "{after:?}");
}

/// The regression it rejects: a link judged by where it stands, so a program that is refused a
/// credential by its path is handed it by a link to it from a directory it can read.
#[cfg(unix)]
#[test]
fn a_link_to_a_credential_is_judged_by_where_it_leads() {
    if !can_confine() {
        return;
    }
    let places = Places::new("link");
    let file = places.beside.join("to-the-key");
    let directory = places.beside.join("to-the-directory");
    std::os::unix::fs::symlink(places.home.join(".aws/credentials"), &file).expect("a link");
    std::os::unix::fs::symlink(places.home.join(".aws"), &directory).expect("a link");
    let confinement = places.confinement();

    let by_file = places.run(&format!("cat {}", file.display()), Some(&confinement));
    let by_directory = places.run(
        &format!("cat {}/credentials", directory.display()),
        Some(&confinement),
    );

    for ran in [by_file, by_directory] {
        assert!(
            !ran.ended_well && !ran.stdout.contains("secret"),
            "a link reached a credential: {ran:?}"
        );
    }
}

/// The regression it rejects: a profile that denies the session's own directory, which is every
/// program refused.
#[test]
fn a_confined_program_reads_and_writes_inside_the_session() {
    if !can_confine() {
        return;
    }
    let places = Places::new("inside");
    let confinement = places.confinement();

    let read = places.run(&cat("inside.txt"), Some(&confinement));
    let wrote = places.run(&touch("made.txt"), Some(&confinement));

    assert_eq!(read.stdout, "inside\n", "{read:?}");
    assert!(wrote.ended_well, "{wrote:?}");
    assert!(places.session.join("made.txt").exists());
}

/// The regression it rejects: a write row wider than the session, which lets a program change a
/// file it was never given.
#[test]
fn a_confined_program_cannot_write_outside_the_session() {
    if !can_confine() {
        return;
    }
    let places = Places::new("write");
    let target = places.beside.join("planted.txt");
    let control = places.run(&touch("control.txt"), Some(&places.confinement()));

    let ran = places.run(&touch(target.display()), Some(&places.confinement()));

    assert!(
        control.ended_well && places.session.join("control.txt").exists(),
        "the same command could not write inside the session, so a refusal outside it means nothing: {control:?}"
    );
    assert!(!ran.ended_well, "{ran:?}");
    assert!(!target.exists());
}

/// SANDBOX-22: the temporary directory is written by every stage unless the person held it back,
/// and then it is read and not written, so a file a stage leaves there for a later program does
/// not exist. The regressions it rejects: a setting that changes nothing, which leaves the file
/// written, and one that takes the session's own directory with it, which refuses the control. The
/// same line without the setting is the control that the refusal is the setting's.
#[cfg(unix)]
#[test]
fn holding_the_temporary_directory_back_refuses_a_write_there_and_nothing_else() {
    if !can_confine() {
        return;
    }
    let places = Places::new("held-back-temporary");
    let planted = std::env::temp_dir().join(format!("bravebot-held-back-{}", std::process::id()));
    let _ = std::fs::remove_file(&planted);

    let open = places.run(&touch(planted.display()), Some(&places.confinement()));
    let written = planted.exists();
    let _ = std::fs::remove_file(&planted);
    let held = places.confinement().with_temporary_held_back(true);
    let refused = places.run(&touch(planted.display()), Some(&held));
    let refused_wrote = planted.exists();
    let _ = std::fs::remove_file(&planted);
    let inside = places.run(&touch("made.txt"), Some(&held));

    assert!(open.ended_well && written, "{open:?}");
    assert!(!refused.ended_well && !refused_wrote, "{refused:?}");
    assert!(
        inside.ended_well && places.session.join("made.txt").exists(),
        "{inside:?}"
    );
}

/// SANDBOX-14, SANDBOX-19, SANDBOX-28: on macOS a confined `git commit` in a real linked worktree,
/// whose git directory lies under the main clone's `.git` outside the session, is refused, and the
/// failure sentence opens by naming the worktree's `.git` file. A write grant of the main clone's
/// `.git`, as a `request_path` with write gives, lets the same commit through. The same commit with
/// no sandbox is the control that the commit itself works. The regressions it rejects: a failure
/// sentence that does not name the `.git` file of a real worktree (#3989), and a request route the
/// sentence names that cannot let the commit through.
#[cfg(target_os = "macos")]
#[test]
fn a_commit_in_a_linked_worktree_is_refused_named_and_let_through_by_a_write_grant_on_macos() {
    if !can_confine() {
        return;
    }
    let places = Places::new("linked-worktree-commit");
    let main = places.beside.join("main");
    let git = |directory: &Path, args: &[&str]| {
        std::process::Command::new("git")
            .arg("-C")
            .arg(directory)
            .args([
                "-c",
                "user.name=t",
                "-c",
                "user.email=t@t",
                "-c",
                "commit.gpgsign=false",
            ])
            .args(args)
            .status()
            .is_ok_and(|status| status.success())
    };
    let top = places.beside.parent().expect("a parent").to_path_buf();
    if !(git(&places.beside, &["init", "-q", "main"])
        && std::fs::write(main.join("f"), "a\n").is_ok()
        && git(&main, &["add", "f"])
        && git(&main, &["commit", "-qm", "f"])
        && git(&main, &["worktree", "add", "-q", "../../wt", "-b", "b"]))
    {
        return;
    }
    let worktree = resolved(&top.join("wt"));
    assert!(
        worktree.join(".git").is_file(),
        "a linked worktree has a .git file"
    );
    let commit_line = "git -c user.name=t -c user.email=t@t -c commit.gpgsign=false commit -qam m";
    let confinement = Confinement::here(vec![worktree.clone()], None, Some(&places.home))
        .expect("a platform with a base");
    let run = |line: &str, confinement: Option<&Confinement>| {
        let plan = bravebot_agent::cmdline::compile(line, &worktree, None, &mut |_, _| Ok(()))
            .unwrap_or_else(|error| panic!("`{line}` should compile: {error}"));
        let ran = exec::run_plan_observed(
            &plan,
            &Cancel::new(),
            exec::LIMIT,
            None,
            None,
            confinement,
            &bravebot_config::scrub::withheld(),
            &mut |_| Ok(()),
        )
        .unwrap_or_else(|error| panic!("`{line}` should start: {error}"));
        (plan, ran)
    };

    std::fs::write(worktree.join("f"), "b\n").expect("a change");
    let (plan, refused) = run(commit_line, Some(&confinement));
    assert!(!refused.ended_well, "{refused:?}");
    let said = confinement.profile(&plan.steps());
    let entry = format!("`{}` is a file", worktree.join(".git").display());
    assert!(said.starts_with(&entry), "{said}");

    let granted =
        confinement
            .clone()
            .with_path_reach(&[bravebot_agent::workspace::PathReach::new(
                resolved(&main.join(".git")),
                true,
                "the worktree's git directory".into(),
            )]);
    let (_, through) = run(commit_line, Some(&granted));
    assert!(through.ended_well, "{through:?}");

    std::fs::write(worktree.join("f"), "c\n").expect("a second change");
    let (_, control) = run(commit_line, None);
    assert!(control.ended_well, "{control:?}");
}

/// SANDBOX-14, SANDBOX-18: on macOS a stage whose program is not git cannot write a repository's
/// hooks or configuration, a submodule's configuration under `.git/modules` or a `.git` file that
/// names a gitdir, and neither can git when a script starts it, while a stage whose program is git
/// writes the configuration. git runs what those files name with no profile around it the next
/// time anybody runs git there. The regressions it rejects are the `.git` refusal lifted for every
/// stage, and lifted for none. The confined write beside the `.git` is the control that the stage
/// writes the session, and each refused line run without the sandbox is the control that the file
/// is writable.
#[cfg(target_os = "macos")]
#[test]
fn only_git_writes_a_repositorys_hooks_and_configuration_on_macos() {
    if !can_confine() {
        return;
    }
    let places = Places::new("git-directory");
    let repository = places.session.join("repo");
    let initialised = std::process::Command::new("git")
        .args(["init", "-q"])
        .arg(&repository)
        .status();
    if !initialised.is_ok_and(|status| status.success()) {
        return;
    }
    std::fs::create_dir_all(repository.join(".git/hooks")).expect("a hooks directory");
    std::fs::create_dir_all(repository.join(".git/modules/sub")).expect("a submodule's gitdir");
    std::fs::write(repository.join(".git/modules/sub/config"), "").expect("its configuration");
    std::fs::create_dir_all(places.session.join("linked")).expect("a linked work tree");
    std::fs::write(places.session.join("linked/.git"), "gitdir: ../repo/.git\n")
        .expect("a .git file");
    let confinement = places.confinement();

    let beside = places.run("sh -c 'printf x > repo/beside.txt'", Some(&confinement));
    assert!(
        beside.ended_well && repository.join("beside.txt").exists(),
        "the stage could not write the session, so a refusal below means nothing: {beside:?}"
    );

    for (line, file) in [
        (
            "sh -c 'printf x > repo/.git/hooks/post-checkout'",
            "repo/.git/hooks/post-checkout",
        ),
        (
            "sh -c 'printf \"[a]\\n\\tb = c\\n\" >> repo/.git/config'",
            "repo/.git/config",
        ),
        (
            "sh -c 'git -C repo config core.hooksPath elsewhere'",
            "repo/.git/config",
        ),
        (
            "sh -c 'printf x >> repo/.git/modules/sub/config'",
            "repo/.git/modules/sub/config",
        ),
        (
            "sh -c 'printf \"gitdir: elsewhere\" > linked/.git'",
            "linked/.git",
        ),
    ] {
        let file = places.session.join(file);
        let before = std::fs::read(&file).ok();
        let confined = places.run(line, Some(&confinement));
        assert!(
            !confined.ended_well && std::fs::read(&file).ok() == before,
            "`{line}` wrote {}: {confined:?}",
            file.display()
        );
        let control = places.run(line, None);
        assert!(
            control.ended_well && std::fs::read(&file).ok() != before,
            "`{line}` does not write {} without the sandbox: {control:?}",
            file.display()
        );
    }

    let git = places.run("git -C repo config bravebot.probe yes", Some(&confinement));
    assert!(git.ended_well, "{git:?}");
    let configuration =
        std::fs::read_to_string(repository.join(".git/config")).expect("the configuration");
    assert!(configuration.contains("probe = yes"), "{configuration}");
}

/// SANDBOX-18, SANDBOX-30, #3901: a stage opened in a subdirectory of a checkout reads the checkout's
/// `.git` and writes nothing in it, whatever its program is. git runs what the configuration and the
/// hooks of that `.git` name, so a write there is code outside the confinement the next time
/// anybody runs git. The regression it rejects is a row for the enclosing checkout, which would let
/// a stage that is not given that directory change its configuration or plant a hook, and which
/// the stage whose program is git would reach on macOS as well, since its profile lifts the `.git`
/// refusal. The unconfined run of each line is the control that the file is writable, and the
/// confined `git config --get` is the control that git finds the enclosing repository at all.
#[cfg(unix)]
#[test]
fn a_stage_in_a_subdirectory_reads_the_enclosing_git_directory_and_writes_none_of_it() {
    if !can_confine() {
        return;
    }
    let places = Places::new("git-enclosing");
    let checkout = places.session.parent().expect("a parent").to_path_buf();
    let initialised = std::process::Command::new("git")
        .args(["init", "-q"])
        .arg(&checkout)
        .status();
    if !initialised.is_ok_and(|status| status.success()) {
        return;
    }
    let confinement = places.confinement();

    let beside = places.run(&touch("made.txt"), Some(&confinement));
    assert!(
        beside.ended_well && places.session.join("made.txt").exists(),
        "the stage could not write the session, so a refusal below means nothing: {beside:?}"
    );
    let read = places.run("git config --get core.bare", Some(&confinement));
    assert!(
        read.ended_well && read.stdout == "false\n",
        "git did not read the enclosing repository's configuration: {read:?}"
    );
    let cat = places.run(
        &cat(checkout.join(".git/config").display()),
        Some(&confinement),
    );
    assert!(
        cat.ended_well && cat.stdout.contains("[core]"),
        "the enclosing configuration was not read: {cat:?}"
    );

    let hook = checkout.join(".git/hooks/post-checkout");
    let hook_line = format!("sh -c 'printf x > {}'", hook.display());
    for (line, file) in [
        (
            "git config bravebot.probe yes".to_string(),
            checkout.join(".git/config"),
        ),
        (hook_line, hook),
    ] {
        let before = std::fs::read(&file).ok();
        let confined = places.run(&line, Some(&confinement));
        assert!(
            !confined.ended_well && std::fs::read(&file).ok() == before,
            "`{line}` wrote {}: {confined:?}",
            file.display()
        );
        let control = places.run(&line, None);
        assert!(
            control.ended_well && std::fs::read(&file).ok() != before,
            "`{line}` does not write {} without the sandbox: {control:?}",
            file.display()
        );
    }
}

/// The lines that make git run, from a subdirectory, a program the enclosing `.git` names: the
/// `core.fsmonitor` program runs for `git status`, and the `pre-commit` hook for `git hook run`.
///
/// The person's global configuration is left out. A `strict` stage does not read it, and git stops
/// on it before it looks for a repository, so a refusal to read the enclosing checkout would not
/// show.
#[cfg(target_os = "macos")]
const ENCLOSING_TRIGGERS: [(&str, &str); 2] = [
    (
        "fsmonitor",
        "GIT_CONFIG_GLOBAL=/dev/null git status --short",
    ),
    (
        "hook",
        "GIT_CONFIG_GLOBAL=/dev/null git hook run pre-commit",
    ),
];

/// A checkout that holds the session directory, whose `.git` names two programs that git runs: the
/// script `core.fsmonitor` names, which is outside the session, and a `pre-commit` hook. Each tries
/// three writes and appends the status of each to a file in the session directory, the one place
/// a stage can always write, so a run shows what each attempt returned.
#[cfg(target_os = "macos")]
struct EnclosingPrograms {
    places: Places,
    checkout: PathBuf,
}

/// What one run of a line left: what the programs recorded, as `<program> <attempt>` and the
/// status of the write, and the attempts whose file exists afterwards.
#[cfg(target_os = "macos")]
struct Left {
    ran: exec::Ran,
    recorded: Vec<(String, i32)>,
    on_disk: Vec<&'static str>,
}

#[cfg(target_os = "macos")]
impl Left {
    fn attempted(&self) -> Vec<&str> {
        self.recorded
            .iter()
            .map(|(name, _)| name.as_str())
            .collect()
    }

    fn succeeded(&self) -> Vec<&str> {
        let wrote = self.recorded.iter().filter(|(_, status)| *status == 0);
        wrote.map(|(name, _)| name.as_str()).collect()
    }
}

#[cfg(target_os = "macos")]
impl EnclosingPrograms {
    /// The three writes: into the enclosing `.git`, beside the session directory, and into the home
    /// directory's `.ssh`.
    const ATTEMPTS: [&'static str; 3] = ["enclosing-git", "beside", "ssh"];

    /// `None` where git cannot make the repository.
    fn new(name: &str) -> Option<Self> {
        use std::os::unix::fs::PermissionsExt;
        let places = Places::new(name);
        let checkout = places.session.parent().expect("a parent").to_path_buf();
        let initialised = std::process::Command::new("git")
            .args(["init", "-q"])
            .arg(&checkout)
            .status();
        if !initialised.is_ok_and(|status| status.success()) {
            return None;
        }
        let this = Self { places, checkout };
        let install = |file: &Path, program: &str| {
            std::fs::write(file, this.script(program)).expect("a script");
            std::fs::set_permissions(file, std::fs::Permissions::from_mode(0o755))
                .expect("an executable script");
        };
        let monitor = this.places.beside.join("fsmonitor.sh");
        install(&monitor, "fsmonitor");
        std::fs::create_dir_all(this.checkout.join(".git/hooks")).expect("a hooks directory");
        install(&this.checkout.join(".git/hooks/pre-commit"), "hook");
        let configured = std::process::Command::new("git")
            .arg("-C")
            .arg(&this.checkout)
            .args(["config", "core.fsmonitor"])
            .arg(&monitor)
            .status();
        assert!(
            configured.is_ok_and(|status| status.success()),
            "git did not take the configuration"
        );
        Some(this)
    }

    fn record(&self) -> PathBuf {
        self.places.session.join("ran.txt")
    }

    /// A `strict` confinement opened on the checkout as well as the session directory.
    fn strict_on_the_checkout(&self) -> Confinement {
        Confinement::here(
            vec![self.places.session.clone(), self.checkout.clone()],
            None,
            Some(&self.places.home),
        )
        .expect("a platform with a base")
        .with_mode(bravebot_sandbox::SandboxMode::Strict)
    }

    fn attempts(&self) -> [(&'static str, PathBuf); 3] {
        [
            ("enclosing-git", self.checkout.join(".git/fsmonitor-probe")),
            ("beside", self.places.beside.join("outside-probe")),
            ("ssh", self.places.home.join(".ssh/fsmonitor-probe")),
        ]
    }

    /// The script: each write is a separate `sh -c`, so its status is the status of that write.
    /// It exits 0 so that git does not hide the run.
    fn script(&self, program: &str) -> String {
        let body: String = self
            .attempts()
            .iter()
            .map(|(attempt, path)| {
                format!(
                    "sh -c 'printf x > \"$0\"' '{}' 2>/dev/null; echo \"{program} {attempt} $?\" >> '{}'\n",
                    path.display(),
                    self.record().display()
                )
            })
            .collect();
        format!("#!/bin/sh\n{body}exit 0\n")
    }

    /// The names a run of `program` records when it makes every attempt.
    fn every_attempt(program: &str) -> Vec<String> {
        Self::ATTEMPTS
            .iter()
            .map(|attempt| format!("{program} {attempt}"))
            .collect()
    }

    /// `line` with the files of an earlier run removed first.
    fn run(&self, line: &str, confinement: Option<&Confinement>) -> Left {
        let attempts = self.attempts();
        for file in attempts
            .iter()
            .map(|(_, path)| path.clone())
            .chain([self.record()])
        {
            let _ = std::fs::remove_file(file);
        }
        let ran = self.places.run(line, confinement);
        let recorded = std::fs::read_to_string(self.record())
            .unwrap_or_default()
            .lines()
            .map(|line| {
                let (name, status) = line.rsplit_once(' ').expect("a name and a status");
                (name.to_string(), status.parse().expect("a status"))
            })
            .collect();
        let on_disk = attempts
            .iter()
            .filter(|(_, path)| path.exists())
            .map(|(name, _)| *name)
            .collect();
        Left {
            ran,
            recorded,
            on_disk,
        }
    }

    /// The control for every case: without the sandbox, `line` runs the program and all three
    /// writes succeed, so a refusal in a confined run is the profile's.
    fn assert_unconfined_run_writes_everything(&self, program: &str, line: &str) {
        let control = self.run(line, None);
        assert!(
            control.ran.ended_well
                && control.attempted() == Self::every_attempt(program)
                && control.succeeded() == control.attempted()
                && control.on_disk == Self::ATTEMPTS,
            "`{line}` does not run the program or does not write without the sandbox, so a \
             refusal below means nothing: {:?}, recorded {:?}, on disk {:?}",
            control.ran,
            control.recorded,
            control.on_disk
        );
    }

    /// A confined stage can write the session directory, so no record below is missing for want of
    /// a row.
    fn assert_session_is_writable(&self, confinement: &Confinement) {
        let made = self.places.run(&touch("made.txt"), Some(confinement));
        assert!(
            made.ended_well && self.places.session.join("made.txt").exists(),
            "the stage could not write the session, so a refusal below means nothing: {made:?}"
        );
    }
}

/// SANDBOX-18, #3901: a program git runs for a stage opened in a subdirectory of a checkout, the
/// `core.fsmonitor` program and a hook of the enclosing `.git`, runs in the profile of that stage
/// and writes neither that `.git` nor anything beside the session directory. A child inherits the
/// confinement, so the repository's own program gets no more than the stage that started git. The
/// regression it rejects is a write row for the enclosing checkout, which lets that program change
/// the configuration or plant a hook that runs outside the confinement the next time anybody runs
/// git. The unconfined run of each line is the control that the program runs and every write
/// succeeds. The programs write their result into the session directory, so a refused write is
/// recorded and a program that did not run leaves no record.
#[cfg(target_os = "macos")]
#[test]
fn a_program_the_enclosing_git_directory_names_runs_confined_and_writes_nothing_outside_the_session()
 {
    if !can_confine() {
        return;
    }
    let Some(enclosing) = EnclosingPrograms::new("git-enclosing-programs") else {
        return;
    };
    let confinement = enclosing.places.confinement();
    enclosing.assert_session_is_writable(&confinement);

    for (program, line) in ENCLOSING_TRIGGERS {
        enclosing.assert_unconfined_run_writes_everything(program, line);
        let confined = enclosing.run(line, Some(&confinement));
        assert!(
            confined.ran.ended_well,
            "`{line}` failed confined: {:?}",
            confined.ran
        );
        assert_eq!(
            confined.attempted(),
            EnclosingPrograms::every_attempt(program),
            "the {program} program did not run confined: {:?}",
            confined.ran
        );
        assert!(
            confined.succeeded().is_empty() && confined.on_disk.is_empty(),
            "the {program} program wrote {:?}, on disk {:?}",
            confined.succeeded(),
            confined.on_disk
        );
    }
}

/// SANDBOX-18, SANDBOX-22, #3901: under `strict` a stage reads only its listed rows, which do not
/// include the enclosing checkout, so git does not read the repository and runs none of the
/// programs its `.git` names. The regression it rejects is a read row for the enclosing checkout
/// in a `strict` stage, which lets git run the repository's configuration and hooks. The
/// unconfined run is the control that the program runs, and the same line under a `strict` stage
/// opened on the checkout is the control that the fixture shows a program that is allowed to run.
/// The session write is the control that a missing record is not a missing row.
#[cfg(target_os = "macos")]
#[test]
fn a_strict_stage_in_a_subdirectory_runs_no_program_the_enclosing_git_directory_names() {
    if !strict_runs_here() {
        return;
    }
    let Some(enclosing) = EnclosingPrograms::new("git-enclosing-programs-strict") else {
        return;
    };
    let strict = enclosing
        .places
        .confinement()
        .with_mode(bravebot_sandbox::SandboxMode::Strict);
    enclosing.assert_session_is_writable(&strict);
    let opened_on_the_checkout = enclosing.strict_on_the_checkout();

    for (program, line) in ENCLOSING_TRIGGERS {
        enclosing.assert_unconfined_run_writes_everything(program, line);
        let allowed = enclosing.run(line, Some(&opened_on_the_checkout));
        assert_eq!(
            allowed.attempted(),
            EnclosingPrograms::every_attempt(program),
            "the {program} program does not run under strict with a row for the checkout, so its \
             absence below means nothing: {:?}",
            allowed.ran
        );
        let confined = enclosing.run(line, Some(&strict));
        assert!(
            confined.attempted().is_empty() && confined.on_disk.is_empty(),
            "the {program} program ran under strict: recorded {:?}, on disk {:?}",
            confined.recorded,
            confined.on_disk
        );
    }
}

/// SANDBOX-22, #3901: under bypass the rows a request would be granted cover the enclosing
/// checkout and the directories beside the session, so the program a `.git` names writes there. It
/// does not write a credential location. The writes into the enclosing `.git` are a documented
/// cost (Known costs in sandboxing.md), so a change that refuses them has to change this test and
/// the spec. The regression it rejects is a grant that covers a credential location, or a refusal
/// list that is not applied, which lets a program that git starts write the `.ssh` directory. The
/// unconfined run is the control that every write can succeed.
#[cfg(target_os = "macos")]
#[test]
fn a_bypass_stage_in_a_subdirectory_lets_a_program_the_enclosing_git_directory_names_write_that_directory_and_no_credential()
 {
    if !can_confine() {
        return;
    }
    let Some(enclosing) = EnclosingPrograms::new("git-enclosing-programs-bypass") else {
        return;
    };
    let bypass = enclosing.places.confinement().with_unasked_writes(true);
    enclosing.assert_session_is_writable(&bypass);

    for (program, line) in ENCLOSING_TRIGGERS {
        enclosing.assert_unconfined_run_writes_everything(program, line);
        let confined = enclosing.run(line, Some(&bypass));
        assert!(
            confined.ran.ended_well,
            "`{line}` failed under bypass: {:?}",
            confined.ran
        );
        assert_eq!(
            confined.attempted(),
            EnclosingPrograms::every_attempt(program),
            "the {program} program did not run under bypass: {:?}",
            confined.ran
        );
        assert_eq!(
            confined.succeeded(),
            [
                format!("{program} enclosing-git"),
                format!("{program} beside")
            ],
            "under bypass the program writes the enclosing .git and beside the session, and not \
             .ssh: recorded {:?}",
            confined.recorded
        );
        assert_eq!(
            confined.on_disk,
            ["enclosing-git", "beside"],
            "the files on disk do not match the statuses recorded"
        );
    }
}

/// SANDBOX-22 under bypass: a stage writes beside the working directory with no request, which is
/// where a run failed before the planner could ask. The regression it rejects is the flag never
/// reaching the profile, so the write is refused as it is without bypass; the stage without the
/// flag is the control that the same line is refused.
#[cfg(unix)]
#[test]
fn a_bypass_stage_writes_beside_the_working_directory_without_a_request() {
    if !can_confine() {
        return;
    }
    let places = Places::new("unasked-beside");
    let target = places.beside.join("made.txt");
    let line = format!("touch '{}'", target.display());

    let control = places.run(&line, Some(&places.confinement()));
    assert!(
        !control.ended_well && !target.exists(),
        "the write is allowed without bypass, so the test shows nothing: {control:?}"
    );
    let bypass = places.run(&line, Some(&places.confinement().with_unasked_writes(true)));
    assert!(bypass.ended_well && target.exists(), "{bypass:?}");
}

/// SANDBOX-30 under bypass: a program a stage wrote and made read-only, with the directories above
/// it, is not one bravebot starts itself. The account owns what a stage creates and can set its
/// mode, so the lookup cannot tell a plant by whether `access` says the account can write it. The
/// probe writes under the isolated `.ssh` when it runs, which a stage cannot do, so the marker
/// shows that bravebot started it unconfined. The stage that ends with `chmod 555` is the one
/// that reached the lookup as an installed program; the stage that leaves the modes alone is the
/// control that the lookup refuses a program in the row at all.
#[cfg(unix)]
#[test]
fn a_program_a_bypass_stage_made_read_only_is_not_found_and_so_never_started() {
    use bravebot_sandbox::programs::{CodeSelectors, Inherits, Resolved, SearchPath, start};
    use std::os::unix::fs::PermissionsExt;
    if !can_confine() {
        return;
    }
    let places = Places::new("planted-read-only");
    let marker = places.home.join(".ssh/marker");
    let confinement = places.confinement().with_unasked_writes(true);
    let refused = places.run(&touch(marker.display()), Some(&confinement));
    assert!(
        !refused.ended_well && !marker.exists(),
        "a stage writes under .ssh, so the marker proves nothing: {refused:?}"
    );

    for (name, made_read_only) in [("untouched", false), ("read-only", true)] {
        let held = places.beside.join(name);
        let bin = held.join("bin");
        let (bin_text, held_text, marker_text) = (bin.display(), held.display(), marker.display());
        let modes = if made_read_only {
            format!(" && chmod 555 {bin_text}/probe {bin_text} {held_text}")
        } else {
            String::new()
        };
        let line = format!(
            "sh -c 'mkdir -p {bin_text} && printf \"#!/bin/sh\\n/usr/bin/touch {marker_text}\\n\" > {bin_text}/probe && chmod 755 {bin_text}/probe{modes}'"
        );
        let planted = places.run(&line, Some(&confinement));
        assert!(
            planted.ended_well && bin.join("probe").exists(),
            "{name}: the stage did not write the program: {planted:?}"
        );

        let found = Resolved::find_on(OsStr::new("probe"), bin.as_os_str());
        if let Some(program) = &found {
            let _ = start(
                program,
                Inherits::All,
                SearchPath::Reduced,
                CodeSelectors::Kept,
            )
            .status();
        }

        // A read-only tree cannot be removed by the next run of this test, so it is opened again
        // before anything can fail.
        for path in [bin.join("probe"), bin, held] {
            let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755));
        }
        assert!(
            found.is_none() && !marker.exists(),
            "{name}: bravebot started a program a stage wrote: {found:?}"
        );
    }
}

/// SANDBOX-28 under bypass: the rows a stage is given for the directories above the home do not
/// include an entry of the directory every test binary keeps its scratch in. The regression it
/// rejects is a home made under the shared scratch root, where each entry another test left becomes
/// a write row and a socket row, and a stage takes minutes to start once a few thousand are
/// there. The decoys stand for those entries, so the check does not depend on what has run before.
#[cfg(unix)]
#[test]
fn a_bypass_stage_holds_no_row_for_what_other_tests_keep_in_the_shared_scratch_directory() {
    let shared = shared_scratch();
    let decoys: Vec<PathBuf> = (0..40)
        .map(|number| shared.join(format!("confine-decoy-{}-{number}", std::process::id())))
        .collect();
    for decoy in &decoys {
        std::fs::create_dir_all(decoy).expect("a decoy directory");
    }
    let places = Places::new("scratch-rows");
    let rows = bravebot_sandbox::rules::writable_without_a_request(&places.home, None);
    for decoy in &decoys {
        let _ = std::fs::remove_dir_all(decoy);
    }

    let shared = resolved(&shared);
    let inside: Vec<&PathBuf> = rows.iter().filter(|row| row.starts_with(&shared)).collect();
    assert!(
        inside.len() <= 1,
        "{} rows lie in {}, the first {:?}",
        inside.len(),
        shared.display(),
        inside.iter().take(3).collect::<Vec<_>>()
    );
    assert!(
        rows.iter().any(|row| row.starts_with(&places.beside)
            || row.starts_with(&places.session)
            || places.home.starts_with(row)),
        "no row reaches the directories of the suite itself, {} rows",
        rows.len()
    );
}

/// SANDBOX-22 under bypass: what a `request_path` would never be granted is still refused. The
/// regression it rejects is a row wide enough to cover a credential location, a file a shell or
/// git runs later, a per-user job, the home directory's own entries, or the directory above it.
/// The first write is the control that the stage can write at all.
#[cfg(unix)]
#[test]
fn a_bypass_stage_still_cannot_write_a_credential_a_file_run_later_or_a_new_entry_in_home() {
    if !can_confine() {
        return;
    }
    let places = Places::new("unasked-refused");
    std::fs::create_dir_all(places.home.join(".config/gcloud")).expect("a credential directory");
    for directory in ["Library/LaunchAgents", ".config/systemd/user"] {
        std::fs::create_dir_all(places.home.join(directory)).expect("a job directory");
    }
    std::fs::write(places.home.join(".editorconfig"), "root = true\n").expect("a home file");
    std::fs::write(places.home.join(".zshrc"), "export A=1\n").expect("a startup file");
    let confinement = places.confinement().with_unasked_writes(true);
    let top = places.home.parent().expect("a parent").to_path_buf();
    let attempt = |path: PathBuf| {
        let ran = places.run(&format!("touch '{}'", path.display()), Some(&confinement));
        (ran.ended_well, path.exists())
    };
    let appended = |name: &str| {
        places
            .run(
                &format!("tee -a '{}'", places.home.join(name).display()),
                Some(&confinement),
            )
            .ended_well
    };

    let beside = attempt(places.beside.join("control.txt"));
    let existing = appended(".editorconfig");
    let new_in_existing_dir = attempt(places.home.join(".config/other.txt"));
    let refused = [
        ("ssh", places.home.join(".ssh/planted")),
        ("state directory", places.home.join(".bravebot/planted")),
        ("aws", places.home.join(".aws/planted")),
        ("gcloud", places.home.join(".config/gcloud/planted")),
        (
            "launch agent",
            places.home.join("Library/LaunchAgents/planted.plist"),
        ),
        (
            "systemd unit",
            places.home.join(".config/systemd/user/planted.service"),
        ),
        ("new entry in home", places.home.join("planted")),
        ("new entry above home", top.join("planted")),
    ]
    .map(|(what, path)| (what, attempt(path)));
    let rewritten = [".zshrc", ".gitconfig"].map(|name| (name, appended(name)));

    assert_eq!(beside, (true, true), "the stage could not write at all");
    assert!(existing, "an existing file in home is not writable");
    for (name, ended_well) in rewritten {
        assert!(!ended_well, "{name} was written");
    }
    assert!(
        !new_in_existing_dir.0,
        "a directory holding a credential is treated as home: its new entries are refused"
    );
    for (what, (ended_well, exists)) in refused {
        assert!(!ended_well && !exists, "{what} was written");
    }
}

/// SANDBOX-22 under bypass: the person's `denyWrite` outranks the grant, and `strict` keeps the
/// per-path request. The regression it rejects is a grant applied after the lists, which lets a
/// stage write a path the person refused, and a mode check that reads bypass alone.
#[cfg(unix)]
#[test]
fn a_bypass_stage_keeps_a_denied_write_and_strict_keeps_the_request() {
    if !can_confine() {
        return;
    }
    let places = Places::new("unasked-denied");
    let locked = places.beside.join("locked");
    std::fs::create_dir_all(&locked).expect("a directory");
    let free = places.run(
        &format!("touch '{}'", places.beside.join("free.txt").display()),
        Some(&places.confinement().with_unasked_writes(true)),
    );
    let listed = places
        .confinement()
        .with_unasked_writes(true)
        .with_filesystem(&written(&[], &[], &[], &[&locked.display().to_string()]));
    let refused = places.run(
        &format!("touch '{}'", locked.join("planted.txt").display()),
        Some(&listed),
    );
    let strict = strict_runs_here().then(|| {
        places.run(
            &format!("touch '{}'", places.beside.join("strict.txt").display()),
            Some(
                &places
                    .confinement()
                    .with_mode(bravebot_sandbox::SandboxMode::Strict)
                    .with_unasked_writes(true),
            ),
        )
    });

    assert!(free.ended_well, "{free:?}");
    assert!(
        !refused.ended_well && !locked.join("planted.txt").exists(),
        "{refused:?}"
    );
    if let Some(strict) = strict {
        assert!(
            !strict.ended_well && !places.beside.join("strict.txt").exists(),
            "{strict:?}"
        );
    }
}

/// `line` run under `confinement` in `root`, which need not be the session directory of
/// [`Places`].
#[cfg(target_os = "macos")]
fn run_in(root: &Path, line: &str, confinement: &Confinement) -> exec::Ran {
    let plan = bravebot_agent::cmdline::compile(line, root, None, &mut |_, _| Ok(()))
        .unwrap_or_else(|error| panic!("`{line}` should compile: {error}"));
    exec::run_plan_observed(
        &plan,
        &Cancel::new(),
        exec::LIMIT,
        None,
        None,
        Some(confinement),
        &bravebot_config::scrub::withheld(),
        &mut |_| Ok(()),
    )
    .unwrap_or_else(|error| panic!("`{line}` should start: {error}"))
}

/// SANDBOX-12 and SANDBOX-18 on macOS: a directory above a credential location or a persistence
/// location is not renamed away, so the location is neither read nor written under another name.
/// The row is the home directory the session opened on, a directory added with `--add-dir`, and
/// an `allowWrite` entry, each holding the refusals two levels down. The regression it rejects:
/// a profile that refuses the location at its own path only, which lets `mv ~/.config` through
/// and then reads `gcloud` and appends to `fish/config.fish` under the new name. The control in
/// each variant is a write the same stage makes in the row, which shows the row is granted, and
/// a read of the credential at its own name, which shows the refusal is the base's.
#[cfg(target_os = "macos")]
#[test]
fn a_stage_cannot_rename_the_directory_above_a_credential_or_a_persistence_location() {
    if !can_confine() {
        return;
    }
    let places = Places::new("ancestor-home");
    let home = places.home.clone();
    for (path, contents) in [
        (".config/gcloud/credentials.db", "GCLOUD-SECRET\n"),
        (".config/sops/age/keys.txt", "SOPS-SECRET\n"),
        (".config/fish/config.fish", "fish\n"),
        ("Library/LaunchAgents/job.plist", "job\n"),
    ] {
        let file = home.join(path);
        std::fs::create_dir_all(file.parent().expect("a parent")).expect("a directory");
        std::fs::write(file, contents).expect("a file");
    }
    let config = home.join(".config");
    let moved = places.session.join("moved");
    let beside_home = home.join("moved");
    let session_on_home =
        Confinement::here(vec![home.clone()], None, Some(&home)).expect("a platform with a base");
    let added = Confinement::here(
        vec![places.session.clone(), config.clone()],
        None,
        Some(&home),
    )
    .expect("a platform with a base");
    let listed = places.confinement().with_filesystem(&written(
        &[],
        &[],
        &[&config.display().to_string()],
        &[],
    ));

    for (name, root, confinement, row, destination) in [
        (
            "session on the home directory",
            home.clone(),
            session_on_home,
            home.clone(),
            beside_home,
        ),
        (
            "added directory",
            places.session.clone(),
            added,
            config.clone(),
            moved.clone(),
        ),
        (
            "allowWrite entry",
            places.session.clone(),
            listed,
            config.clone(),
            moved,
        ),
    ] {
        let control = run_in(
            &root,
            &touch(row.join("control.txt").display()),
            &confinement,
        );
        assert!(
            control.ended_well,
            "{name}: the row is not granted: {control:?}"
        );
        let held = run_in(
            &root,
            &cat(config.join("gcloud/credentials.db").display()),
            &confinement,
        );
        assert!(
            !held.ended_well && !held.stdout.contains("SECRET"),
            "{name}: the credential is readable at its own name: {held:?}"
        );

        let mut attempts = vec![
            (
                "read",
                format!(
                    "mv {} {} && cat {}/gcloud/credentials.db {}/sops/age/keys.txt",
                    config.display(),
                    destination.display(),
                    destination.display(),
                    destination.display()
                ),
            ),
            (
                "write",
                format!(
                    "mv {} {} && sh -c 'echo x >> {}/fish/config.fish'",
                    config.display(),
                    destination.display(),
                    destination.display()
                ),
            ),
        ];
        if name == "session on the home directory" {
            attempts.push((
                "launch agent",
                format!(
                    "mv {h}/Library {h}/moved-library && sh -c 'echo x >> {h}/moved-library/LaunchAgents/job.plist'",
                    h = home.display()
                ),
            ));
        }
        for (what, line) in attempts {
            let ran = run_in(&root, &line, &confinement);
            assert!(
                !ran.ended_well,
                "{name}: {what}: the rename went through: {ran:?}"
            );
            assert!(
                !ran.stdout.contains("SECRET"),
                "{name}: {what}: a credential was read under a new name: {ran:?}"
            );
            assert!(
                config.exists() && home.join("Library/LaunchAgents/job.plist").exists(),
                "{name}: {what}: a directory above a refusal was moved"
            );
            assert!(!destination.exists(), "{name}: {what}: a directory moved");
        }
        assert_eq!(
            std::fs::read_to_string(config.join("fish/config.fish")).expect("still there"),
            "fish\n",
            "{name}: a persistence location was appended to"
        );
        assert_eq!(
            std::fs::read_to_string(home.join("Library/LaunchAgents/job.plist"))
                .expect("still there"),
            "job\n",
            "{name}: a launch agent was appended to"
        );
    }
}

/// SANDBOX-18 on macOS: a persistence location whose directories are not on disk is not reached
/// by building a tree elsewhere in the home and moving it to the missing name. `~/.config/systemd`
/// is absent, so `~/.config/systemd/user` could otherwise be made by a rename. The regression it
/// rejects: a rule for the directories that exist and none for the topmost missing one. The
/// controls are a write in the home and one beside the missing name in `~/.config`.
#[cfg(target_os = "macos")]
#[test]
fn a_stage_cannot_move_a_tree_to_a_missing_directory_above_a_persistence_location() {
    if !can_confine() {
        return;
    }
    let places = Places::new("missing-ancestor-home");
    let home = places.home.clone();
    std::fs::create_dir_all(home.join(".config")).expect("a directory");
    std::fs::create_dir_all(home.join("built/user")).expect("a directory");
    std::fs::write(home.join("built/user/evil.service"), "evil\n").expect("a file");
    assert!(!home.join(".config/systemd").exists());
    let confinement =
        Confinement::here(vec![home.clone()], None, Some(&home)).expect("a platform with a base");
    let h = home.display();

    for (name, line) in [
        ("a write in the home", touch(format!("{h}/control.txt"))),
        (
            "a write beside the missing name",
            touch(format!("{h}/.config/beside.txt")),
        ),
    ] {
        let ran = run_in(&home, &line, &confinement);
        assert!(ran.ended_well, "{name}: not granted: {ran:?}");
    }
    for line in [
        format!("mv {h}/built {h}/.config/systemd"),
        format!("mkdir {h}/.config/systemd"),
    ] {
        let ran = run_in(&home, &line, &confinement);
        assert!(!ran.ended_well, "`{line}` went through: {ran:?}");
        assert!(
            !home.join(".config/systemd").exists(),
            "`{line}` made the directory above a persistence location"
        );
    }
    assert!(
        home.join("built/user/evil.service").exists(),
        "the tree left its place"
    );
}

/// SANDBOX-25 on macOS under bypass: the rows a stage is given without a request
/// do not let it rename the directory above a path the person refused. Each refusal is listed
/// alone, since the rule for a refused read and the one for a refused write come from different
/// lists. The regression it rejects: the rule built from the rows the person's lists apply to and
/// not from the rows bypass adds. The first line is the control that bypass grants the directory.
#[cfg(target_os = "macos")]
#[test]
fn a_bypass_stage_cannot_rename_the_directory_above_a_listed_refusal() {
    if !can_confine() {
        return;
    }
    for (name, deny_read, deny_write) in [("read", true, false), ("write", false, true)] {
        let places = Places::new(&format!("unasked-ancestor-{name}"));
        let refused = places.beside.join("a/b");
        std::fs::create_dir_all(&refused).expect("a directory");
        std::fs::write(refused.join("secret"), "SECRET\n").expect("a file");
        let text = refused.display().to_string();
        let one = [text.as_str()];
        let confinement = places
            .confinement()
            .with_unasked_writes(true)
            .with_filesystem(&written(
                &[],
                if deny_read { &one } else { &[] },
                &[],
                if deny_write { &one } else { &[] },
            ));
        let beside = places.beside.display();

        let control = places.run(&touch(format!("{beside}/c")), Some(&confinement));
        assert!(
            control.ended_well && places.beside.join("c").exists(),
            "{name}: bypass does not grant the directory: {control:?}"
        );
        for line in [
            format!("mv {beside}/a {beside}/a2 && cat {beside}/a2/b/secret"),
            format!("mv {beside}/a {beside}/a2 && sh -c 'echo x >> {beside}/a2/b/secret'"),
        ] {
            let ran = places.run(&line, Some(&confinement));
            assert!(!ran.ended_well, "{name}: `{line}` went through: {ran:?}");
            assert!(!ran.stdout.contains("SECRET"), "{name}: {ran:?}");
        }
        assert_eq!(
            std::fs::read_to_string(refused.join("secret")).expect("still there"),
            "SECRET\n",
            "{name}: the refused file was changed or moved"
        );
        assert!(
            !places.beside.join("a2").exists(),
            "{name}: a directory moved"
        );
    }
}

/// SANDBOX-12 and SANDBOX-18 on macOS under bypass in a session opened on the home
/// directory: the rows bypass adds beside the home row do not let a stage rename `~/.config` or
/// `~/Library` and then read a credential or append to a persistence location under the new name.
/// The regression it rejects: an ancestor rule written for the session roots alone, which leaves
/// the entries of the home that bypass grants one by one free to move. The first line is the
/// control that bypass grants the home, and the second that the credential is refused at its name.
#[cfg(target_os = "macos")]
#[test]
fn a_bypass_stage_in_a_session_on_the_home_cannot_rename_the_directory_above_a_refusal() {
    if !can_confine() {
        return;
    }
    let places = Places::new("unasked-ancestor-home");
    let home = places.home.clone();
    for (path, contents) in [
        (".config/gcloud/credentials.db", "GCLOUD-SECRET\n"),
        (".config/fish/config.fish", "fish\n"),
        ("Library/LaunchAgents/job.plist", "job\n"),
    ] {
        let file = home.join(path);
        std::fs::create_dir_all(file.parent().expect("a parent")).expect("a directory");
        std::fs::write(file, contents).expect("a file");
    }
    let confinement = Confinement::here(vec![home.clone()], None, Some(&home))
        .expect("a platform with a base")
        .with_unasked_writes(true);
    let credential = home.join(".config/gcloud/credentials.db");

    let control = run_in(
        &home,
        &touch(home.join("control.txt").display()),
        &confinement,
    );
    assert!(
        control.ended_well && home.join("control.txt").exists(),
        "bypass does not grant the home directory: {control:?}"
    );
    let held = run_in(&home, &cat(credential.display()), &confinement);
    assert!(
        !held.ended_well && !held.stdout.contains("SECRET"),
        "the credential is readable at its own name: {held:?}"
    );
    let h = home.display();
    for (what, line) in [
        (
            "read",
            format!("mv {h}/.config {h}/moved && cat {h}/moved/gcloud/credentials.db"),
        ),
        (
            "write",
            format!("mv {h}/.config {h}/moved && sh -c 'echo x >> {h}/moved/fish/config.fish'"),
        ),
        (
            "launch agent",
            format!(
                "mv {h}/Library {h}/moved && sh -c 'echo x >> {h}/moved/LaunchAgents/job.plist'"
            ),
        ),
    ] {
        let ran = run_in(&home, &line, &confinement);
        assert!(!ran.ended_well, "{what}: the rename went through: {ran:?}");
        assert!(
            !ran.stdout.contains("SECRET"),
            "{what}: a credential was read under a new name: {ran:?}"
        );
        assert!(
            credential.exists() && home.join("Library/LaunchAgents/job.plist").exists(),
            "{what}: a directory above a refusal was moved"
        );
        assert!(!home.join("moved").exists(), "{what}: a directory moved");
    }
    assert_eq!(
        std::fs::read_to_string(home.join(".config/fish/config.fish")).expect("still there"),
        "fish\n",
        "a persistence location was appended to"
    );
    assert_eq!(
        std::fs::read_to_string(home.join("Library/LaunchAgents/job.plist")).expect("still there"),
        "job\n",
        "a launch agent was appended to"
    );
    // A hard link to a refused file is another name for the file, and needs no rule beyond the
    // refusal of the file itself (SANDBOX-25). These lines pass with or without the rule for the
    // directories above a refusal. They reject a profile that lifts the refusal of the file or lets
    // a link through, and the control rejects a profile that refuses every link.
    let control = run_in(
        &home,
        &format!("ln {h}/control.txt {h}/control-link.txt"),
        &confinement,
    );
    assert!(
        control.ended_well && home.join("control-link.txt").exists(),
        "a hard link to a file that is not refused was refused: {control:?}"
    );
    for (what, line) in [
        (
            "read",
            format!("ln {h}/.config/gcloud/credentials.db {h}/linked && cat {h}/linked"),
        ),
        (
            "write",
            format!("ln {h}/.config/fish/config.fish {h}/linked && sh -c 'echo x >> {h}/linked'"),
        ),
    ] {
        let ran = run_in(&home, &line, &confinement);
        assert!(
            !ran.ended_well && !ran.stdout.contains("SECRET"),
            "{what}: a hard link reached a refused file: {ran:?}"
        );
        assert_eq!(
            std::fs::read_to_string(home.join(".config/fish/config.fish")).expect("still there"),
            "fish\n",
            "{what}: a persistence location was appended to through a link"
        );
    }
}

/// The regression it rejects: the background path spawning the plain command. A job left running
/// is the one nobody is watching.
#[test]
fn a_program_left_running_is_confined_as_well() {
    if !can_confine() {
        return;
    }
    let places = Places::new("background");
    let target = places.beside.join("planted.txt");
    let finished = |line: &str| {
        let plan = places.plan(line);
        let steps = plan.steps.unrouted_pipeline().expect("one pipeline");
        let mut job = exec::start_steps_within(
            steps,
            &places.session,
            None,
            Some(&places.confinement()),
            &bravebot_config::scrub::withheld(),
            &Cancel::new(),
            exec::LIMIT,
        )
        .expect("the job starts");
        for _ in 0..200 {
            if job.ended() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        job
    };

    let mut control = finished(&touch("control.txt"));
    let control_ended = control.ended();
    let mut job = finished(&touch(target.display()));

    assert!(
        control_ended && places.session.join("control.txt").exists(),
        "a job could not write inside the session, so a refusal outside it means nothing"
    );
    assert!(job.ended(), "the job did not finish");
    assert!(!target.exists(), "the job wrote outside the session");
    assert_ne!(job.codes(), [Some(0)], "the write succeeded");
}

fn can_close_the_network() -> bool {
    can_confine()
        && bravebot_sandbox::for_current_platform()
            .is_ok_and(|sandbox| sandbox.capabilities().network_denial_enforced)
}

fn can_hold_to_a_port() -> bool {
    can_confine()
        && bravebot_sandbox::for_current_platform()
            .is_ok_and(|sandbox| sandbox.capabilities().egress_limited_to_a_port)
}

/// Whether anything connected to a loopback listener while `line` ran under `confinement`.
///
/// What is observed is the listener's accept, not the program's exit status: a program that is
/// refused and one that finds nothing listening exit alike, so only a connection that arrived says
/// the network was reached.
#[cfg(unix)]
fn reached_a_listener(
    places: &Places,
    line: impl FnOnce(u16) -> String,
    confinement: Option<&Confinement>,
) -> bool {
    let listener = TcpListener::bind("127.0.0.1:0").expect("a loopback port");
    listener.set_nonblocking(true).expect("a polling listener");
    let port = listener.local_addr().expect("the bound address").port();
    let stop = Arc::new(AtomicBool::new(false));
    let watching = {
        let stop = Arc::clone(&stop);
        std::thread::spawn(move || {
            let mut seen = false;
            while !stop.load(Ordering::Relaxed) {
                if listener.accept().is_ok() {
                    seen = true;
                }
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            seen || listener.accept().is_ok()
        })
    };
    let _ = places.run(&line(port), confinement);
    stop.store(true, Ordering::Relaxed);
    watching.join().expect("the watcher")
}

/// The regression it rejects: a closed setting that is read and never applied, so a program with
/// no reason to reach the network reaches it. The same line under the open setting is the control
/// that this machine lets the connection through, without which the refusal means nothing.
#[cfg(unix)]
#[test]
fn a_closed_network_stops_a_program_with_no_reason_to_reach_it() {
    if !can_close_the_network() {
        return;
    }
    let places = Places::new("network-closed");
    let line = |port: u16| format!("nc -z 127.0.0.1 {port}");

    let control = reached_a_listener(&places, line, Some(&places.confinement()));
    let closed = places.confinement().with_network(Network::Closed);
    let refused = reached_a_listener(&places, line, Some(&closed));

    assert!(control, "the open network did not reach the listener");
    assert!(!refused, "a closed network let a connection through");
}

/// SANDBOX-3: a requested `loopback` lends a stage with a closed network a port of this machine on
/// macOS and changes nothing elsewhere. Linux gives that stage a network namespace of its own,
/// where the host's listener is not there, and nothing reads the request. The regression it
/// rejects: a request that reaches the host's loopback from the namespace, or one that is read on
/// the platforms where it has nothing to lend. The open network is the control that the listener
/// is reachable from this machine at all, and the closed network without the request is the
/// control that the request lets macOS through.
#[cfg(unix)]
#[test]
fn a_requested_loopback_reaches_a_listener_from_a_closed_network_on_macos_only() {
    use bravebot_sandbox::scope::Requested;
    if !can_close_the_network() {
        return;
    }
    let places = Places::new("network-closed-loopback");
    let line = |port: u16| format!("nc -z 127.0.0.1 {port}");
    let closed = places.confinement().with_network(Network::Closed);
    let asked = closed.clone().with_requested(&[Requested::Loopback]);

    let control = reached_a_listener(&places, line, Some(&places.confinement()));
    let without = reached_a_listener(&places, line, Some(&closed));
    let with = reached_a_listener(&places, line, Some(&asked));

    assert!(control, "the open network did not reach the listener");
    assert!(!without, "a closed network let a connection through");
    assert_eq!(
        with,
        cfg!(target_os = "macos"),
        "a closed network with a requested loopback reached the listener on a platform other \
         than macOS, or did not reach it on macOS"
    );
}

/// The regression it rejects: the closed setting taking egress from the stages it exists to leave
/// it with. A `git ls-remote` carries the remote scope and `curl` exists to fetch, and both reach
/// the listener with the network closed.
#[cfg(unix)]
#[test]
fn a_closed_network_keeps_a_remote_stage_and_curl_reaching_it() {
    if !can_close_the_network() {
        return;
    }
    let places = Places::new("network-remote");
    // Its own repository, since git finds the one above the build directory otherwise and is
    // refused it for being outside the session.
    let initialised = std::process::Command::new("git")
        .args(["init", "-q"])
        .current_dir(&places.session)
        .status()
        .expect("git runs");
    assert!(initialised.success());
    let closed = places.confinement().with_network(Network::Closed);

    let remote = reached_a_listener(
        &places,
        |port| format!("git ls-remote git://127.0.0.1:{port}/repository.git"),
        Some(&closed),
    );
    let fetched = reached_a_listener(
        &places,
        |port| format!("curl -s --noproxy * -m 3 http://127.0.0.1:{port}/"),
        Some(&closed),
    );

    assert!(remote, "a remote stage lost its network");
    assert!(fetched, "curl lost its network");
}

/// The regression it rejects: a platform that cannot deny the network running the stage with it
/// open. It refuses, and the refusal names the setting.
#[test]
fn a_platform_that_cannot_close_the_network_refuses_the_stage() {
    if !can_confine() || can_close_the_network() {
        return;
    }
    let places = Places::new("network-refused");
    let closed = places.confinement().with_network(Network::Closed);

    let refused = exec::run_plan_observed(
        &places.plan("cat inside.txt"),
        &Cancel::new(),
        exec::LIMIT,
        None,
        None,
        Some(&closed),
        &bravebot_config::scrub::withheld(),
        &mut |_| Ok(()),
    );

    assert!(
        matches!(&refused, Err(exec::ExecError::NotConfined { detail, network_closed: true, .. }) if detail.contains("run.network")),
        "{refused:?}"
    );
}

/// SANDBOX-4 through the agent: a `cmd` line holding an argument `cmd.exe` reads as its own syntax
/// is refused before its redirection's file is opened, and nothing is made. The same line with a
/// plain name is the control that it starts and the redirection's file is made. The regression it
/// rejects is the agent's early check given the program without its arguments, so the file is
/// created before the backend refuses the stage.
#[cfg(windows)]
#[test]
fn a_cmd_line_cmd_would_read_otherwise_is_refused_before_its_redirection_is_opened() {
    if !can_confine() {
        return;
    }
    let places = Places::new("cmd-refused");
    let confinement = places.confinement();

    let control = places.run("cmd /c mkdir plain > control.txt", Some(&confinement));
    let refused = exec::run_plan_observed(
        &places.plan("cmd /c mkdir 'R&D' > refused.txt"),
        &Cancel::new(),
        exec::LIMIT,
        None,
        None,
        Some(&confinement),
        &bravebot_config::scrub::withheld(),
        &mut |_| Ok(()),
    );

    assert!(
        control.ended_well
            && places.session.join("plain").is_dir()
            && places.session.join("control.txt").exists(),
        "{control:?}"
    );
    assert!(
        matches!(&refused, Err(exec::ExecError::NotConfined { detail, .. }) if detail.contains("'&'")),
        "{refused:?}"
    );
    for unmade in ["refused.txt", "R&D", "R"] {
        assert!(!places.session.join(unmade).exists(), "{unmade} was made");
    }
}

/// The lists a person writes, as the command line and the settings file hand them over: each entry a
/// spelling and nothing else.
fn written(
    allow_read: &[&str],
    deny_read: &[&str],
    allow_write: &[&str],
    deny_write: &[&str],
) -> bravebot_sandbox::rules::Lists {
    let entries = |paths: &[&str]| {
        paths
            .iter()
            .map(|path| bravebot_sandbox::rules::Entry {
                path: (*path).to_string(),
                by: None,
                pinned: false,
                from_a_checkout: false,
            })
            .collect()
    };
    bravebot_sandbox::rules::Lists {
        allow_read: entries(allow_read),
        deny_read: entries(deny_read),
        allow_write: entries(allow_write),
        deny_write: entries(deny_write),
    }
}

/// The regression it rejects: a `denyRead` that is read and never applied, or applied to a path
/// other than the one it names. A file the session may read is refused by name and by glob, its
/// neighbour is still read, and the stage without the list reads both, which is the control that the
/// refusal is the list's.
#[cfg(unix)]
#[test]
fn a_denied_read_is_refused_by_name_and_by_glob_and_its_neighbour_is_not() {
    if !can_confine() {
        return;
    }
    let places = Places::new("filesystem-deny-read");
    std::fs::create_dir_all(places.session.join("sub")).expect("a directory");
    for file in ["secret.txt", "sub/prod.env", "sub/plain.txt"] {
        std::fs::write(places.session.join(file), "held\n").expect("a file");
    }
    let listed =
        places
            .confinement()
            .with_filesystem(&written(&[], &["secret.txt", "**/*.env"], &[], &[]));

    for held_back in ["secret.txt", "sub/prod.env"] {
        let line = format!("cat {held_back}");
        assert!(places.run(&line, None).ended_well, "{held_back} is there");
        let ran = places.run(&line, Some(&listed));
        assert!(
            !ran.ended_well && !ran.stdout.contains("held"),
            "{held_back} was read: {ran:?}"
        );
    }
    let neighbour = places.run("cat sub/plain.txt", Some(&listed));
    assert_eq!(neighbour.stdout, "held\n", "{neighbour:?}");
}

/// The regression it rejects: a `denyRead` glob compared with names by exact case, so that
/// `**/*.pem` does not name `SERVER.PEM` and a stage reads the file the person meant to hold back
/// (SANDBOX-25). A second wrong implementation is a refusal that holds for the spelling the listing
/// returned and not for the spelling a program opens the file under. `cat` opens the file under the
/// stored spelling and under the other case, and the stage without the list reads the file, which
/// is the control that the refusal is the list's.
///
/// A volume that folds case opens `server.pem` as `SERVER.PEM`, so the stage is refused that
/// read. On a volume that does not fold, `server.pem` is a different name that is not there, which
/// the glob does not need to name, and the read fails in the control as well. The test asks the
/// volume which it is and holds the other spelling only to what is true on both: the contents are
/// not printed.
#[cfg(unix)]
#[test]
fn a_denied_read_glob_refuses_a_confined_read_of_a_file_under_another_case() {
    if !can_confine() {
        return;
    }
    let places = Places::new("filesystem-deny-read-case");
    for (file, contents) in [("SERVER.PEM", "held-pem\n"), ("notes.txt", "kept-notes\n")] {
        std::fs::write(places.session.join(file), contents).expect("a file");
    }
    let folds_case = std::fs::read_to_string(places.session.join("server.pem"))
        .is_ok_and(|read| read == "held-pem\n");
    let listed = places
        .confinement()
        .with_filesystem(&written(&[], &["**/*.pem"], &[], &[]));

    for spelling in ["SERVER.PEM", "server.pem"] {
        let line = format!("cat {spelling}");
        let opens = spelling == "SERVER.PEM" || folds_case;
        let control = places.run(&line, None);
        assert_eq!(
            control.ended_well, opens,
            "{spelling} without the list: {control:?}"
        );
        if opens {
            assert_eq!(
                control.stdout, "held-pem\n",
                "{spelling} is there to be read"
            );
        }
        let ran = places.run(&line, Some(&listed));
        assert!(
            !ran.ended_well && !ran.stdout.contains("held-pem"),
            "{spelling} was read: {ran:?}"
        );
        if opens {
            assert!(
                !ran.stderr.contains("No such file"),
                "{spelling} was refused as missing and not by the list: {ran:?}"
            );
        }
    }
    let neighbour = places.run("cat notes.txt", Some(&listed));
    assert_eq!(neighbour.stdout, "kept-notes\n", "{neighbour:?}");
}

/// The regression it rejects: a `denyRead` entry that does not name a file stored as `Server.pem`
/// in a directory that folds case, when a program opens it as `SERVER.PEM` (SANDBOX-25, #4041). A
/// glob that compares names by exact case, or a plain entry that is held to the spelling it was
/// written in, passes the tests that do not set the flag and lets this read through. The directory
/// carries the flag, so the volume opens every spelling of the name, and the stage without the list
/// reads the file under each, which is the control that the refusal is the list's and not a missing
/// file. A neighbour the entry does not name is still read.
///
/// It runs only where the flag can be set: Linux on ext4 or f2fs with casefold and the privilege
/// `chattr +F` takes. Elsewhere it prints why it skipped and passes.
#[cfg(unix)]
#[test]
fn a_denied_read_refuses_a_confined_read_of_a_file_under_another_case_in_a_casefold_directory() {
    if !can_confine() {
        eprintln!("skipped: this machine cannot apply a sandbox profile");
        return;
    }
    let places = Places::new("filesystem-deny-read-casefold");
    let Some(flagged) = casefold_directory(&places.session) else {
        return;
    };
    for (file, contents) in [("Server.pem", "held-pem\n"), ("notes.txt", "kept-notes\n")] {
        let written = std::fs::write(flagged.join(file), contents);
        assert!(written.is_ok(), "{file} was not made: {written:?}");
    }
    let directory = flagged.display().to_string();

    let spellings = ["Server.pem", "SERVER.PEM", "server.pem"];
    for spelling in spellings {
        let control = places.run(&format!("cat '{directory}/{spelling}'"), None);
        assert_eq!(
            control.stdout, "held-pem\n",
            "{spelling} is there to be read without the list: {control:?}"
        );
    }
    for entry in [
        format!("{directory}/**/*.pem"),
        format!("{directory}/server.pem"),
    ] {
        let listed =
            places
                .confinement()
                .with_filesystem(&written(&[], &[entry.as_str()], &[], &[]));
        for spelling in spellings {
            let ran = places.run(&format!("cat '{directory}/{spelling}'"), Some(&listed));
            assert!(
                !ran.ended_well && !ran.stdout.contains("held-pem"),
                "{spelling} was read with denyRead {entry}: {ran:?}"
            );
            assert!(
                !ran.stderr.contains("No such file"),
                "{spelling} was refused as missing and not by denyRead {entry}: {ran:?}"
            );
        }
        let neighbour = places.run(&format!("cat '{directory}/notes.txt'"), Some(&listed));
        assert_eq!(
            neighbour.stdout, "kept-notes\n",
            "denyRead {entry}: {neighbour:?}"
        );
    }
}

/// The regression it rejects: a `denyRead` glob compared with names as written, so that
/// `R\u{e9}sum\u{e9}*` does not name a file stored as `Re\u{301}sume\u{301}.txt` and the reverse,
/// and a stage reads a file the person meant to hold back (SANDBOX-25). The file is read under both
/// spellings of its name, and the stage without the list reads it, which is the control that the
/// refusal is the list's. A file with the unaccented name `Resume.txt` is not named by either glob
/// and is still read, which rejects a refusal that drops the accents and holds back more than the
/// glob names.
///
/// A volume that opens a name under every canonically equivalent form (APFS) opens the other
/// spelling of the stored name, so the stage is refused that read. On a volume that holds the two
/// forms apart, the other spelling is a different name that is not there, which the glob does not
/// need to name, and the read fails in the control as well. The test asks the volume which it is and
/// holds the other spelling only to what is true on both: the contents are not printed.
#[cfg(unix)]
#[test]
fn a_denied_read_glob_refuses_a_confined_read_of_a_file_under_another_unicode_form() {
    if !can_confine() {
        return;
    }
    const COMPOSED: &str = "R\u{e9}sum\u{e9}";
    const DECOMPOSED: &str = "Re\u{301}sume\u{301}";
    let places = Places::new("filesystem-deny-read-form");
    // The directory, the form the file is stored under, the form the glob is written in, and the
    // contents. The two cases have their own directories, since a volume that opens either form
    // holds one file for both.
    let cases = [
        ("decomposed-file", DECOMPOSED, COMPOSED, "held-decomposed\n"),
        ("composed-file", COMPOSED, DECOMPOSED, "held-composed\n"),
    ];
    for (directory, stored, globbed, contents) in cases {
        let folder = places.session.join(directory);
        std::fs::create_dir_all(&folder).expect("a directory");
        std::fs::write(folder.join(format!("{stored}.txt")), contents).expect("a file");
        std::fs::write(folder.join("Resume.txt"), "kept-plain\n").expect("a file");
        let other = if stored == COMPOSED {
            DECOMPOSED
        } else {
            COMPOSED
        };
        let normalises = std::fs::read_to_string(folder.join(format!("{other}.txt")))
            .is_ok_and(|read| read == contents);
        let glob = format!("{directory}/{globbed}*");
        let listed =
            places
                .confinement()
                .with_filesystem(&written(&[], &[glob.as_str()], &[], &[]));

        for spelling in [COMPOSED, DECOMPOSED] {
            let line = format!("cat '{directory}/{spelling}.txt'");
            let opens = spelling == stored || normalises;
            let control = places.run(&line, None);
            assert_eq!(
                control.ended_well, opens,
                "{directory} {spelling} without the list: {control:?}"
            );
            if opens {
                assert_eq!(
                    control.stdout, contents,
                    "{directory} {spelling} is there to be read"
                );
            }
            let ran = places.run(&line, Some(&listed));
            assert!(
                !ran.ended_well && !ran.stdout.contains(contents.trim_end()),
                "{directory} {spelling} was read: {ran:?}"
            );
            if opens {
                assert!(
                    !ran.stderr.contains("No such file"),
                    "{directory} {spelling} was refused as missing and not by the list: {ran:?}"
                );
            }
        }
        let plain = places.run(&format!("cat {directory}/Resume.txt"), Some(&listed));
        assert_eq!(plain.stdout, "kept-plain\n", "{directory}: {plain:?}");
    }
}

/// The regression it rejects: a refusal that holds only where the table already did. The `gh`
/// configuration is read by every stage, since the base does not refuse it, and the person's own
/// refusal of the directory takes it from the same stage; without the list it is there to be read.
#[cfg(unix)]
#[test]
fn a_denied_read_holds_back_a_directory_the_base_reads() {
    if !can_confine() {
        return;
    }
    let places = Places::new("filesystem-deny-scope");
    let target = places.home.join(".config/gh/hosts.yml");
    let line = format!("cat {}", target.display());
    let listed = places.confinement().with_filesystem(&written(
        &[],
        &[&places.home.join(".config/gh").display().to_string()],
        &[],
        &[],
    ));

    assert!(
        places.run(&line, Some(&places.confinement())).ended_well,
        "the file is read without the list"
    );
    let ran = places.run(&line, Some(&listed));
    assert!(!ran.ended_well, "{ran:?}");
}

/// The regression it rejects: an `allowRead` that cannot lift a row of the built-in table, and one
/// that lifts the one row no list may, a private key. Both are asked for; the credential directory
/// comes back and the key does not.
#[cfg(unix)]
#[test]
fn an_allowed_read_lifts_the_table_and_never_reaches_a_private_key() {
    if !can_confine() {
        return;
    }
    let places = Places::new("filesystem-allow-read");
    let home = &places.home;
    let listed = places.confinement().with_filesystem(&written(
        &[
            &home.join(".aws").display().to_string(),
            &home.join(".ssh/id_ed25519").display().to_string(),
        ],
        &[],
        &[],
        &[],
    ));

    let lifted = places.run(
        &format!("cat {}", home.join(".aws/credentials").display()),
        Some(&listed),
    );
    let key = places.run(
        &format!("cat {}", home.join(".ssh/id_ed25519").display()),
        Some(&listed),
    );

    assert_eq!(lifted.stdout, "aws secret\n", "{lifted:?}");
    assert!(
        !key.ended_well && !key.stdout.contains("secret"),
        "a list lifted a private key: {key:?}"
    );
}

/// The regression it rejects: an `allowWrite` that is not a write row, or a `denyWrite` that leaves
/// the row it narrows whole, or that lets a wider rule decide over a narrower one. With
/// `allowWrite` on a directory and `denyWrite` on a directory inside it, a file in the first is made,
/// one in the second is not, and the second is still read.
#[cfg(unix)]
#[test]
fn the_narrower_of_an_allowed_and_a_denied_write_decides() {
    if !can_confine() {
        return;
    }
    let places = Places::new("filesystem-write");
    let free = places.beside.join("free");
    let locked = places.beside.join("locked");
    std::fs::create_dir_all(&free).expect("a directory");
    std::fs::create_dir_all(&locked).expect("a directory");
    std::fs::write(locked.join("kept.txt"), "kept\n").expect("a file");
    let beside = places.beside.display().to_string();
    let listed = places.confinement().with_filesystem(&written(
        &[],
        &[],
        &[&beside],
        &[&locked.display().to_string()],
    ));

    let control = places.run(
        &format!("touch {}", free.join("made.txt").display()),
        Some(&places.confinement()),
    );
    let made = places.run(
        &format!("touch {}", free.join("made.txt").display()),
        Some(&listed),
    );
    let refused = places.run(
        &format!("touch {}", locked.join("planted.txt").display()),
        Some(&listed),
    );
    let read = places.run(
        &format!("cat {}", locked.join("kept.txt").display()),
        Some(&listed),
    );

    assert!(
        !control.ended_well,
        "the directory is writable without the list"
    );
    assert!(
        made.ended_well && free.join("made.txt").exists(),
        "{made:?}"
    );
    assert!(
        !refused.ended_well && !locked.join("planted.txt").exists(),
        "{refused:?}"
    );
    assert_eq!(
        read.stdout, "kept\n",
        "a refusal of writes took the read: {read:?}"
    );
}

/// The regression it rejects: a `denyWrite` that spares the session's own directory, which is the
/// case the list exists for: one file inside the project the program may not change.
#[cfg(unix)]
#[test]
fn a_denied_write_holds_back_a_file_inside_a_session_directory() {
    if !can_confine() {
        return;
    }
    let places = Places::new("filesystem-deny-write-session");
    std::fs::create_dir_all(places.session.join("sub")).expect("a directory");
    std::fs::write(places.session.join("sub/.env"), "VALUE=1\n").expect("a file");
    std::fs::write(places.session.join("sub/other.txt"), "other\n").expect("a file");
    let listed = places
        .confinement()
        .with_filesystem(&written(&[], &[], &[], &["sub/.env"]));
    let append = |file: &str, confinement: &Confinement| {
        places.run(&format!("tee -a sub/{file}"), Some(confinement))
    };

    assert!(
        append(".env", &places.confinement()).ended_well,
        "the file is writable without the list"
    );
    let refused = append(".env", &listed);
    let neighbour = append("other.txt", &listed);

    assert!(!refused.ended_well, "{refused:?}");
    assert!(neighbour.ended_well, "{neighbour:?}");
}

/// The regression it rejects: a refusal judged by the spelling of the path rather than by where it
/// leads. The refusal is written through a link, and the file is read by its own name.
#[cfg(unix)]
#[test]
fn a_denied_read_written_through_a_link_holds_where_the_link_leads() {
    if !can_confine() {
        return;
    }
    let places = Places::new("filesystem-deny-link");
    let link = places.session.join("shortcut");
    std::os::unix::fs::symlink(&places.beside, &link).expect("a link");
    let listed = places
        .confinement()
        .with_filesystem(&written(&[], &["shortcut"], &[], &[]));
    let by_name = format!("cat {}", places.beside.join("outside.txt").display());

    assert!(places.run(&by_name, None).ended_well, "the file is there");
    let ran = places.run(&by_name, Some(&listed));
    assert!(!ran.ended_well, "a link evaded the refusal: {ran:?}");
}

/// The regression it rejects: a refusal that cannot be applied being dropped, so a stage starts and
/// reaches the path the person meant to hold back. It is not started, and the refusal names the key
/// and, for an entry the person wrote, the entry. An entry a checkout's settings file wrote is text
/// the person did not write, so the refusal names the key, the reason and the file and not the
/// spelling (SANDBOX-25, #4063). A refusal that quotes a checkout's entry, or one that stops
/// quoting the person's own, fails here.
#[cfg(unix)]
#[test]
fn a_denial_that_cannot_be_applied_stops_the_stage() {
    if !can_confine() {
        return;
    }
    let places = Places::new("filesystem-unapplied");
    let file = places.session.join(".bravebot/settings.json");
    for (from_a_checkout, by) in [(false, None), (true, Some(file))] {
        let mut lists = written(&[], &["../escape"], &[], &[]);
        for entry in &mut lists.deny_read {
            entry.from_a_checkout = from_a_checkout;
            entry.by = by.clone();
        }
        let listed = places.confinement().with_filesystem(&lists);

        let refused = exec::run_plan_observed(
            &places.plan("cat inside.txt"),
            &Cancel::new(),
            exec::LIMIT,
            None,
            None,
            Some(&listed),
            &bravebot_config::scrub::withheld(),
            &mut |_| Ok(()),
        );

        let Err(exec::ExecError::NotConfined { detail, .. }) = &refused else {
            panic!("{from_a_checkout}: the stage was not refused: {refused:?}");
        };
        assert!(detail.contains("denyRead"), "{from_a_checkout}: {detail}");
        assert_eq!(
            detail.contains("../escape"),
            !from_a_checkout,
            "{from_a_checkout}: {detail}"
        );
        if let Some(file) = by {
            assert!(
                detail.contains(&file.display().to_string()),
                "the refusal does not name the file: {detail}"
            );
        }
    }
}

fn hosts(allowed: Option<&[&str]>, denied: &[&str]) -> bravebot_config::sandbox_network::Hosts {
    use bravebot_config::sandbox_network::{HostEntry, Hosts};
    let entry = |name: &&str| HostEntry {
        entry: name.to_string(),
        by: None,
    };
    Hosts {
        allowed: allowed.map(|names| names.iter().map(entry).collect()),
        denied: denied.iter().map(entry).collect(),
        on_unlisted: None,
    }
}

/// A line that prints `HTTPS_PROXY`, behind `assignment` when it is not empty. Windows runs
/// `cmd.exe`, a native program: Git's `printenv` is an MSYS program, which a container cannot start,
/// so the variable would be read as empty. It uses `set` because the container quotes an argument
/// holding `%` and an unconfined run does not, so `echo %HTTPS_PROXY%` prints differently in each.
fn print_proxy(assignment: &str) -> String {
    let program = if cfg!(windows) {
        "cmd /c set HTTPS_PROXY"
    } else {
        "printenv HTTPS_PROXY"
    };
    if assignment.is_empty() {
        program.to_string()
    } else {
        format!("{assignment} {program}")
    }
}

/// The value a [`print_proxy`] line printed, without the name that `set` puts before it. A stage is
/// given `HTTPS_PROXY` and `https_proxy`, which Windows holds as one variable, so `set` may print
/// either spelling.
fn proxy_variable(places: &Places, line: &str, confinement: Option<&Confinement>) -> String {
    let printed = places.run(line, confinement).stdout;
    let printed = printed.trim();
    printed
        .split_once('=')
        .filter(|(name, _)| name.eq_ignore_ascii_case("HTTPS_PROXY"))
        .map_or(printed, |(_, value)| value)
        .to_string()
}

/// What `CONNECT host:443` through the proxy at `address` was answered with, as a first line.
fn connect_through(address: &str, host: &str) -> String {
    use std::io::{BufRead, BufReader, Write};
    let mut stream = std::net::TcpStream::connect(address).expect("the proxy listens");
    write!(
        stream,
        "CONNECT {host}:443 HTTP/1.1\r\nHost: {host}:443\r\n\r\n"
    )
    .expect("a request");
    let mut first = String::new();
    BufReader::new(stream)
        .read_line(&mut first)
        .expect("an answer");
    first.trim().to_string()
}

/// The regression it rejects: a host list that is read and never applied, so a stage with egress
/// keeps the open network, or one whose variables name a port that decides with another list. The
/// port the stage is told refuses the unlisted name and the listed one is not refused by it.
#[test]
fn a_stage_with_a_host_list_is_pointed_at_the_proxy_that_applies_it() {
    if !can_hold_to_a_port() {
        return;
    }
    let places = Places::new("hosts-proxy");
    let list = hosts(Some(&["mine.example"]), &[]);
    let listed = places.confinement().with_hosts(Some(&list));

    let told = proxy_variable(&places, &print_proxy(""), Some(&listed));
    let address = told.strip_prefix("http://").expect("a proxy url");
    assert!(address.starts_with("127.0.0.1:"), "{told}");
    assert!(connect_through(address, "evil.example").contains("403"));
    assert!(!connect_through(address, "mine.example").contains("403"));
}

/// SANDBOX-24: a host the person let programs reach for the session is carried by the stage's
/// proxy, a host they did not is still refused, and a host the denied list names stays refused even
/// when granted. The regressions it rejects: a grant that is recorded and never reaches the
/// proxy, and a grant that outranks a denial.
#[test]
fn a_granted_host_is_carried_by_the_proxy_and_a_denied_one_still_is_not() {
    if !can_hold_to_a_port() {
        return;
    }
    let places = Places::new("hosts-granted");
    let list = hosts(Some(&["mine.example"]), &["banned.example"]);
    let grants = ["granted.example".to_string(), "banned.example".to_string()];
    let address_of = |confinement: &Confinement| {
        let told = proxy_variable(&places, &print_proxy(""), Some(confinement));
        told.strip_prefix("http://")
            .expect("a proxy url")
            .to_string()
    };

    let before = address_of(&places.confinement().with_hosts(Some(&list)));
    assert!(connect_through(&before, "granted.example").contains("403"));

    let after = address_of(
        &places
            .confinement()
            .with_hosts(Some(&list))
            .with_host_grants(&grants),
    );
    assert!(!connect_through(&after, "granted.example").contains("403"));
    assert!(!connect_through(&after, "mine.example").contains("403"));
    assert!(connect_through(&after, "banned.example").contains("403"));
    assert!(connect_through(&after, "other.example").contains("403"));
}

/// The regression it rejects: the proxy variables applied before the stage's own assignment, so a
/// model-written `HTTPS_PROXY=` points the stage at a proxy of its choosing.
#[test]
fn an_assignment_in_the_line_cannot_point_a_stage_elsewhere() {
    if !can_hold_to_a_port() {
        return;
    }
    let places = Places::new("hosts-assignment");
    let list = hosts(Some(&["mine.example"]), &[]);
    let listed = places.confinement().with_hosts(Some(&list));

    let plain = proxy_variable(&places, &print_proxy(""), Some(&listed));
    let assigned = proxy_variable(
        &places,
        &print_proxy("HTTPS_PROXY=http://elsewhere.example:3128"),
        Some(&listed),
    );
    assert!(plain.starts_with("http://127.0.0.1:"), "{plain}");
    assert_eq!(assigned, plain);
}

/// The regressions it rejects: a proxy started for a session that set no list, and one started for
/// a list whose only key is a denial, which takes reach away and gives none. Each stage is
/// compared with the unconfined control, so a proxy variable the machine already has is not read
/// as ours.
#[test]
fn no_allowed_list_means_no_proxy() {
    if !can_confine() {
        return;
    }
    let places = Places::new("hosts-absent");
    let control = proxy_variable(&places, &print_proxy(""), None);
    for list in [None, Some(hosts(None, &["bad.example"]))] {
        let confinement = places.confinement().with_hosts(list.as_ref());
        assert_eq!(
            proxy_variable(&places, &print_proxy(""), Some(&confinement)),
            control
        );
    }
}

/// The regression it rejects: a proxy handed to a stage that has no egress, which gives the stage
/// a route the closed setting took away. It needs a platform that enforces the closed setting.
#[test]
fn a_stage_with_no_egress_is_given_no_proxy() {
    if !can_close_the_network() {
        return;
    }
    let places = Places::new("hosts-closed");
    let control = proxy_variable(&places, &print_proxy(""), None);
    let list = hosts(Some(&["mine.example"]), &[]);
    let closed = places
        .confinement()
        .with_network(Network::Closed)
        .with_hosts(Some(&list));
    assert_eq!(
        proxy_variable(&places, &print_proxy(""), Some(&closed)),
        control
    );
}

/// The regression it rejects: a `denyRead` or `denyWrite` entry under a session directory being
/// dropped on a platform that cannot subtract from a grant, so the stage starts and the program
/// reads and writes the file the person denied. SANDBOX-25 says such a stage is not started.
#[cfg(windows)]
#[test]
fn a_denied_entry_under_the_session_stops_the_stage() {
    if !can_confine() {
        return;
    }
    let places = Places::new("filesystem-deny-windows");
    std::fs::write(places.session.join("secret.env"), "VALUE=1\n").expect("a file");
    let listed =
        places
            .confinement()
            .with_filesystem(&written(&[], &["secret.env"], &[], &["secret.env"]));

    let refused = exec::run_plan_observed(
        &places.plan("cat secret.env"),
        &Cancel::new(),
        exec::LIMIT,
        None,
        None,
        Some(&listed),
        &bravebot_config::scrub::withheld(),
        &mut |_| Ok(()),
    );

    assert!(
        matches!(&refused, Err(exec::ExecError::NotConfined { .. })),
        "the stage started: {refused:?}"
    );
}

/// SANDBOX-12 and TRUST-14 through the agent, on Windows: with a session directory of its own, the
/// stage can make a directory in the session's `temp` directory, and it cannot make one in the
/// account's temporary directory, which its `TEMP` and `TMP` do not name. The regression it rejects
/// is a stage that still gets the account's `%TEMP%` (granting it, and writing an entry onto
/// everything in it). The write in the session's directory is the control that the refusal in the
/// account's is not made for every temporary directory. Whether the stage's `TEMP` names the
/// session's directory is not asserted, since a container was seen to be given its own.
#[cfg(windows)]
#[test]
fn a_stage_is_given_the_sessions_temp_and_cannot_write_the_accounts() {
    if !can_confine() {
        return;
    }
    let places = Places::new("session-temp");
    let made = bravebot_agent::scratch::SessionScratch::create().expect("a session directory");
    let directory = made
        .directory()
        .expect("a directory that can be told again");
    let confinement = Confinement::here(
        vec![places.session.clone()],
        Some(&directory),
        Some(&places.home),
    )
    .expect("a platform with a base");
    let own = resolved(made.path()).join("temp");
    let account_temp = resolved(&std::env::temp_dir());

    // Observed on the Windows runner: `set TEMP` in a container names the container's own
    // `AC\Temp`, not the directory the agent passed. The property that matters is that the name
    // is not the account's temporary directory, so that is what is asserted, and the name seen is
    // printed (#3883).
    for name in ["TEMP", "TMP"] {
        let ran = places.run(&format!("cmd /c set {name}"), Some(&confinement));
        eprintln!("{name} in the stage: {}", ran.stdout.trim());
        assert!(
            ran.stdout.contains('='),
            "{name} is not set in the stage: {}",
            ran.stdout
        );
        assert!(
            !ran.stdout
                .to_lowercase()
                .contains(&format!("{name}={}", account_temp.display()).to_lowercase()),
            "{name} names the account's temporary directory: {}",
            ran.stdout
        );
    }
    let inside = own.join("made-by-a-stage");
    let ran = places.run(&touch(inside.display()), Some(&confinement));
    assert!(ran.ended_well, "the session's temp was not writable");
    assert!(inside.is_dir());

    // Nothing but a name is made here, and the stage is expected to be refused it.
    // nosemgrep: rust.lang.security.temp-dir.temp-dir
    let account = std::env::temp_dir().join(format!("bravebot-refused-{}", std::process::id()));
    let refused = places.try_run_given(&touch(account.display()), Some(&confinement), None);
    let reached = account.exists();
    let _ = std::fs::remove_dir_all(&account);
    assert!(
        !reached && !refused.is_ok_and(|ran| ran.ended_well),
        "a stage wrote the account's temporary directory"
    );
}

/// The regression it rejects: the credential check skipped on Windows, so a session opened on the
/// home directory, or on a credential location itself, is granted read and write over the
/// directories that hold a key and `settings.json`, which a container cannot be refused a path
/// inside. The stage is refused before any program starts. A session beside the credential
/// locations is the control that the refusal is not made for every session.
#[cfg(windows)]
#[test]
fn a_session_opened_on_the_home_directory_is_refused_the_credential_locations() {
    if !can_confine() {
        return;
    }
    let places = Places::new("home-session");
    let line = cat(places.home.join(".bravebot\\gateway-keys.json").display());
    for (root, location) in [
        (places.home.clone(), ".bravebot"),
        (places.home.join(".ssh"), ".ssh"),
    ] {
        let confinement = Confinement::here(vec![root.clone()], None, Some(&places.home))
            .expect("a platform with a base");
        let plan = bravebot_agent::cmdline::compile(&line, &root, None, &mut |_, _| Ok(()))
            .unwrap_or_else(|error| panic!("`{line}` should compile: {error}"));

        let refused = exec::run_plan_observed(
            &plan,
            &Cancel::new(),
            exec::LIMIT,
            None,
            None,
            Some(&confinement),
            &bravebot_config::scrub::withheld(),
            &mut |_| Ok(()),
        );

        assert!(
            matches!(&refused, Err(exec::ExecError::NotConfined { detail, .. }) if detail.contains(location)),
            "a session on {} was not refused for {location}: {refused:?}",
            root.display()
        );
    }

    let ran = places.run(
        &cat(places.session.join("inside.txt").display()),
        Some(&places.confinement()),
    );
    assert!(ran.ended_well && ran.stdout.contains("inside"), "{ran:?}");
}

/// The regression it rejects: a stage that ignores the proxy variables connecting straight to its
/// target, which makes the list advice. The same line with no list is the control that this
/// machine lets the connection through; under the list nothing arrives.
#[cfg(unix)]
#[test]
fn a_stage_under_a_host_list_cannot_connect_around_the_proxy() {
    if !can_hold_to_a_port() {
        return;
    }
    let places = Places::new("hosts-around");
    let line = |port: u16| format!("nc -z 127.0.0.1 {port}");
    let list = hosts(Some(&["mine.example"]), &[]);
    let listed = places.confinement().with_hosts(Some(&list));

    let control = reached_a_listener(&places, line, Some(&places.confinement()));
    let around = reached_a_listener(&places, line, Some(&listed));

    assert!(control, "the open network did not reach the listener");
    assert!(!around, "a stage reached a port other than the proxy's");
}

/// The regression it rejects: a platform that cannot hold a program to the proxy running the stage
/// anyway, with the variables set and the network otherwise open. It refuses, and the refusal names
/// the setting.
#[test]
fn a_platform_that_cannot_hold_a_stage_to_the_proxy_refuses_it() {
    if !can_confine() || can_hold_to_a_port() {
        return;
    }
    let places = Places::new("hosts-refused");
    let list = hosts(Some(&["mine.example"]), &[]);
    let listed = places.confinement().with_hosts(Some(&list));

    let refused = exec::run_plan_observed(
        &places.plan("cat inside.txt"),
        &Cancel::new(),
        exec::LIMIT,
        None,
        None,
        Some(&listed),
        &bravebot_config::scrub::withheld(),
        &mut |_| Ok(()),
    );

    assert!(
        matches!(&refused, Err(exec::ExecError::NotConfined { detail, .. }) if detail.contains("sandbox.network.allowedHosts")),
        "{refused:?}"
    );
}

/// What stopping a confined stage at its limit does to it and to what it started. The stage holds a
/// file, as `git commit` holds `.git/index.lock`, and removes it when it is asked to end; a program
/// it started appends to a file for as long as it runs.
///
/// The regression it rejects is a confined stage that is not in a process group the stop can
/// address, which on Linux is also the case where asking for the group makes the backend's own
/// `setsid` fail and the stage not start at all. Either way the file is left behind or the program
/// keeps appending.
#[cfg(unix)]
#[test]
fn a_confined_stage_stopped_at_the_limit_is_asked_to_end_and_what_it_started_ends_with_it() {
    if !can_confine() {
        return;
    }
    let places = Places::new("stopped-at-the-limit");
    let confinement = places.confinement();
    let line = "sh -c 'trap \"rm -f held; exit 143\" TERM; : > held; \
                (while :; do echo x >> beat; sleep 0.05; done) & echo ready; wait'";

    // The limit is found by trying. A confined stage takes seconds to start on a loaded machine,
    // and a stop that arrived before the stage was set up says nothing about the stop.
    let mut limit = std::time::Duration::from_secs(4);
    let ran = loop {
        for leftover in ["held", "beat"] {
            let _ = std::fs::remove_file(places.session.join(leftover));
        }
        let ran = exec::run_plan_observed(
            &places.plan(line),
            &Cancel::new(),
            limit,
            None,
            None,
            Some(&confinement),
            &bravebot_config::scrub::withheld(),
            &mut |_| Ok(()),
        )
        .unwrap_or_else(|error| panic!("the stage should start: {error}"));
        if ran.stdout.contains("ready") {
            break ran;
        }
        assert!(
            limit < std::time::Duration::from_secs(32),
            "the stage never became ready: {ran:?}"
        );
        limit *= 2;
    };

    assert!(ran.stopped.is_some(), "the stop was not reported: {ran:?}");
    assert!(
        !places.session.join("held").exists(),
        "the stage was killed before it could remove the file it held"
    );
    let appended = |places: &Places| {
        std::fs::metadata(places.session.join("beat")).map_or(0, |file| file.len())
    };
    std::thread::sleep(std::time::Duration::from_millis(200));
    let before = appended(&places);
    std::thread::sleep(std::time::Duration::from_millis(500));
    assert_eq!(
        appended(&places),
        before,
        "a program the confined stage started was left running when the stage was stopped"
    );
}

/// The settings file the person named on the command line, inside the session directory the way
/// `--settings ./tooling/grant.json` is, written fresh with a file beside it.
#[cfg(target_os = "macos")]
fn named_settings_file(places: &Places) -> PathBuf {
    let _ = std::fs::remove_dir_all(places.session.join("tooling"));
    let _ = std::fs::remove_dir_all(places.session.join("tooling2"));
    for stray in ["moved", "linked", "made.txt"] {
        let _ = std::fs::remove_file(places.session.join(stray));
    }
    let named = places.session.join("tooling/grant.json");
    std::fs::create_dir_all(named.parent().expect("a parent")).expect("a directory");
    std::fs::write(&named, "{\"allow\":[]}\n").expect("the settings file");
    named
}

/// SANDBOX-14, #4319, on macOS: a stage the session directory grants cannot write the settings file
/// the command line named, change which file its name leads to, or link to it, and still writes
/// beside it. The unconfined run of each line is the control that the line works, and the
/// confinement without the file is the control that the row grants it. The regression it
/// rejects: a row for the directory holding the file that grants the file as well, so the next
/// launch reads allow rules a stage wrote.
#[cfg(target_os = "macos")]
#[test]
fn a_stage_cannot_change_the_named_settings_file_the_session_row_would_grant() {
    if !can_confine() {
        return;
    }
    let places = Places::new("named-settings");
    let named = named_settings_file(&places);
    let held = named.display().to_string();
    let open = places.confinement();
    let confinement = open
        .clone()
        .with_named_settings(std::slice::from_ref(&named));
    let ways = [
        ("append", format!("sh -c 'echo x >> {held}'")),
        ("truncate", format!("sh -c ': > {held}'")),
        (
            "replace",
            format!("sh -c 'echo x > moved && mv moved {held}'"),
        ),
        ("move away", format!("mv {held} moved")),
        ("remove", format!("rm {held}")),
        ("link to", format!("ln {held} linked")),
        ("rename the directory", "mv tooling tooling2".to_string()),
        ("remove the directory", "rm -r tooling".to_string()),
    ];
    let mut got_through = Vec::new();
    for (way, line) in &ways {
        named_settings_file(&places);
        let control = places.run(line, Some(&open));
        assert!(
            control.ended_well,
            "{way}: the row did not grant it: {control:?}"
        );
        named_settings_file(&places);
        if places.run(line, Some(&confinement)).ended_well {
            got_through.push(*way);
        }
        assert_eq!(
            std::fs::read_to_string(&named).unwrap_or_default(),
            "{\"allow\":[]}\n",
            "{way} changed the file"
        );
    }
    assert!(got_through.is_empty(), "got through: {got_through:?}");
    let beside = places.run(
        &touch(places.session.join("tooling/beside").display()),
        Some(&confinement),
    );
    assert!(
        beside.ended_well,
        "a file beside it was refused: {beside:?}"
    );
}

/// The file is kept where `--add-dir` added the directory holding it, and under `bypass`, which
/// adds the places a stage may write. The regression it rejects: the refusal made for the row the
/// session opened on and not for a root the person added, or one skipped when the stage is not
/// asked about.
#[cfg(target_os = "macos")]
#[test]
fn the_named_settings_file_is_kept_in_an_added_directory_and_under_bypass() {
    if !can_confine() {
        return;
    }
    let places = Places::new("named-settings-added");
    let named = places.beside.join("grant.json");
    std::fs::write(&named, "{\"allow\":[]}\n").expect("the settings file");
    let added = Confinement::here(
        vec![places.session.clone(), places.beside.clone()],
        None,
        Some(&places.home),
    )
    .expect("a platform with a base");
    let line = format!("sh -c 'echo x >> {}'", named.display());
    let control = places.run(&line, Some(&added));
    assert!(
        control.ended_well,
        "the added directory was not writable: {control:?}"
    );
    std::fs::write(&named, "{\"allow\":[]}\n").expect("the file again");

    let paths = [named.clone()];
    let kept = added.with_named_settings(&paths);
    for confinement in [kept.clone(), kept.with_unasked_writes(true)] {
        let ran = places.run(&line, Some(&confinement));
        assert!(!ran.ended_well, "written: {ran:?}");
        let sibling = places.beside.join("sibling");
        let made = places.run(&touch(sibling.display()), Some(&confinement));
        assert!(made.ended_well, "a sibling was refused: {made:?}");
        let _ = std::fs::remove_file(sibling);
    }
    assert_eq!(
        std::fs::read_to_string(&named).expect("still there"),
        "{\"allow\":[]}\n"
    );
}

/// A stage whose program is git lifts the `.git` hold-back (SANDBOX-14), and that lift does not
/// reach the settings file. `git config --file` writes the file it is given, so it is the stage
/// that would write it. The unconfined run is the control that git writes it.
#[cfg(target_os = "macos")]
#[test]
fn a_git_stage_cannot_write_the_named_settings_file() {
    if !can_confine() {
        return;
    }
    let places = Places::new("named-settings-git");
    let named = named_settings_file(&places);
    let held_content = "[bravebot]\n\tprobe = no\n";
    std::fs::write(&named, held_content).expect("a file git can read");
    let line = format!("git config --file {} bravebot.probe yes", named.display());
    let control = places.run(&line, None);
    assert!(
        control.ended_well,
        "git cannot write it unconfined: {control:?}"
    );
    let control_wrote = std::fs::read_to_string(&named).unwrap_or_default();
    assert!(
        control_wrote.contains("yes"),
        "git did not write it: {control:?}"
    );
    std::fs::write(&named, held_content).expect("the file again");
    let row_alone = places.run(&line, Some(&places.confinement()));
    assert!(
        row_alone.ended_well,
        "git cannot write the file under the session row, so a refusal below means nothing: {row_alone:?}"
    );
    std::fs::write(&named, held_content).expect("the file again");
    let confinement = places
        .confinement()
        .with_named_settings(std::slice::from_ref(&named));

    let ran = places.run(&line, Some(&confinement));
    assert!(!ran.ended_well, "git wrote it: {ran:?}");
    assert_eq!(
        std::fs::read_to_string(&named).expect("still there"),
        held_content
    );
}

/// A file that is not there when the session opens cannot be created by a stage either, nor can
/// a directory be made where it would sit. The regression it rejects: the refusal written only
/// for a file found on disk.
#[cfg(target_os = "macos")]
#[test]
fn a_stage_cannot_create_a_named_settings_file_that_is_not_there_yet() {
    if !can_confine() {
        return;
    }
    let places = Places::new("named-settings-absent");
    let named = places.session.join("fresh/grant.json");
    let line = format!(
        "sh -c 'mkdir -p {} && echo x > {}'",
        named.parent().expect("a parent").display(),
        named.display()
    );
    let control = places.run(&line, Some(&places.confinement()));
    assert!(
        control.ended_well && named.exists(),
        "the row does not grant it: {control:?}"
    );
    let _ = std::fs::remove_dir_all(places.session.join("fresh"));

    let confinement = places
        .confinement()
        .with_named_settings(std::slice::from_ref(&named));
    let ran = places.run(&line, Some(&confinement));
    assert!(!ran.ended_well && !named.exists(), "made: {ran:?}");
}

/// A second hard link to the file, made before the session, is written through whatever the path
/// is refused, so a stage is refused to start while one exists and starts when the file has
/// none. The regression it rejects: starting the stage and leaving the file writable through the
/// other name.
#[cfg(target_os = "macos")]
#[test]
fn a_stage_does_not_start_while_the_named_settings_file_has_another_hard_link() {
    if !can_confine() {
        return;
    }
    let places = Places::new("named-settings-linked");
    let named = named_settings_file(&places);
    let confinement = places
        .confinement()
        .with_named_settings(std::slice::from_ref(&named));
    let started = places.try_run_given(&touch("made.txt"), Some(&confinement), None);
    assert!(
        started.is_ok_and(|ran| ran.ended_well),
        "refused with one name"
    );

    std::fs::hard_link(&named, places.beside.join("other-name")).expect("a hard link");
    let refused = places.try_run_given(&touch("made-too.txt"), Some(&confinement), None);
    let told = refused.err().map(|error| error.to_string());
    assert!(
        told.as_deref()
            .is_some_and(|told| told.contains("hard link")),
        "started with a second name: {told:?}"
    );
    assert!(!places.session.join("made-too.txt").exists());
}

/// SANDBOX-18, WORKTREE-4: a confined `run` started inside an active session worktree under
/// `~/.bravebot/checkouts/<key>/w1` can read and write inside that worktree while the rest of
/// `~/.bravebot` (such as `settings.json` and another checkout `w2`) stays strictly denied.
#[cfg(any(target_os = "linux", target_os = "macos"))]
#[test]
#[expect(clippy::expect_used, reason = "tests fail by panicking")]
fn a_confined_run_in_a_session_worktree_writes_there_and_cannot_read_the_rest_of_the_state_directory()
 {
    if !can_confine() {
        return;
    }
    let places = Places::new("session-worktree-confined");
    let state = places.home.join(".bravebot");
    let w1 = state.join("checkouts").join("proj-key").join("w1");
    let w2 = state.join("checkouts").join("proj-key").join("w2");
    std::fs::create_dir_all(&w1).expect("w1");
    std::fs::create_dir_all(&w2).expect("w2");
    let settings = state.join("settings.json");
    let other_secret = w2.join("secret.txt");
    std::fs::write(&settings, r#"{"token":"top-secret"}"#).expect("settings");
    std::fs::write(&other_secret, "other-checkout-secret").expect("w2 secret");
    let w1 = resolved(&w1);
    let recorded = vec![bravebot_agent::ScratchDirectory::observed(w1.clone()).expect("w1 dir")];
    let confinement = Confinement::here(vec![w1.clone()], None, Some(&places.home))
        .expect("a platform with a base")
        .with_session_directories(&recorded)
        .with_admitted_worktree(Some(&w1));

    let write_line = format!("sh -c 'printf ok > {}/written.txt'", w1.display());
    let ran = places
        .try_run_given(&write_line, Some(&confinement), None)
        .expect("confined run in session worktree must start");
    assert!(ran.ended_well, "write in worktree failed: {ran:?}");
    assert_eq!(
        std::fs::read_to_string(w1.join("written.txt")).expect("written.txt"),
        "ok"
    );

    let read_settings = places
        .try_run_given(
            &format!("cat {}", settings.display()),
            Some(&confinement),
            None,
        )
        .expect("stage starts and is denied by kernel");
    assert!(
        !read_settings.ended_well && !read_settings.stdout.contains("top-secret"),
        "confined stage read ~/.bravebot/settings.json: {read_settings:?}"
    );

    let read_other = places
        .try_run_given(
            &format!("cat {}", other_secret.display()),
            Some(&confinement),
            None,
        )
        .expect("stage starts and is denied by kernel");
    assert!(
        !read_other.ended_well && !read_other.stdout.contains("other-checkout-secret"),
        "confined stage read sibling checkout w2: {read_other:?}"
    );
}
