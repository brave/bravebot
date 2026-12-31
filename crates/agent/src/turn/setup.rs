//! What a turn works out before its first round: the routing it precommits, what it runs as, the
//! tools and the model it is offered, and the system prompt put in front of every round.
//!
//! Each is decided from the task, the workspace and the names of the tools on offer. None reads a
//! file's content, labels anything or declassifies anything, which is why they can live apart
//! from the blocks of `one_turn` that read context files and present a tool's result.

use bravebot_aichat::protocol::Tool;
use bravebot_core::capability::Capability;
use bravebot_core::delegate::{ADDRESSED, Addressed, Definitions};
use bravebot_core::event::Sink;
use bravebot_core::policy::{Denial, Policy, Routing};
use bravebot_i18n::t;

use super::prompts::reading_a_reference;
use super::{
    Inputs, LaterLook, OPENING, ReadOutputIs, Task, TurnError, for_a_person, held, planning,
};
use crate::confirm::Confirmer;
use crate::report::Reporter;
use crate::request_view::{Prompt, Provenance};
use crate::styles::{self, Style};
use crate::tools;
use crate::workspace::Workspace;
use bravebot_config::Config;

/// The routing a turn precommits: every path and name the person gave it, each trusted for
/// having been theirs.
pub(super) fn precommit_routing(task: &Task) -> Routing {
    let mut routing = Routing::new();
    routing.insert_trusted("task", task.prompt.clone());
    for (index, file) in task.files.iter().enumerate() {
        routing.insert_trusted(format!("file_{index}"), file.clone());
    }
    for (index, path) in task.dropped_text.iter().enumerate() {
        routing.insert_trusted(format!("dropped_{index}"), path.clone());
    }
    for (index, attachment) in task.attachments.iter().enumerate() {
        routing.insert_trusted(format!("attachment_{index}"), attachment.path.clone());
    }
    if let Some(name) = &task.addressing {
        routing.insert_trusted(ADDRESSED, name.clone());
    }
    routing
}

/// Read once. A turn nobody is looping arranges its own later look, which is what a request to
/// report a change needs; a tick of a self-paced loop sets the pace of the next one; and a tick
/// the person gave an interval for decides nothing, because their interval already did.
///
/// The caller says whether there is anything to arrange at all, because only it knows: a
/// one-shot run takes one turn and exits, the desktop bridge sends no line again that the person
/// did not type into it, and a session running a line this program wrote keeps no loop over it.
/// A wait asked for there is discarded, so the turn is offered no way to ask for one rather than
/// told a watch it cannot have now exists.
/// The caller also says where a line the person typed is already looked at again by the
/// session's own loop, goal or watch, which drops the wait as well but does start another turn,
/// so the turn is told which of the three takes the next look rather than that nothing will.
///
/// A turn addressed to a definition arranges nothing later either, and arms no watch: what
/// either starts is a turn of the session's planner, holding what the definition took away
/// (ADDRESS-8).
pub(super) fn scheduling_for(task: &Task) -> tools::Scheduling {
    match task.tick {
        _ if task.addressing.is_some() => tools::Scheduling::NoLaterLook,
        Some(tick) if tick.self_paced => tools::Scheduling::PacingALoop,
        Some(_) => tools::Scheduling::TheirInterval,
        None => match task.later_look {
            LaterLook::ThisTurnArranges => tools::Scheduling::ArrangingALook,
            LaterLook::UnderALoop => tools::Scheduling::UnderALoop,
            LaterLook::UnderAGoal => tools::Scheduling::UnderAGoal,
            LaterLook::UnderAWatch => tools::Scheduling::UnderAWatch,
            LaterLook::Nothing => tools::Scheduling::NoLaterLook,
        },
    }
}

/// Whether the turn may arm a watch. A definition's addressed turn may not (ADDRESS-8), and
/// neither may a run the command line took `watch_file` away from, since the read's description
/// would otherwise send the planner to a tool that is not beside it (ARM-6).
pub(super) fn arming_for(task: &Task) -> crate::watch::Arming {
    arming_under(task, bravebot_core::tool_set::allows("watch_file"))
}

/// [`arming_for`] with the command line's answer about `watch_file` given, so it can be tried
/// without settling the process-wide limit.
pub(super) fn arming_under(task: &Task, watch_file_allowed: bool) -> crate::watch::Arming {
    match task.addressing {
        Some(_) => crate::watch::Arming::Unavailable,
        None if !watch_file_allowed => crate::watch::Arming::Unavailable,
        None => task.arming,
    }
}

/// The tool that says when this turn is asked again is offered to every turn except a tick the
/// person timed, and describes a different job on either side of that. Nothing else changes.
///
/// A delegate is offered what its capabilities reach, minus the five no delegate ever gets, and
/// a way to delegate while it sits above the bottom of the tree. Derived from the set rather
/// than named per kind, so a tool cannot be offered to a run whose gates would refuse it on
/// every call.
///
/// A turn the person addressed to a definition is offered the planner's list less what the
/// kernel narrowed away. Decided here, before the prompt is composed and before anything is
/// sent, so a name matching nothing ends the turn having spent nothing (ADDRESS-5).
///
/// A delegate in a checkout is offered no `lsp`, whatever its kind holds: the session's
/// servers are rooted at the working directory, and a path in the checkout is outside it
/// (CHECKOUT-20).
///
/// `offers_web_search` is whether a variable `webSearch.env` names holds text or a key file is
/// configured, which is what puts `web_search` on the planner's list (WEBSEARCH-4).
///
/// `ctr` is [`keeps_ctr`]'s answer for the turn, which puts `remember_ctr` on it (CTR-2).
#[expect(
    clippy::too_many_arguments,
    reason = "each argument is a value the turn has already resolved, and turn.rs is its only caller"
)]
pub(super) fn offered_tools<S: Sink>(
    task: &Task,
    workspace: &Workspace,
    delegates: &Definitions,
    advisor: Option<&str>,
    image_model: Option<&str>,
    scheduling: tools::Scheduling,
    arming: crate::watch::Arming,
    policy: &mut Policy<'_, S>,
    offers_web_search: bool,
    ctr: bool,
) -> Result<(Option<Addressed>, Vec<Tool>), Denial> {
    let Some(spec) = &task.delegate else {
        // What the command line took away is decided before the table is written, for the
        // reason a definition narrowed past `run` is below: a description naming a tool
        // that is no longer beside it sends the planner to a name that is not there.
        let running = match bravebot_core::tool_set::allows("run") {
            true => tools::Running::Offered,
            false => tools::Running::Withheld,
        };
        let reached_before = policy.delegates_reached_from(delegates);
        let mut offered = planner_table(
            task,
            advisor.is_some(),
            image_model.is_some(),
            offers_web_search,
            scheduling,
            arming,
            &reached_before,
            running,
            policy.swarm(),
            &policy.pool_names(),
            ctr,
        );
        let names: Vec<&str> = offered
            .iter()
            .map(|tool| tool.function.name.as_str())
            .collect();
        let addressed = policy.address(&names)?;
        if let Some(addressed) = &addressed {
            // Which names a definition keeps is read after the table is written, so a
            // definition narrowed past `run` leaves descriptions naming a tool that is no
            // longer beside them. Written again against what is left, which costs a second
            // table only in that case.
            //
            // So is the kinds `spawn_agent` offers where the definition named the delegates it
            // may start, since the person's turn then starts only those (DELEGATE-30), and where
            // it narrowed what the turn holds, since the kinds offered are the ones the turn's own
            // capabilities reach (DELEGATE-32).
            let without_run = !addressed.tools().iter().any(|tool| tool == "run");
            let reached = policy.delegates_reached_from(policy.delegates());
            if without_run || reached != reached_before {
                let running = match without_run {
                    true => tools::Running::Withheld,
                    false => running,
                };
                offered = planner_table(
                    task,
                    advisor.is_some(),
                    image_model.is_some(),
                    offers_web_search,
                    scheduling,
                    arming,
                    &reached,
                    running,
                    policy.swarm(),
                    &policy.pool_names(),
                    ctr,
                );
            }
            offered.retain(|tool| addressed.tools().contains(&tool.function.name));
        }
        return Ok((addressed, offered));
    };
    if let Some(inherited) = &task.inherited {
        let mut offered = inherited.tools.clone();
        inherit_need_input(&mut offered, spec, inherited.parent_may_answer);
        return Ok((None, offered));
    }
    let mut offered = tools::for_delegate(
        spec.capabilities(),
        spec.tools(),
        delegate_may_delegate(spec, delegates).then_some(&delegates.for_a_planner()),
        task.deadlines,
    );
    if workspace.checkout().is_some() {
        offered.retain(|tool| tool.function.name != "lsp");
    }
    without_processor_tools(task, &mut offered);
    Ok((None, offered))
}

/// Whether this turn keeps condition records: the person's settings turn them on, and the turn is
/// their own planner's, neither a delegate's nor a definition's run (CTR-2).
pub(super) fn keeps_ctr(setting: bool, task: &Task) -> bool {
    setting && task.delegate.is_none() && task.addressing.is_none()
}

/// Whether this turn notes failed checks and offers approved procedure records (PROCMEM-1), under
/// the same terms as condition records.
pub(super) fn keeps_procedures(setting: bool, task: &Task) -> bool {
    setting && task.delegate.is_none() && task.addressing.is_none()
}

/// The planner's list: what `for_planner` offers, then each tool the turn adds, then what the
/// command line took away. Written once so the table `offered_tools` builds first and the one it
/// builds again for a narrowed definition cannot differ in what they offer.
#[expect(
    clippy::too_many_arguments,
    reason = "each argument is a boolean or resolved turn input for building the planner tool table"
)]
#[expect(
    clippy::fn_params_excessive_bools,
    reason = "each boolean is one of the turn's own settings, read once as the table is built"
)]
fn planner_table(
    task: &Task,
    advisor: bool,
    offers_image_generate: bool,
    offers_web_search: bool,
    scheduling: tools::Scheduling,
    arming: crate::watch::Arming,
    reached: &Definitions,
    running: tools::Running,
    swarm: bool,
    pools: &[String],
    ctr: bool,
) -> Vec<Tool> {
    let mut offered = tools::for_planner(scheduling, arming, reached, task.deadlines, running);
    if advisor {
        tools::offer_advisor(&mut offered);
    }
    if offers_image_generate {
        tools::offer_image_generate(&mut offered);
    }
    tools::offer_remember(&mut offered);
    if ctr {
        tools::offer_remember_ctr(&mut offered);
    }
    tools::offer_propose_rule(&mut offered);
    if tools::keeps_links(task.keeps_links) && task.delegate.is_none() {
        tools::offer_set_link(&mut offered);
    }
    tools::offer_recall(&mut offered);
    if offers_web_search {
        tools::offer_web_search(&mut offered);
    }
    if task.courier.is_some() {
        tools::offer_message_session(&mut offered);
    }
    // Only with `swarm` on and a kind to start. With it off the list holds no `team_board`, so a
    // planner that cannot use it is not offered it (DELEGATE-36, TEAMBOARD-4). From the person's
    // settings and the definitions, never content.
    if swarm && !reached.for_a_planner().is_empty() {
        // Without the definitions that run another program's agent, which no task can be
        // (WORKER-9).
        let kinds: Vec<String> = reached
            .for_a_planner()
            .iter()
            .filter(|definition| definition.worker().is_none())
            .map(|definition| definition.name().to_string())
            .collect();
        tools::offer_team_board(&mut offered, &kinds, pools);
    }
    if task.permission_mode.get() == crate::PermissionMode::Plan {
        tools::offer_propose_plan(&mut offered);
    }
    offered.retain(|tool| bravebot_core::tool_set::allows(&tool.function.name));
    without_processor_tools(task, &mut offered);
    offered
}

/// The tools that exist only to release or process what quarantine holds back. A session started
/// with quarantine off holds nothing back, so it is offered none of them. Decided by the session's
/// stored flag and by nothing a file, a result or a server holds. The descriptions of the tools
/// that name them are written afterwards from the list that is left (`state_what_is_beside`), so
/// none of them sends the planner to a tool it was not offered.
const QUARANTINE_TOOLS: [&str; 3] = ["vet_content", "read_output", "spawn_processor"];

/// Take [`QUARANTINE_TOOLS`] off `offered` where the task's session has quarantine off.
fn without_processor_tools(task: &Task, offered: &mut Vec<Tool>) {
    if task.quarantine_off {
        offered.retain(|tool| !QUARANTINE_TOOLS.contains(&tool.function.name.as_str()));
    }
}

/// The built-ins outside the core list that a turn offers in full rather than holding back for
/// `load_tool` (TOOL-8). A name a definition's `tools:` line or `--tools` named is offered in full,
/// since a person wrote it. A tick of a self-paced loop is asked by its preamble and by the `loop`
/// skill to call `schedule_next` on every tick, so that tick is offered it in full. A turn in plan
/// mode is asked by its preamble to call `propose_plan` once the plan is settled (MODE-14), so that
/// turn is offered it in full. Decided by those lines, the scheduling mode and the permission mode,
/// and by nothing a file, a result or a server holds.
pub(super) fn named_in_full(
    task: &Task,
    delegates: &Definitions,
    addressed: Option<&Addressed>,
    scheduling: tools::Scheduling,
) -> Vec<String> {
    match (&task.delegate, addressed) {
        (Some(spec), _) => spec.tools().map(<[String]>::to_vec),
        (None, Some(addressed)) => delegates
            .get(addressed.name())
            .and_then(bravebot_core::delegate::Definition::tools)
            .map(<[String]>::to_vec),
        (None, None) => None,
    }
    .into_iter()
    .flatten()
    .chain(
        bravebot_core::tool_set::settled()
            .only
            .into_iter()
            .flatten(),
    )
    .chain(
        matches!(scheduling, tools::Scheduling::PacingALoop).then(|| "schedule_next".to_string()),
    )
    .chain(
        (task.permission_mode.get() == crate::PermissionMode::Plan)
            .then(|| "propose_plan".to_string()),
    )
    .collect()
}

/// `need_input` on a list a delegate inherited, which is its parent's own and so may hold it where
/// the parent was offered it. It is taken out, and given back only to a definition that names it and
/// whose parent can answer with `job_output` (DELEGATE-72).
pub(super) fn inherit_need_input(
    offered: &mut Vec<Tool>,
    spec: &bravebot_core::delegate::DelegateSpec,
    parent_may_answer: bool,
) {
    let names_need_input = spec
        .tools()
        .is_some_and(|named| named.iter().any(|tool| tool == "need_input"));
    offered.retain(|tool| tool.function.name != "need_input");
    // A command line's `--tools` that leaves `need_input` out takes it away here as it does on
    // every other list (DELEGATE-35), so the delegate is not offered a tool dispatch refuses.
    if names_need_input && parent_may_answer && bravebot_core::tool_set::allows("need_input") {
        tools::offer_need_input(offered);
    }
}

/// Whether a delegate is offered `spawn_agent` and told it may delegate: it sits above the bottom
/// of the tree, its definition did not leave the tool out, and the set its `spawns:` line left
/// holds a delegate to start. A line whose every name resolved to nothing leaves none, and the
/// tool's `kind` would then be an empty enumeration (DELEGATE-30).
pub(super) fn delegate_may_delegate(
    spec: &bravebot_core::delegate::DelegateSpec,
    delegates: &Definitions,
) -> bool {
    spec.may_delegate() && !delegates.for_a_planner().is_empty()
}

/// Who answers a read of what a run printed: nobody in a bypass with no screening, a check's
/// word wherever screening is asked for, and a person elsewhere. The first two hold only in a
/// turn offered read_output: a definition or a delegate left without it has no release for
/// `read` to make a round early, and making one would widen what it was confined to, and it
/// has no tool to be pointed at. The mode is read once for each answer and asked again
/// wherever it is used, since the person can leave bypassing while the turn runs.
pub(super) fn read_output_is(task: &Task, offers_read_output: bool) -> ReadOutputIs {
    released_is(task, offers_read_output)
}

/// Who answers a read of what `fetch_url` or a server's tool returned: the same answer as
/// [`read_output_is`], asked of `vet_content`, which is the release that read makes a round early.
pub(super) fn vet_content_is(task: &Task, offers_vet_content: bool) -> ReadOutputIs {
    released_is(task, offers_vet_content)
}

fn released_is(task: &Task, offered: bool) -> ReadOutputIs {
    let mode = task.permission_mode.get();
    if !offered {
        ReadOutputIs::Asked
    } else if !mode.checks_before_promoting(task.auto_vetting) {
        ReadOutputIs::Unasked
    } else if task.auto_vetting {
        ReadOutputIs::ByACheck
    } else {
        ReadOutputIs::Asked
    }
}

/// What a turn runs on and who pinned it there: the model a definition named where the turn is
/// addressed to one, and the command line's or the session's otherwise.
///
/// The definition's model where an addressed one named a model, and no turn at all where that
/// model needs a sign-in this machine has not made. Running it on the session's model instead
/// would spend past a boundary the definition drew (ADDRESS-11).
///
/// Unless the command line named a model, which outranks it. The definition's model is then
/// not asked for, so its sign-in and substitution checks do not apply, and the turn reports
/// that the definition's model was not used.
pub(super) struct ModelForTheTurn {
    /// The definition whose model this turn runs on, where one named a model: the addressed
    /// definition, or the delegate's. A skill loaded in the turn keeps that model (SKILL-15).
    /// Not a definition the command line outranked, whose model this turn does not run on.
    pub(super) pinned_by: Option<String>,
    /// Mutable in the caller because a skill loaded mid-turn may name a model of its own
    /// (SKILL-15).
    pub(super) turn_model: Option<String>,
    /// The model the definition wrote and the one it resolved to, where the definition's model is
    /// the one this turn asked for.
    pub(super) definition_model: Option<(String, String)>,
    /// Whether the turn runs on the model `planModel` named (BACKEND-56), so the answering model
    /// is not compared with the session's own.
    pub(super) on_the_plan_model: bool,
}

pub(super) fn model_for_the_turn<R: Reporter + ?Sized>(
    config: &Config,
    egress: &bravebot_net::Egress,
    started_in: crate::permission_mode::PermissionMode,
    task: &Task,
    addressed: Option<&Addressed>,
    reporter: &mut R,
    notices: &mut Vec<crate::skills::Notice>,
) -> Result<ModelForTheTurn, TurnError> {
    let named =
        addressed.and_then(|addressed| addressed.model().map(|written| (addressed, written)));
    if let (true, Some((addressed, written))) = (task.model_outranks_a_definition, named) {
        let said = t!(
            agent_model_outranked,
            definition = addressed.name(),
            model = written
        );
        reporter.notice(said.clone());
        notices.push(crate::skills::Notice::from_message(said));
    }
    // A checkout is a delegate's, and this turn is the person's own, so it works in their
    // working directory and says so rather than leave the definition's line reading as applied
    // (CHECKOUT-2).
    if let Some(addressed) = addressed.filter(|a| a.asks_for_checkout()) {
        let said = t!(agent_checkout_not_applied, definition = addressed.name());
        reporter.notice(said.clone());
        notices.push(crate::skills::Notice::from_message(said));
    }
    let definition_model = named
        .filter(|_| !task.model_outranks_a_definition)
        .map(|(_, written)| (written.to_string(), config.model_named(written)));
    // The machine-level layer first, for the reason the sign-in check below is second
    // (BACKEND-48).
    if let (Some(addressed), Some((written, resolved))) = (addressed, &definition_model)
        && let Some((file, why)) = config.model_refused(resolved)
    {
        reporter.notice(t!(
            delegate_model_refused,
            definition = addressed.name(),
            model = written,
            reason = crate::backend::refusal_reason(file, why)
        ));
        return Err(TurnError::Precommit(
            "the addressed definition's model is refused by this machine's managed layer"
                .to_string(),
        ));
    }
    if let (Some(addressed), Some((written, resolved))) = (addressed, &definition_model)
        && let Some(id) = config.unconfigured_service(resolved)
    {
        reporter.notice(t!(
            delegate_model_unconfigured,
            definition = addressed.name(),
            model = written,
            id = id
        ));
        return Err(TurnError::Precommit(
            "the addressed definition's model names a service with no provider block".to_string(),
        ));
    }
    if let (Some(addressed), Some((written, resolved))) = (addressed, &definition_model)
        && crate::backend::Backend::needs_sign_in(config, resolved)
    {
        reporter.notice(t!(
            delegate_model_needs_sign_in,
            definition = addressed.name(),
            model = written
        ));
        return Err(TurnError::Precommit(
            "the addressed definition's model needs a sign-in first".to_string(),
        ));
    }
    let pinned_by = match (addressed, &task.delegate) {
        (Some(addressed), _) => definition_model
            .as_ref()
            .map(|_| addressed.name().to_string()),
        (None, Some(spec)) => spec.model().map(|_| spec.definition().to_string()),
        (None, None) => None,
    };
    // The plan model, where the order BACKEND-56 gives puts it first. A name that cannot be used is
    // said and set aside, leaving the turn on the session's own model.
    let plan_model =
        match crate::backend::answering(config, egress, started_in, task, named.is_some()) {
            crate::backend::Answering::Plan(model) => Some(model),
            crate::backend::Answering::PlanSetAside(named) => {
                let said = t!(plan_model_unavailable, model = named);
                reporter.notice(said.clone());
                notices.push(crate::skills::Notice::from_message(said));
                None
            }
            crate::backend::Answering::Definition | crate::backend::Answering::Task => None,
        };
    let on_the_plan_model = plan_model.is_some();
    let turn_model = definition_model
        .as_ref()
        .map(|(_, resolved)| resolved.clone())
        .or(plan_model)
        .or_else(|| task.model.clone());
    Ok(ModelForTheTurn {
        pinned_by,
        turn_model,
        definition_model,
        on_the_plan_model,
    })
}

/// A delegate's is its kind's, and the planner cannot write a word of it: what it chose was a
/// name out of an enumerated set, and the set is the driver's. What both prompts share is the
/// middle of them, which is `PLANNING`.
///
/// The mode goes last of all, after the user's own standing instructions, because it is the more
/// specific thing: a rule about this turn rather than about how work is done here. On both
/// prompts, since a delegate writing files in plan mode would be the mode failing exactly where
/// nobody is watching the writes. Only plan mode says anything: see
/// `PermissionMode::instruction`. The rule files a touched path brings in come after it, so that one
/// a round adds is appended to what was sent (INSTR-16), and their heading says the mode and the
/// user's words from the command line stand over them.
///
/// `delegates` is the set the turn resolved, as narrowed by its `spawns:` lines, which decides
/// whether a delegate is told it may delegate. `started_in` is the mode the turn began in, read
/// once by the caller, which also updates it as the rounds go. `style` is the output style the
/// turn resolved, which may differ from the one the task carries (INSTR-12). `skill_mode` is the
/// name and gated words of the skill `/mode` keeps applied, which the turn read again (SKILL-21). `memory` is what a
/// definition's kept memory says, which the caller reads through its policy and so keeps hold of.
/// `vetting_offered` is whether `vet_content` is among the tools the turn was offered, which
/// decides whether the planner is sent to it for a reference it has to read. `processors` is
/// whether the run can hand a file to a processor, which a delegate's prompt follows.
#[expect(
    clippy::too_many_arguments,
    reason = "each argument is a value the turn has already resolved, and turn.rs is its only caller"
)]
pub(super) fn system_prompt(
    task: &Task,
    delegates: &Definitions,
    addressed: Option<&Addressed>,
    style: Option<&Style>,
    skill_mode: Option<(&str, &str)>,
    preamble: &crate::preamble::Preamble,
    started_in: crate::permission_mode::PermissionMode,
    kept_facts: &str,
    vetting_offered: bool,
    processors: crate::delegate::Processors,
    beside: crate::tools::Beside,
    may_ask: bool,
    memory: impl Fn(bool, bool, &str) -> String,
) -> Prompt {
    let mode = started_in.instruction().unwrap_or_default();
    if let (Some(_), Some(inherited)) = (&task.delegate, &task.inherited) {
        return inherited.system.clone();
    }
    let mut system = Prompt::default();
    match &task.delegate {
        Some(spec) => {
            system.push(
                Provenance::Driver,
                crate::delegate::prompt_for_asking(
                    spec.capabilities(),
                    spec.prompt(),
                    &memory(spec.keeps_memory(), spec.keeps_records(), spec.definition()),
                    delegate_may_delegate(spec, delegates),
                    processors,
                    spec.budget().is_some(),
                    beside,
                    may_ask,
                ),
            );
            // A checkout's commit and path are said with the task, in the first user message, and
            // not here: they differ between the delegates of one call, and the system prompt is the
            // prefix those delegates share (DELEGATE-35).
            system.extend(preamble.prompt.clone());
        }
        // `for_a_person` names tools only this side is offered, so it sits with the rest of what
        // only this side reads and ahead of `text`: the user's own instructions end that string and
        // have the last word over anything this program says about a machine.
        //
        // An addressed definition's words go after this program's and ahead of the user's own, for
        // the same reason: its file says what this turn is for, and their instructions still have
        // the last word.
        //
        // `--system-prompt` stands in for the opening alone (CLI-19): what follows it is what
        // the quarantine, the goal and the modes rest on.
        None => {
            match (task.system_prompts.replacing.as_deref(), style) {
                (Some(replacing), _) => {
                    system.push(Provenance::Trusted("command line"), replacing.trim())
                }
                // A file's words are the person's own configuration, trusted for sitting in
                // `~/.bravebot`; a built-in style's are this program's.
                (None, Some(style)) if style.origin == styles::Origin::Home => {
                    system.push(Provenance::Trusted("output style"), style.words.as_ref())
                }
                // A project's file the trust map vouched for, as its `AGENTS.md` is.
                (None, Some(style)) if style.origin == styles::Origin::Project => system.push(
                    Provenance::Trusted("project output style"),
                    style.words.as_ref(),
                ),
                (None, Some(style)) => system.push(Provenance::Driver, style.words.as_ref()),
                (None, None) => system.push(Provenance::Driver, OPENING),
            }
            system.push(Provenance::Driver, planning(beside));
            system.push(Provenance::Driver, for_a_person(beside));
            let reading =
                reading_a_reference(vetting_offered, task.auto_vetting, task.nobody_answers);
            if !reading.is_empty() {
                system.push(Provenance::Driver, format!("\n\n{reading}"));
            }
            system.push(Provenance::Driver, preamble.for_a_person.clone());
            // Which front end the person is using, as the caller that built the task said. One of
            // three fixed sentences chosen by that value, so nothing read from the workspace, a
            // tool or a record decides it, and said only to this side (INSTR-9).
            if let Some(front_end) = task.front_end {
                system.push(Provenance::Driver, format!("\n\n{}", front_end.sentence()));
            }
            if let Some(addressed) = addressed {
                system.push(
                    Provenance::Trusted("agent definition"),
                    crate::delegate::addressed_prompt(
                        addressed,
                        &memory(
                            addressed.keeps_memory(),
                            addressed.keeps_records(),
                            addressed.name(),
                        ),
                        processors,
                    ),
                );
            }
            // Ahead of the instructions files, so what the user's own `AGENTS.md` says has the last
            // word over a skill, as it has over everything this program says (SKILL-21).
            if let Some((name, words)) = skill_mode {
                system.push(
                    Provenance::Trusted("skill mode"),
                    format!(
                        "The user put the skill `{name}` in force as a mode for every turn of this \
                         session, until they leave it. Follow it:\n\n{words}"
                    ),
                );
            }
            system.extend(preamble.prompt.clone());
            // Background the person's earlier sessions kept, marked as such. Trusted because it
            // is in their own memory directory, and never instructions: the heading says so.
            system.push(Provenance::Trusted("kept facts"), kept_facts);
        }
    }
    system.push(Provenance::Driver, mode);
    // After everything else, so a rule a round adds later is appended to what was sent (INSTR-16).
    system.extend(preamble.rules.clone());
    system
}

/// The lists of the servers this session reached, settled at the start of a turn somebody asked
/// for, a tick of their loop included, which is where there is a person to put a list to
/// (SERVERS-8). A delegate settles none, since it puts no question to a person (DELEGATE-12),
/// and is offered what its parent's turn already settled. Every run is offered the tools of the
/// servers it holds a grant for and no other, and is put the lists of those alone, so a run
/// of a definition that holds no servers is offered none and asked about none either
/// (ADDRESS-7).
///
/// The offer with what settling it spent, which is this turn's since this turn is what asked.
/// Adding the offer's tools to the turn's own is the caller's.
#[expect(
    clippy::too_many_arguments,
    reason = "each argument is a value the turn has already resolved, and turn.rs is its only caller"
)]
pub(super) fn settle_servers<S: Sink, C: Confirmer, R: Reporter>(
    inputs: Inputs<'_>,
    addressed: Option<&Addressed>,
    policy: &mut Policy<'_, S>,
    confirmer: &mut C,
    reporter: &mut R,
    subscription: &mut Option<crate::shared::Spending<'_>>,
    notices: &mut Vec<crate::skills::Notice>,
    offers_vet_content: bool,
) -> Option<(crate::mcp::Offer, crate::mcp::CheckCost)> {
    let Inputs {
        config,
        egress,
        task,
        cancel,
        ..
    } = inputs;
    let holding = match (&task.delegate, addressed) {
        (Some(spec), _) => spec.capabilities().clone(),
        (None, Some(addressed)) => addressed.capabilities().clone(),
        (None, None) => held(task),
    };
    let holding = match &task.mcp {
        Some(session) => {
            // The plugins' directories are hashed again here, before any list of theirs is put to
            // the person, and a plugin found changed is named once in the session (PLUGIN-7).
            let answers = task.account_session().plugin_hook_answers();
            let held =
                session.without_plugins_that_may_not_run(session.in_a_turn(holding), answers);
            for plugin in answers.take_stopped_servers() {
                let said = t!(servers_plugin_stopped_changed, plugin = plugin);
                reporter.notice(said.clone());
                notices.push(crate::skills::Notice::from_message(said));
            }
            for plugin in answers.take_updated_servers() {
                let said = t!(servers_plugin_stopped_updated, plugin = plugin);
                reporter.notice(said.clone());
                notices.push(crate::skills::Notice::from_message(said));
            }
            held
        }
        None => holding,
    };
    let holds_a_server = holding
        .iter()
        .any(|capability| matches!(capability, Capability::McpCall(_)));
    let mut mcp = match (&task.delegate, &task.mcp) {
        (_, Some(_)) if !holds_a_server => None,
        // `--tools` names this program's own tools, so a server's are not among them, and no
        // list is put to the person for a server whose tools would not be offered.
        (_, Some(_)) if bravebot_core::tool_set::names_only() => None,
        (Some(_), Some(session)) => Some((
            session.offer().holding(&holding),
            crate::mcp::CheckCost::default(),
        )),
        (None, Some(session)) => {
            let settled = session.settle(
                policy,
                &mut crate::processor::Chat::new(config, egress, task.account_session())
                    .spending(subscription.as_mut())
                    .on(task.model.as_deref())
                    .stoppable_by(cancel),
                confirmer,
                reporter,
                task.permission_mode.get(),
                &holding,
            );
            let cost = settled.cost();
            notices.extend(
                settled
                    .notices
                    .into_iter()
                    .map(crate::skills::Notice::from_message),
            );
            Some((session.offer().holding(&holding), cost))
        }
        (_, None) => None,
    };
    // A server's tool is offered a `read` argument only where `vet_content` is on the list, since
    // that is the release the argument asks for. Set before the size is weighed, so the weight is
    // that of the definitions the planner is sent.
    if let Some((offer, _)) = &mut mcp {
        *offer = offer
            .clone()
            .inside_classes(policy)
            .reading(offers_vet_content);
    }
    // Past the size the settings name, the tools are offered by name under one `load_tool`
    // and a definition joins `offered` when the planner loads it (SERVERS-16).
    if let (Some((offer, _)), Some(threshold)) = (&mut mcp, config.defer_mcp_tools_above) {
        *offer = offer.clone().deferring_above(threshold);
        // A delegate sent its parent's list is given no definition that list lacks, so a narrower
        // offer under the size is still deferred where the parent's was (DELEGATE-35).
        if let Some(inherited) = &task.inherited {
            *offer = offer.clone().sent_with(&inherited.tools);
        }
    }
    mcp
}

/// Offer again the tools the planner loaded with `load_tool` earlier in the session (TOOL-8,
/// SERVERS-16), appended to `offered` in the order they were loaded, so the list in front of them
/// is the one the previous turn ended with.
///
/// `retained` only selects: a name is looked for among what this turn holds back and in a deferred
/// server offer, exactly as `load_tool` looks, and a name found in neither is dropped, so nothing
/// is offered that the turn would not have offered by name. Returns the names that loaded, in
/// order, and `beside` moved by each built-in tool loaded.
pub(super) fn offer_retained_loads(
    retained: &[String],
    deferred: &mut tools::Deferred,
    mcp: &mut Option<(crate::mcp::Offer, crate::mcp::CheckCost)>,
    mut beside: tools::Beside,
    offered: &mut Vec<Tool>,
) -> (tools::Beside, Vec<String>) {
    let mut loaded = Vec::new();
    for name in retained {
        if let Some(tool) = deferred.load(name) {
            beside = beside.with_loaded(&tool.function.name);
            offered.push(tool);
            loaded.push(name.clone());
        } else if let Some((offer, _)) = mcp
            .as_mut()
            .filter(|(offer, _)| offer.is_deferred() && offer.is_unloaded(name))
            && let Some(tool) = offer.load(name)
        {
            offered.push(tool);
            loaded.push(name.clone());
        }
    }
    (beside, loaded)
}
