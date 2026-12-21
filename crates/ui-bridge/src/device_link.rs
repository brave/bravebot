// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

//! The host's network listener as the host process runs it: started with `--listen`, driven by what
//! the person types on the host, and serving each paired device's connection through [`Devices`],
//! which the host process gives it.
//!
//! What the person types on the host is the only way a device is paired, approved for a session or
//! removed, and what a device sends is never read as a command.

use crate::readiness::{self, Machine};
use bravebot_core::device::Grant;
use bravebot_core::scope::{Approvals, Confinement, Field, Reads, Scope, Writes};
use bravebot_listener::identity::{Identity, KeyHash};
use bravebot_listener::invitation::{self, Announcement, Invitations, Terms};
use bravebot_listener::limits::Limits;
use bravebot_listener::registry::Registry;
use bravebot_listener::server::{Listener, Service};
use std::io;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::Arc;

fn grant_word(grant: Grant) -> &'static str {
    match grant {
        Grant::Read => "read",
        Grant::Control => "control",
    }
}

/// What serves a paired device's connections, and what the person's `approve` reaches. The host
/// process gives the host's own ([`crate::device_host::Hosted`]).
pub trait Devices: Service {
    /// Let the connected device named `device` see the session `session` again, which went past its
    /// ceiling, or say why not.
    fn approve(&self, device: &str, session: &str) -> Result<Approval, String>;
    /// The sessions the connected device named `device` is stopped for. None for a device that is
    /// not connected.
    fn stopped_in(&self, device: &str) -> Vec<String>;
    /// The sessions in its workspace that the connected device named `device` is not attached to
    /// and may not join, as a device that connected again after it was stopped is kept out of them.
    fn kept_out_of(&self, device: &str) -> Vec<String>;
}

/// What approving a device for a session did.
#[derive(Debug, PartialEq, Eq)]
pub enum Approval {
    /// It was stopped there, and is sent the session again.
    SentAgain,
    /// It was kept out, and may join the session now.
    MayJoin,
}

/// Where the host's words about a pairing go.
pub type Say = Arc<dyn Fn(&str) + Send + Sync>;

/// Something the host says in answer to a command.
#[derive(Debug, PartialEq, Eq)]
pub enum Said {
    /// A line, which the host puts its own name before.
    Line(String),
    /// Lines drawn to be seen together, such as a QR code, which are written as they are.
    Block(String),
}

/// A running listener with what the person's commands act on.
pub struct Link {
    listener: Listener,
    registry: Arc<Registry>,
    invitations: Arc<Invitations>,
    workspaces: Vec<PathBuf>,
    draws_codes: bool,
    ceiling_of: CeilingOf,
    devices: Arc<dyn Devices>,
    machine: Arc<dyn Machine>,
}

/// The scope a new session in a workspace would hold now, which a device paired on it is approved
/// for, or `None` where it cannot be read. The host gives it from its own bridge.
pub type CeilingOf = Arc<dyn Fn(&Path) -> Option<Scope> + Send + Sync>;

/// Why the listener did not start.
#[derive(Debug)]
pub enum StartError {
    /// The address names every interface, which is not one address.
    Unspecified,
    /// The system would not make a key.
    Key,
    /// The address could not be bound.
    Bind(io::Error),
}

impl std::fmt::Display for StartError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unspecified => f.write_str("--listen names one address and not every interface"),
            Self::Key => f.write_str("the system could not make a key for the listener"),
            Self::Bind(error) => write!(f, "cannot listen: {error}"),
        }
    }
}

impl Link {
    /// Listen on `address`, which names one interface. `workspaces` are the directories a device
    /// may be given a grant on. `draws_codes` is whether the person's terminal can show a QR code.
    /// What the host has to say about a pairing as it goes is given to `say`. `ceiling_of` gives
    /// the limits a device paired on a workspace is approved for, and `devices` serves each paired
    /// device's connection. `machine` gives the facts the readiness check reads ([`Link::check`]).
    pub fn start(
        address: SocketAddr,
        workspaces: &[PathBuf],
        draws_codes: bool,
        say: Say,
        ceiling_of: CeilingOf,
        devices: Arc<dyn Devices>,
        machine: Arc<dyn Machine>,
    ) -> Result<Self, StartError> {
        if address.ip().is_unspecified() {
            return Err(StartError::Unspecified);
        }
        let identity = Identity::generate("bravebot-host").map_err(|_| StartError::Key)?;
        let registry = Arc::new(Registry::new());
        let announce = Arc::new(move |announcement: &Announcement| say(&announced(announcement)));
        let invitations = Arc::new(Invitations::system(Arc::clone(&registry), announce));
        let listener = Listener::start(
            address,
            &identity,
            Arc::clone(&registry),
            Arc::clone(&invitations),
            Arc::clone(&devices) as Arc<dyn Service>,
            Limits::for_this_build(),
        )
        .map_err(StartError::Bind)?;
        Ok(Self {
            listener,
            registry,
            invitations,
            workspaces: workspaces
                .iter()
                .filter_map(|workspace| workspace.canonicalize().ok())
                .collect(),
            draws_codes,
            ceiling_of,
            devices,
            machine,
        })
    }

    /// The address devices connect to.
    pub fn address(&self) -> SocketAddr {
        self.listener.address()
    }

    /// The hash of the host's key, which an invitation tells a phone to pin.
    pub fn key_hash(&self) -> KeyHash {
        self.listener.key_hash()
    }

    /// What the host says when it starts listening.
    pub fn listening(&self) -> String {
        format!(
            "listening on {}, host key {}",
            self.address(),
            invitation::spoken(&self.key_hash())
        )
    }

    /// What the host says about whether a phone could reach it: the readiness check, in lines that
    /// each begin `check:`. It runs when the host starts listening, before each invitation and on
    /// the person's `check`, and changes nothing on this machine ([`readiness::report`]).
    pub fn check(&self) -> Vec<String> {
        readiness::report(self.address(), self.machine.as_ref())
    }

    /// Stop accepting, close the window and end every connection.
    pub fn stop(&self) {
        self.listener.stop();
    }

    /// What the person typed, if it is a command about devices, and what to say in answer. `None`
    /// where the line is not one.
    pub fn command(&self, line: &str) -> Option<Vec<Said>> {
        let mut words = line.split_whitespace();
        let rest: Vec<&str> = words.clone().skip(1).collect();
        match words.next()? {
            "pair" => Some(self.pair(&rest)),
            "confirm" => Some(vec![Said::Line(self.confirm(&rest))]),
            "devices" => Some(self.devices().into_iter().map(Said::Line).collect()),
            "revoke" => Some(vec![Said::Line(self.revoke(&rest))]),
            "approve" => Some(vec![Said::Line(self.approve(&rest))]),
            "check" if rest.is_empty() => Some(self.check().into_iter().map(Said::Line).collect()),
            "check" => Some(vec![Said::Line("type `check` alone".to_string())]),
            _ => None,
        }
    }

    /// The workspace a pairing covers: the one the person named, or the only one the host has when
    /// they named none.
    fn workspace_for(&self, named: Option<&str>) -> Result<PathBuf, String> {
        let canonical = named.map(|named| Path::new(named).canonicalize().ok());
        match (canonical, self.workspaces.as_slice()) {
            (None, [only]) => Ok(only.clone()),
            (None, _) => Err(format!(
                "name a workspace: {}",
                workspace_list(&self.workspaces)
            )),
            (Some(Some(path)), workspaces) if workspaces.contains(&path) => Ok(path),
            (Some(_), workspaces) => Err(format!(
                "{} is not one of the host's workspaces: {}",
                named.unwrap_or_default(),
                workspace_list(workspaces)
            )),
        }
    }

    /// `pair NAME read|control [WORKSPACE]`: open the window and show the invitation.
    fn pair(&self, arguments: &[&str]) -> Vec<Said> {
        const USAGE: &str = "type `pair NAME read|control [WORKSPACE]`, where NAME is 1 to 32 of a-z, 0-9 and -, and WORKSPACE is one of the host's --workspace directories, which can be left out where the host has one";
        let line = |text: String| vec![Said::Line(text)];
        let (name, grant, workspace) = match arguments {
            [name, grant] => (name, grant, None),
            [name, grant, workspace] => (name, grant, Some(*workspace)),
            _ => return line(USAGE.to_string()),
        };
        let grant = match *grant {
            "read" => Grant::Read,
            "control" => Grant::Control,
            _ => return line(USAGE.to_string()),
        };
        let workspace = match self.workspace_for(workspace) {
            Ok(workspace) => workspace,
            Err(refusal) => return line(format!("{refusal}; {USAGE}")),
        };
        let Some(ceiling) = (self.ceiling_of)(&workspace) else {
            return line(format!(
                "not opened: the limits of a session on {} cannot be read now; type the pair again",
                workspace.display()
            ));
        };
        let shown = limits(&ceiling);
        // Before the window opens and the invitation is shown, since a pairing that cannot connect
        // wastes the window.
        let readiness = self.check();
        let opened = match self.invitations.open(Terms {
            name: (*name).to_string(),
            grant,
            workspace: workspace.clone(),
            ceiling,
        }) {
            Ok(opened) => opened,
            Err(error) => return line(format!("not opened: {error}")),
        };
        let link = invitation::link(&self.key_hash(), &[self.address()], &opened.secret);
        let mut said: Vec<Said> = readiness.into_iter().map(Said::Line).collect();
        said.push(Said::Line(format!(
            "pairing {name} with {} on {}: scan this on the phone within {} seconds, then type the code the phone shows as `confirm CODE`",
            grant_word(grant),
            workspace.display(),
            opened.lifetime.as_secs()
        )));
        said.push(Said::Line(format!(
            "typing the code also approves these limits for {name}, and agrees {name} may show what a session there shows you, with what bravebot marks as from somewhere nobody vouched for shown as a placeholder, though file names may still show; a session that goes past the limits stops reaching {name} until you approve it again:"
        )));
        said.extend(
            shown
                .into_iter()
                .map(|limit| Said::Line(format!("  {limit}"))),
        );
        if self.draws_codes
            && let Ok(code) = bravebot_qr::Code::encode(link.as_bytes())
        {
            said.push(Said::Block(bravebot_qr::render(&code)));
        }
        said.push(Said::Line(format!(
            "or type this link on the phone: {link}"
        )));
        said
    }

    /// `confirm CODE`: the code the phone shows.
    fn confirm(&self, arguments: &[&str]) -> String {
        let [code] = arguments else {
            return "type `confirm CODE`, with the code the phone shows".to_string();
        };
        match self.invitations.confirm(code) {
            Ok(name) => format!("paired {name}"),
            Err(error) => error.to_string(),
        }
    }

    /// `revoke NAME`: remove a device and end its connection.
    fn revoke(&self, arguments: &[&str]) -> String {
        let [name] = arguments else {
            return "type `revoke NAME`, with the name of a device".to_string();
        };
        match self.registry.revoke(name) {
            Ok(_) => format!("revoked {name}; its connection is ended"),
            Err(error) => format!("{error}: {name}"),
        }
    }

    /// `approve NAME SESSION`: let the device see a session that went past its ceiling. It is held to
    /// what the session reaches now in that session alone, and every other session is still measured
    /// against its ceiling.
    fn approve(&self, arguments: &[&str]) -> String {
        let [name, session] = arguments else {
            return "type `approve NAME SESSION`, with the name of a device and a session `devices` lists it as stopped in or kept out of".to_string();
        };
        if !self
            .registry
            .devices()
            .iter()
            .any(|(_, device)| device.name == *name)
        {
            return format!("no device has that name: {name}");
        }
        match self.devices.approve(name, session) {
            Ok(Approval::SentAgain) => format!(
                "approved {name} for {} as it stands; {name} is sent the session again",
                drawn(session)
            ),
            Ok(Approval::MayJoin) => format!(
                "approved {name} for {} as it stands; {name} may join it now",
                drawn(session)
            ),
            Err(why) => format!("{name} is not approved for {}: {why}", drawn(session)),
        }
    }

    /// `devices`: each device paired, with its grant and whether it is connected.
    fn devices(&self) -> Vec<String> {
        let devices = self.registry.devices();
        if devices.is_empty() {
            return vec!["no device is paired".to_string()];
        }
        devices
            .iter()
            .flat_map(|(key, device)| {
                let about = format!(
                    "{} {} {} {} key {}",
                    device.name,
                    grant_word(device.grant),
                    device.workspace.display(),
                    if self.registry.is_connected(key) {
                        "connected"
                    } else {
                        "not connected"
                    },
                    invitation::spoken(key)
                );
                let held_back = |sessions: Vec<String>, how: &str| {
                    (!sessions.is_empty()).then(|| {
                        format!(
                            "  {how} {}, until you type `approve {} SESSION`",
                            sessions.join(", "),
                            device.name
                        )
                    })
                };
                let stopped = held_back(self.devices.stopped_in(&device.name), "stopped in");
                let kept_out = held_back(self.devices.kept_out_of(&device.name), "kept out of");
                std::iter::once(about).chain(stopped).chain(kept_out).chain(
                    limits(&device.ceiling)
                        .into_iter()
                        .map(|limit| format!("  {limit}")),
                )
            })
            .collect()
    }
}

/// The limits a ceiling sets, one line each, in plain words. A list with nothing in it is named in
/// one line at the end.
fn limits(scope: &Scope) -> Vec<String> {
    // Names every field with no `..`, so a field added to `Scope` stops the build here until it is
    // shown.
    let Scope {
        project,
        directories,
        trusted,
        distrusted,
        undecided,
        programs,
        exposed,
        mcp_servers,
        references,
        skill_directories,
        checkouts,
        language_servers,
        standing_answers,
        allow,
        ask,
        deny,
        confinement,
        approvals,
        reads_stay_in_workspace,
        auto_vetting,
        confined_lines,
    } = scope;
    let mut lines = vec![
        format!("{}: {}", Field::Project.name(), drawn(project)),
        format!(
            "{}: {}",
            Field::Confinement.name(),
            confinement_words(*confinement)
        ),
        format!(
            "{}: {}",
            Field::Approvals.name(),
            approvals_word(*approvals)
        ),
        format!(
            "{}: {}",
            Field::ReadsStayInWorkspace.name(),
            yes_or_no(*reads_stay_in_workspace)
        ),
        format!(
            "{}: {}",
            Field::AutoVetting.name(),
            on_or_off(*auto_vetting)
        ),
        format!(
            "{}: {}",
            Field::ConfinedLines.name(),
            yes_or_no(*confined_lines)
        ),
    ];
    let mut empty = Vec::new();
    for (field, keys) in [
        (Field::Directories, directories),
        (Field::Trusted, trusted),
        (Field::Distrusted, distrusted),
        (Field::Undecided, undecided),
        (Field::Programs, programs),
        (Field::Exposed, exposed),
        (Field::McpServers, mcp_servers),
        (Field::References, references),
        (Field::SkillDirectories, skill_directories),
        (Field::Checkouts, checkouts),
        (Field::LanguageServers, language_servers),
        (Field::StandingAnswers, standing_answers),
        (Field::Allow, allow),
        (Field::Ask, ask),
        (Field::Deny, deny),
    ] {
        if keys.is_empty() {
            empty.push(field.name());
        } else {
            // A line for each key, so a key cannot be drawn to look like two.
            for key in keys {
                lines.push(format!("{}: {}", field.name(), drawn(key)));
            }
        }
    }
    if !empty.is_empty() {
        lines.push(format!("none of {}", empty.join(", ")));
    }
    lines
}

/// A key of a ceiling as the host's terminal shows it: the characters of ASCII that print and a
/// space, except a backslash, and every other character written as `\u{..}`. A rule or a server's
/// name can come from a settings file in the checkout, which nobody typed on the host, so it must
/// not be able to move the cursor, rewrite the lines around it, or spell an escape it does not hold.
fn drawn(key: &str) -> String {
    let mut out = String::with_capacity(key.len());
    for character in key.chars() {
        if (character.is_ascii_graphic() && character != '\\') || character == ' ' {
            out.push(character);
        } else {
            out.push_str(&format!("\\u{{{:x}}}", u32::from(character)));
        }
    }
    out
}

fn confinement_words(confinement: Confinement) -> String {
    let reads = match confinement.reads {
        Reads::Listed => "reads only what each program's profile lists",
        Reads::Machine => "reads the machine except the credential table",
        Reads::Unconfined => "reads everything",
    };
    let writes = match confinement.writes {
        Writes::Nothing => "writes nothing in the session's directories",
        Writes::Session => "writes the session's directories",
        Writes::Unconfined => "writes anywhere",
    };
    format!("{reads}, {writes}")
}

fn approvals_word(approvals: Approvals) -> &'static str {
    match approvals {
        Approvals::Plan => "plan, which writes nothing",
        Approvals::Ask => "ask, which asks before every effect",
        Approvals::AcceptEdits => "accept edits, which writes without asking",
        Approvals::Auto => "auto, which writes and runs confined programs on a classifier's word",
        Approvals::AcceptRuns => "accept runs, which writes and runs programs without asking",
        Approvals::Bypass => "bypass, which asks nothing",
    }
}

fn yes_or_no(value: bool) -> &'static str {
    if value { "yes" } else { "no" }
}

fn on_or_off(value: bool) -> &'static str {
    if value { "on" } else { "off" }
}

fn workspace_list(workspaces: &[PathBuf]) -> String {
    let named: Vec<String> = workspaces
        .iter()
        .map(|workspace| workspace.display().to_string())
        .collect();
    if named.is_empty() {
        "the host has none".to_string()
    } else {
        named.join(", ")
    }
}

/// What the host says of something that happened in a pairing. A phone's own words are drawn so
/// that they cannot change the lines around them.
fn announced(announcement: &Announcement) -> String {
    match announcement {
        Announcement::Asking { name, label } => {
            let who = label.as_deref().map_or_else(
                || "a phone".to_string(),
                |label| format!("a phone calling itself \"{}\"", invitation::escaped(label)),
            );
            format!("{who} is asking to pair as {name}; type the code it shows as `confirm CODE`")
        }
        Announcement::Paired { name } => format!("{name} is paired"),
        Announcement::Ended { name } => format!("the pairing of {name} ended without a device"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bravebot_listener::registry::Device;
    use bravebot_listener::server::{Outbox, Serving};
    use std::sync::Mutex;

    fn device(grant: Grant) -> Device {
        Device {
            name: "kitchen-phone".into(),
            grant,
            workspace: PathBuf::from("/work"),
            ceiling: bravebot_listener::registry::narrow_ceiling("/work"),
        }
    }

    /// Serves no connection, says each device is stopped in `stopped`, and records each approval.
    #[derive(Default)]
    struct Stub {
        stopped: Vec<String>,
        kept_out: Vec<String>,
        approved: Mutex<Vec<(String, String)>>,
    }

    impl Service for Stub {
        fn open(&self, _device: &Device, _outbox: Outbox) -> Option<Box<dyn Serving + '_>> {
            None
        }
    }

    impl Devices for Stub {
        fn approve(&self, device: &str, session: &str) -> Result<Approval, String> {
            let approval = if self.stopped.iter().any(|stopped| stopped == session) {
                Approval::SentAgain
            } else if self.kept_out.iter().any(|kept| kept == session) {
                Approval::MayJoin
            } else {
                return Err("that connection is not stopped for that session".into());
            };
            self.approved
                .lock()
                .unwrap()
                .push((device.to_string(), session.to_string()));
            Ok(approval)
        }

        fn stopped_in(&self, _device: &str) -> Vec<String> {
            self.stopped.clone()
        }

        fn kept_out_of(&self, _device: &str) -> Vec<String> {
            self.kept_out.clone()
        }
    }

    /// A phone's own words are drawn so they cannot rewrite the host's line, and the host says what
    /// the person has to type without saying the code.
    #[test]
    fn what_the_host_says_of_a_phone_is_drawn_escaped() {
        let said = announced(&Announcement::Asking {
            name: "one".into(),
            label: Some("\u{1b}[2J\npaired kitchen-phone".into()),
        });
        assert!(!said.contains('\u{1b}'));
        assert!(!said.contains('\n'));
        assert!(said.contains("\\u{1b}[2J\\u{a}paired kitchen-phone"));
        assert!(said.ends_with("as `confirm CODE`"));
        assert!(
            announced(&Announcement::Asking {
                name: "one".into(),
                label: None
            })
            .starts_with("a phone is asking")
        );
    }

    /// A machine the readiness check reads nothing from.
    struct Nothing;

    impl Machine for Nothing {
        fn platform(&self) -> readiness::Platform {
            readiness::Platform::Other
        }
        fn program(&self) -> Option<PathBuf> {
            None
        }
        fn mac_firewall(&self, _program: &Path) -> readiness::MacFirewall {
            readiness::MacFirewall::Unreadable
        }
        fn tailscale(&self) -> readiness::Tailscale {
            readiness::Tailscale::NotFound
        }
    }

    fn link_over(workspaces: &[PathBuf]) -> Link {
        Link::start(
            "127.0.0.1:0".parse().unwrap(),
            workspaces,
            false,
            Arc::new(|_| {}),
            Arc::new(|workspace: &Path| {
                Some(bravebot_listener::registry::narrow_ceiling(
                    &workspace.display().to_string(),
                ))
            }),
            Arc::new(Stub::default()),
            Arc::new(Nothing),
        )
        .unwrap()
    }

    fn said_lines(said: Vec<Said>) -> Vec<String> {
        said.into_iter()
            .filter_map(|said| match said {
                Said::Line(line) => Some(line),
                Said::Block(_) => None,
            })
            .collect()
    }

    /// A host with one workspace pairs a device on it without being told which, and a host with
    /// several asks, and names them.
    #[test]
    fn the_workspace_can_be_left_out_only_where_the_host_has_one() {
        let first = tempfile::tempdir().unwrap();
        let second = tempfile::tempdir().unwrap();
        let first_path = first.path().canonicalize().unwrap();

        let one = link_over(&[first.path().to_path_buf()]);
        let said = said_lines(one.command("pair kitchen-phone read").unwrap());
        let invitation = said
            .iter()
            .find(|line| line.starts_with("pairing "))
            .unwrap();
        assert!(
            invitation.starts_with(&format!(
                "pairing kitchen-phone with read on {}",
                first_path.display()
            )),
            "{said:?}"
        );
        one.stop();

        let two = link_over(&[first.path().to_path_buf(), second.path().to_path_buf()]);
        let said = said_lines(two.command("pair kitchen-phone read").unwrap());
        assert_eq!(said.len(), 1);
        assert!(said[0].starts_with("name a workspace: "), "{said:?}");
        assert!(said[0].contains(&first_path.display().to_string()));
        assert!(said[0].contains(&second.path().canonicalize().unwrap().display().to_string()));
        two.stop();
    }

    /// A machine whose macOS firewall blocks the host, so the check has a problem to say.
    struct Blocking;

    impl Machine for Blocking {
        fn platform(&self) -> readiness::Platform {
            readiness::Platform::Macos
        }
        fn program(&self) -> Option<PathBuf> {
            Some(PathBuf::from("/opt/bravebot-host"))
        }
        fn mac_firewall(&self, _program: &Path) -> readiness::MacFirewall {
            readiness::MacFirewall::Blocked
        }
        fn tailscale(&self) -> readiness::Tailscale {
            readiness::Tailscale::NotFound
        }
    }

    fn link_on_a_blocking_machine(workspace: &Path, address: &str) -> Link {
        Link::start(
            address.parse().unwrap(),
            &[workspace.to_path_buf()],
            false,
            Arc::new(|_| {}),
            Arc::new(|_: &Path| Some(bravebot_listener::registry::narrow_ceiling("\"/w\""))),
            Arc::new(Stub::default()),
            Arc::new(Blocking),
        )
        .unwrap()
    }

    /// `check` says what the machine's answers make of the host's address, on the host's own lines,
    /// and takes no argument. `check` is no command a device is offered, so it is only the host's.
    #[test]
    fn check_reports_the_machines_answers_for_the_hosts_address() {
        let workspace = tempfile::tempdir().unwrap();
        let link = link_over(&[workspace.path().to_path_buf()]);
        let said = said_lines(link.command("check").unwrap());
        assert_eq!(said, link.check());
        assert!(
            said[0].starts_with("check: problem: the host's address is 127.0.0.1:"),
            "{said:?}"
        );
        assert_eq!(
            said_lines(link.command("check now").unwrap()),
            ["type `check` alone"]
        );
        link.stop();
    }

    /// The check is said before the invitation, so a firewall that blocks the host is seen before
    /// the person spends the pairing window, and a pair that is refused says nothing of it.
    #[test]
    fn a_pair_says_the_check_before_the_invitation() {
        let workspace = tempfile::tempdir().unwrap();
        let link = link_on_a_blocking_machine(workspace.path(), "127.0.0.1:0");
        let said = said_lines(link.command("pair kitchen-phone read").unwrap());
        let checked = link.check().len();
        assert_eq!(said[..checked], link.check()[..]);
        assert!(
            said[checked].starts_with("pairing kitchen-phone with read"),
            "{said:?}"
        );

        let refused = said_lines(link.command("pair BAD read").unwrap());
        assert!(
            refused.iter().all(|line| !line.starts_with("check:")),
            "{refused:?}"
        );
        link.stop();
    }

    /// A directory that is not one of the host's is refused with the ones that are.
    #[test]
    fn a_workspace_the_host_was_not_given_is_refused_with_the_ones_it_has() {
        let given = tempfile::tempdir().unwrap();
        let other = tempfile::tempdir().unwrap();
        let link = link_over(&[given.path().to_path_buf()]);
        let said = said_lines(
            link.command(&format!(
                "pair kitchen-phone read {}",
                other.path().display()
            ))
            .unwrap(),
        );
        assert_eq!(said.len(), 1);
        assert!(
            said[0].contains("is not one of the host's workspaces: "),
            "{said:?}"
        );
        assert!(said[0].contains(&given.path().canonicalize().unwrap().display().to_string()));
        link.stop();
    }

    fn link_with(workspace: &Path, ceiling_of: CeilingOf) -> Link {
        Link::start(
            "127.0.0.1:0".parse().unwrap(),
            &[workspace.to_path_buf()],
            false,
            Arc::new(|_| {}),
            ceiling_of,
            Arc::new(Stub::default()),
            Arc::new(Nothing),
        )
        .unwrap()
    }

    /// A ceiling with something in every list, so each one is shown.
    fn full_ceiling() -> Scope {
        let mut ceiling = bravebot_listener::registry::narrow_ceiling("\"/work\"");
        for (at, list) in [
            &mut ceiling.directories,
            &mut ceiling.trusted,
            &mut ceiling.distrusted,
            &mut ceiling.undecided,
            &mut ceiling.programs,
            &mut ceiling.exposed,
            &mut ceiling.mcp_servers,
            &mut ceiling.references,
            &mut ceiling.skill_directories,
            &mut ceiling.checkouts,
            &mut ceiling.language_servers,
            &mut ceiling.standing_answers,
            &mut ceiling.allow,
            &mut ceiling.ask,
            &mut ceiling.deny,
        ]
        .into_iter()
        .enumerate()
        {
            list.push(format!("key-{at}"));
        }
        ceiling
    }

    /// Every field of the ceiling is shown with what it holds, each under the name a suspension
    /// gives it, so the person approves limits they have seen. A field added to `Scope` stops the
    /// build in `limits` until it is shown, and this fails where one is shown under no name.
    #[test]
    fn every_field_of_a_ceiling_is_shown_under_its_name() {
        let shown = limits(&full_ceiling()).join("\n");
        for field in Field::ALL {
            assert!(
                shown.contains(field.name()),
                "{} is not shown",
                field.name()
            );
        }
        for at in 0..15 {
            assert!(
                shown.contains(&format!("key-{at}")),
                "key-{at} is not shown"
            );
        }
        assert!(!shown.contains("none of"), "{shown}");
        let narrow = limits(&bravebot_listener::registry::narrow_ceiling("\"/work\"")).join("\n");
        assert!(
            narrow.contains("none of the open directories, the trusted paths"),
            "{narrow}"
        );
        assert!(
            narrow.contains("the permission mode: plan, which writes nothing"),
            "{narrow}"
        );
    }

    /// A key that holds a control character, as a rule a checkout's settings file wrote can, is
    /// drawn with it written out, so it cannot move the cursor or start a line of its own. A
    /// backslash is written out too, so a key cannot spell an escape it does not hold, and a key
    /// that holds a comma is one line, so it cannot look like two keys.
    #[test]
    fn a_key_in_a_ceiling_is_drawn_without_anything_that_could_rewrite_the_line() {
        let mut ceiling = bravebot_listener::registry::narrow_ceiling("\"/work\"");
        ceiling.allow = vec!["run(x)\u{1b}[2J\nyou approved bypass".into()];
        let shown = limits(&ceiling);
        assert!(
            shown
                .iter()
                .all(|line| !line.contains('\u{1b}') && !line.contains('\n'))
        );
        assert!(
            shown
                .iter()
                .any(|line| line.contains("run(x)\\u{1b}[2J\\u{a}you approved bypass"))
        );
        assert!(
            shown.iter().any(|line| line.contains("\"/work\"")),
            "{shown:?}"
        );

        ceiling.allow = vec!["x, Read(/notes/**)".into(), "a literal \\u{a}".into()];
        let shown = limits(&ceiling);
        let allowed: Vec<&String> = shown
            .iter()
            .filter(|line| line.starts_with("the allow rules: "))
            .collect();
        assert_eq!(allowed.len(), 2, "{shown:?}");
        assert!(
            allowed
                .iter()
                .any(|line| line.ends_with(": x, Read(/notes/**)"))
        );
        assert!(
            allowed
                .iter()
                .any(|line| line.ends_with(": a literal \\u{5c}u{a}")),
            "{shown:?}"
        );
    }

    /// `pair` shows the limits a new session in the workspace would have, says that typing the code
    /// approves them, and a device paired from that window holds them, which `devices` shows.
    #[test]
    fn pairing_shows_the_limits_the_code_approves_and_devices_lists_them() {
        let workspace = tempfile::tempdir().unwrap();
        let link = link_with(workspace.path(), Arc::new(|_: &Path| Some(full_ceiling())));
        let said = said_lines(link.command("pair kitchen-phone read").unwrap());
        let text = said.join("\n");
        assert!(
            text.contains("typing the code also approves these limits for kitchen-phone"),
            "{text}"
        );
        assert!(
            text.contains("agrees kitchen-phone may show what a session there shows you"),
            "{text}"
        );
        assert!(text.contains("  the programs vouched for: key-4"), "{text}");
        let before_link = text.split("or type this link").next().unwrap();
        assert!(
            before_link.contains("the sandbox mode:"),
            "the limits come after the link: {text}"
        );

        link.registry.admit([7; 32], device(Grant::Read)).unwrap();
        let listed = link.devices().join("\n");
        assert!(
            listed.contains("kitchen-phone read /work not connected"),
            "{listed}"
        );
        assert!(
            listed.contains("  the project directory: /work"),
            "{listed}"
        );
    }

    /// Where the limits of a session in the workspace cannot be read, no window opens, since a
    /// device would otherwise be paired with limits nobody was shown.
    #[test]
    fn no_window_opens_where_the_limits_cannot_be_read() {
        let workspace = tempfile::tempdir().unwrap();
        let link = link_with(workspace.path(), Arc::new(|_: &Path| None));
        let said = said_lines(link.command("pair kitchen-phone read").unwrap());
        assert_eq!(said.len(), 1, "{said:?}");
        assert!(
            said[0].starts_with("not opened: the limits of a session on"),
            "{said:?}"
        );
        assert!(!link.invitations.is_open());
    }

    /// `approve NAME SESSION` reaches what serves the devices for a device the person paired, and
    /// says what came of it; a name no device has, and a line without both words, change nothing.
    /// `devices` lists the sessions a device is stopped in, with what to type.
    #[test]
    fn approve_reaches_the_devices_and_devices_lists_where_each_is_stopped() {
        let workspace = tempfile::tempdir().unwrap();
        let stub = Arc::new(Stub {
            stopped: vec!["s3".into()],
            kept_out: vec!["s5".into()],
            ..Stub::default()
        });
        let link = Link::start(
            "127.0.0.1:0".parse().unwrap(),
            &[workspace.path().to_path_buf()],
            false,
            Arc::new(|_| {}),
            Arc::new(|_: &Path| None),
            Arc::clone(&stub) as Arc<dyn Devices>,
            Arc::new(Nothing),
        )
        .unwrap();
        link.registry.admit([7; 32], device(Grant::Read)).unwrap();

        let listed = link.devices().join("\n");
        assert!(
            listed.contains("  stopped in s3, until you type `approve kitchen-phone SESSION`"),
            "{listed}"
        );
        assert!(
            listed.contains("  kept out of s5, until you type `approve kitchen-phone SESSION`"),
            "{listed}"
        );
        assert_eq!(
            said_lines(link.command("approve kitchen-phone s3").unwrap()),
            ["approved kitchen-phone for s3 as it stands; kitchen-phone is sent the session again"]
        );
        assert_eq!(
            said_lines(link.command("approve kitchen-phone s5").unwrap()),
            ["approved kitchen-phone for s5 as it stands; kitchen-phone may join it now"]
        );
        let refused = said_lines(link.command("approve kitchen-phone s4").unwrap());
        assert_eq!(
            refused,
            [
                "kitchen-phone is not approved for s4: that connection is not stopped for that session"
            ]
        );
        let unknown = said_lines(link.command("approve nobody s3").unwrap());
        assert_eq!(unknown, ["no device has that name: nobody"]);
        let usage = said_lines(link.command("approve kitchen-phone").unwrap());
        assert!(
            usage[0].starts_with("type `approve NAME SESSION`"),
            "{usage:?}"
        );
        assert_eq!(
            *stub.approved.lock().unwrap(),
            [
                ("kitchen-phone".to_string(), "s3".to_string()),
                ("kitchen-phone".to_string(), "s5".to_string())
            ]
        );
    }
}
