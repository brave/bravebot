---
id: PRESENT
title: What the phone's screens show
status: normative
governs:
  - crates/session-presenter/Cargo.toml
  - crates/session-presenter/src/lib.rs
  - crates/session-presenter/src/questions.rs
  - crates/session-presenter/src/rows.rs
  - crates/session-presenter/src/text.rs
  - crates/session-presenter/src/tests.rs
documented-by: none (internal: no phone app calls the presenter yet, and nothing a person runs uses it)
---

## Scope

`bravebot-session-presenter` is what the Kotlin and Swift apps show of a session, read in Rust so that neither app writes its own rules for it: readers of the payloads the bridge sends for each row and each question, and the text segments that mark each character that could hide, reorder or forge what is shown. It reads the content of a session on purpose, to show it to the person holding the phone, and it holds no I/O. Nothing it returns reaches an effect, the bridge's driver or the planner; what the person does with a card goes back through the client, to the request the view named.

Not here: the screens' state, the composer, the foreground rule, the grant's controls and the changes the platform is sent, which the presenter adds on top of these readers; the bindings the apps call it through; and how the apps draw a segment.

## Clauses

<a id="PRESENT-1"></a>
### PRESENT-1: a payload reads completely, or its card offers no answer

Each kind of question the bridge puts to a person (a write, a command, a fetch, the agent's questions, a command's output, a file to vouch for, a vetted read, a language server, a credential found in a file, hosts a confined program tried to reach, a manifest, an MCP server, its tools, a call and a move, and a plugin's hook) and the startup question about trust are read into a card of their own, and so is each kind of transcript row. Every field the bridge sends for a question is read: a field the card draws into a typed field, and a field it does not draw named as left out, with the reason. A field the bridge sends as `null` where it has nothing to say must still be there: a payload without it is not read as if it had said `null`. The fields the bridge itself leaves out where they do not apply, the address of a prompt and when it was said, and the command of a narration, may be absent. A reply and an error are read for the fields their rows show, the reply and the kind of ending with the agent's sentences about it, each of which must be there, and the rest of their payload is the session's accounting, which other screens take from the view and the session's own answers, and is not read. A field drawn by its spelling for a person, such as a path that has a spelled copy beside it, is left out and only the spelling is read. A payload missing a field, holding one of another type, or holding a field neither drawn nor named is not read in part: the question is shown as one that cannot be answered here, and a row as one this client cannot read, in its place. A command that is neither confined nor sent with the sentence saying it is not is not read either, and neither is a trust question whose record is there without its spelling or the other way round. The bridge's own functions write a payload of each kind in a test, and each reads completely.

`verified-by: bravebot_session_presenter::tests::every_kind_of_question_reads_completely`
`verified-by: bravebot_session_presenter::tests::a_missing_or_mistyped_field_leaves_the_question_unanswerable`
`verified-by: bravebot_session_presenter::tests::a_payload_without_any_one_of_its_fields_is_unanswerable`
`verified-by: bravebot_session_presenter::tests::a_field_no_reader_accounts_for_leaves_the_question_unanswerable`
`verified-by: bravebot_session_presenter::tests::a_field_drawn_by_its_spelling_is_left_out`
`verified-by: bravebot_session_presenter::tests::a_command_neither_confined_nor_said_to_be_unconfined_is_unanswerable`
`verified-by: bravebot_session_presenter::tests::the_trust_question_reads_with_its_record_and_spelling_together`
`verified-by: bravebot_session_presenter::tests::a_change_reads_only_as_one_of_its_four_kinds`
`verified-by: bravebot_session_presenter::tests::every_kind_of_row_reads_and_a_placeholder_keeps_its_place`
`verified-by: bravebot_session_presenter::tests::a_reply_or_an_error_needs_the_fields_it_shows_and_not_the_accounting`
`verified-by: bravebot_ui_bridge::phone_reads::the_writes_commands_fetches_and_questions_read_on_the_phone`
`verified-by: bravebot_ui_bridge::phone_reads::the_questions_about_content_read_on_the_phone`
`verified-by: bravebot_ui_bridge::phone_reads::the_questions_about_what_runs_read_on_the_phone`
`verified-by: bravebot_ui_bridge::phone_reads::the_questions_about_mcp_servers_read_on_the_phone`
`verified-by: bravebot_ui_bridge::phone_reads::every_row_the_bridge_writes_reads_on_the_phone`

<a id="PRESENT-2"></a>
### PRESENT-2: the view decides where an answer goes

The question waiting in a view is read by the kind and the request the view names, which the bridge writes and no content does. A payload that names another request, and a kind this client does not know, leave the question unanswerable, so an answer always goes to the request the view named and never to one a payload names. So does a question the view does not mark as one a client of a view may answer, however completely its payload reads, since only a local client may answer it. A row's kind and event are the view's too, and an approval row is read as the question its event names.

`verified-by: bravebot_session_presenter::tests::a_payload_naming_another_request_or_an_unknown_kind_is_unanswerable`
`verified-by: bravebot_session_presenter::tests::a_question_the_view_does_not_support_is_unanswerable`

<a id="PRESENT-3"></a>
### PRESENT-3: a placeholder keeps its place and offers no answer

The host sends a device `{"withheld":true}` in place of content nobody vouched for, and `{"withheld":true,"answer":"on the computer"}` in place of a question the device is not offered. A question that arrives so is shown as answered on the computer and offers no answer, whatever its kind, and is never shown as one this client cannot read. A row that arrives so keeps its place and is shown as content this device is not sent. Only `withheld` set to `true` makes a placeholder.

`verified-by: bravebot_session_presenter::tests::a_withheld_question_is_answered_elsewhere`
`verified-by: bravebot_session_presenter::tests::every_kind_of_row_reads_and_a_placeholder_keeps_its_place`

<a id="PRESENT-4"></a>
### PRESENT-4: each character that could hide, reorder or forge what is shown is a mark of its own

Text is drawn as runs: text as it is, and a mark for each character the terminal also marks, with the mark the terminal gives it, taken from the same list. Where the two differ is in text drawn as lines: the phone keeps a tab and takes a carriage return before a line feed as part of one line break, where the terminal pictures the tab and the carriage return. A control character is drawn as its mark: U+0000 to U+001F as their Control Pictures, DEL as `␡` and each C1 control as `‹U+XXXX›`. Each character that draws as nothing, which are the bidirectional controls, the zero-width characters, the variation selectors, the tag characters and the other default-ignorable characters, and the line and paragraph separators and the interlinear annotation marks, which break or cover a line without a line feed, is written out as `‹U+XXXX›`, with the letter a tag character stands for. An emoji's joiner and variation selector are written out too. A mark is a run of its own, which the platform draws in a style content cannot take, so text that spells a mark is drawn as text. Text drawn as lines keeps its line feeds and tabs, and a carriage return before a line feed is one line break; text drawn as one line marks them. A snippet for one line is cut to 200 characters before anything reads it, with each line break and tab made a space. Each character is mapped by its code point alone, except that in lines a carriage return is one line break with the line feed after it.

The React Native app the phone had before drew some of these differently, and the phone now draws what the terminal draws. It draws the Arabic and Syriac number and verse marks (U+0600 to U+0605, U+06DD, U+070F, U+0890, U+0891, U+08E2), the Kaithi controls (U+110BD, U+110CD), the Egyptian hieroglyph controls (U+13430 to U+1343F) and the blank braille pattern (U+2800), which the old app marked. It marks the default-ignorable code points the old app left out: U+2065, U+FFF0 to U+FFF8, the unassigned code points of the tag block (U+E0000 and U+E0002 to U+E001F), and the rest of U+E0000 to U+E0FFF that is neither a tag nor a variation selector (U+E0080 to U+E00FF and U+E01F0 to U+E0FFF). It draws a C0 control and DEL as its picture where the old app wrote out its code point, and writes every other mark as `‹U+XXXX›` where the old app wrote `U+XXXX`, with the letter a tag character stands for after it. Joined into one string for a place that takes no styled runs, such as an accessibility label, a mark is its own characters, where the old app put each between square brackets. A snippet for one line is cut at 200 characters, where the old app cut at 200 UTF-16 code units, so a snippet of characters outside the Basic Multilingual Plane is longer than it was. A lone surrogate, which the old app marked, cannot be in the text a payload reads to, because a line that holds one does not read as JSON.

`verified-by: bravebot_session_presenter::tests::a_line_break_and_a_tab_are_kept_in_lines_and_marked_in_one_line`
`verified-by: bravebot_session_presenter::tests::an_override_in_a_file_name_is_written_out_as_a_mark`
`verified-by: bravebot_session_presenter::tests::hidden_characters_and_controls_are_marked_as_the_terminal_marks_them`
`verified-by: bravebot_session_presenter::tests::letters_and_emoji_are_drawn_and_an_emojis_joiner_and_selector_are_written_out`
`verified-by: bravebot_session_presenter::tests::text_that_spells_a_mark_is_not_one`
`verified-by: bravebot_session_presenter::tests::a_windows_line_ending_is_one_break_and_a_lone_carriage_return_is_marked`
`verified-by: bravebot_session_presenter::tests::a_snippet_for_one_line_has_spaces_for_breaks_and_is_cut`
`verified-by: bravebot_session_presenter::tests::the_phone_marks_what_the_terminal_marks_and_differs_from_the_old_app_only_here`
`verified-by: bravebot_core::invisible::every_control_character_and_nothing_else_has_a_mark`

## Known costs

- **The shapes are stated twice.** The bridge writes each payload with its own functions and the presenter reads it with structs of its own, so the phone links no part of the bridge. A test reads every payload the bridge's functions write. The startup trust question, the end of a turn and a narration are written inside the bridge's dispatch and its turn rather than by those functions, so the test does not build them, and the presenter's own tests read them from payloads written by hand. A field renamed in one of those is found by the presenter's tests only once their payloads are changed to match.
- **A newer host can leave a card unanswerable.** A field a newer bridge adds makes its payload unreadable to an older phone until the phone reads it, so the card is offered no answer there. That is the rule above: a card is never offered without something the person decides on.
- **The bidirectional isolates are the app's.** The old app put each run of content between a first-strong isolate and a pop, so its right-to-left letters could not reorder the screen around it. No such character is left in a run, because the presenter marks them, and the apps isolate each run of content where they draw it.
