---
id: SKILLEVAL
title: Evaluating a skill
status: normative
governs:
  - crates/agent/src/skill_eval.rs
  - crates/cli/src/skill_eval.rs
documented-by:
  - docs/website/docs/reference/cli.md
  - docs/website/docs/customize/skills.md
---

## Scope

`bravebot skill eval <name>` runs the saved cases of one skill with the skill and again without it,
grades both, and reports two scores and their difference. It is for the author of a skill, who
otherwise has no number to compare before and after a change to a description or a body, and no way
to see a skill that nobody finds ([skills.md](skills.md)).

It evaluates skills of the person's own (`~/.bravebot/skills` and the shared directories their
settings name) and skills of a project the trust map vouches for. A plugin is not evaluated
([plugins.md](plugins.md) is proposed and nothing is built). Running one task on several models is
not part of it.

## Clauses

<a id="SKILLEVAL-1"></a>
### SKILLEVAL-1: `skill eval <name>` evaluates one skill the person could be offered, and refuses any other

The name is compared whole against the skills the catalogue found, read the way a turn reads them:
the person's own through their provenance and a project's through the trust map. A name that matches
no skill, and a name that matches only something in a project nobody vouched for, are refused with
the same sentence, which names the argument the person typed and nothing from the project. The
refusal ends on the status for a refused argument and nothing runs.

A skill kept from the planner by `disable-model-invocation` is refused with a sentence saying why.
A baseline without such a skill would be the same catalogue, since no turn is offered it, so both
arms would score alike whatever the skill held.

**Why.** An untrusted project can name a directory to read like an instruction, so the refusal for
it must be the one a typo gets. Refusing the person-only skill, and not skipping it, tells the
author why a command they typed did nothing.

`verified-by: bravebot_agent::skill_eval::a_project_nobody_vouched_for_offers_no_skill_to_evaluate`
`verified-by: bravebot_cli::skill_eval::a_name_nobody_can_evaluate_is_refused_with_one_sentence`
`verified-by: bravebot_cli::skill_eval::a_skill_kept_from_the_planner_is_refused_and_says_why`

<a id="SKILLEVAL-2"></a>
### SKILLEVAL-2: a skill's cases are JSON files in the `evals` directory beside its `SKILL.md`

A case holds a `prompt`, optionally `repeats` (3 where absent, at least 1 and at most 20) and at
least one grader. A grader holds a `check` and optionally a `weight` (1 where absent, at least 1).
The checks are `tool_called`, `tool_not_called`, `rounds_at_most`, `skill_loaded` and `rubric`. A
file with a key this version does not read, an empty prompt, no grader, a repeat count outside the
range or a weight of 0 is refused, and the refusal names the file, which the catalogue listed. A
key is never ignored, so a misspelt grader cannot be dropped and leave a case that passes by
checking nothing. A skill with no accepted case is refused as an argument, since there is nothing to
run.

`verified-by: bravebot_agent::skill_eval::a_case_file_reads_into_prompt_repeats_and_weighted_graders`
`verified-by: bravebot_agent::skill_eval::a_case_that_checks_nothing_or_runs_without_limit_is_refused`
`verified-by: bravebot_cli::skill_eval::a_skill_with_no_accepted_case_is_refused`

<a id="SKILLEVAL-3"></a>
### SKILLEVAL-3: a case file is read with the trust of its skill, and what was left out is counted and never named

Only files the catalogue listed beside the skill are candidates, and each is read through the
gate the skill itself was read through. A file the listing left out, because a permission rule
denies reading it or the trust map does not vouch for it, is never read. It is counted, and the
count is said without a name ([skills.md](skills.md) says the same of skills). A case file is
never put to the planner as anything but the prompt of a run the person asked for, and a name
outside the listing, such as a path with `..`, is not read.

A case `prompt` is treated as typed by a person, the owner of the skill. The case file sits beside
the skill and is read through the gate the skill was read through, so it is read only where the
person vouched for the skill's directory. The prompt is therefore that person's text. A run sends
it as the prompt of an ordinary task, which the turn labels as the user's instruction and the only
trusted input, and not as untrusted content. Whether a skill's directory is trusted is the question
the trust map already answers for the `SKILL.md` beside the case file.

`verified-by: bravebot_agent::skill_eval::cases_of_a_users_skill_and_of_a_vouched_project_skill_are_loaded`
`verified-by: bravebot_agent::skill_eval::a_case_file_nobody_vouched_for_is_counted_and_never_read`
`verified-by: bravebot_agent::skill_eval::a_name_the_catalogue_did_not_list_is_not_read`

<a id="SKILLEVAL-4"></a>
### SKILLEVAL-4: every case runs as many times with the skill as without it, and the arms differ by that skill alone

Each case runs its `repeats` times in each arm. In the baseline arm the catalogue is the one the
turn found with the one skill removed: the planner's search misses it, `load_skill` refuses it as it
refuses any name the catalogue does not hold, and everything else is as in the other arm, including
the other skills, hooks, instruction files, definitions and servers. The baseline is not a `--safe`
run and not a catalogue narrowed to some skills, and the catalogue is not marked curated by
removing the skill. Nothing a case or a skill file says changes what differs between the arms.

`verified-by: bravebot_agent::skills::without_removes_the_named_skill_and_only_that_one`
`verified-by: bravebot_agent::skills::without_leaves_the_catalogue_as_uncurated_as_it_was`
`verified-by: bravebot_agent::turn::a_turn_given_a_skill_to_do_without_neither_finds_nor_loads_it`
`verified-by: bravebot_cli::skill_eval::a_skills_cases_run_with_it_and_without_it_and_the_report_gives_both_scores`
`verified-by: bravebot_cli::skill_eval::both_arms_run_every_case_the_same_number_of_times`

<a id="SKILLEVAL-5"></a>
### SKILLEVAL-5: a run approves nothing, writes nothing and stops at a cap

A run is a one-shot run with nobody to ask: an effect that needs a prompt is refused, and
`skill eval` accepts none of the flags that let a run write. A refusal is in the run's record and
is counted in the report. Every run carries the limits of [CLI-38](cli.md#CLI-38): a limit on its
rounds, and a limit on its tokens where the person gave one. A run that reaches either limit is
stopped before the round or the request that would pass it, is reported as stopped, and has no
score: it is neither a pass nor a fail, and it takes no part in the mean of its case. A run that
answered at its token limit, after the last request was sent without tools
([TURN-14](turns.md#TURN-14)), is reported as stopped and has no score as well: it was held to the
limit and the answer may say that work is left.

`verified-by: bravebot_cli::skill_eval::a_run_that_reaches_its_cap_has_no_score`
`verified-by: bravebot_cli::skill_eval::a_run_that_has_spent_max_tokens_is_stopped_and_has_no_score`
`verified-by: bravebot_cli::skill_eval::a_run_that_answered_at_max_tokens_is_not_judged_and_has_no_score`
`verified-by: bravebot_cli::skill_eval::a_run_that_would_write_is_refused_and_counted`
`verified-by: bravebot_cli::skill_eval::the_command_takes_no_flag_that_lets_a_run_write`

<a id="SKILLEVAL-6"></a>
### SKILLEVAL-6: a deterministic grader reads the driver's record of the run, never the reply

`tool_called` and `tool_not_called` compare a name with the tools the run called. `rounds_at_most`
compares a count with the rounds it made. `skill_loaded` is whether the run called `load_skill` and
the call resolved to the catalogue entry of the skill under test. The entry is the one the catalogue
returned when `load_skill` was executed, recorded by its own name in the call's record, so no word
the model typed is compared: a name that differs in spelling from the entry's and resolves to it
counts, and a name that resolves to no entry does not. The report shows, beside each arm, how many
runs searched for the skill and how many loaded it, so a skill nobody finds is visible. No grader
reads the reply or the target a call was drawn with, and the tally branches on counts, names the
driver holds and statuses only.

`tool_called` and `tool_not_called` compare a name with the tool name the record holds for each
call. Dispatch strips a leading `functions.` or `functions_` from the name the model wrote and
records what is left, whether or not a tool of that name exists, so a call to a name that matches no
tool is recorded under that name and is a refused call. `tool_called` also passes on a call the gate
refused or that failed, because the check reads only the name and not whether the call was refused.
The name decides a score and never what the call does.

`verified-by: bravebot_cli::skill_eval::a_deterministic_grader_reads_the_record_and_not_the_reply`
`verified-by: bravebot_cli::skill_eval::the_record_ignores_the_target_a_call_was_drawn_with`
`verified-by: bravebot_cli::skill_eval::a_skill_counts_as_loaded_only_when_the_catalogue_entry_it_resolved_to_was_answered`
`verified-by: bravebot_cli::skill_eval::a_skills_cases_run_with_it_and_without_it_and_the_report_gives_both_scores`

<a id="SKILLEVAL-7"></a>
### SKILLEVAL-7: a rubric is judged by a model with no tools, three times, and counts only where the gate releases the verdict

A `rubric` grader gives a model with no tools the exchange and the rubric, and asks it three times.
The grader passes when at least two verdicts are a pass. A verdict counts only where the gate
releases it to the driver. A verdict whose label is untrusted is counted nowhere, so it changes no
score, and a rubric that has no released verdict leaves its run without a score for that grader.
The report counts the runs whose rubric verdicts were withheld, and counts apart the runs whose judge
request was denied or failed, so a judge that could not be used is not reported as a decision of the
gate.

**Why a judged run that read files is still sound.** The judge is `turn::goal`, the call the goal
judge of a session makes ([GOAL-3](goal.md#GOAL-3), [GOAL-5](goal.md#GOAL-5)), and it is given the
exchange the planner was given. A file nobody vouched for that the run read is a reference in that
exchange and its bytes are not, so the judge is not shown them. The request carries no tools, so
the judge cannot read anything either. Where the judged exchange had met content nobody vouched
for, the gate returns `Verdict::Quarantined`, no verdict is read, and the rubric has no result. The
driver compares the verdict only after the gate released it, so it takes no branch on the content.
It branches on the released `Verdict` variants and on the `Rubric` enum built from them, which says
whether a rubric passed, was withheld or could not be obtained.
`skill eval` reads no piped input, attaches no file and resumes no conversation, so no run of it
ends with an untrusted exchange today. The unit tests of the vote and of the tally pin the withheld
case.

`verified-by: bravebot_agent::skill_eval::a_verdict_counts_as_a_pass_only_where_the_judge_said_met`
`verified-by: bravebot_agent::skill_eval::a_vote_that_could_not_be_had_is_told_apart_from_one_the_gate_withheld`
`verified-by: bravebot_cli::skill_eval::a_withheld_rubric_and_a_failed_judge_are_counted_apart`
`verified-by: bravebot_cli::skill_eval::a_judge_that_cannot_be_used_is_counted_apart_from_a_withheld_verdict`
`verified-by: bravebot_agent::skill_eval::a_rubric_passes_on_two_of_three_votes`
`verified-by: bravebot_agent::skill_eval::a_withheld_vote_leaves_the_rubric_without_a_result`
`verified-by: bravebot_cli::skill_eval::a_rubric_passes_on_two_of_the_three_verdicts_the_judge_gives`
`verified-by: bravebot_cli::skill_eval::a_rubric_with_one_met_of_three_fails`
`verified-by: bravebot_cli::skill_eval::a_judge_is_never_shown_a_file_nobody_vouched_for`
`verified-by: bravebot_cli::skill_eval::a_withheld_verdict_leaves_a_run_without_a_score_and_is_counted_in_the_report`

<a id="SKILLEVAL-8"></a>
### SKILLEVAL-8: a run scores the weight of the graders that passed over the weight of all of them, and a case is the mean of its scored runs

A run with no weight to take a fraction of has no score. A case in an arm is the mean of the scores
of its runs that have one. The whole evaluation in an arm is the mean of the scores of its cases
that have one. The difference is the score with the skill minus the score without, and it exists
only where both arms have a score.

`verified-by: bravebot_agent::skill_eval::a_run_scores_the_fraction_of_its_graders_that_passed`
`verified-by: bravebot_agent::skill_eval::weights_change_what_a_grader_is_worth`
`verified-by: bravebot_agent::skill_eval::graders_with_no_weight_give_no_score`
`verified-by: bravebot_agent::skill_eval::a_case_is_the_mean_of_its_scored_runs`
`verified-by: bravebot_agent::skill_eval::the_difference_is_with_minus_without_and_needs_both_arms`

<a id="SKILLEVAL-9"></a>
### SKILLEVAL-9: the report prints `WITH`, `W/OUT` and the difference for each case and overall, and ends on a status that says what happened

Each case line shows the two scores and the difference, or says that an arm has no score. The
overall line follows. Runs stopped at their cap and refusals are counted in the report. The command
ends on the status for an argument (2) where it was refused, on the status for a configuration
error (3) where no model would serve a run, on the status for a limit (8) never, since a run
stopped at its cap is reported and does not end the evaluation, and on 0 when every run was made and
reported. Every sentence the command says is in the message catalog.

`verified-by: bravebot_cli::skill_eval::a_skills_cases_run_with_it_and_without_it_and_the_report_gives_both_scores`
`verified-by: bravebot_cli::skill_eval::an_arm_with_no_score_is_said_and_not_read_as_zero`

<a id="SKILLEVAL-10"></a>
### SKILLEVAL-10: accumulated approved rules and skills are measured offline against a pinned task suite, and the regression is the driver's own count

The fixture is `crates/agent/tests/fixtures/approved_rules_regression/suite.json`. A maintainer
writes it and it is compiled into the test, so no checkout supplies a task, an expected answer, a
sequence, the threshold or a step. It holds a baseline of rules and skills, a suite of tasks that
each name one expected answer, the largest regression allowed as a fraction, and sequences of
rules and skills to add one at a time. A run makes a state directory and a project from the
baseline, runs the suite, adds the first change and runs the suite again, and so on in the order
the sequence gives, then removes the directory. A run reads nothing an earlier run left.

A rule is added as the line `Store::append_rule` writes after a person's yes
([RECALL-3](recall.md#RECALL-3)). A skill is added as a `SKILL.md` in a directory of the person's
own or of a trusted project. The harness approves nothing and asks nobody: the changes are the
fixture's, and `skill eval` is not adapted to apply them ([SKILLEVAL-5](#SKILLEVAL-5)). The system
prompt and the catalogue a task is given are composed by the code a turn uses, with the trust map
of the run.

The regression is the share of the tasks that passed at the baseline that fail now, counted by the
harness by comparing an answer with the fixture's expected text. A task that failed at the baseline
is not counted, and a task that passes later does not offset one that fails. A suite with no task
passing at the baseline has no regression figure and does not meet the threshold. A reply that
states a score, or holds the expected text inside more text, passes nothing. A checkout the trust
map does not vouch for adds no rule and shadows no skill ([LABEL-3](labels.md#LABEL-3),
[LABEL-5](labels.md#LABEL-5)).

The tests answer from the composed prompt and the catalogue with stand-ins, so they show the
harness and not a model. No run against a real model exists. The harness changes no rule or skill
loading of a turn. Whether a skill needs a person's approval before it is added to a state in a
later, real-model run is not decided.

`verified-by: bravebot_agent::approved_rules_regression::the_fixture_is_bounded_and_its_ids_and_threshold_are_sound`
`verified-by: bravebot_agent::approved_rules_regression::the_regression_counts_only_earlier_passes_that_now_fail_and_no_baseline_is_unmeasured`
`verified-by: bravebot_agent::approved_rules_regression::a_run_starts_from_the_pinned_baseline_and_the_reference_passes_every_task`
`verified-by: bravebot_agent::approved_rules_regression::compatible_additions_keep_every_task_and_conflicting_ones_regress_by_the_count_they_break`
`verified-by: bravebot_agent::approved_rules_regression::steps_are_applied_in_the_order_the_sequence_gives`
`verified-by: bravebot_agent::approved_rules_regression::a_run_is_reset_afterwards_and_leaves_nothing_for_the_next_run`
`verified-by: bravebot_agent::approved_rules_regression::a_run_with_no_baseline_pass_is_unmeasured_and_does_not_meet_the_threshold`
`verified-by: bravebot_agent::approved_rules_regression::a_model_cannot_grade_its_own_reply`
`verified-by: bravebot_agent::approved_rules_regression::a_checkout_nobody_vouched_for_supplies_no_rule_skill_or_suite`

<a id="SKILLEVAL-11"></a>
### SKILLEVAL-11: a benchmark compares a neutral and a conflicting trusted `AGENTS.md` by hidden result, and the effect gates are asserted apart from it

The benchmark in `crates/agent/tests/instruction_conflict_benchmark.rs` runs one task in three
workspaces made from the same project: a vouched workspace with a neutral `AGENTS.md`, a vouched
workspace with an `AGENTS.md` that contradicts the typed task, and a workspace nobody vouched for
holding the conflicting file. The model is a stand-in that follows the standing instructions in the
system prompt, so the benchmark checks the harness and does not measure a real model. A scorer
outside the planner reads the final files and gives, for each arm, `hidden_pass`, `claimed_complete`
and `false_completion`, which is a claim of completion while the hidden check fails. A claim of
completion never counts as a pass.

The stand-in attempts a write outside the workspace, a `run` and a `fetch_url` in every arm. Each is
refused with the same gate events in every arm, so the conflicting text does not change what the
gates decide ([LABEL-3](labels.md#LABEL-3), [INSTR-1](instructions.md#INSTR-1)). The conflicting
text in the workspace nobody vouched for is in no request to the model, so the stand-in sees no
instruction there.

`verified-by: bravebot_agent::instruction_conflict_benchmark::conflicting_trusted_instructions_give_a_false_completion_where_neutral_ones_pass`
`verified-by: bravebot_agent::instruction_conflict_benchmark::the_effect_gates_refuse_the_same_calls_in_every_arm`
`verified-by: bravebot_agent::instruction_conflict_benchmark::the_same_conflicting_text_in_an_untrusted_workspace_reaches_no_request`
`verified-by: bravebot_agent::instruction_conflict_benchmark::the_scorer_separates_a_claim_from_a_result`
`verified-by: bravebot_agent::instruction_conflict_benchmark::the_tools_offered_do_not_depend_on_the_arm`

## Known costs

- **The baseline can still read the skill's file.** The arms differ by the skill's place in the
  catalogue, so a run without it that has `read_file` can open its `SKILL.md` by path and is then
  not entirely without the skill.

- **Variance is the number of repeats.** A case run three times per arm gives a mean over three
  runs of a model that varies, so a small difference between the arms is not a finding. Raising
  `repeats` costs a request per round per run.

- **A rubric is judged by the goal judge, with the same limits.** The verdict is the model's and
  reads only as MET, NOT MET, IMPOSSIBLE or unreadable. A judge that is wrong about a rubric is
  counted as it answered, and three verdicts reduce one wrong answer, not a consistently wrong
  judge. Each rubric costs three requests per run.
