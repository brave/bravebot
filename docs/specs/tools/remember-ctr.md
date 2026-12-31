---
id: REMEMBERCTR
title: remember_ctr
status: normative
governs:
  - crates/agent/src/tools/ctr.rs
documented-by: docs/website/docs/reference/tools.md
---

## Scope

Keeping one condition record on the planner's own judgement. `scope` and `supersedes` shape the call, and `condition`, `transition` and `reasoning` are the record. Who may call it, how records are compared and labelled and where they live are [CTR-1](../ctr-memory.md#CTR-1) to [CTR-8](../ctr-memory.md#CTR-8); this file is the tool's own surface.

## Clauses

<a id="REMEMBERCTR-1"></a>
### REMEMBERCTR-1: the condition and the transition are literal arguments, and the call takes no reference

The call takes `scope`, `condition`, `transition` and `reasoning`, and optionally `supersedes`. The schema has no `_ref` field, so a quarantined slot cannot be named. The record's file name is derived from the condition and the transition, so no argument chooses a path.

`verified-by: bravebot_agent::tools::tests::remember_ctr::remember_ctr_offers_no_reference_field`
`verified-by: bravebot_agent::recall::ctr::an_id_follows_the_canonical_condition_and_transition`

<a id="REMEMBERCTR-2"></a>
### REMEMBERCTR-2: it works in every permission mode

A save writes nothing in the workspace, so plan mode does not stop it. The person is shown each save ([CTR-4](../ctr-memory.md#CTR-4)).

`verified-by: bravebot_agent::tools::tests::remember_ctr::remember_ctr_works_in_plan_mode`
