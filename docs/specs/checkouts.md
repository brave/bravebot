---
id: CHECKOUT
title: A checkout of its own for a delegate
status: proposed
governs:
  - crates/agent/src/agents.rs
  - crates/agent/src/delegate.rs
  - crates/agent/src/git.rs
  - crates/agent/src/git/checkout.rs
  - crates/agent/src/git/config.rs
  - crates/agent/src/git/dates.rs
  - crates/agent/src/git/declined.rs
  - crates/agent/src/git/diff.rs
  - crates/agent/src/git/log.rs
  - crates/agent/src/git/objects.rs
  - crates/agent/src/git/out.rs
  - crates/agent/src/git/resolve.rs
  - crates/agent/src/git/revision.rs
  - crates/agent/src/git/search.rs
  - crates/agent/src/git/show.rs
  - crates/agent/src/git/survey.rs
  - crates/agent/src/git/tags.rs
  - crates/agent/src/scratch.rs
  - crates/agent/src/tools.rs
  - crates/agent/src/tools/offered.rs
  - crates/agent/src/workspace.rs
  - crates/agent/src/workspace/carry.rs
  - crates/agent/src/workspace/checkouts.rs
  - crates/agent/src/workspace/error.rs
  - crates/agent/src/workspace/reach.rs
  - crates/agent/src/turn.rs
  - crates/agent/src/turn/hooked.rs
  - crates/agent/src/turn/result.rs
  - crates/agent/src/turn/delegate_end.rs
  - crates/agent/src/turn/setup.rs
  - crates/agent/src/turn/round_steps.rs
  - crates/agent/src/turn/prompts.rs
  - crates/agent/src/turn/task.rs
  - crates/agent/src/turn/sentences.rs
  - crates/core/src/delegate.rs
  - crates/core/src/file_authority.rs
  - crates/core/src/policy.rs
  - crates/core/src/trust.rs
  - crates/tui/src/app.rs
  - crates/tui/src/app/directories.rs
  - crates/tui/src/app/actions.rs
  - crates/tui/src/checkouts_command.rs
  - crates/tui/src/status.rs
documented-by:
  - docs/website/docs/customize/agents.md
  - none (gap: a page on a spawn asking for a checkout, bringing its work back and removing it, owed until the design is built)
---

## Scope

A delegate that works in a checkout of its own instead of in the session's working directory: how
one is asked for, how the driver makes it without starting git, what the delegate may do in it,
how its work comes back into the person's tree, and when it is removed.

A **checkout** here is a detached linked worktree of the session's repository, holding the tree of
the commit the repository has checked out (HEAD), which the driver makes for one delegate. Other
specs use the word for the person's own clone of a project. Here that is always called the
working directory, and a checkout is always one a delegate was given.

Part of this file is built. It is a design, written to be agreed before the work starts, and each
clause says how much of it is built. A spawn can ask for a checkout ([CHECKOUT-1](#CHECKOUT-1)),
and for the working directory's uncommitted changes to be carried into it
([CHECKOUT-23](#CHECKOUT-23)), the driver makes it ([CHECKOUT-4](#CHECKOUT-4),
[CHECKOUT-5](#CHECKOUT-5)), a person's own setup command runs in it
([CHECKOUT-22](#CHECKOUT-22)), the delegate works in it ([CHECKOUT-7](#CHECKOUT-7)), and a
checkout nothing was done in is removed ([CHECKOUT-15](#CHECKOUT-15)), and a definition can ask for
one ([CHECKOUT-2](#CHECKOUT-2)).
The driver records what was written in a checkout, and beside the report names the paths the
planner typed and counts the writes made through a reference ([CHECKOUT-13](#CHECKOUT-13),
[CHECKOUT-18](#CHECKOUT-18)), `/status` lists each checkout the session has
([CHECKOUT-21](#CHECKOUT-21)), and `/checkouts` lists the ones kept and removes one
([CHECKOUT-15](#CHECKOUT-15)). `apply_checkout` brings the files a delegate wrote back, one at a
time ([CHECKOUT-14](#CHECKOUT-14)), and `/checkouts apply` is the same operation typed by a
person. A resume brings the kept checkouts back ([CHECKOUT-16](#CHECKOUT-16)); the opening sweep is
built for Unix. [background-sessions.md](background-sessions.md) proposes that a session started in the
background be given a checkout the same way, for the session and not for a delegate
([BG-14](background-sessions.md#BG-14)); nothing builds that either. [worktrees.md](worktrees.md)
proposes that a person ask for one for the session itself with `--worktree`.

**A checkout is not a sandbox.** It moves where a delegate's file tools reach and where its
programs start. A program it runs is as unconfined as any other ([sandboxing.md](sandboxing.md)),
so it can write the person's tree by an absolute path. What keeps the person's tree as it was is
that the file tools no longer reach it, and that is all.

What a delegate is, and what it may hold, is [delegation.md](delegation.md). Which paths are
trusted and what a write does to that record is [trust-map.md](trust-map.md). Reading a repository
without starting git is [tools/read-git.md](tools/read-git.md). Where a clause here changes one of
those, that file says so at the place it changes. What the desktop front end shows of a checkout
is [CHECKOUT-24](#CHECKOUT-24).

## What exists today

Every delegate works in the session's working directory and shares its live file authority
([DELEGATE-15](delegation.md#DELEGATE-15)). Reservations are per path, so two delegates do not
interleave writes to one file. Nothing else separates them. Two workers fanned out over two
modules each build both sets of edits, wait on one build directory's lock, and can report a
failure the other one caused. A worker that stops part-way leaves its edits in the person's tree,
and a rewind puts back what the file tools wrote and nothing a formatter or code generator it ran
wrote ([SESSION-19](sessions.md#SESSION-19)).

A spawn can ask for a checkout ([CHECKOUT-1](#CHECKOUT-1)), and so can a definition's `isolation:`
key ([CHECKOUT-2](#CHECKOUT-2)). A spawn can have the working directory's uncommitted changes carried
into it ([CHECKOUT-23](#CHECKOUT-23)). The planner is told the paths the delegate typed for what it
wrote in a kept checkout ([CHECKOUT-18](#CHECKOUT-18)), and `/status` lists each checkout the session
has ([CHECKOUT-21](#CHECKOUT-21)). The planner brings the files it names back into the working
directory with `apply_checkout` ([CHECKOUT-14](#CHECKOUT-14)), and a checkout a delegate wrote in
stays where it is until a person removes it with `/checkouts remove`
([CHECKOUT-15](#CHECKOUT-15)).

## Asking for one

<a id="CHECKOUT-1"></a>
### CHECKOUT-1: `isolation` on a spawn is routing, with two values

`spawn_agent` takes `isolation`, whose values are `checkout` and `checkout_with_changes`
([CHECKOUT-23](#CHECKOUT-23)). Any other value is refused, and no delegate starts. It is routing for
the reason `kind` is ([AGENT-1](tools/spawn-agent.md#AGENT-1)):
it is a name from a list the driver wrote, and it decides where the delegate's effects land. A
person could approve it on its own: "this delegate's file tools work in a new checkout of commit
`abc1234`, and what they write reaches your working directory only as you bring it back".

Under `each`, every delegate the call starts is given a checkout of its own where the call names
`isolation`. Where only a definition asks ([CHECKOUT-2](#CHECKOUT-2)), only the delegates of that
definition are, so the result of a call whose entries differ in that does not say that each works
in a checkout of its own: it names the delegates that work in the checkout and says the others work
in the planner's working directory. Where every delegate started has a checkout, the result says so
of all of them; where none does, it says nothing about checkouts.

Built.

`verified-by: bravebot_agent::turn::a_delegate_given_a_checkout_writes_there_and_not_in_the_working_directory`
`verified-by: bravebot_agent::turn::a_spawn_asking_for_a_checkout_it_may_not_have_starts_nothing`
`verified-by: bravebot_agent::tools::tests::delegate_offers::a_call_where_only_some_delegates_have_a_checkout_names_which`
`verified-by: bravebot_agent::tools::tests::delegate_offers::a_checkout_that_cannot_be_made_for_a_later_entry_starts_no_delegate`

<a id="CHECKOUT-2"></a>
### CHECKOUT-2: a definition may ask for a checkout, and a later definition cannot take one away

A definition may say `isolation: checkout`. A delegate is given a checkout where its definition
asks or the call asks, so the planner cannot drop one a definition asked for. `worktree`, the value
Claude Code reads, asks for one too. Any other value loads the definition without a checkout, and
says so, as a `memory:` value nothing here reads does ([MEMORY-2](definition-memory.md#MEMORY-2)).
A definition asking is refused where a call asking would be, in a checkout
([CHECKOUT-3](#CHECKOUT-3)), with no state directory ([CHECKOUT-6](#CHECKOUT-6)) or where no
checkout can be made of the working directory, and no delegate starts. The refusal names the
definition, since the call that met it may not have asked. The planner is told, beside each
definition's description, which ones work in a checkout, since such a delegate's report is about
the last commit and not the tree the planner may have just edited, unless the call carries the
working directory's changes into it ([CHECKOUT-23](#CHECKOUT-23)).

Where a later definition of the same name replaces an earlier one
([DELEGATE-20](delegation.md#DELEGATE-20)), the key is met as the kind is: either one asking gives
a checkout. A project's definition can add a checkout to a person's own and cannot remove one, and
one given a checkout it did not ask for is told so, as one narrowed is. Where the definition that
results is a `reader`, it loads without a checkout and says so, so a project's file cannot make a
person's reader one that is refused at every spawn ([CHECKOUT-3](#CHECKOUT-3)).

On a turn a person addresses to a definition ([ADDRESS-1](addressing-a-definition.md#ADDRESS-1)),
the key is not applied, and the turn says so. That turn is then the only run of the definition to
keep its memory, since a delegate in a checkout keeps none ([CHECKOUT-9](#CHECKOUT-9)), and a
definition keeping one and asking for a checkout says so when it loads.

**Why a file may ask.** A definition may choose what a run is for and never what it may reach
([ADDRESS-7](addressing-a-definition.md#ADDRESS-7)). This key names no path. The checkout holds
HEAD's tree from a `.git` the map already trusts in full ([CHECKOUT-4](#CHECKOUT-4)), and a delegate
in one no longer reaches the working directory ([CHECKOUT-7](#CHECKOUT-7)), so it reaches no file
the session did not. What it causes is a write of the driver's own values into the person's
repository ([CHECKOUT-5](#CHECKOUT-5)), and whether that should ask is an open question below.

**Why `worktree` too.** A definition written for Claude Code with that value asks for the same
separation. Loading it without one would put work its author meant to keep apart in the person's
tree. Its checkout holds HEAD, where Claude Code's is branched, by default, from the default
branch.

**Why refused rather than dropped.** A delegate started without the checkout its definition asked
for works in the person's tree, which is what its author wrote the line to prevent.

Built.

`verified-by: bravebot_core::delegate::a_later_definition_can_give_a_checkout_and_cannot_take_one_away`
`verified-by: bravebot_core::delegate::a_reader_is_given_no_checkout_whatever_a_definition_asks`
`verified-by: bravebot_agent::agents::a_definition_asking_for_a_checkout_or_a_worktree_is_given_one`
`verified-by: bravebot_agent::agents::an_isolation_value_asking_for_nothing_here_loads_without_a_checkout_and_says_so`
`verified-by: bravebot_agent::agents::a_reader_asking_for_a_checkout_is_told_it_has_none`
`verified-by: bravebot_agent::agents::a_replacement_given_a_checkout_is_told_so`
`verified-by: bravebot_agent::agents::a_project_replacement_keeps_the_checkout_and_a_reader_is_told_it_has_none`
`verified-by: bravebot_agent::turn::a_definition_asking_for_a_checkout_gives_its_delegate_one_the_spawn_did_not_ask_for`
`verified-by: bravebot_agent::turn::a_definition_asking_for_a_checkout_inside_one_is_refused`
`verified-by: bravebot_agent::turn::a_definition_asking_for_a_checkout_with_no_state_directory_is_given_a_temporary_one`
`verified-by: bravebot_agent::turn::a_definition_asking_for_a_checkout_outside_a_repository_is_refused_by_name`
`verified-by: bravebot_agent::tools::tests::delegate_offers::a_definition_asking_for_a_checkout_is_offered_as_working_in_one`
`verified-by: bravebot_agent::turn::an_addressed_turn_works_in_the_working_directory_and_says_its_checkout_is_not_applied`
`verified-by: bravebot_agent::agents::a_definition_keeping_a_memory_in_a_checkout_is_told_only_an_addressed_turn_keeps_it`
`verified-by: bravebot_agent::agents::a_definition_keeping_a_memory_and_asking_for_a_checkout_says_so_when_it_loads`

<a id="CHECKOUT-3"></a>
### CHECKOUT-3: a checker or a worker may have a checkout, a reader may not, and a delegate's own delegates share it

A spawn asking for a `reader` in a checkout is refused, and no delegate starts. A delegate in a
checkout starts its own delegates in that checkout, readers among them, and asking for another
checkout there is refused.

**Why not a reader.** A reader writes nothing, so a checkout of its own separates it from nobody,
and a reader started without one reads the working directory as the person has it. A reader a delegate in a
checkout starts reads that checkout, which is the tree the delegate that started it is working in.

**Why one level.** A checkout made from a checkout would need its repository opened through a
linked worktree, which [GIT-8](tools/read-git.md#GIT-8) declines in the person's tree and which
[CHECKOUT-12](#CHECKOUT-12) builds only for the driver's own record of one.

Built. A delegate in a checkout runs with the checkout as its workspace, so the delegates it starts
share it.

`verified-by: bravebot_agent::turn::a_spawn_asking_for_a_checkout_it_may_not_have_starts_nothing`
`verified-by: bravebot_agent::turn::a_delegate_in_a_checkout_is_refused_another`
`verified-by: bravebot_agent::turn::a_delegate_in_a_checkout_starts_its_own_delegates_in_that_checkout`
`verified-by: bravebot_agent::workspace::a_checkout_is_not_made_from_a_checkout`

<a id="CHECKOUT-23"></a>
### CHECKOUT-23: a spawn may ask for the working directory's uncommitted changes to be carried into the checkout

`isolation: checkout_with_changes` gives the delegate a checkout as `checkout` does, then puts into
it the changes the working directory has when the checkout is made. It is routing for the reason
`checkout` is: a name from a list the driver wrote, deciding which tree the delegate's file tools
and programs see. A person could approve it on its own: "this delegate works in a new checkout of
commit `abc1234` holding the changes your working directory has now". Only a call asks. A
definition's `isolation:` key does not, since a definition says where a delegate works and not what
tree the session has. A call that [CHECKOUT-1](#CHECKOUT-1) or [CHECKOUT-3](#CHECKOUT-3) would refuse
for `checkout` is refused for this.

The paths are, first, every path the driver recorded a write to in the working directory by a name
that was typed ([CHECKOUT-14](#CHECKOUT-14)), and second, where a status over the working directory
is answered on the terms `read_git` answers one ([GIT-11](tools/read-git.md#GIT-11)), the paths it
lists as changed. The recorded paths are carried first, so where a bound is reached the paths left
are the ones only the status listed. Moving the working directory forgets the recorded names, which
are relative to the root they were written under. A path the status lists as deleted that the
working directory no longer holds as a file is taken out of the checkout. One it lists as deleted
that the working directory still holds, as `git rm --cached` leaves one, is carried. Where the
status is not answered only the recorded paths are carried. A name that is not UTF-8 is never
carried: the status leaves it out and says it left something out, and a recorded name is text because
the planner typed it. The file whose name is the lossy rendering of such a name is another file, and
is carried as itself.

No path is chosen by comparing bytes, and no file is read for what it holds: each goes from the
working directory's file to the checkout's as bytes the driver does not hold. A file is opened
beneath the working directory one name at a time, each name in the directory opened before it,
following no link on the way to it or in its last place and without waiting for a writer on a pipe,
and its kind, size and mode are those of the file opened, so the file judged is the file copied. A
link a program puts in place of the file, or of a directory on the way, before the walk opens that
name is refused as a link, and nothing beneath it is read. One put there after the walk opened the
name changes nothing that is read, since the walk goes on beneath the directory it opened and the
bytes are copied from the file it opened. A file with more than one hard link is not read: the
walk takes a hard link for a plain file, so the link count of the file opened is looked at before
any byte is, and the check reads that metadata alone. A pipe put in the file's place is not read. A path the
status lists as deleted is taken out of the checkout only where the same walk finds nothing there
or a directory; where it finds a link on the way, or something there, including a file with more
than one hard link, the path is carried, which names why it was not.

A file is carried with the label its path has in the map when its bytes are copied. The rules under
the working directory are copied to the checkout again in the capture that copies the bytes, so a
file another run wrote untrusted in the working directory after the checkout was made is untrusted
in the checkout too. Deletions are made before files are written, so a directory the working
directory replaced with a file is carried as that file.

A path is not carried, and is named with the reason, where a deny rule covers reading it, where a
link stands in its place or on the way to it in the working directory, where the file has more than one
hard link, where it is not a plain file
or is over 16 MiB, where its name is one a checkout refuses to hold ([CHECKOUT-4](#CHECKOUT-4)) or a
link or a directory of another kind stands in its place in the checkout, and where the checkout has
been given 1,000 files or 64 MiB, which are counted and not listed. The checkout keeps what HEAD has
at such a path.

Each file is written as [CHECKOUT-6](#CHECKOUT-6) writes one, readable by its owner alone, and
runnable by it where the working directory's file is. It is written beside its place and moved into
it, so a copy that fails, or that finds the file has grown past the limit it was checked against,
leaves what the checkout had, and the directories it made are removed again. The checkout's index is HEAD's, so git in the checkout reports each
carried file as changed. Nothing is asked of the person and nothing is written in the working
directory: every byte comes from a file the session may already read and goes to a checkout the
driver made. The trail records the carry beside the checkout's making
([CHECKOUT-19](#CHECKOUT-19)). A program the delegate runs in the checkout counts as run against the
turn's changes ([TURN-4](turns.md#TURN-4)) where the carry put a file into the checkout or took one
out of it, and counts in full however many paths were left as HEAD has them. Where the carry changed
nothing, the checkout holds what `checkout` gives and a program run there does not count.

The delegate is told which paths were carried, which were taken out, which were not and why, and
whether the status was read, left something out or was not answered, in the driver's words.
The planner is told the same in the answer to the spawn, once where every checkout of a fan-out was
given the same and for each checkout otherwise. A path is named only where it is short and made of
plain characters, and the rest are counted. The status is read once for a call.

**Why the status as well as the record.** The record holds what the session's tools wrote. It does
not hold what the person changed in an editor or what a formatter wrote, and a delegate checking
the tree without them reports on a tree nobody has.

**Why the status only where the tree is trusted.** A status hashes every file, which is the driver
branching on each of them, so it is read where the map vouches for the whole tree. A name the
driver recorded was typed by a planner holding nothing untrusted, so carrying it branches on
nothing.

**Why nothing is asked.** The checkout is the driver's own and the bytes are a session's own files,
so the question would be one more step with nothing for the person to decide that the planner's
request has not already put to them. What is brought back is still asked about
([CHECKOUT-14](#CHECKOUT-14)).

**Why not a copy of the working tree.** A bulk copy walks names nobody vouched for with no bound on
size ([Roads not taken](#roads-not-taken)). This is a named, bounded set of paths, each held to the
rules above.

Built. The delegate's prompt and the answer to the spawn are made from what the carry recorded for
each checkout, and the carry holds one capture across copying the rules and the bytes.

`verified-by: bravebot_agent::turn::a_delegate_given_a_checkout_with_changes_holds_the_tree_the_planner_has`
`verified-by: bravebot_agent::turn::a_checkout_with_changes_carries_only_recorded_writes_where_the_status_is_not_answered`
`verified-by: bravebot_agent::turn::a_checkout_with_changes_leaves_a_file_a_later_rule_covers_and_says_so`
`verified-by: bravebot_agent::turn::a_checkout_with_changes_names_a_redirection_through_a_link_by_the_typed_spelling`
`verified-by: bravebot_agent::turn::a_redirection_spelled_absolute_or_with_a_parent_is_recorded_by_the_typed_spelling`
`verified-by: bravebot_agent::turn::each_checkout_of_a_fan_out_is_given_the_changes`
`verified-by: bravebot_agent::turn::a_spawn_asking_for_a_checkout_it_may_not_have_starts_nothing`
`verified-by: bravebot_agent::workspace::the_changes_carried_into_a_checkout_read_as_the_working_directorys_status_does`
`verified-by: bravebot_agent::workspace::a_file_distrusted_after_the_checkout_was_made_is_carried_untrusted`
`verified-by: bravebot_agent::workspace::a_path_that_cannot_be_carried_is_named_with_why`
`verified-by: bravebot_agent::workspace::carry::a_file_with_another_name_is_not_carried`
`verified-by: bravebot_agent::workspace::a_file_whose_name_is_not_text_is_left_out_and_its_lossy_lookalike_is_carried_as_itself`
`verified-by: bravebot_agent::workspace::a_checkout_is_given_no_more_files_than_its_bound`
`verified-by: bravebot_agent::workspace::a_carried_script_is_runnable_by_its_owner_alone_and_nothing_else_is`
`verified-by: bravebot_agent::workspace::moving_the_working_directory_forgets_the_writes_recorded_under_the_old_one`
`verified-by: bravebot_agent::workspace::carry::a_file_put_in_the_place_since_the_walk_is_not_read`
`verified-by: bravebot_agent::workspace::carry::a_directory_swapped_for_a_link_during_the_walk_carries_nothing_from_outside`
`verified-by: bravebot_agent::workspace::carry::a_present_path_whose_directory_is_swapped_for_a_link_is_not_taken_for_gone`
`verified-by: bravebot_sandbox::beneath::a_directory_swapped_for_a_link_after_its_parent_was_opened_is_not_followed`
`verified-by: bravebot_sandbox::beneath::a_last_name_swapped_for_a_link_after_its_directory_was_opened_is_refused`
`verified-by: bravebot_sandbox::beneath::a_link_in_place_before_the_open_is_refused_wherever_it_stands`
`verified-by: bravebot_sandbox::beneath::a_name_that_is_not_there_or_a_file_on_the_way_is_missing`
`verified-by: bravebot_sandbox::beneath::a_pipe_at_the_last_name_is_opened_without_waiting_for_a_writer`
`verified-by: bravebot_sandbox::beneath::a_socket_at_the_last_name_is_unreadable`
`verified-by: bravebot_sandbox::beneath::a_name_with_a_parent_or_a_root_component_is_refused_before_anything_is_opened`
`verified-by: bravebot_agent::turn::a_program_a_delegate_ran_in_a_checkout_holding_the_changes_counts_as_the_turns_own`
`verified-by: bravebot_agent::turn::a_program_a_delegate_ran_in_a_checkout_given_none_of_the_changes_leaves_the_change_reported_as_never_built`
`verified-by: bravebot_agent::workspace::a_directory_replaced_by_a_file_is_carried_and_a_file_replaced_by_a_directory_is_taken_out`
`verified-by: bravebot_agent::git::a_carried_file_replaces_the_checkouts_and_is_owner_only`
`verified-by: bravebot_agent::git::a_carried_file_is_refused_where_something_else_stands_in_its_way`
`verified-by: bravebot_agent::git::a_carried_file_that_fails_part_way_leaves_what_the_checkout_had`
`verified-by: bravebot_agent::git::an_uncarried_file_goes_with_the_directories_only_it_held`
`verified-by: bravebot_agent::git::a_directory_swapped_for_a_link_during_a_carry_is_not_written_or_removed_through`
`verified-by: bravebot_agent::delegate::a_carried_summary_names_plain_paths_and_counts_the_rest`
`verified-by: bravebot_agent::tools::tests::delegate_offers::the_isolation_field_offers_a_checkout_with_the_working_directorys_changes`

## Making one

<a id="CHECKOUT-4"></a>
### CHECKOUT-4: a checkout is made only where `read_git` would open the repository, and git would write every file as it is stored

A checkout is refused, and no delegate starts, unless `read_git` would open the session's
repository: the map trusts all of its `.git` ([GIT-2](tools/read-git.md#GIT-2)) and nothing
[GIT-8](tools/read-git.md#GIT-8) declines is there. A working directory that is itself a linked
worktree is one of those.

It is also refused where git would write a file differently from the stored blob: a `filter`,
`ident` or `working-tree-encoding` attribute, `eol=crlf`, `core.autocrlf=true` or `core.eol=crlf`,
and on Windows a `text` attribute unless `core.eol=lf`. These are read from the `.gitattributes`
files in HEAD's tree, in whatever case each is named, as a file system that ignores case opens it,
from `info/attributes` and from the repository's own `config`, and they decide only whether a
checkout is refused. `config.worktree` is not read: it is the main worktree's, and git in a linked
worktree reads that worktree's own. Every line of an attributes file counts, whichever paths
its pattern matches. A `.gitattributes` file a deny rule covers, or one the map does not trust,
refuses the checkout without being read. Its contents carry its path's label
([GIT-3](tools/read-git.md#GIT-3)), so deciding from them where that label is not trusted would be
the driver branching on untrusted content. Configuration naming an attributes file elsewhere
through `core.attributesFile` or `attr.tree` refuses it too, as a status declines it. The global
and system configuration are not read, as a status does not read them
([GIT-10](tools/read-git.md#GIT-10)), so on Windows, where Git for Windows sets `core.autocrlf` in
the system file, a checkout is refused unless the repository's own configuration sets it to
`false`.

It is refused where HEAD's tree holds more than 100,000 files, more than 100,000 directories or
more than 2 GiB, a bound the driver fixes. Directories count because a tree may name one subtree
many times, and each name is walked. The sizes are read from the object store's own headers, before
any file is written and before an attributes file is read, so a tree past a bound is refused for
that bound whatever an attributes file in it sets.

It is refused where the tree holds an entry named `.` or `..`, an entry whose name holds a
separator, an entry git's own checks take for `.git` (in any case, as NTFS reads `git~1` or a name
ending in a dot or a space, or as HFS+ reads one holding a character it ignores), a path that is
not UTF-8, which no permission rule can be held against, or two paths the file system would take
for one, which takes in a tree naming one entry twice. On Windows it is also refused for a name
Git for Windows refuses: one holding a control character or one of `<>:"|?*`, which takes in a
drive prefix such as `C:x`, one ending in a dot or a space, or a device name such as `CON` or
`LPT1`.

Each refusal says which of these it was, except one caused by an entry at or under a path the map
does not trust. That refusal is one fixed sentence, the same whichever check the entry failed: its
name, a name held twice, a name the file system takes for another or cannot hold, a count of files or
directories, a size in bytes, or an object that cannot be read. An entry's name and size are content
of its path, so saying which check failed would tell the planner something the map does not let it
read ([GIT-3](tools/read-git.md#GIT-3)). Whether the sentence is the fixed one is decided from the
map's answer for the entry's path, never from the name or size. The map is asked about the path
under every name its file has, as a path an answer of `read_git` showed is ([GIT-3](tools/read-git.md#GIT-3)),
and an entry whose names were not all found is read as not trusted. A name that cannot be keyed (empty,
`.`, `..`, one holding a separator or a NUL, or one that is not UTF-8) is asked about under the path
of the tree that holds it. A bound passed by a tree that holds trusted and distrusted entries
together is the fixed sentence once any distrusted entry has been counted, since the trusted entries
alone may not pass it. A `.gitattributes` file the map does not trust is the fixed sentence too,
including one a deny rule also covers, since the sentence for a covered file would say that the
file exists. A failure while writing an entry, whatever its cause (a name too long, a full disk, a
permission error), is the fixed sentence where the entry's path is not trusted, so that the sentence
does not say which kind of failure it was.

**Why all of `.git`.** Writing a tree means following ids: a ref names a commit, the commit its
tree, the tree its entries. Following them over bytes nobody vouched for is the driver branching on
untrusted content.

**Why refuse a filter rather than run it.** A filter is a program the repository names. Running it
is running somebody else's program with nobody asked, and writing the blob unfiltered gives a file
git would not have written. A repository using LFS therefore gets no checkout.

**Why the entry names.** git refuses to check out a tree holding these. A nested `.git` would be a
repository whose configuration the person's own git reads, and two paths folded to one name would
leave one file written over another and two rules for one path ([CHECKOUT-8](#CHECKOUT-8)). On
Windows a path joined onto a drive prefix replaces the checkout's own path.

Built, and a spawn is refused where a checkout is.

`verified-by: bravebot_agent::workspace::a_checkout_is_made_only_of_a_repository_read_git_would_open`
`verified-by: bravebot_agent::git::an_attribute_or_setting_git_converts_by_refuses_the_checkout`
`verified-by: bravebot_agent::git::a_config_naming_an_attributes_file_elsewhere_refuses_the_checkout`
`verified-by: bravebot_agent::git::an_attribute_git_writes_a_file_as_stored_by_is_accepted`
`verified-by: bravebot_agent::git::an_attributes_file_a_deny_rule_covers_refuses_the_checkout`
`verified-by: bravebot_agent::git::an_attributes_file_the_map_does_not_trust_refuses_the_checkout_unread`
`verified-by: bravebot_agent::workspace::an_attributes_file_the_map_does_not_trust_refuses_a_checkout`
`verified-by: bravebot_agent::workspace::an_attributes_file_the_map_distrusts_under_another_name_refuses_a_checkout`
`verified-by: bravebot_agent::workspace::a_spawn_refused_for_an_entry_under_a_distrusted_path_gets_one_fixed_sentence`
`verified-by: bravebot_agent::git::a_tree_past_the_bound_refuses_the_checkout`
`verified-by: bravebot_agent::git::a_name_git_refuses_to_check_out_refuses_the_checkout`
`verified-by: bravebot_agent::git::two_paths_the_file_system_takes_for_one_refuse_the_checkout`
`verified-by: bravebot_agent::git::a_tree_naming_an_entry_twice_refuses_the_checkout`
`verified-by: bravebot_agent::git::a_name_windows_cannot_hold_is_refused_on_windows_alone`
`verified-by: bravebot_agent::git::each_character_and_device_name_windows_reserves_is_refused_there_alone`
`verified-by: bravebot_agent::git::the_settings_git_for_windows_applies_are_read_for_either_host_from_any_host`
`verified-by: bravebot_agent::git::a_text_attribute_is_a_conversion_only_where_git_writes_text_with_crlf`
`verified-by: bravebot_agent::git::the_hosts_text_conversion_reaches_both_places_attributes_are_read`
`verified-by: bravebot_agent::git::a_name_windows_cannot_hold_in_the_tree_refuses_a_checkout_for_a_windows_host_alone`
`verified-by: bravebot_agent::git::directories_count_against_the_file_bound`
`verified-by: bravebot_agent::git::an_attributes_file_past_the_byte_bound_is_not_read`
`verified-by: bravebot_agent::git::a_tree_past_a_bound_is_refused_for_it_before_an_attributes_file_is_read`
`verified-by: bravebot_agent::git::an_attributes_file_named_in_another_case_is_taken_for_one`
`verified-by: bravebot_agent::git::a_refusal_caused_by_an_entry_under_a_distrusted_path_does_not_say_which_check_failed`
`verified-by: bravebot_agent::git::a_bound_passed_over_trusted_and_distrusted_entries_together_is_the_fixed_refusal`
`verified-by: bravebot_agent::git::an_unreadable_object_under_a_distrusted_path_is_the_fixed_refusal`
`verified-by: bravebot_agent::git::a_refusal_while_writing_under_a_distrusted_path_is_the_fixed_refusal`
`verified-by: bravebot_agent::git::a_refused_name_is_asked_about_under_its_own_path_or_its_trees`
`verified-by: bravebot_agent::git::a_tree_nested_past_the_depth_bound_is_the_fixed_refusal_under_a_distrusted_path`
`verified-by: bravebot_agent::git::a_distrusted_attributes_file_a_deny_rule_also_covers_is_the_fixed_refusal`
`verified-by: bravebot_agent::git::the_fixed_refusal_names_no_check_and_differs_from_the_ones_that_do`
`verified-by: bravebot_agent::git::a_setting_in_config_worktree_does_not_refuse_the_checkout`
`verified-by: bravebot_agent::git::a_config_naming_an_attributes_file_elsewhere_refuses_the_checkout`

<a id="CHECKOUT-5"></a>
### CHECKOUT-5: a checkout is HEAD's tree written by the driver, and nothing is started to write it

No program is started to make a checkout: not git, and nothing a hook, `core.fsmonitor` or the
configuration names. The driver writes HEAD's tree file by file. A file keeps mode `100644` or
`100755`. A symbolic link is written as one where `core.symlinks` would have git write one, and as
a file holding its target otherwise. A link's target carries its own path's label, so whether the
link can be written does not rest on it: a NUL, which no link holds, is written as `_`, and on
Windows bytes that are not UTF-8 as U+FFFD. A submodule's entry becomes an empty directory, as git leaves
a submodule nobody initialised.

A path a deny rule covers ([PERM-7](permissions.md#PERM-7), [GIT-4](tools/read-git.md#GIT-4)) is
not written, and the delegate is told which paths were left out.

The driver then writes what git needs to know the checkout for a detached linked worktree:
`worktrees/<id>/` under the person's `.git`, holding the checkout's HEAD, the path back to the
common directory and the path to the checkout; a `.git` file in the checkout naming that entry;
and an index of HEAD's tree, in which each path left out carries git's skip-worktree flag, so git
in the checkout neither reports it removed nor commits its removal. Every byte of these is the
driver's own: two paths, a commit id, and the index of a tree the map trusts. No branch is made and
no ref under `refs/` changes. A person's own git, and a line a person approved running git, work in
the checkout as in any worktree, and `git worktree list` shows it.

Branches, tags, remote-tracking refs and `refs/stash` are in the common directory, so a checkout
shares them with the working directory and with every other checkout. A `git fetch` in one updates
a remote-tracking branch such as `upstream/main` in all of them, and fetches in several at once
fail on each other's ref locks. A `git stash pop` in one applies whatever was stashed last in any
of them, which can be the person's own entry, and drops it unless applying it conflicts.
[CHECKOUT-7](#CHECKOUT-7) says who is told.

A checkout whose directory or `worktrees/<id>/` entry already exists is refused, and what is there
is left as it was. A `worktrees` directory that is a link is refused before anything is written,
as the entry would be written wherever the link points. Two paths the file system takes for one are
found as the second is written, and a checkout refused while writing is removed with its entry.

Each checkout takes a number of its own, `c1`, `c2` and on through the session, which a resume
keeps. A delegate's number will not do: it is a path from the turn
([DELEGATE-13](delegation.md#DELEGATE-13)), so every turn has its own `d1`.

Making a checkout asks nobody, and writes nothing into the working tree. Under the sandbox mode
`read-only` no checkout is made and the spawn is refused, since the entry under `.git` is a write
to the project that mode holds programs and the file tools back from writing
([SANDBOX-22](sandboxing.md#SANDBOX-22)).

**Why not `git worktree add`.** git runs what the repository names as it checks a tree out: a
`post-checkout` hook, a `core.fsmonitor` program, a filter driver. `read_git` starts no program for
the same reason ([GIT-1](tools/read-git.md#GIT-1)).

**Why the entry leaves the person's `read_git` as it was.** [GIT-8](tools/read-git.md#GIT-8)
never reads a ref under `worktrees/`, and the entry changes nothing a read of the working directory
opens. What a program in a checkout later commits is in the repository the two share, and
[CHECKOUT-12](#CHECKOUT-12) labels it.

Built. The writing returns the paths it left out, and the delegate is told them
([CHECKOUT-7](#CHECKOUT-7)). The session numbers its checkouts from 1. Before each checkout it
reads the names of the entries in this working directory's `checkouts/<key>` directory and in the
repository's `worktrees/` directory, and raises its next number to follow the highest `c<number>`
there where that is higher, whatever the entry is and whether any record lists it. It takes `c` and
up to six digits and no other name, reads at most 10,000 entries of a directory, and reads names
only, never what is in an entry. A directory that is a link or cannot be read holds no number. A
resume numbers the next one after the
highest it brings back ([CHECKOUT-16](#CHECKOUT-16)), or after the highest name in those two
directories where that is higher. A number that is taken after all, as another session opening at the
same time took it, is passed over, up to 17 numbers in all. Past that the checkout is refused in a
sentence that names the last directory it tried, the number of numbers it tried, and says to remove
old checkouts with `/checkouts remove` or to run `git worktree prune` in the working directory.
The sentence holds only text written here and the path the driver chose.

`verified-by: bravebot_agent::git::a_checkout_writes_heads_tree_as_a_detached_linked_worktree`
`verified-by: bravebot_agent::git::git_reads_the_checkout_as_a_clean_detached_worktree`
`verified-by: bravebot_agent::git::a_path_a_deny_rule_covers_is_left_out_and_marked_skip_worktree`
`verified-by: bravebot_agent::workspace::a_file_a_deny_rule_covers_is_left_out_of_a_checkout`
`verified-by: bravebot_agent::git::a_checkout_starts_no_program_the_repository_names`
`verified-by: bravebot_agent::git::a_checkout_where_one_exists_is_refused_and_leaves_it_alone`
`verified-by: bravebot_agent::git::a_refusal_while_writing_removes_only_what_the_checkout_made`
`verified-by: bravebot_agent::git::a_worktrees_link_declines_the_checkout`
`verified-by: bravebot_agent::git::a_link_target_holding_a_nul_is_written_with_an_underscore`
`verified-by: bravebot_agent::workspace::each_checkout_is_a_numbered_workspace_under_the_state_directory`
`verified-by: bravebot_agent::workspace::a_checkout_is_numbered_past_the_entries_left_in_the_repository`
`verified-by: bravebot_agent::workspace::a_checkout_is_numbered_past_the_directories_the_sweep_leaves`
`verified-by: bravebot_agent::workspace::a_checkout_refused_for_taken_numbers_names_the_path_the_count_and_the_removal`
`verified-by: bravebot_agent::git::the_highest_checkout_number_is_read_from_plain_names_only`
`verified-by: bravebot_agent::turn::under_read_only_a_spawn_asking_for_a_checkout_makes_none`

<a id="CHECKOUT-6"></a>
### CHECKOUT-6: a checkout lives under the state directory, keyed by the workspace

A checkout is made at `~/.bravebot/checkouts/<workspace key>/<id>`, keyed by the workspace as a
language server's cache is ([LSP-10](tools/lsp.md#LSP-10)). Each directory on the way, and every
directory in the checkout, is created at the mode [STATE-1](state-directory.md#STATE-1) gives, and
the checkout's own directory is created rather than adopted: a name something already holds is
refused, as the session's own directory refuses one ([TRUST-14](trust-map.md#TRUST-14)). A file is
written readable by its owner alone, `0600`, or `0700` where the tree marks it executable, since the
owner's execute bit is the one git compares.

A session that keeps no record ([incognito.md](incognito.md)), or a machine with no state
directory ([STATE-2](state-directory.md#STATE-2)), makes its checkouts in the system temporary
directory instead, on the terms the session's own directory is made there, under a name of a third
kind beside the session's and a local server's. They go when the session ends
([TRUST-15](trust-map.md#TRUST-15)), with their `worktrees/<id>/` entries. Each entry is removed
first, and then the directory holding every checkout is removed as the session's own directory is:
the session waits a quarter of a second at most for it on Unix, and what is left is taken by the
next session's sweep ([TRUST-25](trust-map.md#TRUST-25)). On Windows the removal is waited for in
full. No entry names a checkout that is gone, so a session that ends before the removal has
finished leaves a directory and no entry. A session killed outright before it removed the entries
leaves them in the person's `.git`, naming a checkout that is gone.

**Why not the system temporary directory everywhere.** A checkout holding work nobody has applied
has to last through a reboot and a few idle days. macOS removes files there that go unused for
days, and many Linux systems clear it at boot.

**Why not inside the workspace.** Under `.git`, a file a delegate wrote nobody vouched for would
distrust a path inside `.git` and close `read_git` for the whole repository
([GIT-2](tools/read-git.md#GIT-2)). Anywhere else in the tree, it is a directory every build,
search and `git status` of the person's has to skip, and build tools in it walking up the tree
would find the person's own configuration.

Built. Ending the session removes only each checkout's `worktrees/<id>` entry
(`TemporaryCheckouts::drop`), and the directory holding every checkout goes through the
`SessionScratch` bounded removal, not one checkout after another. The one test asking from a session
that has no state directory asks through a definition
([CHECKOUT-2](#CHECKOUT-2)); a leftover directory of a killed session is taken by the scratch
sweep, and its `worktrees/<id>` entries are not. A leftover directory or entry does not block a
later checkout: the session numbers past it ([CHECKOUT-5](#CHECKOUT-5)).

`verified-by: bravebot_agent::workspace::each_checkout_is_a_numbered_workspace_under_the_state_directory`
`verified-by: bravebot_agent::workspace::a_checkout_is_keyed_by_the_workspace_and_readable_by_its_owner_alone`
`verified-by: bravebot_agent::workspace::a_session_with_no_state_directory_makes_its_checkouts_in_the_temporary_directory`
`verified-by: bravebot_agent::workspace::checkouts::leaving_does_not_wait_for_a_temporary_checkout_that_is_slow_to_go`
`verified-by: bravebot_agent::workspace::checkouts::no_entry_names_a_checkout_that_is_gone_when_the_removal_stops`
`verified-by: bravebot_agent::git::removing_only_an_entry_leaves_the_directory_and_the_other_entries`
`verified-by: bravebot_agent::git::removing_only_an_entry_goes_through_no_link`
`verified-by: bravebot_agent::scratch::a_half_removed_checkouts_directory_is_taken_for_a_leftover`
`verified-by: bravebot_agent::turn::a_definition_asking_for_a_checkout_with_no_state_directory_is_given_a_temporary_one`
`verified-by: bravebot_agent::incognito::a_checkout_is_not_made_under_the_state_directory`

## Working in one

<a id="CHECKOUT-7"></a>
### CHECKOUT-7: a delegate's workspace is its checkout

A delegate in a checkout works in a workspace whose root is the checkout. The directories the
parent had opened beside its working directory, and the session's own directory, stay reachable
as they were, and so does the rule holding the file tools to the workspace
([PERM-16](permissions.md#PERM-16)). The working directory is not reachable from it, and the
checkout is reachable from no run but that delegate and the delegates it starts. Where the
permission mode reaches a path outside the workspace for the delegate
([PATHREQ-7](tools/request-path.md#PATHREQ-7)), the working directory and every checkout the session
made are left out of that reach, and the delegate's programs are given no write row for either
([SANDBOX-28](sandboxing.md#SANDBOX-28)).

Where that cannot hold, a checkout is refused and no delegate starts: where a directory the parent
opened ([TRUST-9](trust-map.md#TRUST-9)) holds the working directory or the checkout, or where the
working directory holds the checkout, as it does for a session in the home directory. The
refusal the planner is given names that directory and says the person can close it with
`/add-dir close` and its path, or start bravebot again without it.

A path refused for being outside the workspace says, where the directory to open holds the working
directory, that no delegate is given a checkout while that directory is open. The directory to open
is the one a file is in, and the directory itself where the path names one. For a file, a read names
the drop first, which reaches the file and costs nothing. A directory that holds nothing of the
kind is offered without the warning.

The warning is given where the directory is opened as well, by `/add-dir` and by `--add-dir`, and
not only where a read or a spawn is refused afterwards, which is after the planner has spent the
turn and when the person's two ways out both discard the conversation. It is decided from the
directory's resolved path and the working directory's, both of which a person typed, and says
what the refusals above say: while the directory is open no delegate is given a checkout.

What follows from the root follows unchanged. A command line starts at the checkout's root
([CMDLINE-12](tools/command-line.md#CMDLINE-12)), a hook runs there
([HOOK-4](hooks.md#HOOK-4)), and a relative path means a path in the checkout.

The delegate is told, in the driver's words, which commit the checkout holds, that changes the
person has not committed are not in it except those the call carried in
([CHECKOUT-23](#CHECKOUT-23)), which paths a deny rule left out, that a `git fetch` in
it updates the refs of the working directory and of every other checkout, and that it shares one
stash with them, so it is not to use `git stash` ([CHECKOUT-5](#CHECKOUT-5)).

The planner is told those last two parts too, in the description of `isolation` and in the answer
to a spawn that made one checkout or several. Where its list holds `run`, it is told to fetch once
itself before starting the delegates that need a fetch, and where it does not, to ask one of them
for it. With or without `run`, it is told not to ask a delegate in a checkout to use `git stash`.

The delegate's own scratch directory is made in the session's directory and not in the checkout
([DELEGATE-34](delegation.md#DELEGATE-34)). The session's directory is reachable as above, the
directory is not part of the checkout, and removing the checkout does not remove it.

**Why reach without a person opening it.** On grounds like those the session's own directory is
reached on ([TRUST-16](trust-map.md#TRUST-16)): it was created here and is owned by this account.
That directory is also empty, and a checkout is not. What stands in for that is that a checkout
holds what the driver wrote into it from a `.git` the map trusts in full, and where the call carried
the working directory's changes the files it copied from there ([CHECKOUT-23](#CHECKOUT-23)), and
each file in it carries the label the same path has in the working directory
([CHECKOUT-8](#CHECKOUT-8)), so the reach brings no file into the session that nobody has an answer
about.

Built. The overlap refusals are made before anything is created. The delegate is told the commit,
that changes not committed are not in it, the paths left out, and that its refs and its stash are
shared. The answer to the spawn names the commit and says the refs and the stash are shared, and so
does the description of `isolation`.

`verified-by: bravebot_agent::turn::a_delegate_given_a_checkout_writes_there_and_not_in_the_working_directory`
`verified-by: bravebot_agent::workspace::each_checkout_is_a_numbered_workspace_under_the_state_directory`
`verified-by: bravebot_agent::workspace::a_checkout_is_refused_where_it_would_overlap_a_tree_the_session_opened`
`verified-by: bravebot_agent::workspace::the_working_directory_and_a_checkout_are_not_reachable_from_each_other`
`verified-by: bravebot_agent::workspace::a_directory_the_parent_opened_is_still_reachable_from_its_delegates_checkout`
`verified-by: bravebot_agent::workspace::a_delegates_checkout_records_its_own_root_and_carries_its_parents_records`
`verified-by: bravebot_agent::workspace::the_sessions_own_directory_is_still_reachable_from_its_delegates_checkout`
`verified-by: bravebot_agent::workspace::the_rule_holding_the_file_tools_to_the_workspace_holds_inside_a_checkout`
`verified-by: bravebot_agent::turn::a_delegate_in_a_checkout_starts_its_own_delegates_in_that_checkout`
`verified-by: bravebot_agent::turn::a_delegate_in_a_checkout_is_given_its_own_scratch_directory_in_the_sessions`
`verified-by: bravebot_agent::workspace::a_checkout_refusal_names_the_added_directory_that_holds_the_working_directory`
`verified-by: bravebot_agent::workspace::a_checkout_refusal_names_the_added_directory_that_holds_the_checkouts`
`verified-by: bravebot_agent::workspace::a_read_refusal_for_a_directory_holding_the_workspace_says_what_opening_it_costs`
`verified-by: bravebot_agent::workspace::a_directory_the_planner_names_is_offered_as_itself`
`verified-by: bravebot_agent::workspace::a_file_or_a_new_name_is_still_offered_through_the_directory_it_is_in`
`verified-by: bravebot_agent::workspace::a_directory_that_holds_the_working_directory_is_the_one_that_ends_checkouts`
`verified-by: bravebot_tui::app::tests::remainder::add_dir_of_a_directory_holding_the_project_says_it_ends_checkouts`
`verified-by: bravebot_cli::main::a_directory_holding_the_working_directory_is_said_to_end_checkouts`
`verified-by: bravebot_agent::turn::the_answer_to_a_spawn_in_a_checkout_says_the_checkouts_share_the_repositorys_refs`
`verified-by: bravebot_agent::tools::tests::delegate_offers::the_isolation_field_says_checkouts_share_refs_and_who_fetches_once`
`verified-by: bravebot_agent::workspace::a_delegate_in_a_checkout_is_not_reached_into_the_working_directory_or_another_checkout`
`verified-by: bravebot_agent::confine::tests::a_bypass_stage_of_a_delegate_in_a_checkout_is_given_no_row_for_the_working_directory`

<a id="CHECKOUT-8"></a>
### CHECKOUT-8: a file in a checkout is labelled as the same path in the working directory is

As a checkout is made, each rule the map holds under the working directory is copied to the same
relative path under the checkout, and what was said about the workspace
([TRUST-7](trust-map.md#TRUST-7)) answers for every path no copied rule names. Rules that land on
one path under the checkout, because the one-letter fold joins their spellings under the working
directory, are copied as the weakest of them (a distrust, then an undecided boundary, then a
trust), as the working directory reads them, and a rule already at a path a copy lands on is
weighed the same way, so a copy never turns a refusal into a grant. Re-spelling the map
for a new root, as `/cd` does ([TRUST-13](trust-map.md#TRUST-13)), is not that: every rule would
still name the file it named, and none would answer for a path in the checkout.

The copied rules join the session's live file authority as rules outside the project. A write in
the checkout is then recorded under the checkout's path ([TRUST-4](trust-map.md#TRUST-4),
[TRUST-5](trust-map.md#TRUST-5)), comes back to the session as any delegate's decision does
([DELEGATE-11](delegation.md#DELEGATE-11)), and is kept in the session record in full, as a rule
outside the project is ([TRUST-6](trust-map.md#TRUST-6)). A checkout's rules go when it is
removed, except those that distrust a path, which [CHECKOUT-12](#CHECKOUT-12) keeps.

`~/.bravebot` is read as trusted by provenance ([TRUST-11](trust-map.md#TRUST-11)). A checkout is
not: it holds a project's files, and is read through the map whatever directory it is in.

**Why the path's own rule.** `read_git show HEAD:<path>` is labelled by all of `.git` and by the
rule over `<path>` ([GIT-3](tools/read-git.md#GIT-3)), and when a checkout is made its file at
`<path>` holds exactly those bytes. With all of `.git` trusted ([CHECKOUT-4](#CHECKOUT-4)), the
meet of the two is the path's own rule.

Built. The copy is of the live authority's rules under the working directory, so a write in a
checkout is recorded under the checkout's path and comes back as any delegate's decision does.
Removing a checkout withdraws its rules except those that distrust a path.

`verified-by: bravebot_agent::workspace::a_checkout_is_labelled_as_the_working_directory_is`
`verified-by: bravebot_agent::workspace::a_checkout_is_removed_unless_something_was_done_in_it`
`verified-by: bravebot_core::trust::a_copied_subtree_answers_as_the_original_does`
`verified-by: bravebot_core::trust::a_copy_of_an_undecided_root_is_not_answered_by_a_broader_rule`
`verified-by: bravebot_core::trust::a_copy_carries_a_refusal_under_a_name_only_the_simple_fold_joins`
`verified-by: bravebot_core::trust::a_copy_of_a_distrust_and_a_trust_under_the_pair_the_simple_fold_joins_is_untrusted`
`verified-by: bravebot_core::trust::a_copy_of_two_rules_that_share_a_destination_is_the_weakest_of_them`
`verified-by: bravebot_core::trust::a_copy_does_not_replace_a_refusal_already_at_its_destination`
`verified-by: bravebot_core::trust::withdrawing_a_subtree_keeps_what_distrusts_a_path`
`verified-by: bravebot_core::trust::withdrawing_a_subtree_drops_a_trust_the_simple_fold_joins_and_the_full_fold_does_not`
`verified-by: bravebot_core::file_authority::a_rooted_handle_files_a_relative_name_under_its_root`
`verified-by: bravebot_core::file_authority::a_rooted_handle_keeps_whitespace_at_the_end_of_a_name_and_of_its_root`
`verified-by: bravebot_core::file_authority::copying_a_subtree_moves_no_revision`

<a id="CHECKOUT-9"></a>
### CHECKOUT-9: permission rules hold in a checkout as in the working directory, and nothing in a checkout is read as configuration

A rule's relative specifier ([PERM-3](permissions.md#PERM-3)) is held against the checkout's
root, so a rule denying a read of `.env` refuses a read of `<checkout>/.env`. An absolute
specifier under the working directory is copied to the checkout as the trust rules are. What a
person answered about a credential a read turned up
([CRED-15](credential-protection.md#CRED-15)) is not copied, as a move with `/cd` drops it
([TRUST-13](trust-map.md#TRUST-13)).

Nothing in a checkout is read as a source: not its `.bravebot/settings.json`
([PERM-15](permissions.md#PERM-15)), not its `.bravebot/agents/`
([DELEGATE-20](delegation.md#DELEGATE-20)) and not its `AGENTS.md`. The delegate has the
working directory's, as they were resolved before the turn. What it is told about where it works
is the checkout.

A delegate in a checkout keeps no definition memory ([MEMORY-2](definition-memory.md#MEMORY-2)),
and the answer to the spawn says so.

**Why.** A checkout is the same tree at HEAD, and a rule written about the project is a rule about
it. A source read from it would be a second copy of the project's configuration, which a delegate
writing there could change for the delegates it starts.

**Why no memory.** The memory file is in the working directory, which the delegate does not
reach. The checkout's copy is HEAD's, and what the delegate wrote to it would stay in the checkout
until a person brought it back.

Built. A relative specifier is held against the checkout's root, since the delegate keeps the
relative gate names. An absolute specifier under the working directory is copied to the checkout
in the delegate's own copy of the rules, as another spelling of the same rule, so it is withdrawn
with the delegate. A rule whose written-out stretch stops short of the working directory, or holds
a wildcard before it, is not copied. Nothing in a checkout is read as a source, and a delegate in
one is given no definition memory. The answer to the spawn says so.

`verified-by: bravebot_agent::turn::a_delegate_in_a_checkout_reads_the_working_directorys_instructions`
`verified-by: bravebot_agent::turn::a_delegate_given_a_checkout_writes_there_and_not_in_the_working_directory`
`verified-by: bravebot_agent::turn::a_deny_rule_with_an_absolute_specifier_holds_in_a_delegates_checkout`
`verified-by: bravebot_agent::turn::a_deny_rule_with_a_relative_specifier_holds_in_a_delegates_checkout`
`verified-by: bravebot_agent::turn::a_delegate_in_a_checkout_is_not_told_of_its_definitions_memory`
`verified-by: bravebot_agent::turn::a_line_in_a_checkout_does_not_write_a_memory_nothing_could_record`
`verified-by: bravebot_agent::turn::a_delegate_in_a_checkout_reads_nothing_the_checkout_holds_as_a_source`
`verified-by: bravebot_agent::turn::what_a_person_answered_about_a_credential_is_not_copied_to_a_delegate_in_a_checkout`
`verified-by: bravebot_core::permissions::a_rule_under_the_working_directory_is_copied_to_the_checkout`
`verified-by: bravebot_core::permissions::a_rule_outside_the_working_directory_is_not_copied_to_the_checkout`
`verified-by: bravebot_core::permissions::a_refusal_is_copied_by_the_full_fold_and_a_grant_by_the_simple_fold`
`verified-by: bravebot_core::permissions::a_rule_is_copied_across_the_pair_the_simple_fold_joins`
`verified-by: bravebot_core::permissions::a_copy_of_a_refusal_and_a_grant_that_share_a_destination_is_refused`
`verified-by: bravebot_core::permissions::a_refusal_is_copied_from_the_other_unicode_form_of_the_working_directory`
`verified-by: bravebot_core::permissions::a_rule_is_not_copied_from_another_name_or_a_grant_from_another_unicode_form`

<a id="CHECKOUT-10"></a>
### CHECKOUT-10: a command vouched for in the working directory is asked about again in a checkout

An entry a person vouched for this session names the tree it was given in
([RUN-8](tools/run.md#RUN-8)), and a checkout is not that tree. A line remembered past the session
([RUN-19](tools/run.md#RUN-19)) names no tree and is spelled against the workspace root, which in a
checkout would be the checkout's, so in a checkout it is not honoured. A run in a checkout is asked
about unless an entry made this session names the checkout. The same holds for the person's yes to
the startup question when it said confined lines run without asking ([RUN-5](tools/run.md#RUN-5)):
the answer is keyed to the working directory, so a line the sandbox holds is asked about in a
checkout.

**Why.** `sh check.sh` vouched for at the root is a statement about the file the root holds, and
the checkout's file at that path may differ.

Built. A delegate in a checkout is given no remembered lines, an entry made this session names
the tree it was given in, and a confined-lines answer is honoured only by a policy whose root is the
directory the answer names.

`verified-by: bravebot_agent::turn::a_command_vouched_for_in_the_working_directory_is_asked_about_again_in_a_checkout`
`verified-by: bravebot_core::policy::the_answer_given_for_the_working_directory_does_not_cover_a_checkout`
`verified-by: bravebot_agent::confined_lines::trust_of_the_directory_does_not_answer_a_held_line_in_a_checkout`

<a id="CHECKOUT-11"></a>
### CHECKOUT-11: a write in a checkout asks what the same write in the working directory asks

A path in a checkout takes every gate the same path in the working directory takes, and asks the
same question. The session's own directory is held to the same rule
([TRUST-16](trust-map.md#TRUST-16)): a place to write is not a place writes stop being asked about.

Bringing the file back asks again ([CHECKOUT-14](#CHECKOUT-14)). Whether the first question can go
is an open question below.

Built. A path in a checkout carries the rule the same path has in the working directory
([CHECKOUT-8](#CHECKOUT-8)), so it takes the gates that path takes.

`verified-by: bravebot_agent::turn::a_write_in_a_checkout_asks_what_the_same_write_in_the_working_directory_asks`

<a id="CHECKOUT-12"></a>
### CHECKOUT-12: `read_git` in a checkout is routed by the driver's record, and history anywhere in the session meets the checkouts' rules

A question about the checkout's repository is answered from the common directory and the
`worktrees/<id>/` entry the driver recorded when it made the checkout. `<checkout>/.git` is never
read. The files a read opens are the entry's HEAD and index beside the common directory's own, and
[GIT-2](tools/read-git.md#GIT-2)'s rules are held against that list. A status
([GIT-11](tools/read-git.md#GIT-11)) is then answered in the checkout on its usual terms.

An answer about the repository's history, in the working directory or in any checkout, is labelled
by the rule over each path it showed there and by the rule over the same path in every checkout of
that repository the session has made ([GIT-3](tools/read-git.md#GIT-3)). A rule that distrusts a
path in a checkout is kept for this after the checkout is removed, for as long as the session
lasts. The path in a checkout is asked under the name the driver recorded it by alone: the other
names of a file in a checkout are not looked up (see Known costs).

**Why not the file.** A delegate can overwrite it, and what it names would then choose which
repository is read.

**Why the checkouts' rules.** The checkouts and the working directory share one repository, so a
commit or a branch a program made in a checkout is history the working directory reads. Labelled by
the working directory's rule alone, a file a write left untrusted in the checkout would reach the
planner as trusted through that history. The meet is taken over the paths
[GIT-3](tools/read-git.md#GIT-3) already labels an answer by, so it adds no decision of its own.

Built. `read_git` in a checkout opens the common directory and the entry the driver recorded under
`worktrees/<id>/`, whose `HEAD` and index it reads beside the common directory's own, and never the
checkout's `.git`. Every file it opens is held against the rules, the entry's among them. An answer
about history is labelled by the rule over each path in the checkouts as well as in the working
directory, and a rule that distrusts a path outlives its checkout.

`verified-by: bravebot_agent::workspace::read_git_in_a_checkout_is_answered_without_reading_its_dot_git`
`verified-by: bravebot_agent::workspace::a_checkout_reads_the_entrys_head_and_index_not_the_common_directorys`
`verified-by: bravebot_agent::workspace::a_rule_over_a_file_the_entry_holds_declines_a_read_in_a_checkout`
`verified-by: bravebot_agent::workspace::a_distrusted_path_in_a_checkout_labels_history_that_shows_it`

## Bringing work back

<a id="CHECKOUT-13"></a>
### CHECKOUT-13: the paths that can come back are the ones the driver recorded, and the ones a trusted status lists

A checkout's candidate paths are, first, every path the driver recorded a file effect on in it: a
`write_file`, an `edit_file`, and a redirection a command line wrote through
([CMDLINE-5](tools/command-line.md#CMDLINE-5)). A name the planner typed was chosen by a planner
holding nothing untrusted, so it is routing. A name a `path_ref` gave came out of a directory
nobody vouched for, and no planner is shown it ([WRITE-4](tools/write-file.md#WRITE-4)), so a
write through one is counted and its path never named. Second, where a status over the checkout would be answered
([GIT-11](tools/read-git.md#GIT-11)), the paths it lists. Where it would not, a file a program
wrote is not found, and wherever the candidates are given they say the status could not be read.

No path is a candidate for differing from HEAD on a comparison of bytes the driver made. A path a
deny rule covers is never one.

Half built. The driver records the name the planner typed for each file a `write_file` or an
`edit_file` wrote in the checkout. It records a redirection's name once the line has ended, where
the line left a file there and the credential scan did not take it back out. A name is placed by
its spelling, with `.` and `..` resolved and nothing on disk read, so a link is recorded by its own
name and not by its target's. A redirection is recorded under its directory as the planner typed
it, followed by the rest of the path, and not under where a link in that directory led. A write
through a reference is counted. A name outside the checkout, in scratch or an added directory, is
not recorded. A path a deny rule covered when it was written is never recorded, since that write
was refused. One a rule added later covers stays recorded, and that rule would refuse bringing it
back ([CHECKOUT-14](#CHECKOUT-14)). The report and
`/checkouts` give only these names. `apply_checkout` and `/checkouts apply` also read a status over
the checkout each time they are used, as `Workspace::checkout_status_since_made`, compared with the
commit the checkout was made at rather than its current `HEAD`, so a file a program later commits
there is still found: `HEAD`, the index and the working tree agree on a committed file, and a
status against `HEAD` would not list it. The comparison is on the terms of
[CHECKOUT-12](#CHECKOUT-12) with the map's trust over the whole checkout asked of the checkout's own
path: one distrusted path in it, or a deny rule over a file the status reads, declines it, and the
apply says the status could not be read. A listed path is a candidate for that call, with the names
the driver recorded. One it lists as deleted is a removal, a candidate on the terms of
[CHECKOUT-14](#CHECKOUT-14). It lists each untracked file, whatever
`status.showUntrackedFiles` says, so a directory of new files names the files in it. A status that
left something out, whether a path a rule withholds, a file git would convert on the way in, a
conflict or a cut or late answer, says so beside the result, and nothing that was left out is a
candidate. It is not read where `paths` names only paths the driver recorded itself. No path is a
candidate for differing from HEAD on the driver's own comparison: the paths are the ones the status
printed.

`verified-by: bravebot_agent::workspace::a_checkout_records_the_paths_written_in_it`
`verified-by: bravebot_agent::turn::a_kept_checkout_is_named_with_the_paths_written_in_it`
`verified-by: bravebot_agent::turn::a_kept_checkouts_redirection_through_a_link_is_named_by_the_typed_spelling`
`verified-by: bravebot_agent::workspace::a_checkouts_status_lists_what_changed_there_and_what_was_deleted`
`verified-by: bravebot_agent::workspace::a_checkouts_status_is_declined_where_a_path_is_distrusted_and_says_what_it_left_out`
`verified-by: bravebot_agent::turn::a_file_a_program_committed_in_a_checkout_is_offered_back`


<a id="CHECKOUT-14"></a>
### CHECKOUT-14: a file comes back as a write through the gate, one path at a time

`apply_checkout` takes two routing fields: `checkout`, the number of a checkout the session keeps
([CHECKOUT-5](#CHECKOUT-5)), and an optional `paths`, a subset of that checkout's candidates.
Without `paths` it takes every candidate. A number the session keeps no checkout for, or a path that
is not a candidate, is refused.

Each path is a write of the checkout file's bytes to the same path in the working directory,
through the gate a `write_file` with `contents_ref` takes ([tools/write-file.md](tools/write-file.md)).
Each is put to the person, even where [TRUST-4](trust-map.md#TRUST-4)'s table would ask nothing, a
yes is bound to that path alone ([WRITE-3](tools/write-file.md#WRITE-3)), and the map, the
permission rules and a rewind treat it as any write. The bytes keep the label the checkout's path
gives them, so a file a write left untrusted there is still untrusted once it has come back, and the
destination is recorded as [TRUST-4](trust-map.md#TRUST-4)'s table says. A path the working
directory does not reach, which a directory made a link since the checkout was made can be, is
refused before its file is read out of the checkout and before anybody is asked
([TRUST-10](trust-map.md#TRUST-10)).

The person is shown the difference between their file as it is and the checkout's. Where the
driver's record holds a write to that path in the working directory after the checkout was made,
the prompt says so. The driver does not decide whether the person's file changed in between, since
that is a comparison of bytes.

A path the status lists as removed is a removal, described below.

`/checkouts apply` is the same operation, typed by a person, and asks the same questions. The
number is the person's own typing, so no planner and no turn is involved. The sandbox mode
`read-only` holds `apply_checkout` and not this command, since the person is the one writing
([SANDBOX-22](sandboxing.md#SANDBOX-22)).

**Why not a merge.** A git merge would put bytes in the person's tree with nothing recorded in the
map. That is the cost the map already carries for a file another process drops into a trusted
directory, and this program would be paying it on purpose.

Half built. `apply_checkout` takes `checkout`, the number the report gave a kept checkout, and
`paths`, which are checked against the candidates the driver recorded by name before anything is
written. A path that is not one, or a number the session keeps nothing for, refuses the whole call.
Without `paths` it takes every named candidate. Each is read from the checkout only as a plain file
with no link followed anywhere between the checkout's root and the file. The file is opened beneath
the checkout's root one name at a time, each name in the directory opened before it, as
[CHECKOUT-23](#CHECKOUT-23) opens a carried file, and its kind and size are those of the file
opened. The text is read from that file and no more than 16 MiB of it, so a link a program in the
checkout puts in place of the file or of a directory on the way during the read is refused as a
link, and a file that grows past 16 MiB after its size was taken is refused as too large. A file
with more than one hard link is refused before any byte is read, from the link count of the file
opened, so a hard link a program in the checkout made to a file outside it is not offered as a
write; the refusal says the file has another name. The file is labelled as the map labels
the checkout's path ([CHECKOUT-8](#CHECKOUT-8)), which is the working directory's rule unless a
write in the checkout has distrusted it since, and written to the same path in the working
directory through the gate a `write_file` takes: the credential scan, the permission rules and the
single question per path. The question is asked wherever the trust map's table would ask nothing,
and the person is shown the difference from their file as it is now. The trail records an apply
that brought a file back ([CHECKOUT-19](#CHECKOUT-19)), and a call to the tool from a delegate is
refused at dispatch ([DELEGATE-35](delegation.md#DELEGATE-35)).

The driver records the names the session wrote in the working directory, by the spelling the
planner typed, in the order the writes were made, and a checkout remembers how many there had been
when it was made. The question says so where a later write names the path. That covers a
`write_file`, an `edit_file`, a redirection and an apply, from the planner or from a delegate that
shares the working directory. A write through a reference is not named, and a program's own write
is not seen, so the note is absent for those and says nothing about the bytes.

`/checkouts apply <n>` takes every named candidate of the checkout through the same loop, from the
person's typing, with the session's trust map, permission rules and mode, and a fresh policy whose
only context is that request. The trust map comes back changed where a file landed untrusted.
`/checkouts apply <n> <path> ...` takes only the paths typed, split at white space, each checked
against the candidates as `apply_checkout`'s `paths` are: one that is not a candidate refuses the
whole command before anything is asked, and a path typed twice is asked about once.

A path a status lists as deleted, in the index or in the working tree, where the checkout holds
nothing at it or a directory, is a removal. It is a candidate, may be named in `paths`, and is
applied to the working directory before any file is written, so the files under a directory that
took a file's place can be written. A rewind puts such a file back after it removes them, and drops
the directories that leaves empty. A file the checkout was made without, which a deny rule or a
sparse layout leaves out, is not a deletion and is never removed, and nor is a file whose deletion
was carried into the checkout ([CHECKOUT-23](#CHECKOUT-23)). The session records both as the
checkout is made, so neither a rule lifted later nor a change to the checkout's index makes one a
removal. Where a file is still at the path
in the checkout, as `git rm --cached` leaves it, or a link stands there or on the way, the path is
named and left, and asking for it by `paths` is refused.

A removal takes what a write of the path takes: the deny rules, the single question and the stamp
the question was drawn on. The removal also compares the file's change token, taken when the
question was drawn, so a file that another program saved while the question was up stays, as does
one with no modification time. The question says the
file is deleted and shows every line it holds now as removed. A file that is not UTF-8 text, or
that could not be read, has no lines to show, and the question says that what it holds is not
shown. No rule, standing answer or mode that answers writes unasked answers it: a person is asked
in every mode but plan and bypass ([MODE-2](permission-modes.md#MODE-2)). Bypass answers it as it
answers every write, one that empties a file included
([MODE-4](permission-modes.md#MODE-4)). The file is backed up first, within the bound a write's
backup has, so a rewind and `/undo` put it back with the permission bits it had, and its path is
distrusted afterwards. A file the checkout turned into a directory, or a directory it turned into
a file, is removed before what replaces it is written, and a rewind puts it back in the same
order. Only a path that the commit the checkout was made at holds is removed. A link in
the file's place or on the way to it, a directory, a file over 16 MiB and a path that already holds
nothing are named and nothing is asked. In a one-shot run a removal is not put to the program that
approves writes, since that program is told a path and contents and a removal would read to it as
an empty file ([CLI-36](cli.md#CLI-36)).

A path the status lists as untracked or changed is brought back as a recorded one is.

Not built: a file written through a reference. A file to be brought back that is over 16 MiB, or
that is not text, is named and left.

`verified-by: bravebot_agent::turn::the_question_says_the_working_directory_was_written_since_the_checkout`
`verified-by: bravebot_tui::confirm::write::a_write_since_the_checkout_is_said_in_the_question`

`verified-by: bravebot_agent::turn::a_kept_checkouts_file_comes_back_through_a_question_the_table_would_not_ask`
`verified-by: bravebot_agent::turn::declining_the_question_brings_nothing_back`
`verified-by: bravebot_agent::turn::only_a_recorded_path_of_a_kept_checkout_is_brought_back`
`verified-by: bravebot_agent::workspace::a_checkouts_candidate_is_read_with_its_paths_label_and_nothing_else_is_read`
`verified-by: bravebot_agent::workspace::a_checkout_file_swapped_for_a_link_during_its_read_offers_nothing_from_outside`
`verified-by: bravebot_agent::workspace::a_checkout_file_with_another_name_is_not_read`
`verified-by: bravebot_agent::workspace::a_checkout_file_is_read_from_the_file_it_opened`
`verified-by: bravebot_agent::workspace::a_checkout_file_that_grows_past_the_ceiling_after_its_size_was_taken_is_too_large`
`verified-by: bravebot_agent::turn::a_typed_checkouts_apply_asks_about_each_recorded_file`
`verified-by: bravebot_tui::app::tests::remainder::the_checkouts_command_lists_and_removes_by_number`
`verified-by: bravebot_tui::checkouts_command::apply_a_number_and_paths_brings_back_only_those_paths`
`verified-by: bravebot_agent::turn::a_typed_checkouts_apply_with_paths_asks_only_about_those_paths`
`verified-by: bravebot_agent::turn::a_checkout_file_whose_directory_leaves_the_working_directory_is_refused_before_the_person_is_asked`
`verified-by: bravebot_agent::turn::a_checkout_file_that_cannot_land_does_not_stop_the_files_after_it`
`verified-by: bravebot_agent::turn::a_file_a_program_wrote_in_a_checkout_comes_back_by_its_status`
`verified-by: bravebot_agent::turn::a_kept_checkouts_redirection_through_a_link_is_named_by_the_typed_spelling`
`verified-by: bravebot_ui_bridge::checkouts::a_later_turn_is_told_the_working_directory_was_written_since_the_checkout`
`verified-by: bravebot_agent::turn::a_removal_is_not_asked_about_for_a_link_a_directory_or_an_absent_file`
`verified-by: bravebot_agent::turn::a_file_left_out_of_a_checkout_is_never_removed`
`verified-by: bravebot_agent::turn::a_deletion_carried_into_a_checkout_is_not_a_removal`
`verified-by: bravebot_agent::turn::a_checkout_recorded_without_the_paths_it_never_held_removes_nothing`
`verified-by: bravebot_agent::turn::a_file_of_the_persons_keeps_a_directory_a_checkout_turned_into_a_file`
`verified-by: bravebot_sandbox::beneath::a_mode_gives_only_permission_bits_and_only_to_a_new_file`
`verified-by: bravebot_agent::turn::an_edit_deny_rule_refuses_a_checkouts_removal`
`verified-by: bravebot_agent::permission_mode::a_removal_is_not_answered_by_a_mode_that_answers_writes`
`verified-by: bravebot_agent::turn::a_removal_of_a_file_that_is_not_text_says_its_contents_are_not_shown`
`verified-by: bravebot_agent::turn::a_file_a_checkout_turned_into_a_directory_is_applied_and_rewound`
`verified-by: bravebot_agent::turn::a_directory_a_checkout_turned_into_a_file_is_applied_and_rewound`
`verified-by: bravebot_agent::turn::a_removed_file_comes_back_with_its_permission_bits`
`verified-by: bravebot_session::sessions::a_backups_permission_bits_survive_a_resume`
`verified-by: bravebot_agent::turn::a_listed_deletion_still_in_the_checkout_is_left_and_refused_by_name`
`verified-by: bravebot_agent::turn::a_file_the_checkout_never_started_with_is_not_removed`
`verified-by: bravebot_agent::turn::a_file_saved_while_its_removal_is_asked_about_is_not_removed`
`verified-by: bravebot_tui::confirm::write::a_removal_is_asked_in_the_words_of_a_deletion`
`verified-by: by-construction (the desktop window is not a crate this workspace compiles; ui/scripts/removal-card.test.mjs holds the approval card to the buttons and the answered line of a removal; make check-ui runs it)`
`verified-by: bravebot_ui_bridge::phone_reads::a_removal_reads_on_the_phone_as_a_removal`
`verified-by: bravebot_cli::one_shot::a_removal_is_not_put_to_a_program_that_approves_everything`
`verified-by: bravebot_cli::plain::the_plain_question_for_a_removal_asks_to_delete`

## How long one lasts

<a id="CHECKOUT-15"></a>
### CHECKOUT-15: a checkout nothing was done in goes with its delegate, and any other is kept until a person removes it or the session that keeps nothing ends

Whether a checkout is kept is decided from the driver's record, never by comparing its files with
HEAD. Where neither the delegate given it nor any delegate that one started recorded a file effect
there or started a program there, a hook among them, the checkout is removed as the delegate given
it ends, with its `worktrees/<id>/` entry and its rules, save those
[CHECKOUT-12](#CHECKOUT-12) keeps, and nobody is asked: the record says it holds only what the
driver wrote.

Any other checkout is kept, in a session that keeps no record only until the session ends
([CHECKOUT-6](#CHECKOUT-6)). The session record holds its path, its commit, its number, the number
of the delegate given it, and the paths the driver recorded a file effect on in it
([SESSION-3](sessions.md#SESSION-3)), so a resume has the candidates
[CHECKOUT-13](#CHECKOUT-13) names. Leaving the session names each one kept
([SESSION-8](sessions.md#SESSION-8)).

`/checkouts` lists the checkouts the session keeps, shows one's candidates against the working
directory, and removes one. Removing one that has candidates asks first. The list says what each
one took on disk as its delegate ended, and whether a remote branch is at the commit its HEAD is
at, so a person can tell which ones are large and which are at a commit already pushed.

**Why the front end reads the branches.** A program in the checkout can write its HEAD and the
repository's refs, so what they say is untrusted. It is shown to the person and decides nothing:
the driver reads none of it, and the planner is told none of it.

Half built. A checkout the delegate given it and the delegates that one started did nothing in is
removed as the delegate ends, with its `worktrees/<id>/` entry and its rules. Any other is kept,
the planner is told where, `/status` lists it ([CHECKOUT-21](#CHECKOUT-21)), and the session
record holds it, which a resume reads ([CHECKOUT-16](#CHECKOUT-16)).

`/checkouts` lists each one kept with the paths the planner typed for its writes and the number of
writes made through a reference ([CHECKOUT-13](#CHECKOUT-13)), and says its status was not read.
It compares nothing with the working directory.

It gives each one's size, measured once as its delegate ends: the blocks the file system gives
everything beneath it and beneath its `worktrees/<id>/` entry, with, on Unix, a file with several
names counted once. On Windows each name counts at the file's length. Each of the two directories
is first looked at without following a link, and one that is a link then is not measured. It is
then opened again by its path, so a link put in its place between that look and the open is
followed. On Unix the directories below it are listed with no link followed, so one replaced by a
link is not measured; on Windows they are listed by path, and such a link is followed. Measuring
stops after two seconds, and the parent waits for it; a size it did not finish is given as at
least what it counted. A checkout whose delegate is still running is said to be measured when it
ends. The size is spelled in the units of the person's line ([CHECKOUT-18](#CHECKOUT-18)).

It reads the HEAD in the checkout's `worktrees/<id>/` entry, never `<checkout>/.git`
([CHECKOUT-12](#CHECKOUT-12)), and the repository's loose and packed refs, once for each
repository listed. On Unix each file is opened beneath a descriptor held on the `.git`
directory, and the directories of remote branches are listed from descriptors held on each, so no
link is followed in the file's place or at any directory on the way to it, including one put there
after the directory was looked at. Elsewhere each directory on the way is checked not to be a link
and the file is then opened by path, so a link put there between the check and the open is
followed. Only a plain file is read, opened so that a pipe does not hold the listing. A name git
would not take as a ref is not read, so one cannot add a line to the listing. It names the branch
HEAD
is on, or that it is on none, and a remote branch at the same commit, preferring the one of the
same name. A remote branch at a later commit is not looked for, so a checkout whose commit was
pushed and then built on elsewhere reads as at a commit no remote branch is at. A HEAD it cannot
follow, and remote branches it cannot read in full, are said to be unread.

`/checkouts remove <n>` removes one the way a
delegate's ending does, from the repository it was made from, wherever `/cd` has moved the session
since. It asks first where the record shows anything done there, a program started there included,
since the status that would name what a program wrote is not read. One that could not be removed as
its delegate ended is removed without a question. One holding the working directory or a directory
added by name is kept, and the person is told why: every read, write and run there would fail once
it went.

No session record holds a checkout, and leaving the session names none, so one nobody removes
stays until a person deletes it and runs `git worktree prune`.

`verified-by: bravebot_agent::turn::a_checkout_nothing_was_done_in_is_removed_when_its_delegate_ends`
`verified-by: bravebot_agent::turn::a_checkout_is_kept_when_a_line_in_it_was_refused_for_a_credential`
`verified-by: bravebot_agent::turn::a_checkout_is_kept_when_a_line_in_it_failed_after_a_stage_started`
`verified-by: bravebot_agent::workspace::a_checkout_is_removed_unless_something_was_done_in_it`
`verified-by: bravebot_agent::workspace::a_kept_checkout_is_removed_by_its_number`
`verified-by: bravebot_agent::git::removing_a_checkout_takes_its_directory_and_its_entry_alone`
`verified-by: bravebot_agent::git::removing_a_checkout_leaves_everything_where_worktrees_is_a_link`
`verified-by: bravebot_tui::state::tests::the_checkouts_report_names_what_was_done_in_each`
`verified-by: bravebot_tui::state::tests::the_checkouts_report_says_what_each_takes_and_whether_it_is_pushed`
`verified-by: bravebot_agent::git::a_checkout_is_measured_with_each_file_once_and_no_link_followed`
`verified-by: bravebot_agent::git::a_directory_in_a_checkout_swapped_for_a_link_before_it_is_measured_is_not_counted`
`verified-by: bravebot_agent::git::a_size_measuring_did_not_finish_is_a_lower_bound`
`verified-by: bravebot_agent::git::two_sizes_together_are_whole_only_where_both_are`
`verified-by: bravebot_agent::workspace::the_session_lists_each_checkout_it_has_until_one_is_removed`
`verified-by: bravebot_tui::checkouts_command::a_checkout_reads_as_pushed_where_a_remote_branch_is_at_its_commit`
`verified-by: bravebot_tui::checkouts_command::the_remote_branch_named_is_the_one_of_the_same_name`
`verified-by: bravebot_tui::checkouts_command::a_head_that_cannot_be_followed_reads_as_unread`
`verified-by: bravebot_tui::checkouts_command::a_link_is_not_followed`
`verified-by: bravebot_tui::checkouts_command::a_directory_swapped_for_a_link_before_a_ref_is_opened_is_not_followed`
`verified-by: bravebot_tui::checkouts_command::a_name_git_would_not_take_is_not_read`
`verified-by: bravebot_tui::checkouts_command::a_packed_ref_that_is_not_utf8_leaves_the_others_read`
`verified-by: bravebot_tui::checkouts_command::a_ref_that_cannot_be_read_reads_as_unread`
`verified-by: bravebot_tui::checkouts_command::a_pipe_is_not_waited_on`
`verified-by: bravebot_tui::checkouts_command::a_branch_git_pushed_reads_as_pushed`
`verified-by: bravebot_tui::app::tests::remainder::a_checkout_worked_in_is_removed_only_when_the_person_says_so`
`verified-by: bravebot_tui::app::tests::remainder::a_checkout_nothing_was_done_in_is_removed_without_asking`
`verified-by: bravebot_tui::app::tests::remainder::a_checkout_not_kept_or_not_removable_is_said_so`
`verified-by: bravebot_tui::confirm::grants::the_remove_checkout_question_names_the_checkout_and_what_removing_it_deletes`
`verified-by: bravebot_tui::confirm::grants::a_remove_checkout_question_takes_a_yes_only_from_a_draw_showing_what_it_removes`

<a id="CHECKOUT-16"></a>
### CHECKOUT-16: a resume brings kept checkouts back, a fork does not, and an opening session removes what no session lists

`--resume` brings back the checkouts the record kept, with their rules. A fork carries neither the
checkouts nor the rules copied for them ([SESSION-18](sessions.md#SESSION-18)), so no two records
list one directory. `/cd` is refused
while the session keeps a checkout, and names it, since the record that lists it would move with
the session ([SESSION-13](sessions.md#SESSION-13)) and the checkout would stay keyed under the
directory it left.

On Unix a session takes a lock on a checkout's directory as it creates it, before anything is
written there, and holds it for as long as the session runs. Opening a session removes a directory
under its workspace's key in `checkouts/` that no session record for that workspace lists and no
running session holds, with its `worktrees/<id>/` entry. As [TRUST-25](trust-map.md#TRUST-25)'s
sweep does, it takes only what is this account's, and judges a link there as a link rather than as
what it points at. On Windows nothing is removed, and `/checkouts` names a checkout no record lists
and leaves it to the person.

**Why a lock as well as the record.** A session opening beside one that is running would otherwise
take a checkout that session is still making, or made since it last wrote its record, for a
leftover.

Partly built. `/cd` is refused while the session lists a checkout, and the refusal names each one
by its number and says to remove it with `/checkouts remove`. The session record holds each kept
checkout ([SESSION-3](sessions.md#SESSION-3)), a resume in the terminal takes them back, and a fork
drops them and the rules copied for them, keeping a rule that distrusts a path. The record of a
checkout holds the paths it was never given, which are not offered as removals
([CHECKOUT-14](#CHECKOUT-14)). A checkout whose record was saved without them offers no removal.

A record is read as a claim. A checkout comes back only where its directory is the one the session
would have made for that number, under this working directory's key in the state directory, is a
directory and not a link, and has its `worktrees/<id>` entry in this repository's `.git`, and where
its commit is a full object id and its delegate's number is one. The repository that removes it is
always this one, never one the record names. A checkout that does not qualify is left on disk, out
of the list, named in a note, and written into the record again with every save, so a state
directory out of reach for one session does not erase it for the next. The numbers a resume brings back are not made again. A write to
the working directory after the resume reads as one made since the checkout
([CHECKOUT-14](#CHECKOUT-14)), since the writes before it are not known, and saying too much is the
safe way to be wrong.

The lock and the opening sweep are built for Unix. A checkout's directory is made at a mode the
sweep leaves alone, locked, and only then opened to its owner, and the session holds the lock for as
long as it keeps the checkout, a resumed one included. The sweep runs on a thread of its own as a
terminal or `-p` session opens, takes only a plain `c<number>` directory that is not a link, is
owned by whoever owns the `checkouts/` directory for the working directory, and is at the mode a
claimed checkout is left at, and holds the lock through the removal. It reads every record of the
project, and removes nothing where one will not parse, since that one might list any of them. It
leaves everything where `.git` is a link. The desktop does not run it. Its session keeps the
checkouts its delegates were given across turns, with their locks and the log of working-directory
writes they are judged by, so a turn's workspace lists and numbers them as the one before did. It
writes them into its record, takes a record's back when the session is opened again, as the
terminal's resume does, and a fork made in the window starts with none. The window lists, shows and
applies them ([CHECKOUT-24](#CHECKOUT-24)). On Windows nothing is
removed, and `/checkouts` names each directory under this working directory's key that is a plain `c<number>`
directory and not a link, that no record of the project lists and that this session does not keep,
with its path, and says another session may be using it. It names none where a record cannot be read.
Unix names none: the sweep removes them, and one it leaves is held by a running session.

**Why the sweep leaves a directory.** A record lists it, so a person removes it with `/checkouts
remove` in a session that has it back; a running session holds it; or it is not at the mode a
claimed checkout is left at. A `worktrees/<id>` entry with no directory is not read by the sweep,
which visits directories only, and `git worktree prune` removes it. None of these blocks a later
checkout, which takes a number after the highest name in `checkouts/<key>` and `worktrees/`
([CHECKOUT-5](#CHECKOUT-5)). Removing such entries in the sweep is not built.

`verified-by: bravebot_agent::git::the_sweep_takes_only_an_unlisted_checkout_nobody_holds`
`verified-by: bravebot_agent::git::the_unlisted_checkouts_are_the_numbered_directories_no_record_lists`
`verified-by: bravebot_agent::workspace::a_checkout_the_session_keeps_is_not_named_as_one_no_record_lists`
`verified-by: bravebot_tui::sessions::the_checkouts_no_record_lists_are_named_and_nothing_is_named_where_a_record_is_unreadable`
`verified-by: bravebot_tui::state::tests::a_checkout_no_record_lists_is_named_with_its_path`
`verified-by: bravebot_tui::sessions::the_checkouts_the_records_list_are_every_id_and_none_where_one_cannot_be_read`
`verified-by: bravebot_tui::sessions::the_opening_sweep_removes_nothing_where_a_record_cannot_be_read`
`verified-by: bravebot_tui::sessions::the_opening_sweep_leaves_a_checkout_a_record_lists_and_removes_the_other`
`verified-by: bravebot_tui::sessions::the_opening_sweep_removes_every_checkout_where_no_record_exists`
`verified-by: bravebot_agent::workspace::a_sweep_leaves_the_checkouts_a_session_made_or_took_back`
`verified-by: bravebot_cli::running::a_one_shot_run_removes_the_checkouts_no_session_holds_and_leaves_a_held_one`
`verified-by: bravebot_agent::workspace::a_move_is_refused_while_the_session_keeps_a_checkout_and_names_it`
`verified-by: bravebot_agent::workspace::a_workspace_taking_the_records_checkouts_back_lists_them_with_their_candidates`
`verified-by: bravebot_agent::workspace::a_checkout_the_record_names_anywhere_but_where_one_was_made_is_not_taken_back`
`verified-by: bravebot_tui::sessions::a_record_keeps_the_checkouts_a_resume_reads_back_and_a_fork_does_not_carry`
`verified-by: bravebot_tui::sessions::a_checkout_that_is_not_where_the_record_put_it_is_named_on_resume`
`verified-by: bravebot_ui_bridge::checkouts::a_checkout_a_worker_wrote_in_is_in_the_record_the_turn_saved`
`verified-by: bravebot_ui_bridge::checkouts::a_second_turns_worker_gets_the_next_checkout_and_the_first_stays_listed`
`verified-by: bravebot_ui_bridge::checkouts::a_reopened_session_keeps_its_checkout_and_numbers_the_next_after_it`
`verified-by: bravebot_ui_bridge::checkouts::a_checkout_stays_locked_between_turns`
`verified-by: bravebot_ui_bridge::checkouts::a_reopened_session_keeps_a_checkout_it_cannot_place_in_the_record_and_numbers_past_it`
`verified-by: bravebot_ui_bridge::checkouts::a_fork_starts_with_no_checkout_and_the_session_it_was_cut_from_keeps_its_own`

<a id="CHECKOUT-17"></a>
### CHECKOUT-17: a rewind leaves a checkout as it is, and says so

A rewind ([SESSION-19](sessions.md#SESSION-19)) puts back nothing in a checkout and records the
gap in its coverage, as it does for the session's own directory
([TRUST-19](trust-map.md#TRUST-19)). A file brought back from one is a write in the working
directory and is rewound as any write is. A delegate still ends with the turn that started it
([DELEGATE-17](delegation.md#DELEGATE-17)), so nothing runs in a kept checkout once its turn is
over.

Built for the rewind. A delegate's checkout has backups of its own, which a rewind never reads, so it
puts back nothing there. A write in a checkout, and a program run in one, mark the session's
coverage with a `checkout` gap, which `/undo` names as delegate checkouts beside the other causes.
A file brought back from a checkout is written through the gate a `write_file` takes
([CHECKOUT-14](#CHECKOUT-14)), which keeps what the file held before, so a rewind puts it back as it
does any write. A `/checkouts apply` is typed between turns, so what it wrote joins the newest rewind
point, which keeps the earlier copy of a path it already holds. Where there is no point, the command
says that `/undo` does not cover the files.

`verified-by: bravebot_session::rewind::writes_outside_a_turn_join_the_newest_point_and_the_earlier_copy_wins`
`verified-by: bravebot_tui::app::tests::commands_other::a_typed_checkouts_apply_is_undone_by_undo`
`verified-by: bravebot_agent::workspace::a_write_in_a_checkout_is_a_gap_in_the_sessions_rewind_coverage`
`verified-by: bravebot_agent::workspace::a_command_gap_in_a_checkout_is_also_a_checkout_gap_in_the_sessions_coverage`
`verified-by: bravebot_agent::turn::a_file_brought_back_from_a_checkout_is_put_back_by_a_rewind`

## What else changes

<a id="CHECKOUT-18"></a>
### CHECKOUT-18: the driver names the checkout beside the report

Beside a delegate's report ([DELEGATE-8](delegation.md#DELEGATE-8)), the driver says in its own
words where the delegate's checkout is, the commit it holds, and its candidate paths, or that it was
removed. It is one more item the driver writes beside the report
([DELEGATE-9](delegation.md#DELEGATE-9)), and all of it is the driver's record.

Built. Beside the report the driver says where a kept checkout is and the commit it holds, the
same for one that could not be removed, or that it was removed. For a kept one it names each
candidate path whose name the planner typed, the first twenty and then how many more, counts the
writes made through a reference, and says a file a program wrote is named only when the apply reads
the checkout's status ([CHECKOUT-13](#CHECKOUT-13)). It then says `apply_checkout` brings the files back ([CHECKOUT-14](#CHECKOUT-14)).

The person's line for the delegate's ending names a kept checkout by its number and gives what it
took on disk ([CHECKOUT-15](#CHECKOUT-15)), in kilobytes under a megabyte, megabytes under a
gigabyte and gigabytes from there, the unit chosen after rounding so that a size just short of a
gigabyte reads as 1.0 GB. The planner is not told the size: it measures files programs
in the checkout wrote, and nothing the planner does turns on it.

`verified-by: bravebot_agent::turn::a_delegate_given_a_checkout_writes_there_and_not_in_the_working_directory`
`verified-by: bravebot_agent::turn::the_person_is_told_what_a_kept_checkout_takes_on_disk_and_the_planner_is_not`
`verified-by: bravebot_agent::git::a_size_is_spelled_in_kilobytes_megabytes_or_gigabytes`
`verified-by: bravebot_agent::turn::a_checkout_nothing_was_done_in_is_removed_when_its_delegate_ends`
`verified-by: bravebot_agent::turn::a_kept_checkout_is_named_with_the_paths_written_in_it`
`verified-by: bravebot_agent::delegate::a_kept_checkouts_note_names_twenty_paths_and_counts_the_rest`
`verified-by: bravebot_agent::turn::delegate_end::a_checkout_that_could_not_be_removed_is_named_with_its_place_and_commit`
`verified-by: bravebot_agent::turn::a_checkout_that_could_not_be_removed_is_reported_to_the_planner_as_still_there`

<a id="CHECKOUT-19"></a>
### CHECKOUT-19: the trail records each checkout made, carried into, applied from and removed

The files of a kept checkout that differ from its commit are recorded separately, under
[TRACE-14](trace.md#TRACE-14).

Each is an event with the checkout's path, and one a delegate's run took keeps that run's number
([TRACE-4](trace.md#TRACE-4)). The commit and the checkout's number are not in it, since the
trail's fields are gate names, capabilities, labels, paths, hosts and slot ids
([TRACE-2](trace.md#TRACE-2)). The session record holds both against the path.

Built for the making and the removal, whether the delegate's ending or `/checkouts remove` removed
it. Carrying the working directory's changes into a checkout ([CHECKOUT-23](#CHECKOUT-23)) is
recorded as `carried changes into <path>`, once for each checkout that was given a file or had one
taken out. A checkout a delegate's own run made for a delegate of its own carries that run's number, and
one the turn made carries none. Applying from a checkout is recorded as `applied from <path>`,
once for each `apply_checkout` call that brought a file back, and not for one that brought none
([CHECKOUT-14](#CHECKOUT-14)).

`verified-by: bravebot_agent::turn::the_trail_records_a_checkout_made_and_removed_with_its_path`
`verified-by: bravebot_agent::turn::a_delegate_given_a_checkout_with_changes_holds_the_tree_the_planner_has`
`verified-by: bravebot_agent::turn::the_trail_records_no_removal_for_a_checkout_that_was_kept_and_holds_neither_commit_nor_number`
`verified-by: bravebot_agent::turn::a_checkout_a_delegate_made_is_recorded_under_that_delegates_number`
`verified-by: bravebot_tui::app::tests::remainder::removing_a_checkout_is_recorded_with_its_path_and_a_kept_one_is_not`
`verified-by: bravebot_agent::turn::a_kept_checkouts_file_comes_back_through_a_question_the_table_would_not_ask`
`verified-by: bravebot_agent::turn::declining_the_question_brings_nothing_back`

<a id="CHECKOUT-20"></a>
### CHECKOUT-20: a delegate in a checkout is listed `lsp` and cannot call it

The session's language servers are rooted at the working directory and shared with its delegates
([LSP-9](tools/lsp.md#LSP-9)), so a path in a checkout is outside the workspace for them
([LSP-4](tools/lsp.md#LSP-4)). A delegate in a checkout is sent `lsp` in its tool list, as it is sent its
parent's whole list, and a call to it is refused at dispatch ([DELEGATE-35](delegation.md#DELEGATE-35)); its
brief names it among the tools it cannot call. The answer to the spawn says it is not offered `lsp`.

**Why not a server per checkout.** It costs a second index and a second approval
([LSP-5](tools/lsp.md#LSP-5)), and is left for a later change.

Built. A delegate in a checkout is given no language servers, and a call it makes to the `lsp` tool
whatever its kind holds is refused at dispatch, since the tool is listed and not callable there.
The answer to the spawn says it is not offered `lsp`.

`verified-by: bravebot_agent::turn::a_delegate_given_a_checkout_writes_there_and_not_in_the_working_directory`
`verified-by: bravebot_agent::turn::a_delegate_in_a_checkout_is_sent_lsp_and_told_it_cannot_call_it`
`verified-by: bravebot_agent::turn::a_delegate_in_a_checkout_holds_no_language_servers_to_answer_an_lsp_call`
`verified-by: bravebot_agent::turn::the_answer_to_a_spawn_in_a_checkout_says_no_delegate_is_offered_lsp`
`verified-by: bravebot_agent::turn::a_delegate_started_inside_a_checkout_is_offered_no_lsp_either`

<a id="CHECKOUT-21"></a>
### CHECKOUT-21: `/status` lists the session's checkouts

Each checkout the session made and has not removed is a line of its own, with its number, its
path, its commit and the number of the delegate given it, as the session's own directory has one
([TRUST-14](trust-map.md#TRUST-14)). A checkout carries rules, so it is in the rules in force as
well ([TRUST-12](trust-map.md#TRUST-12)).

Built. The lines follow the session's own directory, oldest checkout first, and show the first ten
characters of the commit, as a log line does. One that could not be removed is listed, since it is
still on disk, and one whose directory is gone, removed by hand or only half removed, is not. The
rules copied for a checkout are in the trust map the turn hands back, which is the map `/status`
lists. A delegate's number is its turn's, so two checkouts made in two turns can both name `d1`.
The checkout's own number is the session's and tells them apart. The list is held in memory: a
session `/clear` begins lists none of the checkouts made before it, and a resumed one lists only
the ones its record kept ([CHECKOUT-16](#CHECKOUT-16)).

`verified-by: bravebot_agent::workspace::the_session_lists_each_checkout_it_has_until_one_is_removed`
`verified-by: bravebot_agent::workspace::a_session_begun_over_lists_none_of_the_checkouts_made_before_it`
`verified-by: bravebot_agent::turn::the_session_lists_the_checkout_a_delegate_kept_and_the_rule_copied_for_it`
`verified-by: bravebot_tui::status::each_checkout_the_session_has_is_a_line_of_its_own`
`verified-by: bravebot_tui::status::a_session_with_no_checkout_reports_none`

<a id="CHECKOUT-22"></a>
### CHECKOUT-22: a person's own setup command runs in each checkout as it is made

The `checkout-made` moment ([HOOK-2](hooks.md#HOOK-2)) fires the hooks a person declared for it in
their own `hooks.json` ([HOOK-1](hooks.md#HOOK-1)), once for each checkout the driver writes for a
delegate. It fires from that delegate's run, in the checkout's root, before the delegate's first
request, and the hook is handed the checkout's directory and the working directory it was made from
([HOOK-5](hooks.md#HOOK-5)). A checkout holds HEAD's tracked files and nothing the repository
ignores, so a setup command is where dependencies are installed there and a file such as `.env` is
copied in from the working directory. No file in a checkout or in the working directory declares
one, so a project cannot supply the command. A relative name in the person's own declaration is
looked up in the checkout all the same ([HOOK-4](hooks.md#HOOK-4)).

A setup that goes wrong is said to the person ([HOOK-7](hooks.md#HOOK-7)) and decides nothing
([HOOK-6](hooks.md#HOOK-6)): the delegate runs in the checkout as it stands. A hook is a program
started in the checkout whose writes the file tools do not record, so a checkout it ran in is kept
as one a delegate started a program in is ([CHECKOUT-15](#CHECKOUT-15)), and a rewind records the gap
([CHECKOUT-17](#CHECKOUT-17)). A delegate started inside a checkout works in the checkout its parent
was given ([CHECKOUT-3](#CHECKOUT-3)), which is not made again, so it runs no setup.

A cancel of the turn, or a stop of that delegate alone ([DELEGATE-25](delegation.md#DELEGATE-25)),
ends a setup that is running with every program it started ([HOOK-7](hooks.md#HOOK-7)), and no later
setup hook is begun. The checkout stays kept and marked as one a program ran in, since the setup had
already begun to write in it. The session's rewind coverage after a stopped setup holds
`CoverageGap::Checkout` and not `CoverageGap::Hook`, so a rewind reports the checkout and not the
hook.

**Why a person's declaration and not the project's.** A setup command read from a file in the
repository would be a program that arrived with a clone, run unconfined with the person's access
([HOOK-1](hooks.md#HOOK-1), [HOOK-4](hooks.md#HOOK-4)).

Built.

`verified-by: bravebot_agent::turn::a_hook_runs_in_the_checkout_made_for_a_delegate_before_its_first_round`
`verified-by: bravebot_agent::turn::a_delegate_given_no_checkout_fires_no_checkout_hook`
`verified-by: bravebot_agent::turn::a_fan_out_into_checkouts_fires_the_hook_once_for_each_checkout_and_in_that_one`
`verified-by: bravebot_agent::turn::a_fan_out_of_validated_builders_fires_the_checkout_hook_for_each_checkout`
`verified-by: bravebot_agent::turn::a_delegate_started_inside_a_checkout_does_not_fire_the_hook_again`
`verified-by: bravebot_agent::turn::a_checkout_a_hook_ran_in_is_kept_and_one_nothing_ran_in_is_not`
`verified-by: bravebot_agent::turn::a_checkout_hook_that_fails_is_said_and_its_delegate_still_runs`
`verified-by: bravebot_agent::turn::a_setup_that_cannot_start_or_outstays_its_bound_leaves_the_delegate_running_in_a_kept_checkout`
`verified-by: bravebot_agent::turn::a_cancel_stops_a_setup_that_is_running_and_the_checkout_stays_kept`
`verified-by: bravebot_agent::turn::stopping_a_delegate_stops_its_setup_and_does_not_cancel_the_turn`

<a id="CHECKOUT-24"></a>
### CHECKOUT-24: the desktop window lists a session's checkouts, shows what an apply would ask, and applies

The window lists each kept checkout with its number, path, commit, size, whether it was applied, at
most twenty of the names the delegate wrote, how many more there are, and how many files were
written through a reference.

Showing a checkout runs the apply up to each question and stops there. The window draws the
questions the apply would put ([CHECKOUT-14](#CHECKOUT-14)). Nothing is written or removed, no
credential finding is recorded, no write is recorded as answered and the checkout is not marked
applied. The releases of file bytes for the person's screen are in the session's audit record.

Applying from the window is the person's `/checkouts apply`: every file is asked about as a write
is, a stop asks about no further file, the writes join the last turn's rewind point
([CHECKOUT-17](#CHECKOUT-17)), and the trust map and the record are saved. Where there is no point
to join, the window is told a rewind does not cover the writes.

All three are refused while a turn or run is going in the session and before the person has answered
about trust. A session opened through the host or a paired device is offered none of them, since
showing a checkout sends file bytes and applying one writes them ([HOST-3](local-host.md#HOST-3)).

`verified-by: bravebot_agent::turn::looking_at_a_checkout_shows_what_the_apply_would_ask_and_writes_nothing`
`verified-by: bravebot_agent::turn::looking_at_a_removal_leaves_the_file_where_it_is`
`verified-by: bravebot_agent::turn::a_stopped_apply_brings_back_nothing_more`
`verified-by: bravebot_agent::turn::looking_at_a_checkout_records_no_credential_finding`
`verified-by: bravebot_tui::app::tests::commands_other::a_typed_checkouts_apply_is_undone_by_undo`
`verified-by: bravebot_ui_bridge::checkouts::the_window_lists_a_kept_checkout_and_shows_its_diff_without_writing`
`verified-by: bravebot_ui_bridge::checkouts::an_apply_from_the_window_writes_what_was_approved_and_a_rewind_takes_it_back`
`verified-by: bravebot_ui_bridge::checkouts::a_declined_file_of_an_apply_from_the_window_is_not_written`
`verified-by: bravebot_ui_bridge::checkouts::a_stopped_apply_from_the_window_asks_about_no_further_file`
`verified-by: bravebot_ui_bridge::checkouts::an_apply_of_a_checkout_the_session_does_not_keep_is_refused`
`verified-by: bravebot_ui_bridge::checkouts::an_apply_from_the_window_the_agent_refuses_ends_in_an_error`
`verified-by: bravebot_ui_bridge::checkouts::an_apply_from_the_window_is_limited_to_the_paths_it_names`
`verified-by: bravebot_ui_bridge::checkouts::an_apply_from_the_window_asks_once_settings_have_made_bypass_unreachable`
`verified-by: bravebot_ui_bridge::checkouts::the_checkout_methods_are_refused_before_the_trust_answer`
`verified-by: bravebot_ui_bridge::checkouts::a_removal_from_the_window_leaves_the_path_distrusted`
`verified-by: bravebot_ui_bridge::checkouts::a_session_reopened_after_an_apply_from_the_window_can_rewind_it`
`verified-by: bravebot_ui_bridge::checkouts::an_apply_from_the_window_with_no_rewind_point_is_not_rewindable`

## Roads not taken

- **The driver runs `git worktree add`.** git runs the programs the repository names
  ([CHECKOUT-5](#CHECKOUT-5)).
- **A copy of the working tree**, by a copy-on-write clone or a plain copy. It would carry the
  person's uncommitted changes, which [CHECKOUT-23](#CHECKOUT-23) carries by name. It also walks
  names nobody vouched for with no bound on size,
  skipping `target/` or `node_modules` would be a decision made by names in a tree nobody vouched
  for, and the programs a delegate runs would have no repository.
- **Files with no `.git`.** Nothing would be written into the person's repository, but git fails
  in the checkout, and so does any build that asks git for a commit id.
- **A clone sharing objects through `alternates`.** Nothing would be written into the person's
  `.git`, but [GIT-8](tools/read-git.md#GIT-8) declines alternates, and a `git gc` in the person's
  repository can prune objects the clone needs.
- **A checkout inside the workspace**, under `.git` or a hidden directory
  ([CHECKOUT-6](#CHECKOUT-6)).
- **The system temporary directory in every session** ([CHECKOUT-6](#CHECKOUT-6)).
- **The driver runs one `git fetch` at a time across checkouts.** A fetch is one of the commands a
  program in a checkout can run, and `git pull`, `git remote update` or a build script move the
  same refs. A lock on the command's name would cover one way of spelling it, and the working
  directory's refs would still move ([CHECKOUT-5](#CHECKOUT-5)).
- **A setup command read from a file in the repository.** The command would arrive with a clone
  ([CHECKOUT-22](#CHECKOUT-22)).
- **A declared list of ignored files to copy into each checkout.** The driver would write bytes from
  the working directory into the checkout, so it would have to give them the label of the source
  path and apply the credential rules to that path first. That is the open question below, which a
  setup command leaves to the person's own command.
- **`run` refuses `git stash` in a checkout.** `git rebase --autostash`, `git pull --autostash`, an
  alias or a script stash as well, so a refusal on the command's name would cover one way of
  spelling it ([CHECKOUT-5](#CHECKOUT-5)).

## Open questions

- **Whether making a checkout asks.** This spec says no, since it writes nothing into the working
  tree. The case for asking is the entry under `.git/worktrees/` and the disk a checkout takes.
- **The second question on a write.** A worker's write into a checkout asks, and bringing it back
  asks again. [WRITE-3](tools/write-file.md#WRITE-3) asks because the wrong file destroys work, and
  that does not hold for a copy nobody else uses. A later change could let the spawn answer for
  writes inside the checkout and leave bringing them back as the one question.
- **One prompt for an apply.** A person's yes is bound to one path, so bringing back twenty files is
  twenty questions. One prompt showing every difference could bind one yes per path it showed, as
  the question [PERM-15](permissions.md#PERM-15) asks names every rule it grants.
- **A session whose working directory is a linked worktree.** [GIT-8](tools/read-git.md#GIT-8)
  declines it, so it gets no checkout. Opening a linked worktree from the common directory would
  answer that, and [CHECKOUT-12](#CHECKOUT-12) builds half of it.
- **The label of an ignored file copied into a checkout.** A file a setup command copies in, such as
  `.env`, is read under the rule its path has in the checkout ([CHECKOUT-8](#CHECKOUT-8)), which is
  the working directory's rule for that path and not a label carried from the file it was copied
  from. Whether a copy keeps its source's label, and whether the credential rules apply to a path
  they were not asked about when it was written, is not settled.

## Known costs

- **A path in a checkout is asked under one name, and a read_git question put through a checkout's
  policy is asked about the checkout's `.git` under one name.** [GIT-2](tools/read-git.md#GIT-2) and
  [GIT-3](tools/read-git.md#GIT-3) ask the map under every name a file or a repository directory has
  in the person's working directory ([TRUST-4](trust-map.md#TRUST-4)). A delegate's policy reads a
  relative name under its own root, so a name found in the person's workspace cannot be handed to
  it, and [CHECKOUT-12](#CHECKOUT-12) asks the key it spells in full. A hard link or a link made
  in a checkout, a second path to it and a link on the way to it are therefore not looked up, and a
  rule about another name of a file in a checkout does not reach the file. The checkout is made
  from HEAD's tree and written by the driver as plain files, so a link in it is one a program made
  there. On Unix a file in a checkout with more than one hard link is refused when it is read to be
  brought back ([CHECKOUT-14](#CHECKOUT-14)), so the lookup of other names matters only for the
  files a checkout legitimately holds. A checkout is made with every entry asked under every name the
  path has in the working directory ([CHECKOUT-4](#CHECKOUT-4)).
- **On Unix a file with more than one hard link is neither carried nor brought back.** A link count
  above one is the only mark a hard link has, and it is the same for a link made to a file outside the
  tree and for one the repository's own tools made, such as a build that hard-links its output or a
  package manager's store. Both reads refuse both: the carry names the path as left and the
  checkout keeps HEAD's file ([CHECKOUT-23](#CHECKOUT-23)), and `apply_checkout` and
  `/checkouts apply` name the path as not brought back ([CHECKOUT-14](#CHECKOUT-14)). The person
  copies such a file by hand.
- **A program in a checkout can still write the person's tree.** It is unconfined, and an absolute
  path reaches the working directory. A program in the working directory, or in another checkout,
  can write into this one the same way, and a checkout the record shows nothing was done in is
  removed with whatever such a program put there. A `run` profile ([sandboxing.md](sandboxing.md))
  would put the checkout's root where the working directory's is in a plan's write set.
- **Checkouts share the repository's refs.** A `git fetch` a delegate runs in one updates the
  remote-tracking refs of the working directory and of every other checkout, and fetches in several
  at once fail ([CHECKOUT-5](#CHECKOUT-5)). The planner is told to have the fetch done once
  ([CHECKOUT-7](#CHECKOUT-7)), and nothing stops a delegate fetching anyway.
- **Checkouts share one stash.** A `git stash pop` a delegate runs in one can apply an entry the
  person or another checkout stashed, and drop it ([CHECKOUT-5](#CHECKOUT-5)). Each delegate is
  told not to use `git stash` ([CHECKOUT-7](#CHECKOUT-7)), and nothing stops one stashing anyway.
- **A checkout refused for an entry under a distrusted path still tells the planner one bit.** The
  fixed sentence says the checkout was refused and not why, and the refusal decision reads names,
  counts and sizes under that path. Whether a spawn is refused or made is therefore one bit per call
  about those entries, as the planner learns whether a path exists from whether a read of it
  succeeds. The choice between the fixed sentence and a sentence that names a check for a tree that
  holds trusted and distrusted entries depends on the order the walk meets them: a distrusted entry
  met earlier gives the fixed sentence for a bound the trusted entries alone would also pass. The
  bit is listed in [labels.md](labels.md#known-costs).
- **A write failure under a distrusted path is reported as the fixed sentence.** A full disk or a
  permission error while writing an entry the map does not trust reads as a refusal for an entry
  under a distrusted path, and the person has to look at the disk to find the cause
  ([CHECKOUT-4](#CHECKOUT-4)).
- **A repository with a filter or an end-of-line conversion gets no checkout**, and that includes
  every repository using LFS.
- **A worker's first build is asked about.** A command vouched for in the working directory is not
  vouched for in a checkout ([CHECKOUT-10](#CHECKOUT-10)). A setup command installs what the build
  needs and does not vouch for the build ([CHECKOUT-22](#CHECKOUT-22)).
- **A write is asked about twice**, once in the checkout and once as it comes back.
- **A carried file is a candidate again.** `apply_checkout` without `paths` and `/checkouts apply`
  ask about each file carried into a checkout ([CHECKOUT-23](#CHECKOUT-23)) as well, whether or not
  the delegate changed it, since the checkout's status lists it and the driver compares no bytes.
- **The status does not list everything.** A file a program changed where the status is not answered,
  or left something out, is not carried ([CHECKOUT-23](#CHECKOUT-23)). The delegate and the planner
  are told how the status answered.
- **A run in a checkout counts for the whole turn.** A program a delegate runs in a checkout that was
  given at least one change counts as run against the turn's changes ([TURN-4](turns.md#TURN-4)),
  including a change the checkout was not given or the planner wrote after it was made
  ([CHECKOUT-23](#CHECKOUT-23)).
- **The first 1,000 files by name are carried.** A status that lists more than that, which is a tree
  with a build directory nobody ignored, leaves the rest, and the status does not say which of its
  paths are modified and which are new ([CHECKOUT-23](#CHECKOUT-23)).
- **A file's size and kind are told to the planner.** Whether a path is carried depends on its size
  and on whether it is a plain file, never on its bytes, and the reason is in the answer to the spawn
  even for a path the map distrusts ([CHECKOUT-23](#CHECKOUT-23)).
- **The open race is closed on Unix alone.** On Unix each of these is opened beneath a descriptor
  held on its root, one name at a time with no link followed, so a file or a directory on the way
  that a program replaces by a link after it was checked is refused: a file carried from the working
  directory and the walk that decides a deleted path is gone ([CHECKOUT-23](#CHECKOUT-23)), a
  checkout's file read to be brought back ([CHECKOUT-14](#CHECKOUT-14)), the carry's writes and
  removals in the checkout and the checkout's first write of the tree, which
  matter where the checkouts are under the system temporary directory, which a stage may write
  ([CHECKOUT-6](#CHECKOUT-6)), the ref reads of `/checkouts` and the measuring of a kept checkout
  ([CHECKOUT-15](#CHECKOUT-15)), the
  `list_files` walk ([LIST-6](tools/list-files.md#LIST-6)), the files read under `.git` and the
  working-tree files a status reads ([GIT-8](tools/read-git.md#GIT-8)), a plugin's manifest and parts
  ([PLUGIN-2](plugins.md#PLUGIN-2)), and a rewind's or a `/hunks` put back's write and read back
  ([TRUST-10](trust-map.md#TRUST-10)). On Windows each of them checks the names by path and then
  opens the path, so a link put in place of the file or of a directory on the way between the check
  and the open is followed. On Windows a file with more than one hard link is also carried and read,
  since the standard library gives no link count there, so the refusal of a hard link in
  [CHECKOUT-14](#CHECKOUT-14) and [CHECKOUT-23](#CHECKOUT-23) holds on Unix alone. On Windows the measuring of a kept checkout also walks its
  directories by path, so it follows a directory swapped for a link and counts what lies beyond it.
- **A carried file is labelled under the name it is carried by, and its other names are not looked
  up.** The carry copies the rules held under the working directory to the checkout and does not ask
  [TRUST-4](trust-map.md#TRUST-4)'s lookup for the other names of a file. A file reached through a
  link in the working directory is not carried at all, since the carry opens each name in the
  directory opened before it and refuses a link in its place or on the way to it
  ([CHECKOUT-23](#CHECKOUT-23)), and on Unix a file with more than one hard link is not carried
  either, so there the lookup would only matter for a file with one link, whose other names are
  none. On Windows a file with more than one hard link is carried, as the cost above says, and its
  other names are not looked up either. The carry
  therefore labels a file under its own name alone, and in the checkout it reads as the rules the
  map holds for that name say. The other names are not looked up there, as a rewind and a `/hunks`
  put back look them up for the file they write ([TRUST-4](trust-map.md#TRUST-4)).
- **The person is not shown what was carried.** The delegate and the planner are told, and the trail
  holds the checkout's path, so the person's own screen does not list the files
  ([CHECKOUT-23](#CHECKOUT-23)).
- **A recorded write stays recorded.** A file the session wrote and the person has since committed or
  reverted is carried again as a file that matches HEAD, and counts against the bound
  ([CHECKOUT-23](#CHECKOUT-23)).
- **A carried change is unstaged.** The checkout's index is HEAD's, so git in it reports a file the
  person staged as an unstaged change ([CHECKOUT-23](#CHECKOUT-23)).
- **A global or system `core.autocrlf` on Unix goes unseen.** It is not read
  ([CHECKOUT-4](#CHECKOUT-4)), so where one is set the checkout holds a file's bytes as stored where
  the person's own git would have written them converted.
- **No definition memory in a checkout** ([CHECKOUT-9](#CHECKOUT-9)). A definition that asks for a
  checkout forgets between conversations.
- **A session whose added directory holds the working directory gets no checkout**, nor one in the
  home directory ([CHECKOUT-7](#CHECKOUT-7)).
- **A killed session that kept nothing leaves `worktrees/<id>/` entries** in the person's `.git`
  ([CHECKOUT-6](#CHECKOUT-6)), where it was killed before it removed them.
  `git worktree prune` removes them. They do not block a later checkout, which is numbered past
  them ([CHECKOUT-5](#CHECKOUT-5)). A session that ends while the directory is still being removed
  leaves a directory and no entry, and the next session's sweep takes it.
- **A file a program wrote is not found where a status is not answered**, which is where one path
  in the checkout is distrusted or a rule covers a file the status reads
  ([CHECKOUT-12](#CHECKOUT-12)). The driver's record holds only what the file tools and
  redirections wrote, and the report and `/checkouts` name only those
  ([CHECKOUT-13](#CHECKOUT-13)).
- **A write through a reference is counted, not named**, so the planner learns that a file it
  cannot name was written and not which one ([CHECKOUT-13](#CHECKOUT-13)).
- **No `lsp` in a checkout** ([CHECKOUT-20](#CHECKOUT-20)).
- **A kept checkout stays** after its work comes back ([CHECKOUT-14](#CHECKOUT-14)), until a
  person removes it with `/checkouts remove` ([CHECKOUT-15](#CHECKOUT-15)).
  `/status` and `/checkouts` say where it is ([CHECKOUT-21](#CHECKOUT-21)).
- **In a session that keeps nothing, a checkout goes with the session**, with whatever was not
  brought back.
- **A checker that ran a program keeps its checkout**, since it started a program there
  ([CHECKOUT-15](#CHECKOUT-15)), and a person removes it.
- **A checkout whose setup hook is declared is always kept**, since the hook is a program started
  there ([CHECKOUT-22](#CHECKOUT-22)), and a person removes it, though the delegate wrote nothing.
  It is kept where the hook could not be started as well: the checkout is marked as worked in when
  a hook is declared for the moment, and not when one starts.
- **A file a setup hook wrote is not recorded, and is trusted as the path is.** A hook that fetches
  code writes bytes nobody vouched for under the label the path has, as any file a program drops
  into a trusted directory has ([TRUST-2](trust-map.md#TRUST-2)).
- **A file a setup hook wrote that git does not ignore is a candidate to bring back** where the
  status is read, since the status lists every untracked file ([CHECKOUT-13](#CHECKOUT-13)). A hook
  that writes a directory of files git does not ignore adds each one to what a person is asked about
  ([CHECKOUT-14](#CHECKOUT-14)).
- **On Windows a killed session's checkouts stay** until a person removes them
  ([CHECKOUT-16](#CHECKOUT-16)).
