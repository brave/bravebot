//! This module reads and writes the setup program's command line, which Chromium's updater and the
//! Apps list write as well as a person.
//!
//! | | |
//! | --- | --- |
//! | none | It installs for the current user and starts the app. |
//! | `--system-level` | It installs or uninstalls for every user of the machine, which needs an administrator, and does not start the app. |
//! | `--uninstall` | It uninstalls instead, and leaves the app's data where it is. |
//! | `--silent` | It shows nothing and starts nothing, which is how the updater runs it. |
//!
//! Chromium's updater may add `--installerdata=<file>`, which nothing here reads. The setup program
//! adds `--run-as-admin` when it starts itself again as an administrator, as setup.rs says.

use crate::Error;
use std::ffi::OsString;

const RUN_AS_ADMIN: &str = "--run-as-admin";

#[derive(Debug, Default, PartialEq, Eq)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "each flag is a separate command-line switch"
)]
pub struct Options {
    pub system_level: bool,
    pub uninstall: bool,
    pub silent: bool,
    /// A setup program that is not an administrator sets this when it starts this one as an
    /// administrator, so that this one does not try that again.
    pub run_as_admin: bool,
}

impl Options {
    pub fn parse(arguments: impl IntoIterator<Item = OsString>) -> Result<Self, Error> {
        let mut result = Self::default();
        for argument in arguments {
            let argument = argument.to_string_lossy().into_owned();
            match argument.as_str() {
                "--system-level" => result.system_level = true,
                "--uninstall" => result.uninstall = true,
                "--silent" => result.silent = true,
                RUN_AS_ADMIN => result.run_as_admin = true,
                _ if argument.starts_with("--installerdata=") => {}
                _ => {
                    return Err(Error::new(format!(
                        "unknown argument {argument:?}: the setup program takes --system-level, --uninstall and --silent"
                    )));
                }
            }
        }
        Ok(result)
    }

    /// Returns the arguments that make this program do what these options say as an administrator.
    pub fn elevated(&self) -> Vec<String> {
        Self {
            run_as_admin: true,
            ..*self
        }
        .arguments()
    }

    /// Returns the arguments the Apps list runs the installed setup program with to uninstall.
    pub fn uninstall(system_level: bool, silent: bool) -> Vec<String> {
        Self {
            system_level,
            uninstall: true,
            silent,
            ..Self::default()
        }
        .arguments()
    }

    fn arguments(&self) -> Vec<String> {
        let flags = [
            (self.system_level, "--system-level"),
            (self.uninstall, "--uninstall"),
            (self.silent, "--silent"),
            (self.run_as_admin, RUN_AS_ADMIN),
        ];
        flags
            .iter()
            .filter(|(set, _)| *set)
            .map(|(_, flag)| flag.to_string())
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn installs_for_the_user_by_default() {
        assert_eq!(Options::default(), parse(&[]).unwrap());
    }

    #[test]
    fn reads_every_switch_and_ignores_the_updaters_installer_data() {
        let expected = Options {
            system_level: true,
            uninstall: true,
            silent: true,
            run_as_admin: true,
        };
        assert_eq!(
            expected,
            parse(&[
                "--system-level",
                "--uninstall",
                "--silent",
                "--installerdata=C:\\x",
                "--run-as-admin",
            ])
            .unwrap()
        );
    }

    #[test]
    fn refuses_what_it_does_not_know() {
        for argument in ["--system", "/S", "install", "--wait-for=x"] {
            assert!(parse(&[argument]).is_err(), "{argument}");
        }
    }

    #[test]
    fn relaunches_elevated_with_the_same_switches_and_says_so() {
        let options = parse(&["--system-level", "--uninstall", "--silent"]).unwrap();
        assert_eq!(
            vec![
                "--system-level",
                "--uninstall",
                "--silent",
                "--run-as-admin"
            ],
            options.elevated()
        );
    }

    #[test]
    fn writes_the_uninstall_command_lines() {
        assert_eq!(vec!["--uninstall"], Options::uninstall(false, false));
        assert_eq!(
            vec!["--system-level", "--uninstall", "--silent"],
            Options::uninstall(true, true)
        );
    }

    fn parse(arguments: &[&str]) -> Result<Options, Error> {
        Options::parse(arguments.iter().map(OsString::from))
    }
}
