//! What a definition's two runs are offered, for `/agent <name> details` (ADDRESS-15).
//!
//! The built-in tools come from [`super::setup::offered_tools`], the function a turn calls to
//! decide what it is offered. The direct run is the turn a person addressing the definition starts.
//! The delegated run is the delegate a planner starts under the definition's name, which is sent its
//! parent's list (DELEGATE-35): the planner's list after the built-ins it holds back for
//! `load_tool` and after the tools it loaded earlier in the session, as the turn builds them with
//! [`super::setup::named_in_full`] and [`super::setup::offer_retained_loads`], narrowed to what the
//! delegate may call at dispatch ([`tools::team_may_call`]). A delegate with an answer shape is
//! given no tools, and the tools of the servers a run holds are appended after the built-ins.
//! Neither run is started: the policies built here record into a sink that discards, and no
//! request, tool or server is reached.

use bravebot_config::Config;
use bravebot_core::capability::{Capability, CapabilitySet, ServerAlias};
use bravebot_core::delegate::{Definitions, Details};
use bravebot_core::event::NullSink;
use bravebot_core::policy::{Policy, ReleasePlan};
use bravebot_core::value::Labelled;

use super::setup::{
    arming_for, delegate_may_delegate, inherit_need_input, named_in_full, offer_retained_loads,
    offered_tools, precommit_routing, scheduling_for,
};
use super::{Inherited, Task, held};
use crate::tools;
use crate::workspace::Workspace;

/// The names a run of `name` is offered by a turn addressed to it and by a delegate a planner
/// starts under it, and why they differ, under the restrictions `session` carries.
///
/// `definitions` is the set a turn starting now would resolve ([`crate::agents::resolved`]), so a
/// definition in a directory nobody vouched for is not in it and has no details. `session` is the
/// task a turn of the session would begin from: its servers, advisor and image model decide what
/// the planner's own table holds, its loaded tools which of the built-ins held back are offered,
/// and the definition it addresses, where the session works under one, narrows what a delegate is
/// carved from (ADDRESS-10). `None` where no definition a person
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
    let (delegated, held_back): (Option<_>, Option<Vec<String>>) =
        delegated_tools(config, workspace, definitions, session, name)
            .map(|(tools, held, held_back)| ((tools, held), held_back))
            .unzip();
    let mut unsettled = unsettled_servers(session, &direct_held);
    if let Some((_, delegate_held)) = &delegated {
        unsettled.extend(unsettled_servers(session, delegate_held));
    }
    let held_back = held_back.unwrap_or_default();
    let mut details = definitions.details(name, direct, &direct_held, delegated, &held_back)?;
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

/// Whether a run holding `held` is offered its servers' tools by name under `load_tool`, as a
/// turn's [`super::setup::settle_servers`] decides it: past `deferMcpToolsAbove`, weighed with no
/// `read` argument, since a delegate is never offered `vet_content`. A delegate sent its parent's
/// list may call `load_tool` only then (DELEGATE-35).
fn servers_deferred(config: &Config, session: &Task, held: &CapabilitySet) -> bool {
    let (Some(mcp), Some(threshold)) = (&session.mcp, config.defer_mcp_tools_above) else {
        return false;
    };
    if bravebot_core::tool_set::names_only() {
        return false;
    }
    mcp.offer()
        .holding(&in_a_turn(mcp, held))
        .reading(false)
        .deferring_above(threshold)
        .is_deferred()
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

/// What a delegate a planner starts under `name` is offered: the list the session's planner sends,
/// which the delegate is sent as it is (DELEGATE-35), less each name the delegate is refused at
/// dispatch, with the tools of its own servers after it. Then what the delegate holds, and the
/// built-ins the planner holds back and has not loaded.
fn delegated_tools(
    config: &Config,
    workspace: &Workspace,
    definitions: &Definitions,
    session: &Task,
    name: &str,
) -> Option<(Vec<String>, CapabilitySet, Vec<String>)> {
    let mut sink = NullSink;
    let mut policy = Policy::begin(
        precommit_routing(session),
        ReleasePlan::new(),
        held(session),
        &mut sink,
    )
    .ok()?
    .with_swarm(config.swarm)
    .with_pools(config.resource_pools.keys().cloned())
    .with_delegate_depth(config.max_delegate_depth)
    .with_delegate_rounds(config.max_delegate_rounds);
    policy.install_delegates(definitions.clone());
    let delegates = policy.delegates().clone();
    let advisor = super::advisor_for(session, config);
    let image_model = super::image_model_for(session, config);
    // The planner's own list. A session working under a definition sends every turn addressed to
    // it, so `offered_tools` narrows the list by the kernel's answer to that address, and the
    // delegate below is carved from the capabilities and the `spawns:` line the definition leaves
    // (ADDRESS-10, DELEGATE-30).
    let (addressed, mut parent) = offered_tools(
        session,
        workspace,
        &delegates,
        advisor.as_deref(),
        image_model.as_deref(),
        scheduling_for(session),
        arming_for(session),
        &mut policy,
        config.offers_web_search(),
    )
    .ok()?;
    // The built-ins the planner holds back for `load_tool`, and the ones it loaded earlier in the
    // session offered again after the loader, as its turn does (TOOL-8). A delegate sent this list
    // has nothing of its own held back, so it cannot load what the planner holds back.
    let mut held_back = Vec::new();
    if !session.every_tool_in_full {
        let in_full = named_in_full(
            session,
            &delegates,
            addressed.as_ref(),
            scheduling_for(session),
        );
        let mut deferred = tools::Deferred::split(&mut parent, &in_full);
        if deferred.holds_any() {
            tools::offer_tool_loader(&mut parent, &deferred.names(), &[], false);
        }
        let beside = tools::Beside::on(&parent);
        let (_, _) = offer_retained_loads(
            &session.loaded_tools,
            &mut deferred,
            &mut None,
            beside,
            &mut parent,
        );
        held_back = deferred.names();
        held_back.retain(|tool| deferred.is_unloaded(tool));
    }
    let spec = policy
        .before_delegate(
            &Labelled::trusted(name.to_string()),
            &Labelled::trusted("show what this delegate would be offered".to_string()),
            None,
        )
        .ok()?;
    let spec_held = spec.capabilities().clone();
    // A definition with an answer shape is asked once, with no tools and no servers (DELEGATE-66).
    if spec.answer().is_some() {
        return Some((Vec::new(), spec_held, held_back));
    }
    // A delegate's turn runs `within` its spec before installing the definitions, which narrows
    // them to the definition's `spawns:` line (DELEGATE-30), so `spawn_agent` is callable only
    // where that leaves a definition it may start.
    let mut policy = policy.within(&spec);
    policy.install_delegates(definitions.clone());
    // The planner's own turn answers a delegate's question where its list holds `job_output`, and
    // the delegate is then sent that list with `need_input` added where its definition names it
    // (DELEGATE-72).
    let parent_may_answer = Inherited::may_answer(&parent);
    inherit_need_input(&mut parent, &spec, parent_may_answer);
    let may_delegate = delegate_may_delegate(&spec, policy.delegates());
    let in_a_checkout = spec.asks_for_checkout();
    let loads = servers_deferred(config, session, &spec_held);
    let mut names: Vec<String> = names_of(&parent)
        .into_iter()
        .filter(|tool| match tool.as_str() {
            "load_tool" => loads,
            // Dispatched by its own rule and not by the capability check below (DELEGATE-72).
            "need_input" => true,
            _ => tools::team_may_call(
                tool,
                &spec_held,
                spec.tools(),
                may_delegate,
                in_a_checkout,
                false,
            ),
        })
        .collect();
    names.extend(servers_tools(session, &spec_held));
    Some((names, spec_held, held_back))
}

fn names_of(tools: &[bravebot_aichat::protocol::Tool]) -> Vec<String> {
    tools
        .iter()
        .map(|tool| tool.function.name.clone())
        .collect()
}
