//! The workspace, trust map, rules and definition a run starts with.

use crate::exit::{Ending, fail};
use bravebot_agent::Workspace;
use bravebot_agent::standing_definition;
use bravebot_config::{Config, Managed};
use bravebot_core::event::RecordingSink;
use bravebot_i18n::t;
use std::path::Path;
use std::process::ExitCode;

/// The workspace is the current directory: file arguments resolve relative to it, and
/// confinement keeps reads inside it.
///
/// The search caps come in from the settings here rather than being read inside the workspace,
/// because a workspace is built by every test in the tree and one that read the settings would
/// answer differently on a machine whose owner had configured them.
///
/// Whether the file tools are held to that directory comes in the same way and from the same place
/// (PERM-16). The managed file is read beside the settings layers, being another layer and one that
/// may ask for this: the strictest thing any of them said is what holds (PERM-18).
pub(crate) fn current_workspace(
    settings: &bravebot_config::Settings,
    managed: &Managed,
) -> Result<Workspace, String> {
    let caps = settings.search();
    let inside = settings
        .narrowing()
        .strictest(managed.narrowing())
        .keeps_reads_in_the_workspace();
    std::env::current_dir()
        .map_err(|e| e.to_string())
        .and_then(|dir| Workspace::new(dir).map_err(|e| e.to_string()))
        .map(|workspace| workspace.with_search_caps(caps.files, caps.time))
        .map(|workspace| workspace.with_reads_kept_inside(inside))
        .map(|workspace| {
            workspace.with_references(settings.references(), settings.references_unread())
        })
        .map(|workspace| {
            workspace.with_shared_skills(
                settings.shared_skill_setting(),
                bravebot_agent::home::directory().as_deref(),
            )
        })
        .map(|workspace| workspace.with_named_settings_file(settings.named_settings_file()))
        .map(crate::given_agents::carried_by)
}

/// [`current_workspace`] for a session or a run that may start a stage: every directory recorded
/// from here on is appended to the record of directories a stage may write
/// ([`bravebot_agent::stage_record::follow`], SANDBOX-30).
///
/// The sink is switched on before the workspace is built, since building it records the directory
/// the session is in. A command that opens no session builds its workspace with
/// [`current_workspace`] and appends nothing, so `bravebot doctor` leaves the state directory as it
/// found it.
pub(crate) fn session_workspace(
    settings: &bravebot_config::Settings,
    managed: &Managed,
) -> Result<Workspace, String> {
    bravebot_agent::stage_record::follow();
    current_workspace(settings, managed)
}

/// The exit for a workspace that could not be opened, with the problem drawn: it can name a
/// directory a checkout chose (LAYER-3).
pub(crate) fn workspace_problem(problem: &str) -> ExitCode {
    fail(
        Ending::Failed,
        crate::progress::printable_lines(&t!(cli_workspace_problem, problem = problem)),
    )
}

/// The directory this run writes what is not part of the project into, made and reachable.
///
/// Nothing on a machine that cannot give it one, which is not a reason to refuse to run: a full or
/// read-only temporary directory leaves a turn with nowhere to put an intermediate file and nothing
/// else. On stderr, beside every other line this run has to say about itself, because a turn told
/// there is nowhere to write leaves nothing else to read it off.
///
/// The problem is printed as it stands, without [`crate::progress::printable_lines`] (LAYER-3).
/// `SessionScratch::create` fails only with an `io::Error` that the operating system made, and
/// that error's text is the system's own words and an error number. It holds no path, no
/// environment value and nothing a checkout or a model chose, so there is no control character in
/// it to draw. A test in `bravebot-agent` pins that the error names neither the directory it was
/// asked to make nor anything else beyond the system's text.
pub(crate) fn scratch_for_this_run(
    workspace: &mut Workspace,
) -> Option<bravebot_agent::SessionScratch> {
    let scratch = match bravebot_agent::SessionScratch::create() {
        Ok(scratch) => Some(scratch),
        Err(problem) => {
            eprintln!(
                "{}",
                t!(
                    cli_notice,
                    notice = t!(session_scratch_unavailable, problem = problem.to_string())
                )
            );
            None
        }
    };
    workspace.open_scratch(
        scratch
            .as_ref()
            .and_then(bravebot_agent::SessionScratch::directory),
    );
    bravebot_session::sessions::sweep_unlisted_checkouts(workspace);
    scratch
}

/// The trust map a one-shot run opens with (TRUST-23, TRUST-26).
///
/// What a yes to the startup question writes where the person typed `--trust-workspace`, or where
/// they kept an answer that settles a session here (TRUST-23): one about this directory or the
/// root of the git worktree around it. Both are their own gesture, so neither is a guess made in
/// their name (CLI-1). Anything else is the empty map. Nothing is written, and a kept answer is
/// said on stderr, since a run nobody watches is where it would otherwise go unnoticed.
pub(crate) fn unattended_trust(root: &Path, flagged: bool) -> bravebot_core::TrustStore {
    let (trust, notice) = unattended_trust_with(
        bravebot_agent::home::directory().as_deref(),
        bravebot_agent::home::profile().as_deref(),
        root,
        flagged,
    );
    if let Some(notice) = notice {
        crate::finish::say_notices(&mut std::io::stderr().lock(), &[notice]);
    }
    trust
}

/// [`unattended_trust`] with the state directory and the home given, and the notice returned.
pub(crate) fn unattended_trust_with(
    home: Option<&Path>,
    profile: Option<&Path>,
    root: &Path,
    flagged: bool,
) -> (bravebot_core::TrustStore, Option<String>) {
    if flagged {
        return (
            bravebot_tui::trust_prompt::trusting_the_workspace(root),
            None,
        );
    }
    match bravebot_agent::trusted::honoured(home, profile, root) {
        Some(bravebot_agent::trusted::Honoured { store, kept }) => (
            bravebot_tui::trust_prompt::trusting_as_kept(root, &kept),
            Some(t!(
                cli_trusting_kept,
                directory = kept.root.display().to_string(),
                when = bravebot_session::sessions::how_long_ago(kept.at),
                path = store.path().display().to_string()
            )),
        ),
        None => (bravebot_agent::workspace::trust_store(root), None),
    }
}

/// What opening the directories the command line named leaves the run with.
#[derive(Debug)]
pub(crate) struct Opened {
    /// What the person is to be told about the ones that opened: a directory holding the working
    /// directory leaves no delegate a checkout (CHECKOUT-7), and a run is where nobody is watching
    /// to find that out.
    pub(crate) notices: Vec<String>,
    /// Each directory as the workspace opened it, in the order the command line named them: the
    /// canonical path, which is what a rule about it is recorded under (TRUST-9).
    pub(crate) directories: Vec<std::path::PathBuf>,
}

/// Open every directory the command line named, or say which one could not be opened.
///
/// Reachability only. Whether the run trusts what it opened is decided from the map the run
/// starts with, by [`trusting_the_added_directories`], once that map exists.
///
/// A relative name, such as `--add-dir ../notes`, is resolved against the working directory
/// first (CLI-11), through the one implementation `/cd` and `/add-dir` resolve a name against it
/// with (TRUST-9), so the two cannot come to resolve the same name apart.
///
/// `~` is left to the shell, which expands it before this ever sees the path: unlike a relative
/// name, an unexpanded `~` is read as an ordinary directory component rather than as the home
/// directory, since giving it a second, possibly different reading here is a second place for a
/// `~` the person types to resolve apart from the one the shell already gave it.
///
/// A path that is not absolute once resolved, does not exist, is not a directory, or lies inside
/// the working one is refused by the workspace, and the refusal names which.
pub(crate) fn open_directories(
    workspace: &mut Workspace,
    directories: &[String],
) -> Result<Opened, String> {
    let mut notices = Vec::new();
    let mut opened = Vec::new();
    for directory in directories {
        let named = bravebot_agent::workspace::named_directory(workspace.root(), directory)
            .map_err(|problem| {
                t!(
                    session_directory_not_added,
                    directory = directory,
                    problem = problem.for_a_person()
                )
            })?;
        let added = workspace.add_directory(&named).map_err(|problem| {
            t!(
                session_directory_not_added,
                directory = directory,
                problem = problem.for_a_person()
            )
        })?;
        if workspace.ends_checkouts(&added) {
            notices.push(t!(
                cli_directory_ends_checkouts,
                directory = added.display().to_string()
            ));
        }
        bravebot_config::add_writable_directory(added.clone());
        opened.push(added);
    }
    Ok(Opened {
        notices,
        directories: opened,
    })
}

/// The paths `--add-dir` names in `args`, read as the invocation reads them and left in place.
pub(crate) fn add_dir_values(args: &[String]) -> Vec<String> {
    args.windows(2)
        .filter(|pair| pair[0] == "--add-dir")
        .map(|pair| pair[1].trim())
        .filter(|path| !path.is_empty())
        .map(str::to_string)
        .collect()
}

/// [`count_written_roots`] for the names `--add-dir` gave, which skips every name that is a
/// network or device path other than this machine's own share, which [`open_directories`] opens as
/// the drive path it names, so it is counted under that path.
///
/// The text decides, before the name is joined to the working directory or resolved, because on
/// Windows `canonicalize` of `\\host\share` connects to the host it names, and this runs before
/// [`open_directories`] refuses the name (CLI-11, TRUST-18). The decision is the one
/// `existing_directory` applies, through
/// [`bravebot_agent::workspace::is_refused_as_a_typed_network_path`], so a name skipped here is
/// refused there, and a name counted here is one that is opened.
pub(crate) fn count_added_directories(names: &[String]) {
    count_written_roots(&startup_names(names), false);
}

/// The names the startup count looks at, in the spelling it looks at them: every name that is not
/// refused as a network or device path, and on Windows this machine's own share as the drive path it
/// names ([`bravebot_core::spelling::own_share_drive_path`]), which is the root [`open_directories`]
/// records and the one a settings file's withholding is compared with.
///
/// The conversion is Windows only. `//localhost/C$/work` is an absolute native path on another
/// host and `C:\work` a relative filename with a backslash in it, so there the name is counted as
/// it is, which is the directory [`open_directories`] opens.
fn startup_names(names: &[String]) -> Vec<String> {
    startup_names_on(names, cfg!(windows))
}

/// [`startup_names`] for a host that reads an own-share name as a drive path (`windows`) or not.
fn startup_names_on(names: &[String], windows: bool) -> Vec<String> {
    names
        .iter()
        .filter(|name| !bravebot_agent::workspace::is_refused_as_a_typed_network_path(name))
        .map(|name| match windows {
            true => {
                bravebot_core::spelling::own_share_drive_path(name).unwrap_or_else(|| name.clone())
            }
            false => name.clone(),
        })
        .collect()
}

/// Record the directories the command line names as ones a stage may write, before the settings
/// are layered: on a platform that cannot hold one file back, whether the file `--settings` named
/// may grant depends on them (#2599), and [`open_directories`] runs after the settings load.
///
/// `expand_home` is set for a `--sandbox-allow-write` path, which the sandbox reads `~/` in, and
/// not for `--add-dir`, which leaves `~` to the shell. A relative name is beneath the working
/// directory, and one that does not exist is skipped, since opening it fails the run anyway.
/// Nothing is opened or refused here.
pub(crate) fn count_written_roots(names: &[String], expand_home: bool) {
    let Ok(here) = std::env::current_dir() else {
        return;
    };
    for name in names {
        let typed = match name.strip_prefix("~/").filter(|_| expand_home) {
            Some(rest) => match bravebot_agent::home::profile() {
                Some(home) => home.join(rest),
                None => continue,
            },
            None => std::path::PathBuf::from(name),
        };
        let path = here.join(typed);
        if let Ok(canonical) = path.canonicalize() {
            bravebot_config::add_writable_directory(canonical);
        }
    }
}

/// `trust` with each directory the command line opened vouched for, where `trust` vouches for the
/// working directory (CLI-11, TRUST-26).
///
/// The rule `/add-dir` records in a session (TRUST-9), under the canonical path the directory was
/// opened at, so it covers that directory and what is beneath it and nothing beside or above it.
/// The person who trusted the directory the run works in, with `--trust-workspace`, a kept answer
/// or the session the run carries on, also named these directories on the same command line, which
/// is the gesture `/add-dir` is in a session whose map trusts its directory. A map that does not
/// trust the working directory is returned as it is: a rule trusting a directory beside it would
/// leave that directory more trusted than the tree the run works in.
///
/// Only `opened` is vouched for. A directory a settings file declares as a reference is opened the
/// same way and records no trust (REFER-3), so the directories the workspace holds are not read
/// here. Nothing is written to the store of kept answers.
pub(crate) fn trusting_the_added_directories(
    mut trust: bravebot_core::TrustStore,
    opened: &[std::path::PathBuf],
) -> bravebot_core::TrustStore {
    if trust.is_trusted(".") {
        for directory in opened {
            trust.trust(&bravebot_agent::workspace::key_of(directory));
        }
    }
    trust
}

/// The rules a one-shot run works under, which are the rules a session in `workspace` works under
/// (CLI-1).
///
/// All three lists are read from the same layers a session reads. An allow rule states what the
/// person wants done with an effect before it comes up, and that does not depend on whether
/// anybody is watching. An `allow` rule a checkout's file proposed is in force only where this
/// workspace's record already holds the person's grant of it (PERM-15): nobody is here to be asked
/// for one, so a rule nobody granted stays out of force, as it does in a session that declines.
///
/// `state` is the state directory the record of grants is kept in ([`bravebot_agent::home::directory`]),
/// taken as an argument so a test reads a record of its own; `None` reads no grant.
pub(crate) fn rules_for_a_one_shot_run(
    settings: &bravebot_config::Settings,
    state: Option<&Path>,
    profile: Option<&Path>,
    workspace: &Path,
) -> (
    bravebot_core::permissions::Permissions,
    Vec<bravebot_core::permissions::Rejected>,
) {
    let proposed = bravebot_agent::permissions::proposed(settings, profile);
    let granted: Vec<String> = state
        .map(|state| {
            bravebot_agent::granted::Store::new(state, workspace)
                .granted(&proposed)
                .into_iter()
                .map(|rule| rule.rule.clone())
                .collect()
        })
        .unwrap_or_default();
    bravebot_agent::permissions::with_granted(settings, &granted, profile, workspace)
}

/// The model the definition `--agent` named will ask for, where it names one the command line did
/// not outrank, matched as the run's first turn will match it.
///
/// Resolved with the trust a run hands its turn, which vouches for no directory, so a checkout's
/// definitions are counted but not read. The count goes into the refusal because a name missing
/// from an untrusted project and a name missing everywhere need different fixes.
pub(crate) fn definition_for_a_run(
    config: &Config,
    workspace: &Workspace,
    permissions: &bravebot_core::permissions::Permissions,
    name: &str,
    model_named: bool,
) -> Result<Option<String>, standing_definition::Unusable> {
    let trust = bravebot_agent::workspace::trust_store(workspace.root());
    let definitions = bravebot_agent::agents::resolved(
        workspace,
        bravebot_agent::home::directory().as_deref(),
        trust.clone(),
        permissions.clone(),
        &mut RecordingSink::new(),
    );
    if definitions
        .get(name)
        .is_none_or(|definition| !definition.startable_by_person())
    {
        let names = definitions.names_for_a_person().join(", ");
        return Err(standing_definition::Unusable::Missing(
            match bravebot_agent::agents::not_vouched_for(workspace, &trust) {
                0 => t!(cli_agent_no_such_definition, name = name, names = names),
                count => t!(
                    cli_agent_no_such_definition_unread,
                    name = name,
                    names = names,
                    count = count
                ),
            },
        ));
    }
    // Nothing asks for the definition's model when the command line named one, so its sign-in
    // does not matter.
    if model_named {
        return Ok(None);
    }
    standing_definition::definition_named(config, &definitions, name)
        .map(|addressed| addressed.model)
}

/// What to call the confinement that was achieved.
///
/// Named here rather than by `bravebot_sandbox`, whose Display is a diagnostic and whose whole
/// point is to hold no words meant for a person: it depends on nothing, and a catalog is a
/// dependency. So it reports which of the three it got and this says it in the reader's language.
pub(crate) fn confinement_name(level: bravebot_sandbox::policy::ConfinementLevel) -> String {
    use bravebot_sandbox::policy::ConfinementLevel;
    match level {
        ConfinementLevel::Kernel => t!(confinement_kernel),
        ConfinementLevel::Partial => t!(confinement_partial),
        ConfinementLevel::None => t!(confinement_none),
    }
    .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The directories a command line names are recorded as ones a stage may write, under the path
    /// they resolve to, and a name that does not exist is not. Rejects a count that records
    /// nothing, records the spelling instead of the resolved path, or records a missing directory.
    #[test]
    fn the_directories_a_command_line_names_are_counted_as_written_roots() {
        let base = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/test-scratch/workspace-written-roots");
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(base.join("real")).expect("create the scratch directory");
        let base = base.canonicalize().expect("canonical directory");
        let real = base.join("real");
        let spelled = base.join("real").join("..").join("real");
        let missing = base.join("missing");

        count_written_roots(
            &[spelled.display().to_string(), missing.display().to_string()],
            false,
        );
        let counted = bravebot_config::added_writable_directories();
        bravebot_config::close_writable_directory(&real);
        let _ = std::fs::remove_dir_all(&base);

        assert!(counted.contains(&real), "{counted:?}");
        assert!(!counted.contains(&spelled), "{counted:?}");
        assert!(!counted.contains(&missing), "{counted:?}");
    }

    /// CLI-11, TRUST-18: the startup count looks at a name `open_directories` will open, which
    /// includes this machine's own share and not a share on another host. The count and
    /// `existing_directory` take one decision, so a name opened is a name recorded as a written
    /// root before the settings load (#2599).
    ///
    /// On Windows the own share is counted as the drive path it names, which is the root it is
    /// recorded under once opened. On any other host the name is counted as it was typed, since the
    /// slash form is an absolute path there and the backslash form a relative filename, and the drive
    /// spelling would name another directory than the one `open_directories` opens.
    ///
    /// The names are those `count_added_directories` passes to the count, so a count that goes back
    /// to skipping every network path drops the own share here, and one that converts on every host
    /// changes the Unix names.
    #[test]
    fn the_startup_count_looks_at_this_machines_own_share_and_not_another_host() {
        let names: Vec<String> = [
            r"\\localhost\C$\work",
            "//localhost/C$/work",
            r"C:\work",
            r"\\attacker-host\share\x",
            r"\\.\pipe\x",
            "notes",
        ]
        .iter()
        .map(|name| name.to_string())
        .collect();
        assert_eq!(
            startup_names_on(&names, true),
            [r"C:\work", r"C:\work", r"C:\work", "notes"]
        );
        assert_eq!(
            startup_names_on(&names, false),
            [
                r"\\localhost\C$\work",
                "//localhost/C$/work",
                r"C:\work",
                "notes"
            ]
        );
        assert_eq!(
            startup_names(&names),
            startup_names_on(&names, cfg!(windows))
        );
    }

    /// CLI-11, TRUST-18: the spelling of a drive path on this machine's own administrative share,
    /// and none for a path that has no drive letter, such as one on another share. A checkout on a
    /// share canonicalizes to such a path, so the Windows registration test below has to choose its
    /// fixture by this answer and not slice a drive letter from whatever the path is.
    ///
    /// The failure this rejects: a drive letter sliced from a path that has none, which builds a name
    /// the recognizer does not accept and leaves the registration test checking nothing.
    #[test]
    fn the_own_share_spelling_of_a_path_needs_a_drive_letter() {
        assert_eq!(
            own_share_spelling(r"C:\a\b").as_deref(),
            Some(r"\\localhost\C$\a\b")
        );
        assert_eq!(
            own_share_spelling(r"d:\").as_deref(),
            Some(r"\\localhost\d$\")
        );
        for not_a_drive in [
            r"\\server\share\x",
            r"UNC\server\share",
            r"1:\a",
            r"C:a",
            r"C",
            "",
            "relative",
        ] {
            assert_eq!(own_share_spelling(not_a_drive), None, "{not_a_drive}");
        }
    }

    /// `drive_path` (`C:\a\b`) on this machine's own administrative share (`\\localhost\C$\a\b`), or
    /// `None` where it does not start with a drive letter, a colon and a separator.
    fn own_share_spelling(drive_path: &str) -> Option<String> {
        let letter = drive_path
            .chars()
            .next()
            .filter(char::is_ascii_alphabetic)?;
        let rest = drive_path
            .get(1..)?
            .strip_prefix(':')
            .filter(|rest| rest.starts_with('\\'))?;
        Some(format!(r"\\localhost\{letter}${rest}"))
    }

    /// CLI-11, TRUST-18: on Windows a name on this machine's own share is recorded as a written
    /// root under the drive path it names, before the settings load, so a `--settings` file inside
    /// it is compared with a root that holds it (#2599). Selected by the `names-windows` CI job.
    ///
    /// The fixture is a directory this run creates under the first parent whose canonical name has a
    /// drive letter: a checkout on a share has none to build the share spelling from, so the temp
    /// directory is the fallback, and the test stops with that said when neither has one. The name
    /// carries the process id and is made with `create_dir`, which fails on a name that exists, so a
    /// directory this run did not create is never reused or removed, and only the one it made is
    /// removed.
    ///
    /// The failure this rejects is the count skipping every network path, which leaves the own
    /// share to be opened without having been recorded.
    #[cfg(windows)]
    #[test]
    fn an_own_share_name_is_counted_as_the_drive_path_it_names() {
        let name = format!("bravebot-workspace-own-share-{}", std::process::id());
        let parents = [
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/test-scratch"),
            // The name carries the process id and is made with `create_dir`, which refuses a name
            // that exists, so a directory this run did not create is never reused.
            // nosemgrep: rust.lang.security.temp-dir.temp-dir
            std::env::temp_dir(),
        ];
        let mut created = None;
        for parent in &parents {
            let fixture = parent.join(&name);
            if std::fs::create_dir_all(parent).is_err() || std::fs::create_dir(&fixture).is_err() {
                continue;
            }
            let on_a_drive = fixture.canonicalize().ok().and_then(|base| {
                let text = base.display().to_string();
                // `\\?\C:\a\b` is `C:\a\b`, which this machine's own share spells
                // `\\localhost\C$\a\b`.
                let share = own_share_spelling(text.strip_prefix(r"\\?\").unwrap_or(&text))?;
                Some((base, share))
            });
            match on_a_drive {
                Some(found) => {
                    created = Some((fixture, found));
                    break;
                }
                None => {
                    let _ = std::fs::remove_dir(&fixture);
                }
            }
        }
        let Some((fixture, (base, share))) = created else {
            panic!("no scratch directory is on a drive: {parents:?}");
        };

        count_added_directories(&[share]);
        let counted = bravebot_config::added_writable_directories();
        bravebot_config::close_writable_directory(&base);
        let _ = std::fs::remove_dir(&fixture);

        assert!(counted.contains(&base), "{counted:?}");
    }

    /// CLI-11, TRUST-18: a name `--add-dir` gave that is a network or device path is not looked at
    /// before `open_directories` refuses it, since on Windows resolving `\\host\share` connects to
    /// the host. `//<path>` is an existing directory on a Unix host, so a count that resolved the
    /// name first would record it as a directory a stage may write. The same directory named
    /// plainly is counted, so the first is skipped for its spelling and not for another reason.
    ///
    /// The failure this rejects is the startup count taking `count_written_roots` for `--add-dir`
    /// names without the text check.
    #[cfg(unix)]
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_network_path_named_by_add_dir_is_not_resolved_by_the_startup_count() {
        let base = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/test-scratch/workspace-added-network");
        std::fs::remove_dir_all(&base).ok();
        std::fs::create_dir_all(base.join("real")).expect("create the scratch directory");
        let base = base.canonicalize().expect("canonical directory");
        let real = base.join("real");
        let doubled = format!("/{}", real.display());
        assert!(
            std::path::Path::new(&doubled).is_dir(),
            "the fixture must name a directory that exists on a Unix host"
        );

        count_added_directories(&[doubled, "//attacker-host/share/x".to_string()]);
        let after_the_network_name = bravebot_config::added_writable_directories();
        count_added_directories(&[real.display().to_string()]);
        let after_the_plain_name = bravebot_config::added_writable_directories();
        bravebot_config::close_writable_directory(&real);
        std::fs::remove_dir_all(&base).ok();

        assert!(
            !after_the_network_name.contains(&real),
            "a network path was resolved and counted: {after_the_network_name:?}"
        );
        assert!(
            after_the_plain_name.contains(&real),
            "the plain name was not counted: {after_the_plain_name:?}"
        );
    }

    /// `--add-dir` values are read from the line without taking them out of it, so the roots can
    /// be counted before the first settings load and the invocation still parses them.
    #[test]
    fn add_dir_values_are_read_from_the_line_and_left_in_it() {
        let line: Vec<String> = [
            "--add-dir",
            "/one",
            "do it",
            "--add-dir",
            " /two ",
            "--add-dir",
            "  ",
        ]
        .iter()
        .map(|word| word.to_string())
        .collect();
        assert_eq!(add_dir_values(&line), vec!["/one", "/two"]);
        assert_eq!(line.len(), 7);
    }
}
