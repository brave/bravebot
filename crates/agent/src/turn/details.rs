//! What a definition's two runs are offered, for `/agent <name> details` (ADDRESS-15).
//!
//! The built-in tools come from [`super::setup::offered_tools`], the function a turn calls to
//! decide what it is offered. The direct run is the turn a person addressing the definition starts.
//! The delegated run is the delegate a planner starts under the definition's name, which is sent its
//! parent's list (DELEGATE-35): the planner's list as the turn builds it, with the built-ins it holds
//! back for `load_tool`, the tools of its MCP servers, the loader, and the tools it loaded earlier in
//! the session, using [`super::setup::named_in_full`] and [`super::setup::offer_retained_loads`].
//! That list is narrowed to what the delegate may call at dispatch ([`tools::team_may_call`] and its
//! own server offer), and the server tools it can load for itself are added. A delegate with an
//! answer shape is given no tools. Neither run is started: the policies built here record into a
//! sink that discards, and no request, tool or server is reached.

use bravebot_aichat::protocol::Tool;
use bravebot_config::Config;
use bravebot_core::capability::{Capability, CapabilitySet, ServerAlias};
use bravebot_core::delegate::{Addressed, Definitions, Details};
use bravebot_core::event::NullSink;
use bravebot_core::policy::{Policy, ReleasePlan};
use bravebot_core::value::Labelled;

use super::setup::{
    arming_for, delegate_may_delegate, inherit_need_input, keeps_ctr, named_in_full,
    offer_retained_loads, offered_tools, precommit_routing, scheduling_for,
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
/// the planner's own table holds, its loaded tools which of the tools held back are offered, and
/// the definition it addresses, where the session works under one, narrows what a delegate is
/// carved from (ADDRESS-10). `None` where no definition a person may address goes by `name`, and
/// where the direct run's list could not be worked out. The delegated run is `None` in the result
/// where the planner may not start the definition, holds no `spawn_agent`, or the kernel would
/// refuse to start it now.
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
    // The answer shapes the command line declared, set on the definitions they name as a turn sets
    // them (CLI-45).
    let mut definitions = definitions.clone();
    for (definition, shape) in &config.delegate_answers {
        definitions.declare_answer(definition, shape);
    }
    let (direct, direct_held) = direct_tools(config, workspace, &definitions, session, name)?;
    let delegated = delegated_tools(config, workspace, &definitions, session, name);
    let mut unsettled = unsettled_servers(session, &direct_held);
    let (mut held_back, mut asked_every_call) = (Vec::new(), Vec::new());
    let delegated = delegated.map(|run| {
        unsettled.extend(unsettled_servers(session, &run.held));
        held_back = run.held_back;
        asked_every_call = run.asked_every_call;
        (run.tools, run.held)
    });
    let mut details = definitions.details(
        name,
        direct,
        &direct_held,
        delegated,
        &held_back,
        &asked_every_call,
    )?;
    unsettled.sort();
    unsettled.dedup();
    details.unsettled_servers = unsettled;
    Some(details)
}

/// The offer a run holding `held` has of its servers' tools, as a turn's
/// [`super::setup::settle_servers`] builds it, from the lists already settled. Asks nobody and
/// reaches no server. `reading` is whether the run is offered `vet_content`, which gives each tool
/// a `read` argument and so counts towards `deferMcpToolsAbove` (SERVERS-16). `None` where the run
/// is offered no server's tools.
fn server_offer(
    config: &Config,
    session: &Task,
    held: &CapabilitySet,
    policy: &Policy<'_, NullSink>,
    reading: bool,
) -> Option<crate::mcp::Offer> {
    let mcp = session.mcp.as_ref()?;
    if bravebot_core::tool_set::names_only() {
        return None;
    }
    let offer = mcp
        .offer()
        .holding(&in_a_turn(mcp, held))
        .inside_classes(policy)
        .reading(reading);
    Some(match config.defer_mcp_tools_above {
        Some(threshold) => offer.deferring_above(threshold),
        None => offer,
    })
}

/// Every tool of the servers `held` grants a call to and the classes `policy` is held to cover
/// (SERVERS-34), loaded or not.
fn servers_tools(
    session: &Task,
    held: &CapabilitySet,
    policy: &Policy<'_, NullSink>,
) -> Vec<String> {
    let Some(mcp) = &session.mcp else {
        return Vec::new();
    };
    if bravebot_core::tool_set::names_only() {
        return Vec::new();
    }
    let offer = mcp.offer().holding(&in_a_turn(mcp, held));
    names_of(&offer.inside_classes(policy).functions())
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
/// kernel's answer to the address, `load_tool` where the turn holds tools back, every tool it could
/// load, and every tool of the servers it holds.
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
    .with_permissions(task.permissions.clone())
    .with_swarm(config.swarm)
    .with_pools(config.resource_pools.keys().cloned())
    .with_delegate_depth(config.max_delegate_depth)
    .with_delegate_rounds(config.max_delegate_rounds);
    policy.install_delegates(definitions.clone());
    let delegates = policy.delegates().clone();
    let advisor = super::advisor_for(&task, config);
    let image_model = super::image_model_for(&task, config);
    let (addressed, mut offered) = offered_tools(
        &task,
        workspace,
        &delegates,
        advisor.as_deref(),
        image_model.as_deref(),
        scheduling_for(&task),
        arming_for(&task),
        &mut policy,
        config.offers_web_search(),
        keeps_ctr(config.ctr_memory, &task),
    )
    .ok()?;
    let held = addressed
        .as_ref()
        .map_or_else(|| held(&task), |addressed| addressed.capabilities().clone());
    let mut names = names_of(&offered);
    // The turn puts `load_tool` on its list where it holds a built-in back or offers its servers'
    // tools by name (TOOL-8, SERVERS-16). What it can load is listed beside it.
    let by_name = server_offer(
        config,
        &task,
        &held,
        &policy,
        names.iter().any(|tool| tool == "vet_content"),
    )
    .is_some_and(|offer| offer.is_deferred() && !offer.unloaded().is_empty());
    let holds_back = !task.every_tool_in_full && {
        let in_full = named_in_full(&task, &delegates, addressed.as_ref(), scheduling_for(&task));
        tools::Deferred::split(&mut offered, &in_full).holds_any()
    };
    if by_name || holds_back {
        names.push("load_tool".to_string());
    }
    names.extend(servers_tools(&task, &held, &policy));
    Some((names, held))
}

/// The delegated run of a definition.
struct DelegatedRun {
    /// What the delegate is offered and may call, or can load and then call.
    tools: Vec<String>,
    /// What it holds.
    held: CapabilitySet,
    /// The tools its parent holds back and has not loaded, which it cannot load.
    held_back: Vec<String>,
    /// The tools of its servers it is refused because their server asks about every call.
    asked_every_call: Vec<String>,
}

/// Make `parent`, the planner's table, the list its turn sends: the built-ins it holds back for
/// `load_tool` taken out, the tools of its servers after the rest, the loader, and the tools loaded
/// earlier in the session (TOOL-8, SERVERS-16). Returns the built-ins still held back.
fn as_the_planner_sends(
    config: &Config,
    session: &Task,
    delegates: &Definitions,
    addressed: Option<&Addressed>,
    policy: &Policy<'_, NullSink>,
    parent: &mut Vec<Tool>,
) -> Vec<String> {
    let parent_held = addressed.map_or_else(
        || held(session),
        |addressed| addressed.capabilities().clone(),
    );
    let mut deferred = match session.every_tool_in_full {
        true => tools::Deferred::default(),
        false => {
            let in_full = named_in_full(session, delegates, addressed, scheduling_for(session));
            tools::Deferred::split(parent, &in_full)
        }
    };
    let reading = parent
        .iter()
        .any(|tool| tool.function.name == "vet_content");
    let mut mcp = server_offer(config, session, &parent_held, policy, reading)
        .map(|offer| (offer, crate::mcp::CheckCost::default()));
    let mut servers_unloaded = Vec::new();
    if let Some((offer, _)) = &mcp {
        parent.extend(offer.functions());
        if offer.is_deferred() {
            servers_unloaded = offer.unloaded();
        }
    }
    if deferred.holds_any() || !servers_unloaded.is_empty() {
        tools::offer_tool_loader(parent, &deferred.names(), &servers_unloaded, false);
    }
    let beside = tools::Beside::on(parent);
    let (_, _) = offer_retained_loads(
        &session.loaded_tools,
        &mut deferred,
        &mut mcp,
        beside,
        parent,
    );
    let mut held_back = deferred.names();
    held_back.retain(|tool| deferred.is_unloaded(tool));
    held_back
}

/// What a delegate a planner starts under `name` is offered: the list the session's planner sends,
/// which the delegate is sent as it is (DELEGATE-35), less each name the delegate is refused at
/// dispatch, with the tools it can load from its own servers after it.
#[expect(
    clippy::too_many_lines,
    reason = "one delegate's list is built in the order its turn builds it, and reads that way"
)]
fn delegated_tools(
    config: &Config,
    workspace: &Workspace,
    definitions: &Definitions,
    session: &Task,
    name: &str,
) -> Option<DelegatedRun> {
    let mut sink = NullSink;
    let mut policy = Policy::begin(
        precommit_routing(session),
        ReleasePlan::new(),
        held(session),
        &mut sink,
    )
    .ok()?
    .with_permissions(session.permissions.clone())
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
        keeps_ctr(config.ctr_memory, session),
    )
    .ok()?;
    // A planner whose list lacks `spawn_agent`, as under a standing definition whose `tools:` line
    // leaves it out, starts no delegate.
    if !parent
        .iter()
        .any(|tool| tool.function.name == "spawn_agent")
    {
        return None;
    }
    let held_back = as_the_planner_sends(
        config,
        session,
        &delegates,
        addressed.as_ref(),
        &policy,
        &mut parent,
    );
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
        return Some(DelegatedRun {
            tools: Vec::new(),
            held: spec_held,
            held_back,
            asked_every_call: Vec::new(),
        });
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
    let may_call = |tool: &str| {
        tools::team_may_call(
            tool,
            &spec_held,
            spec.tools(),
            may_delegate,
            in_a_checkout,
            false,
        )
    };
    // A delegate is never offered `vet_content`, so its offer is weighed with no `read` argument.
    // It is deferred by its own weight, and also where the list it is sent lacks one of its tools.
    let own = server_offer(config, session, &spec_held, &policy, false).map(|offer| {
        match config.defer_mcp_tools_above {
            Some(_) => offer.sent_with(&parent),
            None => offer,
        }
    });
    let loads = own
        .as_ref()
        .is_some_and(|offer| offer.is_deferred() && !offer.unloaded().is_empty());
    // Whether `tool` is one of the delegate's servers', and if so whether that server asks about
    // every call, which refuses a delegate's (SERVERS-21).
    let asks = |tool: &str| {
        own.as_ref().and_then(|offer| {
            offer
                .find(tool)
                .map(|(alias, _)| offer.asks_every_call(alias))
        })
    };
    let mut names: Vec<String> = names_of(&parent)
        .into_iter()
        .filter(|tool| match tool.as_str() {
            "load_tool" => loads,
            _ => match asks(tool) {
                Some(asks) => !asks,
                None => may_call(tool),
            },
        })
        .collect();
    let mut asked_every_call = Vec::new();
    for tool in servers_tools(session, &spec_held, &policy) {
        if asks(&tool) == Some(true) {
            asked_every_call.push(tool);
        } else if !names.contains(&tool) {
            // A list lacking it defers the delegate's own offer, and holds the loader, so the
            // delegate loads the tool for itself (SERVERS-16).
            names.push(tool);
        }
    }
    Some(DelegatedRun {
        tools: names,
        held: spec_held,
        held_back,
        asked_every_call,
    })
}

fn names_of(tools: &[Tool]) -> Vec<String> {
    tools
        .iter()
        .map(|tool| tool.function.name.clone())
        .collect()
}
