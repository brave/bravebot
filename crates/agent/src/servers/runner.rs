//! Reading the package a package runner's command line installs (SERVERS-6).
//!
//! The words a person declared are read for the runner they start and for each package they name
//! that is not one exact version. The reading is made from those words and from nothing a server
//! said, so it holds no content and reads no label.

use std::path::Path;

/// A program that fetches what it runs as it starts, and what its words say of the version it runs
/// where they do not say it is one exact version.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Fetches {
    /// The runner, as the words it was invoked with.
    pub(super) runner: String,
    /// Each package the line installs that names no exact version, in the order the words name
    /// them, then the flag the words could not be read past.
    pub(super) unpinned: Vec<Unpinned>,
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Unpinned {
    /// The package, which names no exact version.
    Package(String),
    /// A flag this does not know, which may take the next word as its value, so which word is the
    /// package is not known.
    Unread(String),
}

/// Whether `argv` starts a runner that resolves a package when it runs (SERVERS-6).
///
/// Read off the words the person declared and nothing else, so it says what the line asks for and
/// cannot say what the runner will find.
pub(super) fn fetches(argv: &[String]) -> Option<Fetches> {
    let program = Path::new(argv.first()?).file_stem()?.to_str()?;
    let invocation = Invocation::of(program)?;
    let (runner, located, ecosystem) = match invocation.after_subcommand(&argv[1..]) {
        Ok(Some(located)) => (invocation.runner.to_string(), located, invocation.ecosystem),
        Ok(None) => return None,
        Err(flag) => {
            return Some(Fetches {
                runner: invocation.runner.to_string(),
                unpinned: vec![Unpinned::Unread(flag)],
            });
        }
    };
    let read = packages(located.rest, ecosystem, located.earlier);
    let unpinned = read
        .named
        .into_iter()
        .filter(|package| !ecosystem.pinned(package))
        .map(Unpinned::Package)
        .chain(read.unread.map(Unpinned::Unread))
        .collect();
    Some(Fetches { runner, unpinned })
}

/// The options a program takes before the word that names what it does, as they are written
/// (`-y`, `--yes`), split by whether the next word is their value.
#[derive(Debug, Clone, Copy)]
struct Globals {
    switches: &'static [&'static str],
    valued: &'static [&'static str],
}

/// How a program names a runner: the words after the program that name it, each with every
/// spelling the program accepts for it, and the options it takes in front of each word.
#[derive(Debug, Clone, Copy)]
struct Invocation {
    /// What the prompt calls the runner, whichever spelling was declared.
    runner: &'static str,
    ecosystem: Ecosystem,
    words: &'static [&'static [&'static str]],
    globals: Globals,
}

/// Options npm takes before its sub-command: every switch and valued option in npm's own
/// definitions (`@npmcli/config`, npm 11.19), with the short forms and shorthands it resolves.
const NPM_GLOBALS: Globals = Globals {
    switches: &[
        "--all",
        "--allow-same-version",
        "--allow-scripts-pending",
        "--allow-scripts-pin",
        "--audit",
        "--bin-links",
        "--browser",
        "--bypass-2fa",
        "--color",
        "--commit-hooks",
        "--dangerously-allow-all-scripts",
        "--dd",
        "--ddd",
        "--desc",
        "--description",
        "--dev",
        "--diff-ignore-all-space",
        "--diff-name-only",
        "--diff-no-prefix",
        "--diff-text",
        "--dry-run",
        "--engine-strict",
        "--expect-results",
        "--force",
        "--foreground-scripts",
        "--format-package-lock",
        "--fund",
        "--git-tag-version",
        "--global",
        "--global-style",
        "--help",
        "--if-present",
        "--ignore-scripts",
        "--include-attestations",
        "--include-staged",
        "--include-workspace-root",
        "--init-private",
        "--install-links",
        "--iwr",
        "--json",
        "--legacy-bundling",
        "--legacy-peer-deps",
        "--link",
        "--local",
        "--long",
        "--no",
        "--offline",
        "--omit-lockfile-registry-resolved",
        "--optional",
        "--package-lock",
        "--package-lock-only",
        "--packages-all",
        "--parseable",
        "--porcelain",
        "--prefer-dedupe",
        "--prefer-offline",
        "--prefer-online",
        "--production",
        "--progress",
        "--provenance",
        "--quiet",
        "--read-only",
        "--readonly",
        "--rebuild-bundle",
        "--save",
        "--save-bundle",
        "--save-dev",
        "--save-exact",
        "--save-optional",
        "--save-peer",
        "--save-prod",
        "--shrinkwrap",
        "--sign-git-commit",
        "--sign-git-tag",
        "--silent",
        "--strict-allow-scripts",
        "--strict-peer-deps",
        "--strict-ssl",
        "--timing",
        "--unicode",
        "--update-notifier",
        "--usage",
        "--verbose",
        "--version",
        "--versions",
        "--workspaces",
        "--workspaces-update",
        "--ws",
        "--yes",
        "-?",
        "-B",
        "-D",
        "-E",
        "-H",
        "-O",
        "-P",
        "-S",
        "-a",
        "-d",
        "-dd",
        "-ddd",
        "-f",
        "-g",
        "-h",
        "-l",
        "-n",
        "-p",
        "-q",
        "-s",
        "-v",
        "-y",
    ],
    valued: &[
        "--_auth",
        "--access",
        "--allow-directory",
        "--allow-file",
        "--allow-git",
        "--allow-remote",
        "--allow-scripts",
        "--also",
        "--audit-level",
        "--auth-type",
        "--before",
        "--ca",
        "--cache",
        "--cache-max",
        "--cache-min",
        "--cafile",
        "--call",
        "--cert",
        "--cidr",
        "--cpu",
        "--depth",
        "--diff",
        "--diff-dst-prefix",
        "--diff-src-prefix",
        "--diff-unified",
        "--editor",
        "--enjoy-by",
        "--expect-result-count",
        "--expires",
        "--fetch-retries",
        "--fetch-retry-factor",
        "--fetch-retry-maxtimeout",
        "--fetch-retry-mintimeout",
        "--fetch-timeout",
        "--git",
        "--globalconfig",
        "--heading",
        "--https-proxy",
        "--include",
        "--init-author-email",
        "--init-author-name",
        "--init-author-url",
        "--init-license",
        "--init-module",
        "--init-type",
        "--init-version",
        "--install-strategy",
        "--key",
        "--libc",
        "--local-address",
        "--location",
        "--lockfile-version",
        "--loglevel",
        "--logs-dir",
        "--logs-max",
        "--maxsockets",
        "--message",
        "--min-release-age",
        "--min-release-age-exclude",
        "--name",
        "--node-gyp",
        "--node-options",
        "--noproxy",
        "--omit",
        "--only",
        "--orgs",
        "--orgs-permission",
        "--os",
        "--otp",
        "--pack-destination",
        "--package",
        "--packages",
        "--packages-and-scopes-permission",
        "--password",
        "--prefix",
        "--preid",
        "--provenance-file",
        "--proxy",
        "--reg",
        "--registry",
        "--replace-registry-host",
        "--save-prefix",
        "--sbom-format",
        "--sbom-type",
        "--scope",
        "--scopes",
        "--script-shell",
        "--searchexclude",
        "--searchlimit",
        "--searchopts",
        "--searchstaleness",
        "--shell",
        "--tag",
        "--tag-version-prefix",
        "--token-description",
        "--umask",
        "--user-agent",
        "--userconfig",
        "--viewer",
        "--which",
        "--workspace",
        "-C",
        "-L",
        "-c",
        "-m",
        "-w",
    ],
};

/// Options pnpm takes before its sub-command, from `pnpm --help` (pnpm 11.28).
const PNPM_GLOBALS: Globals = Globals {
    switches: &[
        "-v",
        "--version",
        "-y",
        "--yes",
        "--ignore-workspace",
        "--color",
        "--no-progress",
        "--stream",
        "--aggregate-output",
        "--use-stderr",
        "-r",
        "--recursive",
        "-w",
        "--workspace-root",
        "--fail-if-no-match",
        "--no-fail-if-no-match",
        "--include-workspace-root",
        "--no-include-workspace-root",
        "--sort",
        "--no-sort",
        "--reverse",
        "--parallel",
        "-h",
        "--help",
    ],
    valued: &[
        "-C",
        "--dir",
        "--store-dir",
        "--state-dir",
        "--npmrc-auth-file",
        "--userconfig",
        "--workspace-packages",
        "--registry",
        "--https-proxy",
        "--http-proxy",
        "--no-proxy",
        "--reporter",
        "--loglevel",
        "-F",
        "--filter",
        "--filter-prod",
        "--test-pattern",
        "--changed-files-ignore-pattern",
        "--workspace-concurrency",
    ],
};

/// Options uv takes before `tool` and `run`, written from the global options uv documents and not
/// read from an installed uv. An option missing from this list makes the line read as unknown,
/// which draws the more cautious prompt.
const UV_GLOBALS: Globals = Globals {
    switches: &[
        "-q",
        "--quiet",
        "-v",
        "--verbose",
        "-n",
        "--no-cache",
        "--no-progress",
        "--offline",
        "--native-tls",
        "--no-native-tls",
        "--no-config",
        "--isolated",
        "--preview",
        "--no-preview",
        "--no-python-downloads",
        "--managed-python",
        "--no-managed-python",
        "-h",
        "--help",
        "-V",
        "--version",
    ],
    valued: &[
        "--color",
        "--cache-dir",
        "--python-preference",
        "--config-file",
        "--directory",
        "--project",
        "--allow-insecure-host",
    ],
};

/// Options pipx takes before `run`, written from the global options pipx documents and not read
/// from an installed pipx. An option missing from this list makes the line read as unknown, which
/// draws the more cautious prompt.
const PIPX_GLOBALS: Globals = Globals {
    switches: &[
        "-q",
        "--quiet",
        "-v",
        "--verbose",
        "--global",
        "-h",
        "--help",
        "--version",
    ],
    valued: &[],
};

/// A program whose options before its sub-command are not known, so that any option there is read
/// as one this does not know.
const NO_GLOBALS: Globals = Globals {
    switches: &[],
    valued: &[],
};

/// Where a runner's own words begin: the words after its sub-command, and the packages that
/// package flags in front of the sub-command named.
struct Located<'a> {
    rest: &'a [String],
    earlier: Vec<String>,
}

impl Invocation {
    /// The runner a program of this name starts, if it starts one by itself or with a sub-command.
    fn of(program: &str) -> Option<Self> {
        let named = |runner, ecosystem, words, globals| Self {
            runner,
            ecosystem,
            words,
            globals,
        };
        Some(match program {
            "npx" => named("npx", Ecosystem::Node, &[], NO_GLOBALS),
            "bunx" => named("bunx", Ecosystem::Node, &[], NO_GLOBALS),
            "pnpm" => named("pnpm dlx", Ecosystem::Node, &[&["dlx"]], PNPM_GLOBALS),
            "yarn" => named("yarn dlx", Ecosystem::Node, &[&["dlx"]], NO_GLOBALS),
            // `exe` and `exec` are the abbreviations npm resolves to `exec` (the word `ex` is
            // ambiguous with `explain` and `explore`), and `x` is its alias.
            "npm" => named(
                "npm exec",
                Ecosystem::Node,
                &[&["exec", "exe", "x"]],
                NPM_GLOBALS,
            ),
            "uvx" => named("uvx", Ecosystem::Python, &[], NO_GLOBALS),
            "uv" => named(
                "uv tool run",
                Ecosystem::Python,
                &[&["tool"], &["run"]],
                UV_GLOBALS,
            ),
            "pipx" => named("pipx run", Ecosystem::Python, &[&["run"]], PIPX_GLOBALS),
            _ => return None,
        })
    }

    /// The words after the ones that name the runner, skipping the program's own options in front
    /// of each. None where the words name something else. Err with the option where one this does
    /// not know comes in front of a word that could be the one asked for, because it may take that
    /// word as its value and then the line is not read.
    ///
    /// A package flag listed among the program's valued options (`npm --package=x exec`) names a
    /// package like the same flag after the sub-command does, so its value is returned in
    /// `earlier` and is not skipped.
    fn after_subcommand<'a>(&self, arguments: &'a [String]) -> Result<Option<Located<'a>>, String> {
        let mut rest = arguments;
        let mut earlier = Vec::new();
        for spellings in self.words {
            loop {
                let Some(word) = rest.first() else {
                    return Ok(None);
                };
                if !word.starts_with('-') {
                    if !spellings.contains(&word.as_str()) {
                        return Ok(None);
                    }
                    rest = &rest[1..];
                    break;
                }
                if word == "--" {
                    return Ok(None);
                }
                let globals = self.globals;
                let (flag, attached) = match word.split_once('=') {
                    Some((flag, value)) => (flag, Some(value)),
                    None => (word.as_str(), None),
                };
                if globals.valued.contains(&flag) && self.ecosystem.package_flags().contains(&flag)
                {
                    match attached {
                        Some(value) => {
                            earlier.push(value.to_string());
                            rest = &rest[1..];
                        }
                        None => {
                            earlier.extend(rest.get(1).cloned());
                            rest = rest.get(2..).unwrap_or_default();
                        }
                    }
                    continue;
                }
                let valued = globals.valued.contains(&word.as_str());
                if word.contains('=')
                    || globals.switches.contains(&word.as_str())
                    || (!valued
                        && !globals.switches.is_empty()
                        && self.ecosystem == Ecosystem::Node
                        && word.starts_with("--no-"))
                {
                    rest = &rest[1..];
                } else if valued {
                    rest = rest.get(2..).unwrap_or_default();
                } else {
                    let next_could_name_it = rest[1..]
                        .iter()
                        .take(2)
                        .any(|next| spellings.contains(&next.as_str()));
                    return if next_could_name_it {
                        Err(word.clone())
                    } else {
                        Ok(None)
                    };
                }
            }
        }
        Ok(Some(Located { rest, earlier }))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Ecosystem {
    Node,
    Python,
}

impl Ecosystem {
    /// The flags naming the package where it is not the first word. Once one is given, the first
    /// word that is not a flag is the command to run in it.
    fn package_flags(self) -> &'static [&'static str] {
        match self {
            Self::Node => &["-p", "--package"],
            Self::Python => &["--from", "--spec"],
        }
    }

    /// The flags naming a package that is installed beside the one that runs, and so leave the
    /// first word that is not a flag where it was.
    fn added_package_flags(self) -> &'static [&'static str] {
        match self {
            Self::Node => &[],
            Self::Python => &["--with", "-w"],
        }
    }

    /// The flags before the package that take no value.
    fn switches(self) -> &'static [&'static str] {
        match self {
            Self::Node => &["-y", "--yes", "--no", "-q", "--quiet", "--bun", "--offline"],
            Self::Python => &[
                "-q",
                "--quiet",
                "-v",
                "--verbose",
                "--isolated",
                "--offline",
                "-n",
                "--no-cache",
                "--refresh",
            ],
        }
    }

    /// The flags before the package whose value is some other word.
    fn valued(self) -> &'static [&'static str] {
        match self {
            Self::Node => &["--registry", "--cache", "--userconfig"],
            Self::Python => &["--python", "-p", "--index", "--index-url", "-i"],
        }
    }

    /// Whether a package names one exact version.
    fn pinned(self, package: &str) -> bool {
        match self {
            // `@scope/name@1.2.3`: the version follows the last `@` that is not the first
            // character. A tag, a range, or no version at all is a different program on
            // different days, and so is `1.2`, which npm reads as every `1.2.x`.
            Self::Node => package
                .char_indices()
                .rfind(|&(at, c)| c == '@' && at > 0)
                .is_some_and(|(at, _)| release(&package[at + 1..]) == Some(3)),
            // `name==1.2.3`, or uvx's own `name@1.2.3`. Here `1.2` is `1.2.0` and nothing else.
            Self::Python => package
                .split_once("==")
                .or_else(|| package.split_once('@'))
                .is_some_and(|(_, version)| release(version.trim_start_matches('=')).is_some()),
        }
    }
}

/// How many numbers a version's release is, where it is numbers joined by dots with at most a
/// pre-release or build suffix after them, and so one release rather than a range or a tag.
fn release(version: &str) -> Option<usize> {
    let release = version.split(['-', '+']).next().unwrap_or_default();
    let parts: Vec<&str> = release.split('.').collect();
    parts
        .iter()
        .all(|part| !part.is_empty() && part.chars().all(|c| c.is_ascii_digit()))
        .then_some(parts.len())
}

/// What a runner's arguments name: every package the line installs, and the flag before the
/// command that they cannot be read past.
#[derive(Debug, Default, PartialEq, Eq)]
struct Packages {
    named: Vec<String>,
    unread: Option<String>,
}

/// Every package a runner's arguments name, or the flag before the command that they cannot be read
/// past.
///
/// `earlier` is the packages that package flags in front of the runner's sub-command named. A
/// package flag (`-p`, `--package`, `--from`, `--spec`) names a package each time it is given,
/// and once one is given, there or here, the first word that is not a flag is the command to run
/// in it. With none,
/// that word is the package. A flag that adds a package beside the one that runs (`--with`) names
/// one and leaves that word where it was. Over-naming a word that turns out not to be a package
/// costs the person one more line at the question, and leaving one out draws a floating package as
/// pinned, so the reading names a word where it is not sure.
///
/// A flag this does not know may take the next word as its value, and then that word is not the
/// package: guessing either way could name a pinned word and leave the package unnamed.
fn packages(arguments: &[String], ecosystem: Ecosystem, earlier: Vec<String>) -> Packages {
    let mut flagged = !earlier.is_empty();
    let mut read = Packages {
        named: earlier,
        unread: None,
    };
    let mut words = arguments.iter();
    while let Some(word) = words.next() {
        let (flag, value) = match word.split_once('=') {
            Some((flag, value)) if flag.starts_with('-') => (flag, Some(value)),
            _ => (word.as_str(), None),
        };
        let named = ecosystem.package_flags().contains(&flag);
        if named || ecosystem.added_package_flags().contains(&flag) {
            flagged |= named;
            read.named
                .extend(value.map(str::to_string).or_else(|| words.next().cloned()));
            continue;
        }
        if word == "--" {
            if !flagged {
                read.named.extend(words.next().cloned());
            }
            return read;
        }
        if !word.starts_with('-') {
            if !flagged {
                read.named.push(word.clone());
            }
            return read;
        }
        if value.is_some() || ecosystem.switches().contains(&flag) {
            continue;
        }
        if ecosystem.valued().contains(&flag) {
            words.next();
            continue;
        }
        read.unread = Some(word.clone());
        return read;
    }
    read
}
