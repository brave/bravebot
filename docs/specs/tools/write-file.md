---
id: WRITE
title: write_file
status: normative
governs:
  - crates/agent/src/workspace.rs
documented-by: docs/website/docs/reference/tools.md
---

## Scope

Writing a whole file. `path` and `contents_ref` are routing; `contents` is content. The result is a
confirmation.

## Clauses

<a id="WRITE-1"></a>
### WRITE-1: contents or a reference, never both

`contents_ref` names quarantined content that becomes the whole file. It is **routing**, since it
decides which bytes the write carries, and it is a name the driver handed out rather than anything
derived from content. A slot that holds a picture or a PDF becomes the file it encodes
([WRITE-9](#WRITE-9)).

Exactly one of the two. Both would leave the driver choosing between text the planner wrote and
bytes nobody has read, and neither names anything to write, so both shapes are refused before
anyone is asked to approve a write.

A blank `contents_ref`, `path` or `path_ref` counts as left out, since an empty string names nothing.
Planners that fill every optional field send the unused ones as `""`, and refusing those as "not
both" gave them a refusal they could not act on. A blank `contents` is still given: it is an empty
file.

**Why.** The worst a wrong reference can do is put the wrong quarantined bytes into a path that
still had to be endorsed on its own.

`verified-by: bravebot_agent::turn::a_quarantined_file_is_rewritten_by_a_processor`
`verified-by: bravebot_agent::turn::a_write_that_names_two_bodies_or_none_is_refused`
`verified-by: bravebot_agent::turn::a_write_with_blank_references_beside_its_path_and_contents_goes_through`
`verified-by: bravebot_agent::turn::a_blank_contents_is_the_body_and_writes_an_empty_file`

<a id="WRITE-2"></a>
### WRITE-2: a reference that names no file is not a destination

Everything a processor produced is such a reference. That refusal is what stops untrusted text
choosing where an effect lands.

`verified-by: bravebot_agent::turn::a_processors_output_cannot_be_a_destination`
`verified-by: bravebot_core::policy::a_reference_that_names_no_file_is_not_a_destination`

<a id="WRITE-3"></a>
### WRITE-3: the planner never chooses a destination on its own

A write needs a person's approval, which mints a single-use endorsement bound to that exact path,
so it cannot be replayed or redirected. Where nobody can be asked, writes are refused rather than
applied unseen. A run that reads input lines and was started with `--approve-input-lines` puts each
write to the program sending them, which approves that one write
([cli.md](../cli.md#CLI-36)). A path the workspace does not reach is refused before anybody is
asked, since no answer makes it reachable ([TRUST-10](../trust-map.md#TRUST-10)). A run that holds
no writing, such as a reader or a checker delegate, is refused before the path is read and before
anybody is asked ([DELEGATE-31](../delegation.md#DELEGATE-31)).

**Why.** The wrong file destroys work rather than wasting a step.

**What the planner is told.** The description says a write inside a directory the user vouched
for is applied without a prompt ([TRUST-4](../trust-map.md#TRUST-4): trusted data to a trusted
path), and that elsewhere the user approves each write unless a permission rule or mode answers for
them. It does not say every write is put to the user, which is untrue in a vouched directory. It
also says that a write to a path that already holds a file replaces it whole, and that the path is
read or listed first when the file may exist, since a replacement made without a prompt is the only
moment the old contents could have been seen. `edit_file` says the same of its edits
([EDIT-3](edit-file.md#EDIT-3)). The planner's system prompt says the same of writes in general:
a write inside a directory the user vouched for is applied without a prompt, and any other write
is shown to the user for approval first.

[WRITE-10](#WRITE-10) says how an approved write lands.

`verified-by: bravebot_agent::tools::tests::tool_descriptions::the_writing_tools_describe_when_the_user_is_asked_and_what_a_write_replaces`
`verified-by: bravebot_agent::turn::prompts::the_planner_is_told_when_a_write_is_shown_and_when_it_is_applied_unasked`
`verified-by: bravebot_agent::turn::an_approved_write_is_recorded_as_endorsed`
`verified-by: bravebot_agent::turn::a_refused_write_does_not_happen`
`verified-by: bravebot_agent::turn::a_refused_overwrite_leaves_the_original`
`verified-by: bravebot_agent::turn::an_approved_write_cannot_escape_the_workspace`
`verified-by: bravebot_agent::turn::a_write_outside_every_opened_directory_is_refused_before_the_person_is_asked`
`verified-by: bravebot_agent::turn::an_approved_write_does_not_authorise_a_write_somewhere_else`
`verified-by: bravebot_core::policy::an_unendorsed_destination_is_refused`
`verified-by: bravebot_core::policy::an_endorsement_does_not_outlive_the_destination_it_authorised`
`verified-by: bravebot_core::policy::an_endorsement_does_not_authorise_a_different_destination`

<a id="WRITE-4"></a>
### WRITE-4: a write through a reference is always shown

Even where the trust map would not ask. The person approving is shown the path, and the rows of the
change with each character that draws as nothing written out and counted
([PROMPT-13](../prompting.md#PROMPT-13)), since a body a processor wrote is bytes nobody has read.

This row is about the destination: a `path_ref` is a reference nobody has read, so the approval is
the only moment anybody sees the file it names. A write whose `path` names the destination directly
and whose body is a `contents_ref` to quarantined text is not shown on that account: the planner
already named the destination, so [TRUST-4](../trust-map.md#TRUST-4)'s ordinary table decides,
the same as it decides for a write of `contents`. Where that destination is already untrusted, the
table's "untrusted data, untrusted destination" row answers, and nobody is asked.
[WRITE-9](#WRITE-9) keeps a picture or a PDF under this row regardless of `path`, because there is
no diff to show its owner.

**Why.** The approval is the only moment the filename is visible to anybody. They own the
directory and are the only party who can say whether that file should be rewritten.

`verified-by: bravebot_agent::turn::every_write_through_a_reference_is_shown`
`verified-by: bravebot_agent::turn::a_write_through_a_reference_says_what_landed_and_that_it_is_done`
`verified-by: bravebot_agent::turn::a_reference_write_is_reviewed_as_a_diff`
`verified-by: bravebot_agent::turn::a_reference_write_spells_what_draws_as_nothing_and_the_file_keeps_the_bytes`

**The exception.** A write whose `contents_ref` is a slot the driver filled from the very path being
written puts the file back as it is, so nobody is asked and nothing is written, provided nothing
has written the file since the slot was read, and no `run` line has started since. The result
tells the planner that the path holds what the reference holds, and the trail has a `write` line
saying so. The test is the driver's own record of which path filled the slot, of the file
authority's revision for that path, and of how many `run` lines had started, all at the moment the
slot was read. They are compared with the destination as a name, with the path's revision now and
with the count now, as numbers. No byte of either side is read. A different path, `./` in front of
the same path, a slot that no file filled (a processor's answer about the file included), a slot
that was not read yet, a slot whose file was written after the slot was read, and a slot read
before any `run` line that has started since are all outside the exception. Each then goes to
[TRUST-4](../trust-map.md#TRUST-4)'s ordinary table rather than being shown unconditionally: a
different path and a slot not read yet are usually paths nobody has vouched for, which that table
always asks about either way. Where a `run` line is why the slot is no longer a copy of the
destination, what the table does with it depends on how the line rewrote the file: a redirection
is the only form of a line that names its destination, so it marks the path untrusted, and writing
the slot's own untrusted bytes back into it is the table's "untrusted data, untrusted destination"
row, where nobody is asked. A program the line starts but does not name as a destination (`cp`,
`sed -i`) leaves the authority told of no write, so the path is exactly as undecided as it was
before, and the table's "nobody has vouched for this path" row asks, as it did before the rewrite.

The count is of lines, not of files. A program opens files the line does not name (`cp a X`,
`sed -i X`, a script), so the authority is told of no write to them, and a redirection is the only
form that names its destination. Any line started since the read therefore ends the exception for
every slot read earlier, including a line that wrote nothing. The cost is one question about a
write-back that would have changed nothing, after a `run` line, and the count moves no revision,
so the output of other running commands keeps its label.

**The approval of a write that is asked about.** The approval is bound to the path's stamp (its
revision and the number of `run` lines started), taken in the same capture that drew the preview
and compared when the write enters, as [TRUST-4](../trust-map.md#TRUST-4) says. Where a person was
asked, the whole stamp is compared. It applies
to a write of `contents`, to a write through a reference, to a picture or a PDF
([WRITE-9](#WRITE-9)), and to the write steps of a manifest run; `edit_file`
([EDIT-1](edit-file.md#EDIT-1)) and `download_url` ([DOWNLOAD-2](download-url.md#DOWNLOAD-2)) do
the same through the same comparison. If the file was written, or a `run` line started, after the
preview was drawn, a yes writes nothing and leaves the file as it was. The planner is told that the
path may have changed while the user was being asked, so nothing was written, and to read it again
if its contents matter and repeat the call. The cost is one more question or one refused write after
any `run` line that started while a person's question was open, even one that wrote nothing, as for
the exception above.

A write nobody was asked about, because the permission mode answered it or a rule or the trust map
allowed it without a question, shows a preview to nobody. Its stamp is taken the same way and only
the revision is compared, so a `run` line another delegate started between the stamp and the write
voids nothing, and a write over a file whose revision moved is refused all the same. A write that
the mode leaves to a person, such as one that creates a credential or lands on a protected path, is
asked about and compares the whole stamp. Whether a person was asked is the word of the confirmer
that put the question, taken from one look at the mode with the answer, so a mode changed while the
question was put does not change how the write is compared. A new file in the session's own
directory ([TRUST-14](../trust-map.md#TRUST-14)) is compared as any other write: by revision alone
where nobody was asked, whole where a person was, and a file that appears at the path after the
stamp refuses the write. The refusal of a write nobody was asked about tells the
planner that the file may have been written, or a command started, since the write was prepared,
that no approval question was put, and to repeat the call; it does not say the user was asked. No
byte of the file is read for either comparison.

`verified-by: bravebot_agent::turn::a_run_that_started_while_a_write_was_being_asked_voids_the_yes`
`verified-by: bravebot_agent::turn::a_write_is_made_when_no_run_started_while_it_was_being_asked`
`verified-by: bravebot_agent::turn::a_run_that_started_while_a_picture_write_was_being_asked_voids_the_yes`
`verified-by: bravebot_agent::turn::a_picture_is_written_when_no_run_started_while_it_was_being_asked`
`verified-by: bravebot_agent::manifest::a_run_that_started_while_a_planned_write_was_being_asked_voids_the_yes`
`verified-by: bravebot_agent::manifest::a_planned_write_is_made_when_no_run_started_while_it_was_being_asked`
`verified-by: bravebot_agent::workspace::an_endorsed_write_is_refused_when_a_program_started_after_the_read`
`verified-by: bravebot_agent::workspace::an_endorsed_write_proceeds_when_no_program_started_after_the_read`
`verified-by: bravebot_agent::workspace::a_program_started_before_the_read_does_not_void_the_write`
`verified-by: bravebot_core::file_authority::a_stamp_holds_by_revision_and_by_run_lines_only_where_a_person_was_asked`
`verified-by: bravebot_agent::workspace::a_run_line_voids_only_a_write_a_person_was_asked_about_and_the_revision_voids_both`
`verified-by: bravebot_agent::turn::a_run_that_started_while_the_mode_answered_a_write_does_not_void_it`
`verified-by: bravebot_agent::turn::a_run_line_a_sibling_starts_does_not_void_a_delegates_unasked_write`
`verified-by: bravebot_agent::turn::a_run_line_a_sibling_starts_does_not_void_a_new_file_in_the_sessions_own_directory`
`verified-by: bravebot_agent::turn::a_file_that_appears_in_the_sessions_own_directory_after_the_stamp_is_not_overwritten`
`verified-by: bravebot_agent::turn::a_mode_moved_to_asking_before_the_confirmer_looks_leaves_the_write_compared_as_asked`
`verified-by: bravebot_agent::turn::a_mode_moved_to_bypass_before_the_confirmer_looks_leaves_the_write_compared_by_revision`
`verified-by: bravebot_agent::turn::a_run_that_started_while_a_protected_write_was_being_asked_voids_the_yes_in_accept_edits`
`verified-by: bravebot_agent::turn::an_unasked_write_over_a_file_whose_revision_moved_is_refused_without_saying_a_person_was_asked`
`verified-by: bravebot_agent::workspace::a_refusal_of_a_write_nobody_was_asked_about_does_not_say_the_user_was_asked`
`verified-by: bravebot_agent::manifest::a_run_that_started_while_the_mode_answered_a_planned_write_does_not_void_it`

`verified-by: bravebot_agent::turn::a_slot_written_back_to_the_file_it_was_read_from_asks_nobody_and_changes_nothing`
`verified-by: bravebot_agent::turn::a_slot_written_back_to_its_file_after_the_file_was_rewritten_is_asked_about_and_restores_it`
`verified-by: bravebot_agent::turn::a_slot_written_back_to_its_file_after_a_run_line_rewrote_the_file_restores_it_and_asks_only_where_the_rewrite_left_the_path_undecided`
`verified-by: bravebot_core::policy::a_slot_is_not_a_copy_of_its_file_once_the_file_was_written`
`verified-by: bravebot_core::policy::a_slot_is_not_a_copy_of_its_file_once_a_program_started_after_it_was_read`
`verified-by: bravebot_agent::turn::a_slot_written_to_another_path_or_another_spelling_of_its_file_is_asked_about`
`verified-by: bravebot_agent::turn::a_processors_answer_written_to_the_file_it_was_about_is_asked_about`
`verified-by: bravebot_core::policy::only_the_path_a_slot_was_read_from_is_a_write_that_changes_nothing`

<a id="WRITE-5"></a>
### WRITE-5: the result says what a running language server found wrong

Where a language server for the file's language is already running, the result of a write adds
the line numbers of the errors it reports, as [LSP-12](lsp.md#LSP-12) specifies: counts and lines
in this repository's words, never the server's, never started by the write, and given only for a
file the trust map vouches for after the write.

**Why.** A planner that finds a syntax error only by running a build spends a round and a second
approval on something the server already knew.

`verified-by: bravebot_agent::lsp::a_write_reports_the_error_lines_a_running_server_found`
`verified-by: bravebot_agent::lsp::a_write_starts_no_language_server`
`verified-by: bravebot_agent::lsp::a_write_of_quarantined_bytes_reports_no_diagnostics`
`verified-by: bravebot_agent::lsp::quarantined_bytes_written_over_a_vouched_path_report_no_diagnostics`
`verified-by: bravebot_agent::lsp::quarantined_bytes_written_into_a_directory_nobody_distrusts_report_no_diagnostics`

<a id="WRITE-6"></a>
### WRITE-6: a replaced file keeps its line endings and its byte order mark

Where `contents` replaces a file the trust map vouches for, the body takes that file's format
before the diff is built: its line endings become the ones the file uses, and it begins with a
byte order mark where the file began with one. A file holding `\r\n` anywhere uses CRLF, and any
other file uses LF. A body that begins with a byte order mark keeps it whatever the file had.

WRITE-1 still says `contents` becomes the file. The normalised text is what lands and is what the
person approves, because the detection happens before the diff: the diff then shows the lines the
write changes rather than every line of the file.

Nothing is converted in three cases. A file nobody vouched for is left alone, since its ending is
a fact about untrusted bytes and converting on it would be the driver branching on content, which
the rule in `agents/AGENTS.md` forbids. A body from `contents_ref` is left alone, since it is
bytes nobody has read. A path with no file yet is written as given.

**Why.** A planner that sends LF text over a CRLF file changes every line, and the approval diff
then shows the whole file as changed. The person has to decline and ask again, or accept a diff
they cannot read and a change of format nobody wanted.

`verified-by: bravebot_agent::turn::a_crlf_file_rewritten_with_lf_contents_keeps_crlf`
`verified-by: bravebot_agent::turn::an_untrusted_pre_image_converts_nothing`
`verified-by: bravebot_agent::turn::a_contents_ref_write_over_a_trusted_crlf_file_keeps_its_own_endings`
`verified-by: bravebot_agent::workspace::a_replaced_files_format_is_detected_and_applied`

<a id="WRITE-7"></a>
### WRITE-7: a person may change the body in their editor before approving it

Where the write prompt is drawn in the terminal and the body is the planner's own `contents`, the
prompt offers a key that opens the body in the person's editor. What they save replaces the body and
is not an answer. The write goes through the credential scan again, a diff is built for the new
text, and the question is put again, even where the path's rule would not have asked. The approval
that follows is bound to the path the first question named, so a change of body moves nothing about
where the write lands. A permission mode that answers writes unasked answers this question as it
answers any other, and leaves a write that would create a credential to the person.

The edit is offered only for the planner's own `contents`, written in a context nothing untrusted
has been shown to. A body from `contents_ref` is never offered one, and neither is text the planner
wrote after it had met untrusted content: what the person kept of such a body is still made of bytes
nobody read, and trusting the saved text would promote them. An edit sent where none was offered
refuses the write.

The saved text is trusted and public: a person wrote it, and it goes into their workspace as the
body it replaces was already going to. The file the editor is handed is made where no stage of `run`
can replace it, so text a stage chose is not taken for text the person saved
([INPUT-14](../terminal-input.md#INPUT-14), [PROMPT-14](../prompting.md#PROMPT-14)). Whatever is
saved is put again to the person with a diff of that text before anything is written, so a body that
did change reaches the screen the person approves from. A credential the edit adds is refused as one
the planner wrote would be, before the question is put again. The planner is told that the contents
the user changed are why, and not what was found.

The planner is told that the user changed the contents before they were written, and nothing about
what they now say. The text is never put in its context, and it reads the file to find out what the
file holds.

**Why.** A person who wants a small change to a proposed body otherwise declines, types what to
change and waits for a second proposal. The text they save is their own, so trusting it costs what
the approval already cost, and the planner has no need to receive it to carry on.

**Known cost.** Only the terminal offers it. The desktop window, a session in lines, a one-shot run
and an editor hosting a session over the Agent Client Protocol draw the prompt without it. A write
from `edit_file`, from `apply_checkout` and from a manifest run does not offer it either, since the
body of each is derived from a file or fixed in advance rather than written by the planner as
`contents`. The language server's line numbers for the saved file (WRITE-5) are computed from the
person's text and reach the planner as they do for any write.

`verified-by: bravebot_agent::turn::an_edited_write_lands_as_the_person_saved_it_after_being_asked_again`
`verified-by: bravebot_agent::turn::a_second_edit_replaces_the_first_and_the_last_text_saved_is_what_lands`
`verified-by: bravebot_tui::editor_stage::a_stage_replacing_what_it_can_write_changes_neither_what_the_editor_shows_of_a_write_body_nor_what_comes_back`
`verified-by: bravebot_agent::turn::accepting_edits_answers_the_saved_text_as_it_answers_any_other_write`
`verified-by: bravebot_agent::turn::declining_after_an_edit_writes_nothing`
`verified-by: bravebot_agent::turn::the_approval_after_an_edit_covers_only_the_path_it_was_asked_about`
`verified-by: bravebot_agent::turn::an_edit_that_clears_what_made_the_prompt_ask_is_still_put_again`
`verified-by: bravebot_agent::turn::a_value_the_file_already_held_is_written_down_once_however_often_it_is_edited`
`verified-by: bravebot_agent::turn::a_credential_added_in_an_edit_is_refused`
`verified-by: bravebot_agent::turn::a_write_from_a_reference_is_not_offered_an_edit_and_one_sent_anyway_writes_nothing`
`verified-by: bravebot_agent::tools::tests::editing::an_edit_is_offered_only_for_the_planners_own_text_in_a_trusted_context`
`verified-by: bravebot_agent::confirm::a_saved_body_refuses_and_carries_nothing_else`
`verified-by: bravebot_core::policy::an_edited_body_is_trusted_and_public`
`verified-by: bravebot_core::policy::a_proposal_that_was_not_trusted_and_public_is_not_made_so_by_editing_it`

<a id="WRITE-8"></a>
### WRITE-8: a file in another encoding is not replaced by UTF-8

Where `path` names a file the trust map vouches for that is text in an encoding other than UTF-8
([READ-3](read-file.md#READ-3): a UTF-16 or UTF-32 file with a byte order mark, or a file with
bytes that are not valid UTF-8 and is not binary), the write is refused before the format step, the
credential scan and the question. The planner is told, as `edit_file` is told, that the file is
text in an encoding other than UTF-8 and that writing it would change its encoding. The file is
not touched. The refusal applies to `contents` and to `contents_ref` alike, since the encoding is
the file's and not the body's, to a write that a manifest step makes, and to a file that
`apply_checkout` or `/checkouts apply` brings back ([CHECKOUT-14](../checkouts.md#CHECKOUT-14)),
which takes the gate a `contents_ref` write takes. That file is refused on its own line, before the
person is asked, and the files after it are still put to them.

A file nobody vouched for is not refused. What encoding it uses is a fact about untrusted bytes, so
refusing on it would be the driver branching on content, which the rule in `agents/AGENTS.md`
forbids. The body replaces it as WRITE-1 says, and nothing is recorded as refused. The check
reads the file's encoding through the same gate that `edit_file` reads a file through, which
refuses untrusted content. A path with no file yet is written as given.

**Why.** The approval diff for a file in another encoding shows no prior content, so the person
cannot see that the write turns a UTF-16 file into UTF-8, and a planner that was shown the file
decoded has no reason to think it would. Re-encoding is not chosen: a Latin-1 file's encoding
cannot be recovered from its bytes, so only some files could be kept. A person who wants the file
replaced can ask for it with `run`.

`verified-by: bravebot_agent::turn::a_write_over_a_vouched_file_in_another_encoding_is_refused_before_anyone_is_asked`
`verified-by: bravebot_agent::turn::a_write_over_an_unvouched_file_in_another_encoding_replaces_it`
`verified-by: bravebot_agent::turn::a_contents_ref_write_over_a_vouched_file_in_another_encoding_is_refused_before_anyone_is_asked`
`verified-by: bravebot_agent::turn::a_checkout_file_brought_back_over_a_vouched_file_in_another_encoding_is_refused_before_the_person_is_asked`
`verified-by: bravebot_agent::manifest::a_planned_write_over_a_vouched_file_in_another_encoding_is_refused`

<a id="WRITE-9"></a>
### WRITE-9: a picture or a PDF in a slot is written as the file it encodes, to a path with its extension

A `contents_ref` that names a slot holding a picture or a PDF ([READ-5](read-file.md#READ-5),
[MCP-6](../mcp.md#MCP-6)) writes the file the slot's `data:` URI encodes, byte for byte, and not the
URI as text. The effect that writes the file turns the URI back into its bytes. The driver carries
the reference, and neither it nor the planner reads one of them. Which slots are pictures is the
driver's record of them, made where the slot was made and never taken from what it holds. The result
of `fetch_url` is not such a slot: its body is decoded as text ([FETCH-5](fetch-url.md#FETCH-5)), so
writing it gives the decoded text and `download_url` saves such a body byte for byte.

**The path.** The planner names it with `path`. Its extension must be one the table of attachable
files ([READ-5](read-file.md#READ-5)) lists for the slot's media type, compared without regard to
case: `.png` for `image/png`, `.jpg` or `.jpeg` for `image/jpeg`, `.gif` for `image/gif`, `.webp` for
`image/webp` and `.pdf` for `application/pdf`. A path with another extension, or none, is refused
before anybody is asked, and the planner is told which extensions the type has. A `path_ref` is
refused for a picture. The name it stands for came out of a listing nobody vouched for, so its
extension is a fact about untrusted bytes, and comparing it would be the driver branching on them.

**The question.** Always put to the person, whatever the trust map says, as [WRITE-4](#WRITE-4)
says of a write through a reference. A permission mode answers it as it answers any write. It shows
the slot's name, its media type, the size of the file in bytes and the path, in the line every front
end draws as the destination, and no body: there is no diff, no credential scan and no edit to offer,
since the body is not text. A no writes nothing and leaves a file already there as it was. A path the
workspace does not reach is refused before the question, as [WRITE-3](#WRITE-3) says.

**What is recorded.** The write is made at the label the slot had with its confidentiality lowered,
as [PROC-8](../processors.md#PROC-8) says of any body written by reference, and the path is recorded
as [TRUST-4](../trust-map.md#TRUST-4) says. A picture from a server's tool result or from a file nobody
vouched for leaves an untrusted file, and one from a file the person vouched for leaves a trusted
one. The planner is told which file was written from which reference, and that it cannot read the
file; it is not told the bytes or their count.

**Why.** A screenshot a session takes can otherwise be looked at by a processor and never kept. The
`data:` URI written as text is not a file any program opens, and the planner has no other way to
produce the bytes. The destination stays a path the planner named and a person approved, so
nothing the picture holds chooses where it lands. The extension is compared with a closed table, so
a PNG is not saved under a name such as `run.sh`.

**A fetched body under a picture's or a PDF's name.** A `contents_ref` that names a slot `fetch_url`
filled, with a `path` the planner names whose extension is one of those above, compared without
regard to case, is refused before anybody is asked, and nothing is written. The planner is told that
the slot holds decoded text and not the bytes the server sent, and is sent to `download_url`, or to
the tool `load_tool` lists for downloading a URL to a file, only as
[TOOL-6](tool-surface.md#TOOL-6) allows. Which slots `fetch_url` filled is the driver's record of the
tool that filled them: no byte of the body and no media type the server named takes part. A fetched
body is written to any other name. A `path_ref` is not refused, since its extension may not be read.
A processor's answer made from a fetched body is another slot and is not refused.

The refusal is there because decoded text under such a name is a file no program opens, and the
planner would be told it was created. An ASCII-only PDF comes through the decoding unchanged and is
refused too, since telling it apart would mean reading the body; `download_url` saves it.

`verified-by: bravebot_agent::turn::a_picture_slot_is_written_as_the_file_it_encodes_after_the_person_approves`
`verified-by: bravebot_agent::turn::a_picture_from_a_vouched_for_file_is_written_at_the_label_its_file_had`
`verified-by: bravebot_agent::turn::a_picture_write_the_person_refuses_writes_nothing`
`verified-by: bravebot_agent::turn::a_run_that_started_while_the_mode_answered_a_picture_write_does_not_void_it`
`verified-by: bravebot_agent::turn::a_picture_is_written_only_to_a_path_with_the_extension_its_type_has`
`verified-by: bravebot_agent::turn::a_picture_is_not_written_to_a_name_the_planner_was_never_shown`
`verified-by: bravebot_agent::mcp::a_picture_a_server_returns_can_be_written_to_a_file_the_person_approves`
`verified-by: bravebot_agent::turn::a_fetched_body_is_not_written_under_a_picture_or_pdf_name`
`verified-by: bravebot_agent::turn::a_fetched_body_is_written_to_a_name_the_planner_was_never_shown`
`verified-by: bravebot_agent::tools::tests::editing::the_refusal_of_a_fetched_body_names_download_url_only_as_the_list_allows`

<a id="WRITE-10"></a>
### WRITE-10: an approved write lands whole, or a failed body leaves the destination as it was

This holds for `write_file`, for `edit_file` ([EDIT-1](edit-file.md#EDIT-1)), for `download_url`
([DOWNLOAD-1](download-url.md#DOWNLOAD-1)) and for the pictures `image_generate` writes
([IMAGEGEN-7](image-generate.md#IMAGEGEN-7)).

**How a write lands.** The whole body is first written to a new file in the directory of the name
the destination resolves to, under a name no other file has, and that file is then renamed over
the destination. A write that fails before the rename leaves a file that was at the destination
with the bytes it had, leaves a destination that held no file still without one, and removes the
new file. A directory where no new file can be made fails the write, even where the file in it
could be written, and that holds for a file written in place too, as the next paragraph says. A
file at the destination that this account may not write is refused before any new file is made,
and keeps its bytes.

**On Unix, a file with a name the write did not find is not written in place.** A file is written in place
where it may have a hard link that the write does not know of, so that every name the write found
holds the new bytes.
On Unix that is a file with more than one link whose names the walk of
[TRUST-4](../trust-map.md#TRUST-4) could not all find, because it reached its cap or could not
list a directory. The decision is made from the link count and the walk alone, and no byte of the
file is read. The whole body is first written to a new file in the same directory, as above, and
only once it is complete are its bytes copied into the file at the destination, opened in place.
Before the file is truncated, the link count of the file as opened is compared with the number of
names the walk found, this one included. A file with more links than that has a name the write did
not find, which can be outside every directory the session may write, so the write is refused with
an error that says so and nothing is written: the file and every one of its names keep the bytes
they had, and the new file is removed. A trusted write that is not staged and a put back of old
bytes by a rewind or `/hunks` are written in place in the same way and are refused by the same
comparison, so none of them changes a file that has a name outside the working directory. Where
every name was found, they are all in directories the session may write, and each holds the new
bytes. A body that fails before it is complete leaves the file and every one of its names with
the bytes they had. A copy into the file that fails part way leaves the file holding part of the
new bytes. A file this account may not write is still refused first, and the write keeps every
other check. On Unix the name is opened without following a link, so a link put at it after it was
resolved fails the write. On Windows and every other host that is not
Unix, the standard library gives no link count and no hard link is looked for, so the write cannot
know of other links and cannot refuse one. Every file already at the destination is written in
place, and only a name that holds no file gets a new file by rename. On Unix:

- A link inside the workspace to a file stays a link to that file, and the file takes the new
  bytes.
- A link inside the workspace that leads to no file creates the file it leads to, and stays a link
  to it.
- For a file that is staged and renamed over the destination, a link put at the resolved name
  after the destination was checked is replaced by the new file and is not followed, so the file it
  led to keeps its bytes, and the new file gets the mode a file made at a new name gets and not the
  mode of the file the link led to. For a file written in place, such a link fails the write.
- A file with other hard links, all of which the lookup found, becomes a new file at the
  destination, and its other names keep the
  bytes it had before. Each of those names is still recorded as written, so an approval drawn on
  it no longer holds, and it keeps the trust of the bytes it still holds: it is untrusted where the
  file read as untrusted under any of its names before the write, and otherwise has what the rules
  over its directory say. The body's trust does not reach it. A name the write's file still has
  after the rename, such as a symbolic link to it or its spelling under a second path to the same
  directory, holds the new bytes and is completed as [TRUST-4](../trust-map.md#TRUST-4) says.

**What a replaced file keeps.** A file that is replaced keeps its mode, its executable bits
included. Where the mode cannot be given to the new file, the write fails and the file keeps its
bytes. A file made at a name that held none gets the mode that writing it in place would give it.
On Unix, the new file that replaces a file has mode 0600, so only this account can read it, until
it takes that file's mode just before the rename. The replacement is a new file at the path, with
an inode of its own on Unix, so nothing else about the old file is kept: its owner, its group, its
extended attributes and its access control lists stay with the old file. The new file belongs to
this account. A set-user-ID or set-group-ID bit in the mode is not promised either, since the
system may clear it or refuse it on the new file, and a refusal fails the write.

**Why.** A file rewritten in place that fails part way holds neither the old bytes nor the new
ones. Keeping the mode keeps an executable executable and a private file private, and the new file
is private while it holds bytes bound for a file that may be private. Keeping the owner, the group
or an access control list would need privileges this account does not have, and copying each
attribute would make the write depend on what the file system supports.

**Crash durability.** Where a file at the destination is replaced by a new file, the new file's
bytes are synced to disk (`fsync`) before the rename, so a name never points at a file whose bytes
are still only in memory. Once the rename has happened, the directory holding the name is synced
on Unix, so the rename itself survives. After a crash or a loss of power the destination is
therefore the complete old file, or no file where there was none, or the complete new file, and
never a file holding part of either. The directory sync is made after the write has landed: a
directory that cannot be synced does not fail a write whose file is already whole under its name.
A failure of the file sync or of the rename fails the write, removes the new file and leaves the
destination as it was.

These limits hold:

- A crash, or a process killed, before the rename leaves the new file in the directory under its
  own name, beside the destination. Nothing removes it afterwards. A failure that is reported
  removes it. That name reads as untrusted, and for an untrusted body it is recorded for later
  sessions, and the write is refused where it cannot be ([TRUST-4](../trust-map.md#TRUST-4)).
- A file written in place, as the paragraph above describes, is synced once its bytes are copied
  in, and the write fails if that sync fails. The copy is not atomic. A crash or a failure part
  way through it leaves the file, and so every name of it, holding part of the new bytes. For that
  path complete-old-or-new is not promised, and the new file is not synced before the copy, since
  it is only the source of the copy.
- On a host that is not Unix, the new file is synced and renamed over a name that held no file,
  and every file that is there is written in place, so the limit of the previous item applies to
  every overwrite. The directory is not synced there, since the standard library gives no handle
  on one, so a rename can be lost in a crash on such a host and the name then holds what it held
  before.
- Whether a sync reaches the medium is the file system's and the device's to keep. A device that
  reports a sync done while its cache holds the bytes can still lose them.
- A write that does not go through this clause (the trusted write of the person's own restores and
  memory) is written in place and is not synced.

The tests stop a staged write at each persistence point (the file sync, the rename, the directory
sync, the copy in place and its sync) and make the write fail or stop as a crash does, which leaves
the new file in place. They act on the order of the steps and never on a byte of a body. Every sync
of a staged write is made through one function that records the point and then syncs, so a
sync that is removed also removes its point and the tests fail. That the `fsync` call inside the
function reaches the disk is covered by reasoning only: no test reads back what a sync changes.

**Known cost.** Each approved write waits for a sync of the new file and, on Unix, of its
directory. A stopped write leaves its new file behind, as said above.

`verified-by: bravebot_agent::workspace::a_stage_being_written_is_not_read_as_its_directory_is`
`verified-by: bravebot_agent::workspace::a_stage_a_crash_left_is_out_of_walks_and_distrusted_by_a_later_session`
`verified-by: bravebot_agent::workspace::a_stage_record_lasts_only_as_long_as_the_stage`
`verified-by: bravebot_agent::workspace::an_untrusted_write_whose_stage_cannot_be_recorded_is_refused`
`verified-by: bravebot_agent::workspace::an_endorsed_replacement_lands_whole_and_leaves_no_stage`
`verified-by: bravebot_agent::workspace::an_endorsed_write_that_fails_part_way_leaves_what_was_there`
`verified-by: bravebot_agent::workspace::an_endorsed_write_where_no_stage_can_be_made_fails_and_leaves_the_directory`
`verified-by: bravebot_agent::workspace::an_endorsed_write_whose_rename_fails_leaves_no_stage`
`verified-by: bravebot_agent::workspace::an_endorsed_write_to_a_read_only_file_is_refused_and_leaves_it`
`verified-by: bravebot_agent::workspace::a_write_through_a_link_stages_beside_the_target_and_keeps_the_link`
`verified-by: bravebot_agent::workspace::replacing_a_file_through_a_symlink_inside_the_workspace_keeps_the_link`
`verified-by: bravebot_agent::workspace::writing_to_a_dangling_symlink_inside_the_workspace_lands_at_its_target`
`verified-by: bravebot_agent::workspace::a_link_put_at_the_resolved_name_after_resolving_is_replaced_and_not_followed`
`verified-by: bravebot_agent::workspace::a_staged_write_records_its_backup_and_every_name_whether_it_lands_or_fails`
`verified-by: bravebot_agent::workspace::a_hard_link_a_staged_write_left_holding_untrusted_bytes_stays_untrusted`
`verified-by: bravebot_agent::workspace::a_hard_link_stays_untrusted_when_a_second_walk_of_the_links_would_stop`
`verified-by: bravebot_agent::workspace::a_file_whose_hard_links_cannot_all_be_found_is_not_written`
`verified-by: bravebot_agent::workspace::an_approved_write_of_a_file_with_an_unfound_hard_link_is_refused_and_changes_neither_name`
`verified-by: bravebot_agent::workspace::a_write_in_place_does_not_change_a_file_hard_linked_to_one_outside`
`verified-by: bravebot_agent::workspace::a_streamed_body_that_fails_leaves_a_file_written_in_place_as_it_was`
`verified-by: bravebot_agent::workspace::a_link_put_at_a_name_written_in_place_fails_the_write_and_is_not_followed`
`verified-by: bravebot_agent::workspace::a_link_put_at_the_resolved_name_gives_the_stage_no_mode`
`verified-by: bravebot_core::file_authority::a_name_left_holding_the_old_bytes_is_completed_with_their_integrity`
`verified-by: bravebot_agent::workspace::a_staged_replacement_keeps_the_mode_of_the_file_it_replaces`
`verified-by: bravebot_agent::workspace::a_stage_replacing_a_file_is_private_until_it_takes_the_files_mode`
`verified-by: bravebot_agent::workspace::a_staged_replacement_is_a_new_file_at_the_path`
`verified-by: bravebot_agent::workspace::a_staged_replacement_does_not_keep_extended_attributes`
`verified-by: bravebot_agent::turn::an_approved_write_that_could_not_land_is_reported_as_failed_beside_one_that_did`
`verified-by: bravebot_agent::workspace::durability_tests::a_replacement_syncs_the_file_before_the_rename_and_the_directory_after`
`verified-by: bravebot_agent::workspace::durability_tests::a_crash_at_each_persistence_point_leaves_the_complete_old_file_or_the_complete_new_one`
`verified-by: bravebot_agent::workspace::durability_tests::a_file_written_in_place_syncs_after_the_copy_and_a_partial_copy_is_seen_through_every_name`
`verified-by: bravebot_agent::workspace::durability_tests::a_body_that_fails_before_it_is_whole_reaches_no_persistence_point`
