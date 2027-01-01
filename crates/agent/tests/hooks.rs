//! Tests for running a hook, against real processes in a real directory.
//!
//! What a declaration means is `bravebot-config`'s. This is about what happens once one fires:
//! whether the program runs, what it is handed, where it runs, and what a turn is told when it
//! goes wrong.

#![cfg(unix)]

use bravebot_agent::hooks::{self, Fired, Trouble};
use bravebot_config::hooks::{Hook, Hooks, Moment};
use std::path::{Path, PathBuf};
use std::time::Duration;

struct Scratch {
    path: PathBuf,
}

impl Scratch {
    fn new(name: &str) -> Self {
        let path =
            std::env::temp_dir().join(format!("bravebot-hooks-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).expect("create scratch");
        Self { path }
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

/// Held while a program is written, and again while one is started.
///
/// A test that writes a program races every other test in this binary: between a sibling thread's
/// fork and its exec the child holds a copy of every descriptor this process had open, including
/// the one the script was written through, and `execve` answers `ETXTBSY` for a file anyone holds
/// open for writing. Writing under this and forking under this means no fork ever happens while a
/// write descriptor is open, so no child ever inherits one. Waiting the race out instead would mean
/// running a moment's hooks a second time, which a test counting what they did cannot survive.
static STARTING: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// A test that panicked while holding it left nothing behind to protect: what this guards is a
/// descriptor's lifetime, not state.
fn starting() -> std::sync::MutexGuard<'static, ()> {
    STARTING.lock().unwrap_or_else(|held| held.into_inner())
}

/// Write an executable script and answer with its path.
fn script(at: &Path, name: &str, body: &str) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let path = at.join(name);
    let held = starting();
    std::fs::write(&path, body).expect("write the script");
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755))
        .expect("make it executable");
    drop(held);
    path.canonicalize().expect("canonicalize")
}

/// A hooks file declaring one entry that runs the program at `program`.
fn declaring_program(moment: &str, program: &Path) -> Hooks {
    let program = program.to_string_lossy();
    declaring(moment, &[&program])
}

/// A hooks file declaring one entry that runs `run`.
fn declaring(moment: &str, run: &[&str]) -> Hooks {
    let arguments: Vec<String> = run.iter().map(|word| format!("{word:?}")).collect();
    Hooks::parse(&format!(
        r#"{{"hooks": [{{"on": "{moment}", "run": [{}]}}]}}"#,
        arguments.join(", ")
    ))
}

/// Fire the hooks, under the gate [`STARTING`] describes.
fn fire(hooks: &Hooks, moment: Moment, tool: Option<&str>, at: &Path) -> Vec<Fired> {
    fire_within(hooks, moment, tool, at, Duration::from_secs(30))
}

fn fire_within(
    hooks: &Hooks,
    moment: Moment,
    tool: Option<&str>,
    at: &Path,
    limit: Duration,
) -> Vec<Fired> {
    let _held = starting();
    hooks::fire_within(hooks, moment, tool, at, limit)
}

/// Fire the hooks for a new checkout, under the gate [`STARTING`] describes.
fn fire_checkout_made(hooks: &Hooks, made: hooks::Made<'_>) -> Vec<Fired> {
    let _held = starting();
    hooks::fire_checkout_made(hooks, made, Duration::from_secs(30), &mut |_| {})
}

/// Fire the hooks until `cancel` is set, under the gate [`STARTING`] describes, with a bound of a
/// minute so that only the cancel can end a hook in a test.
fn fire_until_cancelled(
    hooks: &Hooks,
    moment: Moment,
    at: &Path,
    cancel: &bravebot_core::cancel::Cancel,
    watch: &mut dyn FnMut(hooks::Watch<'_>),
) -> Vec<Fired> {
    let _held = starting();
    hooks::fire_watched_until(
        hooks,
        moment,
        None,
        at,
        Duration::from_secs(60),
        &|| cancel.is_cancelled(),
        watch,
    )
}

/// A thread that sets the returned token once `marker` holds a process number, as a person pressing
/// the key while the hook runs would. Waiting for the number, and not only for the file, means the
/// hook is under way when the cancel lands and the file is not read half written.
fn cancelled_once_there_is(
    marker: &Path,
) -> (bravebot_core::cancel::Cancel, std::thread::JoinHandle<()>) {
    let cancel = bravebot_core::cancel::Cancel::new();
    let person = cancel.clone();
    let marker = marker.to_path_buf();
    let pressing = std::thread::spawn(move || {
        let deadline = Instant::now() + Duration::from_secs(20);
        let written = || {
            std::fs::read_to_string(&marker).is_ok_and(|text| text.trim().parse::<u32>().is_ok())
        };
        while !written() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(10));
        }
        person.cancel();
    });
    (cancel, pressing)
}

/// The process a recorded number names, or none where the text is not the number of one.
fn process_of(number: &str) -> Option<rustix::process::Pid> {
    number
        .trim()
        .parse()
        .ok()
        .and_then(rustix::process::Pid::from_raw)
}

/// Whether the number names a process that can still be signalled, or none where it names no
/// process at all. A zombie that was never waited for counts as running, so a program ended and
/// reaped is the only one that answers `Some(false)`.
fn is_running(number: &str) -> Option<bool> {
    process_of(number).map(|pid| rustix::process::test_kill_process(pid).is_ok())
}

/// Longest [`is_gone_within`] waits for a grandchild the test itself is not the parent of. Once a
/// stop has killed its process group, the kernel still has to reparent it and reap it, which is an
/// orphan's own parent's (`init`, `launchd`) doing and not this process's; there is no event here
/// to wait on instead. This is far above what that takes on a machine running one test at a time
/// (the fault this guards against was seen at about 10 seconds on one running tens of thousands in
/// parallel), so it only ends a test whose program was not stopped at all.
const GRANDCHILD_REAP_LIMIT: Duration = Duration::from_secs(120);

/// Wait for the program to be gone, answering whether it is. One that is left is ended. A number
/// that names no process is not gone.
fn is_gone_within(number: &str, wait: Duration) -> bool {
    let deadline = Instant::now() + wait;
    while is_running(number) == Some(true) && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(50));
    }
    let gone = is_running(number) == Some(false);
    if !gone && let Some(pid) = process_of(number) {
        rustix::process::kill_process(pid, rustix::process::Signal::KILL).ok();
    }
    gone
}

/// HOOK-4: a hook attached to a moment runs when the moment comes.
#[test]
fn a_hook_runs_the_program_the_file_named() {
    let scratch = Scratch::new("runs");
    let program = script(&scratch.path, "touch-it", "#!/bin/sh\ntouch it-ran\n");
    let hooks = declaring("turn-finished", &[program.to_str().expect("a path")]);

    let fired = fire(&hooks, Moment::TurnFinished, None, &scratch.path);

    assert_eq!(fired.len(), 1);
    assert_eq!(
        fired[0].trouble, None,
        "a hook that ended well has no trouble"
    );
    assert!(scratch.path.join("it-ran").exists(), "the hook did not run");
}

/// HOOK-5: the whole of what a hook is told is which moment fired.
#[test]
fn a_hook_is_told_the_moment_and_nothing_else() {
    let scratch = Scratch::new("told");
    let program = script(&scratch.path, "keep-it", "#!/bin/sh\ncat > told.json\n");
    let hooks = declaring("tool-finished", &[program.to_str().expect("a path")]);

    fire(
        &hooks,
        Moment::ToolFinished,
        Some("write_file"),
        &scratch.path,
    );

    let told = std::fs::read_to_string(scratch.path.join("told.json")).expect("the hook was told");
    assert_eq!(told.trim(), r#"{"event":"tool-finished"}"#);
}

/// HOOK-5: the moment and the tool an entry names reach the hook on its standard input only. Its
/// environment is this process's own, less what is scrubbed and with `PATH` reduced, with no name
/// added and no value carrying the tool or the moment.
#[test]
fn a_hook_is_given_no_environment_of_its_own() {
    let _held = environment();
    let scratch = Scratch::new("environment");
    // `exec env` so the shell that reads the script is replaced before it can export anything.
    let program = script(
        &scratch.path,
        "dump-env",
        "#!/bin/sh\nexec env > seen.env\n",
    );
    let hooks = declaring("tool-finished", &[program.to_str().expect("a path")]);

    fire(
        &hooks,
        Moment::ToolFinished,
        Some("write_file"),
        &scratch.path,
    );

    let seen = std::fs::read_to_string(scratch.path.join("seen.env")).expect("the hook ran");
    let ours: std::collections::HashSet<String> = std::env::vars_os()
        .map(|(name, _)| name.to_string_lossy().into_owned())
        .collect();
    // Set by the shell itself before `exec` replaces it, so not something the agent added.
    let by_the_shell = ["PWD", "OLDPWD", "SHLVL", "_"];
    for line in seen.lines() {
        let Some((name, value)) = line.split_once('=') else {
            continue;
        };
        assert!(
            ours.contains(name) || by_the_shell.contains(&name),
            "the hook was given {name}, which this process did not have"
        );
        assert!(
            !value.contains("write_file") && !value.contains("tool-finished"),
            "{name} carries what the hook should only have been told on standard input"
        );
    }
    assert!(!seen.is_empty(), "the hook saw no environment at all");
}

/// Held by a test that sets or removes a variable of this process, or that reads them all, so that
/// none of them sees another's.
static ENVIRONMENT_HELD: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn environment() -> std::sync::MutexGuard<'static, ()> {
    ENVIRONMENT_HELD
        .lock()
        .unwrap_or_else(|held| held.into_inner())
}

/// The variables that reach an agent or a daemon, or hold a credential, and a marker value for each.
const AMBIENT: [&str; 5] = [
    "SSH_AUTH_SOCK",
    "DOCKER_HOST",
    "GH_TOKEN",
    "XDG_RUNTIME_DIR",
    "SERVICES_KEY_AICHAT",
];

/// Run `fire` with each of [`AMBIENT`] set in this process, and answer the names a hook that dumped
/// its environment to `seen.env` in `at` held.
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn names_a_dumping_hook_held(
    hooks: &Hooks,
    moment: Moment,
    at: &Path,
) -> std::collections::HashSet<String> {
    let _held = environment();
    let restore: Vec<_> = AMBIENT.iter().map(std::env::var_os).collect();
    for name in AMBIENT {
        // SAFETY: ENVIRONMENT_HELD is held, no other test reads or writes these names while it is,
        // and each is put back before this returns.
        unsafe { std::env::set_var(name, "an-ambient-value") };
    }

    let fired = fire(hooks, moment, None, at);

    for (name, before) in AMBIENT.iter().zip(restore) {
        match before {
            // SAFETY: as above.
            Some(value) => unsafe { std::env::set_var(name, value) },
            // SAFETY: as above.
            None => unsafe { std::env::remove_var(name) },
        }
    }
    assert!(
        fired.iter().all(|one| one.trouble.is_none()),
        "the hook did not run: {fired:?}"
    );
    let seen = std::fs::read_to_string(at.join("seen.env")).expect("the hook ran");
    seen.lines()
        .filter_map(|line| line.split_once('='))
        .map(|(name, _)| name.to_string())
        .collect()
}

/// HOOK-4: a hook a plugin carried is started with a list of names and no others. A socket that
/// reaches an agent, a daemon's address and a token another program was given are not among them,
/// and the account's home is, so the hook still runs where a program is expected to.
///
/// Rejects: a plugin hook started with the person's whole environment less this agent's own
/// credentials, which is how the person's own hook is started, and a list that leaves out the
/// names a program needs to find its home.
#[test]
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn a_plugin_hook_is_not_handed_an_agent_socket_a_daemon_address_or_a_token() {
    let scratch = Scratch::new("plugin-environment");
    let program = script(
        &scratch.path,
        "dump-env",
        "#!/bin/sh\nexec env > seen.env\n",
    );
    let hooks = declaring("turn-started", &[program.to_str().expect("a path")]).of_a_plugin();
    assert!(hooks.declared().iter().all(Hook::is_from_a_plugin));

    let names = names_a_dumping_hook_held(&hooks, Moment::TurnStarted, &scratch.path);

    for name in AMBIENT {
        assert!(!names.contains(name), "a plugin hook was handed {name}");
    }
    assert!(
        names.contains("HOME") || std::env::var_os("HOME").is_none(),
        "a plugin hook was not handed HOME: {names:?}"
    );
}

/// HOOK-4: a hook the person wrote in their own file is started with the environment this process
/// holds less this agent's own credentials, so a socket they exported still reaches it.
///
/// Rejects: a change that starts every hook with a list of names, which would take the person's
/// agent socket from a formatter or a notifier they wrote, and one that stops withholding the
/// credentials of this agent.
#[test]
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn a_hook_the_person_wrote_still_holds_the_agent_socket_and_a_daemon_address() {
    let scratch = Scratch::new("own-environment");
    let program = script(
        &scratch.path,
        "dump-env",
        "#!/bin/sh\nexec env > seen.env\n",
    );
    let hooks = declaring("turn-started", &[program.to_str().expect("a path")]);
    assert!(!hooks.declared().iter().any(Hook::is_from_a_plugin));

    let names = names_a_dumping_hook_held(&hooks, Moment::TurnStarted, &scratch.path);

    for name in ["SSH_AUTH_SOCK", "DOCKER_HOST", "GH_TOKEN"] {
        assert!(names.contains(name), "the person's own hook lost {name}");
    }
    assert!(
        !names.contains("SERVICES_KEY_AICHAT"),
        "a credential of this agent reached the person's own hook"
    );
}

/// HOOK-4, HOOK-5: a plugin hook for a new checkout is still told the checkout and the working
/// directory it was made from, which are set after the names it inherits are chosen.
///
/// Rejects: a list of names that is applied after the two are set, which removes them.
#[test]
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn a_plugin_checkout_hook_is_still_handed_the_checkout_and_the_working_directory() {
    let scratch = Scratch::new("plugin-checkout");
    let program = script(
        &scratch.path,
        "keep-both",
        "#!/bin/sh\nprintf '%s' \"$BRAVEBOT_CHECKOUT\" > checkout.txt\n\
         printf '%s' \"$BRAVEBOT_WORKING_DIRECTORY\" > working.txt\n",
    );
    let hooks = declaring("checkout-made", &[program.to_str().expect("a path")]).of_a_plugin();
    let checkout = scratch.path.join("checkout");
    let origin = scratch.path.join("origin");
    std::fs::create_dir_all(&checkout).expect("checkout");
    std::fs::create_dir_all(&origin).expect("origin");

    let fired = fire_checkout_made(
        &hooks,
        hooks::Made {
            checkout: &checkout,
            working_directory: &origin,
        },
    );

    assert!(fired.iter().all(|one| one.trouble.is_none()), "{fired:?}");
    assert_eq!(
        std::fs::read(checkout.join("checkout.txt")).expect("ran in the checkout"),
        checkout.as_os_str().as_encoded_bytes()
    );
    assert_eq!(
        std::fs::read(checkout.join("working.txt")).expect("ran in the checkout"),
        origin.as_os_str().as_encoded_bytes()
    );
}

/// HOOK-4, HOOK-5: the hook for a checkout that was just written runs in it, is given the checkout
/// and the working directory it was made from by name in its environment, and its standard input
/// is still the moment alone. A hook that is not told which is which would copy from the wrong one.
#[test]
fn a_checkout_hook_is_handed_the_checkout_and_the_working_directory_it_was_made_from() {
    let scratch = Scratch::new("checkout-handed");
    let program = script(
        &scratch.path,
        "keep-both",
        "#!/bin/sh\nprintf '%s' \"$BRAVEBOT_CHECKOUT\" > checkout.txt\n\
         printf '%s' \"$BRAVEBOT_WORKING_DIRECTORY\" > working.txt\ncat > told.json\n",
    );
    let hooks = declaring("checkout-made", &[program.to_str().expect("a path")]);

    let fired = fire_checkout_made(
        &hooks,
        hooks::Made {
            checkout: &scratch.path,
            working_directory: Path::new("/people/their/project"),
        },
    );

    assert_eq!(fired.len(), 1);
    assert_eq!(fired[0].trouble, None);
    assert_eq!(fired[0].moment, "checkout-made");
    assert_eq!(
        std::fs::read_to_string(scratch.path.join("checkout.txt"))
            .expect("the hook did not run in the checkout"),
        scratch.path.to_str().expect("a path"),
        "the hook was not told which checkout it was for"
    );
    assert_eq!(
        std::fs::read_to_string(scratch.path.join("working.txt")).expect("the hook ran"),
        "/people/their/project"
    );
    let told = std::fs::read_to_string(scratch.path.join("told.json")).expect("the hook was told");
    assert_eq!(
        told.trim(),
        r#"{"event":"checkout-made"}"#,
        "a directory reached the hook on standard input"
    );
}

/// HOOK-5, PATH-003: a directory reaches the hook as the bytes the file system holds. A working
/// directory whose name is not text is passed on as it is, and the name its replacement-character
/// rendering spells is passed on as that, so a lossy spelling would hand the hook the second for
/// the first.
#[cfg(unix)]
#[test]
fn a_checkout_hook_is_handed_a_directory_whose_name_is_not_text_as_it_is() {
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt;
    let scratch = Scratch::new("checkout-bytes");
    let program = script(
        &scratch.path,
        "keep-bytes",
        "#!/bin/sh\nprintf '%s' \"$BRAVEBOT_WORKING_DIRECTORY\" > working.bin\n",
    );
    let hooks = declaring("checkout-made", &[program.to_str().expect("a path")]);
    let not_text = Path::new(OsStr::from_bytes(b"/people/caf\xe9/project"));
    let lookalike = Path::new("/people/caf\u{FFFD}/project");

    for working_directory in [not_text, lookalike] {
        let _ = std::fs::remove_file(scratch.path.join("working.bin"));

        fire_checkout_made(
            &hooks,
            hooks::Made {
                checkout: &scratch.path,
                working_directory,
            },
        );

        assert_eq!(
            std::fs::read(scratch.path.join("working.bin")).expect("the hook ran"),
            working_directory.as_os_str().as_bytes(),
            "the hook was told another directory than {working_directory:?}"
        );
    }
}

/// HOOK-4, HOOK-5, PATH-003: a hook runs in a checkout whose name is not text and is told that
/// name as the bytes the file system holds. The directory its replacement-character rendering
/// spells exists beside it, so a lossy spelling would run the hook in the wrong one or tell it the
/// wrong one. Linux only: other hosts' file systems cannot hold the name.
#[cfg(target_os = "linux")]
#[test]
fn a_checkout_hook_runs_in_a_checkout_whose_name_is_not_text_and_is_told_it_as_it_is() {
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt;
    let scratch = Scratch::new("checkout-named-bytes");
    let program = script(
        &scratch.path,
        "keep-checkout",
        "#!/bin/sh\nprintf '%s' \"$BRAVEBOT_CHECKOUT\" > checkout.bin\n",
    );
    let hooks = declaring("checkout-made", &[program.to_str().expect("a path")]);
    let not_text = scratch.path.join(OsStr::from_bytes(b"checkout-\xe9"));
    let lookalike = scratch.path.join("checkout-\u{FFFD}");
    std::fs::create_dir(&not_text).expect("a checkout whose name is not text");
    std::fs::create_dir(&lookalike).expect("its lossy lookalike");

    for checkout in [&not_text, &lookalike] {
        let fired = fire_checkout_made(
            &hooks,
            hooks::Made {
                checkout,
                working_directory: Path::new("/people/their/project"),
            },
        );

        assert_eq!(
            fired[0].trouble, None,
            "the hook did not run in {checkout:?}"
        );
        assert_eq!(
            std::fs::read(checkout.join("checkout.bin")).expect("the hook ran in the checkout"),
            checkout.as_os_str().as_bytes(),
            "the hook was told another directory than the one it ran in"
        );
    }
}

/// HOOK-5: only the hook for a checkout is given the directories. The hook for any other moment is
/// told the moment and given neither, whichever moment it is.
#[test]
fn a_hook_for_any_other_moment_is_given_neither_directory() {
    let scratch = Scratch::new("checkout-not-handed");
    let program = script(
        &scratch.path,
        "dump-env",
        "#!/bin/sh\nexec env > seen.env\n",
    );
    for (word, moment, tool) in [
        ("turn-started", Moment::TurnStarted, None),
        ("tool-finished", Moment::ToolFinished, Some("write_file")),
        ("turn-finished", Moment::TurnFinished, None),
        ("prompt-shown", Moment::PromptShown, None),
    ] {
        let _ = std::fs::remove_file(scratch.path.join("seen.env"));
        let hooks = declaring(word, &[program.to_str().expect("a path")]);

        fire(&hooks, moment, tool, &scratch.path);

        let seen = std::fs::read_to_string(scratch.path.join("seen.env")).expect("the hook ran");
        assert!(
            !seen.is_empty(),
            "the {word} hook saw no environment at all"
        );
        assert!(
            !seen.contains("BRAVEBOT_CHECKOUT=") && !seen.contains("BRAVEBOT_WORKING_DIRECTORY="),
            "the {word} hook was given a directory of a checkout"
        );
    }
}

/// HOOK-3: the words in the file are an argument vector. One holding a space and a semicolon is
/// one argument, because there is no shell between the file and the process.
#[test]
fn an_argument_holding_shell_syntax_arrives_as_one_argument() {
    let scratch = Scratch::new("argv");
    let program = script(
        &scratch.path,
        "keep-arg",
        "#!/bin/sh\nprintf '%s' \"$1\" > arg.txt\n",
    );
    let hooks = declaring(
        "turn-started",
        &[program.to_str().expect("a path"), "one two; touch pwned"],
    );

    fire(&hooks, Moment::TurnStarted, None, &scratch.path);

    let argument = std::fs::read_to_string(scratch.path.join("arg.txt")).expect("the argument");
    assert_eq!(argument, "one two; touch pwned");
    assert!(
        !scratch.path.join("pwned").exists(),
        "the argument was parsed by a shell"
    );
}

/// HOOK-4: a hook runs where the work is, so a relative path in one means what it means to the
/// person who wrote it.
#[test]
fn a_hook_runs_in_the_directory_the_turn_is_working_in() {
    let scratch = Scratch::new("directory");
    let program = script(&scratch.path, "say-where", "#!/bin/sh\npwd > where.txt\n");
    let hooks = declaring("turn-started", &[program.to_str().expect("a path")]);

    fire(&hooks, Moment::TurnStarted, None, &scratch.path);

    let where_it_ran =
        std::fs::read_to_string(scratch.path.join("where.txt")).expect("a directory");
    assert_eq!(
        PathBuf::from(where_it_ran.trim())
            .canonicalize()
            .expect("canonicalize"),
        scratch.path.canonicalize().expect("canonicalize")
    );
}

/// HOOK-7: a hook that ends badly is reported, and that is the whole of what its status is used
/// for.
#[test]
fn a_hook_that_ends_badly_is_reported() {
    let scratch = Scratch::new("badly");
    let program = script(&scratch.path, "fail", "#!/bin/sh\nexit 3\n");
    let hooks = declaring("turn-finished", &[program.to_str().expect("a path")]);

    let fired = fire(&hooks, Moment::TurnFinished, None, &scratch.path);

    assert!(
        matches!(&fired[0].trouble, Some(Trouble::Ended(_))),
        "a non-zero exit is trouble worth saying: {:?}",
        fired[0].trouble
    );
    assert_eq!(fired[0].moment, "turn-finished");
}

/// HOOK-7: a hook whose program is not there is a sentence to whoever wrote the file, not an
/// error that ends anything.
#[test]
fn a_hook_whose_program_is_not_there_is_reported() {
    let scratch = Scratch::new("absent");
    let hooks = declaring(
        "turn-started",
        &[scratch.path.join("not-installed").to_str().expect("a path")],
    );

    let fired = fire(&hooks, Moment::TurnStarted, None, &scratch.path);

    assert!(
        matches!(&fired[0].trouble, Some(Trouble::NotStarted(_))),
        "a program that is not there should say so: {:?}",
        fired[0].trouble
    );
}

/// HOOK-7: a hook holds the turn open while it runs, so one that does not finish is stopped
/// rather than waited on.
#[test]
fn a_hook_that_outstays_the_bound_is_stopped() {
    let scratch = Scratch::new("slow");
    let program = script(&scratch.path, "linger", "#!/bin/sh\nsleep 30\n");
    let hooks = declaring("turn-finished", &[program.to_str().expect("a path")]);

    let began = std::time::Instant::now();
    let fired = fire_within(
        &hooks,
        Moment::TurnFinished,
        None,
        &scratch.path,
        Duration::from_millis(200),
    );

    assert_eq!(
        fired[0].trouble,
        Some(Trouble::Stopped(Duration::from_millis(200)))
    );
    assert!(
        began.elapsed() < Duration::from_secs(20),
        "the bound was not applied"
    );
}

/// HOOK-7: a hook stopped at its bound ends the programs it started as well, not only the one the
/// person named. The hook starts a background `sleep` and records its number; the fault this
/// rejects is a stop that signals the hook's own process alone, which leaves that `sleep` running.
#[test]
fn a_stopped_hook_ends_the_programs_it_started() {
    let scratch = Scratch::new("stops-children");
    let record = scratch.path.join("sleeper");
    let program = script(
        &scratch.path,
        "spawner",
        &format!(
            "#!/bin/sh\nsleep 61 &\necho $! > '{record}.part'\nmv '{record}.part' '{record}'\nwait\n",
            record = record.display()
        ),
    );
    let hooks = declaring("turn-finished", &[program.to_str().expect("a path")]);

    let fired = fire_within(
        &hooks,
        Moment::TurnFinished,
        None,
        &scratch.path,
        Duration::from_secs(2),
    );

    assert_eq!(
        fired[0].trouble,
        Some(Trouble::Stopped(Duration::from_secs(2)))
    );
    let number = std::fs::read_to_string(&record)
        .expect("the hook recorded the program it started before it was stopped");
    let number = rustix::process::Pid::from_raw(number.trim().parse().expect("a process number"))
        .expect("a process number is not zero");
    // A signal of none asks whether the number names a process. Collected by init once its parent
    // is gone, so an answer of "no such process" is the program having ended.
    let running = || rustix::process::test_kill_process(number).is_ok();
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    while running() && std::time::Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(50));
    }
    let alive = running();
    if alive {
        let _ = rustix::process::kill_process(number, rustix::process::Signal::KILL);
    }
    assert!(!alive, "the program the hook started outlived the hook");
}

/// HOOK-7: a hook the person's cancel stops is ended with every program it started, and because of
/// the cancel and not because its bound ran out. The hook starts a background `sleep` and records
/// its number, and the cancel comes once that is written; the bound is a minute, well before the
/// `sleep`'s own 300 seconds, so a hook that never saw the cancel would be stopped by the bound
/// before the `sleep` could exit on its own. The `sleep` also outlasts [`GRANDCHILD_REAP_LIMIT`],
/// so a stop that only ends the hook's own process and leaves the `sleep` orphaned is caught by
/// the wait timing out rather than the `sleep` happening to exit on its own within the window.
///
/// Rejects: a wait that reads only the bound, told apart from one the cancel stopped by the
/// `Trouble` each leaves (`Stopped(60s)` against `None`) rather than by timing the call, which a
/// loaded machine times unevenly (TS-005); and a stop that ends the hook's own process alone,
/// which leaves the `sleep` running.
#[test]
fn a_cancel_stops_a_running_hook_and_the_programs_it_started() {
    let scratch = Scratch::new("cancel-stops-children");
    let record = scratch.path.join("sleeper");
    let program = script(
        &scratch.path,
        "spawner",
        &format!(
            "#!/bin/sh\nsleep 300 &\necho $! > '{record}.part'\nmv '{record}.part' '{record}'\nwait\n",
            record = record.display()
        ),
    );
    let hooks = declaring_program("turn-started", &program);
    let (cancel, pressing) = cancelled_once_there_is(&record);

    let fired = fire_until_cancelled(
        &hooks,
        Moment::TurnStarted,
        &scratch.path,
        &cancel,
        &mut |_| {},
    );
    assert!(pressing.join().is_ok(), "the thread that cancels panicked");

    assert_eq!(fired.len(), 1);
    // A hook that read only the bound returns `Stopped(60s)`, not `None`: this is what tells the
    // cancel apart from the minute running out, so the test needs no wall-clock measurement of
    // its own to reject that fault (TS-005).
    assert_eq!(
        fired[0].trouble, None,
        "a stop the person asked for is not the hook failing"
    );
    let number = std::fs::read_to_string(&record).unwrap();
    assert!(
        is_gone_within(&number, GRANDCHILD_REAP_LIMIT),
        "the program the hook started outlived the cancel"
    );
}

/// HOOK-7: a cancel that is set before the moment comes starts no hook. The display is told of no
/// hook either, since none began.
///
/// Rejects: starting the hook and stopping it at the first look, which lets the program run for
/// as long as it takes to be signalled and tells the display a hook began.
#[test]
fn a_cancel_that_is_already_set_starts_no_hook() {
    let scratch = Scratch::new("cancel-before");
    let marker = scratch.path.join("ran");
    let program = script(
        &scratch.path,
        "touch",
        &format!("#!/bin/sh\ntouch {marker:?}\nsleep 30\n"),
    );
    let hooks = declaring_program("turn-started", &program);
    let cancel = bravebot_core::cancel::Cancel::new();
    cancel.cancel();
    let mut edges = 0;

    let fired = fire_until_cancelled(
        &hooks,
        Moment::TurnStarted,
        &scratch.path,
        &cancel,
        &mut |_| edges += 1,
    );
    // A program that was started would have written this within a few milliseconds.
    std::thread::sleep(Duration::from_millis(500));

    assert!(fired.is_empty(), "a hook was reported: {fired:?}");
    assert_eq!(
        edges, 0,
        "the display was told about a hook that never began"
    );
    assert!(!marker.exists(), "the hook ran after the cancel was set");
}

/// HOOK-7: once a cancel has stopped one hook of a moment, the hooks after it are not started.
///
/// Rejects: looking at the cancel before the first hook only, which runs the second to its end.
#[test]
fn a_cancel_that_stops_one_hook_starts_none_after_it() {
    let scratch = Scratch::new("cancel-then-next");
    let record = scratch.path.join("first.pid");
    let later = scratch.path.join("later");
    let first = script(
        &scratch.path,
        "first",
        &format!(
            "#!/bin/sh\necho $$ > '{record}.part'\nmv '{record}.part' '{record}'\nexec sleep 61\n",
            record = record.display()
        ),
    );
    let second = script(
        &scratch.path,
        "second",
        &format!("#!/bin/sh\ntouch {later:?}\n"),
    );
    let hooks = Hooks::parse(&format!(
        r#"{{"hooks": [
            {{"on": "turn-started", "run": [{:?}]}},
            {{"on": "turn-started", "run": [{:?}]}}
        ]}}"#,
        first.to_string_lossy(),
        second.to_string_lossy()
    ));
    let (cancel, pressing) = cancelled_once_there_is(&record);
    let mut edges = Vec::new();

    let fired = fire_until_cancelled(
        &hooks,
        Moment::TurnStarted,
        &scratch.path,
        &cancel,
        &mut |edge| {
            edges.push(matches!(edge, hooks::Watch::Over));
        },
    );
    assert!(pressing.join().is_ok(), "the thread that cancels panicked");

    assert_eq!(fired.len(), 1, "{fired:?}");
    assert_eq!(edges, vec![false, true], "one pair for the hook that ran");
    assert!(!later.exists(), "the hook after the stopped one ran");
}

/// HOOK-9: a hook a cancel stopped is over once it has been ended and reaped, not before. The
/// watcher checks, when it is told the hook is over, that the hook's process is gone and not left
/// as a zombie, which still answers a signal of none.
///
/// Rejects: telling the display the hook is over before it is ended, and ending it without waiting
/// for it, which leaves one defunct process behind per hook.
#[test]
fn a_hook_a_cancel_stopped_is_over_only_after_it_was_ended_and_reaped() {
    let scratch = Scratch::new("cancel-over");
    let record = scratch.path.join("hook.pid");
    let program = script(
        &scratch.path,
        "linger",
        &format!(
            "#!/bin/sh\necho $$ > '{record}.part'\nmv '{record}.part' '{record}'\nexec sleep 61\n",
            record = record.display()
        ),
    );
    let hooks = declaring_program("turn-started", &program);
    let (cancel, pressing) = cancelled_once_there_is(&record);
    let mut running_when_over = Vec::new();
    let mut began = Vec::new();

    let fired = fire_until_cancelled(
        &hooks,
        Moment::TurnStarted,
        &scratch.path,
        &cancel,
        &mut |edge| match edge {
            hooks::Watch::Starting { moment, .. } => began.push(moment.to_string()),
            hooks::Watch::Over => {
                let number = std::fs::read_to_string(&record).unwrap_or_default();
                running_when_over.push(is_running(&number));
            }
        },
    );
    assert!(pressing.join().is_ok(), "the thread that cancels panicked");

    assert_eq!(fired[0].trouble, None);
    assert_eq!(began, vec!["turn-started".to_string()]);
    assert_eq!(
        running_when_over,
        vec![Some(false)],
        "the display was told the hook was over while its process was still there"
    );
}

/// HOOK-7: the bound a hook that states no `timeout` is held to is the thirty seconds the clause
/// gives, a number the other tests do not state because they pass a short one in its place.
#[test]
fn the_default_bound_is_thirty_seconds() {
    assert_eq!(hooks::LIMIT, Duration::from_secs(30));
}

/// A hooks file declaring one entry that runs `run` with a `timeout`.
fn declaring_with_timeout(moment: &str, run: &[&str], timeout: u64) -> Hooks {
    let arguments: Vec<String> = run.iter().map(|word| format!("{word:?}")).collect();
    Hooks::parse(&format!(
        r#"{{"hooks": [{{"on": "{moment}", "run": [{}], "timeout": {timeout}}}]}}"#,
        arguments.join(", ")
    ))
}

/// HOOK-7: a hook that states a `timeout` is stopped at that bound and not at the default, and the
/// stop says the bound it was held to.
#[test]
fn a_hook_is_stopped_at_the_timeout_it_declared() {
    let scratch = Scratch::new("own-timeout-short");
    let program = script(&scratch.path, "linger", "#!/bin/sh\nsleep 30\n");
    let hooks = declaring_with_timeout("turn-finished", &[program.to_str().expect("a path")], 1);

    let began = std::time::Instant::now();
    let fired = fire(&hooks, Moment::TurnFinished, None, &scratch.path);

    assert_eq!(
        fired[0].trouble,
        Some(Trouble::Stopped(Duration::from_secs(1)))
    );
    assert!(
        began.elapsed() < Duration::from_secs(15),
        "the default bound was applied in place of the declared one"
    );
}

/// HOOK-7: a hook that states a longer `timeout` than the default is not stopped at the default.
#[test]
fn a_hook_may_outlive_the_default_bound_by_declaring_more() {
    let scratch = Scratch::new("own-timeout-long");
    let program = script(
        &scratch.path,
        "pause",
        "#!/bin/sh\nsleep 1\ntouch finished\n",
    );
    let hooks = declaring_with_timeout("turn-finished", &[program.to_str().expect("a path")], 30);

    // The default is shorter than the hook runs; only the declared bound lets it finish.
    let fired = fire_within(
        &hooks,
        Moment::TurnFinished,
        None,
        &scratch.path,
        Duration::from_millis(200),
    );

    assert_eq!(fired[0].trouble, None);
    assert!(scratch.path.join("finished").exists());
}

/// HOOK-4: two entries on one moment are two commands, run in the order the file listed them.
#[test]
fn two_hooks_on_one_moment_run_in_the_order_the_file_listed_them() {
    let scratch = Scratch::new("order");
    let first = script(
        &scratch.path,
        "first",
        "#!/bin/sh\necho first >> order.txt\n",
    );
    let second = script(
        &scratch.path,
        "second",
        "#!/bin/sh\necho second >> order.txt\n",
    );
    let hooks = Hooks::parse(&format!(
        r#"{{"hooks": [
            {{"on": "turn-started", "run": [{:?}]}},
            {{"on": "turn-started", "run": [{:?}]}}
        ]}}"#,
        first.to_str().expect("a path"),
        second.to_str().expect("a path")
    ));

    fire(&hooks, Moment::TurnStarted, None, &scratch.path);

    let order = std::fs::read_to_string(scratch.path.join("order.txt")).expect("both ran");
    assert_eq!(order, "first\nsecond\n");
}

/// HOOK-4: this agent's own credentials do not travel into a hook, any more than they travel into
/// a program the planner asked for.
///
/// The variable is set here rather than assumed, because a machine that never exported one would
/// make this pass without the scrubbing being in force at all.
#[test]
fn a_hook_is_not_handed_this_agent_s_own_credentials() {
    let _held = environment();
    let scratch = Scratch::new("scrubbed");
    let program = script(
        &scratch.path,
        "keep-env",
        "#!/bin/sh\nprintf '%s' \"$SERVICES_KEY_AICHAT\" > key.txt\n",
    );
    let hooks = declaring("turn-started", &[program.to_str().expect("a path")]);

    // SAFETY: nothing else in this binary reads or writes this name, and the value is put back
    // before the test returns.
    let restore = std::env::var_os("SERVICES_KEY_AICHAT");
    unsafe { std::env::set_var("SERVICES_KEY_AICHAT", "a-secret") };

    fire(&hooks, Moment::TurnStarted, None, &scratch.path);

    // SAFETY: as above.
    match restore {
        Some(value) => unsafe { std::env::set_var("SERVICES_KEY_AICHAT", value) },
        None => unsafe { std::env::remove_var("SERVICES_KEY_AICHAT") },
    }

    let key = std::fs::read_to_string(scratch.path.join("key.txt")).expect("what it saw");
    assert!(key.is_empty(), "a credential reached a hook: {key}");
}

/// RUN-12: the variables a provider block names are withheld from a hook as well, and the hook
/// still runs in the environment it had otherwise.
///
/// The block names a variable no built-in list holds. `HOME` is pointed at a settings file that
/// declares it, which is where the program under test reads providers from.
#[test]
fn a_hook_is_not_handed_a_gateways_environment_token() {
    let scratch = Scratch::new("scrubbed-gateway");
    let home = scratch.path.join("home");
    std::fs::create_dir_all(home.join(".bravebot")).expect("create the home");
    std::fs::write(
        home.join(".bravebot").join("settings.json"),
        r#"{"provider": {"acme": {
            "options": {"baseURL": "https://gateway.acme.invalid/v1"},
            "env": ["ACME_GATEWAY_TOKEN"]
        }}}"#,
    )
    .expect("write the settings");
    let program = script(
        &scratch.path,
        "keep-env",
        "#!/bin/sh\nenv > environment.txt\n",
    );
    let hooks = declaring("turn-started", &[program.to_str().expect("a path")]);

    let _held = environment();
    let previous_home = std::env::var_os("HOME");
    // SAFETY: the environment is held, nothing else in this binary reads these names, and both
    // variables are put back before any assertion.
    unsafe {
        std::env::set_var("HOME", &home);
        std::env::remove_var("BRAVEBOT_HOME");
        std::env::set_var("ACME_GATEWAY_TOKEN", "a-live-gateway-token");
        std::env::remove_var("BRAVEBOT_SUBPROCESS_ENV_SCRUB");
    }

    fire(&hooks, Moment::TurnStarted, None, &scratch.path);

    // SAFETY: as above.
    unsafe {
        std::env::remove_var("ACME_GATEWAY_TOKEN");
        match previous_home {
            Some(value) => std::env::set_var("HOME", value),
            None => std::env::remove_var("HOME"),
        }
    }

    let environment =
        std::fs::read_to_string(scratch.path.join("environment.txt")).expect("what it saw");
    assert!(
        environment.contains("PATH="),
        "the hook saw no environment at all: {environment}"
    );
    assert!(
        !environment.contains("a-live-gateway-token"),
        "a gateway's token reached a hook"
    );
}

/// What a watcher saw, in order: the edge and whether the hook's own marker file existed then.
#[derive(Debug, PartialEq, Eq)]
enum Seen {
    Starting(String, bool),
    Over(bool),
}

/// Fire watched, recording each edge beside whether `marker` was there at that moment.
fn watching(
    hooks: &Hooks,
    moment: Moment,
    at: &Path,
    marker: &Path,
    limit: Duration,
) -> (Vec<Fired>, Vec<Seen>, Vec<Instant>) {
    let mut seen = Vec::new();
    let mut when = Vec::new();
    let held = starting();
    let fired = hooks::fire_watched(hooks, moment, None, at, limit, &mut |edge| {
        when.push(Instant::now());
        seen.push(match edge {
            hooks::Watch::Starting { moment, program } => {
                Seen::Starting(format!("{moment} {program}"), marker.exists())
            }
            hooks::Watch::Over => Seen::Over(marker.exists()),
        })
    });
    drop(held);
    (fired, seen, when)
}

use std::time::Instant;

/// HOOK-8: the person is told a hook is running before the process exists and that it is over
/// after it has ended, so what is drawn spans exactly the time the turn is held.
#[test]
fn a_hook_is_announced_before_it_starts_and_over_after_it_exits() {
    let scratch = Scratch::new("watched");
    let marker = scratch.path.join("ran");
    let program = script(
        &scratch.path,
        "touch",
        &format!("#!/bin/sh\nsleep 0.2\ntouch {marker:?}\n"),
    );
    let hooks = declaring("tool-finished", &[program.to_str().expect("a path")]);

    let (fired, seen, _) = watching(
        &hooks,
        Moment::ToolFinished,
        &scratch.path,
        &marker,
        Duration::from_secs(30),
    );

    assert_eq!(fired[0].trouble, None);
    assert_eq!(
        seen,
        vec![
            Seen::Starting(format!("tool-finished {}", program.display()), false),
            Seen::Over(true),
        ],
        "begin must precede the process and end must follow its exit"
    );
}

/// HOOK-8: a hook stopped at its bound is over once it has been stopped, not before.
#[test]
fn a_stopped_hook_is_over_only_after_it_was_stopped() {
    let scratch = Scratch::new("watched-stopped");
    let marker = scratch.path.join("ran");
    let program = script(&scratch.path, "linger", "#!/bin/sh\nsleep 30\n");
    let hooks = declaring("turn-finished", &[program.to_str().expect("a path")]);

    let (fired, seen, when) = watching(
        &hooks,
        Moment::TurnFinished,
        &scratch.path,
        &marker,
        Duration::from_millis(300),
    );

    assert!(matches!(fired[0].trouble, Some(Trouble::Stopped(_))));
    assert_eq!(seen.len(), 2, "{seen:?}");
    assert!(
        when[1] - when[0] >= Duration::from_millis(300),
        "over was said before the bound ran out"
    );
}

/// HOOK-8: a program that could not be started still closes the pair, or a display would say a
/// hook was running that never was.
#[test]
fn a_hook_that_never_started_is_still_closed() {
    let scratch = Scratch::new("watched-missing");
    let marker = scratch.path.join("ran");
    let hooks = declaring("turn-started", &["/no/such/program"]);

    let (_, seen, _) = watching(
        &hooks,
        Moment::TurnStarted,
        &scratch.path,
        &marker,
        Duration::from_secs(30),
    );

    assert_eq!(
        seen,
        vec![
            Seen::Starting("turn-started /no/such/program".into(), false),
            Seen::Over(false)
        ]
    );
}

/// HOOK-8: two hooks on one moment are two pairs, one after the other, never nested or merged.
#[test]
fn two_hooks_are_two_pairs_in_order() {
    let scratch = Scratch::new("watched-two");
    let marker = scratch.path.join("ran");
    let hooks = Hooks::parse(
        r#"{"hooks": [
            {"on": "turn-started", "run": ["/no/such/first"]},
            {"on": "turn-started", "run": ["/no/such/second"]}
        ]}"#,
    );

    let (_, seen, _) = watching(
        &hooks,
        Moment::TurnStarted,
        &scratch.path,
        &marker,
        Duration::from_secs(30),
    );

    assert_eq!(
        seen,
        vec![
            Seen::Starting("turn-started /no/such/first".into(), false),
            Seen::Over(false),
            Seen::Starting("turn-started /no/such/second".into(), false),
            Seen::Over(false),
        ]
    );
}

/// HOOK-8: nothing is announced for a moment that fires no hook.
#[test]
fn a_moment_with_no_hook_announces_nothing() {
    let scratch = Scratch::new("watched-none");
    let marker = scratch.path.join("ran");
    let hooks = declaring("turn-finished", &["/no/such/program"]);

    let (_, seen, _) = watching(
        &hooks,
        Moment::TurnStarted,
        &scratch.path,
        &marker,
        Duration::from_secs(30),
    );

    assert!(seen.is_empty());
}

/// A state directory under `at` holding a hooks file that declares `entries`, as a person writes one.
fn a_home_declaring(at: &Path, entries: &str) -> PathBuf {
    let home = at.join("state");
    std::fs::create_dir_all(&home).expect("a state directory");
    std::fs::write(
        home.join("hooks.json"),
        format!(r#"{{"hooks": [{entries}]}}"#),
    )
    .expect("a hooks file");
    home
}

/// `session-started` for `moments`, under the gate [`STARTING`] describes.
fn opened(moments: &mut hooks::SessionMoments) -> Vec<String> {
    let _held = starting();
    moments.started()
}

/// `session-ended` for `moments`, under the same gate.
fn closed(moments: &mut hooks::SessionMoments) -> Vec<String> {
    let _held = starting();
    moments.ended()
}

/// HOOK-10, HOOK-5: `session-started` fires once for a session however often the interface asks, and
/// the hook is told the moment and nothing else. The regression it rejects is firing at each turn or
/// each conversation, which runs a command meant to run once as often as the person types.
#[test]
fn a_session_start_hook_fires_once_however_often_it_is_asked() {
    let scratch = Scratch::new("session-started-once");
    let keep = script(&scratch.path, "keep-it", "#!/bin/sh\ncat >> told.json\n");
    let home = a_home_declaring(
        &scratch.path,
        &format!(
            r#"{{"on": "session-started", "run": [{:?}]}}"#,
            keep.to_str().expect("a path")
        ),
    );
    let mut moments = hooks::SessionMoments::read(Some(&home), &scratch.path);

    for _ in 0..3 {
        assert!(opened(&mut moments).is_empty());
    }

    let told = std::fs::read_to_string(scratch.path.join("told.json")).expect("the hook was told");
    assert_eq!(told, "{\"event\":\"session-started\"}\n");
}

/// HOOK-9, HOOK-10: an interface that is told as the start hook runs hears one pair of edges, from
/// before the process exists to after it has ended, and none from a later call, which fires
/// nothing. The regressions it rejects are edges that are not told at all, which leaves a window
/// with a first turn that looks slow, and a repeat call announcing a hook that never ran.
#[test]
fn a_session_start_hook_is_announced_once_however_often_it_is_asked() {
    let scratch = Scratch::new("session-started-watched");
    let keep = script(&scratch.path, "keep-it", "#!/bin/sh\ncat >> told.json\n");
    let program = keep.to_str().expect("a path").to_string();
    let home = a_home_declaring(
        &scratch.path,
        &format!(r#"{{"on": "session-started", "run": [{program:?}]}}"#),
    );
    let mut moments = hooks::SessionMoments::read(Some(&home), &scratch.path);
    let mut edges = Vec::new();
    let _held = starting();

    for _ in 0..3 {
        let said = moments.started_watched(&mut |edge| {
            edges.push(match edge {
                hooks::Watch::Starting { moment, program } => format!("{moment} {program}"),
                hooks::Watch::Over => "over".to_string(),
            })
        });
        assert!(said.is_empty());
    }

    assert_eq!(edges, [format!("session-started {program}"), "over".into()]);
}

/// HOOK-10: `session-ended` fires once however the interface is left, and never for a session that
/// did not begin. The regressions it rejects are an end fired for a session nobody opened, which
/// stops a service nothing started, and an end fired at every exit path the interface has.
#[test]
fn a_session_end_hook_fires_once_and_only_for_a_session_that_began() {
    let scratch = Scratch::new("session-ended-once");
    let keep = script(&scratch.path, "keep-it", "#!/bin/sh\ncat >> told.json\n");
    let home = a_home_declaring(
        &scratch.path,
        &format!(
            r#"{{"on": "session-ended", "run": [{:?}]}}"#,
            keep.to_str().expect("a path")
        ),
    );
    let mut never_began = hooks::SessionMoments::read(Some(&home), &scratch.path);
    assert!(closed(&mut never_began).is_empty());
    assert!(
        !scratch.path.join("told.json").exists(),
        "an end fired for a session that never began"
    );

    let mut moments = hooks::SessionMoments::read(Some(&home), &scratch.path);
    opened(&mut moments);
    assert!(closed(&mut moments).is_empty());
    assert!(closed(&mut moments).is_empty());

    let told = std::fs::read_to_string(scratch.path.join("told.json")).expect("the hook was told");
    assert_eq!(told, "{\"event\":\"session-ended\"}\n");
}

/// HOOK-2, HOOK-10: each end fires the hooks written for it, in the order the session has them, and
/// a hook written for a turn moment is not one of them.
#[test]
fn each_end_of_a_session_fires_the_hooks_written_for_it() {
    let scratch = Scratch::new("session-each-end");
    let note = script(
        &scratch.path,
        "note",
        "#!/bin/sh\necho \"$1\" >> fired.txt\n",
    );
    let note = note.to_str().expect("a path");
    let home = a_home_declaring(
        &scratch.path,
        &format!(
            r#"{{"on": "session-ended", "run": [{note:?}, "closed"]}},
               {{"on": "turn-started", "run": [{note:?}, "turn"]}},
               {{"on": "session-started", "run": [{note:?}, "opened"]}}"#
        ),
    );
    let mut moments = hooks::SessionMoments::read(Some(&home), &scratch.path);

    opened(&mut moments);
    closed(&mut moments);

    let fired = std::fs::read_to_string(scratch.path.join("fired.txt")).expect("both hooks ran");
    assert_eq!(fired, "opened\nclosed\n");
}

/// HOOK-10: both run in the directory the session opened in, so a relative path in the hook that
/// ends a session is the one its twin started from. The regression it rejects is the end running
/// wherever the process happens to be, which is not where the person's files are.
#[test]
fn a_session_hook_runs_in_the_directory_the_session_opened_in() {
    let scratch = Scratch::new("session-directory");
    let say = script(&scratch.path, "say-where", "#!/bin/sh\npwd >> where.txt\n");
    let say = say.to_str().expect("a path");
    let home = a_home_declaring(
        &scratch.path,
        &format!(
            r#"{{"on": "session-started", "run": [{say:?}]}},
               {{"on": "session-ended", "run": [{say:?}]}}"#
        ),
    );
    let mut moments = hooks::SessionMoments::read(Some(&home), &scratch.path);

    opened(&mut moments);
    closed(&mut moments);

    let places = std::fs::read_to_string(scratch.path.join("where.txt")).expect("a directory");
    let opened_in = scratch.path.canonicalize().expect("canonicalize");
    assert_eq!(places.lines().count(), 2, "{places}");
    for place in places.lines() {
        assert_eq!(
            PathBuf::from(place).canonicalize().expect("canonicalize"),
            opened_in
        );
    }
}

/// HOOK-10: the hooks are read when the session begins and the same ones fire at its end, so a file
/// edited halfway through does not give a session an end it did not begin with.
#[test]
fn the_hooks_a_session_began_with_are_the_ones_that_fire_at_its_end() {
    let scratch = Scratch::new("session-read-once");
    let note = script(
        &scratch.path,
        "note",
        "#!/bin/sh\necho \"$1\" >> fired.txt\n",
    );
    let note = note.to_str().expect("a path");
    let home = a_home_declaring(
        &scratch.path,
        &format!(r#"{{"on": "session-ended", "run": [{note:?}, "the-first"]}}"#),
    );
    let mut moments = hooks::SessionMoments::read(Some(&home), &scratch.path);
    opened(&mut moments);

    a_home_declaring(
        &scratch.path,
        &format!(r#"{{"on": "session-ended", "run": [{note:?}, "the-second"]}}"#),
    );
    closed(&mut moments);

    let fired = std::fs::read_to_string(scratch.path.join("fired.txt")).expect("the hook ran");
    assert_eq!(fired, "the-first\n");
}

/// HOOK-7, HOOK-10: a hook that goes wrong at either end is said, naming the moment and the program,
/// and neither end is held up by it.
#[test]
fn a_session_hook_that_goes_wrong_is_said_naming_the_moment_and_program() {
    let scratch = Scratch::new("session-trouble");
    let missing = scratch.path.join("not-installed");
    let missing = missing.to_str().expect("a path");
    let home = a_home_declaring(
        &scratch.path,
        &format!(
            r#"{{"on": "session-started", "run": [{missing:?}]}},
               {{"on": "session-ended", "run": [{missing:?}]}}"#
        ),
    );
    let mut moments = hooks::SessionMoments::read(Some(&home), &scratch.path);

    let at_start = opened(&mut moments);
    let at_end = closed(&mut moments);

    assert_eq!(at_start.len(), 1, "{at_start:?}");
    assert!(
        at_start[0].contains("session-started") && at_start[0].contains(missing),
        "{at_start:?}"
    );
    assert_eq!(at_end.len(), 1, "{at_end:?}");
    assert!(
        at_end[0].contains("session-ended") && at_end[0].contains(missing),
        "{at_end:?}"
    );
}

/// HOOK-7, HOOK-10: the bound of a `session-ended` hook that states no `timeout` is five seconds, a
/// number the tests below do not state because they pass a short one in its place.
#[test]
fn the_default_bound_of_a_session_end_is_five_seconds() {
    assert_eq!(hooks::SESSION_END_LIMIT, Duration::from_secs(5));
    assert!(hooks::SESSION_END_LIMIT < hooks::LIMIT);
}

/// HOOK-7: the bound a hook that states no `timeout` is held to is chosen per moment in one place,
/// and only a session end has a shorter one. The regression it rejects is a moment given the
/// session end's bound or the turn's, which a front end that asks this function would then report as
/// what is applied.
#[test]
fn only_a_session_end_has_a_shorter_default_bound_than_thirty_seconds() {
    for moment in Moment::ALL {
        let expected = Duration::from_secs(match moment {
            Moment::SessionEnded => 5,
            Moment::TurnStarted
            | Moment::ToolFinished
            | Moment::TurnFinished
            | Moment::PromptShown
            | Moment::CheckoutMade
            | Moment::Compacted
            | Moment::SessionStarted
            | Moment::FileChanged => 30,
        });
        assert_eq!(
            hooks::default_limit(moment),
            expected,
            "{}",
            moment.as_str()
        );
    }
}

/// HOOK-7, HOOK-10: a `session-ended` hook is stopped at the bound the end has, and not at the
/// thirty seconds every other moment's default is, and a `session-started` hook is not held to the
/// end's. The regressions it rejects are the end using the turn's default, which holds a person
/// who is leaving for half a minute, and the start using the end's, which cuts a service short while
/// it is still starting.
#[test]
fn a_session_end_hook_is_stopped_at_the_bound_the_end_has() {
    let scratch = Scratch::new("session-end-bound");
    let linger = script(&scratch.path, "linger", "#!/bin/sh\nsleep 30\n");
    let pause = script(
        &scratch.path,
        "pause",
        "#!/bin/sh\nsleep 1\ntouch started-fully\n",
    );
    let home = a_home_declaring(
        &scratch.path,
        &format!(
            r#"{{"on": "session-ended", "run": [{:?}]}},
               {{"on": "session-started", "run": [{:?}]}}"#,
            linger.to_str().expect("a path"),
            pause.to_str().expect("a path")
        ),
    );
    let mut moments = hooks::SessionMoments::read(Some(&home), &scratch.path)
        .ending_within(Duration::from_millis(200));

    assert!(opened(&mut moments).is_empty());
    assert!(
        scratch.path.join("started-fully").exists(),
        "the start was held to the end's bound"
    );

    let began = Instant::now();
    let at_end = closed(&mut moments);

    assert_eq!(at_end.len(), 1, "{at_end:?}");
    assert!(at_end[0].contains("session-ended"), "{at_end:?}");
    assert!(
        began.elapsed() < Duration::from_secs(20),
        "the end was held to the turn's bound"
    );
}

/// HOOK-7, HOOK-10: a `session-ended` hook that states a `timeout` keeps it, longer than the end's
/// default included. The regression it rejects is the end's bound overriding what the person wrote.
#[test]
fn a_session_end_hook_that_states_a_timeout_keeps_it() {
    let scratch = Scratch::new("session-end-timeout");
    let pause = script(
        &scratch.path,
        "pause",
        "#!/bin/sh\nsleep 1\ntouch finished\n",
    );
    let home = a_home_declaring(
        &scratch.path,
        &format!(
            r#"{{"on": "session-ended", "run": [{:?}], "timeout": 30}}"#,
            pause.to_str().expect("a path")
        ),
    );
    let mut moments = hooks::SessionMoments::read(Some(&home), &scratch.path)
        .ending_within(Duration::from_millis(200));
    opened(&mut moments);

    assert!(closed(&mut moments).is_empty());

    assert!(scratch.path.join("finished").exists());
}

/// HOOK-10: an interface is told whether a `session-started` hook will run, so it can draw what the
/// person is waiting on before the hook holds the first prompt back. Not for a session with no such
/// hook, which would be a frame drawn for nothing, and not once it has fired.
#[test]
fn an_interface_is_told_whether_a_start_hook_will_run() {
    let scratch = Scratch::new("session-will-start");
    let note = script(&scratch.path, "note", "#!/bin/sh\ntrue\n");
    let note = note.to_str().expect("a path");
    let with = a_home_declaring(
        &scratch.path.join("with"),
        &format!(r#"{{"on": "session-started", "run": [{note:?}]}}"#),
    );
    let without = a_home_declaring(
        &scratch.path.join("without"),
        &format!(r#"{{"on": "session-ended", "run": [{note:?}]}}"#),
    );

    let mut declared = hooks::SessionMoments::read(Some(&with), &scratch.path);
    assert!(declared.will_start_a_hook());
    opened(&mut declared);
    assert!(
        !declared.will_start_a_hook(),
        "it will not fire a second time"
    );

    let undeclared = hooks::SessionMoments::read(Some(&without), &scratch.path);
    assert!(!undeclared.will_start_a_hook());
}

/// A state directory declaring `file-changed` entries that each append a line to `ran-<name>` when
/// they fire, and a watched file for each, written as `a`. Answers the state directory and the
/// files.
fn watching_files(at: &Path, names: &[&str]) -> (PathBuf, Vec<PathBuf>) {
    let entries: Vec<String> = names
        .iter()
        .map(|name| {
            let run = script(
                at,
                &format!("run-{name}"),
                &format!("#!/bin/sh\ncat >> told-{name}.json\necho x >> ran-{name}\n"),
            );
            std::fs::write(at.join(name), "a").expect("a watched file");
            format!(
                r#"{{"on": "file-changed", "path": {name:?}, "run": [{:?}]}}"#,
                run.to_str().expect("a path")
            )
        })
        .collect();
    let home = a_home_declaring(at, &entries.join(", "));
    (home, names.iter().map(|name| at.join(name)).collect())
}

/// How many times the entry for `name` ran.
fn runs(at: &Path, name: &str) -> usize {
    std::fs::read_to_string(at.join(format!("ran-{name}"))).map_or(0, |text| text.lines().count())
}

fn polled(watched: &mut hooks::FileChanged, now: std::time::Instant) -> Vec<String> {
    let _held = starting();
    watched.poll(now)
}

/// HOOK-2: several changes seen in one window run the entry once, and a file that did not change
/// runs nothing. The regressions it rejects are a run for each change, which a save that writes
/// twice turns into two builds, and a run for each look.
#[test]
fn a_changed_file_runs_the_hook_once_for_the_changes_one_window_held() {
    let scratch = Scratch::new("file-changed-once");
    let (home, files) = watching_files(&scratch.path, &["moved", "still"]);
    let began = std::time::Instant::now();
    let mut watched = hooks::FileChanged::read(Some(&home), &scratch.path, began);
    let look = hooks::BETWEEN_LOOKS;

    for step in 1..=3 {
        std::fs::write(&files[0], "b".repeat(step + 1)).expect("change it");
    }
    assert!(polled(&mut watched, began + look).is_empty());
    assert_eq!(runs(&scratch.path, "moved"), 1);
    assert_eq!(runs(&scratch.path, "still"), 0, "nothing changed");

    polled(&mut watched, began + look * 2);
    assert_eq!(
        runs(&scratch.path, "moved"),
        1,
        "the next look saw no change"
    );
}

/// HOOK-2: a file is looked at no oftener than every five seconds, so a change made before the
/// first look is due runs nothing yet. The regression it rejects is a look at every poll.
#[test]
fn a_file_is_looked_at_no_oftener_than_the_interval() {
    let scratch = Scratch::new("file-changed-interval");
    let (home, files) = watching_files(&scratch.path, &["moved"]);
    let began = std::time::Instant::now();
    let mut watched = hooks::FileChanged::read(Some(&home), &scratch.path, began);

    std::fs::write(&files[0], "changed").expect("change it");
    polled(
        &mut watched,
        began + hooks::BETWEEN_LOOKS - Duration::from_millis(1),
    );
    assert_eq!(runs(&scratch.path, "moved"), 0);

    polled(&mut watched, began + hooks::BETWEEN_LOOKS);
    assert_eq!(runs(&scratch.path, "moved"), 1);
}

/// HOOK-2: a file that appears or is deleted is a change, as one that is written to is.
#[test]
fn a_file_that_appears_or_goes_is_a_change() {
    let scratch = Scratch::new("file-changed-appears");
    let (home, files) = watching_files(&scratch.path, &["moved"]);
    let began = std::time::Instant::now();
    let mut watched = hooks::FileChanged::read(Some(&home), &scratch.path, began);
    let look = hooks::BETWEEN_LOOKS;

    std::fs::remove_file(&files[0]).expect("delete it");
    polled(&mut watched, began + look);
    assert_eq!(runs(&scratch.path, "moved"), 1, "deleted");

    std::fs::write(&files[0], "back").expect("create it");
    polled(&mut watched, began + look * 3);
    assert_eq!(runs(&scratch.path, "moved"), 2, "created");
}

/// HOOK-5: the hook is told the moment and nothing else, though the entry names a path. The
/// regression it rejects is the path, or anything the filesystem produced, on its standard input.
#[test]
fn a_file_changed_hook_is_told_the_moment_and_not_the_path() {
    let scratch = Scratch::new("file-changed-told");
    let (home, files) = watching_files(&scratch.path, &["moved"]);
    let began = std::time::Instant::now();
    let mut watched = hooks::FileChanged::read(Some(&home), &scratch.path, began);

    std::fs::write(&files[0], "changed").expect("change it");
    polled(&mut watched, began + hooks::BETWEEN_LOOKS);

    let told = std::fs::read_to_string(scratch.path.join("told-moved.json")).expect("told");
    assert_eq!(told, "{\"event\":\"file-changed\"}\n");
}

/// HOOK-2: an entry runs at most once in the floor after its last run, and the change seen in the
/// meantime runs it when the floor is over. The regression it rejects is no floor, where a command
/// that writes the file it watches runs at every look.
#[test]
fn a_hook_that_ran_lately_waits_out_the_floor_before_it_runs_again() {
    let scratch = Scratch::new("file-changed-floor");
    let (home, files) = watching_files(&scratch.path, &["moved"]);
    let began = std::time::Instant::now();
    let mut watched = hooks::FileChanged::read(Some(&home), &scratch.path, began);
    let look = hooks::BETWEEN_LOOKS;

    std::fs::write(&files[0], "one").expect("change it");
    polled(&mut watched, began + look);
    std::fs::write(&files[0], "second").expect("change it again");
    polled(&mut watched, began + look * 2);
    assert_eq!(runs(&scratch.path, "moved"), 1, "within the floor");

    polled(&mut watched, began + look * 2 + hooks::BETWEEN_RUNS);
    assert_eq!(
        runs(&scratch.path, "moved"),
        2,
        "the change was kept, not lost"
    );
}

/// HOOK-2: a session keeps eight entries and no more. The regression it rejects is every entry
/// kept, which is a file of paths looked at forever.
#[test]
fn a_session_keeps_no_more_than_eight_file_entries() {
    let scratch = Scratch::new("file-changed-bound");
    let names: Vec<String> = (0..9).map(|n| format!("f{n}")).collect();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    let (home, files) = watching_files(&scratch.path, &names);
    let began = std::time::Instant::now();
    let mut watched = hooks::FileChanged::read(Some(&home), &scratch.path, began);

    for file in &files {
        std::fs::write(file, "changed").expect("change it");
    }
    polled(&mut watched, began + hooks::BETWEEN_LOOKS);

    let ran: usize = names.iter().map(|name| runs(&scratch.path, name)).sum();
    assert_eq!(ran, hooks::MAX_WATCHED);
    assert_eq!(runs(&scratch.path, "f8"), 0, "the ninth is not kept");
}

/// HOOK-2: entries for the other moments are not looked at.
#[test]
fn an_entry_for_another_moment_watches_no_file() {
    let scratch = Scratch::new("file-changed-other");
    let home = a_home_declaring(
        &scratch.path,
        r#"{"on": "turn-finished", "path": "x", "run": ["true"]}"#,
    );

    let watched = hooks::FileChanged::read(Some(&home), &scratch.path, std::time::Instant::now());

    assert!(watched.is_empty());
}

/// HOOK-2: a tool named on a `file-changed` entry fires it for nothing, so the watch keeps no file
/// for it. The regression it rejects is a filter on the moment alone, which watches and runs an
/// entry the editor reports as never firing.
#[test]
fn a_tool_named_on_a_file_changed_entry_watches_no_file() {
    let scratch = Scratch::new("file-changed-tool");
    std::fs::write(scratch.path.join("moved"), "a").expect("a watched file");
    let home = a_home_declaring(
        &scratch.path,
        r#"{"on": "file-changed", "path": "moved", "tool": "edit", "run": ["true"]}"#,
    );

    let watched = hooks::FileChanged::read(Some(&home), &scratch.path, std::time::Instant::now());

    assert!(watched.is_empty());
}

/// HOOK-7: a hook that could not start is said, naming the moment and the program, and the watch
/// goes on.
#[test]
fn a_file_changed_hook_that_could_not_start_is_said() {
    let scratch = Scratch::new("file-changed-trouble");
    std::fs::write(scratch.path.join("moved"), "a").expect("a watched file");
    let home = a_home_declaring(
        &scratch.path,
        r#"{"on": "file-changed", "path": "moved", "run": ["/nonexistent/notify"]}"#,
    );
    let began = std::time::Instant::now();
    let mut watched = hooks::FileChanged::read(Some(&home), &scratch.path, began);

    std::fs::write(scratch.path.join("moved"), "changed").expect("change it");
    let said = polled(&mut watched, began + hooks::BETWEEN_LOOKS);

    assert_eq!(said.len(), 1, "{said:?}");
    assert!(said[0].contains("file-changed"), "{said:?}");
    assert!(said[0].contains("/nonexistent/notify"), "{said:?}");
}

/// HOOK-7, HOOK-9: an interface looking on its own thread is told what a hook said, without a turn
/// to carry it. The regression it rejects is a thread that runs the hook and drops what it said.
#[test]
fn a_thread_looking_for_an_interface_hands_back_what_a_hook_said() {
    let scratch = Scratch::new("file-changed-thread");
    std::fs::write(scratch.path.join("moved"), "a").expect("a watched file");
    let home = a_home_declaring(
        &scratch.path,
        r#"{"on": "file-changed", "path": "moved", "run": ["/nonexistent/notify"]}"#,
    );
    let watched = hooks::FileChanged::read(Some(&home), &scratch.path, std::time::Instant::now())
        .looking_every(Duration::from_millis(20));
    let watching = hooks::Watching::begin(watched).expect("one entry is kept");

    std::fs::write(scratch.path.join("moved"), "changed").expect("change it");
    let deadline = std::time::Instant::now() + Duration::from_secs(20);
    let mut said = Vec::new();
    while said.is_empty() && std::time::Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(50));
        said = watching.said();
    }

    assert_eq!(said.len(), 1, "{said:?}");
    assert!(said[0].contains("/nonexistent/notify"), "{said:?}");
}

/// HOOK-2: nothing kept is nothing to look on a thread.
#[test]
fn no_thread_looks_where_no_entry_is_kept() {
    let scratch = Scratch::new("file-changed-no-thread");
    let watched = hooks::FileChanged::read(None, &scratch.path, std::time::Instant::now());

    assert!(hooks::Watching::begin(watched).is_none());
}

/// A state directory declaring one `file-changed` entry for `moved`, whose program cannot start,
/// and the entries read from it looking every 20 milliseconds.
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn a_failing_entry_looked_at_quickly(scratch: &Scratch) -> hooks::FileChanged {
    std::fs::write(scratch.path.join("moved"), "a").expect("a watched file");
    let home = a_home_declaring(
        &scratch.path,
        r#"{"on": "file-changed", "path": "moved", "run": ["/nonexistent/notify"]}"#,
    );
    hooks::FileChanged::read(Some(&home), &scratch.path, std::time::Instant::now())
        .looking_every(Duration::from_millis(20))
}

/// HOOK-2: no entry kept is no thread, and no sink to call.
#[test]
fn no_collector_begins_where_no_entry_is_kept() {
    let scratch = Scratch::new("looking-none");
    let watched = hooks::FileChanged::read(None, &scratch.path, std::time::Instant::now());

    assert!(hooks::Looking::begin(watched, |_| {}).is_none());
}

/// HOOK-7: what a hook said reaches the sink while the looks go on, and the sink is never called
/// with nothing. The regressions it rejects are a collector that drops what the hooks said, one
/// that holds it until the looks stop, and one that calls the sink at every pass.
#[test]
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn the_collector_hands_what_a_hook_said_to_the_sink_and_never_an_empty_list() {
    let scratch = Scratch::new("looking-hands");
    let watched = a_failing_entry_looked_at_quickly(&scratch);
    let heard = std::sync::Arc::new(std::sync::Mutex::new(Vec::<Vec<String>>::new()));
    let kept = std::sync::Arc::clone(&heard);
    let looking = hooks::Looking::begin(watched, move |said| kept.lock().unwrap().push(said))
        .expect("one entry is kept");

    std::fs::write(scratch.path.join("moved"), "changed").expect("change it");
    let deadline = std::time::Instant::now() + Duration::from_secs(20);
    while heard.lock().unwrap().is_empty() && std::time::Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(20));
    }
    drop(looking);

    let heard = heard.lock().unwrap();
    assert_eq!(heard.len(), 1, "{heard:?}");
    assert_eq!(heard[0].len(), 1, "{heard:?}");
    assert!(heard[0][0].contains("/nonexistent/notify"), "{heard:?}");
}

/// HOOK-7: dropping it waits for the collecting thread, so the sink is not called once the drop has
/// returned. The regression it rejects is a drop that sets the stop and leaves the thread running.
#[test]
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn the_collector_has_ended_when_it_is_dropped() {
    let scratch = Scratch::new("looking-ends");
    let watched = a_failing_entry_looked_at_quickly(&scratch);
    let sink_lives = std::sync::Arc::new(());
    let held = std::sync::Arc::clone(&sink_lives);
    let looking = hooks::Looking::begin(watched, move |_| {
        let _ = &held;
    })
    .expect("one entry is kept");
    assert_eq!(
        std::sync::Arc::strong_count(&sink_lives),
        2,
        "the thread holds the sink while it looks"
    );

    drop(looking);

    assert_eq!(
        std::sync::Arc::strong_count(&sink_lives),
        1,
        "the thread was still running when the drop returned"
    );
}
