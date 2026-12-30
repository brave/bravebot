//! What a definition's two runs are offered, for `/agent <name> details` (ADDRESS-15).
//!
//! The built-in tools come from [`super::setup::offered_tools`], the function a turn calls to
//! decide what it is offered. Three steps a run takes outside that function are repeated here:
//! a delegate with an answer shape is given no tools, a delegate given a checkout of its own is
//! offered no `lsp`, and the tools of the servers a run holds are appended after the built-ins.
//! The direct run is the turn a person addressing the definition starts. The delegated run is the
//! delegate a planner starts under the definition's name. Neither is started: the policies built
//! here record into a sink that discards, and no request, tool or server is reached.

use bravebot_config::Config;
use bravebot_core::capability::{Capability, CapabilitySet, ServerAlias};
use bravebot_core::delegate::{Definitions, Details};
use bravebot_core::event::NullSink;
use bravebot_core::policy::{Policy, ReleasePlan};
use bravebot_core::value::Labelled;

use super::setup::{arming_for, offered_tools, precommit_routing, scheduling_for};
use super::{Task, held};
use crate::workspace::Workspace;

/// The names a run of `name` is offered by a turn addressed to it and by a delegate a planner
/// starts under it, and why they differ, under the restrictions `session` carries.
///
/// `definitions` is the set a turn starting now would resolve ([`crate::agents::resolved`]), so a
/// definition in a directory nobody vouched for is not in it and has no details. `session` is the
/// task a turn of the session would begin from: its servers, advisor and image model decide what
/// the planner's own table holds, and the definition it addresses, where the session works under
/// one, narrows what a delegate is carved from (ADDRESS-10). `None` where no definition a person
/// may address goes by `name`, and where the direct run's list could not be worked out. The
/// delegated run is `None` in the result where the planner may not start the definition, or where
/// the kernel would refuse to start it now.
pub fn agent_details(
    config: &Config,
    workspace: &Workspace,
    definitions: &Definitions,
    session: &Task,
    name: &str,
) -> Option<Details> {
    // Refused here as the kernel refuses it, so a name no person may address builds no policy.
    definitions
        .get(name)
        .filter(|definition| definition.startable_by_person())?;
    let (direct, direct_held) = direct_tools(config, workspace, definitions, session, name)?;
    let delegated = delegated_tools(config, workspace, definitions, session, name);
    let mut unsettled = unsettled_servers(session, &direct_held);
    if let Some((_, delegate_held)) = &delegated {
        unsettled.extend(unsettled_servers(session, delegate_held));
    }
    let mut details = definitions.details(name, direct, &direct_held, delegated)?;
    unsettled.sort();
    unsettled.dedup();
    details.unsettled_servers = unsettled;
    Some(details)
}

/// The tools of the servers `held` grants a call to, from the lists already settled, as a turn
/// appends them after its own table (`offer.functions()` in the turn). Asks nobody and reaches no
/// server. Listed in full past `deferMcpToolsAbove`, as the built-ins a turn holds back for
/// `load_tool` are, since a run can load and call every one of them (SERVERS-16).
fn servers_tools(session: &Task, held: &CapabilitySet) -> Vec<String> {
    let Some(mcp) = &session.mcp else {
        return Vec::new();
    };
    if bravebot_core::tool_set::names_only() {
        return Vec::new();
    }
    let offer = mcp.offer().holding(&in_a_turn(mcp, held));
    names_of(&offer.functions())
}

/// `held` as a turn's [`super::setup::settle_servers`] narrows it before it offers a server: less a
/// server only a manifest run calls, and less each server of a plugin that is turned off or whose
/// directory no longer hashes to its install's record (PLUGIN-7). The notices that check queues go
/// to an `Answers` dropped here, so the session's own are left for the turn that finds the change.
fn in_a_turn(mcp: &crate::mcp::Session, held: &CapabilitySet) -> CapabilitySet {
    mcp.without_plugins_that_may_not_run(
        mcp.in_a_turn(held.clone()),
        &crate::plugin_hooks::Answers::default(),
    )
}

/// The aliases of servers `held` grants a call to whose list nobody has been asked about, so
/// their tools are not in the lists above.
fn unsettled_servers(session: &Task, held: &CapabilitySet) -> Vec<String> {
    let Some(mcp) = &session.mcp else {
        return Vec::new();
    };
    let held = in_a_turn(mcp, held);
    mcp.offering()
        .into_iter()
        .filter(|(alias, offering)| {
            matches!(offering, crate::mcp::Offering::Unasked)
                && held.contains(&Capability::McpCall(ServerAlias::new(alias.as_str())))
        })
        .map(|(alias, _)| alias)
        .collect()
}

/// What a turn a person addressed to `name` is offered: the planner's table narrowed by the
/// kernel's answer to the address.
fn direct_tools(
    config: &Config,
    workspace: &Workspace,
    definitions: &Definitions,
    session: &Task,
    name: &str,
) -> Option<(Vec<String>, CapabilitySet)> {
    let task = session.clone().addressing(Some(name.to_string()));
    let mut sink = NullSink;
    let mut policy = Policy::begin(
        precommit_routing(&task),
        ReleasePlan::new(),
        held(&task),
        &mut sink,
    )
    .ok()?
    .with_swarm(config.swarm)
    .with_pools(config.resource_pools.keys().cloned())
    .with_delegate_depth(config.max_delegate_depth)
    .with_delegate_rounds(config.max_delegate_rounds);
    policy.install_delegates(definitions.clone());
    let delegates = policy.delegates().clone();
    let advisor = super::advisor_for(&task, config);
    let image_model = super::image_model_for(&task, config);
    let (addressed, offered) = offered_tools(
        &task,
        workspace,
        &delegates,
        advisor.as_deref(),
        image_model.as_deref(),
        scheduling_for(&task),
        arming_for(&task),
        &mut policy,
        config.offers_web_search(),
    )
    .ok()?;
    let held = addressed.map_or_else(|| held(&task), |addressed| addressed.capabilities().clone());
    let mut names = names_of(&offered);
    names.extend(servers_tools(session, &held));
    Some((names, held))
}

/// What a delegate a planner starts under `name` is offered, from the spec the kernel gives it and
/// the function a delegate's turn builds its list with.
fn delegated_tools(
    config: &Config,
    workspace: &Workspace,
    definitions: &Definitions,
    session: &Task,
    name: &str,
) -> Option<(Vec<String>, CapabilitySet)> {
    let mut sink = NullSink;
    let mut policy = Policy::begin(
        precommit_routing(session),
        ReleasePlan::new(),
        held(session),
        &mut sink,
    )
    .ok()?
    .with_delegate_depth(config.max_delegate_depth)
    .with_delegate_rounds(config.max_delegate_rounds);
    policy.install_delegates(definitions.clone());
    // A session working under a definition sends every turn addressed to it, and that turn's
    // delegates are carved from the capabilities and the `spawns:` line the definition leaves
    // (ADDRESS-10, DELEGATE-30). The routing above already carries the name.
    if session.addressing.is_some() {
        policy.address(&[]).ok()?;
    }
    let spec = policy
        .before_delegate(
            &Labelled::trusted(name.to_string()),
            &Labelled::trusted("show what this delegate would be offered".to_string()),
            None,
        )
        .ok()?;
    // A delegate's turn runs `within` its spec before installing the definitions, which narrows
    // them to the definition's `spawns:` line (DELEGATE-30), so `spawn_agent` is listed only
    // where that leaves a definition it may start.
    let mut policy = policy.within(&spec);
    policy.install_delegates(definitions.clone());
    let delegates = policy.delegates().clone();
    let in_a_checkout = spec.asks_for_checkout();
    let spec_held = spec.capabilities().clone();
    // A definition with an answer shape is asked once, with no tools and no servers (DELEGATE-66).
    if spec.answer().is_some() {
        return Some((Vec::new(), spec_held));
    }
    let mut task = Task::delegated(spec).with_permission_mode(session.permission_mode.get());
    task.quarantine_off = session.quarantine_off;
    let (_, offered) = offered_tools(
        &task,
        workspace,
        &delegates,
        None,
        None,
        scheduling_for(&task),
        arming_for(&task),
        &mut policy,
        config.offers_web_search(),
    )
    .ok()?;
    let mut names = names_of(&offered);
    // A delegate given a checkout of its own is offered no `lsp`: `offered_tools` drops it where
    // the workspace it is given holds a checkout, which this preview does not make.
    if in_a_checkout {
        names.retain(|name| name != "lsp");
    }
    names.extend(servers_tools(session, &spec_held));
    Some((names, spec_held))
}

fn names_of(tools: &[bravebot_aichat::protocol::Tool]) -> Vec<String> {
    tools
        .iter()
        .map(|tool| tool.function.name.clone())
        .collect()
}
