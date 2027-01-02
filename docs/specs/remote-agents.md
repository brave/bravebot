---
id: REMOTE
title: Remote agents
status: proposed
governs:
  - crates/peer/src/a2a.rs
  - crates/agent/src/agents.rs
  - crates/agent/src/delegate.rs
  - crates/core/src/delegate.rs
  - crates/core/src/policy.rs
  - crates/config/src/managed.rs
documented-by: none (gap: nothing is built, and the page is owed with the code)
---

## Scope

A delegate that runs on another machine and is reached over the
[Agent2Agent (A2A) protocol](https://a2a-protocol.org/latest/specification/), version 1.0: how a
person declares one, what is asked before anything is sent to it, what is sent, what comes back and
who reads it.

The reader of the card and the reply and the body of the request are built, in the `a2a` module of `bravebot-peer`,
which nothing calls yet. Nothing else here is built, and a person cannot reach a remote agent.

A **remote definition** is a delegate definition that carries a `remote:` key. A **remote delegate**
is one delegation to such a definition. The **card** is the agent card the key names. The
**endpoint** is the address the card gives for sending a message.

What a local delegate is, and how a definition is written and resolved, is
[delegation.md](delegation.md). A tool server, which the design below follows for approval and for
results, is [mcp.md](mcp.md) and [mcp-servers.md](mcp-servers.md). Outbound requests are
[network-egress.md](network-egress.md), labels are [labels.md](labels.md), and a credential's tier
is [credential-protection.md](credential-protection.md). The rule that untrusted content never
reaches the driver or the planner is [AGENTS.md](../../agents/AGENTS.md).

## What exists today

A delegate is a planner that the driver starts in this process, or a program on this machine that is
handed the task over the Agent Client Protocol ([external-workers.md](external-workers.md)). A tool
server brings tools from outside. There is no way to hand a task to an agent that runs on another
machine.

## Clauses

<a id="REMOTE-1"></a>
### REMOTE-1: only a definition in the person's own directory may name a remote agent

`remote:` is read from a definition under `~/.bravebot/agents/` and names the URL of an agent card.
A definition in a checkout or in a plugin that carries the key does not load, and the notice names
its file. An entry of `--agents` that carries it is refused. No settings layer, managed file, tool
argument, planner word or remote reply declares one.

**Why.** The declaration decides where text leaves this machine. A checkout and a plugin are written
by other people.

`verified-by: none`

<a id="REMOTE-2"></a>
### REMOTE-2: a remote definition holds no key that restricts a local run

It holds a name, a description, `remote:`, optionally `remoteTokenEnv:`, and a body. It writes no
`kind:`. A file that also writes any other key a local definition is read for does not load: `kind:`,
`tools:`, `model:`, `effort:`, `skills:`, `writes:`, `mcpServers:`, `mcpClass:`, `spawns:`,
`rounds:`, `budget:`, `answer:`, `goal:`, `memory:`, `memoryRecords:`, `isolation:`, `validate:`,
`repairs:`, `mode:` or `acp:`.

**Why.** Nothing here can hold another machine to any of them, and a person who wrote one would
believe it was in force. A build that predates the `remote:` key refuses a file with no `kind:`, so
it never runs the body as a local delegate.

`verified-by: none`

<a id="REMOTE-3"></a>
### REMOTE-3: no other definition replaces a remote one

Where a remote definition and a local definition from a checkout, a plugin or `--agents` share a
name, the remote one is kept, the other is not loaded, and the turn says so. A local definition in
the person's own directory that shares the name leaves neither loaded. Two remote definitions in
that directory resolve by file name.

**Why.** Replacing a remote definition with a local one gives the name the capabilities of a local
delegate, and a definition read later may never widen an earlier one.

`verified-by: none`

<a id="REMOTE-4"></a>
### REMOTE-4: the managed layer may forbid remote delegates and declares none

`managed.json` may hold `"remoteAgents": { "allow": [...], "deny": [...] }`, each entry a
`{"host": ...}` read as a tool server's host entry is. Without an `allow` list every host not denied
is permitted. With one, a host no entry names is refused, so `"allow": []` forbids every remote
delegate. A deny entry wins. Both the card's host and the endpoint's host have to be permitted.

A definition whose card host, or whose recorded endpoint's host, is refused is not among the kinds
the planner is offered, nothing is sent for it, and the turn says which file refused it. An endpoint
first learned from a card is checked after the person's yes in [REMOTE-5](#REMOTE-5) and before
anything is sent to it. A refused one is not recorded, the person is told which file refused it, and
the planner is told the delegation was refused. No mode and no earlier approval overrides the
refusal.

`verified-by: none`

<a id="REMOTE-5"></a>
### REMOTE-5: the first use puts the card's host and the endpoint to the person

On the first delegation to a definition with no approval, the card is fetched with no credential and
no task text, and the person is shown the definition's name, the card URL, the endpoint URL, both
hosts, the endpoint's `tenant` value where the card gave one, and the name of the token variable
where there is one. The question says that the definition's body and each task the planner writes
will be sent to the endpoint, and that a task may quote what the session has read, files included.

A yes records the definition's name, the card URL, the endpoint, the `tenant` value and the
variable's name in `~/.bravebot/remote-agents-approved`, for every project. Deleting that line makes
the definition unapproved. A definition whose card URL or variable name differs from its line is
unapproved too. A no sends nothing further. The card is not read again while the approval stands:
the recorded endpoint is where the task goes.

The endpoint and `tenant` are the remote side's bytes. Until the yes, the driver compares neither
with anything. The yes promotes them, as it promotes a tool server's move, and the endpoint is then
checked as a declaration is ([REMOTE-4](#REMOTE-4), [REMOTE-6](#REMOTE-6)).

No permission mode answers this question. Where a mode would skip it, or nobody can be asked, a
definition with no approval is refused before the card is fetched. An incognito session asks, records
nothing, and holds a yes for the rest of that session as the line would hold it.

**Why.** The person agrees to a destination, and the card names it. A mode that answered would send
the task wherever the card says.

`verified-by: none`

<a id="REMOTE-6"></a>
### REMOTE-6: every request passes the egress gate and follows no redirect

The card fetch and the message are sent through the one outbound call, under the fetch capability
and a grant naming that host. Both URLs are `https`, or `http` to this machine, and hold no
credential. The card URL is checked when the definition loads, and the endpoint after the person's
yes. A redirect in answer to either request is a failure, and nothing is sent to the address it
names. No other URL in the card or in a reply is requested: no icon, no documentation link, no key
set, no file part and no push notification address.

`verified-by: none`

<a id="REMOTE-7"></a>
### REMOTE-7: a token is named in the definition and read when it is sent

`remoteTokenEnv:` names an environment variable. Its value is read from the person's environment at
each delegation and sent as `Authorization: Bearer` to the approved endpoint's socket only, never
with the card fetch. It is written to no file, prompt, trail or message to the model. It is a
credential at the Held tier, and `doctor` lists it with what would end it. Where the variable is
unset, nothing is sent and the person is told which variable.

`verified-by: none`

<a id="REMOTE-8"></a>
### REMOTE-8: what is sent is the definition's body and the planner's task

One `SendMessage` request over the JSON-RPC binding, with `A2A-Version: 1.0`, whose message holds
the definition's body and the task as the planner wrote it, with the fan-out entry where the call
had one. The recorded `tenant` value is sent back to the endpoint unchanged. Nothing else of this
session goes: no system text, conversation, instruction file, memory, file content or content of a
reference. A reference name written in the task is sent as those characters. The message names no
earlier task or context.

`verified-by: none`

<a id="REMOTE-9"></a>
### REMOTE-9: a private task is asked about at every delegation

The text to be sent is private where the planner wrote it in a context that holds private content,
as [labels.md](labels.md) defines that for what the planner writes. A workspace file the planner was
shown does not make it so. Any part of the outgoing text, the body, the task or the fan-out entry,
may also carry a value the person registered as private. In either case the delegation shows the
person the host and the whole text that will be sent, and is sent only on a yes, whatever approval
of the definition stands. No permission mode answers this question. Where a mode would skip it, or
nobody can be asked, the delegation is refused.

**Why.** Approving a destination is not consent to hand it private content. A local delegate
receives private text on the same machine and through the same model service; a remote one is a
third party.

`verified-by: none`

<a id="REMOTE-10"></a>
### REMOTE-10: a remote delegation is gated as a delegation, and only the turn's planner makes one

The planner selects a remote definition by name with `spawn_agent`, from the set fixed before the
turn. The description it is offered is the file's, and no word of the card is offered. A context
that has met untrusted content cannot delegate. A call for a remote definition may give `kind`,
`task`, `each` and `wake_after`, and a call giving any other argument is refused. A delegate that
names one is refused at dispatch. A person cannot address one with `/agent`, and it takes no part in
a team board or a plan run.

`verified-by: none`

<a id="REMOTE-11"></a>
### REMOTE-11: the reply is untrusted and private, and the planner is told its length and its ending

The text parts of the reply's artifacts, or of its direct message, and of its task status message,
are held in a quarantined slot labelled untrusted and private. The planner is given a reference
stating the length, and one of these endings in the driver's own words: completed, failed,
canceled, rejected, needs input, needs authentication, unfinished, unusable reply, no reply. No
error message, error code, status, task id or other word or number the remote side wrote reaches the
planner or the driver's sentences. A part that is not text is left out and counted. A processor is
the only reader: `vet_content` refuses the slot. In a session started with quarantine off the planner
receives the text, as it receives any result there.

`verified-by: none`

<a id="REMOTE-12"></a>
### REMOTE-12: the card and the reply are read outside the driver

A crate that is neither `bravebot-core` nor `bravebot-agent` parses both. From the card it returns
the URL and `tenant` of the first interface whose binding is `JSONRPC` and whose version is `1.0`,
still labelled untrusted, for the person's question. From a reply it returns the text, still
labelled, the count of parts left out, and one ending from the closed set in
[REMOTE-11](#REMOTE-11).

A `null` field reads as an absent one.

The driver branches on three things that come from these bytes: whether the card gave such an
interface, whether that interface has a `tenant`, and which ending the reader chose, to pick its
own sentence. It reads nothing else of either before the person's answer. The reader's branches are
in the Known costs of [labels.md](labels.md), and the driver's are added there with the change that
builds them.

`verified-by: bravebot_peer::a2a::the_first_json_rpc_1_0_interface_is_taken_and_no_other`
`verified-by: bravebot_peer::a2a::a_card_with_no_interface_to_send_to_gives_none`
`verified-by: bravebot_peer::a2a::the_endpoint_and_tenant_are_returned_untrusted_and_private`
`verified-by: bravebot_peer::a2a::a_reply_gives_the_text_of_its_artifacts_then_of_its_status_message`
`verified-by: bravebot_peer::a2a::a_direct_message_is_a_completed_reply`
`verified-by: bravebot_peer::a2a::each_task_state_has_its_own_ending`
`verified-by: bravebot_peer::a2a::an_error_reply_is_a_failure_that_holds_none_of_its_words`
`verified-by: bravebot_peer::a2a::what_is_not_a_reply_is_unusable_and_holds_no_text`
`verified-by: bravebot_peer::a2a::a_later_interface_does_not_replace_a_first_one_with_no_url`
`verified-by: bravebot_peer::a2a::an_empty_tenant_is_no_tenant`
`verified-by: bravebot_peer::a2a::a_null_field_reads_as_an_absent_one`

<a id="REMOTE-13"></a>
### REMOTE-13: a remote delegate has no capability here and is one bounded request

It has no tools, no files and no checkout in this process, and nothing it sends is carried out or
answered: a request for input or for authentication ends the delegation. It takes a delegate number
and a place under the ceiling on running delegates, a person can stop it, and the turn waits for it
as for any delegate. The request is bounded at ten minutes and is never retried, since sending a
message twice may run the task twice.

`verified-by: none`

<a id="REMOTE-14"></a>
### REMOTE-14: the trail records the host, the task length and the ending

Each delegation records the delegate's number, the endpoint's host, the length of the text sent and
the ending, and each approval question records its answer. No task text, reply text or token is
recorded.

`verified-by: none`

## What this changes elsewhere

Each of these is edited with the code that needs it.

| Spec | Change |
|---|---|
| [delegation.md](delegation.md) | `remote:` as a definition key, the exception to `kind:` being required, and what a remote delegate does not share with a local one |
| [labels.md](labels.md) | the branches of [REMOTE-12](#REMOTE-12), and the gate that turns the card's endpoint into an approved destination |
| [permission-modes.md](permission-modes.md) | the two questions of [REMOTE-5](#REMOTE-5) and [REMOTE-9](#REMOTE-9) that no mode answers |
| [layering.md](layering.md) | what the module in `bravebot-peer` does |
| [credential-protection.md](credential-protection.md) | the named token on the credential record |
| [backends.md](backends.md) | `remoteAgents` among the names the managed file pins |

## What is not proposed

- Streaming, polling, push notifications, `CancelTask` and follow-up messages on one task.
- The gRPC and HTTP+JSON bindings.
- OAuth, OpenID Connect, API key and mutual TLS schemes.
- Verifying a card's signature. The person's answer is what approves the endpoint.
- Offering another agent a way to call this one.

## Open questions

- Whether a person may release a reply with `vet_content`, as they may a server's result.
  [REMOTE-11](#REMOTE-11) refuses it.
- Whether each delegation is put to the person, as each call to a server's tool and each start of an
  external worker is. [REMOTE-9](#REMOTE-9) asks only for a private one.
- Whether a mode that skips prompts should answer for a private task, as it does for a tool call
  with private arguments. [REMOTE-9](#REMOTE-9) refuses instead.
- Whether a permission rule should be able to deny or allow a remote definition by name.

## Known costs

- The remote side receives the definition's body and the task, and what it does with them is outside
  this program's control.
- After the approval a task that is not private is sent with nobody asked, and it may quote a file
  of the workspace.
- The card is fetched before the person answers, so its host learns that a request was made.
- A stopped or timed out delegation closes the connection. The remote task may go on running.
- An endpoint that changes in the card is not noticed while the approval stands. The person deletes
  the record's line to be asked again.
- The remote side chooses the ending from the closed set and the length of its reply.
- What a remote agent spends is not counted in the turn's tokens, a budget or a spend limit.
