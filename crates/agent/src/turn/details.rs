//! What a definition's two runs are offered, for `/agent <name> details` (ADDRESS-15).
//!
//! Both lists come from [`super::setup::offered_tools`], the function a turn calls to decide what
//! it is offered, so nothing here repeats what a run holds. The direct run is the turn a person
//! addressing the definition starts. The delegated run is the delegate a planner starts under the
//! definition's name. Neither is started: the policies built here record into a sink that
//! discards, and no request, tool or server is reached.

use bravebot_config::Config;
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
/// the planner's own table holds. `None` where no definition a person may address goes by `name`.
/// The delegated run is `None` in the result where the planner may not start the definition, or
/// where the kernel would refuse to start it now.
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
    let held = held(session);
    let direct = direct_tools(config, workspace, definitions, session, name)?;
    let delegated = delegated_tools(config, workspace, definitions, session, name);
    definitions.details(name, &held, direct, delegated)
}

/// What a turn a person addressed to `name` is offered: the planner's table narrowed by the
/// kernel's answer to the address.
fn direct_tools(
    config: &Config,
    workspace: &Workspace,
    definitions: &Definitions,
    session: &Task,
    name: &str,
) -> Option<Vec<String>> {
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
    let (_, offered) = offered_tools(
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
    Some(names_of(&offered))
}

/// What a delegate a planner starts under `name` is offered, from the spec the kernel gives it and
/// the function a delegate's turn builds its list with.
fn delegated_tools(
    config: &Config,
    workspace: &Workspace,
    definitions: &Definitions,
    session: &Task,
    name: &str,
) -> Option<Vec<String>> {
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
    let delegates = policy.delegates().clone();
    let spec = policy
        .before_delegate(
            &Labelled::trusted(name.to_string()),
            &Labelled::trusted("show what this delegate would be offered".to_string()),
            None,
        )
        .ok()?;
    let in_a_checkout = spec.asks_for_checkout();
    let task = Task::delegated(spec);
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
    Some(names)
}

fn names_of(tools: &[bravebot_aichat::protocol::Tool]) -> Vec<String> {
    tools
        .iter()
        .map(|tool| tool.function.name.clone())
        .collect()
}
