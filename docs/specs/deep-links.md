---
id: LINK
title: Deep links
status: normative
governs:
  - crates/cli/src/deep_link.rs
  - crates/cli/src/main.rs
  - crates/cli/src/flags.rs
  - crates/cli/src/invocation.rs
  - crates/tui/src/app.rs
  - crates/tui/src/app/opening.rs
  - crates/tui/src/state.rs
  - crates/tui/src/state/attachments.rs
  - crates/tui/src/state/queue.rs
  - crates/tui/src/state/editing.rs
  - crates/tui/src/render/hint.rs
  - crates/config/src/settings.rs
  - install.sh
  - install.ps1
documented-by:
  - docs/website/docs/reference/cli.md
  - docs/website/docs/customize/configuration.md
---

## Scope

A `bravebot://open` link opens a session with some words already in the box and a directory to
start in. The operating system hands the link to `bravebot --handle-uri`, which the installer
registers for the scheme. Any page can offer a link, so what a link may ask for is the whole of this
spec: a directory it may name and words it may put in the box, and nothing that decides how the
session runs.

What the words become once they are in the box is not new. They enter as a paste does
([pasting.md](pasting.md)), and Enter sends them as it sends a paste, so the questions a session
opens with ([trust-map.md](trust-map.md)), the permission rules ([permissions.md](permissions.md)) and
the checkout's instructions ([instructions.md](instructions.md)) apply as in any session.

## Clauses

<a id="LINK-1"></a>
### LINK-1: a link is `bravebot://open` with a query, read strictly

`bravebot --handle-uri <link>` takes one argument, which is the link, and nothing else: no second
word, and none of the flags that compose with other ways of starting a session
([CLI-31](cli.md#CLI-31)), `--dangerously-skip-permissions` and `--agent` among them. The scheme and
the host are matched without regard to case, the host may be followed by one `/`, and what follows
is either nothing or `?` and a query. Any other shape, a fragment included, is not a link. Percent
escapes are resolved and `+` is a space. A link whose escape is not two hex digits, whose bytes are
not UTF-8 or that holds a NUL is refused, as is one longer than 8192 bytes. A refusal is the status
for an argument ([CLI-6](cli.md#CLI-6)), is said before the terminal is taken, starts no session and
does not repeat the link, since its text is the sender's and can hold anything a terminal draws.

**Why.** The link arrives from outside the machine. A reading that is lenient about shape is a reading
that has to decide what a malformed link meant, and the only safe decision is to start nothing.

`verified-by: bravebot_cli::deep_link::a_link_gives_its_directory_and_its_prompt_decoded`
`verified-by: bravebot_cli::deep_link::only_bravebot_open_is_a_link`
`verified-by: bravebot_cli::deep_link::a_link_that_does_not_decode_to_text_is_refused`
`verified-by: bravebot_cli::running::a_link_that_asks_for_more_or_is_switched_off_starts_nothing`

<a id="LINK-2"></a>
### LINK-2: a link carries a `dir` and a `prompt`, and no parameter that decides how the session runs

Only `dir` and `prompt` are read, each at most once. A link naming any other parameter, a mode, a
tool, a model or `dangerously-skip-permissions` among them, or naming one twice, is refused whole
([LINK-1](#LINK-1)) rather than opened with the part it recognised, since a session that quietly
dropped the part that mattered is not the one the link asked for, and a link has no business asking.

**Why.** A permission mode or a tool is a decision the person makes at the keyboard
([permission-modes.md](permission-modes.md)). If a link could carry one, every page on the web would
hold a way to make that decision for them. Refusing, rather than ignoring, means the day somebody adds
such a parameter on the sender's side is the day it fails visibly.

A session a link starts opens asking, where the person's `permissions.startInAuto` would open one they
started themselves in auto ([AUTO-1](auto-mode.md#AUTO-1)). The setting is the person's choice for the
sessions they open, and a link is text from outside their own typing, so it does not take the choice
for them. A session the person then opens with `/resume` reads the setting as any other does.

`verified-by: bravebot_cli::deep_link::a_link_asking_for_anything_else_is_refused_whole`
`verified-by: bravebot_cli::running::a_link_that_asks_for_more_or_is_switched_off_starts_nothing`
`verified-by: bravebot_cli::auto_start::a_session_a_link_starts_asks_where_the_setting_opens_others_in_auto`
`verified-by: bravebot_tui::app::tests::remainder::a_session_a_link_started_opens_asking_where_the_setting_opens_others_in_auto`

<a id="LINK-3"></a>
### LINK-3: a link starts in the directory it names only where a person already vouched for it

`dir` must be an absolute path, and not a network or device path. A `dir` that
[TRUST-18](trust-map.md#TRUST-18) defines as one, which covers a share (`\\host\share`), the verbatim
form of one (`\\?\UNC\host\share`), a device path (`\\.\pipe\x`) and the native `\??\` forms, is refused
with the link ([LINK-1](#LINK-1)), before a path is made of it and before any file-system call, so the
refusal does not repeat it. It is told from the text by `bravebot_filetype::network_path::is_network_path`,
the same on every host, because on Windows `is_dir` and `canonicalize` of a share connect to the host it
names, and `Path` knows those prefixes only where it is compiled for Windows. The verbatim form of a
drive (`\\?\C:\work`) is a directory on this machine and is not refused for that. `//host/share` is
refused on a host that reads it as an ordinary path as well, so a link is refused alike wherever it is
read. `place` asks neither `listed` nor the file system about a network path. For any other directory
it asks `listed` before it makes a file-system call of its own, so `place` makes none on a directory
nobody vouched for. The lookup `listed` stands for, `bravebot_agent::trusted::honoured`, resolves the
directory to find the record of an answer about it: a kept answer is compared with the directory as it
is now, and resolving it is how its identity and the root of its worktree are found. It resolves a name
that passed the text check, which is not a guarantee that the name stays on this machine: a drive
letter that the machine maps to a share cannot be told from its text, and resolving it may connect to
the host the drive maps to (the known cost in [TRUST-18](trust-map.md#TRUST-18)). The session starts
there only when it is a
directory that a kept answer to the startup question covers ([TRUST-23](trust-map.md#TRUST-23)), that
is the answer a session started there by hand would have settled on without asking. Otherwise the
session starts in the person's home directory, and its first line says that the link named a directory that is not
trusted here, quoting the path escaped so a control character in it is not written to the terminal. A
link naming no directory starts in the home directory, and says nothing. The startup question is asked
of the directory the session did start in, as it is for any session, so a link can neither grant trust
nor skip the question.

**Why.** Starting in a directory is what makes every file there the session's to read and its settings
and instructions the session's to load ([instructions.md](instructions.md)). A link that could choose
any directory would choose where somebody else's files are read from, one a person never opened.

`verified-by: bravebot_cli::deep_link::a_directory_nobody_vouched_for_starts_in_home_and_says_so`
`verified-by: bravebot_cli::deep_link::a_relative_directory_is_refused`
`verified-by: bravebot_cli::deep_link::a_network_path_as_the_directory_is_refused_from_its_text`
`verified-by: bravebot_cli::deep_link::the_refusal_of_a_network_path_names_its_kind_and_differs_from_a_relative_directory`
`verified-by: bravebot_cli::deep_link::the_list_of_vouched_directories_is_asked_before_the_directory_is_looked_at`
`verified-by: bravebot_cli::deep_link::a_network_path_is_not_looked_at_or_listed_by_place`
`verified-by: bravebot_cli::deep_link::a_real_directory_spelled_with_two_leading_separators_is_not_entered`
`verified-by: bravebot_cli::running::a_link_that_asks_for_more_or_is_switched_off_starts_nothing`
`verified-by: bravebot_cli::deep_link::the_note_does_not_carry_a_control_character_raw`

<a id="LINK-4"></a>
### LINK-4: the words go in the box and are not sent, and the line under the box says where they came from

Once the questions the session opens with are answered, the `prompt` is put in the box as a paste is
put there: what a terminal draws as nothing is removed and counted, and the count is said even where
nothing else is left ([PASTE-10](pasting.md#PASTE-10)). Unlike a paste a long one is not folded behind
a marker ([PASTE-1](pasting.md#PASTE-1)), since a marker is a label for words the box then does not
show and these are the words a page chose. Nothing sends it, and nothing queues it: it waits for
Enter. While the box holds anything, the line under it says that the words
came from an external link and are not sent. A run of blank or whitespace-only lines is cut to one
empty line, and how many lines that removed is said.

Enter does not send or queue the words until every row of them has been drawn in the box, measured in
rows as they are wrapped to the box on screen and not in characters. The box opens on the last rows.
Each Enter pressed while a row has never been drawn moves the caret so that the box draws the next
undrawn rows, and the line says not all of it has been shown. A row counts once a frame has drawn it
in a box nothing was drawn over, however the caret got there, and text changed since counts as not
drawn. The enhance key is held back in the same way, since it hands the words to a model.

Once all of it has been drawn, over 1000 characters the line says how many there are and asks for a
review. The line goes when the words are sent or the box is emptied, and does not come back over what
is typed afterwards. Words put aside with the stash key and brought back unchanged, or joined under
queued lines taken back, are still the link's, and so are words not yet all drawn that are put back into an emptied box. A `prompt` that is only whitespace puts nothing in the box and draws no line.

**Why.** The person has to see the words before the planner does, and has to be told they are not
theirs. A session that sent them would act on a page's request before anybody read it. A tall prompt
is where a request hides: the box shows its last rows and the person presses Enter on the ones above,
which a count of characters does not catch when a few words are padded with newlines.

`verified-by: bravebot_tui::app::tests::remainder::the_words_a_link_carries_are_in_the_box_and_are_not_sent`
`verified-by: bravebot_tui::app::tests::remainder::the_banner_goes_when_the_words_are_sent_or_cleared_and_stays_gone`
`verified-by: bravebot_tui::app::tests::remainder::a_link_with_no_words_leaves_the_box_empty`
`verified-by: bravebot_tui::app::tests::remainder::a_long_link_prompt_is_written_whole_and_not_folded`
`verified-by: bravebot_tui::render::tests::the_hint_line_names_the_link_and_gives_the_length_of_a_long_prompt`
`verified-by: bravebot_tui::app::tests::remainder::enter_does_not_send_a_link_prompt_whose_first_rows_were_never_drawn`
`verified-by: bravebot_tui::app::tests::remainder::every_row_of_a_tall_link_prompt_is_drawn_before_it_can_be_sent`
`verified-by: bravebot_tui::app::tests::remainder::a_link_prompt_no_frame_has_drawn_is_not_sent`
`verified-by: bravebot_tui::app::tests::remainder::a_running_turn_does_not_queue_a_link_prompt_that_was_not_all_drawn`
`verified-by: bravebot_tui::app::tests::remainder::a_link_prompt_put_aside_and_brought_back_is_still_held`
`verified-by: bravebot_tui::app::tests::remainder::a_link_prompt_under_a_line_taken_back_is_still_held`
`verified-by: bravebot_tui::app::tests::remainder::a_link_prompt_wiped_and_put_back_is_still_held`
`verified-by: bravebot_tui::app::tests::remainder::a_drawn_link_prompt_put_aside_and_brought_back_is_still_named`
`verified-by: bravebot_tui::app::tests::remainder::typing_after_a_link_prompt_is_backspaced_away_is_not_the_link`
`verified-by: bravebot_tui::app::tests::remainder::every_row_of_a_wrapped_link_prompt_is_drawn_before_it_can_be_sent`
`verified-by: bravebot_tui::app::tests::remainder::the_enhance_key_does_not_take_a_link_prompt_that_was_not_all_drawn`
`verified-by: bravebot_tui::app::tests::remainder::link_rows_drawn_under_something_else_are_not_shown`
`verified-by: bravebot_tui::app::tests::remainder::a_link_prompt_in_a_box_with_no_room_for_text_is_not_sent`
`verified-by: bravebot_tui::app::tests::remainder::a_link_prompt_cannot_push_words_off_the_side_of_the_box`
`verified-by: bravebot_tui::app::tests::remainder::runs_of_blank_lines_in_a_link_prompt_are_cut_and_counted`

<a id="LINK-5"></a>
### LINK-5: sent, the words are the person's, on the footing of a paste

Enter on the words is Enter on a paste ([PASTE-6](pasting.md#PASTE-6)): the transcript, the history and
the record hold them as the person's own message, and the planner reads them as the person's request.
They are not labelled untrusted and not carried as quarantined content. The banner of
[LINK-4](#LINK-4) and the person's reading are what stand between a link and the planner.

**Why.** The rule of this repository is that the planner never has untrusted content in its context.
A message the person typed or pasted and then chose to send is not untrusted content, it is their
words, and a paste has always been that ([pasting.md](pasting.md)). Quarantining the link's words
would leave the planner unable to act on them, so a link would open a session whose request nobody
could carry out. What the design can do is refuse to send before the person has had the chance to read.

**Known cost.** A page can put a request in front of a person, and a person who presses Enter
without reading it has sent it. That is the cost of every paste, and of `-i` for the script that
wrote the prompt ([CLI-31](cli.md#CLI-31)). The two things the link does not do are what bound it:
it does not send, and it cannot raise what the session may do, since [LINK-2](#LINK-2) refuses a
parameter that would.

`verified-by: bravebot_tui::app::tests::remainder::the_banner_goes_when_the_words_are_sent_or_cleared_and_stays_gone`

<a id="LINK-6"></a>
### LINK-6: the installer registers the handler on Linux and Windows, and a setting stops links being opened

On Linux, `install.sh` writes `bravebot-handler.desktop` into `$XDG_DATA_HOME/applications` (or
`~/.local/share/applications`), with `Terminal=true`, an `Exec` line running the installed binary
with `--handle-uri %u`, and `MimeType=x-scheme-handler/bravebot;`, then points the scheme at it
through `xdg-mime` where that is installed. Nothing is registered where `BRAVEBOT_NO_DEEP_LINKS` is
set, where there is no data directory to write in, or where the binary's path holds a character an
`Exec` line would read as something else. On Windows, `install.ps1` replaces the person's own
`HKCU\Software\Classes\bravebot` key with a URL protocol entry whose `shell\open\command` runs the
installed `bravebot.exe`, a console program that Windows opens a terminal for, as
`"<path>" --handle-uri "%1"`. It writes nothing where `BRAVEBOT_NO_DEEP_LINKS` is set or where the
path holds a quote, a percent sign or a line break, and registers only after the binary is in
place. A registration that fails does not fail the install. The
`deepLinks` setting, when it is the boolean `false`, makes `--handle-uri` refuse every link, with the
status for a configuration problem ([CLI-6](cli.md#CLI-6)), before a link is read; a quoted `"false"`
leaves links on. A project or local settings file may state `false` and so refuse links for whoever
runs `--handle-uri` there, and a `true` in one does not undo a `false` in the person's own settings
or in the file `--settings` names: it is dropped and `doctor` names the file
([BACKEND-24](backends.md#BACKEND-24)). An administrator who wants the registration gone removes the
entry.

macOS is not built: it needs an application bundle that declares the scheme. Until it is, a link
does nothing there.

**Why.** Registration is how an operating system finds the program, and it is the person's to
withhold. The setting is the one thing a person can say once and keep, for a machine whose
registration they did not choose.

**Known cost.** The environment variable stops the installer registering and the setting stops
links being honoured; neither reads the other, because a shell script cannot read the layers a
settings file is merged from. A person who sets only the setting keeps an entry that refuses. A
person who has not written `false` is not protected from a checkout that wrote it: links are
refused in that checkout.

`verified-by: bravebot_config::settings::only_a_boolean_turns_deep_links_off`
`verified-by: bravebot_config::settings::a_checkout_may_turn_deep_links_off_and_not_on`
`verified-by: bravebot_config::settings::every_narrow_only_key_keeps_the_persons_value_against_a_wider_one`
`verified-by: bravebot_cli::running::a_link_that_asks_for_more_or_is_switched_off_starts_nothing`
`verified-by: bravebot_cli::installer_deep_link::the_entry_runs_the_binary_in_a_terminal_with_the_link`
`verified-by: bravebot_cli::installer_deep_link::nothing_is_registered_where_it_is_switched_off_or_the_path_is_unsafe`
`verified-by: bravebot_cli::installer_powershell::the_install_registers_the_binary_as_the_handler_for_bravebot_links`
`verified-by: bravebot_cli::installer_powershell::nothing_is_registered_where_links_are_switched_off`
`verified-by: bravebot_cli::installer_powershell::a_path_a_command_line_would_misread_is_not_written_into_the_handler`
`verified-by: bravebot_cli::installer_powershell::a_refused_link_registration_leaves_the_install_and_says_so`
`verified-by: bravebot_cli::installer_powershell::a_refused_install_registers_no_handler`
