//! Plan then execute.
//!
//! The other mode in this crate is a loop: the model sees a result, decides what to do next,
//! sees that result, and so on. This one decides everything first. One model call turns the
//! task string into a step list, the kernel freezes it, and a driver walks it with no model in
//! the control path at all. Nothing a step reads can add a step, remove one, or change which
//! slot feeds which, because by the time the first byte is read the program is already fixed.
//!
//! This follows the plan-then-execute architecture in the SafeHouse specification, whose three
//! planning phases survive here as they are written there.
//!
//! # The phases
//!
//! 1. **Abstract planning**, in two calls, neither of which has tools.
//!    1. **Shape.** What has to happen, in plain words, as if a person were doing it. No JSON,
//!       no slots, no capability names. This is where the goal gets stated.
//!    2. **Fit.** The same work, expressed for a machine that cannot look at anything before
//!       deciding. This is the hard half, and separating it is what makes it hard *visibly*:
//!       a plan that assumed it would see a result has to become a transform here, or be
//!       declared impossible.
//!
//!    Two calls rather than one, and the reason it is still sound is not the count. It is that
//!    the planner's context holds the task string and the driver's own words and has never been
//!    shown anything else, which is as true of the second call as of the first. That is not a
//!    property of this mode: the planner is never shown untrusted content in either mode, since
//!    `Policy::present` quarantines it and hands over a reference.
//!    `Policy::before_planning` is where that is written down so a change has to get past it.
//!
//!    No step has read anything at this point either, which is a separate fact and worth
//!    keeping separate: the planning policy holds no read capability at all, so it is not that
//!    nothing happened to read, it is that nothing could have.
//!
//!    What is still refused is a *re-plan*: a plan that fails validation fails the run, and
//!    nothing replans once a step has read something. The one exception is a plan the connector
//!    check refuses, which the fit call is shown with the check's words and asked for once more,
//!    before anything is read.
//!
//!    Splitting also separates two failure modes that used to look identical from outside. A
//!    run that goes wrong now says whether the model misunderstood the goal, which the shape
//!    shows, or fitted it badly to the tool set, which the manifest shows, or was refused by a
//!    gate, which the audit trail shows. Both artefacts are kept and reported.
//!
//! 2. **Concrete mapping.** Deterministic, no model. Capability names become tool names through
//!    a table the model has never seen.
//! 3. **Structural validation.** Deterministic, no model, in the kernel.
//!    [`bravebot_core::policy::Policy::adopt_manifest`] refuses a plan from a context that met
//!    anything untrusted, then [`bravebot_core::manifest::validate`] refuses one that is not well
//!    formed. Any violation fails the run; a manifest is never half adopted.
//!
//! Phase 2 is thinner here than in the specification, and the reason is worth stating rather
//! than papering over. There the mapping injects provider URLs, MCP tool names, and API bases
//! from an operator registry, so that a malicious domain cannot reach the planner. A coding
//! agent working in one directory has no providers to inject: the whole of its world is the
//! workspace the user opened. What remains is the part that still buys something, which is that
//! the planner names capabilities and never tool names.
//!
//! The specification's `CAPABILITY_LABEL` has no counterpart here either, and its absence is an
//! improvement rather than a gap. A static table mapping capability to label cannot express a
//! trust map keyed by path, so the label a read produces stays what it already was: the kernel's
//! decision at the moment of observation, from the path and the user's own trust rules.
//!
//! # What this mode cannot do
//!
//! `edit_file` is unavailable, because locating a passage to replace means having read the file
//! and the planner has read nothing. `todo_write` is unavailable because the manifest is a
//! better task list than a narrated one, having been fixed in advance. And there is no
//! conversation to resume: the planner is never shown a result, so there is nothing for a second
//! turn to continue. A manifest run is one run, start to finish.

use bravebot_aichat::protocol::{ChatRequest, Effort, Message, Part};
use bravebot_config::Config;
use bravebot_core::cancel::Cancel;
use bravebot_core::capability::{Capability, CapabilitySet, ConnectorName};
use bravebot_core::event::Sink;
use bravebot_core::label::Label;
use bravebot_core::manifest::{self, Arg, Block, Draft, DraftStep, Manifest, Step, Tier};
use bravebot_core::policy::{Destination, Policy, ReleasePlan, Routing};
use bravebot_core::processor::ProcessorSpec;
use bravebot_core::slot::{SlotId, SlotStore};
use bravebot_core::trust::TrustStore;
use bravebot_core::value::Labelled;
use bravebot_net::Egress;
use serde_json::Value;
use std::collections::BTreeMap;

use crate::confirm::{Confirmer, Decision, Intent, ManifestRequest, Remark, WriteRequest};
use crate::conversation::Conversation;
use crate::processor::Chat;
use crate::report::{Activity, Phase, Reporter};
use crate::server_calls::Servers;
use crate::turn::{Outcome, Task, TurnError};
use crate::workspace::Workspace;

mod blocks;

/// What the goal call is told where a connector is installed. Added to [`SHAPE_PROMPT`] rather
/// than written into it, because a planner with no connector must not be told it can reach one.
const CONNECTOR_SHAPE: &str = "\
It can also read from and act on the person's accounts at the services listed under connectors \
below, and only in the ways listed there for each: a step may fetch what a connector offers to \
read, or act with what it offers to do. It reaches them directly, so there is nothing to look up \
and nothing to ask for: fetching is a step. Every act is approved by the person, against the exact \
text, before it is sent. The connectors listed are installed and usable now: never say that one \
of them is unavailable. Do not refuse a connector task for a limit the listing does not state: plan \
it, and the checks refuse what is not allowed and say why.";

/// What the goal call is told where a session has a server tool a plan may call.
const SERVER_SHAPE: &str = "\n\
It can also call the tools of servers a person has vouched for, listed below as alias:tool. A step \
may call one tool with arguments written out in the plan. What a call returns is shown to the \
person and is not available to later steps, so nothing a call returns can be an argument of \
another. Approving the plan, whose line shows each call in full, approves the call, though a rule \
or the server's declaration may still put it to the person as it comes up. The plan is fixed \
before anything is read, so a wrong name cannot be recovered from: never guess the name of a \
folder, file or other thing the task does not give. Where it gives none, use a tool that needs no name, or leave an \
optional name out so the tool uses its own default. The tools:";

/// Added to [`SERVER_SHAPE`] where a listed tool lets a row of an apply step fill an argument.
const SERVER_APPLY_SHAPE: &str = "\n\
A tool listed with apply can be called once for each item of a list that was read: an isolated \
processor reads the list and proposes the calls, such as which folder each bookmark goes in and \
what the new folders are called; the person approves the whole list before any call is made, \
unless the person's declaration marks every tool of the step plan-covered, when approving the plan \
covers it. The step's own processor decides its calls, and what became of each is shown after, \
so a step that drafts or shows a grouping beforehand describes calls that will not be made. \
So a task that reorganises many items is one read, then one apply, and no process or answer step \
besides to propose or preview what the apply will do. The read must return the items \
themselves, each with what the calls need, such as every bookmark with its url, and not only the \
names of the places that hold them; where unsure which read does, prefer one that needs no name. \
Where a later call names something an earlier call of the step creates, such as the folder a \
bookmark moves into, and the list's entries already name such things, let that argument take \
either, as [{\"row\": \"tool.argument\"}, {\"entry\": \"field\"}], so an existing one is used \
rather than made twice.";

/// Added to [`SERVER_SHAPE`] where a listed tool is marked read-only.
const SERVER_READ_SHAPE: &str = "\n\
A tool marked read-only may instead be read: what it returns goes into a slot, as a file read \
does, so later steps can transform it or show it. Its arguments are still written out in the \
plan, and reads come before every call that acts.";

/// What the first planning call is told.
///
/// Deliberately knows nothing about slots, capabilities or JSON. Asking for the goal in plain
/// words first is not politeness to the model: it is the artefact a person reads when a run
/// does the wrong thing, and it is the difference between "it misunderstood me" and "it
/// understood me and could not express it".
///
/// It must nonetheless say that **an agent will carry this out and can read the workspace**. An
/// earlier version left that out, on the grounds that the first call should not think about
/// mechanism at all, and the model drew the only other conclusion available: that it was being
/// asked the question itself, could not see the files, and should ask the user to paste them.
/// The fit call then correctly refused to express "wait for the user" as a static manifest, and
/// a run failed at phase one for want of a sentence. Never remove it again.
const SHAPE_PROMPT: &str = "\
You are planning work in a code workspace. Say what has to happen to finish the task, as a short
numbered list, in plain words. Describe the goal and the steps someone would take.

An agent will carry out what you describe. It can read files in the workspace, search them, and
write them. So plan the reading: say which files should be read and what should be worked out
from them. You are not being asked to do the work and you are not expected to have seen any code.

Never ask for anything to be pasted or provided. Nothing will answer you: this is the only thing
you will be asked, and a plan that waits for a reply cannot be carried out. If you need to see a
file, that is a step, not a question.

Do not write JSON and do not name tools. How each step is carried out is somebody else's problem.

Be specific about which files are involved where the task names them, and say plainly where it \
does not name them and something will have to be searched for. If the task cannot be finished by \
reading and writing files in this workspace, say so and say why.

Keep it under ten lines.";

/// What the second planning call is told, on top of the capability catalogue.
///
/// Its whole job is the translation the first call was allowed to ignore: turning "look at this
/// and then decide" into something a machine with no ability to decide can run.
///
/// It says outright that a transform may decide whether to change anything, because otherwise
/// the translation has no answer for the commonest plan there is: change the file that does X,
/// where nothing here knows which file that is. A planner that may not look and may not branch
/// can still read every candidate and let a transform judge each one, and that reads as an
/// invention rather than an obvious move unless it is written down. It costs the guarantee
/// nothing. Each write still names its own path, fixed in the manifest before the run, and the
/// only thing the transform's judgement moves is which bytes land in a slot nobody reads.
const FIT_PROMPT: &str = "\
You are given a plan written as if the work could be done by someone who looks at things and \
then decides. Rewrite it as a static manifest for a machine that cannot do that.

There is no second turn. You will never be shown what a step produced, you cannot branch on it, \
and nothing can be added or changed once you have answered. Every step is fixed now.

The translation that matters: anywhere the plan says to look at something and then decide, the \
deciding has to happen inside a TRANSFORM, which is an isolated model that does see the text. \
Read into a slot, transform the slot, and act on what the transform produced. If some part of \
the plan cannot be expressed that way, say so rather than approximating it.

A TRANSFORM may be told to decide whether to change anything at all: rewrite the document if it \
is the one the task is about, and return it exactly as it was if it is not. That is how a fixed \
plan copes with not knowing which file is the right one. Read each candidate into its own slot, \
transform each with the same instruction, and write each one back to the path it was read from. \
No step has to be looked at first and nothing branches. Tell the transform the file's name and \
what the change is for, since it knows nothing else.";

/// The shape of the answer the second call must give.
///
/// It names capabilities, never tools. Kept apart from [`FIT_PROMPT`] because one says what the
/// job is and the other says what the output must look like, and the second is the part that
/// has to agree with the schema in the kernel.
const MANIFEST_PROMPT: &str = "\
Output ONLY valid JSON, with no prose, no explanation and no code fences. The shape is:

  {\"steps\": [{\"capability\": \"NAME\", \"args\": {...}}, ...]}

If the task cannot be done as a fixed list of these steps, output ONLY:

  {\"error\": \"<brief reason>\"}

Slots carry data between steps. A step that reads something names an out_slot to put it in, and \
a later step names that slot to use it. You choose the slot names; use short lowercase words. \
Every slot must be written by an earlier step before anything reads it, and no slot is written \
twice.

Rules that the manifest is checked against, so a plan breaking one is refused outright:

- Every read and every transform comes before the first write or answer. Nothing reads the \
  workspace after the plan has changed it.
- Paths are workspace-relative. No leading slash, no '..' anywhere in them.
- A path, directory, pattern or include is one string, never a list and never a number.
- A write takes either contents or from_slot, never both and never neither.
- At most one ANSWER step, and it says which slot holds the answer.

You cannot read a file yourself, so you cannot know what one contains. To say something about a \
file's contents, read it into a slot and TRANSFORM that slot: the transform is an isolated model \
that does see the text. To answer the user, ANSWER a slot a transform produced. Only use \
FILE_WRITE with contents for a file whose whole body you can write from the task alone.

A slot that FILE_READ fills holds the text that read returned, the whole file unless offset or \
limit pages it, and FILE_WRITE from_slot can write that slot to any workspace path. So to copy a \
file, read the whole of it into a slot and write that slot to the new path, with no TRANSFORM \
between the two. Do not give the copy's body as contents, since you cannot know it.

A transform's answer belongs to the document it was given, and FILE_WRITE from_slot writes it \
back to that file and to no other workspace path. So to rewrite a file, read the whole of that one \
file into a slot and transform that slot alone. A transform over several slots, or over anything \
but a whole file, answers for no document: ANSWER can show what it produced, and no write can take \
it.";

/// How the planner is told about one capability.
///
/// The tool name is deliberately absent. What the planner picks from is a set of names and
/// argument lists, and the mapping from those to the code that runs is the driver's.
struct Advertised {
    capability: &'static str,
    tool: &'static str,
    tier: Tier,
    /// The kernel capability the step needs, where it needs one. A transform needs none: it is
    /// gated by `Policy::before_processor`, which decides what it may read rather than whether
    /// it may run.
    gate: Option<Capability>,
    summary: &'static str,
    args: &'static str,
}

/// The registry. Operator-controlled, never model-authored, and the only route from a
/// capability name to a tool name.
const REGISTRY: &[Advertised] = &[
    Advertised {
        capability: "FILE_READ",
        tool: "read_file",
        tier: Tier::Fetch,
        gate: Some(Capability::FileRead),
        summary: "Read one workspace file into a slot",
        args: "path*, out_slot*, offset, limit",
    },
    Advertised {
        capability: "FILE_LIST",
        tool: "list_files",
        tier: Tier::Fetch,
        gate: Some(Capability::FileRead),
        summary: "List workspace files under a directory into a slot",
        args: "directory*, pattern, out_slot*",
    },
    Advertised {
        capability: "FILE_SEARCH",
        tool: "search",
        tier: Tier::Fetch,
        gate: Some(Capability::FileRead),
        summary: "Find a literal substring in workspace files, into a slot",
        args: "pattern*, directory, include, out_slot*",
    },
    Advertised {
        capability: "CONNECTOR_FETCH",
        tool: manifest::CONNECTOR_FETCH,
        tier: Tier::Fetch,
        // The capability names the connector, which only the step says, so the handler asks for
        // it rather than the registry.
        gate: None,
        summary: "Fetch from an account through an installed connector, into a slot",
        args: "connector*, resource*, place (unless the resource uses none), item, select, with, out_slot*",
    },
    Advertised {
        capability: "TRANSFORM",
        tool: "process",
        tier: Tier::Process,
        gate: None,
        summary: "Summarise or rewrite slots into a new slot, through an isolated model \
                  with no tools",
        args: "reads* (list of slot names), instruction*, out_slot*",
    },
    Advertised {
        capability: "FILE_WRITE",
        tool: "write_file",
        tier: Tier::Act,
        gate: Some(Capability::FileWrite),
        summary: "Write a workspace file, from a slot or from a body you give here",
        args: "path*, and exactly one of contents or from_slot",
    },
    Advertised {
        capability: "CONNECTOR_ACT",
        tool: manifest::CONNECTOR_ACT,
        tier: Tier::Act,
        gate: None,
        summary: "Act on an account through an installed connector. A person approves exactly \
                  what changes in the credential authority before anything is sent",
        args: "connector*, resource*, place*, item, select, with, take (with values taken from \
               fields earlier fetches record, as key:slot.field), path, option, on (the slot of a \
               fetch whose item this acts on), title, and exactly one of contents or from_slot \
               unless the resource takes no text",
    },
    Advertised {
        capability: "SERVER_CALL",
        tool: manifest::MCP_CALL,
        tier: Tier::Act,
        // The capability names the server, which only the step says, so the handler asks for it.
        gate: None,
        summary: "Call one tool of an MCP server a person has vouched for. The arguments are \
                  written out in full here and fixed, so approving the plan approves the call, \
                  and what it returns is shown to the person",
        args: "server* (an alias from the list below), tool*, arguments (a JSON object; nothing \
               a step read can be named in it)",
    },
    Advertised {
        capability: "SERVER_READ",
        tool: manifest::MCP_READ,
        tier: Tier::Fetch,
        gate: None,
        summary: "Call one tool of an MCP server a person has vouched for that is marked \
                  read-only, and put what it returns in a slot. The arguments are written out in \
                  full here and fixed, so approving the plan approves the call",
        args: "server* (an alias from the list below), tool* (one marked read-only), out_slot*, \
               arguments (a JSON object; nothing a step read can be named in it)",
    },
    Advertised {
        capability: "APPLY",
        tool: manifest::APPLY,
        tier: Tier::Act,
        gate: None,
        summary: "For each item of a list a SERVER_READ step read, call tools of one server listed \
                  with apply: an isolated processor proposes the calls, and the person approves the \
                  whole list before any is made, or, where every tool of the step is marked \
                  plan-covered, approving the plan covers them",
        args: "server*, tools* (comma-separated tool names of that server), lists* (a list of \
               slot names: the slots SERVER_READ steps filled, the first being the main one), \
               entries (where each list is in its reply, as a JSON pointer such as /items, or an \
               object of pointers by list, where a reply is not the list itself), instruction* \
               (what to do with the items, for the processor), arguments* (a JSON object: for \
               each tool, each argument with its kind), max_rows, max_new",
    },
    Advertised {
        capability: "ANSWER",
        tool: manifest::ANSWER,
        tier: Tier::Act,
        gate: None,
        summary: "Show the user what a slot holds. This is the only way a plan replies",
        args: "from_slot*",
    },
];

fn advertised_for(capability: &str) -> Option<&'static Advertised> {
    REGISTRY.iter().find(|entry| entry.capability == capability)
}

/// Whether the catalogue offers an entry: a connector step only where some connector is usable,
/// and a server call only where a tool is offered.
fn offered(
    entry: &Advertised,
    connectors: &crate::connectors::Connectors,
    servers: &Servers,
) -> bool {
    match entry.tool {
        manifest::MCP_CALL => servers.any(),
        manifest::MCP_READ => servers.any_read_only(),
        manifest::APPLY => servers.any_applicable(),
        tool => connectors.any() || !manifest::is_connector(tool),
    }
}

/// The entry of `registry` that runs the tool of the step at `index`, or the refusal that ends the
/// run before the step starts where none does (MANIFEST-5).
fn handler_for(
    registry: &'static [Advertised],
    index: usize,
    tool: &str,
) -> Result<&'static Advertised, TurnError> {
    registry
        .iter()
        .find(|entry| entry.tool == tool)
        .ok_or_else(|| TurnError::Precommit(format!("step {}: no handler for '{tool}'", index + 1)))
}

/// The catalogue the planner is shown: names, one-line summaries, and argument lists.
fn catalogue(connectors: &crate::connectors::Connectors, servers: &Servers) -> String {
    let mut lines = String::from("Capabilities. Arguments marked * are required.\n");
    let mut tier = None;
    for entry in REGISTRY
        .iter()
        .filter(|entry| offered(entry, connectors, servers))
    {
        if tier != Some(entry.tier) {
            tier = Some(entry.tier);
            lines.push_str(&format!("\n{}:\n", tier_heading(entry.tier)));
        }
        lines.push_str(&format!(
            "  {} - {}. args: {}\n",
            entry.capability, entry.summary, entry.args
        ));
    }
    if connectors.any() {
        lines.push_str(&connectors.catalogue());
    }
    lines.push_str(&servers.catalogue());
    lines.push_str(&connectors.refused());
    lines
}

fn tier_heading(tier: Tier) -> &'static str {
    match tier {
        Tier::Fetch => "Tier 1, reads (no model involved)",
        Tier::Process => "Tier 2, transforms (isolated model, no tools)",
        Tier::Act => "Tier 3, actions (these come last)",
    }
}

/// Why a run could not start.
///
/// Distinct from a step failing: nothing has happened yet, and nothing will.
#[derive(Debug)]
pub enum PlanError {
    /// The planner said it could not do the task, in its own words.
    Refused(String),
    /// What came back was not the JSON shape asked for.
    Malformed(String),
    /// The planner named something the registry does not have.
    UnknownCapability(String),
}

impl std::fmt::Display for PlanError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Refused(reason) => write!(f, "no plan was made: {reason}"),
            Self::Malformed(detail) => write!(f, "the plan was not usable: {detail}"),
            Self::UnknownCapability(name) => {
                write!(f, "the plan names '{name}', which is not a capability")
            }
        }
    }
}

/// Phase 1's output, read into the shape phase 2 works on.
///
/// Not validation. Anything this rejects is a document that is not a plan at all, which is a
/// different question from whether a plan is well formed. That question belongs to the kernel.
fn parse(source: &str) -> Result<Draft, PlanError> {
    let document: Value = serde_json::from_str(document_in(source))
        .map_err(|e| PlanError::Malformed(format!("not JSON: {e}")))?;

    // The planner's own way of saying it cannot do this. Honoured rather than treated as a
    // malformed plan, because "I cannot plan this" is a useful answer and a person should get
    // it in the planner's words.
    if let Some(reason) = document.get("error").and_then(Value::as_str) {
        return Err(PlanError::Refused(reason.to_string()));
    }

    let steps = document
        .get("steps")
        .and_then(Value::as_array)
        .ok_or_else(|| PlanError::Malformed("no 'steps' array".to_string()))?;

    parse_steps(steps)
}

/// The steps of a plan document, in the shape a planner writes them and a recipe holds them.
fn parse_steps(steps: &[Value]) -> Result<Draft, PlanError> {
    let mut draft = Vec::with_capacity(steps.len());
    for (index, step) in steps.iter().enumerate() {
        let capability = step
            .get("capability")
            .and_then(Value::as_str)
            .ok_or_else(|| {
                PlanError::Malformed(format!("step {} names no capability", index + 1))
            })?;

        let mut parsed = DraftStep::new(capability);
        if let Some(args) = step.get("args").and_then(Value::as_object) {
            for (key, value) in args {
                // An optional argument the planner declined. Absent and null say the same
                // thing, and a model writing null is being idiomatic rather than wrong.
                if value.is_null() {
                    continue;
                }
                // A call's arguments, and an apply step's entries, are a JSON object a planner
                // writes as one. The step carries each as the object's text, so the grammar below
                // stays three shapes.
                let object_as_text = (matches!(key.as_str(), "arguments" | "entries")
                    && value.is_object())
                .then(|| Arg::Text(value.to_string()));
                let arg = object_as_text.or_else(|| read_arg(value)).ok_or_else(|| {
                    PlanError::Malformed(format!(
                        "step {}: '{key}' is not text, a whole number, or a list of names",
                        index + 1
                    ))
                })?;
                parsed = parsed.with(key.clone(), arg);
            }
        }
        draft.push(parsed);
    }

    Ok(Draft::new(draft))
}

/// One JSON value as one argument, or nothing.
///
/// Deliberately narrow. A manifest is a program the driver executes step by step, and a value
/// shape it has no case for would have to be interpreted at run time by something.
fn read_arg(value: &Value) -> Option<Arg> {
    match value {
        Value::String(text) => Some(Arg::Text(text.clone())),
        Value::Number(number) => number.as_u64().map(Arg::Count),
        Value::Array(entries) => entries
            .iter()
            .map(|entry| entry.as_str().map(str::to_string))
            .collect::<Option<Vec<_>>>()
            .map(Arg::List),
        _ => None,
    }
}

/// The plan document inside a chat reply, with its packaging removed.
///
/// A planning call is a chat call, and models answer chat the way chat is written: a reasoning
/// block, then the document inside a markdown fence. Neither is part of the plan, and most of the
/// catalogue answers this way, so a parser that reads the whole reply throws away correct plans
/// over their wrapping.
///
/// What is not removed is prose. `a_plan_wrapped_in_prose_is_refused` states the rule this keeps:
/// a plan recovered from a paragraph is a plan nobody wrote, and hunting for the first brace in
/// "I could do {this} or {that}" produces exactly that. A fence and a reasoning block are
/// different in kind because both are delimited, so taking the wrapping off cannot pick the wrong
/// document.
fn document_in(reply: &str) -> &str {
    let text = reply.trim();
    let text = without_leading_reasoning(text);
    unfenced(text).unwrap_or(text)
}

/// `text` with a leading `<think>...</think>` block removed.
///
/// Leading only. A tag further in is inside the document, and removing it would be editing the
/// plan rather than unwrapping it.
fn without_leading_reasoning(text: &str) -> &str {
    for (open, close) in REASONING_TAGS {
        if let Some(rest) = text.strip_prefix(open)
            && let Some(at) = rest.find(close)
        {
            return rest[at + close.len()..].trim_start();
        }
    }
    text
}

/// Whether the slot the step at `index` fills is only ever shown to the person: read by at least
/// one later step, and by nothing but the plan's answers.
fn shown_only(plan: &Manifest, index: usize) -> bool {
    let Some(slot) = plan.steps()[index].out_slot() else {
        return false;
    };
    let mut readers = plan.steps()[index + 1..]
        .iter()
        .filter(|later| later.reads().contains(slot))
        .peekable();
    readers.peek().is_some() && readers.all(|later| later.tool() == manifest::ANSWER)
}

/// What a process step's instruction gains when its first answer marked no document.
const MARK_AGAIN: &str = "Your last answer marked no document. Give the whole result after the \
line that marks where the document begins.";

/// The tags a reply may open with. Written out rather than built from names so the set a reader
/// has to trust is visible, and so nothing is allocated to look for one that is not there.
const REASONING_TAGS: [(&str, &str); 3] = [
    ("<think>", "</think>"),
    ("<thinking>", "</thinking>"),
    ("<reasoning>", "</reasoning>"),
];

/// The document inside a fence that wraps the whole of `text`, or `None`.
///
/// The same test `bravebot_core::fence` applies to a processor's answer on `main`: the first line
/// opens a fence, the last closes one, and nothing between them closes it early. A fence that
/// closes in the middle means the reply is prose containing a block rather than one block, and
/// that is the case this must not touch.
fn unfenced(text: &str) -> Option<&str> {
    let (opening, rest) = text.split_once('\n')?;
    let marker = backticks(opening.trim_end());
    // Three or more, as markdown requires. The rest of the opening line is the language, which
    // may be anything but must not contain a backtick.
    if marker < 3 || opening.trim_end()[marker..].contains('`') {
        return None;
    }

    let (body, closing) = rest.rsplit_once('\n')?;
    let closing = closing.trim();
    if backticks(closing) < marker || !closing.trim_matches('`').is_empty() {
        return None;
    }
    if body
        .lines()
        .any(|line| backticks(line.trim_start()) >= marker)
    {
        return None;
    }

    Some(body.trim())
}

/// How many backticks a line opens with.
fn backticks(line: &str) -> usize {
    line.chars().take_while(|c| *c == '`').count()
}

/// Phase 2. Capability names become tool names, deterministically and with no model.
///
/// The rewrite is the whole of it: a step keeps its arguments and gains the name of the code
/// that will run it. A capability the registry does not have fails here rather than at the
/// schema, so the message says what went wrong in the planner's own vocabulary.
///
/// A connector step where no connector is usable, and a server call where no tool is offered, is
/// a capability the catalogue did not offer, so it is refused as any other unknown name is.
fn map_to_concrete(
    draft: Draft,
    connectors: &crate::connectors::Connectors,
    servers: &Servers,
) -> Result<Draft, PlanError> {
    let mut mapped = Vec::with_capacity(draft.steps.len());
    for step in draft.steps {
        let entry = advertised_for(&step.tool)
            .filter(|entry| offered(entry, connectors, servers))
            .ok_or_else(|| PlanError::UnknownCapability(step.tool.clone()))?;
        mapped.push(DraftStep {
            tool: entry.tool.to_string(),
            args: step.args,
        });
    }
    Ok(Draft::new(mapped).with_blocks(draft.blocks))
}

/// The summary shown before anything runs.
///
/// The specification calls this the task accomplishment template, and it is the point at which
/// a person can still say no to the whole thing. Every destination in it was fixed while the
/// only input in existence was the task string, so what is on the screen is what will happen.
fn template(plan: &Manifest) -> String {
    let mut lines = String::from("Plan, fixed before anything runs:\n");
    for index in 0..plan.len() {
        lines.push_str(&format!("  {}\n", numbered(plan, index)));
    }
    lines
}

/// One step, numbered, as it reads to a person.
///
/// One function because three places show the same step and they have to agree: the summary, the
/// question that has to be answered before anything runs, and the record left behind. A step
/// described one way in the question and another in the record leaves nobody able to say afterwards
/// what was approved.
///
/// The files a step names are drawn through [`crate::confirm::shown_name`], as every other prompt
/// draws a file. Which fields those are is the tool's contract, never the value.
fn numbered(plan: &Manifest, index: usize) -> String {
    format!(
        "{}. [{}] {}",
        index + 1,
        plan.steps()[index].tier(),
        plan.describe_step_spelled(index, &crate::confirm::shown_name)
    )
}

/// Run one task as a manifest.
///
/// Two policies, and the split is the mode rather than an artefact. The first holds the
/// planning call and has no capability but the network, so a bug that tried to read a file
/// during planning is refused by the capability gate rather than by anyone remembering not to.
/// It is finished before the second begins, and the second's routing comes from the plan the
/// first produced, which is what "the routing lock happens before anything is fetched" means
/// when written as code.
#[expect(
    clippy::too_many_arguments,
    reason = "the run's collaborators, which run_recording takes with the trust map lent instead of owned"
)]
pub fn run<S: Sink, C: Confirmer, R: Reporter>(
    config: &Config,
    egress: &Egress,
    workspace: &Workspace,
    task: &Task,
    confirmer: &mut C,
    reporter: &mut R,
    sink: &mut S,
    mut trust: TrustStore,
    cancel: &Cancel,
) -> Result<Outcome, TurnError> {
    run_recording(
        config, egress, workspace, task, confirmer, reporter, sink, &mut trust, cancel,
    )
}

/// [`run`], with the session's trust map lent instead of handed over.
///
/// Rules a person's gesture recorded are left in `trust` whether the run finishes, fails or is
/// stopped: `dropping.md` DROP-2 has a dropped file trusted for the rest of the session, and
/// [`crate::attached::read`] writes that rule back on failure for the same reason. Every ordinary
/// ending also leaves the current file decisions, including downgrades from completed writes.
#[expect(
    clippy::too_many_arguments,
    reason = "the run's collaborators and a lent trust map, which run_accounted receives with the accounting added"
)]
pub fn run_recording<S: Sink, C: Confirmer, R: Reporter>(
    config: &Config,
    egress: &Egress,
    workspace: &Workspace,
    task: &Task,
    confirmer: &mut C,
    reporter: &mut R,
    sink: &mut S,
    trust: &mut TrustStore,
    cancel: &Cancel,
) -> Result<Outcome, TurnError> {
    let mut accounting = Accounting::default();
    let began = std::time::Instant::now();
    let result = run_accounted(
        config,
        egress,
        workspace,
        task,
        confirmer,
        reporter,
        sink,
        trust,
        cancel,
        &mut accounting,
    );
    accounting.elapsed.wall = began.elapsed();
    accounting.publish(reporter);
    result.map(|mut done| {
        done.timing = accounting.spent.timing;
        done
    })
}

#[derive(Default)]
struct Accounting {
    spent: crate::Spent,
    elapsed: crate::timing::Elapsed,
    /// The backend the planning calls were sent to, set by the client that sent them.
    answered_by: Option<crate::BackendKind>,
}

impl Accounting {
    fn publish(&mut self, reporter: &mut impl Reporter) {
        self.spent.timing = self.elapsed.finish(&self.spent);
        reporter.spent(self.spent);
    }
}

#[expect(
    clippy::too_many_arguments,
    reason = "the run's collaborators and trust map, plus the accounting that run_recording owns and publishes"
)]
#[expect(
    clippy::too_many_lines,
    reason = "one run in order, from where its plan came from to its outcome"
)]
fn run_accounted<S: Sink, C: Confirmer, R: Reporter>(
    config: &Config,
    egress: &Egress,
    workspace: &Workspace,
    task: &Task,
    confirmer: &mut C,
    reporter: &mut R,
    sink: &mut S,
    trust: &mut TrustStore,
    cancel: &Cancel,
    accounting: &mut Accounting,
) -> Result<Outcome, TurnError> {
    // A pipe is quarantined context in a turn. Here it would be dropped: the plan is frozen
    // before anything is observed, and there is no slot for bytes the planner never named.
    // Failing loudly is the alternative to `cat notes.md | bravebot --mode manifest -p`
    // running against an empty prompt and a discarded pipe.
    if task.piped.is_some() {
        return Err(TurnError::Precommit(
            "piped input cannot join a manifest run: the plan is fixed before anything is \
             observed, so a pipe would be dropped. Name a workspace file instead."
                .into(),
        ));
    }

    // As a turn's are, and for the same reason (MEMORY-5): a step can write a definition's
    // memory, and one an earlier session left untrusted is read back untrusted here too.
    let workspace = &workspace.clone().keeping_memories(task.home.clone());
    for path in crate::memory::recorded(workspace, task.home.as_deref())
        .into_iter()
        .chain(crate::memory::left_stages(workspace, task.home.as_deref()))
    {
        trust.distrust(&path);
    }

    let mut subscription =
        crate::turn::discover_subscription(config, egress, task.model.as_deref());

    // Owned here rather than inside either half, so a failure in either one still comes back
    // with everything that got as far as existing.
    let mut attempt = Attempt::default();

    // Before the planner's policy exists, because that policy is the network and nothing else: a
    // planner cannot read. What a person dropped onto the line is read here instead, under a policy
    // of its own, and the plan is still fixed before anything the plan itself could look at. See
    // [`crate::attached`].
    //
    // The run's own map, lent rather than copied, because dropping a file records a rule for it
    // (`dropping.md` DROP-2) and that rule is the person's rather than this read's: a copy left
    // behind here would make the file trusted for the length of the read and untrusted for every
    // step of the plan that touches it afterwards.
    let dropped = match crate::attached::read(workspace, &task.attachments, trust, sink) {
        Ok(dropped) => dropped,
        Err(error) => return Err(stopped(attempt, error)),
    };

    // The definitions in the person's own state directory, read once for the run. The planner is
    // told about them and the plan is checked against them; nothing from a service is involved.
    let mut connectors = crate::connectors::Connectors::load(task.home.as_deref());
    // The lists of the servers the session reached are put to the person first, as a turn's start
    // puts them, so the planner is shown the names of the lists that were vouched for (MANIFEST-15).
    match Servers::settle(
        task,
        config,
        egress,
        confirmer,
        reporter,
        sink,
        subscription.as_mut(),
        cancel,
    ) {
        Ok(settling) => {
            accounting.spent.add_unbudgeted_counted(
                crate::outcome::Purpose::Server,
                settling.usage,
                settling.cache_misses,
            );
            accounting.elapsed.stalled += settling.waited;
            accounting.publish(reporter);
        }
        Err(error) => return Err(stopped(attempt, error)),
    }
    let servers = Servers::of(task);

    let puts_lists = confirmer.can_put_apply_lists();
    let source = match &task.recipe {
        Some(request) => stored(
            workspace,
            task,
            request,
            &connectors,
            &servers,
            puts_lists,
            confirmer,
            reporter,
            sink,
            cancel,
            &mut attempt,
        ),
        None => plan(
            config,
            egress,
            task,
            &connectors,
            &servers,
            puts_lists,
            &dropped,
            reporter,
            sink,
            subscription.as_mut(),
            cancel,
            &mut attempt,
            accounting,
        ),
    };
    let planned = match source {
        Ok(planned) => planned,
        Err(error) => return Err(stopped(attempt, error)),
    };

    let authority = bravebot_core::file_authority::FileAuthority::new(trust.clone());
    let asked = planned.asked.clone();
    let result = execute(
        config,
        egress,
        task.account_session(),
        workspace,
        crate::findings::Recording {
            home: task.home.as_deref(),
            session: task.remembering.as_deref(),
        },
        planned,
        &mut connectors,
        &servers,
        confirmer,
        reporter,
        sink,
        authority.clone(),
        subscription.as_mut(),
        cancel,
        task.model.as_deref(),
        &asked,
        task.check_quiet_marker,
        &task.permission_mode,
        &task.permissions,
        &mut attempt,
        accounting,
    );
    // Whatever the ending, the caller's map takes the authority's decisions, which hold the
    // attachment grants `attached::read` recorded and every downgrade a completed write made.
    *trust = authority.snapshot();
    result.map_err(|error| stopped(attempt, error))
}

/// Wrap a failure up with everything the run managed to produce.
///
/// A cancellation is left alone: the user stopped it, so there is nothing to inspect and a
/// report of a half-run they interrupted on purpose is noise.
fn stopped(attempt: Attempt, error: TurnError) -> TurnError {
    match error {
        TurnError::Cancelled { attempts } => TurnError::Cancelled { attempts },
        other => TurnError::Manifest {
            attempt: Box::new(attempt),
            cause: Box::new(other),
        },
    }
}

/// What planning produced, ready for a driver.
struct Planned {
    plan: Manifest,
    /// The `apply` steps whose plan line says they run without asking, decided once from the
    /// declarations, the mode and the rules before the line was written (MANIFEST-17).
    covered: std::collections::BTreeSet<usize>,
    /// The label the plan carries, which every field lifted out of it carries too.
    label: Label,
    model: String,
    /// Whether a model was asked for this plan. False for a stored recipe.
    asked_a_planner: bool,
    /// The task the plan approval shows: the person's words, or a recipe's name and input values.
    asked: String,
    /// Whether the planning policy refused anything.
    clean: bool,
}

/// Everything one run produced, whether or not it finished.
///
/// Every field is filled the moment it exists rather than at the end, because the run you most
/// need to look at is the one that stopped. A plan that would not parse, a manifest that failed
/// the schema, a step that errored halfway: each of those throws away the run, and each of them
/// leaves this behind.
///
/// Between them the fields separate failure modes that otherwise look identical from outside.
/// A wrong result is a model that misunderstood the goal, which [`Attempt::shape`] shows; a
/// model that understood it and could not fit it to a tool set that cannot look before deciding,
/// which [`Attempt::proposed`] shows verbatim; a plan that was well formed and did the wrong
/// thing, which [`Attempt::plan`] and [`Attempt::steps`] show; or a gate that refused, which the
/// audit trail shows.
///
/// All of it is released text. All of it came from a context holding the task string and the
/// driver's own words, or from the driver's own account of what it did, so none of it is a byte
/// anybody was not allowed to read.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Attempt {
    /// The goal and the steps, in plain words. Present once the first call has answered.
    pub shape: Option<String>,
    /// What the second call said, **verbatim**, whether or not it was a usable manifest.
    ///
    /// Kept raw on purpose. A manifest that failed to parse is the one case where the rendered
    /// plan does not exist and the model's actual words are the only thing to look at.
    pub proposed: Option<String>,
    /// The frozen plan, one line per step. Present once it validated.
    pub plan: Option<String>,
    /// What each step did, in order, including the one that failed.
    pub steps: Vec<String>,
}

impl Attempt {
    /// Record what a step did, or did not do.
    fn stepped(&mut self, plan: &Manifest, index: usize, note: &str) {
        self.steps
            .push(format!("{}: {note}", numbered(plan, index)));
    }

    /// How the attempt reads to a person, for a failure report.
    ///
    /// The goal is deliberately absent. Every caller narrates it as the run happens, so
    /// repeating it here printed it twice on every path: under `--trace` on success, and
    /// unconditionally on failure. What a reader still needs afterwards is the plan, or the
    /// document that would not become one, and which steps ran.
    pub fn describe(&self) -> String {
        let mut out = String::new();
        match (&self.plan, &self.proposed) {
            (Some(plan), _) => out.push_str(plan),
            // No frozen plan means it never validated, so the model's own words are all there is.
            (None, Some(proposed)) => {
                out.push_str("manifest proposed, which was not usable\n");
                for line in proposed.lines() {
                    out.push_str(&format!("  {line}\n"));
                }
            }
            (None, None) => {}
        }
        if !self.steps.is_empty() {
            out.push_str("steps that ran\n");
            for line in &self.steps {
                out.push_str(&format!("  {line}\n"));
            }
        }
        out
    }
}

/// Phase 1, in two calls, then phases 2 and 3. `puts_lists` says whether the client can put an
/// `apply` step's list to the person.
#[expect(
    clippy::too_many_arguments,
    reason = "the planning calls' collaborators, plus the attempt and accounting that run_accounted owns across the run"
)]
fn plan<S: Sink, R: Reporter>(
    config: &Config,
    egress: &Egress,
    task: &Task,
    connectors: &crate::connectors::Connectors,
    servers: &Servers,
    puts_lists: bool,
    dropped: &[crate::attached::Carried],
    reporter: &mut R,
    sink: &mut S,
    mut subscription: Option<&mut crate::PremiumKey>,
    cancel: &Cancel,
    attempt: &mut Attempt,
    accounting: &mut Accounting,
) -> Result<Planned, TurnError> {
    if cancel.is_cancelled() {
        return Err(TurnError::Cancelled { attempts: Some(0) });
    }

    let mut routing = Routing::new();
    routing.insert_trusted("task", task.prompt.clone());

    // The network and nothing else. A planner cannot read and cannot write, so the only thing
    // this policy can authorise is the calls that make the plan.
    let mut policy = Policy::begin(
        routing,
        ReleasePlan::new(),
        CapabilitySet::from_iter([Capability::WebFetch]),
        sink,
    )
    .map_err(|d| TurnError::Precommit(d.to_string()))?;
    task.permission_mode
        .record_into(&mut policy, task.quarantine_off);
    policy.record_manifest_permission_mode(task.permission_mode.get().name());

    reporter.phase(Phase::Planning);

    // Files the user named go in as their paths, not their contents. The planner works from the
    // task string alone, so a file it should look at becomes a step rather than a paste, and
    // what it is told is a name the user typed.
    let mut opening = task.prompt.clone();
    if !task.files.is_empty() {
        opening.push_str("\n\nFiles the user named: ");
        opening.push_str(&task.files.join(", "));
    }

    // A real conversation, so the second call sees the first as a turn that happened rather
    // than as a quotation. It holds two exchanges and ends there: no tool result ever joins it,
    // which is what keeps its integrity where `before_planning` insists it stays.
    //
    // A picture pasted into the line goes in with the words it was pasted beside, in the one
    // message, because a screenshot of the thing to be built is the task. It is the user's own
    // keystroke and not something observed, which is why manifest.md MANIFEST-1 admits it and
    // MANIFEST-9 still refuses a pipe.
    //
    // One dropped on it goes in the same message and for the same reason: the person dragged that
    // file onto the window and let the line go, so the path was fixed by their gesture before any
    // request went out (dropping.md DROP-2). What is different is that a file has to be read, and
    // the read has already happened, above and outside this policy.
    let mut history = Conversation::new();
    history.push(match (task.images.is_empty(), dropped.is_empty()) {
        (true, true) => Message::user(opening),
        _ => {
            // One record per picture, so the trail says what arrived: pasting.md PASTE-8. A dropped
            // file is named in the trail by the read that took it, which is a stronger record than
            // this and is why nothing is taken for one here.
            for image in &task.images {
                policy.admit_pasted_image(image.media_type, image.bytes.len());
            }
            Message::user_parts(
                std::iter::once(Part::Text { text: opening })
                    .chain(dropped.iter().flat_map(crate::attached::Carried::parts))
                    .chain(task.images.iter().map(crate::turn::PastedImage::part))
                    .collect(),
            )
        }
    });

    let mut model = String::new();
    let chosen = task.model.as_deref().unwrap_or(&config.default_model);

    // Call one: the goal, in plain words.
    let shape_wire = ask(
        config,
        egress,
        task.account_session(),
        &mut policy,
        reporter,
        subscription.as_deref_mut(),
        cancel,
        chosen,
        task.effort,
        "shape",
        &shape_system_prompt(connectors, servers),
        &history,
        &mut model,
        accounting,
    )?;
    // Packaging is not the goal. The record and the second call both see the words, not the
    // wrapper a model put around them.
    let shape = without_leading_reasoning(&shape_wire).to_string();
    // Kept before anything else can go wrong, which is the point of keeping it at all.
    attempt.shape = Some(shape.clone());
    reporter.narration(format!("Goal, as understood:\n{shape}"));
    history.push(Message::assistant(shape.clone()));

    // Call two: the same work, fitted to a machine that cannot look before deciding.
    history.push(Message::user(
        "Now express that as a manifest, following the rules you were given.",
    ));
    let system = format!(
        "{FIT_PROMPT}\n\n{MANIFEST_PROMPT}\n\n{}",
        catalogue(connectors, servers)
    );
    let mut round = "fit";
    let (plan, label, covered) = loop {
        let proposal_wire = ask(
            config,
            egress,
            task.account_session(),
            &mut policy,
            reporter,
            subscription.as_deref_mut(),
            cancel,
            chosen,
            task.effort,
            round,
            &system,
            &history,
            &mut model,
            accounting,
        )?;

        // Kept verbatim and kept first. A manifest that will not parse has no rendered form, so
        // the model's own words are the only thing anyone can look at afterwards. Packaging is
        // stripped for the parser, not for the record: the record is the reply, fences and all.
        attempt.proposed = Some(proposal_wire.clone());
        let proposal_text = without_leading_reasoning(&proposal_wire).to_string();

        let label = policy.context_label();
        let draft = parse(&proposal_text).map_err(|e| TurnError::Precommit(e.to_string()))?;
        let (plan, covered) = adopt(&mut policy, task, connectors, servers, draft, label)?;
        attempt.plan = Some(template(&plan));

        // Before the plan is put to anybody: a connector step that does not fit its definition's
        // surface, or a server call that does not fit the list a person vouched for, is refused
        // here, with the plan kept for reading, rather than at its step.
        //
        // Once, the fit call is shown the refusal and asked again. Nothing has been read, and what
        // it is shown is its own plan and the check's words about it, so its context still holds
        // the task and the driver's words alone. A plan with no connector step passes the check,
        // so this never asks again in a run that uses no connector and calls no server.
        match check_surfaces(&plan, &covered, connectors, servers, puts_lists) {
            Ok(()) => break (plan, label, covered),
            Err(why) if round == "fit" => {
                reporter.narration(format!(
                    "The plan failed a connector check, so it was asked for once more: {why}"
                ));
                history.push(Message::assistant(proposal_text));
                history.push(Message::user(format!(
                    "That manifest was refused before anything ran: {why}. Correct it and output \
                     the whole manifest again, following the same rules."
                )));
                round = "refit";
            }
            Err(why) => return Err(TurnError::Precommit(why)),
        }
    };

    refuse_planned_writes(task, &plan, &mut policy)?;

    Ok(Planned {
        plan,
        covered,
        label,
        model,
        asked_a_planner: true,
        asked: task.prompt.clone(),
        clean: policy.finish(),
    })
}

/// A proposed plan, whoever wrote it, made into the frozen one: capability names mapped to tools,
/// connector defaults filled in, validated by the kernel, and annotated with the lines a person
/// reads. Answers the plan and the `apply` steps its lines say run without asking.
fn adopt<S: Sink>(
    policy: &mut Policy<'_, S>,
    task: &Task,
    connectors: &crate::connectors::Connectors,
    servers: &Servers,
    draft: Draft,
    label: Label,
) -> Result<(Manifest, std::collections::BTreeSet<usize>), TurnError> {
    let concrete = map_to_concrete(draft, connectors, servers)
        .map_err(|e| TurnError::Precommit(e.to_string()))?;
    // A field a connector's definition gives a default for is filled here, before the plan is
    // validated, so the lock and the line a person approves hold the value that will be sent.
    let concrete = connectors.with_defaults(concrete);

    // The same label the text arrived with, carried onto the value derived from it. Not an
    // assignment: a draft parsed out of trusted bytes is trusted for exactly as long as those
    // bytes were, and `adopt_manifest` checks that again rather than taking this on trust.
    let plan = policy
        .adopt_manifest(&Labelled::new(concrete, label))
        .map_err(|d| TurnError::Precommit(d.to_string()))?;
    // Words after each connector act: the text the plan wrote, and what its definition fills in
    // from the item it lands on, so the plan a person reads says both.
    let mut notes = connectors.notes(&plan);
    // And the arguments of each server call, in full, since a person approves the call by them.
    let covered = servers.covered_steps(&plan, &task.permissions, task.permission_mode.get());
    notes.extend(crate::server_calls::notes(&plan, &covered));
    Ok((plan.with_notes(notes), covered))
}

/// Whether every connector step and server call of a plan fits what it may be put to: the
/// connector's definition, the list a person vouched for, and a client that can put an apply
/// step's calls.
fn check_surfaces(
    plan: &Manifest,
    covered: &std::collections::BTreeSet<usize>,
    connectors: &crate::connectors::Connectors,
    servers: &Servers,
    puts_lists: bool,
) -> Result<(), String> {
    connectors.check(plan)?;
    servers.check(plan)?;
    match crate::server_calls::puts_a_list(plan, covered) {
        Some(number) if !puts_lists => Err(format!(
            "step {number}: this client cannot put an APPLY step's calls to the person as a \
             list, so only a step whose tools the plan covers can run here"
        )),
        _ => Ok(()),
    }
}

/// The plan of a stored recipe, in place of one a planner writes (RECIPE-9). No model is asked.
///
/// The policy holds reading and nothing else, and reads one file: the person's own recipe, which is
/// labelled as their configuration and then read through the same gate a planner's proposal is.
/// The steps go through everything a proposal goes through afterwards. There is nobody to ask for
/// a second plan, so a recipe that fails a check fails the run. A run that asks for missing inputs
/// takes each from the person before the plan is made (RECIPE-14).
#[expect(
    clippy::too_many_arguments,
    reason = "the run's collaborators that a planned or a stored plan both take"
)]
fn stored<S: Sink, C: Confirmer, R: Reporter>(
    workspace: &Workspace,
    task: &Task,
    request: &crate::recipe::Request,
    connectors: &crate::connectors::Connectors,
    servers: &Servers,
    puts_lists: bool,
    confirmer: &mut C,
    reporter: &mut R,
    sink: &mut S,
    cancel: &Cancel,
    attempt: &mut Attempt,
) -> Result<Planned, TurnError> {
    if cancel.is_cancelled() {
        return Err(TurnError::Cancelled { attempts: Some(0) });
    }
    let refused = |why: crate::recipe::RecipeError| TurnError::Precommit(why.to_string());

    let mut routing = Routing::new();
    routing.insert_trusted("task", task.prompt.clone());
    let mut policy = Policy::begin(
        routing,
        ReleasePlan::new(),
        CapabilitySet::from_iter([Capability::FileRead]),
        sink,
    )
    .map_err(|d| TurnError::Precommit(d.to_string()))?;
    task.permission_mode
        .record_into(&mut policy, task.quarantine_off);
    policy.record_manifest_permission_mode(task.permission_mode.get().name());

    policy
        .before_capability(Capability::FileRead)
        .map_err(|d| TurnError::Precommit(d.to_string()))?;
    let (_, text) =
        crate::recipe::read(task.home.as_deref(), workspace, request.name()).map_err(refused)?;
    let origin = format!("{}/{}.json", crate::recipe::DIRECTORY, request.name());
    let labelled = policy.label_user_configuration(&origin, text);
    let label = labelled.label();
    let text = policy
        .read_trusted_content("recipe", &labelled)
        .map_err(|d| TurnError::Precommit(d.to_string()))?;

    let mut request = request.clone();
    if request.asks_for_missing() {
        let missing = crate::recipe::missing(&text, &request).map_err(refused)?;
        if !missing.is_empty() {
            let questions = crate::recipe::input_questions(request.name(), &missing);
            let mut answers = confirmer.ask_user(&questions).into_iter();
            for missing in missing {
                if let Some(bravebot_core::ask::Answer::Typed(value)) = answers.next() {
                    request.answered(missing.input, value);
                }
            }
            if cancel.is_cancelled() {
                return Err(TurnError::Cancelled { attempts: Some(0) });
            }
        }
    }

    let recipe = crate::recipe::fill(&text, &request, workspace).map_err(refused)?;
    if let Some(description) = &recipe.description {
        reporter.narration(description.clone());
    }
    let draft = parse_steps(&recipe.steps)
        .map_err(|e| TurnError::Precommit(e.to_string()))?
        .with_blocks(recipe.blocks);
    let (plan, covered) = adopt(&mut policy, task, connectors, servers, draft, label)?;
    attempt.plan = Some(template(&plan));
    check_surfaces(&plan, &covered, connectors, servers, puts_lists)
        .map_err(TurnError::Precommit)?;
    refuse_planned_writes(task, &plan, &mut policy)?;

    Ok(Planned {
        plan,
        covered,
        label,
        model: String::new(),
        asked_a_planner: false,
        asked: request.line(),
        clean: policy.finish(),
    })
}

/// The system prompt of call one. It reads the compile-time prompts and the connector and server
/// definitions the person installed, and no labelled content.
fn shape_system_prompt(connectors: &crate::connectors::Connectors, servers: &Servers) -> String {
    format!(
        "{SHAPE_PROMPT}{}{}{}",
        if connectors.any() {
            format!("\n{CONNECTOR_SHAPE}\n\n{}", connectors.in_plain_words())
        } else {
            String::new()
        },
        if servers.any() {
            format!(
                "{SERVER_SHAPE}\n{}{}{}",
                servers.listing(),
                if servers.any_read_only() {
                    SERVER_READ_SHAPE
                } else {
                    ""
                },
                if servers.any_applicable() {
                    SERVER_APPLY_SHAPE
                } else {
                    ""
                }
            )
        } else {
            String::new()
        },
        connectors.refused()
    )
}

/// The refusal of a plan that writes, from the plan's tool names, the permission mode and the
/// sandbox mode. Plan mode is checked first and the read-only sandbox second.
fn refuse_planned_writes<S: Sink>(
    task: &Task,
    plan: &Manifest,
    policy: &mut Policy<'_, S>,
) -> Result<(), TurnError> {
    // Plan mode refuses a write for as long as it is in force, and refuses it where no prompt
    // would have been raised at all ([permission-modes.md](../../../docs/specs/permission-modes.md)
    // MODE-3). A step's write prompt is raised only where the policy wants one, so a plan writing a
    // body it carried into a path the person vouched for asks nobody and goes straight through:
    // that is the case the clause is written for, so the mode has to be answered from the plan or
    // it does not hold in this mode at all.
    //
    // Here rather than at the step, so the refusal costs what a decline costs: nothing has been
    // read, nothing has been written, and nobody has been asked to approve a plan whose writes
    // were never going to land. A plan that writes nothing runs, because there is nothing in it
    // for the mode to refuse. Decided before the planner's policy finishes, so that policy records
    // the refusal (TRACE-1).
    let mode = task.permission_mode.get();
    if mode.refuses_writes()
        && let Some((index, step)) = plan.steps().iter().enumerate().find(|(_, step)| {
            crate::tools::writes_a_file(step.tool()) || step.tool() == manifest::CONNECTOR_ACT
        })
    {
        policy.refuse_write_in_mode(&format!("step {}: {}", index + 1, step.tool()), mode.name());
        let what = if step.tool() == manifest::CONNECTOR_ACT {
            "acts on an account through a connector"
        } else {
            "writes a file"
        };
        return Err(TurnError::Precommit(format!(
            "plan mode refuses a write, and step {} of this plan {what}, so nothing ran. \
             Leave plan mode and ask again.",
            index + 1
        )));
    }
    // The sandbox mode `read-only` refuses on the same terms (SANDBOX-22). Bypassing approves the
    // plan and every write in it, so a refusal left to the step would never be reached there.
    let sandbox = task.sandbox.get();
    if crate::tools::sandbox_refuses_writes(task.confine_runs, sandbox)
        && let Some((index, step)) = plan
            .steps()
            .iter()
            .enumerate()
            .find(|(_, step)| crate::tools::writes_a_file(step.tool()))
    {
        policy.refuse_write_in_sandbox(
            &format!("step {}: {}", index + 1, step.tool()),
            sandbox.name(),
        );
        return Err(TurnError::Precommit(format!(
            "the sandbox mode is read-only, and step {} of this plan writes a file, so nothing \
             ran. Choose another sandbox mode and ask again.",
            index + 1
        )));
    }
    Ok(())
}

/// One planning call.
///
/// The gate comes first every time, and it is the same gate for the first call as for the
/// second: a plan may be asked for only from a planner whose context has been shown nothing but
/// trusted input. What comes back is labelled from that context and then read through
/// `read_trusted_content`, which hands over the bytes because they are trusted and refuses
/// outright otherwise. Everything a caller does with the result is a decision taken from this
/// text, which is why it may not be read any other way.
#[expect(
    clippy::too_many_arguments,
    reason = "a planning call's collaborators, model choice, round, system prompt and history, passed by plan for each call"
)]
fn ask<S: Sink, R: Reporter>(
    config: &Config,
    egress: &Egress,
    session: &crate::chatgpt::AccountSession,
    policy: &mut Policy<'_, S>,
    reporter: &mut R,
    subscription: Option<&mut crate::PremiumKey>,
    cancel: &Cancel,
    chosen: &str,
    effort: Option<Effort>,
    round: &'static str,
    system: &str,
    history: &Conversation,
    model: &mut String,
    accounting: &mut Accounting,
) -> Result<String, TurnError> {
    if cancel.is_cancelled() {
        return Err(TurnError::Cancelled { attempts: Some(0) });
    }

    policy
        .before_planning(round)
        .map_err(|d| TurnError::Precommit(d.to_string()))?;

    // No tools on the request. There is nothing for a planner to call, and no result for a
    // reply to be steered by. A client never takes the keys that name a tool list from a model's
    // `options` (BACKEND-15), so none is added below.
    let request = ChatRequest::new(chosen, history.with_system(system)).with_effort(effort);

    let written_before = accounting.spent.output_tokens;
    let asked_at = std::time::Instant::now();
    let completion = {
        let mut client = crate::backend::Backend::select(config, egress, chosen)
            .with_cancel(cancel.clone())
            .in_session(session);
        if let Some(subscription) = subscription {
            client = client.with_subscription(subscription);
        }
        accounting.answered_by = Some(client.kind());
        client.complete_streaming(policy, &request, |progress| {
            reporter.output_tokens(written_before.saturating_add(progress.output_tokens));
        })
    };
    let took = asked_at.elapsed();
    accounting.elapsed.inference += took;
    let usage = match &completion {
        Ok(done) => Some((done.usage, done.uncacheable)),
        Err(error) => error.completed_usage().map(|usage| (usage, 0)),
    };
    if let Some((usage, uncacheable)) = usage {
        accounting.spent.add_request_excluding(
            crate::outcome::Purpose::Manifest,
            usage,
            uncacheable,
        );
    }
    accounting.publish(reporter);
    let completion = completion?;

    *model = completion.model;

    let labelled = policy
        .adopt_model_output(round, completion.content)
        .map_err(|d| TurnError::Precommit(d.to_string()))?;
    policy
        .read_trusted_content(round, &labelled)
        .map_err(|d| TurnError::Precommit(d.to_string()))
}

/// The driver: walk the frozen program.
///
/// No model call decides anything here. The only one made at all is a transform's, and what it
/// produces goes straight into the slot the plan named, at the label taint gave that slot before
/// the call was made.
#[expect(
    clippy::too_many_arguments,
    reason = "the driver's collaborators, the frozen plan and the run state, with run_accounted as its one caller"
)]
fn execute<S: Sink, C: Confirmer, R: Reporter>(
    config: &Config,
    egress: &Egress,
    session: &crate::chatgpt::AccountSession,
    workspace: &Workspace,
    recording: crate::findings::Recording<'_>,
    planned: Planned,
    connectors: &mut crate::connectors::Connectors,
    servers: &Servers,
    confirmer: &mut C,
    reporter: &mut R,
    sink: &mut S,
    authority: bravebot_core::file_authority::FileAuthority,
    subscription: Option<&mut crate::PremiumKey>,
    cancel: &Cancel,
    chosen_model: Option<&str>,
    task: &str,
    check_quiet_marker: bool,
    permission_mode: &crate::LiveMode,
    permissions: &bravebot_core::permissions::Permissions,
    attempt: &mut Attempt,
    accounting: &mut Accounting,
) -> Result<Outcome, TurnError> {
    let Planned {
        plan,
        covered,
        label,
        model,
        clean: planning_was_clean,
        asked_a_planner,
        asked: _,
    } = planned;

    // Noted before the subscription is lent to the steps below, which consume it.
    let premium = subscription.is_some();

    // A connector call can wait on a person's popup, so a stop has to reach it.
    connectors.stop_with(cancel.clone());

    // The pre-execution routing lock. Every destination the plan will use goes in here, through
    // the gate that refuses anything not (T,pub), before a single byte has been read. A plan
    // that somehow arrived untrusted fails at this line even if it had passed everything above.
    let mut routing = Routing::new();
    routing.insert_trusted("plan", format!("{} steps", plan.len()));
    for (key, value) in plan.routing() {
        routing
            .insert(key, Labelled::new(value, label))
            .map_err(|d| TurnError::Precommit(d.to_string()))?;
    }

    // What the plan may show the user, named before the run rather than during it.
    let mut release = ReleasePlan::new();
    for slot in plan.released() {
        release = release.allow(slot);
    }
    // Each connector act's slot, to the one place its plan named, fixed from the frozen plan and
    // named on the line the person approves below. An act that only takes values sends no slot,
    // so it is named on its line and entered here as nothing.
    let releases = plan.releases();
    for connector_release in &releases {
        if let Some(slot) = &connector_release.slot {
            release = release.allow_into(slot.clone(), connector_release.destination());
        }
    }

    // A grant for each connector the frozen plan names and for no other, the way a turn holds one
    // per server it reached. The plan was already held to the installed definitions, so a name
    // here is one the person installed.
    let held = [
        Capability::FileRead,
        Capability::FileWrite,
        Capability::WebFetch,
    ]
    .into_iter()
    .chain(connector_grants(&plan))
    .chain(Servers::grants(&plan));
    let policy = Policy::begin(routing, release, CapabilitySet::from_iter(held), sink)
        .map_err(|d| TurnError::Precommit(d.to_string()))?;
    // The session's rules about a server's tool and no other: a plan's call is decided as a turn's
    // is, and a `deny` rule refuses it in every mode. The rest of the plan reads no rule, as before.
    let mut policy = policy
        .with_permissions(permissions.only_mcp())
        .with_file_authority(authority)
        .with_backslash_separates(crate::workspace::BACKSLASH_SEPARATES);

    // Shown before the first step, which is the last moment at which the whole of what is about
    // to happen is still a proposal.
    let Some(narration) = attempt.plan.clone() else {
        return Err(TurnError::Precommit(
            "planning recorded no plan to show".to_string(),
        ));
    };
    reporter.narration(narration);

    // Then asked, at that same moment and for the same reason. Showing is not asking, and a plan
    // nobody answered for is a whole run's worth of effects decided by a model: this mode's own
    // guarantee, that nothing between the plan and the run can reshape it, is what makes the
    // question worth putting once rather than per step.
    //
    // Refusing here costs nothing to undo. Nothing has been read and nothing written, so the
    // stopped run really did mutate nothing, which is what a person declining a proposal expects
    // of it.
    let proposal = ManifestRequest {
        task: task.to_string(),
        steps: (0..plan.len())
            .map(|index| numbered(&plan, index))
            .collect(),
    };
    // Timed like every other question, and this is the longest wait the mode has: a person reading
    // a whole program before answering for it. Left uncounted it would be reported as time the run
    // spent working.
    let mut waiting = crate::confirm::Timed::new(confirmer);
    // A plan bypassing approved was seen by nobody, so its approval answers no call's question for
    // a person (MANIFEST-15).
    let (verdict, answered_by) = waiting.confirm_manifest_noting_the_mode(&proposal);
    let a_person_answered = answered_by.is_none();
    // The steps the line said run without asking do so only where a person answered it outside
    // plan mode; otherwise each puts its list, which asks more than the line promised, never less.
    let covered = match a_person_answered && !permission_mode.get().refuses_writes() {
        true => covered,
        false => std::collections::BTreeSet::new(),
    };
    accounting.elapsed.stalled += waiting.waited();
    accounting.publish(reporter);
    if verdict == Decision::Reject {
        let _ = policy.finish();
        return Err(TurnError::Precommit(
            "the plan was not approved, so nothing ran".to_string(),
        ));
    }

    let mut slots = SlotStore::new();
    let mut filled = false;
    let mut answer: Option<Labelled<String>> = None;
    let mut shown = String::new();
    // Lent rather than handed to the one chat, so that the branches of a `parallel` block spend
    // the same credential source as the steps outside it.
    let key = subscription.map(crate::shared::Lent::new);
    let mut spending = key.as_ref().map(|key| crate::shared::Spending::new(key));
    let beside = blocks::Beside {
        config,
        egress,
        session,
        model: chosen_model,
        cancel,
        key: key.as_ref(),
    };
    let mut chat = Chat::new(config, egress, session)
        .spending(spending.as_mut())
        .on(chosen_model)
        .stoppable_by(cancel);
    // The slots of a branch that failed under `allSettled`, which hold the driver's sentence.
    let mut unfilled: std::collections::BTreeSet<SlotId> = std::collections::BTreeSet::new();
    // Which pass of the `repeat` block the walk is in.
    let mut pass = 1;

    let mut index = 0;
    while index < plan.len() {
        if cancel.is_cancelled() {
            return Err(TurnError::Cancelled { attempts: Some(0) });
        }

        let block = plan
            .blocks()
            .iter()
            .enumerate()
            .find(|(_, block)| block.span().contains(&index));
        if let Some((
            _,
            Block::Parallel {
                join,
                at_once,
                branches,
            },
        )) = block
        {
            let block = blocks::Parallel {
                join: *join,
                at_once: *at_once,
                branches,
            };
            let ran = blocks::parallel(
                &beside,
                &block,
                &plan,
                &mut policy,
                workspace,
                &mut slots,
                &mut unfilled,
                attempt,
                accounting,
                reporter,
            );
            index = branches.last().map_or(index + 1, |branch| branch.end);
            match ran {
                Ok(()) => continue,
                Err(failure) => {
                    let _ = policy.finish();
                    return Err(failure);
                }
            }
        }

        let step = &plan.steps()[index];
        // A later pass of a `repeat` writes the body's slots again.
        if pass > 1
            && matches!(block, Some((_, Block::Repeat { .. })))
            && let Some(slot) = step.out_slot()
        {
            slots.reopen(slot);
        }

        let entry = handler_for(REGISTRY, index, step.tool())?;
        // Spelled as the summary, the question and the record spell it. The activity does not say
        // it names a file, so its screen does not spell the line a second time.
        let activity = Activity::running(
            entry.capability,
            plan.describe_step_spelled(index, &crate::confirm::shown_name),
        )
        .for_call(crate::report::CallId::next())
        .of_tool(step.tool());
        reporter.tool_started(activity.clone());

        // Wrapped per step for the same reason the turn loop wraps per call: the borrow has to go
        // back for the next one. A step asks about writes only, and the plan was asked about once
        // before any of them, but both go through the same trait so the same wrapper counts them.
        let mut asking = crate::confirm::Timed::new(confirmer);
        let ran_at = std::time::Instant::now();
        let inference_before = accounting.elapsed.inference;
        let outcome = refuse_unfilled(step, entry, &unfilled)
            .and_then(|()| {
                fill_before_acting(
                    &mut policy,
                    workspace,
                    &mut slots,
                    &plan,
                    index,
                    entry,
                    &mut filled,
                )
            })
            .and_then(|()| {
                run_step(
                    connectors,
                    servers,
                    egress,
                    releases.iter().find(|release| release.step == index),
                    &mut policy,
                    workspace,
                    recording,
                    &mut slots,
                    &mut chat,
                    &mut asking,
                    permission_mode,
                    a_person_answered,
                    covered.contains(&index),
                    index,
                    shown_only(&plan, index),
                    step,
                    entry,
                    accounting,
                    reporter,
                )
            });
        let took = ran_at.elapsed();
        let stalled = asking.waited();
        // A step that failed still spent the time it spent, so this is recorded before the branch
        // below returns on failure: a run that stopped half way is exactly the one worth reading.
        accounting.elapsed.stalled += stalled;
        let inference = accounting
            .elapsed
            .inference
            .saturating_sub(inference_before);
        accounting.elapsed.tools += took.saturating_sub(stalled).saturating_sub(inference);
        accounting.publish(reporter);

        // The detail an authority reported about a call, released to the screen inside the
        // margin every untrusted byte is drawn in, and to nothing else.
        for (origin, said) in connectors.take_heard() {
            let shown = crate::turn::preview_for(&mut policy, step.tool(), &said);
            reporter.quarantined(crate::report::Shown {
                as_the_planner_had_it: None,
                origin,
                reach: crate::report::Reach::NoModel,
                label: said.label().to_string(),
                lines: shown.lines,
                preview: shown.preview,
            });
        }

        match outcome {
            Ok(done) => {
                if let Some(answered) = done.answer {
                    shown = answered.shown;
                    answer = Some(answered.value);
                }
                attempt.stepped(&plan, index, &done.note);
                reporter.tool_finished(
                    activity
                        .with_changes(done.changes)
                        .with_written(done.written)
                        .with_texts(done.texts)
                        .done(done.note),
                );
            }
            Err(failure) => {
                // A step that fails ends the run. There is no next step to try instead: the
                // plan said this one comes first, and everything after it was written on the
                // assumption that it happened.
                attempt.stepped(&plan, index, &format!("FAILED, {failure}"));
                reporter.tool_finished(activity.failed(failure.clone()));
                let _ = policy.finish();
                return Err(TurnError::Precommit(format!(
                    "step {}: {failure}",
                    index + 1
                )));
            }
        }

        index += 1;
        if let Some((
            number,
            Block::Repeat {
                max,
                until,
                steps: body,
            },
        )) = block
            && index == body.end
        {
            // The stop is whether a file exists, asked about the path locked before the run
            // (RECIPE-13). No step's output, reply or error has a part in it.
            let met = match until {
                Some(_) => policy
                    .routing()
                    .get(&format!("block_{number}_until"))
                    .ok_or_else(|| "'until' was not locked into routing before the run".to_string())
                    .and_then(|path| workspace.holds_file(permissions, path)),
                None => Ok(false),
            };
            let stuck = match (met, until) {
                (Ok(false), _) if pass < *max => {
                    pass += 1;
                    index = body.start;
                    // The next pass reads again before it writes, so what it defers is owed too.
                    filled = false;
                    continue;
                }
                (Ok(true), _) | (Ok(false), None) => None,
                (Ok(false), Some(path)) => Some(format!(
                    "{} does not exist after {max} pass(es)",
                    crate::confirm::shown_name(path)
                )),
                (Err(why), _) => Some(why),
            };
            if let Some(why) = stuck {
                let failure = format!("steps {} to {}: {why}", body.start + 1, body.end);
                attempt.stepped(&plan, body.end - 1, &format!("FAILED, {failure}"));
                let _ = policy.finish();
                return Err(TurnError::Precommit(failure));
            }
            pass = 1;
        }
    }

    // A plan with no ANSWER step still has to say something, and the driver's own account of
    // what it did is the only thing it can say without anyone reading untrusted bytes to write
    // it. Trusted, because the driver wrote every word of it from a count it kept itself.
    let reply = match answer {
        Some(answered) => answered,
        None => {
            let called = |tool: &str| plan.steps().iter().any(|step| step.tool() == tool);
            shown = match (called(manifest::APPLY), called(manifest::MCP_CALL)) {
                (true, _) => format!(
                    "Ran the {} step(s) in the plan. What became of each call you approved is \
                     listed under its step.",
                    plan.len()
                ),
                (false, true) => format!(
                    "Ran the {} step(s) in the plan. It had no ANSWER step; what each server call \
                     returned is shown under it.",
                    plan.len()
                ),
                (false, false) => format!(
                    "Ran the {} step(s) in the plan. It had no ANSWER step, so there is nothing \
                     to show.",
                    plan.len()
                ),
            };
            Labelled::trusted(shown.clone())
        }
    };

    let silent = check_quiet_marker && crate::turn::is_silent_answer(&mut policy, &reply);
    let trust = policy.trust();
    let programs = policy.programs().clone();
    let asked_about = policy.asked().clone();
    let exposed = policy.exposed().clone();
    Ok(Outcome {
        answer: reply.clone(),
        reply,
        silent,
        attempt: Some(attempt.clone()),
        addressed: None,
        // A stored recipe asked no model for its plan, so there is no name to compare the
        // session's with (RECIPE-9).
        compared_the_model_itself: !asked_a_planner,
        limit_reached: None,
        had_goal: false,
        goal: None,
        validation: None,
        model,
        // The backend both planning calls were sent to, as the client that sent them reported it.
        backend: accounting.answered_by,
        steps: plan.len(),
        standing_refusals: policy.refusals().to_vec(),
        worked_around: 0,
        clean: planning_was_clean && policy.finish(),
        trust,
        programs,
        asked_about,
        exposed,
        tokens: accounting.spent.tokens,
        budgeted_tokens: accounting.spent.budgeted_tokens,
        output_tokens: accounting.spent.output_tokens,
        cached: accounting.spent.cached,
        cache_misses: accounting.spent.cache_misses,
        purposes: accounting.spent.purposes,
        cost: accounting.spent.cost,
        context_tokens: 0,
        premium,
        // A manifest run has no loop to pace and is offered no way to ask for one.
        wakeup: None,
        // Nor a session to hold a watch. The plan is frozen before anything is read, so a turn
        // that armed one would be adding to a run whose steps were settled without it.
        watches: Vec::new(),
        links: Vec::new(),
        timing: accounting.elapsed.finish(&accounting.spent),
        display: shown,
        notices: Vec::new(),
    })
}

/// What one step produced, for the driver's bookkeeping.
#[derive(Default)]
struct Done {
    note: String,
    changes: Vec<crate::diff::Change>,
    /// What the kernel counted for the diff behind `changes`, where the step wrote a file.
    written: Option<crate::report::Written>,
    /// The whole old and new text, where `written` is set.
    texts: Option<crate::report::WrittenText>,
    /// What this step answered the user with, where it was the one that answered.
    answer: Option<Answered>,
}

/// The one thing a step hands back in two forms.
///
/// The released text goes on a screen and the labelled value goes into the outcome, because a
/// caller that only had the released string would have lost the fact that it is untrusted.
struct Answered {
    shown: String,
    value: Labelled<String>,
}

/// Read the files still owed to the plan, at the moment before it starts changing things.
///
/// A deferred slot is a read the plan named, not one the driver invented, and this is where the
/// last of them happen. Every read in a manifest run comes before the first write, which the
/// validator enforces over the plan and this keeps true of the run: after an Act step the
/// workspace is no longer the one the plan was written against, so a file opened then would not
/// be the file the plan asked for.
///
/// Only the slots some remaining step names. A slot nothing goes on to read is never opened,
/// which is the whole point of deferring it.
fn fill_before_acting<S: Sink>(
    policy: &mut Policy<'_, S>,
    workspace: &Workspace,
    slots: &mut SlotStore,
    plan: &Manifest,
    index: usize,
    entry: &'static Advertised,
    filled: &mut bool,
) -> Result<(), String> {
    if *filled || entry.tier != Tier::Act {
        return Ok(());
    }
    *filled = true;

    let wanted: Vec<SlotId> = plan.steps()[index..]
        .iter()
        .flat_map(|step| step.reads().to_vec())
        .collect();
    crate::tools::materialise(policy, workspace, slots, "manifest", &wanted)?;
    Ok(())
}

/// Refuse an action on a slot a failed branch never filled, so the driver's sentence in it never
/// reaches a file, an account or a server (RECIPE-11).
fn refuse_unfilled(
    step: &Step,
    entry: &'static Advertised,
    unfilled: &std::collections::BTreeSet<SlotId>,
) -> Result<(), String> {
    match step.reads().iter().find(|slot| unfilled.contains(slot)) {
        // An answer may show the sentence to the person; nothing else that acts may take it.
        Some(slot) if entry.tier == Tier::Act && step.tool() != manifest::ANSWER => Err(format!(
            "slot '{slot}' holds no result, since the branch that fills it failed"
        )),
        _ => Ok(()),
    }
}

/// The slot a step fills, or the reason the run stops here.
///
/// Validation put one on every step that produces something, so this is the driver declining to
/// invent one rather than a case anybody expects to meet. It ends the run instead of panicking:
/// a step that reached here without a slot is a validator bug, and the person running it is
/// better served by the step that could not be carried out than by a stack trace.
fn slot_to_fill(step: &Step) -> Result<SlotId, String> {
    step.out_slot()
        .cloned()
        .ok_or_else(|| format!("'{}' names no slot to put what it produced in", step.tool()))
}

/// Run a step that reads: `FILE_READ`, `FILE_LIST` or `FILE_SEARCH`.
fn run_read<S: Sink>(
    policy: &mut Policy<'_, S>,
    workspace: &Workspace,
    slots: &mut SlotStore,
    index: usize,
    step: &Step,
) -> Result<Done, String> {
    match step.tool() {
        "read_file" => {
            let path = locked(policy, index, "path")?;
            let paged = step.count("offset").is_some() || step.count("limit").is_some();

            // A whole file is reserved rather than read. Nothing in this mode is shown to
            // anybody, so the reading has no audience until a transform, a write or an answer
            // asks for the bytes, and a slot no later step names is never opened at all. A
            // page is a different request: it names a slice, and there is nothing to slice
            // until the file is read.
            if !paged {
                let out_slot = slot_to_fill(step)?;
                let bytes = workspace.survey(&path).map_err(|e| e.to_string())?;
                policy
                    .defer(
                        "read_file",
                        out_slot,
                        &path,
                        &Labelled::trusted(workspace.trust_key(&path)),
                        bytes,
                        slots,
                    )
                    .map_err(|d| d.to_string())?;
                return Ok(Done {
                    note: format!("{bytes} bytes, read when something needs them"),
                    ..Done::default()
                });
            }

            fetch(policy, slots, step, |policy| {
                let offset = step.count("offset").unwrap_or(1).max(1) as usize;
                let limit = step
                    .count("limit")
                    .unwrap_or(u64::MAX)
                    .min(usize::MAX as u64) as usize;
                let page = workspace
                    .read_page(policy, &Labelled::trusted(path.clone()), offset, limit)
                    .map_err(|e| e.to_string())?;
                let rendered =
                    policy.render_in_place("read_file", &page, |page| page.lines.join("\n"));
                let note = policy.render_in_place("read_file", &page, |page| {
                    crate::tools::tally(page.lines.len(), "line", "lines")
                });
                Ok((rendered, note, path))
            })
        }
        "list_files" => fetch(policy, slots, step, |policy| {
            let directory = locked(policy, index, "directory")?;
            // An omitted pattern is locked as empty, which means no filter: the glob matcher
            // treats "" as matching nothing, so handing it through would list an empty tree.
            let pattern = locked_filter(policy, index, "pattern")?;
            let listing = workspace
                .list(
                    policy,
                    &Labelled::trusted(directory.clone()),
                    pattern.map(Labelled::trusted).as_ref(),
                    // A manifest fixes its routing before anything is read, and depth narrows a
                    // read rather than aiming it, so there is no field here to lock.
                    None,
                )
                .map_err(|e| e.to_string())?;
            let rendered = policy.render_in_place("list_files", &listing, |l| l.files.join("\n"));
            let note = policy.render_in_place("list_files", &listing, |l| {
                // Said on the line the person reads, since a slot holds no sentence of its own: a
                // listing the clock stopped is the head of the walk and not the whole tree (LIST-4).
                let incomplete = if l.timed_out {
                    "; ran out of time, so the list is incomplete"
                } else {
                    ""
                };
                // A walk read by path may have followed a link swapped in while it ran (LIST-6).
                let unchecked = if l.unanchored {
                    "; read by path on this system, so the list is unchecked"
                } else {
                    ""
                };
                format!(
                    "{}{incomplete}{unchecked}",
                    crate::tools::tally(l.files.len(), "file", "files")
                )
            });
            Ok((rendered, note, directory))
        }),
        "search" => fetch(policy, slots, step, |policy| {
            let pattern = locked(policy, index, "pattern")?;
            let directory = locked(policy, index, "directory")?;
            let include = locked_filter(policy, index, "include")?;
            let needles = [Labelled::trusted(pattern.clone())];
            let hits = workspace
                .grep(
                    policy,
                    &needles,
                    &Labelled::trusted(directory),
                    include.map(Labelled::trusted).as_ref(),
                    // A manifest step names one pattern and means it literally, spelling and
                    // all: it was written ahead of the run rather than guessed at mid-turn.
                    true,
                    // A step is planned before anything is read, so there is no earlier page for
                    // one to continue from: every manifest search starts at the first match.
                    1,
                )
                .map_err(|e| e.to_string())?;
            let rendered = policy.render_in_place("search", &hits, |hits| {
                hits.matches
                    .iter()
                    .map(|m| format!("{}:{}:{}", m.path, m.line, m.text))
                    .collect::<Vec<_>>()
                    .join("\n")
            });
            let note = policy.render_in_place("search", &hits, |hits| {
                crate::tools::tally(hits.matches.len(), "match", "matches")
            });
            Ok((rendered, note, pattern))
        }),
        other => Err(format!("'{other}' reads nothing")),
    }
}

/// What a processor answered for a transform step, before anything is stored.
struct Transformed {
    spec: ProcessorSpec,
    processed: crate::processor::Processed,
    document: Labelled<String>,
}

/// One transform step's calls: what came of them, and what the run owes an account of.
///
/// Nothing here touches the run's own state, so the steps of a `parallel` block run it on threads
/// of their own (RECIPE-11).
struct Transform {
    outcome: Result<Transformed, String>,
    usage: Vec<bravebot_aichat::protocol::Usage>,
    substituted: Vec<String>,
}

/// Ask a processor for a transform step. The slots it names have been read already.
fn transform<S: Sink>(
    policy: &mut Policy<'_, S>,
    chat: &mut Chat<'_>,
    slots: &SlotStore,
    index: usize,
    step: &Step,
    shown_only: bool,
) -> Transform {
    let mut usage = Vec::new();
    let mut substituted = Vec::new();
    // The instruction is the plan's, fixed before anything was read, so it is trusted by the same
    // provenance every other field of the plan is.
    let mut asked = Labelled::trusted(step.text("instruction").to_string());
    // An answer that marked no document has nothing for the slot the plan named, and the input is
    // not a substitute for it: a plan reads that slot to write somewhere else, so standing the
    // input in would copy one file over whatever comes next. In a turn the planner asks again for
    // the line; a plan has no planner left, so the driver asks once more itself, with the plan's
    // instruction and one fixed sentence, both trusted. An empty reply shares that one further
    // try. Whichever went wrong, a second failure fails the step, which is the direction an
    // unmarked answer fails in everywhere.
    let mut retried = false;
    let outcome = loop {
        // `about` is a turn-loop field the schema does not name. Passing nothing is the driver not
        // inventing a slot the plan did not: what comes back names the one document the call was
        // given, where the whole of what it was given is one document, and no document otherwise.
        let spec = match policy.before_processor(
            &format!("step_{index}"),
            step.reads(),
            &asked,
            None,
            slots,
        ) {
            Ok(spec) => spec,
            Err(denial) => break Err(denial.to_string()),
        };
        let processed = crate::processor::run(policy, chat, slots, &spec);
        usage.extend(match &processed {
            Ok(done) => Some(done.usage),
            Err(crate::processor::ProcessorError::Chat(error)) => error.completed_usage(),
            Err(_) => None,
        });
        let mut processed = match processed {
            Ok(done) => {
                substituted.extend(done.substituted.clone());
                done
            }
            Err(crate::processor::ProcessorError::Chat(error))
                if error.is_empty_reply() && !retried =>
            {
                retried = true;
                continue;
            }
            Err(error) => break Err(error.to_string()),
        };

        if let Some(document) = processed.document.take() {
            break Ok(Transformed {
                spec,
                processed,
                document,
            });
        }
        // A slot the plan only shows the person has no file for an unmarked answer to land in:
        // what the processor said goes to the person either way, so it stands as the answer, at
        // its own label, rather than failing the step.
        if shown_only && let Some(said) = processed.note.take() {
            break Ok(Transformed {
                spec,
                processed,
                document: said,
            });
        }
        if retried {
            break Err(
                "the processor produced no document, so there is nothing to store".to_string(),
            );
        }
        retried = true;
        asked = Labelled::trusted(format!("{}\n\n{MARK_AGAIN}", step.text("instruction")));
    };
    Transform {
        outcome,
        usage,
        substituted,
    }
}

/// Count what a transform's calls spent and say which model answered in place of the one named.
fn account_for<R: Reporter>(
    transform: Transform,
    accounting: &mut Accounting,
    reporter: &mut R,
) -> Result<Transformed, String> {
    for usage in transform.usage {
        // A processor's usage is the run's spend and no part of the figure a delegate's budget
        // counts (DELEGATE-29).
        accounting
            .spent
            .add_unbudgeted_call(crate::outcome::Purpose::Processor, usage, true);
    }
    accounting.publish(reporter);
    for written in transform.substituted {
        reporter
            .notice(bravebot_i18n::t!(processor_model_substituted, model = written).to_string());
    }
    transform.outcome
}

/// Put a transform's document in the slot its step names, and say what it produced.
fn store_transform<S: Sink>(
    policy: &mut Policy<'_, S>,
    slots: &mut SlotStore,
    out_slot: &SlotId,
    answered: Transformed,
) -> Result<String, String> {
    let Transformed {
        spec,
        processed,
        document,
    } = answered;
    let note = policy.render_in_place("process", &document, |text| {
        crate::tools::tally(text.lines().count(), "line", "lines")
    });
    let note = release_note(policy, note);
    policy
        .quarantine("process", out_slot.clone(), "a transform", &document, slots)
        .map_err(|d| d.to_string())?;
    // An answer is for one document however many the processor was given. Recorded here, where
    // the slot is minted, from the document its spec named before the call, whose path is written
    // once and so is still the one the call was made against. A plan is a precommitment rather
    // than a wider permission, so an answer minted here carries the home the same call would give
    // it in a turn.
    policy.answers_for(out_slot, &spec, slots);
    // And what it said about that document, so the approval the document is put to shows the claim
    // made about it. A plan does not put the remark in a transcript at all, so the prompt is the
    // only place a planned run has to show it.
    if let Some(said) = &processed.note {
        policy.came_with_a_remark(out_slot, said, slots);
    }
    Ok(note)
}

/// Run one step. Errors are fatal to the run and say why.
#[expect(
    clippy::too_many_arguments,
    reason = "the policy, slots, chat and run state one step needs, passed by execute for each step of the plan"
)]
fn run_step<S: Sink, C: Confirmer, R: Reporter>(
    connectors: &mut crate::connectors::Connectors,
    servers: &Servers,
    egress: &Egress,
    release: Option<&manifest::Release>,
    policy: &mut Policy<'_, S>,
    workspace: &Workspace,
    recording: crate::findings::Recording<'_>,
    slots: &mut SlotStore,
    chat: &mut Chat<'_>,
    confirmer: &mut C,
    permission_mode: &crate::LiveMode,
    a_person_answered: bool,
    covered: bool,
    index: usize,
    shown_only: bool,
    step: &Step,
    entry: &'static Advertised,
    accounting: &mut Accounting,
    reporter: &mut R,
) -> Result<Done, String> {
    if let Some(capability) = &entry.gate {
        policy
            .before_capability(capability.clone())
            .map_err(|d| d.to_string())?;
    }

    match step.tool() {
        "read_file" | "list_files" | "search" => run_read(policy, workspace, slots, index, step),
        "process" => {
            let out_slot = slot_to_fill(step)?;
            // Before the spec, because the spec's output label is taint over the inputs and a
            // slot that reads its file here may come back worse than it was reserved at.
            crate::tools::materialise(policy, workspace, slots, "process", step.reads())?;
            let asked_at = std::time::Instant::now();
            let transform = transform(policy, chat, slots, index, step, shown_only);
            accounting.elapsed.inference += asked_at.elapsed();
            let answered = account_for(transform, accounting, reporter)?;
            Ok(Done {
                note: store_transform(policy, slots, &out_slot, answered)?,
                ..Done::default()
            })
        }
        "write_file" => write(
            policy,
            workspace,
            recording,
            slots,
            confirmer,
            permission_mode,
            index,
            step,
        ),
        manifest::CONNECTOR_FETCH => connector_fetch(policy, slots, connectors, index, step),
        manifest::CONNECTOR_ACT => connector_act(policy, slots, connectors, release, index, step),
        // The alias and the tool come out of the lock; the arguments are the plan's own text.
        manifest::MCP_CALL => {
            let alias = locked(policy, index, "server")?;
            let word = locked(policy, index, "tool")?;
            Ok(Done {
                note: servers.call(
                    policy,
                    egress,
                    confirmer,
                    reporter,
                    &alias,
                    &word,
                    step,
                    None,
                    a_person_answered && !permission_mode.get().refuses_writes(),
                )?,
                ..Done::default()
            })
        }
        // An apply's calls are proposed by a processor and approved by the person as one list.
        manifest::APPLY => {
            let alias = locked(policy, index, "server")?;
            let tools = locked(policy, index, "tools")?;
            let began = std::time::Instant::now();
            // A change of mode since the plan was answered can add the list, never take it away.
            let covered = covered && !permission_mode.get().refuses_writes();
            let applied = servers.apply(
                policy, chat, egress, confirmer, reporter, slots, index, &alias, &tools, step,
                covered,
            );
            accounting.elapsed.inference += began.elapsed();
            let (note, usage) = applied?;
            accounting
                .spent
                .add_unbudgeted(crate::outcome::Purpose::Processor, usage);
            accounting.publish(reporter);
            Ok(Done {
                note,
                ..Done::default()
            })
        }
        // A read is the same call, and its reply fills the slot the step names.
        manifest::MCP_READ => {
            let alias = locked(policy, index, "server")?;
            let word = locked(policy, index, "tool")?;
            let out_slot = slot_to_fill(step)?;
            Ok(Done {
                note: servers.call(
                    policy,
                    egress,
                    confirmer,
                    reporter,
                    &alias,
                    &word,
                    step,
                    Some((out_slot, slots)),
                    a_person_answered && !permission_mode.get().refuses_writes(),
                )?,
                ..Done::default()
            })
        }
        manifest::ANSWER => {
            let Some(slot) = step.reads().first().cloned() else {
                return Err("no slot to answer from".to_string());
            };
            let content = policy
                .resolve(manifest::ANSWER, &slot, slots)
                .map_err(|d| d.to_string())?;
            // The release plan named this slot before the run began, so this is the one thing
            // in the mode that content could not have nominated for itself.
            let proof = policy
                .declassify(&slot, content.label())
                .map_err(|d| d.to_string())?;
            // Counted inside the kernel on the still-labelled answer, as the process step does,
            // so the text released below is carried to the screen and not read on the way.
            let note = policy.render_in_place("answer", &content, |text| {
                format!(
                    "{} shown",
                    crate::tools::tally(text.lines().count(), "line", "lines")
                )
            });
            let note = release_note(policy, note);
            let text = content.clone().declassify(&proof);
            Ok(Done {
                note,
                answer: Some(Answered {
                    shown: text,
                    value: content,
                }),
                ..Done::default()
            })
        }
        other => Err(format!("no handler for '{other}'")),
    }
}

/// Run a Tier 1 step and put what it read into the slot the plan named.
fn fetch<S: Sink>(
    policy: &mut Policy<'_, S>,
    slots: &mut SlotStore,
    step: &Step,
    read: impl FnOnce(
        &mut Policy<'_, S>,
    ) -> Result<(Labelled<String>, Labelled<String>, String), String>,
) -> Result<Done, String> {
    let out_slot = slot_to_fill(step)?;
    let (content, note, origin) = read(policy)?;
    let note = release_note(policy, note);
    policy
        .quarantine(step.tool(), out_slot, &origin, &content, slots)
        .map_err(|d| d.to_string())?;
    Ok(Done {
        note,
        ..Done::default()
    })
}

/// A count, shaped inside the kernel and released to the line a person reads.
fn release_note<S: Sink>(policy: &mut Policy<'_, S>, note: Labelled<String>) -> String {
    let proof = policy.authorise_display_release("what a step produced");
    note.declassify(&proof)
}

/// Read a routing field out of the lock rather than out of the step.
///
/// The values are the same, and taking them from here is the point: the destination in force is
/// the one that was fixed before execution, so nothing between then and now can have moved it.
fn locked<S: Sink>(policy: &Policy<'_, S>, index: usize, field: &str) -> Result<String, String> {
    policy
        .routing()
        .get(&format!("step_{index}_{field}"))
        .map(str::to_string)
        .ok_or_else(|| format!("'{field}' was not locked into routing before the run"))
}

/// A locked filter that was omitted, represented as no filter rather than as a glob of "".
///
/// Validation fills optional routing with an empty string so every field still passes
/// `Routing::insert`. An empty glob matches nothing, so using that string as a pattern would
/// turn "list everything" into "list nothing".
fn locked_filter<S: Sink>(
    policy: &Policy<'_, S>,
    index: usize,
    field: &str,
) -> Result<Option<String>, String> {
    let value = locked(policy, index, field)?;
    if value.is_empty() {
        Ok(None)
    } else {
        Ok(Some(value))
    }
}

/// The connector capability for each connector a plan's steps name, and for no other.
fn connector_grants(plan: &Manifest) -> Vec<Capability> {
    plan.steps()
        .iter()
        .filter(|step| manifest::is_connector(step.tool()))
        .map(|step| Capability::Connector(ConnectorName::new(step.text("connector"))))
        .collect()
}

/// What a connector step locked, and whether its resource carries text.
struct Locked {
    name: String,
    resource: String,
    place: String,
    takes_text: bool,
}

/// One call through a connector: the request built from the step's locked connector, resource
/// and routing and its definition's item and id, whatever `carry` adds to it once those are known
/// along with the text it returns, and the authority's reply where the call was accepted.
///
/// The detail the authority reported is kept for the person's screen, by a fetch only where the
/// call was not accepted and by an act whatever the outcome.
fn call_connector<S: Sink>(
    policy: &mut Policy<'_, S>,
    connectors: &mut crate::connectors::Connectors,
    index: usize,
    step: &Step,
    carry: impl FnOnce(
        &mut Policy<'_, S>,
        &crate::connectors::Connectors,
        &Locked,
        &mut bravebot_connector::Request,
    ) -> Result<Option<bravebot_connector::Text>, String>,
) -> Result<(Locked, bravebot_connector::Reply), String> {
    let kind = if step.tool() == manifest::CONNECTOR_ACT {
        bravebot_connector::StepKind::Act
    } else {
        bravebot_connector::StepKind::Fetch
    };
    let name = locked(policy, index, "connector")?;
    let resource = locked(policy, index, "resource")?;
    let connector = connectors.connector(&name)?;
    // The plan check has held the resource to the surface, so an unknown one is a bug; it is sent
    // no text rather than any.
    let takes_text = connector
        .surface
        .resources
        .get(&resource)
        .is_some_and(|resource| resource.text);
    let (authority, item, definition) = (
        connector.authority.clone(),
        connector.item.clone(),
        connector.definition_id.clone(),
    );
    // Every routing field the step locked bar the connector and resource, the empty ones included.
    let routing: BTreeMap<String, String> = manifest::routing_fields(step.tool())
        .iter()
        .filter(|field| !matches!(**field, "connector" | "resource"))
        .map(|field| Ok((field.to_string(), locked(policy, index, field)?)))
        .collect::<Result<_, String>>()?;
    let target = Locked {
        place: routing.get("place").cloned().unwrap_or_default(),
        name,
        resource,
        takes_text,
    };
    let mut request = bravebot_connector::Request {
        protocol: bravebot_connector::PROTOCOL,
        run: connectors.run().to_string(),
        connector: target.name.clone(),
        definition,
        item,
        resource: target.resource.clone(),
        step: kind,
        routing,
        receipt: None,
        taken: BTreeMap::new(),
        title: None,
        release: None,
    };
    let text = carry(policy, connectors, &target, &mut request)?;
    let reply = bravebot_connector::Authority::new(authority)
        .map_err(|e| e.to_string())?
        .with_cancel(connectors.cancel().clone())
        .call(
            policy,
            Capability::Connector(ConnectorName::new(target.name.clone())),
            &request,
            text,
        )
        .map_err(|e| e.to_string())?;
    let accepted = reply.outcome == bravebot_connector::Outcome::Accepted;
    if (kind == bravebot_connector::StepKind::Act || !accepted)
        && let Some(detail) = reply.detail.clone()
    {
        connectors.heard(
            format!(
                "what the authority said about {} {}",
                target.name, target.resource
            ),
            detail,
        );
    }
    if !accepted {
        return Err(not_accepted(&target.name, &target.resource, &reply));
    }
    Ok((target, reply))
}

/// A fetch through a connector. The authority calls the service, applies the definition's
/// floor, projection and bounds, and answers; the payload goes into one slot, unread, and the
/// receipt it returned is kept for an act that names that slot in `on`.
fn connector_fetch<S: Sink>(
    policy: &mut Policy<'_, S>,
    slots: &mut SlotStore,
    connectors: &mut crate::connectors::Connectors,
    index: usize,
    step: &Step,
) -> Result<Done, String> {
    let (target, reply) = call_connector(policy, connectors, index, step, |_, _, _, _| Ok(None))?;
    let Locked {
        name,
        resource,
        place,
        ..
    } = target;
    let payload = reply
        .payload
        .ok_or_else(|| format!("{name} {resource}: accepted with nothing fetched"))?;
    let out_slot = slot_to_fill(step)?;
    policy
        .quarantine(
            step.tool(),
            out_slot.clone(),
            format!("{name} {resource} {place}").trim_end(),
            &payload,
            slots,
        )
        .map_err(|d| d.to_string())?;
    if let Some(receipt) = reply.receipt {
        connectors.keep_receipt(out_slot, receipt);
    }

    // What was withheld is said, with its reason, and the standing is recorded where the run's
    // record of the step is kept. Neither is read by anything.
    let mut note = if place.is_empty() {
        format!("fetched {resource}")
    } else {
        format!("fetched {resource} from {place}")
    };
    for withheld in &reply.withheld {
        note.push_str(&format!(
            "; {} withheld, {}",
            withheld.count, withheld.reason
        ));
        if let Some(floor) = &withheld.floor {
            note.push_str(&format!(" {floor}"));
        }
    }
    if let Some(standing) = reply.standing {
        note.push_str(match standing {
            bravebot_connector::Standing::Sufficient => "; standing sufficient",
            bravebot_connector::Standing::Insufficient => "; standing insufficient",
        });
    }
    Ok(Done {
        note,
        ..Done::default()
    })
}

/// An act through a connector. A slot's content is released to the one place its plan named, and
/// the authority puts the exact text to the person before it sends anything. That popup is the
/// per-write question for this step, so nothing is asked here.
fn connector_act<S: Sink>(
    policy: &mut Policy<'_, S>,
    slots: &SlotStore,
    connectors: &mut crate::connectors::Connectors,
    release: Option<&manifest::Release>,
    index: usize,
    step: &Step,
) -> Result<Done, String> {
    let carry = |policy: &mut Policy<'_, S>,
                 connectors: &crate::connectors::Connectors,
                 target: &Locked,
                 request: &mut bravebot_connector::Request| {
        request.receipt = match step.arg("on").and_then(Arg::text) {
            Some(on) => Some(
                connectors
                    .receipt(&SlotId::new(on))
                    .ok_or_else(|| format!("'{on}' returned no item to act on"))?
                    .to_string(),
            ),
            None => None,
        };
        // The receipt of each fetch the act takes values from; the values stay with the authority.
        for (_, slot, _) in bravebot_core::selector::take_terms(step.text("take"))? {
            let receipt = connectors
                .receipt(&slot)
                .ok_or_else(|| format!("'{slot}' returned no item to take from"))?;
            request.taken.insert(slot.to_string(), receipt.to_string());
        }
        request.title =
            Some(step.text("title").trim().to_string()).filter(|title| !title.is_empty());
        request.release = release.map(|release| bravebot_connector::ReleaseLine {
            from: release.origins.iter().map(ToString::to_string).collect(),
            to: release.destination(),
        });
        // Released last, once nothing else here can fail, so a release is recorded only for a
        // request that is then made.
        let destination = manifest::destination(&target.name, &target.place);
        let text = match step.arg("from_slot").and_then(Arg::text) {
            Some(slot) => {
                let slot = SlotId::new(slot);
                let value = policy
                    .resolve(step.tool(), &slot, slots)
                    .map_err(|d| d.to_string())?;
                let proof = policy
                    .declassify_into_place(&slot, &destination, value.label())
                    .map_err(|d| d.to_string())?;
                Some(bravebot_connector::Text::Released(
                    bravebot_connector::Released { value, proof },
                ))
            }
            // Text the plan carried, written before anything was read.
            None if target.takes_text => Some(bravebot_connector::Text::Planned(
                step.text("contents").to_string(),
            )),
            // A resource that takes no text is sent none, and says what it does by its option.
            None => None,
        };
        Ok(text)
    };
    let (target, reply) = call_connector(policy, connectors, index, step, carry)?;
    let destination = manifest::destination(&target.name, &target.place);
    // The link is the authority's own field, held to its form by the client, and goes to the
    // step's line and nowhere else.
    let link = reply
        .link
        .map(|link| format!(" · {link}"))
        .unwrap_or_default();
    Ok(Done {
        note: format!("{} on {destination}: accepted{link}", target.resource),
        ..Done::default()
    })
}

/// Why a connector call was not accepted, in the authority's own words: its outcome and reason
/// code. Anything it quoted from the service stays labelled and is not put in the message.
fn not_accepted(name: &str, resource: &str, reply: &bravebot_connector::Reply) -> String {
    use bravebot_connector::Outcome;
    let why = reply
        .reason
        .as_deref()
        .map(|reason| format!(" ({reason})"))
        .unwrap_or_default();
    match reply.outcome {
        Outcome::Unknown => format!(
            "{name} {resource}: the authority could not say whether this happened, so it is not \
             retried{why}"
        ),
        outcome => format!("{name} {resource}: {outcome}{why}"),
    }
}

/// A Tier 3 write.
///
/// The same shape a turn's write has, and for the same reasons: the person sees the exact path
/// and the exact body before any endorsement exists, and the endorsement is minted for what they
/// saw. What differs is where the path came from, which here is the routing lock.
#[expect(
    clippy::too_many_arguments,
    reason = "the policy, workspace, slots, confirmer and mode one write needs, with the step and its index"
)]
fn write<S: Sink, C: Confirmer>(
    policy: &mut Policy<'_, S>,
    workspace: &Workspace,
    recording: crate::findings::Recording<'_>,
    slots: &SlotStore,
    confirmer: &mut C,
    permission_mode: &crate::LiveMode,
    index: usize,
    step: &Step,
) -> Result<Done, String> {
    // The mode is read again here, because the person can choose plan mode while the run walks and
    // the plan was checked once, before it was put to them (MODE-3, MODE-8). Before the scan and
    // before any prompt: a body the plan carried into a vouched path raises no prompt for a mode
    // to refuse, so this is the only place the refusal can be made.
    let mode = permission_mode.get();
    if mode.refuses_writes() {
        policy.refuse_write_in_mode(&format!("step {}: write_file", index + 1), mode.name());
        return Err(
            "plan mode refuses a write, so nothing was written. Leave plan mode and ask again."
                .to_string(),
        );
    }

    let path = locked(policy, index, "path")?;

    // What a processor said about the body, where a processor produced it. Filled below, from the
    // slot the bytes come out of, and read by nothing but the question.
    let mut remark = None;

    let body = match step.arg("from_slot").and_then(Arg::text) {
        // Quarantined bytes going back into the workspace they came from, without the driver
        // reading one of them.
        Some(name) => {
            let slot = SlotId::new(name);
            // Where an answer belongs, decided when the processor was asked and not now. The
            // destination passed the routing lock, which says nothing about which document the
            // bytes are for: an answer the plan sends to some other file is refused here.
            policy
                .write_belongs_here(
                    &path,
                    &crate::tools::write_site(workspace, &path),
                    &slot,
                    slots,
                )
                .map_err(|d| d.to_string())?;
            let content = policy
                .resolve("write_file", &slot, slots)
                .map_err(|d| d.to_string())?;
            remark = policy
                .remark_for_review(
                    &slot,
                    slots,
                    crate::tools::REMARK_LINES,
                    crate::tools::REMARK_WIDTH,
                )
                .map(|(preview, lines, label)| Remark {
                    preview,
                    lines,
                    label: label.to_string(),
                });
            policy.declassify_into_workspace(&slot, &path, content)
        }
        // A body the plan carried. Trusted, because the plan was fixed while the task string
        // was the only input in existence.
        None => Labelled::new(step.text("contents").to_string(), Label::trusted_public()),
    };
    let body_label = body.label();

    // The pre-image and the version it was read at, taken together, exactly as a turn's write
    // takes them: prior bytes a sibling effect left untrusted cannot answer for a credential in
    // this body, and the approval minted below is spent only on the version shown here.
    let (existing, pre_image, other_encoding, old_was_text, replaces, approved_at) = policy
        .capture_files(|policy, capture| {
            let key = workspace.trust_key(&path);
            let peeks = workspace.peek_labelled_for_write(policy, &path);
            (
                peeks.0,
                peeks.1,
                peeks.2,
                peeks.3,
                workspace.names_a_file(&path),
                capture.stamp_of(&key),
            )
        });
    // The same refusal a turn's write makes (WRITE-8): a vouched file in another encoding is not
    // replaced by a body that lands as UTF-8.
    if replaces && crate::workspace::holds_another_encoding(policy, "write_file", &other_encoding) {
        return Err(
            crate::workspace::WorkspaceError::NotUtf8 { path: path.clone() }.describe(&path),
        );
    }
    // Taken from the one peek, as a turn's write does it, so the comparison below can be made
    // inside the kernel on a value the driver never holds as a string.
    let replaced = crate::workspace::peeked_for_review(&existing, replaces);
    let replaced_age = workspace.age_of(&path);
    let intent = if replaces {
        Intent::Overwrite
    } else {
        Intent::Create
    };

    // What this would leave in the tree, before anything is written and before anybody is asked.
    // A manifest run has no planner in the control path, so the refusal here is read by a person
    // and is the whole of what they are told about the step.
    let scanned = policy.scan_a_write("write_file", &path, replaces.then_some(&pre_image), &body);
    // Written down before the step is refused or put to anybody, exactly as a turn's write does
    // it: what a planned run found in its own body is as much a thing to read afterwards as what
    // a turn found (CRED-19).
    recording.record(workspace.root(), &scanned.all());
    let refused = scanned.refused();
    if !refused.is_empty() {
        let found: Vec<String> = refused.iter().map(|finding| finding.describe()).collect();
        return Err(format!(
            "writing {path} would put a credential in the tree, so nothing was written: {}",
            found.join("; ")
        ));
    }

    // A value the scan inferred rather than recognised is put to whoever is watching, here as
    // everywhere else. A manifest run that nobody is watching has a confirmer that refuses, so an
    // unattended run stops on a step whose body looks like a secret rather than writing it.
    let mut to_approve: Vec<String> = scanned
        .to_approve()
        .iter()
        .map(|finding| finding.describe())
        .collect();
    // Unless the person already answered for this file, exactly as a turn's write asks it.
    let standing = crate::tools::StandingAnswer::read(
        policy,
        workspace,
        recording,
        "write_file",
        &path,
        &mut to_approve,
    );
    // What the step would change, compared inside the kernel and released once, exactly as a
    // turn's write does it.
    let landed = crate::tools::landing_of(workspace, &path);
    // What the destination reaches as the step is put to the person, which the write compares with
    // what it reaches when the bytes are released.
    let reach = workspace.reach_of(&path);
    let reviewed = crate::tools::review_a_write(
        policy,
        "write_file",
        intent,
        &replaced,
        &old_was_text,
        &body,
        replaced_age,
        &landed,
    );

    let mut person_asked = false;
    if crate::tools::write_needs_approval(policy, workspace, &path, body_label, Destination::Named)
        || !to_approve.is_empty()
    {
        // Released for display only, and inside the branch because there is no screen on the
        // other one, exactly as a turn's write does it.
        let shown = {
            let proof = policy.authorise_display_release("proposed write");
            body.clone().declassify(&proof)
        };
        // The file this replaces, released for the same screen, exactly as a turn's write
        // releases it.
        let existing = replaces.then(|| {
            let proof = policy.authorise_display_release("the file a write replaces");
            existing.declassify(&proof)
        });
        let request = WriteRequest {
            written_since_checkout: false,
            intent,
            existing,
            path: path.clone(),
            contents: shown,
            diff: reviewed.diff.clone(),
            untrusted: !body_label.is_trusted(),
            remark,
            credentials: to_approve,
            protected: crate::tools::write_is_protected(workspace, &path),
            may_always: standing.may_always,
            record: standing.record.clone(),
            may_edit: false,
            outgoing: None,
        };
        // Read as the question is put, exactly as a turn's write reads it.
        let mode = permission_mode.get();
        let (answer, who) = confirmer.confirm_write_noting_the_mode(&request);
        let answered_by = crate::confirm::answered_by(who, || {
            mode.answers_a_write_unasked(!request.credentials.is_empty(), request.protected)
                .then(|| mode.name())
        });
        person_asked = answered_by.is_none();
        policy.record_answer(answered_by);
        if !answer.approved() {
            policy.refuse_unapproved_write(&format!("step {}: write_file", index + 1));
            return Err(format!("the user did not approve writing {path}"));
        }
        standing.keep(policy, answer);
    }

    policy.issue_grant("file_write", "path", path.clone());
    workspace
        .write_endorsed_at_revision(
            policy,
            &Labelled::trusted(path.clone()),
            &body,
            Some(crate::workspace::Prepared::new(approved_at, person_asked)),
            Some(&reach),
        )
        .map_err(|e| {
            match e {
                crate::workspace::WorkspaceError::Stale { .. } => {
                    policy.refuse_stale_write(&format!("step {}: write_file", index + 1), true)
                }
                crate::workspace::WorkspaceError::StaleUnasked { .. } => {
                    policy.refuse_stale_write(&format!("step {}: write_file", index + 1), false)
                }
                _ => {}
            }
            e.to_string()
        })?;

    let crate::tools::Reviewed {
        note,
        changes,
        written,
        texts,
        ..
    } = reviewed;
    Ok(Done {
        note: crate::tools::carried_note(note, &scanned),
        changes,
        written,
        texts,
        ..Done::default()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// MANIFEST-15. The planner is offered `mcp_read` only where some tool it is offered is marked
    /// read-only, and `mcp_call` wherever a tool is offered. The regression it rejects is a read
    /// offered for a list with nothing it may read, which a plan could then only be refused for.
    #[test]
    fn a_read_is_offered_only_where_a_tool_is_marked_read_only() {
        let servers = crate::server_calls::Servers::offering(crate::mcp::offer_for_test(&[(
            "brave__open_tab",
            "brave",
            "open_tab",
        )]));
        let told = catalogue(&crate::connectors::Connectors::default(), &servers);
        assert!(told.contains("SERVER_CALL"), "{told}");
        assert!(!told.contains("SERVER_READ"), "{told}");
    }
    use crate::confirm::shown_name;

    /// A plan whose only file-naming steps use `names` as the path of a read and a write.
    fn plan_naming(names: &[&str]) -> Manifest {
        let mut steps = Vec::new();
        for (index, name) in names.iter().enumerate() {
            steps.push(
                DraftStep::new("read_file")
                    .with_text("path", *name)
                    .with_text("out_slot", format!("s{index}")),
            );
        }
        steps.push(
            DraftStep::new("write_file")
                .with_text("path", names[0])
                .with_text("contents", "body"),
        );
        adopted(Draft::new(steps))
    }

    /// A draft the policy accepts as a plan, trusted as a test's own words are.
    fn adopted(draft: Draft) -> Manifest {
        let mut sink = bravebot_core::event::RecordingSink::new();
        let mut routing = bravebot_core::policy::Routing::new();
        routing.insert_trusted("task", "test");
        let mut policy = Policy::begin(
            routing,
            ReleasePlan::new(),
            CapabilitySet::none(),
            &mut sink,
        )
        .expect("policy");
        policy
            .adopt_manifest(&Labelled::trusted(draft))
            .expect("a plan that validates")
    }

    /// The routing the driver locks from `plan` before its first step, each value trusted and
    /// public as the gate requires.
    fn locked_from(plan: &Manifest) -> Routing {
        let mut routing = Routing::new();
        for (key, value) in plan.routing() {
            routing
                .insert(key, Labelled::new(value, Label::trusted_public()))
                .expect("routing");
        }
        routing
    }

    /// PROMPT-1, MANIFEST-10: a step that names a file draws it as every other prompt does, so a
    /// name with a space at its end, or with a bidirectional control in it, does not read as the
    /// name it resembles, and an ordinary name reads as it always did. The spelling follows the
    /// contract's `path` field, so the step's other words are drawn as they were.
    #[test]
    fn a_plan_step_draws_a_file_name_spelled() {
        let plan = plan_naming(&["note.md ", "\u{202e}md.eton", "README.md"]);
        let lines: Vec<String> = (0..plan.len())
            .map(|index| numbered(&plan, index))
            .collect();
        assert_eq!(
            lines[0],
            format!("1. [fetch] read {} into s0", shown_name("note.md "))
        );
        assert!(lines[0].contains("\"note.md"), "{}", lines[0]);
        assert!(!lines[0].contains("note.md "), "{}", lines[0]);
        assert!(lines[1].contains("\\u{202e}"), "{}", lines[1]);
        assert!(!lines[1].contains('\u{202e}'), "{}", lines[1]);
        assert_eq!(lines[2], "3. [fetch] read README.md into s2");
        assert!(
            lines[3].contains(&shown_name("note.md ")) && lines[3].starts_with("4. [act] write "),
            "{}",
            lines[3]
        );
        assert_ne!(
            numbered(&plan_naming(&["note.md "]), 0),
            numbered(&plan_naming(&["note.md"]), 0)
        );
        assert_ne!(
            numbered(&plan_naming(&["a  b.md"]), 0),
            numbered(&plan_naming(&["a b.md"]), 0)
        );
        assert!(
            numbered(&plan_naming(&["a  b.md"]), 0).contains("a  b.md"),
            "{}",
            numbered(&plan_naming(&["a  b.md"]), 0)
        );
    }

    /// MANIFEST-10: the summary, the question and the record show a step alike, spelled the same,
    /// so nobody can say afterwards that the line they were asked is not the line that was kept.
    #[test]
    fn the_summary_the_question_and_the_record_spell_a_step_alike() {
        let plan = plan_naming(&["note.md "]);
        let line = numbered(&plan, 0);
        assert!(template(&plan).contains(&format!("  {line}\n")));
        let mut attempt = Attempt::default();
        attempt.stepped(&plan, 0, "read");
        assert_eq!(attempt.steps, vec![format!("{line}: read")]);
        assert!(line.contains(&shown_name("note.md ")), "{line}");
    }

    /// The registry advertises what the schema validates. A capability offered here but unknown
    /// there would be refused after the planner had already used it, and a tool the schema knows
    /// with nothing advertising it is a handler nothing can reach.
    #[test]
    fn the_registry_and_the_kernel_schema_describe_the_same_tools() {
        let mut advertised: Vec<&str> = REGISTRY.iter().map(|entry| entry.tool).collect();
        let mut validated: Vec<&str> = manifest::tools().iter().map(|(tool, _)| *tool).collect();
        advertised.sort_unstable();
        validated.sort_unstable();
        assert_eq!(advertised, validated);
    }

    /// MANIFEST-5: the registry advertises exactly these capabilities and tools. There is no
    /// capability that runs a command or starts a shell, so the planner is never offered one.
    /// Rejects a registry that gains a capability the schema gains with it, which the test above
    /// accepts because both tables agree.
    #[test]
    fn the_registry_offers_exactly_the_capabilities_the_clause_allows() {
        let mut offered: Vec<(&str, &str)> = REGISTRY
            .iter()
            .map(|entry| (entry.capability, entry.tool))
            .collect();
        offered.sort_unstable();
        assert_eq!(
            offered,
            vec![
                ("ANSWER", "answer"),
                ("APPLY", "apply"),
                ("CONNECTOR_ACT", "connector_act"),
                ("CONNECTOR_FETCH", "connector_fetch"),
                ("FILE_LIST", "list_files"),
                ("FILE_READ", "read_file"),
                ("FILE_SEARCH", "search"),
                ("FILE_WRITE", "write_file"),
                ("SERVER_CALL", "mcp_call"),
                ("SERVER_READ", "mcp_read"),
                ("TRANSFORM", "process"),
            ]
        );
    }

    /// The tier a capability is advertised under is the tier its plan will be checked against,
    /// or the catalogue's "these come last" heading is a lie the planner acts on.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn every_capability_is_advertised_at_the_tier_it_is_validated_at() {
        for (tool, tier) in manifest::tools() {
            let entry = handler_for(REGISTRY, 0, tool).expect("every validated tool is registered");
            assert_eq!(entry.tier, tier, "{tool} is advertised at the wrong tier");
        }
    }

    #[test]
    fn a_plan_naming_an_unregistered_capability_is_refused() {
        let draft = Draft::new(vec![DraftStep::new("SEND_EMAIL").with_text("to", "a@b.c")]);
        let failure = map_to_concrete(
            draft,
            &crate::connectors::Connectors::default(),
            &Servers::default(),
        )
        .expect_err("must refuse");
        assert!(matches!(failure, PlanError::UnknownCapability(_)));
    }

    /// Where no connector is usable, a connector step is a name the catalogue did not offer, and
    /// is refused as one before the connector check could ask for the plan again.
    #[test]
    fn a_connector_step_where_no_connector_is_usable_is_not_a_capability() {
        for capability in ["CONNECTOR_FETCH", "CONNECTOR_ACT"] {
            let draft = Draft::new(vec![
                DraftStep::new(capability).with_text("connector", "github"),
            ]);
            let failure = map_to_concrete(
                draft,
                &crate::connectors::Connectors::default(),
                &Servers::default(),
            )
            .expect_err("no connector is usable");
            assert!(
                matches!(&failure, PlanError::UnknownCapability(name) if name == capability),
                "{failure}"
            );
        }
    }

    /// The planner's own way of saying no. Treating it as a malformed plan would tell a person
    /// their agent broke when what happened is that it declined, and said why.
    #[test]
    fn a_declining_planner_is_reported_in_its_own_words() {
        let failure = parse(r#"{"error": "the task needs a browser"}"#).expect_err("must refuse");
        assert!(failure.to_string().contains("the task needs a browser"));
    }

    /// Prose around JSON is the most common thing a model does when told to emit only JSON, and
    /// it must fail rather than be salvaged: a plan half recovered from a paragraph is a plan
    /// nobody wrote.
    #[test]
    fn a_plan_wrapped_in_prose_is_refused() {
        for text in [
            "Sure! Here is the plan: {\"steps\": []}",
            "I could do {\"steps\": []} or something else entirely}",
            "",
        ] {
            assert!(parse(text).is_err(), "'{text}' was accepted");
        }
    }

    /// A fence and a reasoning block are packaging rather than prose: both are delimited, so
    /// taking them off cannot pick the wrong document. Most of the catalogue answers this way,
    /// and refusing them made the mode unusable with those models.
    #[test]
    fn packaging_around_a_plan_is_removed() {
        for text in [
            "```json\n{\"steps\": []}\n```",
            "```\n{\"steps\": []}\n```",
            "<think>the user wants a listing</think>{\"steps\": []}",
        ] {
            assert!(parse(text).is_ok(), "'{text}' was refused");
        }
    }

    /// A reasoning block is stored and shown to a person, so it is removed at the source rather
    /// than at each place that displays it.
    #[test]
    fn a_leading_reasoning_block_is_not_part_of_the_answer() {
        assert_eq!(
            without_leading_reasoning("<think>an aside</think>1. read the file"),
            "1. read the file"
        );
        assert_eq!(
            without_leading_reasoning("1. read the file"),
            "1. read the file"
        );
        // Not leading, so inside the answer and not ours to edit.
        assert_eq!(
            without_leading_reasoning("1. mention <think> in a document"),
            "1. mention <think> in a document"
        );
    }

    /// The plan `llama-3-8b-instruct` returned, refused for writing null where it meant to
    /// leave an optional argument out.
    #[test]
    fn a_null_optional_argument_is_the_same_as_an_absent_one() {
        let plan = r#"{"steps": [{"capability": "FILE_LIST", "args": {"directory": ".", "pattern": null, "out_slot": "file_list"}}]}"#;
        let draft = parse(plan).expect("null is an argument declined, not a malformed one");
        assert_eq!(draft.steps.len(), 1);
    }

    /// A reply that is prose containing a fenced block is not a fenced plan, and salvaging the
    /// block out of it would be the guessing the rule above forbids.
    #[test]
    fn prose_containing_a_fence_is_still_prose() {
        assert!(parse("Here you go:\n```json\n{\"steps\": []}\n```\nlet me know").is_err());
    }

    /// The reply `near-glm-5` returned, refused with "not JSON: expected value at line 1
    /// column 1" before packaging was removed: a reasoning block, then a fence.
    #[test]
    fn the_reply_a_reasoning_model_returns_is_a_plan() {
        let reply = "<think>The user wants me to list all files in the current directory. This \
                     is a simple FILE_LIST operation.</think>```json\n{\"steps\": \
                     [{\"capability\": \"FILE_LIST\", \"args\": {\"directory\": \".\", \
                     \"out_slot\": \"files\"}}, {\"capability\": \"ANSWER\", \"args\": \
                     {\"from_slot\": \"files\"}}]}\n```";
        let draft = parse(reply).expect("a plan wrapped in reasoning and a fence");
        assert_eq!(draft.steps.len(), 2);
    }

    /// Surrounding whitespace is formatting, not a different document.
    #[test]
    fn whitespace_around_a_plan_is_ignored() {
        let draft = parse("  \n{\"steps\": []}\n ").expect("whitespace is not content");
        assert!(draft.steps.is_empty());
    }

    #[test]
    fn argument_shapes_outside_the_grammar_are_refused() {
        let plan = r#"{"steps":[{"capability":"FILE_READ","args":{"path":{"nested":true}}}]}"#;
        assert!(matches!(parse(plan), Err(PlanError::Malformed(_))));
    }

    /// A malformed step is named from 1, as the plan is numbered where it is shown.
    #[test]
    fn a_malformed_step_is_named_as_the_plan_is_numbered() {
        let read = r#"{"capability":"FILE_READ","args":{"path":"a.md","out_slot":"doc"}}"#;
        let unnamed = format!(r#"{{"steps":[{read},{read},{{"args":{{}}}}]}}"#);
        assert_eq!(
            parse(&unnamed).err().map(|failure| failure.to_string()),
            Some("the plan was not usable: step 3 names no capability".to_string())
        );

        let nested = format!(
            r#"{{"steps":[{read},{{"capability":"FILE_READ","args":{{"path":{{"a":1}}}}}}]}}"#
        );
        assert_eq!(
            parse(&nested).err().map(|failure| failure.to_string()),
            Some(
                "the plan was not usable: step 2: 'path' is not text, a whole number, or a list \
                 of names"
                    .to_string()
            )
        );
    }

    #[test]
    fn text_numbers_and_name_lists_are_read_as_arguments() {
        let plan = r#"{"steps":[{"capability":"FILE_READ","args":
            {"path":"a.md","limit":40,"out_slot":"doc"}}]}"#;
        let draft = parse(plan).expect("these are the three shapes a step takes");
        let args = &draft.steps[0].args;
        assert_eq!(args.get("path"), Some(&Arg::Text("a.md".to_string())));
        assert_eq!(args.get("limit"), Some(&Arg::Count(40)));
    }

    /// A call's arguments are written as the JSON object they are, and the step carries the
    /// object's text, so a planner that writes the text gets the same step. An object anywhere
    /// else is outside the grammar.
    #[test]
    fn a_calls_arguments_object_is_carried_as_its_text() {
        let step = |arguments: &str| {
            format!(
                r#"{{"steps":[{{"capability":"SERVER_CALL","args":{{"server":"brave","tool":"open_tab","arguments":{arguments}}}}}]}}"#
            )
        };
        let object = parse(&step(r#"{"url":"https://example.com"}"#)).expect("an object");
        let text = parse(&step(r#""{\"url\":\"https://example.com\"}""#)).expect("its text");
        assert_eq!(object, text);
        assert_eq!(
            object.steps[0].args.get("arguments"),
            Some(&Arg::Text(r#"{"url":"https://example.com"}"#.to_string()))
        );
        let elsewhere = r#"{"steps":[{"capability":"SERVER_CALL","args":{"server":{"a":1}}}]}"#;
        assert!(matches!(parse(elsewhere), Err(PlanError::Malformed(_))));
    }

    /// Phase 2 is the only route from a capability name to a tool name, and it must not carry
    /// the planner's arguments anywhere but through.
    #[test]
    fn concrete_mapping_renames_the_tool_and_changes_nothing_else() {
        let draft = parse(
            r#"{"steps":[{"capability":"FILE_READ","args":{"path":"a.md","out_slot":"doc"}}]}"#,
        )
        .unwrap();
        let mapped = map_to_concrete(
            draft.clone(),
            &crate::connectors::Connectors::default(),
            &Servers::default(),
        )
        .unwrap();
        assert_eq!(mapped.steps[0].tool, "read_file");
        assert_eq!(mapped.steps[0].args, draft.steps[0].args);
    }

    /// The catalogue is what the planner picks from. A tool name in it would be a name the
    /// planner could invent variations of, and the mapping to code is the driver's to make.
    #[test]
    fn the_catalogue_names_capabilities_and_never_tools() {
        let shown = catalogue(
            &crate::connectors::Connectors::default(),
            &Servers::default(),
        );
        for entry in REGISTRY.iter().filter(|entry| {
            !manifest::is_connector(entry.tool)
                && !manifest::is_server_call(entry.tool)
                && entry.tool != manifest::APPLY
        }) {
            assert!(
                shown.contains(entry.capability),
                "{} is missing",
                entry.capability
            );
            assert!(
                !shown.contains(entry.tool),
                "{} leaked into the catalogue",
                entry.tool
            );
        }
    }

    /// A connector step is offered only where a connector is installed, so a planner with none
    /// is never shown a capability it cannot use.
    #[test]
    fn the_catalogue_offers_no_connector_step_where_none_is_installed() {
        let shown = catalogue(
            &crate::connectors::Connectors::default(),
            &Servers::default(),
        );
        assert!(!shown.contains("CONNECTOR_FETCH"));
        assert!(!shown.contains("CONNECTOR_ACT"));
    }

    /// A definition installed but refused offers no connector step either, and the planner is told
    /// it is refused and why, so it does not say the connector is missing.
    #[test]
    fn a_refused_definition_offers_no_step_and_is_named_with_its_reason() {
        let refused = crate::connectors::Connectors::from(std::collections::BTreeMap::from([(
            "broken".to_string(),
            Err("bad json".to_string()),
        )]));
        let shown = catalogue(&refused, &Servers::default());
        assert!(!shown.contains("CONNECTOR_FETCH"), "{shown}");
        assert!(shown.contains("broken: bad json"), "{shown}");
    }

    /// A run holds the capability for each connector its plan names and no other, so a grant for
    /// one installed service is never a grant for another.
    #[test]
    fn a_run_is_granted_only_the_connectors_its_plan_names() {
        let fetch = |connector: &str, out: &str| {
            DraftStep::new(manifest::CONNECTOR_FETCH)
                .with_text("connector", connector)
                .with_text("resource", "issue")
                .with_text("out_slot", out)
        };
        let draft = Draft::new(vec![
            fetch("github", "a"),
            DraftStep::new("read_file")
                .with_text("path", "x.md")
                .with_text("out_slot", "b"),
            fetch("gmail", "c"),
        ]);
        let plan = adopted(draft);
        assert_eq!(
            connector_grants(&plan),
            vec![
                Capability::Connector(ConnectorName::new("github")),
                Capability::Connector(ConnectorName::new("gmail")),
            ]
        );
    }

    /// TRUST-4 at a planned write: the stamp is taken beside the pre-image and the yes is spent
    /// only while the path still has it.
    mod writing_after_a_question {
        use super::*;
        use crate::confirm::{
            CallDecision, Confirmer, RunDecision, RunRequest, Unattended, WriteDecision,
        };
        use bravebot_core::file_authority::FileAuthority;

        /// Answers a write yes, after starting a `run` line when it holds an authority to start
        /// one on. A plan has no step that starts a program, so the line stands for one a
        /// delegate started beside the run. It also runs `changes_the_files`, which stands for
        /// something else on the machine acting while the person reads the question. Every other
        /// question is Unattended's.
        struct SaysYes {
            starts_a_program_on: Option<FileAuthority>,
            changes_the_files: Option<Box<dyn FnOnce()>>,
        }

        impl Confirmer for SaysYes {
            fn confirm_write(&mut self, _request: &WriteRequest) -> WriteDecision {
                if let Some(authority) = self.starts_a_program_on.take() {
                    authority.note_program_started();
                }
                if let Some(change) = self.changes_the_files.take() {
                    change();
                }
                WriteDecision::approve()
            }
            fn confirm_run(&mut self, request: &RunRequest) -> RunDecision {
                Unattended.confirm_run(request)
            }
            fn confirm_read_output(&mut self, request: &crate::confirm::OutputRequest) -> Decision {
                Unattended.confirm_read_output(request)
            }
            fn confirm_vetted_read(&mut self, request: &crate::confirm::VetRequest) -> Decision {
                Unattended.confirm_vetted_read(request)
            }
            fn confirm_fetch(&mut self, request: &crate::confirm::FetchRequest) -> Decision {
                Unattended.confirm_fetch(request)
            }
            fn confirm_server(&mut self, request: &crate::confirm::ServerRequest) -> Decision {
                Unattended.confirm_server(request)
            }
            fn confirm_manifest(&mut self, request: &ManifestRequest) -> Decision {
                Unattended.confirm_manifest(request)
            }
            fn confirm_vouch(&mut self, request: &crate::confirm::VouchRequest) -> Decision {
                Unattended.confirm_vouch(request)
            }
            fn confirm_exposing_read(
                &mut self,
                request: &crate::confirm::ExposureRequest,
            ) -> Decision {
                Unattended.confirm_exposing_read(request)
            }
            fn confirm_tool_list(&mut self, request: &crate::confirm::ToolListRequest) -> Decision {
                Unattended.confirm_tool_list(request)
            }
            fn confirm_mcp_call(
                &mut self,
                request: &crate::confirm::McpCallRequest,
            ) -> CallDecision {
                Unattended.confirm_mcp_call(request)
            }
            fn confirm_path(&mut self, request: &crate::confirm::PathRequest) -> Decision {
                Unattended.confirm_path(request)
            }
            fn confirm_host(&mut self, request: &crate::confirm::HostRequest) -> Decision {
                Unattended.confirm_host(request)
            }
            fn confirm_message(
                &mut self,
                request: &crate::confirm::MessageRequest,
            ) -> crate::confirm::MessageDecision {
                Unattended.confirm_message(request)
            }
            fn confirm_move(&mut self, request: &crate::confirm::MoveRequest) -> Decision {
                Unattended.confirm_move(request)
            }
            fn ask_user(
                &mut self,
                asking: &bravebot_core::ask::Asking,
            ) -> Vec<bravebot_core::ask::Answer> {
                Unattended.ask_user(asking)
            }
            fn interjection(&mut self) -> Option<String> {
                Unattended.interjection()
            }
        }

        /// Runs a planned write over `a.txt`, which nobody vouched for, with a person who says
        /// yes. Returns what the file holds afterwards and the step's error, if it had one.
        fn write_step(starts_a_program: bool) -> (String, Option<String>) {
            write_step_under(crate::PermissionMode::Ask, starts_a_program)
        }

        /// [`write_step`] in `mode`, which decides whether the person who says yes was asked.
        fn write_step_under(
            mode: crate::PermissionMode,
            starts_a_program: bool,
        ) -> (String, Option<String>) {
            let (kept, _other, error) = planned_write_under(
                &format!("bravebot-manifest-write-{starts_a_program}-{mode:?}"),
                mode,
                starts_a_program,
                None,
            );
            (kept, error)
        }

        /// [`write_step`] where `a.txt` and `other.txt` both exist and `when_asked`, given the
        /// directory, changes the files while the person is asked. Returns what `a.txt` holds, what
        /// `other.txt` holds and the step's error, if it had one.
        #[cfg(unix)]
        fn planned_write(
            name: &str,
            starts_a_program: bool,
            when_asked: Option<fn(&std::path::Path)>,
        ) -> (String, String, Option<String>) {
            planned_write_under(
                name,
                crate::PermissionMode::Ask,
                starts_a_program,
                when_asked,
            )
        }

        /// [`planned_write`] with the run in `mode`.
        fn planned_write_under(
            name: &str,
            mode: crate::PermissionMode,
            starts_a_program: bool,
            when_asked: Option<fn(&std::path::Path)>,
        ) -> (String, String, Option<String>) {
            let root = crate::testutil::scratch_dir(name);
            let _ = std::fs::remove_dir_all(&root);
            std::fs::create_dir_all(&root).unwrap();
            std::fs::write(root.join("a.txt"), "original\n").unwrap();
            std::fs::write(root.join("other.txt"), "marker\n").unwrap();
            let workspace = Workspace::new(&root).expect("workspace");

            let draft = Draft::new(vec![
                DraftStep::new("write_file")
                    .with_text("path", "a.txt")
                    .with_text("contents", "replaced\n"),
            ]);
            let mut sink = bravebot_core::event::RecordingSink::new();
            let mut planning_routing = Routing::new();
            planning_routing.insert_trusted("task", "test");
            let mut planning = Policy::begin(
                planning_routing,
                ReleasePlan::new(),
                CapabilitySet::none(),
                &mut sink,
            )
            .expect("policy");
            let plan = planning
                .adopt_manifest(&Labelled::trusted(draft))
                .expect("a plan");
            drop(planning);

            let routing = locked_from(&plan);
            let authority =
                bravebot_core::file_authority::FileAuthority::new(TrustStore::new("/work"));
            let mut sink = bravebot_core::event::RecordingSink::new();
            let mut policy = Policy::begin(
                routing,
                ReleasePlan::new(),
                CapabilitySet::from_iter([Capability::FileRead, Capability::FileWrite]),
                &mut sink,
            )
            .expect("policy")
            .with_file_authority(authority.clone());
            let in_the_directory = root.clone();
            let mut person = SaysYes {
                starts_a_program_on: starts_a_program.then_some(authority),
                changes_the_files: when_asked
                    .map(|change| Box::new(move || change(&in_the_directory)) as Box<dyn FnOnce()>),
            };
            let outcome = write(
                &mut policy,
                &workspace,
                crate::findings::Recording::default(),
                &SlotStore::new(),
                &mut person,
                &crate::LiveMode::new(mode),
                0,
                &plan.steps()[0],
            );
            let kept = std::fs::read_to_string(root.join("a.txt")).unwrap();
            let other = std::fs::read_to_string(root.join("other.txt")).unwrap();
            drop(policy);
            let _ = std::fs::remove_dir_all(&root);
            (kept, other, outcome.err())
        }

        /// A `run` line that started while the person was asked about a planned write voids the
        /// yes. Rejects a step that compares the path's revision alone, which a program that
        /// opens files the line does not name leaves where it was, and one that takes the stamp
        /// after the answer.
        #[test]
        fn a_run_that_started_while_a_planned_write_was_being_asked_voids_the_yes() {
            let (kept, error) = write_step(true);
            assert_eq!(kept, "original\n", "a voided yes overwrote the file");
            assert!(
                error.is_some_and(|error| error.contains("may have changed")),
                "the step did not say the yes was voided"
            );
        }

        /// TRUST-4 at a planned write the mode answers: nobody was shown a preview, so a `run` line
        /// a delegate started beside the run, between the stamp and the write, does not void it.
        /// Rejects a step that compares the whole stamp whatever answered, which refuses the write
        /// after "the user was being asked" although nobody was. Bypass and accept-edits both answer
        /// this write.
        #[test]
        fn a_run_that_started_while_the_mode_answered_a_planned_write_does_not_void_it() {
            for mode in [
                crate::PermissionMode::Bypass,
                crate::PermissionMode::AcceptEdits,
            ] {
                let (kept, error) = write_step_under(mode, true);
                assert_eq!(error, None, "{mode:?}");
                assert_eq!(kept, "replaced\n", "{mode:?}: the unasked step was refused");
            }
        }

        /// TRUST-10 at a planned write: a link put at the destination while the person was asked
        /// is refused when the write is made, and the file it leads to keeps its bytes. Rejects a
        /// step that passes no reach to the write, which compares the typed name alone.
        #[cfg(unix)]
        #[test]
        fn a_planned_write_is_refused_when_a_link_put_in_place_while_the_question_was_open_leads_elsewhere()
         {
            let (_kept, other, error) = planned_write(
                "bravebot-manifest-write-linked",
                false,
                Some(|root| {
                    std::fs::remove_file(root.join("a.txt")).unwrap();
                    std::os::unix::fs::symlink("other.txt", root.join("a.txt")).unwrap();
                }),
            );
            assert_eq!(
                other, "marker\n",
                "the step wrote through a link the person was not shown"
            );
            assert!(
                error.is_some_and(|error| error
                    .contains("leads to a different file than it did when the user was asked")),
                "the step did not say the destination was redirected"
            );
        }

        /// The control: with no line started, the same yes is spent and the write lands, so a
        /// test that never wrote could not pass the one above.
        #[test]
        fn a_planned_write_is_made_when_no_run_started_while_it_was_being_asked() {
            let (kept, error) = write_step(false);
            assert_eq!(error, None);
            assert_eq!(kept, "replaced\n");
        }

        /// MANIFEST-6: a write goes to the path the lock holds. The lock here is built from a
        /// different plan, which names `b.txt`, while the step that runs names `a.txt`. Rejects a
        /// write that takes its path from the step's own text, which lands on `a.txt`.
        #[test]
        fn a_planned_write_goes_to_the_path_the_lock_holds_and_not_the_one_the_step_names() {
            let root = crate::testutil::scratch_dir("bravebot-manifest-write-decoy");
            let _ = std::fs::remove_dir_all(&root);
            std::fs::create_dir_all(&root).unwrap();
            std::fs::write(root.join("a.txt"), "original\n").unwrap();
            std::fs::write(root.join("b.txt"), "decoy\n").unwrap();
            let workspace = Workspace::new(&root).expect("workspace");
            let writing = |path: &str| {
                adopted(Draft::new(vec![
                    DraftStep::new("write_file")
                        .with_text("path", path)
                        .with_text("contents", "replaced\n"),
                ]))
            };
            let the_step = writing("a.txt");
            let the_lock = writing("b.txt");

            let mut sink = bravebot_core::event::RecordingSink::new();
            let mut policy = Policy::begin(
                locked_from(&the_lock),
                ReleasePlan::new(),
                CapabilitySet::from_iter([Capability::FileRead, Capability::FileWrite]),
                &mut sink,
            )
            .expect("policy")
            .with_file_authority(FileAuthority::new(TrustStore::new("/work")));
            let mut person = SaysYes {
                starts_a_program_on: None,
                changes_the_files: None,
            };
            let outcome = write(
                &mut policy,
                &workspace,
                crate::findings::Recording::default(),
                &SlotStore::new(),
                &mut person,
                &crate::LiveMode::new(crate::PermissionMode::Ask),
                0,
                &the_step.steps()[0],
            );
            let at_the_step = std::fs::read_to_string(root.join("a.txt")).unwrap();
            let at_the_lock = std::fs::read_to_string(root.join("b.txt")).unwrap();
            drop(policy);
            let _ = std::fs::remove_dir_all(&root);

            assert_eq!(outcome.err(), None);
            assert_eq!(
                at_the_step, "original\n",
                "the write went to the path the step names"
            );
            assert_eq!(
                at_the_lock, "replaced\n",
                "the write did not go to the path the lock holds"
            );
        }
    }

    /// MANIFEST-6: a fetch step reads each destination out of the lock and not out of itself.
    /// Every test runs one step against a lock built from a different plan, whose destinations
    /// give a different count from the step's own, so a destination read from the step changes
    /// the note.
    mod a_step_reads_its_destination_from_the_lock {
        use super::*;

        /// The note the first step of `run` gives when the driver locked `decoy` instead.
        #[expect(clippy::expect_used, reason = "a test fails by panicking")]
        fn note_under_the_lock_of(
            root: &std::path::Path,
            run: &Manifest,
            decoy: &Manifest,
        ) -> String {
            let workspace = Workspace::new(root).expect("workspace");
            note_in(&workspace, run, decoy)
        }

        /// [`note_under_the_lock_of`] over a workspace the caller built.
        #[expect(clippy::expect_used, reason = "a test fails by panicking")]
        fn note_in(workspace: &Workspace, run: &Manifest, decoy: &Manifest) -> String {
            let config = Config::from_lookup(|key| {
                match key {
                    bravebot_config::env_var::SIGNING_KEY => Some("test-signing-key"),
                    bravebot_config::env_var::KEY_ID => Some("test-key-id"),
                    bravebot_config::env_var::ENDPOINT => Some("https://example.invalid"),
                    _ => None,
                }
                .map(str::to_string)
            })
            .expect("configured");
            let egress = Egress::new();
            let mut chat = Chat::new(&config, &egress, &crate::chatgpt::AccountSession::begin());
            let mut sink = bravebot_core::event::RecordingSink::new();
            let mut policy = Policy::begin(
                locked_from(decoy),
                ReleasePlan::new(),
                CapabilitySet::from_iter([Capability::FileRead]),
                &mut sink,
            )
            .expect("policy");
            let step = &run.steps()[0];
            let done = run_step(
                &mut crate::connectors::Connectors::default(),
                &Servers::default(),
                &egress,
                None,
                &mut policy,
                workspace,
                crate::findings::Recording::default(),
                &mut SlotStore::new(),
                &mut chat,
                &mut crate::confirm::Unattended,
                &crate::LiveMode::new(crate::PermissionMode::Ask),
                false,
                false,
                0,
                false,
                step,
                handler_for(REGISTRY, 0, step.tool()).expect("a registered tool"),
                &mut Accounting::default(),
                &mut crate::report::IgnoreReports,
            )
            .expect("the step runs");
            done.note
        }

        fn scratch(name: &str) -> std::path::PathBuf {
            let root = crate::testutil::scratch_dir(name);
            let _ = std::fs::remove_dir_all(&root);
            std::fs::create_dir_all(&root).unwrap();
            root
        }

        /// Rejects a read that takes its path from the step: `a.txt` has 4 bytes and `b.txt`,
        /// which the lock names, has 16.
        #[test]
        fn a_read_step_reads_the_path_the_lock_holds() {
            let root = scratch("bravebot-manifest-lock-read");
            std::fs::write(root.join("a.txt"), "one\n").unwrap();
            std::fs::write(root.join("b.txt"), "the decoy file\n\n").unwrap();
            let reading = |path: &str| {
                adopted(Draft::new(vec![
                    DraftStep::new("read_file")
                        .with_text("path", path)
                        .with_text("out_slot", "s0"),
                ]))
            };

            let note = note_under_the_lock_of(&root, &reading("a.txt"), &reading("b.txt"));
            let _ = std::fs::remove_dir_all(&root);
            assert_eq!(note, "16 bytes, read when something needs them");
        }

        /// Rejects a listing that takes its directory or its pattern from the step. The lock
        /// names `y` and `*.md`, which hold two files. The step names `x`, which holds none that
        /// end in `.md`, and `*.rs`, which nothing in `y` matches, so either field read from the
        /// step lists nothing.
        #[test]
        fn a_listing_step_lists_the_directory_and_pattern_the_lock_holds() {
            let root = scratch("bravebot-manifest-lock-list");
            std::fs::create_dir_all(root.join("x")).unwrap();
            std::fs::create_dir_all(root.join("y")).unwrap();
            std::fs::write(root.join("x/one.txt"), "one\n").unwrap();
            std::fs::write(root.join("y/two.txt"), "two\n").unwrap();
            std::fs::write(root.join("y/three.md"), "three\n").unwrap();
            std::fs::write(root.join("y/four.md"), "four\n").unwrap();
            let listing = |directory: &str, pattern: &str| {
                adopted(Draft::new(vec![
                    DraftStep::new("list_files")
                        .with_text("directory", directory)
                        .with_text("pattern", pattern)
                        .with_text("out_slot", "files"),
                ]))
            };

            let note = note_under_the_lock_of(&root, &listing("x", "*.rs"), &listing("y", "*.md"));
            let _ = std::fs::remove_dir_all(&root);
            assert_eq!(note, "2 files");
        }

        /// LIST-4: a list step whose walk ran out of time says on its line that the list is
        /// incomplete, as the planner is told everywhere else. The regression it rejects: a plan
        /// step that returns the head of a timed out walk with nothing to say so, which the person
        /// reads as the whole directory.
        #[test]
        fn a_listing_step_that_ran_out_of_time_says_the_list_is_incomplete() {
            let root = scratch("bravebot-manifest-list-clock");
            std::fs::write(root.join("a.txt"), "a\n").unwrap();
            std::fs::write(root.join("b.txt"), "b\n").unwrap();
            let step = adopted(Draft::new(vec![
                DraftStep::new("list_files")
                    .with_text("directory", ".")
                    .with_text("pattern", "")
                    .with_text("out_slot", "files"),
            ]));
            let finished = Workspace::new(&root).unwrap();
            let stopped = Workspace::new(&root).unwrap();
            stopped.stop_listings_after(1);

            let whole = note_in(&finished, &step, &step);
            let cut = note_in(&stopped, &step, &step);
            std::fs::remove_dir_all(&root).unwrap();

            assert_eq!(whole, "2 files");
            assert_eq!(cut, "1 file; ran out of time, so the list is incomplete");
        }

        /// LIST-6: a list step whose walk was read by path says on its line that the list is
        /// unchecked. The regression it rejects: a plan step that lists a tree through a link a
        /// swap may have put in place and tells the person nothing.
        #[test]
        fn a_listing_step_read_by_path_says_the_list_is_unchecked() {
            let root = scratch("bravebot-manifest-list-unanchored");
            std::fs::write(root.join("a.txt"), "a\n").unwrap();
            let step = adopted(Draft::new(vec![
                DraftStep::new("list_files")
                    .with_text("directory", ".")
                    .with_text("pattern", "")
                    .with_text("out_slot", "files"),
            ]));
            let anchored = Workspace::new(&root).unwrap();
            let by_path = Workspace::new(&root).unwrap();
            by_path.list_as_if_unanchored();

            let whole = note_in(&anchored, &step, &step);
            let unchecked = note_in(&by_path, &step, &step);
            std::fs::remove_dir_all(&root).unwrap();

            assert_eq!(
                whole == "1 file",
                bravebot_sandbox::beneath::ANCHORED,
                "{whole}"
            );
            assert_eq!(
                unchecked,
                "1 file; read by path on this system, so the list is unchecked"
            );
        }

        /// Rejects a search that takes its pattern, directory or include from the step. The lock
        /// names `beta`, `y` and `*.md`, which give three matches. Each of the three fields read
        /// from the step instead gives a different count: `needle` is in no file of `y`, `x` holds
        /// no `.md` file, and `*.rs` selects the one `.rs` file of `y`.
        #[test]
        fn a_search_step_searches_the_pattern_directory_and_include_the_lock_holds() {
            let root = scratch("bravebot-manifest-lock-search");
            std::fs::create_dir_all(root.join("x")).unwrap();
            std::fs::create_dir_all(root.join("y")).unwrap();
            std::fs::write(root.join("x/note.rs"), "needle\nbeta\n").unwrap();
            std::fs::write(root.join("y/one.md"), "beta\n").unwrap();
            std::fs::write(root.join("y/two.md"), "beta\nbeta\n").unwrap();
            std::fs::write(root.join("y/three.rs"), "beta\n").unwrap();
            let searching = |pattern: &str, directory: &str, include: &str| {
                adopted(Draft::new(vec![
                    DraftStep::new("search")
                        .with_text("pattern", pattern)
                        .with_text("directory", directory)
                        .with_text("include", include)
                        .with_text("out_slot", "hits"),
                ]))
            };

            let note = note_under_the_lock_of(
                &root,
                &searching("needle", "x", "*.rs"),
                &searching("beta", "y", "*.md"),
            );
            let _ = std::fs::remove_dir_all(&root);
            assert_eq!(note, "3 matches");
        }
    }

    /// MANIFEST-6 and MANIFEST-5 at the connector and server call sites, and the refusal of a
    /// step no handler runs. Each test runs one step against a lock built from a different plan.
    mod a_step_reads_its_connector_and_server_from_the_lock {
        use super::*;

        /// Run the first step of `run` under the lock of `decoy`, with `connectors` installed.
        fn run_under_the_lock_of(
            connectors: &mut crate::connectors::Connectors,
            root: &std::path::Path,
            run: &Manifest,
            decoy: &Manifest,
            at: usize,
            capabilities: CapabilitySet,
        ) -> Result<String, String> {
            run_offering(
                connectors,
                &Servers::default(),
                root,
                run,
                decoy,
                at,
                capabilities,
            )
        }

        /// As [`run_under_the_lock_of`], with the servers a run is offered.
        fn run_offering(
            connectors: &mut crate::connectors::Connectors,
            servers: &Servers,
            root: &std::path::Path,
            run: &Manifest,
            decoy: &Manifest,
            at: usize,
            capabilities: CapabilitySet,
        ) -> Result<String, String> {
            let workspace = Workspace::new(root).map_err(|e| format!("workspace: {e:?}"))?;
            let config = Config::from_lookup(|key| {
                match key {
                    bravebot_config::env_var::SIGNING_KEY => Some("test-signing-key"),
                    bravebot_config::env_var::KEY_ID => Some("test-key-id"),
                    bravebot_config::env_var::ENDPOINT => Some("https://example.invalid"),
                    _ => None,
                }
                .map(str::to_string)
            })
            .map_err(|e| format!("configured: {e:?}"))?;
            let egress = Egress::new();
            let mut chat = Chat::new(&config, &egress, &crate::chatgpt::AccountSession::begin());
            let mut sink = bravebot_core::event::RecordingSink::new();
            let mut policy = Policy::begin(
                locked_from(decoy),
                ReleasePlan::new(),
                capabilities,
                &mut sink,
            )
            .map_err(|e| format!("policy: {e:?}"))?;
            let step = &run.steps()[at];
            run_step(
                connectors,
                servers,
                &egress,
                None,
                &mut policy,
                &workspace,
                crate::findings::Recording::default(),
                &mut SlotStore::new(),
                &mut chat,
                &mut crate::confirm::Unattended,
                &crate::LiveMode::new(crate::PermissionMode::Ask),
                false,
                false,
                at,
                false,
                step,
                handler_for(REGISTRY, at, step.tool())
                    .map_err(|e| format!("a registered tool: {e:?}"))?,
                &mut Accounting::default(),
                &mut crate::report::IgnoreReports,
            )
            .map(|done| done.note)
        }

        /// A connector whose authority keeps the request it is sent in `request.json` beside it
        /// and answers `accepted` with a payload.
        #[cfg(unix)]
        fn connector_keeping_its_request(dir: &std::path::Path) -> crate::connectors::Connectors {
            use std::os::unix::fs::PermissionsExt;
            let script = dir.join("authority.sh");
            std::fs::write(
                &script,
                "#!/bin/sh\ncat > \"$(dirname \"$0\")/request.json\"\n\
                 printf '%s' '{\"protocol\":1,\"outcome\":\"accepted\",\"payload\":\"BODY\"}'\n",
            )
            .unwrap();
            std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
            let surface =
                serde_json::from_value::<bravebot_config::connectors::Surface>(serde_json::json!({
                    "resources": {
                        "find_issue": { "step": "fetch", "uses": ["place", "select"],
                            "summary": "first issue", "select": ["state:*"] },
                        "issue": { "step": "fetch", "uses": ["place", "item"],
                            "summary": "one issue" },
                        "comment": { "step": "act", "uses": ["place", "item|on"],
                            "summary": "comment" },
                        "lock": { "step": "act", "uses": ["place", "item"],
                            "summary": "lock", "text": false }
                    },
                    "forms": { "place": "owner/name", "item": "positive-integer" }
                }))
                .unwrap();
            let github = bravebot_config::connectors::Connector {
                name: "github".into(),
                definition_id: "0".repeat(64),
                authority: script,
                item: "svc:github:me".into(),
                surface,
            };
            crate::connectors::Connectors::from(BTreeMap::from([(
                "github".to_string(),
                Ok(github),
            )]))
        }

        #[cfg(unix)]
        fn connector_step(tool: &str, connector: &str, resource: &str, place: &str) -> DraftStep {
            let step = DraftStep::new(tool)
                .with_text("connector", connector)
                .with_text("resource", resource)
                .with_text("place", place);
            match tool {
                manifest::CONNECTOR_FETCH => step.with_text("out_slot", "s"),
                _ => step,
            }
        }

        #[cfg(unix)]
        #[expect(clippy::expect_used, reason = "a test fails by panicking")]
        fn the_request_the_authority_was_sent(dir: &std::path::Path) -> serde_json::Value {
            let text = std::fs::read_to_string(dir.join("request.json"))
                .expect("the authority was sent a request");
            serde_json::from_str(&text).expect("the request is JSON")
        }

        /// A connector step's connector, resource and routing come out of the lock. The step names
        /// a connector nothing installed, another resource and another place and selector, so a
        /// call site that reads any of them from the step fails to find the connector or sends the
        /// step's values. Rejects `step.text(field)` in place of the lock at `call_connector`.
        #[cfg(unix)]
        #[test]
        fn a_connector_fetch_and_act_send_what_the_lock_holds_and_not_what_the_step_names() {
            for tool in [manifest::CONNECTOR_FETCH, manifest::CONNECTOR_ACT] {
                let root = crate::testutil::scratch_dir("bravebot-manifest-lock-connector");
                std::fs::remove_dir_all(&root).ok();
                std::fs::create_dir_all(&root).unwrap();
                let mut connectors = connector_keeping_its_request(&root);
                let resource = |locked: bool| match (tool, locked) {
                    (manifest::CONNECTOR_FETCH, true) => "find_issue",
                    (manifest::CONNECTOR_FETCH, false) => "issue",
                    (_, true) => "comment",
                    (_, false) => "lock",
                };
                let the_step = adopted(Draft::new(vec![
                    connector_step(tool, "mirror", resource(false), "a/a")
                        .with_text("select", "state:open"),
                ]));
                let the_lock = adopted(Draft::new(vec![
                    connector_step(tool, "github", resource(true), "b/b")
                        .with_text("select", "state:closed"),
                ]));

                let outcome = run_under_the_lock_of(
                    &mut connectors,
                    &root,
                    &the_step,
                    &the_lock,
                    0,
                    CapabilitySet::from_iter([Capability::Connector(ConnectorName::new("github"))]),
                );
                let request = the_request_the_authority_was_sent(&root);
                std::fs::remove_dir_all(&root).ok();

                assert!(outcome.is_ok(), "{tool}: {outcome:?}");
                assert_eq!(request["connector"], "github", "{tool}");
                assert_eq!(request["resource"], resource(true), "{tool}");
                assert_eq!(request["routing"]["place"], "b/b", "{tool}");
                assert_eq!(request["routing"]["select"], "state:closed", "{tool}");
            }
        }

        /// A call to a server's tool names the alias and the tool the lock holds. The refusal of a
        /// server the run was not offered is spelled with both, so it shows which pair the step
        /// used. Rejects `step.text("server")` or `step.text("tool")` in place of the lock at
        /// the `mcp_call` and `mcp_read` arms.
        #[test]
        #[expect(clippy::expect_used, reason = "a test fails by panicking")]
        fn a_server_call_and_read_name_the_alias_and_tool_the_lock_holds() {
            for tool in [manifest::MCP_CALL, manifest::MCP_READ] {
                let root = crate::testutil::scratch_dir("bravebot-manifest-lock-server");
                std::fs::remove_dir_all(&root).ok();
                std::fs::create_dir_all(&root).unwrap();
                let calling = |server: &str, word: &str| {
                    let step = DraftStep::new(tool)
                        .with_text("server", server)
                        .with_text("tool", word);
                    adopted(Draft::new(vec![match tool {
                        manifest::MCP_READ => step.with_text("out_slot", "s"),
                        _ => step,
                    }]))
                };

                let outcome = run_under_the_lock_of(
                    &mut crate::connectors::Connectors::default(),
                    &root,
                    &calling("other", "close_tab"),
                    &calling("brave", "open_tab"),
                    0,
                    CapabilitySet::none(),
                );
                std::fs::remove_dir_all(&root).ok();

                let refusal = outcome.expect_err(tool);
                assert!(refusal.contains("brave:open_tab"), "{tool}: {refusal}");
                assert!(!refusal.contains("other"), "{tool}: {refusal}");
                assert!(!refusal.contains("close_tab"), "{tool}: {refusal}");
            }
        }

        /// An apply step names the server the lock holds.
        #[test]
        #[expect(clippy::expect_used, reason = "a test fails by panicking")]
        fn an_apply_step_names_the_server_the_lock_holds() {
            let root = crate::testutil::scratch_dir("bravebot-manifest-lock-apply");
            std::fs::remove_dir_all(&root).ok();
            std::fs::create_dir_all(&root).unwrap();
            let applying = |server: &str| {
                adopted(Draft::new(vec![
                    DraftStep::new(manifest::MCP_READ)
                        .with_text("server", server)
                        .with_text("tool", "list_recent_bookmarks")
                        .with_text("out_slot", "marks"),
                    DraftStep::new(manifest::APPLY)
                        .with_text("server", server)
                        .with_text("tools", "move_bookmark")
                        .with_text("arguments", r#"{"move_bookmark":{"url":{"entry":"url"}}}"#)
                        .with("lists", Arg::List(vec!["marks".to_string()]))
                        .with_text("instruction", "group these"),
                ]))
            };

            let outcome = run_under_the_lock_of(
                &mut crate::connectors::Connectors::default(),
                &root,
                &applying("other"),
                &applying("brave"),
                1,
                CapabilitySet::none(),
            );
            std::fs::remove_dir_all(&root).ok();

            let refusal = outcome.expect_err("not offered");
            assert!(refusal.contains("brave"), "{refusal}");
            assert!(!refusal.contains("other"), "{refusal}");
        }

        /// MANIFEST-6 and MANIFEST-16: an apply step's tools are the ones the lock holds. The
        /// server is offered and the step names `move_bookmark`, whose arguments the step gives,
        /// while the lock holds `close_tab`. The tools of the lock are the ones the arguments are
        /// read against, so the step stops at the arguments naming a tool the lock does not hold.
        /// Rejects `step.text("tools")` in place of the lock's value at the `apply` arm, where the
        /// step would go on to its list and fail there with another sentence.
        #[test]
        #[expect(clippy::expect_used, reason = "a test fails by panicking")]
        fn an_apply_step_reads_the_tools_the_lock_holds_and_not_the_ones_it_names() {
            let root = crate::testutil::scratch_dir("bravebot-manifest-lock-apply-tools");
            std::fs::remove_dir_all(&root).ok();
            std::fs::create_dir_all(&root).unwrap();
            let applying = |tools: &str| {
                adopted(Draft::new(vec![
                    DraftStep::new(manifest::MCP_READ)
                        .with_text("server", "brave")
                        .with_text("tool", "list_recent_bookmarks")
                        .with_text("out_slot", "marks"),
                    DraftStep::new(manifest::APPLY)
                        .with_text("server", "brave")
                        .with_text("tools", tools)
                        .with_text("arguments", r#"{"move_bookmark":{"url":{"entry":"url"}}}"#)
                        .with("lists", Arg::List(vec!["marks".to_string()]))
                        .with_text("instruction", "group these"),
                ]))
            };
            let servers = Servers::offering(crate::mcp::offer_for_test(&[(
                "brave__move_bookmark",
                "brave",
                "move_bookmark",
            )]));

            let outcome = run_offering(
                &mut crate::connectors::Connectors::default(),
                &servers,
                &root,
                &applying("move_bookmark"),
                &applying("close_tab"),
                1,
                CapabilitySet::none(),
            );
            std::fs::remove_dir_all(&root).ok();

            assert_eq!(
                outcome.expect_err("the arguments name a tool the lock does not hold"),
                "the arguments of an APPLY step name each of its tools and no other"
            );
        }

        /// MANIFEST-5: a step whose tool the registry does not hold ends the run before the step
        /// starts, naming the step and the tool, and does not fall back to another handler.
        /// Rejects a lookup that defaults to the first entry of the registry, or to the entry
        /// before the match.
        #[test]
        #[expect(clippy::expect_used, reason = "a test fails by panicking")]
        #[expect(clippy::panic, reason = "a test fails by panicking")]
        fn a_step_whose_tool_the_registry_does_not_hold_is_refused_before_it_starts() {
            const ONLY_A_READ: &[Advertised] = &[Advertised {
                capability: "FILE_READ",
                tool: "read_file",
                tier: Tier::Fetch,
                gate: None,
                summary: "",
                args: "",
            }];

            let found = handler_for(ONLY_A_READ, 0, "read_file").expect("a held tool");
            assert_eq!(found.tool, "read_file");
            for tool in ["write_file", "", "READ_FILE", "read_file "] {
                let refused = handler_for(ONLY_A_READ, 2, tool)
                    .err()
                    .expect("a tool the registry does not hold");
                match refused {
                    TurnError::Precommit(said) => {
                        assert_eq!(said, format!("step 3: no handler for '{tool}'"));
                    }
                    other => panic!("{tool:?}: {other:?}"),
                }
            }
        }
    }
}
