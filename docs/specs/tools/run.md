---
id: RUN
title: run
status: normative
governs:
  - crates/agent/src/exec.rs
  - crates/agent/src/remembered.rs
  - crates/config/build.rs
  - crates/config/src/scrub.rs
  - crates/core/src/command.rs
  - crates/core/src/programs.rs
  - crates/core/src/policy.rs
  - crates/core/src/remembered.rs
  - crates/tui/src/confirm.rs
  - crates/tui/src/confirm/run.rs
guards:
  - symbol: Policy::read_output
  - symbol: Policy::remember_command
  - symbol: TrustedPrograms::trust
reads_a_step_without_keying:
  - crates/core/src/policy.rs::plan_words
  - crates/core/src/policy.rs::read_proven
  - crates/agent/src/confine.rs::scope_of
  - crates/agent/src/confine.rs::holds
  - crates/agent/src/confine.rs::hands_over_a_file_the_plan_could_write
  - crates/agent/src/confine.rs::identified
documented-by:
  - docs/website/docs/reference/tools.md
  - docs/website/docs/reference/run-tool.md
  - docs/website/docs/security/permissions.md
  - docs/website/docs/security/permission-modes.md
  - docs/website/docs/security/permission-rules.md
  - docs/website/docs/security/sandbox.md
---

## Scope

`run`, its labels, and the two ways a person can change them. Shell mode is [shell-mode.md](../shell-mode.md) and is not an
instance of this: it is not a tool and the planner cannot reach it. What a program may reach once it
is running is [../sandboxing.md](../sandboxing.md)'s.

## Why a program is admissible when a shell is not

A shell string is destination and payload at once, so there is nothing in it a person could
approve on its own, and a parser that tried to work out what it means would be racing a shell it
does not control. An argument list has no such problem. This is the distinction to hold onto: it
is not that command execution turned out to be acceptable after all, it is that the exclusion was
about shell strings and an argv vector is not one.

## Clauses

<a id="RUN-1"></a>
### RUN-1: `run` takes one command line, and the execution path takes argv

```
run { command: "git log --oneline -50 | sed -n 1,10p" }
```

The line is compiled into an ordered plan of stages, each a resolved binary and a literal argument
vector, and the plan is what executes. `; rm -rf /` inside quotes is one argument and stays one,
because the only thing that ever split the line was the compiler and it already ran. What the
grammar accepts, what it refuses, and why a compiled plan is not an interpreted string are
[command-line.md](command-line.md).

**The planner's execution path stays argv-only** and must never build a command line. It and shell
mode are separate modules, so a change to one cannot quietly become a shell for the other.

`verified-by: bravebot_agent::exec::a_metacharacter_in_an_argument_stays_one_argument`
`verified-by: bravebot_agent::exec::a_redirection_in_an_argument_writes_no_file`
`verified-by: bravebot_agent::exec::stages_are_chained_so_one_feeds_the_next`
`verified-by: bravebot_agent::exec::a_single_stage_returns_what_it_printed`
`verified-by: bravebot_core::policy::a_line_with_no_steps_is_refused`

<a id="RUN-2"></a>
### RUN-2: the plan is routing and must be endorsed by a person

Programs, arguments, the directory a plan runs in, and the files it writes must be `(T,pub)`.
Untrusted text never becomes one. The endorsement is bound to that exact plan, so it cannot be reused for a different one: not
for the same steps joined differently, not for the same steps writing somewhere else, and not for
the same steps in another directory.

**A program is started by the path its name was found by.** That path is the name made absolute
against the plan's directory, without following links. Some programs read the path they were started
by, so `venv/bin/python` started by the interpreter it links to does not find its venv. On Windows
the path is the file itself, since a virtual environment's `python.exe` there is a copy of the
interpreter. The prompt shows the path and the file it leads to, and an entry records both
([RUN-8](#RUN-8)). A job's line as the person watching sees it, a remembered line and the execution plan the
desktop app shows name the program the same way: the path, then the file it leads to. A result, the
account of a job that ended and the sentence for a job that did not start name it by the path alone:
the planner typed that path, and the file a link leads to is a name whoever wrote the tree chose,
which a sentence the driver writes to the planner never spells ([TOOL-4](tool-surface.md#TOOL-4),
[CMDLINE-4](command-line.md#CMDLINE-4)). A `cargo` that rustup serves
is named with both, and not as `rustup`. A program started by its own file is named by that file
alone. Just before each pipeline starts, each of its steps' paths is resolved again. If one no longer
leads to the approved file, the pipeline is refused before any of its steps starts or any file it
writes is opened.

**An accepted gap.** A link repointed between that check and a step's spawn runs whatever it then
points to. Starting by the resolved file closes the gap and breaks every venv, and refusing to start
through a link refuses every venv too. The gap lasts from the check to the last step's spawn, and the
steps before that one are running during part of it. Only a link the approval named can be changed
in it.

`verified-by: bravebot_core::policy::a_plan_without_an_endorsement_is_refused`
`verified-by: bravebot_core::policy::an_endorsement_does_not_authorise_a_plan_that_writes_elsewhere`
`verified-by: bravebot_agent::run_approval::a_two_stage_line_is_asked_as_compiled_runs_as_asked_and_prints_untrusted_private`
`verified-by: bravebot_agent::run_approval::a_yes_to_one_plan_is_not_a_yes_to_a_line_that_differs_in_one_part`
`verified-by: bravebot_agent::run_approval::a_yes_to_a_line_is_not_a_yes_to_the_same_line_in_another_directory`
`verified-by: bravebot_agent::run_approval::a_yes_to_a_line_is_not_a_yes_to_the_same_words_resolving_to_another_file`
`verified-by: bravebot_agent::exec::a_stage_runs_the_binary_it_was_resolved_to`
`verified-by: bravebot_agent::exec::a_pipeline_with_missing_resolutions_does_not_run`
`verified-by: bravebot_agent::exec::a_program_named_through_a_link_is_started_by_the_link`
`verified-by: bravebot_agent::exec::a_link_pointed_elsewhere_after_approval_is_refused`
`verified-by: bravebot_agent::exec::a_background_link_pointed_elsewhere_after_approval_is_refused`
`verified-by: bravebot_agent::programs::a_link_is_started_by_its_own_path`
`verified-by: bravebot_core::command::two_spellings_of_one_binary_encode_apart`
`verified-by: bravebot_core::command::an_argument_holding_an_arrow_is_quoted`
`verified-by: bravebot_core::command::an_argument_holding_an_invisible_character_is_spelled`
`verified-by: bravebot_tui::confirm::run::a_run_prompt_draws_names_that_differ_in_an_invisible_character_apart`
`verified-by: bravebot_core::command::a_plan_shows_a_program_started_through_a_link_as_the_link_and_its_file`
`verified-by: bravebot_core::command::arguments_that_spell_a_link_draw_apart_from_the_link_in_a_plan`
`verified-by: bravebot_core::remembered::a_line_started_through_a_link_is_read_back_as_the_plan_draws_it`
`verified-by: bravebot_core::command::what_the_planner_is_told_names_a_program_by_its_link_alone`
`verified-by: bravebot_agent::turn::a_result_names_a_program_started_through_a_link_by_the_link_alone`
`verified-by: bravebot_agent::turn::a_job_that_ended_is_told_to_the_planner_by_the_link_alone`
`verified-by: bravebot_agent::turn::a_job_that_did_not_start_is_told_to_the_planner_by_the_link_alone`
`verified-by: bravebot_agent::turn::a_job_names_a_program_started_through_a_link_by_the_link_and_its_file`
`verified-by: bravebot_ui_bridge::wire::a_stage_started_through_a_link_sends_the_link`
`verified-by: bravebot_tui::confirm::run::a_run_prompt_shows_the_link_a_program_is_started_by`
`verified-by: bravebot_cli::plain::a_run_started_through_a_link_is_asked_about_with_the_link`

<a id="RUN-3"></a>
### RUN-3: stdin is content and may be untrusted

The planner names a quarantined reference and the policy layer supplies the bytes, so `sed` and `awk`
work on a file nobody vouched for without the planner or the driver ever reading it. A stage that
reads stdin and was given none receives nothing, never the terminal.

`stdin_ref` is the field, and it names a reference rather than a path: the planner may not have the
filename, and the name it does have is one the driver minted. The reference is resolved before
anybody is asked, because its label is what decides whether there is a prompt at all, and the bytes
stay wrapped until the endorsement is consumed. They go to the step at the head of the line and no
other: fed once, so `cat && cat` is the second `cat` reading what the line gives it.

**One source per descriptor.** A call may name `stdin_ref` or write a `<` redirection and not both;
the two are the routes [RUN-4](#RUN-4) names to one place, and whichever lost would have been
dropped into a run that looked like it had worked. The refusal is made twice, where the call is read
and again where the bytes would be written. `background: true` is refused with it for the same
reason: nothing is waited for there and nothing is fed either.

**A line fed a reference is asked about every time.** A vouched entry and a remembered line hold a
program and its arguments, and the reference is in neither, so `sh -s` fed one fetched page is the
same entry as `sh -s` fed another. Whatever label the reference carries, public or private, trusted
or not, a line given a `stdin_ref` is put to a person unless a rule they wrote decides it or the
audited table proves it writes nothing and reads only vouched paths, which meets the reference's
integrity into its label first. `a` and `r` are not offered at that prompt ([RUN-6](#RUN-6)).

**Why.** This is the point of the split: both trusted and untrusted data reach real tools, and
only the routing part has to be trustworthy.

`verified-by: bravebot_agent::exec::a_stage_that_reads_stdin_is_given_nothing_rather_than_the_terminal`
`verified-by: bravebot_agent::exec::bytes_supplied_for_standard_input_reach_the_first_stage`
`verified-by: bravebot_agent::exec::bytes_supplied_for_standard_input_reach_one_stage_and_no_other`
`verified-by: bravebot_agent::exec::more_bytes_than_a_pipe_holds_are_fed_without_deadlocking`
`verified-by: bravebot_agent::exec::a_program_that_reads_none_of_what_it_was_fed_is_not_a_failed_run`
`verified-by: bravebot_agent::exec::a_line_naming_a_file_for_standard_input_cannot_also_be_fed_bytes`
`verified-by: bravebot_agent::turn::a_quarantined_reference_is_fed_to_a_program_the_planner_may_not_read`
`verified-by: bravebot_agent::turn::a_private_reference_fed_to_a_vouched_line_is_still_put_to_a_person`
`verified-by: bravebot_agent::turn::a_vouched_line_is_asked_again_for_each_page_it_is_fed`
`verified-by: bravebot_core::policy::a_vouched_line_fed_a_reference_is_asked_about_anyway`
`verified-by: bravebot_agent::turn::a_background_line_cannot_be_fed_a_reference`
`verified-by: bravebot_agent::run_approval::a_reference_fed_to_the_first_stage_asks_offers_no_standing_answer_and_taints_the_output`
`verified-by: bravebot_agent::turn::a_line_naming_a_file_for_standard_input_cannot_also_name_a_reference`
`verified-by: bravebot_tui::confirm::run::a_run_prompt_names_the_reference_it_would_be_fed`
`verified-by: bravebot_approval::lib::a_run_names_the_reference_it_is_fed_after_what_it_writes_and_only_where_there_is_one`
`verified-by: bravebot_cli::plain::a_run_fed_a_reference_is_asked_about_with_the_reference_named`
`verified-by: bravebot_ui_bridge::acp::the_editor_is_told_the_reference_a_run_is_fed`

<a id="RUN-4"></a>
### RUN-4: output is untrusted and private by default, and nothing inferred changes that

| | Label | Gate |
|---|---|---|
| Program and arguments | `(T,pub)` | a person approves the exact argv |
| Standard input | may be untrusted | a person approves when it is private, and whenever it is a reference |
| Standard output and error | `(U,priv)` | quarantined |
| …for a command a person vouched for | `(T,priv)` | RUN-7 |
| …for a plan that proves what it read | the meet over its read set, private | [command-line.md](command-line.md) |

A program may print bytes an earlier stage read out of a file an attacker wrote, so `(U,priv)` is
the only label that holds without knowing what ran. Nothing a caller, a stage, or the planner can
declare changes it. Two things can establish a better first label, and neither is a declaration: a
person, in one of the two ways below, which is an assertion they take responsibility for, and a
proof about one program's option surface, checked by hand against that program's full option list
and covering the exact arguments given.

Standard input reaches the second row by two routes, and the row governs both. The policy layer
may supply the bytes of a quarantined reference, which arrive with that reference's label, and a
`<` redirection names a file the run opens itself. A file's bytes are the user's own data whatever
the trust map says about the path, so the second route is always private and always meets the gate.

**Both roads to a trusted label are met with what was fed in.** A program prints what it was
given, so a vouched-for `sed` over a fetched page prints the page: neither an assertion about a
program nor a proof about its option surface reaches `(T,priv)` for a line whose standard input
came from a reference nobody vouched for. Reading it the other way would make a vouch for one
filter a way of laundering any quarantined document into the planner's context, which is the
guarantee this repository exists for. The endorsement is bound to it too, so an answer given for a
line fed one thing is not redeemable for the same steps fed another.

A vouch is not redeemable for them either. An entry names the program, its arguments and the tree,
so it would cover the same steps fed any reference, including a public one a stranger wrote: the
row's gate is therefore met by a reference as well as by private input, and a line fed one is asked
about whatever is vouched for ([RUN-3](#RUN-3)).

`verified-by: bravebot_core::command::a_file_redirected_into_a_program_is_private_input`
`verified-by: bravebot_core::command::a_redirection_on_a_later_step_is_private_input`
`verified-by: bravebot_core::command::a_plan_that_feeds_a_program_nothing_releases_nothing`
`verified-by: bravebot_core::policy::output_of_a_line_nobody_vouched_for_is_untrusted_and_private`
`verified-by: bravebot_core::policy::output_of_a_line_whose_every_step_was_vouched_for_is_trusted_and_still_private`
`verified-by: bravebot_core::policy::one_unvouched_step_makes_the_whole_lines_output_untrusted`
`verified-by: bravebot_core::policy::a_vouched_line_fed_content_nobody_vouched_for_prints_untrusted_output`
`verified-by: bravebot_core::policy::a_vouched_line_fed_content_the_user_vouched_for_still_prints_trusted_output`
`verified-by: bravebot_core::policy::a_reference_fed_to_a_vouched_line_is_put_to_a_person`
`verified-by: bravebot_core::policy::a_vouched_line_fed_a_reference_is_asked_about_anyway`
`verified-by: bravebot_core::policy::an_endorsement_does_not_authorise_the_same_plan_fed_something_else`
`verified-by: bravebot_core::command::a_plan_fed_a_reference_encodes_apart_from_the_same_plan_fed_nothing`
`verified-by: bravebot_agent::run_approval::a_two_stage_line_is_asked_as_compiled_runs_as_asked_and_prints_untrusted_private`
`verified-by: bravebot_agent::run_approval::stages_vouched_one_line_at_a_time_run_recombined_and_an_unvouched_stage_asks_and_quarantines`
`verified-by: bravebot_agent::run_approval::an_allow_rule_and_a_remembered_line_stop_the_question_and_leave_the_output_untrusted`
`verified-by: bravebot_agent::run_approval::a_reference_fed_to_the_first_stage_asks_offers_no_standing_answer_and_taints_the_output`

A line a stage of which is lent a credential scope a person kept at an earlier prompt
([SANDBOX-27](../sandboxing.md#SANDBOX-27)) is asked about whatever is vouched for, and what it prints
has the first label, `(U,priv)`, as the output of a line that asked for the scope has
([SANDBOX-26](../sandboxing.md#SANDBOX-26)). The scope is read from the person's own record of reach and
the compiled plan, never from what a program printed.

`verified-by: bravebot_agent::turn::a_kept_credential_scope_asks_about_a_later_vouched_line_and_quarantines_its_output`

A file-dependent output label must also account for overlapping effects. If shared file state
changes between the run gate and output capture, apart from the command's own guarded effect
entries, that output is untrusted. This includes background output when polled. This conservative
check can quarantine output after an unrelated file decision; it never broadens command approval.

`verified-by: bravebot_agent::turn::foreground_redirection_quarantines_live_reads_and_all_endings`
`verified-by: bravebot_agent::tools::tests::job_looks::an_ended_job_revalidates_its_file_proof_before_releasing_output`

<a id="RUN-5"></a>
### RUN-5: every run asks, unless every stage was vouched for, remembered, ruled on, proven, or held in a directory the person trusted

There is no *declared* read-only category. `foo --bar` might write to disk and nothing here can
tell, and a stage declaring itself harmless only helps if the declaration is honest. Five things
may answer the question, and nothing else: a person having answered it before, in this session, for
this exact command; that person having asked at a prompt for their answer to one exact command line
to last past the session, which [RUN-19](#RUN-19) specifies; a rule the person
wrote down in advance, which
[permissions.md](../permissions.md) governs and which stops the asking without raising any label;
and the audited table in [command-line.md](command-line.md) establishing that these exact arguments
write nothing and read only paths the user vouched for; and, last, the person's trust of the
directory the line starts in, for a line the sandbox holds, below. Never a property of the argv this
system worked out for itself, never a declaration by a stage, never anything derived from what a
program printed.

**The person's trust of the directory.** A yes to the startup question ([TRUST-7](../trust-map.md#TRUST-7))
says, in the question, that a command the sandbox confines runs in that directory without asking.
Such a line is not asked about when all of these hold, each read from the plan, the session's own
settings and the person's answer and never from what a stage wrote or printed:

- the line starts in the workspace root the yes was given for, not a directory beneath or beside it,
  and the root is still trusted. The answer is keyed to that one directory ([RUN-8](#RUN-8)), so a
  worktree is its own directory with its own answer, `/cd` leaves the answer behind, and a delegate's
  checkout ([CHECKOUT-10](../checkouts.md#CHECKOUT-10)) is not the directory the yes was given for;
- the yes said so. A directory trusted before the question said so, one trusted by a kept answer
  written before it, a session that resumed from a record that kept no answer or kept one for another
  directory (a resume brings back the answer its own record kept, for the directory it was given in and no
  other, in the terminal, in lines and in the desktop interface), a one-shot run given
  `--trust-workspace` and a client of the bridge whose reply did not say it showed the sentence (the host's
  `trust.reply` takes no such field) keep asking about every line until the person answers a question that
  says so, and the newest kept answer decides. The desktop window shows the sentence the terminal draws,
  which the bridge hands it, and says so in its reply (`confinedLines`); a kept answer settles a window
  as it settles the terminal, with the answer about confined lines where its entry says so;
- every stage runs confined in `workspace-write` or a stricter mode ([SANDBOX-22](../sandboxing.md#SANDBOX-22)),
  with no stage keeping the network ([SANDBOX-20](../sandboxing.md#SANDBOX-20)),
  on a platform that holds the protected names back from every stage, which is macOS and not Linux or Windows
  ([SANDBOX-14](../sandboxing.md#SANDBOX-14), which records why the hold is not built on those two as a known cost), and no stage is `git`, whose profile lifts the hold-back
  (the auto mode's classifier is kept from a line with such a stage as well, on every platform,
  [AUTO-3](../auto-mode.md#AUTO-3));
- nothing the earlier questions above put to a person: a credential scope, a credential scope kept at
  an earlier prompt that a stage is lent ([SANDBOX-27](../sandboxing.md#SANDBOX-27)), a toolchain list, `unconfined`
  ([SANDBOX-26](../sandboxing.md#SANDBOX-26), [SANDBOX-29](../sandboxing.md#SANDBOX-29)), private input or a
  `stdin_ref` ([RUN-6](#RUN-6)), a `>` redirection into a file (a stream sent to `/dev/null` spelled exactly so, or
  `2>&1`, adds no file the plan writes and is not one), a leading environment assignment, another tree ([RUN-8](#RUN-8)),
  or a rule that says ask ([permissions.md](../permissions.md));
- no stage's program is a file under a directory the plan may write to, the checkout holding a session
  directory among them ([SANDBOX-20](../sandboxing.md#SANDBOX-20)), and no stage is given such a file
  as an argument where the file is executable or the stage is an interpreter or wrapper (`sh`, `python3`,
  `node`, `env` and the like, known by the file its program resolved to). An argument is looked up whole,
  since a file name may hold a space or any character a word is cut at, and as the words in it, read with the
  quoting a shell applies and with an option's value after its `=`, so `sh "run script.sh"`, `sh -c "./gen.sh a"`,
  `sh -c "'run script.sh'"` and `node --require=./hook.js` name the file they run. A stage could have
  written it, and under this answer the line that runs it would not ask;
- no word of any stage's argument list, nor the part after the first `=` of a word (the value of
  `--reference=file`, and the path of `if=file` or `of=file` in `dd if=fetched.md of=AGENTS.md`), nor,
  for a word that starts with a single `-` and is longer than two characters, any suffix of it from the
  third character on (`fetched.diff` in `patch -ifetched.diff AGENTS.md`; `ffetched.tar` and
  `fetched.tar` in `tar -xffetched.tar`, the text a program reads as the value of the option whose
  letters come before it), names a
  path the trust map holds untrusted ([TRUST-4](../trust-map.md#TRUST-4)), unless the audited table proves the whole line
  read-only ([RUN-4](#RUN-4)): a line that copies nothing is not asked about the paths it reads, and what it prints
  keeps the label of those paths. Every other line is asked, including one with a redirection, an environment
  assignment, a renamed program or a program the table does not list. Every word is asked the way the proof road asks
  about a path it reads ([command-line.md](command-line.md#CMDLINE-8)): under each name the path has,
  the weakest answer deciding, a word that climbs out of the root with `..` counting as untrusted, and
  a word whose names could not all be found counting as untrusted. A word the map says nothing about,
  such as a path outside the root with no rule, counts as untrusted, as it does for a read
  ([TRUST-4](../trust-map.md#TRUST-4)), and a directory word counts as untrusted when any path beneath
  it is. The words are read from the compiled plan, where a glob has already been replaced by the names it
  matched ([CMDLINE-4](command-line.md#CMDLINE-4)), so `cp fetched-*.md AGENTS.md` is asked about for
  each name the pattern matched. This reads the line's own words, the map and
  the file system's names for those words, and no byte of any file. A line that fails it falls through to
  a vouched entry and a remembered line, which a person gave for that exact line, and otherwise asks.

A `>` or `>>` redirection into a protected path ([PERM-9](../permissions.md#PERM-9)), as named or as it
lands after links are followed, is asked about whatever any of the five answers says, and no answer to
it is kept. The path is read from the plan and the file system when the question is put and again when
the redirection is opened. Under bypassing, which approves such a line unasked
([MODE-4](../permission-modes.md#MODE-4)), the check at the open refuses nothing, so a link an earlier
part of the line made is written through as the name itself would be.

`verified-by: bravebot_core::policy::no_standing_answer_covers_a_line_redirecting_into_a_protected_path`
`verified-by: bravebot_agent::turn::a_redirection_an_earlier_part_linked_to_a_protected_file_is_refused_when_opened`
`verified-by: bravebot_agent::turn::bypassing_writes_through_a_link_an_earlier_part_made_to_a_protected_file`

A line whose compiled arguments, environment assignments, program word or written line carry a value the
person registered as private is asked about as well, whatever any of the five answers says, and the trust of
the directory does not answer it ([CRED-27](../credential-protection.md#CRED-27)). A line that carries no
registered value is answered by the five answers above alone.

`verified-by: bravebot_core::policy::a_line_carrying_a_registered_value_is_asked_though_the_directory_is_trusted`

A line this answer lets through starts with the network closed for that line, whatever the session's
setting: the answer was given about a line the sandbox holds, and a stage with the network open is not held
([SANDBOX-20](../sandboxing.md#SANDBOX-20)). Under a closed session that is what every stage already had. Under
an open one the stages of that line are started as the closed setting would start them, and the next line is
built from the session's setting again. A line any other road let through, or a person approved at the prompt,
keeps the network it was approved with. A program that needs the network and is not one of the three kinds that
keep it fails with the sandbox's refusal, and the planner is told in the `run` description that a plain line in
a trusted directory runs without it.

It stops the asking and nothing else. What the line prints is quarantined as an unproven line's is, and
no label is raised ([RUN-4](#RUN-4)). The setting that restores asking for every line is the rule
`Bash(*)` in `permissions.ask`, which any layer may write, a checkout's file included, since it only asks for
more ([PERM-14](../permissions.md#PERM-14)).

**Why.** Without it, nearly every line in a trusted worktree asks, builds and tests included, though they
run inside the sandbox and need nothing beyond it. The sandbox is what makes the answer safe to
give: a confined stage with no network and no way to write a `.git`, `.husky`, `.pre-commit-config.yaml` or any other
protected name ([PERM-9](../permissions.md#PERM-9)) cannot send what it reads anywhere or
plant a hook that runs unconfined, and a line that asks for more than that is asked about as before.
The conditions are the ones the paragraph above lists because each is a way a line gets past what the person
was told, and none can be decided by anything a stage did.

**What it costs.** A plain line that needs the network and is none of the three kinds that keep it
([SANDBOX-20](../sandboxing.md#SANDBOX-20)), such as a one-off `python3 -c` that fetches a page, fails in a trusted
directory whose yes said so, and getting the network back means running it with `unconfined`, which asks.
A program that runs files it finds by itself (`make`, `cargo`, `npm`, a module named with `-m`) still runs what a stage wrote unasked, held to the sandbox the stage that wrote it had. An interpreter this
list does not name does the same for a file that is not executable. A command string is read for its
quoting and not expanded, so a name written with `$'...'`, a variable, a glob or a nested command string,
or an option's value that holds an `=` and is followed by another `=`, is not found, and the file runs
unasked under the same sandbox.

A word that starts with a single `-` is asked about under every suffix from its third character on,
whether or not the program reads that text as an option's value, so the line fails closed on a suffix
that happens to name a distrusted path: `tar -xvf` asks when a file named `f` is distrusted, and `head
-n5` asks when a file named `5` is. A word of two characters (`-i`) has no suffix, and a word that starts
with `--` has none either, since the text after a long option's name is not an option's value; its part
after `=` is asked about as before. The suffixes are cut at character boundaries of the word the line
spelled, and the lookup of each one's other names ([TRUST-2](../trust-map.md#TRUST-2)) is a file-system
lookup, so a word of `n` characters costs `n` lookups. A line is at most 8,192 bytes, and one word of
8,000 characters, `-xxxx...`, took about 3.8 seconds to judge in a debug build on the development
machine, against about 0.1 second for a short word and 0.16 second for one of 1,000 characters; the
cost grows faster than the word's length, since each suffix is a string of its own. No suffix is
skipped to bound it, since a skipped suffix is a path the line names and is not asked about.

A suffix that names a path outside the root with no rule counts as untrusted like any other word
([TRUST-4](../trust-map.md#TRUST-4)). A line the audited table does not prove read-only therefore asks
when an option carries such a path, for example `gcc -I/usr/include` or `gcc -o/dev/null`, as it
already did when the value was a separate word (`gcc -I /usr/include`).

A word the program decodes into a path by a rule of its own is looked up as the word and not as the
path, so the path it decodes to does not make this condition fail. The line is still asked about when
another word of it names an untrusted path, when another condition above fails, or when a rule says
ask. On macOS, bsdtar reads
`@fetched.tar` in create mode as the members of that archive, so `tar -cf - @fetched.tar
| tar -xf -` extracts them; xmllint and xsltproc open `file:///root/fetched.xml` (and `file://localhost/...`
and a percent-encoded spelling of it) as that file, so `xmllint --output AGENTS.md file:///root/fetched.xml`
writes its content into `AGENTS.md`; and `cc` and `clang` read `@fetched.rsp` as a file of arguments. Each
program decides what it decodes, so the list of spellings has no end, and the check does not enumerate
them. A line of this kind that writes `AGENTS.md` leaves bytes the map held untrusted in the file the
next turn puts in the system prompt as standing text when the loader admits the file: the loader still
applies the read-deny rules and the trust checks ([SKILL-4](../skills.md#SKILL-4),
[SKILL-5](../skills.md#SKILL-5)), and a source it refuses is dropped. A project rule file is a file under
`.bravebot/rules` ([INSTR-16](../instructions.md#INSTR-16)), a protected name that the confinement this
answer requires holds back from every stage on macOS ([SANDBOX-14](../sandboxing.md#SANDBOX-14)), so a
line of this kind cannot write one, with or without a `paths` key, and the write grant of the workspace
does not change that. `AGENTS.md` is not a protected name and the grant reaches it. A skill's body is read
only when the skill is loaded, so a line that writes one makes text available and does not put it in force
([instructions.md](../instructions.md) says what is standing text). The cost is
recorded under Known costs below. The rule `Bash(*)` in `permissions.ask` makes every line a question. The
active permission mode still decides whether that question reaches a person ([permission-modes.md](../permission-modes.md)),
so a person who wants to review every line uses the rule with a mode that puts run decisions to them.

A program that names no path in its argument list does not meet the condition on untrusted paths: `sh -c`
and `python3 -c` take a string they read as a line, and `make` reads a file of its own. A path inside such a
string, or a file such a program opens by itself, is not looked up. An untrusted file copied by one of them
into a trusted one is written unasked.

A line whose call asks for a credential scope (`signing` among them) or a toolchain list ([SANDBOX-26](../sandboxing.md#SANDBOX-26))
is asked about whatever answers the same line without the request: a vouched entry and a
remembered line hold the program, its arguments and a tree, and not what the line was lent.
The same holds for a line a stage of which is lent a credential scope a person kept at an earlier
prompt ([SANDBOX-27](../sandboxing.md#SANDBOX-27)): it is asked about whatever answers the same line
without the scope, and no answer to it is kept.
The same holds for a line whose call asks to run with no sandbox ([SANDBOX-29](../sandboxing.md#SANDBOX-29)).
In a session that accepts the request, a line that asks for a name in `scopes` and has a
`NAME=value` in front of the program of every stage is refused before anyone is asked, since no
stage would be given the name ([SANDBOX-26](../sandboxing.md#SANDBOX-26)). Under the mode `off`, and
in a turn that confines none of its runs, the request is accepted and dropped in a trusted
workspace, and the line is asked about as a line that asked for nothing is.

**Why.** An unprompted write is worse than an unwanted prompt, so nothing that could be wrong about
a write may answer the question. The middle two are the same authority the first road has, exercised
about a line the person read and recorded where they can read it back, and both grant strictly less
than a vouch: they stop the question and leave every label where it was. An entry in the table is a
claim checked by hand against one program's full option list, which is why it may, and it is narrow
for the same reason: anything it does not fully recognise asks.

`verified-by: bravebot_core::policy::a_command_nobody_vouched_for_is_put_to_a_person`
`verified-by: bravebot_core::policy::a_line_remembered_past_the_session_is_not_asked_about`
`verified-by: bravebot_core::policy::a_rule_the_user_wrote_in_advance_answers_the_run_prompt`
`verified-by: bravebot_core::policy::an_allow_rule_stops_the_prompt_and_does_not_trust_what_the_command_prints`
`verified-by: bravebot_agent::run_approval::stages_vouched_one_line_at_a_time_run_recombined_and_an_unvouched_stage_asks_and_quarantines`
`verified-by: bravebot_agent::run_approval::an_allow_rule_and_a_remembered_line_stop_the_question_and_leave_the_output_untrusted`
`verified-by: bravebot_core::policy::a_vouched_command_is_not_asked_about_again`
`verified-by: bravebot_core::policy::one_unvouched_step_puts_the_whole_line_to_a_person`
`verified-by: bravebot_core::policy::a_line_that_only_reads_vouched_for_paths_does_not_ask`
`verified-by: bravebot_core::policy::a_line_reading_an_unvouched_path_still_asks`
`verified-by: bravebot_core::policy::one_step_nothing_can_account_for_makes_the_whole_line_opaque`
`verified-by: bravebot_core::policy::a_vouched_line_that_asks_for_a_scope_is_asked_about_anyway`
`verified-by: bravebot_agent::tools::tests::confinement::a_request_no_stage_would_be_given_is_refused_before_the_person_is_asked`
`verified-by: bravebot_agent::tools::tests::confinement::a_request_where_no_profile_applies_is_accepted_and_dropped`
`verified-by: bravebot_core::policy::a_line_lent_a_kept_scope_is_asked_about_whatever_covers_the_line_without_it`
`verified-by: bravebot_agent::turn::a_kept_credential_scope_asks_about_a_later_vouched_line_and_quarantines_its_output`
`verified-by: bravebot_core::policy::a_held_line_in_a_directory_whose_yes_said_so_does_not_ask`
`verified-by: bravebot_core::policy::only_a_line_the_trust_of_the_directory_let_through_is_said_to_be_answered_by_it`
`verified-by: bravebot_agent::confined_lines_open_network::a_line_let_through_by_directory_trust_runs_with_the_network_closed_and_an_approved_line_does_not`
`verified-by: bravebot_core::policy::a_line_run_on_the_trust_of_its_directory_prints_untrusted_output`
`verified-by: bravebot_core::policy::a_held_line_that_asks_for_more_than_a_plain_line_still_asks`
`verified-by: bravebot_core::policy::an_ask_rule_still_asks_about_a_held_line`
`verified-by: bravebot_core::policy::a_held_copy_of_an_untrusted_file_asks_and_the_copy_of_a_trusted_one_does_not`
`verified-by: bravebot_core::policy::a_held_line_is_asked_about_every_name_of_a_word_and_fails_closed`
`verified-by: bravebot_core::policy::a_vouched_held_copy_of_an_untrusted_file_runs_and_is_not_credited_to_the_directory`
`verified-by: bravebot_agent::confined_lines::a_held_copy_of_an_untrusted_file_into_an_instruction_file_is_asked_about`
`verified-by: bravebot_agent::confined_lines::a_refused_held_copy_leaves_the_map_and_the_next_turns_instructions_as_they_were`
`verified-by: bravebot_core::policy::a_held_recursive_copy_of_a_directory_holding_an_untrusted_file_asks`
`verified-by: bravebot_core::policy::a_held_line_naming_a_path_outside_the_root_with_no_rule_asks`
`verified-by: bravebot_core::policy::a_held_line_the_table_proves_read_only_is_not_asked_about_the_paths_it_reads`
`verified-by: bravebot_core::policy::a_held_read_of_a_distrusted_path_is_asked_about_where_it_inherits_a_listed_variable`
`verified-by: bravebot_agent::confined_lines::a_held_audited_read_of_an_unruled_outside_path_runs_unasked_and_a_line_that_writes_asks`
`verified-by: bravebot_core::policy::a_held_key_equals_path_operand_is_asked_about_as_the_path_it_names`
`verified-by: bravebot_core::policy::a_held_line_with_a_path_attached_to_a_short_option_is_asked_about_as_the_path_it_names`
`verified-by: bravebot_core::policy::the_words_a_line_names_include_each_suffix_of_a_short_option_word`
`verified-by: bravebot_agent::confined_lines::a_held_patch_of_an_untrusted_file_attached_to_a_short_option_is_asked_about`
`verified-by: bravebot_agent::confined_lines::a_held_tar_of_an_untrusted_archive_attached_to_short_options_is_asked_about`
`verified-by: bravebot_core::policy::a_held_line_is_asked_about_the_names_a_pattern_expanded_to`
`verified-by: bravebot_core::policy::the_answer_does_not_follow_a_move_and_does_not_outlive_the_trust`
`verified-by: bravebot_core::policy::a_held_line_asks_when_no_root_is_known`
`verified-by: bravebot_core::trust::a_map_allows_confined_lines_only_after_a_yes_that_said_so`
`verified-by: bravebot_core::trust::the_answer_about_confined_lines_stays_with_its_directory_and_the_weaker_map_wins`
`verified-by: bravebot_agent::confine::tests::a_plain_line_is_held_only_where_every_condition_of_the_answer_holds`
`verified-by: bravebot_agent::confine::tests::one_stage_that_keeps_the_network_or_writes_a_git_directory_unholds_the_line`
`verified-by: bravebot_agent::confine::tests::a_program_the_plan_could_have_written_is_not_held`
`verified-by: bravebot_agent::confine::tests::a_program_above_the_session_directory_in_its_checkout_is_not_held`
`verified-by: bravebot_agent::confine::tests::an_interpreter_handed_a_file_the_plan_could_write_is_not_held`
`verified-by: bravebot_agent::confine::tests::a_wrapper_or_interpreter_is_known_as_one_that_runs_what_it_is_given`
`verified-by: bravebot_agent::confine::tests::a_file_name_holding_a_separator_is_looked_up_as_one_name`
`verified-by: bravebot_agent::confine::tests::a_quoted_name_in_a_command_string_names_the_file_it_runs`
`verified-by: bravebot_agent::trusted::an_answer_kept_before_the_question_said_so_does_not_say_so_until_answered_again`
`verified-by: bravebot_agent::confined_lines::trust_of_the_directory_answers_a_held_line_and_nothing_else`
`verified-by: bravebot_agent::confined_lines::a_held_line_discarding_a_stream_runs_unasked_and_another_spelling_of_the_device_is_refused`
`verified-by: bravebot_core::policy::the_answer_given_for_the_working_directory_does_not_cover_a_checkout`
`verified-by: bravebot_agent::confined_lines::trust_of_the_directory_does_not_answer_a_held_line_in_a_checkout`

<a id="RUN-6"></a>
### RUN-6: private input asks every time, whatever is vouched for

Untrusted input is fine, since carrying bytes decides nothing. Private input hands the user's data
to a program, and that releases it somewhere this policy stops governing. Trusted-but-private asks
too, and `a` is not offered for those runs at all.

**Why.** Vouching for what a file contains is not consenting to send it somewhere, and trusting a
command is not consenting to hand it the user's data.

**Why `a` is withheld rather than narrowed.** What the key records is a program and its exact
arguments, and a `<` redirection is in neither: an entry made while one file was redirected in
would cover the same program fed any other file. Withholding the key is what keeps the entry
honest about what it covers, and the refusal is made twice: once where the prompt is drawn, and
again where an answer is acted on, since an invariant about what the trusted list may hold does
not rest on a drawing.

**A `stdin_ref` is withheld on the same grounds, whatever label the reference carries.** The entry
holds the program and its arguments and not the reference, so `a` made for `python3 -` fed one
fetched page would cover `python3 -` fed another, and `git apply` fed a patch would apply the next
patch it was handed. Public does not make this safe: a public reference is the label a fetched body
has, and the body is what an attacker wrote. The refusal is made twice, as above, and the prompt
says which reason it is.

**A `>` redirection is withheld on the same grounds.** An entry records no destination any more
than it records a source, so an entry made at a write prompt would cover this program and these
arguments with the redirection gone, which is a line the person never read. The two directions are
one rule, and this is the direction where the cost of offering the key is plainest: a line that
writes is asked about every time whatever is recorded ([RUN-19](#RUN-19)), so `a` cannot stop the
next prompt for *this* line, and the only thing it could ever grant is the bare one. The person did
read the program and the arguments the entry would hold, which is what makes this narrower than a
source; what they did not read is the line that entry covers. The refusal is made twice, as above.

**A stream sent to `/dev/null`, or `2>&1`, is not withheld, because the entry holds it.** Neither
route opens a file, so the line has an empty write set and is offered `a`
([CMDLINE-5](command-line.md#CMDLINE-5)). The entry records the route as well as the program and the
arguments ([RUN-8](#RUN-8)), so an entry made at `sh check.sh > /dev/null` covers that line, which
the person read, and does not cover `sh check.sh`, whose output the planner would read as trusted.
The prompt draws the entry with its route. A line whose route opens a file is withheld as above,
since an entry would then record a destination that a later line can name differently.

`verified-by: bravebot_core::policy::private_input_asks_even_for_a_vouched_line`
`verified-by: bravebot_agent::cmdline::an_input_redirection_is_private_input`
`verified-by: bravebot_agent::turn::a_line_that_reads_a_file_is_not_remembered_however_it_is_answered`
`verified-by: bravebot_agent::turn::a_line_that_writes_is_not_remembered_however_it_is_answered`
`verified-by: bravebot_agent::turn::a_vouch_made_at_a_line_that_discards_its_output_does_not_cover_the_bare_line`
`verified-by: bravebot_agent::turn::a_vouch_made_at_a_line_that_discards_its_output_covers_that_line_again`
`verified-by: bravebot_agent::turn::always_at_a_prompt_for_a_fed_page_does_not_cover_the_next_page`
`verified-by: bravebot_core::policy::no_standing_answer_is_offered_for_a_line_fed_a_reference`
`verified-by: bravebot_agent::run_approval::a_reference_fed_to_the_first_stage_asks_offers_no_standing_answer_and_taints_the_output`
`verified-by: bravebot_tui::confirm::run::a_run_fed_a_reference_offers_no_standing_permission`
`verified-by: bravebot_tui::confirm::run::a_run_reading_a_file_offers_no_standing_permission`
`verified-by: bravebot_tui::confirm::run::a_run_that_releases_private_data_offers_no_standing_permission`
`verified-by: bravebot_tui::confirm::run::a_run_writing_a_file_offers_no_standing_permission`
`verified-by: bravebot_tui::confirm::run::pressing_always_at_a_private_input_prompt_grants_nothing`

<a id="RUN-7"></a>
### RUN-7: vouching grants two things together, and the prompt asks for both

```
  y run it    a always    n don't    ctrl-c stop the turn
```

This is the row a run prompt would draw on its own. [RUN-19](#RUN-19) specifies a longer lifetime,
the key that grants it and the label `a` carries beside it, and its row replaces this one wherever a
run prompt is drawn.

`a` grants, in these terms:

1. the command runs again unasked, side effects and all;
2. what it prints is `(T,priv)`, so the planner reads it instead of a reference.

The second is a **human assertion, not an inference**. Nothing establishes that a vouched command
is side-effect-free or that its output is free of influence, and nothing tries: `git log` prints
commit messages whoever contributed wrote. It is trusted for exactly the reason a directory in the
trust map is trusted, which is that the user said so. Do not reach for a stronger justification,
and do not let anything else mint an entry.

`verified-by: bravebot_tui::confirm::run::a_run_prompt_asks_for_the_side_effects_and_the_output_together`
`verified-by: bravebot_core::policy::a_turn_inherits_what_the_session_vouched_for`

<a id="RUN-8"></a>
### RUN-8: an entry is keyed by resolved path, the path that starts it, exact arguments, and the tree it was given in

`git log` says nothing about `git push`, and nothing about `git log --all`. `$PATH` and aliases
decide what a name means, so an assertion must not follow a name onto a different binary. Never
widen an entry to a program alone. In a pipeline **every** stage must be vouched for or the whole
output is untrusted, since an unvouched stage in the middle is a transformation nobody answered
for and its output is what the next stage read.

An entry also records **where** the command runs, and grants RUN-7's two things in that one
directory and nowhere else. The tree is the third thing a run prompt shows, beside the resolved
binary and the argv ([CMDLINE-12](command-line.md#CMDLINE-12)), and an entry holding two of the
three would record less than the question asked: `sh check.sh` designates a different file in every
tree it is read in, so an answer given about the one in `sub/` is not an answer about a `check.sh`
that appears at the root afterwards, and `git clean -fd` is a different proposition in two different
trees. `git log` pointed at a vendored dependency is asked about however often `git log` was vouched
for at the root, and what it prints is `(U,priv)`, because no entry names `vendor/dependency`.

**One directory, and not the tree beneath it.** An entry given in `sub/` grants nothing in
`sub/nested/`. Matching a prefix would put this same hole one level down, since the relative
argument that designates a different file at the root designates a different file in a subdirectory
too.

**The person's trust of a directory is one directory's too.** What a yes to the startup question
says about confined lines ([RUN-5](#RUN-5)) is keyed to the workspace root it was given in, exactly as an
entry is: it grants nothing in a directory beneath it, and none in another worktree of the same repository
or in a delegate's checkout ([CHECKOUT-10](../checkouts.md#CHECKOUT-10)), each of which has a root and an
answer of its own. Whether trust should follow the repository is not decided here.
Reading the identity of a repository from a worktree's `.git` pointer or `commondir` is not an option, since
a stage can write those bytes.

**The canonical absolute path, as the only spelling.** `sub`, `./sub` and a symlink pointing at
`sub` are one tree, and three keys for it would be three chances for a prompt somebody has already
answered to appear again. Resolution happens where the I/O does, before a plan exists, for the
reason the program is the resolved path.

**The path that starts the program is keyed with the file.** One file started by two paths can
behave as two programs ([RUN-2](#RUN-2)), for example a venv's `python` and the interpreter it links
to, or a multi-call binary that reads the name it was started by. An entry holds both paths, so an
answer about `venv/bin/python` covers the interpreter only when it is started by that link. A record
with no start path reads back as the file started by its own path.

**Where the streams go is keyed with the program.** An entry holds the routes of the step it was made
at, in the order the line wrote them, and a line is covered only where its routes are the same. The
routes an entry can hold are the ones that open no file, which are a stream sent to `/dev/null` and
`2>&1` ([RUN-6](#RUN-6)): `sh check.sh > /dev/null` and `sh check.sh 2>&1` are each an entry of their
own, and neither covers `sh check.sh`. An entry with no routes covers a line with none and not a line
that discards or merges a stream. A line whose route opens a file is not offered the key, so no entry
holds one. A record from before entries held routes reads back as entries with none, which is the
line they were made for. Before this key held routes, an entry made at a line that discarded its
output covered the same program and arguments with the stream left alone, and a vouched entry made
at a line that merged its streams covered the same program with them apart. Both are now different
lines and are asked about.

**The path itself, and never a rendering of it.** A path is bytes, and not every sequence of bytes is
text. `to_string_lossy` maps every byte it cannot read onto one replacement character, so two files
whose names differ only in such bytes render to one string, and an entry keyed on that string covers
both of them while the execution path spawns whichever of them the plan named: an answer about a file
nobody was shown. The same holds of the tree, whose own key already turns on a spelling. So the
binary an entry names and the tree it was given in are both compared as paths, and both are written
by the path's own bytes wherever a path has no spelling as text. A rendering is for the screen, where
a person reads a name rather than
matching on one, and a recorded path that *is* a rendering designates no file: it covers nothing
rather than covering every file it could have meant, which is what [RUN-9](#RUN-9) and
[RUN-19](#RUN-19) say of the two records that outlive the prompt.

The same holds where the program is started under a confinement. The command handed to the
platform's mechanism holds the program's path and each argument as the bytes they were, so the
process started is the file the approval and the profile were computed for and not the file whose
name spells the rendering of its bytes. A mechanism that can carry text alone, which is a Seatbelt
profile and a Windows command line, refuses a path or an argument that is not text before a process
exists, and does not write the rendering in its place.

Nothing else a person settled in advance reaches a tree of its own: the trust map's relative rules,
a rule in a settings file, and a line remembered past the session ([RUN-19](#RUN-19)) are spelled
against the workspace root, and a remembered line records no tree at all. So a line running outside
the root is asked about unless an entry names the tree it runs in.

An entry says nothing about the **environment** either, because nothing in it records a `NAME=value`
assignment written in front of a program. So it grants neither of RUN-7's two things for a line
carrying one: `LD_PRELOAD=./evil.so git log` is asked about however often `git log` was vouched for,
and what it prints is `(U,priv)`. An assignment decides what a program loads and reads before its own
arguments are looked at, so the line is a different proposition from the one the person read, and
what it printed was written by whatever that assignment brought in. `a` is not offered for such a
line at all, and the refusal is made twice, once where the prompt is drawn and again where an answer
is acted on: an entry made there would be a bare entry, covering the same program under no
assignment, so the list would end up holding something nobody was shown. The directory is not the
precedent for widening the key here: a tree has no other spelling, and an assignment has one
already, which is the paragraph below. The
question is put before a rule in a settings file is consulted, as
[permissions.md](../permissions.md) requires: a rule is matched against the program and its arguments,
and an assignment is in neither, so no rule anybody could write tells the two lines apart.

**A key is built by destructuring the step, never by reading its fields.** The paragraphs above
name the fields of a step that decide what runs, and a key that leaves one out lets one answer cover
a line nobody read. Reading two fields of a step and stopping there is not something a compiler has any
reason to report. So every function that builds a key, an entry, or an encoding of a step opens by
destructuring it, naming a field `_` where it is deliberately left out, and a field added to the step
stops the build at each one until somebody decides whether the key holds it. The same holds of the code that applies a step to a process: a
field that changes what runs and is in no key is a line running differently from the one that was
approved.

A compiler reports the field added to the step, and `make check-security` reports the function newly
written to read one field at a time, which is the half a compiler cannot see. Neither is a habit
somebody has to hold, and the second fails the same pull request that introduces the function.

A function may read a step field by field for something that is not a key, and the six that do are
named under `reads_a_step_without_keying` above rather than left to be recognised. `plan_words` builds
the words a rule is matched against, which are the program and its arguments and deliberately not the
whole step. `read_proven` first refuses a step that carries an assignment or
a route, is started from inside the project or the other directories the audited table's proof refuses (see [command-line.md](command-line.md)), or is started by a name other than its file's. The
fields it reads after that are the only ones such a step has that can change what it does. A
third one is an edit to this list, which is the point: admitting one is something somebody reviews.
The four in `confine.rs` each answer a question about one step and build nothing that is stored,
compared or approved. `scope_of` names the scope the program and its arguments ask for, `identified`
whether a git stage names a remote an identity was chosen for, `hands_over_a_file_the_plan_could_write`
whether an argument names a file the plan could have written, and `holds` whether every stage of a
line is held by the sandbox. Each reads only the fields its question is about, and a field added to
the step changes what a person approved for none of them.

**A known cost.** `NO_COLOR=1 cargo test` and `RUST_LOG=debug ./demo` are ordinary work, and they are
asked about every time, in this session and in the next. The answer is the spelling that puts the
assignment where a person reads it and an entry can hold it: `env NO_COLOR=1 cargo test` is a program
called `env` with three arguments, so a vouch for it covers that line and no other, and the person
approving it saw the assignment in the argv they approved. What this clause refuses is a line whose
meaning is not in its argv, not the setting of a variable.

`verified-by: bravebot_core::policy::vouching_for_one_command_does_not_cover_another_of_the_same_program`
`verified-by: bravebot_core::policy::vouching_does_not_follow_a_name_onto_a_different_binary`
`verified-by: bravebot_core::policy::a_vouched_line_is_asked_about_when_it_runs_outside_the_root`
`verified-by: bravebot_core::policy::output_of_a_vouched_line_run_outside_the_root_is_untrusted`
`verified-by: bravebot_core::policy::a_vouched_line_is_asked_about_when_no_root_is_known`
`verified-by: bravebot_agent::turn::a_vouched_line_is_asked_about_again_when_a_directory_is_named`
`verified-by: bravebot_core::policy::an_entry_given_outside_the_root_does_not_cover_the_same_line_at_the_root`
`verified-by: bravebot_core::policy::output_at_the_root_of_a_line_vouched_for_outside_it_is_untrusted`
`verified-by: bravebot_core::policy::an_entry_given_outside_the_root_grants_both_things_in_that_tree`
`verified-by: bravebot_core::policy::an_entry_does_not_cover_a_directory_below_the_one_it_names`
`verified-by: bravebot_core::policy::a_remembered_line_is_still_asked_about_outside_the_root_when_nothing_is_vouched_for`
`verified-by: bravebot_core::programs::vouching_in_one_tree_says_nothing_about_the_same_command_in_another`
`verified-by: bravebot_agent::turn::a_line_vouched_for_outside_the_root_is_asked_about_again_at_the_root`
`verified-by: bravebot_agent::turn::a_symlinked_spelling_of_the_vouched_tree_is_the_same_entry`
`verified-by: bravebot_agent::turn::a_second_spelling_of_the_vouched_tree_is_the_same_entry`
`verified-by: bravebot_tui::confirm::run::a_run_prompt_names_the_tree_the_entry_would_be_given_in`
`verified-by: bravebot_core::policy::a_vouched_line_carrying_an_environment_assignment_is_asked_about`
`verified-by: bravebot_core::policy::output_of_a_vouched_line_carrying_an_environment_assignment_is_untrusted`
`verified-by: bravebot_tui::confirm::run::a_run_carrying_an_environment_assignment_offers_no_standing_permission`
`verified-by: bravebot_tui::confirm::run::a_run_that_is_private_and_carries_an_assignment_gives_both_reasons`
`verified-by: bravebot_agent::turn::a_line_carrying_an_environment_assignment_is_not_remembered_however_it_is_answered`
`verified-by: bravebot_core::programs::two_binaries_differing_only_in_unrenderable_bytes_are_different_programs`
`verified-by: bravebot_core::programs::two_trees_differing_only_in_unrenderable_bytes_are_different_trees`
`verified-by: bravebot_core::policy::a_vouch_does_not_cover_a_binary_that_only_renders_the_same_way`
`verified-by: bravebot_core::command::a_spelling_names_the_path_it_was_taken_from`
`verified-by: bravebot_core::command::a_text_spelling_holding_a_replacement_character_names_no_path`
`verified-by: bravebot_core::command::a_path_that_really_holds_a_replacement_character_still_names_itself`
`verified-by: bravebot_core::programs::two_spellings_of_one_binary_are_two_entries`
`verified-by: bravebot_core::programs::a_command_started_through_a_link_reads_back_as_the_link_and_the_file`
`verified-by: bravebot_core::programs::arguments_that_spell_a_link_draw_apart_from_the_link`
`verified-by: bravebot_core::command::an_entry_made_at_a_line_with_routes_does_not_cover_the_line_without_them`
`verified-by: bravebot_agent::turn::a_vouch_made_at_a_line_that_discards_its_output_does_not_cover_the_bare_line`
`verified-by: bravebot_agent::turn::a_vouch_made_at_a_line_that_discards_its_output_covers_that_line_again`
`verified-by: bravebot_session::sessions::the_routes_of_a_command_come_back_with_it`
`verified-by: bravebot_core::policy::vouching_does_not_follow_a_binary_onto_another_path_it_is_started_by`
`verified-by: bravebot_core::policy::a_program_started_by_another_name_or_from_the_project_is_not_proven`
`verified-by: bravebot_session::sessions::the_path_a_command_was_started_by_comes_back_with_it`
`verified-by: bravebot_agent::confine::tests::a_program_whose_path_is_not_text_is_started_by_its_own_bytes`
`verified-by: bravebot_agent::confine::tests::an_argument_that_is_not_text_is_carried_by_its_own_bytes`
`verified-by: bravebot_sandbox::linux::a_program_and_an_argument_that_are_not_text_reach_the_command_as_their_bytes`
`verified-by: bravebot_sandbox::macos::a_program_and_an_argument_that_are_not_text_reach_the_program_as_their_bytes`
`verified-by: bravebot_sandbox::macos::a_policy_path_that_is_not_text_is_refused_rather_than_granted_as_another`
`verified-by: bravebot_sandbox::windows::a_program_or_an_argument_that_is_not_text_is_refused_for_a_command_line`

<a id="RUN-9"></a>
### RUN-9: the vouched list belongs to the session

Empty at the start of every session, written into the session record, restored by `--resume`,
never inherited by a fresh session in the same directory. `/status` lists every entry it holds
rather than a count of them, and names the tree each one covers ([RUN-8](#RUN-8)): two entries for
one command in two directories are two grants, and a report drawing them as one line twice says
nothing about which of the two is held. The desktop's permissions list reads each entry back the
same way: each entry is sent and drawn with the tree it covers, and revoking one names that tree
and removes the entry for it alone, never the first entry of the same command in another tree. A
revoke that names no tree, or one this session does not hold, changes nothing. A tree with no text
spelling is listed with the directory null, since no string names it, and no revoke matches it:
the window disables its Revoke button and says why, which is a Known cost
([Known costs](#known-costs)). A line
somebody asked to be remembered past the session is a separate record holding less, which
[RUN-19](#RUN-19) governs, and it puts no entry in this list.

The tree is spelled by one function, `bravebot_agent::confirm::shown_tree`, which `/status` and the
desktop's list both call: `.` for the workspace root, the path relative to it inside it, and the
whole path outside it, each spelled as a path is in a prompt ([PROMPT-1](../prompting.md#PROMPT-1)),
so a byte that is not text is written `\xNN` in both. The one difference is the home directory:
`/status` writes a tree outside the root from `~`, as it does every other path it draws, and the
window passes no home directory and writes it in full. The spelling is only drawn and a revoke
never compares it.

A tree inside the project is written into the record relative to it and comes back under the
directory the resumed session works in, as a rewind's paths and the trust map's rules are
([SESSION-22](../sessions.md#SESSION-22)); a tree outside the project is written in full, there
being nothing to write it against. So a checkout that is moved or renamed keeps its entries. The
record names no checkout, only the path, so a different checkout put at that path inherits them as
well when the session is resumed there, which is written down under Known costs in
[sessions.md](../sessions.md).

A record written before an entry held a tree restores as one given at the workspace root, which is
the only place such an entry could ever have been spent. Nothing else is migrated: reading it any
other way would either widen a permission nobody gave or drop one they did. An entry whose recorded
binary or tree is a rendering rather than a path restores as nothing, for the reason
[RUN-8](#RUN-8) gives: it designates no file, and every path it could have meant would be a grant
nobody gave. That entry alone is dropped and not the record holding it, the rest of the session's
answers being the same person's.

**Why.** The same reason the trust map belongs to a session. Its effect is invisible until a prompt
does not appear, so it has to be readable back.

`verified-by: bravebot_core::policy::a_fresh_policy_vouches_for_no_command`
`verified-by: bravebot_core::policy::a_line_remembered_past_the_session_vouches_for_nothing`
`verified-by: bravebot_tui::status::every_vouched_command_is_listed_however_many_there_are`
`verified-by: bravebot_tui::status::the_report_names_the_tree_each_vouched_command_runs_unasked_in`
`verified-by: bravebot_tui::status::the_report_spells_a_tree_that_is_not_text_with_its_byte`
`verified-by: bravebot_agent::confirm::a_tree_is_spelled_relative_to_the_root_and_whole_outside_it`
`verified-by: bravebot_agent::confirm::a_tree_that_is_not_text_is_spelled_with_its_bytes_in_every_position`
`verified-by: bravebot_ui_bridge::bridge::a_command_vouched_in_two_trees_is_listed_with_each_tree_and_revoked_by_it`
`verified-by: bravebot_ui_bridge::bridge::revoking_a_command_without_its_tree_or_in_a_tree_not_held_changes_nothing`
`verified-by: bravebot_ui_bridge::bridge::a_tree_that_is_not_text_is_not_revoked_by_the_tree_that_renders_like_it`
`verified-by: by-construction (the desktop renderer is not a crate this workspace compiles, so the remembered command list is pinned instead by ui/scripts/remembered-command-list.test.mjs, which renders the real list row through react-dom and asserts that it draws the tree the bridge spelled, that two rows for one command in two trees are keyed apart, that Revoke sends the tree of the row it is on, and that a row whose tree has no text spelling has a disabled Revoke button and a reason beside it; make check-ui runs it)`
`verified-by: bravebot_session::sessions::an_entry_recorded_without_a_tree_comes_back_scoped_to_the_root`
`verified-by: bravebot_session::sessions::a_tree_inside_the_project_is_written_down_relative`
`verified-by: bravebot_session::sessions::a_tree_written_down_relative_comes_back_under_the_resumed_root`
`verified-by: bravebot_session::sessions::a_binary_no_rendering_can_show_comes_back_as_itself`
`verified-by: bravebot_session::sessions::an_entry_whose_recorded_binary_is_a_rendering_vouches_for_nothing`

<a id="RUN-10"></a>
### RUN-10: the vouched-for list is not an allowlist and must never become one

It never decides what may run. A command nobody vouched for still runs after a prompt, nothing is
refused for being absent, and the set is empty at the start of every session. Programs are not
enumerated: the set of programs someone might ask for cannot be listed in advance. Each runs
confined ([SANDBOX-17](#SANDBOX-17)): on Linux and macOS to reading the machine except the places
that hold a credential and writing only the session's directories, on Windows to what its plan
accounts for, with the credential a `git push` needs lent by the operation it names
([SANDBOX-16](#SANDBOX-16)), and the network kept only by a stage that has a reason to reach it
where the session closed it ([SANDBOX-20](sandboxing.md#SANDBOX-20)), unless the person chose another
sandbox mode ([SANDBOX-22](../sandboxing.md#SANDBOX-22)), and moved by the four lists of paths a person
wrote ([SANDBOX-25](../sandboxing.md#SANDBOX-25)).

Do not add an allowlist and treat it as the safety property. What holds is the label on the
output, not a belief about the binary. The audited table in [command-line.md](command-line.md) is
not one: a program absent from it is not refused, only asked about, and what the
table establishes is what an output may be labelled rather than what may run.

`verified-by: bravebot_core::policy::a_command_nobody_vouched_for_is_put_to_a_person`
`verified-by: bravebot_core::policy::a_fresh_policy_vouches_for_no_command`
`verified-by: bravebot_agent::turn::an_approved_run_executes_and_the_user_saw_what_it_was`
`verified-by: bravebot_agent::exec::the_users_own_environment_still_reaches_a_program`

<a id="RUN-11"></a>
### RUN-11: a run has a wall-clock limit, and reaching it ends the run rather than failing it

**Reaching the limit.** A line of the shape RUN-15 permits is handed to the background at its
limit unless it is run by a delegate or supplied with `stdin_ref`. The handoff [RUN-25](#RUN-25)
describes keeps the same processes, returns the call at once, and tells the planner the line
reached its deadline. Every other line is stopped: its stages are ended at the deadline, and
what they printed before that is collected and returned exactly as it is for a pipeline that ended
by itself, under the label RUN-4 gives it. The stop is reported as structure, a duration on the
result, so a caller says which of the two happened without reading a byte of what was printed.
Collecting after
a stop must be abandonable: a stage can leave a child holding the write end of the pipe, whether the
child left the stage's process group or the stage ended by itself with the child still running, so
the run may not wait on that pipe reaching its end, and keeps whatever had been read by then.

`verified-by: bravebot_agent::exec::a_line_at_its_deadline_goes_on_as_a_job_with_what_it_printed`
`verified-by: bravebot_agent::exec::a_line_with_a_route_is_stopped_by_its_deadline_rather_than_handed_on`
`verified-by: bravebot_agent::exec::a_cancellation_wins_over_a_deadline_handoff`
`verified-by: bravebot_agent::turn::a_run_handed_on_at_its_deadline_is_not_told_as_one_the_person_moved`
`verified-by: bravebot_agent::turn::a_run_handed_on_at_its_deadline_is_read_by_a_look`
`verified-by: bravebot_agent::turn::a_deadline_created_job_is_stopped_by_a_look_in_the_same_turn`

**How a stage is stopped.** On Linux and macOS every stage leads a session of its own, and so a
process group of its own, whether it is confined or not. A stop
asks each stage to end by sending `SIGTERM` to its group, so the programs the stage started are
asked with it, and gives every group the same two seconds to empty, which is how long a program that
undoes what it holds has to do so after the stage itself has gone. Whatever is left of a group after
that is killed with `SIGKILL`. A group is signalled by its number only while its stage has not been
waited for, or, for a stage that exited during the stop, while the group still has a member, since a
member holds the number against reuse. A stage that ended by itself therefore leaves what it started
as it was. A turn that ends with several jobs running reports each of them first, as it would have
without a stop, and then stops them together: every job is asked before any is waited for, and the
jobs share the two seconds. On Windows a stage in a container is killed with every process it
started. A stage that is not confined, which is every stage under sandbox mode `off`, is started
in a job that holds it and what it starts and nothing else, and the job is ended with the stage: a
stop at the deadline or by the person, and the stage being collected after it exited by itself,
each end every program the stage started. The job has no limit and no profile, so the stage has the
access it had without it. This is the one exception to [SANDBOX-22](../sandboxing.md#SANDBOX-22)'s
"`off` starts the stage with no profile", and it is for the lifecycle of the stage only: the
start creates the stage suspended, puts it in the job and then lets it run, so it starts no program
before it is in the job, and a stage that cannot be put in the job is ended before the start
returns and is reported as not started. A line handed to the background keeps the job with the
stage, so the job ends when the background job is stopped or the stage exits. A run stopped at its deadline, or by
the person ([RUN-27](#RUN-27)), is reported with a sentence saying that a stop can leave lock files
or partly written output behind, and that programs the line started may need checking.

`verified-by: bravebot_agent::exec_windows::a_cancelled_stage_ends_the_programs_it_started`
`verified-by: bravebot_agent::exec_windows::a_stage_stopped_at_the_limit_ends_the_programs_it_started`
`verified-by: bravebot_agent::exec_windows::a_stage_that_exits_ends_the_programs_it_left_running`
`verified-by: bravebot_agent::exec_windows::a_stage_in_the_job_still_reads_and_writes_outside_the_session`

**Known cost: a Windows stage that exits ends what it started.** On Linux and macOS a program a
stage left running after the stage exited by itself is left as it was, because the stage's number
may have been given to another process. A job names its members and not a number, so on Windows
the end of the stage ends them, and a program meant to outlive the line that started it is ended
with the line. A program that leaves the job, as a process started by a service does, is not ended.

**Known cost: a stage is not in the session's process group.** A signal sent to the session's
group, such as the `SIGINT` the terminal sends for Ctrl-C at a one-shot run, the `SIGHUP` of a
closed terminal, or the `SIGTERM` that stops a background session, does not reach a stage, and a
session that such a signal ends leaves the stages it was running. A stage the session ends itself, at
the deadline, on a cancellation or when the turn ends, is stopped as above. A stage that ignores the
request holds a stop for the two seconds.

**A stage has no controlling terminal.** Every stage on Linux and macOS is started as the leader of a
session, by `setsid` in the child before it executes the program, and the backend that confines a
stage does it for that stage. The unconfined start does it too, on Linux as on macOS. A stage is
started with either a session or a process group of its own and never both, since `setsid` fails in
a process that already leads a group. A program that opens `/dev/tty` or configures the terminal
therefore gets an error from the open and can exit with it. Without the session, the stage is a
background process group of the terminal and `SIGTTIN` or `SIGTTOU` stops it, which nothing ends
but the deadline, and a background job has none. The cost is that a program that needs the
terminal, such as one that prompts on `/dev/tty`, fails to start its prompt and reads or writes
what the pipeline gave it instead. A program the stage started can still stop itself or be stopped
by a signal sent to it.

**A stage found stopped is ended and reported as stopped.** A stopped process runs nothing and
exits nothing, so waiting for it is waiting for the deadline. The pipeline's wait and a look at a
job each ask the kernel, with `waitid` for a stop alone and without collecting the child's exit,
whether a stage that has not exited is stopped and by which signal. A stage found stopped is ended
as the deadline ends it: its group is sent `SIGTERM` and then `SIGCONT`, because a stopped process
holds `SIGTERM` back until it is continued, and whatever remains after the two seconds is killed.
The result carries the signal and how long the pipeline had run, and the report says the stage was
stopped by that signal and was ended, so the planner does not read it as still running or as having
reached a limit that a longer one would change. Only the leader of a stage is asked, by its own
number and never by its group's, and none is asked once it has been waited for. A program in the
stage's group that is stopped while the leader runs on is not a stop of the stage. This is structure
only: the state of a child the driver started, read from the kernel and compared with nothing the
stage printed, so it does not change the label of the output, which is RUN-4's to decide.

**Why.** The limit is for the program that does not end, and the commonest such program is doing
exactly what was asked: a server told to serve a page serves it, prints as it goes, and never
exits. Returning the failure alone threw that account away and left a program that hung
indistinguishable from one that was working.

A program *meant* to keep running is asked for differently, and [RUN-15](#RUN-15) is how. The limit
is the answer for the program that hangs; applied to a server it meant the only way to start one
was to have it killed at the deadline, with no moment at which it was up and could be used.

**Not a safety property.** A stage that finishes inside the limit is no safer than one that
outstays it, and nothing may be inferred about what a program did from the fact that it stopped in
time. This is a bound on futility: a program that never returns holds the turn open with nothing
to show for it. Being cut short neither raises nor lowers the label on the output, which is
RUN-4's to decide.

`verified-by: bravebot_agent::exec::a_pipeline_stopped_at_the_limit_still_returns_what_it_printed`
`verified-by: bravebot_agent::exec::a_pipeline_that_ends_by_itself_is_not_marked_stopped`
`verified-by: bravebot_agent::exec::a_grandchild_holding_the_pipe_does_not_hang_the_run`
`verified-by: bravebot_agent::exec::a_stage_stopped_at_the_limit_is_asked_to_end_so_it_can_remove_what_it_holds`
`verified-by: bravebot_agent::exec::a_program_the_stage_started_is_ended_with_it_at_the_limit`
`verified-by: bravebot_agent::exec::a_program_the_stage_started_is_given_the_grace_after_the_stage_has_ended`
`verified-by: bravebot_agent::exec::a_stage_that_ignores_the_request_to_end_is_killed_with_what_it_started`
`verified-by: bravebot_agent::exec::what_a_stage_left_running_after_it_ended_by_itself_is_not_signalled`
`verified-by: bravebot_agent::confine::a_confined_stage_stopped_at_the_limit_is_asked_to_end_and_what_it_started_ends_with_it`
`verified-by: bravebot_agent::report::a_stop_says_it_can_leave_files_behind_and_a_run_still_going_does_not`
`verified-by: bravebot_agent::exec::a_stage_cannot_open_the_controlling_terminal`
`verified-by: bravebot_agent::exec::a_stage_stopped_by_a_signal_is_reported_as_stopped_and_ended_before_the_limit`
`verified-by: bravebot_agent::exec::a_stopped_stage_is_continued_so_the_request_to_end_reaches_it`
`verified-by: bravebot_agent::exec::a_stage_that_exited_is_not_reported_stopped_by_a_signal`
`verified-by: bravebot_agent::turn::a_foreground_run_with_a_stage_stopped_by_a_signal_says_so_and_ends_it`

<a id="RUN-12"></a>
### RUN-12: a program is not handed this agent's own credentials

The environment a stage receives is the one this process holds, less the credentials this agent
authenticates to its backend with and with the session's own directory named in it
([TRUST-17](../trust-map.md#TRUST-17)). Every stage, not only the first. Removed rather than
emptied, so a program that distinguishes an unset variable from a blank one sees what a machine that
never held the credential sees. A `NAME=value` the line writes in front of a program does not bring
one of them back: the removal is applied again after the line's own assignments, since the line is
the planner's and not the person's own.

Those credentials are the signing key, its key id, the crash report submission URL
(`BACKTRACE_SUBMIT_URL`, whose path holds the project's submission token), a Bedrock API key
(`AWS_BEARER_TOKEN_BEDROCK`, [BACKEND-77](../backends.md#BACKEND-77)) and the passphrase that opens
an encrypted client key for a mutual-TLS handshake (`BRAVEBOT_CLIENT_KEY_PASSPHRASE`,
[NET-11](../network-egress.md#NET-11)), every variable the `env` of a gateway in
force names as a place its bearer token may live, and every variable `webSearch.env` names as a place
the Brave Search key may live. The gateways in force are the managed layer's where
it states any, otherwise the person's own provider blocks and the Vertex AI service the environment
names, so the set follows the configuration with no second list to keep in step. `webSearch.env` is
read from the person's own settings and the file `--settings` names only, and its names are removed
through the same set the gateways' are. A variable no block and no setting names is the person's own
and stays. The same set is taken off a background job, a hook
([HOOK-4](../hooks.md#HOOK-4)), a language server ([lsp.md](lsp.md)) and the `aws` CLI the
Bedrock backend starts. Reading the token for a request is unaffected: only the programs this agent
starts lose the variable. `run.scrubEnv` remains the person's own list and adds to this set. It is
read from the person's own settings and the file `--settings` names only: a name in it can keep a
restriction off a program as well as a secret from it, so a project or local layer's list is not
read ([BACKEND-24](../backends.md#BACKEND-24)).
`BRAVEBOT_SUBPROCESS_ENV_SCRUB=0` restores every variable, gateway variables included.

**The planner is told what is removed.** The description of `run`, on a turn that offers it, names
the credentials this agent holds, the signing key, its key id, the crash report submission URL, the
Bedrock API key and the client-key passphrase, and says that the variables the
person's settings name as a gateway's token, as a search key or to be withheld are removed as well,
without listing them. It says that a program reporting one of them unset, or failing for want of one, says nothing
about whether the person has set it. Nothing is said where the filtering is switched off. The build
script that bakes the configuration into a binary says the same in its failure. Of the variables it
finds missing it names those `run` removes, as removed if `run` started the build, and none that
`run` leaves alone, so a build started by `run` is not read as a fault on the person's machine.

**Why.** A person approving a run reads the argv, the resolved binary and the directory. The
environment is not among those, so a credential travelling alongside them is granted without having
been seen, and "run `git log`" is approved as an inspection of the repository. A subprocess has no
use for these: a program the planner chose is doing what somebody approved, not authenticating as
this agent.

**Why the planner is told.** A program that reports the signing key unset looks like a gap in the
person's setup, and a planner that cannot tell the removal from a gap reports it as one and
instructs the person to configure what their shell already holds. Every build, test and check that
needs a removed variable then fails for a reason nothing in the planner's context explains.

**Why only the fixed names are listed.** The five names are the same for everyone and fixed in
the source. The other names are strings from a settings file: an entry in a provider's `env` is
free-form and can be a key pasted into the wrong field, and `run.scrubEnv` is a string the person
chose. Listing them would send a person's mistake to the model provider with every
request and put a string its author chose in the planner's context, so such variables are removed
from the program and said to exist without being named.

**The rest of the environment stays, and that is not an oversight.** `run aws s3 ls` and `run gh pr
list` are ordinary requests, and no rule matching variable names can tell one of those from an
exfiltration. Withholding by guesswork would trade a claim that holds exactly for one that mostly
holds. What a person is told is the truth about the remainder: a profile bounds files and not the
environment ([SANDBOX-16](#SANDBOX-16)), and the prompt says what the profile is where the turn
confines a run and that there is none where it does not. A person who wants a name of their own withheld may
list it, and a list of names can only ever take something away. That list is read once when the
process starts, so editing it applies to the next session rather than to a run already in flight. An
entry in it may be a pattern over variable names ([RUN-28](#RUN-28)). What a `run` line's steps are
started without is worked out once for the line, and the same list is what the policy judges the line
with ([CMDLINE-8](command-line.md#CMDLINE-8)) and what every step of it, a background job's
included, is started without, so a settings file edited while the line is judged or run does not start
a step with a name the line was judged without.

**Not a confinement mechanism, and it must not be read as one.** A program that reaches the network
is unpoliced, so it can send anything it can read, which is what its profile
reaches ([SANDBOX-18](#SANDBOX-18)): on Linux and macOS the machine except the credential table
([SANDBOX-12](#SANDBOX-12)), so a token file a tool reads by name is one it can send, and on Windows the workspace and what
its plan names, and not a file or a credential of the user's own that it does not. Those requests are the program's own and do not pass the gate in
[network-egress.md](../network-egress.md), which governs what this process sends rather than what a
program it started sends. What closes here is the narrow part of the gap, the credentials a person
could not have been shown at the prompt and had no way to withhold. The rest of what they hand over is
still handed over. Nothing is established about what the program then does, and the label on the
output is unaffected.

A line a person typed themselves is not this, and keeps the whole environment: it is meant to behave
as their own terminal does, and nothing else about it is gated either.

`verified-by: bravebot_agent::exec::this_agents_own_credentials_do_not_reach_a_program_it_runs`
`verified-by: bravebot_agent::exec::no_stage_of_a_pipeline_sees_this_agents_credentials`
`verified-by: bravebot_agent::exec::every_step_is_started_without_the_names_its_caller_gave_for_the_line`
`verified-by: bravebot_agent::exec::a_substitution_is_started_without_the_names_its_caller_gave_for_the_line`
`verified-by: bravebot_agent::exec::the_users_own_environment_still_reaches_a_program`
`verified-by: bravebot_agent::exec::the_plumbing_a_program_needs_is_still_inherited`
`verified-by: bravebot_agent::exec::the_filtering_can_be_switched_off_by_its_documented_spelling_only`
`verified-by: bravebot_agent::exec::a_line_a_person_typed_keeps_the_credentials_a_program_the_planner_chose_loses`
`verified-by: bravebot_agent::exec::a_line_a_person_typed_keeps_a_gateways_environment_token_the_planner_loses`
`verified-by: bravebot_config::scrub::this_agents_credentials_are_withheld_without_being_configured`
`verified-by: bravebot_config::scrub::the_crash_report_address_is_withheld_without_being_configured`
`verified-by: bravebot_config::scrub::nothing_of_the_users_own_is_withheld_by_guesswork`
`verified-by: bravebot_config::scrub::a_name_from_the_settings_file_is_withheld_as_well`
`verified-by: bravebot_config::scrub::the_variables_a_provider_block_names_are_withheld`
`verified-by: bravebot_config::scrub::a_variable_no_provider_block_names_is_not_withheld`
`verified-by: bravebot_config::scrub::a_variable_several_blocks_name_is_withheld_once`
`verified-by: bravebot_config::scrub::a_gateway_variable_is_one_of_this_agents_own`
`verified-by: bravebot_config::lib::a_gateway_blocks_token_variables_are_the_ones_it_reads`
`verified-by: bravebot_config::lib::a_managed_gateway_block_decides_which_variables_are_gateway_tokens`
`verified-by: bravebot_config::lib::google_api_key_is_a_gateway_token_only_while_vertex_is_configured`
`verified-by: bravebot_config::lib::the_azure_key_variable_is_a_gateway_token_wherever_the_service_is_configured`
`verified-by: bravebot_agent::exec::a_gateways_environment_token_does_not_reach_a_program_it_runs`
`verified-by: bravebot_agent::exec::no_stage_of_a_pipeline_sees_a_gateways_environment_token`
`verified-by: bravebot_agent::exec::a_steps_own_assignment_of_a_withheld_name_does_not_reach_that_step`
`verified-by: bravebot_agent::exec::a_background_steps_own_assignment_of_a_withheld_name_does_not_reach_that_step`
`verified-by: bravebot_lsp::server::a_server_is_not_handed_the_names_it_is_told_to_withhold`
`verified-by: bravebot_agent::exec::a_background_job_is_not_handed_a_gateways_environment_token`
`verified-by: bravebot_agent::exec::a_variable_no_provider_block_names_still_reaches_a_program`
`verified-by: bravebot_agent::exec::a_variable_web_search_env_names_does_not_reach_a_program_it_runs`
`verified-by: bravebot_agent::exec::a_steps_own_assignment_of_a_search_key_variable_does_not_reach_that_step`
`verified-by: bravebot_config::lib::the_variables_the_search_key_is_read_from_are_withheld_like_a_gateways`
`verified-by: bravebot_config::settings::the_variables_web_search_env_names_are_withheld_from_a_program`
`verified-by: bravebot_agent::exec::switching_the_filtering_off_restores_a_gateways_environment_token`
`verified-by: bravebot_agent::hooks::a_hook_is_not_handed_a_gateways_environment_token`
`verified-by: bravebot_agent::lsp::a_language_server_is_not_handed_a_gateways_environment_token`
`verified-by: bravebot_agent::tools::tests::arguments::run_names_its_own_credentials_and_says_what_an_unset_report_means`
`verified-by: bravebot_agent::tools::tests::arguments::only_the_run_description_is_given_the_statement_and_after_what_it_said`
`verified-by: bravebot_agent::tools::tests::arguments::a_turn_whose_filtering_is_off_says_nothing_of_a_removal`
`verified-by: bravebot_agent::tools::tests::arguments::a_list_without_run_is_given_no_statement`
`verified-by: bravebot_agent::withheld_variables::the_planner_is_told_the_fixed_credentials_and_no_string_a_settings_file_wrote`
`verified-by: bravebot_config::settings::a_checkout_adds_nothing_to_the_names_kept_from_a_program`
`verified-by: bravebot_config::settings::the_file_named_on_the_command_line_may_add_to_the_names_kept_from_a_program`
`verified-by: bravebot_config::scrub::the_credentials_told_to_the_planner_are_the_fixed_ones`
`verified-by: bravebot_agent::turn::a_turn_tells_the_planner_which_variables_run_removes`
`verified-by: bravebot_config::build_script::a_build_missing_the_withheld_credentials_says_run_removes_them`
`verified-by: bravebot_config::build_script::a_build_missing_only_a_variable_run_leaves_alone_does_not_blame_run`
`verified-by: bravebot_config::build_script::a_build_names_only_the_missing_variables_run_removes`

<a id="RUN-13"></a>
### RUN-13: the caller is told how the run ended, whichever way the label went

Every result carries the driver's sentence about how the run ended, said from the exit codes and
the clock: that it exited 0, which stages did not and with what code, or that it outstayed the
limit and was stopped. It stands in front of what the program printed, and it is there in the same
words where the output is quarantined and the caller holds a reference to it instead.

A stage a signal ended is told by the signal's number and, where the system the program ran on
names it, the name: `step 1 was ended by signal 9 (SIGKILL)`. A stage with no exit code and no
signal, which is one whose status could not be read, is told as `step 1 ended without an exit
code`, since a signal that was not read is not one to name. The number is the one the system
reported for the stage and the name is looked up from it, so neither holds a byte the program
printed. A command substitution a signal ended is refused with the same words.

A step that `SIGPIPE` ended is not one of those stages when a later step of the same pipeline
exited 0: the next step closed its input, as `producer | head` does, and a shell would report the
last step. The sentence says the run exited 0 and that the step stopped because the next step closed
its input, the run counts as having succeeded wherever the exit codes decide that, and no
confinement sentence follows. A step ended by `SIGPIPE` with no later step that exited 0, and a step
ended by any other signal, is still a failed stage. Each pipeline of a line joined with `;`, `&&` or
`||` is judged on its own steps. The decision is read from the exit codes and signals and the
steps' places, never from what a step printed.

The steps of the left side of a `||` that did not exit zero are handled when the right side then ran
and ended well: the line went on after them on purpose, as `printenv NAME || true` does. The
sentence says the run exited 0 and names those steps, as in `It exited 0. step 1 exited 1 and the
line went on after ||.`, and no confinement sentence follows. A step handled that way is still a
step that exited non-zero, so the link, the written-file and failed-command records read it as
failed. A left side of `;` or `&&` is never handled, a right side that also failed leaves both sides
named as failures (`false || false`), and a failure later in the line is named as one beside the
handled step (`false || true ; false`). The layout is recorded by the driver as it runs the parts of
the line, from which parts ran and how they ended. In a chain such as `a || b || c` the left side
of each `||` is every part before it, so a `c` that ended well handles a failed `a` and a failed
`b`. A step closed by the next step of its pipeline stays closed inside a handled pipeline, and is
not named. A `background: true` line is one pipeline with no join, so a job has no handled step.

On a turn that confines the programs `run` starts, a result with a step that did not exit zero
adds the sentence [SANDBOX-19](../sandboxing.md#SANDBOX-19) describes, after this one.

A failed stage the compiler started Python with `-P` for ([CMDLINE-18](command-line.md#CMDLINE-18))
adds a sentence saying so, between the account of the failure and the confinement sentence. It is
chosen from the plan's marks and the stage's exit code, so it is said for any non-zero exit of that
stage and never from what the stage printed. A job reported at the end of a turn, at a later look, or
by `job_output` is told the same way as a run in the foreground.

**A failed read of an output pipe is said.** Where a read of a stream's pipe failed, so that what was
read is only part of what the program printed, the sentence says that the output is incomplete,
which stream (standard output or standard error) and how many bytes of it were read, and it still
says how the run ended in the same words as above. The exit codes and signals are read apart from the
pipes and are the same whether a read failed or not, and the run is judged by them either way. The
sentence is never "It exited 0." standing alone as though the output were whole. It holds no byte the
program printed and no text of the error: the failure is a fact the driver observed on the pipe. A
run whose pipes were read to their end carries no notice that its output is incomplete. The line
the person watching reads says the output is incomplete too ([OUTPUT-1](read-output.md#OUTPUT-1)
says what that does to reading it). A substitution whose standard output could not be read to its
end fails, so the line does not run on a value the program did not finish printing.

**Why.** A program's own bytes do not say whether it did what it was asked. A test run prints much
the same lines whether it passed or failed, a command that fails silently prints nothing at all,
and a caller left to infer the verdict from the output either re-runs everything or believes
whatever the last line implies. It stands in front of the output because a build log's verdict is
not always in the lines a reader gets to.

**Why it holds for quarantined output.** The exit status is structure and not content, exactly as a
line count is: it was read off the process and never out of a byte the program printed, so telling
a planner about it puts nothing in its context that a program chose. Withholding it would leave the
one case where the output is least useful, a reference the planner may not read, as the one case
where it also cannot tell success from failure.

`verified-by: bravebot_agent::turn::the_planner_is_told_how_a_run_it_may_read_ended`
`verified-by: bravebot_agent::turn::the_planner_is_told_how_a_run_it_may_not_read_ended`
`verified-by: bravebot_agent::turn::a_line_whose_failed_stage_is_followed_by_one_that_worked_is_told_which_failed`
`verified-by: bravebot_agent::turn::a_step_closed_by_head_is_told_as_an_ending_that_exited_zero`
`verified-by: bravebot_agent::turn::a_step_killed_beside_head_is_still_told_as_a_failure`
`verified-by: bravebot_agent::exec::a_stage_ended_by_sigpipe_behind_head_counts_as_closed_and_the_run_succeeded`
`verified-by: bravebot_agent::exec::only_sigpipe_with_a_later_stage_that_exited_zero_is_forgiven`
`verified-by: bravebot_agent::exec::a_background_stage_ended_by_sigpipe_behind_head_is_closed`
`verified-by: bravebot_agent::exec::only_the_failed_left_side_of_an_or_that_went_on_well_is_marked_handled`
`verified-by: bravebot_agent::exec::a_chain_of_ors_marks_every_failed_part_before_the_one_that_ended_well`
`verified-by: bravebot_agent::exec::a_closed_stage_inside_a_handled_pipeline_keeps_its_closed_mark`
`verified-by: bravebot_agent::tools::tests::failed_run_lines::a_closed_step_in_a_handled_pipeline_is_not_named_beside_the_failed_one`
`verified-by: bravebot_agent::exec::a_failed_read_is_recorded_beside_the_end_of_the_stream`
`verified-by: bravebot_agent::exec::a_stream_read_to_its_end_is_complete`
`verified-by: bravebot_agent::exec::an_interrupted_read_is_asked_again`
`verified-by: bravebot_agent::exec::a_drain_still_reading_is_not_reported_failed`
`verified-by: bravebot_agent::exec::captures_are_told_together`
`verified-by: bravebot_agent::exec::a_failed_stderr_read_does_not_fail_stdout`
`verified-by: bravebot_agent::turn::a_foreground_run_whose_stderr_pipe_read_failed_is_not_read_as_the_whole`
`verified-by: bravebot_agent::turn::a_job_whose_stderr_pipe_read_failed_is_not_read_as_the_whole_from_its_look`
`verified-by: bravebot_agent::exec::a_substitution_whose_output_could_not_be_read_to_the_end_fails_and_the_line_does_not_run`
`verified-by: bravebot_agent::report::a_run_read_to_its_end_carries_no_incomplete_notice`
`verified-by: bravebot_agent::report::a_failed_capture_is_described_as_incomplete_and_keeps_how_the_run_ended`
`verified-by: bravebot_agent::report::the_summary_of_a_failed_capture_says_so`
`verified-by: bravebot_agent::tools::tests::arguments::a_background_line_joined_with_or_is_refused_so_no_job_has_a_handled_step`
`verified-by: bravebot_agent::turn::a_failure_the_line_went_on_after_with_or_is_told_as_handled_and_another_is_not`
`verified-by: bravebot_agent::tools::tests::failed_run_lines::a_step_the_line_went_on_after_with_or_is_told_as_handled_without_confinement`
`verified-by: bravebot_agent::tools::tests::failed_run_lines::a_failure_beside_a_handled_step_is_still_told_as_a_failure`
`verified-by: bravebot_agent::tools::tests::failed_run_lines::a_step_closed_by_the_next_is_not_a_failure_and_another_kill_beside_it_is`
`verified-by: bravebot_agent::turn::the_process_listing_sentence_follows_the_account_of_the_ending_whether_or_not_the_output_is_shown`
`verified-by: bravebot_agent::tools::tests::failed_run_lines::each_failed_step_is_named_by_its_place_and_how_it_ended`
`verified-by: bravebot_agent::tools::tests::failed_run_lines::a_signal_with_no_name_is_told_by_its_number_alone`
`verified-by: bravebot_agent::turn::a_job_output_call_names_the_signal_that_ended_a_finished_job`
`verified-by: bravebot_agent::exec::a_substitution_ended_by_a_signal_is_refused_naming_the_signal`
`verified-by: bravebot_agent::turn::a_failed_python_the_driver_started_with_p_is_told_so_and_a_failed_other_line_is_not`
`verified-by: bravebot_agent::tools::tests::job_looks::a_failed_background_python_is_told_the_driver_started_it_with_p`

<a id="RUN-14"></a>
### RUN-14: a quarantined result says what would lift the quarantine

Where the output could not be shown, the planner is also told how to see this result and how to
stop being asked: it calls `read_output` with the reference, and a person vouching for every stage
of the exact command makes what it prints visible from then on. It is also pointed at `read_file`
for a file. Each of these names is said only where the turn's list holds the tool
([TOOL-6](tool-surface.md#TOOL-6)): `read_output` for the reference, `spawn_processor` for working
with the output, `read_file` for a file, `spawn_agent` for the sentence about a delegate below.
Where the list holds none of them the planner is told only that the quarantine is about the command
and not about running programs, and the vouching sentence, which names no tool, where a person is
asked about runs and no record stops the asking. Where the
mode answers runs without asking, as bypassing permissions does with or without screening, the
vouching sentence is left out of such a turn's run and job results and of the account of an ended
job, and they say instead that what was printed cannot be shown in this turn, since no prompt is
drawn and a run the mode approved vouches for no program
([MODE-4](../permission-modes.md#MODE-4)). Who answers a `read_output` call is a fact about the session, so it is said once, in the
`read_output` description, and not in each result (below). Only where a command produced the result: a quarantined read carries no advice about
`read_output` or about vouching for a command nobody ran. The advice about vouching is left out where
a record already stops the asking for that exact line ([RUN-19](#RUN-19)), since no prompt will
return there for a person to answer, and `read_output` is then the whole of what is said.

**A delegate does not lift it.** Where the list holds `spawn_agent`, every quarantined result a
command produced also says that a delegate is quarantined exactly as the planner is
([DELEGATE-1](../delegation.md#DELEGATE-1)), so delegating the run does not make what it printed
readable. The sentence names no tool: the reference's own description already names
`spawn_processor` wherever the list holds it, and the sentence does not repeat it. The sentence carries no
vouching advice, so it adds none where a record stops the asking or where no vouch stops an asking,
and it names no mode. A job's result is worded by the same advice, so it carries the sentence too.
The account the turn gives of an ended job carries the same sentence. Without it, delegating the
rerun looks like a way round the quarantine, but the delegate is handed the same reference and
cannot read it either.

**Who answers is stated once, in the description.** The `read_output` description is built for each
request from the session as it stands, so a mode the person changes in the middle of a turn is what
the next request says, and it is the same words a result would otherwise repeat. Where a person is
asked, it says the user sees the output and decides, and if they agree it comes back as text the
planner can read. A result's advice then holds only what is true of that result: the reference, the
vouching advice where a record does not already stop the asking, that `read: true` did not return the
output, and that git ran. The description is sent with every request, so changing it costs the prompt cache
the tool block, once, when the mode changes.

Where permissions are bypassed with no screening asked for, nobody is shown what `read_output`
releases ([MODE-4](../permission-modes.md#MODE-4)), and a run the mode approved vouches for no
program, so no vouch stops an asking that does not happen. The description says that `read_output`
hands the output back as text the planner can read, and the vouching advice is left out of every
result. On a run's result, `read: true` returns it in the result that ran it
([RUN-22](#RUN-22)), and on a look at a job, `read: true` returns that slice in the look's result.
The account the turn gives of an ended job returns it where the job's latest look passed
`read: true`. Of the tools whose release is read_output's, `read` is an argument of `run` and `job_output`. None of it names the mode, as no mode but plan mode is named to the planner
([MODE-3](../permission-modes.md#MODE-3)): a model told nobody is watching has been handed a reason
to be bolder.

Where screening is asked for ([CHECK-11](../vetting.md#CHECK-11)), in any mode, a check's word
answers `read_output` whenever it is `safe` ([CHECK-12](../vetting.md#CHECK-12)), so the user is not
shown that output and a vouch stops no asking. A word that is not `safe` puts the output to the user
where permissions are asked and keeps it back where they are bypassed, so `read_output` is not a sure
yes either. The planner is told that `read_output` hands the output back as text it can read, or
reports that it was kept back, in the description and not in a result, and nothing of what decided
which, as [CHECK-9](../vetting.md#CHECK-9) requires. The words are the same in every mode, so they
say nothing of which one it is in. A `read` is answered there with the same check
([RUN-22](#RUN-22)): when the word is `safe` the output comes back in the result that ran it, and
when it is not, or the check could not be made, the result of a run or of a look at a job for a call
that passed `read: true` says it did not return the output and that `read_output` is the way to see
it. A call that did not pass it is told nothing of `read`, and neither is the account the turn gives
of an ended job. None of it
names the mode or a check, and none of it is said to a turn that was not offered `read_output`
([ADDRESS-7](../addressing-a-definition.md#ADDRESS-7)), which has no such tool to be pointed at.

**Why.** [RUN-4](#RUN-4) is about who answered for the command, not about programs being
unreadable, and a planner that reads it the second way stops running them. One did: told once that
`sed` on a source file could not be shown to it, it spent the rest of a session reading files
singly through `read_file`. It never called `read_output`, which exists for this and would have
answered it in one call, and it never asked the user to vouch for anything either. That cost it the
batching it had been using and cost them a turn that produced nothing. The same sentence was added
to a quarantined *read* for the same reason, and the run path never got it.

**Why the screened case is worded apart.** Told that the user is shown the output and decides, where
a check releases it and nobody is shown anything, a planner takes the reference to be out of its
reach until a prompt returns, and none does. In a mode that asks, a prompt returns only for a word
that is not `safe`, so the claim is false for every output the check finds nothing in. Told that
`read_output` always hands the output back, it is told something false whenever the check objects.
Saying that the output comes back or is kept back is true on both branches and gives the planner
nothing about what decided, which is what [CHECK-9](../vetting.md#CHECK-9) keeps from it. A `read`
that returned nothing and was not remarked on leaves a call that looks like a quarantined result with
no explanation, and the planner repeats the call with `read: true` to try to see the output.

**This changes no label.** What is said is what [RUN-7](#RUN-7) already provides for, and saying it
is not inferring it: the planner still cannot vouch for anything, and a person still answers.

The description of `vet_content` is built the same way, for each request, from the same condition,
with its own three wordings ([VET-5](vet-content.md#VET-5)).

`verified-by: bravebot_agent::turn::the_read_output_description_says_who_answers_for_the_session`
`verified-by: bravebot_agent::turn::the_vet_content_description_says_who_answers_for_the_session`
`verified-by: bravebot_agent::turn::the_vet_content_description_follows_a_mode_changed_between_requests`
`verified-by: bravebot_agent::turn::a_quarantined_run_says_what_would_make_it_visible`
`verified-by: bravebot_agent::turn::a_quarantined_run_where_a_check_answers_for_the_person_does_not_say_a_user_decides`
`verified-by: bravebot_agent::turn::a_read_asked_for_where_a_check_objects_is_said_not_to_have_returned_the_output`
`verified-by: bravebot_agent::turn::a_quarantined_run_where_a_person_is_still_asked_still_offers_the_vouch`
`verified-by: bravebot_agent::turn::what_a_job_printed_leaves_who_answers_to_the_description_where_a_check_answers_for_the_person`
`verified-by: bravebot_agent::turn::what_an_ended_job_printed_leaves_who_answers_to_the_description_where_a_check_answers_for_the_person`
`verified-by: bravebot_agent::turn::what_an_ended_job_from_a_remembered_line_where_a_check_answers_leaves_who_answers_to_the_description`
`verified-by: bravebot_agent::turn::a_quarantined_result_from_a_remembered_line_where_a_check_answers_leaves_who_answers_to_the_description`
`verified-by: bravebot_agent::turn::a_turn_left_without_read_output_is_not_pointed_at_it_where_a_check_answers`
`verified-by: bravebot_agent::turn::a_quarantined_read_says_nothing_about_vouching_for_a_command`
`verified-by: bravebot_agent::turn::a_quarantined_result_from_a_remembered_line_says_nothing_about_vouching`
`verified-by: bravebot_agent::turn::an_unscreened_unattended_run_that_does_not_ask_to_read_hands_back_a_reference_and_says_how_to`
`verified-by: bravebot_agent::turn::what_a_job_printed_says_how_to_read_it_where_nobody_is_asked`
`verified-by: bravebot_agent::turn::what_an_ended_job_printed_says_how_to_read_it_where_nobody_is_asked`
`verified-by: bravebot_agent::turn::sentences::a_check_answering_says_the_output_was_not_returned_only_for_a_run_or_a_look_that_asked`
`verified-by: bravebot_agent::turn::what_an_ended_job_printed_says_how_to_stop_being_asked`
`verified-by: bravebot_agent::turn::what_an_ended_job_from_a_remembered_line_printed_says_nothing_about_vouching`
`verified-by: bravebot_agent::turn::the_process_listing_sentence_follows_the_account_of_the_ending_whether_or_not_the_output_is_shown`
`verified-by: bravebot_agent::turn::sentences::a_list_holding_every_tool_reads_the_text_it_always_did`
`verified-by: bravebot_agent::turn::sentences::a_list_without_read_output_is_not_pointed_at_it_in_any_arm`
`verified-by: bravebot_agent::turn::sentences::a_list_without_read_file_is_not_pointed_at_it`
`verified-by: bravebot_agent::turn::sentences::a_quarantined_run_says_a_delegate_cannot_read_what_it_printed_either`
`verified-by: bravebot_agent::turn::sentences::the_delegate_sentence_follows_the_list`
`verified-by: bravebot_agent::turn::what_an_ended_job_printed_says_a_delegate_cannot_read_it_either`
`verified-by: bravebot_agent::turn::a_quarantined_run_result_names_no_tool_the_definition_was_not_offered`
`verified-by: bravebot_agent::turn::what_an_ended_job_printed_names_no_tool_the_definition_was_not_offered`
`verified-by: bravebot_agent::turn::sentences::a_list_without_read_output_is_not_told_of_vouching_where_the_mode_answers_runs`
`verified-by: bravebot_agent::turn::a_turn_left_without_read_output_is_not_told_of_vouching_where_permissions_are_bypassed`
`verified-by: bravebot_agent::turn::what_an_ended_job_printed_is_not_told_of_vouching_where_permissions_are_bypassed`
`verified-by: bravebot_agent::tools::tests::tool_descriptions::the_run_description_on_watching_names_only_the_tools_the_list_holds`
`verified-by: bravebot_agent::tools::tests::tool_descriptions::the_run_read_argument_names_read_output_only_where_the_list_holds_it`

<a id="RUN-15"></a>
### RUN-15: a pipeline may be left running, and what started it ends it

`background: true` starts the line and does not wait for it, handing back a job name. The name is
the driver's own, minted here and looked up in this module's own map, so it is trusted and public
and the planner may use it as routing. `job_output` hands back a slice of what the job printed since
the previous look, with the number of lines of the job's output that begin in the slice, the number the
first of them has, and the references of the earlier looks,
says whether the job has ended, and kills it on request. A look that passes `read: true` hands the
slice back as text where the mode or a check answers, and the account the turn gives of an ended job
is handed back the same way where that job's latest look passed it ([RUN-22](#RUN-22)).

**A look is drawn with the job's command.** The line a person reads for a `job_output` call is the
job's name and the line the person approved for it, drawn as a `run` command is (first line, and
nothing at all for a line that declares a credential), so a wait says what it is waiting for and not
only `job:1`. The name is read through the gate every planner argument is read through, since finding
the job is a comparison against the planner's words. A name that is no job of the turn is drawn as it
was typed. A session read back off disk has no jobs, so its looks are drawn with the name alone.

`verified-by: bravebot_agent::turn::a_look_at_a_job_is_drawn_with_the_command_the_job_runs`
`verified-by: bravebot_agent::turn::a_look_at_a_vouched_job_has_its_colour_codes_taken_out_and_counted`
`verified-by: bravebot_agent::turn::the_account_of_an_ended_job_has_its_colour_codes_taken_out_and_counted`

Every gate is the one a foreground run passes, at the same point and in the same order: the rules,
the person's approval, and the label the output will carry are all settled before anything starts.
Being left running is not a reason to ask for less.

**One pipeline, and no redirection.** A line with `&&` or `||` decides where to go next by waiting
on the part before it, and nothing waits here; a redirection names a destination the background has
no reader for. Both are refused rather than half-honoured, and so is a redirection that opens no
file: what a background run cannot honour is a route, whether or not it names one. A redirection
inside a `$(...)` assignment value ([CMDLINE-17](command-line.md#CMDLINE-17)) is a route of the line:
the checks made when a destination is opened are not made for a job, so the line is refused.

**The turn owns it, or the session does.** Dropping the handle stops the pipeline as
[RUN-11](#RUN-11) stops one at its deadline. A one-shot run, an incognito session and a delegate own
their jobs per turn, so a job cannot outlive the turn that started one: a background program still
running after its turn ended would be an effect nobody is watching, nobody is being asked about, and
nobody can stop. An interactive session in the terminal
interface owns them instead, so a job survives the end of its turn and is killed when the session
ends, when `/clear` begins another conversation, or when the person stops it. `/branch` is none of
these: the copy is the same process, so a job started before it keeps running with the profile it
started under ([SANDBOX-22](../sandboxing.md#SANDBOX-22)) and is listed and stopped from the copy.
The copy forgets the reach and host answers the job started with ([PROMPT-8](../prompting.md#PROMPT-8)),
so a `run` started in the copy is asked about them again, while the programs vouched for come across
with the record ([RUN-9](#RUN-9)) and are not asked about
`verified-by: bravebot_tui::app::tests::sessions_rewinding::a_branch_keeps_what_the_record_holds_and_forgets_the_rest`.
That test pins the answers the copy keeps and forgets. No test starts a job and then branches, so
no test covers a job surviving `/branch`.

**What makes that watched.** The person can see a job between turns, on the hint line and in the
rows of [RUN-26](#RUN-26), and stop it with `/jobs stop` ([RUN-27](#RUN-27)), which is carried out
at once when no turn is there to read it. The planner cannot see a job it has no record of, so the
first round of each turn tells it, in the driver's own words, which jobs are still running and
under which names: names the driver minted and a count of seconds read off a clock, nothing a job
printed. A job that ended between turns is told as any finish is ([CMDLINE-14](command-line.md#CMDLINE-14)),
at that same first round. A job's name is never reused within a session. What the planner is told
when a job starts says which of the two rules holds, so it does not promise a later look it will
not get. It also says that each look returns what arrived since the previous look and that the
output before it stays in the references of the earlier looks, and the reminder of the jobs still
running says the same. Lines are counted for the whole life of the job, across every look and the
account of its end, so the numbering a result states does not restart at each look. A line is counted
once, by the look that holds its first byte, whatever byte a look happens to cut at: the next look
begins with the rest of a line the previous one cut and counts no line for it. A result states this
in the same words for every look and inserts the count of lines that begin in the slice and the number
the first of them has, so no sentence is chosen by a count or by where a look cut. A last line with no
newline counts as soon as its first byte
arrives. Lines are counted in each pipe's own bytes, so the `standard error:` label and the newline
that joins the two streams are not lines of the job. The count is of lines handed over, and the
screen's own view of unread output does not move it.

**Known cost: a signal skips the cleanup.** A job is killed by dropping its handle, so a session
that ends by returning ends its jobs, and one that is killed by a signal does not run the drop. A
job kept past its turn is exposed to that for the length of the session, where a turn's job was
exposed only for the length of the turn. Ending jobs on a terminal hangup needs the process to
handle the signal, which no code here does yet.

**A job has no terminal to be stopped by.** Each stage is started in a session of its own with no
controlling terminal ([RUN-11](#RUN-11)), so a program that opens or configures the terminal gets an
error and can exit, where a stage in a background group of the terminal would be stopped by
`SIGTTIN` or `SIGTTOU` for as long as the job lived, since a job has no deadline. A stage that is
stopped by a signal anyway is found by a look, reported as stopped and ended
([RUN-17](#RUN-17)). That report is the state of a child the driver started, read from the kernel,
and the output of the job keeps the label its plan was given ([RUN-16](#RUN-16)) whether it was
stopped or not.

**Ended means the account is complete.** A job is reported as ended once every step has exited and
every pipe has reached its end, which are not the same moment: a step can print and exit with its
output still in the pipe, unread. A caller told a job ended stops asking, so reporting it at the
first of the two hands over an account missing its last lines and nothing ever hands over the rest.
Waiting for the pipes is bounded, and one a step's own child is still holding is abandoned exactly
as [RUN-11](#RUN-11) abandons it: what had been read by then is kept, and a pipeline whose steps
have all exited is never reported as still running.

**Why.** A program meant to keep running is what [RUN-11](#RUN-11)'s limit cannot serve. Its own
rationale names the case: a server told to serve serves, prints as it goes, and never exits. Waiting
for one and killing it at the limit leaves no moment at which it is up and can be used, so the turn
that started a server could never talk to it.

**A delegate's number is not a job name.** A delegate is numbered `d1`
([DELEGATE-14](../delegation.md#DELEGATE-14)), and how it ended reaches the planner without being
asked for, before the turn answers ([DELEGATE-17](../delegation.md#DELEGATE-17)). `job_output`
reads no output of one and stops none of its jobs. A name that is the number of a delegate this run
started that is still working is answered with the driver's counts of how far it has got, and
`kill` on it asks it to stop ([DELEGATE-67](../delegation.md#DELEGATE-67)), and send holds advice for it ([DELEGATE-71](../delegation.md#DELEGATE-71)). A name that is no job
but is the number of a delegate this run
started whose thread has ended is answered as a delegate and not a job: the planner is told it named a delegate, and that a message saying the
delegate has finished or did not finish reaches it on its own. It is also told that with only
delegates left it ends the round with one line naming what is outstanding, and that the turn asks
it again no later than when as many of the delegates of the `spawn_agent` call that started that
delegate have reported as its `wake_after` asked for, one where the call gave no count and all of
them where it asked for more than it started, while the delegates still working keep working
([DELEGATE-17](../delegation.md#DELEGATE-17)), which holds the count to the number the call started. "No later than" leaves room for the
other wakes that clause lists. The answer is the same whether that
message has come yet or not, since nothing the tool can see says which. "No such job" would read as
a fact about the delegate. The name is compared with the numbers the kernel minted, as it is with
the job names the driver minted.

`verified-by: bravebot_agent::exec::a_stage_cannot_open_the_controlling_terminal`
`verified-by: bravebot_agent::exec::a_stage_that_exited_is_not_reported_stopped_by_a_signal`
`verified-by: bravebot_agent::exec::a_background_pipeline_reports_what_it_printed_while_it_is_still_running`
`verified-by: bravebot_agent::exec::a_background_pipeline_that_finishes_says_so_and_reports_its_code`
`verified-by: bravebot_agent::exec::a_background_pipeline_reported_as_ended_has_all_of_its_output`
`verified-by: bravebot_agent::exec::a_killed_background_pipeline_keeps_what_it_printed`
`verified-by: bravebot_agent::exec::background_stages_are_chained_so_one_feeds_the_next`
`verified-by: bravebot_agent::exec::dropping_a_background_pipeline_kills_it`
`verified-by: bravebot_agent::exec::killing_a_background_job_ends_what_its_stage_started`
`verified-by: bravebot_agent::tools::tests::job_looks::jobs_that_ignore_the_request_to_end_share_one_grace_at_the_turns_end`
`verified-by: bravebot_agent::exec::a_background_pipeline_with_missing_resolutions_does_not_start`
`verified-by: bravebot_agent::turn::a_job_a_session_keeps_is_running_in_the_next_turn_and_ends_with_the_session`
`verified-by: bravebot_agent::turn::a_delegate_handed_the_sessions_jobs_ends_what_it_starts_with_its_own_turn`
`verified-by: bravebot_tui::state::tests::a_kept_job_is_still_running_and_listed_in_the_next_turn`
`verified-by: bravebot_tui::state::tests::a_kept_jobs_session_lists_only_what_is_still_running_in_the_next_turn`
`verified-by: bravebot_tui::state::tests::clearing_the_session_empties_the_job_list_and_goes_on_keeping_jobs`
`verified-by: bravebot_tui::kept_jobs_tests::clearing_the_session_ends_the_program_a_kept_job_was_running`
`verified-by: bravebot_tui::kept_jobs_tests::the_clear_command_ends_the_program_a_kept_job_was_running`
`verified-by: bravebot_agent::turn::a_job_whose_finish_is_told_is_not_named_as_running_in_the_open_loops`
`verified-by: bravebot_tui::app::tests::remainder::an_incognito_session_keeps_no_jobs_between_turns`
`verified-by: bravebot_agent::turn::a_background_server_is_still_running_when_the_next_call_is_made`
`verified-by: bravebot_agent::turn::a_background_command_must_be_one_pipeline`
`verified-by: bravebot_agent::turn::a_background_line_is_refused_for_any_redirection_it_carries`
`verified-by: bravebot_agent::tools::tests::arguments::a_background_line_whose_substitution_writes_through_a_link_into_the_stores_is_refused`
`verified-by: bravebot_agent::tools::tests::arguments::a_background_line_whose_substitution_reads_the_stores_through_a_link_is_refused`
`verified-by: bravebot_agent::tools::tests::arguments::a_background_line_whose_substitution_redirects_a_script_s_output_is_refused`
`verified-by: bravebot_agent::tools::tests::arguments::a_delegates_background_line_with_a_redirection_in_a_substitution_is_refused`
`verified-by: bravebot_agent::tools::tests::arguments::a_background_line_whose_substitution_has_no_redirection_still_starts`
`verified-by: bravebot_core::command::a_route_inside_a_substitution_is_a_route_of_the_line`
`verified-by: bravebot_agent::turn::a_refused_background_run_starts_nothing`
`verified-by: bravebot_agent::turn::asking_about_a_job_that_does_not_exist_says_so`
`verified-by: bravebot_agent::turn::a_job_output_call_naming_a_delegate_says_its_report_arrives_on_its_own`
`verified-by: bravebot_agent::turn::a_planner_can_see_how_far_a_delegate_has_got_and_stop_it`
`verified-by: bravebot_core::policy::the_delegates_a_run_started_are_the_numbers_it_minted`
`verified-by: bravebot_agent::tools::tests::job_looks::a_look_counts_the_lines_the_job_has_handed_over_across_looks`
`verified-by: bravebot_agent::tools::tests::job_looks::a_line_cut_between_two_looks_is_counted_once`
`verified-by: bravebot_agent::tools::tests::job_looks::the_sentence_beside_a_look_is_the_same_words_for_every_count`
`verified-by: bravebot_agent::tools::tests::job_looks::a_look_with_no_trailing_newline_counts_its_last_line_and_the_next_look_does_not_again`
`verified-by: bravebot_agent::tools::tests::job_looks::standard_error_between_looks_does_not_shift_the_next_start`
`verified-by: bravebot_agent::tools::tests::job_looks::the_notes_that_start_a_job_say_each_look_is_a_slice`
`verified-by: bravebot_agent::tools::tests::job_looks::a_look_recorded_against_a_job_that_is_not_held_is_dropped`

<a id="RUN-16"></a>
### RUN-16: what a background job printed keeps the label its plan was given

The label is fixed by [RUN-4](#RUN-4) when the job starts and kept with it, rather than worked out
again when the output is read. Each look reports a slice: the bytes the job printed since the
previous look, with the count of lines that begin in it. A look that passes `read: true` is
quarantined under this label first and then released by `read_output`'s path where the mode or a
check answers ([RUN-22](#RUN-22)), so `read` does not change the label the job started with.

**Why the label is kept rather than recomputed.** What a person has vouched for can change during a
turn, and a pipeline started before that must not have its output relabelled because of it. A second
derivation of the same thing is a second answer waiting to disagree with the one the trail recorded.

Reporting a slice is bookkeeping about how much has been handed over, never a comparison of
what was printed: nothing here reads a byte of it.

`verified-by: bravebot_agent::turn::what_a_background_job_printed_is_quarantined_like_any_other_output`
`verified-by: bravebot_agent::exec::a_background_pipeline_does_not_see_this_agents_credentials`
`verified-by: bravebot_agent::turn::a_job_keeps_the_label_it_started_with_when_the_program_is_vouched_for_afterwards`
`verified-by: bravebot_agent::turn::a_job_slice_asked_to_be_read_has_its_colour_codes_taken_out_and_counted`

<a id="RUN-17"></a>
### RUN-17: a look at a job may wait for it, inside the turn that owns it

`job_output` takes `wait_seconds`, and a call that gives it comes back at the first of five things:
output arriving that the caller has not been handed, the job ending, the wait running out, the turn
being cancelled, or a line the person typed that the turn is waiting to take. Which of the five it was
is not reported separately. The answer says how many new lines there are, whether the job has ended,
and how long the wait actually lasted, so a wait that a line ended reads like a short wait that ran
out: the job is still running and the time waited is under what was asked for.

**A line the person typed ends a wait.** Every wait `job_output` makes ends within one tick of a line
being in the turn's queue that the turn may take ([INPUT-10](../terminal-input.md#INPUT-10)), with the
job left running and the turn not stopped. The round then reaches its boundary, the turn takes the
line there as it takes any, and the planner's next request holds it. Without this a line typed during
a ten-minute wait is held for the whole of it and the person has to stop the turn to be heard, which
ends the wait and the turn together. A line already waiting when the call is made ends the wait at
its first pass, so each `job_output` call of a round that has a line waiting comes back at once. A
line that is a command, and every line behind a command, is held back from the turn and does not end
it. A delegate takes no line, so a line the person types does not end a delegate's wait. The turn
asks its confirmer once for a handle that says whether such a line is there, as it does to cut a
request, and the wait reads that flag the way it reads a stop. It is a fact about the queue and never
about the words typed, which the wait does not see.

**A wait that output does not end.** `job_output` also takes `until_exit`, a boolean that is only
accepted with `wait_seconds` beside it, which then bounds the wait. A call that gives both comes
back at the first of five things: the job ending, the wait running out, the turn being cancelled, a
stop the person asks for on any job of the turn ([RUN-27](#RUN-27)), or a line the person typed, as
above. Output arriving does not end
it, including output that is already there, unseen, when the call is made. What it hands back is
what the job printed since the previous look, in one answer, under the label the job has and cut to
the output cap as any look's is, so output that is quarantined comes back as one reference to that
slice and not to all the job has printed. A call that also passes `read: true` gets that slice as
text where the mode or a check releases it ([RUN-22](#RUN-22)), and the reference otherwise. The
result says the reference holds what the job printed
since the previous look (since the job started, for the first look), states how many lines of the
job's whole output begin in the slice and the number the first of them has, says that a line a look
cuts is counted by the look that holds its first byte and that the next look begins with the rest of
it (RUN-15 gives the counting rule), and lists every earlier look at the job by its reference, in the
order they were made, so a line printed before the slice is in one of those. The list is not capped:
it holds one reference for each earlier look that was kept apart. The first look lists
none, and a look never lists its own reference. Where the output is shown to the planner as text
there is no reference to name, so the result lists none. The count, the first number and the list are
counts and names the driver minted, and nothing the job printed is in them. The words of the sentence
are the same for every look; only the count, the number of the first line and the references change.
`until_exit` given as anything but a boolean, as `true` with no `wait_seconds`, or as `true` beside
`kill` is refused. A flag that is quietly ignored hands back the output-ended wait the caller did
not ask for, a flag that quietly chose its own bound would hand back a window nobody asked about,
and a `kill` is carried out after the wait, so beside this flag it would be held back by the whole
bound. `false` is the same as leaving it out.

**Why `until_exit` exists.** A job that prints more often than a round takes ends every output-ended
wait at its next line, so a build that prints a line per crate costs one planner round per look, and
where its output is quarantined one `read_output` call per look as well, and a job that is printing
when the call is made never lets the wait last at all. A caller that only needs the result of such a
job has no other way to ask for it in one call.

**Between one second and the cache bound, and a value outside that is refused.** The bound is ten
minutes at most, and is held under the prompt cache lifetime in force: 270 seconds where the settings
chose `5m` or nothing, and 600 where they chose `1h` ([BACKEND-27](../backends.md#BACKEND-27)). The
request after a wait that outlasts the lifetime finds the cached conversation gone, writes all of it
again and reads none, which is the dearest request a session makes, so a wait longer than the
lifetime is not offered. The 30 seconds under the lifetime leave room for the request to be sent.
The bound is set from the person's `promptCacheTtl` by the caller that read the settings and never
from what a job printed. A planner that wants a longer window calls again. [RUN-11](#RUN-11)'s
deadline is clamped instead, and the difference is what a caller can tell afterwards. A run whose
deadline was shortened still ends, and the answer says how long it took, so nothing is hidden. A wait
that was shortened comes back with silence, and silence carries no length: a caller that asked about
five minutes and was quietly given one reads the same nothing either way and reports it as five
minutes of nothing. The refusal names the bound in force and says why it is there, so a planner told
'between 1 and 270' also learns the next call is the way to keep watching.

**The bound is the wait's own, not the deadline's.** A deadline bounds how long a pipeline may
run; a wait bounds how long one look may sit watching one. Deciding that a build may take longer is
not deciding that a single look may sit there longer, and a wait bounded by whatever the deadline
bounds would move whenever that decision was made. Both of the wait's numbers are quoted to the
planner, in the tool's description and in the refusal, so they are pinned to what a caller is told
rather than to each other. A foreground `run` deadline of five minutes or more has the same cost
after it, so the description of `deadline_seconds` says so and points at `background: true` with
shorter waits. The deadline itself is not changed by the lifetime. The wait `schedule_next` sets
is not bounded by it: that tool quotes the lifetime less the same 30 seconds and what a longer wait
costs ([SCHED-7](schedule-next.md#SCHED-7)).

**The window is named, to the planner and not only on a screen.** A wait that ends early because
output arrived is otherwise indistinguishable from one that sat out its bound, so the answer says how
many seconds were spent, and says that nothing is watching now. Without it, nothing new is read as a
standing account of the job rather than as an account of some seconds of it. It is said as structure
on the result, beside the exit codes and the clock, because the words a person watching reads reach a
screen and stop there.

**A job still running is reported as running and not as stopped.** [RUN-11](#RUN-11)'s stop is
something that happened to a pipeline; a look is not. Reporting a look at a live job the way a
deadline is reported tells the planner the job is over, which is exactly the wrong thing to tell one
that is waiting for the job to print again.

**A job a stage of which is stopped by a signal is reported as stopped and is ended.** A stage that a
terminal or a signal has stopped runs nothing and exits nothing, and a background job has no
deadline, so a look that reported it as running would report it so for as long as anybody asked. A
wait ends when a step that has not exited is found stopped, as it does when the steps exit. The look
that finds one ends the job as the person's stop ends it ([RUN-27](#RUN-27)), before the output is
taken, so what is handed over is all it printed. The answer says the stage was stopped by the signal,
named where it is one that stops a process, and that the job was ended, so the planner does not wait
on it or retry with a longer limit. Every later look says the same. The end is reported once: the
turn's own look between rounds ([CMDLINE-14](command-line.md#CMDLINE-14)) and a look by the
planner do not each report it. A foreground run that finds a stage stopped says the same and ends,
instead of running to its deadline ([RUN-11](#RUN-11)). The state is read from the kernel for a stage
the driver started, and no byte the job printed is read or compared to find it.

**A job that has ended is reported by the codes its steps exited with.** Not as having succeeded, and
not as whatever the look then did to it. A caller that waited for a build to finish and was told it
exited zero reports a red build as green, and where the output is quarantined that one sentence is the
whole account of the build the planner ever gets. The codes are structure this driver kept about a
pipeline it started, so saying them reads nothing of what was printed.

**A wait stays inside the turn.** A wait is a way to spend part of one turn watching, not a way to
be told about something later, and the tool says so where it offers it. Where [RUN-15](#RUN-15)
leaves the job running past the turn it is still there to look at in the next one, but the wait
itself ends with this turn. Watching that has to survive a turn is [loop.md](../loop.md).

**Nothing of the output is read.** Both things the wait watches are counts this driver kept about a
pipeline it started: how many bytes have arrived, and which steps have exited. That is the
bookkeeping [RUN-16](#RUN-16) already provides for, and the byte count is only ever compared against
itself. A program does therefore decide when a wait returns by choosing when to print, which is
exactly what a caller asking to be told about new output asked for, and the bytes themselves still
reach anybody only under the label the plan was given. A wait with `until_exit` does not compare a
byte count either: it asks which steps have exited and what the clock says, so a program cannot
end it by printing. The flag for a typed line is kept by the queue that holds the lines, and the wait
reads only whether it is set.

**What is new is counted per pipe.** A pipeline has one pipe for its standard output and one for each
stage's standard error, and what a look hands back composes them with the output first. A single
offset into that composition is therefore wrong the moment a line arrives on standard output after
something has printed on standard error: every byte of the error text moves further along, the offset
names a place in the middle of text the caller was already shown, and the bytes it was waiting for sit
before that place and are never handed over at all. One offset per pipe, and each pipe compared
against itself. A character the pipe has only half delivered is held back until the rest of it
arrives, rather than handed over as a replacement character that the real one would then never
replace.

**The token is checked every pass, and no pass blocks.** A bound of several minutes and a person
who has changed their mind are the whole reason: cancelling should not mean sitting through the rest
of somebody else's `tail -f`. Checking often is only worth as much as the longest pass, so nothing
inside a pass waits on anything. In particular a wait asks only whether the steps have exited, and
does not also give the pipes their moment to catch up with them: that moment belongs to the look that
settles the final account, is spent after the wait has returned, and is outside the bound. Spending it
inside would carry a wait past the seconds it was given and would sit there without looking at the
token.

**Why.** Without a wait, watching a job costs a whole turn per look. The planner calls `job_output`,
is told nothing has happened, has to answer, and is asked the same question again, so a program that
prints once a minute costs a round trip a minute and the user reads a running commentary of nothing.
It is also what a bounded "tell me when this changes" needs in order to be answerable at all: one
call that covers a window, rather than a snapshot the planner is tempted to report as an answer about
the window.

`verified-by: bravebot_agent::exec::waiting_for_more_returns_when_the_job_prints_rather_than_at_the_bound`
`verified-by: bravebot_agent::exec::waiting_for_more_returns_at_once_on_output_that_landed_since_the_last_look`
`verified-by: bravebot_agent::exec::waiting_for_more_lasts_its_bound_where_a_job_that_has_printed_says_nothing_further`
`verified-by: bravebot_agent::exec::waiting_for_more_returns_when_the_job_ends_without_printing`
`verified-by: bravebot_agent::exec::a_cancelled_wait_for_more_comes_back_without_waiting_out_its_bound`
`verified-by: bravebot_agent::exec::waiting_for_exit_is_not_ended_by_the_output_of_a_job_that_keeps_printing`
`verified-by: bravebot_agent::exec::waiting_for_exit_lasts_its_bound_where_the_job_keeps_running_and_printing`
`verified-by: bravebot_agent::exec::a_cancelled_wait_for_exit_comes_back_without_waiting_out_its_bound`
`verified-by: bravebot_agent::exec::a_wait_for_exit_comes_back_when_the_person_asks_to_stop_any_job_of_the_turn`
`verified-by: bravebot_agent::exec::a_wait_for_exit_comes_back_when_a_line_arrives_for_the_turn`
`verified-by: bravebot_agent::exec::a_wait_for_more_comes_back_when_a_line_arrives_for_the_turn`
`verified-by: bravebot_agent::exec::a_wait_for_exit_begun_with_a_line_already_waiting_comes_back_at_once`
`verified-by: bravebot_agent::exec::a_wait_for_exit_is_not_ended_by_a_line_the_turn_may_not_take`
`verified-by: bravebot_agent::exec::a_wait_for_exit_lasts_its_bound_again_after_the_line_was_taken`
`verified-by: bravebot_agent::turn::a_line_typed_during_a_job_output_wait_ends_it_and_reaches_the_planner_in_the_next_request`
`verified-by: bravebot_agent::turn::a_line_typed_during_a_delegates_job_output_wait_does_not_end_it`
`verified-by: bravebot_agent::exec::what_arrived_on_one_pipe_is_not_reported_as_what_arrived_on_the_other`
`verified-by: bravebot_agent::exec::a_character_split_across_two_pipe_reads_is_handed_over_whole`
`verified-by: bravebot_agent::tools::tests::job_output_waits::a_job_output_wait_outside_the_bounds_is_refused_rather_than_shortened`
`verified-by: bravebot_agent::tools::tests::job_output_waits::the_longest_wait_follows_the_cache_lifetime_chosen`
`verified-by: bravebot_agent::tools::tests::job_output_waits::the_descriptions_quote_the_wait_in_force_and_its_cache_cost`
`verified-by: bravebot_agent::tools::tests::job_output_waits::job_output_offers_a_bounded_wait_rather_than_only_a_snapshot`
`verified-by: bravebot_agent::tools::tests::job_output_waits::until_exit_is_a_boolean_that_needs_a_wait_and_no_kill_beside_it`
`verified-by: bravebot_agent::tools::tests::job_output_waits::job_output_offers_a_wait_that_output_does_not_end`
`verified-by: bravebot_agent::report::a_look_that_waited_is_described_with_both_the_window_and_the_warning`
`verified-by: bravebot_agent::report::one_second_is_described_in_the_singular`
`verified-by: bravebot_agent::tools::tests::job_output_waits::job_output_says_its_wait_stays_inside_the_turn`
`verified-by: bravebot_agent::turn::one_job_output_call_that_waits_is_handed_output_arriving_after_it_was_made`
`verified-by: bravebot_agent::turn::one_job_output_call_that_waits_for_the_exit_is_handed_all_that_a_chatty_job_printed`
`verified-by: bravebot_agent::turn::a_look_at_a_job_says_it_is_a_slice_with_its_line_range_and_names_the_earlier_looks`
`verified-by: bravebot_agent::turn::the_earlier_looks_a_look_lists_are_exactly_the_ones_before_it`
`verified-by: bravebot_agent::turn::looks_at_a_job_shown_as_text_list_no_earlier_references`
`verified-by: bravebot_agent::turn::a_job_output_call_asking_for_the_exit_says_how_long_it_watched_a_job_still_printing`
`verified-by: bravebot_agent::turn::a_job_output_call_asking_for_the_exit_in_a_way_it_cannot_honour_is_refused_without_waiting`
`verified-by: bravebot_agent::turn::a_look_at_a_job_stopped_by_a_signal_says_so_ends_it_and_reports_the_end_once`
`verified-by: bravebot_agent::turn::a_job_stopped_by_a_signal_is_reported_between_rounds_once`
`verified-by: bravebot_agent::exec::a_background_job_with_a_stopped_stage_says_which_signal_and_is_ended_by_a_kill`
`verified-by: bravebot_agent::report::a_stage_stopped_by_a_signal_is_not_described_as_running_or_as_out_of_time`
`verified-by: bravebot_agent::turn::a_job_output_call_reports_the_code_a_finished_job_exited_with`
`verified-by: bravebot_agent::report::a_look_that_waited_says_nothing_is_watching_the_job_now`
`verified-by: bravebot_agent::tools::tests::run_and_read_file_text::job_output_says_its_wait_ends_with_the_turn`

<a id="RUN-18"></a>
### RUN-18: the tool's own description routes a request to watch something to the skill that says which of two techniques

`run`'s description must say that a request to watch something, or to be told when it changes, is
answered by loading the built-in skill `watching` ([SKILL-22](../skills.md#SKILL-22)) before the
first look, because a file and a program are watched by different means. The skill's body says the
rest. It must say that the request is first a question about **what** is being watched. A file takes
no command at all: `read_file` hands back a change token and the technique is comparing one look's
token with the next's, per [read-file.md](read-file.md#READ-7). A program's own output is watched
with `run`, with `background: true` and then `job_output` with `wait_seconds`, per
[RUN-17](#RUN-17). Neither reaches past the turn by itself: a background job is killed when the turn
ends, and comparing a token needs a later look. So the body must say to take the first look now,
and that where the later look comes from depends on the turn, which `read_file`'s description says
([READ-6](read-file.md#READ-6)): a turn that can arrange one arranges it itself rather than telling
somebody to, inside a loop the next tick is the next look, a line the person typed while the
session's own loop, goal or standing watch is live is told which of the three starts the next turn
and what it looks at, and a turn nothing will ask again says plainly that no later look is coming.
It names no tool that arranges a look, since the body is the
same in every turn and `schedule_next` is offered in some turns only. And where the request is to
watch something or to be told when it changes, and no further look has been scheduled, the answer
says so. That sentence opens with the condition, and the body must say that any other request gets
no sentence about a later look.

Where the turn cannot load the skill, because its catalogue does not hold it (a definition's
`skills:` line left it out), holds a skill of the person's or the project's under that name in its
place, or its list does not hold `load_skill`, `run`'s description carries the
paragraph itself in place of the sentence that names the skill, naming `read_file` and `job_output`
only where the list holds each ([TOOL-6](tool-surface.md#TOOL-6)).

**Why a skill and not the description.** A paragraph in `run`'s description would be sent on
every request of every turn, and it is read only in a turn asked to watch something. The sentence
that names the skill is the part a planner needs before its first call, and costs one `load_skill`
round in the turns that need the rest.

**Why the file branch names no command.** The recipe this clause first shipped was `tail -f`, and it
was wrong twice over. It is not in the read-proven table, so every watch of a file cost an approval
the planner had no reason to expect, and it reports appends only, so a file truncated or replaced
under it looked untouched. A planner that reached for it anyway wrote its own poller instead, which
the command-line grammar refused. The token needs no command, no approval, and no program whose
output would come back quarantined.

**A turn already inside a loop is the third case.** There the next look is the next tick, so such a
turn reports what this tick saw and leaves the rest to the next one, and arranges nothing. Without
that a tick schedules a second look on top of the one its loop is already taking. The skill's body
says so, and `read_file`'s description says it to a turn that is a tick ([READ-6](read-file.md#READ-6)).

**A line the person typed under the session's own loop, goal or watch is a fourth case.** The
session drops the wait such a turn would ask for, so it is offered no `schedule_next`, but the live
loop, goal or watch does start another turn. `read_file`'s description says which one, says that this turn
does not set the wait, and does not say that nothing will ask again. Under a loop or a watch it has
the turn take this look and not wait in the foreground for the look the loop or the watch takes.
A turn told that nothing will ask again tells the person no later look is coming while the
session's loop is about to take one, and waits in the foreground in place of that look.

**The window, never a time of day.** The body must have the answer name the window it watched,
or the looks it compared, rather than date either, and must say why: the planner has no clock. It is told today's date and told not
to ask a program for the time, so an instruction to say when it looked is an invitation to invent an
hour, which is worse than the sample it was reporting. The minutes a delegate's notice gives
([DELEGATE-9](../delegation.md#DELEGATE-9)) are durations and not a time of day, so they do not change this.

**Why a clause about wording.** A tool's description is the only instruction the planner reliably
reads, so wording that changes behaviour is behaviour; [command-line.md](command-line.md) states that
generally. This one has its own case. Asked to say when a file changed, a session read
the file once, reported what it held, and left nothing watching; asked again, it read again and said
there was no change. Both techniques already existed, and the sentence carrying the bounded one was
about servers, so nothing joined a request to watch to either of them.

**And why the turn arranges the next look rather than the person.** This clause used to have the
description say that a loop was the person's to start and hand over the line to type, because at the
time it was. Both attempts at that sentence failed in the same place. The first named the command and
an interval, and a session that had taken a correct baseline told somebody to type `/loop 10s`, which
starts nothing: an interval with no request after it is not a line, so the command refused it. The
second handed over the whole line and was still an answer that ends in homework for whoever asked the
question. What the planner can do now is arrange the look itself, and a description that told it to ask
instead would be describing the worse of the two.

**Which is not the same as doing nothing.** Scheduling the next look is the end of the answer and not
the whole of it. Wording that offered a bounded branch and a loop branch, with no default for a request
that named no bound, sent an open-ended one to the branch that requires no work: asked to say when a
file changed, a session replied that a loop would be needed and made no tool call at all. That is a
worse answer than the single read this pair of clauses set out to correct, because the person was left
without even the file. Hence the first look happens in the turn that was asked.

`verified-by: bravebot_agent::tools::tests::run_and_read_file_text::the_run_description_routes_a_watch_request_to_one_of_the_two_techniques`
`verified-by: bravebot_agent::skills::the_watching_skill_is_listed_and_carries_the_two_techniques`
`verified-by: bravebot_agent::deferred_tools::the_first_request_routes_a_watch_request_to_a_skill_it_lists`
`verified-by: bravebot_agent::deferred_tools::a_skill_of_the_persons_own_named_watching_does_not_take_the_route`
`verified-by: bravebot_agent::tools::tests::tool_descriptions::the_run_description_on_watching_names_only_the_tools_the_list_holds`
`verified-by: bravebot_agent::tools::tests::run_and_read_file_text::no_further_look_is_reported_only_for_a_request_to_watch_or_be_told_of_a_change`
`verified-by: bravebot_agent::tools::tests::run_and_read_file_text::a_turn_nothing_asks_again_announces_no_later_look_only_for_a_watch_request`
`verified-by: bravebot_agent::tools::tests::run_and_read_file_text::what_a_watch_request_is_told_about_the_next_look_matches_what_this_turn_can_arrange`

<a id="RUN-19"></a>
### RUN-19: a prompt may record its answer past the session, and it stops only the asking

The run prompt offers a third answer, which outlives the session:

```
  y run it    a always this session    r remember it    n don't    ctrl-c stop the turn
```

`r` records this exact command line where the things that outlive a session are kept, under
`~/.bravebot`, beside the record of the session itself and keyed by the same directory
([state-directory.md](../state-directory.md), [sessions.md](../sessions.md)). Every session begun in
that directory honours what it holds, and the session that wrote it honours it from that moment. It
is consulted where a run prompt would otherwise be drawn rather than read once at the start, so a
line recorded a minute ago in another session is covered by this one, and a session with nobody to
put a prompt to consults nothing. A session that moves its working directory is answered by the
record for where it moved to and no longer by the one for where it was, because what `make check`
does depends on the tree it runs in and the person answered about one tree. The prompt shows what
would be recorded and where, because that is the whole of the grant and a person cannot endorse a
record they were not shown. Where a table in the source lists the line, a fourth key, `s`, records the
named group of lines the line is in, each with one number left free; that is the one exception to
"this exact command line", and [RUN-20](#RUN-20) states it. Everything below about what is recorded,
where, and when `r` is withheld holds for `s` unchanged, except the sentences naming the line and
the number.

The row relabels `a` so that both lifetimes can be read off the screen, and it replaces
[RUN-7](#RUN-7)'s row wherever a run prompt is drawn, including the prompts that offer no `r`. What
`a` grants is unchanged. A bare `always` left on those prompts would be the one word this
relabelling exists to stop meaning two things, read by a person who has met the longer lifetime
elsewhere.

**What is recorded is the line, not text a pattern could be read out of.** The stage as it was
approved: the program's name, the binary that name resolved to, the path that started it
([RUN-2](#RUN-2)), the argument list as it was given with each argument its own field, every
environment assignment the line carried with each name and each value its own field, and where its
output was sent. A later line is covered when every one of those is the same and the name still
resolves to the same binary by the same path, and in no other case. The name is
recorded as well as the binary because a name is what the person read, and a second name for the same
binary is a line they have not seen; [RUN-8](#RUN-8) is what keeps a name from carrying the coverage
on its own. Nothing in the record has a spelling that means "any text", so no key at this prompt can
reach a second line, which is [RUN-20](#RUN-20). A pipeline records every stage and is covered only
where every stage is, the same requirement [RUN-8](#RUN-8) makes of a vouch.

**The fields nobody would think to key on are the ones this turns on.** Sending the errors somewhere
else makes a different line, for the reason [RUN-6](#RUN-6) gives about a redirection being in
neither the program nor the arguments: a record made while two streams were merged would otherwise
cover the same program with them apart. Setting a variable makes a different line for a sharper
reason. An assignment decides what a program loads and reads before its own arguments are looked at,
which is why the hand-audited table refuses to prove a line carrying one
([command-line.md](command-line.md)), so a record that left it out would cover the line the person
read with anything at all put in front of it. A vouch is keyed the same way, on the program's two
paths, the exact arguments, where its streams go and the tree ([RUN-8](#RUN-8)), so a vouched entry
made at a line that merged its streams does not cover the same program with them apart, and an entry
made at a line that discarded its output does not cover the line that prints it. The key of an entry
once left the routes out, and a vouched entry then covered the same program with its two streams
merged.

**The assignment is in the key and still cannot be recorded, and that is not a contradiction.** A
line carrying one is asked about before this record is reached ([RUN-8](#RUN-8)), so an entry holding
one would stop no later prompt, and `r` is not offered for such a line: a key that records something
answering nothing is a key that promises what the next session will not keep. The field stays in the
key so that the file cannot be made to say otherwise. It is read from the home directory, and an
entry arriving with an assignment left out of it, from a hand edit or from a version that keyed on
less, would cover the line a person answered about with anything at all put in front of it. Keying on
it makes that entry cover nothing rather than cover too much.

**A path in the record is the path's own bytes, and an entry holding a rendering covers nothing.** The
binary a name resolved to and the tree the line ran in are both paths, and a path read out of this file
next month is read by a build that need not be the one that wrote it. So it has the assignment's
problem in a sharper form: an entry arriving from a hand edit or from a version that recorded a
rendering names every binary whose path renders that way ([RUN-8](#RUN-8)), while the run spawns the
one the line named. Such an entry covers nothing, which puts the line back to a prompt exactly as a
record nobody had written would. Nothing this build writes is refused when read back, because a path
with no spelling as text is written as bytes, and so is one that genuinely holds the character a
rendering uses. The tree matters here for a second reason: the file's own name is lossy, so two trees
can share a record, and the path written into each entry is the only thing that tells them apart.

**Why a record rather than a rule in a settings file.** A rule is matched against the program's name
and its arguments in a language where a character means "any text", so an argument containing that
character would grant the family this clause exists to refuse. A field per argument has neither
problem, and it can hold the binary the name resolved to, which a rule has no way to say.

**It grants the first of [RUN-7](#RUN-7)'s two things and never the second.** A covered line runs
unasked, side effects and all, and what it prints carries the label [RUN-4](#RUN-4) gives it, which is
untrusted and private. A person who wants what a command prints to be readable presses `a`, which is
a vouch and is RUN-7's.

**Why the key does not also vouch for the line in the session it was pressed in.** It could: the
person is present, so the assertion [RUN-7](#RUN-7)'s second half rests on is theirs to make, and the
entry would die with the session as every other one does. It is not done because one key would then
grant two things of different lifetimes, which is the reading the relabelled row exists to prevent,
and because it would lift the cost below for one session while leaving it in every later one. `a` is
the key that decides a label and this one is the key that decides a lifetime.

**The two records are separate, and a label is decided from the session's own.** What this one holds
answers whether to ask and nothing else, while the vouched list answers both questions. One list
serving both would make a covered line's output trusted on the strength of a keypress from a session
that has ended, and that is an assertion only a person who is present can make.

**Why the second could not last even though the person read this exact line.** RUN-7's second half is
an assertion about the thing that ran, made by somebody looking at it. A record read next month is
read on behalf of a person who is not looking, and the file at the recorded path may no longer be the
file they answered about. Recording the path narrows what may have changed to one binary replaced in
place, which is enough to keep the asking honest and not enough to carry an assertion about output.

**Which of the three things this could have weakened gives way: none of them.** The vouched list keeps
its key, its lifetime and its emptiness at the start of a session ([RUN-8](#RUN-8),
[RUN-9](#RUN-9)), because this record is not an entry in it and nothing here widens one. The trust map
is neither read nor written, so nothing about which paths are reachable moves. A durable grant is
usually refused on the ground that trust assumed from silence is not trust granted, and there is no
silence here: the person was asked, and the key they pressed is the one that says how long its answer
lasts. What lasts is the asking, which carries no trust, and that is why nothing had to give way to
let it. The clause that does change is elsewhere: how many standing grants there are, and which of
them a fresh session in the same directory reads, is [prompting.md](../prompting.md)'s, and this
record is a third one.

**It is read only where a prompt could be drawn, which is less than somebody reading one.** A
one-shot run and a session whose channel has closed read no record at all, so a one-shot run puts a
covered line where it puts every other one. The record is read through the session it was answered
in, and that same session is what reads the scopes and keys a `/reach` answer keeps for a line, which
are a person's to give ([SANDBOX-26](../sandboxing.md#SANDBOX-26)); a run with nobody to ask reads
neither. A line meant to run in a one-shot run is allowed with an `allow` rule
([CLI-1](../cli.md#CLI-1)).

The boundary is the prompt and not the person, and the difference is where this is at its most
exposed. A tick of a loop, a round of a goal and a delegate's own step each draw their prompts to a
live session, so each reads the record and each runs a covered line without stopping, and a loop left
open overnight is a session where a prompt could have been drawn and nobody was there to read it
([loop.md](../loop.md) says what that costs). Somebody who presses `r` and then leaves a loop running
has granted more than somebody who presses it and stays. The line could not be drawn at the person
instead, because that would mean asking what a screen nobody is in front of would have said.

**A rule the person wrote in advance still decides.** A deny rule refuses a covered line outright and
an ask rule puts it back to them, because this record answers only where nothing they wrote already
does and a keypress must not overturn a standing instruction to be asked. So `r` is not offered where
such a rule matches the line, and one written afterwards takes the line back.

**Where `r` is not offered.** At a prompt for a run that releases private data, for the reason `a` is
not offered there ([RUN-6](#RUN-6)). At a prompt for a run fed a `stdin_ref`, whatever the reference's
label, for the reason RUN-6 gives: the record holds the line and not the reference, so a line
remembered fed one page would run unasked in a later session fed another. Where the line names a file to write, and where it would run
anywhere but the workspace root, which takes in a line naming a directory
([CMDLINE-12](command-line.md#CMDLINE-12)) and a session with no root known: those are asked about
whatever is recorded, so the key would stop no prompt. Where the line writes an assignment in front of
a program, which is asked about whatever is recorded for the same reason and which `a` is not offered
for either ([RUN-8](#RUN-8)). `a` is not offered for a line that writes either, and
[RUN-6](#RUN-6) gives the reason: the entry would hold no destination, so the only line it could
cover is this one with the redirection gone. In a session that adds
nothing to `~/.bravebot`, which keeps a closed list of
what still reaches the filesystem and this is not on it ([incognito.md](../incognito.md)). In a
session answering every permission question without asking anybody, which draws no run prompt for a
key to reach: were one drawn, a record saying somebody chose to remember a line they were never shown
would be a standing permission nobody granted, which is the reason that mode adds nothing to the
vouched list either. Enter reaches no standing key, and declining or Ctrl-C records nothing, which is
what [prompting.md](../prompting.md) requires of every standing grant. Each of these refusals is made
twice, once where the prompt is drawn and again where a keypress is acted on, for the reason RUN-6
gives.

**A delegate's prompt may record a line, and nothing has to be handed back.** A delegate's prompts
reach the same person the session's own do ([permission-modes.md](../permission-modes.md)), and what
that person answers inside a delegate is already a decision about their own machine rather than the
delegate's ([delegation.md](../delegation.md)). The vouched list has to travel back out of a delegate
because it lives in the run, and this record does not, because it is a file every session begun in
that directory reads at the moment it would draw a prompt: a line recorded inside a delegate holds for
the turn that spawned it and for the next session, with no copy seeded and no difference collected.
The cost is that a delegate cannot be handed a narrower view of the record than the turn above it has,
and that a turn running ten of them has ten writers of one file, which is what an entry added rather
than a record rewritten is for. It is also the one thing two delegates share:
[DELEGATE-15](../delegation.md#DELEGATE-15) keeps each of them from seeing the other's conversation,
quarantine and vouched list, and this record is none of those, so a line one of them recorded stops
the asking in the next.

**No second question about the write.** Writing the record is a write, and every other write is put to
a person. This one is not, because the person pressed the key with the line and the place on the
screen, and asking again would collect a second answer for one decision. It is not a write any of
those gates governs either: it lands where what outlives a session lands, with the mode everything
there is written with ([state-directory.md](../state-directory.md)). What goes into it is the argument
list they read, trusted and public before it reaches any gate, so no byte a program printed reaches
the file. An entry is added rather than the record rewritten, so two sessions open in one directory
cannot lose each other's answers.

**It is read back with what put it there.** `/status` lists what is covered and says of each line
or scope whether this session's own answer covered it or an earlier session's did, and where the list is
shortened it says how many of each it left out. The two lifetimes are the point: a person deciding
whether to press `r` again, or whether to delete something, cannot tell from a flat list which
answers they are still carrying from last week. The reading also says where the record is, because
deleting a line from it is the way back.

**The cost that matters most: a covered line is only as good as the tree it runs in.** `make check`
runs what the makefile in that tree has come to say, and `npm test` what its `package.json` has, so a
covered line does whatever the file it takes its work from now says. A vouch has the same property
and the session bounds it, where this record is bounded only by somebody deleting the line, in a
session that may be ticking a loop nobody is reading. The write
that changed such a file was itself put to a person, except in the mode that accepts edits without
asking, where it was not. Which programs take what they run from a file in the tree is what the
hand-audited table ([command-line.md](command-line.md)) knows and what this key does not consult, so
pressing `r` is a decision about the tree as much as about the command.

**Other known costs.** A binary replaced in place at the recorded path is covered without anybody
being asked again, which is a longer exposure than a session's and is what the answer lasting costs.
A `git switch` that rewrites a file the line takes its work from is covered the same way.
Steps that were each answered for separately are not covered as a line when they are recombined:
this record compares the whole line, joins included, so a pipeline or a `&&` of two remembered
steps is not covered by it
`verified-by: bravebot_core::remembered::how_the_steps_are_joined_is_part_of_the_line`.
The vouched list of the session that gave the yes is keyed by step ([RUN-8](#RUN-8)), and `a` or `r`
adds each step of the line to it, so in that session steps answered for one at a time run unasked
in any pipeline, order or join that holds only vouched steps
`verified-by: bravebot_core::policy::steps_vouched_for_one_at_a_time_are_covered_when_recombined`.
A line holding a step that was not vouched for is still asked about
`verified-by: bravebot_core::policy::an_unvouched_step_in_a_recombined_line_is_still_asked_about`.
A directory removed and made again at the same path is covered by what was recorded for the one
before it, since an entry names its directory by path and holds nothing that identifies the
directory standing there, where the startup answer holds its identity
([TRUST-23](../trust-map.md#TRUST-23)). A
covered line is never put to that person again, so it can no longer be vouched for and its output
stays quarantined: `read_output` still puts one result to them where no screening is asked for,
which is [RUN-14](#RUN-14)'s advice, and the way back is to delete the line. The record is keyed by
a directory, so a person working in two clones of one repository answers in each, and a session
begun in a subdirectory is a different
directory from the one above it. That key is a directory's name with every character outside a small
set mapped to `-`, which is lossy, so two directories whose names reduce to the same one are answered
by one record. A name longer than 200 bytes is cut and ends in a digest of the path, so two such
directories are told apart ([TRUST-23](../trust-map.md#TRUST-23)). [sessions.md](../sessions.md)
records the same cost of the session store, where it takes a person resuming another directory's
session to reach it, and here it takes only a session begun in either. And a line whose arguments
differ every time is not helped at all, which
[RUN-20](#RUN-20) is the answer to.

`verified-by: bravebot_core::remembered::the_line_that_was_recorded_is_covered`
`verified-by: bravebot_core::remembered::no_entry_reaches_a_second_argument_list`
`verified-by: bravebot_core::remembered::a_second_name_for_the_same_binary_is_not_the_line_that_was_read`
`verified-by: bravebot_core::remembered::an_answer_does_not_follow_a_name_onto_a_different_binary`
`verified-by: bravebot_core::remembered::an_answer_does_not_follow_a_binary_onto_another_path_it_is_started_by`
`verified-by: bravebot_core::remembered::an_environment_assignment_makes_a_different_line`
`verified-by: bravebot_core::remembered::sending_the_streams_somewhere_else_makes_a_different_line`
`verified-by: bravebot_core::remembered::discarding_the_output_makes_a_different_line`
`verified-by: bravebot_core::remembered::a_pipeline_is_covered_only_where_every_stage_is`
`verified-by: bravebot_core::remembered::how_the_steps_are_joined_is_part_of_the_line`
`verified-by: bravebot_core::remembered::an_empty_record_covers_nothing`
`verified-by: bravebot_core::remembered::an_entry_says_which_session_answered_it`
`verified-by: bravebot_core::policy::a_line_remembered_past_the_session_is_not_asked_about`
`verified-by: bravebot_core::policy::output_of_a_line_remembered_past_the_session_is_still_untrusted_and_private`
`verified-by: bravebot_core::policy::a_line_remembered_past_the_session_vouches_for_nothing`
`verified-by: bravebot_core::policy::a_remembered_line_fed_private_input_is_asked_about_anyway`
`verified-by: bravebot_core::policy::a_remembered_line_fed_a_reference_is_asked_about_anyway`
`verified-by: bravebot_core::policy::a_remembered_line_that_writes_is_asked_about_anyway`
`verified-by: bravebot_core::policy::a_remembered_line_run_outside_the_root_is_asked_about_anyway`
`verified-by: bravebot_core::policy::a_remembered_line_carrying_an_environment_assignment_is_asked_about_anyway`
`verified-by: bravebot_core::policy::an_ask_rule_takes_back_a_line_remembered_past_the_session`
`verified-by: bravebot_core::policy::the_key_is_offered_for_a_line_nothing_refuses_it_for`
`verified-by: bravebot_core::policy::a_record_handed_over_again_replaces_what_it_held`
`verified-by: bravebot_agent::remembered::a_line_written_by_one_session_is_read_back_by_another`
`verified-by: bravebot_agent::remembered::every_field_of_a_line_survives_being_written_and_read`
`verified-by: bravebot_agent::remembered::an_entry_with_no_start_path_covers_only_the_file_started_as_itself`
`verified-by: bravebot_agent::remembered::a_second_answer_is_added_rather_than_replacing_the_first`
`verified-by: bravebot_agent::remembered::a_line_answered_in_one_directory_does_not_answer_in_another`
`verified-by: bravebot_agent::remembered::a_directory_sharing_a_key_with_another_is_not_answered_by_its_lines`
`verified-by: bravebot_agent::remembered::a_record_that_cannot_be_read_covers_nothing`
`verified-by: bravebot_agent::remembered::a_line_nothing_can_read_leaves_the_rest_of_the_record_answering`
`verified-by: bravebot_agent::turn::a_line_remembered_past_the_session_runs_without_asking`
`verified-by: bravebot_agent::turn::a_line_remembered_past_the_session_covers_no_other_line`
`verified-by: bravebot_agent::run_approval::an_allow_rule_and_a_remembered_line_stop_the_question_and_leave_the_output_untrusted`
`verified-by: bravebot_agent::turn::remembering_a_fed_line_does_not_cover_another_page_in_a_later_session`
`verified-by: bravebot_agent::run_approval::a_reference_fed_to_the_first_stage_asks_offers_no_standing_answer_and_taints_the_output`
`verified-by: bravebot_agent::turn::a_turn_with_nobody_to_ask_reads_no_record`
`verified-by: bravebot_agent::turn::answering_with_a_key_the_prompt_did_not_offer_records_nothing`
`verified-by: bravebot_agent::permission_mode::bypassing_answers_every_permission_question`
`verified-by: bravebot_agent::incognito::no_remembered_line_is_written_down`
`verified-by: bravebot_agent::incognito::a_line_an_earlier_session_recorded_is_still_honoured`
`verified-by: bravebot_tui::confirm::run::the_run_keys_separate_this_session_from_every_session`
`verified-by: bravebot_tui::confirm::run::a_prompt_that_offers_no_record_binds_no_key_to_one`
`verified-by: bravebot_tui::confirm::run::enter_does_not_record_a_run_past_the_session`
`verified-by: bravebot_tui::confirm::run::refusing_a_run_records_nothing_past_the_session`
`verified-by: bravebot_tui::confirm::run::a_prompt_offering_to_remember_says_where_the_record_goes`
`verified-by: bravebot_tui::confirm::run::the_row_says_which_lifetime_the_always_key_grants`
`verified-by: bravebot_tui::confirm::run::a_prompt_with_no_record_to_offer_draws_no_key_for_one`
`verified-by: bravebot_tui::status::the_report_names_the_lines_remembered_past_a_session_and_who_answered_them`
`verified-by: bravebot_tui::status::a_shortened_list_of_remembered_lines_says_how_many_came_from_an_earlier_session`
`verified-by: bravebot_tui::status::a_directory_with_nothing_remembered_does_not_mention_the_record`
`verified-by: bravebot_tui::status::a_session_carrying_a_remembered_line_is_not_told_every_run_is_asked_about`
`verified-by: bravebot_agent::remembered::an_entry_this_build_does_not_fully_understand_covers_nothing`
`verified-by: bravebot_core::remembered::an_answer_does_not_follow_a_rendering_onto_a_different_binary`
`verified-by: bravebot_agent::remembered::a_binary_no_rendering_can_show_is_read_back_as_itself`
`verified-by: bravebot_agent::remembered::a_tree_no_rendering_can_show_is_answered_only_by_its_own_lines`
`verified-by: bravebot_agent::remembered::an_entry_whose_recorded_binary_is_a_rendering_covers_nothing`

<a id="RUN-20"></a>
### RUN-20: no answer at a prompt grants a family, except a scope a hand-written table lists

Neither `a` nor `r` covers more than one argument list, and no key derives a wider grant from the
lines a person has already answered. One answer is the exception, and only for a line a table in the
source lists: `s`, which records the scope the line is in, a named group of lines each with its
number and the options its entry lists left free.

**Why.** Bounding a family means knowing which argument positions carry a value and which name
something to run, and nothing available at a prompt can tell those apart. A wrapper puts what runs
into an argument: `npm run <script>`, `env NAME=1 <program>`, `ssh <host> <command>`, `sh -c <script>`,
`timeout 5 <program>`. A global option puts a sub-command into one: `git --no-pager <sub-command>`,
`cargo --quiet <sub-command>`. So no positional account holds. Freeing the last argument turns two
readings of a repository into a standing answer for `git --no-pager push`, and freeing any position but
the first turns two `npm run` lines into every script a `package.json` names, which is a file in the
tree rather than anything the person read. Two lines somebody has read do not say which position was
the value. A program-by-program account of which positions are values is a table checked by hand
against that program's full option list, which is the other road entirely
([command-line.md](command-line.md)) and is a proof rather than something a keypress mints.

**Why not a pattern the person edits at the prompt.** A box with `git commit -m *` already in it moves
the deciding back to this system, since whatever is filled in is what nearly every reader accepts, and
the thing filling it in is the thing that cannot tell a value from a program. An empty box is the
file's own work moved somewhere worse: a person composing a pattern there cannot see the rules they
already carry or the deny list theirs would sit under, and they are composing it in the middle of
answering a question about something else.

**Why the homework is the point here.** [RUN-18](#RUN-18) rejects an answer that hands somebody a line
to type where this system could do the thing itself, and that reasoning does not reach this case. What
is handed over is not a chore but an authority: deciding which argument carries a value is a judgment
about a program, and nothing here can make it. Where the line repeats, nothing is handed over at all
and [RUN-19](#RUN-19)'s key is the whole of the answer. The lines that vary are the only ones left,
and they are the person's because only the person can decide them.

**The one exception: a table of scopes, each a group of lines of one shape.** The reason above is
that nothing at a prompt can tell a value from a program, and it stops holding for a program whose
argument positions somebody has audited ahead of time. The table is written by hand, one entry at a
time, never built from the lines a person answered or from anything a program printed, and it is a
proof in the sense of [command-line.md](command-line.md) rather than something a keypress mints. An
entry is a program, a fixed list of arguments, and a list of options. Each argument is a word that
must be equal, a decimal integer, the number of a run, or a decimal integer written between two fixed
texts inside one argument. Each option is a flag spelled in full and what follows it: nothing, the
repository, a decimal integer, the number of a run, a list of field names, one of a few fixed
words, or a name the planner writes. A scope is a named group of entries bound to one repository, and the sentences the prompt puts
to the person for it are written with it. There are three, all for `gh`, and the repository is the one
the line on the screen named:

| Scope | Entries, and the options each takes |
|---|---|
| read pull requests and issues | `gh pr view` and `gh issue view`, each with a number, taking `--json` and `--comments`; `gh pr diff` with a number; `gh pr checks` with a number, taking `--json`; `gh pr list`, taking `--json`, `--limit`, a `--state` of `open`, `closed`, `merged` or `all`, and a `--label` and an `--author` name; `gh issue list`, taking `--json`, `--limit`, a `--state` of `open`, `closed` or `all`, and a `--label` and an `--author` name; `gh pr status`, taking `--json`; `gh api` with one of `repos/OWNER/REPO/pulls/<n>`, `.../pulls/<n>/files`, `.../pulls/<n>/comments`, `.../pulls/<n>/reviews`, `.../issues/<n>` and `.../issues/<n>/comments`; and `gh api graphql -f <the review threads query> -f url=https://github.com/OWNER/REPO/pull/<n>` |
| read runs and releases | `gh run list`, taking `--json`, `--limit`, a `--branch` name and a `--status` of one of the fifteen words `gh` 2.98 lists; `gh release list` and `gh label list`, each taking `--json` and `--limit`; `gh run view` with the number of a run, taking `--json`, `--log-failed` and `--job` with the number of a job |
| close and reopen pull requests and issues | `gh pr close`, `gh pr reopen`, `gh issue close` and `gh issue reopen`, each with a number |

Every entry but a `gh api` one takes `--repo OWNER/REPO` and has to carry it. A `gh api` entry names
its repository as the literal `repos/OWNER/REPO/` its endpoint begins with, or as the address of the
pull request its query reads. `{owner}`, `{repo}` and `{branch}` are not a repository: `gh` fills them
by reading the checkout's git configuration, which is content nobody vouched for, so a line holding
one is in no scope. A `gh api` entry takes no option, so a line with `-X`, `-F`, `--input` or any
other option is in no scope. Every `gh api` entry with an endpoint is a `GET`.

The review threads query is one fixed text, written in the table and matched character for
character: the review threads of a pull request, each with whether it is resolved or outdated, its
file and line, and its comments' ids, authors and text. It names no mutation and no subscription. It
is sent with `-f`, which sends text as text, and its one variable is the address of a pull request on
the scope's repository, spelled `https://github.com/OWNER/REPO/pull/<n>` and nothing else. `-f` makes
the request a `POST`, which is how GitHub takes any query, and the query reads. The query comes
first and the address second, in that order and nothing after them, so no second `-f` can add a
variable or a second query.

A line is in a scope only when its arguments are one entry's: first the entry's arguments, in the
entry's order, then nothing but the entry's options, in any order, each at most once, with `--repo`
among them where the entry carries it. Each word is equal, each number is decimal digits alone and
small enough to be the number of a pull request or an issue, each number of a run or a job is
decimal digits alone and fits in 64 bits, each list of field names is letters joined by commas with
no comma first, last or doubled, each fixed word is one of the entry's, and the repository is spelled
as below and is the same wherever the line names it. An `OWNER/REPO` is made of letters, digits, `-`,
`_` and `.`, neither part empty or starting with `-` or `.`. A number inside an endpoint is the text
between the entry's two fixed texts, so `pulls/1/2/comments`, `pulls/x/comments`,
`pulls/1/comments?per_page=100` and a leading `/` are in no scope. An option an entry does not list
(`--web`, `--jq`, `--template`, `--log`, `--watch`, `--paginate`, `--delete-branch`, `--comment`,
`--reason`), the short or `=` spelling of any option (`-R`, `-L`, `-q`, `--json=number`), an option
given twice, an option with no value or a value of another kind, a host in the repository, a missing
repository, a second number, an environment assignment, a redirection, and any pipeline, join or
group make the line one the table does not list, and it is asked about and recorded exactly as
RUN-19 says. Each entry and each option was checked against the option list of `gh` 2.98: a read
entry reads the object its number selects, or lists the objects of its kind, and writes nothing;
`--json` names the fields `gh` prints and `--limit` and `--state` the objects it lists; a close or
reopen entry changes that one object's state and writes no text. `--jq` and `--template` are in no
scope because each evaluates an expression the planner writes, and `gh`'s expressions read the
environment, so the output of a line carrying one can hold a credential from it. `--search` is in
no scope because `gh` sends its text inside a group it closes with `)`, and a `)` in the text ends
that group early, so `x ) OR ( repo:other/repo` reads another repository's objects.

A name is ASCII letters, digits, `-`, `_`, `.` and `/`, at most 100 of them, not starting with `-`.
`gh` puts a `--label` or an `--author` name inside quotation marks in a search it ties to the
repository, and sends a `--branch` name as one parameter of a request for the repository's runs. No
character a name may hold closes a quotation mark or a group, or starts a qualifier, so a name
reaches no other repository. A name is still the planner's own words sent to GitHub, so a line that
gives one is covered only while the planner's context holds nothing private, as a search's query is
([WEBSEARCH-2](web-search.md#WEBSEARCH-2)) and a host kept for fetching is
([FETCH-3](fetch-url.md#FETCH-3)). Once the context is private the line is asked about whatever the
record holds. A line of the same scope that gives no name is covered in either context. Commenting,
reviewing, editing, creating, merging, deleting and approving are in no scope, so each is asked about
every time. A line gets the same scope whichever entry of it the line matched.

`s` is offered next to `r` only for such a line. It is labelled and described in words, with no
argument list, no slot and no rule syntax on the screen:

```
  y run it    a always this session    r remember it    s read pull requests and issues in brave/bravebot    n don't    ctrl-c stop the turn
```

Under the keys' explanations the prompt names the scope, such as `Read pull requests and issues in
brave/bravebot`, and says in words what it covers and what stays fixed. For the read scopes: viewing
and listing what the table names, with any number and the options it lists in any order; and another
repository, any other option and anything that writes are still asked about. For the close and reopen scope: closing and reopening a
pull request or an issue, with any number; and commenting, reviewing, editing, merging, another
repository and any other option are still asked about. It says the answer is saved as one entry in
the same file as `r`'s, and that deleting that line takes all of it back.

Answering `s` approves this run and saves the scope as one entry in the record RUN-19 describes. The
entry holds the scope's name, the repository, and the ordinary lines the scope expands to: one for each
entry of the group, with its slots free, the repository literal and the binary the line on the screen
resolved to. What covers a later line is those lines and not the name, so a table that gains an entry
in a later build widens no answer already given, and a person who wants to read or edit the lines can.
A later line is covered when it is one of them: every field but a slot is equal, including the binary
and the path that started it, each slot holds what its type admits, and what follows its arguments is
the line's options, each at most once, in any order, with every one it has to carry. An entry `r`
records holds no options, so it covers its own arguments and nothing after them. `gh pr view 1082
--repo other/repo` is asked about after a record made for `brave/bravebot`, and so are `gh pr view
abc`, `gh pr view 1082 --web`, `gh pr view 1082 --json body --jq .body`, `gh pr merge 1082 --repo
brave/bravebot` and `gh api repos/{owner}/{repo}/pulls/1082`. A prompt for a program the table does not list is unchanged: no key, no row, no
sentence. `/status` lists the entry as one item, named in the same words, and not as its lines.

An entry is held as a list of arguments, each a literal or a slot, and a list of options, and is
written with a slot as an object where a literal is a string. The options are written beside the
arguments only where there are any, so a line `r` records is written as an earlier build wrote it, and
a build that does not know the field refuses an entry holding it. A build that knows no slots fails to read such an entry as a list
of strings and skips it, and a build that finds a slot kind it does not know does the same, so an entry
this build cannot read covers nothing, as RUN-19 already says of every entry it cannot read. A scope is
written as one entry of its own, with its lines inside it. A build that does not know scope entries, or
that finds a group name it does not know, skips it, and so does a build that cannot read one of its
lines: the other lines of that scope cover nothing either, since a scope covering some of what the
person answered for would be read back as the whole of it. The same holds for an entry with no lines
and for one holding a line that is not an entry of its group, with its slots free, on its
repository: the name the report gives is always what the lines cover. A group saved when the table
held fewer sub-commands is read as it was saved, and so is a group saved before entries had options,
whose lines hold `--repo` and the repository as their last two arguments: it covers the lines it
covered when it was answered for, and not those lines with an option added. A line an earlier build recorded with a
slot is still read, and is listed as the line it is. The refusals RUN-19 makes are made again for `s`,
where the prompt is drawn and where a keypress is acted on: a line that writes, reads a redirected
file, runs outside the workspace root or carries an assignment cannot be recorded by either key. The
table is consulted again at that second place, so a front end that sends `s` for a line the table does
not list records nothing, and one that sends both keys records the exact line.

What `s` grants is the asking only, as `r` does. A covered line's output keeps the label RUN-4 gives
it. What it adds to `r` is lines nobody read: other values of the same slots, the other entries of the
scope, on the same repository. The repository is read from the argument list the planner wrote, which is the planner's
own and public, so nothing a program printed decides what is covered. A slot type, an entry or an
option the table does not list, a second repository for the same entry, another scope, and an entry
for a program the table does not list are each a change to the table and to this clause, and a scope
for any repository is not offered.

**What the prompt says instead.** Where the line being asked about is one whose arguments will differ
next time, the prompt says that a pattern is written in a settings file rather than answered at a
prompt, names the file, and says what a pattern costs: it covers lines nobody has read, it stops the
asking, and it makes nothing readable. A file they edited is also one they can read back and delete.
Saying nothing
would be the worse answer, for the reason [RUN-14](#RUN-14) says what would lift a quarantine rather
than leaving it to be found: somebody answering the same shape of prompt all day learns nothing from
the prompt about the durable form. No pattern is put on the screen, for the reason a box with one in
it is refused above: naming the file is the fact they cannot get from anywhere else, and composing
the rule is the judgment only they can make.

**How a prompt knows which line that is.** The person has already read a run prompt for the same
binary, in this session, under a different argument list. Two argument lists for one program is the
variation itself rather than a reading of the argv, and nothing in it says which position moved, so
this establishes what the clause needs without making the judgment the clause refuses. It is read
off the run prompts this session has drawn, which is a list that grants nothing: membership stops no
prompt, raises no label, vouches for nothing and reaches no file. It is written nowhere, not even
into the session record that carries the vouched list across a `--resume` ([RUN-9](#RUN-9)), because
what it holds is questions somebody read rather than anything they are carrying. So the first prompt
of a session says nothing about patterns, and so does the first prompt of a resumed one. Neither does
any prompt on a machine that names no home directory, since there is no file to name and advice that
cannot say which file is a chore handed over without the one fact it needs.

The whole line is compared at once, and the argument lists the line itself holds are not what it
differs from. `grep TODO src | grep -v test` names one binary under two argument lists, so a
step-by-step reading would have that line, asked about a second time, varying from itself.

**Only where a rule would decide the line.** The advice says that editing a file ends the asking, so
it is given only where that is true. A line releasing private input, naming a file to write, running
anywhere but the workspace root, or writing an assignment in front of a program is put to a person
before any rule is read ([RUN-6](#RUN-6), [RUN-8](#RUN-8)), so no pattern reaches one and saying
otherwise would have somebody change the wrong thing about the line. These are the same four
refusals [RUN-19](#RUN-19)'s key is withheld for, and for the same reason: each is made before the
thing being offered is consulted. Where a rule already matches the line, nothing is said either,
since the person has found the file and what their rule says is what happens.

**Why not on every prompt.** [RUN-19](#RUN-19)'s key is the whole of the answer for a line that
repeats, so the advice there would send somebody to edit a file where a keypress would do. It is
drawn beside that key rather than instead of it, because a line can repeat and vary in one session
and both answers are then true of it.

**A known cost.** A line whose arguments change every time is asked about every time, in this session
and in the next. A commit message and a new branch name are the two that do this in ordinary work.
The answer for them is a pattern the person writes or a prompt each time, and this clause chooses the
prompt. A number of a pull request or an issue is not one of these for the sub-commands the table lists,
and is one for every program it does not.

**A second known cost.** Two different jobs for one program read as one job whose arguments moved.
`git log` followed by `git push` draws the advice, because telling those apart means deciding which
argument names something to run, which is what this clause refuses to decide for a grant and cannot
decide here either. What it costs is a sentence of advice where a person did not need one, against
the alternative of withholding it from the case it exists for.

`verified-by: bravebot_core::programs::a_second_argument_list_for_one_binary_is_a_line_whose_arguments_vary`
`verified-by: bravebot_core::programs::a_line_asked_about_twice_is_not_a_line_whose_arguments_vary`
`verified-by: bravebot_core::programs::a_line_nothing_has_been_asked_about_has_no_arguments_that_have_varied`
`verified-by: bravebot_core::programs::a_second_binary_is_not_the_first_ones_arguments_varying`
`verified-by: bravebot_core::programs::asking_about_a_line_vouches_for_nothing`
`verified-by: bravebot_core::policy::a_binary_asked_about_under_two_argument_lists_is_one_whose_arguments_have_varied`
`verified-by: bravebot_core::policy::a_line_asked_about_again_unchanged_has_not_varied`
`verified-by: bravebot_core::policy::a_line_asked_about_is_not_thereby_vouched_for_or_remembered`
`verified-by: bravebot_core::policy::a_line_the_rules_are_never_read_for_is_one_no_pattern_would_answer`
`verified-by: bravebot_core::programs::a_line_naming_one_binary_twice_does_not_vary_from_itself`
`verified-by: bravebot_agent::turn::a_line_no_rule_is_ever_read_for_is_advised_no_pattern`
`verified-by: bravebot_core::policy::vouching_for_one_command_does_not_cover_another_of_the_same_program`
`verified-by: bravebot_core::remembered::no_entry_reaches_a_second_argument_list`
`verified-by: bravebot_agent::turn::a_binary_asked_about_under_two_argument_lists_is_advised_to_a_settings_file`
`verified-by: bravebot_agent::turn::a_line_asked_about_again_unchanged_is_advised_no_pattern`
`verified-by: bravebot_tui::confirm::run::a_prompt_for_a_line_whose_arguments_vary_names_the_settings_file`
`verified-by: bravebot_tui::confirm::run::a_prompt_for_a_line_whose_arguments_vary_says_what_a_pattern_costs`
`verified-by: bravebot_tui::confirm::run::advising_a_pattern_offers_no_key_that_grants_one`
`verified-by: bravebot_tui::confirm::run::a_prompt_for_a_line_nothing_has_varied_says_nothing_about_a_pattern`
`verified-by: bravebot_core::remembered::a_scope_covers_every_sub_command_of_its_group_with_any_number`
`verified-by: bravebot_core::remembered::the_scope_is_the_same_whichever_sub_command_was_asked_about`
`verified-by: bravebot_core::remembered::a_scope_frees_the_number_and_nothing_else`
`verified-by: bravebot_core::remembered::the_slot_admits_a_decimal_integer_and_no_other_argument`
`verified-by: bravebot_core::remembered::an_exact_entry_for_a_listed_line_does_not_free_its_number`
`verified-by: bravebot_core::remembered::a_line_the_table_does_not_list_is_in_no_scope`
`verified-by: bravebot_core::remembered::an_option_or_a_query_the_table_does_not_list_is_in_no_scope`
`verified-by: bravebot_core::remembered::a_scope_is_bound_to_the_binary_it_was_recorded_for`
`verified-by: bravebot_core::remembered::a_scope_is_one_answer_however_many_lines_it_holds`
`verified-by: bravebot_core::remembered::a_scope_draws_each_line_with_its_number_free`
`verified-by: bravebot_core::remembered::each_group_is_offered_from_its_lines_and_covers_only_them`
`verified-by: bravebot_core::remembered::a_number_inside_an_endpoint_admits_digits_and_nothing_else`
`verified-by: bravebot_core::remembered::a_read_back_endpoint_must_be_the_tables_on_the_scopes_repository`
`verified-by: bravebot_core::remembered::a_listed_option_is_covered_in_any_order_and_with_any_value_of_its_kind`
`verified-by: bravebot_core::remembered::a_listed_line_is_offered_its_scope_whatever_order_its_options_are_in`
`verified-by: bravebot_core::remembered::a_run_is_viewed_by_its_number_with_the_options_its_entry_lists`
`verified-by: bravebot_core::remembered::the_review_threads_query_is_its_fixed_text_with_an_address_on_the_repository`
`verified-by: bravebot_core::remembered::a_scope_recorded_before_options_existed_reads_back_as_it_was_answered`
`verified-by: bravebot_core::remembered::a_read_back_option_must_be_the_tables_on_the_scopes_repository`
`verified-by: bravebot_core::remembered::a_name_is_letters_digits_and_a_few_marks_and_nothing_a_query_reads_as_syntax`
`verified-by: bravebot_core::remembered::a_line_that_takes_a_name_is_covered_only_while_the_context_is_public`
`verified-by: bravebot_core::policy::a_scope_line_that_names_a_label_is_answered_only_while_the_context_is_public`
`verified-by: bravebot_agent::remembered::a_scopes_options_are_written_and_read_back_and_an_earlier_record_still_reads`
`verified-by: bravebot_core::policy::a_scope_remembered_past_the_session_is_not_asked_about_for_another_number`
`verified-by: bravebot_agent::remembered::a_scope_is_read_back_covering_the_group_with_any_number`
`verified-by: bravebot_agent::remembered::deleting_the_one_line_of_a_scope_takes_the_whole_group_back`
`verified-by: bravebot_agent::remembered::a_scope_is_read_back_with_its_repository_and_who_answered_it`
`verified-by: bravebot_agent::remembered::a_directory_sharing_a_key_with_another_is_not_answered_by_its_scopes`
`verified-by: bravebot_agent::remembered::a_scope_with_a_line_this_build_cannot_read_covers_nothing`
`verified-by: bravebot_agent::remembered::a_scope_this_build_does_not_fully_understand_covers_nothing`
`verified-by: bravebot_agent::remembered::a_scope_whose_lines_are_not_its_groups_on_its_repository_covers_nothing`
`verified-by: bravebot_agent::remembered::a_scope_written_for_a_smaller_group_covers_only_the_lines_it_holds`
`verified-by: bravebot_agent::remembered::a_number_free_line_an_earlier_build_wrote_is_still_read`
`verified-by: bravebot_agent::confirm::each_answer_records_what_it_names`
`verified-by: bravebot_agent::confirm::the_scope_answer_for_an_unlisted_line_records_nothing`
`verified-by: bravebot_agent::confirm::both_keys_at_once_record_the_exact_line`
`verified-by: bravebot_agent::confirm::the_prompt_offers_the_scope_key_for_a_listed_line_it_may_record`
`verified-by: bravebot_agent::turn::the_scope_answer_for_a_program_the_table_does_not_list_records_nothing`
`verified-by: bravebot_agent::run_scope::a_scope_remembered_in_one_session_covers_its_group_in_the_next`
`verified-by: bravebot_tui::confirm::run::the_scope_key_approves_and_records_the_scope_only`
`verified-by: bravebot_tui::confirm::run::the_old_any_number_key_answers_nothing`
`verified-by: bravebot_tui::confirm::run::the_scope_key_is_unbound_where_the_prompt_does_not_offer_it`
`verified-by: bravebot_tui::confirm::run::refusing_a_run_records_no_scope`
`verified-by: bravebot_tui::confirm::run::the_scope_key_waits_for_the_rows_saying_what_it_grants`
`verified-by: bravebot_tui::confirm::run::a_prompt_offering_a_scope_asks_in_words`
`verified-by: bravebot_tui::confirm::run::the_scope_prompt_names_the_repository_the_line_named`
`verified-by: bravebot_tui::status::the_report_lists_a_remembered_scope_as_one_item_in_words`

<a id="RUN-21"></a>
### RUN-21: the cap on what output may spend of the conversation is configurable

`run.maxOutput`, in the settings files, names how many bytes of what a program printed may enter the
conversation. It may be raised as well as lowered, and a key nobody set leaves the built-in cap in
force. One key covers a foreground run, a `job_output` page, the account a finished background job
gives of itself, and a `read_output` page of output the planner may read
([OUTPUT-4](read-output.md#OUTPUT-4)), because those are the same bytes reaching the same context by
four routes. It does not bound `read_output`'s release of output nobody vouched for, which hands over
the whole of the slot it was endorsed for ([OUTPUT-1](read-output.md#OUTPUT-1)). It does bound the
same release made in a run's own result ([RUN-22](#RUN-22)), by the mode or by a check, which is asked
for before the size is known.

A cap of zero is absence rather than a program permitted to say nothing, as is any value that is not
a whole count. Absence leaves the built-in cap in force, which is what a layer setting the key gets
rather than the number a weaker layer named.

**Why it may be configured at all.** The cap bounds a budget and not an authority. A gate decides
what may run and what may be read; this decides how much of a result is worth the room it takes, and
the room belongs to whoever is paying for the conversation. A build log worth 60 KB to the person
reading the turn is worth that whatever this program's default says, and a raised cap takes nothing
away from a gate: output nobody vouched for is quarantined whole either way, and what the cap sets is
how much of what the planner may read reaches it.

**It bounds the conversation and never the run.** What was printed is kept whole beside the sample
whatever the cap is, so the middle is still there to hand to a processor, write to a file, or read a
page at a time where the planner may read it ([OUTPUT-4](read-output.md#OUTPUT-4)). Neither a raised
cap nor a lowered one means a command is run twice to see its middle.

**The figure is in bytes.** Cutting on characters would make one number mean a different amount of
context per language, and a cap is spent in tokens rather than in glyphs. The cut still lands on a
character boundary, because a multi-byte character straddling it would end the turn on output nobody
chose.

**Where it is resolved.** In the caller that read the settings, as [SEARCH-9](search.md#SEARCH-9)'s
caps are and for the same reason: every test in the tree builds a turn, and one that read a settings
file would answer differently on a machine whose owner had configured it. A delegate runs under the
figure the turn that spawned it holds, since the budget is a person's answer about what output is
worth and does not stop being theirs because the work moved ([DELEGATE-1](../delegation.md)).

**What an unfiltered `read_output` costs is said where the size is stated.** `read_output` on
output nobody vouched for hands back all of the slot, which the cap above does not bound and which
stays in every later request. Where the size the slot states is above the cap, the advice beside a
quarantined reference says that `read_output` returns all N bytes, about N/4 tokens, and, in a turn
offered `run`, that a filter such as `tail -n 100` or `grep` given the reference as `stdin_ref`, with
`read: true`, reads part of it. That holds for a `job_output` result that did not ask to read and for
a `run` result that did not ask to read, in every mode, and for the refusal of an `offset` or a
`pattern` on that output ([OUTPUT-4](read-output.md#OUTPUT-4), [OUTPUT-5](read-output.md#OUTPUT-5)).
The description of `read_output` says the same without a size. A run or a `job_output` look that
asked to read, where the mode or a check answers, is told in the sentence [RUN-22](#RUN-22) gives and
is not told twice. Where a person answers, `read` changes nothing, and the cost is said as for a call
that did not ask. The driver decides this from the size the slot
states and from nothing the output holds: a size at or below the cap, or none stated, adds nothing.

**With quarantine off the cap bounds output whatever its label.** The planner is shown such output, so a foreground result, a `job_output` look and the account of a finished job are each cut to the cap and the whole is kept behind a reference, as for output nobody needs to vouch for ([QUARANTINE-3](../quarantine-off.md#QUARANTINE-3)). The driver decides this from the label and the session's setting alone.

`verified-by: bravebot_agent::turn::with_quarantine_off_unvouched_output_is_cut_to_the_cap_where_the_planner_is_shown_it`

`verified-by: bravebot_config::settings::a_settings_file_names_what_a_commands_output_may_spend`
`verified-by: bravebot_config::settings::a_cap_of_zero_or_of_nonsense_leaves_the_built_in_one`
`verified-by: bravebot_config::settings::the_nearest_layer_that_named_an_output_cap_wins`
`verified-by: bravebot_agent::tools::tests::output_caps::output_is_cut_to_the_cap_it_was_given`
`verified-by: bravebot_agent::turn::a_configured_output_cap_is_what_a_run_is_cut_to`
`verified-by: bravebot_agent::turn::a_delegate_runs_under_the_output_cap_of_the_turn_that_spawned_it`
`verified-by: bravebot_agent::turn::output_too_long_for_its_result_is_read_page_by_page_with_nobody_asked`
`verified-by: bravebot_agent::turn::a_configured_output_cap_is_what_a_look_at_a_background_job_is_cut_to`
`verified-by: bravebot_agent::turn::a_configured_output_cap_is_what_the_account_of_a_finished_job_is_cut_to`
`verified-by: bravebot_agent::turn::sentences::output_past_the_cap_says_what_read_output_returns_and_how_to_read_part`
`verified-by: bravebot_agent::turn::sentences::output_within_the_cap_or_of_no_stated_size_says_nothing_of_its_cost`
`verified-by: bravebot_agent::turn::sentences::a_run_that_asked_to_read_is_not_told_the_cost_twice`
`verified-by: bravebot_agent::turn::sentences::the_filter_is_offered_only_where_the_list_holds_run`
`verified-by: bravebot_agent::turn::a_refusal_over_output_past_the_cap_says_what_read_output_returns`
`verified-by: bravebot_agent::turn::the_read_output_description_says_what_reading_all_of_a_long_output_costs`

**What the planner reads of output has its colour codes taken out and counted.** A program that
colours its output writes codes the planner has no use for, and they cost tokens and hide the words
they surround. In the text of a result that the planner may read and that a program printed, each
complete colour code ([VIEW-30](../terminal-transcript.md#VIEW-30) defines one) is taken out, and the
result ends with a sentence saying how many were, such as `14 colour codes were taken out of this
output.` Output with no colour code gets no sentence. Every other escape is left as it is, so a
cursor movement or an erase is not hidden from the planner.

The routes are the ones above: a foreground run, a `run` that asked to read ([RUN-22](#RUN-22)), a
`job_output` look, the account a finished job gives, and a `read_output` page or search. The text
of standard output and standard error is treated alike. The tool's name decides whether the result
is a program's output, and what a server or a fetched page returned is not changed.

The removal is made after the cap has cut, on the text that is going to the planner, and once. The
slot keeps the raw bytes, so every byte offset a sample, a page trailer or a matching line names is
an offset into the slot, and `read_output` with that offset starts where the planner was told. The
count is of what was taken out of the text shown, not of the slot.

The removal is one pass. Taking a code out from between two halves of another can leave a code
built of the halves in the text, and the planner is given it as it is: it is one escape sequence in
text the planner reads and nothing draws, and a second pass would change what the count says. The
sentence is English in `bravebot-core`, next to the removal, because the removal is a kernel
function and a catalog is read in the agent; the sentences of `crates/agent/src/turn/sentences.rs`
are the alternative home, and the count would then be returned to the agent as a number.

It is made only where the planner may read the output, which is where the value is trusted and a
result shows its text. Output nobody vouched for stays in its slot whole, the result says only what
[RUN-4](#RUN-4) says of it, and neither the removal nor a count is made on it, because a count of
bytes the planner may not read is something about them. The sentence is the driver's own text in
English, as the other sentences a result gives the planner are, and is not in the catalog
([LOCALE-1](../localization.md#LOCALE-1)).

`verified-by: bravebot_core::policy::trusted_output_is_presented_without_its_colour_codes_and_counted`
`verified-by: bravebot_core::policy::trusted_output_with_no_colour_code_says_nothing_about_them`
`verified-by: bravebot_core::policy::trusted_output_keeps_an_escape_that_is_not_a_colour_code`
`verified-by: bravebot_core::policy::untrusted_output_is_not_reshaped_and_is_not_counted`
`verified-by: bravebot_core::policy::a_result_of_the_size_the_issue_measured_is_shorter_by_its_codes_and_counted`
`verified-by: bravebot_core::colour_codes::taking_a_code_out_can_join_two_halves_and_leaves_their_escape_for_printable`
`verified-by: bravebot_agent::turn::a_run_result_has_its_colour_codes_taken_out_from_both_streams_and_counted`
`verified-by: bravebot_agent::turn::a_run_result_without_colour_codes_says_nothing_and_keeps_other_escapes`
`verified-by: bravebot_agent::turn::a_run_that_asks_to_read_has_its_colour_codes_taken_out_of_the_same_result`
`verified-by: bravebot_agent::turn::colour_codes_are_taken_out_of_a_sample_a_page_and_matching_lines_by_the_raw_slots_offsets`
`verified-by: bravebot_agent::turn::a_job_slice_asked_to_be_read_has_its_colour_codes_taken_out_and_counted`
`verified-by: bravebot_agent::turn::the_account_of_an_ended_job_has_its_colour_codes_taken_out_and_counted`
`verified-by: bravebot_agent::turn::colour_codes_in_output_nobody_vouched_for_are_not_counted_for_the_planner`

<a id="RUN-22"></a>
### RUN-22: a run may ask to read what it printed, and gets it in the same result where the mode or a check answers

`read: true` asks for what the line printed in the result that ran it. Where permissions are
bypassed with no screening asked for ([MODE-4](../permission-modes.md#MODE-4)), in a turn offered
`read_output`, that is what the planner gets. The output is quarantined as [RUN-4](#RUN-4) has it
and then released by `read_output`'s own path, so the value is `(T,priv)`, the trail credits the
mode in the entry [OUTPUT-1](read-output.md#OUTPUT-1) writes, and nobody is shown anything. The slot
keeps its name, and the result gives the name beside the text, so the same bytes can still be fed to
a line or written by reference. The text released in the result has its colour codes taken out and
counted as [RUN-21](#RUN-21) has it, and the slot keeps the codes.

Where screening is asked for ([CHECK-11](../vetting.md#CHECK-11)), in any mode and in a turn offered
`read_output`, the run makes the check `read_output` would make on that slot, and the output is
released in the result when its word is `safe`. The release is `read_output`'s: the value is
`(T,priv)`, the trail credits the check ([CHECK-8](../vetting.md#CHECK-8)), nobody is asked and
nobody is shown anything. The check is a model call like the one `read_output` makes, so its tokens
and the time spent waiting on it are the turn's, and it is announced in the same way. In a
delegate the tokens are the turn's spend but are not counted against the delegate's budget
([DELEGATE-29](../delegation.md#DELEGATE-29)). Any other word,
and a check that could not be made, leaves the output behind its reference with nobody asked, in a
mode that asks as in one that does not: the person is asked when the planner calls `read_output`, as
it would have been without `read`. The result then says that `read: true` did not return the output
and that `read_output` is the way to see it ([RUN-14](#RUN-14)), and nothing of the word or the
reason the check wrote ([CHECK-9](../vetting.md#CHECK-9)). Where the mode is bypass and auto-vetting
is on, nobody will be asked when the planner calls `read_output`, so the person is also told, as a
notice of the driver's own and not in the result, that auto-vetting kept the output back and which
setting lifts that. The notice is drawn from the mode and the setting and never from the word, so a
word other than `safe` and a check that could not be made read alike. In a mode that asks nothing is
added.

A check that said `unsafe` is not made again for the same slot in the turn. `read_output` on that
slot uses the word ([OUTPUT-3](read-output.md#OUTPUT-3), [CHECK-12](../vetting.md#CHECK-12)).

A check the person stops is neither of those ([CHECK-16](../vetting.md#CHECK-16)). The turn ends as
stopped once the run's result is recorded, the output stays quarantined and is not refused, and
`read_output` can be called for it in a later turn.

[RUN-21](#RUN-21)'s cap bounds the release, where it does not bound `read_output`. A `read_output`
call is made by a planner that has seen the reference and the size it states, and `read` is asked
before there is a size to see. Output longer than the cap stays behind its reference, and the
result says it was too long for a run's result rather than pointing at `read` again, whether the
output was left behind its reference by the mode or by screening. It says with that where the rest
is: `read_output` is not held to the cap, and a filter given the reference as `stdin_ref` reads part
of it without the line being run again. The size is tested before any check
is made, so no model call is spent on output that cannot be returned. The size is the slot's, as its
reference states it, so no byte the program printed is read to decide.

A slot whose size is 0 is not released and no check is made over it, whether the mode or screening
would have answered. There is nothing to read and nothing for a check to read, so the run takes
[RUN-24](#RUN-24)'s route: the result says how the line ended and that it printed nothing, names no
reference and gives none of [RUN-14](#RUN-14)'s advice. The trail records, under `read_output`, that
the slot holds 0 bytes and so no check was made and nothing was released, and it names the slot and
nothing the program printed. No model call is made and nothing is announced as a check.

Everywhere else `read` changes nothing. Where a person answers `read_output` and screening was not
asked for, the output is quarantined, nobody is asked and no check is made, since a prompt made here
would be spent on output the planner has not called `read_output` for. Where the turn was not offered
`read_output`, as a definition may leave it ([ADDRESS-7](../addressing-a-definition.md#ADDRESS-7),
[DELEGATE-4](../delegation.md#DELEGATE-4)), `read` would widen what it was confined to, so it is not
a release there either. A `read` that is absent or null is a call without it, and one that is
neither `true` nor `false` is refused before the line runs, as a mistyped `stdin_ref` is: a planner
that believed it had asked would be handed a reference, and would ask again by running the line
again. `read` beside `background: true` is refused, as `stdin_ref` is ([RUN-3](#RUN-3)): the result
that starts a job holds nothing the job printed.

`job_output` takes `read` too, and a look that passes `read: true` is answered as a run is: the
slice it hands back is quarantined as [RUN-16](#RUN-16) has it and released by `read_output`'s own
path where the mode or a check answers, under the same cap, the same rule for a slot of 0 bytes,
and the same refusal of a `read` that is neither `true` nor `false`, made before the look waits or
stops the job. Where it is kept back the look's result says so as a run's does, and a slice past the
cap is told it is longer than a result may hold, with where the rest is, in the words a run gets. The
account the
turn gives of an ended job ([RUN-15](#RUN-15)) is released in the same way where that job's latest
`job_output` look passed `read: true`, since no call is made for the account to carry the argument.
A job nobody looked at, or whose latest look did not pass it, has its account given as [RUN-15](#RUN-15) has it, behind its reference.
What decides is the planner's argument on that look, the mode, the tools the turn was offered and
the size the slot states, and never a byte the job printed.

**Why.** Under unscreened bypass `read_output` has one answer, so a round spent calling it buys
nothing but the round: a model call, and the whole conversation sent again. Where a check answers,
the check is made either way, so a round spent calling `read_output` after it buys nothing but the
round. A prompt is not drawn at
the run, because the planner has not seen the size or shape of the output yet. Doing it on request
rather than for every run keeps output the planner does not want out of its context, where a build
or test log is often the largest thing a turn produces and is often read only for how it ended,
which [RUN-13](#RUN-13) already says.

**Why the result says where the rest is.** Told only that the output was too long for one result, a
planner took `read_output`'s result to be held to the same size, and ran a four-minute `make check`
a second time through `grep` to learn which tests had failed. The whole log was in the slot the
first run filled. Both routes it names release by the paths above and no other, so saying them
changes what the planner knows to ask for and nothing it may be given.

**This changes no label.** The value and the trail entry are the ones `read_output` makes, a round
early. What decides whether the release happens is the mode, the tools the turn was offered, the
slot's size, the planner's own argument, and where screening is asked for the check's word. The mode
is the person's answer given before the session started, the argument was set before the output
existed, and a planner offered `read_output` may call it on any reference it holds, so asking with
`read` gives it nothing it could not already have. The only branch on the check is on its word, the
branch `read_output` makes. No byte the program printed and no reason the check wrote is read to
decide it.

`fetch_url` and a server's tool take the same argument and release by `vet_content`'s path
([VET-6](vet-content.md#VET-6)).

`verified-by: bravebot_agent::tools::tests::run_arguments::run_takes_one_command_line_and_nothing_else`
`verified-by: bravebot_agent::turn::an_unscreened_unattended_run_that_asks_to_read_is_handed_its_output_in_the_same_result`
`verified-by: bravebot_agent::turn::a_job_look_that_asks_to_read_is_handed_its_output_where_nobody_is_asked`
`verified-by: bravebot_agent::turn::a_job_look_that_asks_to_read_what_printed_nothing_makes_no_check`
`verified-by: bravebot_agent::turn::a_job_look_that_asks_to_read_more_than_one_result_may_hold_is_told_why`
`verified-by: bravebot_agent::turn::a_job_look_that_asks_to_read_does_not_hand_output_to_a_definition_left_without_read_output`
`verified-by: bravebot_agent::turn::a_job_look_that_asks_to_read_changes_nothing_where_a_person_still_answers_for_it`
`verified-by: bravebot_agent::turn::a_job_look_that_asks_to_read_where_a_check_objects_is_said_not_to_have_returned_the_slice`
`verified-by: bravebot_agent::turn::sentences::a_job_look_that_asked_to_read_past_the_cap_is_told_why_once`
`verified-by: bravebot_agent::turn::a_job_look_with_a_read_that_is_not_a_boolean_is_refused`
`verified-by: bravebot_agent::turn::an_ended_job_whose_last_look_asked_to_read_is_told_with_its_output_where_nobody_is_asked`
`verified-by: bravebot_agent::turn::an_ended_job_whose_last_look_asked_to_read_stays_a_reference_where_a_person_answers`
`verified-by: bravebot_agent::turn::an_ended_job_whose_last_look_asked_to_read_stays_a_reference_past_the_cap`
`verified-by: bravebot_agent::turn::an_ended_job_whose_last_look_asked_to_read_and_that_printed_nothing_makes_no_check`
`verified-by: bravebot_agent::turn::an_ended_job_whose_last_look_asked_to_read_stays_a_reference_where_a_check_objects`
`verified-by: bravebot_agent::turn::a_stop_during_the_check_on_an_ended_jobs_account_ends_the_turn_stopped`
`verified-by: bravebot_agent::turn::a_look_after_a_released_account_of_an_ended_job_lists_its_reference`
`verified-by: bravebot_agent::turn::a_checks_tokens_do_not_warn_a_delegate_whose_run_read_its_own_output`
`verified-by: bravebot_agent::tools::tests::tool_descriptions::the_job_output_read_argument_names_read_output_only_where_the_list_holds_it`
`verified-by: bravebot_agent::turn::a_stop_during_the_check_on_a_run_that_asks_to_read_ends_the_turn_stopped`
`verified-by: bravebot_agent::turn::an_unscreened_unattended_run_that_does_not_ask_to_read_hands_back_a_reference_and_says_how_to`
`verified-by: bravebot_agent::turn::a_run_that_asks_to_read_where_a_check_finds_nothing_is_handed_its_output_in_the_same_result`
`verified-by: bravebot_agent::turn::a_run_that_asks_to_read_where_the_check_cannot_be_made_leaves_the_output_quarantined`
`verified-by: bravebot_agent::turn::read_output_does_not_check_again_a_slot_the_runs_read_found_unsafe`
`verified-by: bravebot_agent::turn::read_output_checks_a_slot_the_runs_check_could_not_judge`
`verified-by: bravebot_agent::turn::a_run_check_the_person_stopped_leaves_nothing_for_read_output_to_reuse`
`verified-by: bravebot_agent::turn::asking_to_read_a_runs_output_changes_nothing_where_a_person_still_answers_for_it`
`verified-by: bravebot_agent::turn::a_background_line_cannot_ask_to_read_what_it_printed`
`verified-by: bravebot_agent::turn::asking_to_read_does_not_hand_output_to_a_definition_left_without_read_output`
`verified-by: bravebot_agent::turn::asking_to_read_more_than_one_result_may_hold_hands_back_the_reference_and_says_why`
`verified-by: bravebot_agent::turn::a_screened_run_that_asks_to_read_more_than_one_result_may_hold_makes_no_check`
`verified-by: bravebot_agent::turn::a_run_that_asks_to_read_what_printed_nothing_makes_no_check_and_says_it_printed_nothing`
`verified-by: bravebot_agent::turn::sentences::a_check_answering_says_where_the_rest_is_for_output_past_the_cap`
`verified-by: bravebot_agent::turn::output_too_long_for_its_result_is_read_in_part_by_a_filter_fed_its_reference`
`verified-by: bravebot_agent::turn::a_read_that_was_refused_is_not_asked_for_again`
`verified-by: bravebot_agent::turn::a_read_that_is_not_true_or_false_is_refused_before_the_line_runs`
`verified-by: bravebot_agent::turn::a_read_kept_back_under_bypass_with_auto_vetting_tells_the_person_why`
`verified-by: bravebot_agent::turn::a_read_kept_back_where_a_person_was_asked_says_nothing_extra`
`verified-by: bravebot_agent::turn::a_run_that_asks_to_read_has_its_colour_codes_taken_out_of_the_same_result`
`verified-by: bravebot_agent::turn::a_job_slice_asked_to_be_read_has_its_colour_codes_taken_out_and_counted`
`verified-by: bravebot_agent::turn::the_account_of_an_ended_job_has_its_colour_codes_taken_out_and_counted`

<a id="RUN-23"></a>
### RUN-23: how long a command may run is configurable

`run.defaultSeconds` and `run.maxSeconds`, in the settings files, name how long a command that names
no deadline of its own is given and the most one call may name for itself. Either may be raised as
well as lowered, and a key nobody set leaves the built-in figure in force. The two are independent,
so a file naming one says nothing about the other, in any layer.

A figure of zero is absence rather than a command given no time to run at all, as is any value that
is not a whole count of seconds. Absence leaves the built-in figure in force, which is what a layer
setting the key gets rather than the number a weaker layer named.

**Two keys and not one.** Raising the default is not the decision raising the ceiling is. The default
is what a call gets for asking nothing, so somebody whose build takes eight minutes needs that
raised. The ceiling is the most a call may ask for, so somebody who wants one twenty-minute
integration run needs that raised and the default left where it is, and a program that hangs is still
given up on in five minutes. One key could not say both.

**A figure nobody wrote never contradicts one somebody did.** A default past the built-in ceiling
raises it, because the default is a deadline a run is actually given and a ceiling below it would
forbid the figure just named. A ceiling under the built-in default lowers it, because a default no
call could name is not a default. Where a file names both, the ceiling it named is the bound and the
default is held to it: both are that person's own words, and of the two the ceiling is the one that
says what the most a run may take is.

**The floor is not configurable.** It is what makes a deadline name a wait at all rather than a
budget anybody would want to choose: below it a run ends at or before the moment it began, which is
every command stopped having printed nothing.

**Why it may be configured at all.** Neither figure is a safety property, which [RUN-11](#RUN-11)
and [CMDLINE-13](command-line.md#CMDLINE-13) say of themselves: a program that finishes in time is no
safer than one that does not, and what a program printed keeps the label RUN-4 gave it however long
it ran. What they bound is how long the turn spends waiting on one command, which is a budget, and
the owner of a budget should be able to name it. The right number is a property of the machine and
the tree rather than of this program: whoever knows how long their own build takes is the person at
the keyboard, and nothing this program can measure tells it whether a checkout takes ninety seconds
or eleven minutes to check.

**It is not pinnable by the machine-level layer.** What an administrator may pin is what decides
where a request goes and whose account pays for it
([configuration.md](../../website/docs/customize/configuration.md)). How long a build may take is
neither, so this is a preference, and a layer that could pin a preference is a layer somebody will
use to pin one.

**Where it is resolved.** In the caller that read the settings, as [RUN-21](#RUN-21)'s cap and
[SEARCH-9](search.md#SEARCH-9)'s caps are and for the same reason: every test in the tree builds a
turn, and one that read a settings file would answer differently on a machine whose owner had
configured it. The two constrain each other, so what they come to is settled once rather than
recomputed wherever a deadline is read.

**The planner is told the figures in force.** Both appear in `run`'s own description and in
`deadline_seconds`'s, because a description is the only place either can be learnt: a planner told
the built-in ceiling where a person has raised it names the figure it was told about, and the time
they made room for is never asked for. A delegate runs under the figures the turn that spawned it
holds, since how long a build may take is that person's answer about their own machine and does not
stop being theirs because the work moved ([DELEGATE-1](../delegation.md)).

`verified-by: bravebot_config::settings::a_settings_file_names_how_long_a_command_may_run`
`verified-by: bravebot_config::settings::one_run_deadline_is_read_without_the_other`
`verified-by: bravebot_config::settings::a_run_deadline_of_zero_or_of_nonsense_leaves_the_built_in_ones`
`verified-by: bravebot_config::settings::the_nearest_layer_that_named_a_run_deadline_wins`
`verified-by: bravebot_agent::exec::run_deadlines_nobody_named_are_the_built_in_ones`
`verified-by: bravebot_agent::exec::a_default_past_the_built_in_ceiling_raises_it`
`verified-by: bravebot_agent::exec::a_ceiling_under_the_built_in_default_lowers_it`
`verified-by: bravebot_agent::exec::a_file_naming_both_holds_the_default_to_the_ceiling_it_named`
`verified-by: bravebot_agent::exec::a_call_is_held_to_the_ceiling_in_force`
`verified-by: bravebot_agent::exec::a_ceiling_too_large_to_count_in_seconds_does_not_collapse_every_deadline`
`verified-by: bravebot_agent::tools::tests::run_arguments::a_configured_deadline_is_what_a_call_runs_under`
`verified-by: bravebot_agent::tools::tests::run_arguments::the_run_tool_quotes_the_deadlines_in_force`
`verified-by: bravebot_agent::turn::a_run_without_a_named_deadline_is_handed_on_at_the_configured_default`
`verified-by: bravebot_agent::turn::the_planner_is_told_the_deadlines_the_settings_named`
`verified-by: bravebot_agent::turn::a_delegate_runs_under_the_deadlines_of_the_turn_that_spawned_it`

<a id="RUN-24"></a>
### RUN-24: output that is empty is said to be empty

Where what a command printed is quarantined and its slot holds no bytes, the planner is told how
the run ended ([RUN-13](#RUN-13)) and that it printed nothing, and is handed no reference and none
of [RUN-14](#RUN-14)'s advice. A look at a job that has printed nothing since it was last looked at
says it has printed nothing new, and lists the references of the earlier looks at the job, since the
planner has no other way to learn their names. Those are the only references the result names: it
hands back no reference of its own and none of that advice. The person watching is not told the result was kept from the
planner, and no quarantined block is drawn for it. The slot is still made and keeps its label, so
the output view says the planner has not read it, which is true.

**Why.** A planner that made a directory with `mkdir` was handed a reference to its empty output,
told it could not be shown, and told to give it to a processor, write it into a file, vet it or
call `read_output` on it. It went looking for something to do with nothing, and the person was told
beside a `mkdir` that only an isolated processor could be sent to read what it printed.

**This changes no label and reads no byte.** What decides it is the size the slot states, which
the reference would have put in front of the planner as `0 bytes`
([LABEL-4](../labels.md#LABEL-4)). "It printed nothing" is that same number in other words, and a
program choosing to print nothing chose what the planner is told no more than it did before.

A slot that is empty because a read of the pipe failed is not one a program printed nothing into.
Where the driver recorded that a read failed ([RUN-13](#RUN-13)), the result says how the run ended
and that the output is incomplete, and does not say it printed nothing: a look at a job that ended
that way says none of its output was read. This is decided from the driver's record of the failed
read and from no byte.

The same holds where the planner asked to read what it printed. `read: true` on a run whose slot
holds no bytes gets this result and not a release of nothing ([RUN-22](#RUN-22)). `read_output` on
a slot that holds no bytes answers that it printed nothing, with no check and no question to
anybody, unless the driver recorded that a read failed: then it is refused as output read only in
part, also with no check and no question ([OUTPUT-1](read-output.md#OUTPUT-1)).

`verified-by: bravebot_agent::turn::a_run_that_printed_nothing_says_so_and_hands_back_no_reference`
`verified-by: bravebot_agent::turn::a_run_that_asks_to_read_what_printed_nothing_makes_no_check_and_says_it_printed_nothing`
`verified-by: bravebot_agent::turn::read_output_over_a_slot_that_holds_no_bytes_checks_nothing_and_asks_nobody`
`verified-by: bravebot_agent::tools::tests::incomplete_release::read_output_of_an_empty_incomplete_slot_is_refused_and_not_said_to_have_printed_nothing`
`verified-by: bravebot_agent::tools::tests::incomplete_release::read_output_of_an_empty_whole_slot_still_says_it_printed_nothing`
`verified-by: bravebot_agent::turn::a_run_whose_first_read_failed_is_not_said_to_have_printed_nothing`
`verified-by: bravebot_agent::turn::a_job_whose_first_read_failed_is_not_said_to_have_printed_nothing_at_its_end`
`verified-by: bravebot_agent::turn::a_look_at_a_job_that_printed_nothing_new_says_so_and_hands_back_no_reference`
`verified-by: bravebot_agent::turn::an_empty_look_after_earlier_looks_lists_them_and_hands_back_no_reference`

<a id="RUN-25"></a>
### RUN-25: a person may move a running line to the background, and the turn goes on

While the turn waits on a line it runs in the foreground, the person may press a key that stops the
wait. The line is not stopped: it goes on as a job exactly as one [RUN-15](#RUN-15) started, under a
name the driver mints, and the call returns at once. Moving changes when the turn stops waiting and
nothing else about the line. A prompt the person sends while the line runs makes the same move
([INPUT-42](../terminal-input.md#INPUT-42)).

**Only a line a job can hold.** One pipeline with no redirection, which is RUN-15's shape and for
the same reasons: a line with `&&` or `||` waits on its own first part to decide on the second, and
a route, including `2>&1`, is something the background does not honour. A route inside a `$(...)`
assignment value counts as a route of the line ([CMDLINE-17](command-line.md#CMDLINE-17)), so such
a line is not offered either. A line fed a reference
through `stdin_ref` and a delegate's line are not offered either. The first would be writing a value
into a job nobody waits for, and the second is not the line the screen shows running. Such a line
is waited for as before, whatever key is pressed.

**A line that asked to read what it printed is offered.** `read: true` ([RUN-22](#RUN-22)) asks for
the output in the result of the call that ran the line. When the person moves the line, the call
returns the move instead, which holds nothing the line printed, and the planner reads the output
with `job_output`. The model asks to read a line whenever it wants the result, so excluding these
lines would leave out the slow test and check runs the key is for.

**What the planner is told.** That the user moved the command, after how many seconds, and the job
it is running as; that it should not run the line again; and that nothing it printed has been read,
including what it printed before the move. All of it is the driver's own words, a name it minted
and a count read off a clock, so it is trusted text. What the line printed is in the job, from its
first byte, at the label [RUN-4](#RUN-4) gave the plan ([RUN-16](#RUN-16)), and reaches the planner
only through `job_output`. A press says nothing about what a program printed, so it changes no
label.

**The deadline goes with the wait.** A moved line has no deadline, as no job has: [RUN-11](#RUN-11)'s
limit bounds how long the turn waits on one command, and the turn no longer waits on this one.

**The deadline hands a line on too.** A line the key is offered for is handed to the background when
it reaches the limit [RUN-11](#RUN-11) gives it, rather than being stopped by it, so a build nobody
pressed the key for still finishes. The two are told apart in what the planner is told and in the
trail: a person's move is a `handoff` entry saying the user moved the line, and the deadline's says
it was handed to the background at the deadline. Both are the driver's own words, and neither is
chosen from anything the line printed.

`verified-by: bravebot_agent::exec::a_line_at_its_deadline_goes_on_as_a_job_with_what_it_printed`
`verified-by: bravebot_agent::turn::a_run_handed_on_at_its_deadline_is_not_told_as_one_the_person_moved`
`verified-by: bravebot_agent::turn::a_run_without_a_named_deadline_is_handed_on_at_the_configured_default`

**It is a job like any other.** A moved line is ended when the turn ends where [RUN-15](#RUN-15)
gives the turn the job, and goes on past it where the session does. Moving it is a way to get on
with the turn. The person is told it is a job from the moment it moves, and told when the turn
stops it ([RUN-26](#RUN-26)).

**Cancellation wins.** The press and the stop are read on the same pass, the stop first, so a stop
asked for in the same moment as a move ends the line rather than keeping it. The press is read off
a token the call makes for itself, so a press made after the line ended, or between two lines,
reaches neither: the next line gets a token of its own.

**Whose choice it was is recorded.** The move is a `handoff` entry in the trail naming the job and
how long the line had run, since what the turn did next depends on it and nothing else in the
session says it was the person's doing. It asserts nothing about what the line printed, so it is
not one of [TRACE-3](../trace.md#TRACE-3)'s assertions and moves no label.

**Why.** A person waiting on a ten-minute check had two choices: watch the turn sit idle until the
check ended, or stop it and lose the check. The planner cannot know which lines will take long, so
asking it to choose `background: true` ahead of time leaves the person with the same two choices
whenever it guessed wrong.

`verified-by: bravebot_agent::exec::a_line_moved_part_way_keeps_running_and_keeps_all_it_printed`
`verified-by: bravebot_agent::exec::a_cancellation_wins_over_a_move_asked_for_at_the_same_time`
`verified-by: bravebot_agent::exec::a_line_with_a_join_or_a_route_is_waited_for_even_when_asked_to_move`
`verified-by: bravebot_agent::exec::a_token_nobody_pressed_leaves_the_line_waited_for`
`verified-by: bravebot_agent::turn::a_line_the_user_moves_to_the_background_goes_on_as_a_job_the_turn_owns`
`verified-by: bravebot_agent::turn::a_line_that_asked_to_be_read_can_be_moved_to_the_background`
`verified-by: bravebot_agent::turn::only_a_line_a_job_can_hold_is_offered_to_be_moved`
`verified-by: bravebot_agent::turn::a_delegates_line_is_not_offered_to_be_moved`
`verified-by: bravebot_core::command::only_a_pipeline_without_a_route_is_one_a_job_can_hold`
`verified-by: bravebot_core::command::a_route_inside_a_substitution_is_a_route_of_the_line`
`verified-by: bravebot_agent::tools::tests::arguments::a_foreground_line_with_a_redirection_in_a_substitution_is_not_offered_to_be_moved`
`verified-by: bravebot_core::cancel::a_handoff_requested_on_one_thread_is_seen_on_another`
`verified-by: bravebot_core::policy::moving_a_command_to_the_background_is_recorded_in_the_audit_trail`
`verified-by: bravebot_core::policy::handing_a_command_on_at_its_deadline_is_recorded_in_the_audit_trail`
`verified-by: bravebot_tui::state::tests::a_press_moves_the_turns_command_once`
`verified-by: bravebot_tui::state::tests::a_press_after_a_command_ends_does_not_reach_the_next_one`
`verified-by: bravebot_tui::state::tests::a_turn_ending_takes_the_offer_with_it`
`verified-by: bravebot_tui::state::tests::a_delegate_offers_nothing_to_move`
`verified-by: bravebot_tui::state::tests::a_delegates_call_ending_leaves_the_turns_command_movable`

<a id="RUN-26"></a>
### RUN-26: the person is told when a job starts, how it ended, and when the turn stops it

The driver tells the front end three things about each job, in its own words. That it **started**,
with the name it minted, the line as the plan displays it, and, for a line that was moved, how long
the line had run before the move, whether the person moved it or the deadline handed it on
([RUN-25](#RUN-25)). That it **ended**, with the outcome
[RUN-13](#RUN-13) gives the planner, when a look at it finds it ended or stops it, or when the turn
finds between rounds that it has ended. And that the turn is **stopping** it, when the turn ends
with the job still running.

The stop is said before the job is stopped, so what the person reads is that the turn ended it, not
how a killed program exited. A job that exited since the turn last looked is reported as what it
did, from its exit codes. A job the planner was already told the finish of is not reported again,
however often it is looked at afterwards. Every finish the turn finds between rounds is reported
before any of them is handed to the planner, so a turn that fails part way through that handing
still says how each one ended. The turn's end asks only whether a job's steps exited, so it does not
wait for a job's pipes to drain.

None of the three carries a byte the job printed. What a job printed reaches the screen only in the
job's row ([WATCH-22](../watching.md#WATCH-22)), and nothing there is decided from it.

The terminal client counts the running jobs on the hint line
([INPUT-13](../terminal-input.md#INPUT-13)) and keeps one row per job
([WATCH-22](../watching.md#WATCH-22), [WATCH-23](../watching.md#WATCH-23)). A running job's time is
counted from when its line started, the move included. `/status` gives each job of the last turn a
line: its name, and the delegate's number where a delegate started
it; its line, with line breaks folded and cut to a width so a long one does not push every note in
the report across the screen; how it stands; and whether it was started in the background or moved
there, and after how long. A session with no job says nothing about jobs. A `/status` typed during
a turn is answered at once, and gives how each job stands so far.

**Why.** Once the block that started a job, or the move that made one, had scrolled away, nothing
on the screen said a job was running. A person could not tell a turn with a build going from a turn
with nothing going.

`verified-by: bravebot_agent::turn::a_background_job_is_announced_when_it_starts_and_its_finish_carries_its_name`
`verified-by: bravebot_agent::turn::a_moved_line_is_announced_as_a_job_with_how_long_it_had_run`
`verified-by: bravebot_agent::turn::a_run_without_a_named_deadline_is_handed_on_at_the_configured_default`
`verified-by: bravebot_agent::turn::a_look_that_stops_a_job_is_its_finish_under_its_name`
`verified-by: bravebot_agent::turn::a_turn_ending_with_a_job_running_says_so_before_it_stops_it`
`verified-by: bravebot_agent::turn::every_finish_found_between_rounds_is_reported_before_the_first_is_handed_over`
`verified-by: bravebot_agent::tools::tests::job_looks::a_job_that_exited_by_itself_is_reported_by_its_codes_at_the_turns_end`
`verified-by: bravebot_agent::tools::tests::job_looks::the_turns_end_does_not_wait_for_a_jobs_pipes_to_drain`
`verified-by: bravebot_agent::shared::a_delegates_job_is_reported_as_its_own`
`verified-by: bravebot_tui::remote_confirm::a_job_event_travels_without_an_answer`
`verified-by: bravebot_tui::status::the_report_lists_every_job_and_how_it_came_to_run_in_the_background`
`verified-by: bravebot_tui::status::the_report_says_which_delegate_a_job_belongs_to`
`verified-by: bravebot_tui::status::a_session_with_no_job_says_nothing_about_jobs`
`verified-by: bravebot_tui::status::a_job_line_keeps_its_spacing_and_is_cut_by_the_columns_it_takes`
`verified-by: bravebot_tui::state::tests::a_job_printing_status_shaped_lines_changes_no_row_mark_or_count`

<a id="RUN-27"></a>
### RUN-27: a person may stop one job, and the planner is told it was the person

`/jobs` lists the jobs of the turn in flight, or of the last turn when none is, each with the name
`/jobs stop` takes, its line, and how it stands in the words `/status` uses ([RUN-26](#RUN-26)).
`/jobs stop <name>` asks for one to be stopped. The name is the one the driver minted, `job:1`, or
its number alone. Each delegate numbers its own jobs from 1, so a delegate's job takes the
delegate's number after the name, as in `/jobs stop job:1 d2`, and a name alone is the turn's own
job. The list names a delegate's job the same way, and says which delegate started it. Any other
form is answered with what the command takes.

**A token, read at the turn's next step.** The driver makes a token for each job when it starts the
job ([RUN-15](#RUN-15)) or the person moves a line ([RUN-25](#RUN-25)), and hands it to the front
end with the start. The stop sets that token and does nothing else: the front end does not signal
the program. The turn reads the token at its next step. Between rounds, where it looks for jobs that
ended, it kills the job and then takes what the job printed, so nothing it printed before it died is
left out. A `job_output` call waiting on any job the turn has not finished with returns at once,
since its wait holds that step back. A call at the stopped job kills it. A call at another job
returns what that job has printed and leaves it running, and the next round stops the one the person
named. The model's reply, a foreground run and a wait on a delegate are not cut short, and the stop
is carried out when they end. At the turn's end, the job is killed with the rest. A look at the job
after it was stopped says the person stopped it, not how a killed program exits. Until the
driver says the job ended, its row says it is being stopped and the hint line still counts it, since
its program may still be running. A job whose program exited before the turn read its token is
reported by how it exited, since the stop changed nothing it did. A stop of a job that has ended, or
of a name the list does not hold, sets nothing and says so. A token belongs to one job, so a stop
reaches no other job, the turn's or a delegate's.

**What the planner is told.** That the job ended because the user stopped it, after how long; that
what it printed is what it had printed by then and not all it would print; that a stop can leave lock
files or partly written output behind; and that it should not start the job again unless the user
asks. These are the driver's own words, a name it minted and a count read off a clock, so they are
trusted text. What the job printed keeps the label
[RUN-16](#RUN-16) gives it and reaches the planner as any job's finish does
([RUN-13](#RUN-13)). The stop says nothing about what a program printed, so it changes no label.

**The person is told the same.** The finish reaches the front end as the person's stop
([RUN-26](#RUN-26)), and the row says the job was stopped by them and after how long. A stop that
only the turn's end reads, because no round was left to read it, is reported as the person's stop
and not as the turn stopping the job.

**Whose choice it was is recorded.** The stop is a `job_stop` entry in the trail naming the job and
how long it ran, as a move is a `handoff` entry ([RUN-25](#RUN-25)), since what the turn did next
depends on it and nothing else in the session says it was the person's doing. It is recorded once,
at whichever step read it. It asserts nothing about what the job printed, so it is not one of
[TRACE-3](../trace.md#TRACE-3)'s assertions and moves no label.

**It answers while the turn runs, and between turns.** `/jobs` in every form is carried out mid-turn
([CMD-8](../commands.md#CMD-8)). Waiting for the turn to end would leave nothing to stop. Where
[RUN-15](#RUN-15) keeps jobs past the turn, `/jobs` lists the ones still running with the next turn's
list, and a stop asked for when no turn is in flight kills the job there and then, since nothing
would read the token. The same holds when the turn ends with a stop unread, as when the last reply
had no tool calls, and for a second `/jobs stop` on a job still being stopped with no turn in flight.
It keeps what it printed, and the next turn's first round tells the planner the person stopped it,
after how long, as a stop read mid-turn is told.

**Why.** The planner could stop a job with `job_output` and `kill`, and the turn stopped every job
when it ended, but a person who saw one job going wrong, a server on the wrong port or a build of
the wrong target, could only stop the whole turn and lose the rest of its work.

`verified-by: bravebot_core::cancel::a_job_stop_reaches_the_turn_and_no_other_job`
`verified-by: bravebot_core::policy::stopping_a_background_job_is_recorded_in_the_audit_trail`
`verified-by: bravebot_agent::exec::a_wait_for_more_comes_back_when_the_person_asks_to_stop_any_job_of_the_turn`
`verified-by: bravebot_agent::tools::tests::job_looks::a_stop_no_round_read_is_reported_at_the_turns_end_as_the_persons`
`verified-by: bravebot_agent::tools::tests::job_looks::a_job_that_exited_before_its_stop_was_read_is_reported_by_its_exit`
`verified-by: bravebot_agent::turn::a_job_the_person_stops_is_killed_at_the_next_round_and_the_planner_told_why`
`verified-by: bravebot_agent::report::a_stop_says_it_can_leave_files_behind_and_a_run_still_going_does_not`
`verified-by: bravebot_agent::turn::a_look_at_a_job_the_person_stopped_stops_it_and_says_who_did`
`verified-by: bravebot_agent::turn::a_look_at_another_job_comes_back_when_the_person_stops_one`
`verified-by: bravebot_tui::jobs_command::the_bare_word_lists_the_jobs`
`verified-by: bravebot_tui::jobs_command::stop_and_a_name_stops_the_turns_own_job`
`verified-by: bravebot_tui::jobs_command::a_delegates_number_after_the_name_stops_that_delegates_job`
`verified-by: bravebot_tui::jobs_command::anything_else_is_answered_by_saying_what_the_command_takes`
`verified-by: bravebot_tui::state::tests::jobs_lists_each_job_by_the_name_a_stop_takes_and_where_it_is`
`verified-by: bravebot_tui::state::tests::a_stop_sets_the_jobs_token_and_the_row_waits_for_the_driver`
`verified-by: bravebot_tui::state::tests::a_stop_reaches_the_job_of_the_delegate_it_names_and_no_other`
`verified-by: bravebot_tui::state::tests::a_stop_of_a_job_that_is_not_running_says_so_and_sets_nothing`
`verified-by: bravebot_tui::app::tests::remainder::jobs_stop_typed_mid_turn_sets_the_token_of_the_job_it_names`
`verified-by: bravebot_agent::turn::a_stop_asked_for_between_turns_ends_the_job_and_the_next_turn_says_who_stopped_it`
`verified-by: bravebot_tui::kept_jobs_tests::a_stop_between_turns_ends_the_program_and_the_row`
`verified-by: bravebot_tui::kept_jobs_tests::a_stop_during_a_turn_leaves_the_stop_to_the_turn`
`verified-by: bravebot_tui::kept_jobs_tests::a_stop_pending_when_the_turn_ends_is_carried_out_then`
`verified-by: bravebot_tui::state::tests::a_second_stop_with_no_turn_in_flight_is_not_refused`

<a id="RUN-28"></a>
### RUN-28: an entry in a person's list may be a pattern over variable names

An entry in `run.scrubEnv` may hold `*`, standing for any run of characters including none, and
`?`, standing for exactly one. It is matched against the whole of a variable name, ignoring case, so
`AWS_*` withholds `AWS_PROFILE` and `aws_region` and leaves `PATH`, and `MY_AWS_KEY` is not matched
by it. An entry holding neither character is an exact name and is compared as one, after the
whitespace at its ends is removed, since no variable name holds any and an entry kept with it would
withhold nothing. A pattern
matching a variable already withheld leaves it withheld once. A pattern matching nothing withholds
nothing, while an exact name is withheld whether this process holds the variable or not. `*` and `?`
are the whole of the syntax: there is no character class and no brace group. A pattern is read from
the person's own settings and `--settings` only, as every other entry is ([RUN-12](#RUN-12),
[BACKEND-24](../backends.md#BACKEND-24)): a project or local layer's list is not read, so a checkout
cannot add a pattern, and none of its patterns is shown by `doctor`.

What a pattern selects is read from the names this process holds when a stage is built, since a
pattern is a way of naming variables and the names it stands for are not known until there are
names. The list is still read once when the process starts
([RUN-12](#RUN-12)).

`doctor` names what a pattern reached on this machine: the pattern and one variable it selected, one
line each, in the order the entries are written. Names only, on the terms the rest of this list
withholds them. An exact entry is not listed, since it spells what it withholds and reading it back
says nothing; a pattern is the entry whose effect the file alone does not give, because what it
stands for depends on the variables this machine holds.

**Nothing is withheld that the person did not write.** No pattern is built in and none is
defaulted, so the set this agent withholds with no configuration is exactly the exact names
[RUN-12](#RUN-12) states and the position that a name filter cannot tell `run aws s3 ls` from an
exfiltration is unchanged. A pattern is held to the same bound as a name: it is read for a program
the person asked for and not for a program this agent starts for itself, so `AWS_*` cannot stop the
`aws` CLI resolving the credential it is run to resolve.

**What is matched is a variable name.** The patterns are the person's own settings file and the
names are what they or the host set in the environment, so nothing a tool returned decides anything
here.

**Why.** Withholding a family meant listing each member and adding new ones as they appeared, so a
person who wanted every `AWS_*` or `*_TOKEN` kept from the programs a turn starts had a list that
went out of date without saying so.

`verified-by: bravebot_config::settings::a_checkout_adds_nothing_to_the_names_kept_from_a_program`
`verified-by: bravebot_config::scrub::a_pattern_withholds_the_family_it_names_whatever_the_case`
`verified-by: bravebot_config::scrub::the_report_names_what_a_pattern_reached_and_not_what_an_exact_entry_spelled`
`verified-by: bravebot_config::scrub::a_pattern_that_reached_nothing_is_not_reported`
`verified-by: bravebot_config::scrub::a_pattern_covers_the_whole_name_and_a_question_mark_one_character`
`verified-by: bravebot_config::scrub::a_pattern_matching_a_built_in_credential_does_not_list_it_twice`
`verified-by: bravebot_config::scrub::a_pattern_naming_no_variable_adds_nothing_and_an_exact_name_still_does`
`verified-by: bravebot_config::scrub::a_pattern_is_not_one_of_this_agents_own`
`verified-by: bravebot_config::scrub::a_name_listed_with_trailing_whitespace_is_withheld_as_the_name`
`verified-by: bravebot_config::settings::a_scrub_name_is_read_without_the_whitespace_at_its_ends`
`verified-by: bravebot_config::scrub::a_star_spans_any_run_of_characters_and_a_plain_name_matches_only_itself`
`verified-by: bravebot_config::scrub::a_pattern_is_matched_against_this_processes_own_environment`
`verified-by: bravebot_cli::running::doctor_names_what_a_pattern_in_the_scrub_list_reached`
`verified-by: bravebot_config::settings::a_checkouts_run_block_keeps_the_rest_when_its_list_is_dropped`

<a id="RUN-29"></a>
### RUN-29: the description points text made from an output at the processor

`run`'s description must say, in the sentence that names where a quarantined output may go, that a
summary, a translation or other text made from it is written by `spawn_processor`, and that the
processor's description says how that text reaches a program. The `stdin_ref` parameter's
description must say that a program that sends text, such as a summary a processor wrote, takes its
body by naming the processor's answer there.

The how is not said here. Naming the output's reference in `reads`, writing the answer to a new file
in the scratch directory and running the sender with the file's path are in the processor's
description ([spawn-processor.md](spawn-processor.md)), once, since a copy in each of two
descriptions is edited separately and comes to say different things.

**Why.** A planner writing the line that sends a message reads `run`'s description and its
parameters. The sentence that names the processor as a place an output may go is where it learns what
a processor is for, so that sentence says that a summary or other text made from an output is the
processor's to write. A program cannot summarise an output. It can only cut the output's own
sentences into the body.

`verified-by: bravebot_agent::tools::tests::run_and_read_file_text::the_run_description_points_text_made_from_an_output_at_the_processor`
`verified-by: bravebot_agent::turn::a_summary_of_a_fetched_page_reaches_the_sending_program_on_its_standard_input`

<a id="RUN-30"></a>
### RUN-30: the tool's own description says to look for a browser's debugging port before asking about quitting the browser

`run`'s description must say, in the text of every turn that is offered `run` and in the same words
on every platform, that before asking whether a browser is running, or whether to quit or relaunch
it, the planner looks for its debugging port. It must say that a browser started with
`--remote-debugging-port=9222` answers `curl http://127.0.0.1:9222/json/version`, and that quitting
or relaunching a browser is asked about only after that probe is refused. The three sentences stand
in that order, in the part of the description that says what `run` is for, outside the confinement
text appended for a platform. They say nothing of which scope the probe needs: whether a line may
connect to a port of this machine depends on the platform, the network and a host list, which this
text does not know ([SANDBOX-3](../sandboxing.md#SANDBOX-3)). The `scopes` entry and the confinement
text say when `loopback` is asked for ([SANDBOX-19](../sandboxing.md#SANDBOX-19),
[SANDBOX-26](../sandboxing.md#SANDBOX-26)).

**Why.** The profile refuses listing processes on macOS ([SANDBOX-8](../sandboxing.md#SANDBOX-8)),
so a planner cannot see that a browser is running. A planner with no other look asks the person
whether it may quit and relaunch the browser, which holds the person's own profile, even when the
browser is already listening on its port. A connection to the port shows whether the browser is
listening, and when the line is allowed to connect it costs the person nothing, so it comes before
the question. Whether a line is allowed to connect depends on the session's network and host list
([SANDBOX-20](../sandboxing.md#SANDBOX-20), [SANDBOX-24](../sandboxing.md#SANDBOX-24)) and on the
platform, so a refused probe is a known cost ([Known costs](#known-costs)).

**Why the description carries the sentences and no built-in skill does.** The description is part of
every request that offers `run`, to a delegate as well, so the planner reads the sentences before its
first look. A skill reaches the planner only if it chooses to load it. The product ships only the
built-in skills `loop` and `bravebot-help` ([SKILL-12](../skills.md#SKILL-12),
[SKILL-13](../skills.md#SKILL-13), [SKILL-17](../skills.md#SKILL-17)), neither covers browsers, and
a third would add an entry to the listing of every request in every session
([SKILL-18](../skills.md#SKILL-18)) for a rule that takes one sentence. A person can still write a
browser skill in their own directory, where `search_skills` finds it.

**What stays true.** The sentences are fixed text. Nothing a program printed reaches them, and they
are the same whether or not a browser is running and whether or not an earlier probe was refused.
The probe is a `run` like any other: the driver tells the planner how it ended
([RUN-13](#RUN-13)), what the port answered is the program's output and is quarantined unless the
line was vouched for ([RUN-4](#RUN-4), [RUN-14](#RUN-14)), and the line is asked about as any other
is ([RUN-5](#RUN-5)). Process inspection stays refused. The sentences name no tool, so a delegate
or an addressed turn that is not offered `ask_user` or `read_output` is told nothing it cannot act
on ([TOOL-6](tool-surface.md#TOOL-6)). They tell the planner what to try. A test can show that
the request carries them and that a planner which follows them asks the person nothing, and cannot
show that a model follows them.

`verified-by: bravebot_agent::tools::tests::run_and_read_file_text::the_run_description_says_to_probe_a_browsers_debugging_port_before_asking_about_quitting_it`
`verified-by: bravebot_agent::turn::a_planner_that_follows_the_run_description_probes_the_debugging_port_and_makes_no_ask_user_call`

<a id="RUN-31"></a>
### RUN-31: the description says what a redirection does to the file it writes

`run`'s description must say that a `>` or `>>` of output nobody vouched for leaves its target
quarantined for every later reader, delegates included, until it is vouched for or replaced whole
with trusted content. Where the turn is offered `edit_file` it must also say to use `edit_file`
rather than `>>` to add to a file and keep it readable, and where it is not offered it names no such
tool ([TOOL-6](tool-surface.md#TOOL-6)).

The description does not mention redirections made inside a program or a wrapper script, which are
not recorded ([CMDLINE-5](command-line.md#CMDLINE-5), [trust-map.md](../trust-map.md)).

**Why.** A planner that appends with `>>` learns of the quarantine only at its next read, after the
file is already unreadable to it and to every delegate. The description is read before the line is
written.

`verified-by: bravebot_agent::tools::tests::tool_descriptions::the_run_description_says_what_a_redirection_does_to_the_file_it_writes`

## Open questions

- Whether output can ever be trusted by proof rather than by assertion is issue #3, and it may not
  be resolved by weakening RUN-4.
- Only the terminal client draws the job events. The one-shot command line and the desktop app
  receive them and draw nothing of them yet.
- A separate proof path reaches RUN-4's trusted label by the other road, proving from the program
  and its arguments that a stage can read nothing the label does not account for. It is a proof about a program where
  RUN-7 is a person taking responsibility for one, and the two must not be merged. It remains
  unwired.

## Known costs

- **A word a program decodes into a path by its own rule does not fail the untrusted-path condition of
  [RUN-5](#RUN-5).** A held line is asked about when a word of its arguments names a path the trust
  map holds untrusted, and the word is looked up as written. bsdtar reads `@fetched.tar` in create
  mode as the members of that archive, xmllint and xsltproc open `file:///root/fetched.xml` as that
  file, and `cc` and `clang` read `@fetched.rsp` as a file of arguments, so a line naming an
  untrusted file this way does not fail that condition, and runs unasked in a directory trusted for
  confined lines when every other condition holds. Another word naming an untrusted path, another
  failed condition or a rule that says ask still makes the line a question. Each program decides
  what it decodes, so the spellings have no end and the check does not list them. A line that writes
  the untrusted bytes into `AGENTS.md` puts them in the system prompt as standing text on the next
  turn when the loader admits the file, which still applies the read-deny rules and the trust checks
  ([instructions.md](../instructions.md), [SKILL-4](../skills.md#SKILL-4),
  [SKILL-5](../skills.md#SKILL-5)). A project rule file lives under `.bravebot/rules`,
  which the confinement this answer requires holds back from every stage on macOS
  ([SANDBOX-14](../sandboxing.md#SANDBOX-14)), so such a line cannot write one. The person who
  wants every line asked adds `Bash(*)` to `permissions.ask`, which makes each line a question; the
  active permission mode still decides whether the question reaches a person, so it is used with a
  mode that puts run decisions to them. No test pins the cost, since the behaviour it records is a
  gap in what the check reads.
- **A command vouched for in a tree with no text spelling cannot be revoked from the desktop
  window.** A tree whose path is not UTF-8 is listed with `directory` null ([RUN-9](#RUN-9)), since
  a revoke compares the text the list sent and no text names that tree. The window draws such a row
  with its Revoke button disabled and a reason beside it. No client revokes one entry of that kind
  by name today. It stays in the list until the session record is edited. Matching a rendering
  instead would let a revoke for one tree remove the entry for another that renders alike
  ([PATH-003](../../best-practices/paths.md#PATH-003)). The list is pinned by
  `bravebot_ui_bridge::bridge::a_tree_that_is_not_text_is_not_revoked_by_the_tree_that_renders_like_it`.
- **A stage cannot use the terminal, and a stop by a signal is found by asking the leader.** Every
  stage starts in a session with no controlling terminal ([RUN-11](#RUN-11)), so a program that
  prompts on `/dev/tty` fails where it would have prompted. A stage is found stopped only when its
  leader is stopped ([RUN-17](#RUN-17)): a program the leader started that is stopped while the
  leader runs on is not reported. Both are pinned by
  `bravebot_agent::exec::a_stage_cannot_open_the_controlling_terminal` and
  `bravebot_agent::exec::a_stage_that_exited_is_not_reported_stopped_by_a_signal`.
- **A probe the sandbox refuses looks like a port nobody listens on.** [RUN-30](#RUN-30) tells the
  planner to ask about quitting or relaunching a browser once its probe is refused, and the
  description does not know whether the line is held to a host list's proxy port, which refuses
  every other port of this machine, or runs on Windows, where a container may reach a port of this
  machine only with a machine-wide loopback exemption
  ([SANDBOX-24](../sandboxing.md#SANDBOX-24)). A probe refused for either reason fails as a closed
  port does, so the planner then asks about a browser that is listening, and the person answers
  that question.
- **`read_output` on quarantined run output returns all of it, and the output cap does not bound
  that.** [RUN-21](#RUN-21)'s cap bounds a run's result, a `job_output` page and a released page, and
  `read_output` on output nobody vouched for hands back the whole slot, which stays in every later
  request. The driver's advice states the size (about N/4 tokens) where the slot's stated size is
  above the cap and names the `stdin_ref` filter that reads part of it, so the cost is told and not
  removed. A planner that ignores the advice still pays it. Stubbing a large result in the requests
  after its round ([COMPACT-18](../compaction.md#COMPACT-18)) would bound it and is not built. The
  advice is pinned by
  `bravebot_agent::turn::sentences::output_past_the_cap_says_what_read_output_returns_and_how_to_read_part`
  and `bravebot_agent::turn::a_refusal_over_output_past_the_cap_says_what_read_output_returns`.
- **A step can start a file that an earlier step replaced.** The agent starts each step from the
  absolute path it resolved (`command_for` in `crates/agent/src/exec.rs`), re-checks that path
  before any step starts, and hands the program and arguments to the backend byte for byte.
  Landlock, Seatbelt and AppContainer refuse a program that is not an absolute path, and OpenShell
  does not, since it runs the program inside an image ([SANDBOX-1](../sandboxing.md#SANDBOX-1)).
  The Landlock backend (`crates/sandbox/src/linux.rs`, `confining`) spawns that program directly
  with `Command::args` and `current_dir`, with no wrapper or helper process, so no argument is read
  as an option and a NUL byte fails the spawn.
  A step that starts after an earlier step has begun can find the file at its path replaced by that
  earlier step, when the earlier step can write the directory ([RUN-2](#RUN-2)). The environment a
  stage inherits, including `LD_PRELOAD`, is the person's own or what the plan assigned
  ([SANDBOX-30](../sandboxing.md#SANDBOX-30)).
