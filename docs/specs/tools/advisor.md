---
id: ADVISOR
title: advisor
status: normative
governs:
  - crates/agent/src/advisor.rs
documented-by: docs/website/docs/reference/tools.md
---

## Scope

Putting a question to a second model that was shown the conversation. `question` is the only
argument besides the `why` every tool takes ([TOOL-5](tool-surface.md#TOOL-5)). The result is
the advisor's reply as text. Which model answers is a choice the session makes, not the planner
([cli.md](../cli.md)).

## Clauses

<a id="ADVISOR-1"></a>
### ADVISOR-1: the tool exists only where the session named a model to consult

A session that names no advisor, by flag, by setting or by `/advisor`, is offered no `advisor` tool, and a call to it is answered as any
other unknown name is. A delegate's tool list is its parent's ([AGENT-1](spawn-agent.md#AGENT-1)), so `advisor` is listed to a delegate where the parent's list holds it. A call to it from a delegate is refused by the driver at dispatch, before anyone is asked, with an error that names the tool and says the kind may not call it.

**Why.** The tool spends a request on a model chosen for being stronger than the planner. A
session that did not choose one has no model to spend it on, and a delegate's task came from a
planner that already has the tool.

`verified-by: bravebot_agent::turn::the_advisor_tool_is_offered_only_when_a_model_is_named`
`verified-by: bravebot_agent::turn::a_session_without_an_advisor_cannot_call_one`
`verified-by: bravebot_agent::tools::tests::delegate_refusal::a_delegate_asking_for_a_tool_its_kind_lacks_is_refused_before_anyone_is_asked`
`verified-by: bravebot_agent::tools::tests::scheduling::a_call_to_an_advisor_nobody_was_offered_is_answered_as_an_unknown_name`
`verified-by: bravebot_agent::tools::tests::the_tool_table::every_tool_offered_asks_why_it_is_being_called`

<a id="ADVISOR-2"></a>
### ADVISOR-2: the question is the only thing the planner decides

The call takes a short question, written by the planner, and nothing else: no model, no context
to add, no tools to grant. The advisor is sent the request the planner was sent on that round,
unchanged, followed by one message that carries the question, and the request offers no tools.

**Why.** Whatever the context holds, a model shown exactly that context is shown nothing the
planner was not already shown. A field for the model would let the planner route the conversation to a
destination it chose. A tool for the advisor would make it a second planner.

`verified-by: bravebot_agent::turn::the_advisor_is_asked_with_the_planners_context_and_no_tools`
`verified-by: bravebot_agent::advisor::the_request_offers_no_tools_and_ends_with_the_question`
`verified-by: bravebot_agent::turn::the_advisor_is_sent_the_whole_request_the_planner_was_sent_that_round`

<a id="ADVISOR-3"></a>
### ADVISOR-3: a private question is sent like any other

The question follows the request the planner was sent on that round ([ADVISOR-2](#ADVISOR-2)),
which holds whatever the planner was shown, so a question that quotes it adds nothing to what the
advisor receives. A question labelled private is put to the advisor, and the reply is labelled from
the context the advisor was shown ([ADVISOR-4](#ADVISOR-4)). The release of the question is
recorded in the trail as an `advice` line that names the label the question carried and none of
its words, on every call that puts a question to the advisor. A context that has met untrusted
content still puts its question.

`verified-by: bravebot_core::policy::a_private_question_is_put_to_the_advisor`
`verified-by: bravebot_core::policy::an_advice_question_is_released_with_a_record_naming_its_label`
`verified-by: bravebot_core::policy::a_question_is_put_to_the_advisor_after_the_context_has_met_something_untrusted`

<a id="ADVISOR-4"></a>
### ADVISOR-4: the reply is labelled by the context the advisor was shown

The reply comes back as the result of the call, labelled from the planner's context the way the
planner's own words are. The planner reads it while that context has met nothing untrusted, and is
given a reference to it once the context has. It is never promoted on the strength of having come
from a stronger model.

**Why.** The advisor read what the planner read. If that included content nobody vouched for, the
reply may have been steered by it, and the label is what records that.

`verified-by: bravebot_agent::turn::the_advisor_is_asked_with_the_planners_context_and_no_tools`
`verified-by: bravebot_agent::turn::an_advisor_that_was_shown_untrusted_content_is_quarantined`

<a id="ADVISOR-5"></a>
### ADVISOR-5: each call is counted, with its model and its cost

The tokens an advisor call used are added to the turn's total, and the trail records the model
asked, which call of the turn it was, and what it cost.

**Why.** A call sends the whole conversation to a larger model. A turn whose figure left that out
would understate what it spent.

`verified-by: bravebot_agent::turn::an_advisor_call_is_counted_and_recorded`
`verified-by: bravebot_core::policy::a_consultation_is_recorded_with_its_model_and_cost`

<a id="ADVISOR-6"></a>
### ADVISOR-6: a turn may ask at most three times

A fourth call in one turn is refused with a sentence telling the planner to decide from the advice
it has, and sends no request. A call that failed counts.

**Why.** A planner unhappy with an answer can ask again, and each ask is a large request. The
bound is on a loop and not a budget.

`verified-by: bravebot_agent::turn::a_turn_may_ask_its_advisor_only_three_times`
`verified-by: bravebot_agent::turn::a_failed_advisor_call_counts_against_the_three_a_turn_may_make`
`verified-by: bravebot_agent::tools::tests::scheduling::a_call_to_an_advisor_nobody_was_offered_is_answered_as_an_unknown_name`

<a id="ADVISOR-7"></a>
### ADVISOR-7: a failed or refused call is worded by the driver

A call the service could not answer is reported as the category of the failure and nothing the
service said. A cancelled turn ends as it does anywhere else. A model the machine-level settings
refuse is not asked, whichever route named it, and the planner is told to carry on without it. A
model that searches the web before it replies, reached over chat completions
([LABEL-8](../labels.md#LABEL-8)), is not asked either. A model that no configured service answers
for is not asked, and the planner is told to carry on without it: sent to Brave's endpoint under a
name it does not serve, the whole conversation would go to a model that endpoint substitutes.

`verified-by: bravebot_agent::turn::a_failed_advisor_call_tells_the_planner_only_the_category`
`verified-by: bravebot_agent::turn::an_advisor_model_the_machine_refuses_is_not_asked`
`verified-by: bravebot_agent::turn::an_advisor_model_that_searches_the_web_is_not_asked`
`verified-by: bravebot_agent::turn::an_advisor_the_settings_name_that_nothing_serves_is_answered_per_call_and_stops_nothing`
`verified-by: bravebot_agent::turn::a_stop_while_the_advisor_is_asked_ends_the_turn_as_a_stop_with_what_it_sent`
`verified-by: bravebot_agent::tools::tests::model_requests::a_cancelled_request_is_worded_as_cancelled_and_carried_as_a_cancellation`

<a id="ADVISOR-8"></a>
### ADVISOR-8: the `advisorModel` setting names the advisor when the command line does not

`advisorModel` in the settings names the model the `advisor` tool asks, in the words `--advisor`
takes, tier words included. `--advisor` outranks it for the run it is given to. The key is read
from `~/.bravebot/settings.json` and from the file `--settings` names, as `model` is
([BACKEND-24](../backends.md#BACKEND-24)); a project or local file that sets it is not obeyed, and
`doctor` and the desktop settings report name the file. A call to the tool from a delegate is
refused at dispatch whatever the setting says ([DELEGATE-35](../delegation.md#DELEGATE-35)). A
model the setting names that the machine refuses or nothing serves is answered per call as in
[ADVISOR-7](#ADVISOR-7), because a setting is read on every run and a
refusal up front would stop every run that did not ask for the advisor.

**Why.** The advisor is sent the whole conversation, so choosing it chooses a destination for
everything the planner read. A file that arrives with a clone is not the person's choice of one,
for the reason it cannot choose `model`. A flag is refused up front because the person typed it
for this run and a run that silently lacked it would not say so.

`verified-by: bravebot_agent::turn::an_advisor_the_settings_name_is_offered_and_asked_without_the_flag`
`verified-by: bravebot_agent::turn::the_flag_outranks_the_advisor_setting_and_either_alone_names_one`
`verified-by: bravebot_agent::turn::a_delegate_is_not_given_the_advisor_the_settings_name`
`verified-by: bravebot_config::settings::a_project_or_local_layer_cannot_name_an_advisor`
`verified-by: bravebot_config::settings::the_home_and_the_named_file_may_name_an_advisor`
`verified-by: bravebot_config::lib::the_advisor_setting_resolves_a_tier_word_and_is_absent_when_unset`
`verified-by: bravebot_ui_bridge::settings::a_project_files_advisor_is_reported_as_ignored`
`verified-by: bravebot_agent::turn::a_refused_advisor_the_settings_name_is_answered_per_call_and_stops_nothing`
`verified-by: bravebot_agent::turn::an_advisor_the_settings_name_that_nothing_serves_is_answered_per_call_and_stops_nothing`
`verified-by: bravebot_agent::turn::an_advisor_the_settings_name_for_a_service_with_no_block_is_answered_per_call_and_stops_nothing`
`verified-by: bravebot_cli::running::an_advisor_nothing_serves_is_refused_before_the_run`

<a id="ADVISOR-9"></a>
### ADVISOR-9: `/advisor` names the advisor for the rest of an interactive session

`/advisor <model>` makes the model the session's advisor from the next turn, in the words
`--advisor` takes, tier words included, and outranks the `advisorModel` setting as `--advisor`
does. `/advisor off` drops the session's own choice and says so, naming the setting's model where
the setting still names one. The bare word says which advisor is in force. The choice is held for
the session and written nowhere: the setting is the saved route, and a session that is resumed
starts from it.

A model the machine-level settings refuse, or that nothing configured serves, or that needs a
sign-in first, is not taken. The line says why and the advisor in force is left as it was.

**Why.** The flag and the setting are fixed before a session starts, and the person at a long
session is the one who learns that a task wants a second opinion. Refusing up front, unlike the
setting ([ADVISOR-8](#ADVISOR-8)), is right here for the reason it is right for the flag: the
person typed the name for this session, and a tool that failed on every call would not say so.
`/advisor off` does not switch off an advisor the setting names, because the session's choice is
the only thing a turn can be told, and the answer says as much rather than reporting the advisor
gone.

`verified-by: bravebot_tui::app::tests::instructions::the_advisor_command_takes_a_model_or_nothing`
`verified-by: bravebot_tui::app::tests::instructions::a_model_named_to_the_advisor_command_reaches_the_next_turn`
`verified-by: bravebot_tui::app::tests::instructions::a_session_naming_no_advisor_leaves_the_task_without_one`
`verified-by: bravebot_tui::app::tests::backends_models::an_advisor_this_machine_may_not_request_is_refused`
`verified-by: bravebot_tui::app::tests::instructions::an_advisor_nothing_is_configured_to_answer_is_refused_and_the_held_one_stays`
`verified-by: bravebot_tui::app::tests::instructions::an_advisor_needing_a_sign_in_is_refused_and_the_held_one_stays`
`verified-by: bravebot_tui::app::tests::instructions::dropping_the_advisor_says_whether_the_setting_still_names_one`
`verified-by: bravebot_tui::app::tests::instructions::the_bare_advisor_command_says_which_advisor_is_in_force`
`verified-by: bravebot_tui::app::tests::instructions::a_session_advisor_is_not_written_to_the_record_and_a_resume_starts_from_the_setting`
