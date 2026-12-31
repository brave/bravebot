//! `/agent <name> details`: what each run of a definition is offered and where it writes
//! (ADDRESS-15).
//!
//! Read-only. Nothing starts, no request is sent and no checkout is made, so the line is answered
//! here and never becomes a turn (ADDRESS-6, ADDRESS-8).

use bravebot_agent::Workspace;
use bravebot_agent::turn::{Task, agent_details};
use bravebot_config::Config;
use bravebot_core::delegate::{Definitions, Details, RunPreview, Why, WritesTo};
use bravebot_core::permissions::Permissions;
use bravebot_i18n::t;
use bravebot_session::sessions::Handle;

use super::Action;
use super::turns::{with_session_advisor, with_session_image_model};
use crate::state::Session;

/// The definition a `/agent` argument asks the details of: `<name> details`, and nothing else.
pub(super) fn details_request(argument: &str) -> Option<&str> {
    let (name, rest) = argument.split_once(char::is_whitespace)?;
    (rest.trim() == "details" && !name.is_empty()).then_some(name)
}

/// Say what `name` is offered under each run, as notes. `None` where `argument` is not a details
/// request, so the caller treats the line as any other `/agent` line.
pub(super) fn show(
    session: &mut Session,
    config: &Config,
    workspace: &Workspace,
    definitions: &Definitions,
    stored: &Handle,
    permissions: &Permissions,
    argument: &str,
) -> Option<Action> {
    let name = details_request(argument)?;
    // The settings a turn of this session begins with and that decide its list (`app.rs`,
    // `turns.rs`), so the preview cannot list a tool the turn does not offer or the reverse.
    let task = with_session_image_model(
        with_session_advisor(Task::new(""), session).with_mcp(session.servers.session.clone()),
        session,
    )
    .keeping_links(true)
    .addressing(
        session
            .standing_definition()
            .map(|standing| standing.name.clone()),
    )
    // The classes a definition names are declared here, and an undeclared one covers no tool.
    .with_permissions(permissions.clone())
    .with_permission_mode(session.live_permission_mode())
    .with_quarantine_off(session.quarantine_off())
    // What the planner loaded with `load_tool`, which its list and so a delegate's holds.
    .with_loaded_tools(stored.loaded_tools().to_vec());
    match agent_details(config, workspace, definitions, &task, name) {
        Some(details) => {
            for line in lines_of(&details) {
                session.note(line);
            }
        }
        None if definitions
            .get(name)
            .is_some_and(bravebot_core::delegate::Definition::startable_by_person) =>
        {
            session.note(t!(agent_details_unavailable, name = name));
        }
        None => session.note(t!(
            agent_no_such_definition,
            name = name,
            names = definitions.names_for_a_person().join(", ")
        )),
    }
    Some(Action::Redraw)
}

fn lines_of(details: &Details) -> Vec<String> {
    let mut lines = vec![t!(
        agent_details_heading,
        name = details.name.as_str(),
        kind = details.kind.to_string(),
        origin = details.origin.as_str()
    )];
    lines.push(t!(
        agent_details_direct,
        tools = tools_of(&details.direct.tools)
    ));
    lines.push(writes_of(true, &details.direct));
    match &details.delegated {
        Some(delegated) => {
            lines.push(t!(
                agent_details_delegated,
                tools = tools_of(&delegated.tools)
            ));
            lines.push(writes_of(false, delegated));
        }
        None => lines.push(t!(agent_details_no_delegated_run).to_string()),
    }
    if !details.unsettled_servers.is_empty() {
        lines.push(t!(
            agent_details_servers_unsettled,
            servers = details.unsettled_servers.join(", ")
        ));
    }
    for difference in &details.differences {
        lines.push(match difference.direct_only {
            true => t!(
                agent_details_difference_direct,
                tool = difference.tool.as_str(),
                why = why_of(difference.why.as_ref())
            ),
            false => t!(
                agent_details_difference_delegated,
                tool = difference.tool.as_str()
            ),
        });
    }
    lines
}

fn tools_of(tools: &[String]) -> String {
    match tools.is_empty() {
        true => t!(agent_details_no_tools).to_string(),
        false => tools.join(", "),
    }
}

fn writes_of(direct: bool, run: &RunPreview) -> String {
    let limit = (run.write_limited, run.programs_unlimited);
    match (direct, run.writes) {
        (_, WritesTo::Nowhere) => t!(agent_details_writes_nowhere).to_string(),
        (true, _) | (false, WritesTo::WorkingDirectory) => match limit {
            (true, true) => t!(agent_details_writes_working_directory_limited_programs).to_string(),
            (true, false) => t!(agent_details_writes_working_directory_limited).to_string(),
            (false, _) => t!(agent_details_writes_working_directory).to_string(),
        },
        (false, WritesTo::OwnCheckout) => match limit {
            (true, true) => t!(agent_details_writes_own_checkout_limited_programs).to_string(),
            (true, false) => t!(agent_details_writes_own_checkout_limited).to_string(),
            (false, _) => t!(agent_details_writes_own_checkout).to_string(),
        },
    }
}

fn why_of(why: Option<&Why>) -> String {
    match why {
        Some(Why::SessionOnly) => t!(agent_details_why_session_only).to_string(),
        Some(Why::OwnCheckout) => t!(agent_details_why_own_checkout).to_string(),
        Some(Why::AnswerShape) => t!(agent_details_why_answer_shape).to_string(),
        Some(Why::AskedEveryCall) => t!(agent_details_why_asked_every_call).to_string(),
        Some(Why::HeldBack) => t!(agent_details_why_held_back).to_string(),
        Some(Why::NothingToLoad) => t!(agent_details_why_nothing_to_load).to_string(),
        Some(Why::NotOfferedToADelegate) | None => t!(agent_details_why_other).to_string(),
    }
}
