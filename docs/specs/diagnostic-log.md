---
id: DIAG
title: The diagnostic log
status: normative
governs:
  - crates/diag/src/lib.rs
  - crates/diag/src/report.rs
  - crates/cli/src/bug_report.rs
  - crates/ui-bridge/src/bug_report.rs
  - crates/ui-bridge/src/bin/bravebot-rpc.rs
  - crates/ui-bridge/src/diagnostic_log.rs
  - crates/ui-bridge/src/arguments.rs
  - ui/src/main/bridge.ts
  - ui/src/main/index.ts
  - ui/src/renderer/components/AgentSettings.tsx
  - ui/src/main/bug-report.ts
  - ui/src/renderer/components/BugReport.tsx
  - crates/ui-bridge/src/window_fault.rs
  - ui/src/main/window-fault.ts
  - ui/src/renderer/fault.ts
  - ui/src/renderer/components/WindowFault.tsx
documented-by: docs/website/docs/reference/cli.md
---

## Scope

A file a person can attach to a bug report to say what went wrong on their machine: which host a
request failed against, with which status, how many attempts were made, whether a language server
or an MCP server started. It is for a human reading afterwards.

It is not [trace.md](trace.md). The trace is the audit trail of gate decisions and is part of the
session's record. This log is about the program's own failures and steps, is kept apart from any
session, and holds no decision a gate made.

## Clauses

<a id="DIAG-1"></a>
### DIAG-1: a line holds a host, a number or a fixed word, and nothing else

The log has no way to write a string of unknown origin. A host is taken from a URL with its
userinfo, path, query and fragment dropped, and is written as `?` if it holds anything that is not
a host character. Everything else is a count or a word fixed in the source. So a request or reply
body, a prompt, a file's content, a header value, a credential, a server's name for itself and the
text of a server's error are never written, and a byte a remote party chose cannot start a new
line.

**Why.** A person is asked to attach this file to a public issue. A log that kept the text of a
failure would carry a token from a URL, or a sentence a server composed, into a place nobody
reviewed. Holding it by what a field can be, rather than by each call site's care, is what makes
it true of the call site written next year.

`verified-by: bravebot_diag::lib::a_host_field_drops_userinfo_path_and_query`
`verified-by: bravebot_diag::lib::a_host_with_odd_bytes_is_written_as_a_question_mark`
`verified-by: bravebot_diag::lib::a_host_with_an_underscore_is_kept`
`verified-by: bravebot_net::lib::a_failed_request_is_logged_as_host_status_and_kind_only`
`verified-by: bravebot_cli::running::a_failed_request_leaves_its_host_and_status_and_no_content_in_the_log`

<a id="DIAG-2"></a>
### DIAG-2: a run's log is a private file under the state directory, and the oldest are removed

Each process writes its own file under `logs/` in the state directory, readable by its owner alone
in a directory readable by its owner alone. A `logs/` that is a link is stepped over rather than
followed, as every writer into the state directory steps over one, so the directory it leads to
keeps its mode and the file written there is still its owner's alone. Ten files are kept: making a
new one removes the oldest of those this program made, never the one just made, and leaves any
other file in the directory alone.

**Why.** The directory grows with every run otherwise, and the files name the hosts a person
talks to, which is theirs to share and nobody else's to read.

`verified-by: bravebot_diag::lib::the_log_and_its_directory_are_private`
`verified-by: bravebot_diag::lib::narrowing_does_not_follow_a_linked_log_directory`
`verified-by: bravebot_diag::lib::retention_keeps_the_newest_and_leaves_foreign_files`
`verified-by: bravebot_diag::lib::the_file_being_written_survives_retention_when_the_clock_is_behind`
`verified-by: bravebot_cli::running::a_failed_request_leaves_its_host_and_status_and_no_content_in_the_log`

<a id="DIAG-3"></a>
### DIAG-3: `--log-level` chooses how much is written, and a run that has nothing to report leaves no file

The levels are `error`, `info` and `debug`, each including the ones before it, and `error` is the
default. The file is made by the first line written to it, so at the default level a run that
fails nowhere leaves nothing behind. A word that is not a level is refused as an argument and the
run does not start.

**Why.** Most runs have nothing worth keeping, and a directory of empty files is noise. A
mistyped level read as the default would leave a person without the log they asked for, found out
only after the failure they wanted it for.

`verified-by: bravebot_diag::lib::a_line_above_the_level_is_not_written`
`verified-by: bravebot_diag::lib::no_file_is_made_until_a_line_is_written`
`verified-by: bravebot_cli::main::the_log_level_flag_is_taken_out_with_its_word_and_refuses_any_other`
`verified-by: bravebot_cli::running::a_log_level_that_is_not_one_is_refused`
`verified-by: bravebot_cli::running::the_level_on_the_command_line_reaches_the_log_and_the_default_is_error`

<a id="DIAG-4"></a>
### DIAG-4: an incognito session, or a machine with no home, writes no log

Neither creates the directory or a file in it. The desktop app's agent, `bravebot-rpc`, writes its
log where the terminal does, at the level it was started with, `error` unless `--log-level` named
another, and to nowhere on the same two conditions. A word that is not a level is refused as it is
by the terminal, and the agent exits with status 2 and does not serve.

**Why.** An incognito session adds nothing to the state directory, and a log that said where it
had been would be the trace the mode exists to avoid.

`verified-by: bravebot_diag::lib::a_log_with_no_directory_writes_nothing`
`verified-by: bravebot_cli::running::an_incognito_session_writes_no_log`
`verified-by: bravebot_ui_bridge::diagnostic_log::a_desktop_turn_that_cannot_reach_its_service_leaves_a_log`
`verified-by: bravebot_ui_bridge::diagnostic_log::a_desktop_agent_started_at_debug_writes_more_than_failures`
`verified-by: bravebot_ui_bridge::diagnostic_log::an_unknown_log_level_stops_the_desktop_agent`
`verified-by: bravebot_ui_bridge::arguments::a_named_log_level_is_served_with`
`verified-by: bravebot_ui_bridge::arguments::a_log_level_with_no_word_is_refused`
`verified-by: bravebot_ui_bridge::arguments::an_unknown_log_level_is_refused`
`verified-by: bravebot_ui_bridge::arguments::a_log_level_given_twice_is_refused`
`verified-by: bravebot_ui_bridge::no_state_directory::with_no_state_directory_there_is_no_bug_report_and_no_update_record`

<a id="DIAG-5"></a>
### DIAG-5: `doctor` and the desktop settings report name the directory the logs are in

`doctor` names `<state directory>/logs`. The desktop app's settings report names the same
directory and says whether this process writes logs there. The desktop bug report embeds the
settings report, so it names the directory too. Both give the name before any log exists, and
asking for it creates nothing. With no state directory the settings report names no directory, and
in an incognito process it says that no log is written.

**Why.** Asking somebody to attach the log is no use if they cannot be told where it is, and the
state directory moves with the profile variable, so the path is not one to be assumed.

`verified-by: bravebot_cli::doctor::doctor_names_the_diagnostic_log_directory`
`verified-by: bravebot_cli::running::doctor_names_the_log_directory`
`verified-by: bravebot_ui_bridge::settings::the_report_names_the_diagnostic_log_directory`
`verified-by: bravebot_ui_bridge::settings::with_no_home_the_report_names_no_log_directory`
`verified-by: bravebot_ui_bridge::settings::a_log_directory_that_is_not_text_is_sent_as_null`
`verified-by: bravebot_ui_bridge::bug_report::the_report_names_the_log_directory_when_there_is_no_log`
`verified-by: bravebot_ui_bridge::dispatch::the_settings_report_names_the_log_directory_before_any_log_exists`
`verified-by: bravebot_ui_bridge::no_state_directory::with_no_state_directory_there_is_no_bug_report_and_no_update_record`

<a id="DIAG-6"></a>
### DIAG-6: nothing in the program reads the log, and the `/log-review` skill is the one reader

No code path in the program opens a log file to decide, show or send anything. The log is written
and left for a person. The one question the program asks of the directory is the name of the newest
file, answered from the names alone ([DIAG-8](#DIAG-8)).

The one reader is the `/log-review` skill (`agents/skills/log-review/`), which a maintainer runs to
find defects in bravebot. It is development tooling and not part of the program. Its script opens a
log file for two things only: to copy it into a work directory and to count what it holds. Every
field of a line is a host, a number or a fixed word ([DIAG-1](#DIAG-1)), so the counts hold numbers
and fixed words and a host appears in them only as a pseudonym that is written nowhere. A line that
does not fit that shape is counted and never copied. No model output decides anything the script
does. Nothing a line holds, a host included, is written into an issue: the draft step replaces every
host found in the copied logs with `<host>` in every field a model wrote, and the skill's prompts
forbid quoting a line.

**Why.** With quarantine on, the planner and the driver never receive untrusted content and the driver does not branch
on it. A log that was read back by the program would be a channel from a remote party's failure into
the next decision, whatever the log was meant for. The skill keeps that rule because DIAG-1 limits
what a line can hold, the script reads the files to copy and count them and decides nothing from a
line, and what a model reads is data it is told to follow no instruction in, which reaches no issue.

`verified-by: by-construction (the crate exposes functions to write a line and to name the newest file, and none to read a file's content; the directory name is read by the CLI only to be passed to the writer, to be shown by doctor and to be handed to the naming function, and by the desktop bridge only to be handed to the naming function)`
`verified-by: by-construction (the log-review skill's script reads a log only to copy it into its work directory and to count it, so no model output and no line decides what the program does; make check-scripts runs agents/skills/log-review/selftest.py, whose test_pending_prints_no_line_of_a_log_to_stdout_or_stderr_and_writes_no_host_outside_the_copies pins that no line or host reaches a stream or a file outside the copies, test_the_digest_holds_no_host_and_a_host_is_the_same_pseudonym_everywhere_in_a_run and test_a_line_that_does_not_parse_is_counted_and_never_copied pin the digest to numbers, fixed words and pseudonyms, test_a_draft_scrubs_every_host_of_the_logs_and_the_home_directory_from_every_field pins that no host reaches an issue, and test_a_security_concern_is_held_and_never_sent_to_a_verifier_or_drafted pins that a concern is held and never posted)`

<a id="DIAG-7"></a>
### DIAG-7: a failed request, a retry and a server that did not start are recorded

A request that failed names its host, the kind of failure, what the request was for, the status
where there was one and how long it took, counted from when the request began. What it was for is
one of a list fixed in the source and chosen by the caller of the request, never from its URL, a
header, a reply or anything a server wrote: `unlabelled` (a caller that states none), `reply`,
`model_listing`, `account_model_listing` (the route that answers for one account, which a gateway
without it answers with 404), `embedding`, `image_generation`, `page_fetch`, `download`,
`web_search`, `image_registry`, `mcp_call`, `mcp_sign_in`, `update_check`, `usage_ping` and
`crash_report`. A redirect keeps the purpose of the request that was redirected. A reply that
fails while it is still being read,
by a reset, a cut stream or a deadline passing, is a request that failed, whichever way the reply
is read, and names the status it began with. A failure event inside a reply answered 200, whose code
or type is not on the list this build holds, is written once when the request ends, naming the kind
of event that carried it (`failed` or `error`), that the code was unlisted, how long the request
took and how many requests were sent. The kind of event is set by the arm of the stream decoder that
routed the event and is not read from the event's `type` afterwards. Those are words and figures this program chose: the code, the
message and every other byte of the event are left out, and so is a failure whose code is on the list. A decision to send a request again names which attempt it is and the wait before it.
Starting a language server or an MCP server, and an MCP handshake over either transport, are
recorded as having worked or as the kind of failure, and a language server's exit as an orderly one
or a kill. At the default level only failures are written, and a request a person stopped is not
one, nor is a read that fails after the person stopped it.

**Why.** These are the questions a bug report starts with: could it reach the service, was it
retried, did the server it needs start. Each is a fact about the program and none needs content.

**Known costs.** A reply a caller gave up on without a stop, because it had already failed on a
frame it read, can still be waiting on its connection, and when that gives out the log holds a
second failure for a request that was already reported. A request a person stopped is not written
however its read then ends, including a connection that failed after the stop. A refusal whose body
failed while [NET-12](network-egress.md#NET-12) read it is written twice, as the body failing and as the
status that is the failure.

`verified-by: bravebot_net::lib::a_failed_request_is_logged_as_host_status_and_kind_only`
`verified-by: bravebot_net::lib::a_request_with_no_purpose_is_written_with_the_unlabelled_word`
`verified-by: bravebot_net::lib::every_purpose_is_a_distinct_lower_case_word`
`verified-by: bravebot_net::lib::a_failure_after_a_redirect_keeps_the_callers_purpose_and_host`
`verified-by: bravebot_aichat::client::a_failed_listing_and_a_failed_reply_are_written_with_what_each_was_for`
`verified-by: bravebot_cli::running::a_failed_request_leaves_its_host_and_status_and_no_content_in_the_log`
`verified-by: by-construction (a purpose is a Copy enum with no data whose word method returns a &'static str, written with bravebot_diag::Field::word, so no string from a URL or a server reaches the field)`
`verified-by: bravebot_net::lib::a_stopped_request_is_not_a_failure_to_log`
`verified-by: bravebot_net::lib::a_read_that_is_repeated_is_not_written_as_a_body_that_failed`
`verified-by: bravebot_net::egress::a_request_whose_body_fails_while_it_is_read_is_written_to_the_diagnostic_log`
`verified-by: bravebot_net::egress::a_reply_that_runs_past_its_deadline_is_written_as_out_of_time`
`verified-by: bravebot_net::egress::a_body_failure_is_timed_from_when_the_request_began`
`verified-by: bravebot_net::egress::a_body_that_fails_after_the_request_was_stopped_is_not_written`
`verified-by: bravebot_net::egress::a_refusal_whose_body_fails_while_it_is_read_is_written_to_the_diagnostic_log`
`verified-by: bravebot_aichat::client::a_reply_cut_off_part_way_is_written_to_the_diagnostic_log_as_well_as_its_retries`
`verified-by: bravebot_aichat::client::a_retry_is_written_to_the_diagnostic_log`
`verified-by: bravebot_aichat::client::an_unlisted_failure_in_a_responses_stream_is_written_once_and_not_asked_for_again`
`verified-by: bravebot_aichat::responses::protocol::the_kind_of_event_that_carried_a_failure_is_set_by_the_arm_that_read_it`
`verified-by: bravebot_bedrock::lib::a_retry_is_written_to_the_diagnostic_log`
`verified-by: bravebot_bedrock::lib::a_streams_cut_body_reaches_the_diagnostic_log_unless_the_turn_was_stopped`
`verified-by: bravebot_agent::turn::a_fetch_urls_cut_body_reaches_the_diagnostic_log_unless_the_turn_was_stopped`
`verified-by: bravebot_agent::turn::a_downloads_cut_body_reaches_the_diagnostic_log_unless_the_turn_was_stopped`
`verified-by: bravebot_mcp::stdio::a_launch_that_failed_is_written_to_the_diagnostic_log`
`verified-by: bravebot_mcp::stdio::a_handshake_is_written_to_the_diagnostic_log`
`verified-by: bravebot_mcp::http_log::a_handshake_is_written_to_the_diagnostic_log_when_it_works`
`verified-by: bravebot_mcp::http_log::a_handshake_that_failed_is_written_as_the_kind_of_failure_at_the_default_level`
`verified-by: bravebot_mcp::http_log::a_handshake_that_works_writes_nothing_at_the_default_level`
`verified-by: bravebot_lsp::server::a_missing_server_binary_is_written_to_the_diagnostic_log`
`verified-by: bravebot_lsp::server::a_servers_launch_and_exit_are_written_to_the_diagnostic_log`

<a id="DIAG-8"></a>
### DIAG-8: `bug-report` writes one private file naming what to attach, and copies no log

`bravebot bug-report` writes `bravebot-bug-report.txt` in the current directory, readable by its
owner alone, and prints its path on stdout. A name already taken is left as it is and the next
number is tried, so an earlier report is never overwritten. The file holds the build and the
target, what `doctor` writes on each stream and the path of the newest diagnostic log, taken from
the file names before `doctor` runs, since `doctor` may write a log of its own. It holds no
transcript, trace, settings file, environment value, file of the working directory or line of a
log. An incognito session, or a machine with no home, writes nothing and exits with status 1. An
argument is refused with status 2 and nothing is written.

**Why.** A person asked to attach something to a public issue is helped by a file that says what
the program is and how it is set up, and harmed by one that carries what they were working on.
Running `doctor` as the program itself started again makes the file the report the person would
otherwise have copied from their terminal. Copying the log's lines would be a read of a log
(DIAG-6), so the path is given and the person attaches the file.

**Known costs.** `doctor` names paths, model services and the names of environment variables, so
the file is for a person to read before it is posted. Two files are attached rather than one.

`verified-by: bravebot_cli::running::a_bug_report_holds_the_build_doctors_report_and_the_logs_name_and_no_content`
`verified-by: bravebot_cli::running::a_second_bug_report_does_not_overwrite_the_first`
`verified-by: bravebot_cli::running::a_bug_report_in_an_incognito_session_writes_nothing`
`verified-by: bravebot_cli::running::a_bug_report_with_an_argument_is_refused`
`verified-by: bravebot_cli::bug_report::a_report_never_overwrites_one_and_is_private`
`verified-by: bravebot_cli::bug_report::the_report_holds_the_build_both_streams_and_the_log_path`
`verified-by: bravebot_cli::bug_report::the_report_is_the_layout_it_has_always_been`
`verified-by: bravebot_diag::lib::the_newest_log_is_the_greatest_timestamp_among_files_this_crate_made`
`verified-by: bravebot_diag::report::a_report_is_its_header_its_sections_and_the_logs_path`

<a id="DIAG-9"></a>
### DIAG-9: the desktop app's bug report is the same file, made from what Run Diagnostics shows

Help, Report a Bug… and About's Report a bug link open a preview of the report's exact text, which
`bug-report.compose` builds in the layout DIAG-8's file has: a header naming the desktop app, its
interface version, the agent's build and the target, the settings report Run Diagnostics shows in
place of `doctor`'s output, and the path of the newest log, taken from the file names before
anything else the request does. The interface version is written only where it is a version's
shape, and as `unknown` otherwise. Above the preview a note says what the text names and what it
holds none of. Save Report… writes it where the person chooses, `bravebot-bug-report.txt` in
Documents by default, readable by its owner alone at every moment of the write: it goes to a new
owner-only file beside the one chosen, renamed over it. The main process asks the agent for the text
again rather than taking the window's copy. Copy puts it on the clipboard. Open an Issue opens the
repository's new issue page, a literal with nothing in its query. `bug-report.compose` names the
log's path only where it is text, and no log otherwise; which file is the newest log is the agent's
rule alone. Show Log reveals that log in the file manager, only where the main process finds the
path is still a plain file, and never opens it.
An incognito session, or a machine with no home, is told a report is not available, and nothing is
offered to save. It holds nothing the terminal's file holds none of, and not the agent's standard
error either.

**Why.** The app bundle has no command-line binary to run `doctor` with, and the settings report is
what the window already shows a person asking it about their setup, so it is the same answer in
the same place. One format means a maintainer reads either report the same way. A preview makes the
DIAG-8 cost, a file to read before posting, something a person sees before saving rather than
after. Asking the agent again at save time means the renderer cannot choose what is written. An
issue page with a body in its address would put the report in browser history and server logs
before the person read it. The agent's standard error carries notices, refusals and panic messages
that hold none of DIAG-1's discipline. Writing in place and then narrowing the mode would leave the
report readable by others in between, where the file chosen was. A path converted lossily would
name a file other than the one found, and a second copy of the rule for a log's name in the main
process is one to keep in step with the agent's.

**Known costs.** The settings report names paths, model services and credential states by kind,
so the note asks the person to read it before posting. The report is shown, saved and posted by
hand: nothing sends it. A state directory whose path is not text offers no Show Log, though the
report's text still names the log as the system prints it. Saving over a file replaces it, so a
link at the chosen path is replaced rather than written through.

`verified-by: bravebot_ui_bridge::bug_report::the_desktop_report_names_both_versions_the_settings_report_and_the_log`
`verified-by: bravebot_ui_bridge::bug_report::an_interface_version_of_another_shape_is_not_written`
`verified-by: bravebot_ui_bridge::bug_report::the_report_names_the_build_the_settings_file_and_the_log_and_holds_neither`
`verified-by: bravebot_ui_bridge::bug_report::an_interface_version_of_another_shape_is_unknown_and_no_log_is_none`
`verified-by: bravebot_ui_bridge::bug_report::a_log_path_that_is_text_is_sent`
`verified-by: bravebot_ui_bridge::bug_report::a_log_path_that_is_not_text_is_sent_as_no_log`
`verified-by: bravebot_ui_bridge::no_state_directory::with_no_state_directory_there_is_no_bug_report_and_no_update_record`
`verified-by: by-construction (the main process and the renderer are not crates this workspace compiles, so ui/scripts/bug-report.test.mjs pins the window's half: compose states the app's own version as the interface and holds no rule for a log's name, a save composes again after the sheet closes and writes that text with mode 0600 into a new file renamed over one that was 0644, leaving nothing beside it, and a save that cannot be written fails and leaves no file, a cancelled sheet writes nothing and an unavailable report fails, only the two named pages open and at their literal URLs, the log is shown only where it is still a plain file and never through a link, a directory or a relative path, the modal carries the privacy note and hands the main process no text, URL or path, and bug-report.compose is not on the window's allow-list; make check-ui runs it, and the governs list above holds the files to existing)`

<a id="DIAG-10"></a>
### DIAG-10: a failure of the desktop window's page, or of a process behind it, is recorded as fixed words

When React meets an error while it draws, when an error or a rejected promise reaches the window
with nothing to catch it, or when Electron reports that the window's process or another process of
the app is gone, the main process asks the agent to write one `window.fault` line. The line holds
the kind of failure and, where the report has them, the name of the error, Electron's reason, which
process, and an exit code. The agent chooses each word from a list fixed in its source, and a
string that is on no list is written as `other`. The window sends the error's name and nothing
else. The main process forwards only the five fields the agent reads, and at most twenty reports in
a run. The line is written at every level, and not at all in an incognito session or on a machine
with no home ([DIAG-4](#DIAG-4)).

When React meets the error, the window replaces the page with a screen that shows the error's name
and message, the components React was drawing, and its stack, with Reload and Copy details. They are
drawn as text and are sent nowhere. Reload loads the page again through the main process, since the
window refuses every navigation.

**Why.** A page that fails leaves a black window, and nothing to attach to a bug report. The
components React was drawing name the one that failed, which no line in this log can say, because a
message and a stack hold whatever the page was drawing ([DIAG-1](#DIAG-1)). Showing them to the
person leaves it to the person to read them before posting. Fixed words let the log say that a
failure happened and what kind, without the text.

**Known costs.** The log does not say which component failed; the screen does. A failure the main
process never hears of, and a main process with no agent running, leave no line. Past twenty
reports in a run, further reports are dropped.

`verified-by: bravebot_ui_bridge::window_fault::a_page_error_is_written_as_its_kind_and_the_name_of_the_error`
`verified-by: bravebot_ui_bridge::window_fault::a_process_that_is_gone_is_written_with_why_and_its_exit_code`
`verified-by: bravebot_ui_bridge::window_fault::a_process_name_with_a_space_is_written_without_one`
`verified-by: bravebot_ui_bridge::window_fault::a_string_that_is_on_no_list_is_written_as_other_whatever_it_says`
`verified-by: bravebot_ui_bridge::window_fault::a_field_that_is_not_text_or_a_count_is_left_out`
`verified-by: bravebot_ui_bridge::window_fault::a_request_with_no_kind_is_refused`
`verified-by: bravebot_ui_bridge::diagnostic_log::a_window_fault_is_logged_as_fixed_words_and_nothing_the_window_sent`
`verified-by: by-construction (the main process and the renderer are not crates this workspace compiles, so ui/scripts/window-fault.test.mjs pins the window's half: the main process forwards the five fields and drops what else a page adds, cuts a long string, forwards an exit code only where it is a count, and stops at twenty reports; the page names an error by its name and sends the main process that and nothing else; the screen draws the error's message as text so markup in it stays inert; and ui/scripts/drive-window-fault.mjs makes the browser refuse one removeChild in a real window with a real agent and a scratch state directory, and asserts that the screen appears with the components named, that one line holding the kind and the error name and not the message is written, and that Reload brings the app back; make check-ui runs the first, and the governs list above holds the files to existing)`

<a id="DIAG-11"></a>
### DIAG-11: the desktop window changes the level of the running agent until the app quits

Settings, Diagnostics has a Log detail control with the three levels of [DIAG-3](#DIAG-3). It is
shown only where the settings report says this process writes a log. Choosing a level asks the
agent, through `diagnostic_log.set`, to write at that level from then on. The agent changes the
level of the log it already has and opens no second file, so one process's lines stay in one file
and retention runs once ([DIAG-2](#DIAG-2)). The answer names the level and whether anything will be
written, which is false in an incognito process or on a machine with no home ([DIAG-4](#DIAG-4)).
A word that is not a level is refused, and the level stays as it was. The main process keeps the
level the agent accepted, passes it as `--log-level` when it starts the agent again, and forgets it
when the app quits. The settings report states the level in force, so Run Diagnostics and the
desktop bug report state it too ([DIAG-9](#DIAG-9)). `diagnostic_log.set` is denied to a host
client.

**Why.** A person asked for a fuller log can raise the level, reproduce the problem and send the
report without a command line. A second file would split the run's log and remove an older file a
second time. A debug log names every host contacted, so a level kept past the app run would keep
writing those files after the report was sent. The log on the host's machine belongs to the person
at the host, so a client connected to it does not choose what it holds.

**Known costs.** A person who quits before saving the bug report starts the next run at `error`.

`verified-by: bravebot_diag::lib::raising_the_level_keeps_writing_into_the_same_file`
`verified-by: bravebot_diag::lib::a_line_above_a_lowered_level_is_not_written`
`verified-by: bravebot_diag::lib::set_level_before_configure_does_nothing`
`verified-by: bravebot_ui_bridge::diagnostic_log::a_level_word_is_set_and_answered`
`verified-by: bravebot_ui_bridge::diagnostic_log::a_word_that_is_not_a_level_is_refused`
`verified-by: bravebot_ui_bridge::diagnostic_log::a_missing_level_is_refused`
`verified-by: bravebot_ui_bridge::diagnostic_log::raising_the_level_from_the_window_reaches_the_same_log`
`verified-by: bravebot_ui_bridge::diagnostic_log::the_reports_state_the_level_the_desktop_agent_was_started_with`
`verified-by: bravebot_ui_bridge::settings::the_report_states_the_level_in_force`
`verified-by: bravebot_ui_bridge::bug_report::the_report_names_the_log_directory_when_there_is_no_log`
`verified-by: bravebot_ui_bridge::no_state_directory::with_no_state_directory_there_is_no_bug_report_and_no_update_record`
`verified-by: bravebot_ui_bridge::host_allowlist::the_allowlist_classifies_every_method_the_bridge_answers`
`verified-by: bravebot_ui_bridge::allowlist::diagnostic_log_set_is_denied_to_a_client_of_the_host`
`verified-by: by-construction (the main process and the renderer are not crates this workspace compiles, so ui/scripts/diagnostic-log-level.test.mjs pins the main process's half: the agent is started with no --log-level until a level is chosen, with the chosen level again when it is started a second time, with none after going back to error, and at the level a bridge was made with, the main process hands the level the agent accepted to the bridge of a window made later, a word that is not a level is refused before it reaches the agent, a level the agent refused is not kept, and diagnostic_log.set is not on the window's allow-list; ui/scripts/agent-settings.test.mjs pins that the Log detail control shows the report's level, asks for the level chosen and is hidden where no log is written; ui/scripts/drive-agent-settings.mjs drives the control in a real window whose IPC handlers are replaced by a fixture, and checks that choosing debug asks for it and that the refreshed section shows the level the fixture reports; ui/scripts/drive-manual-walkthrough.mjs chooses debug and then error in a real window with a real agent and a scratch state directory, and checks that the section and the agent's settings report name each; make check-ui runs the first two, and the governs list above holds the files to existing)`
