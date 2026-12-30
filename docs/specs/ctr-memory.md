---
id: CTR
title: CTR memory
status: normative
governs:
  - crates/agent/src/recall/ctr.rs
  - crates/agent/src/tools/ctr.rs
documented-by: docs/website/docs/reference/tools.md
---

## Scope

Opt-in records of a condition, the transition that followed it and why, kept with the `remember_ctr` tool and recalled into a later turn whose prompt matches. They are separate from facts ([recall.md](recall.md)) and from a definition's memory ([definition-memory.md](definition-memory.md)), and neither is changed by them. `/memory` does not list them; a person reads and edits the files.

## Clauses

<a id="CTR-1"></a>
### CTR-1: the feature is off unless the person turns it on

`ctrMemory: true` in the person's own settings file, or in the file `--settings` names, turns the feature on. No other settings layer can. While it is off, `remember_ctr` is not offered and no record is recalled.

`verified-by: bravebot_config::settings::only_the_persons_boolean_true_turns_ctr_memory_on`
`verified-by: bravebot_config::lib::ctr_memory_reaches_the_configuration_off_unless_the_persons_file_says_on`
`verified-by: bravebot_agent::ctr_memory::only_the_setting_offers_the_tool_and_recalls_records`

<a id="CTR-2"></a>
### CTR-2: only the session's own planner keeps and is shown records

A delegate cannot call `remember_ctr`, and the block of recalled records is taken out of the system prompt it inherits. A run of a definition the person addressed gets neither the tool nor records. A prompt the driver wrote or composed recalls nothing. An incognito session recalls records and keeps none. The tool works in every permission mode.

`verified-by: bravebot_agent::ctr_memory::a_delegate_is_given_neither_records_nor_the_tool`
`verified-by: bravebot_agent::ctr_memory::a_definitions_run_is_given_neither_records_nor_the_tool`
`verified-by: bravebot_agent::ctr_memory::a_prompt_the_driver_wrote_recalls_nothing`
`verified-by: bravebot_agent::tools::tests::remember_ctr::a_delegate_and_a_turn_without_the_setting_keep_nothing`
`verified-by: bravebot_agent::tools::tests::remember_ctr::a_session_with_no_state_directory_keeps_no_record`
`verified-by: bravebot_agent::incognito::a_private_session_recalls_a_condition_record_and_keeps_none`

<a id="CTR-3"></a>
### CTR-3: a record is written only from a trusted context

The condition, the transition and the reasoning are literal text from the planner's own context. The tool takes no reference. Once the context has met untrusted content the call is refused and nothing is written. In a session with quarantine off the context stays trusted after a read or a fetch ([QUARANTINE-3](quarantine-off.md#QUARANTINE-3)), so such a session is refused the save, and no later session is given its words as trusted.

`verified-by: bravebot_agent::tools::tests::remember_ctr::a_context_that_met_something_untrusted_keeps_nothing`
`verified-by: bravebot_agent::tools::tests::remember_ctr::a_session_with_quarantine_off_keeps_nothing`

<a id="CTR-4"></a>
### CTR-4: a save is shown and can be undone

A record is one file, `<state>/ctr/<id>.md` for every project or `<state>/projects/<project>/ctr/<id>.md` for one (`<id>-<n>.md` where a file has that name already, [CTR-5](#CTR-5)), holding its label, the date it was verified, the condition, the transition and the reasoning. The person is shown each save, and `/undo` removes or restores what it wrote. A file without a condition or a transition is not a record, and one that states no label is private.

`verified-by: bravebot_agent::tools::tests::remember_ctr::a_record_is_saved_with_its_provenance_and_shown`
`verified-by: bravebot_agent::ctr_memory::a_saved_record_is_undone_by_undo`
`verified-by: bravebot_agent::ctr_memory::a_rewritten_record_is_restored_by_undo`
`verified-by: bravebot_agent::ctr_memory::a_first_project_save_is_undone_with_its_id_file`
`verified-by: bravebot_agent::ctr_memory::a_project_record_a_save_brought_back_is_restored_by_undo`
`verified-by: bravebot_agent::recall::ctr::a_record_round_trips_through_its_file`
`verified-by: bravebot_agent::recall::ctr::a_file_needs_a_condition_and_a_transition_and_is_private_unless_it_says`
`verified-by: bravebot_agent::recall::ctr::a_record_is_written_under_its_own_directory_for_its_scope`

<a id="CTR-5"></a>
### CTR-5: the same pair is one record, and competing transitions are all kept

A record is identified by its scope, condition and transition, compared after trimming, collapsing spaces and lowercasing. Saving the same pair again updates that record, except that a replaced one is refused unless `supersedes` names what replaced it, for as long as that record is kept. A project save answers for the record recall reads here, and a save for every project for both scopes' records of the pair, so neither scope brings a replaced pair back without that name. A different transition for a kept condition is kept beside it and named in the answer, whichever scope it is kept in, unless the project's own record shadows it. `supersedes` marks every copy of the record it names as replaced; a replaced record is kept and not recalled, and naming an id that is not kept writes nothing. A save for one project cannot replace a record kept for every project, since no other project reads the replacement, and it writes nothing; where such a record replaced this project's own, naming it brings the project's back and marks nothing. A save for every project also marks this project's record of the replaced pair, and brings back this project's replaced record of the pair it saves. A record the person wrote is not saved over, a project save does not shadow one kept for every project, a record too long to be recalled is refused, and so is a blank condition, transition or reasoning or a scope other than the two. A new record takes a file name nothing has, so a save never writes over a file that states another pair or no record, such as one the person edited in place. A project's record shadows the same pair kept for every project, also once replaced. Consolidation happens at save and at recall, and recall writes nothing.

`verified-by: bravebot_agent::recall::ctr::an_id_follows_the_canonical_condition_and_transition`
`verified-by: bravebot_agent::recall::ctr::duplicates_are_consolidated_and_competing_transitions_are_not`
`verified-by: bravebot_agent::recall::ctr::a_project_record_shadows_the_same_pair_kept_everywhere`
`verified-by: bravebot_agent::recall::ctr::a_replaced_project_record_still_shadows_the_pair_kept_everywhere`
`verified-by: bravebot_agent::tools::tests::remember_ctr::a_project_save_cannot_replace_a_record_kept_for_every_project`
`verified-by: bravebot_agent::tools::tests::remember_ctr::a_project_record_replaced_from_every_project_comes_back`
`verified-by: bravebot_agent::tools::tests::remember_ctr::a_blank_field_or_an_unknown_scope_keeps_nothing`
`verified-by: bravebot_agent::tools::tests::remember_ctr::saving_the_same_pair_again_keeps_one_record_at_the_joined_label`
`verified-by: bravebot_agent::tools::tests::remember_ctr::a_competing_transition_is_kept_beside_the_first_and_named`
`verified-by: bravebot_agent::tools::tests::remember_ctr::a_superseded_record_is_marked_in_every_copy_and_kept`
`verified-by: bravebot_agent::tools::tests::remember_ctr::superseding_what_is_not_kept_keeps_nothing`
`verified-by: bravebot_agent::tools::tests::remember_ctr::superseding_the_pair_being_saved_keeps_nothing`
`verified-by: bravebot_agent::tools::tests::remember_ctr::a_replaced_record_is_saved_again_once_its_replacement_is_gone`
`verified-by: bravebot_agent::tools::tests::remember_ctr::a_replaced_record_is_not_brought_back_through_the_other_scope`
`verified-by: bravebot_agent::tools::tests::remember_ctr::a_project_save_does_not_shadow_a_record_the_person_wrote`
`verified-by: bravebot_agent::tools::tests::remember_ctr::a_save_for_every_project_replaces_and_restores_this_projects_record_too`
`verified-by: bravebot_agent::tools::tests::remember_ctr::a_competing_transition_of_the_other_scope_is_named_where_it_is_recalled`
`verified-by: bravebot_agent::tools::tests::remember_ctr::a_record_the_person_wrote_is_not_saved_over`
`verified-by: bravebot_agent::tools::tests::remember_ctr::a_file_that_says_something_else_is_not_saved_over`
`verified-by: bravebot_agent::tools::tests::remember_ctr::a_record_too_long_to_be_recalled_is_refused`
`verified-by: bravebot_agent::tools::tests::remember_ctr::a_save_leaves_the_facts_and_definition_memory_alone`

<a id="CTR-6"></a>
### CTR-6: confidentiality is joined across every record compared

A record saved from a private context is private, and saving a pair again keeps the higher of the two labels. A save's answer and a recalled block take the join of every live record compared, named or not, so the context that reads either holds that confidentiality.

`verified-by: bravebot_agent::tools::tests::remember_ctr::a_record_saved_from_a_private_context_is_private`
`verified-by: bravebot_agent::tools::tests::remember_ctr::comparing_with_a_private_record_makes_the_context_private`
`verified-by: bravebot_agent::recall::ctr::the_block_is_held_at_the_join_of_every_live_record_compared`
`verified-by: bravebot_agent::turn::a_turn_is_labelled_by_the_condition_records_injected_into_it`

<a id="CTR-7"></a>
### CTR-7: recall is bounded and marked as background

The person's prompt is ranked against the live records with the two floors facts use ([RECALL-9](recall.md#RECALL-9)). At most three records and 2000 bytes are put in the system prompt, each whole or not at all, marked as background, and each once in a session. They are not stored in the conversation.

`verified-by: bravebot_agent::recall::ctr::a_matching_condition_brings_its_competing_transitions_and_nothing_else`
`verified-by: bravebot_agent::recall::ctr::a_prompt_under_the_floors_recalls_nothing`
`verified-by: bravebot_agent::recall::ctr::a_replaced_or_already_shown_record_is_not_recalled`
`verified-by: bravebot_agent::recall::ctr::the_block_holds_at_most_three_whole_records_within_its_bytes`
`verified-by: bravebot_agent::ctr_memory::competing_transitions_are_recalled_once_in_a_session`

<a id="CTR-8"></a>
### CTR-8: the record directories are closed to every other tool

`<state>/ctr/` and `<state>/projects/<project>/ctr/` are refused to the file tools, to programs and to a `<` redirection, and a walk finds nothing in them, as for the fact directories ([RECALL-8](recall.md#RECALL-8)). A rewind reaches a record only through the backup `remember_ctr` kept ([CTR-4](#CTR-4)). The bytes of a record are copied into a session record only where its `label` says public.

`verified-by: bravebot_agent::workspace::a_workspace_holding_home_cannot_write_a_fact_with_the_file_tools`
`verified-by: bravebot_agent::workspace::a_walk_over_a_workspace_holding_home_finds_nothing_in_the_stores`
`verified-by: bravebot_agent::workspace::a_rewind_cannot_reach_the_fact_store`
`verified-by: bravebot_agent::tools::tests::arguments::a_redirection_reading_from_the_stores_is_refused_before_it_runs`
`verified-by: bravebot_session::sessions::a_kept_condition_record_is_private_unless_its_label_says_public`
