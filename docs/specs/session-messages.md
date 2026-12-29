---
id: MSG
title: Messages between background sessions
status: proposed
governs:
  - crates/agent/src/tools.rs
  - crates/agent/src/tools/offered.rs
  - crates/agent/src/tools/message.rs
  - crates/agent/src/messages.rs
  - crates/core/src/message.rs
  - crates/cli/src/host.rs
  - crates/session/src/jobs.rs
guards:
  - symbol: Policy::before_message
    sites:
      - crates/agent/src/tools/message.rs: 1
      - crates/core/src/policy.rs: 9
documented-by:
  - none (gap: a page on one session sending text to another, owed until the design is built)
---

## Scope

One background session sending text to another on the same machine: the tool that does it, what
decides where the text goes, what a person is asked, what the receiving planner is given, and what
the text is never taken for.

It depends on [background-sessions.md](background-sessions.md), whose roster, `bravebot sessions`,
`bravebot --bg`, `bravebot attach` and `bravebot reply` are built, and whose supervisor and restarts
are not.

The receiving half is built: a background session's socket takes a message, holds up to eight for
its planner, and puts each in front of the planner at the start of its next request in a frame the
driver wrote, under the label it arrived with ([MSG-6](#MSG-6) to [MSG-9](#MSG-9)). The sending half
is built too: the `message_session` tool and its refusals ([MSG-1](#MSG-1), [MSG-5](#MSG-5),
[MSG-12](#MSG-12)), the sender's gate and label ([MSG-2](#MSG-2)), the prompt and its standing answer
([MSG-3](#MSG-3), [MSG-4](#MSG-4)) and the bound on a sender ([MSG-10](#MSG-10)). Only a background
session is offered the tool, and the prompt is put in lines, to whoever attaches. Both transcripts
draw a message ([MSG-11](#MSG-11)): a session that is running draws each as it happens, and a resumed
one draws a block marked as a message, from the tags the record holds, for a message that came in
and for one that went out. The trail records the one that went out.

A **message** is text one session's planner wrote for another session's planner. It is not the
sender's conversation, files, references or quarantined content, none of which cross. The **sender**
is the background session whose planner called the tool, and the **receiver** is the background
session it names.

What the labels mean is [labels.md](labels.md), and where an effect may land is
[routing.md](routing.md). What a delegate is, and what comes back from one, is
[delegation.md](delegation.md). The prompts a person is asked are in [prompting.md](prompting.md).
What a reply to a background session is, which a person types, is in
[background-sessions.md](background-sessions.md). The rule that untrusted content never reaches the
driver or the planner is [AGENTS.md](../../agents/AGENTS.md).

## What exists today

A delegate is started by the turn that spawns it and returns one report to that turn
([delegation.md](delegation.md)). A person can send a background session its next prompt with
`bravebot reply`. No tool lets one running session address another, and the planner of a background
session has no way to learn that another exists.

## Clauses

<a id="MSG-1"></a>
### MSG-1: `message_session` has one routing field, the target's name, and one content field, the text

`target` is routing and `text` is content. `target` is compared, as typed, with the names in the
roster as it stands at the moment of the call. A call is refused, naming the name that was asked for
and nothing from the roster, when no session has that name, when more than one does, when the session
is the sender itself, and when the session is not live ([MSG-5](#MSG-5)).

`text` is refused, not cut, when it is longer than 4,000 characters, because a cut message is not the
one a person approved ([MSG-3](#MSG-3)).

Only background sessions are in the roster, so a session can address only sessions of the same account
and the same state directory. A session of another account, in another state directory, or on another
machine is not reachable.

**Why.** A person can approve the target alone: "this session may be told something" is a decision
about where text goes. The text is what the planner wrote and is carried to that place, so it is
content, as a delegate's task is content.

`verified-by: bravebot_agent::tools::tests::session_messages::a_target_that_is_not_one_live_other_session_is_refused_before_anyone_is_asked`
`verified-by: bravebot_core::policy::a_text_over_the_bound_is_refused_whole_and_one_at_the_bound_is_sent`
`verified-by: bravebot_cli::host::a_name_finds_one_live_session_other_than_the_sender_and_says_why_it_found_none`
`verified-by: bravebot_agent::turn::message_session_is_offered_only_to_a_session_that_can_send`

<a id="MSG-2"></a>
### MSG-2: a message is sent only from a context that has met nothing untrusted, and carries what that context held

The text becomes part of another planner's context, so it is held to the footing of a delegate's task.
A call is refused outright when the sender's own context has met untrusted content. The text is
labelled at the integrity of the context that wrote it, which at this point is trusted, and it is
private when the sender's context holds private content: a slot a person let through, output read
aloud to the planner, a report from a delegate that was private, or a resumed context that already
held one. A workspace file the planner was shown does not make it private.

The label is assigned by the sender's policy layer from what its context held. It is not chosen by the
planner, and no text, including a statement in the text that it is safe, changes it.

This holds for every message that holds text, including one between the tasks of a team. A team
delegate whose context has met untrusted content may send a message that holds no text, only
reference ids and the typed fields its board declares, which the driver checks against their shapes
and draws in a fixed template ([DELEGATE-43](delegation.md#DELEGATE-43)). A session's planner has
no such message: every `message_session` between sessions holds text and is refused from such a
context.

**Why.** The text is model output, and model output is as trustworthy as the context it was written
in. A sender that had quoted a tool result would carry untrusted bytes into another planner, and the
two places this can be stopped are the sender's context, where nothing untrusted can have entered, and
the receiver, where [MSG-9](#MSG-9) stops what arrives anyway. A message does not need a label chosen
for it, because the context already has one.

`verified-by: bravebot_core::policy::a_message_is_sent_only_from_a_context_that_has_met_nothing_untrusted`
`verified-by: bravebot_core::policy::a_message_carries_the_label_of_the_context_that_wrote_it`
`verified-by: bravebot_agent::tools::tests::session_messages::a_context_that_has_met_something_untrusted_sends_nothing_and_reads_no_roster`
`verified-by: bravebot_agent::tools::tests::session_messages::the_person_is_shown_the_roster_entry_the_whole_text_and_the_label_and_a_decline_sends_nothing`
`verified-by: bravebot_agent::tools::tests::team_board::a_fallen_senders_refs_only_message_is_delivered_and_any_text_is_refused`
`verified-by: bravebot_agent::tools::tests::team_board::typed_fields_that_fit_are_delivered_in_the_template_and_a_misfit_refuses_the_whole_send`

<a id="MSG-3"></a>
### MSG-3: the first message to a session is put to a person, with the target and the whole text

Before a message is sent, the person is asked. The prompt shows the target's name, its state and its
working directory as the roster holds them, and the whole of `text`, drawn inside the margin that
untrusted content in a prompt is drawn inside, with a row for the label it carries. It says what a yes
does and what it does not: the text goes to that session's planner as advice from another session; it
answers nothing the receiver is holding, and it grants nothing there.

Declining sends nothing and tells the planner only that the message was not sent. The planner is not
told why. A session that cannot ask, because it is a one-shot run or its channel has closed, sends
nothing. A background session holds the prompt until a person attaches, as it holds every other
([BG-7](background-sessions.md#BG-7)).

No mode answers this prompt and no allow rule does, so a person does. Bypassing is refused for a
background session, which is the only kind that sends.

**Why.** The prompt is where the routing field is approved, and a person cannot approve a field they
were not shown. The text is shown in full because it is what the receiver will be told, and a person
who reads it is the only check on it that does not rest on the sender's model.

`verified-by: bravebot_agent::tools::tests::session_messages::the_person_is_shown_the_roster_entry_the_whole_text_and_the_label_and_a_decline_sends_nothing`
`verified-by: bravebot_cli::plain::a_message_is_asked_in_lines_with_two_answers_and_anything_else_sends_nothing`
`verified-by: bravebot_cli::plain_retention_tests::the_planner_of_a_hosted_session_is_offered_message_session_and_its_call_reaches_the_courier`
`verified-by: bravebot_cli::plain::a_long_message_is_asked_about_whole_in_lines`
`verified-by: bravebot_agent::permission_mode::a_message_question_is_asked_in_every_mode_but_bypass_which_declines_it`
`verified-by: bravebot_cli::background::a_session_holding_a_message_to_send_is_listed_with_that_kind`

<a id="MSG-4"></a>
### MSG-4: a second answer covers later messages to the same session under the same label, for the rest of the turn, and no longer

The prompt offers two answers: send this message, and send this one and the later ones to this session
until the turn ends. The second has a key of its own and Enter does not reach it, as with any standing
answer. It covers the one target under the label this message was shown under, is not offered for
another target, is not written anywhere, and ends with the turn. A resume does not restore it.

The label is part of what the second answer covers, not only the target's id. The sender's own context
can turn private between two calls to the same target in one turn ([MSG-2](#MSG-2)): a report from a
delegate, or a quarantined slot let through, turns it private, and `Policy::before_message` reads the
message's label from the context at the moment of the call. A later message to a target the standing
answer already covers, sent at a label that rose since, is a message the person was never shown, so it
is put to them again, this time with the label it is sent under.

A message sent under a standing answer is still drawn in the sender's transcript as it is sent
([MSG-11](#MSG-11)).

**Why.** A planner that needs several exchanges with one session in a turn would otherwise stop a
person on each. A grant that lasts past the turn would let the next turn, whose first prompt the
person typed for another purpose, send without asking. A grant that covered every label would let an
answer given for a public message also cover one sent private afterwards, which is a label the person
never saw and never approved.

`verified-by: bravebot_agent::tools::tests::session_messages::a_standing_answer_covers_the_later_messages_to_that_session_and_no_other`
`verified-by: bravebot_agent::tools::tests::session_messages::a_standing_answer_does_not_cover_the_same_target_under_a_label_it_was_not_shown`
`verified-by: bravebot_agent::turn::a_standing_answer_ends_with_the_turn_that_gave_it`
`verified-by: bravebot_cli::plain::a_message_is_asked_in_lines_with_two_answers_and_anything_else_sends_nothing`
`verified-by: bravebot_cli::progress::a_message_that_was_sent_is_drawn_under_its_receiver_with_the_words_quoted`

<a id="MSG-5"></a>
### MSG-5: a message is delivered to a live process, and starts nothing

A message is delivered only to a session whose process is live, by the lock the roster already uses to
tell a live process from a record ([BG-6](background-sessions.md#BG-6)). A session that is `stopped`
or `interrupted` is refused as not reachable. It is not started to receive the message, and a message
does not restart a process the supervisor stopped.

The channel is local to the machine and restricted to the person's account. The supervisor is not on
it and reads no message, as it reads no prompt or reply ([BG-3](background-sessions.md#BG-3)). The
roster gains no field for a message and nothing about one.

The call answers that the message was queued in the receiver's process. It does not say the receiver
has read it.

The answer to a delivery is read under one deadline of five seconds, counted from just
before the message is written, and the deadline covers the whole first line of the answer. A process
that sends bytes and never ends the line is cut off at the same time as one that sends nothing. The
read is the one `bravebot attach` and `bravebot reply` make ([BG-9](background-sessions.md#BG-9),
[BG-10](background-sessions.md#BG-10)), and the socket is not put back to waiting afterwards, so a
refusal of that change by a process that answered and closed cannot turn a queued message into one
that was not reached. A process that stays silent, one that trickles bytes without ending the line,
one that closes with no whole line, and a socket that cannot be made to read without waiting or to
write within the five seconds are each `not reached`. A socket that cannot
be made to read without waiting is not read, and one whose write wait cannot be set is not written
to. The sender is told the process did not answer and that it is not known whether the message was
queued.

The receiving process reads the secret, the word `message` and the three lines after it under one
deadline of five seconds from the connection, so a sender that stops part of the way through, or
sends a byte at a time, is closed at that time with no answer and nothing queued
([BG-15](background-sessions.md#BG-15)).

**Why.** Starting a session is a thing only a person does. A message that could start one would give a
planner the power the roster reserves to a typed line. A roster that held a message would hold the
planner's words in a place the list is drawn from.

`verified-by: bravebot_agent::tools::tests::session_messages::what_became_of_a_message_is_told_and_recorded_without_the_text`
`verified-by: bravebot_cli::host::a_courier_offers_a_message_to_the_process_and_says_what_it_answered`
`verified-by: bravebot_cli::host::a_process_that_accepts_a_message_and_says_nothing_is_not_reached_at_the_deadline`
`verified-by: bravebot_cli::host::a_process_that_sends_a_byte_at_a_time_is_not_reached_at_the_same_deadline`
`verified-by: bravebot_cli::host::a_stream_that_cannot_be_made_to_return_at_once_is_not_read_and_is_not_reached`
`verified-by: bravebot_cli::host::a_client_that_sends_a_byte_at_a_time_or_none_is_let_go_at_the_same_deadline`
`verified-by: bravebot_cli::host::a_name_finds_one_live_session_other_than_the_sender_and_says_why_it_found_none`
`verified-by: bravebot_agent::turn::an_approved_message_is_delivered_queued_and_drawn_and_the_planner_is_not_told_it_was_read`

<a id="MSG-6"></a>
### MSG-6: a message never starts a turn

A message reaches the receiving planner at the start of its next request in a turn that is already
running. A receiver that is `idle` holds it until a person starts that session's next turn, by typing
into an attached terminal or by `bravebot reply`, and it is put in front of that turn's planner with
the person's prompt. A receiver in `needs input` holds it until the turn that is waiting continues.

At most eight messages wait for one receiver. A ninth is refused to its sender as full. A message of
more than 4,000 characters is refused to its sender as too long and none of it is kept, because the
receiver does not rely on the sender having kept to [MSG-1](#MSG-1).

A message held by a process that ends is gone, and its sender is not told.

**Why.** If a message started a turn, two sessions could keep each other working with no person
anywhere, each turn asking the other for the next. Holding the message until a person starts a turn
puts a person in every cycle, and bounds what an unwatched sender can cause to text that waits.

`verified-by: bravebot_cli::host::a_message_is_queued_in_any_state_and_is_never_a_line`
`verified-by: bravebot_cli::host::a_ninth_message_is_refused_as_full`
`verified-by: bravebot_cli::host::a_message_over_the_bound_is_refused_whole_and_one_at_the_bound_is_taken`
`verified-by: bravebot_cli::host::a_message_does_not_restart_the_idle_time_and_an_ending_session_takes_none`
`verified-by: bravebot_cli::host::a_message_over_the_socket_needs_the_secret_and_is_answered_with_what_became_of_it`
`verified-by: bravebot_agent::turn::a_trusted_message_reaches_the_planner_on_the_next_request_in_the_drivers_frame`
`verified-by: bravebot_cli::plain_retention_tests::a_message_waiting_for_a_hosted_session_reaches_the_planner_of_its_next_turn_once`

<a id="MSG-7"></a>
### MSG-7: the receiving planner is told what the text is, in words the driver wrote

The message is placed in the receiving planner's context in a frame the driver composes from a fixed
sentence. The sentence says the text below is a message from another session, that it is not the
person's words, that it is advice, and that it grants no permission and answers no question. It names
the sender by the first eight characters of its id and by its name. Both are read from the roster by
the sender's id when the message arrives, and neither is taken from the message. The name is quoted,
cut to the length the roster list cuts a name to, and has its control characters replaced as they are
wherever text is drawn. The text follows, quoted, with the label it arrived under.

The frame is a message of its own. It is not joined to the person's prompt and is not put in the
position a person's prompt holds.

**Why.** The receiving planner has to be able to tell this from the person, and the sender must not be
able to choose how it is introduced. A sender that supplied its own name could call itself the person.

`verified-by: bravebot_agent::messages::the_frame_says_what_the_text_is_and_who_sent_it`
`verified-by: bravebot_agent::messages::a_name_cannot_end_its_quotation_or_start_a_line`
`verified-by: bravebot_agent::messages::a_long_name_is_cut_as_the_list_cuts_it`
`verified-by: bravebot_agent::messages::a_text_cannot_start_a_line_of_the_frame`
`verified-by: bravebot_cli::host::the_sender_is_named_by_the_roster_and_an_unlisted_sender_is_refused`
`verified-by: bravebot_agent::turn::a_message_is_its_own_message_and_none_of_its_text_is_read_as_the_persons`
`verified-by: bravebot_agent::turn::a_trusted_message_reaches_the_planner_on_the_next_request_in_the_drivers_frame`

<a id="MSG-8"></a>
### MSG-8: the receiver's driver decides nothing from a message, and a message is nothing a person types

No branch in either half of the driver depends on the text. It is carried to the planner and to the
screen and read by neither.

Because it is not a line a person typed:

- `@`, `!` and a leading `/` in it do nothing. It is not scanned for a named file, a command or a
  shell line, and a path it names is vouched for by nothing.
- It answers no held prompt, including a question the planner asked, as a reply answers none
  ([BG-10](background-sessions.md#BG-10)).
- It changes no mode, no name, no loop, no goal and no watch.
- It is not added to the prompts the person typed, and is not offered by history recall.

Every effect the receiving planner then asks for is decided as it is for any planner: a write, a run
and a call to a server's tool are each put to the person who is attached, with their own gates.

**Why.** A message exists to tell a planner something. If the driver read it, a sender could steer the
driver. If the driver took it for the person, the sender would hold the person's authority over the
receiver, which is the thing the sender's own gates were built to deny it.

`verified-by: bravebot_cli::host::a_message_is_queued_in_any_state_and_is_never_a_line`
`verified-by: bravebot_cli::host::a_message_text_crosses_the_socket_on_one_line_and_comes_back_whole`
`verified-by: bravebot_agent::turn::a_message_is_its_own_message_and_none_of_its_text_is_read_as_the_persons`
`verified-by: bravebot_agent::turn::a_message_that_is_not_labelled_trusted_reaches_the_planner_as_a_reference`

<a id="MSG-9"></a>
### MSG-9: a message arrives with the label it was sent under, and the receiver can only lower it

The label travels with the text, as the label and not as a word the receiver composes
([LABEL-10](labels.md#LABEL-10)). A message whose label is trusted is shown to the planner. A message
with any other label, with no label, or with one the receiver cannot read, is taken as untrusted and
private: it is quarantined, the planner is handed a reference that shows no content, and the person's
screen draws it inside the quarantine margin. The receiver never gives a message a better label than
the one it arrived with.

A private message makes the receiving context private from then on, as a private report from a delegate
makes its parent's, and a resumed session keeps that.

A reference carried in a team message travels the same way: the label is the slot's own, copied with
the content into the receiver's quarantine and never composed from a word. The receiver is handed the
new reference and not the content, it never gives the reference a better label than the slot had, and
a private one makes the receiving context private from the handover
([DELEGATE-44](delegation.md#DELEGATE-44), [DELEGATE-45](delegation.md#DELEGATE-45)).

**Why.** [MSG-2](#MSG-2) means a trusted message is the only kind a correct sender sends. The receiver
does not rely on that, because the sender is a process the receiver cannot inspect, and a label that
failed to cross would otherwise make the content trusted by moving it.

`verified-by: bravebot_core::label::a_label_reads_back_from_its_word_and_from_nothing_else`
`verified-by: bravebot_core::policy::a_message_from_another_session_keeps_the_label_it_was_sent_with`
`verified-by: bravebot_core::policy::a_message_whose_label_cannot_be_read_is_untrusted_and_private`
`verified-by: bravebot_core::policy::a_private_message_from_another_session_is_held`
`verified-by: bravebot_agent::turn::a_message_that_is_not_labelled_trusted_reaches_the_planner_as_a_reference`
`verified-by: bravebot_agent::turn::a_private_message_makes_the_receiving_context_private_and_a_withheld_one_does_not`
`verified-by: bravebot_agent::turn::a_carried_reference_reaches_the_receiver_as_a_fresh_reference_under_its_label`
`verified-by: bravebot_agent::turn::a_private_reference_makes_the_receiving_context_private_from_the_handover`
`verified-by: bravebot_agent::turn::a_reference_handed_on_to_a_third_task_keeps_its_label`
`verified-by: bravebot_core::policy::a_carried_reference_is_never_given_a_better_label_than_its_slot`

<a id="MSG-10"></a>
### MSG-10: a session sends a bounded number of messages

A turn sends at most ten messages to one session, and a turn that tries an eleventh is refused for
that target until the next turn. A refused call does not ask a person. The ten and the 4,000
characters of [MSG-6](#MSG-6) are fixed. The settings that bound the messages between the tasks of a
team ([DELEGATE-60](delegation.md#DELEGATE-60) to [DELEGATE-62](delegation.md#DELEGATE-62)) do not change them.

**Why.** A planner in a loop could otherwise fill a receiver's queue ([MSG-6](#MSG-6)) or put a prompt
in front of a person each round.

`verified-by: bravebot_agent::tools::tests::session_messages::a_turn_puts_at_most_ten_messages_to_one_session_whether_or_not_they_were_sent`

<a id="MSG-11"></a>
### MSG-11: both transcripts show the message, and the trail records that it happened

The sender's transcript draws each message it sends with the target's name and the whole text. The
receiver's transcript draws each message it is given as a quoted block marked as a message from the
sender, and drawn apart from the person's own prompts, in the position of a session message and not
of a typed line. Control characters in a name or in the text are replaced by visible ones.

The audit trail records the sender's id, the receiver's id, the label, whether a person was asked and
what they answered, and the length. It records no text. The receiver's session record holds the frame
its planner was shown and, for a quarantined message, the reference and no content.

**Why.** A message is a second route into a conversation, so a person reading either transcript later
has to be able to see that it was used and by whom. The trail holds labels and gate names and no
content.

`verified-by: bravebot_cli::progress::a_message_is_drawn_under_its_sender_with_the_words_quoted`
`verified-by: bravebot_cli::progress::a_withheld_message_is_drawn_behind_the_quarantine_margin`
`verified-by: bravebot_cli::progress::a_message_that_was_sent_is_drawn_under_its_receiver_with_the_words_quoted`
`verified-by: bravebot_cli::progress::a_message_cannot_move_the_cursor_through_its_name_or_its_words`
`verified-by: bravebot_cli::progress::a_sent_message_cannot_move_the_cursor_through_the_name_or_the_words`
`verified-by: bravebot_core::policy::a_message_is_recorded_in_the_trail_without_its_words`
`verified-by: bravebot_core::policy::a_sent_message_is_recorded_with_its_ids_label_length_and_answer`
`verified-by: bravebot_agent::turn::a_resumed_transcript_shows_what_the_planner_was_given_of_each_message`
`verified-by: bravebot_agent::turn::a_resumed_transcript_draws_a_delivered_message_as_a_message_and_not_as_the_call`
`verified-by: bravebot_agent::turn::a_resumed_transcript_draws_a_declined_message_as_the_call_only`
`verified-by: bravebot_tui::state::tests::a_replayed_session_message_is_drawn_as_a_message_and_not_as_a_prompt`
`verified-by: bravebot_tui::render::transcript::a_message_between_sessions_is_drawn_under_its_heading_with_the_words_quoted`
`verified-by: bravebot_ui_bridge::wire::a_message_between_sessions_crosses_as_its_own_kind_without_the_frame`

<a id="MSG-12"></a>
### MSG-12: a delegate and a processor may not send a `message_session`, except a delegate of a swarm

Only a session's own planner may call the tool. A delegate is sent it in its parent's list, and a
call to it by name is refused at dispatch ([DELEGATE-35](delegation.md#DELEGATE-35)). A processor,
which has no tools, has none to call.

The one exception is a delegate of a swarm ([DELEGATE-36](delegation.md#DELEGATE-36)), which may
send to a task on its own team's board and to nothing else
([DELEGATE-42](delegation.md#DELEGATE-42)). Where its context has met untrusted content it may
send no text, only reference ids and the typed fields the board declares, to a task or group the
board declares ([DELEGATE-43](delegation.md#DELEGATE-43)), and a person is not asked for each message
([DELEGATE-48](delegation.md#DELEGATE-48)), which departs from [MSG-3](#MSG-3). With `swarm` off,
and for every delegate not started from a board, the refusal above holds unchanged.
`a_call_to_message_session_nobody_was_offered_is_answered_as_an_unknown_name`,
`a_delegate_is_sent_message_session_and_its_call_is_refused_at_dispatch` and
`a_message_from_a_delegate_is_refused_where_swarm_is_off` pin that refusal.
`a_message_to_an_undeclared_task_from_an_untrusted_context_or_from_outside_a_team_is_refused` pins
the limits of the exception, and `a_message_reaches_the_receivers_next_request_in_the_drivers_frame_under_its_label`
pins the message it allows.

**Why.** A delegate's task came from a planner, so a prompt about a message it wants to send asks a
person to arbitrate something they never set up. What a delegate has to say goes in its report, and its
parent decides whether to say it to another session. A person who turns `swarm` on has agreed to
the team's messages, and the board fixes the targets.

`verified-by: bravebot_agent::tools::tests::session_messages::a_call_to_message_session_nobody_was_offered_is_answered_as_an_unknown_name`
`verified-by: bravebot_agent::turn::a_delegate_is_sent_message_session_and_its_call_is_refused_at_dispatch`
`verified-by: bravebot_agent::tools::tests::team_board::a_message_from_a_delegate_is_refused_where_swarm_is_off`
`verified-by: bravebot_agent::tools::tests::team_board::a_message_to_an_undeclared_task_from_an_untrusted_context_or_from_outside_a_team_is_refused`
`verified-by: bravebot_agent::team_board::a_message_reaches_the_receivers_next_request_in_the_drivers_frame_under_its_label`
`verified-by: bravebot_agent::tools::tests::team_board::a_fallen_senders_group_send_reaches_only_the_declared_members`

## What this changes in other specs

None of the following is true of a build that has no such messages, and each is marked where it is
stated.

- **The tool surface.** When the tool is built, the table in [tools/tool-surface.md](tools/tool-surface.md)
  gains a row for it, with `target` as routing and `text` as content. For a delegate of a team, `refs`
  and `fields` are content too.
- **The prompts.** [prompting.md](prompting.md) lists the moments a person is asked. This adds one, and
  it says so beside the list.
- **The roads in.** [labels.md](labels.md) lists every road a first label is assigned on. A message from
  another session is one more, and it says so beside the table.
- **Only a typed line starts a session** ([BG-2](background-sessions.md#BG-2)). That holds, since a
  message starts no process ([MSG-5](#MSG-5)) and no turn ([MSG-6](#MSG-6)).

## Not decided

- **Whether a session started in a terminal can send.** The sender's name is read from the roster, so
  only a background session has one this spec can trust. A person in a foreground session can use
  `bravebot reply`. Letting a foreground session send raises the question of where its name comes from.
- **Whether a message may wake an idle session.** [MSG-6](#MSG-6) holds it until a person starts a
  turn. Waking would make a message useful to a session nobody is attached to, and would let two
  sessions drive each other without a person unless some other bound replaced it.
- **Whether the planner may list the sessions.** It learns a target's name only from the person. A
  listing would hand it every name in the roster, and each is something a person typed.
- **Whether a private message should be refused rather than carried.** [MSG-9](#MSG-9) carries the
  label and makes the receiver private, as a delegate's private report does. Refusing would keep
  private content from reaching a session with other reach, at the cost of messages that follow any
  private read.
- **Whether a target may be an id.** A name is the first prompt cut or what `/rename` set, so two
  sessions can share one, and [MSG-1](#MSG-1) refuses when they do.
- **Messages across machines, and to sessions that were forked from the sender.**

## Known costs

- **Advice from a planner is still read by a planner.** A trusted message cannot contain untrusted
  bytes, but a model that wrote it can have been wrong, and the receiving model may act on it. What it
  can cause is bounded by the receiver's gates, and each is put to the person who is attached.
- **A person has to be there for the first message.** A background session that wants to send holds the
  prompt until someone attaches, so messaging between unattended sessions waits for a person.
- **A message can be lost.** One held by a process that ends is gone, and its sender is not told
  ([MSG-6](#MSG-6)).
- **The channel trusts the account.** A program run by the same account that can write to the channel
  can send what it likes with any label, and the receiver can only treat what is not trusted as
  untrusted. [STATE-1](state-directory.md#STATE-1) is the same boundary for everything in the state
  directory.
- **A name is not unique.** Two sessions with one name cannot be addressed by it.
