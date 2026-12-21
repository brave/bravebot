// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

//! Whether a phone could reach the host's listener, and why not (HOST-17).
//!
//! The check reads facts about this machine and the address the host was given, and says them in
//! words the host writes itself. It changes no firewall rule or setting and runs no installer. What
//! it reads is never sent to a model or to a device: the lines go to the person on the host's
//! standard error, and a probe's own text is matched against fixed words and never repeated.
//!
//! What the machine says is given to [`report`] through [`Machine`], so a test feeds fixed answers
//! and never reads the machine it runs on.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::path::{Path, PathBuf};

/// The operating system the host runs on, as far as the check differs by it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Platform {
    Macos,
    Linux,
    Other,
}

/// What the macOS application firewall does with incoming connections to the host's program.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MacFirewall {
    /// The firewall is off.
    Off,
    /// It is on and has a rule that allows the program.
    Allowed,
    /// It is on and has a rule that blocks the program.
    Blocked,
    /// It is on with "block all incoming connections" set, which blocks every program.
    BlocksAll,
    /// It is on and has no rule for the program, so macOS asks when the first phone connects.
    NoRuleYet,
    /// The firewall's answer could not be read.
    Unreadable,
}

/// What Tailscale says about this machine.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Tailscale {
    /// No Tailscale command was found where it is usually installed.
    NotFound,
    /// The command ran but gave no answer that could be read.
    Unreadable,
    /// Tailscale is installed and not running: stopped, logged out or waiting for a login.
    NotRunning,
    /// Tailscale is running and holds these addresses.
    Running(Vec<IpAddr>),
}

/// The machine facts the check reads. The system gives [`System`]; a test gives fixed answers.
pub trait Machine: Send + Sync {
    /// The operating system.
    fn platform(&self) -> Platform;
    /// The path of the host's own program, as the firewall knows it.
    fn program(&self) -> Option<PathBuf>;
    /// The macOS firewall's rule for `program`.
    fn mac_firewall(&self, program: &Path) -> MacFirewall;
    /// Whether Tailscale is running and the addresses it holds.
    fn tailscale(&self) -> Tailscale;
}

/// What kind of network an address is on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Network {
    Loopback,
    Private,
    Tailnet,
    Other,
}

fn network_of(address: IpAddr) -> Network {
    match address {
        IpAddr::V4(address) => network_of_v4(address),
        IpAddr::V6(address) => match address.to_ipv4_mapped() {
            Some(mapped) => network_of_v4(mapped),
            None => network_of_v6(address),
        },
    }
}

fn network_of_v4(address: Ipv4Addr) -> Network {
    let [first, second, ..] = address.octets();
    if address.is_loopback() {
        Network::Loopback
    } else if first == 100 && (64..=127).contains(&second) {
        // 100.64.0.0/10, the range Tailscale gives each machine.
        Network::Tailnet
    } else if address.is_private() || address.is_link_local() {
        Network::Private
    } else {
        Network::Other
    }
}

fn network_of_v6(address: Ipv6Addr) -> Network {
    let segments = address.segments();
    if address.is_loopback() {
        Network::Loopback
    } else if segments[..3] == [0xfd7a, 0x115c, 0xa1e0] {
        // fd7a:115c:a1e0::/48, the range Tailscale gives each machine.
        Network::Tailnet
    } else if segments[0] & 0xfe00 == 0xfc00 || segments[0] & 0xffc0 == 0xfe80 {
        // Unique local and link-local addresses.
        Network::Private
    } else {
        Network::Other
    }
}

/// The lines that say whether a phone could reach a host listening on `address`, and why not. Each
/// begins `check:`. The last says how many problems were found and what the check cannot see.
pub fn report(address: SocketAddr, machine: &dyn Machine) -> Vec<String> {
    let mut lines = Vec::new();
    let mut problems = 0_usize;
    let mut problem = |lines: &mut Vec<String>, text: String| {
        problems += 1;
        lines.push(format!("check: problem: {text}"));
    };
    let note = |lines: &mut Vec<String>, text: String| lines.push(format!("check: {text}"));

    let network = network_of(address.ip());
    match network {
        Network::Loopback => problem(
            &mut lines,
            format!(
                "the host's address is {address}, a loopback address that no phone can reach; start the host with --listen on the address of the network the phone is on"
            ),
        ),
        Network::Private => note(
            &mut lines,
            format!(
                "the host's address is {address}, a private network address; the phone has to be on the same network"
            ),
        ),
        Network::Tailnet => note(
            &mut lines,
            format!(
                "the host's address is {address}, a tailnet address; the phone has to be on the same tailnet"
            ),
        ),
        Network::Other => note(
            &mut lines,
            format!(
                "the host's address is {address}, neither a private nor a tailnet address; the phone needs a route to it"
            ),
        ),
    }

    if network == Network::Loopback {
        note(
            &mut lines,
            "the firewall and Tailscale were not read, since no phone can reach a loopback address"
                .to_string(),
        );
    } else {
        firewall_lines(address, machine, &mut lines, &mut problem);
        if network == Network::Tailnet {
            tailscale_line(address.ip(), machine, &mut lines, &mut problem);
        }
    }

    let found = match problems {
        0 => "no problem found".to_string(),
        1 => "1 problem found".to_string(),
        count => format!("{count} problems found"),
    };
    lines.push(format!(
        "check: {found}; the check cannot see the phone's network or its permissions"
    ));
    lines
}

fn firewall_lines(
    address: SocketAddr,
    machine: &dyn Machine,
    lines: &mut Vec<String>,
    problem: &mut impl FnMut(&mut Vec<String>, String),
) {
    match machine.platform() {
        Platform::Macos => {
            let Some(program) = machine.program() else {
                lines.push(
                    "check: the macOS firewall was not read, since the host's own program could not be named"
                        .to_string(),
                );
                return;
            };
            let state = machine.mac_firewall(&program);
            // Written escaped, so a path with a control character cannot rewrite the line.
            let program = bravebot_listener::invitation::escaped(&program.display().to_string());
            match state {
                MacFirewall::Off => {
                    lines.push("check: the macOS firewall is off, so it blocks nothing".to_string());
                }
                MacFirewall::Allowed => lines.push(format!(
                    "check: the macOS firewall allows incoming connections to {program}"
                )),
                MacFirewall::BlocksAll => problem(
                    lines,
                    "the macOS firewall is set to block all incoming connections, so a phone is reset whatever the rule for the host says; in System Settings, Network, Firewall, Options, turn off Block all incoming connections".to_string(),
                ),
                MacFirewall::NoRuleYet => lines.push(format!(
                    "check: the macOS firewall is on and has no rule for {program}; the first phone that connects makes macOS ask, and the answer to give is Allow"
                )),
                MacFirewall::Blocked => problem(
                    lines,
                    format!(
                        "the macOS firewall blocks incoming connections to {program}, so a phone is reset and this host logs nothing; in System Settings, Network, Firewall, Options, set {program} to Allow incoming connections"
                    ),
                ),
                MacFirewall::Unreadable => lines.push(
                    "check: the macOS firewall could not be read; if a phone cannot connect, look at System Settings, Network, Firewall, Options"
                        .to_string(),
                ),
            }
        }
        Platform::Linux => {
            let port = address.port();
            lines.push(format!(
                "check: the Linux firewall was not read, since that needs root; if a phone's connection times out, allow TCP port {port}, for example with `sudo ufw allow {port}/tcp` or `sudo firewall-cmd --add-port={port}/tcp`, or an nftables rule for it"
            ));
        }
        Platform::Other => {}
    }
}

fn tailscale_line(
    address: IpAddr,
    machine: &dyn Machine,
    lines: &mut Vec<String>,
    problem: &mut impl FnMut(&mut Vec<String>, String),
) {
    match machine.tailscale() {
        Tailscale::Running(held) if held.contains(&address) => {
            lines.push(format!("check: Tailscale is running and holds {address}"));
        }
        Tailscale::Running(_) => problem(
            lines,
            format!(
                "Tailscale is running but does not hold {address}; give --listen the tailnet address this machine has now"
            ),
        ),
        Tailscale::NotRunning => problem(
            lines,
            format!(
                "Tailscale is not running (it is stopped, starting or logged out), so no phone can reach {address}; start it and sign in"
            ),
        ),
        Tailscale::NotFound => lines.push(format!(
            "check: Tailscale was not found where it is usually installed, so whether it holds {address} was not read"
        )),
        Tailscale::Unreadable => lines.push(format!(
            "check: Tailscale gave no answer that could be read, and may not be running, so whether it holds {address} was not read"
        )),
    }
}

/// The file `path` leads to, which is what the firewall keeps its rule for: a link the host was
/// started through is followed.
fn file_of(path: &Path) -> Option<PathBuf> {
    path.canonicalize().ok()
}

/// The facts of the machine the host runs on, read with the system's own tools.
pub struct System;

impl Machine for System {
    fn platform(&self) -> Platform {
        if cfg!(target_os = "macos") {
            Platform::Macos
        } else if cfg!(target_os = "linux") {
            Platform::Linux
        } else {
            Platform::Other
        }
    }

    fn program(&self) -> Option<PathBuf> {
        // The firewall keeps its rule for the file, so a link the host was started through is
        // followed.
        // nosemgrep: rust.lang.security.current-exe.current-exe
        file_of(&std::env::current_exe().ok()?)
    }

    fn mac_firewall(&self, program: &Path) -> MacFirewall {
        system::mac_firewall(program)
    }

    fn tailscale(&self) -> Tailscale {
        system::tailscale()
    }
}

/// How the answers of `socketfilterfw` and `tailscale` are read. The text is matched against fixed
/// words and never repeated.
pub mod reading {
    use super::{MacFirewall, Tailscale};
    use std::net::IpAddr;

    /// `--getglobalstate`: whether the firewall is on. `None` for an answer that says neither.
    pub fn firewall_is_on(answer: &str) -> Option<bool> {
        if answer.contains("disabled") {
            Some(false)
        } else if answer.contains("enabled") {
            Some(true)
        } else {
            None
        }
    }

    /// `--getblockall`: whether block-all is set. `None` for an answer that says neither.
    pub fn blocks_all(answer: &str) -> Option<bool> {
        // `Firewall has block all state set to enabled.`, in the same two words.
        firewall_is_on(answer)
    }

    /// `--getappblocked PATH`: whether a connection to the program is blocked. `None` for an
    /// answer that says neither.
    pub fn is_blocked(answer: &str) -> Option<bool> {
        if answer.contains(" is blocked") {
            Some(true)
        } else if answer.contains(" is permitted") {
            Some(false)
        } else {
            None
        }
    }

    /// `--listapps`: whether the firewall has a rule for `program`. Each rule is a line `N : PATH`.
    pub fn has_a_rule(answer: &str, program: &str) -> bool {
        answer
            .lines()
            .filter_map(|line| line.split_once(" : "))
            .any(|(_, path)| path.trim() == program)
    }

    /// The firewall's rule from its three answers.
    pub fn firewall(
        global: &str,
        block_all: &str,
        blocked: &str,
        listed: &str,
        program: &str,
    ) -> MacFirewall {
        match (
            firewall_is_on(global),
            blocks_all(block_all),
            is_blocked(blocked),
        ) {
            (Some(false), ..) => MacFirewall::Off,
            (Some(true), Some(true), _) => MacFirewall::BlocksAll,
            (Some(true), Some(false), Some(true)) => MacFirewall::Blocked,
            (Some(true), Some(false), Some(false)) if has_a_rule(listed, program) => {
                MacFirewall::Allowed
            }
            (Some(true), Some(false), Some(false)) => MacFirewall::NoRuleYet,
            _ => MacFirewall::Unreadable,
        }
    }

    /// `tailscale status --json`: the backend's state and the addresses this machine holds.
    pub fn tailscale(json: &str) -> Tailscale {
        let Ok(status) = serde_json::from_str::<serde_json::Value>(json) else {
            return Tailscale::Unreadable;
        };
        match status.get("BackendState").and_then(|state| state.as_str()) {
            Some("Running") => Tailscale::Running(
                status
                    .get("TailscaleIPs")
                    .and_then(|held| held.as_array())
                    .map(|held| {
                        held.iter()
                            .filter_map(|address| address.as_str()?.parse::<IpAddr>().ok())
                            .collect()
                    })
                    .unwrap_or_default(),
            ),
            Some(_) => Tailscale::NotRunning,
            None => Tailscale::Unreadable,
        }
    }
}

mod system {
    use super::{MacFirewall, Tailscale, reading};
    use bravebot_sandbox::programs::{CodeSelectors, Inherits, Resolved, SearchPath, start};
    use std::io::Read;
    use std::path::Path;
    use std::process::Stdio;
    use std::time::{Duration, Instant};

    const SOCKETFILTERFW: &str = "/usr/libexec/ApplicationFirewall/socketfilterfw";

    /// Where a Tailscale command is usually installed.
    const TAILSCALE: [&str; 4] = [
        "/usr/local/bin/tailscale",
        "/opt/homebrew/bin/tailscale",
        "/usr/bin/tailscale",
        "/Applications/Tailscale.app/Contents/MacOS/Tailscale",
    ];

    /// The most a probe may take, and the most of its answer that is read.
    const WAIT: Duration = Duration::from_secs(5);
    const LARGEST_ANSWER: u64 = 1 << 20;

    /// What `program` printed on standard output, or `None` where it did not start, did not end
    /// within [`WAIT`] or did not succeed. It is given none of its input and prints nothing the
    /// person sees.
    pub(super) fn answer(program: &'static str, arguments: &[&str]) -> Option<String> {
        answer_within(program, arguments, WAIT)
    }

    /// [`answer`] with the time it may take given.
    pub(super) fn answer_within(
        program: &'static str,
        arguments: &[&str],
        wait: Duration,
    ) -> Option<String> {
        let mut command = start(
            &Resolved::written_in_source(program),
            Inherits::All,
            SearchPath::Inherited,
            // `socketfilterfw` and `tailscale`, run to read a state: no variable that selects code is
            // known for either, and the generic table is removed (SANDBOX-30, empty-list starts).
            CodeSelectors::Checked(&[]),
        );
        command
            .args(arguments)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        // Under the gate every start of a program takes, so no start holds a channel's descriptors
        // that another thread is making (RPCVIEW-8).
        let mut child = bravebot_sandbox::process::starting_a_program(|| command.spawn()).ok()?;
        let mut stdout = child.stdout.take()?;
        // The reader reports over a channel, so a program the probe started that still holds the
        // pipe after the probe was killed cannot keep this waiting past the limit.
        let (sent, read) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let mut text = String::new();
            let read = stdout
                .by_ref()
                .take(LARGEST_ANSWER)
                .read_to_string(&mut text)
                .ok()
                .map(|_| text);
            #[expect(
                clippy::let_underscore_must_use,
                reason = "nobody is left to read the answer of a probe that was given up on"
            )]
            let _ = sent.send(read);
        });
        let started = Instant::now();
        let ended = loop {
            match child.try_wait() {
                Ok(Some(status)) => break Some(status),
                Ok(None) if started.elapsed() < wait => {
                    std::thread::sleep(Duration::from_millis(20));
                }
                _ => {
                    #[expect(
                        clippy::let_underscore_must_use,
                        reason = "the probe is being abandoned, and a kill that fails leaves nothing to report"
                    )]
                    let _ = child.kill();
                    break None;
                }
            }
        };
        #[expect(
            clippy::let_underscore_must_use,
            reason = "the exit status of a killed probe says nothing more"
        )]
        let _ = child.wait();
        ended.filter(|status| status.success())?;
        read.recv_timeout(Duration::from_secs(1)).ok()?
    }

    pub(super) fn mac_firewall(program: &Path) -> MacFirewall {
        let Some(program) = program.to_str() else {
            return MacFirewall::Unreadable;
        };
        let Some(global) = answer(SOCKETFILTERFW, &["--getglobalstate"]) else {
            return MacFirewall::Unreadable;
        };
        if reading::firewall_is_on(&global) == Some(false) {
            return MacFirewall::Off;
        }
        let (Some(block_all), Some(blocked), Some(listed)) = (
            answer(SOCKETFILTERFW, &["--getblockall"]),
            answer(SOCKETFILTERFW, &["--getappblocked", program]),
            answer(SOCKETFILTERFW, &["--listapps"]),
        ) else {
            return MacFirewall::Unreadable;
        };
        reading::firewall(&global, &block_all, &blocked, &listed, program)
    }

    pub(super) fn tailscale() -> Tailscale {
        let Some(command) = TAILSCALE.into_iter().find(|path| Path::new(path).is_file()) else {
            return Tailscale::NotFound;
        };
        match answer(command, &["status", "--json", "--peers=false"]) {
            Some(json) => reading::tailscale(&json),
            None => Tailscale::Unreadable,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::reading::firewall;
    use super::*;

    /// What a test machine answers.
    struct Fixed {
        platform: Platform,
        firewall: MacFirewall,
        tailscale: Tailscale,
    }

    impl Machine for Fixed {
        fn platform(&self) -> Platform {
            self.platform
        }
        fn program(&self) -> Option<PathBuf> {
            Some(PathBuf::from("/opt/bravebot/bravebot-host"))
        }
        fn mac_firewall(&self, _program: &Path) -> MacFirewall {
            self.firewall
        }
        fn tailscale(&self) -> Tailscale {
            self.tailscale.clone()
        }
    }

    fn mac(firewall: MacFirewall) -> Fixed {
        Fixed {
            platform: Platform::Macos,
            firewall,
            tailscale: Tailscale::NotFound,
        }
    }

    fn tailnet(tailscale: Tailscale) -> Fixed {
        Fixed {
            platform: Platform::Other,
            firewall: MacFirewall::Unreadable,
            tailscale,
        }
    }

    fn said(address: &str, machine: &Fixed) -> String {
        report(address.parse().unwrap(), machine).join("\n")
    }

    /// Each kind of address is named, and a loopback address is a problem that stops the other
    /// reads, since no phone reaches it.
    #[test]
    fn the_address_is_named_and_a_loopback_one_is_a_problem() {
        let machine = mac(MacFirewall::Blocked);
        let loopback = said("127.0.0.1:7000", &machine);
        assert!(
            loopback.contains("a loopback address that no phone can reach"),
            "{loopback}"
        );
        assert!(!loopback.contains("macOS firewall blocks"), "{loopback}");
        assert!(loopback.ends_with(
            "1 problem found; the check cannot see the phone's network or its permissions"
        ));

        let private = said("192.168.1.20:7000", &mac(MacFirewall::Off));
        assert!(private.contains("a private network address"), "{private}");
        let other = said("[fe80::1]:7000", &mac(MacFirewall::Off));
        assert!(other.contains("a private network address"), "{other}");
        let public = said("203.0.113.9:7000", &mac(MacFirewall::Off));
        assert!(
            public.contains("neither a private nor a tailnet address"),
            "{public}"
        );
        let on_tailnet = said("100.101.102.103:7000", &tailnet(Tailscale::NotFound));
        assert!(on_tailnet.contains("a tailnet address"), "{on_tailnet}");
        let edge = said("100.128.0.1:7000", &mac(MacFirewall::Off));
        assert!(
            edge.contains("neither a private nor a tailnet address"),
            "{edge}"
        );
        let v6 = said("[fd7a:115c:a1e0::1]:7000", &tailnet(Tailscale::NotFound));
        assert!(v6.contains("a tailnet address"), "{v6}");
    }

    /// A firewall that blocks the host is a problem that names the program and the setting to
    /// change, and each other answer is a line that says what it found.
    #[test]
    fn the_macos_firewall_reports_each_rule_and_a_block_is_a_problem() {
        let blocked = said("192.168.1.20:7000", &mac(MacFirewall::Blocked));
        assert!(
            blocked.contains("check: problem: the macOS firewall blocks incoming connections to /opt/bravebot/bravebot-host"),
            "{blocked}"
        );
        assert!(blocked.contains("Network, Firewall, Options"), "{blocked}");
        assert!(blocked.ends_with(
            "1 problem found; the check cannot see the phone's network or its permissions"
        ));

        let expected = [
            (
                MacFirewall::Off,
                "the macOS firewall is off, so it blocks nothing",
            ),
            (
                MacFirewall::Allowed,
                "the macOS firewall allows incoming connections to /opt/bravebot/bravebot-host",
            ),
            (
                MacFirewall::NoRuleYet,
                "has no rule for /opt/bravebot/bravebot-host; the first phone that connects makes macOS ask",
            ),
            (
                MacFirewall::Unreadable,
                "the macOS firewall could not be read",
            ),
        ];
        for (firewall, words) in expected {
            let said = said("192.168.1.20:7000", &mac(firewall));
            assert!(said.contains(words), "{said}");
            assert!(
                said.ends_with(
                    "no problem found; the check cannot see the phone's network or its permissions"
                ),
                "{said}"
            );
        }
    }

    /// A program path that could rewrite the line is written escaped.
    #[test]
    fn the_programs_path_is_written_escaped() {
        struct Odd;
        impl Machine for Odd {
            fn platform(&self) -> Platform {
                Platform::Macos
            }
            fn program(&self) -> Option<PathBuf> {
                Some(PathBuf::from("/tmp/a\nb\"é"))
            }
            fn mac_firewall(&self, program: &Path) -> MacFirewall {
                assert_eq!(program, Path::new("/tmp/a\nb\"é"));
                MacFirewall::Allowed
            }
            fn tailscale(&self) -> Tailscale {
                Tailscale::NotFound
            }
        }
        let said = report("192.168.1.20:7000".parse().unwrap(), &Odd).join("\n");
        assert!(said.contains("/tmp/a\\u{a}b\\u{22}\\u{e9}"), "{said}");
        assert_eq!(said.lines().count(), 3, "{said}");
    }

    /// The host's own program is named by the file its path leads to, so a rule the firewall keeps
    /// for the file is found when the host was started through a link.
    #[cfg(unix)]
    #[test]
    fn a_link_to_the_hosts_program_is_followed_to_its_file() {
        let directory = tempfile::tempdir().unwrap();
        let link = directory.path().join("bravebot-host");
        let file = std::env::current_exe().unwrap().canonicalize().unwrap();
        std::os::unix::fs::symlink(&file, &link).unwrap();
        assert_eq!(file_of(&link), Some(file));
        assert_eq!(file_of(&directory.path().join("missing")), None);
    }

    /// Linux gets a note with the port and no probe, and no macOS line.
    #[test]
    fn linux_gets_a_note_with_the_port() {
        let machine = Fixed {
            platform: Platform::Linux,
            firewall: MacFirewall::Blocked,
            tailscale: Tailscale::NotFound,
        };
        let said = said("192.168.1.20:7123", &machine);
        assert!(said.contains("`sudo ufw allow 7123/tcp`"), "{said}");
        assert!(
            said.contains("`sudo firewall-cmd --add-port=7123/tcp`"),
            "{said}"
        );
        assert!(!said.contains("macOS"), "{said}");
        assert!(said.contains("no problem found"), "{said}");
    }

    /// A tailnet address with Tailscale running and holding it is fine; running without it, and
    /// stopped, are problems; a missing or unreadable Tailscale is said and is not a problem.
    #[test]
    fn a_tailnet_address_is_checked_against_tailscale() {
        let address = "100.101.102.103:7000";
        let held: IpAddr = "100.101.102.103".parse().unwrap();
        let other: IpAddr = "100.64.0.9".parse().unwrap();

        let running = said(address, &tailnet(Tailscale::Running(vec![other, held])));
        assert!(
            running.contains("check: Tailscale is running and holds 100.101.102.103"),
            "{running}"
        );
        assert!(running.contains("no problem found"), "{running}");

        let elsewhere = said(address, &tailnet(Tailscale::Running(vec![other])));
        assert!(
            elsewhere
                .contains("check: problem: Tailscale is running but does not hold 100.101.102.103"),
            "{elsewhere}"
        );
        assert!(elsewhere.contains("1 problem found"), "{elsewhere}");

        let stopped = said(address, &tailnet(Tailscale::NotRunning));
        assert!(
            stopped.contains(
                "check: problem: Tailscale is not running (it is stopped, starting or logged out), so no phone can reach 100.101.102.103"
            ),
            "{stopped}"
        );
        assert!(stopped.contains("1 problem found"), "{stopped}");

        for unread in [Tailscale::NotFound, Tailscale::Unreadable] {
            let said = said(address, &tailnet(unread));
            assert!(
                said.contains("so whether it holds 100.101.102.103 was not read"),
                "{said}"
            );
            assert!(said.contains("no problem found"), "{said}");
        }
    }

    /// An address that is not a tailnet one asks nothing of Tailscale.
    #[test]
    fn a_private_address_says_nothing_of_tailscale() {
        let said = said("192.168.1.20:7000", &mac(MacFirewall::Off));
        assert!(!said.contains("Tailscale"), "{said}");
    }

    /// The firewall's own words, as `socketfilterfw` prints them, are read into the rule.
    #[test]
    fn the_firewalls_answers_are_read_into_a_rule() {
        let on = "Firewall is enabled. (State = 1)";
        let off = "Firewall is disabled. (State = 0)";
        let all_off = "Firewall has block all state set to disabled.";
        let all_on = "Firewall has block all state set to enabled.";
        // What the firewall says of a program it has no rule for is the same as for one it allows.
        let permitted = "Incoming connection to /opt/h is permitted.";
        let blocked = "Incoming connection to /opt/h is blocked.";
        let listed = "Total number of apps = 2 \n1 : /usr/bin/other \n             (Allow incoming connections)\n2 : /opt/h \n             (Allow incoming connections)\n";
        let without = "Total number of apps = 1 \n1 : /usr/bin/other \n             (Allow incoming connections)\n";
        let rule = |global, block_all, blocked, listed| {
            firewall(global, block_all, blocked, listed, "/opt/h")
        };
        assert_eq!(rule(off, all_off, permitted, listed), MacFirewall::Off);
        assert_eq!(rule(on, all_off, blocked, listed), MacFirewall::Blocked);
        assert_eq!(rule(on, all_off, permitted, listed), MacFirewall::Allowed);
        assert_eq!(
            rule(on, all_off, permitted, without),
            MacFirewall::NoRuleYet
        );
        assert_eq!(
            rule(on, all_on, permitted, listed),
            MacFirewall::BlocksAll,
            "block-all blocks a program the firewall allows"
        );
        assert_eq!(
            rule("", all_off, permitted, listed),
            MacFirewall::Unreadable
        );
        assert_eq!(rule(on, "", permitted, listed), MacFirewall::Unreadable);
        assert_eq!(
            rule(on, all_off, "Usage: ...", listed),
            MacFirewall::Unreadable
        );
        assert!(
            !reading::has_a_rule(listed, "/opt"),
            "a prefix of a path is not its rule"
        );
    }

    /// Block-all is a problem that names the setting, whatever the host's own rule is.
    #[test]
    fn a_firewall_that_blocks_everything_is_a_problem() {
        let said = said("192.168.1.20:7000", &mac(MacFirewall::BlocksAll));
        assert!(
            said.contains(
                "check: problem: the macOS firewall is set to block all incoming connections"
            ),
            "{said}"
        );
        assert!(said.contains("1 problem found"), "{said}");
    }

    /// A probe is given none of its input, its answer is read, and an answer that comes too late,
    /// or from a program that fails, is none. Run on the system's own `echo`, `false` and `sleep`.
    #[cfg(unix)]
    #[test]
    fn a_probe_answers_in_time_and_gives_up_on_one_that_fails_or_is_slow() {
        use super::system::{answer, answer_within};
        assert_eq!(
            answer("/bin/echo", &["checked"]).as_deref(),
            Some("checked\n")
        );
        assert_eq!(answer("/usr/bin/false", &[]), None);
        assert_eq!(answer("/nonexistent/program", &[]), None);
        // A program the probe started that outlives it and holds its output is not waited for.
        let started = std::time::Instant::now();
        assert_eq!(answer("/bin/sh", &["-c", "sleep 30 & echo x"]), None);
        assert!(started.elapsed() < std::time::Duration::from_secs(5));
        // An answer past the limit on its size is none, as the program fails once the reader stops.
        assert_eq!(
            answer_within(
                "/bin/sh",
                &["-c", "head -c 3000000 /dev/zero"],
                std::time::Duration::from_millis(300)
            ),
            None
        );
        let started = std::time::Instant::now();
        assert_eq!(
            answer_within("/bin/sleep", &["30"], std::time::Duration::from_millis(200)),
            None
        );
        assert!(started.elapsed() < std::time::Duration::from_secs(10));
    }

    /// Tailscale's status is read into its state and the addresses it holds.
    #[test]
    fn tailscales_status_is_read_into_its_state_and_addresses() {
        let running = r#"{"BackendState":"Running","TailscaleIPs":["100.101.102.103","fd7a:115c:a1e0::1","junk"]}"#;
        assert_eq!(
            reading::tailscale(running),
            Tailscale::Running(vec![
                "100.101.102.103".parse().unwrap(),
                "fd7a:115c:a1e0::1".parse().unwrap()
            ])
        );
        assert_eq!(
            reading::tailscale(r#"{"BackendState":"Stopped","TailscaleIPs":null}"#),
            Tailscale::NotRunning
        );
        assert_eq!(reading::tailscale("not json"), Tailscale::Unreadable);
        assert_eq!(reading::tailscale("{}"), Tailscale::Unreadable);
    }
}
