---
id: DOWNLOAD
title: download_url
status: normative
governs:
  - crates/agent/src/tools.rs
  - crates/agent/src/tools/offered.rs
  - crates/agent/src/workspace.rs
  - crates/net/src/lib.rs
  - crates/config/src/settings.rs
  - apps/android/ui/src/test/kotlin/com/brave/bravebot/ui/RowsTest.kt
  - apps/android/ui/src/test/kotlin/com/brave/bravebot/ui/ContentIsSetApartTest.kt
documented-by: docs/website/docs/reference/tools.md
---

## Scope

Saving what an http or https URL serves to a file, byte for byte. [fetch-url.md](fetch-url.md)
returns a reference to a body decoded lossily and capped at 2 MiB, which corrupts a picture, an
archive, a PDF or a font. `url` and `path` are routing; the only content argument is the `why`
every tool takes ([TOOL-5](tool-surface.md#TOOL-5)). The result is a sentence.

## Why both arguments are admissible as routing

A URL is one destination and a path is one destination, and a person can read each and answer for
it ([TOOL-2](tool-surface.md#TOOL-2)). The bytes between them are carried to the file and never
consulted.

## Clauses

<a id="DOWNLOAD-1"></a>
### DOWNLOAD-1: the bytes go from the socket to the file and nothing holds them

The body is read in pieces. Each piece carries the label of a fetched body, which is untrusted and
public and which no approval or header changes ([FETCH-1](fetch-url.md#FETCH-1)), and is written to
a file beside the destination. The driver never holds the whole body and never reads a piece. The
planner is told the path and the number of bytes and gets no reference, because nothing was kept
in memory to refer to.

The staged file replaces the destination only when the whole body has arrived. A body that stops
half-way, is cut by the cap or is stopped by the person leaves what was at the destination and no
partial file. That holds too for a file written in place because it has more than one hard link
and the lookup of its names did not finish, whose bytes are copied into the file only once the
whole body has arrived, and such a file with more links than the lookup found names is refused
before it is truncated ([WRITE-10](write-file.md#WRITE-10)). Either way a read-only destination
is refused and keeps its
bytes, and a stage that replaces a file has mode 0600 until it takes the file's mode
([WRITE-10](write-file.md#WRITE-10)).

**Why.** A file's bytes are what an attacker controls. Writing them as they arrive keeps the rule
that untrusted content is carried and never decides anything, and keeping the destination until
the end means a failed download cannot destroy a file a person approved replacing.

`verified-by: bravebot_agent::turn::a_download_saves_every_byte_exactly`
`verified-by: bravebot_agent::turn::a_downloaded_file_is_untrusted_and_nothing_of_it_reaches_the_planner`
`verified-by: bravebot_agent::turn::a_download_over_the_cap_saves_nothing_and_one_at_it_is_saved`
`verified-by: bravebot_agent::turn::a_body_that_stops_half_way_leaves_the_destination_alone_and_no_staging_file`
`verified-by: bravebot_agent::turn::a_chunked_body_that_ends_without_its_closing_chunk_leaves_the_destination_alone`
`verified-by: bravebot_agent::turn::a_download_the_person_stops_leaves_the_destination_alone_and_no_staging_file`
`verified-by: bravebot_agent::workspace::a_streamed_body_that_fails_leaves_a_file_written_in_place_as_it_was`

<a id="DOWNLOAD-2"></a>
### DOWNLOAD-2: the host is asked about as a fetch's is, and the destination every time

The URL goes through [FETCH-2](fetch-url.md#FETCH-2): a `deny` rule refuses without asking, an
`allow` rule answers the host question, and anything else is put to a person. A URL carrying a
value the person registered as private is put to the person whatever an `allow` rule says, and a
`deny` rule still refuses it first ([CRED-27](../credential-protection.md#CRED-27)). Every hop is
held to the host that was approved ([FETCH-4](fetch-url.md#FETCH-4)): a redirect within that host
continues, and so does a redirect to a host an `allow` rule covers, with no question for either. A
hop a `deny` rule covers is refused without asking, as the first URL would be. A hop stopped for no
reason but leaving the approved host, on the first attempt, is put to the person as the same
question `fetch_url` asks, naming the host it reached and the host that was approved. A yes starts
the transfer again from the origin with that host allowed for it alone; a further hop that attempt
takes to another host nobody approved is refused without another question, and a no leaves the
first hop refused. A name that resolves to a non-public address is refused
([FETCH-8](fetch-url.md#FETCH-8)). The request carries no `Accept` preference of its own, since
[FETCH-7](fetch-url.md#FETCH-7) is for a page a processor reads. Nothing has been written to the
destination when a redirect is asked about, since the gate refuses the hop before any byte of the
body arrives, so a retry is a fresh request rather than a resumption of one.

The destination goes through the write gate of [WRITE-3](write-file.md#WRITE-3): the path must be
endorsed by a person and the endorsement is single-use and bound to that path. The question is
put whatever the trust map says about the path, and shows the pair `url -> path`. The answer is
bound to the path's stamp taken when the question was drawn, and a yes given after the file was
written or after a `run` line started saves nothing ([TRUST-4](../trust-map.md#TRUST-4)). A
destination the permission mode answered without a question is compared by revision alone, so a
`run` line that started meanwhile does not void it. An
existing file is shown as an overwrite. Nothing is sent before it is answered, and a decline sends nothing. A
destination the workspace does not reach is refused first, before the host is asked about, since no
answer to either question makes it reachable ([TRUST-10](../trust-map.md#TRUST-10)).

A host kept for the session at a fetch prompt ([FETCH-3](fetch-url.md#FETCH-3)) does not answer the
host question, and the host question offers no answer that keeps one. A download writes a file the
person names, which a yes to reading pages from the host did not agree to.

`verified-by: bravebot_agent::turn::a_download_asks_about_the_host_and_then_shows_url_and_path`
`verified-by: bravebot_agent::turn::a_host_kept_for_fetching_does_not_answer_a_downloads_host`
`verified-by: bravebot_agent::turn::a_download_over_an_existing_file_is_put_as_an_overwrite`
`verified-by: bravebot_agent::turn::a_declined_destination_sends_no_request_and_leaves_the_file`
`verified-by: bravebot_agent::turn::a_download_to_a_file_outside_the_workspace_is_refused_before_the_person_is_asked`
`verified-by: bravebot_agent::turn::a_download_from_a_denied_host_is_refused_without_asking`
`verified-by: bravebot_agent::turn::a_download_from_another_spelling_of_a_denied_host_is_refused_without_asking`
`verified-by: bravebot_agent::turn::a_download_redirected_to_another_host_saves_nothing`
`verified-by: bravebot_agent::turn::a_download_redirected_to_a_denied_host_is_refused_without_asking`
`verified-by: bravebot_agent::turn::a_download_redirected_to_another_host_is_saved_on_a_yes`
`verified-by: bravebot_agent::turn::a_further_hop_on_an_approved_download_retry_is_refused_without_asking_again`
`verified-by: bravebot_agent::turn::a_later_downloads_redirect_is_asked_about_even_after_an_earlier_yes`
`verified-by: bravebot_agent::turn::a_download_sends_no_accept_preference_of_its_own`
`verified-by: bravebot_agent::turn::an_allow_rule_answers_a_downloads_host_and_the_destination_is_still_asked`
`verified-by: bravebot_agent::turn::a_download_from_a_name_that_resolves_to_this_machine_fails_without_reaching_it`
`verified-by: bravebot_agent::turn::a_run_that_started_while_a_download_was_being_asked_voids_the_yes`
`verified-by: bravebot_agent::turn::a_download_is_saved_when_no_run_started_while_it_was_being_asked`
`verified-by: bravebot_agent::turn::a_run_that_started_while_the_mode_answered_a_download_does_not_void_it`

<a id="DOWNLOAD-3"></a>
### DOWNLOAD-3: the file is recorded as not vouched for, and the server's words go to the person only

The file is recorded in the trust map as untrusted, as a write of a fetched body is, so a later
read of it is quarantined. The result gives the planner the path, the byte count and the HTTP
status. The content type the server sent is shown to the person in the transcript with everything
but printable ASCII removed and cut to 100 characters, and is not part of what the planner is
told.

Every front end that draws a finished call draws its note, so the person sees the status, the byte
count and the cleaned content type: the full-screen terminal, a one-shot run's progress and the
desktop window. The editor adapter (ACP) is the exception. It sends an editor the call's
status and none of its note, so the content type reaches no editor.

The Android app draws the note the presenter gives for a finished call as a line of its own in the call's row, between the call's target and its state, set apart as content and unchanged.

**Why.** A header is the server's own text. Printed raw it can carry terminal escape sequences,
and given to the planner it is the one channel [FETCH-6](fetch-url.md#FETCH-6) closes for a body.

`verified-by: bravebot_agent::turn::a_downloaded_file_is_untrusted_and_nothing_of_it_reaches_the_planner`
`verified-by: bravebot_agent::tools::tests::content_types::a_content_type_is_shown_without_anything_a_terminal_would_obey`
`verified-by: bravebot_agent::turn::a_download_tells_the_planner_its_status_and_size_and_the_person_a_cleaned_content_type`
`verified-by: bravebot_tui::render::tests::a_finished_download_draws_its_status_size_and_content_type`
`verified-by: bravebot_cli::progress::a_finished_download_prints_its_status_size_and_content_type`
`verified-by: bravebot_ui_bridge::acp::a_finished_download_sends_the_editor_its_status_and_none_of_its_note`
`verified-by: by-construction (the Android app's unit tests apps/android/ui/src/test/kotlin/com/brave/bravebot/ui/RowsTest.kt, whose case aFinishedCallDrawsItsNoteBetweenItsTargetAndItsState asserts the note's line, its place and its style, and apps/android/ui/src/test/kotlin/com/brave/bravebot/ui/ContentIsSetApartTest.kt, which asserts the note is set apart as content; both run with make check-android)`
`verified-by: by-construction (the desktop renderer is not a crate this workspace compiles, so ui/scripts/ux-state.test.mjs renders the real transcript row through react-dom and asserts that a finished download's note is in the markup; make check-ui runs it)`

<a id="DOWNLOAD-4"></a>
### DOWNLOAD-4: the size cap is a settings value, and a body over it saves nothing

`download.maxBytes` in `settings.json` is the most one call may write. Zero and anything that is
not a whole count are absence, and the nearest layer that names one wins. Where nobody names one
the cap is 100 MiB. A body over the cap is not saved and the planner is told which setting names
the limit; a body exactly at it is saved whole.

**Why.** The cap is a disk budget. It is in neither table of [BACKEND-24](../backends.md#BACKEND-24),
so the closest layer that names one wins in either direction, and a project or local file may raise
it above what the person's own file names. Whether a checkout may raise it is an open decision for
a person (issue #4160, row B13). Half a file is worse than none, so the body is read to the cap
plus one byte to tell the two cases apart.

`verified-by: bravebot_config::settings::a_settings_file_names_the_most_a_download_may_write`
`verified-by: bravebot_net::lib::a_stream_raised_or_lowered_is_cut_at_the_figure_it_was_given`
`verified-by: bravebot_agent::turn::a_download_over_the_cap_saves_nothing_and_one_at_it_is_saved`

<a id="DOWNLOAD-5"></a>
### DOWNLOAD-5: a delegate does not hold it, and plan mode and the sandbox mode `read-only` refuse it

Every delegate kind holds the capability for reaching the network so the driver can make its model
call, and that is all it buys, so `download_url` is a tool a delegate may not call, as
`fetch_url` is. It is in the delegate's list, which is its parent's, and a call from one is refused
at dispatch ([DELEGATE-35](../delegation.md#DELEGATE-35)). It is a write, so plan mode
refuses it before anything is read or sent ([MODE-3](../permission-modes.md#MODE-3)), and so does
the sandbox mode `read-only` ([SANDBOX-22](../sandboxing.md#SANDBOX-22)).

`verified-by: bravebot_agent::tools::tests::delegate_offers::no_kind_is_offered_a_tool_that_reaches_the_network`
`verified-by: bravebot_agent::turn::a_delegate_naming_download_url_is_refused_at_dispatch_and_writes_nothing`
`verified-by: bravebot_agent::turn::plan_mode_refuses_a_download_before_anything_is_sent`
`verified-by: bravebot_agent::turn::under_read_only_the_file_tools_write_nothing_in_any_permission_mode`
