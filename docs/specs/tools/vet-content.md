---
id: VET
title: vet_content
status: normative
governs:
  - crates/agent/src/tools.rs
  - crates/agent/src/tools/offered.rs
documented-by: docs/website/docs/security/vetting.md
---

## Scope

Asking to be shown one quarantined slot after a confined check has read it. The reference naming
the slot is routing; `expects` is the planner's own sentence and is neither. What the check is,
what it may say, and what a person's answer does is [vetting.md](../vetting.md).

This is the one of the three checked prompts the planner asks for by name, and so the only one that
carries an `expects`. A session started with quarantine off is not offered this tool, and makes no
check ([QUARANTINE-3](../quarantine-off.md#QUARANTINE-3)). The other two come with a read the planner made for its own reasons:
[read-output.md](read-output.md) and the vouch offer in [trust-map.md](../trust-map.md#TRUST-8).
[CHECK-10](../vetting.md#CHECK-10) covers all three.

A call to `fetch_url`, `web_search`, `search`, `list_files` or a server's tool may also ask for this
release in its own result, with `read: true`, so that the round a `vet_content` call would take is not
spent ([VET-6](#VET-6)).

## Clauses

<a id="VET-1"></a>
### VET-1: the routing field is one slot, and it is the field a person approves

The call names one reference and says in a sentence what the planner expects it to hold. The
reference is the only field that decides anything, and the person is shown the bytes behind it,
with each character in them that draws as nothing written out ([prompting.md](../prompting.md)),
so the field they approve is the field the call turns on. For a picture they are shown a path to
a copy of those bytes instead ([VET-4](#VET-4)).

`expects` is the planner's own words. It is sent to the check, so that a page can be judged
against what it was supposed to be, and it is drawn on the prompt, so that a person can see why
the planner wants this. It is not a destination, and a private sentence is sent and drawn as a
public one is ([CHECK-3](../vetting.md#CHECK-3)).

Where the content came from is said in the driver's words rather than in the planner's, and it is
said as a path, a URL or a command rather than as a reference name. A reference means something to
the planner and nothing at all to the person being asked about it.

`verified-by: bravebot_agent::turn::content_a_person_reads_after_a_check_reaches_the_planner`
`verified-by: bravebot_agent::turn::a_vetting_prompt_writes_out_what_draws_as_nothing_and_the_planner_gets_the_bytes`
`verified-by: bravebot_core::policy::a_private_expectation_is_put_to_the_check`
`verified-by: bravebot_core::policy::a_check_says_where_the_content_came_from_and_not_which_slot_it_is_in`
`verified-by: bravebot_core::policy::a_check_over_a_file_reference_says_the_path_and_not_the_reference`
`verified-by: bravebot_agent::turn::a_processors_output_is_vetted_under_the_file_it_was_made_from`
`verified-by: bravebot_cli::plain::every_line_of_a_vetted_read_is_shown_before_a_yes_releases_it`
`verified-by: bravebot_ui_bridge::acp::an_editor_is_shown_every_line_of_a_vetted_read_before_a_yes_releases_it`

<a id="VET-2"></a>
### VET-2: what it refuses

A reference to nothing, since there is nothing to check or to show. A call from a delegate, which has the tool in its list and is refused at dispatch ([DELEGATE-35](../delegation.md#DELEGATE-35)). And
a picture, a PDF included, in the cases [VET-4](#VET-4) lists and in no others: otherwise a check
looks at the file itself ([CHECK-15](../vetting.md#CHECK-15)) and the person is handed a copy of it.

A picture is never promoted as text, whoever endorsed it. The bytes behind a picture slot are a data
URI, which a model reads as characters rather than looking at, so a picture only ever comes back as
an attachment.

Command output the driver could only partly read, because a read of its pipe failed
([OUTPUT-1](read-output.md#OUTPUT-1)). The refusal comes before any check is made or anybody is
asked, so a person is not shown part of what a program printed to approve as the whole, and it says
the slot holds only part of the output. It is decided from the driver's record that a read failed
and from no byte of the slot. The kernel's release refuses the same slot, so a route that skips the
first refusal does not release it.

A reference to a file nothing has read yet is opened rather than refused: naming one is the
ordinary way for the planner to ask about a file it may not read.

**Why a delegate cannot call it.** The prompt belongs to the person who set the sub-task going,
about content they never asked to see, in the middle of work they are not reading. What crosses
back from a delegate is [delegation.md](../delegation.md)'s question, and this would put bytes
into a context nobody at the keyboard is watching. The rows a person is shown for a picture a
delegate holds do not suggest it either: they say what the delegate's tools can do with the
picture ([VIEW-3](../terminal-transcript.md#VIEW-3)). Nor does the reference the delegate is handed:
a reference names `vet_content` only to a run whose list of tools holds it, so a turn whose
definition or command line left it out is not sent to it either. The refusal of `read_output` for
a reference no program printed names `vet_content` on the same condition, and the description of
`vet_content` names `spawn_processor` only where the list holds it
([TOOL-6](tool-surface.md#TOOL-6)). The planner is told in the `spawn_agent` description that a
delegate cannot call `vet_content`, so a reference that has to be read whole is read by the planner
and not left to a task ([AGENT-1](spawn-agent.md#AGENT-1)).

`verified-by: bravebot_core::policy::a_check_over_nothing_is_refused`
`verified-by: bravebot_core::policy::a_picture_is_never_promoted_as_text_whoever_endorsed_it`
`verified-by: bravebot_core::policy::vetting_refuses_output_the_driver_could_only_partly_read`
`verified-by: bravebot_agent::tools::tests::incomplete_release::vet_content_refuses_incomplete_output_before_anybody_is_asked`
`verified-by: bravebot_agent::tools::tests::incomplete_release::vet_content_still_releases_whole_output`
`verified-by: bravebot_core::policy::text_is_never_attached_as_a_picture`
`verified-by: bravebot_agent::turn::a_model_listed_as_taking_no_pictures_is_never_asked_about_one`
`verified-by: bravebot_agent::turn::a_picture_with_nowhere_to_copy_it_is_kept_back`
`verified-by: bravebot_agent::tools::tests::delegate_offers::a_delegate_is_never_offered_a_way_to_promote_a_slot`
`verified-by: bravebot_agent::turn::a_delegate_naming_vet_content_is_refused_at_dispatch`
`verified-by: bravebot_agent::turn::a_reference_a_delegate_is_handed_does_not_send_it_to_vet_content`
`verified-by: bravebot_core::policy::a_reference_names_vet_content_exactly_when_the_run_is_offered_it`
`verified-by: bravebot_core::reference::a_reference_made_for_a_run_without_vetting_names_no_vet_content_and_keeps_the_other_moves`
`verified-by: bravebot_agent::turn::an_unread_reference_to_a_picture_is_opened_as_a_picture`
`verified-by: bravebot_agent::tools::tests::arguments::a_refused_read_of_a_non_output_reference_does_not_name_vet_content_off_the_list`
`verified-by: bravebot_agent::tools::tests::tool_descriptions::the_repo_map_lsp_and_vet_content_descriptions_name_only_the_tools_the_list_holds`
`verified-by: bravebot_agent::tools::tests::tool_descriptions::the_planner_is_told_a_delegate_cannot_call_vet_content_ask_the_user_or_fetch`

<a id="VET-3"></a>
### VET-3: the result is the bytes, or a refusal that says to work without them

Where the person agrees, the content comes back as text the planner may read. Where they do not,
the planner is told the slot was kept back from it, and told to work with what it has or to say what
it needed, rather than being left to guess or to ask again. Nothing the check wrote goes back either
way, and neither does who decided: a refusal on a screened run with nobody to ask reads the same as a
refusal somebody typed, which is the only wording that is true of both.

Where auto-vetting is on and the check found nothing, the content comes back with no prompt drawn
([CHECK-12](../vetting.md#CHECK-12)). Where it is on and the check said anything else on a run that
puts no prompts to anybody, that is the refusal above. The result the planner reads is the same in
every case: it is told the bytes or told they are not coming, and never which of the three answered
or what the check said, so nothing it writes can be aimed at one path rather than another.

The person is not held to that. Where the refusal is auto-vetting's, which is bypass with
auto-vetting on, nobody was asked and the transcript would show only the planner's sentence, so the
person is also told beside it that auto-vetting kept the slot back and which setting lifts that
([CHECK-9](../vetting.md#CHECK-9)). The line is drawn from the mode and the setting and never from
the verdict, and it is in no result. Where a person was asked and said no, nothing is added.

A check the person stopped is neither a refusal nor an inconclusive check
([CHECK-16](../vetting.md#CHECK-16)). The turn ends as stopped, nobody is asked, and the result says
the turn was stopped before the check on the slot finished, so nothing was decided about it. The
slot is not refused and can be asked for again.

A picture is answered the same way and comes back differently: the result says it is attached
rather than holding it as text, and [VET-4](#VET-4) says where it goes instead.

`verified-by: bravebot_agent::turn::content_a_person_reads_after_a_check_reaches_the_planner`
`verified-by: bravebot_agent::turn::content_a_person_refuses_after_a_check_stays_out_of_the_planner`
`verified-by: bravebot_agent::turn::with_auto_vetting_a_safe_verdict_reaches_the_planner_unasked`
`verified-by: bravebot_agent::turn::screening_an_unattended_run_keeps_back_content_a_check_objected_to`
`verified-by: bravebot_agent::turn::screening_an_unattended_run_promotes_content_a_check_found_nothing_in`
`verified-by: bravebot_agent::turn::a_screened_unattended_run_whose_check_found_nothing_says_on_the_row_that_a_check_released_it`
`verified-by: bravebot_agent::turn::a_picture_a_person_keeps_out_is_never_attached`
`verified-by: bravebot_agent::turn::the_planner_reads_the_same_about_an_attached_picture_whoever_let_it_through`
`verified-by: bravebot_agent::turn::the_planner_reads_the_same_after_a_yes_whoever_gave_it_and_whatever_the_check_said`
`verified-by: bravebot_agent::turn::the_planner_reads_the_same_after_a_refusal_whoever_gave_it_and_whatever_the_check_said`
`verified-by: bravebot_agent::turn::a_stop_during_the_check_on_content_is_not_a_refusal`
`verified-by: bravebot_agent::turn::a_read_kept_back_under_bypass_with_auto_vetting_tells_the_person_why`
`verified-by: bravebot_agent::turn::a_read_kept_back_where_a_person_was_asked_says_nothing_extra`

<a id="VET-4"></a>
### VET-4: a picture or a PDF is vetted as text is, and put to a person as a file to open

The check half of it is [CHECK-15](../vetting.md#CHECK-15).

**What it covers.** Every file [READ-5](read-file.md#READ-5) reads as bytes, which is the whole of
the closed table: PNG, JPEG, GIF, WebP and PDF. This clause says picture for all five, as that
clause does, and says where a PDF goes differently. It also covers a picture a server's tool result
carried ([MCP-6](../mcp.md#MCP-6)), which is a PNG, JPEG, GIF or WebP and never a PDF. Such a slot is
the same kind of slot, so the check, the copy, the prompt, the attaching and every refusal below are
the same for it, and where it came from is worded in the driver's words as the server's alias and the
tool that returned it. What a person is asked about is what their
viewer draws, the pixels of a raster picture and the pages of a PDF, and those are what a model
reads words off, so somebody who looks closely enough sees what is drawn. What no viewer puts
plainly in front of them is the first cost below, and a PDF holds more of it than a raster picture
does: text that no page draws, such as the text layer behind a scanned page. The check is given a
PDF as a processor is given one, so where its backend hands the model that text the check reads it,
and the person is told what it found rather than shown the text.

**It goes the way text goes.** A picture read from a directory the trust map vouches for needs none
of what follows: it is attached, and the check, the copy and the prompt are not reached
([READ-5](read-file.md#READ-5)). The roster refusal below applies to such a picture too. A check looks at the picture first, and its verdict counts as a
verdict about text does ([CHECK-15](../vetting.md#CHECK-15)). With auto-vetting off the prompt is
drawn carrying the verdict, and a yes promotes. With it on, a safe verdict promotes with no prompt
drawn and any other verdict draws one ([CHECK-12](../vetting.md#CHECK-12)). A one-shot run refuses
unless it was started with `--vet`, and then a safe verdict promotes
([PROMPT-9](../prompting.md#PROMPT-9)). A run bypassing permissions that asked for screening
promotes on a safe verdict and refuses on any other, and one that asked for none promotes with no
check made, as it answers yes, unshown, to the same prompt about text
([MODE-4](../permission-modes.md#MODE-4)). That mode is somebody saying in advance that nothing is
to be asked, and a picture is not an exception they were offered.

**Where it is refused, whatever a check would say.** A call from a delegate is refused
at dispatch. A session whose model the gateway's roster lists inputs for, and not the one this file
needs, refuses before a check is made: `image` for a raster picture and `file` for a PDF, in the
roster's own words. The check runs on that model, and a promotion would put the file into every
request after it. That roster is the only place this is known from: one that says nothing about a
model's inputs claims nothing, and neither does a backend with no roster, so those go ahead. It is
the first thing here to decide anything on what a roster says a model takes. The terminal client
reads the roster's list for the model in force when the session opens and again at every change of
model, and the one-shot command line for the model it runs on; the desktop window reads none. The
list speaks for that model alone, so a turn addressed to a definition that names another model is
told nothing by it, and there, as in the desktop window, a picture goes ahead to the check. And a
machine naming no cache directory refuses wherever a prompt would be drawn, since there is nowhere
to put a copy only the person can read.

**Which picture is the planner's choice.** It names the slot, as [VET-1](#VET-1) has it for text,
and the person answers about that one slot. Nothing the planner says changes what the file they are
shown holds.

**What the person is shown.** A path to a file holding the picture, which they open in their own
viewer before pressing `y` to let the planner see it. The file is a copy of the picture the slot
holds, the bytes its data URI encodes. Turning that URI back into bytes cannot fail on anything the
picture holds, because this client made the encoding itself, at the read or, for a server's picture,
in the transport, which takes only base64 in its canonical form. The copy is written as the
prompt is drawn, into `bravebot/vetting` under the person's cache directory, a directory only their
account can read and that no program the session confines may write: `~/Library/Caches` on macOS,
`%LOCALAPPDATA%` on Windows, and `$XDG_CACHE_HOME` or `~/.cache` elsewhere. It is never the system
temporary directory, which every confined program may write
([SANDBOX-12](../sandboxing.md#SANDBOX-12)), never the working directory, and never `~/.bravebot`,
which an incognito session adds nothing to. It is named at random with the extension the driver's
table gives its media type, created only where no file of that name exists, and removed when the
prompt closes, however it closes. Writing it is a release of the slot's bytes to a file, at a gate
of its own that the trail records. It is not the release that draws text on a prompt, since a file
outlives the screen and is read by a program that is not this one. Beside the path are where the
picture came from, in the driver's words as VET-1 has it, the planner's `expects`, the picture's
media type and its size in bytes, what the check said, and a sentence saying that a model reads
words in a picture that a person can miss, which for a PDF adds that it can hold text no page draws.

**Why a copy, and not the path it was read from.** The file can be rewritten between the read and
the prompt, by the planner's own write or by anything else on the machine. Opening that path would
show what is there now, and a yes releases what the slot holds, which is what was there at the read.
The copy is the slot's bytes, so what the person opens is what the planner is given.

**Why a file first, and a drawing only where the terminal can show one.** The desktop window draws
no picture, and a terminal draws one only if it speaks a graphics protocol. A file opens in the
person's own viewer, where they can zoom in, which is how faint or tiny text is found, so the path
is on every prompt about a picture and is never replaced by a drawing. The copy is still the bytes,
one step away, rather than a description of them, which is why
[PROMPT-1](../prompting.md#PROMPT-1) makes room for it.

**The drawing.** The terminal client asks the terminal once, at start-up, which graphics protocol
it draws. Where the answer is Kitty, iTerm2 or Sixel, the prompt for a PNG or JPEG also draws the
picture, above the path and inside the margin bar every other line of the prompt sits behind, sized
to the space the terminal has. The drawing is left out, and the prompt is what it was without it,
when any of these holds: the protocol is halfblocks or unknown, because a picture made of coloured
blocks cannot show small writing and a person who saw one would take it for having looked; the
`NO_COLOR` setting asks for a plain terminal; the file is a PDF, a GIF or a WebP, none of which is
decoded; the picture is over 8192 pixels a side or would need over 256 MiB to decode; it does not
decode; or the prompt is scrolled or sized so that the whole drawing does not fit in the visible
body. Under it a line says that small or faint writing may not show at that size and to open the
copy.

**What a promotion does.** The result tells the planner the picture is attached. Its next request
carries the picture in a message of its own after that round's results, followed by the driver's
words naming the reference it was held under and saying it came from a file and not from the user.
The words come last so the message ends in text, where the request's cache breakpoint lands
([BACKEND-27](../backends.md#BACKEND-27)). The picture is not carried inside the result, since
no backend here is built to carry a picture inside a tool result. The session record tags that
message as the driver's ([LAYER-6](../layering.md#LAYER-6)), so a cut never counts it as a prompt
the person typed and the desktop window draws it back as a picture let through; the terminal
client, which has no row of its own for it, draws its words plainly, and those say it came from a
file and not from the user. It is never carried as base64 in the text of a result, where a model
reads a data URI as characters rather than looking at a picture. From then on it is part of the
conversation, the way the bytes of a promoted text slot are. It is never joined to a message of the
person's own, which is what a paste is ([PASTE-2](../pasting.md#PASTE-2)): what lets it through is
an endorsement of one slot ([CHECK-8](../vetting.md#CHECK-8)), and the trail records it as that. A
refusal is VET-3's, word for word.

**What it costs.**

- **A yes about a picture is weaker than a yes about text.** A raster file holds bytes no viewer
  draws, such as its metadata, and a format with more than one frame is shown to a person as a
  sequence while a model is given whatever the backend takes from it, which may be one frame. A PDF
  holds more: a text layer, text drawn too small or in the colour of the page, annotations, form
  fields and attached files, and the pages a person reads need show none of it. What a backend hands
  its model of any of this is out of sight of this side, so for a PDF the check and the person can
  each be shown something the other is not. Stripping it would mean decoding attacker-owned bytes in
  the process that holds the keys, for five formats, one of them PDF, which is a larger exposure
  than the one it removes.
- **Drawing a PNG or JPEG decodes attacker-owned bytes in the process that holds the keys.** That is
  the exposure the bullet above declined for stripping, taken for these two formats to put the
  picture on the prompt. It is not isolated: there is no confined child for it, and the decoders
  are memory-safe Rust and not a sandbox. What limits it is that only PNG and JPEG are compiled in,
  that the size is read from the header and refused over 8192 pixels a side or 256 MiB before any
  pixel is allocated, that the file is capped at the attachment size, and that the decode runs on a
  thread of its own with at most four at once, so a slow one does not stop the prompt and a panic
  is a missing picture. A decoder fault that is not a panic runs with the process's keys. A person
  who wants none of this runs without a graphics terminal, where nothing is decoded, or sets
  `NO_COLOR`.
- **A drawing is not a look at the whole picture.** It is scaled to a few dozen columns, so writing
  that a viewer at full size shows is often not legible in it. It is drawn to help a person notice
  what the picture is, not to stand in for opening the copy, and the line under it says so.
- **Bypassing with no screening lets through a picture nothing looked at.** Neither a person nor a
  model has seen it, as neither has seen text the mode promotes. That is the mode as asked for
  ([MODE-4](../permission-modes.md#MODE-4)), and what bounds it is what bounds text: one slot, once,
  `(T,priv)`, and no trust rule.
- **A check is easier to talk into `safe` about a picture than about text.**
  [CHECK-15](../vetting.md#CHECK-15) says why, and where a safe verdict answers alone, a picture that
  manages it reaches the planner with nobody having seen it.
- **Nothing knows whether the copy was opened.** A yes from somebody who did not open it looks
  exactly like one from somebody who did, as a yes about text nobody read does. The check's sentence
  is on the prompt and the picture is not, so a person who does not open the copy answers on that
  sentence alone.
- **The copy is on the machine the session runs on.** Somebody at a terminal attached to another
  machine opens it there or not at all, and the prompt cannot make the path reachable from where
  they sit. Answering no is what is left to them.
- **Opening it hands attacker-owned bytes to the person's own viewer.** Whatever that viewer's
  decoder does with a hostile file happens outside every confinement this process has. A PDF viewer
  can do more with one than decode it: some run scripts a document carries, or follow its links when
  asked, and none of that is anything this process sees.
- **The copy carries no label.** A viewer is no surface of this program's, so nothing marks what it
  draws as untrusted, as [LABEL-10](../labels.md#LABEL-10) has every other carrier of released
  content do. The prompt beside the path is where the person is told where it came from.
- **On the wire, the picture is in the user's role.** A message after a tool result is a user
  message on every backend here, and Bedrock merges it into the turn that holds the result, so a
  model can take the picture as something the person sent. The driver's words beside it say where
  it came from, and nothing mechanical holds that. What keeps it apart from a paste is the session
  record and the trail, not what the model is sent.
- **A program running unconfined as the person's account can rewrite the copy.** Nothing compares it
  at the answer, so the person may say yes about a picture other than the one the planner is given.
  Such a program can do more than that as that account already.
- **A crash leaves the copy behind.** It is removed as the prompt closes, so a process killed with
  the prompt open leaves one file in that directory, in an incognito session as in any other.
- **A promotion puts the picture in the session record.** It is part of the conversation from then
  on, so outside an incognito session it is written down with the rest and comes back on a resume,
  as a pasted picture does ([PASTE-9](../pasting.md#PASTE-9)).

`verified-by: bravebot_agent::turn::a_picture_a_person_opens_and_lets_through_is_attached_after_the_results`
`verified-by: bravebot_agent::turn::a_vetted_picture_is_attached_before_the_words_that_describe_it`
`verified-by: bravebot_agent::turn::a_picture_a_person_keeps_out_is_never_attached`
`verified-by: bravebot_agent::mcp::vet_content_attaches_a_servers_picture_after_a_person_says_yes`
`verified-by: bravebot_agent::mcp::a_servers_picture_a_person_keeps_out_is_never_attached`
`verified-by: bravebot_agent::turn::with_auto_vetting_a_safe_verdict_attaches_a_picture_unasked`
`verified-by: bravebot_agent::turn::bypassing_with_no_screening_attaches_a_picture_unshown`
`verified-by: bravebot_agent::turn::a_model_listed_as_taking_no_pictures_is_never_asked_about_one`
`verified-by: bravebot_agent::turn::a_list_for_another_model_refuses_no_picture`
`verified-by: bravebot_agent::turn::a_picture_with_nowhere_to_copy_it_is_kept_back`
`verified-by: bravebot_agent::turn::a_pdf_a_person_lets_through_is_attached_as_a_file`
`verified-by: bravebot_agent::vet::a_copy_of_a_picture_is_private_and_removed_with_its_prompt`
`verified-by: bravebot_tui::confirm::vet::a_picture_is_drawn_on_the_prompt_beside_the_path_to_its_copy`
`verified-by: bravebot_tui::confirm::vet::a_drawn_picture_sits_inside_the_margin_bar`
`verified-by: bravebot_tui::confirm::vet::a_picture_is_not_drawn_without_a_real_graphics_protocol`
`verified-by: bravebot_tui::confirm::vet::only_a_real_protocol_and_a_raster_picture_are_given_a_drawing`
`verified-by: bravebot_tui::confirm::vet::the_drawing_is_sized_to_the_terminal_and_dropped_when_it_would_not_fit`
`verified-by: bravebot_tui::confirm::vet::a_picture_that_does_not_fit_the_visible_prompt_is_not_drawn`
`verified-by: bravebot_tui::preview::a_picture_declaring_a_huge_canvas_is_refused_before_it_is_allocated`
`verified-by: bravebot_tui::preview::a_decode_that_panics_is_a_missing_picture_and_not_a_crash`
`verified-by: bravebot_core::policy::a_picture_the_model_is_listed_as_not_taking_is_refused_before_a_check`
`verified-by: bravebot_core::policy::a_picture_is_promoted_once_by_any_endorsement_and_attached_as_itself`
`verified-by: bravebot_core::policy::a_copy_of_a_picture_is_a_recorded_release`
`verified-by: bravebot_tui::confirm::vet::a_picture_is_put_to_the_person_as_a_copy_to_open`
`verified-by: bravebot_tui::app::tests::remainder::the_inputs_adopted_are_the_chosen_models_own`

<a id="VET-5"></a>
### VET-5: the description says who answers for the session, once, and names neither the mode nor the check

The fixed text of the `vet_content` description holds only what is true of every session: what the
tool asks for, when to use it, and that what it releases is this content, this once. It does not say
that a check reads the content, since none is made where permissions are bypassed with no screening.
The `fetch_url` description points at `vet_content` as the question to ask for a page the planner has
to read, and says nothing of who answers it. Who answers is added to the request's copy of the tool
list, for each request, from the mode and the auto-vetting setting as they stand when the request is
built, by the condition that settles who answers
`read_output` ([RUN-14](run.md#RUN-14)). There are three wordings:

- A person is asked: the user sees the content and decides, and if they agree it comes back as text.
  Only here does the description say that the reason the planner gives is what the user weighs, that
  reading the same path again asks again, and that a no is not a way around.
- A check answers: the content comes back as text, or the planner is told it was kept back.
- Nobody is asked and no check runs: the content comes back as text.

No wording names the mode or the check ([MODE-3](../permission-modes.md#MODE-3),
[CHECK-9](../vetting.md#CHECK-9)), and none is added to a list that does not hold `vet_content`, such
as a delegate's. A mode changed while a turn runs changes the next request's description, and the
statement is made once in each.

The other text the planner reads that names `vet_content` is the same for every session, so it says
only that `vet_content` is the question to ask to read a reference, and never who answers it: the
descriptions of the browser tools whose result is quarantined.

**Why.** A sentence that is the same for every session tells a planner that the user sees the content
and decides. Where a safe verdict releases the content with no prompt, or permissions are bypassed,
the planner then treats a read that costs nothing as one that needs approval. The result of the call stays as
[VET-3](#VET-3) has it, so who answered is said in the description, which holds the session, and
never in a result, which a planner could aim at.

`verified-by: bravebot_agent::turn::the_vet_content_description_says_who_answers_for_the_session`
`verified-by: bravebot_agent::turn::the_vet_content_description_follows_a_mode_changed_between_requests`
`verified-by: bravebot_agent::tools::tests::delegate_offers::a_delegate_is_never_offered_a_way_to_promote_a_slot`
`verified-by: bravebot_agent::tools::tests::tool_descriptions::who_answers_vet_content_is_stated_only_on_a_list_that_holds_it`
`verified-by: bravebot_browser::tools::no_description_says_a_person_answers_vet_content`

<a id="VET-6"></a>
### VET-6: a fetch, a web search, a search, a listing, a server's tool or a processor call may ask for its result to be released in the same result, and gets it where the mode or a check answers

`read: true` on a `fetch_url`, `web_search`, `search`, `list_files` or `spawn_processor` call, or on a
call to a server's tool, asks for what the call returned in the result that returned it. For `search` and `list_files` that is a
result quarantined because the walk reached a path nobody vouched for
([SEARCH-2](search.md#SEARCH-2), [LIST-2](list-files.md#LIST-2)); a result the planner may already
read is shown as it would be without the argument. It is offered only on a list that holds `vet_content`, so a delegate
and a definition that leaves the tool out are not offered it. A `read` given to `fetch_url`, `search`, `list_files` or `spawn_processor` there
is still checked to be a boolean and releases nothing, and one given to a server's tool is sent as
written, since this process did not offer it. A `web_search` call is released as a `fetch_url` call is,
on the same path, and a `read` on it that is not a boolean is refused before a question is put or a
request is sent ([WEBSEARCH-9](web-search.md#WEBSEARCH-9)). A server's tool is offered it only where the server
lists no argument named `read` itself ([MCP-16](../mcp.md#MCP-16)).

The content is quarantined as [FETCH-1](fetch-url.md#FETCH-1), [SEARCH-2](search.md#SEARCH-2),
[LIST-2](list-files.md#LIST-2), [MCP-1](../mcp.md#MCP-1) or [SPAWN-3](spawn-processor.md#SPAWN-3) has it and then released by this tool's
own path: the same check, where one is made, the same release of the
slot and the same promotion, so the label is the one a `vet_content` call on that slot gives it. The
slot keeps its name and the result gives it beside the text. A listing that asks to read, where the
mode or a check answers, is held as one slot with the listing as the planner would read it, rather
than one reference per entry, so that one release covers it; where that release is not made the
planner is given that one reference. Where a person answers `vet_content` the listing is handed over
one reference per entry, as without `read`. The trail entry is the one
[VET-3](#VET-3)'s release writes, crediting the mode where permissions are bypassed with no screening
asked for ([MODE-4](../permission-modes.md#MODE-4)) and the check where auto-vetting is on and its
word is `safe` ([CHECK-12](../vetting.md#CHECK-12)). The check is a model call like the one a
`vet_content` call makes, so it is announced in the same way and its tokens and the time spent
waiting on it are the turn's. It is made without an `expects`, since the planner has said nothing
about what the content should be.

Any other word, and a check that could not be made, leaves the content behind its reference with
nobody asked, in a mode that asks as in one that does not: the person is asked when the planner calls
`vet_content`, as it would have been without `read`. The result then carries the sentence that names
`vet_content` as the way to see the content, and a sentence saying that `read: true` did not return
it, and nothing of the word or the reason the check wrote ([CHECK-9](../vetting.md#CHECK-9)).

A check that said `unsafe` for this slot is not made again by the `vet_content` call that follows in
the turn. The call uses the word as it would have after a second check, and the trail says the word
was reused ([CHECK-12](../vetting.md#CHECK-12)). A `safe` word, a check that could not be made and a
check the person stopped are not kept, so `vet_content` makes its own check after each.

The size bounds the release as [RUN-21](run.md#RUN-21) bounds a run's. A slot larger than the
task's output cap stays behind its reference, no check is made, and the result says the content is
longer than one result may hold, what the cap is in bytes, and that `vet_content` is the way to see
it and releases the whole of it with no range or pattern. Where the slot states its size, the result
also says the size in bytes and the approximate token cost of that release, the size divided by four,
which stays in every later request, as [RUN-21](run.md#RUN-21) says of `read_output`. Where the slot
states no size, the result says the cap and gives no figure. For a `fetch_url` call, and only on a
list that holds `run`, the result also names `run` with `curl` piped to a filter such as `grep` or
`head`, and `read: true`, as the way to see part of the page. A `web_search`, a `search`, a
`list_files`, a `spawn_processor` or a server's tool gets no such route, since `curl` is advice about a page. These
sentences are decided from the size the slot states, the cap, the tool's name and the tools on the
list, and never from a byte of the content. The `read` property of `fetch_url` and of `web_search`
says in its description that a result longer than one result may hold, 16 KiB by default, still comes
back as a reference, so a planner can tell before the call. A slot whose stated
size is 0 is not released and no check is made over it: the reference states that it holds 0 bytes,
and the trail records, under `vet_content`, that the slot holds 0 bytes and so nothing was checked or
released. A picture is never released this way ([VET-4](#VET-4)): it reaches the planner only as the
attachment of a `vet_content` call, so a picture asked to be read stays quarantined, nobody is asked
and no check is made.

Everywhere else `read` changes nothing. Where a person answers `vet_content` and screening was not
asked for, the content is quarantined and no prompt is drawn at the call, since it would be spent on
content the planner has not called `vet_content` for. A `read` that is absent or null is a call
without it, and one that is neither `true` nor `false` is refused before the call is made, as
[RUN-22](run.md#RUN-22) refuses one. A result a server marked as a failure is released in the same
way as one it did not, since the flag is the server's word and decides nothing here.

A `search` or `list_files` call that did not ask to read, and whose result came back quarantined
where the mode or a check answers `vet_content`, carries a sentence saying that repeating the same
call with `read: true` returns the result in the result that returns it. The sentence is left out
where a person answers `vet_content`, since `read` changes nothing there, from a call that already
asked, from a result whose stated size is 0 or past the task's output cap, which a repeat would keep
back again, and from a delegate, which is not offered `read`. A listing handed over one reference
per entry has no stated size and carries it whenever the mode or a check answers. It is decided from
the planner's own argument, the mode, the tool's name and the size the reference states, and names
no mode and no check.

**Why.** Where permissions are bypassed with no screening, `vet_content` has one answer, and where a
check answers it is made either way, so a round spent on the call buys nothing but the round: a model
call, and the whole conversation sent again. A prompt is not drawn at the call because the planner has
not seen the size or shape of the content yet.

**This changes no label.** The value and the trail entry are the ones a `vet_content` call on the
slot makes, a round early. What decides whether the release happens is the planner's own argument,
set before the result existed, the mode, whether the turn was offered `vet_content`, the slot's size
as its reference states it, and where screening is asked for, the check's word. The only branch on the
check is on its word, the branch `vet_content` makes. No byte of the page or of the server's reply,
no reason the check wrote and no failure flag is read to decide it. A planner offered `vet_content`
may call it on any reference it holds, so asking with `read` gives it nothing it could not already
have. The manifest path ([MANIFEST-15](../manifest.md#MANIFEST-15)) never presents a result to the
planner and takes no `read`.

A reference that stands for a file a listing or a search found is opened when `vet_content` is given
it. Under bypass the file is opened with the reach a call of `read_file` for its path has, so a file
in a directory beside the workspace is opened without a request, and in any other mode it is refused
as outside the workspace ([PATHREQ-7](request-path.md#PATHREQ-7)). The reference keeps its label.

`verified-by: bravebot_agent::turn::under_bypass_a_reference_to_a_listed_file_beside_the_session_is_opened`
`verified-by: bravebot_agent::turn::under_bypass_opening_a_listed_file_releases_nothing_the_check_did_not`
`verified-by: bravebot_agent::turn::outside_bypass_a_reference_to_a_listed_file_beside_the_session_is_refused`

`verified-by: bravebot_agent::mcp::a_servers_tool_called_with_read_in_bypass_is_answered_in_the_same_result`
`verified-by: bravebot_agent::mcp::a_servers_tool_called_without_read_in_bypass_still_comes_back_as_a_reference`
`verified-by: bravebot_agent::mcp::a_servers_tool_called_with_read_where_the_check_finds_nothing_is_answered_in_the_same_result`
`verified-by: bravebot_agent::mcp::a_servers_tool_called_with_read_where_the_check_objects_or_fails_stays_a_reference`
`verified-by: bravebot_agent::mcp::a_servers_tool_called_with_read_where_a_person_answers_changes_nothing`
`verified-by: bravebot_agent::mcp::a_servers_answer_past_the_output_cap_stays_a_reference_when_the_call_asks_to_read`
`verified-by: bravebot_agent::mcp::a_picture_a_server_returns_stays_quarantined_when_the_call_asks_to_read`
`verified-by: bravebot_agent::mcp::a_servers_failed_result_called_with_read_in_bypass_is_answered_in_the_same_result`
`verified-by: bravebot_agent::turn::an_unscreened_unattended_fetch_that_asks_to_read_is_handed_the_page_in_the_same_result`
`verified-by: bravebot_agent::turn::a_screened_fetch_that_asks_to_read_is_handed_the_page_where_the_check_finds_nothing`
`verified-by: bravebot_agent::turn::a_screened_fetch_that_asks_to_read_keeps_the_page_back_where_the_check_does_not_say_safe`
`verified-by: bravebot_agent::turn::a_screened_fetch_that_asks_to_read_keeps_the_page_back_where_the_check_cannot_be_made`
`verified-by: bravebot_agent::turn::an_unscreened_unattended_search_or_listing_that_asks_to_read_is_handed_it_in_the_same_result`
`verified-by: bravebot_agent::turn::a_search_or_listing_that_does_not_ask_to_read_stays_quarantined_in_bypass`
`verified-by: bravebot_agent::turn::a_screened_search_or_listing_that_asks_to_read_is_handed_it_where_the_check_finds_nothing`
`verified-by: bravebot_agent::turn::asking_to_read_a_search_or_listing_changes_nothing_where_a_person_answers_for_it`
`verified-by: bravebot_agent::turn::a_search_or_listing_whose_read_is_not_a_boolean_is_refused`
`verified-by: bravebot_agent::turn::a_quarantined_search_or_listing_names_read_true_where_read_would_release_it`
`verified-by: bravebot_agent::turn::a_walk_kept_back_after_asking_to_read_is_not_told_to_ask_again`
`verified-by: bravebot_agent::turn::a_search_too_large_for_a_result_is_not_told_to_repeat_with_read_true`
`verified-by: bravebot_agent::turn::sentences::a_walk_that_did_not_ask_to_read_is_told_read_true_would_release_it`
`verified-by: bravebot_agent::turn::sentences::nothing_is_said_of_read_true_where_it_would_release_nothing`
`verified-by: bravebot_agent::turn::a_search_or_listing_that_finds_nothing_and_asks_to_read_is_handed_the_sentence_saying_so`
`verified-by: bravebot_agent::turn::a_released_search_or_listing_keeps_its_notes`
`verified-by: bravebot_agent::turn::a_search_or_listing_that_asks_to_read_more_than_one_result_may_hold_keeps_it_back`
`verified-by: bravebot_agent::turn::asking_to_read_a_fetched_page_changes_nothing_where_a_person_still_answers_for_it`
`verified-by: bravebot_agent::turn::a_fetch_asked_to_read_in_a_turn_without_vet_content_stays_a_reference`
`verified-by: bravebot_agent::turn::a_fetch_that_asks_to_read_more_than_one_result_may_hold_keeps_the_page_and_says_why`
`verified-by: bravebot_agent::turn::a_fetch_that_asks_to_read_a_page_of_no_bytes_makes_no_check`
`verified-by: bravebot_agent::turn::a_fetch_whose_read_is_not_a_boolean_is_refused_before_anything_is_fetched`
`verified-by: bravebot_agent::web_search::a_search_that_asks_to_read_is_released_as_a_fetch_is_and_one_that_does_not_is_not`
`verified-by: bravebot_agent::web_search::a_search_whose_read_is_not_a_boolean_is_refused_before_a_question_or_a_request`
`verified-by: bravebot_agent::turn::a_fetched_image_asked_to_be_read_is_released_as_vet_content_releases_the_same_fetch`
`verified-by: bravebot_agent::turn::vet_content_does_not_check_again_a_page_the_fetchs_read_found_unsafe`
`verified-by: bravebot_agent::turn::sentences::a_read_past_the_cap_says_the_cap_the_size_the_cost_and_that_it_is_released_whole`
`verified-by: bravebot_agent::turn::sentences::a_read_of_unknown_size_says_it_is_too_long_and_states_no_figure`
`verified-by: bravebot_agent::turn::sentences::a_fetch_past_the_cap_names_run_with_curl_only_where_run_is_on_the_list`
`verified-by: bravebot_agent::tools::tests::tool_descriptions::the_read_argument_of_fetch_url_and_web_search_states_the_cap`
`verified-by: bravebot_agent::web_search::a_search_that_asks_to_read_past_the_output_cap_is_told_the_cap_the_size_and_the_cost`
`verified-by: bravebot_agent::turn::auto_vetting_adversarial::every_release_matches_the_slot_that_was_checked_and_every_endorsement_is_spent_once`
