//! `--agents <json-or-path>`: definitions for one invocation
//! ([CLI-50](../../../docs/specs/cli.md#CLI-50),
//! [ADDRESS-16](../../../docs/specs/addressing-a-definition.md#ADDRESS-16)).
//!
//! The value is the person's own command line, read once before anything starts. It is checked
//! here, carried to discovery on the workspace, and written nowhere.

use bravebot_agent::Workspace;
use bravebot_i18n::t;
use std::path::PathBuf;
use std::sync::OnceLock;

pub(crate) const AGENTS: &str = "--agents";

/// The entries a command line gave, and the file it named where it named one.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Given {
    pub(crate) text: String,
    pub(crate) file: Option<PathBuf>,
}

static GIVEN: OnceLock<Given> = OnceLock::new();

/// Take `--agents <value>` out of the arguments, answering with the last value given.
pub(crate) fn take(args: &mut Vec<String>) -> Result<Option<String>, String> {
    let taken = crate::flags::take_valued(args, &[AGENTS], |_, word| match word {
        Some(value) if crate::flags::is_a_value(value) => Ok(value.to_string()),
        _ => Err(t!(cli_agents_needs_a_value).to_string()),
    })?;
    Ok(taken.into_iter().last())
}

/// Whether the value is the definitions themselves rather than the path of a file holding them.
pub(crate) fn is_inline(value: &str) -> bool {
    value.trim_start().starts_with(['{', '['])
}

/// The entries the value gives, read from the file it names where it is not the entries
/// themselves, and every one of them checked.
///
/// A file is the person's own only where no stage can rewrite it before the next launch that names
/// it. One the platform cannot hold back inside a directory a stage may write is refused, as
/// `--settings` stops granting from such a file.
pub(crate) fn read(value: &str) -> Result<Given, String> {
    let roots = bravebot_config::writable_roots(std::env::current_dir().ok().as_deref());
    read_on(value, &roots, bravebot_sandbox::holds_one_file_back())
}

/// [`read`] with the directories a stage may write and the platform's answer given, so a test
/// states them on any host.
fn read_on(value: &str, roots: &[PathBuf], can_hold_one_file_back: bool) -> Result<Given, String> {
    let (text, file) = if is_inline(value) {
        (value.to_string(), None)
    } else {
        let path = PathBuf::from(value);
        let unreadable = |problem: String| {
            t!(
                cli_agents_unreadable,
                path = crate::progress::printable_path(&path),
                problem = problem
            )
        };
        // Asked first, so that a pipe or a device is refused rather than waited on.
        let metadata = std::fs::metadata(&path).map_err(|err| unreadable(err.to_string()))?;
        if !metadata.is_file() {
            return Err(t!(
                cli_agents_not_a_file,
                path = crate::progress::printable_path(&path)
            ));
        }
        if bravebot_config::named_file_withheld(&path, roots, can_hold_one_file_back) {
            return Err(t!(
                cli_agents_file_writable,
                path = crate::progress::printable_path(&path)
            ));
        }
        let text = std::fs::read_to_string(&path).map_err(|err| unreadable(err.to_string()))?;
        (text, Some(path))
    };
    bravebot_agent::agents::check_given(&text)?;
    Ok(Given { text, file })
}

/// Hold the entries for the workspaces this process builds.
pub(crate) fn settle(given: Given) {
    GIVEN.get_or_init(|| given);
}

/// Whether the command line gave any.
pub(crate) fn given() -> bool {
    GIVEN.get().is_some()
}

/// The workspace with the entries the command line gave, where it gave any.
pub(crate) fn carried_by(workspace: Workspace) -> Workspace {
    match GIVEN.get() {
        Some(given) => workspace.with_given_definitions(&given.text, given.file.as_deref()),
        None => workspace,
    }
}

/// Why `--agents` cannot go with the command line's first argument, or `None` where it can, as
/// `--agent` cannot.
pub(crate) fn without_definitions(first: Option<&str>) -> Option<String> {
    crate::flags::starts_neither_a_session_nor_a_task(first?)
        .map(|command| t!(cli_agents_not_for_a_command, command = command))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(words: &[&str]) -> Vec<String> {
        words.iter().map(|word| (*word).to_string()).collect()
    }

    /// A flag or value left on the line would be dispatched on or read as the task, and the last
    /// value winning lets a later `--agents` override an earlier one.
    #[test]
    fn the_flag_is_taken_out_and_the_last_value_is_used() {
        let mut line = args(&["-p", "--agents", "first.json", "task", "--agents", "{}"]);
        assert_eq!(take(&mut line), Ok(Some("{}".to_string())));
        assert_eq!(line, args(&["-p", "task"]));
    }

    /// A script whose variable expanded to nothing is not run without its definitions.
    #[test]
    fn a_flag_with_no_value_is_refused() {
        for line in [
            &["--agents"][..],
            &["--agents", " "][..],
            &["--agents", "--json"][..],
        ] {
            assert_eq!(
                take(&mut args(line)),
                Err(t!(cli_agents_needs_a_value).to_string()),
                "{line:?}"
            );
        }
    }

    const ONE: &str = r#"{"reviewer": {"description": "Reviews.", "kind": "reader"}}"#;

    /// The entries themselves name no file; a path is read and remembered, so that it can be held.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_value_is_the_entries_or_the_file_holding_them() {
        assert_eq!(
            read(ONE),
            Ok(Given {
                text: ONE.to_string(),
                file: None
            })
        );

        let directory = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/test-scratch/given-agents");
        std::fs::create_dir_all(&directory).expect("a scratch directory");
        let path = directory.join("agents.json");
        std::fs::write(&path, ONE).expect("the file is written");
        assert_eq!(
            read_on(path.to_str().expect("a path in text"), &[], false),
            Ok(Given {
                text: ONE.to_string(),
                file: Some(path.clone())
            })
        );
    }

    /// A file a stage could rewrite before the next launch is not read as the person's own. Where
    /// the platform holds the one file back it is, as are entries on the line itself anywhere.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_file_a_stage_could_rewrite_is_refused() {
        let directory = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/test-scratch/writable-agents");
        std::fs::create_dir_all(&directory).expect("a scratch directory");
        let path = directory.join("agents.json");
        std::fs::write(&path, ONE).expect("the file is written");
        let value = path.to_str().expect("a path in text");
        let roots = [directory.clone()];

        assert_eq!(
            read_on(value, &roots, false),
            Err(t!(cli_agents_file_writable, path = value.to_string()))
        );
        assert!(read_on(value, &roots, true).is_ok());
        assert!(read_on(ONE, &roots, false).is_ok());
    }

    /// A value that cannot be used ends the run, whether it is a file that is not there, a
    /// directory or a bad entry.
    #[test]
    fn a_value_that_cannot_be_used_is_refused() {
        let here = env!("CARGO_MANIFEST_DIR");
        assert_eq!(
            read(here),
            Err(t!(cli_agents_not_a_file, path = here.to_string()))
        );
        assert!(read(&format!("{here}/no-such-file.json")).is_err());
        assert_eq!(read("[]"), Err(t!(agents_given_not_an_object).to_string()));
        assert!(read(r#"{"reviewer": {"kind": "reader"}}"#).is_err());
    }

    /// The commands `--agent` is refused beside refuse this flag too.
    #[test]
    fn the_flag_is_refused_beside_a_command_that_starts_no_session() {
        for command in ["doctor", "acp", "schedule", "completion"] {
            assert!(without_definitions(Some(command)).is_some(), "{command}");
        }
        assert_eq!(without_definitions(Some("-p")), None);
        assert_eq!(without_definitions(None), None);
    }
}
