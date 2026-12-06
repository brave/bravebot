---
id: PRIVATE
title: Private values
status: normative
governs:
  - crates/core/src/private_values.rs
  - crates/core/src/policy.rs
  - crates/agent/src/tools.rs
  - crates/agent/src/permission_mode.rs
  - crates/agent/src/confirm.rs
  - crates/config/src/settings.rs
  - crates/config/src/managed.rs
  - crates/cli/src/doctor.rs
  - crates/cli/src/one_shot.rs
  - crates/cli/src/plain.rs
  - crates/tui/src/confirm/run.rs
  - crates/tui/src/confirm/grants.rs
  - crates/ui-bridge/src/turn.rs
  - crates/ui-bridge/src/wire.rs
  - crates/ui-bridge/src/acp.rs
  - ui/src/renderer/components/Transcript.tsx
  - ui/scripts/private-value-card.test.mjs
guards:
  - symbol: Policy::before_private_value_in_run
  - symbol: Policy::before_private_value_in_url
documented-by:
  - docs/website/docs/customize/configuration.md
  - docs/website/docs/customize/managed-settings.md
  - docs/website/docs/security/permissions.md
  - docs/website/docs/security/permission-modes.md
  - docs/website/docs/reference/run-tool.md
  - docs/website/docs/reference/tools.md
---

## Scope

A list of strings a person writes in their own settings file, such as the address of their account,
and what happens when a `run` line or a URL the planner wrote holds one of them. The line or the
download or fetch is put to the person every time, in every permission mode, with nothing able to
answer for them and nothing kept from their answer.

This is not credential detection. A credential is a value that announces itself, and what is done
about one is [credential-protection.md](credential-protection.md). A private value is a string only
the person can name, and a match moves no tier and changes no label: it adds one question to a line
or a URL that would otherwise have been answered by a rule, a remembered line, a kept host, the
trusted directory, a mode or the classifier. It only ever adds a question or refuses, so a wrong
list costs a question drawn or not drawn and grants nothing.

The tools covered are `run`, `fetch_url` and `download_url`. What they do otherwise is
[tools/run.md](tools/run.md), [tools/fetch-url.md](tools/fetch-url.md) and
[tools/download-url.md](tools/download-url.md). Who answers a question a mode may answer is
[permission-modes.md](permission-modes.md) and [auto-mode.md](auto-mode.md). A delegate's policy is
seeded with the register of the turn that spawned it, so its `run`, `fetch_url` and `download_url`
calls are compared as the turn's are. What is not covered is under Known costs.

## Clauses

<a id="PRIVATE-1"></a>
### PRIVATE-1: the register is what the person typed into their own files, and no other layer writes it

`permissions.privateValues` is an array of strings. It is read from the home settings file and from
the file `--settings` names, as `permissions.startInAuto` is, and from no other layer. A project or
local file that names it has the key ignored and `bravebot doctor` names the file. A managed file
that names it decides nothing, and `doctor` says so, naming the key and the file and never an
entry. The home file's entries and the named file's entries are joined, and neither can remove the
other's. An entry that is blank, or is not a string, is dropped. A key that is not an array, the key
at the top level of a file and the key inside another block list nothing. An entry is kept as typed,
with no trimming.

Nothing is added to the register by the program: no sign-in, no git identity and no environment
variable is read into it, so it holds what a person wrote and nothing else.

**Why.** The register decides what a person is asked about, and a question is how a person learns
that a command is about to carry something of theirs off the machine. A checkout or a managed file
that could write it could empty the question's reach with an entry that matches nothing, or fill it
until every line asks and the question stops meaning anything. Only the person knows which strings
are theirs, so only files the person wrote or named themselves are read. A blank entry would be a
substring of every line, which would ask about everything.

`verified-by: bravebot_config::settings::only_non_blank_strings_in_a_permissions_array_are_private_values`
`verified-by: bravebot_config::settings::a_checkout_layer_cannot_list_private_values`
`verified-by: bravebot_config::settings::the_home_and_named_private_values_are_joined_and_one_cannot_remove_the_other`
`verified-by: bravebot_config::settings::the_private_values_key_is_named_and_is_not_an_unread_key`
`verified-by: bravebot_config::settings::a_managed_file_cannot_list_private_values`
`verified-by: bravebot_cli::doctor::doctor_says_a_managed_file_naming_the_private_values_setting_decides_nothing`
`verified-by: bravebot_core::private_values::blank_entries_are_dropped`

<a id="PRIVATE-2"></a>
### PRIVATE-2: an entry matches as a substring of what the line or the URL will carry, in any case and once percent-decoded

A line is compared as the plan it compiled to and not as the planner wrote it: every step's program,
every argument after globs are expanded, every environment assignment written in front of a
program, the target of every redirection, and the directory the plan runs in. A URL is compared as
the planner wrote it. Each of these words is compared twice, as written and with every `%` and two
hexadecimal digits replaced by the byte they name, so `alice%40example.com` holds `alice@example.com`.
A `%` that is not followed by two hexadecimal digits is left as written and the rest of the word is
still compared. A byte that is not UTF-8 in the decoded form is compared as U+FFFD, so an escape such
as `%ff` elsewhere in the word does not hide an entry that is spelled with valid characters.

An entry matches where it is a substring of the word, ignoring ASCII case. A different local part, a
different domain, and an entry with a space where the address has a dot do not match. The match is
reported as one of two categories and nothing else: an entry containing `@` is an email address and
any other entry is a private value. Where entries of both match, the answer is the email address. The
matcher returns the category and not the entry or the part of the text that matched.

An empty register compares nothing, answers that nothing matched and records nothing.

**Why.** What leaves the machine is what the compiled plan holds, so a glob that expands to a file
named for the address would be missed by a comparison of the line as typed. A URL query is
percent-encoded where it carries an address, so a comparison of the raw text would let the person's
address go out in the one spelling a web client always writes. Case is not part of an address's
identity in the places it matters here. A substring match rather than equality is what finds the
value inside `mail=alice@example.com&x=1` and inside a path.

`verified-by: bravebot_core::private_values::an_entry_inside_longer_text_matches`
`verified-by: bravebot_core::private_values::matching_ignores_ascii_case`
`verified-by: bravebot_core::private_values::a_percent_encoded_entry_matches`
`verified-by: bravebot_core::private_values::a_bad_escape_is_left_as_written_and_the_rest_is_still_compared`
`verified-by: bravebot_core::private_values::an_escape_that_is_not_utf8_does_not_hide_an_entry_beside_it`
`verified-by: bravebot_core::private_values::an_escape_that_is_not_utf8_does_not_make_other_text_match`
`verified-by: bravebot_core::private_values::an_escape_that_is_not_utf8_does_not_join_the_text_around_it`
`verified-by: bravebot_core::policy::a_url_with_a_stray_non_utf8_escape_still_reports_a_listed_value`
`verified-by: bravebot_core::private_values::near_misses_and_unrelated_text_do_not_match`
`verified-by: bravebot_core::private_values::an_empty_register_matches_nothing`
`verified-by: bravebot_core::private_values::an_email_is_preferred_where_several_entries_match`
`verified-by: bravebot_core::private_values::a_value_anywhere_in_a_plan_is_found`
`verified-by: bravebot_core::private_values::the_directory_a_plan_runs_in_is_compared`
`verified-by: bravebot_core::private_values::a_value_in_either_side_of_a_join_is_found`
`verified-by: bravebot_core::private_values::the_categories_have_their_phrases`
`verified-by: bravebot_core::policy::a_run_holding_a_listed_value_is_reported_by_category_and_the_trail_omits_the_value`
`verified-by: bravebot_core::policy::a_url_holding_a_listed_value_is_reported_by_category_and_the_trail_omits_the_value`
`verified-by: bravebot_agent::turn::a_registered_value_produced_by_a_glob_in_the_compiled_plan_is_put_to_the_person`

<a id="PRIVATE-3"></a>
### PRIVATE-3: the comparison is made only on words the argument gate released, and a context that has met untrusted content compares nothing

The words compared are the planner's own: the `command` and `directory` of a `run`, and the `url` of
a `fetch_url` or `download_url`. They are compared after the gate that reads a planner's argument
has released them, and that gate releases them only while the planner's context has met nothing
untrusted, since a decision taken from words a page may have steered is refused
([labels.md](labels.md)). Where the context has met untrusted content the
comparison is refused with the same denial the argument gate gives. Nothing is compared and the call
does not go on, whatever the words say, so the answer to whether a person is asked is never taken
from words an attacker may have steered. With an empty register nothing is refused and nothing
changes.

The comparison adds no release of content and builds no labelled value: it reads text that is
already the driver's, as a comparison of a typed path with a rule does. It reads no byte of a
command's output, of a fetched body or of a child process's traffic.

**Why.** Comparing text is a decision, which [labels.md](labels.md) allows only from trusted words,
and the answer here decides whether a person is asked. If a context that has read a page could still be compared, a page could
write a line that holds the person's address in a spelling the comparison does not know and have it
run unasked, or write one that holds a harmless string and learn from the reply whether it matched.
Refusing the comparison in a fallen context keeps the answer a function of text the planner wrote
before anything untrusted was met. The comparison releases nothing, so no pinned count of releases in
[labels.md](labels.md) moves with it.

`verified-by: bravebot_core::policy::a_fallen_context_is_refused_and_nothing_is_compared`
`verified-by: bravebot_core::policy::with_nothing_listed_the_private_value_gates_answer_none_and_record_nothing`
`verified-by: bravebot_core::policy::with_nothing_listed_a_fallen_context_is_not_refused_by_the_private_value_gates`
`verified-by: bravebot_agent::turn::a_command_line_and_its_directory_are_read_through_the_argument_gate`
`verified-by: bravebot_agent::turn::a_proposed_url_is_read_through_the_argument_gate`
`verified-by: by-construction (the matcher in crates/core/src/private_values.rs takes text and returns a category, calls no declassify and builds no Labelled; the two gates that call it are guarded above and are reached only after the argument gate in crates/agent/src/tools.rs; make check-spec holds the pinned release counts in labels.md)`

<a id="PRIVATE-4"></a>
### PRIVATE-4: a deny rule refuses first, and after that nothing but a person answers

A `deny` rule that covers the line or the URL refuses it first, with no question, as it does without
a register. A line or a URL that holds a private value and is not denied is put to the person. No
other answer stands in for theirs: not an `allow` rule, not a remembered line, not a host kept for
the session, not the trust of the directory, not a vouched entry, and not any permission mode. The
classifier of auto mode is not consulted about it, so its model is not sent the request. Accepting
runs and bypassing do not answer it either. A person who chose bypassing is asked about these.

A remembered line is not read for a line that holds a private value, so it is neither consulted nor
counted as the reason a question was not asked.

**Why.** The questions a rule, a mode or a kept answer closed were closed about a line or a host
without the person having read this value in it, and a standing answer that covered it would send
the value out unasked every time. A `deny` rule is the person's own statement that something does
not happen, so it holds first and the register does not reopen it. Bypassing is the person's choice
to stop being asked about effects, and this question is about one of the few effects they said in
advance they want to be asked about, so the later and more specific statement wins.

`verified-by: bravebot_agent::turn::a_deny_rule_refuses_a_registered_value_without_asking`
`verified-by: bravebot_agent::turn::a_fetch_to_a_host_a_rule_allows_is_put_to_the_person_when_the_url_holds_a_registered_value`
`verified-by: bravebot_agent::turn::a_fetch_of_a_host_kept_for_the_session_is_put_to_the_person_when_the_url_holds_a_registered_value`
`verified-by: bravebot_agent::turn::a_run_covered_by_a_remembered_line_is_put_to_the_person_when_it_holds_a_registered_value_and_a_remember_answer_records_nothing`
`verified-by: bravebot_agent::turn::a_registered_value_produced_by_a_glob_in_the_compiled_plan_is_put_to_the_person`
`verified-by: bravebot_agent::turn::auto_mode_does_not_consult_the_classifier_about_a_registered_value`
`verified-by: bravebot_agent::permission_mode::no_mode_answers_a_request_carrying_a_private_value`

<a id="PRIVATE-5"></a>
### PRIVATE-5: the question names the category and the trail names the tool and the category, and neither holds the value

A question about a line or a URL that holds a private value carries the category and says one
sentence: the line or the URL holds an email address or a private value that the person registered,
so it is asked about every time and no answer is remembered. The sentence is in the catalog, and
the category is its only variable. The question shows the command or the URL as it does for any
other, and the planner wrote those words. Nothing else in the question is derived from the entry.

The trail records one line for a match, naming the tool and the category and saying that the call
was put to the person whatever else would answer, and holds no userinfo, path, query or entry, as
every trail line does ([trace.md](trace.md)). It records nothing
when nothing matched. No result sent to the planner, no message to the classifier and no formatted
form of the register or of a policy holds an entry: the register's `Debug` shows a count.

**Why.** A question that echoed the matched entry back would put the value into every place a
question is kept, among them the transcript, a remembered session, a trail and a processor's input,
which makes those places hold the thing the person registered because they did not want it carried
about. The category is what lets the person see why they were asked without that.

`verified-by: bravebot_agent::turn::a_prompt_for_a_registered_value_never_holds_the_value`
`verified-by: bravebot_core::policy::a_run_holding_a_listed_value_is_reported_by_category_and_the_trail_omits_the_value`
`verified-by: bravebot_core::policy::a_url_holding_a_listed_value_is_reported_by_category_and_the_trail_omits_the_value`
`verified-by: bravebot_core::private_values::debug_does_not_print_the_entries`
`verified-by: bravebot_core::private_values::the_categories_have_their_phrases`

<a id="PRIVATE-6"></a>
### PRIVATE-6: a yes is for that one line or URL, and nothing is remembered or kept from it

A yes runs that line, or fetches or downloads that URL, once. The endorsement is the one every run and
fetch has: it names that exact plan or URL and is spent by it, so a second URL on the same host, a
second line with the same program and a repeat of the line that was approved are each asked about
again. Nothing is recorded as remembered, no host is kept for the session, no credential scope or
reach is kept, and no directory is vouched for.

The question offers no answer that lasts. The terminal client draws no key for one and takes none
from a person who presses it. The line mode takes a standing answer typed there as a refusal. The
desktop card draws no button for one. An answer for one that arrives from a window, a phone or an
editor is read as the one-time yes, and a refusal stays a refusal. The agent says on the request
whether a lasting answer may be offered, and each front end reads that and works nothing out of its
own.

**Why.** A lasting answer to this question is a statement about every later line that holds the
value, which nobody has read. The question says it is asked every time, and the keys that remember
are the ones a hand reaches for out of habit, so the question is the one place where they are not
drawn at all.

`verified-by: bravebot_agent::turn::an_approval_for_a_registered_value_is_not_spent_on_another_url`
`verified-by: bravebot_agent::turn::a_run_covered_by_a_remembered_line_is_put_to_the_person_when_it_holds_a_registered_value_and_a_remember_answer_records_nothing`
`verified-by: bravebot_agent::turn::a_fetch_of_a_host_kept_for_the_session_is_put_to_the_person_when_the_url_holds_a_registered_value`
`verified-by: bravebot_agent::permission_mode::no_mode_answers_a_request_carrying_a_private_value`
`verified-by: bravebot_tui::confirm::run::a_run_holding_a_registered_value_offers_no_key_that_remembers_and_ignores_them`
`verified-by: bravebot_tui::confirm::grants::a_fetch_holding_a_registered_value_offers_no_keep_host_key_and_ignores_it`
`verified-by: bravebot_cli::plain::a_run_holding_a_registered_value_is_asked_with_the_category_and_a_yes_or_a_no`
`verified-by: bravebot_cli::plain::a_fetch_holding_a_registered_value_is_asked_with_the_category_and_a_yes_or_a_no`
`verified-by: bravebot_ui_bridge::answering_tests::a_standing_answer_to_a_private_value_run_or_fetch_is_read_as_the_one_time_yes`
`verified-by: bravebot_ui_bridge::acp::a_private_value_run_or_fetch_reads_with_its_category_and_offers_no_standing_answer`
`verified-by: by-construction (the desktop window is not a crate this workspace compiles; ui/scripts/private-value-card.test.mjs renders a run card and a fetch card that carry a private value and holds that neither offers the button that remembers or keeps the host, that a forged or lasting answer sends the one-time yes, and that a card without the field draws as before; make check-ui runs it)`

<a id="PRIVATE-7"></a>
### PRIVATE-7: where nobody can be asked, the run, the fetch or the download is refused and nothing happens

A session with nobody to put the question to refuses a line or a URL that holds a private value and
runs nothing, fetches nothing and downloads nothing. It says so as it says it for any refused
question. A one-shot run that lets a program answer permission questions does not put this one to
that program: the program is not the person. Bypassing and an `allow` rule do not change this where
no person is there, because they do not answer the question ([PRIVATE-4](#PRIVATE-4)) and nothing
else does. An ordinary line and an ordinary URL in the same session go as they did.

**Why.** The question is the whole of the protection, and an effect that went ahead because the
question could not be asked would be the register failing in the one case where the person is not
watching.

`verified-by: bravebot_agent::turn::an_unattended_run_holding_a_registered_value_is_refused_and_runs_nothing`
`verified-by: bravebot_cli::one_shot::a_run_holding_a_registered_value_is_not_put_to_a_program_that_approves_everything`
`verified-by: bravebot_cli::one_shot::a_fetch_holding_a_registered_value_is_not_put_to_a_program_that_approves_everything`

<a id="PRIVATE-8"></a>
### PRIVATE-8: every front end that asks the question says the category sentence

The terminal client draws the sentence in the run box and the fetch box. It takes a yes only from a
draw that shows it, so a box too small to hold the sentence cannot be answered. The line mode prints
it above the answer line. The desktop window draws it as a row of the card from the category the
bridge sends, and the bridge sends a category on a run or a fetch only when it holds a value. The
editor protocol puts it into the words of the permission request. Each front end shows it as the
terminal does and offers no lasting answer ([PRIVATE-6](#PRIVATE-6)).

**Why.** A question that does not say why it is being asked looks like the ordinary question that a
person has learned to answer with the key that remembers. The sentence is what tells them this one
is different, and a front end that left it out would give the same words to a different question.

`verified-by: bravebot_approval::lib::a_question_holding_a_private_value_says_so_on_its_second_line_and_only_then`
`verified-by: bravebot_tui::confirm::run::a_run_holding_a_registered_value_draws_its_category_row`
`verified-by: bravebot_tui::confirm::run::a_run_holding_a_registered_value_takes_no_yes_from_a_draw_that_cuts_off_its_category_row`
`verified-by: bravebot_tui::confirm::run::a_run_holding_no_registered_value_draws_no_category_row_and_offers_every_key`
`verified-by: bravebot_tui::confirm::grants::a_fetch_holding_a_registered_value_draws_its_category_row`
`verified-by: bravebot_tui::confirm::grants::a_fetch_holding_a_registered_value_takes_no_yes_from_a_draw_that_cuts_off_its_category_row`
`verified-by: bravebot_tui::confirm::grants::a_fetch_holding_no_registered_value_draws_no_category_row_and_offers_the_session_key`
`verified-by: bravebot_cli::plain::a_run_holding_a_registered_value_is_asked_with_the_category_and_a_yes_or_a_no`
`verified-by: bravebot_cli::plain::a_fetch_holding_a_registered_value_is_asked_with_the_category_and_a_yes_or_a_no`
`verified-by: bravebot_ui_bridge::wire::a_run_and_a_fetch_carry_the_private_value_category_only_when_they_hold_one`
`verified-by: bravebot_ui_bridge::acp::a_private_value_run_or_fetch_reads_with_its_category_and_offers_no_standing_answer`
`verified-by: by-construction (the desktop window is not a crate this workspace compiles; ui/scripts/private-value-card.test.mjs renders the run card and the fetch card and holds that each draws one row with the sentence from the category the bridge sent and never a value, that the row is not drawn for a card without the field, and that a forged category is drawn as text; make check-ui runs it)`

## Known costs

- **`download_url` has no end-to-end test of its own.** It calls the same gate as `fetch_url` after
  its own rule refusal. The tests above exercise `run` and `fetch_url`, so a change that drops the
  gate from `download_url` alone is not caught by a test.
- **Only three tools are compared.** A `web_search` query, a fetch an installed plugin makes, a call
  to an MCP server's tool, a connector call and a message to another session are not compared with
  the register. A value the planner puts into one of them leaves without the question.
- **A manifest run reads no register.** The steps a manifest plan may hold have no `run`,
  `fetch_url` or `download_url`, and the runner that executes the plan in `crates/agent/src/manifest.rs`
  never reads the register. The register is handed to the task for such a run and nothing in the
  runner uses it. A value in the request of a connector call or in the arguments of a step is not
  compared. Nothing in this spec makes a manifest run ask about a private value.
- **A value split across arguments, or built by a program, is not found.** The comparison is of the
  words in the plan. `curl -d a=alice -d b=@example.com` and a program that assembles the address
  from parts hold no entry. The same holds where a program reads the value from a file or from
  standard input.
- **An assignment form and the line as written are not compared.** An environment assignment written
  in front of a program is compared as the plan holds it. A `NAME=$VAR` form that takes the value
  from the environment of the session is not, since the value is not in the plan, and the line
  as the planner typed it is not compared apart from the plan it compiled to.
- **What the line does after it starts is not compared.** Output a program prints, the body a fetch
  returns and the traffic a child process makes on its own are not read, so a program the person
  approved for one line may send a registered value it reads elsewhere. Reading them would be
  reading untrusted bytes in the driver.
- **A substring match asks more than a whole-value match would.** An entry that is a short word is
  held by every line that has the word inside another. The person lists the strings they want asked
  about and can write the value in a longer form.
- **A value spelled with a percent escape that is not text is matched only by its replacement
  form.** An escape that decodes to a byte that is not valid UTF-8 is compared as U+FFFD, so an
  unrelated escape of that kind does not hide a value elsewhere in the word. An entry that itself
  holds such bytes is found in a URL only where the entry holds the same U+FFFD characters.
- **The register holds only what the person typed.** Nothing is read from a sign-in, a git
  identity or the environment. An address a person never listed is not asked about.
- **Bypassing asks.** A person who started a session that bypasses every check is still asked about
  a line or a URL that holds a registered value, and with nobody to ask it is refused
  ([PRIVATE-7](#PRIVATE-7)). That is the intended behaviour and is a change from what bypassing
  answers everywhere else.
- **A new match is a question, and a person who answers yes to every question is not stopped.** The
  question says what it is about and offers one answer that stands for one call. Nothing prevents a
  person from answering yes to each.
