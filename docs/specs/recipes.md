---
id: RECIPE
title: Recipes
status: normative
governs:
  - crates/agent/src/recipe.rs
  - crates/agent/src/manifest.rs
  - crates/agent/src/workspace/resolve.rs
  - crates/cli/src/invocation.rs
  - crates/cli/src/main.rs
guards:
  - symbol: Policy::label_user_configuration
  - symbol: Policy::read_trusted_content
documented-by: docs/website/docs/using/recipes.md
---

## Scope

A recipe is a plan the person wrote and saved, run as a manifest run ([manifest.md](manifest.md))
whose plan comes from the file in place of a planner. Only the source of the plan differs. Every
manifest clause about checking, approving and executing a plan applies to it.

A recipe is a list of steps, some of them grouped into `parallel` and `repeat` blocks. It is run by
`bravebot --recipe` or by `/workflow run` in the terminal client. There is no `watch` block.

## Clauses

<a id="RECIPE-1"></a>
### RECIPE-1: without a state directory there are no recipes

A run that keeps no state directory loads no recipe, and nothing else is searched in its place.

`verified-by: bravebot_agent::manifest::a_run_with_no_state_directory_loads_nothing`

<a id="RECIPE-2"></a>
### RECIPE-2: the file tools cannot reach the recipes directory

A recipe named `<name>` is `recipes/<name>.json` under the state directory in force. The file tools
refuse to read or write anything under `recipes`, as they do the rules and facts beside it, so a
model cannot write or change a recipe through them. What a command may write is governed by the
sandbox and the run approval, not by this clause.

`verified-by: bravebot_agent::workspace::the_file_tools_refuse_the_recipes_directory`

<a id="RECIPE-3"></a>
### RECIPE-3: only the person's own file is a recipe

A checkout has no recipes: `.bravebot/recipes` in a working directory is not looked at. A recipe
reached through the workspace is not run, whether the file or its directory is a link into the
workspace or the workspace holds the state directory, as a session opened on the home directory
does. A recipe that passes is labelled as the person's own configuration, trusted and public.

`verified-by: bravebot_agent::manifest::a_recipe_in_a_checkout_is_not_found`
`verified-by: bravebot_agent::manifest::a_recipe_reached_through_the_workspace_is_not_run`

<a id="RECIPE-4"></a>
### RECIPE-4: the file holds these keys and no others

A recipe is JSON: an optional `description`, `inputs` mapping a name to `type` (`string` or `file`)
and an optional `description`, and `steps`. An entry of `steps` is a step, with a `capability` and
`args` as a planner writes them, or a `parallel` block ([RECIPE-10](#RECIPE-10)) or a `repeat`
block ([RECIPE-12](#RECIPE-12)). A block holds steps and no block. An unknown key at any of these
levels is refused. A recipe holds at most 50 steps, counted through its blocks, and 256 KiB.

`verified-by: bravebot_agent::recipe::an_unknown_key_at_any_level_is_refused`
`verified-by: bravebot_agent::recipe::a_recipe_holds_at_most_fifty_steps`
`verified-by: bravebot_agent::manifest::a_recipe_that_is_too_large_or_not_a_file_is_refused`

<a id="RECIPE-5"></a>
### RECIPE-5: the inputs given are the inputs declared

A run gives every declared input and no other. A missing or undeclared input stops the run.

`verified-by: bravebot_agent::recipe::inputs_that_do_not_match_the_recipe_are_refused`

<a id="RECIPE-6"></a>
### RECIPE-6: a value fills a string and changes nothing else

`{{name}}` in a string of a step's `args` is replaced by that input's value. Values are put into the
parsed strings, never into the JSON text, in one pass, so no value adds a step, an argument or a
key, or is read as a second placeholder. A placeholder naming no input stops the run. Other braces
are text. The plan is checked after the values are in.

`verified-by: bravebot_agent::recipe::a_value_changes_one_string_and_nothing_else`
`verified-by: bravebot_agent::recipe::other_braces_are_text`
`verified-by: bravebot_agent::manifest::a_string_input_cannot_take_a_path_out_of_the_workspace`

<a id="RECIPE-7"></a>
### RECIPE-7: the name and the values come from the person

`bravebot --recipe <name> [input=value]...` names the recipe and its inputs. A name is
`[a-z0-9][a-z0-9-]*`. A word is split at its first `=`, and an input given twice is refused. The
words are the ones on the command line: input piped to `-p`, `--file`, `--session-ref`, a second
`--recipe` and a `--mode` other than `manifest` are refused.

`verified-by: bravebot_agent::recipe::a_word_is_split_at_its_first_equals_sign`
`verified-by: bravebot_agent::recipe::a_name_or_a_word_that_is_not_one_is_refused`
`verified-by: bravebot_cli::main::a_recipe_flag_makes_a_manifest_run_of_the_named_recipe`
`verified-by: bravebot_cli::main::a_recipe_line_that_says_anything_else_is_refused`
`verified-by: bravebot_cli::running::a_recipe_run_refuses_piped_input`

<a id="RECIPE-8"></a>
### RECIPE-8: a file input names a file in the workspace

The value of a `file` input is a relative path, with no `..`, to a regular file inside the workspace
once links are followed. The check opens no file and vouches for nothing.

`verified-by: bravebot_agent::recipe::a_file_input_names_a_regular_file_inside_the_workspace`

<a id="RECIPE-9"></a>
### RECIPE-9: the file's steps are the plan

No model is asked for a plan. The steps meet the checks a planner's plan does, a plan that fails one
stops the run with no second attempt, and the person approves the plan on every run. The one
exception is bypass mode (`--dangerously-skip-permissions`), which approves it unasked, as it does a
planner's ([MANIFEST-10](manifest.md#MANIFEST-10)). The approval shows the recipe's name and input
values as the task, and no planning model is reported.

`verified-by: bravebot_agent::manifest::plan_mode_refuses_a_recipe_that_writes_before_its_plan_is_put`
`verified-by: bravebot_agent::manifest::a_recipe_is_approved_and_run_with_no_planning_call`
`verified-by: bravebot_agent::manifest::a_refused_plan_runs_no_step`
`verified-by: bravebot_agent::manifest::a_recipe_that_fails_a_plan_check_runs_nothing`
`verified-by: bravebot_agent::manifest::a_recipe_that_breaks_a_connector_surface_is_refused_before_anybody_is_asked`

<a id="RECIPE-10"></a>
### RECIPE-10: what a parallel block may hold

`{"parallel": {"join": "all", "atOnce": 4, "branches": [[step, ...], ...]}}` holds 1 to 8 branches.
`join` is `all` or `allSettled` and `atOnce` is 1 to 8, 4 when left out. A branch holds only
`FILE_READ`, `FILE_LIST`, `FILE_SEARCH` and `TRANSFORM` steps, and reads only slots written before
the block or earlier in itself. A block that breaks a rule is refused before the plan is put to the
person. The plan they approve names each step's block and branch.

`verified-by: bravebot_agent::manifest::a_parallel_block_that_breaks_its_rules_is_refused_before_approval`

<a id="RECIPE-11"></a>
### RECIPE-11: how the branches run

Up to `atOnce` branches run together. Their `TRANSFORM` requests are made at the same time, and
every file read and slot write is made by the run's own thread. The gates of a `TRANSFORM` request,
the one before the processor and those on what it is sent and what it returns, run on the thread
that makes the request, on a branch of the run's policy. What that branch records is joined to the
run's record on the run's own thread, in the order the branches are listed. Under `all` no branch
starts after one has failed, those already started finish, and the run fails with no later step run.
Under `allSettled` every branch runs, and each slot a failed branch was to fill holds a fixed
sentence of the driver's saying so. A later `TRANSFORM` or `ANSWER` may read that sentence. A step
that writes or sends it is refused.

`verified-by: bravebot_agent::manifest::the_branches_of_a_parallel_block_ask_at_the_same_time`
`verified-by: bravebot_agent::manifest::a_parallel_block_starts_no_more_branches_than_at_once`
`verified-by: bravebot_agent::manifest::a_failed_branch_stops_a_parallel_block_that_joins_all`
`verified-by: bravebot_agent::manifest::no_branch_starts_after_one_has_failed_in_a_block_that_joins_all`
`verified-by: bravebot_agent::manifest::a_failed_branch_leaves_its_siblings_running_under_all_settled`
`verified-by: bravebot_agent::manifest::a_branch_whose_processor_fails_is_marked_under_all_settled`
`verified-by: bravebot_agent::manifest::what_the_branches_of_a_parallel_block_record_is_in_the_trail_in_branch_order`
`verified-by: bravebot_agent::manifest::a_stop_while_parallel_branches_are_asking_ends_the_run_as_cancelled`

<a id="RECIPE-12"></a>
### RECIPE-12: what a repeat block holds

`{"repeat": {"max": 5, "until": {"fileExists": "done"}, "steps": [...]}}` runs its steps again,
`max` being 1 to 10 passes. It holds only `FILE_READ`, `FILE_LIST`, `FILE_SEARCH`, `TRANSFORM` and
`FILE_WRITE` steps. Each pass writes the block's slots again, and each write is checked and asked
about as any planned write is. With no `until` the steps run `max` times.

`verified-by: bravebot_agent::manifest::a_repeat_with_no_condition_runs_max_passes`
`verified-by: bravebot_agent::manifest::a_repeat_reads_again_before_an_action_that_takes_the_read`
`verified-by: bravebot_agent::manifest::a_repeat_that_breaks_its_rules_is_refused_before_approval`

<a id="RECIPE-13"></a>
### RECIPE-13: a repeat stops on a file and on nothing else

`until` is `fileExists` with a path inside the workspace, fixed with the plan's other routing before
anything runs. After each pass the driver asks whether that path names a regular file, opening none,
and stops the passes if it does. No step's output, reply or error stops them. A block whose file is
still missing after `max` passes fails the run. A path a `deny` rule about reading covers, or one a
link takes out of the workspace, fails the run.

**Why.** A condition read from a step's output would be the driver branching on untrusted content.

`verified-by: bravebot_agent::manifest::a_repeat_stops_once_its_file_exists`
`verified-by: bravebot_agent::manifest::a_repeat_whose_file_never_appears_fails_after_max_passes`
`verified-by: bravebot_agent::manifest::a_repeat_waiting_for_a_denied_file_fails`
`verified-by: bravebot_agent::manifest::a_repeat_waits_for_the_file_an_input_names`
`verified-by: bravebot_agent::workspace::a_repeat_condition_answers_for_no_denied_or_outside_path`
`verified-by: bravebot_agent::workspace::a_repeat_condition_answers_for_no_landing_that_is_not_text`

<a id="RECIPE-14"></a>
### RECIPE-14: `/workflow run` asks for the inputs its line leaves out

`/workflow run <name> [name=value ...]` in the terminal client runs a recipe as a manifest run of
the session. Its words are split on spaces. A value that starts with a double quote runs to the
closing quote and may hold spaces, with `\"` and `\\` standing for a quote and a backslash. A quote
that does not close, or has text straight after it, refuses the line. For each declared input the line gave no value, the
person is asked before the plan is made, and what they type is that input's value. A question left
unanswered leaves the input missing, and the run stops with nothing run. The line is refused with a
picture or file on it, and in the bots layout. `--recipe` asks for nothing and refuses a missing
input.

A `/workflow` line that names no recipe to run, and a run of a name no recipe has, `--recipe`
included, name the stored recipes: each `recipes/<name>.json` file whose name
[RECIPE-7](#RECIPE-7) allows, sorted. One reached through the workspace ([RECIPE-3](#RECIPE-3)) is
left out, and no file is opened.

`verified-by: bravebot_agent::manifest::a_recipe_run_from_a_session_asks_for_the_inputs_it_was_not_given`
`verified-by: bravebot_agent::manifest::a_stop_while_an_input_is_asked_for_ends_the_run_before_the_plan_is_put`
`verified-by: bravebot_tui::app::actions::a_workflow_line_builds_a_run_that_asks_for_what_it_left_out`
`verified-by: bravebot_tui::app::actions::a_workflow_line_that_is_not_a_run_is_refused`
`verified-by: bravebot_agent::recipe::a_quoted_value_on_a_line_holds_spaces`
`verified-by: bravebot_tui::app::tests::pasting::a_workflow_line_is_carried_out_and_not_sent`
`verified-by: bravebot_tui::app::tests::pasting::a_picture_pasted_onto_a_workflow_line_is_refused`
`verified-by: bravebot_tui::app::tests::dropping::a_file_dropped_onto_a_workflow_line_is_refused`
`verified-by: bravebot_agent::recipe::the_stored_recipes_are_the_named_json_files_in_order`
`verified-by: bravebot_agent::recipe::a_recipe_reached_through_the_workspace_is_not_listed`
`verified-by: bravebot_agent::recipe::a_recipe_that_is_not_found_names_the_stored_ones`
`verified-by: bravebot_tui::app::actions::a_workflow_line_that_is_not_a_run_names_the_stored_recipes`
