---
id: PRESENT
title: What the phone's screens show
status: normative
governs:
  - crates/session-presenter/Cargo.toml
  - crates/session-presenter/src/cards.rs
  - crates/session-presenter/src/drawer.rs
  - crates/session-presenter/src/fixtures.rs
  - crates/session-presenter/src/lib.rs
  - crates/session-presenter/src/local.rs
  - crates/session-presenter/src/messages.rs
  - crates/session-presenter/src/pairing.rs
  - crates/session-presenter/src/questions.rs
  - crates/session-presenter/src/rows.rs
  - crates/session-presenter/src/screens.rs
  - crates/session-presenter/src/stopped.rs
  - crates/session-presenter/src/text.rs
  - crates/session-presenter/src/screen_tests.rs
  - crates/session-presenter/src/tests.rs
documented-by: none (internal: no phone app calls the presenter yet, and nothing a person runs uses it)
---

## Scope

`bravebot-session-presenter` is what the Kotlin and Swift apps show of a session, worked out in Rust so that neither app writes its own rules for it: readers of the payloads the bridge sends for each row and each question, the text segments that mark each character that could hide, reorder or forge what is shown, the app's own state for an open session, and the state of each screen (the chat screen with its transcript, its card, its composer and the calls the session made, the sessions list, and the connection), with the transcript's rows as changes. Each screen is a value the platform draws as it is: whether a control is offered or enabled is decided here. A screen says each state as a value, such as why the composer takes no message or why a card offers no answer, and holds no words for it: each app says it in the person's language with the message the catalogs every front end reads hold for that state, said in Rust by the bindings, in the language the app names. The words a payload carries, such as the agent's sentences, are content and cross as segments. It reads the content of a session on purpose, to show it to the person holding the phone, and it holds no I/O. Nothing it returns reaches an effect, the bridge's driver or the planner; what the person does with a card goes back through the client, to the request the view named.

Not here: the bindings the apps call the presenter through, how the apps draw a segment and lay a screen out, what the person types, which stays in the platform's field until it is sent, and how far a card has been read, which the platform measures.

## Clauses

<a id="PRESENT-1"></a>
### PRESENT-1: a payload reads completely, or its card offers no answer

Each kind of question the bridge puts to a person (a write, a command, a fetch, the agent's questions, a command's output, a file to vouch for, a vetted read, a language server, a credential found in a file, hosts a confined program tried to reach, a manifest, an MCP server, its tools, a call and a move, and a plugin's hook) and the startup question about trust are read into a card of their own, and so is each kind of transcript row. Every field the bridge sends for a question is read: a field the card draws into a typed field, and a field it does not draw named as left out, with the reason. A field the bridge sends as `null` where it has nothing to say must still be there: a payload without it is not read as if it had said `null`. The fields the bridge itself leaves out where they do not apply, the address of a prompt and when it was said, and the command of a narration, may be absent. A reply and an error are read for the fields their rows show, the reply and the kind of ending with the agent's sentences about it, each of which must be there, and the rest of their payload is the session's accounting, which other screens take from the view and the session's own answers, and is not read. A field drawn by its spelling for a person, such as a path that has a spelled copy beside it, is left out and only the spelling is read. A payload missing a field, holding one of another type, or holding a field neither drawn nor named is not read in part: the question is shown as one that cannot be answered here, and a row as one this client cannot read, in its place. A command that is neither confined nor sent with the sentence saying it is not, or that is both, or that the planner asked to run with no sandbox and that comes without the sentence saying so, is not read either, and neither is a trust question whose record is there without its spelling or the other way round. The bridge's own functions write a payload of each kind in a test, and each reads completely.

`verified-by: bravebot_session_presenter::tests::every_kind_of_question_reads_completely`
`verified-by: bravebot_session_presenter::tests::a_missing_or_mistyped_field_leaves_the_question_unanswerable`
`verified-by: bravebot_session_presenter::tests::a_payload_without_any_one_of_its_fields_is_unanswerable`
`verified-by: bravebot_session_presenter::tests::a_field_no_reader_accounts_for_leaves_the_question_unanswerable`
`verified-by: bravebot_session_presenter::tests::a_field_drawn_by_its_spelling_is_left_out`
`verified-by: bravebot_session_presenter::tests::a_command_confined_and_said_not_to_be_or_neither_is_unanswerable`
`verified-by: bravebot_session_presenter::tests::an_unconfined_command_without_its_sentence_is_unanswerable`
`verified-by: bravebot_session_presenter::tests::the_trust_question_reads_with_its_record_and_spelling_together`
`verified-by: bravebot_session_presenter::tests::a_change_reads_only_as_one_of_its_four_kinds`
`verified-by: bravebot_session_presenter::tests::every_kind_of_row_reads_and_a_placeholder_keeps_its_place`
`verified-by: bravebot_session_presenter::tests::a_reply_or_an_error_needs_the_fields_it_shows_and_not_the_accounting`
`verified-by: bravebot_ui_bridge::phone_reads::the_writes_commands_fetches_and_questions_read_on_the_phone`
`verified-by: bravebot_ui_bridge::phone_reads::the_questions_about_content_read_on_the_phone`
`verified-by: bravebot_ui_bridge::phone_reads::the_questions_about_what_runs_read_on_the_phone`
`verified-by: bravebot_ui_bridge::phone_reads::the_questions_about_mcp_servers_read_on_the_phone`
`verified-by: bravebot_ui_bridge::phone_reads::every_row_the_bridge_writes_reads_on_the_phone`
`verified-by: bravebot_ui_bridge::phone_reads::a_delegates_call_reads_on_the_phone_as_the_view_writes_it`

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

Among the characters a screen might take for hidden ones, the phone draws as text the Arabic and Syriac number and verse marks (U+0600 to U+0605, U+06DD, U+070F, U+0890, U+0891, U+08E2), the Kaithi controls (U+110BD, U+110CD), the Egyptian hieroglyph controls (U+13430 to U+1343F) and the blank braille pattern (U+2800), which draw as a glyph or as a blank cell, as the terminal draws them. It marks U+2065, U+FFF0 to U+FFF8 and the whole of U+E0000 to U+E0FFF, which are default-ignorable code points whether or not a character is assigned to them. A mark other than the picture of a C0 control or DEL is written `‹U+XXXX›`, with the letter a tag character stands for after it. Joined into one string for a place that takes no styled runs, such as an accessibility label, a mark is its own characters, with nothing around it. A snippet for one line is cut at 200 characters, each a whole code point, so a snippet holds 200 characters whatever plane they are in. A lone surrogate cannot be in the text a payload reads to, because a line that holds one does not read as JSON.

`verified-by: bravebot_session_presenter::tests::a_line_break_and_a_tab_are_kept_in_lines_and_marked_in_one_line`
`verified-by: bravebot_session_presenter::tests::an_override_in_a_file_name_is_written_out_as_a_mark`
`verified-by: bravebot_session_presenter::tests::hidden_characters_and_controls_are_marked_as_the_terminal_marks_them`
`verified-by: bravebot_session_presenter::tests::every_text_direction_control_is_a_mark_and_none_stays_in_text`
`verified-by: bravebot_session_presenter::tests::letters_and_emoji_are_drawn_and_an_emojis_joiner_and_selector_are_written_out`
`verified-by: bravebot_session_presenter::tests::text_that_spells_a_mark_is_not_one`
`verified-by: bravebot_session_presenter::tests::a_windows_line_ending_is_one_break_and_a_lone_carriage_return_is_marked`
`verified-by: bravebot_session_presenter::tests::a_snippet_for_one_line_has_spaces_for_breaks_and_is_cut`
`verified-by: bravebot_session_presenter::tests::the_phone_marks_what_the_terminal_marks_and_differs_from_the_category_list_only_here`
`verified-by: bravebot_core::invisible::every_control_character_and_nothing_else_has_a_mark`

<a id="PRESENT-5"></a>
### PRESENT-5: the app holds the person's own answers and what is in flight

The app's own state for a session holds what the view does not: whether a send, an answer or a cancel is in flight, the person's own answer to each question by its row, the last problem, and whether the app is in the foreground. One send and one answer go at a time, and a second while one is in flight is not sent. A cancel is never held back by an answer in flight, and one cancel goes at a time. An answer is held against its row before the request goes, because the view may show the question resolved before the request returns. An answer that was refused, or never sent, took no effect and is forgotten, whether or not the view shows the question resolved. One whose outcome is unknown may have taken effect: it is kept once the view shows the question resolved, and forgotten while the question still waits. Declining every one of the agent's questions is a rejection, where there is at least one; declining none records nothing. A cancel that stopped the turn refuses the question it was waiting on, unless the person had answered it, and clears the last problem. What the transcript says of such a question is worked out from what is known of it, so it does not depend on which reply comes back first. An answer still in flight reads as what the person tapped, which the cancel does not overwrite. An answer the host took stands, and declining every one of the agent's questions is a rejection. Where a cancel stopped the turn, an answer the host refused leaves the question rejected, and so does one of unknown outcome when the question still waited as the outcome came back, since it evidently took no effect. An answer of unknown outcome for which the view showed the question resolved stands as what was tapped, unless a cancel may be what resolved it, which is a cancel that stopped the turn, one whose outcome is unknown, or one the answer met and that is still out, and then it reads as neither approved nor rejected. A resolved question of the agent's reads as answered in that case too, since it carries no tapped answer to withhold. A cancel that stopped the turn, or whose outcome is unknown, applies to the question that waited when it was sent and to each question an answer was begun for while it was out, and not to one whose answer began before it was sent. An answer whose call the platform gave up while the view still showed the question waiting has an outcome that never comes back, so its question reads as neither approved nor rejected, whatever a cancel does; one given up after the view showed the question resolved is read as any answer of unknown outcome is. A cancel changes only the answers that met it: a later cancel leaves an earlier question as it was. A question with no answer is rejected where a cancel stopped the turn. One whose cancel the host said found the turn already ended says that nothing was stopped and records nothing, and one that named no turn, of which the host says nothing, counts as one that stopped it. Starting a send or an answer clears the last problem, and one refused says why: the question is no longer waiting, a turn is already running, the host refused it with its code, the client would not send it, or something else went wrong. The host's code and the client's reason are text the host sent, so each is one line with a mark for each character that could hide or reorder it, as the presenter makes it and not the platform.

`verified-by: bravebot_session_presenter::screen_tests::an_answer_is_held_against_its_row_before_the_request_returns`
`verified-by: bravebot_session_presenter::screen_tests::one_answer_at_a_time_and_a_cancel_is_never_held_back`
`verified-by: bravebot_session_presenter::screen_tests::a_refused_answer_is_forgotten_and_one_of_unknown_outcome_only_while_it_waits`
`verified-by: bravebot_session_presenter::screen_tests::a_cancel_refuses_the_waiting_question_unless_it_was_answered`
`verified-by: bravebot_session_presenter::screen_tests::a_question_reads_the_same_whichever_reply_comes_first`
`verified-by: bravebot_session_presenter::screen_tests::a_cancel_leaves_an_answer_in_flight_and_rejects_a_question_with_none`
`verified-by: bravebot_session_presenter::screen_tests::an_earlier_unknown_answer_does_not_keep_a_question_from_a_later_cancel`
`verified-by: bravebot_session_presenter::screen_tests::a_cancel_that_stopped_nothing_leaves_an_unknown_answer_as_it_was`
`verified-by: bravebot_session_presenter::screen_tests::a_cancel_of_unknown_outcome_may_have_resolved_an_unknown_answer`
`verified-by: bravebot_session_presenter::screen_tests::a_later_cancel_leaves_an_earlier_question_as_it_was`
`verified-by: bravebot_session_presenter::screen_tests::a_cancel_meets_a_question_answered_while_it_was_out`
`verified-by: bravebot_session_presenter::screen_tests::a_given_up_answer_is_not_rejected_by_a_cancel`
`verified-by: bravebot_session_presenter::screen_tests::a_refusals_code_and_the_clients_reason_mark_hidden_characters`
`verified-by: bravebot_session_presenter::screen_tests::a_cancel_does_not_meet_an_answer_begun_before_it_was_sent`
`verified-by: bravebot_session_presenter::screen_tests::an_answer_given_up_after_its_question_resolved_reads_as_tapped`
`verified-by: bravebot_session_bindings::tests::an_approval_given_up_after_its_question_resolved_reads_as_approved`
`verified-by: bravebot_session_presenter::screen_tests::a_send_clears_the_last_problem_and_a_refused_one_says_why`

<a id="PRESENT-6"></a>
### PRESENT-6: the composer follows the view

While a turn runs or waits on a question, and the view has not ended, the composer's control is Cancel, which stops the turn and refuses any question it waits on, and the field stays editable so a draft can be written; otherwise the control is Send. Send works only while no turn is active, the field takes text and no send is in flight, and the platform adds that the field holds text. The field takes no text where the view has ended, where the session awaits the answer to its trust question, or where it is closed, and the line above the composer says why: the view's end, the trust question here, the trust question on the computer the host runs on, or the session closed. Otherwise the line says the last problem. A send the host refused, or that was not sent, leaves its text in the field, and the line about it says why until the person changes that text or sends again, since it was about the text that was there. The line about another action's problem, such as a refused answer or a cancel that stopped nothing, is not about the field, so a change to the text leaves it until the next action. An ended view says why it ended and never an earlier problem, and offers no Cancel whatever its last status was.

`verified-by: bravebot_session_presenter::screen_tests::the_composer_offers_send_or_cancel_by_the_view`
`verified-by: bravebot_session_presenter::screen_tests::the_composer_says_why_it_takes_no_message_and_an_ended_view_hides_an_old_problem`
`verified-by: bravebot_session_presenter::screen_tests::a_refused_sends_line_goes_when_the_text_is_edited_and_no_other_problem_does`

<a id="PRESENT-7"></a>
### PRESENT-7: a card offers its answers only where this device may answer, in the foreground

The card above the composer is the trust question's while the view awaits trust and the host sent the question to this connection, and otherwise the card of the question waiting; a trust question left in place once the status has moved on is not shown, and an ended view has no card. A card offers its answers only for a question that reads, of a kind the view lets a client of a view answer and the connection may answer, and they work only while no answer is in flight and the app is in the foreground, so a question is never answered from a phone the person is not looking at. A yes works only once the person has read the card to its end, which the platform measures and reports for the card's request, and a no never waits; reading one card does not count for the next request's, and the agent's questions and the trust question have no such wait. The yes of the agent's questions, which sends the answers, works once some question has an answer, which the card says, and declining needs none. A card that offers no answer says why and what the person can do: a question that does not read, or one the view does not let a client of a view answer, is refused by cancelling the turn; one of a kind this connection may not answer, and one the host keeps for the computer, are answered on another device; and a trust question that does not read leaves no turn to cancel, so its way out is a new session. Each answer goes to the request and the row the card names, which are the view's, and is checked against the card on screen again when it is made. A tap for a request whose card is no longer on screen sends nothing and says the question is no longer waiting. One the card's buttons show held back, from the background, while another answer is in flight, for a kind this connection may not answer, or a yes before the card was read where it must be, sends nothing.

`verified-by: bravebot_session_presenter::screen_tests::a_card_is_answerable_only_in_the_foreground_and_with_no_answer_in_flight`
`verified-by: bravebot_session_presenter::screen_tests::a_card_that_offers_no_answer_says_why_and_what_to_do`
`verified-by: bravebot_session_presenter::screen_tests::the_trust_card_follows_the_status_and_one_that_does_not_read_says_start_a_new_session`
`verified-by: bravebot_session_presenter::screen_tests::a_yes_waits_until_its_card_is_read_to_the_end_and_a_no_never_waits`
`verified-by: bravebot_session_presenter::screen_tests::an_answer_is_checked_against_the_card_when_it_is_made`
`verified-by: bravebot_session_bindings::tests::an_answer_goes_to_the_request_the_card_showed_and_none_works_in_the_background`
`verified-by: bravebot_session_bindings::tests::each_answer_is_checked_against_the_card_when_the_platform_asks_for_it`

<a id="PRESENT-8"></a>
### PRESENT-8: a connection that may answer nothing is offered no control

A connection whose answers are empty, which is a paired device's with a `read` grant, is offered no control at all: no send, cancel, close, suggestion, answer or new session. A card that would tell the person to cancel the turn says instead that the question is answered on another device, and the line above the composer says the connection watches only.

`verified-by: bravebot_session_presenter::screen_tests::a_connection_that_may_answer_nothing_is_offered_no_control`

<a id="PRESENT-9"></a>
### PRESENT-9: each row is a display model that keeps what it was released under

Each row of the transcript is a display model by its stable id. Released content keeps its label, with both axes, its origin and its reach, in fields of their own that content cannot write into, and its preview is drawn line by line with the count of lines. A question's row is a summary and never answers: it waits while unresolved, and once resolved says the answer this device recorded, the agent's questions as answered and anything else as resolved where none was recorded. A call is done or failed once it finishes; a call that started runs only while a turn runs and it is in the last row's turn, and otherwise it never finished, so nothing reads as running once the view has ended. The calls made are the rows of a tool's start or finish whose payload reads, in order. A session with no row and none left out is empty, and only an empty idle session with nothing being sent offers suggestions. An empty session that has not ended and does not await its trust answer is fresh, so a new session asked for on it only goes back to it; the count of rows the view left out is said above the first row kept. The title is the session's first prompt on one line, from the sessions list where it has one and otherwise from the first prompt row, which the app keeps once it has seen it, so the view no longer keeping that row neither renames the session to a later prompt nor loses its title. A session's row in the sessions list is worked out again, and the drawer told, only when a fact it shows of the session changes: its status, the request waiting, whether the view ended and whether it holds a prompt. Asking the host for the list again is the platform's to do.

`verified-by: bravebot_session_presenter::screen_tests::released_content_keeps_its_label_origin_and_reach`
`verified-by: bravebot_session_bindings::tests::the_title_stays_the_first_prompt_after_the_view_drops_its_row`
`verified-by: bravebot_session_bindings::tests::a_drawer_row_keeps_the_first_prompt_after_the_view_drops_its_row`
`verified-by: bravebot_session_presenter::screen_tests::a_question_row_says_the_answer_this_device_recorded`
`verified-by: bravebot_session_presenter::screen_tests::a_call_runs_only_while_its_turn_runs_and_otherwise_never_finished`
`verified-by: bravebot_session_presenter::screen_tests::the_calls_made_are_the_tool_rows_that_read_in_order`
`verified-by: bravebot_session_presenter::screen_tests::only_an_empty_idle_session_offers_suggestions`
`verified-by: bravebot_session_presenter::screen_tests::a_session_with_every_row_left_out_is_not_fresh`
`verified-by: bravebot_session_presenter::screen_tests::the_title_is_the_first_prompt_on_one_line`
`verified-by: bravebot_session_presenter::screen_tests::a_sessions_row_changes_only_when_what_it_shows_changes`

<a id="PRESENT-10"></a>
### PRESENT-10: the rows reach the platform as changes

The transcript reaches the platform as changes to the rows it holds, applied in order: a row the view no longer keeps is removed, a row that changed is replaced in place, and a new row is inserted, and a row that did not change is not sent. The person's answer is part of a row's model, so a changed answer reaches the platform as a replacement of the row already drawn. Applying the changes to the rows the platform held gives the rows the screen shows.

`verified-by: bravebot_session_presenter::screen_tests::the_rows_reach_the_platform_as_insertions_replacements_and_removals`
`verified-by: bravebot_session_presenter::screen_tests::a_changed_answer_is_sent_as_a_replacement_of_its_row`

<a id="PRESENT-11"></a>
### PRESENT-11: the sessions list and the connection say where they stand

The sessions list says whether it is still asking, the target keeps no list, the list is empty, it could not be had, or it shows the sessions last listed because a refresh failed. Each session's row says its state, marks a session waiting for an answer and the session on screen, and shows the start of its first prompt on one line. The workspaces are offered for a new session only where there is more than one. The connection screen offers to try again where the link waits or the host refused this phone, to pair where the phone is not paired or the host refused it, and to discard the sends kept with no answer only where the host may have restarted or revoked this phone, so the phone will never learn their outcome, and some are kept. A host that holds no phone and has no pairing open accepts nothing, so it ends every connection before the handshake and the phone never sees its key: a host restarted with a new key, and one that no longer holds this phone, look the same as one that is off. Where the platform says the last attempt ended so, a link that waits or is trying again offers to pair again, which asks before it replaces the pairing, and to discard the sends kept, as it does once the host is known to differ. A host whose handshake completes is told apart by the link itself: another key is `NotThePairedHost`. Nothing the phone holds is replaced or discarded by either; the person asks for each.

`verified-by: bravebot_session_presenter::screen_tests::the_list_says_why_it_shows_what_it_shows`
`verified-by: bravebot_session_presenter::screen_tests::a_session_row_says_its_state_and_marks_a_waiting_question`
`verified-by: bravebot_session_presenter::screen_tests::the_connection_screen_offers_what_the_link_allows`
`verified-by: bravebot_session_presenter::screen_tests::a_host_that_ends_the_connection_before_the_handshake_is_offered_pair_and_discard`

<a id="PRESENT-12"></a>
### PRESENT-12: a card draws every field a person decides on, by its spelling for a person

A phone has a card for a write, a command, a fetch and the agent's questions, and for the trust question; a question of any other kind offers no answer on the phone, even where the view and the connection would let it be answered, and is refused by cancelling the turn. A card draws a path, a directory or the file a step runs by the spelling the bridge sent for a person, and every word from the agent or from outside as segments, with each character that could hide, reorder or forge what is shown marked. A write's card draws its file, its effect, its counts and whether they are exact, its diff line by line with the count of lines left out, the credentials found, what it does to the line endings, whether the file was written after the checkout, the isolated reader's remark with its label, and whether its text came from outside. A command's card draws its line, its plan only where that reads otherwise than the line, each step, its directory, what it writes, what it reads on its input, whether it hands the person's private data to a program, whether it carries a value the person registered as private, what it asks to be lent, what it reaches that nothing holds, and what confines it or the sentence saying nothing does; a yes covers that run alone, so the phone draws no standing answer. A fetch's card draws the host a yes agrees to talk to apart from the address as sent, the address a redirect led from, whether it may keep the host for the session, and whether the address carries a value the person registered as private. The agent's questions keep their choices by the index an answer names, and the trust card says where a yes is kept, or that it is not.

`verified-by: bravebot_session_presenter::screen_tests::a_write_card_draws_the_spelled_path_and_marks_hidden_characters`
`verified-by: bravebot_session_presenter::screen_tests::a_command_card_draws_the_spelled_paths_and_what_confines_it`
`verified-by: bravebot_session_presenter::screen_tests::a_fetch_card_draws_the_host_apart_from_the_address`
`verified-by: bravebot_session_presenter::screen_tests::a_question_card_keeps_its_choices_and_marks_their_words`
`verified-by: bravebot_session_presenter::screen_tests::the_trust_card_says_where_a_yes_is_kept`
`verified-by: bravebot_session_presenter::screen_tests::a_kind_with_no_card_on_the_phone_offers_no_answer`

<a id="PRESENT-13"></a>
### PRESENT-13: the screen states the apps' screenshot tests draw are the presenter's

The presenter makes the chat screen in each state its card and its composer can be in, from views made up for the purpose that hold synthetic text and reach no host, each under a name of its own. Together they hold every kind of card, every reason a card offers no answer, a card whose answers are offered and held back, a card read to its end and one not, the agent's questions with a choice taken and with text typed, every control of the composer and every note above it, so a screenshot test of either app that draws each of them draws every state.

`verified-by: bravebot_session_presenter::screen_tests::the_fixtures_hold_every_state_of_the_card_and_the_composer`

<a id="PRESENT-14"></a>
### PRESENT-14: what a question card shows is what is sent

The app's own state holds the person's answer so far to each of the agent's questions of the request waiting, by the question's place in the series and not its key, so two questions with the same key keep their own answers. Taking a choice drops the question's typed text, and typing text that is not blank drops its choices, so the card never shows one answer and sends another. A question of one choice holds the last choice taken; one of several takes and drops each in turn. A choice the question does not offer, a question the card does not have and a request that is not the one waiting change nothing, and a new request starts with no answer. The answers sent are built from what the card shows, one for each question in its place: the typed text trimmed, the choices taken, or `null` for one not answered. Nothing is sent while no question has an answer, and declining sends `null` for every question.

`verified-by: bravebot_session_presenter::screen_tests::what_a_question_card_shows_is_what_is_sent`
`verified-by: bravebot_session_presenter::screen_tests::a_question_card_takes_only_its_own_choices_and_a_new_request_starts_fresh`
`verified-by: bravebot_session_bindings::tests::the_answers_sent_are_the_ones_the_card_shows`

<a id="PRESENT-15"></a>
### PRESENT-15: the drawer shows the newest list and puts the newest pick on screen

Each request for the list of sessions, and each pick of a session to open or a new one to make, is numbered when it is made, so their answers may finish in any order. A list answer older than the one shown is not shown, and a request newer than it that failed marks it as the sessions last listed, until a newer answer is shown; a request that fails with no list yet says the list could not be had. Only the newest pick puts a session on screen: one opened or made for an earlier pick that arrives late is not shown, and it stays open on the host, where the list still holds it, since the phone closes a session only when the person asks, and the drawer follows it as its live view says. Picking the session on screen opens nothing and keeps it on screen over a pick still opening, and a new session asked for on one that is fresh, with nothing in it and in the same workspace, only closes the drawer. A session that cannot be opened or made leaves the session on screen, and the drawer says so until it is opened again or another pick is made. A view that ended for another reason, such as a lost connection or a missed update, leaves the session as the host lists it, which still holds it open. A session the phone holds, the one on screen and each the drawer opens, is listed as its live view says, its status, whether a question waits in it, whether its view has ended by the person closing it and its first prompt, and the drawer is told again when one of those changes.

`verified-by: bravebot_session_presenter::screen_tests::a_list_answer_older_than_the_one_shown_is_not_shown_and_a_newer_failure_marks_it_stale`
`verified-by: bravebot_session_presenter::screen_tests::only_the_newest_pick_goes_on_screen_and_a_late_one_is_dropped`
`verified-by: bravebot_session_presenter::screen_tests::a_failed_open_is_said_until_the_drawer_opens_and_a_fresh_session_is_not_made_twice`
`verified-by: bravebot_session_presenter::screen_tests::a_held_session_is_listed_as_its_view_says`
`verified-by: bravebot_session_presenter::screen_tests::an_ended_session_is_not_listed_as_waiting_for_an_answer`
`verified-by: bravebot_session_bindings::tests::the_drawer_lists_opens_and_says_what_failed`

<a id="PRESENT-16"></a>
### PRESENT-16: each state names the message that says it

Every state a screen gives, and every word the chat screen and its cards draw beside one (a card's labels and buttons, a row's summary, the line above the composer, what a session or the link to the host is doing, what the pairing screen says beside the address, the key hash and the code it draws; the words listed in Known costs are the exception), is named by the id of a message in the catalogs, and by a name of the same words in camel case that the bindings join to the catalogs' own, and the values for that message's holes, and is never a word of the presenter's. A hole for words that come from the agent or from outside takes segments, so the app draws their marks; a hole for a number takes the digits, and where the message counts, the language's plural rules form the words around it. The functions that name a message choose by a match over the state with no catch-all arm, so a state added without a message does not compile. Each message the presenter names is in the reference with exactly those holes, each catalog the phone ships in says every message and reads those holes and no others, and the reference holds no message for the phone that nothing names. A state is said by the message of its own name, so two states share a message only where they say the same thing to a person. The prompts an empty session offers are messages of their own, given as a list in the order they are shown.

**Why.** An app that chose its own words would write the same rules twice, and the two would drift apart in the one place a person reads them. An id is a name and not a word, so the presenter stays free of language, and a state with no message is found by a build and not on a phone. The bindings say each message in the language of the platform ([BIND-9](session-bindings.md#BIND-9)).

`verified-by: bravebot_session_presenter::messages::every_message_a_state_gives_is_one_the_catalogs_are_held_to`
`verified-by: bravebot_session_presenter::messages::every_message_in_the_list_is_said_by_something`
`verified-by: bravebot_session_presenter::messages::each_message_has_the_name_its_id_gives`
`verified-by: bravebot_session_presenter::messages::each_line_above_the_composer_is_said_by_its_own_message`
`verified-by: bravebot_session_presenter::messages::each_reason_a_card_offers_no_answer_and_each_kind_is_said_by_its_own_message`
`verified-by: bravebot_session_presenter::messages::each_state_of_a_row_is_said_by_its_own_message`
`verified-by: bravebot_session_presenter::messages::each_state_of_the_sessions_list_and_the_link_is_said_by_its_own_message`
`verified-by: bravebot_session_presenter::messages::each_label_is_said_by_its_own_message`
`verified-by: bravebot_session_presenter::messages::the_prompts_an_empty_session_offers_are_said_in_the_order_they_are_shown`
`verified-by: bravebot_session_presenter::messages::the_functions_fill_the_holes_in_the_order_the_message_reads_them`
`verified-by: bravebot_i18n::phone::every_message_the_presenter_names_is_in_the_reference_with_its_holes`
`verified-by: bravebot_i18n::phone::the_reference_holds_no_phone_message_nothing_names`
`verified-by: bravebot_i18n::phone::every_catalog_the_phone_ships_in_says_every_message`
`verified-by: bravebot_i18n::phone::every_catalog_the_phone_ships_in_reads_the_holes_the_presenter_fills`

<a id="PRESENT-17"></a>
### PRESENT-17: the pairing screen's rules are the presenter's

From what the platform knows (whether something is typed and reads as an invitation, where a pairing is, whether the phone has a secure lock screen, and whether it holds a pairing) the presenter gives the screen: the one line it says and its tone, whether the host the invitation names is shown, whether Pair is pressable, whether it waits for the code and the code, the question before a pairing is replaced, and whether the link to the held host is shown. A phone with no secure lock screen is told so, cannot pair and shows no link whether or not it holds a pairing. Text that does not read as an invitation is said so and cannot be paired. A pairing under way, or a question waiting, cannot be started again. A tap on Pair with no secure lock screen or an unreadable invitation ends at once; where the phone holds a pairing it asks first, since a new pairing replaces the old one and drops the sends kept for its host ([CLIENT-13](session-client.md#CLIENT-13)), and nothing is paired until the person says yes; their yes pairs, and on their no the platform drops the question and the pairing stays as it was. Each way a pairing ends is its own message, in a tone that says whether it worked: a computer that refused, reset or closed the connection before the handshake ("did not accept the connection", with the steps to take on the computer) is told apart from one the phone found no route to (the network steps), and from a local network permission the phone was denied. A phone that holds a pairing and finds its computer ended the connection before the handshake is told in words of their own, which add the causes it cannot see (a computer restarted with a new key, or one that no longer holds this phone) and say to type pair on the computer and pair again. The screen offers to open the phone's settings for the line that says there is no secure lock screen and the line that says the local network was denied, and for no other line.

**Why.** The platform draws and does the pairing, and its permission and its field are its own. If each app wrote which line wins, when Pair is pressable and when a held pairing is replaced, the two apps would differ in the one place a person is asked to give up a pairing.

`verified-by: bravebot_session_presenter::pairing::an_empty_field_shows_no_host_and_offers_nothing`
`verified-by: bravebot_session_presenter::pairing::a_readable_invitation_shows_the_host_and_offers_pair`
`verified-by: bravebot_session_presenter::pairing::text_that_is_not_an_invitation_is_said_and_cannot_be_paired`
`verified-by: bravebot_session_presenter::pairing::no_secure_lock_stops_pairing_and_hides_a_kept_link`
`verified-by: bravebot_session_presenter::pairing::a_pairing_under_way_shows_its_code_and_cannot_be_started_again`
`verified-by: bravebot_session_presenter::pairing::each_ending_is_its_own_words_in_the_tone_that_says_whether_it_worked`
`verified-by: bravebot_session_presenter::pairing::a_pairing_the_phone_holds_shows_its_link`
`verified-by: bravebot_session_presenter::pairing::the_settings_are_offered_for_the_lines_they_put_right_and_no_other`
`verified-by: bravebot_session_presenter::pairing::a_tap_replaces_a_pairing_only_after_the_person_agrees`
`verified-by: bravebot_session_presenter::pairing::a_yes_with_no_question_waiting_starts_nothing`
`verified-by: bravebot_session_presenter::pairing::a_tap_with_no_secure_lock_or_no_invitation_ends_at_once`
`verified-by: bravebot_session_presenter::pairing::a_tap_while_pairing_starts_nothing`

<a id="PRESENT-18"></a>
### PRESENT-18: a session the host stopped this phone for is told at once, offers nothing to act on, and says what to do

When the host stops the phone for a session ([HOST-15](local-host.md#HOST-15)), the client keeps what went past in the view ([CLIENT-20](session-client.md#CLIENT-20)) and the chat screen says so as soon as it is told: the head says the computer stopped the phone, what went past what the person approved for it, and the one thing to do, which is to type `approve NAME SESSION` on the computer, with the session's id and NAME the phone's name there. Each name the host gives a field of the scope is read into a plain phrase of its own, once each and in the order named, and a name the phone does not know, or none, reads as something the computer did not approve for this phone. While the phone is stopped the composer takes no text and has no Send, and the line above it says why; there is no Cancel, Close or suggestion, the working line is not shown, and no card is offered, so a tap on one that was on screen sends nothing, and the line above the composer goes on saying the phone is stopped. A view that has ended shows no stop. A line about an earlier action goes when the stop begins and again when it ends, so a refusal said before or during the stop is not said once the person approves. When the host sends the session's view again after the person approves, the stop and these changes end together. A session this phone is stopped in says Stopped on its row in the sessions list in place of its state, since the state its last view gave is no longer true, and a question left in that view is not marked as waiting. The row reads so from the live view of a session the phone holds, and from a join the host refused as one the phone is stopped for, until it joins that session; a session that was closed still says Closed. A session the phone neither holds nor was refused is not marked, since the host's list does not say, and a row marked from a refused join stays Stopped after the person approves the phone, until the phone joins the session. The screenshot fixtures hold the stopped head, with one thing and with many, and the composer's notes for a stop and for each refusal below. A refusal for going past the ceiling is told in words of its own and not as the host's code or a general failure: a request in a session says the phone is stopped there and what to type, a join refused for a grant for one turn says that the grant keeps the phone out until the session closes and that approving it on the computer does not change that, and a session the host will not start says it would go past what was approved for the phone. The grant's reason is not read for a session not yet opened: given there it is the host's code.

**Why.** The host stops a phone without a word on the phone's side and only the person at the computer can lift it. A screen that says nothing leaves the person sending text that is refused and joining a session that fails with no reason, and neither says what would help. The rules are the presenter's so each app says the same thing, and the words are in the catalogs.

`verified-by: bravebot_session_presenter::screen_tests::a_stopped_session_says_so_and_offers_nothing_to_act_on`
`verified-by: bravebot_session_presenter::screen_tests::what_went_past_is_read_once_each_and_a_name_not_known_says_so`
`verified-by: bravebot_session_presenter::screen_tests::every_name_the_host_gives_a_field_is_read_as_its_own`
`verified-by: bravebot_session_presenter::screen_tests::an_ended_view_shows_no_stop`
`verified-by: bravebot_session_presenter::screen_tests::the_fixtures_draw_the_stopped_head_with_one_thing_and_with_many`
`verified-by: bravebot_session_presenter::screen_tests::a_problem_does_not_outlive_the_stop_it_was_said_before_or_during`
`verified-by: bravebot_session_presenter::screen_tests::the_list_marks_the_session_the_phone_is_stopped_in`
`verified-by: bravebot_session_presenter::screen_tests::a_join_refused_as_stopped_marks_the_row_until_it_is_joined`
`verified-by: bravebot_session_presenter::messages::each_thing_a_stopped_session_says_has_its_own_message`
`verified-by: bravebot_session_bindings::tests::a_stopped_phone_is_told_so_and_is_freed_by_the_view_sent_again`
`verified-by: bravebot_session_bindings::tests::a_send_refused_as_past_the_ceiling_says_the_phone_is_stopped`
`verified-by: bravebot_session_bindings::tests::a_refusal_past_the_ceiling_reads_by_what_it_was_about`
`verified-by: bravebot_session_bindings::tests::the_list_and_a_refused_join_say_the_phone_is_stopped`

## Known costs

- **Some words are still the apps' own.** The words that say a prompt was addressed to a definition, what a message between sessions keeps, the name of the client that acted last, and the connection screen's offers (try again, discard) have no message yet. The presenter gives a flag or a name for each, so an app writes the words and writes them again for each language. The implementation plan lists them as not done.
- **The shapes are stated twice.** The bridge writes each payload with its own functions and the presenter reads it with structs of its own, so the phone links no part of the bridge. A test reads every payload the bridge's functions write. The startup trust question, the end of a turn and a narration are written inside the bridge's dispatch and its turn rather than by those functions, so the test does not build them, and the presenter's own tests read them from payloads written by hand. A field renamed in one of those is found by the presenter's tests only once their payloads are changed to match.
- **A newer host can leave a card unanswerable.** A field a newer bridge adds makes its payload unreadable to an older phone until the phone reads it, so the card is offered no answer there. That is the rule above: a card is never offered without something the person decides on.
- **The bidirectional isolates are the apps'.** A run of right-to-left letters can reorder the text drawn around it, such as a card's own words or the mark beside it, so each app draws each run of content between a first-strong isolate and its pop where it draws it. The presenter leaves that to the apps because an isolate is part of how a platform lays out its text, and no bidirectional control is left inside a run for it to meet, because the presenter marks them.
