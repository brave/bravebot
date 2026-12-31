# Shared implementation

<!-- applicability: always -->

What a reviewer checks when a change adds a client, adapter, or behavior that multiple clients need,
or a path that skips a shared flow.

---

<a id="SHARE-001"></a>

## Clients use one Rust implementation of shared behavior

**A client or adapter reuses or extends the Rust implementation that owns shared behavior.**
Session transitions, approval semantics, settings, validation, and reusable presentation transforms
must not acquire a second implementation in a client. When the needed behavior lives in one client,
extract the shared part into an appropriate Rust module or crate with the first additional caller.
Matching fixtures do not justify keeping duplicate rules.

A reviewer traces the affected callers to the owning implementation and checks that adapters only
translate the interface. Client-local state and interaction, such as drafts, focus, scrolling, and
layout, stay in the UI. Platform access stays behind narrow adapters.

Placement must follow the [layering spec](../specs/layering.md). Content-reading display transforms
belong in an allowed presentation layer; extracting them into Rust must not introduce content
inspection into the driver. Review such changes with [the rule review](../development/reviewing-for-the-rule.md).

The [shared implementation preflight](../../agents/skills/shared-implementation-preflight/SKILL.md)
describes how to check reuse before editing and against the final diff.

---

<a id="SHARE-002"></a>

## A path that bypasses a shared flow accounts for every input that flow used

**When a change returns early from, or branches around, a shared flow for a new case, each argument,
setting and person input the skipped code consumed is either handled by the new path or refused with
a message before anything starts.** An input that is accepted and then dropped has no effect
although the work is reported as started, and neither the caller nor the person can tell.

A reviewer reads the code the new path skips and lists what it took in:

- arguments of the call, such as a model, a budget or references to hand over;
- settings and definition fields, such as an answer shape or a check;
- input a person gives while the work runs, such as guidance typed to a running delegate.

For each one, the diff handles it on the new path or refuses it. An external worker returns early
from `delegate::run` in `crates/agent/src/delegate.rs`, and
[WORKER-9](../specs/external-workers.md#WORKER-9) refuses a call that names a `model` or a `budget`
for one, or hands it `references`, and starts nothing.

**Why:** the caller plans on the input having been used, and takes the answer for one that was
worked from it.
