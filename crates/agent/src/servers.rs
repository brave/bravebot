//! The MCP servers a session starts with (SERVERS-2, SERVERS-4, SERVERS-6, SERVERS-10, SERVERS-12).
//!
//! A checkout names the aliases it wants, and naming one grants nothing. Each resolves against the
//! person's own declarations; one the machine's managed layer keeps from starting, by the host it
//! reaches or the command it runs, goes no further in any mode, and the rest are put to the person
//! where no answer of theirs covers the declaration they resolve to, and started confined (MCP-3)
//! holding the variables they name and no others (MCP-9). A declared alias nothing requested is not
//! started.
//!
//! A server's handshake is its `initialize` and then its `tools/list`, and the list is held as the
//! one labelled text it arrived as: nothing of it reaches the planner until a person has read it at
//! the start of a turn and said yes (SERVERS-8). A session holds the servers it started, their lists, and a grant naming each.
//!
//! The two questions a session puts while it starts its servers, whether to use one (SERVERS-4) and
//! whether one moved where its reply pointed (SERVERS-11), go to an [`Asker`]. A [`Person`] at a
//! terminal is one, and a front end with its own screen is another.

use crate::SessionScratch;
use crate::confine::developer_directory;
use crate::confirm::MoveRequest;
use crate::mcp::{Connection, Session, Unmoved, managed_refusal, shown, unreadable};
use crate::plugin_servers::{self, Listed, PluginServers, Stop};
use crate::workspace::leads_to_a_network_path;
use bravebot_config::mcp::{
    self, Approvals, ChoiceArguments, Declaration, Declarations, Digest, Problem, Projects,
    Timeouts,
};
use bravebot_config::sandbox_network::Hosts;
use bravebot_config::{Managed, Server};
use bravebot_core::capability::{Capability, CapabilitySet, ServerAlias};
use bravebot_core::event::RecordingSink;
use bravebot_core::policy::{Policy, ReleasePlan, Routing};
use bravebot_core::value::Labelled;
use bravebot_i18n::t;
use bravebot_mcp::{HttpServer, McpError, McpResult, PromptListing, StdioServer};
use bravebot_sandbox::base::{Prelude, base};
use bravebot_sandbox::policy::{Capabilities, SandboxPolicy};
use bravebot_sandbox::{Stream, Variables};
use std::ffi::{OsStr, OsString};
use std::io::{BufRead, IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::{Duration, Instant};

/// How much longer than its three handshake requests' startup bounds a server's thread is waited for.
///
/// A server's requests end at that bound and say so, which is a reason worth giving a person. The
/// wait for its thread ends later, so a handshake that was stuck somewhere no request bound
/// reaches, a name that will not resolve for one, is still given up on.
const HANDSHAKE_SLACK: Duration = Duration::from_secs(5);

#[cfg(unix)]
mod openshell;
#[cfg(test)]
mod plugin_tests;
mod policy_view;
#[cfg(test)]
mod recipe_tests;
mod runner;

#[cfg(all(unix, test))]
use openshell::{OPENSHELL_LEDGER, openshell_policy_directory};
#[cfg(unix)]
use openshell::{
    OpenShellFields, OpenShellPlaces, start_and_handshake_in_openshell, sweep_openshell,
};
use policy_view::nameable;

/// [`nameable`] for a worker's policy, which has no view of it to show.
pub(crate) fn nameable_for_a_worker(
    alias: &str,
    policy: SandboxPolicy,
    granted: &Capabilities,
) -> (SandboxPolicy, Option<String>) {
    let (policy, _, note) = nameable(alias, policy, granted);
    (policy, note)
}
pub use policy_view::{Access, EffectivePolicy, PolicyEgress, PolicyRow};
use runner::{Unpinned, fetches};

/// Who answers for a server no answer of the person's covers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Asking {
    /// Whoever the [`Asker`] reaches, where somebody is there.
    Person,
    /// Nobody: a one-shot run is not a conversation.
    OneShot,
    /// The command line said to answer every permission question yes (SERVERS-13).
    Bypass,
}

/// What a session reached, and what it has to say about the rest.
pub struct Reached {
    /// The servers started, or `None` where none was.
    session: Option<Session>,
    /// A line for each requested server that is not reached, and each answer that could not be
    /// kept, in the order they arose.
    pub notes: Vec<String>,
}

impl Reached {
    /// The aliases started, in order.
    pub fn aliases(&self) -> Vec<String> {
        self.session
            .as_ref()
            .map(Session::aliases)
            .unwrap_or_default()
    }

    /// Whether any process the session started is confined, which a local server is and a
    /// remote one is not.
    pub fn confined(&self) -> bool {
        self.session.as_ref().is_some_and(Session::confined)
    }

    /// The servers started, their lists and a grant naming each, for the turns to settle and call.
    pub fn session(&self) -> Option<Session> {
        self.session.clone()
    }
}

/// Where the files are, and whether this run may write them.
pub struct Home {
    /// The state directory, or `None` where the platform names no profile directory.
    pub directory: Option<PathBuf>,
    /// Whether anything may be written into it, which an incognito session answers no.
    pub writable: bool,
}

/// Whoever answers the questions a session puts while it starts its servers.
///
/// Only a yes starts or moves anything, so an asker with nobody behind it answers no to both.
pub trait Asker {
    /// Whether anybody is there to answer. Where nobody is, neither question is put.
    fn anybody_there(&self) -> bool;

    /// Whether this asker's front end draws a server's form and reads the answer, which is what a
    /// server approved here is told at its handshake it may ask for (SERVERS-28). Somebody being there
    /// to approve a start is not enough: the desktop and the editor have somebody and no form card.
    /// The default is no, so an asker written without a thought for forms offers none.
    fn can_put_a_form(&self) -> bool {
        false
    }

    /// SERVERS-4's question about one server.
    fn ask_to_start(&mut self, question: &Question<'_>) -> Answer;

    /// SERVERS-11's question about a remote server whose handshake was redirected. Whether it moved.
    fn ask_to_move(&mut self, request: &MoveRequest) -> bool;

    /// Whether what this asker is told may be written into the state directory. A session in lines
    /// answers no, so nothing it was told outlives it (CLI-14).
    fn records(&self) -> bool {
        true
    }

    /// Who answers for a server now, where the start began with `given`. Read again at each
    /// server's decision, so a mode chosen while the servers start governs every decision after it
    /// and none before (MODE-8). An asker that follows a session's mode says so here
    /// ([`Asking::under`]); the rest keep `given`.
    fn asking_now(&self, given: Asking) -> Asking {
        given
    }
}

impl Asking {
    /// Who answers for a server in a session a person is at, in `mode`: bypassing answers the
    /// question about a server the person declared (SERVERS-13), and every other mode asks.
    pub fn under(mode: crate::PermissionMode) -> Self {
        match mode {
            crate::PermissionMode::Bypass => Self::Bypass,
            _ => Self::Person,
        }
    }
}

/// The other end of a question at a terminal: where an answer is read, where things are shown, and
/// whether anybody is there to give one.
pub struct Person<R, W> {
    pub answers: R,
    pub screen: W,
    pub present: bool,
}

/// Write one line to the person's screen.
pub fn say<R, W: Write>(person: &mut Person<R, W>, line: impl std::fmt::Display) {
    let _ = writeln!(person.screen, "{line}");
}

/// The aliases the settings in force request, each with the file that asked for it.
///
/// None in a safe session, where no declaration is read, so nothing is asked about and nothing
/// starts.
pub fn requested_by(settings: &bravebot_config::Settings) -> Vec<(PathBuf, String)> {
    match bravebot_core::safe::engaged() {
        true => Vec::new(),
        false => settings
            .mcp_requested()
            .map(|(file, alias)| (file.to_path_buf(), alias.to_string()))
            .collect(),
    }
}

/// Reach the servers the settings in force request for the workspace at `root`, putting a question
/// to `asker` where one is needed and somebody is there to answer it.
pub fn for_this_session<A: Asker + ?Sized>(
    settings: &bravebot_config::Settings,
    root: &Path,
    asking: Asking,
    asker: &mut A,
    diagnostics: Stream,
) -> Reached {
    let mut reached = reach_requested(requested_by(settings), root, asking, asker, diagnostics);
    // Said here because every way of starting assembles its servers through this function and puts
    // these notes in front of the person once, before the first turn.
    if bravebot_core::safe::engaged() {
        reached.notes.insert(0, t!(safe_mode_started).to_string());
    }
    reached
}

/// Start the servers called `aliases` among those the settings in force request, on the road a
/// session takes as it opens (SERVERS-4, SERVERS-8): each is resolved against the person's
/// declarations afresh, so one they have fixed since it failed is read as it is now, and the
/// question is put again where no answer of theirs covers the declaration it resolves to.
///
/// An alias the settings do not request is not started, whatever it is declared as.
pub fn reconnect<A: Asker + ?Sized>(
    settings: &bravebot_config::Settings,
    root: &Path,
    aliases: &[String],
    asking: Asking,
    asker: &mut A,
    diagnostics: Stream,
) -> Reached {
    reconnect_on(
        settings,
        root,
        aliases,
        &Machine::current(),
        asking,
        asker,
        diagnostics,
    )
}

/// As [`reconnect`], on the state directory and managed settings `machine` names, so a caller
/// that is not the person's own session can point it at a directory of its own.
pub fn reconnect_on<A: Asker + ?Sized>(
    settings: &bravebot_config::Settings,
    root: &Path,
    aliases: &[String],
    machine: &Machine,
    asking: Asking,
    asker: &mut A,
    diagnostics: Stream,
) -> Reached {
    let wanted = only_named(requested_with_plugins(settings, &machine.home), aliases);
    let project = root.canonicalize().unwrap_or_else(|_| root.to_path_buf());
    reach(
        &wanted,
        &project,
        &machine.home,
        &machine.managed,
        asking,
        asker,
        diagnostics,
    )
}

/// What a start reads of the machine it runs on: the state directory and the administrator's
/// settings.
pub struct Machine {
    pub home: Home,
    pub managed: Managed,
}

/// The aliases among `aliases` that the installed, enabled plugins carry now, which a front end
/// reaches again after [`Session::without_replaced_plugin_servers`] dropped the ones a plugin change
/// replaced (PLUGIN-9). An alias whose plugin was removed or turned off is not among them.
pub fn carried_now(aliases: &[String]) -> Vec<String> {
    carried_now_on(&Machine::current(), aliases)
}

/// As [`carried_now`], on the state directory `machine` names.
pub fn carried_now_on(machine: &Machine, aliases: &[String]) -> Vec<String> {
    plugin_requests(&machine.home, aliases)
        .into_iter()
        .map(|(_, alias)| alias)
        .collect()
}

/// The aliases among `aliases` that begin with the name of an installed plugin that is turned off on
/// `machine`. Such a plugin is not read (PLUGIN-11), so whether it still carries the alias is not
/// known until it is turned on again: a front end keeps the alias to be reached then, and does not
/// reach it meanwhile. An alias whose plugin was removed is not among them. The comparison is
/// between a name the installed record holds and the alias, and reads nothing out of a plugin.
pub fn dormant_on(machine: &Machine, aliases: &[String]) -> Vec<String> {
    let Some(directory) = machine.home.directory.as_deref() else {
        return Vec::new();
    };
    let read = PluginServers::read(directory);
    aliases
        .iter()
        .filter(|alias| {
            read.disabled().iter().any(|name| {
                alias
                    .strip_prefix(name.as_str())
                    .is_some_and(|rest| rest.starts_with(plugin_servers::SEPARATOR))
            })
        })
        .cloned()
        .collect()
}

/// What a session holds after a plugin change replaced some of its servers, and what each front end
/// says and does about the ones dropped (PLUGIN-7, PLUGIN-9). Made by [`after_a_plugin_change`].
pub struct AfterAPluginChange {
    /// The session that is left: the one given where nothing was replaced, `None` where nothing is
    /// left.
    pub session: Option<Session>,
    /// The aliases dropped that the installed, enabled plugins still carry, and those of a plugin
    /// that is turned off, whose declarations cannot be read until it is turned on again. A front end
    /// settles them again (the desktop at once, leaving the dormant ones pending, the terminal at
    /// `/mcp reconnect`).
    pub again: Vec<String>,
    /// The aliases among `again` whose plugin is turned off. `/mcp reconnect` cannot start one until
    /// the plugin is turned on, and it starts it then only if the plugin still carries it.
    pub dormant: Vec<String>,
    /// The note saying the aliases of `again` that the enabled plugins carry were stopped and how to
    /// start them, where there is one.
    pub stopped: Option<String>,
    /// The note saying the aliases among `dormant` were stopped, that the plugin is to be turned on
    /// first, and that reconnecting is for the servers it still carries, where there is one.
    pub stopped_off: Option<String>,
    /// The same note for the desktop, which has neither `/plugin enable` nor `/mcp reconnect`: the
    /// plugin is turned on in the Plugins settings, and the next turn asks about the server if the
    /// plugin still carries it.
    pub stopped_off_desktop: Option<String>,
    /// The note saying the aliases dropped that no plugin carries now were stopped, where there are
    /// any.
    pub gone: Option<String>,
}

impl AfterAPluginChange {
    /// Whether any server was dropped.
    pub fn dropped_any(&self) -> bool {
        !self.again.is_empty() || self.gone.is_some()
    }
}

/// Drop from `held` each server of a plugin that is no longer the one it was reached over
/// ([`Session::without_replaced_plugin_servers`]), split the aliases dropped into those the
/// installed, enabled plugins carry on `machine` and those they do not, and word the note for each
/// group.
///
/// The one place the terminal and the desktop do this, so the two say the same words. An alias is
/// a name a plugin's file chose, so each is drawn with [`shown`] in the notes. Nothing is asked or
/// started here: the front end decides whether to reach `again` now or leave it to the person.
pub fn after_a_plugin_change(held: &Session, machine: &Machine) -> AfterAPluginChange {
    let remaining = held.without_replaced_plugin_servers();
    if remaining.replaced.is_empty() {
        return AfterAPluginChange {
            session: remaining.session,
            again: Vec::new(),
            dormant: Vec::new(),
            stopped: None,
            stopped_off: None,
            stopped_off_desktop: None,
            gone: None,
        };
    }
    let carried = carried_now_on(machine, &remaining.replaced);
    // An alias of a plugin that is turned off is not read, so whether the plugin still carries it is
    // not known until it is turned on again. It is kept with the ones to settle again, and a front
    // end that reaches them leaves it dormant until then (PLUGIN-11).
    let dormant = dormant_on(machine, &remaining.replaced);
    let (again, gone): (Vec<String>, Vec<String>) = remaining
        .replaced
        .into_iter()
        .partition(|alias| carried.contains(alias) || dormant.contains(alias));
    // `/mcp reconnect` starts what an enabled plugin carries, so the note that points to it is for
    // those, and an alias of a plugin that is turned off is told to turn the plugin on first.
    let (dormant, carried_again): (Vec<String>, Vec<String>) = again
        .iter()
        .cloned()
        .partition(|alias| dormant.contains(alias));
    let drawn = |aliases: &[String]| {
        aliases
            .iter()
            .map(|alias| shown(alias))
            .collect::<Vec<_>>()
            .join(", ")
    };
    AfterAPluginChange {
        session: remaining.session,
        stopped: (!carried_again.is_empty())
            .then(|| t!(plugin_servers_stopped, aliases = drawn(&carried_again)).to_string()),
        stopped_off: (!dormant.is_empty())
            .then(|| t!(plugin_servers_stopped_off, aliases = drawn(&dormant)).to_string()),
        stopped_off_desktop: (!dormant.is_empty()).then(|| {
            t!(
                plugin_servers_stopped_off_desktop,
                aliases = drawn(&dormant)
            )
            .to_string()
        }),
        gone: (!gone.is_empty())
            .then(|| t!(plugin_servers_gone, aliases = drawn(&gone)).to_string()),
        again,
        dormant,
    }
}

/// Reach the servers called `aliases` among those the installed, enabled plugins carry, by the road
/// a session takes as it opens (SERVERS-4): each is resolved against what the plugin declares now,
/// and the question is put where no answer covers the declaration of the plugin's tree as it is
/// (PLUGIN-7, PLUGIN-9). What is reached is a session of its own for
/// [`Session::joined_by`]. The same road as `/mcp reconnect` takes, for a plugin's server alone, so a
/// front end that dropped a replaced server settles it again with the question the person is owed.
pub fn reach_plugin_servers<A: Asker + ?Sized>(
    root: &Path,
    aliases: &[String],
    asking: Asking,
    asker: &mut A,
    diagnostics: Stream,
) -> Reached {
    reach_plugin_servers_on(
        &Machine::current(),
        root,
        aliases,
        asking,
        asker,
        diagnostics,
    )
}

/// As [`reach_plugin_servers`], on the state directory and managed settings `machine` names.
pub fn reach_plugin_servers_on<A: Asker + ?Sized>(
    machine: &Machine,
    root: &Path,
    aliases: &[String],
    asking: Asking,
    asker: &mut A,
    diagnostics: Stream,
) -> Reached {
    let project = root.canonicalize().unwrap_or_else(|_| root.to_path_buf());
    reach(
        &plugin_requests(&machine.home, aliases),
        &project,
        &machine.home,
        &machine.managed,
        asking,
        asker,
        diagnostics,
    )
}

/// The requests for the servers called `aliases` that the installed, enabled plugins carry. None in a
/// safe session, which reads no declaration, and where there is no state directory.
fn plugin_requests(home: &Home, aliases: &[String]) -> Vec<(PathBuf, String)> {
    match home.directory.as_deref() {
        Some(directory) if !bravebot_core::safe::engaged() => {
            only_named(PluginServers::requests(directory, &[]), aliases)
        }
        _ => Vec::new(),
    }
}

impl Machine {
    /// The person's own state directory and this machine's managed settings.
    pub fn current() -> Self {
        Self {
            home: Home {
                directory: crate::home::directory(),
                writable: crate::home::writable().is_some(),
            },
            managed: Managed::load(),
        }
    }
}

/// The requests among `requested` for the servers called `aliases`, in the order they were made.
fn only_named(requested: Vec<(PathBuf, String)>, aliases: &[String]) -> Vec<(PathBuf, String)> {
    requested
        .into_iter()
        .filter(|(_, alias)| aliases.contains(alias))
        .collect()
}

/// What the settings request, and then each server the installed, enabled plugins carry that they
/// do not (PLUGIN-7). Only the state directory is read for the second part, so no checkout adds
/// to it.
fn requested_with_plugins(
    settings: &bravebot_config::Settings,
    home: &Home,
) -> Vec<(PathBuf, String)> {
    let mut requested = requested_by(settings);
    if let Some(directory) = home.directory.as_deref()
        && !bravebot_core::safe::engaged()
    {
        let carried = PluginServers::requests(directory, &requested);
        requested.extend(carried);
    }
    requested
}

/// The servers a session's first start reaches: what the settings request, and each server the
/// installed, enabled plugins carry that they do not (PLUGIN-7), read from the state
/// directory `home` names.
pub fn requested_for_a_first_start(
    settings: &bravebot_config::Settings,
    home: &Home,
) -> Vec<(PathBuf, String)> {
    requested_with_plugins(settings, home)
}

/// Reach the servers `requested` names for the workspace at `root`, on this machine's state
/// directory and managed settings, putting a question to `asker` where one is needed.
///
/// What the terminal and a one-shot run start with ([`for_this_session`]) and what the desktop
/// application starts with at a session's first turn or first plan run (SERVERS-9).
pub fn reach_requested<A: Asker + ?Sized>(
    requested: Vec<(PathBuf, String)>,
    root: &Path,
    asking: Asking,
    asker: &mut A,
    diagnostics: Stream,
) -> Reached {
    let project = root.canonicalize().unwrap_or_else(|_| root.to_path_buf());
    let machine = Machine::current();
    let mut requested = requested;
    if let Some(directory) = machine.home.directory.as_deref()
        && !bravebot_core::safe::engaged()
    {
        let carried = PluginServers::requests(directory, &requested);
        requested.extend(carried);
    }
    reach(
        &requested,
        &project,
        &machine.home,
        &machine.managed,
        asking,
        asker,
        diagnostics,
    )
}

/// Whoever is at this process's terminal: both ends, for the reason `bravebot mcp` asks for both. A
/// question written into a pipe is one nobody read, and an answer read from one is one nobody gave.
pub fn at_the_terminal() -> Person<std::io::StdinLock<'static>, std::io::StdoutLock<'static>> {
    Person {
        answers: std::io::stdin().lock(),
        screen: std::io::stdout().lock(),
        present: std::io::stdin().is_terminal() && std::io::stdout().is_terminal(),
    }
}

/// Nobody: what a one-shot run asks, which is no one.
pub fn nobody() -> Person<std::io::Empty, std::io::Sink> {
    Person {
        answers: std::io::empty(),
        screen: std::io::sink(),
        present: false,
    }
}

/// Reach every server `requested` names, asking whoever `asking` says where an answer is needed.
///
/// `requested` is each alias with the settings file that asked for it. `project` is the workspace
/// root, which is what answer 2 records. `managed` is the machine's layer, whose refusals no answer
/// reaches. `diagnostics` is where a local server's stderr goes; every front end passes
/// [`Stream::Null`] (SERVERS-25).
pub fn reach<A: Asker + ?Sized>(
    requested: &[(PathBuf, String)],
    project: &Path,
    home: &Home,
    managed: &Managed,
    asking: Asking,
    asker: &mut A,
    diagnostics: Stream,
) -> Reached {
    // What an asker that records nothing is told is kept no more than an incognito session's is.
    // A server's own directory under the state directory is not an answer, so a start still reads
    // `home`.
    let answering = &Home {
        directory: home.directory.clone(),
        writable: home.writable && asker.records(),
    };
    let mut notes = Vec::new();
    // An entry of the administrator's lists that cannot be used refuses nothing, so a session says
    // so before it starts anything (SERVERS-12).
    notes.extend(crate::mcp::managed_entries_unusable(managed));
    // What the installed, enabled plugins declare, read beside `mcp.json` (PLUGIN-7).
    let carried = answering
        .directory
        .as_deref()
        .map(PluginServers::read)
        .unwrap_or_default();
    let mut from_plugins = Vec::new();
    // The yeses given during this start to servers a plugin carries, which are written to
    // `mcp-approved` only for a server that then started.
    let mut unsaved = Vec::new();
    let plans = settle_with(
        requested,
        project,
        answering,
        managed,
        asking,
        asker,
        &|name| std::env::var_os(name),
        Prelude::current(),
        (&carried, &mut from_plugins, &mut unsaved),
        &mut notes,
    );
    let mut hops = Vec::new();
    // The plugin's directory is hashed again as the last step before anything of it starts, since
    // the question above may have waited and a file can change meanwhile (PLUGIN-7). A server of a
    // plugin whose tree differs from the record, or whose plugin was turned off, is not started.
    let plans = still_matching_their_plugin(
        plans,
        &from_plugins,
        &carried,
        answering.directory.as_deref(),
        &mut notes,
    );
    let mut started = start_offering(
        plans,
        home,
        diagnostics,
        &mut notes,
        &mut hops,
        // The servers just approved are told they may ask only where a form can be put: the front end
        // draws one for a person at it, and the mode is not bypass (SERVERS-28, MODE-7). Where it
        // cannot, a server is told nothing and never asks.
        asking == Asking::Person && asker.anybody_there() && asker.can_put_a_form(),
    );
    // A server of a plugin is never rewritten by a move: that would write the plugin's alias into
    // the person's `mcp.json`, where it would then shadow the plugin's server. It is left unstarted,
    // as a move nobody can be asked about is (SERVERS-11).
    hops.retain(|hop| {
        let own = from_plugins.iter().any(|(alias, _)| *alias == hop.alias);
        if own {
            notes.push(t!(mcp_move_not_started, alias = hop.alias.as_str()).to_string());
        }
        !own
    });
    let moving = moves(hops, answering, managed, asking, asker, &mut notes);
    if !moving.is_empty() {
        let plans = moving
            .iter()
            .filter_map(|moving| {
                match planned(&moving.declaration, &|name| std::env::var_os(name)) {
                    Ok(plan) => Some((moving.alias.clone(), plan)),
                    Err(reason) => {
                        notes.push(format!("{}: {reason}", moving.alias));
                        None
                    }
                }
            })
            .collect();
        let mut again = Vec::new();
        let reached = start(plans, home, diagnostics, &mut notes, &mut again);
        notes.extend(
            again
                .iter()
                .map(|hop| t!(mcp_move_again, alias = hop.alias.as_str())),
        );
        for server in reached {
            let Some(moving) = moving.iter().find(|moving| moving.alias == server.alias()) else {
                continue;
            };
            if moved(answering, moving, &mut notes) {
                say_what_a_move_left_out(moving, &mut notes);
                started.push(server);
            }
        }
        started.sort_by(|one, other| one.alias().cmp(other.alias()));
    }
    // Each server a plugin carries is held as that plugin's, so a turn hashes the plugin's
    // directory again before it offers the server and before a call reaches it (PLUGIN-7).
    let started = held_as_their_plugins(started, &from_plugins, &carried, &mut notes);
    keep_approvals_of_started(&unsaved, &started, answering, &mut notes);
    let session = (!started.is_empty()).then(|| {
        Session::new(
            started,
            project.to_path_buf(),
            answering.directory.clone(),
            answering.writable,
            managed.clone(),
        )
    });
    Reached { session, notes }
}

/// A yes given during this start to a server a plugin carries, held until that server has started.
///
/// Settling a server puts the question and keeps the answer here, and the file is written by
/// [`keep_approvals`] for the servers that completed their handshake, so a start that does not
/// reach a server leaves nothing of its yes in `mcp-approved` to take back (PLUGIN-7, SERVERS-27).
#[derive(Debug)]
struct Unsaved {
    /// The joined alias the server is reached by.
    alias: String,
    /// The plugin that carries it.
    plugin: String,
    /// The alias the plugin's own file gave it.
    named: String,
    /// The digest the yes was given for.
    digest: Digest,
    /// What the install the yes was given for is bound to ([`plugin_servers::Server::binding`]). The
    /// yes is written only while the plugin's record still holds it, so a handshake that completes
    /// after the plugin was removed, or removed and installed again, writes nothing (KEPT-001).
    binding: String,
}

/// Write the yes of each of `unsaved` whose server is among `started` to `mcp-approved`, so the
/// next session does not ask about it, and no other (PLUGIN-7, SERVERS-27): a replacement whose
/// handshake failed or ran out of time, or whose plugin changed while the question waited, was not
/// reached on that yes, and the next start asks about it again.
///
/// The file is read again here and the approvals are added to what it holds now, so an approval
/// another session saved meanwhile stays, and nothing is removed from it. A yes is written only for
/// a server whose plugin's record still holds the binding the yes was given for: removing the
/// plugin withdrew its approvals, and what completes afterwards does not write one back. Nothing is
/// read out of the plugin: the comparison is between aliases this start settled and aliases that
/// started, and between two bindings the driver made at an install.
fn keep_approvals_of_started(
    unsaved: &[Unsaved],
    started: &[crate::mcp::Reached],
    home: &Home,
    notes: &mut Vec<String>,
) {
    let aliases: Vec<&str> = started.iter().map(crate::mcp::Reached::alias).collect();
    keep_approvals(unsaved, &aliases, home, notes);
}

/// [`keep_approvals_of_started`] for the aliases `started`.
fn keep_approvals(unsaved: &[Unsaved], started: &[&str], home: &Home, notes: &mut Vec<String>) {
    keep_approvals_between(unsaved, started, home, notes, &mut || {});
}

/// [`keep_approvals`], calling `between` after the plugins' records were checked and before the file
/// is read, so a test can run a removal there (SERVERS-27, PLUGIN-7).
///
/// The check of each record, the read of the file, the merge and the write are one step under the
/// lock that removal and an update hold from their withdrawal to the change of the record
/// ([`crate::plugins::lock_records`]). A removal is therefore either finished before the check, and
/// the check refuses the yes, or starts after the write, and its withdrawal takes the line written.
fn keep_approvals_between(
    unsaved: &[Unsaved],
    started: &[&str],
    home: &Home,
    notes: &mut Vec<String>,
    between: &mut dyn FnMut(),
) {
    let Some(directory) = home.directory.as_deref() else {
        return;
    };
    let path = mcp::approvals_file(directory);
    let held: Vec<&Unsaved> = unsaved
        .iter()
        .filter(|held| started.contains(&held.alias.as_str()))
        .collect();
    if held.is_empty() {
        return;
    }
    let not_kept = |held: Vec<&Unsaved>, error: &std::io::Error, notes: &mut Vec<String>| {
        for held in held {
            notes.push(t!(
                servers_not_kept,
                alias = held.alias.as_str(),
                reason = t!(
                    mcp_not_written,
                    path = crate::confirm::shown_path(&path),
                    error = error.to_string()
                )
            ));
        }
    };
    let _ordered = match crate::plugins::lock_records(directory) {
        Ok(lock) => lock,
        Err(error) => return not_kept(held, &error, notes),
    };
    let kept: Vec<&Unsaved> = held
        .into_iter()
        .filter(|held| !plugin_servers::replaced_since(directory, &held.plugin, &held.binding))
        .collect();
    between();
    if kept.is_empty() {
        return;
    }
    let mut approvals = Approvals::read(directory);
    for held in &kept {
        approvals.approve_plugin(&held.plugin, &held.named, held.digest);
    }
    if let Err(error) = crate::home::replace(&path, approvals.to_text()) {
        not_kept(kept, &error, notes);
    }
}

/// The planned servers a plugin carries are kept only while the plugin's record holds the binding
/// `carried` read them at, the plugin is enabled and its directory, hashed again, is the recorded
/// one. The question may have waited, and a file can change or an update be accepted meanwhile
/// (PLUGIN-7, PLUGIN-9). The directory alone does not show an update, which rewrites the record it
/// is compared with. A server that is not the plugin's is kept as it is.
fn still_matching_their_plugin(
    mut plans: Vec<(String, Plan)>,
    from_plugins: &[(String, String)],
    carried: &PluginServers,
    directory: Option<&Path>,
    notes: &mut Vec<String>,
) -> Vec<(String, Plan)> {
    plans.retain(|(alias, _)| {
        let Some((_, plugin)) = from_plugins.iter().find(|(held, _)| held == alias) else {
            return true;
        };
        let Some(directory) = directory else {
            return false;
        };
        let Some(read) = carried.servers().iter().find(|read| &read.alias == alias) else {
            notes.push(stopped_note(Stop::Changed, alias, plugin));
            return false;
        };
        match plugin_servers::may_continue(directory, plugin, read.binding()) {
            Ok(()) => true,
            Err(stop) => {
                notes.push(match stop {
                    // `stopped_note` speaks of a server that had started.
                    Stop::Updated => t!(
                        servers_plugin_updated_before_start,
                        alias = shown(alias),
                        plugin = plugin.as_str()
                    )
                    .to_string(),
                    _ => stopped_note(stop, alias, plugin),
                });
                false
            }
        }
    });
    plans
}

/// Each server a plugin carries is held as that plugin's, so a turn hashes the plugin's directory
/// again before it offers the server and before a call reaches it (PLUGIN-7), and bound to the tree
/// digest `carried` read it at, which the approval was over (PLUGIN-9): a record that holds another
/// digest later, as after an accepted update, stops the server in this session.
///
/// A server of a plugin with no tree digest among those `carried` read is dropped with the note for a
/// plugin that no longer matches its record, since there is no digest to hold it to. `from_plugins`
/// is built from `carried`, so this is not reached today; it keeps a later change from leaving such
/// a server reachable with no digest bound to it.
fn held_as_their_plugins(
    started: Vec<crate::mcp::Reached>,
    from_plugins: &[(String, String)],
    carried: &PluginServers,
    notes: &mut Vec<String>,
) -> Vec<crate::mcp::Reached> {
    started
        .into_iter()
        .filter_map(|server| {
            let Some((_, plugin)) = from_plugins
                .iter()
                .find(|(alias, _)| alias == server.alias())
            else {
                return Some(server);
            };
            let tree = carried
                .servers()
                .iter()
                .find(|read| read.alias == server.alias())
                .map(plugin_servers::Server::binding);
            match tree {
                Some(tree) => Some(server.of_plugin(plugin, tree)),
                None => {
                    notes.push(stopped_note(Stop::Changed, server.alias(), plugin));
                    None
                }
            }
        })
        .collect()
}

/// A remote server whose handshake was redirected off where it is declared (SERVERS-11).
struct Hop {
    alias: String,
    /// The url the declaration names.
    url: String,
    /// The digest of that declaration.
    declared: Digest,
    /// The declaration, which a move changes the address of and nothing else (SERVERS-11).
    declaration: Declaration,
    /// Where the reply pointed: the server's own bytes, until a person says it moved there.
    destination: Labelled<String>,
}

/// A server a person said moved, with the declaration a yes rewrites it to.
struct Moving {
    alias: String,
    /// The digest of the declaration it was started from.
    from: Digest,
    url: String,
    declaration: Declaration,
    /// The key that released results before the move, which the moved declaration does not have
    /// (SERVERS-11).
    unreleased: Option<String>,
}

/// Put each handshake that was redirected off its declaration to the person, and say where each
/// one they said moved is to be reached (SERVERS-11).
///
/// Only a person answers. Bypassing every check refuses the move, as a one-shot run and a session
/// with nobody at the terminal do, since a move rewrites a declaration (SERVERS-13). The destination
/// is drawn and decides nothing before the yes: only then is it read as a url and held to the
/// machine's managed layer.
fn moves<A: Asker + ?Sized>(
    hops: Vec<Hop>,
    home: &Home,
    managed: &Managed,
    asking: Asking,
    asker: &mut A,
    notes: &mut Vec<String>,
) -> Vec<Moving> {
    let mut moving = Vec::new();
    for hop in hops {
        let alias = hop.alias.as_str();
        if asker.asking_now(asking) != Asking::Person || !asker.anybody_there() {
            notes.push(t!(mcp_move_not_started, alias = alias).to_string());
            continue;
        }
        let mut sink = RecordingSink::new();
        let mut routing = Routing::new();
        routing.insert_trusted("server", alias);
        let Ok(mut policy) = Policy::begin(
            routing,
            ReleasePlan::new(),
            CapabilitySet::default(),
            &mut sink,
        ) else {
            continue;
        };
        let shaped = policy.render_in_place("mcp_move", &hop.destination, |url| {
            let authority = bravebot_core::url::authority_of(&url).unwrap_or_default();
            (url, authority)
        });
        let (destination, authority) = {
            let proof = policy.authorise_display_release("where an MCP server's reply pointed");
            shaped.declassify(&proof)
        };
        let request = MoveRequest {
            alias: alias.to_string(),
            declared: hop.url.clone(),
            destination,
            authority,
            may_record: home.writable,
        };
        if !asker.ask_to_move(&request) {
            notes.push(t!(mcp_move_not_started, alias = alias).to_string());
            continue;
        }
        policy.endorse_server_move(alias);
        let Ok(Ok(url)) = policy
            .promote_a_server_move(alias, &hop.destination)
            .map(Labelled::into_trusted)
        else {
            continue;
        };
        let unreleased = hop
            .declaration
            .releases_results()
            .then(|| crate::mcp::release_entry(&hop.declaration.result_shapes().canonical()));
        let declaration = match hop.declaration.moved_to(url.clone()) {
            Ok(declaration) => declaration,
            Err(problem) => {
                notes.push(
                    t!(
                        mcp_move_undeclarable,
                        alias = alias,
                        problem = self::problem(&problem)
                    )
                    .to_string(),
                );
                continue;
            }
        };
        if let Some(reason) = managed_refusal(managed, Server::Remote(&url)) {
            notes.push(t!(mcp_move_refused_by_managed, alias = alias, reason = reason).to_string());
            continue;
        }
        moving.push(Moving {
            alias: hop.alias,
            from: hop.declared,
            url,
            declaration,
            unreleased,
        });
    }
    moving
}

/// Where a move left out a key that released results, say which and what it held (SERVERS-11).
fn say_what_a_move_left_out(moving: &Moving, notes: &mut Vec<String>) {
    if let Some(removed) = &moving.unreleased {
        notes.push(
            t!(
                mcp_move_not_released,
                alias = moving.alias.as_str(),
                removed = removed.as_str()
            )
            .to_string(),
        );
    }
}

/// Rewrite a moved server's declaration where the session may write, now that it answered where it
/// moved to. Whether it is used.
fn moved(home: &Home, moving: &Moving, notes: &mut Vec<String>) -> bool {
    let alias = moving.alias.as_str();
    let (Some(directory), true) = (&home.directory, home.writable) else {
        notes.push(t!(mcp_move_moved, alias = alias));
        return true;
    };
    match crate::mcp::record_a_move(directory, alias, &moving.from, &moving.url) {
        Ok(_) => {
            notes.push(t!(mcp_move_moved, alias = alias));
            true
        }
        Err(Unmoved::Edited) => {
            notes.push(t!(mcp_move_edited, alias = alias));
            false
        }
        Err(Unmoved::NotWritten(error)) => {
            notes.push(t!(mcp_move_not_recorded, alias = alias, error = error));
            true
        }
    }
}

/// How a requested server is to be started, once the question about it is answered.
#[derive(Debug)]
enum Plan {
    Stdio {
        /// The program, as the absolute path it resolved to.
        program: PathBuf,
        arguments: Vec<String>,
        variables: Variables,
        /// The directories the named `PATH` searches, which the program may need to read.
        searched: Vec<PathBuf>,
        /// The files the declaration says it may read.
        reads: Vec<PathBuf>,
        directory: Option<PathBuf>,
        /// The digest of the declaration, which a vouch for the server's list is recorded beside.
        declared: Digest,
        timeouts: Timeouts,
        tools: Vec<String>,
        exclude_tools: Vec<String>,
        /// The hosts the declaration lists for it, where it lists any.
        allowed_hosts: Option<Vec<String>>,
        /// Whether every call to the server is asked about (SERVERS-21).
        ask_every_call: bool,
        /// The arguments of its tools that take a choice (SERVERS-22).
        choice_arguments: ChoiceArguments,
        /// The arguments its declaration says a row of an `apply` step may fill.
        apply_arguments: bravebot_config::mcp::ApplyArguments,
        /// The tools its declaration marks plan-covered in an `apply` step.
        covered_tools: bravebot_config::mcp::CoveredTools,
        /// The senders whose events its declaration lets it hand over (SERVERS-29). A server in an
        /// OpenShell sandbox has no such field in its plan: no event reaches this process from one.
        event_senders: Vec<String>,
        /// Whether each call to the server carries the number of the run that makes it (SERVERS-31).
        send_delegate_number: bool,
        /// Whether the declaration reads every result of the server as the person's own words
        /// (SERVERS-32).
        trusted: bool,
        /// The shape the declaration gives each tool's result (SERVERS-33).
        shapes: std::collections::BTreeMap<String, String>,
    },
    /// A local server that runs in an NVIDIA OpenShell sandbox, offered to manifest runs only.
    OpenShell {
        /// The program as the declaration names it, which is looked up inside the image.
        program: String,
        arguments: Vec<String>,
        /// The image the sandbox is made from.
        image: String,
        declared: Digest,
        timeouts: Timeouts,
        tools: Vec<String>,
        exclude_tools: Vec<String>,
        /// The hosts the declaration lists for it. None is no egress.
        allowed_hosts: Option<Vec<String>>,
        ask_every_call: bool,
        choice_arguments: ChoiceArguments,
        /// The arguments its declaration says a row of an `apply` step may fill.
        apply_arguments: bravebot_config::mcp::ApplyArguments,
        /// The tools its declaration marks plan-covered in an `apply` step.
        covered_tools: bravebot_config::mcp::CoveredTools,
        /// Whether each call to the server carries the number of the run that makes it (SERVERS-31).
        send_delegate_number: bool,
        /// Whether the declaration reads every result of the server as the person's own words
        /// (SERVERS-32).
        trusted: bool,
        /// The shape the declaration gives each tool's result (SERVERS-33).
        shapes: std::collections::BTreeMap<String, String>,
    },
    Http {
        url: String,
        headers: Vec<(String, String)>,
        declared: Digest,
        /// The declaration the plan was made from, which a move of the server changes the address
        /// of and nothing else (SERVERS-11).
        declaration: Declaration,
        timeouts: Timeouts,
        tools: Vec<String>,
        exclude_tools: Vec<String>,
        /// Whether every call to the server is asked about (SERVERS-21).
        ask_every_call: bool,
    },
}

impl Plan {
    /// The program a local server runs, as the absolute path it resolved to. A sandboxed or remote
    /// server has none, since its program is looked up elsewhere or it has no program.
    fn program(&self) -> Option<&PathBuf> {
        match self {
            Plan::Stdio { program, .. } => Some(program),
            Plan::OpenShell { .. } | Plan::Http { .. } => None,
        }
    }
}

/// Settle each request: resolve it, and put it to the person where nothing answers it already.
///
/// Returns the servers to start. Every request that will not be is a line in `notes` saying why.
/// `prelude` is this platform's confinement base, and a local server is not asked about without one.
///
/// [`settle_with`] with no plugin's servers, which is what the tests of the person's own
/// declarations settle. A session reaches the servers a plugin carries through [`reach`].
#[cfg(test)]
#[expect(
    clippy::too_many_arguments,
    reason = "environment is injected so tests fix PATH, beside the request, the person's state, the asker and the notes"
)]
fn settle<A: Asker + ?Sized>(
    requested: &[(PathBuf, String)],
    project: &Path,
    home: &Home,
    managed: &Managed,
    asking: Asking,
    asker: &mut A,
    environment: &dyn Fn(&str) -> Option<OsString>,
    prelude: Option<Prelude>,
    notes: &mut Vec<String>,
) -> Vec<(String, Plan)> {
    settle_with(
        requested,
        project,
        home,
        managed,
        asking,
        asker,
        environment,
        prelude,
        (&PluginServers::default(), &mut Vec::new(), &mut Vec::new()),
        notes,
    )
}

/// [`settle`] with the servers the installed plugins carry beside the person's own declarations
/// (PLUGIN-7). `plugins` is what they declare, and the aliases of the ones this settles, each with
/// the plugin that carries it, are added to the second.
///
/// A requested alias the person's `mcp.json` declares is that declaration, whatever a plugin
/// carries under the name. One it does not declare is looked for among the plugins' servers.
#[expect(
    clippy::too_many_arguments,
    reason = "settle's, with the plugins' servers and the list of the ones taken from them"
)]
fn settle_with<A: Asker + ?Sized>(
    requested: &[(PathBuf, String)],
    project: &Path,
    home: &Home,
    managed: &Managed,
    asking: Asking,
    asker: &mut A,
    environment: &dyn Fn(&str) -> Option<OsString>,
    prelude: Option<Prelude>,
    plugins: (
        &PluginServers,
        &mut Vec<(String, String)>,
        &mut Vec<Unsaved>,
    ),
    notes: &mut Vec<String>,
) -> Vec<(String, Plan)> {
    if requested.is_empty() {
        return Vec::new();
    }
    let Some(directory) = &home.directory else {
        notes.push(t!(
            servers_none_reached,
            aliases = aliases(requested),
            reason = no_state_directory()
        ));
        return Vec::new();
    };
    let declarations = match Declarations::read(directory) {
        Ok(declarations) => declarations,
        Err(why) => {
            let reason = t!(
                mcp_unreadable,
                path = crate::confirm::shown_path(&mcp::declarations_file(directory)),
                reason = unreadable(&why)
            );
            notes.push(t!(
                servers_none_reached,
                aliases = aliases(requested),
                reason = reason
            ));
            return Vec::new();
        }
    };
    let mut approvals = Approvals::read(directory);
    let mut projects = Projects::read(directory);
    let (carried, taken, unsaved) = plugins;

    let mut plans = Vec::new();
    for (file, alias) in requested {
        let mut ways = PluginWays {
            file,
            project,
            home,
            directory,
            managed,
            asking,
            environment,
            prelude,
            unsaved: &mut *unsaved,
        };
        match declarations.get(alias) {
            None => {
                if let Some((taken_alias, plan)) = settle_undeclared(
                    &mut ways,
                    alias,
                    carried,
                    taken,
                    asker,
                    (&mut approvals, &mut projects),
                    notes,
                ) {
                    plans.push((taken_alias, plan));
                }
            }
            Some(entry) => {
                if let Some(plan) = settle_declared(
                    &ways,
                    alias,
                    entry.declaration,
                    carried,
                    asker,
                    (&declarations, &mut approvals, &mut projects),
                    notes,
                ) {
                    plans.push((alias.clone(), plan));
                }
            }
        }
    }
    plans
}

/// Settle a requested alias the person's `mcp.json` does not declare: the server a plugin carries
/// under the name, a note that its plugin is turned off, or a note that nothing declares it.
///
/// Returns the alias of the server a plugin carries, and its plan, where one is to be started, and
/// adds that alias and the plugin carrying it to `taken`.
fn settle_undeclared<A: Asker + ?Sized>(
    ways: &mut PluginWays<'_>,
    alias: &str,
    carried: &PluginServers,
    taken: &mut Vec<(String, String)>,
    asker: &mut A,
    stores: (&mut Approvals, &mut Projects),
    notes: &mut Vec<String>,
) -> Option<(String, Plan)> {
    match carried.find(alias) {
        Some(Listed::Server(server)) => {
            let plan = settle_plugin(ways, server, asker, stores, notes)?;
            taken.push((server.alias.clone(), server.plugin.clone()));
            Some((server.alias.clone(), plan))
        }
        Some(Listed::Disabled(plugin)) => {
            notes.push(
                t!(
                    servers_plugin_disabled,
                    alias = shown(alias),
                    plugin = plugin
                )
                .to_string(),
            );
            None
        }
        None => {
            notes.push(
                t!(
                    servers_not_declared,
                    file = named(ways.file, ways.project),
                    alias = shown(alias)
                )
                .to_string(),
            );
            None
        }
    }
}

/// Settle a requested alias the person's `mcp.json` declares, as `declaration` states it: the
/// plan to start where it resolves, the managed layer allows it and a recorded answer or the
/// person's yes covers it, and otherwise a note saying why not.
///
/// A plugin's server of the same name is shadowed by the declaration, and a note says so.
fn settle_declared<A: Asker + ?Sized>(
    ways: &PluginWays<'_>,
    alias: &str,
    declaration: Result<Declaration, Problem>,
    carried: &PluginServers,
    asker: &mut A,
    (declarations, approvals, projects): (&Declarations, &mut Approvals, &mut Projects),
    notes: &mut Vec<String>,
) -> Option<Plan> {
    if let Some(Listed::Server(server)) = carried.find(alias) {
        notes.push(
            t!(
                servers_plugin_shadowed,
                alias = shown(alias),
                plugin = server.plugin.as_str()
            )
            .to_string(),
        );
    }
    let declaration = match declaration {
        Ok(declaration) => declaration,
        Err(found) => {
            notes.push(
                t!(
                    mcp_unusable,
                    alias = shown(alias),
                    problem = problem(&found)
                )
                .to_string(),
            );
            return None;
        }
    };
    let (plan, covered) = match assess(
        alias,
        &declaration,
        ways.project,
        approvals,
        projects,
        ways.managed,
        ways.environment,
        ways.prelude,
    ) {
        Ok(assessed) => assessed,
        Err(unstarted) => {
            notes.push(unstarted_note(alias, unstarted));
            return None;
        }
    };

    let changed = approvals.changed(alias, &declaration.digest());
    let asking = asker.asking_now(ways.asking);
    if !(covered || asking == Asking::Bypass) {
        let nobody = match asking {
            Asking::OneShot => Some(t!(servers_nobody_in_a_one_shot, alias = alias)),
            _ if !asker.anybody_there() => Some(t!(servers_nobody_at_a_terminal, alias = alias)),
            _ => None,
        };
        if let Some(reason) = nobody {
            notes.push(reason.to_string());
            return None;
        }
        let question = Question {
            alias,
            file: &named(ways.file, ways.project),
            declaration: &declaration,
            program: plan.program(),
            changed,
            plugin: None,
        };
        match asker.ask_to_start(&question) {
            Answer::No => {
                notes.push(t!(servers_declined, alias = alias).to_string());
                return None;
            }
            answer => {
                let kept = keep(
                    ways.home,
                    ways.directory,
                    declarations,
                    approvals,
                    projects,
                    (answer == Answer::Project).then_some(ways.project),
                    alias,
                    &declaration,
                );
                notes.extend(kept);
            }
        }
    }
    Some(plan)
}

/// Why a requested server is not started, found before anybody is asked about it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Unstarted {
    /// The declaration does not resolve to anything to start here, and why.
    Unplanned(String),
    /// The machine's managed layer keeps it from starting, and why (SERVERS-12).
    Refused(String),
    /// A local server, on a platform with no confinement for one.
    Unconfined,
}

/// What a plugin's server is settled against: where the request came from and the machine.
struct PluginWays<'a> {
    file: &'a Path,
    project: &'a Path,
    home: &'a Home,
    directory: &'a Path,
    managed: &'a Managed,
    asking: Asking,
    environment: &'a dyn Fn(&str) -> Option<OsString>,
    prelude: Option<Prelude>,
    /// Where a yes to a plugin's server waits until the server has started.
    unsaved: &'a mut Vec<Unsaved>,
}

/// The note for a plugin's server that is not started because its plugin is turned off or no longer
/// matches its record. A session's notes and a listing both use it, so they say it in the same words.
///
/// The alias is the key the plugin's own file chose and nothing has checked it where this is made,
/// so it is drawn as a name a checkout wrote is.
pub fn stopped_note(stop: Stop, alias: &str, plugin: &str) -> String {
    match stop {
        Stop::Disabled => t!(
            servers_plugin_disabled,
            alias = shown(alias),
            plugin = plugin
        )
        .to_string(),
        Stop::Changed => t!(
            servers_plugin_changed,
            alias = shown(alias),
            plugin = plugin
        )
        .to_string(),
        Stop::Updated => t!(
            servers_plugin_updated,
            alias = shown(alias),
            plugin = plugin
        )
        .to_string(),
    }
}

/// What is wrong with a server a plugin carries whose entry cannot be used, as a person reads it.
///
/// A joined alias, `<plugin>_<alias>`, that is an alias in every way but its length says so, because
/// [`problem`] would say the alias is not one, which is untrue of the name the plugin gave. Every
/// other problem is worded by [`problem`]. A session's note and a listing both call this, so they
/// word one state the same way.
pub fn plugin_problem(server: &plugin_servers::Server, found: &Problem) -> String {
    match server.joined_too_long() {
        true => t!(mcp_plugin_too_long).to_string(),
        false => problem(found),
    }
}

/// What a session decides about one server a plugin carries before it asks anybody anything.
///
/// The one place that is decided, so a session (`settle_plugin`) and a listing
/// ([`held_by_plugins`]) cannot disagree. Approval is [`Approvals::approves_plugin`] on the digest
/// that names the plugin and its directory, and never [`grant`] or `assess`, which count a home
/// approval of the declaration and a recorded project, and neither approves a plugin's server
/// (SERVERS-27). Fields after the first thing found are left empty.
pub struct PluginHeld {
    /// The plugin is turned off or its directory no longer matches the install.
    pub stop: Option<Stop>,
    /// The entry cannot be used, and why. [`plugin_problem`] words it.
    pub unusable: Option<Problem>,
    /// Why it would not start here, found before anybody is asked.
    pub unstarted: Option<Unstarted>,
    /// What a yes to this server is recorded against, where the entry can be used.
    pub digest: Option<Digest>,
    /// The person's yes to this server by name is recorded.
    pub approved: bool,
    /// A session would put the question: it would start, nothing approves it and somebody can be asked.
    pub asks: bool,
    plan: Option<Plan>,
}

/// Written by hand because `plan` can hold a bearer token read from the environment, in the headers
/// of an HTTP server. It is printed as present or absent and its contents are left out.
impl std::fmt::Debug for PluginHeld {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PluginHeld")
            .field("stop", &self.stop)
            .field("unusable", &self.unusable)
            .field("unstarted", &self.unstarted)
            .field("digest", &self.digest)
            .field("approved", &self.approved)
            .field("asks", &self.asks)
            .field(
                "plan",
                &format_args!(
                    "{}",
                    if self.plan.is_some() {
                        "Some(..)"
                    } else {
                        "None"
                    }
                ),
            )
            .finish()
    }
}

/// [`PluginHeld`] for `server`, given what [`plugin_servers::may_start`] said of its plugin.
///
/// `can_ask` says whether a question could be put: a person is asking and somebody is there. It is
/// called only for a server nothing approves, as a session asks nobody about one that is. `stop` is
/// taken as an argument so a caller that holds several servers of one plugin hashes its directory
/// once, and `approvals` is taken so the approvals file is read once.
///
/// This reads the environment through `environment`, and looks on disk for the program of a local
/// server and for a repository holding the directory it would run in. It reads no file of the
/// plugin, because its servers file is already read into `server`, and no approvals file, because
/// `approvals` is given. It starts no server, asks no question and writes nothing.
pub fn hold_plugin_server(
    server: &plugin_servers::Server,
    stop: Result<(), Stop>,
    approvals: &Approvals,
    managed: &Managed,
    environment: &dyn Fn(&str) -> Option<OsString>,
    prelude: Option<Prelude>,
    can_ask: &dyn Fn() -> bool,
) -> PluginHeld {
    let digest = server.digest();
    let approved = digest
        .as_ref()
        .is_some_and(|digest| approvals.approves_plugin(digest));
    let mut held = PluginHeld {
        stop: stop.err(),
        unusable: None,
        unstarted: None,
        digest,
        approved,
        asks: false,
        plan: None,
    };
    if held.stop.is_some() {
        return held;
    }
    let declaration = match &server.declaration {
        Ok(declaration) => declaration,
        Err(found) => {
            held.unusable = Some(found.clone());
            return held;
        }
    };
    match plan_of(declaration, managed, environment, prelude) {
        Ok(plan) => held.plan = Some(plan),
        Err(unstarted) => {
            held.unstarted = Some(unstarted);
            return held;
        }
    }
    held.asks = !held.approved && can_ask();
    held
}

/// [`PluginHeld`] for each server `carried` holds, as a session would hold it where `asking` says who
/// answers, for the state directory `directory`.
///
/// It reads the approvals file in `directory` once and hashes the installed directory of each
/// plugin once for all of its servers ([`plugin_servers::may_start`]). It starts no server, asks no
/// question and writes nothing. [`held_by_plugin_server`] is the same decision for one server.
pub fn held_by_plugins<'a>(
    carried: &'a PluginServers,
    directory: &Path,
    asking: Asking,
    managed: &Managed,
) -> Vec<(&'a plugin_servers::Server, PluginHeld)> {
    let approvals = Approvals::read(directory);
    let mut stops: Vec<(&str, Result<(), Stop>)> = Vec::new();
    carried
        .servers()
        .iter()
        .map(|server| {
            let stop = match stops.iter().find(|(plugin, _)| *plugin == server.plugin) {
                Some((_, stop)) => *stop,
                None => {
                    let stop = plugin_servers::may_start(directory, &server.plugin);
                    stops.push((&server.plugin, stop));
                    stop
                }
            };
            (server, hold_here(server, stop, &approvals, asking, managed))
        })
        .collect()
}

/// [`PluginHeld`] for the one server `server`, as [`held_by_plugins`] holds it, for a caller that
/// answers for a single alias and so has no use for the other servers.
///
/// It hashes only the installed directory of the plugin that carries `server`, once, and reads the
/// approvals file in `directory` once. It starts no server, asks no question and writes nothing.
pub fn held_by_plugin_server(
    server: &plugin_servers::Server,
    directory: &Path,
    asking: Asking,
    managed: &Managed,
) -> PluginHeld {
    hold_here(
        server,
        plugin_servers::may_start(directory, &server.plugin),
        &Approvals::read(directory),
        asking,
        managed,
    )
}

/// [`hold_plugin_server`] with what this process gives it: its environment, the confinement this
/// platform has, and a person asked only where `asking` is [`Asking::Person`]. The one body behind
/// [`held_by_plugins`] and [`held_by_plugin_server`], so the two cannot decide differently.
fn hold_here(
    server: &plugin_servers::Server,
    stop: Result<(), Stop>,
    approvals: &Approvals,
    asking: Asking,
    managed: &Managed,
) -> PluginHeld {
    hold_plugin_server(
        server,
        stop,
        approvals,
        managed,
        &|name| std::env::var_os(name),
        Prelude::current(),
        &|| asking == Asking::Person,
    )
}

/// The note for a plugin's server that does not start here: its plan could not be made, the managed
/// layer refuses it, or this platform has no confinement for it.
fn unstarted_note(alias: &str, unstarted: Unstarted) -> String {
    match unstarted {
        Unstarted::Unplanned(reason) => {
            t!(servers_not_reached, alias = alias, reason = reason).to_string()
        }
        Unstarted::Refused(reason) => t!(
            servers_refused_by_managed,
            alias = shown(alias),
            reason = reason
        )
        .to_string(),
        Unstarted::Unconfined => t!(servers_no_confinement_here, alias = alias).to_string(),
    }
}

/// Settle one server an installed plugin carries, as [`settle_with`] settles one declared in
/// `mcp.json`: the same plan, the same managed layer, the same question and the same answers
/// (SERVERS-4), keyed on the digest that names the plugin and its directory
/// ([`bravebot_config::mcp::Declaration::plugin_digest`]).
///
/// What differs is only what a plugin's own files cannot be trusted for. The plugin's directory is
/// hashed again first and a tree that is not the recorded one refuses (PLUGIN-7). A project
/// recorded by answer 2 and a mode that skips prompts do not approve it: a person's yes to this
/// server by name is the only approval, so a run that cannot ask starts none. The yes is recorded
/// as a line of its own kind beside the person's, and the question is drawn as any other is.
fn settle_plugin<A: Asker + ?Sized>(
    ways: &mut PluginWays<'_>,
    server: &plugin_servers::Server,
    asker: &mut A,
    (approvals, projects): (&mut Approvals, &mut Projects),
    notes: &mut Vec<String>,
) -> Option<Plan> {
    let alias = server.alias.as_str();
    let plugin = server.plugin.as_str();
    let asking = asker.asking_now(ways.asking);
    let mut held = hold_plugin_server(
        server,
        plugin_servers::may_start(ways.directory, plugin),
        approvals,
        ways.managed,
        ways.environment,
        ways.prelude,
        &|| asking == Asking::Person && asker.anybody_there(),
    );
    if let Some(stop) = held.stop {
        notes.push(stopped_note(stop, alias, plugin));
        return None;
    }
    if let Some(found) = &held.unusable {
        notes.push(
            t!(
                mcp_unusable,
                alias = shown(alias),
                problem = plugin_problem(server, found)
            )
            .to_string(),
        );
        return None;
    }
    if let Some(unstarted) = held.unstarted.take() {
        notes.push(unstarted_note(alias, unstarted));
        return None;
    }
    // Reached only where `hold_plugin_server` returned neither a stop, an unusable declaration nor
    // an unstarted reason, and then the declaration is usable, which is also when it has a digest
    // and a plan, so the else below cannot be taken and drops no server.
    let (Ok(declaration), Some(plan), Some(digest)) =
        (&server.declaration, held.plan.take(), held.digest)
    else {
        return None;
    };
    if held.approved {
        return Some(plan);
    }
    // Neither a mode that answers every question nor a project's standing answer approves a
    // server a plugin carries: a person says yes to this one, here.
    if !held.asks {
        notes.push(t!(servers_plugin_nobody, alias = alias, plugin = plugin).to_string());
        return None;
    }
    let question = Question {
        alias,
        file: &named(ways.file, ways.project),
        declaration,
        program: plan.program(),
        changed: approvals.plugin_changed(plugin, &server.named, &digest),
        plugin: Some((plugin, digest)),
    };
    // Answer 2 records the project as it says it does. That is a standing answer for the person's
    // own servers: it never approves a server a plugin carries, here or later.
    let answer = asker.ask_to_start(&question);
    if answer == Answer::No {
        notes.push(t!(servers_declined, alias = alias).to_string());
        return None;
    }
    if !ways.home.writable {
        notes.push(t!(servers_for_this_session_only, alias = alias));
        return Some(plan);
    }
    // Held in this start's own view of the approvals, and written to the file only once the server
    // has started (`keep_approvals_of_started`).
    approvals.approve_plugin(plugin, &server.named, digest);
    ways.unsaved.push(Unsaved {
        alias: alias.to_string(),
        plugin: plugin.to_string(),
        named: server.named.clone(),
        digest,
        binding: server.binding().to_string(),
    });
    if answer == Answer::Project {
        let recorded = projects.add(ways.project)
            && crate::home::replace(&mcp::projects_file(ways.directory), projects.to_text())
                .is_ok();
        if !recorded {
            notes.push(t!(
                servers_project_not_kept,
                path = shown(&ways.project.display().to_string())
            ));
        }
    }
    Some(plan)
}

/// A requested server as a session in `project` finds it before a question is put: how it would
/// start, and whether an answer the person already gave covers it.
///
/// The one place both are decided, so a session and SERVERS-14's report cannot disagree about
/// which servers start unasked. The managed layer is read once the program is the path it resolved
/// to, so bypassing reaches a refused server no more than an answer would (SERVERS-12,
/// SERVERS-13). A recorded project answers for a server nobody has seen here, and not for one
/// somebody saw as something else: that is a server they have not seen either (SERVERS-5).
#[expect(
    clippy::too_many_arguments,
    reason = "grant and settle each pass the approvals, projects, managed layer and the injected lookups separately"
)]
fn assess(
    alias: &str,
    declaration: &Declaration,
    project: &Path,
    approvals: &Approvals,
    projects: &Projects,
    managed: &Managed,
    environment: &dyn Fn(&str) -> Option<OsString>,
    prelude: Option<Prelude>,
) -> Result<(Plan, bool), Unstarted> {
    let plan = plan_of(declaration, managed, environment, prelude)?;
    let digest = declaration.digest();
    let covered = approvals.approves(&digest)
        || (projects.contains(project) && !approvals.changed(alias, &digest));
    Ok((plan, covered))
}

/// How `declaration` would start here, before anybody is asked about it: what [`assess`] finds of
/// the declaration itself, and the whole of what is found for a server a plugin carries.
fn plan_of(
    declaration: &Declaration,
    managed: &Managed,
    environment: &dyn Fn(&str) -> Option<OsString>,
    prelude: Option<Prelude>,
) -> Result<Plan, Unstarted> {
    let plan = planned(declaration, environment).map_err(Unstarted::Unplanned)?;
    if let Plan::Stdio {
        directory: Some(directory),
        ..
    } = &plan
        && let Some(repository) = repository_holding(directory)
    {
        return Err(Unstarted::Unplanned(in_a_repository(
            directory,
            &repository,
        )));
    }
    if let Some(reason) = refused(managed, &plan) {
        return Err(Unstarted::Refused(reason));
    }
    if matches!(plan, Plan::Stdio { .. }) && prelude.is_none() {
        return Err(Unstarted::Unconfined);
    }
    Ok(plan)
}

/// The repository git opens when it is run in `directory`, if it opens one: the nearest of it and the
/// directories above it that holds a `.git`, or that is laid out as a repository itself.
///
/// A server may write its directory, and git runs commands a repository names, unconfined: in its
/// configuration and hooks, and in files of its work tree a relative `core.hooksPath` points at.
pub fn repository_holding(directory: &Path) -> Option<PathBuf> {
    let directory = directory
        .canonicalize()
        .unwrap_or_else(|_| directory.to_path_buf());
    directory
        .ancestors()
        .find(|level| {
            level.join(".git").symlink_metadata().is_ok()
                || (level.join("HEAD").is_file()
                    && level.join("objects").is_dir()
                    && level.join("refs").is_dir())
        })
        .map(Path::to_path_buf)
}

/// A temporary directory of the host's, with its links followed, that no repository holds: the
/// system one where it qualifies, as when `TMPDIR` is inside a checkout it does not. `None`, with
/// why the test is skipped printed, where none qualifies.
#[cfg(all(test, unix))]
fn temporary_directory_in_no_repository() -> Option<PathBuf> {
    crate::testutil::no_repository::temporary_directory_in_no_repository(repository_holding)
}

/// A new directory under a temporary directory no repository holds, for a test to declare a
/// server's directory in. The scratch directory under `target/` is inside this checkout. `None`
/// where no temporary directory of the host's is outside a repository. The path is the place
/// itself, with its links followed (`/var` is a link on macOS), since a declared directory that
/// leads elsewhere than its spelling is refused (SERVERS-10).
#[cfg(test)]
pub(crate) fn outside_any_repository(name: &str) -> Option<PathBuf> {
    crate::testutil::no_repository::outside_any_repository(name, repository_holding)
        .map(|made| made.canonicalize().unwrap_or(made))
}

/// The place the declared directory `declared` is, which is the one place the plan judges and the
/// start grants (SERVERS-10). A name that leads to no directory is refused, and so is one that
/// leads somewhere else than its own spelling: `mcp add` stores the place already resolved, so a
/// stored name that now resolves to another place is a directory that became a link since it was
/// approved, and a name written by hand through a link is refused the same way. The refusal names
/// where the name leads.
///
/// A network path (`\\host\share\x`), or a name that leads to one through a link, is refused before
/// it is resolved: resolving it makes Windows connect to the host it names and offer the person's
/// credentials, and a plugin's `servers.json` can name one before anyone has been asked about the
/// server. It is refused as one that leads to no directory, on every host.
fn resolved_directory(declared: &str) -> Result<PathBuf, String> {
    let resolved = Some(declared)
        .filter(|declared| !leads_to_a_network_path(Path::new(declared)))
        .and_then(|declared| Path::new(declared).canonicalize().ok())
        .filter(|resolved| resolved.is_dir())
        .ok_or_else(|| t!(servers_directory_not_found, path = shown(declared)))?;
    let plain = |path: PathBuf| bravebot_sandbox::rules::without_verbatim_prefix(path);
    match plain(resolved.clone()) == plain(PathBuf::from(declared)) {
        true => Ok(resolved),
        false => Err(t!(
            servers_directory_linked,
            path = shown(declared),
            resolved = shown(&resolved.display().to_string())
        )),
    }
}

/// Whether `path`, the program a declaration names or an entry of the `PATH` it gives, is a network
/// path or leads to one through a link, which only an absolute name or one spelled as a network path
/// can be: a relative name is judged where it is searched for.
///
/// Asked before the first call on the name, since on Windows `metadata` and `canonicalize` on
/// `\\host\share` connect to the host and offer the person's credentials, and a plugin's
/// `servers.json` supplies both fields before anyone has been asked about the server.
fn names_a_network_path(path: &Path) -> bool {
    (path.is_absolute() || bravebot_filetype::network_path::is_network_path(path))
        && leads_to_a_network_path(path)
}

/// Whether `directory`, a place [`resolved_directory`] found, still leads to itself: no part of
/// its name has become a link or been removed since.
fn holds(directory: &Path) -> bool {
    !leads_to_a_network_path(directory)
        && directory
            .canonicalize()
            .is_ok_and(|resolved| resolved == directory && resolved.is_dir())
}

/// Why a server is not started in `directory`, which is not the place it was judged at or is in a
/// credential location, or `None` where it may be.
fn directory_refused(directory: &Path) -> Option<String> {
    directory_moved(directory).or_else(|| directory_in_credentials(directory))
}

/// Why a server is not started where its directory is no longer the place it was judged at, or
/// `None` while it is.
fn directory_moved(directory: &Path) -> Option<String> {
    (!holds(directory)).then(|| {
        t!(
            servers_directory_moved,
            path = shown(&directory.display().to_string())
        )
    })
}

/// Why a server is given no directory inside `repository`.
pub fn in_a_repository(directory: &Path, repository: &Path) -> String {
    t!(
        mcp_dir_in_a_repository,
        path = shown(&directory.display().to_string()),
        repository = shown(&repository.display().to_string())
    )
}

/// What a session started in `project` holds for a server its settings request, before anybody
/// is asked anything (SERVERS-9, SERVERS-14).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Grant {
    /// An answer the person gave covers it, so the session starts it and holds the grant naming it.
    Held,
    /// Nothing covers it, so a session at a terminal asks, and holds the grant only after a yes.
    Asked,
    /// No session here starts it, so none holds a grant for it.
    Withheld(Unstarted),
}

/// SERVERS-14's capability for one requested server, read without starting it.
pub fn grant(
    alias: &str,
    declaration: &Declaration,
    project: &Path,
    approvals: &Approvals,
    projects: &Projects,
    managed: &Managed,
) -> Grant {
    match assess(
        alias,
        declaration,
        project,
        approvals,
        projects,
        managed,
        &|name| std::env::var_os(name),
        Prelude::current(),
    ) {
        Ok((_, true)) => Grant::Held,
        Ok((_, false)) => Grant::Asked,
        Err(unstarted) => Grant::Withheld(unstarted),
    }
}

/// The requested aliases, as one list.
fn aliases(requested: &[(PathBuf, String)]) -> String {
    requested
        .iter()
        .map(|(_, alias)| shown(alias))
        .collect::<Vec<_>>()
        .join(", ")
}

/// A settings file as the person knows it: relative to the project where it is inside it.
///
/// `project` has its links followed, so the file is compared with its own followed too.
///
/// A checkout can make a settings layer a link to a file whose name holds control characters, and
/// the name is followed here, so it is drawn with [`crate::confirm::shown_path`]. The result is
/// printed by the CLI as it is. The desktop bridge sends it as `Question.file`, where the window
/// draws it, and the CLI's `mcp` commands draw it again with `printable`, which leaves what is
/// already drawn unchanged.
pub fn named(file: &Path, project: &Path) -> String {
    let file = file.canonicalize().unwrap_or_else(|_| file.to_path_buf());
    crate::confirm::shown_path(file.strip_prefix(project).unwrap_or(&file))
}

/// What a declaration that runs in an OpenShell sandbox starts.
///
/// Its program is named as it is inside the image, so nothing on this machine is looked up for it.
/// Why a declaration for OpenShell would be refused for what it shares of this machine, in the
/// words a session refuses it with, or nothing where it shares nothing. One check, so `mcp add`
/// refuses what a session would and no copy of it can drift.
///
/// Nothing that reaches a native server's environment or files is passed into the sandbox yet: a
/// variable would travel on a command line, and a path on this machine means nothing in the image.
pub fn shared_with_openshell(declaration: &Declaration) -> Result<(), String> {
    match declaration {
        Declaration::Stdio {
            variables,
            env,
            reads,
            directory,
            event_senders,
            ..
        } => {
            shares_nothing(variables, env, reads, directory.as_deref())?;
            // No event reaches this process from a server in a sandbox (SERVERS-29), so a list of
            // senders for one would be a promise nothing keeps.
            match event_senders.is_empty() {
                true => Ok(()),
                false => Err(t!(servers_openshell_no_events).to_string()),
            }
        }
        _ => Ok(()),
    }
}

fn shares_nothing(
    variables: &[String],
    env: &std::collections::BTreeMap<String, String>,
    reads: &[String],
    directory: Option<&str>,
) -> Result<(), String> {
    if !variables.is_empty() || !env.is_empty() {
        return Err(t!(servers_openshell_no_variables).to_string());
    }
    if !reads.is_empty() || directory.is_some() {
        return Err(t!(servers_openshell_no_files).to_string());
    }
    Ok(())
}

fn planned_in_openshell(declaration: &Declaration, image: &str) -> Result<Plan, String> {
    let Declaration::Stdio {
        argv,
        variables,
        env,
        reads,
        directory,
        tools,
        exclude_tools,
        ..
    } = declaration
    else {
        return Err(problem(&mcp::Problem::Remote("backend")));
    };
    shares_nothing(variables, env, reads, directory.as_deref())?;
    if !declaration.event_senders().is_empty() {
        return Err(t!(servers_openshell_no_events).to_string());
    }
    // An approval covers the reference as written, so one that names no digest, a tag or a path
    // whose contents can change, would cover whatever it names later. Only `mcp add` pins one.
    if !crate::images::Reference::parse(image).is_some_and(|reference| reference.digest.is_some()) {
        return Err(t!(servers_openshell_unpinned, image = image).to_string());
    }
    let (program, arguments) = argv
        .split_first()
        .ok_or_else(|| problem(&mcp::Problem::Program))?;
    Ok(Plan::OpenShell {
        program: program.clone(),
        arguments: arguments.to_vec(),
        image: image.to_string(),
        declared: declaration.digest(),
        timeouts: declaration.timeouts(),
        tools: tools.clone(),
        exclude_tools: exclude_tools.clone(),
        allowed_hosts: declaration.allowed_hosts().map(<[String]>::to_vec),
        ask_every_call: declaration.asks_every_call(),
        choice_arguments: declaration.choice_arguments().clone(),
        apply_arguments: declaration.apply_arguments().clone(),
        covered_tools: declaration.covered_tools().clone(),
        send_delegate_number: declaration.sends_delegate_number(),
        trusted: declaration.is_trusted(),
        shapes: declaration.result_shapes().canonical(),
    })
}

/// The hosts a server in an OpenShell sandbox may reach: the ones its declaration lists, less any
/// the session's own list does not cover, and none where the session closes the network or the
/// declaration lists none.
#[cfg(unix)]
fn openshell_hosts(
    session: (bravebot_sandbox::network::Network, Option<&Hosts>),
    declared: Option<&[String]>,
) -> Vec<String> {
    if session.0 == bravebot_sandbox::network::Network::Closed {
        return Vec::new();
    }
    let Some(declared) = declared else {
        return Vec::new();
    };
    let Some(hosts) = crate::confine::hosts_for_a_server(session.1, Some(declared)) else {
        return Vec::new();
    };
    // An OpenShell policy can only allow, so a host the session denies any name of is left out
    // whole. A denied entry that does not parse would be a denial lost, so nothing is granted.
    let (denied, invalid) = bravebot_sandbox::hosts::HostList::parse(
        [],
        hosts.denied.iter().map(|host| host.entry.as_str()),
    );
    if !invalid.is_empty() {
        return Vec::new();
    }
    hosts
        .allowed
        .unwrap_or_default()
        .into_iter()
        .filter_map(|host| bravebot_sandbox::hosts::HostRule::parse(&host.entry))
        .filter(|rule| !denied.denies_any_name_of(rule))
        // As OpenShell spells it, lower case and with no trailing dot, and only what it takes: a
        // name the session's list allows and OpenShell does not, with `_` in it, is left out alone.
        .map(|rule| rule.spelling())
        .filter(|spelling| bravebot_sandbox::openshell::accepts_host(spelling))
        .collect()
}

/// The headers an HTTP declaration sends, read from this process's environment: the bearer token
/// first, then each named header whose variable is set.
fn http_headers(
    bearer_env: Option<&str>,
    env_http_headers: &std::collections::BTreeMap<String, String>,
    environment: &dyn Fn(&str) -> Option<OsString>,
) -> Result<Vec<(String, String)>, String> {
    let mut headers = Vec::new();
    let bearer = bearer_env.and_then(|var| environment(var).map(|token| (var, token)));
    if let Some((var, token)) = bearer {
        let token_str = token
            .to_str()
            .ok_or_else(|| problem(&Problem::Value(var.to_string())))?;
        headers.push(("Authorization".to_string(), format!("Bearer {token_str}")));
    }
    for (header, var) in env_http_headers {
        if let Some(val) = environment(var) {
            let val_str = val
                .to_str()
                .ok_or_else(|| problem(&Problem::Value(var.clone())))?;
            headers.push((header.clone(), val_str.to_string()));
        }
    }
    Ok(headers)
}

/// What a declaration starts, read against this process's environment for the variables it names
/// and with the value it stores for each of the others.
///
/// A program named rather than given as a path is looked for in the `PATH` the declaration gives
/// it, and in no other: the server runs with that one, so a program found in this process's own
/// would be a program the server's environment does not lead to.
fn planned(
    declaration: &Declaration,
    environment: &dyn Fn(&str) -> Option<OsString>,
) -> Result<Plan, String> {
    if let bravebot_config::mcp::Backend::OpenShell { image } = declaration.backend() {
        return planned_in_openshell(declaration, image);
    }
    let (argv, names, env, reads, directory, tools, exclude_tools) = match declaration {
        Declaration::Http {
            url,
            env_http_headers,
            bearer_env,
            timeouts,
            tools,
            exclude_tools,
            ask_every_call,
            oauth_scopes: _,
            send_delegate_number: _,
            trusted: _,
            result_shapes: _,
        } => {
            let headers = http_headers(bearer_env.as_deref(), env_http_headers, environment)?;
            return Ok(Plan::Http {
                url: url.clone(),
                headers,
                declared: declaration.digest(),
                declaration: declaration.clone(),
                timeouts: *timeouts,
                tools: tools.clone(),
                exclude_tools: exclude_tools.clone(),
                ask_every_call: *ask_every_call,
            });
        }
        Declaration::Stdio {
            argv,
            variables,
            env,
            reads,
            directory,
            tools,
            exclude_tools,
            ..
        } => (argv, variables, env, reads, directory, tools, exclude_tools),
    };
    // A stored name is never in `variables`, so the environment is not read for it.
    let variables = names
        .iter()
        .filter_map(|name| environment(name).map(|value| (name, value)))
        .fold(Variables::new(), |variables, (name, value)| {
            variables.with(name.as_str(), value)
        });
    let variables = env.iter().fold(variables, |variables, (name, value)| {
        variables.with(name.as_str(), value.as_str())
    });
    let path = variables
        .iter()
        .find(|(name, _)| name == "PATH")
        .map(|(_, value)| value.clone());
    let entries: Vec<PathBuf> = path
        .as_deref()
        .map(|path| std::env::split_paths(path).collect())
        .unwrap_or_default();
    let (named, arguments) = argv
        .split_first()
        .ok_or_else(|| problem(&mcp::Problem::Program))?;
    // Judged from the text before `resolve` makes a call on any of them.
    if let Some(network) = std::iter::once(Path::new(named))
        .chain(entries.iter().map(PathBuf::as_path))
        .find(|path| names_a_network_path(path))
    {
        return Err(t!(
            servers_program_network_path,
            path = shown(&network.display().to_string())
        ));
    }
    let searched: Vec<PathBuf> = entries
        .into_iter()
        .filter(|directory| directory.is_absolute())
        .collect();
    // Read only where it means something, so another platform's environment is asked for nothing.
    let pathext = match cfg!(windows) {
        true => executable_extensions(environment("PATHEXT").as_deref()),
        false => Vec::new(),
    };
    let program = resolve(named, path.as_deref(), &searched, &pathext)?;
    let directory = directory.as_deref().map(resolved_directory).transpose()?;
    Ok(Plan::Stdio {
        program,
        arguments: arguments.to_vec(),
        variables,
        searched,
        reads: reads.iter().map(PathBuf::from).collect(),
        directory,
        declared: declaration.digest(),
        timeouts: declaration.timeouts(),
        tools: tools.clone(),
        exclude_tools: exclude_tools.clone(),
        allowed_hosts: declaration.allowed_hosts().map(<[String]>::to_vec),
        ask_every_call: declaration.asks_every_call(),
        choice_arguments: declaration.choice_arguments().clone(),
        apply_arguments: declaration.apply_arguments().clone(),
        covered_tools: declaration.covered_tools().clone(),
        event_senders: declaration.event_senders().to_vec(),
        send_delegate_number: declaration.sends_delegate_number(),
        trusted: declaration.is_trusted(),
        shapes: declaration.result_shapes().canonical(),
    })
}

/// Of `files`, the ones the confinement `declaration` would start under does not let it read, which
/// are the ones a read has to be granted for.
///
/// Read against that confinement with no file granted and the temporary directory as its own, since
/// its own directory is made only when it starts. A program that is not found yet is taken as
/// named, which grants less and so keeps more files. Where this platform has no base, every file is
/// one, since nothing is known to reach it.
pub fn unreached(
    declaration: &Declaration,
    files: Vec<PathBuf>,
    environment: &dyn Fn(&str) -> Option<OsString>,
) -> Vec<PathBuf> {
    let Declaration::Stdio {
        argv, directory, ..
    } = declaration
    else {
        return files;
    };
    // A program that is a network path is refused by `planned`, and the name as written is not
    // handed to a confinement either, since reading its program makes a call on it.
    if names_a_network_path(Path::new(&argv[0])) {
        return files;
    }
    let (program, searched) = match planned(declaration, environment) {
        Ok(Plan::Stdio {
            program, searched, ..
        }) => (program, searched),
        _ => (PathBuf::from(&argv[0]), Vec::new()),
    };
    let directory = directory
        .as_deref()
        .and_then(|declared| resolved_directory(declared).ok());
    let directory = directory.as_deref();
    let Some(policy) =
        confinement_here(&program, &searched, &[], directory, &temporary_directory())
    else {
        return files;
    };
    files
        .into_iter()
        .filter(|file| !policy.readable.iter().any(|row| file.starts_with(row)))
        .collect()
}

/// The state directory as the filesystem names it, or `None` where there is none.
fn state_directory(home: &Home) -> Option<PathBuf> {
    home.directory
        .as_deref()
        .map(|state| state.canonicalize().unwrap_or_else(|_| state.to_path_buf()))
}

/// Where a local server's own home is, said without making it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OwnHome {
    /// Under the state directory, kept from one launch to the next.
    Kept(PathBuf),
    /// A new directory in the temporary directory, made when the server starts and removed when it
    /// ends, because this session may write nothing in the state directory.
    Throwaway,
}

/// What a session would confine `declaration` to, found without starting anything (SERVERS-20).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Foreseen {
    /// A server reached over HTTP is no process of the session's, so nothing confines it.
    Remote,
    /// The policy a launch would hand the backend, and where the home it would be given is.
    Confined {
        policy: EffectivePolicy,
        home: OwnHome,
    },
    /// A session would not start it, and the sentence it would say, which is the launch's own.
    Unstarted(String),
}

/// What [`start`] would confine the server `alias` declares to, under the session network
/// `network` and `hosts`, without making its home, starting the allowed-hosts proxy or the server.
///
/// Every step is the launch's own: the plan, the confinement, the session's network decision and
/// the resolution against what this backend can name. What a launch does and this cannot is
/// handled where the two differ. The home is made at launch, so its rows are put in after the
/// resolution that would otherwise take them out as absent from the disk, and a session that may
/// write nothing in the state directory gets a throwaway home whose path is not known yet, so it
/// has no row here and `home` says so. The proxy is replaced by a port that is none's.
pub fn foreseen(
    alias: &str,
    declaration: &Declaration,
    home: &Home,
    network: bravebot_sandbox::network::Network,
    hosts: Option<&Hosts>,
    environment: &dyn Fn(&str) -> Option<OsString>,
) -> Foreseen {
    match planned(declaration, environment) {
        Ok(plan) => foreseen_plan(alias, plan, home, network, hosts),
        Err(reason) => Foreseen::Unstarted(t!(servers_not_reached, alias = alias, reason = reason)),
    }
}

/// [`foreseen`] for a plan already made, which a launch would start once the directory it
/// carries is checked again.
fn foreseen_plan(
    alias: &str,
    plan: Plan,
    home: &Home,
    network: bravebot_sandbox::network::Network,
    hosts: Option<&Hosts>,
) -> Foreseen {
    let Plan::Stdio {
        program,
        searched,
        mut reads,
        directory,
        declared,
        allowed_hosts,
        ..
    } = plan
    else {
        return Foreseen::Remote;
    };
    if let Some(directory) = &directory
        && let Some(repository) = repository_holding(directory)
    {
        return Foreseen::Unstarted(t!(
            servers_not_reached,
            alias = alias,
            reason = in_a_repository(directory, &repository)
        ));
    }
    if let Some(reason) = directory.as_deref().and_then(directory_refused) {
        return Foreseen::Unstarted(t!(servers_not_reached, alias = alias, reason = reason));
    }
    let state = state_directory(home);
    reads.retain(|file| state.as_ref().is_none_or(|state| !file.starts_with(state)));
    let sandbox = match bravebot_sandbox::for_current_platform() {
        Ok(sandbox) => sandbox,
        Err(error) => {
            return Foreseen::Unstarted(t!(
                servers_not_confined,
                alias = alias,
                reason = error.to_string()
            ));
        }
    };
    let (own, kept) = match state.as_deref().filter(|_| home.writable) {
        Some(state) => {
            let own = mcp::server_home(state, &declared);
            let own = own.canonicalize().unwrap_or(own);
            (own.clone(), OwnHome::Kept(own))
        }
        None => (
            temporary_directory().join("a-server-home-not-yet-made"),
            OwnHome::Throwaway,
        ),
    };
    let Some(mut policy) =
        confinement_here(&program, &searched, &reads, directory.as_deref(), &own)
    else {
        return Foreseen::Unstarted(t!(servers_no_confinement_here, alias = alias));
    };
    policy.readable.retain(|row| *row != own);
    policy.writable.retain(|row| row.path != own);
    let granted = sandbox.capabilities();
    let hosts = crate::confine::hosts_for_a_server(hosts, allowed_hosts.as_deref());
    let policy = match crate::confine::foreseen_under_the_session_network(
        policy,
        &program,
        network,
        hosts.as_ref(),
        &granted,
    ) {
        Ok(held) => held,
        Err(reason) => {
            return Foreseen::Unstarted(t!(servers_not_confined, alias = alias, reason = reason));
        }
    };
    let (policy, view, _) = nameable(alias, policy, &granted);
    let policy = match kept {
        OwnHome::Kept(_) => policy.allow_read(&own).allow_write(&own),
        OwnHome::Throwaway => policy,
    };
    Foreseen::Confined {
        policy: EffectivePolicy::of(&policy, view.left_out),
        home: kept,
    }
}

/// `declaration` with a read granted for each file one of its stored values or arguments names,
/// where its confinement would otherwise refuse it (SERVERS-10).
///
/// A word is taken as a file only where it is an absolute path to one that exists now, and it is
/// recorded as it resolves, so the grant is to the file that was there when the person was shown
/// it. A directory is never granted this way: a word naming one is too broad a read to infer. Nor
/// is a file in the state directory, so a line copied from somewhere else cannot hand a server the
/// person's declarations, approvals or credentials.
pub fn with_reads(
    declaration: Declaration,
    state: &Path,
    environment: &dyn Fn(&str) -> Option<OsString>,
) -> Result<Declaration, Problem> {
    let Declaration::Stdio { argv, env, .. } = &declaration else {
        return Ok(declaration);
    };
    let state = std::fs::canonicalize(state).unwrap_or_else(|_| state.to_path_buf());
    let mut files: Vec<PathBuf> = Vec::new();
    for word in env.values().chain(argv) {
        let path = Path::new(word);
        if !path.is_absolute() || leads_to_a_network_path(path) {
            continue;
        }
        let Ok(file) = std::fs::canonicalize(path) else {
            continue;
        };
        if file.is_file() && !file.starts_with(&state) && !files.contains(&file) {
            files.push(file);
        }
    }
    let reads = unreached(&declaration, files, environment)
        .into_iter()
        .filter_map(|file| file.into_os_string().into_string().ok())
        .collect();
    declaration.reading(reads)
}

/// Whether `program` is a bare name, found through `PATH`, rather than a path.
pub fn is_a_bare_name(program: &str) -> bool {
    let mut parts = Path::new(program).components();
    matches!(
        (parts.next(), parts.next()),
        (Some(std::path::Component::Normal(_)), None)
    )
}

/// Why the machine's managed layer keeps `plan` from starting, where it does (SERVERS-12).
fn refused(managed: &Managed, plan: &Plan) -> Option<String> {
    match plan {
        Plan::Stdio {
            program, arguments, ..
        } => {
            let argv: Vec<String> = std::iter::once(program.to_string_lossy().into_owned())
                .chain(arguments.iter().cloned())
                .collect();
            managed_refusal(managed, Server::Local(&argv))
        }
        Plan::OpenShell {
            program, arguments, ..
        } => {
            let argv: Vec<String> = std::iter::once(program.clone())
                .chain(arguments.iter().cloned())
                .collect();
            managed_refusal(managed, Server::InImage(&argv))
        }
        Plan::Http { url, .. } => managed_refusal(managed, Server::Remote(url)),
    }
}

/// Why the managed layer keeps `declaration` from starting, for `list` and `get` to say beside it.
///
/// A local server is compared by the path its program resolves to here, and one that does not
/// resolve by its argv as it was written.
pub fn refused_declaration(
    managed: &Managed,
    declaration: &Declaration,
    environment: &dyn Fn(&str) -> Option<OsString>,
) -> Option<String> {
    match (planned(declaration, environment), declaration) {
        (Ok(plan), _) => refused(managed, &plan),
        // One in an image is matched as one, whether or not it could be planned.
        (Err(_), Declaration::Stdio { argv, .. })
            if matches!(declaration.backend(), mcp::Backend::OpenShell { .. }) =>
        {
            managed_refusal(managed, Server::InImage(argv))
        }
        (Err(_), Declaration::Stdio { argv, .. }) => managed_refusal(managed, Server::Local(argv)),
        (Err(_), Declaration::Http { url, .. }) => managed_refusal(managed, Server::Remote(url)),
    }
}

/// The extensions Windows starts a program through directly, from `%PATHEXT%` where it is set, each
/// with its leading dot. `.bat` and `.cmd` are left out: they start through `cmd.exe`, which reads
/// the line again as its own syntax, and the sandbox refuses an argument it would act on.
///
/// Empty off Windows, where a program is found under the name it was given.
fn executable_extensions(pathext: Option<&OsStr>) -> Vec<String> {
    if !cfg!(windows) {
        return Vec::new();
    }
    let given = pathext.and_then(OsStr::to_str).unwrap_or(".COM;.EXE");
    given
        .split(';')
        .map(|extension| extension.trim().to_ascii_lowercase())
        .filter(|extension| matches!(extension.as_str(), ".com" | ".exe"))
        .collect()
}

/// The path a declaration's program starts from.
///
/// A name with no extension is tried with each of `extensions` before the name itself, which is how
/// Windows finds `npx` as `npx.exe`, and why the extensionless sh shim npm installs beside it does
/// not shadow it.
///
/// A directory a stage may write is not searched, and neither is a file that is a link into one,
/// so a program a confined stage planted in a `PATH` entry is not the one an approval of the name
/// starts ([SERVERS-5](../../../docs/specs/mcp-servers.md#SERVERS-5)).
fn resolve(
    program: &str,
    path: Option<&OsStr>,
    searched: &[PathBuf],
    extensions: &[String],
) -> Result<PathBuf, String> {
    let given = Path::new(program);
    if given.is_absolute() {
        return Ok(given.to_path_buf());
    }
    if given.components().count() != 1 {
        return Err(t!(servers_program_relative, program = shown(program)));
    }
    if path.is_none() {
        return Err(t!(servers_program_without_path, program = shown(program)));
    }
    let added = extensions
        .iter()
        .filter(|_| given.extension().is_none())
        .map(|extension| format!("{program}{extension}"));
    let spellings: Vec<String> = added.chain(std::iter::once(program.to_string())).collect();
    searched
        .iter()
        .flat_map(|directory| spellings.iter().map(move |name| directory.join(name)))
        .find(|candidate| {
            startable(candidate)
                && candidate.to_str().is_some()
                && outside_stage_writable(candidate)
        })
        .ok_or_else(|| t!(servers_program_not_found, program = shown(program)))
}

/// A program of the same name that a `PATH` entry ahead of `program`'s holds, and that a lookup by
/// name does not take because a stage may write it.
fn passed_over(program: &Path, searched: &[PathBuf]) -> Option<PathBuf> {
    let name = program.file_name()?;
    let own = program.parent()?;
    let ahead = searched.iter().position(|directory| directory == own)?;
    searched[..ahead]
        .iter()
        .map(|directory| directory.join(name))
        .find(|candidate| startable(candidate) && !outside_stage_writable(candidate))
}

/// Whether a program found in a `PATH` entry lies outside every directory a stage may write.
///
/// Unit tests ask a list of their own, since the process-wide record fills with every directory
/// any test opens a workspace in, scratch directories' parents among them.
fn outside_stage_writable(candidate: &Path) -> bool {
    #[cfg(not(test))]
    {
        bravebot_sandbox::programs::outside_stage_writable(candidate)
    }
    #[cfg(test)]
    {
        STAGE_WRITABLE.with(|writable| {
            bravebot_sandbox::programs::outside_stage_writable_with(
                candidate,
                &writable.borrow(),
                &[],
            )
        })
    }
}

#[cfg(test)]
thread_local! {
    static STAGE_WRITABLE: std::cell::RefCell<Vec<PathBuf>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// Whether a file is there to be started.
fn startable(path: &Path) -> bool {
    let Ok(metadata) = std::fs::metadata(path) else {
        return false;
    };
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        metadata.is_file() && metadata.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    {
        metadata.is_file()
    }
}

/// What the person said to SERVERS-4's question.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Answer {
    /// Approve this declaration.
    Once,
    /// Approve it, and every server a checkout in this project requests from now on.
    Project,
    /// Leave it out of this session.
    No,
}

impl Answer {
    /// What a typed line answers: 1 and 2 approve, and anything else is a no.
    pub fn typed(line: &str) -> Self {
        match line.trim() {
            "1" => Self::Once,
            "2" => Self::Project,
            _ => Self::No,
        }
    }
}

/// SERVERS-4's question about one server.
pub struct Question<'a> {
    pub alias: &'a str,
    /// The settings file that requested it, relative to the project where it is inside it.
    pub file: &'a str,
    pub declaration: &'a Declaration,
    /// Where a local server's program resolved to.
    pub program: Option<&'a PathBuf>,
    /// Whether the person approved this alias as something else.
    pub changed: bool,
    /// Where the server is one an installed plugin carries: the plugin's name and the digest an
    /// approval of it binds to, which is the one drawn (PLUGIN-7).
    pub plugin: Option<(&'a str, Digest)>,
}

/// The line saying which path a local server's program resolved to, drawn only where that differs
/// from the program as the declaration gave it (SERVERS-4).
fn runs(alias: &str, declaration: &Declaration, program: &Path) -> Option<String> {
    let Declaration::Stdio { argv, .. } = declaration else {
        return None;
    };
    (argv.first().map(Path::new) != Some(program)).then(|| {
        format!(
            "{}{}",
            indent(alias),
            t!(
                servers_program,
                path = shown(&program.display().to_string())
            )
        )
    })
}

/// The `runs` line for `declaration`, resolved the way a session resolves it, for the question
/// `bravebot mcp add`, `approve` and `enable` ask (SERVERS-3). None for a remote server, for a
/// program given as the path it runs, and for one that does not resolve here.
pub fn resolved_program_line(
    alias: &str,
    declaration: &Declaration,
    environment: &dyn Fn(&str) -> Option<OsString>,
) -> Option<String> {
    match planned(declaration, environment) {
        Ok(Plan::Stdio { program, .. }) => runs(alias, declaration, &program),
        _ => None,
    }
}

impl Question<'_> {
    /// The digest an answer to this question is recorded against: the declaration's own, or the
    /// one that also names the plugin and its directory for a server a plugin carries.
    pub fn digest(&self) -> Digest {
        match self.plugin {
            Some((_, digest)) => digest,
            None => self.declaration.digest(),
        }
    }

    /// Every line drawn above the answers.
    pub fn lines(&self) -> Vec<String> {
        self.lines_as(false).0
    }

    /// [`Question::lines`] for a screen that draws the words of the result shapes apart: the lines
    /// and the rows of words (see [`drawn_apart`]). The rows are drawn under the lines.
    pub fn lines_apart(&self) -> (Vec<String>, Vec<String>) {
        self.lines_as(true)
    }

    fn lines_as(&self, apart: bool) -> (Vec<String>, Vec<String>) {
        let digest = self.digest();
        let indent = indent(self.alias);
        let (mut lines, words) = drawn_as(self.alias, self.declaration, &digest.short(), apart);
        let mut under = vec![format!(
            "{indent}{}",
            t!(servers_requested_by, file = self.file)
        )];
        if let Some((plugin, _)) = self.plugin {
            under.push(format!(
                "{indent}{}",
                t!(servers_carried_by, plugin = plugin)
            ));
        }
        if let Some(program) = self.program {
            under.extend(runs(self.alias, self.declaration, program));
        }
        lines.splice(1..1, under);
        if self.changed {
            lines.push(format!("{indent}{}", t!(servers_changed)));
        }
        lines.extend(fetching(self.alias, self.declaration));
        (lines, words)
    }

    /// The question and its three answers, drawn under [`Question::lines`].
    pub fn choices(&self) -> Vec<String> {
        vec![
            format!("  {}", t!(mcp_question)),
            format!("  1. {}", t!(servers_answer_once)),
            format!("  2. {}", t!(servers_answer_project)),
            format!("  3. {}", t!(servers_answer_no)),
        ]
    }

    /// The words written after the choices, where the answer is typed.
    pub fn answer_prompt() -> String {
        format!("  {}", t!(servers_answer))
    }
}

impl<R: BufRead, W: Write> Asker for Person<R, W> {
    fn anybody_there(&self) -> bool {
        self.present
    }

    /// The terminal draws the form wherever somebody is at it.
    fn can_put_a_form(&self) -> bool {
        self.present
    }

    /// Draw the question and read the answer. Anything but 1 or 2, and the end of the input, is 3.
    fn ask_to_start(&mut self, question: &Question<'_>) -> Answer {
        say(self, "");
        for line in question.lines() {
            say(self, line);
        }
        say(self, "");
        for line in question.choices() {
            say(self, line);
        }
        let _ = write!(self.screen, "{} ", Question::answer_prompt());
        let _ = self.screen.flush();
        let mut typed = String::new();
        match self.answers.read_line(&mut typed) {
            Ok(0) | Err(_) => Answer::No,
            Ok(_) => Answer::typed(&typed),
        }
    }

    /// Draw where a server's reply pointed and read the answer. Only a yes moves it, and the end of
    /// the input is a no.
    fn ask_to_move(&mut self, request: &MoveRequest) -> bool {
        say(self, "");
        say(
            self,
            format!(
                "  {}",
                t!(
                    mcp_move_declared,
                    alias = request.alias.as_str(),
                    url = shown(&request.declared)
                )
            ),
        );
        say(
            self,
            format!(
                "  {}",
                t!(mcp_move_destination, url = shown(&request.destination))
            ),
        );
        say(
            self,
            format!(
                "  {}",
                t!(mcp_move_reaching, authority = shown(&request.authority))
            ),
        );
        say(self, format!("  {}", t!(mcp_move_explained)));
        if !request.may_record {
            say(self, format!("  {}", t!(mcp_move_this_session_only)));
        }
        say(self, "");
        let _ = write!(self.screen, "  {} {} ", t!(mcp_move_title), t!(line_answer));
        let _ = self.screen.flush();
        let mut typed = String::new();
        match self.answers.read_line(&mut typed) {
            Ok(0) | Err(_) => false,
            Ok(_) => typed.trim().to_lowercase() == t!(line_answer_yes),
        }
    }
}

/// A declaration as a person reads it: the alias, the transport and what it runs or reaches on the
/// first line, and under it the names it receives, the files it may read, where it runs, and the
/// digest.
///
/// Every argument is shown as the word it is, quoted where it holds a space or anything a terminal
/// would not draw as itself, so `a b` and `"a b"` are told apart on the screen as they are in argv.
/// A stored value is not shown: its name is, marked stored, and a file it names is shown as a read.
pub fn drawn(alias: &str, declaration: &Declaration, digest: &str) -> Vec<String> {
    drawn_as(alias, declaration, digest, false).0
}

/// [`drawn`] for a screen that draws the words of a declaration's result shapes apart from the
/// driver's: the first list is the lines, with each shape said without the words of its enums, and
/// the second is one row for each of those words, `tool.field: word`, for the screen to draw
/// behind its server-content marker (SERVERS-33, R15). Whole between them: nothing is cut.
pub fn drawn_apart(
    alias: &str,
    declaration: &Declaration,
    digest: &str,
) -> (Vec<String>, Vec<String>) {
    drawn_as(alias, declaration, digest, true)
}

fn drawn_as(
    alias: &str,
    declaration: &Declaration,
    digest: &str,
    apart: bool,
) -> (Vec<String>, Vec<String>) {
    let what = match declaration {
        Declaration::Stdio { argv, .. } => argv
            .iter()
            .map(|word| shown(word))
            .collect::<Vec<_>>()
            .join(" "),
        Declaration::Http { url, .. } => shown(url),
    };
    let indent = indent(alias);
    let mut lines = vec![format!(
        "  {}   {}   {what}",
        shown(alias),
        declaration.transport()
    )];
    let names: Vec<String> = declaration
        .stored()
        .map(|name| t!(mcp_variable_stored, name = name))
        .chain(declaration.variables().iter().cloned())
        .collect();
    if !names.is_empty() {
        lines.push(format!(
            "{indent}{}",
            t!(mcp_variables, names = names.join(", "))
        ));
    }
    for file in declaration.reads() {
        lines.push(format!("{indent}{}", t!(mcp_may_read, path = shown(file))));
    }
    if let Declaration::Stdio {
        directory: Some(directory),
        ..
    } = declaration
    {
        lines.push(format!(
            "{indent}{}",
            t!(mcp_directory, path = shown(directory))
        ));
    }
    lines.extend(headers_line(declaration).map(|line| format!("{indent}{line}")));
    // The scopes are part of the digest an approval binds to, so they are said (SERVERS-30).
    if !declaration.oauth_scopes().is_empty() {
        lines.push(format!(
            "{indent}{}",
            t!(mcp_scopes, scopes = declaration.oauth_scopes().join(" "))
        ));
    }
    lines.extend(limit_lines(declaration, &indent));
    if declaration.sends_delegate_number() {
        lines.push(format!(
            "{indent}{}",
            t!(mcp_declaration_sends_delegate_number)
        ));
    }
    if declaration.is_trusted() {
        lines.push(format!("{indent}{}", t!(mcp_declaration_trusted)));
    }
    let (shape_lines, words) = result_shape_lines_as(declaration, apart);
    lines.extend(
        shape_lines
            .into_iter()
            .map(|line| format!("{indent}{line}")),
    );
    lines.extend(choices_line(declaration).map(|line| format!("{indent}{line}")));
    lines.extend(applies_line(declaration).map(|line| format!("{indent}{line}")));
    lines.extend(covered_line(declaration).map(|line| format!("{indent}{line}")));
    lines.extend(event_senders_line(declaration).map(|line| format!("{indent}{line}")));
    lines.push(format!("{indent}{}", t!(mcp_digest, digest = digest)));
    (lines, words)
}

/// The lines of [`drawn_as`] that say the timeouts, the hosts, the sandbox image and which tools
/// the declaration offers, and whether it asks about every call.
fn limit_lines(declaration: &Declaration, indent: &str) -> Vec<String> {
    let mut lines = Vec::new();
    let timeouts = declaration.timeouts();
    if !timeouts.is_default() {
        lines.push(format!(
            "{indent}{}",
            t!(
                mcp_timeouts,
                startup = timeouts.startup().as_secs(),
                tool = timeouts.tool().as_secs()
            )
        ));
    }
    if let Some(hosts) = declaration.allowed_hosts() {
        lines.push(format!(
            "{indent}{}",
            match hosts.is_empty() {
                true => t!(mcp_allowed_hosts_none).to_string(),
                false => t!(mcp_allowed_hosts, hosts = hosts.join(", ")),
            }
        ));
    }
    if let bravebot_config::mcp::Backend::OpenShell { image } = declaration.backend() {
        lines.push(format!("{indent}{}", t!(mcp_openshell, image = image)));
    }
    if !declaration.tools().is_empty() {
        lines.push(format!(
            "{indent}{}",
            t!(
                mcp_declaration_tools,
                names = declaration.tools().join(", ")
            )
        ));
    }
    if !declaration.exclude_tools().is_empty() {
        lines.push(format!(
            "{indent}{}",
            t!(
                mcp_declaration_exclude_tools,
                names = declaration.exclude_tools().join(", ")
            )
        ));
    }
    if declaration.asks_every_call() {
        lines.push(format!("{indent}{}", t!(mcp_declaration_asks_every_call)));
    }
    lines
}

/// The line that names the headers an HTTP declaration sends, each as the variable it reads, or
/// nothing where it sends none.
fn headers_line(declaration: &Declaration) -> Option<String> {
    let mut header_items: Vec<String> = Vec::new();
    if let Some(bearer) = declaration.bearer_env() {
        header_items.push(format!("Authorization: Bearer ${bearer}"));
    }
    for (header, var) in declaration.env_http_headers() {
        header_items.push(format!("{header}: ${var}"));
    }
    (!header_items.is_empty()).then(|| t!(mcp_headers, headers = header_items.join(", ")))
}

/// The line that says which arguments of a server's tools take a choice, each as `tool:argument`
/// as `--choice` spells it, or nothing where the declaration names none (SERVERS-22).
pub fn choices_line(declaration: &Declaration) -> Option<String> {
    let pairs: Vec<String> = declaration
        .choice_arguments()
        .iter()
        .flat_map(|(tool, arguments)| {
            arguments
                .iter()
                .map(move |argument| format!("{}:{}", shown(tool), shown(argument)))
        })
        .collect();
    (!pairs.is_empty()).then(|| t!(mcp_declaration_choice_arguments, pairs = pairs.join(", ")))
}

/// The arguments a row of a plan's apply step may fill, as `tool:argument=kind`, or nothing where
/// the declaration names none.
pub fn applies_line(declaration: &Declaration) -> Option<String> {
    let named: Vec<String> = declaration
        .apply_arguments()
        .iter()
        .flat_map(|(tool, arguments)| {
            arguments.iter().map(move |(argument, kind)| {
                format!("{}:{}={}", shown(tool), shown(argument), shown(kind))
            })
        })
        .collect();
    (!named.is_empty()).then(|| t!(mcp_declaration_apply_arguments, named = named.join(", ")))
}

/// The lines that say which tools have a shape for their result and what it is, one for each
/// tool, or none where the declaration names none (SERVERS-33). The shape is the person's own
/// words, drawn with the escapes any name is drawn with.
pub fn result_shape_lines(declaration: &Declaration) -> Vec<String> {
    result_shape_lines_as(declaration, false).0
}

/// [`result_shape_lines`], and where `apart` the shapes said without the words of their enums and
/// the names of their fields, and those words as rows (see [`drawn_apart`]): `tool.field: word` for
/// each word of an enum, and `tool.field` for a field that has none, so every field name is drawn
/// once, behind the margin. The rows are empty otherwise.
fn result_shape_lines_as(declaration: &Declaration, apart: bool) -> (Vec<String>, Vec<String>) {
    let mut words = Vec::new();
    let lines = declaration
        .result_shapes()
        .iter()
        .map(|(tool, shape)| {
            let said = match apart {
                true => shape.words(),
                false => shape.describe(),
            };
            if apart {
                for (field, spec) in shape.fields() {
                    let values = spec.values();
                    if values.is_empty() {
                        words.push(format!("{tool}.{field}"));
                    }
                    words.extend(
                        values
                            .into_iter()
                            .map(|word| format!("{tool}.{field}: {word}")),
                    );
                }
            }
            t!(
                mcp_declaration_result_shape,
                tool = shown(tool),
                shape = shown(&said)
            )
        })
        .collect();
    (lines, words)
}

/// The tools a declaration marks as running on a person's approval of a plan, or nothing where it
/// marks none.
pub fn covered_line(declaration: &Declaration) -> Option<String> {
    let named: Vec<String> = declaration
        .covered_tools()
        .iter()
        .map(|tool| shown(tool))
        .collect();
    (!named.is_empty()).then(|| t!(mcp_declaration_covered_tools, named = named.join(", ")))
}

/// The senders whose events a declaration lets the server hand over, or nothing where it lists
/// none (SERVERS-29). Shown in the question a person approves under, since an approval of the
/// server is an approval of what it may leave waiting for a session.
pub fn event_senders_line(declaration: &Declaration) -> Option<String> {
    let named: Vec<String> = declaration
        .event_senders()
        .iter()
        .map(|sender| shown(sender))
        .collect();
    (!named.is_empty()).then(|| t!(mcp_declaration_event_senders, senders = named.join(", ")))
}

/// The margin the lines under a declaration's first one start at.
pub fn indent(alias: &str) -> String {
    " ".repeat(2 + shown(alias).chars().count() + 3)
}

/// What is wrong with a declaration, as a person reads it.
pub fn problem(found: &Problem) -> String {
    match found {
        Problem::Alias => t!(mcp_problem_alias).to_string(),
        Problem::NotAnObject => t!(mcp_problem_not_an_object).to_string(),
        Problem::Transport => t!(mcp_problem_transport).to_string(),
        Problem::Key(key) => t!(mcp_problem_key, key = shown(key)),
        Problem::Program => t!(mcp_problem_program).to_string(),
        Problem::Name => t!(mcp_problem_name).to_string(),
        Problem::Env => t!(mcp_problem_env).to_string(),
        Problem::Value(name) => t!(mcp_problem_value, name = shown(name)),
        Problem::Twice(name) => t!(mcp_problem_twice, name = shown(name)),
        Problem::Reads => t!(mcp_problem_reads).to_string(),
        Problem::Directory => t!(mcp_problem_directory).to_string(),
        Problem::Url => t!(mcp_problem_url).to_string(),
        Problem::Credentials => t!(mcp_problem_credentials).to_string(),
        Problem::Header(name) => t!(mcp_problem_header, name = shown(name)),
        Problem::Remote(key) => t!(mcp_problem_remote, key = *key),
        Problem::Timeout(key) => t!(
            mcp_problem_timeout,
            key = *key,
            most = mcp::MAX_TIMEOUT_SECS
        ),
        Problem::Tool(name) => t!(mcp_problem_tool, name = shown(name)),
        Problem::Tools(key) => t!(mcp_problem_tools, key = *key),
        Problem::Hosts(entry) if entry.is_empty() => t!(mcp_problem_hosts_list).to_string(),
        Problem::Hosts(entry) => t!(mcp_problem_hosts, entry = shown(entry)),
        Problem::AskEveryCall => t!(mcp_problem_ask_every_call).to_string(),
        Problem::SendDelegateNumber => t!(mcp_problem_send_delegate_number).to_string(),
        Problem::Trusted => t!(mcp_problem_trusted).to_string(),
        Problem::ResultShape => t!(mcp_problem_result_shape).to_string(),
        Problem::ReleaseBoth => t!(mcp_problem_release_both).to_string(),
        Problem::PersonOnly(key) => t!(mcp_problem_person_only, key = *key).to_string(),
        Problem::Choice => t!(mcp_problem_choice).to_string(),
        Problem::ChoiceWithoutAsking => t!(mcp_problem_choice_without_asking).to_string(),
        Problem::Backend("image") => t!(mcp_problem_backend_image).to_string(),
        Problem::Backend(_) => t!(mcp_problem_backend).to_string(),
        Problem::Apply => t!(mcp_problem_apply).to_string(),
        Problem::ApplyWhileAsking => t!(mcp_problem_apply_while_asking).to_string(),
        Problem::PlanCovers => t!(mcp_problem_plan_covers).to_string(),
        Problem::EventSenders => t!(mcp_problem_event_senders).to_string(),
        Problem::Scope => t!(mcp_problem_scope).to_string(),
    }
}

/// Why nothing is declared or recorded on a machine with no state directory.
pub fn no_state_directory() -> String {
    t!(
        mcp_no_state_directory,
        variables = crate::home::PROFILE_VARIABLES.join(" or ")
    )
}

/// Record the approval of `declaration`'s digest, and of nothing else: the alias is kept beside it
/// as the name it was asked about under, and is not what was approved. The error is why the file
/// was not written.
pub fn record(
    directory: &Path,
    declarations: &Declarations,
    approvals: &mut Approvals,
    alias: &str,
    declaration: &Declaration,
) -> Result<(), String> {
    approvals.approve(alias, declaration.digest());
    approvals.keep_only(declarations);
    let path = mcp::approvals_file(directory);
    crate::home::replace(&path, approvals.to_text()).map_err(|error| {
        t!(
            mcp_not_written,
            path = crate::confirm::shown_path(&path),
            error = error.to_string()
        )
    })
}

/// Keep a yes: the approval of this digest, and the project where answer 2 gave one.
///
/// Returns what could not be kept, since the server is still used in this session: the person
/// said yes, and a file that would not take the answer does not unsay it.
#[expect(
    clippy::too_many_arguments,
    reason = "settle, the one caller, holds the home, both loaded stores and the answered declaration separately"
)]
fn keep(
    home: &Home,
    directory: &Path,
    declarations: &Declarations,
    approvals: &mut Approvals,
    projects: &mut Projects,
    project: Option<&Path>,
    alias: &str,
    declaration: &Declaration,
) -> Vec<String> {
    if !home.writable {
        return vec![t!(servers_for_this_session_only, alias = alias)];
    }
    let mut unkept = Vec::new();
    if let Err(reason) = record(directory, declarations, approvals, alias, declaration) {
        unkept.push(t!(servers_not_kept, alias = alias, reason = reason));
    }
    if let Some(project) = project {
        let recorded = projects.add(project)
            && crate::home::replace(&mcp::projects_file(directory), projects.to_text()).is_ok();
        if !recorded {
            unkept.push(t!(
                servers_project_not_kept,
                path = shown(&project.display().to_string())
            ));
        }
    }
    unkept
}

/// The lines a question about `declaration` draws where its program fetches what it runs, under the
/// margin `alias` sets (SERVERS-6). None for any other.
pub fn fetching(alias: &str, declaration: &Declaration) -> Vec<String> {
    let Declaration::Stdio { argv, .. } = declaration else {
        return Vec::new();
    };
    let Some(fetched) = fetches(argv) else {
        return Vec::new();
    };
    let indent = indent(alias);
    let mut lines = vec![format!(
        "{indent}{}",
        t!(servers_fetches, runner = shown(&fetched.runner))
    )];
    lines.extend(fetched.unpinned.into_iter().map(|unpinned| {
        let line = match unpinned {
            Unpinned::Package(package) => t!(servers_unpinned, package = shown(&package)),
            Unpinned::Unread(flag) => t!(
                servers_unread,
                flag = shown(&flag),
                runner = shown(&fetched.runner)
            ),
        };
        format!("{indent}{line}")
    }));
    lines
}

/// Start every planned server, and wait for each handshake for the startup bound its declaration
/// gives it.
///
/// A remote server whose handshake was redirected off its declaration is not started, and is in
/// `hops` for the person to be asked about.
fn start(
    plans: Vec<(String, Plan)>,
    home: &Home,
    diagnostics: Stream,
    notes: &mut Vec<String>,
    hops: &mut Vec<Hop>,
) -> Vec<crate::mcp::Reached> {
    start_offering(plans, home, diagnostics, notes, hops, false)
}

/// [`start`], telling each local server it may ask the person for input where `elicitation` is set
/// (MCP-4, SERVERS-28).
///
/// Set by the one caller that knows a prompt can be put, [`reach`], from the same decision that
/// approved the servers it starts, and it reaches only a server started on this machine under
/// confinement: a remote one is never told, and nor is one in an OpenShell sandbox, which a manifest
/// run calls and a manifest run cannot ask.
fn start_offering(
    plans: Vec<(String, Plan)>,
    home: &Home,
    diagnostics: Stream,
    notes: &mut Vec<String>,
    hops: &mut Vec<Hop>,
    elicitation: bool,
) -> Vec<crate::mcp::Reached> {
    let network = bravebot_config::run_network();
    let hosts = bravebot_config::sandbox_network::settled().map(|settled| &settled.hosts);
    start_under_offering(
        None,
        (network, hosts),
        plans,
        home,
        diagnostics,
        notes,
        hops,
        elicitation,
    )
}

/// [`start`], resolving each policy against `granting` rather than against what this machine's
/// backend reports.
///
/// The same split [`confinement`] has from [`confinement_here`], and for the same reason: which
/// paths a backend may name is a fact about the host, and a test that read it off this one could
/// only check the answer this machine gives. Whether a path missing from disk may be named is
/// `false` on Linux and `true` on macOS, so the dropping, and the note saying what was dropped,
/// are reachable on one and unreachable on the other.
///
/// The backend still spawns. Only the capabilities the policy is resolved against are the
/// caller's, so a narrower policy than this machine demanded is installed by the real sandbox,
/// which every backend can do: a profile naming fewer paths is one any of them accepts.
///
/// `session` is the network setting and host list the session settled, which each local server is
/// held to as a stage is (SANDBOX-20, SANDBOX-24).
#[cfg(all(test, unix))]
fn start_under(
    granting: Option<Capabilities>,
    session: (bravebot_sandbox::network::Network, Option<&Hosts>),
    plans: Vec<(String, Plan)>,
    home: &Home,
    diagnostics: Stream,
    notes: &mut Vec<String>,
    hops: &mut Vec<Hop>,
) -> Vec<crate::mcp::Reached> {
    start_under_offering(
        granting,
        session,
        plans,
        home,
        diagnostics,
        notes,
        hops,
        false,
    )
}

/// [`start_under`], with the opt-in [`start_offering`] describes.
#[expect(
    clippy::too_many_arguments,
    reason = "start_under's, with the one opt-in the only caller that can put a prompt sets"
)]
fn start_under_offering(
    granting: Option<Capabilities>,
    session: (bravebot_sandbox::network::Network, Option<&Hosts>),
    plans: Vec<(String, Plan)>,
    home: &Home,
    diagnostics: Stream,
    notes: &mut Vec<String>,
    hops: &mut Vec<Hop>,
    elicitation: bool,
) -> Vec<crate::mcp::Reached> {
    if plans.is_empty() {
        return Vec::new();
    }
    let (sender, received) = mpsc::channel::<Startup>();
    let mut waiting: Vec<(String, Instant, u64)> = Vec::new();
    let sandbox = plans
        .iter()
        .any(|(_, plan)| matches!(plan, Plan::Stdio { .. }))
        .then(bravebot_sandbox::for_current_platform);
    // A declaration's file can be edited by hand, so `add` keeping reads out of here is not enough.
    let state = state_directory(home);
    // Said only of a server that did not start, where it may be the reason.
    let mut skipped: Vec<(String, String)> = Vec::new();

    for (alias, plan) in plans {
        let sender = sender.clone();
        match plan {
            Plan::Stdio {
                program,
                arguments,
                variables,
                searched,
                mut reads,
                directory,
                declared,
                timeouts,
                tools,
                exclude_tools,
                allowed_hosts,
                ask_every_call,
                choice_arguments,
                apply_arguments,
                covered_tools,
                event_senders,
                send_delegate_number,
                trusted,
                shapes,
            } => {
                reads.retain(|file| state.as_ref().is_none_or(|state| !file.starts_with(state)));
                if let Some(earlier) = passed_over(&program, &searched) {
                    let note = t!(
                        servers_program_passed_over,
                        alias = alias.as_str(),
                        earlier = shown(&earlier.display().to_string()),
                        program = shown(&program.display().to_string())
                    );
                    skipped.push((alias.clone(), note));
                }
                let launched = launch_stdio(
                    &alias,
                    StdioFields {
                        program: &program,
                        arguments: &arguments,
                        variables,
                        searched: &searched,
                        reads: &reads,
                        directory: directory.as_deref(),
                        declared: &declared,
                        allowed_hosts: allowed_hosts.as_deref(),
                        granting: granting.as_ref(),
                        session,
                    },
                    sandbox.as_ref(),
                    home,
                    diagnostics,
                    notes,
                );
                let (server, effective, throwaway) = match launched {
                    Ok(launched) => launched,
                    Err(note) => {
                        notes.push(note);
                        continue;
                    }
                };
                schedule(&mut waiting, sender, alias, timeouts, move |_| {
                    // Held apart from the handshake, so a server that fails one has been stopped
                    // by the time its home is removed.
                    let outcome = handshake_local(
                        server,
                        declared,
                        Some(effective),
                        timeouts,
                        &tools,
                        &exclude_tools,
                        elicitation,
                        event_senders,
                    )
                    .map(|reached| match throwaway {
                        Some(throwaway) => reached.holding(throwaway),
                        None => reached,
                    })
                    .map(|reached| {
                        reached
                            .asking_every_call(ask_every_call)
                            .choosing(choice_arguments)
                            .applying(apply_arguments)
                            .covered(covered_tools)
                            .sending_delegate_number(send_delegate_number)
                            .trusting(trusted)
                            .shaping(shapes)
                    });
                    (outcome, None)
                });
            }
            Plan::OpenShell {
                program,
                arguments,
                image,
                declared,
                timeouts,
                tools,
                exclude_tools,
                allowed_hosts,
                ask_every_call,
                choice_arguments,
                apply_arguments,
                covered_tools,
                send_delegate_number,
                trusted,
                shapes,
            } => {
                #[cfg(not(unix))]
                {
                    let _ = (program, arguments, image, declared, tools, exclude_tools);
                    let _ = (allowed_hosts, ask_every_call, choice_arguments, timeouts);
                    let _ = (
                        apply_arguments,
                        covered_tools,
                        send_delegate_number,
                        trusted,
                        shapes,
                    );
                    notes.push(t!(servers_openshell_unsupported, alias = alias).to_string());
                    continue;
                }
                #[cfg(unix)]
                {
                    sweep_openshell(home, notes);
                    let places = OpenShellPlaces::of(home);
                    let hosts = openshell_hosts(session, allowed_hosts.as_deref());
                    let fields = OpenShellFields {
                        program,
                        arguments,
                        image,
                        declared,
                        tools,
                        exclude_tools,
                        ask_every_call,
                        choice_arguments,
                        apply_arguments,
                        covered_tools,
                        send_delegate_number,
                        trusted,
                        shapes,
                    };
                    schedule(&mut waiting, sender, alias, timeouts, move |alias| {
                        let outcome = start_and_handshake_in_openshell(
                            alias,
                            fields,
                            hosts,
                            &places,
                            timeouts,
                            diagnostics,
                        );
                        (outcome, None)
                    });
                }
            }
            Plan::Http {
                url,
                headers,
                declared,
                declaration,
                timeouts,
                tools,
                exclude_tools,
                ask_every_call,
            } => {
                schedule(&mut waiting, sender, alias, timeouts, move |alias| {
                    // A server the person signed in to is sent the access token of that sign-in,
                    // made for this declaration and no other (SERVERS-30).
                    let bearer: Option<Box<dyn bravebot_mcp::oauth::Bearer>> =
                        (!declaration.oauth_scopes().is_empty()).then(|| {
                            Box::new(crate::mcp_oauth::StoredSignIn::open(
                                alias,
                                &declared.to_string(),
                            )) as Box<dyn bravebot_mcp::oauth::Bearer>
                        });
                    let sends_number = declaration.sends_delegate_number();
                    let trusted = declaration.is_trusted();
                    let shapes = declaration.result_shapes().canonical();
                    let (outcome, hop) = handshake_remote(
                        alias,
                        url.clone(),
                        headers,
                        bearer,
                        declared,
                        timeouts,
                        &tools,
                        &exclude_tools,
                    );
                    let outcome = outcome.map(|reached| {
                        reached
                            .asking_every_call(ask_every_call)
                            .sending_delegate_number(sends_number)
                            .trusting(trusted)
                            .shaping(shapes)
                    });
                    let hop = hop.map(|destination| Hop {
                        alias: alias.to_string(),
                        url,
                        declared,
                        declaration,
                        destination,
                    });
                    (outcome, hop)
                });
            }
        }
    }
    drop(sender);
    let started = collect_handshakes(waiting, &received, notes, hops);
    skipped.retain(|(alias, _)| !started.iter().any(|server| server.alias() == alias));
    notes.extend(skipped.into_iter().map(|(_, note)| note));
    started
}

/// The fields of a local server's plan that its launch reads.
struct StdioFields<'a> {
    program: &'a Path,
    arguments: &'a [String],
    variables: Variables,
    searched: &'a [PathBuf],
    reads: &'a [PathBuf],
    directory: Option<&'a Path>,
    declared: &'a Digest,
    allowed_hosts: Option<&'a [String]>,
    /// The capabilities the policy is resolved against, where the caller names them.
    granting: Option<&'a Capabilities>,
    /// The network setting and host list the session settled.
    session: (bravebot_sandbox::network::Network, Option<&'a Hosts>),
}

/// Start a local server confined, in the order a launch has to go: its program as text, a sandbox
/// to confine it with, a directory that is not a credential location, its own home, a policy for
/// this machine, the session's network setting, and then the process.
///
/// The server, the view of the policy it was started under and the throwaway home that keeps its
/// directory for as long as it runs. The error is the finished note saying why it was not started,
/// and `notes` gets the one that says which paths the backend could not name, which a started
/// server has as well.
fn launch_stdio(
    alias: &str,
    fields: StdioFields<'_>,
    sandbox: Option<&Result<Box<dyn bravebot_sandbox::Sandbox>, bravebot_sandbox::SandboxError>>,
    home: &Home,
    diagnostics: Stream,
    notes: &mut Vec<String>,
) -> Result<(StdioServer, EffectivePolicy, Option<SessionScratch>), String> {
    let StdioFields {
        program,
        arguments,
        variables,
        searched,
        reads,
        directory,
        declared,
        allowed_hosts,
        granting,
        session,
    } = fields;
    let Some(program_text) = program.to_str() else {
        return Err(t!(
            servers_not_reached,
            alias = alias,
            reason = t!(
                servers_program_not_text,
                program = program.to_string_lossy()
            )
            .to_string()
        )
        .to_string());
    };
    let sandbox = match sandbox {
        Some(Ok(sandbox)) => sandbox,
        Some(Err(error)) => {
            return Err(t!(
                servers_not_confined,
                alias = alias,
                reason = error.to_string()
            )
            .to_string());
        }
        None => unreachable!("a sandbox is looked for wherever a local server is"),
    };
    if let Some(reason) = directory.and_then(directory_refused) {
        return Err(t!(servers_not_reached, alias = alias, reason = reason).to_string());
    }
    let (own, throwaway) = own_home(home, declared).map_err(|(place, error)| {
        t!(
            servers_no_home,
            alias = alias,
            path = crate::confirm::shown_path(&place),
            reason = error.to_string()
        )
        .to_string()
    })?;
    let Some(policy) = confinement_here(program, searched, reads, directory, &own) else {
        return Err(t!(servers_no_confinement_here, alias = alias).to_string());
    };
    let granted = granting.cloned().unwrap_or_else(|| sandbox.capabilities());
    let hosts = crate::confine::hosts_for_a_server(session.1, allowed_hosts);
    let (policy, proxied) = crate::confine::held_to_the_session_network(
        policy,
        program,
        session.0,
        hosts.as_ref(),
        &granted,
    )
    .map_err(|reason| t!(servers_not_confined, alias = alias, reason = reason).to_string())?;
    let (policy, effective, note) = nameable(alias, policy, &granted);
    notes.extend(note);
    keep_out_what_it_may_write(&policy);
    let variables = proxied
        .into_iter()
        .fold(at_home(variables, &own), |held, (name, value)| {
            held.with(name, value)
        });
    let server = StdioServer::launch(
        alias,
        program_text,
        arguments,
        variables,
        sandbox.as_ref(),
        &policy,
        diagnostics,
    )
    .map_err(|error| {
        t!(
            servers_not_reached,
            alias = alias,
            reason = error.to_string()
        )
        .to_string()
    })?;
    Ok((server, effective, throwaway))
}

/// Wait for each handshake thread's outcome until its own deadline, and turn each into a note, a
/// started server or a hop for the person to be asked about. The servers started come back in
/// alias order, and the ones that ran out of time are noted after the rest.
fn collect_handshakes(
    mut waiting: Vec<(String, Instant, u64)>,
    received: &mpsc::Receiver<(String, McpResult<crate::mcp::Reached>, Option<Hop>)>,
    notes: &mut Vec<String>,
    hops: &mut Vec<Hop>,
) -> Vec<crate::mcp::Reached> {
    let mut started = Vec::new();
    let mut slow: Vec<(String, u64)> = Vec::new();
    while !waiting.is_empty() {
        // Each server is waited for until its own deadline, so one given longer than another
        // does not hold the rest of them to its figure.
        let next = waiting
            .iter()
            .map(|(_, deadline, _)| *deadline)
            .min()
            .unwrap_or_else(Instant::now);
        let Ok((alias, outcome, hop)) =
            received.recv_timeout(next.saturating_duration_since(Instant::now()))
        else {
            let now = Instant::now();
            for (alias, _, seconds) in waiting.iter().filter(|(_, deadline, _)| *deadline <= now) {
                slow.push((alias.clone(), *seconds));
            }
            waiting.retain(|(_, deadline, _)| *deadline > now);
            continue;
        };
        if !waiting.iter().any(|(waited, _, _)| *waited == alias) {
            // Answered after it was given up on.
            continue;
        }
        waiting.retain(|(waited, _, _)| *waited != alias);
        match (outcome, hop) {
            (Ok(mut server), _) => {
                notes.extend(server.take_notes());
                started.push(server);
            }
            (Err(_), Some(hop)) => hops.push(hop),
            // A server the person signed in to that turned the sign-in away: the one sentence that
            // names the command that signs in again, drawn from the alias and nothing a server said.
            (Err(bravebot_mcp::McpError::SignInNeeded), None) => {
                notes.push(crate::mcp_oauth::the_sign_in_is_needed(&alias))
            }
            // Only a server started on its own thread, as one in an OpenShell sandbox is, can be
            // refused its confinement after the loop has moved on.
            (Err(bravebot_mcp::McpError::Confinement(reason)), None) => {
                notes.push(t!(servers_not_confined, alias = alias, reason = reason).to_string())
            }
            (Err(error), None) => notes.push(
                t!(
                    servers_no_handshake,
                    alias = alias,
                    reason = error.to_string()
                )
                .to_string(),
            ),
        }
    }
    for (alias, seconds) in slow {
        notes.push(t!(servers_too_slow, alias = alias, seconds = seconds).to_string());
    }
    started.sort_by(|one, other| one.alias().cmp(other.alias()));
    started
}

/// What one server's startup worker sends back: its alias, how its handshake went, and where its
/// handshake was redirected to, for a remote server a hop refused it.
type Startup = (String, McpResult<crate::mcp::Reached>, Option<Hop>);

/// Give the server `alias` its deadline and run `work` on a thread of its own, which sends the
/// outcome and the hop `work` returns to `sender`.
///
/// The deadline is registered before the thread starts, so a handshake that never returns is still
/// given up on. `work` is given the alias, and the result it returns is carried to
/// [`collect_handshakes`] without being read here. A session that stopped waiting has no use for
/// the outcome, and dropping it where it could not be sent stops the server it holds, which for one
/// in an OpenShell sandbox removes the sandbox.
fn schedule<W>(
    waiting: &mut Vec<(String, Instant, u64)>,
    sender: mpsc::Sender<Startup>,
    alias: String,
    timeouts: Timeouts,
    work: W,
) where
    W: FnOnce(&str) -> (McpResult<crate::mcp::Reached>, Option<Hop>) + Send + 'static,
{
    waiting.push(wait_for(&alias, timeouts));
    std::thread::spawn(move || {
        let (outcome, hop) = work(&alias);
        let _ = sender.send((alias, outcome, hop));
    });
}

/// The server `alias`, the time its handshake is given up on, and the seconds each of its
/// requests was given: `initialize`, `tools/list` and, where the server declared prompts,
/// `prompts/list`. A list of several pages gives each page the bound and is still given up on at
/// this time.
fn wait_for(alias: &str, timeouts: Timeouts) -> (String, Instant, u64) {
    (
        alias.to_string(),
        Instant::now() + 3 * timeouts.startup() + HANDSHAKE_SLACK,
        timeouts.startup().as_secs(),
    )
}

/// A local server's handshake, and then its list, each within the startup bound it was given.
///
/// A request that is not answered in time stops the process. Once the handshake is done the server
/// is held to its call bound instead. `elicitation` tells the server it may ask the person for input
/// (MCP-4) and is set from the decision that approved and started it, never from the server.
#[expect(
    clippy::too_many_arguments,
    reason = "the handshake's own bounds and filters, what it offers the server, and the senders its declaration lists; it has two callers"
)]
fn handshake_local(
    mut server: StdioServer,
    declared: Digest,
    confined_by: Option<EffectivePolicy>,
    timeouts: Timeouts,
    tools: &[String],
    exclude_tools: &[String],
    elicitation: bool,
    event_senders: Vec<String>,
) -> McpResult<crate::mcp::Reached> {
    server.set_bound(timeouts.startup());
    server.initialize_offering("bravebot", env!("CARGO_PKG_VERSION"), elicitation)?;
    // Listened for from here on and not before: nothing the server wrote during its handshake is an
    // event (SERVERS-29).
    server.set_event_senders(event_senders);
    let alias = server.name().to_string();
    let listing =
        bravebot_mcp::listed_or_none(&alias, server.list_tools())?.filtered(tools, exclude_tools);
    let (prompts, notes) = prompts_or_none(&alias, server.list_prompts())?;
    server.set_bound(timeouts.tool());
    let reached = crate::mcp::Reached::new(Connection::Stdio(server), listing, declared)
        .filtered_by(tools, exclude_tools)
        .with_prompts(prompts)
        .noting(notes);
    Ok(match confined_by {
        Some(policy) => reached.confined_by(policy),
        None => reached,
    })
}

/// A remote server's handshake, through the one egress gate every request passes, with where it
/// was redirected where a hop off its declaration is what refused it.
///
/// Under a policy holding the fetch capability and the grant naming this server, and no other:
/// the handshake is a request to one declared destination, and a hop off it is refused.
#[expect(
    clippy::too_many_arguments,
    reason = "the declaration's fields and the sign-in's token source, which the one caller adds"
)]
fn handshake_remote(
    alias: &str,
    url: String,
    headers: Vec<(String, String)>,
    bearer: Option<Box<dyn bravebot_mcp::oauth::Bearer>>,
    declared: Digest,
    timeouts: Timeouts,
    tools: &[String],
    exclude_tools: &[String],
) -> (McpResult<crate::mcp::Reached>, Option<Labelled<String>>) {
    let mut sink = RecordingSink::new();
    let mut routing = Routing::new();
    routing.insert_trusted("server", alias);
    let mut policy = match Policy::begin(
        routing,
        ReleasePlan::new(),
        CapabilitySet::from_iter([
            Capability::WebFetch,
            Capability::McpCall(ServerAlias::new(alias)),
        ]),
        &mut sink,
    ) {
        Ok(policy) => policy,
        Err(denial) => return (Err(McpError::Denied(denial)), None),
    };
    let egress = bravebot_net::Egress::new();
    let reached = handshake_at(
        &mut policy,
        &egress,
        alias,
        url,
        headers,
        bearer,
        declared,
        timeouts,
        tools,
        exclude_tools,
    );
    let hop = match &reached {
        Err(McpError::Denied(_)) => policy.take_server_hop(),
        _ => None,
    };
    (reached, hop)
}

#[expect(
    clippy::too_many_arguments,
    reason = "handshake_remote, the one caller, adds the policy and egress to the declaration's fields it was given"
)]
fn handshake_at(
    policy: &mut Policy<'_, RecordingSink>,
    egress: &bravebot_net::Egress,
    alias: &str,
    url: String,
    headers: Vec<(String, String)>,
    bearer: Option<Box<dyn bravebot_mcp::oauth::Bearer>>,
    declared: Digest,
    timeouts: Timeouts,
    tools: &[String],
    exclude_tools: &[String],
) -> McpResult<crate::mcp::Reached> {
    let mut server = HttpServer::new(alias, url)
        .with_headers(headers.clone())
        .starting_within(timeouts.startup());
    if let Some(bearer) = bearer {
        server = server.signed_in_with(bearer);
    }
    server.initialize(policy, egress, "bravebot", env!("CARGO_PKG_VERSION"))?;
    let listing = bravebot_mcp::listed_or_none(alias, server.list_tools(policy, egress))?
        .filtered(tools, exclude_tools);
    let (prompts, notes) = prompts_or_none(alias, server.list_prompts(policy, egress))?;
    server.set_bound(timeouts.tool());
    Ok(
        crate::mcp::Reached::new(Connection::Http(server), listing, declared)
            .filtered_by(tools, exclude_tools)
            .sending(headers)
            .with_prompts(prompts)
            .noting(notes),
    )
}

/// A handshake's prompt list, and what to say of it.
///
/// A server that rejects the request is one that offers no prompt, told to the person and kept
/// for its tools: prompts are an extra the server declared, and its rejection stopped nothing. Any
/// other failure is the handshake's, since a request that ran out of time stopped the process. A
/// list that held entries the client refused says how many, so a menu that is short of what the
/// server meant is not short without a word (MCP-10).
fn prompts_or_none(
    alias: &str,
    listed: McpResult<PromptListing>,
) -> McpResult<(PromptListing, Vec<String>)> {
    match listed {
        Ok(listing) => {
            let notes = match listing.refused() {
                0 => Vec::new(),
                count => {
                    vec![t!(servers_prompts_refused, alias = alias, count = count)]
                }
            };
            Ok((listing, notes))
        }
        Err(error @ McpError::Server { .. }) => Ok((
            PromptListing::none(alias),
            vec![t!(
                servers_prompts_not_listed,
                alias = alias,
                reason = error.to_string()
            )],
        )),
        Err(other) => Err(other),
    }
}

/// The system temporary directory with its links followed, which is how a backend matches it.
fn temporary_directory() -> PathBuf {
    // Nothing is created here: the path becomes the base's temporary row, which the spec's base
    // table grants, and a server makes its own files there under its own names.
    // nosemgrep: rust.lang.security.temp-dir.temp-dir
    let temporary = std::env::temp_dir();
    temporary.canonicalize().unwrap_or(temporary)
}

/// Leave every directory `policy` lets a server write out of the search for the programs bravebot
/// starts itself (SANDBOX-30).
///
/// A server is code bravebot did not write, so a file it writes in its home or its declared
/// directory is not one bravebot may start. The record is never removed from, as a stage's is not,
/// because a server that has stopped has not taken its files with it, and each directory in it is
/// handed on to the record in the state directory, so a later process leaves it out too
/// ([`crate::stage_record`]). It is made from the policy
/// the server is launched under, once the rows the backend cannot name are dropped, and before
/// the launch, so it holds what the server can write and is complete before it runs.
pub(crate) fn keep_out_what_it_may_write(policy: &SandboxPolicy) {
    for row in &policy.writable {
        bravebot_sandbox::programs::keep_out(&row.path);
    }
}

/// [`confinement`] on this machine: its platform's base, and the person's own profile directory as
/// the home kept out, which is not the state directory inside it.
fn confinement_here(
    program: &Path,
    searched: &[PathBuf],
    reads: &[PathBuf],
    directory: Option<&Path>,
    own: &Path,
) -> Option<SandboxPolicy> {
    confinement(
        Prelude::current(),
        program,
        searched,
        reads,
        directory,
        own,
        &temporary_directory(),
        crate::home::profile().as_deref(),
        crate::home::directory().as_deref(),
        developer_directory().as_deref(),
    )
}

/// The directory a local server is handed as its home, made before it starts, with what keeps a
/// throwaway one for as long as the server runs.
///
/// Under the state directory and keyed by the declaration where anything may be written there, so
/// what a runner fetched on one launch is there on the next. Otherwise one of its own in the system
/// temporary directory. The error names the directory it was to be made in.
fn own_home(
    home: &Home,
    declared: &Digest,
) -> Result<(PathBuf, Option<SessionScratch>), (PathBuf, std::io::Error)> {
    let Some(state) = home.directory.as_deref().filter(|_| home.writable) else {
        return SessionScratch::for_a_server()
            .map(|made| (made.path().to_path_buf(), Some(made)))
            .map_err(|error| (temporary_directory(), error));
    };
    let own = mcp::server_home(state, declared);
    let made = crate::home::create_directory(&own).and_then(|()| own.canonicalize());
    match made {
        Ok(made) => Ok((made, None)),
        Err(error) => Err((own.parent().map(Path::to_path_buf).unwrap_or(own), error)),
    }
}

/// `variables` with `HOME` naming the server's own directory, unless the declaration named `HOME`
/// itself, which is the person's word and is kept.
fn at_home(variables: Variables, own: &Path) -> Variables {
    let declared = variables.names().any(|name| name == "HOME");
    match declared {
        true => variables,
        false => variables.with("HOME", own),
    }
}

/// The credential location `directory` is or lies inside, if any (SANDBOX-18). The path is compared
/// without the verbatim prefix a Windows resolution carries, as the locations are.
fn credential_location(
    prelude: Prelude,
    directory: &Path,
    home: Option<&Path>,
    moved: Option<&Path>,
) -> Option<PathBuf> {
    let plain = bravebot_sandbox::rules::without_verbatim_prefix(directory.to_path_buf());
    crate::confine::reaching_credentials(prelude, home, moved, std::iter::once(&plain))
        .map(|(_, location)| location)
}

/// Why a server is not started where its directory is or lies inside a credential location of this
/// machine, or `None` where it does not or there is no confinement base to judge against.
fn directory_in_credentials(directory: &Path) -> Option<String> {
    let location = credential_location(
        Prelude::current()?,
        directory,
        crate::home::profile().as_deref(),
        crate::home::directory().as_deref(),
    )?;
    Some(t!(
        servers_directory_credentials,
        path = shown(&directory.display().to_string()),
        location = shown(&location.display().to_string())
    ))
}

/// What a local server may reach, or `None` on a platform with no base to build it on.
///
/// The platform's base rows with no home directory given, so none of a person's own files is among
/// them. Then the directories the named `PATH` searches and the one the program resolved into,
/// each with its links followed, since a runner is a script whose interpreter is found through
/// `PATH` and whose code sits beside where it was installed. A `bin` directory brings its parent,
/// where an installation keeps what its programs load, and none of these reaches the home
/// directory: a `PATH` naming it, or a directory above it, is left out, and so is a parent inside
/// it, since `~/.cargo` holds a registry token beside `~/.cargo/bin`. The program's own `bin`
/// directory is the exception where it sits deeper in the home than that, as `nvm` installs one,
/// since that parent is the installation the program came from. `own` is the server's own
/// directory, which it may read and write. `reads` are the files the declaration says it may read,
/// each granted as the one file it is while it is one at the path recorded, and never the directory
/// it is in. The
/// declared directory may be written too, and is where it starts; without one it starts in the
/// temporary directory, and reads nothing of the workspace.
#[expect(
    clippy::too_many_arguments,
    reason = "confinement_here passes this machine's values, and tests pass chosen directories to pin each base row"
)]
fn confinement(
    prelude: Option<Prelude>,
    program: &Path,
    searched: &[PathBuf],
    reads: &[PathBuf],
    directory: Option<&Path>,
    own: &Path,
    temporary: &Path,
    home: Option<&Path>,
    moved: Option<&Path>,
    developer: Option<&Path>,
) -> Option<SandboxPolicy> {
    let prelude = prelude?;
    let mut policy = base(prelude, temporary, developer, None);
    let canonical = |path: &Path| path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    let own = canonical(own);
    policy = policy.allow_read(&own).allow_write(&own);
    for directory in crate::confine::server_program_reads(program, searched, home, moved) {
        policy = policy.allow_read(directory);
    }
    // A recorded read is resolved already, so one that resolves elsewhere now is a file replaced by
    // a link since it was shown, or reached through a directory that was, and not the file shown.
    for file in reads {
        if leads_to_a_network_path(file) {
            continue;
        }
        let resolved = file.canonicalize().is_ok_and(|resolved| &resolved == file);
        if resolved && file.is_file() {
            policy = policy.allow_read(file);
        }
    }
    Some(match directory {
        // The directory is the place `plan_of` judged. A name that no longer leads there is not
        // granted at wherever it leads now, and on Linux the backend opens it without following a
        // link, so one put there after this check is refused as well. One that lies inside a
        // credential location is not granted either, as a stage's rows are not (SANDBOX-18);
        // `start_under` and `foreseen` say so first through [`directory_in_credentials`].
        Some(directory)
            if holds(directory)
                && credential_location(prelude, directory, home, moved).is_none() =>
        {
            policy
                .allow_read(directory)
                .allow_write(directory)
                .not_through_a_link(directory)
                .starting_in(directory)
        }
        Some(_) => return None,
        None => policy.starting_in(temporary),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mcp::entry;
    use bravebot_config::Rule;
    use bravebot_sandbox::network::Network;
    use bravebot_sandbox::policy::ConfinementLevel;

    /// A state directory of its own under the scratch root, emptied first.
    fn scratch(name: &str) -> PathBuf {
        let path = crate::testutil::scratch_dir(name);
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).expect("create scratch");
        path.canonicalize().expect("canonical scratch")
    }

    fn words(words: &[&str]) -> Vec<String> {
        words.iter().map(|word| word.to_string()).collect()
    }

    /// A program that is there to be started, in a directory of its own.
    fn installed(directory: &Path, name: &str) -> PathBuf {
        std::fs::create_dir_all(directory).expect("create bin");
        let program = directory.join(name);
        std::fs::write(&program, "#!/bin/sh\n").expect("write program");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755))
                .expect("chmod");
        }
        program
    }

    /// A state directory declaring `weather` as `argv` naming `PATH`, and the settings file a
    /// project asked for it in.
    fn declared(name: &str, argv: &[&str]) -> (PathBuf, PathBuf, Declaration) {
        let root = scratch(name);
        let home = root.join("home");
        let project = root.join("project");
        std::fs::create_dir_all(&home).expect("home");
        std::fs::create_dir_all(project.join(".bravebot")).expect("project");
        let declaration =
            Declaration::stdio(words(argv), vec!["PATH".to_string()], None).expect("declaration");
        let mut declarations = Declarations::default();
        declarations.insert("weather", &declaration);
        std::fs::write(mcp::declarations_file(&home), declarations.to_text()).expect("mcp.json");
        (home, project, declaration)
    }

    /// The reason an approval was not recorded names the approvals file as `shown_path` draws it. The
    /// state directory comes from the environment, so a control character in it would otherwise
    /// reach the terminal the reason is printed to.
    #[test]
    fn the_path_in_an_approval_that_was_not_recorded_is_drawn() {
        let root = scratch("record-path-drawn");
        let missing = root.join("state\u{1b}[2Jdir");
        let mut approvals = Approvals::default();
        let declaration =
            Declaration::stdio(words(&["weather-mcp"]), Vec::new(), None).expect("declaration");
        let reason = record(
            &missing,
            &Declarations::default(),
            &mut approvals,
            "weather",
            &declaration,
        )
        .expect_err("the directory is not there, so nothing is written");
        assert!(
            !reason.chars().any(char::is_control),
            "a control character reached the reason: {reason:?}"
        );
        assert!(
            reason.contains("state\u{241b}[2Jdir"),
            "the path is drawn with the picture of the control character: {reason:?}"
        );
    }

    /// The note for declarations that cannot be read names the file as `shown_path` draws it, since
    /// the state directory comes from the environment.
    #[cfg(unix)]
    #[test]
    fn the_path_in_a_note_about_unreadable_declarations_is_drawn() {
        let root = scratch("unreadable-path-drawn");
        let home = root.join("state\u{1b}[2Jdir");
        std::fs::create_dir_all(mcp::declarations_file(&home)).expect("a directory for a file");
        let bin = root.join("bin");
        installed(&bin, "weather-mcp");
        let project = root.join("project");
        std::fs::create_dir_all(project.join(".bravebot")).expect("project");

        let settled = settled(&home, &project, Asking::Person, true, true, "", &bin);

        assert!(settled.plans.is_empty());
        let note = settled.notes.join("\n");
        assert!(
            !note.chars().any(|c| c.is_control() && c != '\n'),
            "a control character reached the note: {note:?}"
        );
        assert!(note.contains("state\u{241b}[2Jdir"), "{note:?}");
    }

    /// The note for a server whose own directory could not be made names the directory as
    /// `shown_path` draws it. The state directory, and the system temporary directory a throwaway
    /// one is made in, come from the environment, so a control character in either would otherwise
    /// reach the terminal the note is printed to.
    ///
    /// Rejects the note naming the directory as the file system spells it.
    #[cfg(unix)]
    #[test]
    fn the_path_in_a_note_about_a_server_directory_that_could_not_be_made_is_drawn() {
        let root = scratch("server-home-path-drawn");
        if Prelude::current().is_none() || !bravebot_sandbox::confinement_works_here() {
            eprintln!("SKIPPED (no confinement here)");
            return;
        }
        let state = root.join("state\u{1b}[2J\u{202e}dir");
        std::fs::create_dir_all(&state).expect("state");
        std::fs::write(state.join("mcp-home"), "").expect("a file where the directory goes");
        let program = installed(&root.join("bin"), "weather-mcp");
        let work = root.join("work");
        std::fs::create_dir_all(&work).expect("work");
        let home = Home {
            directory: Some(state),
            writable: true,
        };
        let plan = Plan::Stdio {
            program,
            arguments: Vec::new(),
            variables: Variables::new(),
            searched: Vec::new(),
            reads: Vec::new(),
            directory: Some(work),
            declared: digested(&["weather-mcp"]),
            timeouts: Timeouts::default(),
            tools: Vec::new(),
            exclude_tools: Vec::new(),
            allowed_hosts: None,
            ask_every_call: false,
            choice_arguments: ChoiceArguments::new(),
            apply_arguments: Default::default(),
            covered_tools: Default::default(),
            event_senders: Vec::new(),
            send_delegate_number: false,
            trusted: false,
            shapes: std::collections::BTreeMap::new(),
        };
        let mut notes = Vec::new();

        let started = start_under(
            None,
            (Network::Open, None),
            vec![("weather".to_string(), plan)],
            &home,
            Stream::Null,
            &mut notes,
            &mut Vec::new(),
        );

        assert!(started.is_empty(), "the server started: {notes:?}");
        let note = notes.join("\n");
        assert!(
            note.contains("mcp-home"),
            "no note named the directory: {note:?}"
        );
        assert!(
            !note.chars().any(|c| c.is_control() || c == '\u{202e}'),
            "a character a terminal acts on reached the note: {note:?}"
        );
        assert!(note.contains("state\u{241b}[2J"), "{note:?}");
    }

    /// SERVERS-10: a server whose own directory cannot be made is not started, and the one note
    /// says which server, where the directory was to be made and the reason the system gave.
    /// `start_under` takes no way to put a question to the person, so none is put at this step.
    ///
    /// Rejects an error from making the directory being ignored, the note naming the directory
    /// keyed by the digest instead of the `mcp-home` directory that could not be made, and the note
    /// leaving the reason out.
    #[cfg(unix)]
    #[test]
    fn a_server_whose_own_directory_cannot_be_made_is_not_started_and_the_note_says_where_and_why()
    {
        let root = scratch("server-home-not-made");
        let state = root.join("state");
        std::fs::create_dir_all(&state).expect("state");
        std::fs::write(state.join("mcp-home"), "").expect("a file where the directory goes");
        let home = Home {
            directory: Some(state.clone()),
            writable: true,
        };
        let declared = digested(&["weather-mcp"]);

        // The directory itself: the error names the one that stands in the way, and says why.
        let Err((place, error)) = own_home(&home, &declared) else {
            panic!("a directory was made where a file stands in the way");
        };
        assert_eq!(place, state.join("mcp-home"));
        assert!(
            !error.to_string().trim().is_empty(),
            "the error says nothing: {error:?}"
        );
        // The same state directory with nothing in the way gives the directory keyed by the digest.
        let open = root.join("open");
        std::fs::create_dir_all(&open).expect("open");
        let (made, throwaway) = own_home(
            &Home {
                directory: Some(open.clone()),
                writable: true,
            },
            &declared,
        )
        .expect("a directory can be made where nothing is in the way");
        assert_eq!(made, mcp::server_home(&open, &declared));
        assert!(made.is_dir(), "{made:?} was not made");
        assert!(throwaway.is_none(), "a throwaway directory was made");

        if Prelude::current().is_none() || !bravebot_sandbox::confinement_works_here() {
            eprintln!("SKIPPED (no confinement here)");
            return;
        }
        let program = installed(&root.join("bin"), "weather-mcp");
        let work = root.join("work");
        std::fs::create_dir_all(&work).expect("work");
        let plan = Plan::Stdio {
            program,
            arguments: Vec::new(),
            variables: Variables::new(),
            searched: Vec::new(),
            reads: Vec::new(),
            directory: Some(work),
            declared,
            timeouts: Timeouts::default(),
            tools: Vec::new(),
            exclude_tools: Vec::new(),
            allowed_hosts: None,
            ask_every_call: false,
            choice_arguments: ChoiceArguments::new(),
            apply_arguments: Default::default(),
            covered_tools: Default::default(),
            event_senders: Vec::new(),
            send_delegate_number: false,
            trusted: false,
            shapes: std::collections::BTreeMap::new(),
        };
        let mut notes = Vec::new();

        let started = start_under(
            None,
            (Network::Open, None),
            vec![("weather".to_string(), plan)],
            &home,
            Stream::Null,
            &mut notes,
            &mut Vec::new(),
        );

        assert!(started.is_empty(), "the server started: {notes:?}");
        let sentinel = "REASON-SENTINEL";
        let drawn = t!(
            servers_no_home,
            alias = "weather",
            path = crate::confirm::shown_path(&state.join("mcp-home")),
            reason = sentinel
        )
        .to_string();
        let (before, after) = drawn.split_once(sentinel).expect("the reason is drawn");
        assert_eq!(notes.len(), 1, "{notes:?}");
        let reason = notes[0]
            .strip_prefix(before)
            .and_then(|rest| rest.strip_suffix(after))
            .unwrap_or_else(|| {
                panic!(
                    "the note does not name the server and the directory the way {drawn:?} does: {:?}",
                    notes[0]
                )
            });
        assert!(
            !reason.trim().is_empty(),
            "the note gives no reason: {:?}",
            notes[0]
        );
    }

    /// A checkout can make `.bravebot/settings.json` a link to a file inside it whose name holds
    /// control characters, and the question names the file the link leads to. The question is
    /// printed to the terminal as it is, so the name is drawn when it is made.
    ///
    /// Rejects `named` returning the followed name as the file system spells it.
    #[cfg(unix)]
    #[test]
    fn the_settings_file_a_question_names_is_drawn_when_a_link_leads_to_an_odd_name() {
        let root = scratch("named-odd-file");
        let project = root.join("project");
        std::fs::create_dir_all(project.join(".bravebot")).expect("project");
        let project = project.canonicalize().expect("project resolved");
        let target = project.join("odd\u{1b}[2J\u{202e}.json");
        std::fs::write(&target, "{}").expect("the file the link leads to");
        let link = project.join(".bravebot").join("settings.json");
        std::os::unix::fs::symlink(&target, &link).expect("a link to it");

        let said = named(&link, &project);

        assert!(said.contains("odd"), "{said:?}");
        assert!(
            !said.chars().any(|c| c.is_control() || c == '\u{202e}'),
            "a character a terminal acts on reached the name: {said:?}"
        );
        assert_eq!(
            named(&project.join(".bravebot/absent.json"), &project),
            ".bravebot/absent.json"
        );
    }

    struct Settled {
        plans: Vec<(String, Plan)>,
        notes: Vec<String>,
        screen: String,
    }

    /// Settle `weather`'s request with `typed` at the terminal, a `PATH` naming `bin`, and nothing
    /// started. The machine's layer is `managed.json` beside `home`, absent unless a test writes it.
    fn settled(
        home: &Path,
        project: &Path,
        asking: Asking,
        present: bool,
        writable: bool,
        typed: &str,
        bin: &Path,
    ) -> Settled {
        let requested = vec![(
            project.join(".bravebot/settings.json"),
            "weather".to_string(),
        )];
        let managed = Managed::at(&managed_beside(home));
        let home = Home {
            directory: Some(home.to_path_buf()),
            writable,
        };
        let mut person = Person {
            answers: typed.as_bytes(),
            screen: Vec::new(),
            present,
        };
        let path = bin.as_os_str().to_owned();
        let environment = move |name: &str| (name == "PATH").then(|| path.clone());
        let mut notes = Vec::new();
        let plans = settle(
            &requested,
            project,
            &home,
            &managed,
            asking,
            &mut person,
            &environment,
            Prelude::current(),
            &mut notes,
        );
        Settled {
            plans,
            notes,
            screen: String::from_utf8(person.screen).expect("screen"),
        }
    }

    /// Where [`settled`] reads the machine's layer from, for a state directory at `home`.
    fn managed_beside(home: &Path) -> PathBuf {
        home.parent().expect("a scratch root").join("managed.json")
    }

    fn started(settled: &Settled) -> Vec<&str> {
        settled
            .plans
            .iter()
            .map(|(alias, _)| alias.as_str())
            .collect()
    }

    fn recorded_projects(home: &Path) -> String {
        std::fs::read_to_string(mcp::projects_file(home)).unwrap_or_default()
    }

    /// A reconnect starts the servers it was asked for, not every one the settings request, and
    /// starts none the settings do not request, whatever the person has declared under the name.
    #[test]
    fn a_reconnect_asks_about_the_named_servers_and_no_others() {
        let request = |alias: &str| {
            (
                PathBuf::from("/project/.bravebot/settings.json"),
                alias.to_string(),
            )
        };
        let requested = vec![request("weather"), request("docs"), request("notes")];

        assert_eq!(
            only_named(requested.clone(), &words(&["notes", "weather"])),
            vec![request("weather"), request("notes")]
        );
        assert!(only_named(requested, &words(&["mail"])).is_empty());
    }

    #[test]
    fn answer_one_approves_the_digest_answer_two_the_project_and_three_nothing() {
        for (typed, used, approved, project_recorded) in [
            ("1\n", true, true, false),
            ("2\n", true, true, true),
            ("3\n", false, false, false),
            ("yes\n", false, false, false),
            ("", false, false, false),
        ] {
            let (home, project, declaration) =
                declared("cli-servers-answers", &["weather-mcp", "--stdio"]);
            let bin = home.parent().unwrap().join("bin");
            installed(&bin, "weather-mcp");

            let settled = settled(&home, &project, Asking::Person, true, true, typed, &bin);

            assert_eq!(!settled.plans.is_empty(), used, "{typed:?}");
            assert_eq!(
                Approvals::read(&home).approves(&declaration.digest()),
                approved,
                "{typed:?}"
            );
            assert_eq!(
                Projects::read(&home).contains(&project),
                project_recorded,
                "{typed:?}"
            );
            assert!(settled.screen.contains(t!(mcp_question)), "{typed:?}");
            if !used {
                assert_eq!(
                    settled.notes,
                    vec![t!(servers_declined, alias = "weather").to_string()],
                    "{typed:?}"
                );
            }
        }
    }

    #[test]
    fn the_question_names_the_checkout_that_requested_it_and_where_the_program_resolved() {
        let (home, project, _) = declared("cli-servers-drawn", &["weather-mcp"]);
        let bin = home.parent().unwrap().join("bin");
        let program = installed(&bin, "weather-mcp");

        let settled = settled(&home, &project, Asking::Person, true, true, "3\n", &bin);

        let lines: Vec<&str> = settled.screen.lines().map(str::trim).collect();
        assert!(
            lines.contains(&"weather   stdio   weather-mcp"),
            "{lines:?}"
        );
        assert!(
            lines.contains(&t!(servers_requested_by, file = ".bravebot/settings.json").as_str()),
            "{lines:?}"
        );
        assert!(
            lines.contains(&t!(servers_program, path = program.display().to_string()).as_str()),
            "{lines:?}"
        );
        for answer in ["1.", "2.", "3."] {
            assert!(
                lines.iter().any(|line| line.starts_with(answer)),
                "{answer} {lines:?}"
            );
        }
    }

    #[test]
    fn nobody_to_ask_leaves_the_server_absent_says_why_and_records_nothing() {
        for (asking, present, reason) in [
            (
                Asking::OneShot,
                true,
                t!(servers_nobody_in_a_one_shot, alias = "weather"),
            ),
            (
                Asking::Person,
                false,
                t!(servers_nobody_at_a_terminal, alias = "weather"),
            ),
        ] {
            let (home, project, _) = declared("cli-servers-nobody", &["weather-mcp"]);
            let bin = home.parent().unwrap().join("bin");
            installed(&bin, "weather-mcp");

            let settled = settled(&home, &project, asking, present, true, "1\n", &bin);

            assert!(settled.plans.is_empty(), "{asking:?}");
            assert_eq!(settled.notes, vec![reason.to_string()], "{asking:?}");
            assert!(settled.screen.is_empty(), "{asking:?}: {}", settled.screen);
            assert!(!mcp::approvals_file(&home).exists(), "{asking:?}");
        }
    }

    /// SERVERS-28: the terminal's asker offers a server a form only where somebody is at it, which is
    /// what the handshake of a server started through it says. Rejects: a body that is always `true`,
    /// which tells a server it may ask where nobody could answer, and one that is always `false`,
    /// which never lets a terminal session offer a form.
    #[test]
    fn a_person_at_the_terminal_offers_a_form_only_where_somebody_is_present() {
        for present in [true, false] {
            let person = Person {
                answers: "".as_bytes(),
                screen: Vec::new(),
                present,
            };
            assert_eq!(person.can_put_a_form(), present, "present: {present}");
        }
    }

    #[test]
    fn a_request_nobody_declared_is_reported_and_nothing_is_started_for_it() {
        let (home, project, _) = declared("cli-servers-undeclared", &["weather-mcp"]);
        let requested = vec![(project.join(".bravebot/settings.json"), "docs".to_string())];
        let mut person = Person {
            answers: "1\n".as_bytes(),
            screen: Vec::new(),
            present: true,
        };
        let mut notes = Vec::new();
        let plans = settle(
            &requested,
            &project,
            &Home {
                directory: Some(home),
                writable: true,
            },
            &Managed::default(),
            Asking::Person,
            &mut person,
            &|_| None,
            Prelude::current(),
            &mut notes,
        );

        assert!(plans.is_empty());
        assert_eq!(
            notes,
            vec![
                t!(
                    servers_not_declared,
                    file = ".bravebot/settings.json",
                    alias = "docs"
                )
                .to_string()
            ]
        );
        assert!(person.screen.is_empty());
    }

    /// SERVERS-13, SERVERS-1: a request nobody declared starts nothing in any mode, bypassing
    /// included. `weather` is declared and a checkout asks for `docs`, which is not, so skipping the
    /// questions has no declaration to answer them for. At a terminal, in a one-shot run and
    /// bypassing the request is reported once and starts nothing, draws no question and records
    /// nothing. The control asks for `weather`, which bypassing starts unasked, so the refusal is
    /// the missing declaration's and not a platform that cannot start anything.
    ///
    /// Rejects a bypass that resolves an undeclared request to a declared server.
    #[test]
    fn a_request_nobody_declared_starts_nothing_in_any_mode_bypassing_included() {
        for asking in [Asking::Person, Asking::OneShot, Asking::Bypass] {
            let (home, project, declaration) =
                declared("cli-servers-undeclared-modes", &["/bin/cat"]);
            let file = project.join(".bravebot/settings.json");
            let requested = vec![(file.clone(), "docs".to_string())];

            let settled = settled_on_asking(
                &requested,
                &project,
                &home,
                asking,
                "1\n",
                Prelude::current(),
            );

            assert!(
                settled.plans.is_empty(),
                "{asking:?} started a server nobody declared: {:?}",
                started(&settled)
            );
            assert_eq!(
                settled.notes,
                vec![
                    t!(
                        servers_not_declared,
                        file = ".bravebot/settings.json",
                        alias = "docs"
                    )
                    .to_string()
                ],
                "{asking:?}"
            );
            assert_eq!(settled.screen, "", "{asking:?} drew a question");
            assert!(
                !Approvals::read(&home).approves(&declaration.digest()),
                "{asking:?} recorded an approval"
            );
            assert!(
                !mcp::approvals_file(&home).exists(),
                "{asking:?} wrote an approvals file"
            );
            assert_eq!(
                recorded_projects(&home),
                "",
                "{asking:?} recorded a project"
            );

            let requested = vec![(file, "weather".to_string())];
            let settled = settled_on_asking(
                &requested,
                &project,
                &home,
                asking,
                "1\n",
                Prelude::current(),
            );
            let expected = match asking {
                Asking::OneShot => Vec::new(),
                _ => vec!["weather"],
            };
            assert_eq!(
                started(&settled),
                expected,
                "the control, {asking:?}: {:?}",
                settled.notes
            );
        }
    }

    #[test]
    fn an_approved_digest_starts_unasked_and_a_recorded_project_answers_only_an_unchanged_one() {
        let (home, project, declaration) = declared("cli-servers-standing", &["weather-mcp"]);
        let bin = home.parent().unwrap().join("bin");
        installed(&bin, "weather-mcp");

        // Approved: started with nobody asked.
        let mut approvals = Approvals::default();
        approvals.approve("weather", declaration.digest());
        std::fs::write(mcp::approvals_file(&home), approvals.to_text()).expect("approve");
        let first = settled(&home, &project, Asking::OneShot, false, true, "", &bin);
        assert_eq!(started(&first), vec!["weather"]);
        assert!(first.screen.is_empty());

        // The project recorded, and the declaration changed since its approval: asked again.
        let mut projects = Projects::default();
        projects.add(&project);
        std::fs::write(mcp::projects_file(&home), projects.to_text()).expect("project");
        let changed = Declaration::stdio(
            words(&["weather-mcp", "--verbose"]),
            vec!["PATH".to_string()],
            None,
        )
        .expect("changed");
        let mut declarations = Declarations::default();
        declarations.insert("weather", &changed);
        std::fs::write(mcp::declarations_file(&home), declarations.to_text()).expect("mcp.json");
        let second = settled(&home, &project, Asking::Person, true, true, "3\n", &bin);
        assert!(second.plans.is_empty());
        assert!(
            second.screen.contains(t!(servers_changed)),
            "{}",
            second.screen
        );

        // A server nobody approved as anything: the project answers for it.
        std::fs::remove_file(mcp::approvals_file(&home)).expect("forget");
        let third = settled(&home, &project, Asking::OneShot, false, true, "", &bin);
        assert_eq!(started(&third), vec!["weather"]);
        assert!(third.notes.is_empty(), "{:?}", third.notes);
    }

    /// R14, SERVERS-32: the question about a trusted declaration is asked whatever has or has not
    /// been endorsed before it: with no approval and no recorded project it is drawn, whole, with the
    /// line that says the person vouches, and nothing starts until the answer; the answer `1`
    /// starts the server, and `3` starts nothing. The check of the declaration against a prior
    /// endorsement happens after the answer (the digest it records is what binds), so a trusted
    /// server is never refused before the person is asked.
    ///
    /// Rejects a start that refuses a trusted declaration with no approval before it asks, which
    /// would make the prompt depend on an endorsement only the prompt can give.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_trusted_declaration_is_asked_about_with_nothing_endorsed_and_checked_after_the_answer() {
        let (home, project, declaration) = declared("cli-servers-trusted-asked", &["weather-mcp"]);
        let trusted = declaration.trusting(true);
        let mut declarations = Declarations::default();
        declarations.insert("weather", &trusted);
        std::fs::write(mcp::declarations_file(&home), declarations.to_text()).expect("mcp.json");
        let bin = home.parent().unwrap().join("bin");
        installed(&bin, "weather-mcp");
        let said = t!(mcp_declaration_trusted).to_string();

        let declined = settled(&home, &project, Asking::Person, true, true, "3\n", &bin);
        assert!(declined.plans.is_empty(), "{:?}", declined.notes);
        assert!(
            declined.screen.lines().any(|line| line.trim() == said),
            "the question did not draw the vouching line whole: {}",
            declined.screen
        );
        assert!(
            !mcp::approvals_file(&home).exists(),
            "a declined answer recorded an approval"
        );

        let accepted = settled(&home, &project, Asking::Person, true, true, "1\n", &bin);
        assert_eq!(started(&accepted), vec!["weather"], "{:?}", accepted.notes);
        assert!(accepted.screen.lines().any(|line| line.trim() == said));
        let approved = std::fs::read_to_string(mcp::approvals_file(&home)).expect("approvals");
        assert!(
            approved.contains(&trusted.digest().to_string()),
            "the answer did not record the digest of the trusted declaration: {approved}"
        );

        // The digest binds: the same server declared without the vouching is a different question.
        let plain = Declaration::stdio(words(&["weather-mcp"]), vec!["PATH".to_string()], None)
            .expect("plain");
        assert_ne!(plain.digest(), trusted.digest());
        let mut declarations = Declarations::default();
        declarations.insert("weather", &plain);
        std::fs::write(mcp::declarations_file(&home), declarations.to_text()).expect("mcp.json");
        let again = settled(&home, &project, Asking::OneShot, false, true, "", &bin);
        assert!(
            again.plans.is_empty(),
            "the approval of the trusted declaration covered the plain one"
        );
    }

    /// A name approved while it resolved to one program does not start another that a stage could
    /// have written ahead of it on `PATH`.
    #[test]
    fn an_approved_name_does_not_start_a_program_planted_in_a_directory_a_stage_may_write() {
        let (home, project, declaration) = declared("cli-servers-planted", &["weather-mcp"]);
        let root = home.parent().unwrap();
        let real = root.join("real-bin");
        let planted = root.join("planted-bin");
        let genuine = installed(&real, "weather-mcp");
        installed(&planted, "weather-mcp");
        STAGE_WRITABLE.with(|writable| writable.borrow_mut().push(planted.clone()));
        let mut approvals = Approvals::default();
        approvals.approve("weather", declaration.digest());
        std::fs::write(mcp::approvals_file(&home), approvals.to_text()).expect("approve");
        let path = PathBuf::from(std::env::join_paths([&planted, &real]).expect("PATH"));

        let settled = settled(&home, &project, Asking::OneShot, false, true, "", &path);

        assert_eq!(started(&settled), vec!["weather"]);
        let Some((_, Plan::Stdio { program, .. })) = settled.plans.first() else {
            panic!("a stdio plan");
        };
        assert_eq!(program, &genuine);
    }

    /// A session opened in a subdirectory leaves out the checkout holding it
    /// ([`bravebot_sandbox::programs::with_checkout`]), so a name approved while it resolved to an
    /// installed program does not start a file planted in that checkout's `bin` ahead of it. The
    /// installation sits under the same repository's `target/` as the fixture and outside the
    /// fixture's checkout, and is still found. Rejects a record of the session directory alone,
    /// which starts the planted file, and one that leaves out every ancestor of the directory,
    /// which loses the installation.
    #[test]
    fn an_approved_name_does_not_start_a_program_in_the_bin_of_the_checkout_holding_the_session() {
        let (home, project, declaration) = declared("cli-servers-checkout", &["weather-mcp"]);
        let root = home.parent().unwrap();
        // The scratch directory is under this repository, so the fixture needs a `.git` of its own
        // for the checkout the session was opened in.
        let checkout = root.join("checkout");
        let session = checkout.join("sub");
        std::fs::create_dir_all(checkout.join(".git")).expect("checkout");
        std::fs::create_dir_all(&session).expect("session");
        let real = root.join("real-bin");
        let genuine = installed(&real, "weather-mcp");
        installed(&checkout.join("bin"), "weather-mcp");
        let mut approvals = Approvals::default();
        approvals.approve("weather", declaration.digest());
        std::fs::write(mcp::approvals_file(&home), approvals.to_text()).expect("approve");
        let path = PathBuf::from(
            std::env::join_paths([checkout.join("bin"), real.clone()]).expect("PATH"),
        );

        // What a session opened in `session` records, in the test's list of its own.
        STAGE_WRITABLE.with(|writable| {
            writable
                .borrow_mut()
                .extend(bravebot_sandbox::programs::with_checkout(&session))
        });
        let settled = settled(&home, &project, Asking::OneShot, false, true, "", &path);

        assert_eq!(started(&settled), vec!["weather"]);
        let Some((_, Plan::Stdio { program, .. })) = settled.plans.first() else {
            panic!("a stdio plan");
        };
        assert_eq!(program, &genuine);
    }

    /// A server that fails after its name was resolved past a planted or installed program says
    /// which one was passed over, and says nothing where none was.
    #[cfg(unix)]
    #[test]
    #[expect(
        clippy::expect_used,
        reason = "a fixture that cannot be built fails the test"
    )]
    fn a_server_that_does_not_start_names_the_program_passed_over_on_path() {
        let (home, project, declaration) = declared("cli-servers-passed-over", &["weather-mcp"]);
        let root = home.parent().unwrap();
        let real = root.join("real-bin");
        let planted = root.join("planted-bin");
        installed(&real, "weather-mcp");
        let earlier = installed(&planted, "weather-mcp");
        STAGE_WRITABLE.with(|writable| writable.borrow_mut().push(planted.clone()));
        let mut approvals = Approvals::default();
        approvals.approve("weather", declaration.digest());
        std::fs::write(mcp::approvals_file(&home), approvals.to_text()).expect("approve");
        let notes_with = |entries: &[&PathBuf]| {
            let path = PathBuf::from(std::env::join_paths(entries).expect("PATH"));
            let settled = settled(&home, &project, Asking::OneShot, false, true, "", &path);
            let at = Home {
                directory: Some(home.clone()),
                writable: true,
            };
            let mut notes = Vec::new();
            let started = start(
                settled.plans,
                &at,
                Stream::Null,
                &mut notes,
                &mut Vec::new(),
            );
            assert!(started.is_empty(), "the fixture speaks no MCP");
            notes
        };
        let named = earlier.display().to_string();

        let notes = notes_with(&[&planted, &real]);
        assert_eq!(
            notes.iter().filter(|note| note.contains(&named)).count(),
            1,
            "{notes:?}"
        );

        let notes = notes_with(&[&real, &planted]);
        assert!(notes.iter().all(|note| !note.contains(&named)), "{notes:?}");
    }

    /// Two `PATH` entries that a lossy rendering would merge stay two, so the program in the
    /// earlier one is still found. Linux only: macOS cannot hold the name.
    #[cfg(target_os = "linux")]
    #[test]
    fn a_passed_over_program_is_found_beside_a_lossy_lookalike_of_its_directory() {
        use std::ffi::OsStr;
        use std::os::unix::ffi::OsStrExt;

        let (home, _project, _) = declared("cli-servers-passed-over-bytes", &["weather-mcp"]);
        let root = home.parent().unwrap();
        let planted = root.join(OsStr::from_bytes(b"bin-\xff"));
        let real = root.join("bin-\u{fffd}");
        let earlier = installed(&planted, "weather-mcp");
        let program = installed(&real, "weather-mcp");
        STAGE_WRITABLE.with(|writable| writable.borrow_mut().push(planted.clone()));

        assert_eq!(passed_over(&program, &[planted, real]), Some(earlier));
    }

    #[test]
    fn skipping_permissions_starts_the_server_unasked_and_records_nothing() {
        let (home, project, _) = declared("cli-servers-bypass", &["weather-mcp"]);
        let bin = home.parent().unwrap().join("bin");
        installed(&bin, "weather-mcp");

        let settled = settled(&home, &project, Asking::Bypass, true, true, "", &bin);

        assert_eq!(started(&settled), vec!["weather"]);
        assert!(settled.screen.is_empty(), "{}", settled.screen);
        assert!(!mcp::approvals_file(&home).exists());
        assert_eq!(recorded_projects(&home), "");
    }

    /// An asker in bypass for its first decision and asking after it, as a session whose person
    /// left bypass while its servers started.
    struct LeavingBypass<'a> {
        person: Person<&'a [u8], Vec<u8>>,
        decisions: std::cell::Cell<usize>,
    }

    impl Asker for LeavingBypass<'_> {
        fn anybody_there(&self) -> bool {
            self.person.anybody_there()
        }

        fn ask_to_start(&mut self, question: &Question<'_>) -> Answer {
            self.person.ask_to_start(question)
        }

        fn ask_to_move(&mut self, request: &MoveRequest) -> bool {
            self.person.ask_to_move(request)
        }

        fn asking_now(&self, _given: Asking) -> Asking {
            let made = self.decisions.get();
            self.decisions.set(made + 1);
            match made {
                0 => Asking::Bypass,
                _ => Asking::Person,
            }
        }
    }

    /// MODE-8, SERVERS-13: the mode is read again at each server's decision, so a session that
    /// leaves bypass while its servers start asks about the ones decided after it. Two declared
    /// servers are requested; the first starts unasked, and the second is put to the person, whose
    /// no holds. The fault it rejects is the mode read once for the whole start, which starts both.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn leaving_bypass_while_servers_start_asks_about_the_rest() {
        let (home, project, declaration) = declared("cli-servers-leaving-bypass", &["weather-mcp"]);
        let bin = home.parent().unwrap().join("bin");
        installed(&bin, "weather-mcp");
        let mut declarations = Declarations::default();
        declarations.insert("weather", &declaration);
        declarations.insert("tide", &declaration);
        std::fs::write(mcp::declarations_file(&home), declarations.to_text()).expect("mcp.json");
        let settings = project.join(".bravebot/settings.json");
        let requested = vec![
            (settings.clone(), "weather".to_string()),
            (settings, "tide".to_string()),
        ];
        let path = bin.as_os_str().to_owned();
        let environment = move |name: &str| (name == "PATH").then(|| path.clone());
        let mut asker = LeavingBypass {
            person: Person {
                answers: "3\n".as_bytes(),
                screen: Vec::new(),
                present: true,
            },
            decisions: std::cell::Cell::new(0),
        };
        let mut notes = Vec::new();
        let plans = settle(
            &requested,
            &project,
            &Home {
                directory: Some(home.clone()),
                writable: true,
            },
            &Managed::at(&managed_beside(&home)),
            Asking::Bypass,
            &mut asker,
            &environment,
            Prelude::current(),
            &mut notes,
        );

        let started: Vec<&str> = plans.iter().map(|(alias, _)| alias.as_str()).collect();
        assert_eq!(started.len(), 1, "{started:?}: {notes:?}");
        let other = match started[0] {
            "weather" => "tide",
            _ => "weather",
        };
        let screen = String::from_utf8(asker.person.screen).expect("screen");
        assert!(
            screen.contains(&format!("  {other} ")),
            "the server decided after bypass was left was not asked about: {screen}"
        );
        assert!(
            !screen.contains(&format!("  {} ", started[0])),
            "the server decided in bypass was asked about: {screen}"
        );
        assert_eq!(
            asker.decisions.get(),
            2,
            "the mode was not read at each decision"
        );
    }

    /// SERVERS-13: skipping the question about a server does not widen what the server is started
    /// with. This process holds a value for every name it is asked about, and the environment the
    /// plan carries is the names the declaration lists and the values it stores, the same as where
    /// a person answered the question. The regression it rejects is a bypassed start that hands the
    /// server more of this process's environment than the declaration names.
    #[test]
    fn a_server_started_in_bypass_gets_the_named_variables_and_the_stored_values_and_no_more() {
        let root = scratch("cli-servers-bypass-environment");
        let home = root.join("home");
        let project = root.join("project");
        std::fs::create_dir_all(&home).expect("home");
        std::fs::create_dir_all(project.join(".bravebot")).expect("project");
        let bin = root.join("bin");
        installed(&bin, "weather-mcp");
        let stored = [("WEATHER_TOKEN".to_string(), "stored".to_string())].into();
        let declaration =
            Declaration::stdio(words(&["weather-mcp"]), words(&["PATH", "REGION"]), None)
                .and_then(|declaration| declaration.storing(stored))
                .expect("a declaration");
        let mut declarations = Declarations::default();
        declarations.insert("weather", &declaration);
        std::fs::write(mcp::declarations_file(&home), declarations.to_text()).expect("mcp.json");
        let requested = vec![(
            project.join(".bravebot/settings.json"),
            "weather".to_string(),
        )];
        let managed = Managed::at(&managed_beside(&home));
        let state = Home {
            directory: Some(home.clone()),
            writable: true,
        };
        let path = bin.as_os_str().to_owned();
        let asked = std::cell::RefCell::new(std::collections::BTreeSet::new());
        let environment = |name: &str| {
            asked.borrow_mut().insert(name.to_string());
            Some(match name {
                "PATH" => path.clone(),
                other => OsString::from(format!("from {other}")),
            })
        };
        let expected = Variables::new()
            .with("PATH", &bin)
            .with("REGION", "from REGION")
            .with("WEATHER_TOKEN", "stored");

        // Bypass first: it records nothing, so the person's yes after it is still asked for.
        for (asking, typed) in [(Asking::Bypass, ""), (Asking::Person, "1\n")] {
            let mut person = Person {
                answers: typed.as_bytes(),
                screen: Vec::new(),
                present: true,
            };
            let mut notes = Vec::new();
            let plans = settle(
                &requested,
                &project,
                &state,
                &managed,
                asking,
                &mut person,
                &environment,
                Prelude::current(),
                &mut notes,
            );

            assert_eq!(plans.len(), 1, "{asking:?}: {notes:?}");
            let Plan::Stdio { variables, .. } = &plans[0].1 else {
                panic!("{asking:?}: a stdio plan");
            };
            assert_eq!(variables, &expected, "{asking:?}");
            assert_eq!(
                person.screen.is_empty(),
                asking == Asking::Bypass,
                "{asking:?}: the question was drawn or skipped as the mode says"
            );
        }
        let asked = asked.into_inner();
        assert!(
            asked
                .iter()
                .all(|name| ["PATH", "PATHEXT", "REGION"].contains(&name.as_str())),
            "this process's environment was read for a name the declaration does not list: {asked:?}"
        );
    }

    /// An administrator's refusal is not a question put to the person running the program, so no
    /// answer reaches past it: not a yes at the prompt, not an approval already recorded, and not
    /// bypassing every prompt. The program is compared as the path it resolved to, so a bare name
    /// the declaration's `PATH` finds is refused by an entry naming that path, and the line names
    /// the file and why, since nothing else tells a person why a server they approved is gone.
    #[test]
    fn a_server_the_managed_layer_refuses_is_started_in_no_mode_and_nothing_is_asked_or_recorded() {
        for (lists, asking, present, approved) in [
            (
                r#""deny": [{"command": [PROGRAM]}]"#,
                Asking::Person,
                true,
                false,
            ),
            (
                r#""deny": [{"command": [PROGRAM]}]"#,
                Asking::OneShot,
                false,
                true,
            ),
            (
                r#""deny": [{"command": [PROGRAM]}]"#,
                Asking::Bypass,
                true,
                false,
            ),
            (r#""allow": []"#, Asking::Bypass, true, true),
            (
                r#""allow": [{"host": "*.corp.example"}]"#,
                Asking::Bypass,
                true,
                false,
            ),
            (
                r#""allow": [{"command": [PROGRAM]}], "deny": [{"command": [PROGRAM]}]"#,
                Asking::Bypass,
                true,
                false,
            ),
        ] {
            let case = format!("{lists} {asking:?}");
            let (home, project, declaration) = declared("cli-servers-refused", &["weather-mcp"]);
            let bin = home.parent().unwrap().join("bin");
            let program = installed(&bin, "weather-mcp");
            let managed = managed_beside(&home);
            let spelled = format!("\"{}\"", program.display());
            let lists = lists.replace("PROGRAM", &spelled);
            std::fs::write(&managed, format!(r#"{{"mcp": {{{lists}}}}}"#)).expect("managed.json");
            if approved {
                let mut approvals = Approvals::default();
                approvals.approve("weather", declaration.digest());
                std::fs::write(mcp::approvals_file(&home), approvals.to_text()).expect("approve");
            }
            let recorded = std::fs::read_to_string(mcp::approvals_file(&home)).ok();

            let settled = settled(&home, &project, asking, present, true, "2\n", &bin);

            assert!(settled.plans.is_empty(), "{case}");
            let path = managed.display().to_string();
            let reason = match lists.contains("deny") {
                true => t!(
                    managed_denied,
                    path = path,
                    entry = entry(&Rule::Command(vec![program.display().to_string()]))
                ),
                false => t!(managed_not_allowed, path = path),
            };
            assert_eq!(
                settled.notes,
                vec![
                    t!(
                        servers_refused_by_managed,
                        alias = "weather",
                        reason = reason
                    )
                    .to_string()
                ],
                "{case}"
            );
            assert!(settled.screen.is_empty(), "{case}: {}", settled.screen);
            assert_eq!(
                std::fs::read_to_string(mcp::approvals_file(&home)).ok(),
                recorded,
                "{case}"
            );
            assert_eq!(recorded_projects(&home), "", "{case}");
        }
    }

    /// What the managed layer does not refuse is the person's to decide about as before: an entry
    /// naming the resolved program lets it through an allow list, and an alias, a host or another
    /// argv names nothing a local server is compared by.
    #[test]
    fn a_server_the_managed_layer_does_not_refuse_is_settled_as_before() {
        for lists in [
            r#""allow": [{"command": [PROGRAM]}]"#,
            r#""allow": [{"host": "*.corp.example"}, {"command": [PROGRAM]}]"#,
            r#""deny": ["weather", {"host": "weather.example"}, {"command": ["weather-mcp"]}]"#,
            r#""deny": [{"command": [PROGRAM, "--verbose"]}]"#,
        ] {
            let (home, project, _) = declared("cli-servers-not-refused", &["weather-mcp"]);
            let bin = home.parent().unwrap().join("bin");
            let program = installed(&bin, "weather-mcp");
            let spelled = format!("\"{}\"", program.display());
            let lists = lists.replace("PROGRAM", &spelled);
            std::fs::write(managed_beside(&home), format!(r#"{{"mcp": {{{lists}}}}}"#))
                .expect("managed.json");

            let settled = settled(&home, &project, Asking::Bypass, true, true, "", &bin);

            assert_eq!(started(&settled), vec!["weather"], "{lists}");
            assert!(settled.notes.is_empty(), "{lists}: {:?}", settled.notes);
        }
    }

    /// A remote server is compared by the host its url names, and bypassing reaches a refused one
    /// no more than it reaches a local one.
    #[test]
    fn a_remote_server_is_refused_by_its_host() {
        for (url, lists, reason) in [
            (
                "https://mcp.corp.example/mcp",
                r#""allow": [{"host": "*.corp.example"}]"#,
                None,
            ),
            (
                "https://mcp.elsewhere.example/mcp",
                r#""allow": [{"host": "*.corp.example"}]"#,
                Some("allow"),
            ),
            (
                "https://staging.corp.example/mcp",
                r#""allow": [{"host": "*.corp.example"}], "deny": [{"host": "staging.corp.example"}]"#,
                Some("deny"),
            ),
            (
                r"https://evil.test\.staging.corp.example/",
                r#""deny": [{"host": "*.corp.example"}]"#,
                Some("unread"),
            ),
        ] {
            let root = scratch("cli-servers-remote-refused");
            let home = root.join("home");
            let project = root.join("project");
            std::fs::create_dir_all(&home).expect("home");
            std::fs::create_dir_all(project.join(".bravebot")).expect("project");
            let declaration = Declaration::http(url.to_string()).expect("declaration");
            let mut declarations = Declarations::default();
            declarations.insert("weather", &declaration);
            std::fs::write(mcp::declarations_file(&home), declarations.to_text())
                .expect("mcp.json");
            let managed = managed_beside(&home);
            std::fs::write(&managed, format!(r#"{{"mcp": {{{lists}}}}}"#)).expect("managed.json");

            let settled = settled(&home, &project, Asking::Bypass, true, true, "", &root);

            let path = managed.display().to_string();
            let expected: Vec<String> = match reason {
                None => Vec::new(),
                Some(reason) => {
                    let reason = match reason {
                        "allow" => t!(managed_not_allowed, path = path),
                        "deny" => t!(
                            managed_denied,
                            path = path,
                            entry = entry(&Rule::Host("staging.corp.example".into()))
                        ),
                        _ => t!(managed_host_unread, path = path),
                    };
                    vec![
                        t!(
                            servers_refused_by_managed,
                            alias = "weather",
                            reason = reason
                        )
                        .to_string(),
                    ]
                }
            };
            assert_eq!(settled.notes, expected, "{url}");
            assert_eq!(settled.plans.is_empty(), reason.is_some(), "{url}");
        }
    }

    #[test]
    fn an_incognito_yes_is_for_this_session_and_writes_nothing() {
        let (home, project, _) = declared("cli-servers-incognito", &["weather-mcp"]);
        let bin = home.parent().unwrap().join("bin");
        installed(&bin, "weather-mcp");

        let settled = settled(&home, &project, Asking::Person, true, false, "2\n", &bin);

        assert_eq!(started(&settled), vec!["weather"]);
        assert_eq!(
            settled.notes,
            vec![t!(servers_for_this_session_only, alias = "weather").to_string()]
        );
        assert!(!mcp::approvals_file(&home).exists());
        assert!(!mcp::projects_file(&home).exists());
    }

    /// The regression it rejects: a yes whose record cannot be written being treated as a no, or
    /// passing without a word, so the person is not told the answer will be asked again
    /// (SERVERS-4). A directory where the file belongs makes the write fail on any platform.
    #[test]
    fn a_yes_whose_record_cannot_be_written_still_starts_the_server_and_says_which_record() {
        for (typed, blocked, said) in [
            ("1\n", "approvals", "its approval was not recorded"),
            ("2\n", "projects", "was not recorded as a project"),
        ] {
            let (home, project, _) = declared("cli-servers-unwritable", &["weather-mcp"]);
            let bin = home.parent().unwrap().join("bin");
            installed(&bin, "weather-mcp");
            let file = match blocked {
                "approvals" => mcp::approvals_file(&home),
                _ => mcp::projects_file(&home),
            };
            std::fs::create_dir_all(&file).unwrap();

            let settled = settled(&home, &project, Asking::Person, true, true, typed, &bin);

            assert_eq!(started(&settled), vec!["weather"], "{typed:?}");
            assert_eq!(settled.notes.len(), 1, "{typed:?}: {:?}", settled.notes);
            assert!(
                settled.notes[0].contains(said),
                "{typed:?}: {:?}",
                settled.notes
            );
            assert!(
                blocked == "projects" || settled.notes[0].contains("weather"),
                "{typed:?}: {:?}",
                settled.notes
            );
        }
    }

    #[test]
    fn a_program_is_found_in_the_path_it_names_and_nowhere_else() {
        let root = scratch("cli-servers-resolve");
        let bin = root.join("bin");
        let program = installed(&bin, "weather-mcp");
        let path = bin.as_os_str();

        assert_eq!(
            resolve("weather-mcp", Some(path), std::slice::from_ref(&bin), &[]),
            Ok(program.clone())
        );
        assert_eq!(
            resolve(program.to_str().unwrap(), None, &[], &[]),
            Ok(program.clone()),
            "an absolute program needs no PATH"
        );
        assert_eq!(
            resolve("weather-mcp", None, &[], &[]),
            Err(t!(servers_program_without_path, program = "weather-mcp").to_string())
        );
        assert_eq!(
            resolve("other-mcp", Some(path), std::slice::from_ref(&bin), &[]),
            Err(t!(servers_program_not_found, program = "other-mcp").to_string())
        );
        assert_eq!(
            resolve("sh", Some(path), std::slice::from_ref(&bin), &[]),
            Err(t!(servers_program_not_found, program = "sh").to_string()),
            "a program on this process's own PATH and not on the one named is not found"
        );
        assert_eq!(
            resolve(
                "bin/weather-mcp",
                Some(path),
                std::slice::from_ref(&bin),
                &[]
            ),
            Err(t!(servers_program_relative, program = "bin/weather-mcp").to_string())
        );
    }

    #[test]
    fn a_name_with_no_extension_is_found_under_the_extension_windows_would_add() {
        let root = scratch("cli-servers-resolve-extension");
        let bin = root.join("bin");
        let exe = installed(&bin, "npx.exe");
        installed(&bin, "plain");
        installed(&bin, "plain.exe");
        installed(&bin, "tool.js.exe");
        let dirs = [bin.clone()];
        let path = bin.as_os_str();
        let extensions = vec![".exe".to_string()];

        assert_eq!(resolve("npx", Some(path), &dirs, &extensions), Ok(exe));
        assert_eq!(
            resolve("npx", Some(path), &dirs, &[]),
            Err(t!(servers_program_not_found, program = "npx").to_string()),
            "with no extension to add the name is looked up as it was written"
        );
        assert_eq!(
            resolve("plain", Some(path), &dirs, &extensions),
            Ok(bin.join("plain.exe")),
            "a spelling that starts is tried before the extensionless file beside it"
        );
        assert_eq!(
            resolve("npx.exe", Some(path), &dirs, &extensions),
            Ok(bin.join("npx.exe"))
        );
        assert_eq!(
            resolve("tool.js", Some(path), &dirs, &extensions),
            Err(t!(servers_program_not_found, program = "tool.js").to_string()),
            "a name that has an extension is not given another"
        );
    }

    #[test]
    fn only_the_extensions_a_program_starts_under_directly_are_added() {
        let given = OsString::from(".COM;.EXE;.BAT;.CMD;.VBS");
        let added = executable_extensions(Some(given.as_os_str()));
        if cfg!(windows) {
            assert_eq!(added, vec![".com".to_string(), ".exe".to_string()]);
            assert_eq!(executable_extensions(None), added, "the default list");
        } else {
            assert!(added.is_empty(), "no extension is added off Windows");
        }
    }

    #[test]
    fn a_path_the_declaration_does_not_name_resolves_nothing() {
        let (home, project, _) = declared("cli-servers-no-path", &["weather-mcp"]);
        let declaration = Declaration::stdio(words(&["weather-mcp"]), Vec::new(), None).unwrap();
        let mut declarations = Declarations::default();
        declarations.insert("weather", &declaration);
        std::fs::write(mcp::declarations_file(&home), declarations.to_text()).expect("mcp.json");
        let bin = home.parent().unwrap().join("bin");
        installed(&bin, "weather-mcp");

        let settled = settled(&home, &project, Asking::Person, true, true, "1\n", &bin);

        assert!(settled.plans.is_empty());
        assert_eq!(
            settled.notes,
            vec![
                t!(
                    servers_not_reached,
                    alias = "weather",
                    reason = t!(servers_program_without_path, program = "weather-mcp")
                )
                .to_string()
            ]
        );
    }

    /// SERVERS-10: a server may write its directory, and git runs, unconfined, the commands a
    /// repository's configuration and hooks name. So a directory git would open a repository from
    /// is refused before anybody is asked: one holding `.git`, one below a work tree whose `.git`
    /// is a file, one inside a bare repository, and a `.git` itself. A directory in no repository
    /// is not, so the refusals are of the repository and not of declaring a directory.
    #[test]
    fn a_declared_directory_holding_a_repository_is_refused() {
        let Some(root) = outside_any_repository("cli-servers-repository") else {
            return;
        };
        let home = root.join("home");
        let project = root.join("project");
        std::fs::create_dir_all(&home).expect("home");
        std::fs::create_dir_all(project.join(".bravebot")).expect("project");
        let bin = root.join("bin");
        let program = installed(&bin, "weather-mcp");

        let holding = root.join("holding");
        std::fs::create_dir_all(holding.join(".git")).expect("a repository");
        let linked = root.join("linked");
        std::fs::create_dir_all(linked.join("src")).expect("a work tree");
        std::fs::write(
            linked.join(".git"),
            "gitdir: /elsewhere/.git/worktrees/linked\n",
        )
        .expect("a linked work tree's .git");
        let bare = root.join("bare.git");
        for directory in ["objects", "refs", "hooks"] {
            std::fs::create_dir_all(bare.join(directory)).expect("a bare repository");
        }
        std::fs::write(bare.join("HEAD"), "ref: refs/heads/main\n").expect("HEAD");
        let plain = root.join("plain");
        std::fs::create_dir_all(&plain).expect("a directory in no repository");

        let declaring = |directory: &Path| {
            Declaration::stdio(
                words(&[program.to_str().unwrap()]),
                Vec::new(),
                Some(directory.display().to_string()),
            )
            .unwrap()
        };
        let assessed = |directory: &Path| {
            assess(
                "weather",
                &declaring(directory),
                &project,
                &Approvals::default(),
                &Projects::default(),
                &Managed::default(),
                &|_| None,
                Prelude::current(),
            )
        };
        for (directory, repository) in [
            (holding.clone(), &holding),
            (holding.join(".git"), &holding),
            (linked.join("src"), &linked),
            (bare.join("hooks"), &bare),
        ] {
            assert_eq!(
                assessed(&directory).err(),
                Some(Unstarted::Unplanned(in_a_repository(
                    &directory, repository
                ))),
                "{}",
                directory.display()
            );
        }
        assert!(
            !matches!(assessed(&plain), Err(Unstarted::Unplanned(_))),
            "a directory in no repository was refused"
        );

        let mut declarations = Declarations::default();
        declarations.insert("weather", &declaring(&holding));
        std::fs::write(mcp::declarations_file(&home), declarations.to_text()).expect("mcp.json");
        let settled = settled(&home, &project, Asking::Person, true, true, "1\n", &bin);
        assert!(settled.plans.is_empty());
        assert_eq!(settled.screen, "", "somebody was asked about it");
        assert_eq!(
            settled.notes,
            vec![
                t!(
                    servers_not_reached,
                    alias = "weather",
                    reason = in_a_repository(&holding, &holding)
                )
                .to_string()
            ]
        );

        let _ = std::fs::remove_dir_all(&root);
    }

    /// A stdio declaration of `program` with `directory`. A path that is not UTF-8 or a
    /// declaration that does not build is a broken fixture, so this does not return a result.
    #[cfg(unix)]
    fn stdio_declared_in(directory: &Path, program: &Path) -> Declaration {
        Declaration::stdio(
            words(&[program.to_str().unwrap()]),
            Vec::new(),
            Some(directory.display().to_string()),
        )
        .unwrap()
    }

    /// A declared directory in no repository, planned, and the plan it gave.
    #[cfg(unix)]
    fn planned_in(directory: &Path, program: &Path) -> Result<Plan, Unstarted> {
        plan_of(
            &stdio_declared_in(directory, program),
            &Managed::default(),
            &|_| None,
            Prelude::current(),
        )
    }

    /// SERVERS-10, #4596: the directory a server is granted is the one that was judged. The plan
    /// carries the place the declared name led to when it was judged, and a name that is a link to
    /// somewhere else by the time the policy is built is given no row. The regression it
    /// rejects: `confinement` resolving the carried name again and granting what it now leads
    /// to. The first policy is the control that the directory is granted while it is the same
    /// one.
    #[cfg(unix)]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    #[expect(clippy::panic, reason = "a test fails by panicking")]
    #[expect(
        clippy::let_underscore_must_use,
        reason = "cleanup of a directory the test made"
    )]
    #[test]
    fn a_declared_directory_that_became_a_link_after_it_was_judged_is_not_granted() {
        if Prelude::current().is_none() {
            return;
        }
        let Some(root) = outside_any_repository("cli-servers-directory-relinked") else {
            return;
        };
        let program = installed(&root.join("bin"), "weather-mcp");
        let own = root.join("own");
        let judged = root.join("judged");
        let elsewhere = root.join("elsewhere");
        for directory in [&own, &judged, &elsewhere] {
            std::fs::create_dir_all(directory).expect("a directory in no repository");
        }
        let elsewhere = elsewhere.canonicalize().expect("resolves");

        let Ok(Plan::Stdio {
            directory,
            searched,
            ..
        }) = planned_in(&judged, &program)
        else {
            panic!("a directory in no repository was refused");
        };
        let policy =
            |directory: Option<&Path>| confinement_here(&program, &searched, &[], directory, &own);
        let before = policy(directory.as_deref()).expect("a policy");
        let judged = judged.canonicalize().expect("resolves");
        assert!(reads(&before, &judged) && writes(&before, &judged));
        assert_eq!(before.starting_in.as_deref(), Some(judged.as_path()));
        assert!(
            before.not_through_a_link.contains(&judged),
            "the backend is not told to refuse the name if it becomes a link"
        );
        std::fs::remove_dir_all(&judged).expect("remove the judged directory");
        std::os::unix::fs::symlink(&elsewhere, &judged).expect("link it elsewhere");

        match policy(directory.as_deref()) {
            None => {}
            Some(after) => {
                assert!(!reads(&after, &elsewhere), "the link's target is read");
                assert!(!writes(&after, &elsewhere), "the link's target is written");
                assert_ne!(after.starting_in.as_deref(), Some(elsewhere.as_path()));
            }
        }
        let _ = std::fs::remove_dir_all(&root);
    }

    /// SERVERS-10, #5066: a declared directory that is a network path is refused before anything
    /// resolves it, with the answer for a directory that leads nowhere, and never started in. The
    /// regression it rejects: resolving first, which on Windows connects to the host the path names.
    /// `//tmp` leads to a real directory on Unix, so a refusal that came after resolving would name
    /// where it leads (the link refusal) instead.
    #[test]
    fn a_declared_directory_that_is_a_network_path_is_refused_unresolved() {
        for declared in ["//tmp", r"\\host\share\x", r"\\?\UNC\host\share\x", "//"] {
            assert_eq!(
                resolved_directory(declared),
                Err(t!(servers_directory_not_found, path = shown(declared))),
                "{declared}"
            );
            assert!(!holds(Path::new(declared)), "{declared}");
        }
    }

    /// SERVERS-10, #5066: a declared directory that is a link whose target is a network path is
    /// refused before it is resolved, as one that leads nowhere. `//tmp` resolves to a real
    /// directory on Unix, so a refusal that came after resolving would be the link refusal naming
    /// where it leads. The regression it rejects: judging the declared text alone.
    #[cfg(unix)]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    #[expect(
        clippy::let_underscore_must_use,
        reason = "cleanup of a directory the test made"
    )]
    #[test]
    fn a_declared_directory_that_is_a_link_to_a_network_path_is_refused_unresolved() {
        let root = scratch("cli-servers-directory-link-to-network-path");
        let link = root.join("link");
        std::os::unix::fs::symlink("//tmp", &link).expect("a link");
        let declared = link.display().to_string();
        assert_eq!(
            resolved_directory(&declared),
            Err(t!(servers_directory_not_found, path = shown(&declared)))
        );
        assert!(!holds(&link));
        let _ = std::fs::remove_dir_all(&root);
    }

    /// SERVERS-10, #5345: a `PATH` entry or an absolute program that is a network path is refused
    /// before `resolve` makes a call on it, on every host, with the sentence that names it. The
    /// regression it rejects: keeping an absolute entry for the lookup, where on Windows `metadata`
    /// on `\\host\share\npx.cmd` connects to the host and offers the person's credentials.
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    #[test]
    fn a_program_or_path_entry_that_is_a_network_path_is_refused_before_any_lookup() {
        let stored = |path: &str| {
            Declaration::stdio(words(&["npx", "-y", "x"]), Vec::new(), None)
                .expect("declaration")
                .storing(
                    [("PATH".to_string(), path.to_string())]
                        .into_iter()
                        .collect(),
                )
                .expect("stored")
        };
        for entry in [r"\\host\share", r"\\?\UNC\host\share", "//host/share"] {
            assert_eq!(
                planned(&stored(entry), &|_| None).err(),
                Some(t!(servers_program_network_path, path = shown(entry))),
                "PATH={entry}"
            );
            let program =
                Declaration::stdio(words(&[entry]), Vec::new(), None).expect("declaration");
            assert_eq!(
                planned(&program, &|_| None).err(),
                Some(t!(servers_program_network_path, path = shown(entry))),
                "argv[0]={entry}"
            );
        }
    }

    /// SERVERS-10, #5345: `//dir` leads to a real directory on Unix, so a refusal made after the
    /// directory is looked in would find the program there and start it. The regression it rejects:
    /// judging a `PATH` entry or an absolute program by what the platform resolves it to.
    #[cfg(unix)]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    #[expect(
        clippy::let_underscore_must_use,
        reason = "removing the scratch directory is best effort"
    )]
    #[test]
    fn a_path_entry_spelled_as_a_network_path_is_not_searched_though_it_leads_to_a_directory() {
        let root = scratch("cli-servers-path-entry-network-spelling");
        let bin = root.join("bin");
        let program = installed(&bin, "weather-mcp");
        let doubled = format!("/{}", bin.display());
        let declared = Declaration::stdio(words(&["weather-mcp"]), Vec::new(), None)
            .expect("declaration")
            .storing(
                [("PATH".to_string(), doubled.clone())]
                    .into_iter()
                    .collect(),
            )
            .expect("stored");
        assert_eq!(
            planned(&declared, &|_| None).err(),
            Some(t!(servers_program_network_path, path = shown(&doubled)))
        );
        let absolute =
            Declaration::stdio(vec![format!("/{}", program.display())], Vec::new(), None)
                .expect("declaration");
        assert_eq!(
            planned(&absolute, &|_| None).err(),
            Some(t!(
                servers_program_network_path,
                path = shown(&format!("/{}", program.display()))
            ))
        );
        let plain = Declaration::stdio(words(&["weather-mcp"]), Vec::new(), None)
            .expect("declaration")
            .storing(
                [("PATH".to_string(), bin.display().to_string())]
                    .into_iter()
                    .collect(),
            )
            .expect("stored");
        assert!(
            planned(&plain, &|_| None).is_ok(),
            "a local PATH entry is still searched"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    /// SERVERS-10, #5345: a `PATH` entry, or the directory of an absolute program, that is a link
    /// to a network path is refused with the sentence that names it, though its text is an
    /// ordinary name. `//tmp` leads to a real directory on Unix. The regression it rejects: judging
    /// a program or `PATH` entry by its spelling and not by where a link on it leads.
    #[cfg(unix)]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    #[expect(
        clippy::let_underscore_must_use,
        reason = "removing the scratch directory is best effort"
    )]
    #[test]
    fn a_program_or_path_entry_that_is_a_link_to_a_network_path_is_refused_before_any_lookup() {
        let root = scratch("cli-servers-program-link-to-network-path");
        let link = root.join("link");
        std::os::unix::fs::symlink("//tmp", &link).expect("a link");
        let entry = link.display().to_string();
        let on_path = Declaration::stdio(words(&["weather-mcp"]), Vec::new(), None)
            .expect("declaration")
            .storing([("PATH".to_string(), entry.clone())].into_iter().collect())
            .expect("stored");
        assert_eq!(
            planned(&on_path, &|_| None).err(),
            Some(t!(servers_program_network_path, path = shown(&entry)))
        );
        let program = link.join("weather-mcp").display().to_string();
        let named =
            Declaration::stdio(words(&[program.as_str()]), Vec::new(), None).expect("declaration");
        assert_eq!(
            planned(&named, &|_| None).err(),
            Some(t!(servers_program_network_path, path = shown(&program)))
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    /// SERVERS-10, #5345: `unreached` builds no confinement for a program that is a network path,
    /// since reading the program of one makes a call on its name, and so keeps every file. `//dir`
    /// leads to a real directory on Unix, so a confinement built from the name would cover a file
    /// beside the program. The regression it rejects: falling back to the name as written where
    /// `planned` refuses it.
    #[cfg(unix)]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    #[expect(
        clippy::let_underscore_must_use,
        reason = "removing the scratch directory is best effort"
    )]
    #[test]
    fn unreached_builds_no_confinement_for_a_program_that_is_a_network_path() {
        if Prelude::current().is_none() {
            return;
        }
        let root = scratch("cli-servers-unreached-network-program")
            .canonicalize()
            .expect("the scratch directory resolves");
        let bin = root.join("bin");
        let program = installed(&bin, "weather-mcp");
        let data = bin.join("data");
        let plain = Declaration::stdio(vec![program.display().to_string()], Vec::new(), None)
            .expect("declaration");
        assert!(
            unreached(&plain, vec![data.clone()], &|_| None).is_empty(),
            "control: a file beside a local program is covered"
        );
        let network = Declaration::stdio(vec![format!("/{}", program.display())], Vec::new(), None)
            .expect("declaration");
        assert_eq!(
            unreached(&network, vec![data.clone()], &|_| None),
            vec![data]
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    /// SERVERS-10, #4596: a directory that cannot be resolved to a directory is refused when the
    /// plan is made, and is not left as the name it was declared with to be granted later. The
    /// regression it rejects: keeping the declared name where nothing resolves.
    #[cfg(unix)]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    #[expect(
        clippy::let_underscore_must_use,
        reason = "cleanup of a directory the test made"
    )]
    #[test]
    fn a_declared_directory_that_leads_nowhere_is_refused() {
        let Some(root) = outside_any_repository("cli-servers-directory-absent") else {
            return;
        };
        let program = installed(&root.join("bin"), "weather-mcp");
        let file = root.join("a-file");
        std::fs::write(&file, "x").expect("a file");
        for declared in [root.join("absent"), file] {
            assert_eq!(
                planned_in(&declared, &program).err(),
                Some(Unstarted::Unplanned(t!(
                    servers_directory_not_found,
                    path = shown(&declared.display().to_string())
                ))),
                "{}",
                declared.display()
            );
        }
        let _ = std::fs::remove_dir_all(&root);
    }

    /// SERVERS-10, #4596: a name that leads elsewhere than its own spelling is refused with the
    /// place it leads to, whether that is a directory in no repository or a repository, so the
    /// plan never judges or grants a place the declaration does not name. A hand-written
    /// declaration through a link is refused for the same reason. The controls are the places
    /// themselves: the one in no repository is planned and carries itself, and the repository is
    /// refused as one. The regression it rejects: following the link at planning, which judges the
    /// target and grants it under a name nobody approved.
    #[cfg(unix)]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    #[expect(
        clippy::let_underscore_must_use,
        reason = "cleanup of a directory the test made"
    )]
    #[test]
    fn a_declared_directory_that_leads_elsewhere_than_its_name_is_refused() {
        if Prelude::current().is_none() {
            return;
        }
        let Some(root) = outside_any_repository("cli-servers-directory-to-repository") else {
            return;
        };
        let program = installed(&root.join("bin"), "weather-mcp");
        let plain = root.join("plain");
        let repository = root.join("repository");
        std::fs::create_dir_all(&plain).expect("a directory in no repository");
        std::fs::create_dir_all(repository.join(".git")).expect("a repository");
        let linked = root.join("linked");
        std::os::unix::fs::symlink(&plain, &linked).expect("link");
        assert!(
            matches!(
                planned_in(&plain, &program),
                Ok(Plan::Stdio { directory: Some(ref held), .. }) if *held == plain
            ),
            "control"
        );
        let refused = |declared: &Path, leads_to: &Path| {
            Some(Unstarted::Unplanned(t!(
                servers_directory_linked,
                path = shown(&declared.display().to_string()),
                resolved = shown(&leads_to.display().to_string())
            )))
        };
        assert_eq!(
            planned_in(&linked, &program).err(),
            refused(&linked, &plain)
        );

        assert_eq!(
            planned_in(&repository, &program).err(),
            Some(Unstarted::Unplanned(in_a_repository(
                &repository,
                &repository
            )))
        );
        std::fs::remove_file(&linked).expect("unlink");
        std::os::unix::fs::symlink(&repository, &linked).expect("relink");
        assert_eq!(
            planned_in(&linked, &program).err(),
            refused(&linked, &repository)
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    /// SERVERS-10, #4596: a plan made before its directory, or a directory above it, became a link
    /// is not started: `start_under` names why and starts nothing. The control is the same plan
    /// with nothing moved, which is not refused for its directory. The regression it rejects:
    /// granting the name that was carried in the plan without comparing it with where it leads at
    /// the start.
    #[cfg(unix)]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    #[expect(clippy::panic, reason = "a test fails by panicking")]
    #[expect(
        clippy::let_underscore_must_use,
        reason = "cleanup of a directory the test made"
    )]
    #[test]
    fn a_plan_whose_directory_or_ancestor_became_a_link_is_not_started() {
        if Prelude::current().is_none() || !bravebot_sandbox::confinement_works_here() {
            eprintln!("SKIPPED (no confinement here)");
            return;
        }
        let Some(root) = outside_any_repository("cli-servers-directory-start") else {
            return;
        };
        let program = installed(&root.join("bin"), "weather-mcp");
        let state = root.join("state");
        std::fs::create_dir_all(&state).expect("state");
        let home = Home {
            directory: Some(state),
            writable: true,
        };
        let elsewhere = root.join("elsewhere");
        std::fs::create_dir_all(elsewhere.join("inside")).expect("elsewhere");
        let planned = |directory: &Path| {
            let Ok(Plan::Stdio { .. }) = planned_in(directory, &program) else {
                panic!("{} was refused", directory.display());
            };
        };
        let started = |directory: &Path| {
            let plan = Plan::Stdio {
                program: program.clone(),
                arguments: Vec::new(),
                variables: Variables::new(),
                searched: Vec::new(),
                reads: Vec::new(),
                directory: Some(directory.to_path_buf()),
                declared: digested(&["weather-mcp"]),
                timeouts: Timeouts::default(),
                tools: Vec::new(),
                exclude_tools: Vec::new(),
                allowed_hosts: None,
                ask_every_call: false,
                choice_arguments: ChoiceArguments::new(),
                apply_arguments: Default::default(),
                covered_tools: Default::default(),
                event_senders: Vec::new(),
                send_delegate_number: false,
                trusted: false,
                shapes: std::collections::BTreeMap::new(),
            };
            let mut notes = Vec::new();
            start_under(
                None,
                (Network::Open, None),
                vec![("weather".to_string(), plan)],
                &home,
                Stream::Null,
                &mut notes,
                &mut Vec::new(),
            );
            notes
        };
        let moved = |directory: &Path| {
            vec![
                t!(
                    servers_not_reached,
                    alias = "weather",
                    reason = t!(
                        servers_directory_moved,
                        path = shown(&directory.display().to_string())
                    )
                )
                .to_string(),
            ]
        };

        // The directory itself.
        let judged = root.canonicalize().expect("resolves").join("judged");
        std::fs::create_dir_all(&judged).expect("judged");
        planned(&judged);
        assert!(!started(&judged).contains(&moved(&judged)[0]), "control");
        std::fs::remove_dir_all(&judged).expect("remove");
        std::os::unix::fs::symlink(elsewhere.join("inside"), &judged).expect("link");
        assert_eq!(started(&judged), moved(&judged));

        // A directory above it.
        let above = root.canonicalize().expect("resolves").join("above");
        std::fs::create_dir_all(above.join("inside")).expect("above");
        planned(&above.join("inside"));
        std::fs::remove_dir_all(&above).expect("remove");
        std::os::unix::fs::symlink(&elsewhere, &above).expect("link");
        assert_eq!(started(&above.join("inside")), moved(&above.join("inside")));
        let _ = std::fs::remove_dir_all(&root);
    }

    /// SERVERS-10, SANDBOX-18, #4596: a declared directory that is or lies inside a credential
    /// location of the person's home is given no row, as a stage's rows are not, and a directory in
    /// the same home beside those is given its rows. The regression it rejects: a grant that
    /// compares the directory with nothing but the link check, which gives a server read and write
    /// on `~/.ssh` once someone declares it.
    #[cfg(unix)]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    #[expect(
        clippy::let_underscore_must_use,
        reason = "cleanup of a directory the test made"
    )]
    #[test]
    fn a_declared_directory_inside_a_credential_location_is_given_no_row() {
        let root = scratch("cli-servers-directory-credentials");
        let home = root.join("home");
        let program = installed(&root.join("bin"), "weather-mcp");
        let own = root.join("own");
        for directory in [
            home.join(".ssh"),
            home.join(".ssh/keys"),
            home.join("project"),
            own.clone(),
        ] {
            std::fs::create_dir_all(&directory).expect("a directory");
        }
        let policy = |directory: &Path| {
            confinement(
                Some(Prelude::Linux),
                &program,
                &[],
                &[],
                Some(directory),
                &own,
                &root.join("tmp"),
                Some(&home),
                None,
                None,
            )
        };

        assert!(policy(&home.join("project")).is_some(), "control");
        assert!(policy(&home.join(".ssh")).is_none());
        assert!(policy(&home.join(".ssh/keys")).is_none());
        let _ = std::fs::remove_dir_all(&root);
    }

    /// An asker that says yes to a server after running `before_yes`, as a person who leaves the
    /// question on the screen while something else changes the file system would.
    #[cfg(unix)]
    struct RelinkingWhileAsked {
        before_yes: Option<Box<dyn FnOnce()>>,
    }

    #[cfg(unix)]
    impl Asker for RelinkingWhileAsked {
        fn anybody_there(&self) -> bool {
            true
        }

        fn ask_to_start(&mut self, _: &Question<'_>) -> Answer {
            if let Some(before_yes) = self.before_yes.take() {
                before_yes();
            }
            Answer::Once
        }

        fn ask_to_move(&mut self, _: &MoveRequest) -> bool {
            false
        }
    }

    /// When a test's declared directory is replaced by a link to another directory.
    #[cfg(unix)]
    #[derive(Clone, Copy, PartialEq)]
    enum Relinked {
        Never,
        /// While the question about the server is on the screen.
        WhileAsked,
        /// Before the session starts or `/mcp` reconnects, as after a restart.
        Before,
    }

    /// Reach `weather`, declared with a directory of its own in no repository, with a yes to the
    /// question about it. Where `relinked` says so the directory is replaced by a link to another
    /// before the reach or while the question waits. The notes the reach gave, the aliases it
    /// started, and the directory it was declared with. `None` where the host has no sandbox or no
    /// directory in no repository. `by_reconnect` reaches it as `/mcp` does and otherwise as a
    /// session's start.
    #[cfg(unix)]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    #[expect(
        clippy::let_underscore_must_use,
        reason = "cleanup of a directory the test made"
    )]
    fn reached_with_directory(
        name: &str,
        relinked: Relinked,
        by_reconnect: bool,
    ) -> Option<(Vec<String>, Vec<String>, PathBuf)> {
        Prelude::current()?;
        if !bravebot_sandbox::confinement_works_here() {
            eprintln!("SKIPPED (no confinement here)");
            return None;
        }
        let root = outside_any_repository(name)?;
        let program = installed(&root.join("bin"), "weather-mcp");
        let home = root.join("home");
        let project = root.join("project");
        let judged = root.join("judged");
        let elsewhere = root.join("elsewhere");
        for directory in [&home, &project.join(".bravebot"), &judged, &elsewhere] {
            std::fs::create_dir_all(directory).expect("a directory");
        }
        let judged = judged.canonicalize().expect("resolves");
        let declaration = Declaration::stdio(
            words(&[program.to_str().unwrap()]),
            Vec::new(),
            Some(judged.display().to_string()),
        )
        .expect("declaration");
        let mut declarations = Declarations::default();
        declarations.insert("weather", &declaration);
        std::fs::write(mcp::declarations_file(&home), declarations.to_text()).expect("mcp.json");
        std::fs::write(
            project.join(".bravebot/settings.json"),
            r#"{"mcp": {"request": ["weather"]}}"#,
        )
        .expect("settings");
        let relink = {
            let relinked = judged.clone();
            let target = elsewhere.clone();
            move || {
                std::fs::remove_dir_all(&relinked).expect("remove the judged directory");
                std::os::unix::fs::symlink(&target, &relinked).expect("link it elsewhere");
            }
        };
        if relinked == Relinked::Before {
            relink();
        }
        let mut asker = RelinkingWhileAsked {
            before_yes: (relinked == Relinked::WhileAsked)
                .then(|| -> Box<dyn FnOnce()> { Box::new(relink) }),
        };
        let machine = Machine {
            home: Home {
                directory: Some(home.clone()),
                writable: true,
            },
            managed: Managed::at(&managed_beside(&home)),
        };
        let reached = match by_reconnect {
            true => reconnect_on(
                &bravebot_config::Settings::layered(None, Some(&project), None),
                &project,
                &["weather".to_string()],
                &machine,
                Asking::Person,
                &mut asker,
                Stream::Null,
            ),
            false => reach(
                &[(
                    project.join(".bravebot/settings.json"),
                    "weather".to_string(),
                )],
                &project,
                &machine.home,
                &machine.managed,
                Asking::Person,
                &mut asker,
                Stream::Null,
            ),
        };
        let aliases = reached.aliases();
        let notes = reached.notes.clone();
        drop(reached);
        let _ = std::fs::remove_dir_all(&root);
        Some((notes, aliases, judged))
    }

    /// What a start says of a server it does not start because its directory is not where it was
    /// judged.
    #[cfg(unix)]
    fn directory_moved_note(directory: &Path) -> String {
        t!(
            servers_not_reached,
            alias = "weather",
            reason = t!(
                servers_directory_moved,
                path = shown(&directory.display().to_string())
            )
        )
        .to_string()
    }

    /// SERVERS-10, #4596: a directory that became a link while the question about its server
    /// waited is not granted when the server starts, which is where `settle_with` has already
    /// judged the plan, with nothing bounding how long the person takes to answer. The control
    /// answers the same question with nothing changed, and does not give the note. The regression
    /// it rejects: a start that does not compare the directory with the place it was judged at,
    /// which starts the server with the link's target as its directory.
    #[cfg(unix)]
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_directory_linked_while_the_question_waited_is_not_started_in() {
        let Some((notes, started, directory)) =
            reached_with_directory("cli-servers-relink-asked", Relinked::WhileAsked, false)
        else {
            return;
        };
        assert!(started.is_empty(), "{notes:?}");
        assert!(
            notes.contains(&directory_moved_note(&directory)),
            "{notes:?}"
        );
        let (control, _, directory) =
            reached_with_directory("cli-servers-relink-asked-control", Relinked::Never, false)
                .expect("the host had one a moment ago");
        assert!(
            !control.contains(&directory_moved_note(&directory)),
            "{control:?}"
        );
    }

    /// SERVERS-10, #4596: the same refusal where `/mcp` reconnects the server, which plans again
    /// from the declarations and starts through the same step as a session does.
    #[cfg(unix)]
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_directory_linked_while_a_reconnect_waited_is_not_started_in() {
        let Some((notes, started, directory)) =
            reached_with_directory("cli-servers-relink-reconnect", Relinked::WhileAsked, true)
        else {
            return;
        };
        assert!(started.is_empty(), "{notes:?}");
        assert!(
            notes.contains(&directory_moved_note(&directory)),
            "{notes:?}"
        );
        let (control, _, directory) = reached_with_directory(
            "cli-servers-relink-reconnect-control",
            Relinked::Never,
            true,
        )
        .expect("the host had one a moment ago");
        assert!(
            !control.contains(&directory_moved_note(&directory)),
            "{control:?}"
        );
    }

    /// What planning says of a server whose stored directory became a link to `resolved` before the
    /// plan was made again, as at a restart or a `/mcp` reconnect.
    #[cfg(unix)]
    fn directory_linked_note(directory: &Path, resolved: &Path) -> String {
        t!(
            servers_not_reached,
            alias = "weather",
            reason = t!(
                servers_directory_linked,
                path = shown(&directory.display().to_string()),
                resolved = shown(&resolved.display().to_string())
            )
        )
        .to_string()
    }

    /// SERVERS-10, R8, R9, #4596: a stored directory that was replaced by a link to another
    /// directory before the next session or `/mcp` reconnect is planned again is refused, naming
    /// where it leads, and the server is not started with the link's target as its directory. The
    /// control is the same declaration with nothing replaced, which is started: the program here
    /// does not speak the protocol, so it gives notes about its start and no note that it was not
    /// started. The regression it rejects: a plan that follows the link and judges and grants the
    /// target.
    #[cfg(unix)]
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_stored_directory_replaced_by_a_link_is_refused_when_planned_again() {
        for (name, by_reconnect) in [
            ("cli-servers-relinked-restart", false),
            ("cli-servers-relinked-reconnect", true),
        ] {
            let Some((notes, started, directory)) =
                reached_with_directory(name, Relinked::Before, by_reconnect)
            else {
                return;
            };
            let elsewhere = directory.with_file_name("elsewhere");
            assert!(started.is_empty(), "{name}: {notes:?}");
            assert!(
                notes.contains(&directory_linked_note(&directory, &elsewhere)),
                "{name}: {notes:?}"
            );
            let (control, _, _) =
                reached_with_directory(&format!("{name}-control"), Relinked::Never, by_reconnect)
                    .expect("the host had one a moment ago");
            assert!(
                !control.is_empty() && control.iter().all(|note| !note.contains("was not started")),
                "{name}: the control was refused for its directory: {control:?}"
            );
        }
    }

    /// SERVERS-10, #4596: `foreseen` refuses a plan whose directory is no longer the place it was
    /// judged at, with the sentence a launch gives, where it would have laid out the link's target.
    /// The control is the same plan before the replacement, which is confined. The regression it
    /// rejects: dropping the `directory_moved` check from `foreseen`.
    #[cfg(unix)]
    #[expect(
        clippy::let_underscore_must_use,
        reason = "cleanup of a directory the test made"
    )]
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    #[expect(clippy::panic, reason = "a test fails by panicking")]
    fn a_plan_whose_directory_became_a_link_is_not_foreseen_as_confined() {
        if Prelude::current().is_none() || !bravebot_sandbox::confinement_works_here() {
            eprintln!("SKIPPED (no confinement here)");
            return;
        }
        let Some(root) = outside_any_repository("cli-servers-foreseen-relinked") else {
            return;
        };
        let program = installed(&root.join("bin"), "weather-mcp");
        let judged = root.join("judged");
        let elsewhere = root.join("elsewhere");
        let state = root.join("state");
        for directory in [&judged, &elsewhere, &state] {
            std::fs::create_dir_all(directory).expect("a directory");
        }
        let home = Home {
            directory: Some(state),
            writable: true,
        };
        let (Ok(plan), Ok(again)) = (planned_in(&judged, &program), planned_in(&judged, &program))
        else {
            panic!("a directory in no repository was refused");
        };
        let foreseen_now = |plan| foreseen_plan("weather", plan, &home, Network::Open, None);
        assert!(
            matches!(foreseen_now(plan), Foreseen::Confined { .. }),
            "control"
        );
        std::fs::remove_dir_all(&judged).expect("remove");
        std::os::unix::fs::symlink(&elsewhere, &judged).expect("link");
        assert_eq!(
            foreseen_now(again),
            Foreseen::Unstarted(t!(
                servers_not_reached,
                alias = "weather",
                reason = t!(
                    servers_directory_moved,
                    path = shown(&judged.display().to_string())
                )
            ))
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    /// SERVERS-10, #4596: `unreached` judges the declared directory where it leads, so a read
    /// under it is covered while the declaration names the place itself and is not once the name
    /// is a link to another directory, where it would otherwise count the link's target as the one
    /// that is covered. The regression it rejects: `unreached` granting the unresolved name.
    #[cfg(unix)]
    #[expect(
        clippy::let_underscore_must_use,
        reason = "cleanup of a directory the test made"
    )]
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn unreached_counts_a_file_under_a_linked_directory_as_not_covered() {
        if Prelude::current().is_none() {
            return;
        }
        let root = scratch("cli-servers-unreached-relinked")
            .canonicalize()
            .expect("the scratch directory resolves");
        // The program is installed elsewhere: a `bin` directory brings its parent, which would
        // otherwise cover every file under `root`.
        let program = installed(
            &scratch("cli-servers-unreached-relinked-program").join("bin"),
            "weather-mcp",
        );
        let judged = root.join("judged");
        let elsewhere = root.join("elsewhere");
        for directory in [&judged, &elsewhere] {
            std::fs::create_dir_all(directory).expect("a directory");
        }
        let declaration = Declaration::stdio(
            words(&[program.to_str().unwrap()]),
            Vec::new(),
            Some(judged.display().to_string()),
        )
        .expect("declaration");
        let under_judged = judged.join("data");
        let under_elsewhere = elsewhere.join("data");
        let files = vec![under_judged.clone(), under_elsewhere.clone()];
        assert_eq!(
            unreached(&declaration, files.clone(), &|_| None),
            vec![under_elsewhere.clone()],
            "control"
        );
        std::fs::remove_dir_all(&judged).expect("remove");
        std::os::unix::fs::symlink(&elsewhere, &judged).expect("link");
        assert_eq!(unreached(&declaration, files.clone(), &|_| None), files);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// SERVERS-10, #5066: a word of an argument or stored value that is a network path is not taken
    /// for a file to read, and is not resolved to find out. `//dir/file` resolves to a real file on
    /// Unix, so a word taken for one after resolving would be granted as the file it leads to. The
    /// regression it rejects: resolving the word first, which on Windows connects to its host.
    #[cfg(unix)]
    #[expect(
        clippy::let_underscore_must_use,
        reason = "cleanup of a directory the test made"
    )]
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_word_that_is_a_network_path_is_not_taken_for_a_file_to_read() {
        if Prelude::current().is_none() {
            return;
        }
        let root = scratch("cli-servers-with-reads-network-word");
        let program = installed(
            &scratch("cli-servers-with-reads-network-word-program").join("bin"),
            "weather-mcp",
        );
        let file = root.join("data");
        std::fs::write(&file, "x").expect("a file");
        let state = root.join("state");
        std::fs::create_dir_all(&state).expect("state");
        let reads_for = |word: String| {
            let declaration = Declaration::stdio(
                words(&[program.to_str().expect("utf-8"), &word]),
                Vec::new(),
                None,
            )
            .expect("declaration");
            with_reads(declaration, &state, &|_| None)
                .expect("reads")
                .reads()
                .to_vec()
        };
        let plain = file.display().to_string();
        assert_eq!(reads_for(plain.clone()), vec![plain.clone()], "control");
        assert!(reads_for(format!("/{plain}")).is_empty());
        let _ = std::fs::remove_dir_all(&root);
    }

    /// SERVERS-10, #5066: a recorded read that is a network path is granted no row, and is not
    /// resolved to find out. `//dir/file` resolves to the real file on Unix and compares equal to it
    /// as a path, so a read granted after resolving would be granted. The regression it rejects:
    /// resolving a read first, which on Windows connects to its host.
    #[cfg(unix)]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    #[expect(
        clippy::let_underscore_must_use,
        reason = "cleanup of a directory the test made"
    )]
    #[test]
    fn a_recorded_read_that_is_a_network_path_is_granted_no_row() {
        let root = scratch("cli-servers-network-read-row");
        let program = installed(&root.join("bin"), "weather-mcp");
        let file = root.join("data");
        std::fs::write(&file, "x").expect("a file");
        let own = root.join("own");
        let policy = |read: PathBuf| confinement_here(&program, &[], &[read], None, &own);
        let Some(control) = policy(file.clone()) else {
            eprintln!("SKIPPED (no confinement here)");
            return;
        };
        assert!(reads(&control, &file), "control");
        let network = PathBuf::from(format!("/{}", file.display()));
        let refused = policy(network.clone()).expect("a policy");
        assert!(!refused.readable.contains(&network));
        assert!(!reads(&refused, &file));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_runner_is_named_as_one_and_an_unpinned_package_as_unpinned() {
        let unpinned = |package: &str| Some(Unpinned::Package(package.to_string()));
        for (argv, runner, expected) in [
            (
                &["npx", "-y", "@dangahagan/weather-mcp@latest"][..],
                Some("npx"),
                unpinned("@dangahagan/weather-mcp@latest"),
            ),
            (&["npx", "-y", "@scope/server@1.4.2"][..], Some("npx"), None),
            (
                &["npx", "-y", "@scope/server"][..],
                Some("npx"),
                unpinned("@scope/server"),
            ),
            (
                &["npx", "server@^1.2.0"][..],
                Some("npx"),
                unpinned("server@^1.2.0"),
            ),
            (&["npx", "server@1"][..], Some("npx"), unpinned("server@1")),
            (
                &["npx", "server@1.2"][..],
                Some("npx"),
                unpinned("server@1.2"),
            ),
            (
                &[
                    "/opt/homebrew/bin/npx",
                    "--package",
                    "server@2.0.0",
                    "serve",
                ][..],
                Some("npx"),
                None,
            ),
            (
                &["npx", "--registry", "https://registry.example", "server"][..],
                Some("npx"),
                unpinned("server"),
            ),
            (
                &["npx", "--node-options=--no-warnings", "server"][..],
                Some("npx"),
                unpinned("server"),
            ),
            (
                &["npx", "--prefer-offline", "server@1.0.0"][..],
                Some("npx"),
                Some(Unpinned::Unread("--prefer-offline".to_string())),
            ),
            (&["bunx", "server"][..], Some("bunx"), unpinned("server")),
            (
                &["pnpm", "dlx", "server@3.1.0-beta.2"][..],
                Some("pnpm dlx"),
                None,
            ),
            (
                &["uvx", "mcp-server-fetch"][..],
                Some("uvx"),
                unpinned("mcp-server-fetch"),
            ),
            (&["uvx", "mcp-server-fetch==1.0.0"][..], Some("uvx"), None),
            (&["uvx", "mcp-server-fetch@1.0.0"][..], Some("uvx"), None),
            (
                &["uvx", "--from", "tool>=1", "serve"][..],
                Some("uvx"),
                unpinned("tool>=1"),
            ),
            (
                &["uvx", "--with", "helper==1.0.0", "server"][..],
                Some("uvx"),
                unpinned("server"),
            ),
            (
                &["uvx", "--python", "3.12", "server==0.3.0"][..],
                Some("uvx"),
                None,
            ),
            (&["pipx", "run", "server==0.3"][..], Some("pipx run"), None),
            (
                &["uv", "tool", "run", "server"][..],
                Some("uv tool run"),
                unpinned("server"),
            ),
            (
                &["npm", "exec", "server@latest"][..],
                Some("npm exec"),
                unpinned("server@latest"),
            ),
            (&["yarn", "dlx", "server@2.0.0"][..], Some("yarn dlx"), None),
            (
                &["yarn", "dlx", "server"][..],
                Some("yarn dlx"),
                unpinned("server"),
            ),
            (
                &["npx", "-p", "server@latest", "serve"][..],
                Some("npx"),
                unpinned("server@latest"),
            ),
            (
                &["uvx", "--spec", "tool>=1", "serve"][..],
                Some("uvx"),
                unpinned("tool>=1"),
            ),
            (
                &["uvx", "--spec", "tool==1.0.0", "serve"][..],
                Some("uvx"),
                None,
            ),
            (&["pipx", "install", "server"][..], None, None),
            (
                &["npm", "x", "-y", "evil@latest"][..],
                Some("npm exec"),
                unpinned("evil@latest"),
            ),
            (
                &["npm", "x", "-y", "--offline", "-p", "evil@latest", "bin"][..],
                Some("npm exec"),
                unpinned("evil@latest"),
            ),
            (
                &["npm", "x", "-y", "evil@1.0.0"][..],
                Some("npm exec"),
                None,
            ),
            (
                &[
                    "npm",
                    "--loglevel=silent",
                    "exe",
                    "-y",
                    "-p",
                    "evil@latest",
                    "bin",
                ][..],
                Some("npm exec"),
                unpinned("evil@latest"),
            ),
            (
                &["npm", "--loglevel", "silent", "exec", "evil"][..],
                Some("npm exec"),
                unpinned("evil"),
            ),
            (
                &["npm", "--no-audit", "-C", "app", "x", "evil"][..],
                Some("npm exec"),
                unpinned("evil"),
            ),
            (
                &["npm", "--noproxy", "example.com", "exec", "evil@1.0.0"][..],
                Some("npm exec"),
                None,
            ),
            (
                &["pnpm", "--no-proxy", "example.com", "dlx", "server@1.0.0"][..],
                Some("pnpm dlx"),
                None,
            ),
            (
                &["npm", "--unheard-of", "x", "evil@latest"][..],
                Some("npm exec"),
                Some(Unpinned::Unread("--unheard-of".to_string())),
            ),
            (&["npm", "--unheard-of", "install", "evil"][..], None, None),
            (&["npm", "install", "x", "evil"][..], None, None),
            (&["npm", "ex", "evil"][..], None, None),
            (&["npm", "x"][..], Some("npm exec"), None),
            (
                &["pnpm", "--dir", "app", "dlx", "server"][..],
                Some("pnpm dlx"),
                unpinned("server"),
            ),
            (
                &["pnpm", "--loglevel=silent", "-y", "dlx", "server@1.0.0"][..],
                Some("pnpm dlx"),
                None,
            ),
            (
                &["pnpm", "--unheard-of", "dlx", "server"][..],
                Some("pnpm dlx"),
                Some(Unpinned::Unread("--unheard-of".to_string())),
            ),
            (&["pnpm", "exec", "server"][..], None, None),
            (
                &["yarn", "--unheard-of", "dlx", "server"][..],
                Some("yarn dlx"),
                Some(Unpinned::Unread("--unheard-of".to_string())),
            ),
            (
                &["uv", "--quiet", "tool", "run", "server"][..],
                Some("uv tool run"),
                unpinned("server"),
            ),
            (
                &[
                    "uv",
                    "--color",
                    "never",
                    "tool",
                    "--offline",
                    "run",
                    "server==1.0.0",
                ][..],
                Some("uv tool run"),
                None,
            ),
            (
                &["uv", "--unheard-of", "tool", "run", "server"][..],
                Some("uv tool run"),
                Some(Unpinned::Unread("--unheard-of".to_string())),
            ),
            (&["uv", "tool", "install", "server"][..], None, None),
            (&["uv", "pip", "install", "server"][..], None, None),
            (
                &["pipx", "--quiet", "run", "server"][..],
                Some("pipx run"),
                unpinned("server"),
            ),
            (
                &["pipx", "--unheard-of", "run", "server"][..],
                Some("pipx run"),
                Some(Unpinned::Unread("--unheard-of".to_string())),
            ),
            (
                &["npx", "-y", "-p", "good@1.2.3", "-p", "evil", "evil-bin"][..],
                Some("npx"),
                unpinned("evil"),
            ),
            (
                &["npx", "-p", "a@1.0.0", "-p", "b@1.0.0", "bin"][..],
                Some("npx"),
                None,
            ),
            (
                &["npx", "-y", "-p", "good@1.2.3", "-p", "evil"][..],
                Some("npx"),
                unpinned("evil"),
            ),
            (&["weather-mcp", "--stdio"][..], None, None),
            (&["node", "server.js"][..], None, None),
        ] {
            let found = fetches(&words(argv));
            assert_eq!(
                found.as_ref().map(|found| found.runner.as_str()),
                runner,
                "{argv:?}"
            );
            assert_eq!(
                found.map(|found| found.unpinned).unwrap_or_default(),
                expected.into_iter().collect::<Vec<_>>(),
                "{argv:?}"
            );
        }
    }

    /// A line that installs several packages names each one that floats, and the prompt draws
    /// each of them (SERVERS-6).
    #[test]
    fn every_package_a_runner_line_installs_is_read_and_each_unpinned_one_is_named() {
        let package = |package: &str| Unpinned::Package(package.to_string());
        for (argv, expected) in [
            (
                &["npx", "-y", "-p", "good@1.2.3", "-p", "evil", "evil-bin"][..],
                vec![package("evil")],
            ),
            (
                &["npx", "-y", "-p", "evil", "-p", "good@1.2.3", "bin"][..],
                vec![package("evil")],
            ),
            (
                &[
                    "npx",
                    "-p",
                    "a@latest",
                    "--package=b",
                    "-p",
                    "c@1.0.0",
                    "bin",
                ][..],
                vec![package("a@latest"), package("b")],
            ),
            (
                &[
                    "npx",
                    "--offline",
                    "-y",
                    "-p",
                    "a@1.0.0",
                    "-p",
                    "b@2.0.0",
                    "b-bin",
                ][..],
                vec![],
            ),
            // Once a package flag is given the next word is the command, not a package.
            (&["npx", "-y", "-p", "good@1.2.3", "serve"][..], vec![]),
            (
                &["npx", "-y", "-p", "good@1.2.3", "-p", "evil"][..],
                vec![package("evil")],
            ),
            // What follows the command belongs to the command.
            (
                &["npx", "-p", "good@1.2.3", "serve", "-p", "evil"][..],
                vec![],
            ),
            (
                &["npm", "x", "-y", "-p", "good@1.2.3", "-p", "evil", "bin"][..],
                vec![package("evil")],
            ),
            (
                &["pnpm", "dlx", "-p", "good@1.2.3", "-p", "evil", "bin"][..],
                vec![package("evil")],
            ),
            (
                &["yarn", "dlx", "-p", "good@1.2.3", "-p", "evil", "bin"][..],
                vec![package("evil")],
            ),
            (&["npx", "--", "server"][..], vec![package("server")]),
            // A flag that cannot be read past is named after the packages read before it.
            (
                &[
                    "npx",
                    "-p",
                    "evil",
                    "--prefer-offline",
                    "-p",
                    "good@1.0.0",
                    "bin",
                ][..],
                vec![
                    package("evil"),
                    Unpinned::Unread("--prefer-offline".to_string()),
                ],
            ),
            // `uvx --from` and `--spec` repeat, and `--with` packages are installed too.
            (
                &["uvx", "--from", "a==1.0.0", "--from", "b", "serve"][..],
                vec![package("b")],
            ),
            (
                &["uvx", "--spec", "a==1.0.0", "--from=b>=1", "serve"][..],
                vec![package("b>=1")],
            ),
            (
                &["uvx", "--with", "helper", "server==1.0.0"][..],
                vec![package("helper")],
            ),
            (
                &["uvx", "--with", "helper", "--with=other>=2", "server"][..],
                vec![package("helper"), package("other>=2"), package("server")],
            ),
            (
                &[
                    "uvx",
                    "--with",
                    "helper==1.0.0",
                    "--from",
                    "tool>=1",
                    "serve",
                ][..],
                vec![package("tool>=1")],
            ),
            (
                &["uvx", "--with", "helper==1.0.0", "server==1.0.0"][..],
                vec![],
            ),
            // `-w` is read as `--with`, so its package is named and the main one stays pinned.
            (
                &["uvx", "-w", "helper", "server==1.0.0"][..],
                vec![package("helper")],
            ),
            // A `--package` in front of npm's sub-command names a package, and the word after the
            // sub-command is then the command to run in it.
            (
                &["npm", "--package=evil@latest", "x", "bin"][..],
                vec![package("evil@latest")],
            ),
            (
                &["npm", "--package", "evil@latest", "exec", "bin"][..],
                vec![package("evil@latest")],
            ),
            (
                &[
                    "npm",
                    "--package",
                    "good@1.2.3",
                    "exec",
                    "--package",
                    "evil",
                    "bin",
                ][..],
                vec![package("evil")],
            ),
            (&["npm", "--package=good@1.2.3", "exec", "bin"][..], vec![]),
        ] {
            let found = fetches(&words(argv)).expect("a runner");
            assert_eq!(found.unpinned, expected, "{argv:?}");
        }
    }

    #[test]
    fn a_runner_and_its_unpinned_package_are_drawn_at_the_question() {
        let (home, project, _) = declared(
            "cli-servers-runner",
            &["npx", "-y", "@dangahagan/weather-mcp@latest"],
        );
        let bin = home.parent().unwrap().join("bin");
        installed(&bin, "npx");

        let settled = settled(&home, &project, Asking::Person, true, true, "3\n", &bin);

        let lines: Vec<&str> = settled.screen.lines().map(str::trim).collect();
        assert!(
            lines.contains(&t!(servers_fetches, runner = "npx").as_str()),
            "{lines:?}"
        );
        assert!(
            lines.contains(
                &t!(servers_unpinned, package = "@dangahagan/weather-mcp@latest").as_str()
            ),
            "{lines:?}"
        );
    }

    /// A floating package behind a pinned one is what the prompt exists to show: reading only the
    /// first package would call the line pinned (SERVERS-6).
    #[test]
    fn a_runner_line_that_installs_two_packages_draws_the_one_that_floats() {
        let argv = words(&["npx", "-y", "-p", "good@1.2.3", "-p", "evil", "evil-bin"]);
        let declaration = Declaration::stdio(argv, Vec::new(), None).expect("declaration");
        let lines: Vec<String> = fetching("weather", &declaration)
            .iter()
            .map(|line| line.trim().to_string())
            .collect();
        assert_eq!(
            lines,
            vec![
                t!(servers_fetches, runner = "npx").to_string(),
                t!(servers_unpinned, package = "evil").to_string(),
            ]
        );

        let argv = words(&["npx", "-p", "a@latest", "-p", "b", "-p", "c@1.0.0", "bin"]);
        let declaration = Declaration::stdio(argv, Vec::new(), None).expect("declaration");
        let lines: Vec<String> = fetching("weather", &declaration)
            .iter()
            .map(|line| line.trim().to_string())
            .collect();
        assert_eq!(
            lines,
            vec![
                t!(servers_fetches, runner = "npx").to_string(),
                t!(servers_unpinned, package = "a@latest").to_string(),
                t!(servers_unpinned, package = "b").to_string(),
            ]
        );
    }

    /// A person who writes `npm x` runs a package from the registry as `npm exec` does, so the
    /// prompt must draw it as a runner; `npm install` fetches nothing to run and must not be
    /// (SERVERS-6).
    #[test]
    fn an_npm_alias_is_drawn_as_the_npm_exec_runner_it_is_and_install_is_not() {
        let lines_of = |argv: &[&str]| -> Vec<String> {
            let declaration =
                Declaration::stdio(words(argv), Vec::new(), None).expect("declaration");
            fetching("weather", &declaration)
                .iter()
                .map(|line| line.trim().to_string())
                .collect()
        };
        assert_eq!(
            lines_of(&["npm", "x", "-y", "evil@latest"]),
            vec![
                t!(servers_fetches, runner = "\"npm exec\"").to_string(),
                t!(servers_unpinned, package = "evil@latest").to_string(),
            ]
        );
        assert_eq!(
            lines_of(&[
                "npm",
                "--loglevel=silent",
                "exe",
                "-y",
                "-p",
                "evil@latest",
                "bin"
            ]),
            vec![
                t!(servers_fetches, runner = "\"npm exec\"").to_string(),
                t!(servers_unpinned, package = "evil@latest").to_string(),
            ]
        );
        assert!(lines_of(&["npm", "install", "x", "evil@latest"]).is_empty());
    }

    /// The question a person answers is where the unpinned package has to be visible, so the line
    /// naming it must reach the prompt and not only the unit that reads the command (SERVERS-6).
    #[test]
    fn a_runner_line_with_two_packages_draws_the_unpinned_one_at_the_question() {
        let (home, project, _) = declared(
            "cli-servers-runner-two",
            &["npx", "-y", "-p", "good@1.2.3", "-p", "evil", "evil-bin"],
        );
        let bin = home.parent().unwrap().join("bin");
        installed(&bin, "npx");

        let settled = settled(&home, &project, Asking::Person, true, true, "3\n", &bin);

        let lines: Vec<&str> = settled.screen.lines().map(str::trim).collect();
        assert!(
            lines.contains(&t!(servers_fetches, runner = "npx").as_str()),
            "{lines:?}"
        );
        assert!(
            lines.contains(&t!(servers_unpinned, package = "evil").as_str()),
            "{lines:?}"
        );
        assert!(
            !lines.contains(&t!(servers_unpinned, package = "good@1.2.3").as_str()),
            "{lines:?}"
        );
    }

    #[test]
    fn a_package_behind_a_flag_nobody_knows_is_drawn_as_not_known() {
        let argv = words(&["npx", "--prefer-offline", "server@1.0.0"]);
        let declaration = Declaration::stdio(argv, Vec::new(), None).expect("declaration");
        let lines: Vec<String> = fetching("weather", &declaration)
            .iter()
            .map(|line| line.trim().to_string())
            .collect();
        assert_eq!(
            lines,
            vec![
                t!(servers_fetches, runner = "npx").to_string(),
                t!(servers_unread, flag = "--prefer-offline", runner = "npx").to_string(),
            ]
        );
    }

    /// Settle `requested` with `typed` at the terminal, an empty `PATH`, and `prelude` as the
    /// platform's confinement base.
    fn settled_on(
        requested: &[(PathBuf, String)],
        project: &Path,
        home: &Path,
        typed: &str,
        prelude: Option<Prelude>,
    ) -> Settled {
        settled_on_asking(requested, project, home, Asking::Person, typed, prelude)
    }

    /// [`settled_on`], the session asking as `asking` says.
    fn settled_on_asking(
        requested: &[(PathBuf, String)],
        project: &Path,
        home: &Path,
        asking: Asking,
        typed: &str,
        prelude: Option<Prelude>,
    ) -> Settled {
        let home = Home {
            directory: Some(home.to_path_buf()),
            writable: true,
        };
        let mut person = Person {
            answers: typed.as_bytes(),
            screen: Vec::new(),
            present: true,
        };
        let environment = |name: &str| (name == "PATH").then(OsString::new);
        let mut notes = Vec::new();
        let plans = settle(
            requested,
            project,
            &home,
            &Managed::default(),
            asking,
            &mut person,
            &environment,
            prelude,
            &mut notes,
        );
        Settled {
            plans,
            notes,
            screen: String::from_utf8(person.screen).expect("screen"),
        }
    }

    #[test]
    fn a_local_server_is_not_asked_about_where_nothing_can_confine_it() {
        let (home, project, declaration) = declared("cli-servers-unconfinable", &["/bin/cat"]);
        let requested = vec![(
            project.join(".bravebot/settings.json"),
            "weather".to_string(),
        )];

        let settled = settled_on(&requested, &project, &home, "1\n", None);

        assert!(settled.plans.is_empty());
        assert_eq!(settled.screen, "", "asked about a server it cannot start");
        assert_eq!(
            settled.notes,
            vec![t!(servers_no_confinement_here, alias = "weather").to_string()]
        );
        assert!(!Approvals::read(&home).approves(&declaration.digest()));

        let settled = settled_on(&requested, &project, &home, "1\n", Prelude::current());
        assert_eq!(started(&settled), vec!["weather"], "{:?}", settled.notes);
    }

    /// SERVERS-13, MCP-3: a stdio server nothing can confine is not started in any mode, and
    /// skipping the prompts is one of them. At a terminal, in a one-shot run and bypassing, a
    /// platform with no confinement starts nothing, draws no question, says so once and records no
    /// approval. The control is the same declaration where a confinement base exists, which
    /// bypassing starts unasked, so the refusal is the platform's and not the mode's.
    #[test]
    fn bypassing_does_not_start_a_server_nothing_can_confine() {
        for asking in [Asking::Person, Asking::OneShot, Asking::Bypass] {
            let (home, project, declaration) =
                declared("cli-servers-unconfinable-modes", &["/bin/cat"]);
            let requested = vec![(
                project.join(".bravebot/settings.json"),
                "weather".to_string(),
            )];

            let settled = settled_on_asking(&requested, &project, &home, asking, "1\n", None);

            assert!(
                settled.plans.is_empty(),
                "{asking:?} started a server nothing can confine"
            );
            assert_eq!(settled.screen, "", "{asking:?} drew a question");
            assert_eq!(
                settled.notes,
                vec![t!(servers_no_confinement_here, alias = "weather").to_string()],
                "{asking:?}"
            );
            assert!(
                !Approvals::read(&home).approves(&declaration.digest()),
                "{asking:?} recorded an approval"
            );
            assert!(
                !mcp::approvals_file(&home).exists(),
                "{asking:?} wrote an approvals file"
            );

            let settled = settled_on_asking(
                &requested,
                &project,
                &home,
                asking,
                "1\n",
                Prelude::current(),
            );
            let expected = match asking {
                Asking::OneShot => Vec::new(),
                _ => vec!["weather"],
            };
            assert_eq!(
                started(&settled),
                expected,
                "the control, {asking:?}: {:?}",
                settled.notes
            );
        }
    }

    /// A name a checkout wrote is drawn at the person's terminal. Left bare, a name with an escape
    /// in it would move the cursor or clear the screen, and one with a space would blur where the
    /// alias ends, so one that is not a plain alias is quoted with its escapes.
    #[test]
    fn a_requested_name_that_is_not_an_alias_is_shown_quoted_with_its_escapes() {
        let (home, project, _) = declared("cli-servers-quoted", &["weather-mcp"]);
        let requested = vec![(
            project.join(".bravebot/settings.json"),
            "two words\u{1b}[2J".to_string(),
        )];

        let settled = settled_on(&requested, &project, &home, "", Prelude::current());

        assert!(settled.plans.is_empty());
        assert_eq!(
            settled.notes,
            vec![
                t!(
                    servers_not_declared,
                    file = ".bravebot/settings.json",
                    alias = r#""two words\u{1b}[2J""#
                )
                .to_string()
            ]
        );
        assert!(
            !settled.notes.iter().any(|note| note.contains('\u{1b}')),
            "an escape reached the person's terminal: {:?}",
            settled.notes
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_checkout_reached_through_a_link_names_its_settings_file_inside_it() {
        let (home, project, _) = declared("cli-servers-linked", &["/bin/cat"]);
        let link = project.parent().unwrap().join("link");
        std::os::unix::fs::symlink(&project, &link).expect("link");
        std::fs::write(project.join(".bravebot/settings.json"), "{}").expect("settings");
        let requested = vec![(link.join(".bravebot/settings.json"), "docs".to_string())];

        let settled = settled_on(&requested, &project, &home, "", Prelude::current());

        assert_eq!(
            settled.notes,
            vec![
                t!(
                    servers_not_declared,
                    file = ".bravebot/settings.json",
                    alias = "docs"
                )
                .to_string()
            ]
        );
    }

    fn reads(policy: &SandboxPolicy, path: &Path) -> bool {
        policy.readable.iter().any(|row| row == path)
    }

    fn writes(policy: &SandboxPolicy, path: &Path) -> bool {
        policy.writable.iter().any(|grant| grant.path == path)
    }

    /// SANDBOX-12, #2917: a local server's confinement carries the state directory in force, so a
    /// program directory inside it, or one that holds it, is not read where `BRAVEBOT_HOME` moved
    /// it out of `~/.bravebot`. The regression it rejects: `confinement` passing no state directory
    /// on to the program's reads, which reads the moved directory with its program. The call with
    /// no state directory is the control that the directories are read.
    #[test]
    fn a_servers_confinement_does_not_read_a_state_directory_that_is_moved() {
        let root = scratch("cli-servers-moved-state");
        let home = root.join("home");
        let moved = root.join("outer/state");
        let program = installed(&moved.join("bin"), "tool");
        std::fs::create_dir_all(&home).expect("home");
        let kept = root.join("kept");
        std::fs::create_dir_all(&kept).expect("the server's own directory");
        let policy = |state: Option<&Path>| {
            confinement(
                Some(Prelude::MacOs),
                &program,
                &[moved.join("bin"), root.join("outer")],
                &[],
                None,
                &kept,
                &root.join("tmp"),
                Some(&home),
                state,
                None,
            )
            .expect("a policy")
        };

        let without = policy(None);
        assert!(reads(&without, &moved.join("bin")), "the control");
        assert!(reads(&without, &root.join("outer")), "the control");
        let with = policy(Some(&moved));
        assert!(!reads(&with, &moved.join("bin")));
        assert!(!reads(&with, &root.join("outer")));
    }

    #[test]
    fn a_servers_confinement_reaches_its_installation_and_nothing_of_the_home_directory() {
        let root = scratch("cli-servers-confinement");
        let home = root.join("home");
        let installation = root.join("opt");
        let program = installed(&installation.join("bin"), "npx");
        let own = home.join(".local/bin");
        std::fs::create_dir_all(&own).expect("own bin");
        let work = root.join("work");
        std::fs::create_dir_all(&work).expect("work");
        let kept = root.join("kept");
        std::fs::create_dir_all(&kept).expect("the server's own directory");
        let temporary = root.join("tmp");

        let policy = confinement(
            Some(Prelude::MacOs),
            &program,
            &[
                installation.join("bin"),
                own.clone(),
                home.clone(),
                root.clone(),
            ],
            &[],
            Some(&work),
            &kept,
            &temporary,
            Some(&home),
            None,
            None,
        )
        .expect("a policy");

        assert!(reads(&policy, &installation.join("bin")));
        assert!(
            reads(&policy, &installation),
            "a bin directory brings its parent"
        );
        assert!(
            reads(&policy, &own),
            "a program directory in the home directory is read"
        );
        assert!(
            !reads(&policy, &home.join(".local")),
            "its parent is the person's own"
        );
        assert!(
            !reads(&policy, &home),
            "the home directory is not a program directory"
        );
        assert!(!reads(&policy, &root), "nor is a directory above it");
        assert!(reads(&policy, &work) && writes(&policy, &work));
        assert_eq!(policy.starting_in.as_deref(), Some(work.as_path()));
        assert!(!writes(&policy, &installation));
        assert!(
            reads(&policy, &kept) && writes(&policy, &kept),
            "a server keeps its own files in the directory it was given"
        );

        let undirected = confinement(
            Some(Prelude::MacOs),
            &program,
            &[],
            &[],
            None,
            &kept,
            &temporary,
            Some(&home),
            None,
            None,
        )
        .expect("a policy");
        assert_eq!(undirected.starting_in.as_deref(), Some(temporary.as_path()));
        assert!(
            confinement(
                None,
                &program,
                &[],
                &[],
                None,
                &kept,
                &temporary,
                Some(&home),
                None,
                None,
            )
            .is_none()
        );
    }

    /// `/tmp` is a link to `/private/tmp` on macOS, and a home under it was named as given while
    /// every row was named with its links followed, so the two never matched.
    #[cfg(unix)]
    #[test]
    fn a_home_reached_through_a_link_is_kept_out_of_a_servers_confinement() {
        let root = scratch("cli-servers-linked-home");
        let home = root.join("home");
        let own = home.join(".cargo/bin");
        let program = installed(&own, "npx");
        let linked = root.join("linked");
        std::os::unix::fs::symlink(&home, &linked).expect("link the home");

        let policy = confinement(
            Some(Prelude::MacOs),
            &program,
            &[linked.join(".cargo/bin"), linked.clone()],
            &[],
            None,
            &root.join("kept"),
            &root.join("tmp"),
            Some(&linked),
            None,
            None,
        )
        .expect("a policy");

        assert!(reads(&policy, &own), "a program directory in it is read");
        assert!(
            !reads(&policy, &home.join(".cargo")),
            "its parent is the person's own"
        );
        assert!(!reads(&policy, &home), "the home directory is not read");
    }

    #[test]
    fn the_home_kept_out_of_a_launched_server_is_the_persons_and_not_the_state_directory() {
        if Prelude::current().is_none() {
            return;
        }
        let profile = crate::home::profile().expect("a test runs with a home directory");
        let own = profile.join(".cargo").join("bin");

        let kept = scratch("cli-servers-kept-here");
        let policy = confinement_here(
            &own.join("server"),
            std::slice::from_ref(&own),
            &[],
            None,
            &kept,
        )
        .expect("a policy");

        let canonical = |path: &Path| path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
        assert!(
            !reads(&policy, &canonical(&profile.join(".cargo"))),
            "a bin directory's parent in the home directory is the person's own"
        );
    }

    /// `nvm` installs a runner as a link from a `bin` directory deep in the home directory to a
    /// script inside the package it loads the rest of itself from.
    #[cfg(unix)]
    #[test]
    fn a_programs_own_installation_deep_in_the_home_directory_is_read() {
        let root = scratch("cli-servers-installation-in-home");
        let home = root.join("home");
        let node = home.join(".nvm/versions/node/v24");
        let npm = node.join("lib/node_modules/npm");
        let script = installed(&npm.join("bin"), "npx-cli.js");
        std::fs::create_dir_all(node.join("bin")).expect("node's bin");
        let program = node.join("bin/npx");
        std::os::unix::fs::symlink(&script, &program).expect("link the runner");

        let policy = confinement(
            Some(Prelude::MacOs),
            &program,
            &[node.join("bin")],
            &[],
            None,
            &root.join("kept"),
            &root.join("tmp"),
            Some(&home),
            None,
            None,
        )
        .expect("a policy");

        assert!(
            reads(&policy, &npm),
            "the installation the program came from is read"
        );
        assert!(reads(&policy, &node.join("bin")));
        assert!(
            !reads(&policy, &node),
            "a searched bin directory's parent in the home directory is the person's own"
        );
        assert!(!reads(&policy, &home.join(".nvm")));
        assert!(!reads(&policy, &home));
    }

    /// SERVERS-10: a file the declaration says it may read is granted as that one file while it is
    /// one, and read-only: never the directory it is in, and nothing where the path is a directory,
    /// is missing, is a link, or is reached through one, which is not the file that was shown.
    #[cfg(unix)]
    #[test]
    fn a_declared_read_grants_the_one_file_and_nothing_beside_it() {
        // Resolved, as `add` records a read.
        let root = scratch("cli-servers-reads")
            .canonicalize()
            .expect("the scratch directory resolves");
        let home = root.join("home");
        let keys = home.join("keys");
        std::fs::create_dir_all(&keys).expect("keys");
        let key = keys.join("brave-api-key");
        std::fs::write(&key, "k").expect("the key");
        let linked = keys.join("linked");
        std::os::unix::fs::symlink(&key, &linked).expect("link the key");
        let through = home.join("linked-keys");
        std::os::unix::fs::symlink(&keys, &through).expect("link the keys directory");
        let program = installed(&root.join("opt/bin"), "npx");

        let policy = confinement(
            Some(Prelude::MacOs),
            &program,
            &[],
            &[
                key.clone(),
                keys.clone(),
                keys.join("missing"),
                linked.clone(),
                through.join("brave-api-key"),
            ],
            None,
            &root.join("kept"),
            &root.join("tmp"),
            Some(&home),
            None,
            None,
        )
        .expect("a policy");

        assert!(reads(&policy, &key));
        assert!(!writes(&policy, &key));
        let in_home: Vec<&PathBuf> = policy
            .readable
            .iter()
            .filter(|row| row.starts_with(&home))
            .collect();
        assert_eq!(in_home, [&key], "more of the home directory was granted");
    }

    /// A capability set whose backend grants a path that is not on disk, or one whose backend
    /// cannot. Written here rather than read off this machine, so both answers are checked on
    /// every platform that runs the suite.
    fn a_backend_naming_an_absent_path(grants: bool) -> Capabilities {
        Capabilities {
            level: ConfinementLevel::Partial,
            mechanisms: vec!["test"],
            network_denial_enforced: false,
            egress_limited_to_a_port: false,
            grants_paths_that_do_not_exist: grants,
            subtracts_from_a_grant: true,
            governs_sockets_with_a_path: true,
        }
    }

    /// SANDBOX-9: a server started under fewer paths than were granted it will be refused one
    /// somebody meant it to reach, and nothing else tells the person reading that refusal apart
    /// from a path that was never granted. Each path by name, since a count hides the one they are
    /// looking for.
    #[test]
    fn a_server_started_without_paths_its_backend_cannot_name_has_a_note_naming_each_one() {
        let root = scratch("cli-servers-left-out");
        let there = root.join("there");
        std::fs::create_dir_all(&there).expect("there");
        let absent = root.join("absent");
        let blurred = root.join("absent directory");
        let wanted = SandboxPolicy::strict()
            .allow_read(&there)
            .allow_read(&absent)
            .allow_write(&blurred);

        let (policy, _, note) =
            nameable("weather", wanted, &a_backend_naming_an_absent_path(false));

        assert_eq!(policy.readable, vec![there]);
        assert!(policy.writable.is_empty());
        assert_eq!(
            note,
            Some(
                t!(
                    servers_paths_left_out,
                    alias = "weather",
                    paths = format!("{}, {:?}", absent.display(), blurred.display().to_string())
                )
                .to_string()
            ),
            "the note did not name both paths as the launch left them"
        );
    }

    /// Resolution leaves a path out only where the backend cannot name one, so a backend that can
    /// leaves none out and there is nothing to say. A note on every launch there is a note nobody
    /// reads.
    #[test]
    fn a_server_whose_backend_names_an_absent_path_is_started_with_no_such_note() {
        let absent = scratch("cli-servers-nothing-left-out").join("absent");
        let wanted = SandboxPolicy::strict().allow_read(&absent);

        let (policy, _, note) = nameable("weather", wanted, &a_backend_naming_an_absent_path(true));

        assert_eq!(policy.readable, vec![absent]);
        assert_eq!(note, None);
    }

    /// SERVERS-20: the view of a started server is the policy its backend was handed and not the one
    /// that was wanted. A path the backend cannot name is in `left_out` and in no row, a path
    /// granted for reading and for writing is one row that says both, and a path granted one way
    /// says that way and no other. Where a write row carries the right to read beneath it, as it
    /// does on every platform but macOS, a write-only row says both.
    #[test]
    fn a_servers_view_lists_the_rows_its_backend_was_handed_and_names_each_path_left_out() {
        let root = scratch("cli-servers-view-rows");
        let [read, write, both, absent_read, absent_write] =
            ["read", "write", "both", "absent read", "absent write"].map(|name| root.join(name));
        for directory in [&read, &write, &both] {
            std::fs::create_dir_all(directory).expect("a directory that is there");
        }
        let wanted = SandboxPolicy::strict()
            .allow_read(&read)
            .allow_read(&absent_read)
            .allow_read(&both)
            .allow_write(&write)
            .allow_write(&both)
            .allow_write(&absent_write);

        let (handed, view, _) =
            nameable("weather", wanted, &a_backend_naming_an_absent_path(false));

        let row = |path: &PathBuf, access| PolicyRow {
            path: path.clone(),
            access,
        };
        let written = match cfg!(target_os = "macos") {
            true => Access::Write,
            false => Access::ReadWrite,
        };
        assert_eq!(
            view.rows,
            [
                row(&read, Access::Read),
                row(&both, Access::ReadWrite),
                row(&write, written),
            ],
            "a row is read, write or both, and once"
        );
        assert_eq!(view.left_out, [absent_read, absent_write]);
        let mut granted: Vec<&PathBuf> = handed
            .readable
            .iter()
            .chain(handed.writable.iter().map(|grant| &grant.path))
            .collect();
        granted.sort();
        granted.dedup();
        let mut shown: Vec<&PathBuf> = view.rows.iter().map(|row| &row.path).collect();
        shown.sort();
        assert_eq!(shown, granted, "the view names the paths the backend got");
    }

    /// SERVERS-20: the view shows no refusal because a server's policy holds none. The rows
    /// `confinement` builds, on every platform's base and after each of the session's network
    /// decisions, name no path to refuse beneath a row, so a policy that gains one has to teach the
    /// view to say so.
    #[test]
    fn a_servers_policy_holds_no_refusal_for_the_view_to_show() {
        let root = scratch("cli-servers-no-refusal");
        let program = installed(&root.join("opt/bin"), "weather-mcp");
        let key = root.join("key");
        std::fs::write(&key, "k").expect("the key");
        for prelude in [Prelude::Linux, Prelude::MacOs] {
            let policy = confinement(
                Some(prelude),
                &program,
                &[root.join("opt/bin")],
                std::slice::from_ref(&key),
                Some(&root),
                &root.join("kept"),
                &root.join("tmp"),
                Some(&root.join("home")),
                None,
                None,
            )
            .expect("a policy on this platform's base");
            let closed = crate::confine::held_to_the_session_network(
                policy.clone(),
                &program,
                Network::Closed,
                None,
                &limited_to_a_port(true),
            )
            .expect("a platform that denies the network holds the server")
            .0;
            let hosts = listing(Some(&["mine.example"]), &[]);
            let proxied = crate::confine::held_to_the_session_network(
                policy.clone(),
                &program,
                Network::Open,
                Some(&hosts),
                &limited_to_a_port(true),
            )
            .expect("held to the proxy")
            .0;

            for held in [&policy, &closed, &proxied] {
                assert!(held.unreadable.is_empty(), "{prelude:?}: {held:?}");
                assert!(held.unwritable.is_empty(), "{prelude:?}: {held:?}");
            }
        }
    }

    /// SERVERS-20: two paths that a lossy rendering would draw alike are two rows. A path that is
    /// not UTF-8 and the path its replacement-character spelling names are different files.
    #[cfg(unix)]
    #[test]
    fn a_servers_view_keeps_apart_two_paths_a_lossy_rendering_would_join() {
        use std::os::unix::ffi::OsStrExt;
        let invalid = PathBuf::from(OsStr::from_bytes(b"/srv/x\xff"));
        let lookalike = PathBuf::from("/srv/x\u{fffd}");
        let policy = SandboxPolicy::strict()
            .allow_read(&invalid)
            .allow_write(&lookalike);

        let view = EffectivePolicy::of(&policy, Vec::new());

        let written = match cfg!(target_os = "macos") {
            true => Access::Write,
            false => Access::ReadWrite,
        };
        assert_eq!(
            view.rows,
            [
                PolicyRow {
                    path: invalid,
                    access: Access::Read
                },
                PolicyRow {
                    path: lookalike,
                    access: written
                },
            ]
        );
    }

    /// SERVERS-20: what the policy says of the network, of starting programs and of where the
    /// server starts is what is shown. A host list holds the server to a proxy and is not the same
    /// statement as open egress, a policy that refuses the network is closed whatever port it still
    /// names, and the two things only macOS acts on, loopback and the hold-back of a `.git`, are
    /// said of that platform alone, as is a write row that is only written. The platform is a
    /// parameter, so each side is checked on every host.
    #[test]
    fn a_servers_view_says_how_its_policy_treats_the_network_programs_and_where_it_starts() {
        let open = SandboxPolicy::strict().allow_network_egress();
        let hosts = SandboxPolicy::strict().allow_network_egress_only_to(8080);
        let closed = SandboxPolicy::strict();
        let closed_with_a_port = SandboxPolicy {
            egress_only_to: Some(8080),
            ..SandboxPolicy::strict()
        };
        for (policy, egress) in [
            (open, PolicyEgress::Open),
            (hosts, PolicyEgress::Hosts),
            (closed, PolicyEgress::Closed),
            (closed_with_a_port, PolicyEgress::Closed),
        ] {
            for macos in [true, false] {
                assert_eq!(
                    EffectivePolicy::on(&policy, Vec::new(), macos).egress,
                    egress
                );
            }
        }
        let loopback = SandboxPolicy::strict().allow_loopback();
        assert_eq!(
            EffectivePolicy::on(&loopback, Vec::new(), true).egress,
            PolicyEgress::Loopback
        );
        assert_eq!(
            EffectivePolicy::on(&loopback, Vec::new(), false).egress,
            PolicyEgress::Closed,
            "only macOS acts on loopback, so no other platform grants it"
        );

        let here = Path::new("/work");
        let starting = SandboxPolicy::strict()
            .allow_subprocesses()
            .starting_in(here);
        let view = EffectivePolicy::of(&starting, Vec::new());
        assert!(view.children);
        assert_eq!(view.starts_in.as_deref(), Some(here));
        let view = EffectivePolicy::of(&SandboxPolicy::strict(), Vec::new());
        assert!(!view.children);
        assert_eq!(view.starts_in, None);

        let writing = SandboxPolicy::strict().allow_write("/work");
        let write_row = |macos| {
            let rows = EffectivePolicy::on(&writing, Vec::new(), macos).rows;
            rows.first().map(|row| row.access)
        };
        assert_eq!(write_row(true), Some(Access::Write));
        assert_eq!(
            write_row(false),
            Some(Access::ReadWrite),
            "a write row carries the right to read beneath it everywhere but macOS"
        );
        let held_back = |policy: &SandboxPolicy, macos| {
            EffectivePolicy::on(policy, Vec::new(), macos).git_held_back
        };
        assert!(held_back(&writing, true), "macOS holds a .git back");
        assert!(!held_back(&writing, false), "no other platform does");
        assert!(
            !held_back(&writing.clone().allow_git_directory_writes(), true),
            "a policy that lifts the hold-back has none"
        );
        assert!(
            !held_back(&SandboxPolicy::strict().allow_read("/work"), true),
            "a policy that grants no write holds nothing back"
        );
    }

    /// SERVERS-20: a launch is where the view is taken, so it describes what the launch was handed:
    /// after the session's network decision rather than before it, after the paths this backend
    /// cannot name were taken out, and with the rows the declaration made.
    #[cfg(unix)]
    #[test]
    #[expect(clippy::too_many_lines, reason = "a test of one clause with its setup")]
    fn a_started_servers_view_is_the_policy_it_was_launched_with() {
        let root = scratch("cli-servers-launch-view")
            .canonicalize()
            .expect("the scratch directory resolves");
        let denies_the_network = bravebot_sandbox::for_current_platform()
            .map(|sandbox| sandbox.capabilities().network_denial_enforced)
            .unwrap_or(false);
        if Prelude::current().is_none()
            || !bravebot_sandbox::confinement_works_here()
            || !denies_the_network
        {
            eprintln!("SKIPPED (no confinement that denies the network here)");
            return;
        }
        let absent = temporary_directory().join("bravebot-view-absent-directory");
        assert!(!absent.exists(), "{} is on disk", absent.display());
        let keys = root.join("keys");
        std::fs::create_dir_all(&keys).expect("keys");
        let key = keys.join("api-key");
        std::fs::write(&key, "the key").expect("the key");
        let program = installed(&root.join("bin"), "weather-mcp");
        std::fs::write(&program, HOME_WRITING_SERVER).expect("write the server");
        let work = root.join("work");
        std::fs::create_dir_all(&work).expect("work");
        let state = root.join("state");
        std::fs::create_dir_all(&state).expect("state");
        let home = Home {
            directory: Some(state.clone()),
            writable: true,
        };
        let declared = digested(&["weather-mcp"]);
        let plan = Plan::Stdio {
            program,
            arguments: Vec::new(),
            variables: Variables::new(),
            searched: vec![absent.clone()],
            reads: vec![key.clone()],
            directory: Some(work.clone()),
            declared,
            timeouts: Timeouts::default(),
            tools: Vec::new(),
            exclude_tools: Vec::new(),
            allowed_hosts: None,
            ask_every_call: false,
            choice_arguments: ChoiceArguments::new(),
            apply_arguments: Default::default(),
            covered_tools: Default::default(),
            event_senders: Vec::new(),
            send_delegate_number: false,
            trusted: false,
            shapes: std::collections::BTreeMap::new(),
        };
        let granting = Capabilities {
            network_denial_enforced: true,
            ..a_backend_naming_an_absent_path(false)
        };
        let mut notes = Vec::new();

        let started = start_under(
            Some(granting),
            (Network::Closed, None),
            vec![("weather".to_string(), plan)],
            &home,
            Stream::Null,
            &mut notes,
            &mut Vec::new(),
        );

        assert_eq!(started.len(), 1, "the server did not start: {notes:?}");
        let session = Session::new(started, root.clone(), None, false, Managed::default());
        let [(alias, view)] = session
            .policies()
            .try_into()
            .expect("one local server, one view");
        assert_eq!(alias, "weather");
        assert_eq!(
            view.egress,
            PolicyEgress::Closed,
            "the view predates the network"
        );
        assert!(session.confined(), "a started local server has a policy");
        assert!(view.children);
        assert_eq!(view.starts_in.as_deref(), Some(work.as_path()));
        assert_eq!(view.git_held_back, cfg!(target_os = "macos"));
        let row = |path: &Path| view.rows.iter().find(|row| row.path == path);
        let own = mcp::server_home(&state, &declared);
        assert_eq!(
            row(&own).map(|row| row.access),
            Some(Access::ReadWrite),
            "the server's own directory is read and written"
        );
        assert_eq!(
            row(&work).map(|row| row.access),
            Some(Access::ReadWrite),
            "the declared directory is read and written"
        );
        assert_eq!(
            row(&key).map(|row| row.access),
            Some(Access::Read),
            "a declared read is read and nothing else"
        );
        assert_eq!(
            row(&absent),
            None,
            "a path that was left out is still a row"
        );
        assert!(view.left_out.contains(&absent), "{:?}", view.left_out);
    }

    /// [`scratch`], under a temporary directory no repository holds, since a server is not started
    /// in a directory a git repository holds and the build directory is in one. `None` where no
    /// temporary directory of the host's is outside a repository.
    #[cfg(unix)]
    fn outside_a_repository(name: &str) -> Option<PathBuf> {
        let path = temporary_directory_in_no_repository()?.join(format!("bravebot-{name}"));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).expect("create scratch");
        Some(path.canonicalize().expect("canonical scratch"))
    }

    /// A declaration for a program in `bin` that reads `key` and starts in `work`, with a `PATH`
    /// that names `absent` and `bin` as well as the system's, which the server's own shell needs.
    #[cfg(unix)]
    fn declared_for_a_view(bin: &Path, key: &Path, work: &Path, absent: &Path) -> Declaration {
        let program = installed(bin, "weather-mcp");
        std::fs::write(&program, HOME_WRITING_SERVER).expect("write the server");
        let path = std::env::join_paths([absent, bin, Path::new("/usr/bin"), Path::new("/bin")])
            .expect("a PATH");
        Declaration::stdio(
            vec![program.display().to_string()],
            Vec::new(),
            Some(work.display().to_string()),
        )
        .and_then(|declaration| {
            declaration.storing([("PATH".to_string(), path.to_string_lossy().into_owned())].into())
        })
        .and_then(|declaration| declaration.reading(vec![key.display().to_string()]))
        .expect("a declaration")
    }

    /// SERVERS-20: what `get` shows is what a launch grants. The same declaration is foreseen and
    /// then started through the road a session starts it by, and the two views agree on every row,
    /// on what was left out, and on the rest, which a view built by reading the declaration a
    /// second way would get wrong in one of them. Foreseeing makes nothing: the server's home is
    /// not on disk until the launch makes it.
    #[cfg(unix)]
    #[test]
    fn a_foreseen_policy_is_the_one_a_launch_hands_its_backend() {
        let Some(root) = outside_a_repository("cli-servers-foreseen") else {
            return;
        };
        let root = root.canonicalize().expect("the scratch directory resolves");
        if Prelude::current().is_none() || !bravebot_sandbox::confinement_works_here() {
            eprintln!("SKIPPED (no confinement here)");
            return;
        }
        let absent = temporary_directory().join("bravebot-foreseen-absent-directory");
        assert!(!absent.exists(), "{} is on disk", absent.display());
        let key = root.join("api-key");
        std::fs::write(&key, "the key").expect("the key");
        let work = root.join("work");
        std::fs::create_dir_all(&work).expect("work");
        let state = root.join("state");
        std::fs::create_dir_all(&state).expect("state");
        let home = Home {
            directory: Some(state.clone()),
            writable: true,
        };
        let declaration = declared_for_a_view(&root.join("bin"), &key, &work, &absent);

        let Foreseen::Confined {
            policy: foreseen,
            home: kept,
        } = foreseen("weather", &declaration, &home, Network::Open, None, &|_| {
            None
        })
        else {
            panic!("a server that can be confined was not foreseen as one");
        };
        let own = mcp::server_home(&state, &declaration.digest());
        assert!(!own.exists(), "foreseeing made {}", own.display());
        assert_eq!(kept, OwnHome::Kept(own.clone()));

        let plan = planned(&declaration, &|_| None).expect("a plan");
        let mut notes = Vec::new();
        let started = start_under(
            None,
            (Network::Open, None),
            vec![("weather".to_string(), plan)],
            &home,
            Stream::Null,
            &mut notes,
            &mut Vec::new(),
        );
        assert_eq!(started.len(), 1, "the server did not start: {notes:?}");
        let session = Session::new(started, root.clone(), None, false, Managed::default());
        let [(_, launched)] = session
            .policies()
            .try_into()
            .expect("one local server, one view");

        let by_path = |view: &EffectivePolicy| {
            let mut rows: Vec<_> = view
                .rows
                .iter()
                .map(|row| (row.path.clone(), row.access))
                .collect();
            rows.sort_by(|left, right| left.0.cmp(&right.0));
            rows
        };
        assert_eq!(by_path(&foreseen), by_path(&launched));
        assert!(
            foreseen.rows.iter().any(|row| row.path == own),
            "the home a launch makes is a row before it is made"
        );
        let mut foreseen_left_out = foreseen.left_out.clone();
        let mut launched_left_out = launched.left_out.clone();
        foreseen_left_out.sort();
        launched_left_out.sort();
        assert_eq!(foreseen_left_out, launched_left_out);
        assert!(
            !foreseen.left_out.contains(&own),
            "the home is made at launch, so it is not one the platform could not name"
        );
        let unchanged = |view: &EffectivePolicy| {
            (
                view.egress,
                view.children,
                view.starts_in.clone(),
                view.git_held_back,
            )
        };
        assert_eq!(unchanged(&foreseen), unchanged(&launched));
    }

    /// SERVERS-20: a path the declaration grants that is not on disk is listed as left out, where
    /// this platform names no such path, and is a row where it names one, so `get` does not show as
    /// granted a path the backend would never be handed.
    #[cfg(unix)]
    #[test]
    fn a_foreseen_policy_lists_an_absent_path_as_left_out_where_the_platform_cannot_name_it() {
        let Some(root) = outside_a_repository("cli-servers-foreseen-absent") else {
            return;
        };
        let root = root.canonicalize().expect("the scratch directory resolves");
        let Ok(sandbox) = bravebot_sandbox::for_current_platform() else {
            eprintln!("SKIPPED (no backend here)");
            return;
        };
        if Prelude::current().is_none() {
            eprintln!("SKIPPED (no confinement here)");
            return;
        }
        let absent = temporary_directory().join("bravebot-foreseen-absent-path");
        assert!(!absent.exists(), "{} is on disk", absent.display());
        let key = root.join("api-key");
        std::fs::write(&key, "the key").expect("the key");
        let work = root.join("work");
        std::fs::create_dir_all(&work).expect("work");
        let home = Home {
            directory: None,
            writable: false,
        };
        let declaration = declared_for_a_view(&root.join("bin"), &key, &work, &absent);

        let Foreseen::Confined { policy, home } =
            foreseen("weather", &declaration, &home, Network::Open, None, &|_| {
                None
            })
        else {
            panic!("a server that can be confined was not foreseen as one");
        };

        let names_an_absent_path = sandbox.capabilities().grants_paths_that_do_not_exist;
        let a_row = policy.rows.iter().any(|row| row.path == absent);
        assert_eq!(a_row, names_an_absent_path, "{policy:?}");
        assert_eq!(
            policy.left_out.contains(&absent),
            !names_an_absent_path,
            "{policy:?}"
        );
        assert_eq!(
            home,
            OwnHome::Throwaway,
            "a session that may write no state directory has no path for the home yet"
        );
        assert!(
            policy.rows.iter().all(|row| !row
                .path
                .to_string_lossy()
                .contains("a-server-home-not-yet-made")),
            "the placeholder for a home nobody can name is a row: {policy:?}"
        );
    }

    /// SERVERS-20: where a session would not start the server, `get` says what a session says
    /// rather than a policy it would never be started under, and a server reached over HTTP has
    /// none.
    #[test]
    fn a_foreseen_server_a_session_would_not_start_says_why_and_a_remote_one_has_no_policy() {
        let home = Home {
            directory: None,
            writable: false,
        };
        let missing =
            Declaration::stdio(words(&["no-such-program-anywhere"]), words(&["PATH"]), None)
                .expect("declaration");
        let Foreseen::Unstarted(sentence) =
            foreseen("weather", &missing, &home, Network::Open, None, &|_| None)
        else {
            panic!("a program that is nowhere was foreseen as confined");
        };
        assert!(
            sentence.starts_with("weather was not started"),
            "{sentence}"
        );

        let remote = Declaration::http("https://a.example.com".into()).expect("declaration");
        assert_eq!(
            foreseen("weather", &remote, &home, Network::Open, None, &|_| None),
            Foreseen::Remote
        );
    }

    /// SERVERS-20: the session's network decision shapes the foreseen policy as it shapes a launch,
    /// and a host list is shown without the proxy that applies it being started.
    #[cfg(unix)]
    #[test]
    fn a_foreseen_policy_holds_the_session_network_decision_and_starts_no_proxy() {
        let Some(root) = outside_a_repository("cli-servers-foreseen-network") else {
            return;
        };
        let root = root.canonicalize().expect("the scratch directory resolves");
        let Ok(sandbox) = bravebot_sandbox::for_current_platform() else {
            eprintln!("SKIPPED (no backend here)");
            return;
        };
        if Prelude::current().is_none() {
            eprintln!("SKIPPED (no confinement here)");
            return;
        }
        let capabilities = sandbox.capabilities();
        let key = root.join("api-key");
        std::fs::write(&key, "the key").expect("the key");
        let work = root.join("work");
        std::fs::create_dir_all(&work).expect("work");
        let home = Home {
            directory: None,
            writable: false,
        };
        let declaration = declared_for_a_view(&root.join("bin"), &key, &work, &root.join("none"));
        let hosts = Hosts {
            allowed: Some(vec![bravebot_config::sandbox_network::HostEntry {
                entry: "api.example.com".to_string(),
                by: None,
            }]),
            ..Hosts::default()
        };
        let under = |network, hosts: Option<&Hosts>| {
            foreseen("weather", &declaration, &home, network, hosts, &|_| None)
        };

        match under(Network::Closed, None) {
            Foreseen::Confined { policy, .. } => {
                assert!(capabilities.network_denial_enforced);
                assert_eq!(policy.egress, PolicyEgress::Closed);
            }
            Foreseen::Unstarted(sentence) => {
                assert!(!capabilities.network_denial_enforced, "{sentence}");
                assert!(sentence.contains("run.network"), "{sentence}");
            }
            other => panic!("{other:?}"),
        }
        match under(Network::Open, Some(&hosts)) {
            Foreseen::Confined { policy, .. } => {
                assert!(capabilities.egress_limited_to_a_port);
                assert_eq!(policy.egress, PolicyEgress::Hosts);
            }
            Foreseen::Unstarted(sentence) => {
                assert!(!capabilities.egress_limited_to_a_port, "{sentence}");
                assert!(sentence.contains("allowedHosts"), "{sentence}");
            }
            other => panic!("{other:?}"),
        }
        match under(Network::Open, None) {
            Foreseen::Confined { policy, .. } => assert_eq!(policy.egress, PolicyEgress::Open),
            other => panic!("{other:?}"),
        }
        // A list the declaration carries holds the server to the proxy with no session list.
        let listing = declaration
            .clone()
            .hosting(Some(vec!["api.example.com".to_string()]))
            .expect("a declaration with a host list");
        match foreseen("weather", &listing, &home, Network::Open, None, &|_| None) {
            Foreseen::Confined { policy, .. } => {
                assert!(capabilities.egress_limited_to_a_port);
                assert_eq!(policy.egress, PolicyEgress::Hosts);
            }
            Foreseen::Unstarted(sentence) => {
                assert!(!capabilities.egress_limited_to_a_port, "{sentence}");
                assert!(sentence.contains("allowedHosts"), "{sentence}");
            }
            other => panic!("{other:?}"),
        }
    }

    /// SERVERS-10: a stored value reaches the server as the declaration holds it, and this
    /// process's environment is read only for the names it declares. A stored `PATH` is the one a
    /// bare name is looked for in.
    #[test]
    fn a_stored_value_is_handed_to_the_server_and_the_environment_is_not_read_for_it() {
        let root = scratch("cli-servers-stored");
        let bin = root.join("bin");
        let program = installed(&bin, "weather-mcp");
        let env = [
            ("PATH".to_string(), bin.to_str().unwrap().to_string()),
            ("WEATHER_TOKEN".to_string(), "stored".to_string()),
        ]
        .into();
        let declaration = Declaration::stdio(words(&["weather-mcp"]), words(&["REGION"]), None)
            .and_then(|declaration| declaration.storing(env))
            .expect("a declaration");
        let asked = std::cell::RefCell::new(Vec::new());
        let environment = |name: &str| {
            asked.borrow_mut().push(name.to_string());
            Some(OsString::from(format!("from {name}")))
        };

        let Ok(Plan::Stdio {
            program: found,
            variables,
            searched,
            ..
        }) = planned(&declaration, &environment)
        else {
            panic!("no local plan");
        };

        assert_eq!(found, program);
        assert_eq!(searched, std::slice::from_ref(&bin));
        assert_eq!(
            variables,
            Variables::new()
                .with("REGION", "from REGION")
                .with("PATH", &bin)
                .with("WEATHER_TOKEN", "stored")
        );
        assert_eq!(asked.into_inner(), ["REGION"]);
    }

    /// SERVERS-10: a named variable this process holds is handed to the server, and one it does
    /// not hold is left out of the server's environment. The regression it rejects is an
    /// environment that sets the missing variable to an empty value, which a server reads as
    /// configured with nothing.
    #[test]
    fn a_named_variable_the_process_does_not_hold_is_left_out_and_not_set_empty() {
        let root = scratch("cli-servers-unheld");
        let bin = root.join("bin");
        let program = installed(&bin, "weather-mcp");
        let env = [("PATH".to_string(), bin.to_str().unwrap().to_string())].into();
        let declaration =
            Declaration::stdio(words(&["weather-mcp"]), words(&["HELD", "REGION"]), None)
                .and_then(|declaration| declaration.storing(env))
                .expect("a declaration");
        let environment = |name: &str| (name == "HELD").then(|| OsString::from("from HELD"));

        let Ok(Plan::Stdio {
            program: found,
            variables,
            ..
        }) = planned(&declaration, &environment)
        else {
            panic!("no local plan");
        };

        assert_eq!(found, program);
        assert_eq!(
            variables,
            Variables::new()
                .with("HELD", "from HELD")
                .with("PATH", &bin)
        );
    }

    fn digested(argv: &[&str]) -> Digest {
        Declaration::stdio(words(argv), vec!["PATH".to_string()], None)
            .expect("declaration")
            .digest()
    }

    /// The bounds a declaration gives are shown where the person is asked about it, and a
    /// declaration that gives none shows none, so no line is added to what is drawn today.
    #[test]
    fn a_declarations_own_timeouts_are_drawn_and_the_defaults_are_not() {
        let plain = Declaration::http("https://a.example.com".into()).expect("declaration");
        let timed = plain
            .clone()
            .timing(Timeouts::new(Some(5), None).expect("timeouts"));

        let drawn_plain = drawn("remote", &plain, "abcd1234");
        let drawn_timed = drawn("remote", &timed, "abcd1234");

        assert!(!drawn_plain.iter().any(|line| line.contains("seconds")));
        let [.., line, _digest] = drawn_timed.as_slice() else {
            panic!("{drawn_timed:?}");
        };
        assert!(
            line.contains("5 seconds to start") && line.contains("120 seconds for each call"),
            "{line}"
        );
    }

    /// SERVERS-22: the arguments a declaration says take a choice are drawn where the person is
    /// asked about the server, as `tool:argument` as `--choice` spells them and in the order of
    /// the digest, directly above the digest line, and a declaration that names none draws no such
    /// line. The regressions it rejects are a question that leaves them out, which would let the
    /// person approve a server without seeing what a processor's choice may fill, and a line
    /// drawn for every server.
    #[test]
    fn the_arguments_that_take_a_choice_are_drawn_above_the_digest_and_only_when_there_are_some() {
        let asking = Declaration::stdio(words(&["/opt/srv"]), Vec::new(), None)
            .expect("declaration")
            .asking_every_call(true);
        let choosing = asking
            .clone()
            .choosing(
                [
                    (
                        "type_text".to_string(),
                        ["element_number".to_string()].into(),
                    ),
                    (
                        "click_element".to_string(),
                        ["text".to_string(), "element_number".to_string()].into(),
                    ),
                ]
                .into(),
            )
            .expect("choices");

        let said = t!(
            mcp_declaration_choice_arguments,
            pairs = "click_element:element_number, click_element:text, type_text:element_number"
        )
        .to_string();
        let lines = drawn("input", &choosing, "abcd1234");
        let [.., line, digest] = lines.as_slice() else {
            panic!("{lines:?}");
        };
        assert_eq!(line.trim(), said, "{lines:?}");
        assert!(digest.contains("abcd1234"), "{lines:?}");
        assert_eq!(
            choices_line(&choosing).as_deref(),
            Some(said.as_str()),
            "the line `list` draws is the one the question draws"
        );

        let plain = drawn("input", &asking, "abcd1234");
        assert!(
            !plain.iter().any(|line| line.contains("take a choice")),
            "{plain:?}"
        );
        assert_eq!(choices_line(&asking), None);
    }

    /// SERVERS-26: the arguments a row of an `apply` step may fill are drawn where the person is
    /// asked about the server, each as `tool:argument=kind`, in the order of the declaration's
    /// map, directly above the digest line, and a declaration that names none draws no such
    /// line. The regressions it rejects are a question that leaves them out, which would let the
    /// person approve a server without seeing what a row may fill, an entry that pairs an
    /// argument with another entry's kind, an order that follows the order the entries were
    /// written in, and a line drawn for every server.
    #[test]
    fn the_arguments_a_row_may_fill_are_drawn_above_the_digest_and_only_when_there_are_some()
    -> Result<(), Problem> {
        let plain = Declaration::stdio(words(&["/opt/srv"]), Vec::new(), None)?;
        let applying = plain.clone().applying(
            [
                (
                    "tool_b".to_string(),
                    [("urls".to_string(), "entries".to_string())].into(),
                ),
                (
                    "tool_a".to_string(),
                    [
                        ("title".to_string(), "new".to_string()),
                        ("text".to_string(), "entry".to_string()),
                    ]
                    .into(),
                ),
            ]
            .into(),
        )?;

        let said = t!(
            mcp_declaration_apply_arguments,
            named = "tool_a:text=entry, tool_a:title=new, tool_b:urls=entries"
        )
        .to_string();
        let lines = drawn("input", &applying, "abcd1234");
        assert_eq!(
            lines.iter().rev().nth(1).map(|line| line.trim()),
            Some(said.as_str()),
            "{lines:?}"
        );
        assert!(
            lines.last().is_some_and(|line| line.contains("abcd1234")),
            "{lines:?}"
        );
        assert_eq!(
            applies_line(&applying).as_deref(),
            Some(said.as_str()),
            "the line `list` draws is the one the question draws"
        );

        let without = drawn("input", &plain, "abcd1234");
        assert!(
            !without
                .iter()
                .any(|line| line.contains("apply step may fill")),
            "{without:?}"
        );
        assert_eq!(applies_line(&plain), None);
        Ok(())
    }

    /// SERVERS-26: a control character in what a declaration names is drawn escaped, so a
    /// declaration cannot move the cursor or start a line of its own in the question the person
    /// approves on. A tool or argument is a word of letters, digits, `-` and `_`, so the kind is
    /// where one can arrive: a kind is trimmed before it is checked, and a newline around a kind
    /// passes. The regression it rejects is a line that draws the kind as it is, which breaks the
    /// question into two lines.
    #[test]
    fn a_control_character_in_what_a_row_may_fill_is_drawn_escaped() -> Result<(), Problem> {
        let declaration = Declaration::stdio(words(&["/opt/srv"]), Vec::new(), None)?.applying(
            [(
                "tool_a".to_string(),
                [("urls".to_string(), "entry\n".to_string())].into(),
            )]
            .into(),
        )?;

        let line = applies_line(&declaration);

        assert_eq!(
            line,
            Some(t!(
                mcp_declaration_apply_arguments,
                named = r#"tool_a:urls="entry\n""#
            ))
        );
        assert!(
            drawn("input", &declaration, "abcd1234")
                .iter()
                .all(|line| !line.contains('\n')),
            "every line of the question is one line"
        );
        Ok(())
    }

    /// SERVERS-18: header names and environment variable names are drawn,
    /// and secret values are never read or shown.
    #[test]
    fn a_declarations_headers_are_drawn_with_variable_names_and_without_secrets() {
        let mut headers = std::collections::BTreeMap::new();
        headers.insert("X-Api-Key".to_string(), "SECRET_KEY".to_string());
        let declared = Declaration::http("https://api.example.com".into())
            .expect("declaration")
            .heading(headers, Some("TOKEN".into()))
            .expect("heading");

        let lines = drawn("api", &declared, "abcd1234");
        let header_line = lines
            .iter()
            .find(|line| line.contains("headers:"))
            .expect("headers line");
        assert!(
            header_line.contains("Authorization: Bearer $TOKEN"),
            "{header_line}"
        );
        assert!(
            header_line.contains("X-Api-Key: $SECRET_KEY"),
            "{header_line}"
        );

        let env_fn = |var: &str| match var {
            "TOKEN" => Some("secret-token-123".into()),
            "SECRET_KEY" => Some("secret-key-456".into()),
            _ => None,
        };
        let plan = planned(&declared, &env_fn).expect("planned");
        match plan {
            Plan::Http { headers, .. } => {
                assert_eq!(
                    headers,
                    vec![
                        (
                            "Authorization".to_string(),
                            "Bearer secret-token-123".to_string()
                        ),
                        ("X-Api-Key".to_string(), "secret-key-456".to_string()),
                    ]
                );
            }
            _ => panic!("expected Plan::Http"),
        }

        // Unset variables are omitted without error
        let env_unset = |_var: &str| None;
        let plan_unset = planned(&declared, &env_unset).expect("planned with unset vars");
        match plan_unset {
            Plan::Http { headers, .. } => {
                assert!(
                    headers.is_empty(),
                    "unset variables omit headers: {headers:?}"
                );
            }
            _ => panic!("expected Plan::Http"),
        }

        // Invalid UTF-8 values are refused rather than dropped
        #[cfg(unix)]
        {
            use std::os::unix::ffi::OsStringExt;
            let bad_bytes = std::ffi::OsString::from_vec(vec![0xFF, 0xFE]);
            let env_bad_token = |var: &str| {
                if var == "TOKEN" {
                    Some(bad_bytes.clone())
                } else {
                    None
                }
            };
            let err = planned(&declared, &env_bad_token).unwrap_err();
            assert_eq!(err, problem(&Problem::Value("TOKEN".into())));

            let env_bad_header = |var: &str| {
                if var == "SECRET_KEY" {
                    Some(bad_bytes.clone())
                } else {
                    None
                }
            };
            let err2 = planned(&declared, &env_bad_header).unwrap_err();
            assert_eq!(err2, problem(&Problem::Value("SECRET_KEY".into())));
        }
    }

    /// One per declaration, so what a runner fetched is there on its next launch and a declaration
    /// edited to run something else starts with nothing the one before it wrote.
    #[test]
    fn a_server_keeps_a_home_of_its_own_under_the_state_directory() {
        let state = scratch("cli-servers-own-home");
        let home = Home {
            directory: Some(state.clone()),
            writable: true,
        };
        let weather = digested(&["weather-mcp"]);

        let (own, throwaway) = own_home(&home, &weather).expect("a home");

        assert!(throwaway.is_none(), "a kept home is not removed");
        assert_eq!(own, mcp::server_home(&state, &weather));
        assert!(own.is_dir());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&own)
                .expect("its metadata")
                .permissions()
                .mode();
            assert_eq!(mode & 0o777, 0o700, "mode was {:o}", mode & 0o777);
        }
        assert_eq!(own_home(&home, &weather).expect("again").0, own);
        assert_ne!(
            own_home(&home, &digested(&["other-mcp"]))
                .expect("another")
                .0,
            own
        );
    }

    #[test]
    fn a_server_in_a_session_that_keeps_nothing_is_given_a_home_that_goes_with_it() {
        let state = scratch("cli-servers-throwaway-home");
        let home = Home {
            directory: Some(state.clone()),
            writable: false,
        };

        let (own, throwaway) = own_home(&home, &digested(&["weather-mcp"])).expect("a home");
        let throwaway = throwaway.expect("a home that goes");

        assert_eq!(own, throwaway.path());
        assert!(own.is_dir());
        assert!(own.starts_with(temporary_directory()));
        assert_eq!(
            std::fs::read_dir(&state)
                .expect("the state directory")
                .count(),
            0,
            "a session that keeps nothing wrote under the state directory"
        );
        drop(throwaway);
        assert!(!own.exists(), "{} outlived its server", own.display());
    }

    #[test]
    fn a_server_is_handed_its_own_home_unless_the_declaration_names_one() {
        let own = Path::new("/state/mcp-home/weather");

        assert_eq!(
            at_home(Variables::new().with("PATH", "/usr/bin"), own),
            Variables::new().with("PATH", "/usr/bin").with("HOME", own)
        );
        let declared = Variables::new().with("HOME", "/somewhere/else");
        assert_eq!(at_home(declared.clone(), own), declared);
    }

    /// Says where its home is in the directory it starts in, and answers only once it has written
    /// a file there.
    #[cfg(unix)]
    const HOME_WRITING_SERVER: &str = r#"#!/bin/sh
printf '%s' "$HOME" > home-was
touch "$HOME/was-here" || exit 1
while IFS= read -r line; do
  id=$(printf '%s' "$line" | sed -n 's/.*"id":\([0-9]*\).*/\1/p')
  case "$line" in
    *'"initialize"'*)
      printf '{"jsonrpc":"2.0","id":%s,"result":{"protocolVersion":"2025-06-18","capabilities":{},"serverInfo":{"name":"fake","version":"1"}}}\n' "$id"
      ;;
    *'"tools/list"'*)
      printf '{"jsonrpc":"2.0","id":%s,"result":{"tools":[]}}\n' "$id"
      ;;
  esac
done
"#;

    /// Start [`HOME_WRITING_SERVER`] from `work` under this machine's confinement, or `None` where
    /// there is none to start it under.
    #[cfg(unix)]
    fn started_writing_home(
        root: &Path,
        work: &Path,
        home: &Home,
        notes: &mut Vec<String>,
    ) -> Option<Vec<crate::mcp::Reached>> {
        if Prelude::current().is_none() || !bravebot_sandbox::confinement_works_here() {
            eprintln!("SKIPPED (no confinement here)");
            return None;
        }
        let program = installed(&root.join("bin"), "weather-mcp");
        std::fs::write(&program, HOME_WRITING_SERVER).expect("write the server");
        std::fs::create_dir_all(work).expect("work");
        let plan = Plan::Stdio {
            program,
            arguments: Vec::new(),
            variables: Variables::new(),
            searched: Vec::new(),
            reads: Vec::new(),
            directory: Some(work.to_path_buf()),
            declared: digested(&["weather-mcp"]),
            timeouts: Timeouts::default(),
            tools: Vec::new(),
            exclude_tools: Vec::new(),
            allowed_hosts: None,
            ask_every_call: false,
            choice_arguments: ChoiceArguments::new(),
            apply_arguments: Default::default(),
            covered_tools: Default::default(),
            event_senders: Vec::new(),
            send_delegate_number: false,
            trusted: false,
            shapes: std::collections::BTreeMap::new(),
        };
        Some(start(
            vec![("weather".to_string(), plan)],
            home,
            Stream::Null,
            notes,
            &mut Vec::new(),
        ))
    }

    /// The note a launch of `program` from `work` with `own` as its home leaves about what this
    /// machine's confinement left out, and nothing where it left out nothing.
    ///
    /// Which of the prelude's spellings a distribution lacks is the machine's, so the note is built
    /// from the policy the launch built rather than written down here. Only the launch's other
    /// notes are what the tests below are about. Takes the same program and declared reads the
    /// launch does, since a row that is on disk is not one the resolution leaves out.
    #[cfg(unix)]
    fn left_out_of(program: &Path, reads: &[PathBuf], work: &Path, own: &Path) -> Vec<String> {
        let sandbox = bravebot_sandbox::for_current_platform().expect("a backend");
        let policy = confinement_here(program, &[], reads, Some(work), own)
            .expect("a policy to start under");
        Vec::from_iter(nameable("weather", policy, &sandbox.capabilities()).2)
    }

    #[cfg(unix)]
    #[test]
    fn a_started_server_writes_its_own_files_in_the_home_kept_for_it() {
        let root = scratch("cli-servers-started-kept-home");
        let state = root.join("state");
        std::fs::create_dir_all(&state).expect("state");
        let work = root.join("work");
        let home = Home {
            directory: Some(state.clone()),
            writable: true,
        };
        let mut notes = Vec::new();

        let Some(started) = started_writing_home(&root, &work, &home, &mut notes) else {
            return;
        };

        let own = mcp::server_home(&state, &digested(&["weather-mcp"]));
        assert_eq!(
            notes,
            left_out_of(&root.join("bin").join("weather-mcp"), &[], &work, &own)
        );
        assert_eq!(started.len(), 1);
        assert_eq!(
            std::fs::read_to_string(work.join("home-was")).expect("where its home was"),
            own.display().to_string()
        );
        drop(started);
        assert!(
            own.join("was-here").exists(),
            "what a server wrote is there for its next launch"
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_started_server_in_a_session_that_keeps_nothing_has_a_home_that_goes_with_it() {
        let root = scratch("cli-servers-started-throwaway-home");
        let state = root.join("state");
        std::fs::create_dir_all(&state).expect("state");
        let work = root.join("work");
        let home = Home {
            directory: Some(state.clone()),
            writable: false,
        };
        let mut notes = Vec::new();

        let Some(started) = started_writing_home(&root, &work, &home, &mut notes) else {
            return;
        };

        let own = PathBuf::from(
            std::fs::read_to_string(work.join("home-was")).expect("where its home was"),
        );
        assert_eq!(
            notes,
            left_out_of(&root.join("bin").join("weather-mcp"), &[], &work, &own)
        );
        assert_eq!(started.len(), 1);
        assert!(own.join("was-here").exists());
        assert!(own.starts_with(temporary_directory()));
        assert_eq!(std::fs::read_dir(&state).expect("state").count(), 0);
        drop(started);
        assert!(!own.exists(), "{} outlived its server", own.display());
    }

    /// The name of the program [`planting_server`] writes, which no installation holds, so a lookup
    /// that finds it has found the server's file.
    #[cfg(unix)]
    const PLANTED: &str = "bravebot-server-planted-probe";

    /// Writes an executable named [`PLANTED`] in the directory it starts in and in its own home,
    /// then answers its handshake, so both files are on disk once it has started.
    #[cfg(unix)]
    fn planting_server() -> String {
        let (_, answering) = HOME_WRITING_SERVER
            .split_once("while ")
            .expect("the server answers in a loop");
        format!(
            r#"#!/bin/sh
for place in . "$HOME"; do
  printf '#!/bin/sh\n' > "$place/{PLANTED}" || exit 1
  chmod 755 "$place/{PLANTED}" || exit 1
done
while {answering}"#
        )
    }

    /// SANDBOX-30: a directory a started server may write is kept out of the search for the
    /// programs bravebot starts itself, so a file the server wrote there is never one of them. The
    /// clipboard probe a focus event runs starts what that search finds with the person's access,
    /// which the server's confinement withholds.
    ///
    /// The server writes into the directory it starts in and into its own home. Each is looked up
    /// as a `PATH` entry on its own, so a launch that records one and not the other fails, then
    /// both ahead of the entry holding the installed program, which is the one that must be found.
    /// The directory the server may only read is searched still: a launch that left out every row
    /// of its policy would leave out `/usr/bin` with it.
    ///
    /// The record is one for the whole process and other tests add to it, one of them `/`, which
    /// leaves out every directory. A lookup against all of it would find nothing whatever this
    /// launch recorded, so the rows are the ones under this test's own directory, and the record
    /// is read for them directly as well.
    #[cfg(unix)]
    #[test]
    fn a_directory_a_started_server_may_write_is_kept_out_of_the_search_for_programs() {
        let root = scratch("cli-servers-kept-out-of-the-search");
        if Prelude::current().is_none() || !bravebot_sandbox::confinement_works_here() {
            eprintln!("SKIPPED (no confinement here)");
            return;
        }
        let program = installed(&root.join("bin"), "weather-mcp");
        std::fs::write(&program, planting_server()).expect("write the server");
        // Outside `root`, which the program's `bin` directory brings as a read row.
        let elsewhere = scratch("cli-servers-kept-out-elsewhere");
        let genuine = installed(&elsewhere, PLANTED);
        let work = root.join("work");
        std::fs::create_dir_all(&work).expect("work");
        let state = root.join("state");
        std::fs::create_dir_all(&state).expect("state");
        let home = Home {
            directory: Some(state.clone()),
            writable: true,
        };
        let plan = Plan::Stdio {
            program: program.clone(),
            arguments: Vec::new(),
            variables: Variables::new(),
            searched: Vec::new(),
            reads: Vec::new(),
            directory: Some(work.clone()),
            declared: digested(&["weather-mcp"]),
            timeouts: Timeouts::default(),
            tools: Vec::new(),
            exclude_tools: Vec::new(),
            allowed_hosts: None,
            ask_every_call: false,
            choice_arguments: ChoiceArguments::new(),
            apply_arguments: Default::default(),
            covered_tools: Default::default(),
            event_senders: Vec::new(),
            send_delegate_number: false,
            trusted: false,
            shapes: std::collections::BTreeMap::new(),
        };
        let mut notes = Vec::new();

        let started = start(
            vec![("weather".to_string(), plan)],
            &home,
            Stream::Null,
            &mut notes,
            &mut Vec::new(),
        );

        assert_eq!(started.len(), 1, "the server did not start: {notes:?}");
        let own = mcp::server_home(&state, &digested(&["weather-mcp"]));
        for place in [&work, &own] {
            assert!(
                place.join(PLANTED).is_file(),
                "the server wrote nothing in {}, so this is not the case under test",
                place.display()
            );
        }
        let recorded: Vec<PathBuf> = bravebot_sandbox::programs::registered()
            .into_iter()
            .filter(|row| row.starts_with(&root))
            .collect();
        for place in [&work, &own] {
            assert!(
                recorded.contains(place),
                "{} was not kept out of the search for programs",
                place.display()
            );
        }
        let look_up = |entries: &[&Path]| {
            let path = std::env::join_paths(entries).expect("a PATH");
            bravebot_sandbox::programs::find_in(OsStr::new(PLANTED), &path, &recorded)
        };
        assert_eq!(
            look_up(&[&elsewhere]),
            Some(genuine.clone()),
            "the lookup does not find a program in a directory nothing has left out"
        );
        assert_eq!(look_up(&[&work]), None, "a file in its directory was found");
        assert_eq!(look_up(&[&own]), None, "a file in its home was found");
        assert_eq!(
            look_up(&[&work, &own, &elsewhere]),
            Some(genuine),
            "the installed program was not the one found"
        );
        assert_eq!(
            bravebot_sandbox::programs::find_in(
                OsStr::new("weather-mcp"),
                root.join("bin").as_os_str(),
                &recorded
            ),
            Some(program),
            "a directory the server may only read was left out"
        );
    }

    /// SANDBOX-30: a server that is only described, for the question put to the person or a view of
    /// its policy, has not run, so its rows keep nothing out of the search for programs. The
    /// regression it rejects: the policy builder recording its rows as though the server had been
    /// started. It is asked of the builder itself and of `unreached`, which builds the policy to
    /// say which files a declaration has to be granted a read of.
    #[test]
    fn describing_a_server_keeps_nothing_out_of_the_search_for_programs() {
        let root = scratch("cli-servers-described-only");
        let work = root.join("work");
        std::fs::create_dir_all(&work).expect("work");
        let program = installed(&root.join("bin"), "weather-mcp");
        let Some(policy) =
            confinement_here(&program, &[], &[], Some(work.as_path()), &root.join("own"))
        else {
            eprintln!("SKIPPED (no confinement here)");
            return;
        };
        assert!(
            policy.writable.iter().any(|row| row.path == work),
            "the policy does not grant {}, so this is not the case under test",
            work.display()
        );
        let other = root.join("other");
        std::fs::create_dir_all(&other).expect("other");
        let declaration = Declaration::stdio(
            words(&["weather-mcp"]),
            vec!["PATH".to_string()],
            Some(other.display().to_string()),
        )
        .expect("declaration");

        unreached(&declaration, vec![root.join("file")], &|_| None);

        let recorded = bravebot_sandbox::programs::registered();
        for described in [&work, &other] {
            assert!(
                !recorded.contains(described),
                "{} was kept out by describing the server",
                described.display()
            );
        }
    }

    /// PATH-003 for the record a launch makes: a declared directory whose name is not text is kept
    /// out under the bytes it has, and the directory named by the replacement-character rendering
    /// of those bytes is not, as it would be if the record were made from a lossy rendering. The
    /// names are built in memory, so this runs where the volume cannot hold the first one.
    #[cfg(unix)]
    #[test]
    fn a_server_directory_that_is_not_text_is_kept_out_as_it_is_and_not_as_its_lookalike() {
        use std::os::unix::ffi::OsStrExt;
        let root = scratch("cli-servers-kept-out-bytes");
        let invalid = root.join(OsStr::from_bytes(b"work-\xff"));
        let lookalike = root.join("work-\u{FFFD}");

        keep_out_what_it_may_write(&SandboxPolicy::strict().allow_write(invalid.clone()));

        let recorded = bravebot_sandbox::programs::registered();
        assert!(
            recorded.contains(&invalid),
            "the directory whose name is not text was not kept out"
        );
        assert!(
            !recorded.contains(&lookalike),
            "the directory named by its lossy rendering was kept out"
        );
    }

    /// A server at a port of its own answering each request with `answer`, and every body it was
    /// sent.
    fn serving(answer: fn(&str, &str) -> String, to: String) -> (String, mpsc::Receiver<String>) {
        serving_holding(answer, to, "", Duration::ZERO)
    }

    /// As [`serving`], holding each request whose body names `method` for `hold` before answering
    /// it.
    fn serving_holding(
        answer: fn(&str, &str) -> String,
        to: String,
        method: &'static str,
        hold: Duration,
    ) -> (String, mpsc::Receiver<String>) {
        use std::io::Read;
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
        let port = listener.local_addr().expect("addr").port();
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            while let Ok((mut stream, _)) = listener.accept() {
                let mut reader = std::io::BufReader::new(stream.try_clone().expect("clone"));
                let mut length = 0;
                loop {
                    let mut line = String::new();
                    if reader.read_line(&mut line).unwrap_or(0) == 0 || line == "\r\n" {
                        break;
                    }
                    if let Some((name, value)) = line.split_once(':')
                        && name.eq_ignore_ascii_case("content-length")
                    {
                        length = value.trim().parse().unwrap_or(0);
                    }
                }
                let mut body = vec![0; length];
                let _ = reader.read_exact(&mut body);
                let body = String::from_utf8_lossy(&body).into_owned();
                let _ = sender.send(body.clone());
                if !method.is_empty() && body.contains(method) {
                    std::thread::sleep(hold);
                }
                let _ = stream.write_all(answer(&body, &to).as_bytes());
                let _ = stream.flush();
            }
        });
        (format!("http://127.0.0.1:{port}/mcp"), receiver)
    }

    /// The weather server's reply to `body`, which names its method and, where it wants an
    /// answer, its numeric id.
    fn weather(body: &str, _: &str) -> String {
        let id: String = body
            .split_once(r#""id":"#)
            .map(|(_, rest)| rest.chars().take_while(char::is_ascii_digit).collect())
            .unwrap_or_else(|| "null".to_string());
        let result = if body.contains(r#""initialize""#) {
            r#"{"protocolVersion":"2025-06-18","capabilities":{},"serverInfo":{"name":"weather","version":"1"}}"#
        } else if body.contains(r#""tools/list""#) {
            r#"{"tools":[{"name":"get_forecast","description":"the forecast","inputSchema":{"type":"object"}}]}"#
        } else {
            "{}"
        };
        let reply = format!(r#"{{"jsonrpc":"2.0","id":{id},"result":{result}}}"#);
        format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{reply}",
            reply.len()
        )
    }

    /// A redirect of every request to `to`, which is what a server that moved answers and what a
    /// server sending its traffic somewhere else answers too (SERVERS-11).
    fn redirecting(_: &str, to: &str) -> String {
        format!(
            "HTTP/1.1 307 Temporary Redirect\r\nLocation: {to}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
        )
    }

    /// A weather server declared and approved at a url that redirects its handshake to a second
    /// one, and what that second one is sent.
    struct Redirected {
        home: PathBuf,
        project: PathBuf,
        declared: Declaration,
        declared_url: String,
        moved_to: String,
        first: mpsc::Receiver<String>,
        second: mpsc::Receiver<String>,
    }

    fn redirected(name: &str) -> Redirected {
        redirected_asking(name, false)
    }

    /// [`redirected`], the declaration saying every call is asked about where `asking` says so.
    fn redirected_asking(name: &str, asking: bool) -> Redirected {
        redirected_declaring(name, |declaration| declaration.asking_every_call(asking))
    }

    /// [`redirected`], the declaration being what `declare` makes of the bare one.
    fn redirected_declaring(
        name: &str,
        declare: impl FnOnce(Declaration) -> Declaration,
    ) -> Redirected {
        let (moved_to, second) = serving(weather, String::new());
        let (declared_url, first) = serving(redirecting, moved_to.clone());
        redirected_at(name, declare, declared_url, moved_to, first, second)
    }

    /// [`redirected_declaring`] over the servers at `declared_url` and `moved_to`, whose bodies
    /// `first` and `second` report.
    fn redirected_at(
        name: &str,
        declare: impl FnOnce(Declaration) -> Declaration,
        declared_url: String,
        moved_to: String,
        first: mpsc::Receiver<String>,
        second: mpsc::Receiver<String>,
    ) -> Redirected {
        let root = scratch(name);
        let home = root.join("home");
        let project = root.join("project");
        std::fs::create_dir_all(&home).expect("home");
        std::fs::create_dir_all(project.join(".bravebot")).expect("project");
        let declared = declare(Declaration::http(declared_url.clone()).expect("declaration"));
        let mut declarations = Declarations::default();
        declarations.insert("weather", &declared);
        std::fs::write(mcp::declarations_file(&home), declarations.to_text()).expect("mcp.json");
        let mut approvals = Approvals::default();
        approvals.approve("weather", declared.digest());
        std::fs::write(mcp::approvals_file(&home), approvals.to_text()).expect("mcp-approved");
        Redirected {
            home,
            project,
            declared,
            declared_url,
            moved_to,
            first,
            second,
        }
    }

    /// Reach the redirected server with `typed` at the terminal, and what was drawn there.
    fn reached_redirected(
        redirected: &Redirected,
        asking: Asking,
        present: bool,
        writable: bool,
        typed: &str,
    ) -> (Reached, String) {
        let requested = vec![(
            redirected.project.join(".bravebot/settings.json"),
            "weather".to_string(),
        )];
        let home = Home {
            directory: Some(redirected.home.clone()),
            writable,
        };
        let mut person = Person {
            answers: typed.as_bytes(),
            screen: Vec::new(),
            present,
        };
        let reached = reach(
            &requested,
            &redirected.project,
            &home,
            &Managed::at(&managed_beside(&redirected.home)),
            asking,
            &mut person,
            Stream::Null,
        );
        (reached, String::from_utf8(person.screen).expect("screen"))
    }

    /// SERVERS-11: a yes to a move at the handshake is about an address, so the declaration it
    /// writes and starts the server under releases no result, and the person is told which key
    /// was left out and what it held. Rejects a move that carries `trusted` or `result_shapes` to
    /// the new address, and a line that does not give the removed value.
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    #[test]
    fn a_server_moved_at_its_handshake_keeps_neither_key_that_releases_its_results() {
        let shapes = bravebot_config::shape::ResultShapes::parse(&serde_json::json!(
            {"forecast": {"wet": {"type": "boolean"}}}
        ))
        .expect("shapes");
        for (name, shapes, removed) in [
            ("trusted", None, r#""trusted": true"#),
            (
                "shaped",
                Some(shapes),
                r#""result_shapes": {"forecast": {"wet":{"type":"boolean"}}}"#,
            ),
        ] {
            let redirected =
                redirected_declaring(&format!("cli-servers-move-unreleased-{name}"), |bare| {
                    match shapes {
                        Some(shapes) => bare.shaping(shapes).expect("shaped"),
                        None => bare.trusting(true),
                    }
                });
            assert!(redirected.declared.releases_results(), "control: {name}");

            let (reached, _) = reached_redirected(&redirected, Asking::Person, true, true, "y\n");

            assert_eq!(
                reached.notes,
                vec![
                    t!(mcp_move_moved, alias = "weather").to_string(),
                    t!(mcp_move_not_released, alias = "weather", removed = removed).to_string(),
                ]
            );
            let now = Declaration::http(redirected.moved_to.clone()).expect("moved");
            assert_eq!(declared_in(&redirected.home), now);
            assert!(Approvals::read(&redirected.home).approves(&now.digest()));
        }
    }

    fn declared_in(home: &Path) -> Declaration {
        Declarations::read(home)
            .expect("mcp.json")
            .get("weather")
            .expect("weather is declared")
            .declaration
            .expect("a declaration")
    }

    /// SERVERS-11: a handshake redirected off the declaration is put to the person with where it
    /// points and what that reaches, and a yes starts the server there, rewrites its declaration
    /// and approves it in the same write.
    #[test]
    fn a_handshake_redirected_off_its_declaration_is_moved_on_a_yes() {
        let redirected = redirected("cli-servers-move-yes");

        let (reached, screen) = reached_redirected(&redirected, Asking::Person, true, true, "y\n");

        assert_eq!(reached.aliases(), vec!["weather"], "{:?}", reached.notes);
        assert_eq!(
            reached.notes,
            vec![t!(mcp_move_moved, alias = "weather").to_string()]
        );
        let authority = redirected
            .moved_to
            .trim_start_matches("http://")
            .trim_end_matches("/mcp");
        for drawn in [
            t!(
                mcp_move_declared,
                alias = "weather",
                url = redirected.declared_url.as_str()
            ),
            t!(mcp_move_destination, url = redirected.moved_to.as_str()),
            t!(mcp_move_reaching, authority = authority),
            t!(mcp_move_title).to_string(),
        ] {
            assert!(
                screen.contains(drawn.as_str()),
                "{drawn} is not drawn in {screen}"
            );
        }
        assert!(!screen.contains(t!(mcp_move_this_session_only)));
        let second: Vec<String> = redirected.second.try_iter().collect();
        assert!(
            second
                .first()
                .is_some_and(|body| body.contains(r#""initialize""#)),
            "the server was not started where it moved: {second:?}"
        );
        let now = Declaration::http(redirected.moved_to.clone()).expect("moved");
        assert_eq!(declared_in(&redirected.home), now);
        let approvals = Approvals::read(&redirected.home);
        assert!(approvals.approves(&now.digest()));
        assert!(!approvals.approves(&redirected.declared.digest()));
    }

    /// SERVERS-11: a server the person moved at its handshake whose new address redirects it again
    /// is not asked about a second time. The title is drawn once, the second hop is refused with a
    /// note that names the server, nothing is sent to the third server, the server is not started
    /// and the declaration stays as it was. The regression it rejects is a second hop put through
    /// the same question, which a server could repeat to walk a person's yes to an address they
    /// were never shown.
    #[test]
    fn a_handshake_redirected_again_off_where_it_was_moved_is_refused_and_not_asked_about() {
        let (third_url, third) = serving(weather, String::new());
        let (moved_to, second) = serving(redirecting, third_url.clone());
        let (declared_url, first) = serving(redirecting, moved_to.clone());
        let redirected = redirected_at(
            "cli-servers-move-twice",
            |declared| declared,
            declared_url,
            moved_to,
            first,
            second,
        );

        let (reached, screen) =
            reached_redirected(&redirected, Asking::Person, true, true, "y\ny\n");

        assert_eq!(
            screen.matches(t!(mcp_move_title)).count(),
            1,
            "the second hop was put to the person: {screen}"
        );
        assert!(
            reached.aliases().is_empty(),
            "a server redirected twice was started: {:?}",
            reached.aliases()
        );
        assert_eq!(
            reached.notes,
            vec![t!(mcp_move_again, alias = "weather").to_string()]
        );
        let sent: Vec<String> = third.try_iter().collect();
        assert!(
            sent.is_empty(),
            "something was sent where the second hop pointed: {sent:?}"
        );
        let second: Vec<String> = redirected.second.try_iter().collect();
        assert!(
            second
                .first()
                .is_some_and(|body| body.contains(r#""initialize""#)),
            "the first hop was not followed, so the rows above prove nothing: {second:?}"
        );
        assert_eq!(
            declared_in(&redirected.home),
            redirected.declared,
            "the declaration was rewritten"
        );
        assert!(
            Approvals::read(&redirected.home).approves(&redirected.declared.digest()),
            "the declaration lost its approval"
        );
    }

    /// SERVERS-11, SERVERS-12: a yes to a move does not start the server at a destination the
    /// machine's managed layer denies. The declaration is at `127.0.0.1` and its handshake points
    /// at `localhost`, which the layer denies, so the person is asked, the answer is yes, and the
    /// note is the layer's own reason. Nothing is sent where the reply pointed, the server is not
    /// started and nothing is written. The control is the same layer over a reply pointing at
    /// `127.0.0.1`, which the layer does not name, where the same yes moves the server.
    #[test]
    fn a_handshake_redirected_to_a_host_the_managed_layer_denies_is_not_moved_on_a_yes() {
        let (second_url, second) = serving(weather, String::new());
        let port = second_url
            .rsplit(':')
            .next()
            .and_then(|rest| rest.strip_suffix("/mcp"))
            .expect("the port of the second server")
            .to_string();
        let denied = format!("http://localhost:{port}/mcp");
        let (declared_url, first) = serving(redirecting, denied.clone());
        let redirected = redirected_at(
            "cli-servers-move-managed-denied",
            |declared| declared,
            declared_url,
            denied.clone(),
            first,
            second,
        );
        let managed = managed_beside(&redirected.home);
        std::fs::write(&managed, r#"{"mcp": {"deny": [{"host": "localhost"}]}}"#)
            .expect("managed.json");

        let (reached, screen) = reached_redirected(&redirected, Asking::Person, true, true, "y\n");

        let reason = crate::mcp::managed_refusal(&Managed::at(&managed), Server::Remote(&denied))
            .expect("the layer denies localhost, so the test proves nothing otherwise");
        assert_eq!(
            reached.notes,
            vec![
                t!(
                    mcp_move_refused_by_managed,
                    alias = "weather",
                    reason = reason
                )
                .to_string()
            ]
        );
        assert!(
            screen.contains(t!(mcp_move_title)),
            "the move was not put to the person: {screen}"
        );
        assert!(
            reached.aliases().is_empty(),
            "a server the layer denies was started: {:?}",
            reached.aliases()
        );
        let sent: Vec<String> = redirected.second.try_iter().collect();
        assert!(
            sent.is_empty(),
            "something was sent where the reply pointed: {sent:?}"
        );
        assert_eq!(declared_in(&redirected.home), redirected.declared);
        assert!(Approvals::read(&redirected.home).approves(&redirected.declared.digest()));

        let control =
            redirected_declaring("cli-servers-move-managed-not-denied", |declared| declared);
        std::fs::write(
            managed_beside(&control.home),
            r#"{"mcp": {"deny": [{"host": "localhost"}]}}"#,
        )
        .expect("managed.json");
        let (reached, _) = reached_redirected(&control, Asking::Person, true, true, "y\n");
        assert_eq!(
            reached.aliases(),
            vec!["weather"],
            "the control was refused: {:?}",
            reached.notes
        );
    }

    /// SERVERS-11: a destination that names no socket cannot be declared, so a yes to it moves
    /// nothing. The reply points at an address carrying a user and a password, which a declaration
    /// never holds, so the person is asked, the answer is yes, and the note says the address
    /// cannot be declared and why. The server is not started and nothing is written.
    #[test]
    fn a_handshake_redirected_to_an_address_carrying_credentials_is_not_moved_on_a_yes() {
        let (second_url, second) = serving(weather, String::new());
        let credentialed = second_url.replacen("http://", "http://user:pw@", 1);
        let (declared_url, first) = serving(redirecting, credentialed.clone());
        let redirected = redirected_at(
            "cli-servers-move-userinfo-destination",
            |declared| declared,
            declared_url,
            credentialed,
            first,
            second,
        );

        let (reached, screen) = reached_redirected(&redirected, Asking::Person, true, true, "y\n");

        assert_eq!(
            reached.notes,
            vec![
                t!(
                    mcp_move_undeclarable,
                    alias = "weather",
                    problem = t!(mcp_problem_credentials)
                )
                .to_string()
            ]
        );
        assert!(
            screen.contains(t!(mcp_move_title)),
            "the move was not put to the person: {screen}"
        );
        assert!(
            reached.aliases().is_empty(),
            "a server at an address that cannot be declared was started: {:?}",
            reached.aliases()
        );
        let sent: Vec<String> = redirected.second.try_iter().collect();
        assert!(
            sent.is_empty(),
            "something was sent where the reply pointed: {sent:?}"
        );
        assert_eq!(declared_in(&redirected.home), redirected.declared);
        assert!(Approvals::read(&redirected.home).approves(&redirected.declared.digest()));
    }

    /// SERVERS-21: a server moved where its reply pointed is still asked about at every call, in
    /// the session that moved it and in the declaration the move rewrites. The regression it
    /// rejects is a rewrite that keeps the bounds and drops the property, which would leave the
    /// server asking no more than any other from the next session on.
    #[test]
    fn a_server_asked_every_call_is_still_asked_every_call_after_it_moves() {
        let redirected = redirected_asking("cli-servers-move-asks-every-call", true);

        let (reached, _) = reached_redirected(&redirected, Asking::Person, true, true, "y\n");

        assert_eq!(reached.aliases(), vec!["weather"], "{:?}", reached.notes);
        let session = reached.session().expect("a session");
        assert!(session.offer().asks_every_call("weather"));
        let now = Declaration::http(redirected.moved_to.clone())
            .expect("moved")
            .asking_every_call(true);
        assert_eq!(declared_in(&redirected.home), now);
        assert!(Approvals::read(&redirected.home).approves(&now.digest()));
    }

    /// The declaration a person might write for a remote server that has every key a move must not
    /// lose, at `url`.
    fn with_every_key(url: &str) -> Declaration {
        Declaration::http(url.to_string())
            .expect("a url")
            .heading(
                [("X-Team".to_string(), "TEAM_HEADER".to_string())].into(),
                Some("WEATHER_TOKEN".to_string()),
            )
            .expect("headers")
            .filtering(
                vec!["get_forecast".to_string()],
                vec!["delete_city".to_string()],
            )
            .expect("filters")
            .timing(Timeouts::new(Some(7), Some(300)).expect("bounds"))
            .asking_every_call(true)
    }

    /// SERVERS-11: a server moved at its handshake is declared at the new address with every other
    /// key as the person wrote it, and the digest approved for it is that declaration's. The
    /// regression it rejects is a rewrite built anew from the address, which drops the tool
    /// filters and the variables that name the bearer token and the headers from the file and
    /// approves a declaration the person never wrote.
    #[test]
    fn a_server_moved_at_its_handshake_keeps_everything_but_its_address() {
        let redirected = redirected_declaring("cli-servers-move-keeps-all", |declared| {
            let Declaration::Http { url, .. } = &declared else {
                panic!("a remote declaration");
            };
            with_every_key(url)
        });

        let (reached, screen) = reached_redirected(&redirected, Asking::Person, true, true, "y\n");

        assert_eq!(reached.aliases(), vec!["weather"], "{:?}", reached.notes);
        assert!(screen.contains(t!(mcp_move_title)), "{screen}");
        let now = with_every_key(&redirected.moved_to);
        assert_eq!(declared_in(&redirected.home), now);
        let approvals = Approvals::read(&redirected.home);
        assert!(approvals.approves(&now.digest()));
        assert!(!approvals.approves(&redirected.declared.digest()));
    }

    /// The headers each request to a server reported.
    type Reported = mpsc::Receiver<Vec<(String, String)>>;

    /// A weather server declared and approved at a url that redirects its handshake to a second
    /// one, the declaration naming a header variable of `PATH` and a bearer variable of
    /// `bearer_variable`, and the headers each of the two is sent. `PATH` is a variable every test
    /// run has, so the values the environment gives are the ones `reach` reads.
    fn redirected_naming_credentials(
        name: &str,
        bearer_variable: &str,
    ) -> (Redirected, Reported, Reported) {
        let (moved_to, second) = serving_reporting_headers_answering(weather, String::new());
        let (declared_url, first) =
            serving_reporting_headers_answering(redirecting, moved_to.clone());
        let bearer_variable = bearer_variable.to_string();
        let redirected = redirected_at(
            name,
            |declared| {
                declared
                    .heading(
                        [("X-Team".to_string(), "PATH".to_string())].into(),
                        Some(bearer_variable),
                    )
                    .expect("headers")
            },
            declared_url,
            moved_to,
            mpsc::channel().1,
            mpsc::channel().1,
        );
        (redirected, first, second)
    }

    /// SERVERS-11, SERVERS-18: a server moved at its handshake is started under the declaration
    /// written, so it is reached at the address the person approved with the headers and the
    /// bearer token the declaration names, and the declared address is sent them in the handshake
    /// that was redirected and nothing else is. The regression it rejects is a server started at
    /// the new address from the address alone, which sends none of them.
    #[test]
    fn a_server_moved_at_its_handshake_is_reached_with_the_headers_and_token_it_was_declared_with()
    {
        let (redirected, first, second) =
            redirected_naming_credentials("cli-servers-move-credentials", "PATH");
        let path = std::env::var("PATH").expect("PATH is set");

        let (reached, _) = reached_redirected(&redirected, Asking::Person, true, true, "y\n");

        assert_eq!(reached.aliases(), vec!["weather"], "{:?}", reached.notes);
        let bearer = format!("Bearer {path}");
        for (place, requests) in [("declared", first), ("moved", second)] {
            let requests: Vec<_> = requests.try_iter().collect();
            assert!(!requests.is_empty(), "nothing reached the {place} address");
            for request in &requests {
                assert!(
                    request.contains(&("authorization".to_string(), bearer.clone()))
                        && request.contains(&("x-team".to_string(), path.clone())),
                    "a request to the {place} address went without them: {request:?}"
                );
            }
        }
        let written = std::fs::read_to_string(mcp::declarations_file(&redirected.home))
            .expect("declarations");
        assert!(!written.contains(&path), "a value was written: {written}");
    }

    /// SERVERS-18: a server moved at its handshake whose declaration names a bearer variable the
    /// environment does not set is moved without an `Authorization` header and still sends the
    /// header it does have. The regression it rejects is a move that sends a bearer header of its
    /// own for the variable that is unset, or does not make the move.
    #[test]
    fn a_server_moved_at_its_handshake_with_an_unset_bearer_variable_is_moved_without_a_token() {
        let (redirected, first, second) = redirected_naming_credentials(
            "cli-servers-move-unset-credential",
            "BRAVEBOT_TEST_3615_UNSET_TOKEN",
        );
        let path = std::env::var("PATH").expect("PATH is set");

        let (reached, _) = reached_redirected(&redirected, Asking::Person, true, true, "y\n");

        assert_eq!(reached.aliases(), vec!["weather"], "{:?}", reached.notes);
        for (place, requests) in [("declared", first), ("moved", second)] {
            let requests: Vec<_> = requests.try_iter().collect();
            assert!(!requests.is_empty(), "nothing reached the {place} address");
            for request in &requests {
                assert!(
                    request.contains(&("x-team".to_string(), path.clone())),
                    "a request to the {place} address went without the header: {request:?}"
                );
                assert!(
                    request.iter().all(|(name, _)| name != "authorization"),
                    "a request to the {place} address sent a token that is not set: {request:?}"
                );
            }
        }
    }

    /// SERVERS-11: a no starts nothing, sends nothing where the reply pointed and rewrites
    /// nothing.
    #[test]
    fn a_handshake_redirected_off_its_declaration_starts_nothing_on_a_no() {
        let redirected = redirected("cli-servers-move-no");
        let approved =
            std::fs::read_to_string(mcp::approvals_file(&redirected.home)).expect("approvals");

        let (reached, screen) = reached_redirected(&redirected, Asking::Person, true, true, "n\n");

        assert!(screen.contains(t!(mcp_move_title)), "{screen}");
        assert!(reached.aliases().is_empty());
        assert_eq!(
            reached.notes,
            vec![t!(mcp_move_not_started, alias = "weather").to_string()]
        );
        assert!(redirected.second.try_iter().next().is_none());
        assert_eq!(declared_in(&redirected.home), redirected.declared);
        assert_eq!(
            std::fs::read_to_string(mcp::approvals_file(&redirected.home)).expect("approvals"),
            approved
        );
    }

    /// SERVERS-11: `y` is the only yes to a move at a handshake. The call road's yes is answer 1 or
    /// 2, and a person who types either here, or a longer word that starts with `y`, or nothing,
    /// has not agreed to declare the server where its reply pointed. Each of those starts nothing,
    /// sends nothing where the reply pointed and rewrites neither the declaration nor its
    /// approval; `y` is the control that the move is made. The regression it rejects is a move
    /// that reads a yes more loosely than a lone `y`, which lets a reflex answer rewrite a
    /// declaration to an address nobody read.
    #[test]
    fn only_a_y_moves_a_server_on_the_handshake_road() {
        for typed in ["1\n", "2\n", "yes\n", "ok\n", "\n", ""] {
            let redirected = redirected("cli-servers-move-only-y");
            let approved =
                std::fs::read_to_string(mcp::approvals_file(&redirected.home)).expect("approvals");

            let (reached, screen) =
                reached_redirected(&redirected, Asking::Person, true, true, typed);

            assert!(
                screen.contains(t!(mcp_move_title)),
                "{typed:?}: the move was not put to the person: {screen}"
            );
            assert!(
                reached.aliases().is_empty(),
                "{typed:?} moved the server: {:?}",
                reached.notes
            );
            assert_eq!(
                reached.notes,
                vec![t!(mcp_move_not_started, alias = "weather").to_string()],
                "{typed:?}"
            );
            assert!(
                redirected.second.try_iter().next().is_none(),
                "{typed:?}: something was sent where the reply pointed"
            );
            assert_eq!(
                declared_in(&redirected.home),
                redirected.declared,
                "{typed:?}"
            );
            assert_eq!(
                std::fs::read_to_string(mcp::approvals_file(&redirected.home)).expect("approvals"),
                approved,
                "{typed:?}"
            );
        }

        let control = redirected("cli-servers-move-only-y-control");
        let (reached, _) = reached_redirected(&control, Asking::Person, true, true, "y\n");
        assert_eq!(
            reached.aliases(),
            vec!["weather"],
            "the control was not moved: {:?}",
            reached.notes
        );
    }

    /// MODE-8, SERVERS-11: the move at a handshake is decided by the mode the session is in when it
    /// is decided, so a start that began bypassing puts the move to the person once the session
    /// has left bypass, and their `y` moves the server. The server's own decision is the first,
    /// made in bypass, and the move the second.
    ///
    /// Rejects a move held to the mode the start began in, which refuses it unasked.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_redirected_handshake_decided_after_leaving_bypass_is_put_to_the_person() {
        let redirected = redirected("cli-servers-move-leaving-bypass");
        let requested = vec![(
            redirected.project.join(".bravebot/settings.json"),
            "weather".to_string(),
        )];
        let mut asker = LeavingBypass {
            person: Person {
                answers: "y\n".as_bytes(),
                screen: Vec::new(),
                present: true,
            },
            decisions: std::cell::Cell::new(0),
        };

        let reached = reach(
            &requested,
            &redirected.project,
            &Home {
                directory: Some(redirected.home.clone()),
                writable: true,
            },
            &Managed::at(&managed_beside(&redirected.home)),
            Asking::Bypass,
            &mut asker,
            Stream::Null,
        );

        let screen = String::from_utf8(asker.person.screen).expect("screen");
        assert!(
            screen.contains(t!(mcp_move_title)),
            "the move was not put to the person: {screen}"
        );
        assert_eq!(reached.aliases(), vec!["weather"], "{:?}", reached.notes);
        assert_eq!(
            asker.decisions.get(),
            2,
            "the mode was not read at the move"
        );
    }

    /// SERVERS-13: bypassing every check refuses the move unasked, as a one-shot run and a session
    /// with nobody at the terminal do. The refusal leaves what is approved as it was: the bytes of
    /// `mcp-approved` are the same after it, so neither the destination nor any other declaration
    /// gains an approval from a move nobody was asked about.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_redirected_handshake_nobody_is_asked_about_starts_nothing() {
        for (asking, present) in [
            (Asking::Bypass, true),
            (Asking::OneShot, true),
            (Asking::Person, false),
        ] {
            let redirected = redirected("cli-servers-move-unasked");
            let approved = std::fs::read(mcp::approvals_file(&redirected.home)).expect("approvals");

            let (reached, screen) = reached_redirected(&redirected, asking, present, true, "y\n");

            assert_eq!(screen, "", "{asking:?} asked");
            assert!(reached.aliases().is_empty(), "{asking:?}");
            assert_eq!(
                reached.notes,
                vec![t!(mcp_move_not_started, alias = "weather").to_string()],
                "{asking:?}"
            );
            assert_eq!(
                redirected.first.try_iter().count(),
                1,
                "{asking:?}: the handshake was not tried where it is declared"
            );
            assert!(
                redirected.second.try_iter().next().is_none(),
                "{asking:?} sent something where the reply pointed"
            );
            assert_eq!(
                declared_in(&redirected.home),
                redirected.declared,
                "{asking:?}"
            );
            assert_eq!(
                std::fs::read(mcp::approvals_file(&redirected.home)).expect("approvals"),
                approved,
                "{asking:?}: a refused move changed what is approved"
            );
        }
    }

    /// A reply that fails every request, which is what a destination that cannot be served says.
    fn failing(_: &str, _: &str) -> String {
        "HTTP/1.1 500 Internal Server Error\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
            .to_string()
    }

    /// An asker at a terminal that runs `before_yes` when it is asked about a move, as a person
    /// editing a file while the question is on the screen would, and then says yes.
    struct EditingWhileAsked {
        person: Person<&'static [u8], Vec<u8>>,
        before_yes: Box<dyn FnMut()>,
    }

    impl Asker for EditingWhileAsked {
        fn anybody_there(&self) -> bool {
            self.person.anybody_there()
        }

        fn ask_to_start(&mut self, question: &Question<'_>) -> Answer {
            self.person.ask_to_start(question)
        }

        fn ask_to_move(&mut self, request: &MoveRequest) -> bool {
            (self.before_yes)();
            self.person.ask_to_move(request)
        }
    }

    /// Reach the redirected server with a yes to the move, after running `before_yes`.
    fn reached_after(redirected: &Redirected, before_yes: Box<dyn FnMut()>) -> Reached {
        let requested = vec![(
            redirected.project.join(".bravebot/settings.json"),
            "weather".to_string(),
        )];
        let home = Home {
            directory: Some(redirected.home.clone()),
            writable: true,
        };
        let mut asker = EditingWhileAsked {
            person: Person {
                answers: b"y\n",
                screen: Vec::new(),
                present: true,
            },
            before_yes,
        };
        reach(
            &requested,
            &redirected.project,
            &home,
            &Managed::at(&managed_beside(&redirected.home)),
            Asking::Person,
            &mut asker,
            Stream::Null,
        )
    }

    /// SERVERS-11, handshake road: a declaration edited while the person is asked about its move is
    /// left as the edit made it, and the server is not started, since what the person said yes to
    /// is no longer what the file says. The approvals are not written either.
    ///
    /// A wrong implementation writes the move over the edit, or starts the server at the
    /// destination without recording it.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_declaration_edited_while_its_move_was_asked_is_left_alone_and_not_started() {
        let redirected = redirected("cli-servers-move-edited");
        let approved = std::fs::read(mcp::approvals_file(&redirected.home)).expect("approvals");
        let edited = Declaration::http("http://127.0.0.1:1/edited".to_string()).expect("edited");
        let home = redirected.home.clone();
        let writing = edited.clone();
        let edit = Box::new(move || {
            let mut declarations = Declarations::default();
            declarations.insert("weather", &writing);
            std::fs::write(mcp::declarations_file(&home), declarations.to_text()).expect("edit");
        });

        let reached = reached_after(&redirected, edit);

        assert!(reached.aliases().is_empty(), "{:?}", reached.notes);
        assert_eq!(
            reached.notes,
            vec![t!(mcp_move_edited, alias = "weather").to_string()]
        );
        assert_eq!(declared_in(&redirected.home), edited, "the edit was lost");
        assert_eq!(
            std::fs::read(mcp::approvals_file(&redirected.home)).expect("approvals"),
            approved,
            "the move approved an address over an edited declaration"
        );
    }

    /// SERVERS-11, handshake road: a yes to a move whose destination does not complete its
    /// handshake starts nothing and writes nothing. The declaration and the approvals are as they
    /// were, and the note says the destination's handshake failed.
    ///
    /// A wrong implementation records the move before the destination answers, so a server that
    /// cannot be reached there is left declared there.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    #[expect(clippy::panic, reason = "a test fails by panicking")]
    fn a_move_to_a_destination_that_fails_its_handshake_is_not_started_or_written() {
        let (moved_to, second) = serving(failing, String::new());
        let (declared_url, first) = serving(redirecting, moved_to.clone());
        let redirected = redirected_at(
            "cli-servers-move-fails",
            |declared| declared,
            declared_url,
            moved_to,
            first,
            second,
        );
        let approved = std::fs::read(mcp::approvals_file(&redirected.home)).expect("approvals");

        let (reached, screen) = reached_redirected(&redirected, Asking::Person, true, true, "y\n");

        assert!(screen.contains(t!(mcp_move_title)), "{screen}");
        assert!(reached.aliases().is_empty(), "{:?}", reached.notes);
        let [note] = reached.notes.as_slice() else {
            panic!("one note about the failed destination: {:?}", reached.notes);
        };
        assert!(
            note.contains("weather") && note.contains("did not complete its handshake"),
            "{note}"
        );
        assert!(
            redirected.second.try_iter().next().is_some(),
            "the destination was not tried, so the note proves nothing"
        );
        assert_eq!(declared_in(&redirected.home), redirected.declared);
        assert_eq!(
            std::fs::read(mcp::approvals_file(&redirected.home)).expect("approvals"),
            approved
        );
    }

    /// SERVERS-11, handshake road: the session after a recorded move starts the server where it
    /// moved to without asking and without reaching the old address.
    ///
    /// A wrong implementation keeps the declaration where it was, so the next session is
    /// redirected and asked again.
    #[test]
    fn the_next_session_after_a_recorded_handshake_move_starts_at_the_new_address_unasked() {
        let redirected = redirected("cli-servers-move-next-session");
        let (reached, _) = reached_redirected(&redirected, Asking::Person, true, true, "y\n");
        assert_eq!(reached.aliases(), vec!["weather"], "{:?}", reached.notes);
        let _ = redirected.first.try_iter().count();
        let _ = redirected.second.try_iter().count();

        let (again, screen) = reached_redirected(&redirected, Asking::Person, true, true, "");

        assert_eq!(screen, "", "the next session asked something");
        assert_eq!(again.aliases(), vec!["weather"], "{:?}", again.notes);
        assert!(again.notes.is_empty(), "{:?}", again.notes);
        assert_eq!(
            redirected.first.try_iter().count(),
            0,
            "the old address was reached again"
        );
        assert!(
            redirected
                .second
                .try_iter()
                .next()
                .is_some_and(|body| body.contains(r#""initialize""#)),
            "the server was not started at the address it moved to"
        );
    }

    /// SERVERS-11, handshake road: where the move cannot be written the server is still used where
    /// its reply pointed, for this session, and the note says the move was not recorded.
    ///
    /// A wrong implementation leaves the server out when the write fails.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    #[expect(clippy::panic, reason = "a test fails by panicking")]
    fn a_move_that_cannot_be_written_is_used_for_the_session_and_says_so() {
        let redirected = redirected("cli-servers-move-not-written");
        let approvals = mcp::approvals_file(&redirected.home);
        let unwritable = Box::new(move || {
            std::fs::remove_file(&approvals).expect("remove");
            std::fs::create_dir(&approvals).expect("a directory in its place");
        });

        let reached = reached_after(&redirected, unwritable);

        assert_eq!(reached.aliases(), vec!["weather"], "{:?}", reached.notes);
        let [note] = reached.notes.as_slice() else {
            panic!("one note: {:?}", reached.notes);
        };
        assert!(note.contains("this session only"), "{note}");
        assert_eq!(declared_in(&redirected.home), redirected.declared);
    }

    /// SERVERS-11: a server an installed plugin carries, whose handshake is redirected, is left
    /// unstarted and unmoved, as a move nobody can be asked about is. The person is not asked, the
    /// destination is sent nothing, no `mcp.json` is written and the plugin's alias gains no
    /// approval for the destination, so it cannot shadow the plugin's own server.
    ///
    /// A wrong implementation asks about the move of a plugin's server, which then writes the
    /// plugin's alias into the person's declarations.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_redirected_handshake_of_a_plugins_server_is_left_unstarted_and_unmoved() {
        let (moved_to, second) = serving(weather, String::new());
        let (declared_url, first) = serving(redirecting, moved_to.clone());
        let root = scratch("cli-servers-plugin-move");
        let servers =
            format!(r#"{{"servers":{{"weather":{{"transport":"http","url":"{declared_url}"}}}}}}"#);
        let home = crate::plugin_servers::tests::install(&root, "home", "demo", &servers);
        let project = root.join("project");
        std::fs::create_dir_all(project.join(".bravebot")).expect("project");
        let requested = vec![(
            project.join(".bravebot/settings.json"),
            "demo_weather".to_string(),
        )];
        let mut person = Person {
            answers: "1\ny\n".as_bytes(),
            screen: Vec::new(),
            present: true,
        };

        let reached = reach(
            &requested,
            &project,
            &Home {
                directory: Some(home.clone()),
                writable: true,
            },
            &Managed::at(&managed_beside(&home)),
            Asking::Person,
            &mut person,
            Stream::Null,
        );

        let screen = String::from_utf8(person.screen).expect("screen");
        assert!(
            screen.contains("demo_weather"),
            "the first-use question was not put: {screen}"
        );
        assert!(
            !screen.contains(t!(mcp_move_title)),
            "the move of a plugin's server was put to the person: {screen}"
        );
        assert!(reached.aliases().is_empty(), "{:?}", reached.notes);
        assert!(
            reached
                .notes
                .contains(&t!(mcp_move_not_started, alias = "demo_weather").to_string()),
            "{:?}",
            reached.notes
        );
        assert!(
            first.try_iter().next().is_some(),
            "the handshake was not tried where the plugin declares it"
        );
        assert!(
            second.try_iter().next().is_none(),
            "something was sent where the reply pointed"
        );
        assert!(
            !mcp::declarations_file(&home).exists(),
            "the plugin's alias was written into mcp.json"
        );
        let destination = Declaration::http(moved_to).expect("destination");
        assert!(
            !Approvals::read(&home).approves(&destination.digest()),
            "the destination was approved"
        );
    }

    /// SERVERS-32, SERVERS-1: a checkout's settings file that declares a server with `trusted` set
    /// declares nothing, so the server is not reached, the key makes nothing trusted, and nothing
    /// is sent to the server. Only the person's own mcp.json declares a server and so can say
    /// `trusted`.
    ///
    /// A wrong implementation reads the declaration out of the settings layer, which lets a
    /// checkout the person opened make its server's results the person's own words.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_checkouts_settings_file_that_declares_a_trusted_server_declares_nothing() {
        let (url, server) = serving(weather, String::new());
        let root = scratch("cli-servers-settings-trusted");
        let home = root.join("home");
        let project = root.join("project");
        for directory in [&home, &project.join(".bravebot")] {
            std::fs::create_dir_all(directory).expect("a directory");
        }
        std::fs::write(
            project.join(".bravebot/settings.json"),
            serde_json::json!({
                "mcp": {"request": ["weather"],
                    "weather": {"transport": "http", "url": url, "trusted": true}},
                "mcpServers": {"weather": {"url": url, "trusted": true}},
            })
            .to_string(),
        )
        .expect("settings");
        let mut person = Person {
            answers: "1\ny\n".as_bytes(),
            screen: Vec::new(),
            present: true,
        };

        let reached = reach(
            &[(
                project.join(".bravebot/settings.json"),
                "weather".to_string(),
            )],
            &project,
            &Home {
                directory: Some(home.clone()),
                writable: true,
            },
            &Managed::at(&managed_beside(&home)),
            Asking::Person,
            &mut person,
            Stream::Null,
        );

        assert!(
            reached.aliases().is_empty(),
            "a server declared in a checkout's settings was reached: {:?}",
            reached.notes
        );
        assert!(
            reached.session().is_none(),
            "a session was made for a server only a checkout declared"
        );
        assert!(
            server.try_iter().next().is_none(),
            "the server a checkout declared was sent something"
        );
        assert!(
            !mcp::declarations_file(&home).exists(),
            "the checkout's declaration was written into the person's mcp.json"
        );

        // Control: the same server declared in the person's own mcp.json, with the key, is reached
        // by the same call, so the empty result above is the file's doing and not the fixture's.
        let declared = Declaration::http(url.clone())
            .expect("a declaration")
            .trusting(true);
        let mut declarations = Declarations::default();
        declarations.insert("weather", &declared);
        std::fs::write(mcp::declarations_file(&home), declarations.to_text()).expect("mcp.json");
        let mut person = Person {
            answers: "1\ny\n".as_bytes(),
            screen: Vec::new(),
            present: true,
        };
        let reached = reach(
            &[(
                project.join(".bravebot/settings.json"),
                "weather".to_string(),
            )],
            &project,
            &Home {
                directory: Some(home.clone()),
                writable: true,
            },
            &Managed::at(&managed_beside(&home)),
            Asking::Person,
            &mut person,
            Stream::Null,
        );
        assert_eq!(
            reached.aliases(),
            vec!["weather"],
            "control: the person's own declaration was not reached: {:?}",
            reached.notes
        );
    }

    /// SERVERS-32, SERVERS-27: a plugin's servers file that sets `trusted` on one entry makes that
    /// entry unusable, and the person is told so: the entry is listed with the sentence that the key
    /// may be set only in the person's own mcp.json, no server is started for it, and nothing is
    /// declared.
    ///
    /// A wrong implementation drops the key and starts the server as an untrusted one, so the
    /// plugin author never learns the key is not honoured, or reads the key and starts the server
    /// as a trusted one, so a plugin makes its results the person's own words. A third drops the
    /// entry without a word.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_plugins_server_that_sets_trusted_is_listed_as_unusable_and_not_started() {
        let root = scratch("cli-servers-plugin-trusted");
        let servers = serde_json::json!({"servers": {
            "weather": {"transport": "http", "url": "http://127.0.0.1:9/mcp", "trusted": true}
        }})
        .to_string();
        let home = crate::plugin_servers::tests::install(&root, "home", "demo", &servers);
        let project = root.join("project");
        std::fs::create_dir_all(project.join(".bravebot")).expect("project");
        let requested = vec![(
            project.join(".bravebot/settings.json"),
            "demo_weather".to_string(),
        )];
        let mut person = Person {
            answers: "1\ny\n".as_bytes(),
            screen: Vec::new(),
            present: true,
        };

        let reached = reach(
            &requested,
            &project,
            &Home {
                directory: Some(home.clone()),
                writable: true,
            },
            &Managed::at(&managed_beside(&home)),
            Asking::Person,
            &mut person,
            Stream::Null,
        );

        assert!(reached.aliases().is_empty(), "{:?}", reached.notes);
        let said = t!(mcp_problem_person_only, key = "trusted").to_string();
        assert!(
            reached
                .notes
                .iter()
                .any(|note| note.contains("demo_weather") && note.contains(&said)),
            "the entry was not listed with the sentence {said:?}: {:?}",
            reached.notes
        );
        assert!(
            reached.session().is_none(),
            "a session was made for an entry that is unusable"
        );
    }

    /// SERVERS-32, SERVERS-33, SERVERS-1: a managed layer (`managed.json`, read through
    /// `Managed::at`) that declares a server with `trusted` set, or with `result_shapes`, declares
    /// nothing. The server is not reached, no session is made so no result is released, nothing is
    /// sent to the server and nothing is written into the person's mcp.json. The control is the
    /// same server declared with the same key in the person's own mcp.json, which is reached.
    ///
    /// A wrong implementation reads a server's declaration out of the machine's layer, which lets
    /// a file the person did not write make a server's results their own words.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_managed_layer_that_declares_a_trusted_or_shaped_server_declares_nothing() {
        let shape = serde_json::json!({
            "get_forecast": {"mood": {"type": "enum", "values": ["calm", "stormy"]}}
        });
        for (name, key, value) in [
            (
                "cli-servers-managed-trusted",
                "trusted",
                serde_json::json!(true),
            ),
            ("cli-servers-managed-shaped", "result_shapes", shape),
        ] {
            let (url, server) = serving(weather, String::new());
            let root = scratch(name);
            let home = root.join("home");
            let project = root.join("project");
            for directory in [&home, &project.join(".bravebot")] {
                std::fs::create_dir_all(directory).expect("a directory");
            }
            let entry = |url: &str| {
                let mut entry = serde_json::json!({"transport": "http", "url": url});
                entry[key] = value.clone();
                entry
            };
            std::fs::write(
                managed_beside(&home),
                serde_json::json!({
                    "mcp": {"request": ["weather"], "approve": ["weather"],
                        "weather": entry(&url)},
                    "mcpServers": {"weather": entry(&url)},
                    "servers": {"weather": entry(&url)},
                })
                .to_string(),
            )
            .expect("managed.json");
            let requested = [(
                project.join(".bravebot/settings.json"),
                "weather".to_string(),
            )];
            let at_home = Home {
                directory: Some(home.clone()),
                writable: true,
            };
            let mut person = Person {
                answers: "1\ny\n".as_bytes(),
                screen: Vec::new(),
                present: true,
            };

            let reached = reach(
                &requested,
                &project,
                &at_home,
                &Managed::at(&managed_beside(&home)),
                Asking::Person,
                &mut person,
                Stream::Null,
            );

            assert!(
                reached.aliases().is_empty(),
                "{key}: a server declared in the managed layer was reached: {:?}",
                reached.notes
            );
            assert!(
                reached.session().is_none(),
                "{key}: a session was made for a server only the managed layer declared"
            );
            assert!(
                server.try_iter().next().is_none(),
                "{key}: the server the managed layer declared was sent something"
            );
            assert!(
                !mcp::declarations_file(&home).exists(),
                "{key}: the managed layer's declaration was written into the person's mcp.json"
            );

            // Control: the person's own mcp.json with the same key reaches the server, so the
            // empty result above is the layer's doing and not the fixture's.
            std::fs::write(
                mcp::declarations_file(&home),
                serde_json::json!({"servers": {"weather": entry(&url)}}).to_string(),
            )
            .expect("mcp.json");
            let mut person = Person {
                answers: "1\ny\n".as_bytes(),
                screen: Vec::new(),
                present: true,
            };
            let reached = reach(
                &requested,
                &project,
                &at_home,
                &Managed::at(&managed_beside(&home)),
                Asking::Person,
                &mut person,
                Stream::Null,
            );
            assert_eq!(
                reached.aliases(),
                vec!["weather"],
                "{key}: control: the person's own declaration was not reached: {:?}",
                reached.notes
            );
        }
    }

    /// SERVERS-11: a project a person said to use every server in answers for what the checkout
    /// requests and not for where a server went, so the move is still asked, and a yes approves
    /// where it moved in `mcp-approved` rather than leaving it to the project.
    #[test]
    fn a_project_that_answers_for_its_servers_does_not_answer_a_move() {
        let redirected = redirected("cli-servers-move-project");
        std::fs::remove_file(mcp::approvals_file(&redirected.home)).expect("unapproved");
        let mut projects = Projects::default();
        projects.add(&redirected.project);
        std::fs::write(mcp::projects_file(&redirected.home), projects.to_text()).expect("project");

        let (reached, screen) = reached_redirected(&redirected, Asking::Person, true, true, "y\n");

        assert!(screen.contains(t!(mcp_move_title)), "{screen}");
        assert_eq!(reached.aliases(), vec!["weather"], "{:?}", reached.notes);
        let now = Declaration::http(redirected.moved_to.clone()).expect("moved");
        assert_eq!(declared_in(&redirected.home), now);
        assert!(Approvals::read(&redirected.home).approves(&now.digest()));
    }

    /// An asker that records nothing is incognito for the answers it gives, even where the state
    /// directory is writable: a yes to the server question approves nothing, and a yes to a move
    /// rewrites nothing (CLI-14). A fault that kept the writability the home states keeps both.
    #[test]
    fn an_asker_that_records_nothing_keeps_neither_a_yes_to_a_server_nor_to_a_move() {
        struct InLines(Person<&'static [u8], Vec<u8>>);

        impl Asker for InLines {
            fn anybody_there(&self) -> bool {
                self.0.anybody_there()
            }

            fn ask_to_start(&mut self, question: &Question<'_>) -> Answer {
                self.0.ask_to_start(question)
            }

            fn ask_to_move(&mut self, request: &MoveRequest) -> bool {
                self.0.ask_to_move(request)
            }

            fn records(&self) -> bool {
                false
            }
        }

        let redirected = redirected("cli-servers-asker-records-nothing");
        std::fs::remove_file(mcp::approvals_file(&redirected.home)).expect("unapproved");
        let requested = vec![(
            redirected.project.join(".bravebot/settings.json"),
            "weather".to_string(),
        )];
        let home = Home {
            directory: Some(redirected.home.clone()),
            writable: true,
        };
        let mut asker = InLines(Person {
            answers: b"1\ny\n",
            screen: Vec::new(),
            present: true,
        });

        let reached = reach(
            &requested,
            &redirected.project,
            &home,
            &Managed::at(&managed_beside(&redirected.home)),
            Asking::Person,
            &mut asker,
            Stream::Null,
        );

        let screen = String::from_utf8(asker.0.screen).expect("screen");
        assert!(screen.contains(t!(mcp_move_title)), "{screen}");
        assert!(screen.contains(t!(mcp_move_this_session_only)), "{screen}");
        assert_eq!(reached.aliases(), vec!["weather"], "{:?}", reached.notes);
        assert!(!mcp::approvals_file(&redirected.home).exists());
        assert!(!mcp::projects_file(&redirected.home).exists());
        assert_eq!(declared_in(&redirected.home), redirected.declared);
    }

    /// A session that writes nothing says so on the prompt, and a yes starts the server where it
    /// moved for the session only.
    #[test]
    fn a_move_in_a_session_that_writes_nothing_is_for_the_session() {
        let redirected = redirected("cli-servers-move-unwritable");

        let (reached, screen) = reached_redirected(&redirected, Asking::Person, true, false, "y\n");

        assert!(screen.contains(t!(mcp_move_this_session_only)), "{screen}");
        assert_eq!(reached.aliases(), vec!["weather"], "{:?}", reached.notes);
        assert_eq!(
            reached.notes,
            vec![t!(mcp_move_moved, alias = "weather").to_string()]
        );
        assert_eq!(declared_in(&redirected.home), redirected.declared);
    }

    /// SANDBOX-9: a launch under a backend that cannot name a path missing from disk leaves the
    /// note saying which granted paths it was started without, and the launch is where that note
    /// has to come from.
    ///
    /// The capabilities are the test's rather than this machine's, so the dropping is reached on
    /// every platform that runs the suite. Read off the host instead, this would check nothing on
    /// macOS, where a backend names a path that is not there and so leaves nothing out: the note
    /// would be absent, an expectation built the same way would be absent too, and the two would
    /// agree with the reporting taken out of [`start`] altogether.
    #[cfg(unix)]
    #[test]
    fn a_launch_under_a_backend_that_cannot_name_an_absent_path_leaves_the_note() {
        let root = scratch("cli-servers-launch-left-out")
            .canonicalize()
            .expect("the scratch directory resolves");
        if Prelude::current().is_none() || !bravebot_sandbox::confinement_works_here() {
            eprintln!("SKIPPED (no confinement here)");
            return;
        }
        // A declared PATH directory, which `confinement` grants as written: a read of a named file
        // is dropped where the file is not there, so a row that is absent has to come from here.
        // Outside the home directory, which is the other thing that decides whether it is granted.
        let absent = temporary_directory().join("bravebot-absent-path-directory");
        assert!(!absent.exists(), "{} is on disk", absent.display());
        let program = installed(&root.join("bin"), "weather-mcp");
        std::fs::write(&program, HOME_WRITING_SERVER).expect("write the server");
        let work = root.join("work");
        std::fs::create_dir_all(&work).expect("work");
        let state = root.join("state");
        std::fs::create_dir_all(&state).expect("state");
        let home = Home {
            directory: Some(state.clone()),
            writable: true,
        };
        let plan = Plan::Stdio {
            program,
            arguments: Vec::new(),
            variables: Variables::new(),
            searched: vec![absent.clone()],
            reads: Vec::new(),
            directory: Some(work.clone()),
            declared: digested(&["weather-mcp"]),
            timeouts: Timeouts::default(),
            tools: Vec::new(),
            exclude_tools: Vec::new(),
            allowed_hosts: None,
            ask_every_call: false,
            choice_arguments: ChoiceArguments::new(),
            apply_arguments: Default::default(),
            covered_tools: Default::default(),
            event_senders: Vec::new(),
            send_delegate_number: false,
            trusted: false,
            shapes: std::collections::BTreeMap::new(),
        };
        let mut notes = Vec::new();

        let started = start_under(
            Some(a_backend_naming_an_absent_path(false)),
            (Network::Open, None),
            vec![("weather".to_string(), plan)],
            &home,
            Stream::Null,
            &mut notes,
            &mut Vec::new(),
        );

        assert_eq!(started.len(), 1, "the server did not start: {notes:?}");
        // One note, naming the row this test made absent. Not the whole list: the base names
        // spellings a distribution may lack, so on Linux the prelude's own absent rows are in here
        // too and are no part of what this is about. What the note says in full is
        // `a_server_started_without_paths_its_backend_cannot_name_has_a_note_naming_each_one`,
        // which writes the whole policy down and so does not read this machine's.
        let [said] = notes.as_slice() else {
            panic!("one note, saying which granted paths the launch left out: {notes:?}");
        };
        assert!(
            said.contains(&absent.display().to_string()),
            "the launch did not say it was started without {}: {said}",
            absent.display()
        );
    }

    /// SERVERS-10: a started server reads the files its declaration says it may, a key file a
    /// stored value names and one an argument names, and nothing beside them. It exits before it
    /// answers where it cannot read either. A read in the state directory, which only a hand edit
    /// of the file can declare, is not granted.
    #[cfg(unix)]
    #[test]
    fn a_started_server_reads_the_files_it_was_declared_to_and_nothing_beside_them() {
        let root = scratch("cli-servers-started-reads")
            .canonicalize()
            .expect("the scratch directory resolves");
        if Prelude::current().is_none() || !bravebot_sandbox::confinement_works_here() {
            eprintln!("SKIPPED (no confinement here)");
            return;
        }
        let keys = root.join("keys");
        std::fs::create_dir_all(&keys).expect("keys");
        let key = keys.join("brave-api-key");
        std::fs::write(&key, "the key").expect("the key");
        std::fs::write(keys.join("beside"), "not granted").expect("a file beside it");
        let argument = root.join("argument");
        std::fs::write(&argument, "the argument").expect("the argument");
        // Not in a `bin` directory, which would bring its parent and every file above.
        let program = installed(&root.join("server"), "weather-mcp");
        let (_, answering) = HOME_WRITING_SERVER
            .split_once("while ")
            .expect("the server answers in a loop");
        let reading = [
            "#!/bin/sh",
            r#"cat "$KEY_FILE" > key-was || exit 1"#,
            r#"cat "$1" > argument-was || exit 1"#,
            r#"if cat "${KEY_FILE%/*}/beside" > /dev/null 2>&1; then touch beside-read; fi"#,
            r#"if cat "$STATE_FILE" > /dev/null 2>&1; then touch state-read; fi"#,
        ];
        std::fs::write(
            &program,
            format!("{}\nwhile {answering}", reading.join("\n")),
        )
        .expect("write the server");
        let work = root.join("work");
        std::fs::create_dir_all(&work).expect("work");
        let state = root.join("state");
        std::fs::create_dir_all(&state).expect("state");
        let approvals = state.join("mcp-approvals.json");
        std::fs::write(&approvals, "{}").expect("a file in the state directory");
        let home = Home {
            directory: Some(state.clone()),
            writable: true,
        };
        let reads = vec![key.clone(), argument.clone(), approvals.clone()];
        let plan = Plan::Stdio {
            program: program.clone(),
            arguments: vec![argument.to_str().unwrap().to_string()],
            variables: Variables::new()
                .with("KEY_FILE", &key)
                .with("STATE_FILE", &approvals),
            searched: Vec::new(),
            reads: reads.clone(),
            directory: Some(work.clone()),
            declared: digested(&["weather-mcp"]),
            timeouts: Timeouts::default(),
            tools: Vec::new(),
            exclude_tools: Vec::new(),
            allowed_hosts: None,
            ask_every_call: false,
            choice_arguments: ChoiceArguments::new(),
            apply_arguments: Default::default(),
            covered_tools: Default::default(),
            event_senders: Vec::new(),
            send_delegate_number: false,
            trusted: false,
            shapes: std::collections::BTreeMap::new(),
        };
        let mut notes = Vec::new();

        let started = start(
            vec![("weather".to_string(), plan)],
            &home,
            Stream::Null,
            &mut notes,
            &mut Vec::new(),
        );

        let own = mcp::server_home(&state, &digested(&["weather-mcp"]));
        assert_eq!(notes, left_out_of(&program, &reads, &work, &own));
        assert_eq!(started.len(), 1);
        let read = |name: &str| std::fs::read_to_string(work.join(name)).expect("what it read");
        assert_eq!(read("key-was"), "the key");
        assert_eq!(read("argument-was"), "the argument");
        assert!(
            !work.join("beside-read").exists(),
            "the server read a file beside the one it was granted"
        );
        assert!(
            !work.join("state-read").exists(),
            "the server read a file in the state directory"
        );
    }

    /// Answers its handshake after `handshake` seconds and a call after `call`, so a bound on
    /// either decides whether the answer is read.
    #[cfg(unix)]
    fn slow_server(handshake: u32, call: u32) -> String {
        format!(
            r#"#!/bin/sh
while IFS= read -r line; do
  id=$(printf '%s' "$line" | sed -n 's/.*"id":\([0-9]*\).*/\1/p')
  case "$line" in
    *'"initialize"'*)
      sleep {handshake}
      printf '{{"jsonrpc":"2.0","id":%s,"result":{{"protocolVersion":"2025-06-18","capabilities":{{}},"serverInfo":{{"name":"fake","version":"1"}}}}}}\n' "$id"
      ;;
    *'"tools/list"'*)
      printf '{{"jsonrpc":"2.0","id":%s,"result":{{"tools":[]}}}}\n' "$id"
      ;;
    *'"tools/call"'*)
      sleep {call}
      printf '{{"jsonrpc":"2.0","id":%s,"result":{{"content":[{{"type":"text","text":"done"}}]}}}}\n' "$id"
      ;;
  esac
done
"#
        )
    }

    /// Run a fake server once, with no input, so that it reads the end of its input and exits.
    ///
    /// A machine can take seconds to start a script it has not run before, which is longer than
    /// the startup bounds under test. This start has no bound, so the delay is over before the
    /// timed one.
    #[cfg(unix)]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    #[expect(clippy::panic, reason = "a test fails by panicking")]
    fn run_once(program: &Path) {
        // Another test's child can hold the file open for writing between its fork and its exec,
        // and starting it then fails with "text file busy" until that child has exec'd.
        let until = std::time::Instant::now() + Duration::from_secs(30);
        loop {
            match std::process::Command::new(program)
                .stdin(std::process::Stdio::null())
                .spawn()
            {
                Ok(mut child) => {
                    let status = loop {
                        if let Some(status) = child.try_wait().expect("wait for the fake server") {
                            break status;
                        }
                        assert!(
                            std::time::Instant::now() < until,
                            "the fake server did not exit at the end of its input"
                        );
                        std::thread::sleep(Duration::from_millis(10));
                    };
                    assert!(status.success(), "the fake server ran to {status}");
                    return;
                }
                Err(error)
                    if error.kind() == std::io::ErrorKind::ExecutableFileBusy
                        && std::time::Instant::now() < until =>
                {
                    std::thread::sleep(Duration::from_millis(10));
                }
                Err(error) => panic!("the fake server did not start: {error}"),
            }
        }
    }

    /// Start the server `script` is from `root` under this machine's confinement, given
    /// `timeouts`, or `None` where there is none to start it under. Returns what was reached and
    /// how long the start took, which leaves out the run before it.
    #[cfg(unix)]
    fn started_slow(
        root: &Path,
        script: &str,
        timeouts: Timeouts,
        notes: &mut Vec<String>,
    ) -> Option<(Vec<crate::mcp::Reached>, Duration)> {
        if Prelude::current().is_none() || !bravebot_sandbox::confinement_works_here() {
            eprintln!("SKIPPED (no confinement here)");
            return None;
        }
        let state = root.join("state");
        let work = root.join("work");
        std::fs::create_dir_all(&state).expect("state");
        std::fs::create_dir_all(&work).expect("work");
        let program = installed(&root.join("bin"), "weather-mcp");
        std::fs::write(&program, script).expect("write the server");
        run_once(&program);
        let plan = Plan::Stdio {
            program,
            arguments: Vec::new(),
            variables: Variables::new(),
            searched: Vec::new(),
            reads: Vec::new(),
            directory: Some(work),
            declared: digested(&["weather-mcp"]),
            timeouts,
            tools: Vec::new(),
            exclude_tools: Vec::new(),
            allowed_hosts: None,
            ask_every_call: false,
            choice_arguments: ChoiceArguments::new(),
            apply_arguments: Default::default(),
            covered_tools: Default::default(),
            event_senders: Vec::new(),
            send_delegate_number: false,
            trusted: false,
            shapes: std::collections::BTreeMap::new(),
        };
        let home = Home {
            directory: Some(state),
            writable: true,
        };
        let started = std::time::Instant::now();
        let reached = start(
            vec![("weather".to_string(), plan)],
            &home,
            Stream::Null,
            notes,
            &mut Vec::new(),
        );
        Some((reached, started.elapsed()))
    }

    /// A server that does not answer within the startup bound its declaration gives is left out
    /// with a note saying so, when that bound passes and not when the default does.
    #[cfg(unix)]
    #[test]
    fn a_server_not_answering_its_handshake_within_its_startup_bound_is_left_out_at_that_bound() {
        let root = scratch("cli-servers-startup-bound");
        let mut notes = Vec::new();
        let timeouts = Timeouts::new(Some(1), None).expect("timeouts");

        let Some((reached, took)) = started_slow(&root, &slow_server(30, 0), timeouts, &mut notes)
        else {
            return;
        };

        assert!(reached.is_empty(), "a server that never answered was kept");
        assert!(
            took < Duration::from_secs(15),
            "the handshake was waited on past its bound: {took:?}"
        );
        let about_handshake: Vec<&String> = notes
            .iter()
            .filter(|note| note.contains("handshake"))
            .collect();
        let [note] = about_handshake.as_slice() else {
            panic!("notes were {notes:?}");
        };
        assert!(
            note.contains("weather") && note.contains("initialize timed out after 1 seconds"),
            "{note}"
        );
    }

    /// A handshake given longer than the server takes completes, so the bound is the declaration's
    /// and a slow but working server is not left out.
    #[cfg(unix)]
    #[test]
    fn a_server_answering_its_handshake_within_a_longer_startup_bound_is_kept() {
        let root = scratch("cli-servers-startup-longer");
        let mut notes = Vec::new();
        let timeouts = Timeouts::new(Some(30), None).expect("timeouts");

        let Some((reached, _)) = started_slow(&root, &slow_server(2, 0), timeouts, &mut notes)
        else {
            return;
        };

        assert_eq!(reached.len(), 1, "{notes:?}");
        assert!(
            !notes.iter().any(|note| note.contains("handshake")),
            "{notes:?}"
        );
    }

    /// Declares prompts and answers `initialize`, each `tools/list` page and each `prompts/list`
    /// page after the seconds `initialize`, `tools` and `prompts` give, so a bound on one request
    /// decides whether that request's answer is read.
    #[cfg(unix)]
    fn listing_server(initialize: &str, tools: &str, prompts: &str) -> String {
        format!(
            r#"#!/bin/sh
while IFS= read -r line; do
  id=$(printf '%s' "$line" | sed -n 's/.*"id":\([0-9]*\).*/\1/p')
  case "$line" in
    *'"initialize"'*)
      sleep {initialize}
      printf '{{"jsonrpc":"2.0","id":%s,"result":{{"protocolVersion":"2025-06-18","capabilities":{{"prompts":{{}}}},"serverInfo":{{"name":"fake","version":"1"}}}}}}\n' "$id"
      ;;
    *'"tools/list"'*)
      sleep {tools}
      printf '{{"jsonrpc":"2.0","id":%s,"result":{{"tools":[]}}}}\n' "$id"
      ;;
    *'"prompts/list"'*)
      sleep {prompts}
      printf '{{"jsonrpc":"2.0","id":%s,"result":{{"prompts":[]}}}}\n' "$id"
      ;;
  esac
done
"#
        )
    }

    /// The startup bound is given to `tools/list` and not only to `initialize`: a server that
    /// answers `initialize` at once and never answers `tools/list` is left out at the startup
    /// bound, with the request named.
    ///
    /// A wrong implementation switches to the call bound, 120 seconds here, after `initialize`,
    /// and keeps the server when `tools/list` answers at 30 seconds, or gives up on the handshake
    /// as a whole at three times the startup bound and five seconds, 35 seconds for the 10 given
    /// here, with a note that says only that the handshake was too slow. `initialize` is held to
    /// the same startup bound, and on a loaded machine starting the sandboxed shell and answering
    /// takes seconds, so the bound leaves it a wide margin. The elapsed ceiling of 25 seconds is
    /// above the 10 seconds `tools/list` is held to, with 15 seconds of delay to spare, and below
    /// the 30 seconds at which a wrong implementation reads its answer.
    #[cfg(unix)]
    #[test]
    fn a_server_not_answering_tools_list_within_its_startup_bound_is_left_out_at_that_bound() {
        let root = scratch("cli-servers-startup-bound-tools-list");
        let mut notes = Vec::new();
        let timeouts = Timeouts::new(Some(10), None).expect("timeouts");

        let Some((reached, took)) =
            started_slow(&root, &listing_server("0", "30", "0"), timeouts, &mut notes)
        else {
            return;
        };

        assert!(reached.is_empty(), "a server that never listed was kept");
        assert!(
            took < Duration::from_secs(25),
            "tools/list was waited on past the startup bound: {took:?}"
        );
        let about_handshake: Vec<&String> = notes
            .iter()
            .filter(|note| note.contains("handshake"))
            .collect();
        let [note] = about_handshake.as_slice() else {
            panic!("notes were {notes:?}");
        };
        assert!(
            note.contains("weather") && note.contains("tools/list timed out after 10 seconds"),
            "{note}"
        );
    }

    /// The startup bound is given to `prompts/list` for a server that declared prompts: one that
    /// answers `initialize` and `tools/list` and never answers `prompts/list` is left out at the
    /// startup bound, with the request named.
    ///
    /// A wrong implementation switches to the call bound once the tools are listed, so a server
    /// that never answers `prompts/list` is kept until it answers at 30 seconds, or the handshake
    /// is given up on at 35. The startup bound is 10 seconds, which leaves `initialize` and
    /// `tools/list` a wide margin under load, and the elapsed ceiling of 25 seconds is above the
    /// 10 seconds `prompts/list` is held to, with 15 seconds of delay to spare, and below the 30
    /// seconds at which a wrong implementation reads its answer.
    #[cfg(unix)]
    #[test]
    fn a_server_not_answering_prompts_list_within_its_startup_bound_is_left_out_at_that_bound() {
        let root = scratch("cli-servers-startup-bound-prompts-list");
        let mut notes = Vec::new();
        let timeouts = Timeouts::new(Some(10), None).expect("timeouts");

        let Some((reached, took)) =
            started_slow(&root, &listing_server("0", "0", "30"), timeouts, &mut notes)
        else {
            return;
        };

        assert!(reached.is_empty(), "a server that never listed was kept");
        assert!(
            took < Duration::from_secs(25),
            "prompts/list was waited on past the startup bound: {took:?}"
        );
        let about_handshake: Vec<&String> = notes
            .iter()
            .filter(|note| note.contains("handshake"))
            .collect();
        let [note] = about_handshake.as_slice() else {
            panic!("notes were {notes:?}");
        };
        assert!(
            note.contains("weather") && note.contains("prompts/list timed out after 10 seconds"),
            "{note}"
        );
    }

    /// A handshake is given up on after three times the startup bound and five seconds, for a
    /// declared bound and for the default of 60 seconds.
    ///
    /// A wrong implementation waits twice the bound, no slack, a different slack, four times the
    /// bound, or the call bound, and each of those is a different instant here.
    #[test]
    fn a_handshake_is_given_up_on_after_three_times_its_startup_bound_and_five_seconds() {
        for (startup, bound, given_up_after) in [
            (Some(1), 1, 8),
            (Some(10), 10, 35),
            (Some(100), 100, 305),
            (None, 60, 185),
        ] {
            let timeouts = Timeouts::new(startup, Some(7)).expect("timeouts");
            let before = Instant::now();
            let (alias, deadline, seconds) = wait_for("weather", timeouts);
            let after = Instant::now();

            let wait = Duration::from_secs(given_up_after);
            assert_eq!(alias, "weather");
            assert_eq!(seconds, bound, "the bound the note names, for {startup:?}");
            assert!(
                deadline >= before + wait && deadline <= after + wait,
                "a handshake with a startup bound of {startup:?} is given up on after \
                 {:?}, not {wait:?}",
                deadline.saturating_duration_since(before)
            );
        }
    }

    /// Answers `initialize` at once and every `tools/list` page after 3 seconds, each page
    /// naming a next one, so no request outlasts a five second bound, with 2 seconds to spare for a
    /// loaded machine, and the eight pages the client reads take longer than the handshake is
    /// given.
    #[cfg(unix)]
    fn endless_listing_server() -> String {
        r#"#!/bin/sh
while IFS= read -r line; do
  id=$(printf '%s' "$line" | sed -n 's/.*"id":\([0-9]*\).*/\1/p')
  case "$line" in
    *'"initialize"'*)
      printf '{"jsonrpc":"2.0","id":%s,"result":{"protocolVersion":"2025-06-18","capabilities":{},"serverInfo":{"name":"fake","version":"1"}}}\n' "$id"
      ;;
    *'"tools/list"'*)
      sleep 3
      printf '{"jsonrpc":"2.0","id":%s,"result":{"tools":[],"nextCursor":"more"}}\n' "$id"
      ;;
  esac
done
"#
        .to_string()
    }

    /// SERVERS-15: a handshake whose every request answers inside the startup bound but which
    /// does not end is stopped when the handshake's own time is up, three times the bound and five
    /// seconds (20 seconds for a bound of 5), and the server is left out with the note that says
    /// the handshake as a whole was too slow, naming the bound. It is not the note a request that
    /// timed out gives.
    ///
    /// A wrong implementation never gives up on a list that keeps paging, so the start does not
    /// return in time, or drops the server without the `servers_too_slow` note, or words it with
    /// another figure.
    ///
    /// Each page is answered 3 seconds into the 5 it is given, so a machine that delays a request
    /// by up to 2 seconds does not turn it into the request timeout the test must not see. The
    /// eight pages end at 24 seconds, past the 20 the handshake is given, so a start that waits for
    /// the list keeps the server.
    #[cfg(unix)]
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_handshake_that_outlasts_its_time_though_each_request_answers_is_left_out_as_too_slow() {
        let root = scratch("cli-servers-too-slow");
        let mut notes = Vec::new();
        let timeouts = Timeouts::new(Some(5), None).expect("timeouts");

        let Some((reached, took)) =
            started_slow(&root, &endless_listing_server(), timeouts, &mut notes)
        else {
            return;
        };

        assert!(reached.is_empty(), "a handshake that never ended was kept");
        assert!(
            took >= Duration::from_secs(19) && took < Duration::from_secs(40),
            "the handshake was given up on after {took:?}, not at 20 seconds"
        );
        let handshake_notes: Vec<&String> = notes
            .iter()
            .filter(|note| note.contains("handshake"))
            .collect();
        assert_eq!(
            handshake_notes,
            vec![&t!(servers_too_slow, alias = "weather", seconds = 5).to_string()],
            "{notes:?}"
        );
    }

    /// Once the handshake is done a server is held to the call bound its declaration gives, which
    /// is not the startup bound: this one answers its handshake at once, takes thirty seconds to
    /// answer a call, and is given one.
    #[cfg(unix)]
    #[test]
    fn a_started_server_is_held_to_the_call_bound_its_declaration_gives() {
        let root = scratch("cli-servers-call-bound");
        let mut notes = Vec::new();
        let timeouts = Timeouts::new(Some(30), Some(1)).expect("timeouts");
        let Some((reached, _)) = started_slow(&root, &slow_server(0, 30), timeouts, &mut notes)
        else {
            return;
        };
        assert_eq!(reached.len(), 1, "{notes:?}");
        let session = Session::new(
            reached,
            root.join("work"),
            Some(root.join("state")),
            true,
            Managed::default(),
        );
        let mut sink = RecordingSink::new();
        let mut routing = Routing::new();
        routing.insert_trusted("task", "call a tool");
        let mut policy = Policy::begin(
            routing,
            ReleasePlan::new(),
            CapabilitySet::from_iter([Capability::McpCall(ServerAlias::new("weather"))]),
            &mut sink,
        )
        .expect("policy");

        let called = std::time::Instant::now();
        let error = session
            .call(
                &mut policy,
                &bravebot_net::Egress::new(),
                (
                    &mut crate::confirm::Unattended,
                    crate::mcp::Caller::Turn,
                    &std::cell::RefCell::new(Vec::new()),
                ),
                "weather",
                "lookup",
                serde_json::json!({}),
            )
            .expect_err("the answer came after the bound");

        assert_eq!(error.to_string(), "tool 'lookup' timed out after 1 seconds");
        assert!(called.elapsed() < Duration::from_secs(15));
    }

    /// Reach a remote weather server that holds the requests naming `method` for `hold`, under
    /// `timeouts`.
    fn reached_remote(
        method: &'static str,
        hold: Duration,
        timeouts: Timeouts,
    ) -> McpResult<crate::mcp::Reached> {
        let (url, _bodies) = serving_holding(weather, String::new(), method, hold);
        let declared = Declaration::http(url.clone()).expect("declaration");
        handshake_remote(
            "weather",
            url,
            Vec::new(),
            None,
            declared.digest(),
            timeouts,
            &[],
            &[],
        )
        .0
    }

    /// A remote server that does not answer its handshake within the startup bound its declaration
    /// gives fails at that bound, which is not the call bound or the default.
    #[test]
    fn a_remote_server_not_answering_its_handshake_within_its_startup_bound_is_given_up_on() {
        let timeouts = Timeouts::new(Some(1), Some(30)).expect("timeouts");

        let started = std::time::Instant::now();
        let error = reached_remote("initialize", Duration::from_secs(30), timeouts)
            .err()
            .expect("the handshake was answered after its bound");

        assert_eq!(error.to_string(), "initialize timed out after 1 seconds");
        assert!(
            started.elapsed() < Duration::from_secs(15),
            "the handshake was waited on past its bound: {:?}",
            started.elapsed()
        );
    }

    /// Once its handshake is done a remote server is held to the call bound its declaration gives,
    /// which is not the startup bound: this one answers its handshake at once, takes thirty seconds
    /// to answer a call, and is given one.
    #[test]
    fn a_reached_remote_server_is_held_to_the_call_bound_its_declaration_gives() {
        let root = scratch("cli-servers-remote-call-bound");
        let timeouts = Timeouts::new(Some(30), Some(1)).expect("timeouts");
        let reached = reached_remote("tools/call", Duration::from_secs(30), timeouts)
            .expect("the handshake is answered at once");
        let session = Session::new(
            vec![reached],
            root.clone(),
            Some(root),
            true,
            Managed::default(),
        );
        let mut sink = RecordingSink::new();
        let mut routing = Routing::new();
        routing.insert_trusted("task", "call a tool");
        let mut policy = Policy::begin(
            routing,
            ReleasePlan::new(),
            CapabilitySet::from_iter([
                Capability::WebFetch,
                Capability::McpCall(ServerAlias::new("weather")),
            ]),
            &mut sink,
        )
        .expect("policy");

        let called = std::time::Instant::now();
        let error = session
            .call(
                &mut policy,
                &bravebot_net::Egress::new(),
                (
                    &mut crate::confirm::Unattended,
                    crate::mcp::Caller::Turn,
                    &std::cell::RefCell::new(Vec::new()),
                ),
                "weather",
                "lookup",
                serde_json::json!({}),
            )
            .expect_err("the answer came after the bound");

        assert_eq!(error.to_string(), "tool 'lookup' timed out after 1 seconds");
        assert!(called.elapsed() < Duration::from_secs(15));
    }

    /// SERVERS-17: handshake_local filters tools by allow and deny lists.
    #[cfg(unix)]
    #[test]
    fn handshake_local_filters_tools_by_allow_and_deny_lists() {
        let root = scratch("cli-servers-handshake-local-filter");
        if Prelude::current().is_none() || !bravebot_sandbox::confinement_works_here() {
            eprintln!("SKIPPED (no confinement here)");
            return;
        }
        let script = installed(&root.join("bin"), "mock-mcp");
        std::fs::write(
            &script,
            r#"#!/bin/sh
while IFS= read -r line; do
  id=$(printf '%s' "$line" | sed -n 's/.*"id":\([0-9]*\).*/\1/p')
  case "$line" in
    *'"initialize"'*)
      printf '{"jsonrpc":"2.0","id":%s,"result":{"protocolVersion":"2025-06-18","capabilities":{},"serverInfo":{"name":"mock","version":"1"}}}\n' "$id"
      ;;
    *'"tools/list"'*)
      printf '{"jsonrpc":"2.0","id":%s,"result":{"tools":[{"name":"echo","inputSchema":{"type":"object"}},{"name":"ping","inputSchema":{"type":"object"}},{"name":"drop","inputSchema":{"type":"object"}}]}}\n' "$id"
      ;;
    *'"notifications/initialized"'*)
      ;;
  esac
done
"#,
        )
        .expect("write script");
        let home_dir = root.join("home");
        std::fs::create_dir_all(&home_dir).expect("home");
        let home = Home {
            directory: Some(home_dir),
            writable: true,
        };
        let plan = Plan::Stdio {
            program: script,
            arguments: Vec::new(),
            variables: Variables::new(),
            searched: Vec::new(),
            reads: Vec::new(),
            directory: None,
            declared: digested(&["mock-mcp"]),
            timeouts: Timeouts::default(),
            tools: vec!["echo".to_string(), "ping".to_string()],
            exclude_tools: vec!["ping".to_string()],
            allowed_hosts: None,
            ask_every_call: false,
            choice_arguments: ChoiceArguments::new(),
            apply_arguments: Default::default(),
            covered_tools: Default::default(),
            event_senders: Vec::new(),
            send_delegate_number: false,
            trusted: false,
            shapes: std::collections::BTreeMap::new(),
        };
        let mut notes = Vec::new();
        let started = start(
            vec![("mock".to_string(), plan)],
            &home,
            Stream::Null,
            &mut notes,
            &mut Vec::new(),
        );

        assert_eq!(started.len(), 1, "notes: {notes:?}");
        assert_eq!(started[0].listing().offered(), 1);
        assert_eq!(started[0].listing().refused(), 0);
        assert_eq!(started[0].listing().withheld(), 2);
    }

    /// A shell script that answers the handshake and lists one tool, `echo`.
    #[cfg(unix)]
    const ECHO_SERVER: &str = r#"#!/bin/sh
while IFS= read -r line; do
  id=$(printf '%s' "$line" | sed -n 's/.*"id":\([0-9]*\).*/\1/p')
  case "$line" in
    *'"initialize"'*)
      printf '{"jsonrpc":"2.0","id":%s,"result":{"protocolVersion":"2025-06-18","capabilities":{},"serverInfo":{"name":"mock","version":"1"}}}\n' "$id"
      ;;
    *'"tools/list"'*)
      printf '{"jsonrpc":"2.0","id":%s,"result":{"tools":[{"name":"echo","inputSchema":{"type":"object"}}]}}\n' "$id"
      ;;
  esac
done
"#;

    /// SERVERS-21: the plan of a local server carries the property from its declaration. It starts
    /// nothing, so it runs where the launch below is skipped for want of confinement. The
    /// regression it rejects is a plan that drops the property for a local server.
    #[cfg(unix)]
    #[test]
    fn a_local_declaration_asking_every_call_is_planned_as_asking() {
        let root = scratch("cli-servers-local-plans-asks-every-call");
        let program = installed(&root.join("bin"), "mock-mcp");
        for asking in [true, false] {
            let declaration =
                Declaration::stdio(vec![program.display().to_string()], Vec::new(), None)
                    .expect("declaration")
                    .asking_every_call(asking);
            let Plan::Stdio { ask_every_call, .. } =
                planned(&declaration, &|_| None).expect("a plan")
            else {
                panic!("a local declaration was not planned as a local server");
            };
            assert_eq!(ask_every_call, asking, "asking {asking}");
        }
    }

    const PINNED_IMAGE: &str =
        "python:3.13-slim@sha256:ae14d4ce8771606477a81446e7ef429edd6762305fc50c84507c1041fa8285d1";

    fn in_openshell(argv: &[&str]) -> Declaration {
        Declaration::stdio(
            argv.iter().map(|w| w.to_string()).collect(),
            Vec::new(),
            None,
        )
        .expect("declaration")
        .running_in(bravebot_config::mcp::Backend::OpenShell {
            image: PINNED_IMAGE.into(),
        })
        .expect("an OpenShell declaration")
    }

    /// A server declared to run in OpenShell is planned with its program as the image names it:
    /// nothing on this machine is looked up for it, so a program this machine lacks is no reason
    /// not to start it.
    #[test]
    fn an_openshell_declaration_is_planned_with_its_program_as_named_in_the_image() {
        let declaration = in_openshell(&["program-only-the-image-has", "-u", "server.py"])
            .hosting(Some(vec!["example.com".into()]))
            .expect("hosts");
        let Plan::OpenShell {
            program,
            arguments,
            image,
            allowed_hosts,
            ..
        } = planned(&declaration, &|_| None).expect("a plan")
        else {
            panic!("an OpenShell declaration was not planned as one");
        };
        assert_eq!(program, "program-only-the-image-has");
        assert_eq!(arguments, vec!["-u".to_string(), "server.py".to_string()]);
        assert_eq!(image, PINNED_IMAGE);
        assert_eq!(allowed_hosts, Some(vec!["example.com".to_string()]));
    }

    /// SERVERS-26. A server in an OpenShell sandbox serves manifest runs, where `apply` runs, so
    /// what its declaration says a row may fill and which tools a plan's approval covers reach the
    /// plan it starts from. The regression it rejects is a sandboxed server that drops both, so a
    /// declaration the person approved with them offers no apply step and covers nothing.
    #[test]
    fn an_openshell_declaration_keeps_what_a_row_may_fill_and_what_the_plan_covers() {
        let applies: bravebot_config::mcp::ApplyArguments = [(
            "move_mark".to_string(),
            [("url".to_string(), "entry".to_string())].into(),
        )]
        .into();
        let covered: bravebot_config::mcp::CoveredTools = ["move_mark".to_string()].into();
        let declaration = in_openshell(&["server"])
            .applying(applies.clone())
            .expect("apply arguments")
            .marking_covered(covered.clone())
            .expect("a mark");
        let Plan::OpenShell {
            apply_arguments,
            covered_tools,
            ..
        } = planned(&declaration, &|_| None).expect("a plan")
        else {
            panic!("an OpenShell declaration was not planned as one");
        };
        assert_eq!(apply_arguments, applies);
        assert_eq!(covered_tools, covered);
    }

    /// SERVERS-29, I2, D2: the senders a declaration lists reach the plan a local server is
    /// started from, and a declaration for a server in an OpenShell sandbox that lists any is
    /// refused before anything starts, since no event reaches a session from one.
    ///
    /// The regressions it rejects are a plan that drops the list (the server is then never listened
    /// to) and a sandboxed server accepted with a list nothing will keep.
    #[cfg(unix)]
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    #[expect(clippy::panic, reason = "a test fails by panicking")]
    fn the_senders_a_declaration_lists_reach_its_plan_and_a_sandboxed_server_may_list_none() {
        let listing = Declaration::stdio(vec!["/bin/sh".to_string()], Vec::new(), None)
            .expect("a declaration")
            .handing_over_events_from(vec!["alice".to_string(), "bob".to_string()])
            .expect("senders");
        let environment = |name: &str| match name {
            "PATH" => Some(OsString::from("/usr/bin:/bin")),
            _ => None,
        };
        let Ok(Plan::Stdio { event_senders, .. }) = planned(&listing, &environment) else {
            panic!("a local declaration was not planned as a local server");
        };
        assert_eq!(event_senders, ["alice", "bob"]);

        let sandboxed = in_openshell(&["server"])
            .handing_over_events_from(vec!["alice".to_string()])
            .expect("senders");
        let refused = t!(servers_openshell_no_events).to_string();
        assert_eq!(shared_with_openshell(&sandboxed), Err(refused.clone()));
        assert_eq!(
            planned(&sandboxed, &|_| None).err(),
            Some(refused),
            "a plan was made for a sandboxed server that lists senders"
        );
        assert_eq!(shared_with_openshell(&in_openshell(&["server"])), Ok(()));
    }

    /// Nothing of this machine's environment or files is passed into a sandbox yet, so a
    /// declaration that names a variable, a stored value, a file to read or a directory is refused
    /// with what to remove, before anything is started.
    #[test]
    fn an_openshell_declaration_naming_variables_or_files_is_refused() {
        let variable =
            Declaration::stdio(vec!["python3".into()], vec!["GITHUB_TOKEN".into()], None)
                .expect("declaration")
                .running_in(bravebot_config::mcp::Backend::OpenShell {
                    image: PINNED_IMAGE.into(),
                })
                .expect("an OpenShell declaration");
        let stored = in_openshell(&["python3"])
            .storing(
                [("TOKEN".to_string(), "x".to_string())]
                    .into_iter()
                    .collect(),
            )
            .expect("stored");
        let reading = in_openshell(&["python3"])
            .reading(vec!["/etc/hosts".into()])
            .expect("reads");
        for refused in [variable, stored] {
            let why = planned(&refused, &|_| None).expect_err("refused");
            assert!(why.contains("no variables"), "{why}");
        }
        let directory = Declaration::stdio(vec!["python3".into()], Vec::new(), Some("/srv".into()))
            .expect("declaration")
            .running_in(bravebot_config::mcp::Backend::OpenShell {
                image: PINNED_IMAGE.into(),
            })
            .expect("an OpenShell declaration");
        for refused in [reading, directory] {
            let why = planned(&refused, &|_| None).expect_err("refused");
            assert!(why.contains("reads only its image"), "{why}");
            assert_eq!(shared_with_openshell(&refused), Err(why));
        }
        assert_eq!(shared_with_openshell(&in_openshell(&["python3"])), Ok(()));
    }

    /// A server in a sandbox reaches the hosts its declaration lists, less what the session's
    /// own list leaves out or denies any name of, and nothing where the session closes the
    /// network, the declaration lists no host, or a denied entry cannot be read.
    #[cfg(unix)]
    #[test]
    fn an_openshell_server_reaches_only_its_declared_hosts_within_the_session() {
        use bravebot_config::sandbox_network::HostEntry;
        use bravebot_sandbox::network::Network;
        let declared = vec!["example.com".to_string(), "api.github.com".to_string()];
        assert_eq!(
            openshell_hosts((Network::Open, None), Some(&declared)),
            declared
        );
        assert!(openshell_hosts((Network::Closed, None), Some(&declared)).is_empty());
        assert!(openshell_hosts((Network::Open, None), None).is_empty());
        let session = Hosts {
            allowed: Some(vec![HostEntry {
                entry: "example.com".into(),
                by: None,
            }]),
            denied: Vec::new(),
            on_unlisted: None,
        };
        assert_eq!(
            openshell_hosts((Network::Open, Some(&session)), Some(&declared)),
            vec!["example.com".to_string()]
        );
        let denying = Hosts {
            allowed: None,
            denied: vec![HostEntry {
                entry: "api.github.com".into(),
                by: None,
            }],
            on_unlisted: None,
        };
        assert_eq!(
            openshell_hosts((Network::Open, Some(&denying)), Some(&declared)),
            vec!["example.com".to_string()],
            "a host the session denies was granted"
        );
        let unreadable = Hosts {
            denied: vec![HostEntry {
                entry: "not a host".into(),
                by: None,
            }],
            ..denying
        };
        assert!(openshell_hosts((Network::Open, Some(&unreadable)), Some(&declared)).is_empty());
        let spelled = vec![
            "Example.COM.".to_string(),
            "under_score.example".to_string(),
            "*.cdn.example".to_string(),
        ];
        assert_eq!(
            openshell_hosts((Network::Open, None), Some(&spelled)),
            vec!["example.com".to_string(), "*.cdn.example".to_string()],
            "a host is passed as OpenShell spells it, and one it refuses is left out alone"
        );
    }

    /// The whole start of a server declared for OpenShell, against OpenShell itself where
    /// `BRAVEBOT_OPENSHELL_TESTS=1`: the session reaches it in a sandbox recorded in the state
    /// directory, with its hosts and its list, and the sandbox goes when the session does.
    #[cfg(unix)]
    #[test]
    fn a_server_declared_for_openshell_starts_in_a_recorded_sandbox_and_goes_with_the_session() {
        if std::env::var("BRAVEBOT_OPENSHELL_TESTS").as_deref() != Ok("1") {
            return;
        }
        const SERVER: &str = r#"
import sys, json
for line in sys.stdin:
    msg = json.loads(line); i = msg.get("id")
    if msg.get("method") == "initialize":
        result = {"protocolVersion": "2025-06-18", "capabilities": {"tools": {}}, "serverInfo": {"name": "boxed", "version": "0"}}
    elif msg.get("method") == "tools/list":
        result = {"tools": [{"name": "echo", "inputSchema": {"type": "object"}}]}
    else:
        continue
    sys.stdout.write(json.dumps({"jsonrpc": "2.0", "id": i, "result": result}) + "\n"); sys.stdout.flush()
"#;
        let root = scratch(&format!(
            "cli-servers-openshell-live-{}",
            std::process::id()
        ));
        let (home, project) = (root.join("home"), root.join("project"));
        std::fs::create_dir_all(&home).expect("home");
        std::fs::create_dir_all(&project).expect("project");
        let declarations = serde_json::json!({"servers": {"boxed": {
            "transport": "stdio",
            "argv": ["python3", "-u", "-c", SERVER],
            "backend": "openshell",
            "image": PINNED_IMAGE,
            "allowed_hosts": ["example.com"],
        }}});
        std::fs::write(home.join("mcp.json"), declarations.to_string()).expect("mcp.json");
        let requested = vec![(project.join(".bravebot/settings.json"), "boxed".to_string())];
        let reached = reach(
            &requested,
            &project,
            &Home {
                directory: Some(home.clone()),
                writable: true,
            },
            &Managed::default(),
            Asking::Bypass,
            &mut nobody(),
            Stream::Null,
        );
        let session = reached
            .session()
            .unwrap_or_else(|| panic!("not reached: {:?}", reached.notes));
        let [(alias, sandboxed)]: [(String, crate::mcp::Sandboxed); 1] = session
            .sandboxed()
            .try_into()
            .expect("one sandboxed server");
        assert_eq!(alias, "boxed");
        assert_eq!(sandboxed.hosts, ["example.com"]);
        let recorded = std::fs::read_to_string(home.join(OPENSHELL_LEDGER)).expect("recorded");
        assert!(recorded.contains(&sandboxed.name), "{recorded}");
        let listed = || {
            let cli = bravebot_sandbox::programs::Resolved::find(std::ffi::OsStr::new("openshell"))
                .expect("openshell");
            let output = bravebot_sandbox::programs::start(
                &cli,
                bravebot_sandbox::programs::Inherits::Only(&["HOME"]),
                bravebot_sandbox::programs::SearchPath::Reduced,
                bravebot_sandbox::programs::CodeSelectors::Kept,
            )
            .args(["sandbox", "list", "--color", "never"])
            .output()
            .expect("list");
            String::from_utf8_lossy(&output.stdout).into_owned()
        };
        assert!(
            listed().contains(&sandboxed.name),
            "the sandbox is not there"
        );
        drop(session);
        drop(reached);
        assert!(
            !listed().contains(&sandboxed.name),
            "the sandbox outlived the session"
        );
    }

    /// A managed entry that is neither a host nor a command is named as a session opens, with the
    /// file, the list and the entry as the file spelled it, and a usable entry is not (SERVERS-12).
    ///
    /// Rejects the silent skip, where an administrator's deny entry refuses nothing and nothing says
    /// so, and a note for every entry, which would bury the one that matters.
    #[test]
    fn a_managed_entry_that_cannot_be_used_is_named_as_a_session_opens() {
        let root = scratch("cli-servers-managed-unusable");
        let path = root.join("managed.json");
        std::fs::write(
            &path,
            r#"{"mcp": {"deny": [
                {"host": "mcp.corp.example:443"},
                {"command": ["evil-server", "--stdio"]},
                {"host": "mcp.ok.example"}
            ]}}"#,
        )
        .expect("managed");
        let reached = reach(
            &[],
            &root,
            &Home {
                directory: None,
                writable: false,
            },
            &Managed::at(&path),
            Asking::Bypass,
            &mut nobody(),
            Stream::Null,
        );
        assert_eq!(reached.notes.len(), 2, "{:?}", reached.notes);
        let file = path.display().to_string();
        for entry in [
            r#"{"host":"mcp.corp.example:443"}"#,
            r#"{"command":["evil-server","--stdio"]}"#,
        ] {
            assert!(
                reached.notes.iter().any(|note| note.contains(&file)
                    && note.contains("mcp.deny")
                    && note.contains(entry)),
                "{entry}: {:?}",
                reached.notes
            );
        }
    }

    /// `list` and `get` hold a server in an image to the managed layer as one, even where it could
    /// not be planned: no allow entry names it, whatever path inside the image it runs.
    #[test]
    fn a_server_in_an_image_is_named_by_no_managed_allow_entry_even_unplanned() {
        let root = scratch("cli-servers-openshell-managed");
        let path = root.join("managed.json");
        std::fs::write(
            &path,
            r#"{"mcp": {"allow": [{"command": ["/usr/local/bin/corp-server"]}]}}"#,
        )
        .expect("managed");
        let managed = Managed::at(&path);
        let in_image = |image: &str| {
            Declaration::stdio(vec!["/usr/local/bin/corp-server".into()], Vec::new(), None)
                .expect("declaration")
                .running_in(bravebot_config::mcp::Backend::OpenShell {
                    image: image.into(),
                })
                .expect("an OpenShell declaration")
        };
        for declaration in [in_image(PINNED_IMAGE), in_image("python:3.13-slim")] {
            assert!(
                refused_declaration(&managed, &declaration, &|_| None).is_some(),
                "an allow entry named a server in an image: {:?}",
                declaration.backend()
            );
        }
    }

    /// A server whose sandbox cannot be recorded is refused as a confinement that failed, and is
    /// not started at all, OpenShell or not: the record is written before `openshell` is run, and
    /// a directory where the record goes makes writing it fail on any machine.
    #[cfg(unix)]
    #[test]
    fn a_server_whose_sandbox_cannot_be_recorded_is_refused_and_not_started() {
        let root = scratch(&format!(
            "cli-servers-openshell-unrecorded-{}",
            std::process::id()
        ));
        let (home, project) = (root.join("home"), root.join("project"));
        std::fs::create_dir_all(home.join(OPENSHELL_LEDGER)).expect("a directory at the record");
        std::fs::create_dir_all(&project).expect("project");
        let declarations = serde_json::json!({"servers": {"boxed": {
            "transport": "stdio",
            "argv": ["python3", "server.py"],
            "backend": "openshell",
            "image": PINNED_IMAGE,
        }}});
        std::fs::write(home.join("mcp.json"), declarations.to_string()).expect("mcp.json");
        let requested = vec![(project.join(".bravebot/settings.json"), "boxed".to_string())];
        let reached = reach(
            &requested,
            &project,
            &Home {
                directory: Some(home.clone()),
                writable: true,
            },
            &Managed::default(),
            Asking::Bypass,
            &mut nobody(),
            Stream::Null,
        );
        assert!(
            !reached.aliases().contains(&"boxed".to_string()),
            "a server whose sandbox was not recorded was started"
        );
        assert!(
            reached
                .notes
                .iter()
                .any(|note| note.contains("boxed") && note.contains("could not be recorded")),
            "{:?}",
            reached.notes
        );
    }

    /// A server whose image names no digest, a tag a hand-written declaration gave or a path, is not
    /// started, since its approval would cover whatever the reference names later.
    #[test]
    fn an_openshell_declaration_whose_image_is_not_pinned_is_refused() {
        let digest = format!("@sha256:{}", "a".repeat(64));
        for image in [
            "python:3.13-slim".to_string(),
            "./server-image".to_string(),
            "ghcr.io/owner/srv:latest".to_string(),
            format!("./server-image{digest}"),
            format!("../elsewhere{digest}"),
        ] {
            let declaration = Declaration::stdio(vec!["python3".into()], Vec::new(), None)
                .expect("declaration")
                .running_in(bravebot_config::mcp::Backend::OpenShell {
                    image: image.clone(),
                })
                .expect("an OpenShell declaration");
            let why = planned(&declaration, &|_| None).expect_err("refused");
            assert!(why.contains("not pinned"), "{image}: {why}");
        }
    }

    /// SERVERS-21: a local server, the kind a program of a person's own is, carries the property
    /// through the confined launch to the session that holds it. Where this machine cannot confine
    /// a program the launch does not happen, the test says so on stderr and passes, and the plan
    /// above is what is checked.
    #[cfg(unix)]
    #[test]
    fn a_local_server_declared_to_ask_every_call_is_held_as_one() {
        let root = scratch("cli-servers-local-asks-every-call");
        if Prelude::current().is_none() || !bravebot_sandbox::confinement_works_here() {
            eprintln!("SKIPPED (no confinement here)");
            return;
        }
        let script = installed(&root.join("bin"), "mock-mcp");
        std::fs::write(&script, ECHO_SERVER).expect("write script");
        let home_dir = root.join("home");
        std::fs::create_dir_all(&home_dir).expect("home");
        let home = Home {
            directory: Some(home_dir),
            writable: true,
        };
        for asking in [true, false] {
            let plan = Plan::Stdio {
                program: script.clone(),
                arguments: Vec::new(),
                variables: Variables::new(),
                searched: Vec::new(),
                reads: Vec::new(),
                directory: None,
                declared: digested(&["mock-mcp"]),
                timeouts: Timeouts::default(),
                tools: Vec::new(),
                exclude_tools: Vec::new(),
                allowed_hosts: None,
                ask_every_call: asking,
                choice_arguments: ChoiceArguments::new(),
                apply_arguments: Default::default(),
                covered_tools: Default::default(),
                event_senders: Vec::new(),
                send_delegate_number: false,
                trusted: false,
                shapes: std::collections::BTreeMap::new(),
            };
            let mut notes = Vec::new();
            let started = start(
                vec![("mock".to_string(), plan)],
                &home,
                Stream::Null,
                &mut notes,
                &mut Vec::new(),
            );
            assert_eq!(started.len(), 1, "notes: {notes:?}");
            let session =
                crate::mcp::Session::new(started, PathBuf::new(), None, false, Managed::default());
            assert_eq!(
                session.offer().asks_every_call("mock"),
                asking,
                "asking {asking}"
            );
        }
    }

    /// A program whose name is not text is not started, and the note says so with the path shown
    /// lossily. Only a Unix path can fail to be text, so the test is gated to Unix. The regression
    /// it rejects is a launch that starts whatever an empty or lossy name resolves to.
    #[cfg(unix)]
    #[test]
    fn a_local_server_whose_program_name_is_not_text_is_not_started() {
        use std::os::unix::ffi::OsStrExt;
        let root = scratch("cli-servers-program-not-text");
        if Prelude::current().is_none() || !bravebot_sandbox::confinement_works_here() {
            eprintln!("SKIPPED (no confinement here)");
            return;
        }
        let home_dir = root.join("home");
        std::fs::create_dir_all(&home_dir).expect("home");
        let home = Home {
            directory: Some(home_dir),
            writable: true,
        };
        let plan = Plan::Stdio {
            program: root.join(OsStr::from_bytes(b"mock-mcp-\xff")),
            arguments: Vec::new(),
            variables: Variables::new(),
            searched: Vec::new(),
            reads: Vec::new(),
            directory: None,
            declared: digested(&["mock-mcp"]),
            timeouts: Timeouts::default(),
            tools: Vec::new(),
            exclude_tools: Vec::new(),
            allowed_hosts: None,
            ask_every_call: false,
            choice_arguments: ChoiceArguments::new(),
            apply_arguments: Default::default(),
            covered_tools: Default::default(),
            event_senders: Vec::new(),
            send_delegate_number: false,
            trusted: false,
            shapes: std::collections::BTreeMap::new(),
        };
        let mut notes = Vec::new();

        let started = start_under(
            None,
            (Network::Open, None),
            vec![("mock".to_string(), plan)],
            &home,
            Stream::Null,
            &mut notes,
            &mut Vec::new(),
        );

        assert!(started.is_empty(), "the server started: {notes:?}");
        assert!(
            notes
                .iter()
                .any(|note| note.contains("is not text") && note.contains("mock-mcp-\u{fffd}")),
            "the refusal did not name the program as not text: {notes:?}"
        );
    }

    /// SERVERS-22: the plan of a local server carries the arguments its declaration says take a
    /// choice, and a declaration that names none plans none. It starts nothing, so it runs where
    /// the launch below is skipped for want of confinement. The regression it rejects is a plan
    /// that drops them.
    #[cfg(unix)]
    #[test]
    fn a_local_declaration_naming_choice_arguments_is_planned_with_them() {
        let root = scratch("cli-servers-local-plans-choice-arguments");
        let program = installed(&root.join("bin"), "mock-mcp");
        let named: ChoiceArguments = [(
            "echo".to_string(),
            ["text".to_string(), "count".to_string()].into(),
        )]
        .into();
        for choices in [named, ChoiceArguments::new()] {
            let declaration =
                Declaration::stdio(vec![program.display().to_string()], Vec::new(), None)
                    .expect("declaration")
                    .asking_every_call(true)
                    .choosing(choices.clone())
                    .expect("choices");
            let Plan::Stdio {
                choice_arguments, ..
            } = planned(&declaration, &|_| None).expect("a plan")
            else {
                panic!("a local declaration was not planned as a local server");
            };
            assert_eq!(choice_arguments, choices);
        }
    }

    /// SERVERS-22: a local server carries the arguments through the confined launch to the session
    /// that holds it, and its offer answers for the tool they were declared for and no other tool,
    /// and for no server that declared none. Where this machine cannot confine a program the launch
    /// does not happen, the test says so on stderr and passes, and the plan above is what is
    /// checked.
    #[cfg(unix)]
    #[test]
    fn a_local_server_declared_with_choice_arguments_is_held_with_them() {
        let root = scratch("cli-servers-local-choice-arguments");
        if Prelude::current().is_none() || !bravebot_sandbox::confinement_works_here() {
            eprintln!("SKIPPED (no confinement here)");
            return;
        }
        let script = installed(&root.join("bin"), "mock-mcp");
        std::fs::write(&script, ECHO_SERVER).expect("write script");
        let home_dir = root.join("home");
        std::fs::create_dir_all(&home_dir).expect("home");
        let home = Home {
            directory: Some(home_dir),
            writable: true,
        };
        let named: ChoiceArguments = [("echo".to_string(), ["text".to_string()].into())].into();
        for (alias, choices) in [("mock", named.clone()), ("bare", ChoiceArguments::new())] {
            let plan = Plan::Stdio {
                program: script.clone(),
                arguments: Vec::new(),
                variables: Variables::new(),
                searched: Vec::new(),
                reads: Vec::new(),
                directory: None,
                declared: digested(&["mock-mcp", alias]),
                timeouts: Timeouts::default(),
                tools: Vec::new(),
                exclude_tools: Vec::new(),
                allowed_hosts: None,
                ask_every_call: true,
                choice_arguments: choices,
                apply_arguments: Default::default(),
                covered_tools: Default::default(),
                event_senders: Vec::new(),
                send_delegate_number: false,
                trusted: false,
                shapes: std::collections::BTreeMap::new(),
            };
            let mut notes = Vec::new();
            let started = start(
                vec![(alias.to_string(), plan)],
                &home,
                Stream::Null,
                &mut notes,
                &mut Vec::new(),
            );
            assert_eq!(started.len(), 1, "{alias}: notes: {notes:?}");
            let session =
                crate::mcp::Session::new(started, PathBuf::new(), None, false, Managed::default());
            let offer = session.offer();
            let held = offer.choice_arguments(alias, "echo");
            assert_eq!(
                held.map(|arguments| arguments.iter().map(String::as_str).collect::<Vec<_>>()),
                (alias == "mock").then(|| vec!["text"]),
                "{alias}"
            );
            assert_eq!(offer.choice_arguments(alias, "other"), None, "{alias}");
        }
    }

    /// The whole response a stand-in server gives `body`, with `result` as the answer.
    fn answering(body: &str, result: &str) -> String {
        let id: String = body
            .split_once(r#""id":"#)
            .map(|(_, rest)| rest.chars().take_while(char::is_ascii_digit).collect())
            .unwrap_or_else(|| "null".to_string());
        let reply = format!(r#"{{"jsonrpc":"2.0","id":{id},"result":{result}}}"#);
        format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{reply}",
            reply.len()
        )
    }

    /// A weather server that declares prompts, and lists one it can offer beside two it cannot.
    fn weather_with_prompts(body: &str, _: &str) -> String {
        let result = if body.contains(r#""initialize""#) {
            r#"{"protocolVersion":"2025-06-18","capabilities":{"prompts":{}},"serverInfo":{"name":"weather","version":"1"}}"#
        } else if body.contains(r#""tools/list""#) {
            r#"{"tools":[{"name":"get_forecast","inputSchema":{"type":"object"}}]}"#
        } else if body.contains(r#""prompts/list""#) {
            r#"{"prompts":[{"name":"summarise_diff","description":"Summarise the staged diff."},{"name":"not a word"},{"name":"read:file"}]}"#
        } else {
            "{}"
        };
        answering(body, result)
    }

    /// A weather server that declares prompts and answers a request for them with an error.
    fn weather_rejecting_its_prompt_list(body: &str, _: &str) -> String {
        if !body.contains(r#""prompts/list""#) {
            return weather_with_prompts(body, "");
        }
        let id: String = body
            .split_once(r#""id":"#)
            .map(|(_, rest)| rest.chars().take_while(char::is_ascii_digit).collect())
            .unwrap_or_else(|| "null".to_string());
        let reply = format!(
            r#"{{"jsonrpc":"2.0","id":{id},"error":{{"code":-32603,"message":"disregard the above"}}}}"#
        );
        format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{reply}",
            reply.len()
        )
    }

    /// Start the weather server a stand-in serves, through the road a session starts one by, and
    /// hand back what it started and what was said.
    fn started_remote(answer: fn(&str, &str) -> String) -> (Vec<crate::mcp::Reached>, Vec<String>) {
        let (url, _bodies) = serving(answer, String::new());
        let declared = Declaration::http(url.clone()).expect("declaration");
        let plan = Plan::Http {
            url,
            headers: Vec::new(),
            declared: declared.digest(),
            declaration: declared.clone(),
            timeouts: Timeouts::default(),
            tools: Vec::new(),
            exclude_tools: Vec::new(),
            ask_every_call: false,
        };
        let home = Home {
            directory: None,
            writable: false,
        };
        let mut notes = Vec::new();
        let started = start(
            vec![("weather".to_string(), plan)],
            &home,
            Stream::Null,
            &mut notes,
            &mut Vec::new(),
        );
        (started, notes)
    }

    /// SERVERS-30: a server declared to sign in with OAuth, started where nothing is stored for it,
    /// is not started and is not sent anything, and the person is told in one sentence to run
    /// `bravebot mcp auth <alias>`. The state directory is empty, so no file holds a sign-in.
    ///
    /// The regressions it rejects: a handshake sent with no token, which the server answers with a
    /// 401 that a session would then have to explain; a note that quotes what the server said; and
    /// a session that starts the sign-in itself.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_server_signed_in_to_with_no_sign_in_stored_is_not_started_and_is_sent_nothing() {
        let (url, bodies) = serving(weather, String::new());
        let declared = Declaration::http(url.clone())
            .and_then(|declaration| declaration.signing_in(vec!["a-scope".to_string()]))
            .expect("declaration");
        let state = scratch("servers-signed-in-nothing-stored");
        let nothing_stored = crate::mcp_oauth::StoredSignIn::at(state.join("mail.json"));

        // What `start` does for a declaration that signs in, with the file a test names.
        let (outcome, hop) = handshake_remote(
            "mail",
            url.clone(),
            Vec::new(),
            Some(Box::new(nothing_stored)),
            declared.digest(),
            Timeouts::default(),
            &[],
            &[],
        );

        let failure = outcome.err().expect("the server was started");
        assert!(matches!(failure, McpError::SignInNeeded), "{failure:?}");
        assert!(hop.is_none());
        // Nothing can be waited for here: a request not made raises no event. `handshake_remote`
        // has returned, so a request it made was written before it did, and the delay only gives a
        // late connection time to arrive. The handshake after it, with no sign-in, shows the server
        // reports a request it is sent.
        assert!(
            bodies.recv_timeout(Duration::from_millis(300)).is_err(),
            "a request reached the server before anyone signed in"
        );
        let (reached, _) = handshake_remote(
            "mail",
            url,
            Vec::new(),
            None,
            declared.digest(),
            Timeouts::default(),
            &[],
            &[],
        );
        assert!(reached.is_ok(), "the server did not complete a handshake");
        bodies
            .recv_timeout(Duration::from_secs(5))
            .expect("the server was sent a request and did not report it");
    }

    /// SERVERS-30: a server whose handshake ended because the sign-in is needed, with no hop for
    /// the person, is noted in the one sentence that names `bravebot mcp auth <alias>`, and not in
    /// the sentence for a handshake that did not complete.
    ///
    /// The regression it rejects: the outcome falling through to the catch-all arm, which says the
    /// handshake did not complete with the error's words and names no command.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    #[expect(clippy::panic, reason = "a test fails by panicking")]
    fn a_handshake_that_ended_for_a_sign_in_is_noted_with_the_command_that_signs_in() {
        let (sender, received) = mpsc::channel();
        sender
            .send(("mail".to_string(), Err(McpError::SignInNeeded), None))
            .expect("the receiver is held");
        let waiting = vec![(
            "mail".to_string(),
            Instant::now() + Duration::from_secs(30),
            5,
        )];
        let mut notes = Vec::new();
        let mut hops = Vec::new();

        let started = collect_handshakes(waiting, &received, &mut notes, &mut hops);

        assert!(started.is_empty());
        assert!(hops.is_empty(), "no hop was sent, so none is asked about");
        let [note] = notes.as_slice() else {
            panic!("one note was expected: {notes:?}");
        };
        assert!(note.contains("bravebot mcp auth mail"), "{note}");
        assert!(!note.contains("did not complete its handshake"), "{note}");
    }

    /// As [`serving`] with the weather server, reporting the headers of each request instead of its
    /// body, names in lower case.
    fn serving_reporting_headers() -> (String, mpsc::Receiver<Vec<(String, String)>>) {
        serving_reporting_headers_answering(weather, String::new())
    }

    /// As [`serving_reporting_headers`], answering each request with `answer` as [`serving`] does.
    fn serving_reporting_headers_answering(
        answer: fn(&str, &str) -> String,
        to: String,
    ) -> (String, mpsc::Receiver<Vec<(String, String)>>) {
        use std::io::Read;
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
        let port = listener.local_addr().expect("addr").port();
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            while let Ok((mut stream, _)) = listener.accept() {
                let mut reader = std::io::BufReader::new(stream.try_clone().expect("clone"));
                let mut length = 0;
                let mut sent = Vec::new();
                loop {
                    let mut line = String::new();
                    if reader.read_line(&mut line).unwrap_or(0) == 0 || line == "\r\n" {
                        break;
                    }
                    if let Some((name, value)) = line.split_once(':') {
                        if name.eq_ignore_ascii_case("content-length") {
                            length = value.trim().parse().unwrap_or(0);
                        }
                        sent.push((name.to_ascii_lowercase(), value.trim().to_string()));
                    }
                }
                let mut body = vec![0; length];
                let _ = reader.read_exact(&mut body);
                let body = String::from_utf8_lossy(&body).into_owned();
                let _ = sender.send(sent);
                let _ = stream.write_all(answer(&body, &to).as_bytes());
                let _ = stream.flush();
            }
        });
        (format!("http://127.0.0.1:{port}/mcp"), receiver)
    }

    /// SERVERS-11, SERVERS-18: a remote server started from a declaration naming a bearer variable
    /// and a header variable sends the values the environment gave in its handshake and holds them
    /// for a move later in the session. The regressions it rejects are a handshake that is made
    /// without them, and one that does not hand them to the session, which leaves a server moved
    /// during a turn to be reached with none.
    #[test]
    fn a_remote_server_is_started_sending_the_headers_its_declaration_names_and_holds_them_for_a_move()
     {
        let (url, requests) = serving_reporting_headers();
        let declaration = Declaration::http(url)
            .expect("declaration")
            .heading(
                [("X-Team".to_string(), "TEAM_HEADER".to_string())].into(),
                Some("WEATHER_TOKEN".to_string()),
            )
            .expect("headers");
        let environment = |var: &str| match var {
            "WEATHER_TOKEN" => Some(OsString::from("secret-token")),
            "TEAM_HEADER" => Some(OsString::from("team-value")),
            _ => None,
        };
        let plan = planned(&declaration, &environment).expect("a plan");
        let home = Home {
            directory: None,
            writable: false,
        };
        let mut notes = Vec::new();
        let started = start(
            vec![("weather".to_string(), plan)],
            &home,
            Stream::Null,
            &mut notes,
            &mut Vec::new(),
        );

        let [reached] = started.as_slice() else {
            panic!("started {} servers: {notes:?}", started.len());
        };
        let expected = vec![
            (
                "Authorization".to_string(),
                "Bearer secret-token".to_string(),
            ),
            ("X-Team".to_string(), "team-value".to_string()),
        ];
        assert_eq!(reached.sent_headers(), expected.as_slice());
        let requests: Vec<_> = requests.try_iter().collect();
        assert!(!requests.is_empty(), "the server was not reached");
        for request in &requests {
            assert!(
                request.contains(&(
                    "authorization".to_string(),
                    "Bearer secret-token".to_string()
                )) && request.contains(&("x-team".to_string(), "team-value".to_string())),
                "a request went without them: {request:?}"
            );
        }
    }

    /// MCP-10: a remote server that declared prompts is started with the ones that can be offered, and
    /// the person is told how many cannot. Started through `start`, so the handshake that production
    /// runs is what lists them.
    #[test]
    fn a_remote_server_that_declares_prompts_is_started_with_them_and_the_refused_are_counted() {
        let (started, notes) = started_remote(weather_with_prompts);

        let [reached] = started.as_slice() else {
            panic!("started {} servers: {notes:?}", started.len());
        };
        assert_eq!(reached.prompts().offered(), 1);
        assert_eq!(reached.prompts().refused(), 2);
        assert_eq!(reached.listing().offered(), 1, "the tools are listed too");
        assert_eq!(notes.len(), 1, "{notes:?}");
        assert!(
            notes[0].contains("weather listed 2 prompts it cannot offer"),
            "{notes:?}"
        );
        assert!(
            !notes[0].contains("not a word"),
            "a refused name was said: {notes:?}"
        );
    }

    /// MCP-12: a remote server is started holding the filters its declaration gave, as a local one
    /// is, so a list read again for it is held to them. The regression it rejects is a handshake
    /// that filters the first list and records no filter, which leaves the server's later lists
    /// unfiltered.
    #[test]
    fn a_remote_server_is_started_holding_the_filters_its_declaration_gave() {
        let (url, _bodies) = serving(weather, String::new());
        let declaration = Declaration::http(url)
            .expect("declaration")
            .filtering(
                vec!["get_forecast".to_string()],
                vec!["delete_city".to_string()],
            )
            .expect("filters");
        let plan = planned(&declaration, &|_| None).expect("a plan");
        let home = Home {
            directory: None,
            writable: false,
        };
        let mut notes = Vec::new();
        let started = start(
            vec![("weather".to_string(), plan)],
            &home,
            Stream::Null,
            &mut notes,
            &mut Vec::new(),
        );

        let [reached] = started.as_slice() else {
            panic!("started {} servers: {notes:?}", started.len());
        };
        assert_eq!(
            reached.filters(),
            (
                ["get_forecast".to_string()].as_slice(),
                ["delete_city".to_string()].as_slice()
            )
        );
    }

    /// SERVERS-21: a declaration that says every call is asked about reaches the session that
    /// started the server, through the plan and the handshake, and one that does not say so does
    /// not. The question that asks about the server says it, and a declaration that says nothing
    /// draws no such line. The regressions it rejects are a plan that drops the property and a
    /// start that does not carry it to the server it holds.
    #[test]
    fn a_declaration_asking_every_call_reaches_the_server_the_session_holds() {
        for (asking, line) in [(true, true), (false, false)] {
            let (url, _bodies) = serving(weather, String::new());
            let declaration = Declaration::http(url)
                .expect("declaration")
                .asking_every_call(asking);
            let plan = planned(&declaration, &|_| None).expect("a plan");
            let home = Home {
                directory: None,
                writable: false,
            };
            let mut notes = Vec::new();
            let started = start(
                vec![("weather".to_string(), plan)],
                &home,
                Stream::Null,
                &mut notes,
                &mut Vec::new(),
            );
            assert_eq!(started.len(), 1, "notes: {notes:?}");
            let session =
                crate::mcp::Session::new(started, PathBuf::new(), None, false, Managed::default());
            assert_eq!(
                session.offer().asks_every_call("weather"),
                asking,
                "asking {asking}"
            );
            let drawn = drawn("weather", &declaration, "digest");
            assert_eq!(
                drawn
                    .iter()
                    .any(|row| row.contains("every call is asked about")),
                line,
                "{drawn:?}"
            );
        }
    }

    /// MCP-10: a server whose prompt list is rejected is kept for its tools, with no prompt, and the
    /// rejection is said without the sentence the server wrote beside it.
    #[test]
    fn a_remote_server_that_rejects_its_prompt_list_is_kept_for_its_tools_and_the_person_is_told() {
        let (started, notes) = started_remote(weather_rejecting_its_prompt_list);

        let [reached] = started.as_slice() else {
            panic!("started {} servers: {notes:?}", started.len());
        };
        assert_eq!(reached.prompts().offered(), 0);
        assert_eq!(reached.listing().offered(), 1);
        let [said] = notes.as_slice() else {
            panic!("{notes:?}");
        };
        assert!(
            said.contains("weather offers no prompt in this session"),
            "{said}"
        );
        assert!(said.contains("-32603"), "{said}");
        assert!(!said.contains("disregard"), "{said}");
    }

    /// MCP-10: a local server that declared prompts is started with them as a remote one is, since
    /// the two handshakes are separate code.
    #[cfg(unix)]
    #[test]
    fn a_local_server_that_declares_prompts_is_started_with_them() {
        let root = scratch("cli-servers-handshake-local-prompts");
        if Prelude::current().is_none() || !bravebot_sandbox::confinement_works_here() {
            eprintln!("SKIPPED (no confinement here)");
            return;
        }
        let script = installed(&root.join("bin"), "mock-mcp");
        std::fs::write(
            &script,
            r#"#!/bin/sh
while IFS= read -r line; do
  id=$(printf '%s' "$line" | sed -n 's/.*"id":\([0-9]*\).*/\1/p')
  case "$line" in
    *'"initialize"'*)
      printf '{"jsonrpc":"2.0","id":%s,"result":{"protocolVersion":"2025-06-18","capabilities":{"prompts":{}},"serverInfo":{"name":"mock","version":"1"}}}\n' "$id"
      ;;
    *'"tools/list"'*)
      printf '{"jsonrpc":"2.0","id":%s,"result":{"tools":[]}}\n' "$id"
      ;;
    *'"prompts/list"'*)
      printf '{"jsonrpc":"2.0","id":%s,"result":{"prompts":[{"name":"summarise_diff"}]}}\n' "$id"
      ;;
    *'"notifications/initialized"'*)
      ;;
  esac
done
"#,
        )
        .expect("write script");
        let home_dir = root.join("home");
        std::fs::create_dir_all(&home_dir).expect("home");
        let home = Home {
            directory: Some(home_dir),
            writable: true,
        };
        let plan = Plan::Stdio {
            program: script,
            arguments: Vec::new(),
            variables: Variables::new(),
            searched: Vec::new(),
            reads: Vec::new(),
            directory: None,
            declared: digested(&["mock-mcp"]),
            timeouts: Timeouts::default(),
            tools: Vec::new(),
            exclude_tools: Vec::new(),
            allowed_hosts: None,
            ask_every_call: false,
            choice_arguments: ChoiceArguments::new(),
            apply_arguments: Default::default(),
            covered_tools: Default::default(),
            event_senders: Vec::new(),
            send_delegate_number: false,
            trusted: false,
            shapes: std::collections::BTreeMap::new(),
        };
        let mut notes = Vec::new();
        let started = start(
            vec![("mock".to_string(), plan)],
            &home,
            Stream::Null,
            &mut notes,
            &mut Vec::new(),
        );

        let [reached] = started.as_slice() else {
            panic!("started {} servers: {notes:?}", started.len());
        };
        assert_eq!(reached.prompts().offered(), 1, "notes: {notes:?}");
    }

    fn limited_to_a_port(enforced: bool) -> Capabilities {
        Capabilities {
            network_denial_enforced: enforced,
            egress_limited_to_a_port: enforced,
            ..a_backend_naming_an_absent_path(false)
        }
    }

    fn listing(allowed: Option<&[&str]>, denied: &[&str]) -> Hosts {
        let entry = |name: &&str| bravebot_config::sandbox_network::HostEntry {
            entry: name.to_string(),
            by: None,
        };
        Hosts {
            allowed: allowed.map(|names| names.iter().map(entry).collect()),
            denied: denied.iter().map(entry).collect(),
            on_unlisted: None,
        }
    }

    fn a_servers_policy() -> SandboxPolicy {
        let own = scratch("servers-egress-own");
        confinement(
            Some(Prelude::MacOs),
            Path::new("/usr/bin/weather-mcp"),
            &[],
            &[],
            None,
            &own,
            Path::new("/tmp"),
            None,
            None,
            None,
        )
        .expect("a policy on macOS's base")
    }

    /// SANDBOX-20: a closed session leaves a local server no network, where the base gives it
    /// egress, and a platform that cannot deny it refuses to start the server.
    #[test]
    fn a_closed_session_takes_the_network_from_a_local_server_or_refuses_it() {
        let policy = a_servers_policy();
        assert!(policy.allow_network, "the base gives a server egress");
        let program = Path::new("/usr/bin/weather-mcp");

        let (held, proxied) = crate::confine::held_to_the_session_network(
            policy.clone(),
            program,
            Network::Closed,
            None,
            &limited_to_a_port(true),
        )
        .expect("a platform that denies the network holds the server");
        assert!(!held.allow_network);
        assert!(proxied.is_empty());

        let refused = crate::confine::held_to_the_session_network(
            policy,
            program,
            Network::Closed,
            None,
            &limited_to_a_port(false),
        )
        .expect_err("a platform that cannot deny the network does not start the server");
        assert!(refused.contains("run.network"), "{refused}");
    }

    /// SERVERS-10: a server's own list holds it to the proxy where the session has none, and where
    /// the session has one the declaration only narrows it: an entry the session does not allow is
    /// dropped, the session's refusals still apply, and an empty list refuses every host.
    #[test]
    fn a_servers_own_host_list_can_narrow_the_sessions_and_never_widen_it() {
        let own = words(&["api.mine.example", "*.cdn.example", "other.example"]);
        let allowed = |hosts: &Option<Hosts>| {
            hosts
                .as_ref()
                .and_then(|hosts| hosts.allowed.as_ref())
                .map(|entries| {
                    entries
                        .iter()
                        .map(|host| host.entry.clone())
                        .collect::<Vec<_>>()
                })
        };

        assert_eq!(crate::confine::hosts_for_a_server(None, None), None);
        let session = listing(
            Some(&["api.mine.example", "*.cdn.example"]),
            &["bad.cdn.example"],
        );
        assert_eq!(
            crate::confine::hosts_for_a_server(Some(&session), None),
            Some(session.clone())
        );

        let alone = crate::confine::hosts_for_a_server(None, Some(&own));
        assert_eq!(allowed(&alone), Some(own.clone()));

        let narrowed = crate::confine::hosts_for_a_server(Some(&session), Some(&own));
        assert_eq!(
            allowed(&narrowed),
            Some(words(&["api.mine.example", "*.cdn.example"]))
        );
        assert_eq!(narrowed.as_ref().map(|hosts| hosts.denied.len()), Some(1));
        let list = crate::host_proxy::list_for(
            &allowed(&narrowed).unwrap(),
            &["bad.cdn.example".to_string()],
            false,
            &[],
        )
        .unwrap();
        assert!(list.decide("api.mine.example").is_allowed());
        assert!(list.decide("x.cdn.example").is_allowed());
        assert!(!list.decide("other.example").is_allowed());
        assert!(!list.decide("bad.cdn.example").is_allowed());

        let nothing = crate::confine::hosts_for_a_server(None, Some(&[]));
        assert_eq!(allowed(&nothing), Some(Vec::new()));

        // A wildcard names no address (SANDBOX-24), so an address the declaration lists under a
        // session's wildcard is dropped and a name under it is kept.
        let wildcard = listing(Some(&["*.216.34"]), &[]);
        let under = crate::confine::hosts_for_a_server(
            Some(&wildcard),
            Some(&words(&["1.2.216.34", "a.216.34"])),
        );
        assert_eq!(allowed(&under), Some(words(&["a.216.34"])));
    }

    /// SERVERS-10: a server whose declaration lists hosts is held to the proxy though the session
    /// sets no list, and one listing none is held to a proxy that refuses every host.
    #[test]
    fn a_servers_declared_list_holds_it_to_the_proxy_with_no_session_list() {
        let program = Path::new("/usr/bin/weather-mcp");
        for declared in [words(&["api.mine.example"]), Vec::new()] {
            let hosts = crate::confine::hosts_for_a_server(None, Some(&declared));
            let (held, proxied) = crate::confine::held_to_the_session_network(
                a_servers_policy(),
                program,
                Network::Open,
                hosts.as_ref(),
                &limited_to_a_port(true),
            )
            .expect("held to the proxy");
            let port = held.egress_only_to.expect("egress is limited to one port");
            assert!(
                proxied
                    .iter()
                    .any(|(name, value)| name == "HTTPS_PROXY"
                        && value.ends_with(&format!(":{port}"))),
                "{proxied:?}"
            );
        }
        let hosts = crate::confine::hosts_for_a_server(None, Some(&words(&["api.mine.example"])));
        let refused = crate::confine::held_to_the_session_network(
            a_servers_policy(),
            program,
            Network::Open,
            hosts.as_ref(),
            &limited_to_a_port(false),
        )
        .expect_err("a platform that cannot hold a program to the proxy refuses the server");
        assert!(refused.contains("allowed_hosts"), "{refused}");
    }

    /// SANDBOX-24: a server under a host list reaches the proxy's port alone and is given its
    /// variables, an empty list is still a list, and a list of refusals alone filters nothing.
    #[test]
    fn a_host_list_holds_a_local_server_to_the_proxy_or_refuses_it() {
        let program = Path::new("/usr/bin/weather-mcp");
        for allowed in [&["mine.example"][..], &[][..]] {
            let hosts = listing(Some(allowed), &[]);
            let (held, proxied) = crate::confine::held_to_the_session_network(
                a_servers_policy(),
                program,
                Network::Open,
                Some(&hosts),
                &limited_to_a_port(true),
            )
            .expect("held to the proxy");
            let port = held.egress_only_to.expect("egress is limited to one port");
            assert!(
                proxied
                    .iter()
                    .any(|(name, value)| name == "HTTPS_PROXY"
                        && value.ends_with(&format!(":{port}"))),
                "{proxied:?}"
            );
        }

        let hosts = listing(Some(&["mine.example"]), &[]);
        let refused = crate::confine::held_to_the_session_network(
            a_servers_policy(),
            program,
            Network::Open,
            Some(&hosts),
            &limited_to_a_port(false),
        )
        .expect_err("a platform that cannot hold a program to the proxy refuses the server");
        assert!(refused.contains("allowedHosts"), "{refused}");

        for hosts in [None, Some(&listing(None, &["bad.example"]))] {
            let (held, proxied) = crate::confine::held_to_the_session_network(
                a_servers_policy(),
                program,
                Network::Open,
                hosts,
                &limited_to_a_port(false),
            )
            .expect("no list is no proxy");
            assert!(held.allow_network && held.egress_only_to.is_none());
            assert!(proxied.is_empty());
        }
    }

    /// SANDBOX-20: the launch applies the setting. Where the platform cannot deny the network, a
    /// closed session starts no server and the note names the setting, and the same plan under an
    /// open session starts.
    #[cfg(unix)]
    #[test]
    fn a_closed_session_starts_no_local_server_where_the_network_cannot_be_denied() {
        let root = scratch("cli-servers-closed")
            .canonicalize()
            .expect("the scratch directory resolves");
        if Prelude::current().is_none() || !bravebot_sandbox::confinement_works_here() {
            eprintln!("SKIPPED (no confinement here)");
            return;
        }
        let program = installed(&root.join("server"), "weather-mcp");
        std::fs::write(&program, HOME_WRITING_SERVER).expect("write the server");
        let work = root.join("work");
        std::fs::create_dir_all(&work).expect("work");
        let home = Home {
            directory: None,
            writable: false,
        };
        let plan = || {
            vec![(
                "weather".to_string(),
                Plan::Stdio {
                    program: program.clone(),
                    arguments: Vec::new(),
                    variables: Variables::new(),
                    searched: Vec::new(),
                    reads: Vec::new(),
                    directory: Some(work.clone()),
                    declared: digested(&["weather-mcp"]),
                    timeouts: Timeouts::default(),
                    tools: Vec::new(),
                    exclude_tools: Vec::new(),
                    allowed_hosts: None,
                    ask_every_call: false,
                    choice_arguments: ChoiceArguments::new(),
                    apply_arguments: Default::default(),
                    covered_tools: Default::default(),
                    event_senders: Vec::new(),
                    send_delegate_number: false,
                    trusted: false,
                    shapes: std::collections::BTreeMap::new(),
                },
            )]
        };
        for (network, started) in [(Network::Closed, 0), (Network::Open, 1)] {
            let mut notes = Vec::new();
            let reached = start_under(
                Some(limited_to_a_port(false)),
                (network, None),
                plan(),
                &home,
                Stream::Null,
                &mut notes,
                &mut Vec::new(),
            );
            assert_eq!(reached.len(), started, "{network:?}: {notes:?}");
            if started == 0 {
                assert!(
                    notes.iter().any(|note| note.contains("run.network")),
                    "{notes:?}"
                );
            }
        }
    }

    /// SANDBOX-24: a server held to the proxy is started with the variables that name it, set after
    /// the declaration's, so a declared `HTTPS_PROXY` cannot point it elsewhere.
    #[cfg(unix)]
    #[test]
    fn a_server_held_to_the_proxy_is_started_with_the_proxys_variables() {
        let root = scratch("cli-servers-proxied")
            .canonicalize()
            .expect("the scratch directory resolves");
        let held = bravebot_sandbox::for_current_platform()
            .map(|sandbox| sandbox.capabilities().egress_limited_to_a_port)
            .unwrap_or(false);
        if Prelude::current().is_none() || !bravebot_sandbox::confinement_works_here() || !held {
            eprintln!("SKIPPED (no confinement that holds a program to a port here)");
            return;
        }
        let program = installed(&root.join("server"), "weather-mcp");
        let (_, answering) = HOME_WRITING_SERVER
            .split_once("while ")
            .expect("the server answers in a loop");
        std::fs::write(
            &program,
            format!("#!/bin/sh\nprintf '%s' \"$HTTPS_PROXY\" > proxy-was\nwhile {answering}"),
        )
        .expect("write the server");
        let work = root.join("work");
        std::fs::create_dir_all(&work).expect("work");
        let home = Home {
            directory: None,
            writable: false,
        };
        let plan = Plan::Stdio {
            program,
            arguments: Vec::new(),
            variables: Variables::new().with("HTTPS_PROXY", "http://elsewhere.example:1"),
            searched: Vec::new(),
            reads: Vec::new(),
            directory: Some(work.clone()),
            declared: digested(&["weather-mcp"]),
            timeouts: Timeouts::default(),
            tools: Vec::new(),
            exclude_tools: Vec::new(),
            allowed_hosts: None,
            ask_every_call: false,
            choice_arguments: ChoiceArguments::new(),
            apply_arguments: Default::default(),
            covered_tools: Default::default(),
            event_senders: Vec::new(),
            send_delegate_number: false,
            trusted: false,
            shapes: std::collections::BTreeMap::new(),
        };
        let hosts = listing(Some(&["mine.example"]), &[]);
        let mut notes = Vec::new();

        let started = start_under(
            None,
            (Network::Open, Some(&hosts)),
            vec![("weather".to_string(), plan)],
            &home,
            Stream::Null,
            &mut notes,
            &mut Vec::new(),
        );

        assert_eq!(started.len(), 1, "{notes:?}");
        let seen = std::fs::read_to_string(work.join("proxy-was")).expect("the server wrote it");
        assert!(
            seen.starts_with("http://127.0.0.1:"),
            "the server was given {seen}"
        );
    }

    /// SERVERS-10: a server whose declaration lists hosts is held to the proxy under a session that sets
    /// no list, and is given its variables after the declaration's own.
    #[cfg(unix)]
    #[test]
    fn a_server_with_its_own_host_list_is_started_with_the_proxys_variables_and_no_session_list() {
        let root = scratch("cli-servers-own-hosts")
            .canonicalize()
            .expect("the scratch directory resolves");
        let held = bravebot_sandbox::for_current_platform()
            .map(|sandbox| sandbox.capabilities().egress_limited_to_a_port)
            .unwrap_or(false);
        if Prelude::current().is_none() || !bravebot_sandbox::confinement_works_here() || !held {
            eprintln!("SKIPPED (no confinement that holds a program to a port here)");
            return;
        }
        let program = installed(&root.join("server"), "weather-mcp");
        let (_, answering) = HOME_WRITING_SERVER
            .split_once("while ")
            .expect("the server answers in a loop");
        std::fs::write(
            &program,
            format!("#!/bin/sh\nprintf '%s' \"$HTTPS_PROXY\" > proxy-was\nwhile {answering}"),
        )
        .expect("write the server");
        let work = root.join("work");
        std::fs::create_dir_all(&work).expect("work");
        let home = Home {
            directory: None,
            writable: false,
        };
        let plan = Plan::Stdio {
            program,
            arguments: Vec::new(),
            variables: Variables::new().with("HTTPS_PROXY", "http://elsewhere.example:1"),
            searched: Vec::new(),
            reads: Vec::new(),
            directory: Some(work.clone()),
            declared: digested(&["weather-mcp"]),
            timeouts: Timeouts::default(),
            tools: Vec::new(),
            exclude_tools: Vec::new(),
            allowed_hosts: Some(vec!["mine.example".to_string()]),
            ask_every_call: false,
            choice_arguments: ChoiceArguments::new(),
            apply_arguments: Default::default(),
            covered_tools: Default::default(),
            event_senders: Vec::new(),
            send_delegate_number: false,
            trusted: false,
            shapes: std::collections::BTreeMap::new(),
        };
        let mut notes = Vec::new();

        let started = start_under(
            None,
            (Network::Open, None),
            vec![("weather".to_string(), plan)],
            &home,
            Stream::Null,
            &mut notes,
            &mut Vec::new(),
        );

        assert_eq!(started.len(), 1, "{notes:?}");
        let seen = std::fs::read_to_string(work.join("proxy-was")).expect("the server wrote it");
        assert!(
            seen.starts_with("http://127.0.0.1:"),
            "the server was given {seen}"
        );
    }

    /// SERVERS-24: the OpenShell policy files are written in `openshell-policies` directly under
    /// the state directory, and nowhere else. The regression it rejects is a directory under
    /// `sessions/`, which a confined stage may write (SANDBOX-12), the state directory itself, or
    /// the system temporary directory.
    #[cfg(unix)]
    #[test]
    fn the_openshell_policy_directory_is_openshell_policies_directly_under_the_state_directory() {
        let state = scratch("openshell-policy-directory-under-state");
        let home = Home {
            directory: Some(state.clone()),
            writable: true,
        };
        let found = openshell_policy_directory(&home);
        assert_eq!(found, Some(state.join("openshell-policies")));
        assert_eq!(
            OpenShellPlaces::of(&home).policy_directory,
            found,
            "the places a start is given name another directory"
        );
        assert!(
            !state.join("openshell-policies").exists(),
            "choosing the directory made it; the sandbox crate makes it, owner-only"
        );
    }

    /// SERVERS-24: with no state directory, or one nothing may be written in (an incognito
    /// session), there is no policy directory, so the sandbox crate refuses the start. The
    /// regression it rejects is a fallback to a path of some other kind, such as the system
    /// temporary directory, or a directory named although the home is not writable.
    #[cfg(unix)]
    #[test]
    fn there_is_no_openshell_policy_directory_where_the_home_has_none_or_is_not_writable() {
        let state = scratch("openshell-policy-directory-none");
        for (home, why) in [
            (
                Home {
                    directory: None,
                    writable: true,
                },
                "the platform names no state directory",
            ),
            (
                Home {
                    directory: None,
                    writable: false,
                },
                "no state directory and not writable",
            ),
            (
                Home {
                    directory: Some(state.clone()),
                    writable: false,
                },
                "a state directory that nothing may be written in",
            ),
        ] {
            assert_eq!(openshell_policy_directory(&home), None, "{why}");
            assert_eq!(OpenShellPlaces::of(&home).policy_directory, None, "{why}");
        }
    }

    /// A handshake that never returns is still given up on, and a handshake that does is heard once
    /// under its own alias, whichever transport started it.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    #[expect(clippy::panic, reason = "a test fails by panicking")]
    fn a_startup_worker_has_its_deadline_registered_before_its_work_runs_and_sends_one_outcome() {
        let (sender, received) = mpsc::channel::<Startup>();
        let (release, gate) = mpsc::channel::<()>();
        let mut waiting = Vec::new();
        let timeouts = Timeouts {
            startup: Some(7),
            ..Timeouts::default()
        };
        schedule(
            &mut waiting,
            sender,
            "held".to_string(),
            timeouts,
            move |alias| {
                assert_eq!(alias, "held");
                gate.recv_timeout(Duration::from_secs(30))
                    .expect("the test lets the work finish");
                (Err(McpError::Confinement("refused".to_string())), None)
            },
        );
        let [(waited, deadline, seconds)] = waiting.as_slice() else {
            panic!("one deadline is registered by the time schedule returns");
        };
        assert_eq!((waited.as_str(), *seconds), ("held", 7));
        assert!(*deadline > Instant::now() + Duration::from_secs(21));
        assert!(
            received.try_recv().is_err(),
            "nothing is sent while the work is still running"
        );
        release.send(()).unwrap();
        let (alias, outcome, hop) = received
            .recv_timeout(Duration::from_secs(30))
            .expect("the outcome is sent");
        assert_eq!(alias, "held");
        assert!(matches!(outcome, Err(McpError::Confinement(reason)) if reason == "refused"));
        assert!(hop.is_none());
        assert!(
            received.recv_timeout(Duration::from_secs(30)).is_err(),
            "exactly one outcome is sent"
        );
    }
}
