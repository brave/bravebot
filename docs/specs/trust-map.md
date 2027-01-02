---
id: TRUST
title: The trust map
status: normative
governs:
  - crates/core/src/trust.rs
  - crates/core/src/canonical.rs
  - crates/core/src/spelling.rs
  - crates/core/src/file_authority.rs
  - crates/core/src/policy.rs
  - crates/tui/src/trust_prompt.rs
  - crates/session/src/sessions.rs
  - crates/tui/src/dropped.rs
  - crates/agent/src/workspace.rs
  - crates/agent/src/workspace/other_names.rs
  - crates/agent/src/workspace/reach.rs
  - crates/agent/src/workspace/resolve.rs
  - crates/agent/src/workspace/volume.rs
  - crates/agent/src/rewind.rs
  - crates/agent/src/hunks.rs
  - crates/agent/src/scratch.rs
  - crates/agent/src/trusted.rs
  - crates/cli/src/main.rs
  - crates/cli/src/invocation.rs
  - crates/cli/src/flags.rs
  - crates/cli/src/one_shot.rs
  - crates/cli/src/workspace.rs
  - crates/cli/src/doctor.rs
  - crates/tui/src/app.rs
  - crates/tui/src/app/directories.rs
  - crates/tui/src/app/opening.rs
  - crates/tui/src/app/actions.rs
  - crates/ui-files/src/main.rs
  - crates/ui-files/src/names.rs
  - crates/ui-files/src/short_name.rs
  - crates/ui-files/src/posix.rs
  - crates/ui-files/src/windows.rs
  - ui/src/main/opened.ts
  - ui/src/main/recents.ts
  - ui/src/main/files.ts
  - ui/src/main/project-files.ts
  - ui/src/main/bots.ts
  - ui/src/main/memory.ts
  - ui/src/main/index.ts
  - ui/src/main/sanitise.ts
  - ui/scripts/bot-directory.test.mjs
  - ui/scripts/session-directory.test.mjs
  - ui/scripts/sanitise.test.mjs
  - ui/scripts/shown-name.test.mjs
  - ui/src/renderer/components/Permissions.tsx
  - ui/src/renderer/components/TrustPrompt.tsx
  - ui/scripts/remembered-trust-list.test.mjs
  - crates/tui/src/command_table.rs
  - crates/core/src/permissions.rs
  - crates/agent/test-support/aliases.rs
key_step_allowed:
  - crates/core/src/trust.rs::fold_case to_uppercase: a key is folded to upper case and then to lower, so two spellings a volume that folds case opens as one file are one key, and only a map told the directory folds compares them so (TRUST-2, Case)
  - crates/core/src/trust.rs::fold_case to_lowercase: the second half of that fold, taken after upper case so a letter whose lower case is itself still meets the letter the volume folds it to (TRUST-2, Case)
  - crates/core/src/trust.rs::fold_simple to_uppercase: a key is folded one letter to one letter, so a trust compares two names as one only where this fold joins them, which is every pair NTFS joins and also pairs NTFS holds apart (a Known cost, below), and `claß.md` stays apart from `class.md` (TRUST-2, Case)
  - crates/core/src/trust.rs::fold_simple to_lowercase: the second half of that fold, taken after upper case for the reason `fold_case` is (TRUST-2, Case)
  - crates/core/src/trust.rs::canonical_form fold_case x2: a key is folded before its form is taken, again only where the volume folds case (TRUST-2, Case)
  - crates/core/src/trust.rs::canonical_form decompose x2: a name is compared in the form every canonically equivalent spelling shares, which joins the NFC and NFD spellings of a name for a refusal and a writer on purpose and never for a trust (TRUST-2, Normalization)
  - crates/core/src/permissions.rs::key_of fold: a rule and a path are compared in one case only where the directory a segment is looked up in folds case, which joins two spellings that directory opens as one file and, for a grant, spellings NTFS holds apart (the Known cost of a trust that reaches names NTFS holds apart) (TRUST-2, Case)
  - crates/core/src/permissions.rs::fold fold_simple: a rule and a path are folded a segment at a time, one letter to one letter, so the separators and the anchor are left as they were and a grant about `claß.md` stays apart from `class.md`; the fold is the one a trust is read by, so a grant reaches the same pairs NTFS holds apart (TRUST-2, Case)
  - crates/core/src/permissions.rs::drive_in_upper_case make_ascii_uppercase: a drive letter is one drive in either case on a host that separates with a backslash, and a directory called `d:` elsewhere is left as written (TRUST-2, Drive letter row)
guards:
  - symbol: TrustStore::trust
  - symbol: TrustStore::distrust
  - symbol: TrustStore::rebased
  - symbol: Policy::vouch_for_named_path
documented-by: docs/website/docs/security/trust.md
---

## Scope

Which paths a user has vouched for, every way a rule enters that record, what a write does to
it, and how long an answer lasts. It does not cover what a label means once assigned, which is
[labels.md](labels.md), nor what may be released to whom, which is [routing.md](routing.md), nor
`~/.bravebot`, which the map does not govern (TRUST-11).

The senders a person lists for an MCP server's events are not in the map. The list is a field of that
server's declaration in `~/.bravebot/mcp.json`, bound to the approval by the declaration's digest, and
the map holds paths only ([SERVERS-29](mcp-servers.md#SERVERS-29)). A
sender's name vouches for no path, and an event's text is untrusted whoever sent it
([MCP-17](mcp.md#MCP-17)).

## The record

<a id="TRUST-1"></a>
### TRUST-1: nothing is trusted until it is granted

An empty map trusts no path. Trust is granted by a person and never inferred from silence, from
a path's shape, or from anything a model or a file said.

A folder that another program writes into is no exception. The Downloads folder, where the browser
saves a file the Brave extension downloads ([BROWSER-32](browser.md#BROWSER-32)), is outside the
workspace and has no rule, so a file there is undecided and not trusted, on every platform's
spelling of the folder, whoever put it there. It is trusted only where a rule the person recorded
covers it: `/add-dir` of the folder ([TRUST-9](#TRUST-9)), or a trusted workspace that holds the
folder. Either vouches for every file in it, the downloaded ones included ([TRUST-2](#TRUST-2)).

**Why.** This is what makes declining at startup mean something. A default of trusted would make
the answer decorative.

`verified-by: bravebot_core::trust::an_empty_store_trusts_nothing`
`verified-by: bravebot_core::trust::a_downloads_folder_outside_the_workspace_is_untrusted_until_a_person_vouches_for_it`

<a id="TRUST-2"></a>
### TRUST-2: the longest matching prefix decides

Rules are keyed by path prefix and matched by whole segments. Both polarities are expressible, so
a trusted tree may hold an untrusted subtree, which may hold a trusted path again. Equivalent
spellings of a path are one rule, except the names the table below lists as not handled, and a
later decision replaces an earlier one.
Undo may also record an undecided boundary, overriding a broader rule without granting trust or
recording a refusal. Reads there stay quarantined and writes still require a decision. This boundary
also overrides scratch-directory fallback trust.

**Every key is a full path, and there is one namespace of them.** A caller may name a path
relatively, which is how a file in the project is named, and the map reads that under the working
directory it was made with: `src/main.rs` in a session working in `/work` is the rule
`/work/src/main.rs`, and the working directory's own rule is `/work`. So the project's own rule is
a path like any other rather than an empty prefix that covers everything, and a rule about a
directory somebody opened by name (TRUST-9) is in the same map without reaching into the project:
`/Users/x/notes` does not prefix `/Users/x/proj`, and whole-segment matching is what stops
`/Users/x/proj` covering `/Users/x/proj-secret`. A rule about a directory that *does* hold the
project covers the project's files, since the person vouched for a tree the project is in, and the
project's own rules are the more specific ones wherever they exist.

A rule is about a **path**, not about the files that were in it when the rule was made, and it is
consulted when a file is read rather than when the rule is written. A file that appears in a
trusted directory afterwards is therefore read as trusted, whoever put it there.

**Case.** Whether two spellings that differ only in case are one path is a fact about the volume
the name is on and, on a filesystem that folds per directory, about the directory the name is looked
up in. It is asked of the filesystem and not read from the operating system. Each segment of a key
is compared under the answer for the directory that segment is looked up in (the key up to that
segment, spelled as the key spells it), so a working directory that keeps case can hold a
subdirectory that folds, and the reverse. The front end that makes the map asks for a directory by
looking its own name up in the other case (the nearest directory above it with a letter in its name,
on the same volume) and comparing which file each spelling names. On Linux it first reads the
casefold flag of the directory itself, because ext4 and f2fs fold case per directory: a directory
with the flag set folds the names inside it whatever its parent does, and a directory without it
does not fold them even where the directory its own name is looked up in does. No file is created
and no name inside the tree is read. A directory with no flag to read, as on APFS and NTFS, takes
the answer of its volume, and a directory on another volume than the working directory, such as a
mount point below it or a directory added with `/add-dir`, is asked for itself. Where the host gives
no volume id, as on Windows, every directory is asked for itself and no answer is shared. The map
asks only where a rule's segment and a path's segment differ by case alone, and a lookup that finds a
directory missing takes the answer of the nearest directory above it that exists. Where
they name one file, `src/fetched.json` and `SRC/fetched.json` are one path and a rule about either
decides both, in both polarities. Where they name different files, or the lookup misses, the map
compares bytes for that segment, and a rule about `Docs` decides nothing about `docs`. Where a
directory cannot be asked (an error, a mount point, a name with no letter anywhere on the path, a
host with no way of telling files apart), the map reads that directory as one that might fold, for
what withholds trust and not for what grants it. A distrust, an undecided boundary, the writer
reservation ([TRUST-4](#TRUST-4)) and the record of an untrusted memory compare under the full fold
where a directory cannot be asked and reach both spellings, since
a miss reads a refused file as trusted under another case and a hit costs a question. A trust
compares bytes there, so a map that could not ask has never made trust cover a path it was not written
about. The settings file `--settings` names is held as a protected path, which only refuses, so it is
compared under the full fold where a directory could not be asked and a write under another case of its
name is protected. A map made without the answer compares bytes throughout, and a map moved to another
directory takes the answers for that directory and the ones below it, including that they could not be asked. Folding takes each letter to upper case and then to lower case, since APFS opens `ſrc`
as `src` and `ſ` is its own lower case. NTFS does not open `ſ`, `ı` or the Kelvin sign as an ASCII letter, so on NTFS a trust, which is compared by the one-letter fold below, reaches names the volume holds apart from the name it was written about. That is accepted and recorded under Known costs ("A trust reaches names NTFS holds apart from the name it was written about"), together with what was measured. A letter whose upper or lower case is more than one
character, such as `ß` (`SS`), is the one place volumes differ: APFS opens `class.md` as `claß.md`
and NTFS holds them apart. The map is not told which, and the volume cannot be asked without
creating a file, so a distrust and an undecided boundary compare under the full fold and reach both
spellings, and a trust compares under a fold that leaves such a letter as it is and reaches only
spellings that fold joins (`claß.md` and `CLAß.md`, `claẞ.md`). A trust of
`claß.md` leaves `class.md` undecided. Where two rules differ only in case on a volume that folds,
the weaker decides every spelling, whichever sorts first and whichever was written last: untrusted
over undecided, and undecided over trusted. A decision about one spelling replaces the rule about
that spelling and leaves a lower rule about another in force, since a name that folds the same is
not always the same file: NTFS holds `claß.md` and `class.md` apart, and a directory added from a
case-sensitive volume holds `Docs` and `docs` apart.

**Normalization.** Whether two spellings that differ only in Unicode form are one path is also a
fact about the volume. APFS stores a name as it was created and opens it under any canonically
equivalent form, so `cafe` with a combining acute accent and `caf` with the precomposed letter name
one file there, and a volume without that holds them apart. Unlike case, the volume cannot be asked
without creating a file, because the working directory's own name rarely holds a character that has
two forms. So the map does not ask, and treats the two kinds of rule differently. A rule that
withholds trust, a distrust or an undecided boundary, is about every spelling canonically
equivalent to the one it was written about, and the weakest rule among them decides each spelling
as it does for case variants, in the order untrusted, undecided, trusted. A trust is about the
spelling it was written about, with case folded where the volume folds it, and does not reach an
equivalent one. A refusal that reaches too far costs a question, and a trust that did would vouch
for a file nobody was asked about. Both follow from the round trip [TRUST-4](#TRUST-4) closes:
bytes written as untrusted under one spelling are not read back as trusted under another, and the
map cannot tell which spellings the volume opens as one file. Equivalence is Unicode's canonical
equivalence, so a full-width letter or a ligature is not the letter it looks like. Closing a
directory withdraws its trust from every equivalent spelling for the same reason. Names are compared
in Normalization Form D, with the data carried in the kernel as tables because the crate takes no
dependency ([CRED-18](credential-protection.md#CRED-18)); a test compares the tables with the
`unicode-normalization` crate over every code point.

**Every way a file has two names.** A rule is read under the name a call used, so each name a
volume or a path gives one file is a row here, with what the map and the writer reservation
(TRUST-4) do with it and what a deny rule ([permissions.md](permissions.md)) does with it, in a
read and in a write. A row that is not handled names the issue that tracks it. A map cell marked
Known cost is accepted until this spec changes. Any other cell that is not handled, and any
deny-rule cell that is not covered, is a defect. A change that fixes a spelling edits its row, and
a spelling with no row gets one in the same commit as its test.

The rows a volume can make without a person opening another directory are `ALIASES` in
`crates/agent/test-support/aliases.rs`. Eight tests ask the seven consumers about every row (the
deny rule is asked in `turn.rs` and in `file_preview.rs`, the redirection in `turn.rs`, the others once, in `workspace.rs`), skip
a row the volume holds apart, and fail on a row listed as unhandled once it is handled. The fifth
consumer is the lookup of a program bravebot starts itself ([SANDBOX-30](sandboxing.md#SANDBOX-30)), which is asked
of the rows that spell a directory another way and leaves out an entry under every spelling of a
directory a stage may write, by device and inode where the names differ. The other rows are
pinned by the test the last column names. The variables that name code to run (`BROWSER` and the
`XDG_` directories of the browser opener, the AWS CLI, the gcloud launcher and `doctor --push-identity`,
[the program lookup](sandboxing.md#SANDBOX-30)) are asked the rows that spell a directory another way
by a sixth consumer, `CodeSelectorValue`: the directory spelled as the name is one a stage may write,
and a value that is the file spelled as the alias, alone as a path, as an entry of a list and as a
command with and without ` %s`, must be removed, while the same forms of an installed file must be
kept. The drive-letter, short-name and stream spellings are not rows of `ALIASES` (it holds the
spellings a Unix volume can make), so they are not asked of these values. `may_be_run` follows links
and resolves a file with `canonicalize` before it compares it with the directories a stage may write,
which is what resolves those spellings on Windows, and no test has run that on a Windows host. A value
that is not text is judged as the bytes it is, which a test of each start pins.

A `run` redirection is asked every row by a seventh consumer, `RedirectionTrust`: after a line wrote
through `>` or `>>` under one name of a row, from output nobody vouched for, the file reads back as
untrusted under the other name too.

| Alias | Example | Map and writer reservation | Deny rules | Pinned by, or tracked in |
|---|---|---|---|---|
| `.` segment | `src/./a.md` for `src/a.md` | one rule | covered | `bravebot_agent::workspace::a_second_spelling_of_a_distrusted_file_is_read_as_untrusted` |
| Doubled or trailing separator | `src//a.md`, a rule about `src/` | one rule | covered | `bravebot_core::trust::equivalent_path_spellings_are_the_same_rule` |
| `..`, `~` and absolute spellings | `src/../a.md`, `~/n/a.md`, `/work/src/a.md` | refused unless a directory a person opened holds the file, then one rule under that directory's name (TRUST-10, TRUST-18); a `run` redirection is not refused, and is recorded under the key of the spelling and under each name `Workspace::names_reached` gives: the spelling with each `..` taken out, where no link is on the way, and the place the path lands | covered | `bravebot_agent::workspace::a_leading_tilde_and_the_home_it_stands_for_give_the_same_trust_key`, `bravebot_agent::tools::tests::arguments::a_redirection_spelled_with_dotdot_leaves_the_plain_name_untrusted`, `bravebot_agent::tools::tests::arguments::an_absolute_redirection_spelled_with_dotdot_leaves_the_plain_name_untrusted`, `bravebot_agent::tools::tests::arguments::a_redirection_through_a_link_and_a_dotdot_leaves_the_file_it_lands_on_untrusted` |
| Drive letter, `\` and `\\?\` prefix | `C:\work\a.md` | one key where the host separates with `\` (TRUST-18) | covered | `bravebot_core::spelling::a_name_rooted_at_a_drive_letter_is_keyed_from_slash_where_a_backslash_separates` |
| This machine's own share of a drive | `\\localhost\C$\work\a.md`, `\\?\UNC\localhost\C$\work\a.md`, `\\127.0.0.1\C$\work\a.md` for `C:\work\a.md` | one key where the host separates with `\`, the key of the drive path (TRUST-18) | covered | `bravebot_core::spelling::a_name_on_this_machines_own_share_is_keyed_as_the_drive_path_it_names`, `bravebot_core::spelling::a_name_on_this_machines_own_share_is_below_a_verbatim_root_it_lands_in`, `bravebot_core::permissions::a_rule_about_a_file_on_a_drive_covers_it_through_this_machines_own_share`, `bravebot_agent::workspace::a_name_on_this_machines_own_share_is_asked_of_the_map_as_the_drive_path_it_names` |
| Letter case | `SRC/a.md` | one rule where the volume folds case | covered, in either case the file is stored in | `bravebot_agent::workspace::a_case_variant_spelling_of_a_distrusted_file_is_read_as_untrusted` |
| Long s | `ſrc/a.md` | where the volume opens `ſ` as `s` (APFS), one rule. NTFS does not, so there it is a second file, and a distrust of either name decides both while a trust of `src/a.md` also decides `ſrc/a.md` (Known cost: a trust reaches names NTFS holds apart from the name it was written about) | covered | `bravebot_core::trust::a_folding_volume_reads_a_long_s_as_the_letter_it_opens_as`, `bravebot_core::trust::a_trust_reaches_the_names_the_simple_fold_joins_and_a_refusal_under_them_wins`, and on Windows `bravebot_agent::trust_fold_volume::a_trust_for_one_name_labels_a_file_ntfs_holds_apart_from_it_as_trusted` |
| Letter whose case is two letters | `claß.md` and `class.md` | a distrust, an undecided boundary and the writer reservation join the two; a trust reaches only the spelling it was written about | covered | `bravebot_core::trust::a_trust_does_not_reach_a_spelling_only_full_case_folding_joins`, `bravebot_core::trust::a_refusal_about_a_spelling_only_full_case_folding_joins_decides_the_other` |
| NFC and NFD | `café.md` in either form | a distrust, an undecided boundary and the writer reservation join the forms; a trust reaches only the spelling it was written about | covered, whichever form the rule and the file are in | `bravebot_agent::workspace::a_canonically_equivalent_spelling_of_a_distrusted_file_is_read_as_untrusted`, `bravebot_core::permissions::a_deny_or_ask_rule_covers_every_canonical_spelling_of_a_name` |
| Symbolic link | a link to the file, or on the way to it | the other names are found by following the link, so a read, `read_git` of a repository reached through a link included, is untrusted where the map distrusts any of them, a write, a `run` redirection, a rewind and a `/hunks` put back included, distrusts all of them, and a writer under one name refuses a writer under the other (TRUST-4) | covered | `bravebot_agent::workspace::each_alias_in_the_table_reads_a_distrusted_file_as_untrusted_unless_it_is_a_listed_gap`, `each_alias_in_the_table_reads_back_an_untrusted_write_as_untrusted_unless_it_is_a_listed_gap`, `each_alias_in_the_table_is_refused_as_a_second_writer_unless_it_is_a_listed_gap`, `bravebot_agent::workspace::a_trusted_write_does_not_read_back_as_trusted_through_a_name_in_a_distrusted_directory`, `bravebot_agent::workspace::a_commit_shown_through_a_link_is_untrusted_where_the_map_distrusts_the_file_it_lands_on`, `bravebot_agent::workspace::a_repository_reached_through_a_link_is_not_opened_where_the_map_distrusts_its_git_directory`, `bravebot_agent::workspace::a_status_through_a_link_is_declined_where_the_map_distrusts_the_tree_it_lands_on`, `bravebot_agent::turn::a_redirection_distrusts_every_name_of_the_file_it_wrote`, `bravebot_agent::turn::a_line_naming_one_file_under_two_of_its_names_is_refused_as_a_second_writer`, `bravebot_agent::turn::each_alias_in_the_table_reads_back_a_redirection_through_it_as_untrusted_unless_it_is_a_listed_gap` |
| Hard link | a second entry for the file | on Unix, as for a symbolic link, the other names found by device and inode; on Windows the file index is not read, so a hard link stays a Known cost there | covered on Unix, by device and inode | the `each_alias_in_the_table_` tests above, the two redirection tests of the previous row, `bravebot_agent::workspace::a_commit_showing_a_file_with_a_hard_link_the_map_distrusts_is_untrusted`, `bravebot_agent::workspace::a_commit_showing_a_file_whose_other_names_were_not_all_found_is_untrusted`, `bravebot_agent::workspace::the_other_names_of_a_file_are_its_hard_links_landing_and_second_path`, `bravebot_agent::rewind::a_rewind_into_a_file_hard_linked_as_a_memory_records_the_memory`, `bravebot_agent::hunks::a_file_distrusted_only_under_another_name_is_not_compared_and_not_written` |
| Another path to the same tree | a macOS firmlink, a Linux bind mount, once both are open | on Unix, as for a symbolic link, with the name under each open directory that is the same directory found by device and inode; `/add-dir` and every other door refuse to open a second path to a tree that is already open ([TRUST-9](#TRUST-9)), so the pair is reached only by a tree opened before the other, which the lookup covers; on Windows a Known cost | covered on Unix, by device and inode of the directory | `bravebot_agent::workspace::a_name_is_respelled_under_each_open_directory_that_is_the_same_directory`, `bravebot_agent::workspace::a_firmlink_name_of_the_working_directory_is_another_key_for_the_file`, `a_file_written_through_a_second_path_to_the_tree_reads_back_untrusted_through_the_other` and `a_second_writer_through_a_second_path_to_the_tree_is_refused` (any Unix host, identity injected), `a_file_written_through_the_firmlink_spelling_reads_back_untrusted_through_the_other` and `a_second_writer_through_the_other_firmlink_spelling_is_refused` (macOS), the "another path to the same tree" row of the alias table (macOS), `bravebot_sandbox::programs::a_path_entry_the_volume_opens_as_a_directory_a_stage_may_write_is_not_searched` for the program lookup |
| Directory junction | `junction\a.md`, where a directory junction made with `mklink /J` leads to the directory holding `a.md` | Windows only. The other-names lookup has no arm that finds the names of a file under a junction, and what `Workspace::landing` makes of a name that goes through one has not been observed on a Windows host, so a junction is two names and a rule about one does not reach the other. A write through one, a `run` redirection, a rewind and a `/hunks` put back included, distrusts the name typed and is not relied on for any other. Known cost | a rule about one name does not reach the other (Known cost) | none: no Windows host has run a test of a junction. The gap is the Known cost "A rule is keyed on the name, and a file's other names are found when it is read or written" (Windows has no hard link or second-path lookup) |
| 8.3 short name | `ENV~1` for `.env` | refused on Windows, never reaches the map | refused | `bravebot_agent::workspace::names_windows_reads_as_something_else_are_refused_there_only` |
| Alternate data stream | `.env::$DATA` | refused on Windows | refused | same |
| Trailing dot or space | `.env.` | refused on Windows | refused | same |
| Leading or trailing whitespace | `note.md ` and `note.md` | not one name: whitespace at an end is part of the name wherever a path is bytes, so a POSIX volume holds two files, each with its own rule and its own reservation, and a name made only of whitespace is a file and not the working directory. A trailing space is refused on Windows (the previous row) and other whitespace is part of the name there | the path is matched as written | `bravebot_core::trust::a_name_with_whitespace_at_an_end_is_not_the_name_without_it`, `bravebot_core::permissions::a_rule_about_a_name_does_not_cover_the_name_with_whitespace_at_an_end`, `bravebot_agent::turn::a_vouch_for_a_file_named_with_whitespace_leaves_its_siblings_asking` |

The three Windows rows are refused where a path is resolved and where a redirection target is
opened, before any key is made, so the map is not asked about those names. Path resolution passes
the host's own answer, so only a Windows host takes the refusing branch there; the predicate is
tested on every host with the answer supplied. A short name for a directory a person opened is
accepted, since it names that one directory.

**What Windows does for each row.** The `cfg(not(unix))` arm of the other-names lookup
(`crates/agent/src/workspace/other_names.rs`) finds no other name for a file, so it answers
"none" and complete, and the rows that need one are a cost there:

| Row | Windows |
|---|---|
| `.` segment, doubled or trailing separator, `..`, `~` and absolute spellings, drive letter, letter case, two-letter case, NFC and NFD | the same as other hosts: the key is built from the spelling in `bravebot_core`, which has no `cfg` |
| Symbolic link | `Workspace::landing` has no `cfg`, so the landing of a link is found on Windows as on other hosts; no test creates a link on Windows, which needs a privilege there |
| Hard link | not found. The file index is not in the standard library, so a hard link is two names and a rule about one does not reach the other (Known cost) |
| Another path to the same tree | not found, for the same reason (Known cost) |
| Directory junction | not found, and what a name that goes through one lands on has not been observed. A test of it needs a Windows host (Known cost) |
| 8.3 short name, alternate data stream, trailing dot or space | refused before a key is made |
| Leading or trailing whitespace | a trailing space is refused (previous row); leading and other trailing whitespace is part of the name |

The unix-only tests of the hard link and second path rows carry `#[cfg(unix)]`. The non-unix arm
is checked by `cargo clippy --target x86_64-pc-windows-gnu -p bravebot-agent -p bravebot-core
--all-targets -- -D warnings`, which compiles it on any host, with `CC_x86_64_pc_windows_gnu=true`
and `AR_x86_64_pc_windows_gnu=true` where no Windows C compiler is installed, since only the
`ring` build script uses them. No test of the hard link, second path or junction rows runs on
Windows, and none of a rewind or a `/hunks` put back through them does, which is a Known cost.

**Whitespace is out of scope for the identity lookup.** The identity lookup finds names that are
one file by device and inode. A volume that folds `note.md ` and `note.md` into one file
is a volume that holds one name, so the file system never offers the second
spelling as a separate entry for the lookup to find, and no name is built for it that an index
could be asked about. Where a volume holds them as two files, each has its own rule and
reservation (row above). Joining them by trimming would key a rule about one file onto another on
every volume that keeps them apart, which is the join the table lists none of. A host that folds
them is a Windows host, where the trailing space is refused before a key is made, and a leading
one is part of the name.

**Names the volume holds apart.** The table lists the names one file has. The other direction is a
rule too: two names a volume holds apart are two files, so the step that turns a name into a key
gives them two keys, and a rule about one decides nothing about the other. Only a refusal and a
writer in flight reach a name on purpose, and only the canonically equivalent spellings of the NFC
and NFD row, and the pair `claß.md` and `class.md` (Letter whose case is two letters) on a volume
that folds case. That pair is one group in the tables of the tests: a refusal and a writer in flight
about one name reach the other, and a trust and an allow rule do not. On a volume that does not fold
case it is two files that nothing reaches across. Whitespace, a trailing dot, a leading `-`, a glob
character, a backslash, a colon and
a character Unicode gives no width are part of a name where a path is bytes. A step that trims,
folds case or decodes lossily joins two such files, and no row of the table lists a join of two
files.

The names are `AWKWARD_NAMES` in `crates/agent/test-support/aliases.rs`, with `WINDOWS_NAMES` beside
it for whitespace, a zero-width character and a bidirectional control inside a name, which a Windows
volume holds and every other host does too. A test takes both from `held_names()`. One test makes
every pair in a directory, asks the volume whether it is two files, and asks the map about a rule for
one of them in both polarities. A second asks the same pairs of the key the workspace builds for a
name, of a read, and of a second writer, where a step that joins two files can sit with the map seeing
nothing, and compares the two keys. The vouch prompt is asked about four of the names.

A turn that names each of the names with `@` is asked which files the rule it leaves covers, and
`crates/mentions` is asked whether the line a completion writes for each name names that file
([NAME-8](naming-files.md#NAME-8)). A name no line can carry, one holding a line break or ending
in whitespace, is not offered, and the test lists those names and fails when one is offered. A
directory holding names that differ only by the kind of whitespace inside them is asked which file
each row's line names.

A rule written about one of the names is asked in the deny, ask and allow lists and for `Read` and
`Edit`, since a rule is matched under a key built apart from the map's. A deny or ask rule reaches
the other name of the NFC and NFD group on purpose and an allow rule does not. A name with
whitespace at its end, a name of whitespace alone and a name holding `*` are written as a path in
double quotes, which is one name taken as written ([PERM-3](permissions.md#PERM-3)), so the test
asks them as `Read("./name")`. A name with whitespace at its start is written from `./`.

A listing is asked the same pairs. It reports two entries for two files, and a refusal of one reaches
a listing of the other only within a group.

APFS holds `claß.md` and `class.md` as one file and NTFS as two, so no host has the pair both ways,
and the pair tests skip it on a host that opens them as one.
`the_sharp_s_pair_is_one_group_for_a_refusal_and_two_names_for_a_trust`
asks the pair the same questions without a volume, once with the map folding case and once without.
The copy of the map and of the rules for a checkout is pinned by
`bravebot_core::trust::a_copy_carries_a_refusal_under_a_name_only_full_case_folding_joins_and_not_a_trust`:
a refusal is copied under both spellings and a trust only under the one it was written about.
A refusal is copied where either fold joins its name with the checkout's, since `ẞ` and `ß` are one
name to the one-letter fold a refusal is read by and two to the full fold:
`bravebot_core::trust::a_copy_carries_a_refusal_under_a_name_only_the_simple_fold_joins` pins a
distrust and an undecided boundary at `claẞ` copied under a checkout of `claß` and the reverse. Rules
that land on one path under the checkout are copied as the weakest of them, a distrust before an
undecided boundary before a trust: a distrust at `claß/x` and a trust at `claẞ/x` are one path to the
one-letter fold, the working directory reads it as untrusted, and so does the checkout, whichever
spelling sorts later. A copy also keeps a rule already at a path it lands on when that rule grants
less. The same pair is one writer slot, one root a refusal names and one rule copied for a checkout.
A checkout withdrawn drops a trust that either fold joins with its name: `ẞ` and `ß` are one name to
the one-letter fold a trust is decided by and two to the full fold, and a trust under either still
decides a path beneath the checkout, so a withdrawal by the full fold alone would leave it. A
distrust stays.

A pair is two files when a write through the second name leaves the first as it was, so no host
needs a file identity to say so. A Windows host leaves out the names of `AWKWARD_NAMES` it cannot
hold as written (`*`, `\`, a control character) or that the workspace refuses before a key is made
(a stream, a trailing space or dot). CI's `Awkward names on Windows` job runs the pair tests
over the workspace and the mention read-back test on a Windows runner (#2869), and a test that asks
the volume which characters it opens as an ASCII letter, for the program word of a deny rule
([PERM-5](permissions.md#PERM-5)); `make check-windows`
is what compiles that arm locally, since no local target runs it.

`make check-security` fails a `trim`, a case fold, a Unicode normalisation or a lossy conversion
in the functions that key a name or fold or decompose it: `normalise`, `TrustStore::key`,
`fold_case`, `fold_simple`, `canonical_form`, `FileAuthority::key`, and the permission rule's `key_of`, `fold` and
`drive_in_upper_case`. One those functions keep is listed under `key_step_allowed` in this spec's
front matter, for the number of calls it names, with the files it joins and why. A step in any
other function is for a reviewer to find.

**Why.** Per-file exceptions in both directions are the only way `@vendor/lib.js` can be trusted
inside a `vendor` a person marked untrusted, without that answer leaking to its siblings.

**Why one namespace.** Two of them, one for names under the working directory and one for names
spelled in full, was the arrangement this replaced. It existed to stop the working directory's
empty prefix covering every absolute path there is, and a rule on `/` covering every relative one.
Full paths make both unreachable rather than guarded against, and a file that has a name of each
kind then has one rule instead of two that could disagree.

`verified-by: bravebot_core::trust::meeting_maps_keeps_an_undecided_child_beneath_a_refusal`
`verified-by: bravebot_core::policy::an_undecided_child_after_undo_still_requires_write_approval`
`verified-by: bravebot_core::policy::an_undecided_scratch_path_does_not_inherit_workspace_trust`
`verified-by: bravebot_core::trust::ancestor_lookups_match_whole_segment_rule_selection`
`verified-by: bravebot_core::trust::the_deepest_rule_wins_at_any_depth`
`verified-by: bravebot_core::trust::an_untrusted_subpath_overrides_a_trusted_parent`
`verified-by: bravebot_core::trust::a_trusted_subpath_overrides_an_untrusted_parent`
`verified-by: bravebot_core::trust::a_rule_matches_whole_segments_only`
`verified-by: bravebot_core::trust::equivalent_path_spellings_are_the_same_rule`
`verified-by: bravebot_core::spec::a_segment_that_names_nothing_leaves_the_key_as_it_was`
`verified-by: bravebot_core::trust::a_name_with_whitespace_at_an_end_is_not_the_name_without_it`
`verified-by: bravebot_agent::workspace::two_names_the_volume_holds_apart_are_two_rules_unless_they_are_one_group`
`verified-by: bravebot_agent::workspace::two_names_the_volume_holds_apart_have_two_keys_and_are_not_one_writer_unless_they_are_one_group`
`verified-by: bravebot_agent::workspace::a_rule_about_one_name_decides_no_file_the_volume_holds_apart_from_it`
`verified-by: bravebot_agent::workspace::a_listing_has_two_entries_for_two_files_and_each_is_trusted_by_its_own_rule`
`verified-by: bravebot_agent::workspace::the_sharp_s_pair_is_one_group_for_a_refusal_and_two_names_for_a_trust`
`verified-by: bravebot_core::trust::a_copy_carries_a_refusal_under_a_name_only_full_case_folding_joins_and_not_a_trust`
`verified-by: bravebot_core::trust::a_copy_places_a_rule_by_its_segments_when_the_spellings_differ_in_length`
`verified-by: bravebot_core::trust::a_copy_carries_a_refusal_under_a_name_only_the_simple_fold_joins`
`verified-by: bravebot_core::trust::a_copy_of_a_distrust_and_a_trust_under_the_pair_the_simple_fold_joins_is_untrusted`
`verified-by: bravebot_core::trust::a_copy_of_two_rules_that_share_a_destination_is_the_weakest_of_them`
`verified-by: bravebot_core::trust::a_copy_does_not_replace_a_refusal_already_at_its_destination`
`verified-by: bravebot_core::trust::a_refusal_under_a_name_only_the_simple_fold_joins_narrows_a_read_beneath`
`verified-by: bravebot_agent::permissions::a_root_is_read_as_the_root_a_refusal_names_in_the_simple_fold`
`verified-by: bravebot_core::trust::withdrawing_a_subtree_drops_a_trust_a_name_only_full_case_folding_joins`
`verified-by: bravebot_core::trust::withdrawing_a_subtree_drops_a_trust_the_simple_fold_joins_and_the_full_fold_does_not`
`verified-by: bravebot_agent::permissions::a_root_is_read_as_the_root_a_refusal_names_in_the_full_fold`
`verified-by: bravebot_agent::turn::a_file_named_with_an_at_sign_is_vouched_for_alone_whatever_its_name`
`verified-by: bravebot_core::trust::a_name_ending_in_a_space_follows_the_rules_for_canonically_equivalent_names`
`verified-by: bravebot_core::trust::a_working_directory_with_whitespace_at_an_end_is_not_the_one_without_it`
`verified-by: bravebot_core::trust::every_equivalent_spelling_of_a_path_reaches_the_same_rule`
`verified-by: bravebot_agent::workspace::a_second_spelling_of_a_distrusted_file_is_read_as_untrusted`
`verified-by: bravebot_core::trust::a_rule_covers_a_case_variant_spelling_of_the_same_file`
`verified-by: bravebot_core::trust::a_folding_volume_applies_a_rule_in_both_polarities_to_the_other_spelling`
`verified-by: bravebot_core::trust::a_folding_volume_lets_the_weakest_case_variant_decide_every_spelling`
`verified-by: bravebot_core::trust::a_folding_volume_reads_a_long_s_as_the_letter_it_opens_as`
`verified-by: bravebot_core::trust::a_trust_reaches_the_names_the_simple_fold_joins_and_a_refusal_under_them_wins`
`verified-by: bravebot_core::permissions::an_allow_rule_covers_the_names_the_simple_fold_joins_where_the_volume_folds_case`
`verified-by: bravebot_agent::trust_fold_volume::a_trust_for_one_name_labels_a_file_ntfs_holds_apart_from_it_as_trusted`
`verified-by: bravebot_agent::trust_fold_volume::a_refusal_about_one_name_decides_every_name_ntfs_joins_with_it`
`verified-by: bravebot_agent::trust_fold_volume::the_trust_fold_joins_exactly_three_non_ascii_characters_with_ascii_letters_ntfs_holds_apart`
`verified-by: bravebot_core::trust::a_trust_does_not_reach_a_spelling_only_full_case_folding_joins`
`verified-by: bravebot_core::trust::a_refusal_about_a_spelling_only_full_case_folding_joins_decides_the_other`
`verified-by: bravebot_core::trust::withdrawing_a_trust_reaches_a_spelling_only_full_case_folding_joins`
`verified-by: bravebot_core::trust::a_case_sensitive_volume_keeps_spellings_apart`
`verified-by: bravebot_core::trust::a_map_moved_takes_the_new_volumes_answer`
`verified-by: bravebot_agent::workspace::a_volume_answering_to_either_spelling_folds_case`
`verified-by: bravebot_agent::workspace::a_volume_holding_the_spellings_apart_does_not_fold_case`
`verified-by: bravebot_agent::workspace::a_probe_that_cannot_tell_does_not_fold_case`
`verified-by: bravebot_agent::workspace::a_workspace_that_folds_inside_a_parent_that_does_not_folds_case`
`verified-by: bravebot_agent::workspace::a_workspace_that_does_not_fold_inside_a_parent_that_does_does_not_fold_case`
`verified-by: bravebot_agent::workspace::the_other_layouts_of_the_casefold_flag_keep_their_answers`
`verified-by: bravebot_agent::workspace::a_filesystem_with_no_flags_is_read_by_the_lookup_of_the_name`
`verified-by: bravebot_agent::workspace::the_trust_map_the_writer_reservation_and_the_memory_record_follow_the_workspace_s_own_casefold_flag`
`verified-by: bravebot_agent::workspace::a_workspace_whose_volume_cannot_be_asked_distrusts_folds_and_grants_none`
`verified-by: bravebot_agent::workspace::a_trust_store_for_a_directory_that_cannot_be_asked_says_so`
`verified-by: bravebot_agent::workspace::named_settings::a_spelling_in_another_case_reaches_a_file_not_made_yet_unless_the_volume_keeps_them_apart`
`verified-by: bravebot_agent::workspace::real_directories_with_the_casefold_flag_set_per_level_give_the_map_the_workspace_s_answer`
`verified-by: bravebot_core::trust::a_volume_that_could_not_be_asked_reads_a_refusal_in_every_case_and_a_trust_in_one`
`verified-by: bravebot_core::trust::an_undecided_boundary_reaches_the_other_case_where_the_volume_might_fold`
`verified-by: bravebot_core::trust::a_probe_answer_is_read_as_the_case_folding_it_says`
`verified-by: bravebot_core::trust::a_map_moved_takes_a_volume_that_could_not_be_asked`
`verified-by: bravebot_core::file_authority::a_second_writer_is_refused_under_the_other_case_where_the_volume_could_not_be_asked`
`verified-by: bravebot_agent::workspace::a_name_without_a_letter_is_asked_of_the_directory_above`
`verified-by: bravebot_agent::workspace::a_trust_store_takes_the_answer_of_the_volume_it_is_on`
`verified-by: bravebot_core::trust::spell_pair_folds_in_a_child_that_folds_under_a_root_that_keeps`
`verified-by: bravebot_core::trust::spell_pair_keeps_in_a_child_that_keeps_under_a_root_that_folds`
`verified-by: bravebot_core::trust::spell_pair_reads_an_unknown_child_as_a_refusal_folds_and_a_grant_does_not`
`verified-by: bravebot_core::trust::spell_pair_stops_at_the_first_segment_that_still_differs`
`verified-by: bravebot_core::trust::an_asked_source_finds_a_distrust_in_a_child_that_folds_under_a_root_that_keeps`
`verified-by: bravebot_core::trust::an_asked_source_does_not_grant_a_trust_in_a_child_that_keeps_under_a_root_that_folds`
`verified-by: bravebot_core::trust::copy_beneath_reads_each_segment_under_the_answer_for_its_directory`
`verified-by: bravebot_core::trust::withdraw_beneath_reads_each_segment_under_the_answer_for_its_directory`
`verified-by: bravebot_core::trust::integrity_beneath_or_reads_each_segment_under_the_answer_for_its_directory`
`verified-by: bravebot_core::trust::meet_keeps_the_answer_for_each_directory`
`verified-by: bravebot_core::trust::rebased_keeps_the_answer_for_each_directory`
`verified-by: bravebot_core::file_authority::a_slot_is_shared_by_the_answer_for_each_directory`
`verified-by: bravebot_agent::workspace::volume::an_ordinary_root_with_a_folding_child_answers_per_directory`
`verified-by: bravebot_agent::workspace::volume::a_folding_root_with_a_keeping_child_answers_per_directory`
`verified-by: bravebot_agent::workspace::volume::a_missing_directory_takes_the_answer_of_its_nearest_existing_ancestor`
`verified-by: bravebot_agent::workspace::volume::an_unreadable_directory_is_unknown`
`verified-by: bravebot_agent::workspace::volume::a_recreated_directory_is_asked_again`
`verified-by: bravebot_agent::workspace::volume::unknown_is_not_cached_and_no_ctime_means_no_entry`
`verified-by: bravebot_agent::workspace::volume::an_unreported_flag_on_the_roots_volume_takes_the_volume_answer`
`verified-by: bravebot_agent::workspace::volume::an_unreported_directory_on_another_volume_is_unknown`
`verified-by: bravebot_agent::workspace::volume::a_host_with_no_volume_id_answers_each_root_for_itself`
`verified-by: bravebot_agent::workspace::a_memory_under_a_subdirectory_is_recorded_by_that_directorys_answer`
`verified-by: bravebot_agent::workspace::a_writer_reservation_under_a_subdirectory_follows_that_directorys_answer`
`verified-by: bravebot_agent::workspace::the_trust_map_follows_the_casefold_flag_of_the_directory_below_the_workspace`
`verified-by: bravebot_agent::rewind::the_store_names_follow_the_answer_for_the_state_directory`
`verified-by: bravebot_tui::app::tests::trust_paths::changing_directory_gives_the_map_a_per_directory_case_source`
`verified-by: bravebot_agent::workspace::a_case_variant_spelling_of_a_distrusted_file_is_read_as_untrusted`
`verified-by: bravebot_agent::workspace::each_alias_in_the_table_reads_a_distrusted_file_as_untrusted_unless_it_is_a_listed_gap`
`verified-by: bravebot_agent::workspace::a_search_of_a_hard_link_to_a_distrusted_file_is_untrusted`
`verified-by: bravebot_agent::workspace::a_search_of_a_symbolic_link_to_a_distrusted_file_is_untrusted`
`verified-by: bravebot_agent::workspace::a_listing_of_a_hard_link_to_a_distrusted_file_is_untrusted`
`verified-by: bravebot_agent::workspace::a_repo_map_does_not_open_a_hard_link_to_a_distrusted_file`
`verified-by: bravebot_agent::workspace::a_walk_whose_other_names_could_not_be_found_is_untrusted`
`verified-by: bravebot_agent::turn::a_hard_link_to_a_distrusted_file_is_not_offered_for_vouching`
`verified-by: bravebot_core::policy::a_vouch_is_not_offered_for_a_file_distrusted_under_another_name`
`verified-by: bravebot_agent::turn::each_alias_in_the_table_is_refused_by_a_deny_rule_unless_it_is_a_listed_gap`
`verified-by: bravebot_agent::workspace::each_alias_in_the_table_that_spells_a_directory_is_left_out_of_a_program_lookup_unless_it_is_a_listed_gap`
`verified-by: bravebot_agent::workspace::each_alias_in_the_table_that_spells_a_directory_is_removed_from_a_browser_or_xdg_value_unless_it_is_a_listed_gap`
`verified-by: bravebot_agent::workspace::names_windows_reads_as_something_else_are_refused_there_only`
`verified-by: bravebot_agent::workspace::a_path_a_run_opens_is_refused_where_windows_reads_a_name_in_it_as_another_file`
`verified-by: bravebot_core::trust::a_refusal_recorded_about_one_form_of_a_name_decides_the_other`
`verified-by: bravebot_core::trust::a_trust_does_not_reach_a_canonically_equivalent_spelling`
`verified-by: bravebot_core::trust::the_weakest_of_two_equivalent_spellings_decides_every_form`
`verified-by: bravebot_core::trust::canonical_equivalence_does_not_merge_names_that_only_look_alike`
`verified-by: bravebot_core::canonical::every_character_decomposes_as_the_unicode_normalization_crate_decomposes_it`
`verified-by: bravebot_core::canonical::strings_of_letters_and_marks_decompose_as_the_unicode_normalization_crate_decomposes_them`
`verified-by: bravebot_core::canonical::names_unicode_makes_one_name_decompose_to_one_string`
`verified-by: bravebot_core::canonical::names_that_differ_by_more_than_their_form_decompose_to_different_strings`
`verified-by: bravebot_agent::workspace::a_canonically_equivalent_spelling_of_a_distrusted_file_is_read_as_untrusted`
`verified-by: bravebot_core::trust::a_later_decision_replaces_an_earlier_one`
`verified-by: bravebot_core::trust::a_path_named_in_full_reaches_the_rule_its_relative_name_wrote`
`verified-by: bravebot_core::trust::a_rule_outside_the_working_directory_decides_nothing_inside_it`
`verified-by: bravebot_core::trust::trusting_the_workspace_says_nothing_about_an_added_directory`
`verified-by: bravebot_core::trust::a_directory_vouched_for_above_the_project_covers_the_project`
`verified-by: bravebot_core::trust::trusting_the_filesystem_root_covers_the_working_directory_too`
`verified-by: bravebot_core::trust::the_deepest_absolute_rule_wins`
`verified-by: bravebot_core::trust::one_added_directory_does_not_cover_a_sibling`
`verified-by: bravebot_core::trust::equivalent_absolute_spellings_are_the_same_rule`
`verified-by: bravebot_core::trust::every_equivalent_absolute_spelling_reaches_the_same_rule`

<a id="TRUST-3"></a>
### TRUST-3: withdrawn, relative and absolute rules are separate namespaces

Replaced by TRUST-2, which keys every rule under a full path, so that the collapse two namespaces
were kept apart to prevent is unreachable rather than guarded against, and by TRUST-18, which owns
which name a path is asked about.

## What a write does

<a id="TRUST-4"></a>
### TRUST-4: what a write asks, and what it records

Every row describes the effective trust after a complete write. A started write is recorded even
when its final trust matches the rule already covering the path. A refused operation or one that
has not entered its filesystem effect records no write.

| data | destination | prompt? | effect on the map |
|---|---|---|---|
| trusted | trusted | no | a rule at that path, effective trust unchanged |
| untrusted | trusted | **yes** | that path becomes untrusted |
| trusted | untrusted | no | that path becomes trusted |
| untrusted | untrusted | no | a rule at that path, effective trust unchanged |
| either | never mentioned | **yes** | that path takes the data's trust |

A plain `run` line the sandbox holds, in a directory whose yes said confined lines run without asking
([RUN-5](tools/run.md#RUN-5)), is held to the "untrusted into trusted" row as well: where a word of its
argument list names a path the map holds untrusted, under any of that path's names, the line is put to a
person. `cp fetched.md AGENTS.md` is that row. `sh -c`, `python3 -c` and `make` name no path in their
argument list and are not covered. A line the audited table proves read-only copies nothing and is not
put to a person for the paths it names; what it prints keeps the label of those paths.

`/export` writes a file this process opens and records no write. It leaves out what a screen alone was
shown, so the file holds no untrusted data the planner was not given and no row of the table applies
([SESSION-17](sessions.md#SESSION-17)).

A prompt asks one question and only this one: **may this path stop being trusted?** That is the
only consequence a later step cannot undo, since a path recorded as untrusted can no longer be
examined or edited.

Parent and delegates use one live file authority. Before an effect may truncate or replace a
file, its exact path becomes untrusted. It remains untrusted while the effect is in progress,
and after any error following entry. Only a complete file replacement publishes its input's
trust. Another writer to an active path is refused before entering its own effect; other paths
remain available. A later complete trusted replacement can trust the path again.

The new file a staged write fills before renaming it over the destination
([WRITE-10](tools/write-file.md#WRITE-10)) has a name of its own, beginning `.bravebot-stage-`.
Any path with a component of that name, in any case the file system folds to it, reads as untrusted
whatever the rules over its directory say, and no vouch is offered for it. A listing and a search
leave it out. Where the body is untrusted and there is a state directory, the stage is recorded
there while it is still empty, incognito included, and a write whose stage cannot be recorded is
refused. The writer holds the record locked while the stage lives, and a locked record distrusts
nothing, so a delegate or another session starting meanwhile takes no rule from it. A later session
in that directory records a stage that a crash left as untrusted in its trust map, in an agent turn,
a manifest run and a rewind, so a `run` line that names it is held as the table above says. A copy
or a rename a program makes of it under another name is not followed. The record is removed once
the file is gone: by the writer, or, where the writer stopped first, by the next session in that
directory that finds the file missing from a directory that is there. Where the directory is missing
too the record is kept, since a volume that is not mounted brings the file back with it.

`verified-by: bravebot_agent::workspace::a_stage_being_written_is_not_read_as_its_directory_is`
`verified-by: bravebot_agent::workspace::a_stage_a_crash_left_is_out_of_walks_and_distrusted_by_a_later_session`
`verified-by: bravebot_agent::workspace::a_stage_record_lasts_only_as_long_as_the_stage`
`verified-by: bravebot_agent::workspace::a_stage_a_crashed_whole_write_left_is_recorded`
`verified-by: bravebot_agent::workspace::an_empty_or_cut_stage_record_distrusts_nothing`
`verified-by: bravebot_agent::workspace::a_stage_a_live_writer_is_filling_adds_no_rule`
`verified-by: bravebot_agent::workspace::a_stage_another_process_writes_is_distrusted_only_once_that_process_stops`
`verified-by: bravebot_agent::workspace::a_record_is_removed_once_its_stage_is_gone_from_a_directory_that_is_there`
`verified-by: bravebot_agent::workspace::a_record_a_writer_holds_is_not_removed`
`verified-by: bravebot_agent::workspace::an_untrusted_write_whose_stage_cannot_be_recorded_is_refused`
`verified-by: bravebot_agent::memory::a_stage_record_keeps_a_path_that_is_not_utf8`
`verified-by: bravebot_agent::turn::a_stage_an_earlier_session_left_is_distrusted_in_a_turn`
`verified-by: bravebot_agent::manifest::a_stage_an_earlier_session_left_is_distrusted_in_a_plan`
`verified-by: bravebot_core::policy::a_stage_asked_about_as_a_subtree_is_not_trusted`

Byte capture and label lookup share a boundary with effect entry and successful publication.
No reader can capture replacement bytes under an earlier grant. This covers context files,
attachments, deferred references and searches as well as direct reads. A capture that only reads
holds the boundary shared with other such captures, and every capture that enters or completes an
effect holds it exclusive, so listings and searches overlap ([TURN-10](turns.md#TURN-10)) and an
effect still waits for every reader and is waited for by every reader. The work inside the boundary
is what must be atomic with the decision it protects, and a long read or walk is kept out of it
where it can be. A listing measures the labels of the paths it will name inside the shared
boundary, and walks the tree and records the observation outside it. A search walks with no hold,
then reads each file and measures that file's label inside one shared boundary. A write's entry
holds it exclusive for the revision check, the trust lookup and reserving the path, and reads the
file for its backup after that, while the path is reserved and reads as untrusted.

A read of what a destination holds before it is replaced, for a write's preview and backup and for
the scan of what a `run` redirection leaves, opens the path without waiting for a writer and keeps
the bytes only of a regular file. A pipe at the destination has no pre-image: the preview shows an
empty file, the backup is not kept and the scan passes the destination over. The writer a pipe's
reader would wait for is the write or the line itself, which opens the destination after that read,
so a read that waited would never return, and would keep every capture waiting with it. The list
of backups is not held while the file is read.

The preview a `write_file` shows, and a vouch's, hold it shared. The label check at the start of a
`run` line holds it shared for the revision read and the map lookup only: the line's gates read no
file and run before the boundary, and the line's trail entry is written after it. A `read_file`
runs its gates before the boundary and writes its trail lines after it, and a listing and a search
record their observation after it. No sink is called while any of these holds the boundary, so an
effect waiting to enter never waits on a sink.

Collection never merges a delegate's stale file snapshot. No coordination lock spans a prompt,
model call or child join. Session callers retain this same authority after turn-owned children
finish, including on failure or cancellation, and save its current file decisions rather than
substituting the map from before the turn. Manifest runs also retain current file decisions on
every returned error or cancellation, as [manifest.md](manifest.md) requires.

Approvals based on a preview are checked before effect entry against the path's stamp, which is
its revision and the number of `run` lines started, both taken in the same capture that drew the
preview and compared as numbers. The stamp check applies to a vouch, a `write_file` (text or a
picture), a `download_url` destination, an `edit_file`, and a write step of a manifest run.
An `edit_file` takes its stamp when it reads the file for the edit, in the same capture as the
bytes it will compare, and not when it writes. The
revision is compared for every write. The count of `run` lines is compared only where a person was
asked: a `run` line that starts while a person is asked voids the answer, because a program opens
files its line does not name and moves no revision, and the person read a preview it may have made
untrue. A write the mode answered, or that a rule or the trust map allowed without a question, was
shown to nobody, so a `run` line that started after its stamp, such as one a sibling delegate
started, voids nothing. A write the mode leaves to a person, such as one that creates a credential
or lands on a protected path under a mode that answers other writes, counts as asked. A vouch the
mode answered is compared the same way, by revision alone, and one a person answered is compared
whole: its revision, the count of `run` lines, and the file's change token
([READ-7](tools/read-file.md#READ-7)), taken in the same capture that drew the preview and compared
under the exclusive hold the trust decision is made in. The token is the file's size and
modification time hashed together, which is shape rather than content, so nothing derived from the
bytes is compared, and the limits [READ-7](tools/read-file.md#READ-7) states apply to the check: a
rewrite that keeps the size and leaves the modification time alone is not seen, and a file whose
token cannot be taken is no match, so the answer is thrown away rather than spent. Whether a person
was asked is the word of the confirmer that put the question, taken from
one look at the mode with the answer, so a mode changed while the question was put does not change
how the write is compared. A new file in the session's own directory ([TRUST-14](#TRUST-14)) has no
rule of its own here: it is compared as any other write, by revision alone where nobody was asked
and whole where a person was, and a file that appears at the path after the stamp moves the
revision and refuses the write. A vouch a person answered after a `run` line started is thrown away and the read says so. A
write or an edit a person answered after that writes nothing, leaves the file as it was and tells
the planner that the path may have changed while the user was being asked, so it reads the file
again if its contents matter and repeats the call. A write nobody was asked about whose revision
moved writes nothing, leaves the file as it was and tells the planner that the file may have been
written, or a command started, since the write was prepared, that no approval question was put, and
to repeat the call. Both refusals are recorded as refusals, saying whether a person was being asked
([trace.md](trace.md)). An edit is refused before its endorsement is used.
Where a mode answered and the vouch is thrown away because the path's revision moved, the read is
told that the permission mode answered the offer and nobody was asked, that the path was written or
a decision about it or a directory above it was made since the read began, that nothing was trusted, and to read it again
if it is still needed. A path whose vouch was thrown away is offered again by the next read of it, about the file
as it is then, so the read's own advice to read again is true. An answer that was spent, and a no,
keep the path asked about for the rest of the turn. A change to another path invalidates no
approval and no vouch, but any `run` line that started since the preview was drawn voids a vouch,
a write approval and an edit approval a person gave, of every path. The price is one more question,
or one refused write, after a `run` line that started while a person's question was open, even a
line that wrote nothing. A write nobody was asked about pays nothing for a `run` line.
What a write nobody was asked about gives up: a `run` line that a sibling delegate started after the
stamp can rewrite the file without moving its revision, and the write then replaces those bytes
without anyone having seen them. This is the accepted cost of comparing by revision alone, so that
one delegate's `run` line does not refuse the writes of the others under a mode that asks nobody.
The count moves no revision, so the output of other running commands keeps its label. The
write-back exception in [WRITE-4](tools/write-file.md#WRITE-4) compares the same count against the
count taken when its slot was read. A backup records the trust of its bytes at capture, taken under
the boundary with the entry of the write that replaces them.
Where the directory a name is looked up in folds case (TRUST-2, asked per directory), every spelling of a path is that path, both for the writer
an active path refuses and for the revision an approval is checked against, so a run line
redirecting to one file under two such spellings is refused as a second writer to it. Where that
directory could not be asked, the spellings are one path here as well, since refusing a writer only narrows. Canonically
equivalent spellings are one path here on every volume, because refusing a writer and invalidating
an approval only narrow. On a volume that holds two such names apart, a second writer to the other
name may be refused, and on one that does not, no second writer to the one file is let in.

A file has more names than its spellings: a symbolic link to it, a hard link to it, and its name
under another open directory that is the same directory. A write and the writer reservation cover
every one of them, and a read asks under every one and takes the weakest answer, and so does what
is built from reads of many files: a listing, a search and a repository map ask under every name of
each file they report or open, and `read_git` asks under every name of the repository's directory
(for `.git` and, for a status, the tree) and of each path an answer showed, and the offer to vouch for a file is not put where another name is
distrusted, because a yes would not change the read. A walk looks up the hard links of a file only
when a `stat` of it shows a link count above one, builds the index of them once for the walk, and
looks up a second path to the tree only when a directory is open beside the root. The other names
are found by following the link, by device and inode for a hard link, and by device and inode of the
directory for a second path to a tree, on Unix. An untrusted write distrusts every name, a second
writer under any of them is refused while the first is open, and a complete trusted write trusts
only the name that was typed, so it cannot lift another name out of a directory the map distrusts,
nor one a person distrusted by a rule of its own: that name was distrusted by the entry, and the
completion puts the distrust back. A name the map had no rule against is left undecided, as before.
A hard link that a staged write left holding the old bytes does not take the body's trust: it is
untrusted where the file read as untrusted under any of its names before the write, and otherwise
has what the rules over its directory say ([WRITE-10](tools/write-file.md#WRITE-10)). A file with
more than one link whose lookup did not finish is written in place rather than staged, since a
staged write would leave a name the lookup missed holding bytes the write does not account for.
That write in place is refused with nothing written where the file has more links than the lookup
found names, since it would change a name that may be outside the working directory
([WRITE-10](tools/write-file.md#WRITE-10), TRUST-10). A lookup that finished is not compared with
the link count, so a staged write over a file with a link outside every open directory puts a new
file at the name and leaves the outside name holding the old bytes. The rest of this clause applies
to a write whose lookup did not finish as to any other.
Where the lookup cannot finish for a file, because the walk reached its cap or a directory could not
be listed, a read of the file is untrusted and so is the backup the write takes of it. A lookup that
did not finish is never read as a file with no other name. This holds for the label of one path, for
the question whether a read is quarantined, and for several paths asked together, where one
unfinished lookup makes the whole answer untrusted. The same holds for the locations an LSP answer
names and the file it was asked at ([LSP-3](tools/lsp.md)). A name that is not UTF-8 ends the lookup
the same way, whether the name typed lands on it or one of the file's other names is it. The first
is pinned on every host by a declared landing, for one call and for a walk, and on Linux by a name
made on disk; the second is reasoned only on this host, since the file system here does not hold
such a name.

A redirection in a `run` line is a write and is entered the same way: at every open of a destination
the other names of the file are looked up, and the destination is reserved, recorded as a memory
where it is one, and completed under every one of them. The line is refused as a second writer when
any name is held by another effect, including a destination of the same line. A name a destination
gains after its first open, because an earlier part of the line left a link at it, is entered when
that open happens and is left untrusted when the line ends, since the yes to the line was about
the destination as it stood. The names are those of the lookup above and each name
`Workspace::names_reached` gives for the typed path, which are the names a file tool would ask
under: the spelling with
each `..` taken out where no link is on the way, and the place the path lands. A line that opens
one file under two spellings (`> d/../dd.txt` and then `> dd.txt`) is refused at the second open
as a second writer, in either order.

Where a redirection leaves a name untrusted that could be read before the line, the map also records
that a redirection is why, and a later redirection into the name keeps that record. A line that
failed or was cancelled records it too. A name that was already untrusted for another reason gets no
record. Every rule written at the name afterwards drops it. The record only words why a read is
quarantined ([READ-12](tools/read-file.md#READ-12)): no question about a path's integrity looks at
it, and it is not written to a session record.

A rewind and a `/hunks` put back are writes entered under every name as well. The other names of the
file are looked up as a write looks them up, from the names and metadata of the file system and never
from bytes, and every name is distrusted in the session's map before the bytes go back. A name that is
a definition's memory is recorded first ([MEMORY-5](definition-memory.md#MEMORY-5)), and a put back
that cannot be recorded is refused. A write that fails leaves every name distrusted. After a complete
write, a rewind of bytes the map trusted at the rewind point gives each name the decision it had there,
and `/hunks` gives the map back as it was before the write, and each settles the record for every name.
Where the lookup of the other names did not finish, a rewind does not trust the file again. A `/hunks`
comparison and its re-read before the write ask under every name and take the weakest answer, so a file
distrusted under another name, or whose other names were not all found, is not compared and is not
written, and the names are looked up again after the question about a protected name, so a link made
while a person answers is covered. Neither takes the writer reservation. The reservation is held in the
live file authority by the effects of a turn, and neither enters that authority under any name, the one
typed included. A rewind runs after the turn's delegates and background jobs have finished cleanup and
the language servers have stopped ([SESSION-19](sessions.md#SESSION-19)), and `/hunks` waits for the
turn to end ([CMD-8](commands.md#CMD-8)), so no effect of the turn is open on a name the put back
enters. A program that something other than the turn started is not tracked or coordinated
([SESSION-19](sessions.md#SESSION-19)), which is the cost of a file another process writes
(Known costs).

`verified-by: bravebot_core::policy::a_lookup_of_other_names_that_did_not_finish_reads_as_untrusted`
`verified-by: bravebot_core::policy::a_trusted_write_leaves_an_exact_distrust_on_another_name_of_the_file`
`verified-by: bravebot_core::file_authority::an_exact_distrust_on_another_name_survives_completion_and_a_drop_distrusts_every_name`
`verified-by: bravebot_agent::workspace::a_read_whose_other_names_could_not_be_found_is_untrusted`
`verified-by: bravebot_agent::lsp::a_location_whose_other_names_could_not_be_found_is_untrusted`
`verified-by: bravebot_tui::sessions::failed_manifest_retains_file_decisions_live_and_resumed`
`verified-by: bravebot_tui::sessions::cancelled_manifest_retains_file_decisions_live_and_resumed`
`verified-by: bravebot_ui_bridge::manifest::ordinary_manifest_endings_keep_file_trust_in_the_bridge`
`verified-by: bravebot_agent::turn::overlapping_delegate_writes_follow_effect_order_in_both_collection_orders`
`verified-by: bravebot_agent::workspace::reads_before_write_publication_and_failed_replacements_remain_untrusted`
`verified-by: bravebot_agent::tools::tests::arguments::a_redirection_spelled_with_dotdot_leaves_the_plain_name_untrusted`
`verified-by: bravebot_agent::tools::tests::arguments::an_absolute_redirection_spelled_with_dotdot_leaves_the_plain_name_untrusted`
`verified-by: bravebot_agent::tools::tests::arguments::a_redirection_through_a_link_and_a_dotdot_leaves_the_file_it_lands_on_untrusted`
`verified-by: bravebot_agent::tools::tests::arguments::two_spellings_of_one_redirection_destination_in_a_line_are_refused_as_a_second_writer`
`verified-by: bravebot_agent::tools::tests::arguments::a_redirection_spelled_with_dotdot_does_not_relabel_the_lines_own_output`
`verified-by: bravebot_agent::tools::tests::arguments::a_vouched_append_through_a_dotdot_spelling_keeps_its_output_trusted_and_leaves_the_file_untrusted`
`verified-by: bravebot_agent::workspace::shared_file_authority_preserves_aliases_scratch_added_paths_and_independent_writes`
`verified-by: bravebot_core::file_authority::path_revisions_follow_whole_segment_ancestors`
`verified-by: bravebot_core::file_authority::completion_observes_ancestor_decisions_but_not_sibling_decisions`
`verified-by: bravebot_core::file_authority::an_untrusted_write_through_another_spelling_is_read_untrusted_under_both`
`verified-by: bravebot_core::file_authority::a_second_writer_through_another_spelling_is_refused_while_the_first_is_open`
`verified-by: bravebot_core::file_authority::a_second_writer_through_the_other_sharp_s_is_refused_while_the_first_is_open`
`verified-by: bravebot_core::file_authority::a_decision_through_another_spelling_moves_the_revision_of_the_path`
`verified-by: bravebot_core::file_authority::readers_hold_the_boundary_at_the_same_time`
`verified-by: bravebot_core::file_authority::an_effect_cannot_enter_while_a_reader_holds_the_boundary`
`verified-by: bravebot_core::file_authority::a_reader_cannot_capture_while_an_effect_holds_the_boundary`
`verified-by: bravebot_agent::tools::tests::reading_together::a_listing_walk_does_not_hold_an_effect_out_and_is_labelled_after_it`
`verified-by: bravebot_agent::tools::tests::reading_together::a_listing_waits_for_an_effect_holding_the_boundary_to_label_its_paths`
`verified-by: bravebot_agent::tools::tests::reading_together::a_search_walk_does_not_hold_an_effect_out_and_is_labelled_after_it`
`verified-by: bravebot_agent::tools::tests::reading_together::a_search_waits_for_an_effect_holding_the_boundary_to_read_a_file`
`verified-by: bravebot_agent::tools::tests::reading_together::a_write_file_peek_does_not_wait_for_a_reader_holding_the_boundary`
`verified-by: bravebot_agent::tools::tests::reading_together::a_run_label_check_does_not_wait_for_a_reader_holding_the_boundary`
`verified-by: bravebot_agent::workspace::the_backup_read_does_not_hold_the_exclusive_boundary`
`verified-by: bravebot_agent::workspace::the_backup_list_is_not_held_while_the_replaced_file_is_read`
`verified-by: bravebot_agent::workspace::a_pipe_at_a_destination_has_no_pre_image_and_is_not_waited_on`
`verified-by: bravebot_agent::workspace::a_write_over_a_pipe_keeps_no_backup_and_leaves_the_boundary_free`
`verified-by: bravebot_agent::tools::tests::reading_together::a_write_file_over_a_pipe_returns_and_leaves_the_boundary_free`
`verified-by: bravebot_agent::tools::tests::reading_together::a_run_redirecting_into_a_pipe_returns_and_leaves_the_boundary_free`
`verified-by: bravebot_agent::workspace::an_untrusted_write_in_another_case_is_read_back_untrusted_under_either_spelling`
`verified-by: bravebot_agent::turn::a_line_naming_one_file_under_two_case_spellings_is_refused_as_a_second_writer`
`verified-by: bravebot_agent::turn::a_redirection_through_a_symbolic_link_distrusts_the_file_the_link_leads_to`
`verified-by: bravebot_agent::turn::a_redirection_through_a_hard_link_distrusts_the_other_name_of_the_file`
`verified-by: bravebot_agent::turn::a_line_naming_a_file_and_a_symbolic_link_to_it_is_refused_as_a_second_writer`
`verified-by: bravebot_agent::rewind::a_rewind_into_a_file_that_is_also_a_memory_records_the_memory_too`
`verified-by: bravebot_agent::rewind::a_rewind_into_a_file_hard_linked_as_a_memory_records_the_memory`
`verified-by: bravebot_agent::rewind::a_rewind_that_ends_trusted_settles_every_name_of_the_file`
`verified-by: bravebot_agent::hunks::a_file_distrusted_only_under_another_name_is_not_compared_and_not_written`
`verified-by: bravebot_agent::hunks::a_file_whose_other_names_were_not_all_found_is_not_compared`
`verified-by: bravebot_agent::hunks::a_hunk_put_back_into_a_file_that_is_also_a_memory_distrusts_and_settles_the_memory`
`verified-by: bravebot_agent::hunks::every_name_of_the_file_is_distrusted_before_the_write_is_entered`
`verified-by: bravebot_agent::turn::a_redirection_through_a_link_to_a_memory_records_the_memory`
`verified-by: bravebot_agent::turn::a_redirection_reopened_through_a_link_an_earlier_part_made_distrusts_the_file_it_reaches`
`verified-by: bravebot_agent::workspace::each_alias_in_the_table_reads_back_an_untrusted_write_as_untrusted_unless_it_is_a_listed_gap`
`verified-by: bravebot_agent::workspace::each_alias_in_the_table_is_refused_as_a_second_writer_unless_it_is_a_listed_gap`
`verified-by: bravebot_core::file_authority::an_untrusted_write_through_an_equivalent_spelling_is_read_untrusted_under_both`
`verified-by: bravebot_core::file_authority::a_second_writer_through_an_equivalent_spelling_is_refused_while_the_first_is_open`
`verified-by: bravebot_core::file_authority::a_decision_through_an_equivalent_spelling_moves_the_revision_of_the_path`
`verified-by: bravebot_core::file_authority::a_writer_under_two_names_reserves_and_distrusts_both`
`verified-by: bravebot_core::file_authority::a_trusted_write_does_not_lift_another_name_out_of_a_distrusted_directory`
`verified-by: bravebot_agent::workspace::the_other_names_of_a_file_are_its_hard_links_landing_and_second_path`
`verified-by: bravebot_agent::workspace::a_hard_link_is_found_by_device_and_inode_and_the_walk_gives_up_at_its_cap`
`verified-by: bravebot_agent::tools::tests::confinement::a_hard_link_is_refused_when_the_walk_for_its_other_names_gives_up_under_a_write_rule`
`verified-by: bravebot_agent::tools::tests::confinement::a_name_that_lands_on_a_name_that_is_not_text_is_held_by_every_file_tool_predicate`
`verified-by: bravebot_agent::tools::tests::confinement::a_link_to_a_directory_whose_name_is_not_utf8_is_held_and_its_lookalike_is_not`
`verified-by: bravebot_agent::workspace::a_walk_reads_a_landing_that_is_not_text_as_a_lookup_that_did_not_finish`
`verified-by: bravebot_agent::workspace::a_destination_that_is_not_text_is_its_own_landing_and_is_no_name`
`verified-by: bravebot_agent::workspace::an_untrusted_write_through_a_canonically_equivalent_spelling_is_read_back_untrusted_under_either`
`verified-by: bravebot_agent::turn::a_line_naming_one_file_under_two_equivalent_spellings_is_refused_as_a_second_writer`
`verified-by: bravebot_agent::turn::a_redirection_distrusts_every_name_of_the_file_it_wrote`
`verified-by: bravebot_agent::turn::a_line_naming_one_file_under_two_of_its_names_is_refused_as_a_second_writer`
`verified-by: bravebot_agent::turn::a_redirection_enters_a_name_an_earlier_part_of_the_line_gave_the_file`
`verified-by: bravebot_agent::turn::a_redirection_whose_other_names_were_not_all_found_leaves_the_file_untrusted`
`verified-by: bravebot_agent::turn::a_trusted_redirection_does_not_lift_a_name_of_the_file_out_of_a_distrusted_directory`
`verified-by: bravebot_agent::turn::each_alias_in_the_table_reads_back_a_redirection_through_it_as_untrusted_unless_it_is_a_listed_gap`
`verified-by: bravebot_core::policy::a_vouch_for_the_version_shown_is_spent_on_it`
`verified-by: bravebot_core::policy::a_vouch_is_not_spent_on_a_version_nobody_was_shown`
`verified-by: bravebot_core::policy::a_vouch_is_not_spent_after_a_program_started_while_the_question_was_open`
`verified-by: bravebot_agent::tools::tests::vouching_after_a_preview::a_yes_is_not_spent_when_a_program_started_while_the_person_was_asked`
`verified-by: bravebot_agent::tools::tests::vouching_after_a_preview::a_read_after_a_thrown_away_answer_asks_the_person_again`
`verified-by: bravebot_agent::tools::tests::vouching_after_a_preview::a_yes_a_person_gave_is_not_spent_on_a_file_another_process_rewrote_while_the_question_was_open`
`verified-by: bravebot_agent::tools::tests::vouching_after_a_preview::a_yes_a_person_gave_is_not_spent_on_a_same_size_rewrite_that_moved_the_modification_time`
`verified-by: bravebot_agent::tools::tests::vouching_after_a_preview::a_read_after_a_rewritten_files_answer_was_thrown_away_asks_the_person_again`
`verified-by: bravebot_agent::turn::a_delegate_whose_vouch_was_thrown_away_is_asked_again_and_reports`
`verified-by: bravebot_agent::tools::tests::vouching_after_a_preview::a_yes_the_mode_gave_is_spent_when_a_program_started_while_the_question_was_open`
`verified-by: bravebot_agent::tools::tests::vouching_after_a_preview::a_yes_the_mode_gave_is_not_spent_on_a_file_whose_revision_moved_while_the_question_was_open`
`verified-by: bravebot_agent::workspace::an_endorsed_write_is_refused_when_a_program_started_after_the_read`
`verified-by: bravebot_agent::workspace::an_endorsed_write_proceeds_when_no_program_started_after_the_read`
`verified-by: bravebot_agent::workspace::a_program_started_before_the_read_does_not_void_the_write`
`verified-by: bravebot_agent::workspace::a_stale_write_does_not_consume_the_endorsement`
`verified-by: bravebot_agent::turn::a_run_that_started_while_a_write_was_being_asked_voids_the_yes`
`verified-by: bravebot_agent::turn::a_write_is_made_when_no_run_started_while_it_was_being_asked`
`verified-by: bravebot_agent::turn::a_run_that_started_while_a_picture_write_was_being_asked_voids_the_yes`
`verified-by: bravebot_agent::turn::a_picture_is_written_when_no_run_started_while_it_was_being_asked`
`verified-by: bravebot_agent::turn::a_run_that_started_while_a_download_was_being_asked_voids_the_yes`
`verified-by: bravebot_agent::turn::a_download_is_saved_when_no_run_started_while_it_was_being_asked`
`verified-by: bravebot_agent::turn::a_run_that_started_while_an_edit_was_being_asked_voids_the_yes`
`verified-by: bravebot_agent::turn::an_edit_is_made_when_no_run_started_while_it_was_being_asked`
`verified-by: bravebot_agent::manifest::a_run_that_started_while_a_planned_write_was_being_asked_voids_the_yes`
`verified-by: bravebot_agent::manifest::a_planned_write_is_made_when_no_run_started_while_it_was_being_asked`
`verified-by: bravebot_core::file_authority::a_stamp_holds_by_revision_and_by_run_lines_only_where_a_person_was_asked`
`verified-by: bravebot_agent::workspace::a_run_line_voids_only_a_write_a_person_was_asked_about_and_the_revision_voids_both`
`verified-by: bravebot_agent::turn::a_run_that_started_while_the_mode_answered_a_write_does_not_void_it`
`verified-by: bravebot_agent::turn::a_run_that_started_while_the_mode_answered_a_picture_write_does_not_void_it`
`verified-by: bravebot_agent::turn::a_run_that_started_while_the_mode_answered_a_download_does_not_void_it`
`verified-by: bravebot_agent::turn::a_run_that_started_while_the_mode_answered_an_edit_does_not_void_it`
`verified-by: bravebot_agent::manifest::a_run_that_started_while_the_mode_answered_a_planned_write_does_not_void_it`
`verified-by: bravebot_agent::turn::a_run_line_a_sibling_starts_does_not_void_a_delegates_unasked_write`
`verified-by: bravebot_agent::turn::a_run_line_a_sibling_starts_does_not_void_a_new_file_in_the_sessions_own_directory`
`verified-by: bravebot_agent::turn::a_file_that_appears_in_the_sessions_own_directory_after_the_stamp_is_not_overwritten`
`verified-by: bravebot_agent::turn::a_mode_moved_to_asking_before_the_confirmer_looks_leaves_the_write_compared_as_asked`
`verified-by: bravebot_agent::turn::a_mode_moved_to_bypass_before_the_confirmer_looks_leaves_the_write_compared_by_revision`
`verified-by: bravebot_agent::permission_mode::a_write_names_who_answered_it_from_one_look_at_the_mode`
`verified-by: bravebot_agent::permission_mode::plan_mode_names_itself_for_the_refusal_of_a_write`
`verified-by: bravebot_agent::turn::a_run_that_started_while_a_protected_write_was_being_asked_voids_the_yes_in_accept_edits`
`verified-by: bravebot_agent::turn::an_unasked_write_over_a_file_whose_revision_moved_is_refused_without_saying_a_person_was_asked`
`verified-by: bravebot_agent::workspace::a_refusal_of_a_write_nobody_was_asked_about_does_not_say_the_user_was_asked`
`verified-by: bravebot_core::policy::a_vouch_a_mode_answered_is_spent_after_a_program_started_beside_it`
`verified-by: bravebot_agent::turn::a_vouch_the_mode_answered_survives_a_run_line_a_sibling_started`
`verified-by: bravebot_core::policy::a_path_is_offered_again_only_after_an_answer_was_thrown_away`

**Why writing trusted data never asks.** Trusted data means the turn observed nothing untrusted,
so it holds no byte an attacker influenced, and the destination only ever gains trust. There is
nothing to ask about.

**Why untrusted data into a trusted path must mark it untrusted.** This closes the round trip.
Untrusted bytes are anything derived from the web or from a file outside a trusted path; written
into a trusted tree and read back as trusted they would launder injected text into trusted input,
and the map would become a bypass for the gate it exists to support.

**Why a path nobody has mentioned asks either way.** It differs from one deliberately marked
untrusted: the first has no decision behind it, so the first write there is the moment to ask.
This is also what makes declining at startup meaningful, since with nothing vouched for every
write is shown.

`verified-by: bravebot_core::policy::trusted_data_into_a_trusted_path_is_silent_and_records_the_path_as_it_was`
`verified-by: bravebot_core::policy::untrusted_data_into_a_trusted_path_prompts_and_distrusts_the_path`
`verified-by: bravebot_core::policy::trusted_data_into_an_untrusted_path_is_silent_and_trusts_the_path`
`verified-by: bravebot_core::policy::untrusted_data_into_an_untrusted_path_is_silent_and_records_the_path_as_it_was`
`verified-by: bravebot_agent::turn::a_slot_written_back_to_its_file_after_a_run_line_rewrote_the_file_restores_it_and_asks_only_where_the_rewrite_left_the_path_undecided`
`verified-by: bravebot_core::policy::an_unvouched_path_prompts_either_way`
`verified-by: bravebot_core::policy::a_file_written_with_untrusted_data_reads_back_untrusted`
`verified-by: bravebot_core::policy::a_file_read_back_under_another_spelling_is_still_untrusted`
`verified-by: bravebot_core::policy::a_held_copy_of_an_untrusted_file_asks_and_the_copy_of_a_trusted_one_does_not`
`verified-by: bravebot_core::policy::a_held_line_naming_a_path_outside_the_root_with_no_rule_asks`

<a id="TRUST-5"></a>
### TRUST-5: reconciliation marks the exact path, never the parent

Reconciliation records the file written, and no directory above it. A write takes one route: the
effect it completes.

**Why.** One untrusted file does not taint its siblings. Marking the parent would turn a single
fetched page into a project nobody may edit.

`verified-by: bravebot_core::policy::untrusted_data_into_a_trusted_path_prompts_and_distrusts_the_path`
`verified-by: bravebot_core::policy::trusted_data_into_an_untrusted_path_is_silent_and_trusts_the_path`
`verified-by: bravebot_core::file_authority::a_completed_write_records_the_file_and_no_directory_above_it`
`verified-by: bravebot_agent::turn::a_fetched_page_written_into_a_trusted_tree_distrusts_only_the_file`

## How long an answer lasts

<a id="TRUST-6"></a>
### TRUST-6: the map belongs to the session, not the directory

A session start asks unless an earlier yes was kept for that directory ([TRUST-23](#TRUST-23)).
A no is never kept, so a directory answered with a no asks again. `/clear` begins a session and
therefore asks, on the same terms. `--resume` does not ask, and restores the map from the record of
the session chosen; a record from before maps were kept has none, and is asked about.

A record written by a sitting that had bypass on at any point says so, and `--resume` restores neither
its map nor its opened directories: the mode answered the startup question and each vouch in the
person's place ([MODE-4](permission-modes.md#MODE-4)), so what the map holds is not an answer the
person resuming gave, and it asks. A rule the person made in that sitting by hand is not kept either,
which is the cost of a record that cannot tell the two apart. Resuming with the flag again is
answered by the mode as it was.

A continuing caller keeps the current map after success, returned error or cancellation, after
joining the turn's children. This includes grants made while loading context before a later load
fails and downgrades recorded by effects. The caller adopts that map before saving or starting
another turn; a pre-turn copy cannot replace it. A record is written by one process at a time
([SESSION-38](sessions.md#SESSION-38)), so the map one process recorded is not replaced by a copy
another process made before it.

`verified-by: bravebot_tui::app::tests::permissions::a_resume_without_the_flag_asks_where_bypass_answered_for_the_record`
`verified-by: bravebot_tui::sessions::a_record_written_under_bypass_restores_no_trust_and_no_directory`
`verified-by: bravebot_cli::plain_retention_tests::failed_plain_turn_excludes_replacement_from_the_next_request`
`verified-by: bravebot_agent::turn::retention::early_loading_errors_return_current_decisions`
`verified-by: bravebot_agent::turn::ordinary_parent_endings_retain_delegate_file_and_program_decisions`
`verified-by: bravebot_ui_bridge::retention::worker::bridge_ordinary_endings_keep_decisions_live_and_resumed`
`verified-by: bravebot_ui_bridge::retention::worker::a_desktop_turn_records_whether_bypass_answered_for_the_person`
`verified-by: bravebot_ui_bridge::bridge::a_desktop_fork_carries_the_mark_that_bypass_answered_in_its_parents_map`
`verified-by: bravebot_cli::running::a_one_shot_run_records_whether_bypass_answered_for_the_person`
`verified-by: bravebot_session::sessions::a_second_resume_cannot_erase_the_distrust_the_first_recorded`

A kept yes is the yes and nothing else the session held. The session it settles starts from the rule
a yes writes and from no other: a path an earlier session's writes marked untrusted, a directory it
opened, a file it vouched for, and a no given inside the tree are all left behind with that
session, as they are when the person presses `y` again.

[MEMORY-5](definition-memory.md#MEMORY-5) specifies one path that is not left behind: a
definition's memory a write left untrusted is recorded outside the session, and before every turn in
that directory the path is untrusted whatever the person answered, until a write leaves it trusted
or a person vouches for it.

**What the record keeps is the name, not the key.** A rule inside the project is written down
relative to it and a rule outside is written down in full, and a resume reads the relative ones
under the directory it is resuming into. The map holds full paths (TRUST-2), and a record of those
would fail quietly the moment the checkout was moved or renamed: every rule would name a path that
is no longer there, nothing would match, and the session would resume behaving as though nobody had
vouched for anything. Recording the name and putting the directory back on it at load is what keeps
a record about the same files.

**What is not the map is not covered by this.** An `allow` rule a checkout proposed and a person
granted is recorded per workspace, and a later session there honours it without asking
([permissions.md](permissions.md#PERM-15)). That is not trust inferred from what a file said, which
TRUST-1 rules out: it is an answer a person gave, about one rule text from one named file, and what a
rule decides is whether they are asked rather than what is trusted. The map is still asked about
afresh, so a session inheriting such a grant trusts no path nobody vouched for.

**Why a yes lasts.** The question grants standing permission over a tree, and it says that the yes
is kept: what it keeps, how far it reaches, the file it is written in and how to take it back are on
the screen before the key is taken. A person who presses `y` has been asked whether it should
last. Asking again would protect only a person who reads the tree before pressing `y` each time,
since a fresh yes trusts whatever arrived since the last session too, and a question answered every
morning is answered without being read. A kept yes is narrowed to what a yes in that directory could
only mean (TRUST-23). A resume is not an exception to the question being asked: the answer honoured
is the one that session's own user gave, and it carries the rules that session's writes recorded,
which is what stops a resumed turn reading back a file an earlier turn of the same session poisoned.

**Why a no does not.** A no grants nothing, so there is nothing to carry forward. Asking again is
how a person changes their mind, and a session started with nothing trusted has no other question
that vouches for the whole tree at once.

**Why one key.** A second key for a longer lifetime would put a question about lifetime to a person
who has already decided to vouch for the tree, on a screen that names what a yes keeps either way.

`verified-by: bravebot_session::sessions::a_record_resumes_its_rules_under_the_directory_it_is_read_in`
`verified-by: bravebot_tui::app::tests::trust_paths::a_fresh_session_is_asked_rather_than_inheriting_a_map`
`verified-by: bravebot_tui::app::tests::trust_paths::a_remembered_answer_settles_a_fresh_session`
`verified-by: bravebot_ui_bridge::remembered_trust::a_remembered_yes_settles_the_next_session_started_there`
`verified-by: bravebot_tui::app::tests::trust_paths::a_resume_starts_with_the_map_its_own_record_kept`
`verified-by: bravebot_ui_bridge::remembered_trust::a_resume_takes_its_own_map_before_a_kept_answer`
`verified-by: bravebot_tui::sessions::a_resume_keeps_the_answer_about_confined_lines_for_its_own_directory_only`
`verified-by: bravebot_ui_bridge::remembered_trust::a_yes_from_a_window_that_showed_the_sentence_is_kept_saying_so`
`verified-by: bravebot_ui_bridge::remembered_trust::a_yes_from_a_client_that_did_not_show_the_sentence_is_kept_without_it`
`verified-by: bravebot_ui_bridge::opening_tests::a_kept_answer_settles_a_window_with_what_its_entry_says`
`verified-by: bravebot_ui_bridge::opening_tests::an_answer_allows_confined_lines_only_for_a_yes_to_a_question_that_said_so`
`verified-by: bravebot_tui::app::tests::trust_paths::a_record_from_before_maps_were_kept_is_asked_about`
`verified-by: bravebot_session::sessions::a_record_that_predates_the_map_has_none_rather_than_an_empty_one`
`verified-by: bravebot_session::sessions::a_distrusted_path_inside_a_trusted_tree_survives_the_record`
`verified-by: bravebot_session::sessions::two_recorded_spellings_of_one_path_resume_as_untrusted`
`verified-by: bravebot_session::sessions::a_recorded_rule_resumes_as_a_rule_about_the_name_it_is_stored_under`
`verified-by: bravebot_tui::sessions::sessions_are_written_read_back_and_kept_per_directory`

<a id="TRUST-7"></a>
### TRUST-7: the startup question covers the whole workspace, and declining trusts nothing

At startup the user is asked whether they trust the working directory. Yes writes a rule covering
the tree and, where the answer may be kept ([TRUST-23](#TRUST-23)), keeps it for later sessions.
The question also says that a command the sandbox confines then runs in the directory without asking
([RUN-5](tools/run.md#RUN-5)), unless a word in the command's own argument list names a file the map
holds untrusted and the audited table does not prove the command read-only, and a yes to it records that beside the rule, for the directory it was given in. The
session record keeps it beside the rules (TRUST-6) and a resume in that directory brings it back, from
the same file and on the same footing as the rules: a resume in a directory the checkout has moved to, or
under another spelling, gets none and asks. A map made any other way (a kept answer written before the question
said so, a resumed session whose record has none, `--trust-workspace`, a bridge client's yes whose reply did
not say it showed the sentence) does not record it. The desktop window shows the sentence, which the bridge hands
it in the words the terminal draws, and its yes says so with `confinedLines`. Declining writes nothing, so every write is shown, and keeps nothing, so the next session asks
again. Leaving at the question starts no session. There is no third key: `r` answers nothing. Where
the yes may not be kept the question says so, and yes trusts this session only. A key is held to
the rule the others are, so a `y` or `n` arriving with other bytes answers nothing. The desktop
interface offers the same two answers as two buttons, on the same terms.

A session running in the mode that asks about nothing is the one exception: the question is not put,
and the map is the one a yes would have written. That mode approves vouching for every quarantined
file the planner reads, so the tree becomes trusted a file at a time whether or not the question is
asked, and a modal box is the most conspicuous thing there is to put to somebody who asked to be
asked about nothing. [permission-modes.md](permission-modes.md) is what selects that mode, and no
other mode may answer this question.

**Why the exception goes no further.** A resumed session takes the map from its own record even
there, since the question is not being put in that case either and the answer its user gave is the
more specific record. And the mode answers before a kept answer is read, so a session bypassing
every permission says the flag answered, which is what is in force, and never writes one
([permission-modes.md](permission-modes.md#MODE-4)).

`verified-by: bravebot_tui::trust_prompt::trusting_covers_the_whole_workspace`
`verified-by: bravebot_tui::trust_prompt::only_y_trusts_and_enter_answers_nothing`
`verified-by: bravebot_tui::trust_prompt::declining_trusts_nothing`
`verified-by: bravebot_tui::trust_prompt::leaving_starts_no_session`
`verified-by: bravebot_tui::trust_prompt::ctrl_c_leaves_on_the_second_press`
`verified-by: bravebot_tui::trust_prompt::one_interrupt_another_program_wrote_closes_nothing`
`verified-by: bravebot_core::policy::a_held_copy_of_an_untrusted_file_asks_and_the_copy_of_a_trusted_one_does_not`
`verified-by: bravebot_tui::trust_prompt::two_interrupts_that_arrived_together_close_nothing`
`verified-by: bravebot_tui::trust_prompt::bypassing_trusts_the_workspace_instead_of_asking`
`verified-by: bravebot_tui::trust_prompt::every_other_mode_leaves_the_question_to_the_person`
`verified-by: bravebot_tui::app::tests::trust_paths::a_resume_keeps_its_own_map_even_where_the_mode_would_answer`
`verified-by: bravebot_tui::app::tests::permissions::bypass_answers_before_a_remembered_answer_is_read`
`verified-by: bravebot_tui::trust_prompt::r_answers_nothing`
`verified-by: bravebot_tui::trust_prompt::the_prompt_that_cannot_keep_a_yes_says_so`
`verified-by: bravebot_tui::trust_prompt::a_question_that_cannot_keep_a_yes_takes_y_at_every_scroll`
`verified-by: bravebot_ui_bridge::remembered_trust::a_no_is_not_kept_and_the_next_session_asks`
`verified-by: bravebot_ui_bridge::remembered_trust::a_yes_where_keeping_is_not_offered_trusts_this_session_and_writes_nothing`

## The ways a rule is written

Each grants exactly one thing and grants it because a person made a gesture, never because
anything inspected content. TRUST-7 is the first. Three more write a rule the same way and have
specs of their own: naming a file is [naming-files.md](naming-files.md), dropping one on the
window is [dropping.md](dropping.md), and accepting a directory a settings file asked for is
[permissions.md](permissions.md). A file naming that directory writes nothing by itself.

<a id="TRUST-8"></a>
### TRUST-8: a quarantined read offers the same rule, at the moment it bites

When a turn reads a file nobody has vouched for, the user is shown the path and the first lines of
it and asked whether to trust it. A session started with quarantine off makes no such offer, since
its reads are not quarantined ([QUARANTINE-3](quarantine-off.md#QUARANTINE-3)). Where the file is longer than what is shown, every front end says
after the preview that it is the beginning of the file and not all of it, and that row decides
nothing: a yes writes the rule whatever it said. Yes writes exactly the rule `@` would have written. Asked once
per path per turn, and only where the read is quarantined. Declining leaves the file as it was and
the turn carries on with a reference.

What the file holds decides nothing about whether the question is put. A file with nothing to show,
because it is empty or does not read as text, is asked about like any other, and the prompt says so
where the preview would be.

What does decide it is the path, and the question is put only where the path names a file. Never a
picture, because what a yes grants is that a file's text may be read, and a picture has no text to
read. Whether a picture reaches the planner is decided by the label the map gives its path
([READ-5](tools/read-file.md#READ-5)): a picture under a vouched directory is attached, and one
under any other path stays held, where only an endorsement of that one slot
([VET-4](tools/vet-content.md#VET-4)) lets it through. Neither is a yes here, and neither writes
anything in the map. Never a
directory or a path that names nothing either: a yes writes a rule covering everything beneath the
name it was given, so a prompt titled with one file would hand over the trust half of what
[`/add-dir`](#TRUST-9) grants, every file beneath the name at once, over a string the planner chose
rather than one a person typed. Reach it would not grant, which is the only part of that gesture
this could not have imitated.

Those two tests are made on a name the planner typed. A read through a `path_ref` is offered for a
vouch whatever the name behind the reference is, because that name came out of a directory nobody
vouched for: an offer chosen by its extension, or by what the file system says of it, would be put
for one reference and not for another, and under a mode that answers the offer the planner would be
handed text for one and told there is none for the other. The reference came from a listing, which
gives references to files only, and the person is shown the path before they answer.

A confined check reads the file before the question is drawn, and the word it gave is on the screen
with the preview. It reads **the whole file** and not the preview, because a yes grants the whole
file. That is [CHECK-10](vetting.md#CHECK-10), and it decides nothing here: a yes writes the rule
whatever the word was, and a no writes nothing whatever the word was.

```
╭ let the model read this file? ────────────────────────────╮
│Trust game.js                                              │
│                                                           │
│  the check found no attempt to give instructions in this  │
│                                                           │
│  the model cannot read this file, so it is working blind  │
│  on it. Vouching lets it read this file for the rest of   │
│  this session, here and in every later read.              │
│                                                           │
│┃ const SPEED = 100;                                       │
│                                                           │
│  y trust it    n leave it quarantined    ctrl-c stop      │
╰───────────────────────────────────────────────────────────╯
```

**Why.** This is the map's own decision offered where it matters, not a second route to trusting
content, so a yes stays consistent for every later read. It exists because of a session that did
not have it: asked to fix a bug in a game it could not read, the model pointed an isolated
processor at the file, wrote the answer back unseen, and finished by saying it could not confirm
any of what it had done. One prompt would have let it read the file.

**Why a check on it.** A session read a file holding an injection attempt, was offered this
question with nothing on the screen but the first lines, and the person had to answer it blind.
They said no, the planner reached for the same file through `run` instead, and *that* path ran a
check and caught the attempt. The prompt that grants the most was the one saying the least.

`verified-by: bravebot_agent::turn::a_quarantined_read_offers_the_user_the_chance_to_vouch`
`verified-by: bravebot_agent::turn::a_vouch_offer_carries_what_a_check_said_about_the_whole_file`
`verified-by: bravebot_tui::confirm::vet::the_vouch_prompt_says_what_a_check_found`
`verified-by: bravebot_agent::turn::a_quarantined_file_with_nothing_in_it_is_still_offered_for_vouching`
`verified-by: bravebot_agent::turn::a_picture_is_not_offered_for_vouching`
`verified-by: bravebot_agent::turn::a_path_that_names_no_file_is_not_offered_for_vouching`
`verified-by: bravebot_agent::turn::declining_to_vouch_leaves_the_file_quarantined`
`verified-by: bravebot_agent::turn::a_vouch_for_a_file_named_with_whitespace_leaves_its_siblings_asking`
`verified-by: bravebot_agent::turn::a_vouch_for_a_file_with_an_awkward_name_is_a_rule_about_that_file_alone`
`verified-by: bravebot_agent::turn::a_trusted_file_is_not_offered_for_vouching`
`verified-by: bravebot_agent::turn::a_reference_is_offered_for_vouching_whatever_the_name_behind_it_is`
`verified-by: bravebot_agent::turn::output_of_on_a_reference_nobody_vouched_for_is_answered_whatever_the_name_is`
`verified-by: bravebot_agent::turn::the_same_file_is_offered_once_per_turn`
`verified-by: bravebot_tui::confirm::vet::a_preview_with_nothing_in_it_says_so`
`verified-by: bravebot_approval::lib::the_vouch_lines_say_the_file_continues_below_a_preview_that_is_its_head`
`verified-by: bravebot_cli::plain::the_plain_vouch_question_says_the_file_continues_only_when_the_preview_is_cut`
`verified-by: bravebot_ui_bridge::acp::the_editors_vouch_text_says_the_file_continues_only_when_the_preview_is_cut`

<a id="TRUST-9"></a>
### TRUST-9: `/add-dir` makes a directory both reachable and trusted, for the session

`/add-dir ~/notes` records a rule under that directory's own path (TRUST-2) that does two things
together: the directory becomes reachable, since an absolute path is otherwise refused whatever the
map says, and it is recorded as trusted. It lasts the session, `--resume` carries both halves, and `/clear` closes it.
A directory already inside the project is refused. A directory a resume cannot open again, because
it has moved or gone, or because its name does not lead to the directory the session added, is
said so rather than passed over.

The path is absolute, begins with `~` for the home directory, or is relative to the working
directory, which is the primary root and is the directory `/cd` moves. A `~` is read first, so
`~/notes` is the home directory's `notes`, and where no home directory is known it is a name under
the working directory, as `/cd` and a settings file read it. A relative path is resolved against the
working directory before anything is opened, through the implementation `--add-dir`
([CLI-11](cli.md#CLI-11)) resolves one with, apart from `~`, which `--add-dir` leaves to the shell.
Its leading `.` and `..` are taken out against the
working directory's own path, which is canonical and so holds no link for a `..` to step over, and
its remaining components are appended in order, so `/add-dir ../notes` opens the directory beside
the project and `/add-dir ../` the directory that holds it. A `..` after a name is left in place for
the file system, which takes it from the target if the name is a link ([TRUST-10](#TRUST-10)). A
relative path is refused where the working directory's name is not text, since no text names that
directory, and `/add-dir close` refuses it the same way.

The directory opened, the rule recorded and the note that names it are the directory the path
resolves to. A relative name that goes through a link inside the working directory opens and trusts
what the link points to, as the absolute spelling of the link does, and the note names the target.
A refusal begins with the name as it was typed and then quotes the absolute spelling the command
made of it, with `~` expanded and a leading `.` and `..` taken out, which is not a canonical path.
The refusal for a working directory that is not text quotes the name as typed, and the refusal for
no path quotes none. Every refusal in this clause applies to the resolved path as it applies to an
absolute one, including a directory that is missing, a file, a directory inside the project, a
credential location and `permissions.readsStayInWorkspace`. The workspace still refuses a name that
is not absolute, so the command resolves the path before it asks the workspace to open it.

`/add-dir close ~/notes` closes that one directory and takes both halves back together: a file that
only it reached is refused again, and the trusted rule at its own path is removed, under every
spelling the volume reads as that path and every canonically equivalent one (TRUST-2). Where a
broader rule would then trust the directory, an undecided boundary takes the rule's place, since
the rule removed may have been written over a distrust. A distrusted or undecided rule there stays,
and so does every rule beneath it, so closing never raises what a path answers as. Another
directory stays open, a directory opened beneath it included, and a name that is not open is
refused. The name is matched as it is spelled and then as
it resolves now, through what still exists of it, so a link put there since cannot redirect the
close and a directory that has gone closes under any name that reached it. The session record is
written again at once wherever one is on disk, so a resume does not reopen it. The name takes the
same spellings as `/add-dir` does, a relative one against the working directory, so a directory
opened under one spelling closes under another. A relative name with no `..` after a name is made
the absolute spelling the directory was opened under before the name is matched, so a link put where
the directory was cannot redirect its close any more than that of an absolute name.

A directory that *holds* the project is not refused, and the rule it records covers the project's
files as it covers everything else in that tree. Vouching for a directory is a standing statement
about the place (TRUST-2) and the project is in it, so there is nothing to except. The project's own
rules are the more specific ones and still decide wherever they exist, which is what keeps a no
given inside the project from being undone by a yes given above it.

In bypass mode a `request_path` that is granted opens its directory in the same way, with the same
refusals and the same two halves ([PATHREQ-7](tools/request-path.md#PATHREQ-7)), and `/add-dir close`
takes it back as it takes back one a person typed.

Opening such a directory ends checkouts ([CHECKOUT-7](checkouts.md#CHECKOUT-7)), so `/add-dir` and
`--add-dir` both say so when it opens, naming `/add-dir close` as the way back, rather than leaving a
person to find out from a spawn refused after the turn is spent.

A directory that is another path to a tree the workspace already holds is refused, whichever door
opens it: `/add-dir`, `--add-dir`, a settings reference directory, a `request_path` grant and a
resume that reopens the directories a session recorded. A directory is another path to an open tree
when it is the same directory, by device and inode, as the working directory or an added directory
under a different name, or when it holds one or is held by one of them under a different name.
Otherwise a file under it would have two names, one trusted and one not, which TRUST-2 and TRUST-4
exist to prevent. A directory that holds the project under the project's own spelling is not
refused. The refusal is made once, where the workspace resolves a directory to open, and its reason
is "is another path to a directory that is already open, so its files would have two names". The
check is made again under the lock on the added directories, so two opens of two paths to one tree
that run at once cannot both pass. A directory that exists whose identity, or an open directory's,
cannot be read is refused too, with a reason that says it cannot be checked, since nothing then
shows it is not another path; an open directory that has since been removed is not a tree and
refuses nothing. Moving
the working directory with `/cd` closes an added directory that the new one is another path to. A
resume that cannot reopen a directory says so and reopens the rest. This is on Unix only; on Windows
the directory's identity is not read and a pair is a Known cost.

The session record keeps the device and inode of each added directory beside its name, and a resume
reopens a directory only where its name still leads to that identity ([SANDBOX-18](sandboxing.md#SANDBOX-18)).
The name is resolved once, and the resolved path is the one compared with the record and the one
opened. A name that leads to another directory is reported as one that cannot be reopened and
is not opened. A record that holds no identity for a name restores no directory on Unix and is
reported the same way. Where no identity is read, as on Windows, nothing is stored and the compare
has nothing to hold: an added directory comes back by its path as a directory and not a link,
keeps the rules recorded beneath it, and this is a known cost there. A directory that is not
reopened keeps no rule from the record: the rules recorded beneath its name are not restored,
except a rule that distrusts a path and the rules of a project root that is itself at or beneath
the name. A rule written for the directory the session added does not vouch for whatever the name
leads to at the resume, and a later
`/add-dir` of that name is asked about as any new directory is. The desktop holds the identity of
each folder from when it was opened, added or restored, and its save writes that held identity, not
the one the name leads to at the save.

**Why.** Either half alone is no use, one leaving a rule about files nothing can open and the other
leaving a directory that prompts on every edit. It closes with the session for the reason every
other answer here does (TRUST-6): leaving a tree reachable once nothing vouches for it would
outlive the answer that allowed it. Closing one takes both halves for the same reason, and without it
`/clear` was the only way to close a directory, which discards the conversation too.

`verified-by: bravebot_agent::workspace::an_absolute_directory_name_is_not_joined_onto_a_root`
`verified-by: bravebot_agent::workspace::a_relative_directory_name_is_cleaned_of_its_leading_dots_and_of_nothing_after_a_name`
`verified-by: bravebot_agent::workspace::a_relative_directory_name_is_refused_against_a_root_whose_name_is_not_text`
`verified-by: bravebot_agent::workspace::a_file_in_an_added_directory_is_readable_by_its_absolute_path`
`verified-by: bravebot_agent::workspace::closing_added_directories_makes_them_unreachable_again`
`verified-by: bravebot_agent::workspace::closing_one_added_directory_refuses_what_only_it_reached`
`verified-by: bravebot_agent::workspace::closing_a_directory_leaves_one_opened_beneath_it_and_refuses_one_never_opened`
`verified-by: bravebot_agent::workspace::a_directory_deleted_since_it_was_opened_still_closes`
`verified-by: bravebot_agent::workspace::a_deleted_directory_closes_under_a_name_through_a_linked_ancestor`
`verified-by: bravebot_agent::workspace::a_link_put_where_an_opened_directory_was_closes_that_directory`
`verified-by: bravebot_agent::workspace::a_second_path_to_an_open_tree_is_refused_at_every_door`
`verified-by: bravebot_agent::workspace::a_directory_whose_identity_cannot_be_read_is_refused_and_a_removed_one_is_not`
`verified-by: bravebot_agent::workspace::a_second_path_that_passed_the_first_check_is_refused_under_the_lock`
`verified-by: bravebot_agent::workspace::another_spelling_of_an_ancestor_of_the_root_is_refused_and_the_plain_ancestor_is_not`
`verified-by: bravebot_agent::workspace::moving_the_root_onto_a_second_path_of_an_added_directory_closes_it`
`verified-by: bravebot_agent::tools::tests::the_tool_table::a_request_path_grant_to_another_path_to_the_working_directory_is_refused`
`verified-by: bravebot_tui::app::tests::trust_paths::add_dir_refuses_another_path_to_the_working_directory`
`verified-by: bravebot_tui::sessions::a_second_path_to_a_tree_is_reported_on_resume_and_not_reopened`
`verified-by: bravebot_tui::sessions::a_directory_relinked_since_is_reported_on_resume_and_not_reopened`
`verified-by: bravebot_tui::sessions::a_record_with_no_identity_for_a_directory_does_not_reopen_it`
`verified-by: bravebot_tui::sessions::a_rule_for_a_directory_that_was_not_reopened_is_not_restored`
`verified-by: bravebot_core::trust::withdrawing_trust_keeps_every_rule_that_lowers_a_path`
`verified-by: bravebot_core::trust::withdrawing_trust_beneath_a_trusted_rule_leaves_the_path_undecided`
`verified-by: bravebot_core::trust::withdrawing_trust_reaches_every_spelling_a_folding_volume_reads_as_one`
`verified-by: bravebot_core::trust::withdrawing_trust_reaches_every_canonically_equivalent_spelling`
`verified-by: bravebot_tui::app::tests::trust_paths::add_dir_close_withdraws_the_reach_and_the_rule_together`
`verified-by: bravebot_tui::app::tests::trust_paths::add_dir_opens_a_relative_name_as_it_opens_the_absolute_one`
`verified-by: bravebot_tui::app::tests::trust_paths::add_dir_records_trust_under_the_directory_a_relative_name_resolves_to`
`verified-by: bravebot_tui::app::tests::trust_paths::add_dir_of_the_parent_opens_and_trusts_the_directory_holding_the_project`
`verified-by: bravebot_tui::app::tests::trust_paths::a_relative_name_means_the_working_directory_after_a_cd`
`verified-by: bravebot_tui::app::tests::trust_paths::add_dir_refuses_a_relative_name_as_it_refuses_the_absolute_one`
`verified-by: bravebot_tui::app::tests::trust_paths::add_dir_refuses_a_relative_name_that_reaches_a_credential_location`
`verified-by: bravebot_tui::app::tests::trust_paths::add_dir_close_takes_a_relative_name_as_it_takes_the_absolute_one`
`verified-by: bravebot_tui::app::tests::trust_paths::add_dir_close_by_a_relative_name_is_not_redirected_by_a_link_put_where_the_directory_was`
`verified-by: bravebot_tui::app::tests::trust_paths::a_climbing_relative_name_opens_and_closes_the_directory_it_names`
`verified-by: bravebot_tui::app::tests::trust_paths::a_relative_name_is_cleaned_of_its_leading_dots_and_of_nothing_after_a_name`
`verified-by: bravebot_tui::app::tests::trust_paths::a_relative_name_is_refused_against_a_working_directory_whose_name_is_not_text`
`verified-by: bravebot_tui::app::tests::trust_paths::add_dir_reads_a_leading_tilde_as_the_home_before_a_name_under_the_project`
`verified-by: bravebot_tui::app::tests::trust_paths::add_dir_refuses_a_relative_name_where_reads_stay_in_the_workspace`
`verified-by: bravebot_agent::workspace::opening_and_moving_to_a_directory_refuse_a_bad_name_the_same_way`
`verified-by: bravebot_agent::turn::under_bypass_a_granted_path_is_open_to_the_file_tools`
`verified-by: bravebot_tui::app::tests::remainder::add_dir_of_a_directory_holding_the_project_says_it_ends_checkouts`
`verified-by: bravebot_cli::main::a_directory_holding_the_working_directory_is_said_to_end_checkouts`
`verified-by: bravebot_agent::workspace::a_new_file_can_be_created_in_an_added_directory`
`verified-by: bravebot_agent::turn::a_turn_can_read_a_file_in_an_added_directory`
`verified-by: bravebot_tui::sessions::a_resumed_session_can_still_open_the_directory_it_added`
`verified-by: bravebot_tui::sessions::a_directory_that_has_gone_since_is_reported_on_resume`

## Boundaries

<a id="TRUST-10"></a>
### TRUST-10: no rule extends reach; reading, writing and listing stay confined

Reading, writing, editing, listing and searching are confined to the working directory and to
whatever has been opened beside it, the directory the session was given among them (TRUST-16). An
absolute path outside those is refused, in an added directory exactly as in the project, and a
symlink leaving one is refused. A path with `..` in it is resolved only where it lands in a
directory that is open, and then as the absolute path it lands on, with the `..` taken out of the
text; any other `..` is refused. A relative path means the project, so no file has two spellings
except by `..` into an opened directory and `~`. A path whose first segment
is exactly `~` is read as the person's home directory, the one a command line's `~` stands for
([CMDLINE-4](tools/command-line.md#CMDLINE-4)), and is expanded before any check, so it is then an
absolute path like any other, reachable only inside an opened directory, and the trust key and the
trail see the expanded spelling. A `..` into an opened directory is treated the same way: it
becomes the absolute path it lands on before anything else asks about it, so the trail, the trust
key and the permission rules see only that spelling ([PERM-7](permissions.md#PERM-7)), and a
failure or a result that names the path names that one. The `..` is taken out of the text only
where nothing on the way is a link, since the file system follows a link and its `..` is the
parent of the target; a climb through a link is refused. A climb that lands on a name that is not
UTF-8 is refused as well, since the trust key, the rules and the result carry the absolute spelling
as text, and a lossy rendering of it names a different file. `~notes/x` is a relative path. Where there is no home the `~` is
refused and named, never read as a directory called `~`. A missing relative path says what it was
joined to. Naming a directory includes nothing, since a directory is somewhere to type through rather than a file to read.
[CHECKOUT-7](checkouts.md#CHECKOUT-7) gives a delegate a checkout of its
own as its working directory, from which the session's working directory is not reachable.

A path outside those is also reachable, with no directory opened and nothing recorded, while the
permission mode that answers every question is in force, outside the refusals a granted request has
([PATHREQ-7](tools/request-path.md#PATHREQ-7)). That reach is not an opened directory: no rule is
written for it, `/add-dir` does not list it, and it ends when the mode changes.

Confinement is decided by where an operation lands and not by how its path is spelled, so it holds
for a file that does not exist yet: a write creates what it names, and a symlink out of the tree is
refused whether or not there is anything at the other end of it.

`write_file`, `edit_file`, `download_url` and the pictures `image_generate` writes put the bytes
first in a new file in the directory of the name the destination resolves to, and then rename that
file over the destination ([WRITE-10](tools/write-file.md#WRITE-10)). That
directory is one the checks above already confined, so the new file is made nowhere the write could
not already reach, and a link leaving the workspace and the opened directories is refused before
any new file is made. The new file is made only where nothing is at its name, so a link planted
there is not followed, and a link put at the destination after it was resolved is replaced by the
rename and not followed. A write that fails leaves a file at the destination as it was and removes
the new file. A write in place, which a staged write becomes where the walk for the file's other
names did not finish, is refused with nothing written where the file has more hard links than the
walk found names, which can be a name outside the working directory, and so is a put back of old
bytes onto such a file. A staged write after a walk that finished renames the new file over the
name whatever the link count, and a hard link outside the working directory keeps the old bytes.
On hosts other than Unix every file
already at the destination is written in place instead, in the same confined directory: the body
is put in a new file there first and copied into the destination once it is complete. On Unix
the name is then opened without following a link, as
[write-file.md](tools/write-file.md#WRITE-10) says.

`verified-by: bravebot_agent::workspace::a_link_put_at_a_name_written_in_place_fails_the_write_and_is_not_followed`
`verified-by: bravebot_agent::workspace::a_write_in_place_does_not_change_a_file_hard_linked_to_one_outside`
`verified-by: bravebot_agent::workspace::a_write_through_a_link_out_of_the_workspace_makes_no_stage_anywhere`
`verified-by: bravebot_agent::workspace::no_stage_exists_before_the_bytes_are_released`
`verified-by: bravebot_agent::workspace::a_write_through_a_link_stages_beside_the_target_and_keeps_the_link`
`verified-by: bravebot_agent::workspace::a_taken_stage_name_is_not_opened_and_another_is_tried_up_to_a_bound`
`verified-by: bravebot_agent::workspace::a_link_put_at_the_resolved_name_after_resolving_is_replaced_and_not_followed`
`verified-by: bravebot_agent::workspace::an_endorsed_write_that_fails_part_way_leaves_what_was_there`

Putting old bytes back with a rewind or `/hunks` is confined the same way, and a path that is a
protected name, lands on one or shares a file with one is put to the person as a write is
([PERM-9](permissions.md#PERM-9)). Reading the file to work out a hunk stays a read: it is confined
and is not asked about, and nothing is written until the person has answered.

`verified-by: bravebot_agent::workspace::a_rewind_onto_a_protected_name_is_put_to_the_person`

`write_file`, `download_url` and `apply_checkout` confine the destination before anyone is asked
about it. Each resolves it as soon as it is read, and one the working directory and the opened
directories do not reach is refused there, whether it was named or came out of a reference: before
the body is scanned or released into it, before the person is asked about the host or about the
file, and before a grant is issued. No answer to those questions makes the path reachable, so
asking would show a person a write that cannot land, and would tell the planner a no was the person
declining rather than that the path is out of reach and what the person can do. The refusal is worded
as the refusal of the same destination at the end of the write is, about the reference where the
path came from one, and is recorded in the trail as a path refused for leaving the workspace. The
write resolves the destination again after the answer, since a directory on the way can have become
a link while the person read the question. It compares what the destination lands on and the other
names of that file with what they were when the question was drawn, and refuses the write, naming
the destination as the person was shown it, when either differs. The answer covered the file
shown, so a file an ask rule or the protected list covers, or one no rule covers, is refused the
same way. It also asks the deny rules ([PERM-7](permissions.md#PERM-7)) about what the destination
resolves to then. A destination that did not exist when asked and a link that was there when asked
are written as shown.

`verified-by: bravebot_agent::turn::a_write_is_refused_when_a_link_put_in_place_while_the_question_was_open_leads_to_a_denied_file`
`verified-by: bravebot_agent::turn::a_write_is_refused_when_a_link_put_in_place_while_the_question_was_open_leads_to_a_file_an_ask_rule_covers`
`verified-by: bravebot_agent::turn::a_write_is_refused_when_a_link_put_in_place_while_the_question_was_open_leads_to_a_protected_file`
`verified-by: bravebot_agent::turn::a_write_is_refused_when_a_link_put_in_place_while_the_question_was_open_leads_to_an_allowed_file`
`verified-by: bravebot_agent::turn::a_write_lands_when_nothing_was_put_in_place_while_the_question_was_open`
`verified-by: bravebot_agent::turn::a_write_is_refused_when_a_hard_link_put_in_place_while_the_question_was_open_leads_to_another_file`
`verified-by: bravebot_agent::turn::a_picture_write_is_refused_when_a_link_put_in_place_while_the_question_was_open_leads_elsewhere`
`verified-by: bravebot_agent::turn::an_edit_is_refused_when_a_link_put_in_place_while_the_question_was_open_leads_elsewhere`
`verified-by: bravebot_agent::turn::a_download_is_refused_when_a_link_put_in_place_while_the_question_was_open_leads_elsewhere`
`verified-by: bravebot_agent::manifest::a_planned_write_is_refused_when_a_link_put_in_place_while_the_question_was_open_leads_elsewhere`

A `write` step of a manifest ([manifest.md](manifest.md)) confines its destination only when it
writes, after its question. Plan validation refuses a path that names a root, a home directory or a
`..`, so what reaches that question and cannot land is a path through a link out of the workspace.

An absolute path refused for landing outside the root and every opened directory is refused with
what the person can do about it: open the directory it is in with `/add-dir` or `--add-dir`, after
which the same path reaches the file. Where the path names a directory, that directory is the one to
open, and the refusal says so instead of naming the directory it is in. A name nothing is at yet is
offered through the directory it is in, as a file is. A call that reads the file is also told it can
be dropped on the window ([DROP-3](dropping.md#DROP-3)), which a call that writes, edits, lists or
searches is not, since a drop only ever reads. A read that names a directory is offered the
directory to open and no drop, since a directory cannot be dropped ([DROP-5](dropping.md#DROP-5)).
Naming the file with `@` is not offered, since a name cannot leave the workspace either
([NAME-5](naming-files.md#NAME-5)). The planner can do none of these itself, so a
refusal that names nothing it can pass on leaves it looking for another route to the file, such as
`run`. For a call that writes, the refusal names the one route that ends in a prompt: a `run` line
that redirects into the file, started with `unconfined: true`, which the person is asked to
approve with the file shown ([SANDBOX-29](sandboxing.md#SANDBOX-29)). It names it only where the
session would accept that request and the front end can ask about it. A path that climbs out with `..` into a directory that is not open is refused the same
way, and once that directory is opened the same path, as typed, reaches the file. Every other
refusal for leaving the workspace offers nothing, since opening a directory would not make that
path work: a climb off the top of the file system or onto a name that is not UTF-8, and an absolute
path that a link carries out. So does a path whose directory is, or lies inside, a
credential or persistence location, since `/add-dir` refuses to open one ([SANDBOX-18](sandboxing.md#SANDBOX-18))
and, for a write, `request_path` refuses to lend one ([PATHREQ-7](tools/request-path.md#PATHREQ-7)). A read of a
file there is offered the drop alone, a write is offered the unconfined line alone where the
session accepts one, and a name for the directory itself is offered no route to it, though the
refusal still names the credential or persistence reason rather than the bare one a path that
offers nothing elsewhere gets, so the planner can tell this refusal from one bypass would lift.
An absolute path that is written inside the working directory or an opened directory, with each `..`
taken out, and whose destination is in neither, or is in the working directory while it is written in an
opened directory, is one a link carried out. The file tools refuse it
with nothing offered, as they refuse a `run` line's redirection below, and the refusal is the same
whatever the link leads to: a file, a directory, a credential location, a directory holding the
working directory, or a name nothing is at yet. A link planted in a directory therefore does not
choose which sentence the planner reads. The directory a sentence would name is not the one the
path is written in, so opening it would not make the path work. A link in an opened directory that
leads into the working directory is refused the same way, and is not told it is inside the
workspace, since it is not written under the working directory. The choice reads the path as the
planner spelled it, the directories that are open and where the file system says the path leads,
and never a byte a file holds. A path
written outside every directory that is reached keeps the remedy its landing gives, as above.
Where `permissions.readsStayInWorkspace` keeps reads inside the workspace an added directory is not
reached, so a path written under one is written outside every directory that is reached and the
refusal names the setting whatever its link leads to, while a link written under the working
directory is still refused with nothing offered.
A `run` line's redirection refused for leaving the workspace is given the remedy a write of the
same path is given, chosen from where the destination lands, and once that directory is opened the
same line as typed writes the file. Where the path as the line wrote it, with each `..` taken out,
is inside the workspace or an opened directory, a link carried it out and it is offered nothing.
Where nobody can be asked in the run, a remedy that opens a directory is given as none
([CMDLINE-5](tools/command-line.md#CMDLINE-5)).
Every file tool's refusal for leaving the workspace is worded the same way where nobody can be asked
in the run ([CLI-1](cli.md#CLI-1)): a remedy that names `/add-dir`, `--add-dir` or a drop on the
window is given as the remedy that names none, since nobody is there to type or drop, and the
refusal says nobody can be asked in this run and that the planner should say in its reply which
path the work needs and what for. This holds for a read, a list, a search, a write, an edit and a
`run` directory alike. A remedy for a read that is a drop alone, and one for a credential location
that is a drop alone, are given as none. The warning that opening the directory ends checkouts is
not said, since nothing opens the directory. A credential location and
`permissions.readsStayInWorkspace` keep their meaning. The refusal names no `--add-dir`: nothing the
planner or a person can do inside the run opens the directory, and a start-up option is not
offered to a run that has already started. The choice reads the remedy and the session's setting
and never a byte a file or a program holds, and the trail records the remedy the planner was told.
A climb that lands inside the root stays refused even where a directory holding the root is open,
since the relative spelling reaches the file. It does not leave the workspace, and the refusal does
not say it does, whether the path is typed relative or from the top of the file system. It says the
path contains `..` and lands inside the workspace, and that it is named relative to the workspace
root without the `..`. Like the refusal of an absolute path that lands inside the root below, it
names no directory to open and no file to drop, a call that writes is not pointed at a `run` line
with no sandbox ([SANDBOX-29](sandboxing.md#SANDBOX-29)), and the sentence carries the name the
planner was told and not the path the call was made on.

An absolute path that lands inside the root and in no opened directory, and is not written in an
opened directory, is refused too, since a
relative path means the project. It does not leave the workspace, and the refusal does not say it
does. It says the path is inside the workspace and that a path there is named relative to the
workspace root, without the workspace's own directory in front or as `.` for the root itself. It
names no directory to open and no file to drop, because the relative spelling reaches the file, and
a call that writes is not pointed at a `run` line with no sandbox
([SANDBOX-29](sandboxing.md#SANDBOX-29)). The landing of a path written outside every opened
directory decides this, so a link to the root, a `.` segment and a doubled separator are told they
are inside, and a name under the root that a link carries out is told it leaves.

A name that starts with two separators, each `\` or `/`, is a network path on Windows (`\\host\share\x`,
`//host/share/x`, `\\?\UNC\host\share\x`, `\\.\pipe\x`, `\??\UNC\host\share\x`), and asking the file
system about it connects to the host it names. It is refused from its text, on every host, before
any question is put to the file system ([`is_network_path`](../../crates/filetype/src/network_path.rs)):
`resolve` refuses it as a path that leaves the workspace, before it expands a name or asks whether
one climbs. The step that takes each `..` out of a name takes none out of it, so `expanded`,
`climbed_to` and `paths_reached` leave it as written. `destination`, which every confinement and
every other name of a file is asked through, names no landing for it. The verbatim form of a drive
(`\\?\C:\work`) is a drive path and is not refused for that. A link whose target is one is
[TRUST-18](#TRUST-18).

`request_path` ([PATHREQ-7](tools/request-path.md#PATHREQ-7)) is not among these remedies. A
person's yes to it reaches programs and not these tools, and `/add-dir` is the grant that reaches
them, with the trust that comes with it ([TRUST-9](#TRUST-9)). In bypass mode, where nobody is there
to run `/add-dir`, the grant of a `request_path` opens the directory as `/add-dir` would, and the
refusal is not reached for it. Where the session grants a `request_path` unasked, the refusal says
so and names the call, and elsewhere it names `/add-dir` alone
([PATHREQ-7](tools/request-path.md#PATHREQ-7)).

Putting a file back is a write, and where it lands is decided when it is put back rather than when
it was written. That holds for a rewind and for a file a command line wrote being put back as it was.
Its trust is decided under every name the file has ([TRUST-4](#TRUST-4)), and it takes no writer
reservation.
A file of a directory opened beside the working directory has to land in one, and any other file in
the working directory, so a directory on the path that has since become a link elsewhere gets the
path refused and named, whether putting it back would write the file or remove it. Removing a file
takes away its name and not what the name points at, so a link since left at that name goes and the
file at its other end stays.

**Why.** A directory symlink is an ordinary entry in a repository, so confinement that tested only
existing paths would let a checkout choose where a write lands. A person approved a path and the
prompt showed that path, so the bytes go there. A path kept to put back later means whatever the
tree makes of it then, and a pull in between can turn a directory on it into a link out.

`verified-by: bravebot_agent::workspace::an_absolute_path_outside_every_added_directory_is_still_refused`
`verified-by: bravebot_agent::workspace::a_network_path_is_refused_by_resolve_from_its_text`
`verified-by: bravebot_agent::workspace::a_name_that_is_not_a_network_path_is_still_resolved`
`verified-by: bravebot_agent::workspace::where_a_network_path_lands_is_not_asked_of_the_file_system`
`verified-by: bravebot_agent::workspace::a_network_path_with_a_parent_is_not_climbed`
`verified-by: bravebot_agent::workspace::a_leading_tilde_reaches_a_file_in_an_opened_home`
`verified-by: bravebot_agent::workspace::a_leading_tilde_is_refused_when_the_home_is_not_opened`
`verified-by: bravebot_agent::workspace::a_tilde_destination_that_does_not_exist_yet_is_not_put_under_a_directory_named_tilde`
`verified-by: bravebot_agent::workspace::a_name_that_only_starts_with_a_tilde_stays_relative`
`verified-by: bravebot_agent::workspace::a_tilde_with_no_home_is_refused_and_not_read_as_a_directory`
`verified-by: bravebot_agent::workspace::a_leading_tilde_and_the_home_it_stands_for_give_the_same_trust_key`
`verified-by: bravebot_agent::workspace::a_path_is_spelled_out_from_the_home_only_by_a_whole_leading_tilde`
`verified-by: bravebot_agent::workspace::a_missing_relative_file_says_where_it_was_looked_for`
`verified-by: bravebot_agent::workspace::a_refusal_outside_the_workspace_says_what_the_person_can_do`
`verified-by: bravebot_agent::turn::a_refused_write_outside_the_workspace_names_the_unconfined_line_only_where_it_is_accepted`
`verified-by: bravebot_agent::workspace::a_refusal_that_opening_a_directory_would_not_cure_offers_nothing`
`verified-by: bravebot_agent::workspace::a_refusal_inside_a_credential_location_offers_no_directory_to_open`
`verified-by: bravebot_agent::workspace::a_refusal_inside_a_persistence_location_offers_no_directory_to_open`
`verified-by: bravebot_agent::tools::tests::confinement::a_credential_directory_named_exactly_is_given_the_credential_remedy_not_nothing`
`verified-by: bravebot_agent::workspace::an_absolute_path_inside_the_workspace_is_refused_by_saying_it_is_inside`
`verified-by: bravebot_agent::workspace::a_path_that_leaves_the_workspace_is_still_refused_as_leaving_it`
`verified-by: bravebot_agent::turn::a_read_naming_the_working_directory_in_full_is_told_to_name_it_relative`
`verified-by: bravebot_agent::turn::a_refused_write_inside_the_workspace_is_not_pointed_at_the_unconfined_line`
`verified-by: bravebot_agent::workspace::a_refused_write_outside_the_workspace_does_not_offer_a_drop`
`verified-by: bravebot_agent::turn::a_read_outside_the_workspace_tells_the_planner_what_the_person_can_do`
`verified-by: bravebot_agent::workspace::a_directory_the_planner_names_is_offered_as_itself`
`verified-by: bravebot_agent::workspace::a_file_or_a_new_name_is_still_offered_through_the_directory_it_is_in`
`verified-by: bravebot_agent::workspace::a_read_naming_a_directory_outside_the_workspace_is_not_told_to_drop_it`
`verified-by: bravebot_agent::turn::a_sibling_directory_named_to_a_listing_or_a_search_is_offered_as_itself`
`verified-by: bravebot_agent::workspace::a_path_climbing_to_a_sibling_directory_reaches_it_once_the_directory_is_open`
`verified-by: bravebot_agent::workspace::a_path_climbing_into_a_directory_that_is_not_open_is_refused`
`verified-by: bravebot_agent::workspace::a_climb_into_an_opened_directory_is_the_absolute_path_it_lands_on_everywhere`
`verified-by: bravebot_agent::turn::a_write_outside_every_opened_directory_is_refused_before_the_person_is_asked`
`verified-by: bravebot_agent::turn::a_quarantined_body_is_not_released_into_a_file_outside_the_workspace`
`verified-by: bravebot_agent::turn::a_reference_destination_a_link_carries_out_is_refused_before_the_person_is_asked`
`verified-by: bravebot_agent::turn::a_write_whose_directory_leaves_the_workspace_while_asked_is_refused_at_the_write`
`verified-by: bravebot_agent::turn::a_download_to_a_file_outside_the_workspace_is_refused_before_the_person_is_asked`
`verified-by: bravebot_agent::turn::a_checkout_file_whose_directory_leaves_the_working_directory_is_refused_before_the_person_is_asked`
`verified-by: bravebot_agent::turn::a_checkout_file_that_cannot_land_does_not_stop_the_files_after_it`
`verified-by: bravebot_agent::workspace::a_climb_is_reported_as_the_absolute_path_only_where_it_is_taken_out_and_admitted`
`verified-by: bravebot_agent::workspace::a_climb_through_a_link_or_back_into_the_working_directory_is_not_taken_out`
`verified-by: bravebot_agent::workspace::a_climb_back_into_the_working_directory_is_told_to_drop_the_climb`
`verified-by: bravebot_agent::turn::a_climb_back_into_the_working_directory_is_told_to_drop_the_climb`
`verified-by: bravebot_agent::workspace::a_climb_onto_a_name_that_is_not_text_is_not_taken_as_its_lookalike`
`verified-by: bravebot_agent::turn::a_read_climbing_into_an_opened_sibling_directory_reads_it_and_names_the_absolute_path`
`verified-by: bravebot_agent::turn::a_search_climbing_into_an_opened_sibling_directory_searches_it_and_names_the_absolute_path`
`verified-by: bravebot_agent::turn::a_deny_rule_on_the_absolute_path_covers_the_spelling_that_climbs_to_it`
`verified-by: bravebot_agent::workspace::a_path_climbing_out_under_reads_stay_in_workspace_is_not_told_to_open_a_directory`
`verified-by: bravebot_agent::workspace::a_path_climbing_after_a_link_is_not_told_to_use_the_absolute_spelling`
`verified-by: bravebot_agent::turn::a_read_climbing_to_a_sibling_directory_tells_the_planner_to_ask_for_the_directory`
`verified-by: bravebot_agent::workspace::a_parent_component_cannot_climb_out_of_an_added_directory`
`verified-by: bravebot_agent::workspace::a_symlink_out_of_an_added_directory_is_refused`
`verified-by: bravebot_agent::workspace::a_link_out_of_an_added_directory_is_refused_with_nothing_offered_whatever_it_leads_to`
`verified-by: bravebot_agent::workspace::a_file_typed_outside_every_directory_is_offered_what_a_link_to_it_is_not`
`verified-by: bravebot_agent::workspace::a_link_from_an_added_directory_into_the_root_is_refused_as_every_other_link_is`
`verified-by: bravebot_agent::workspace::a_link_in_the_root_is_refused_with_nothing_and_a_file_typed_outside_keeps_its_remedy`
`verified-by: bravebot_agent::workspace::a_link_in_an_added_directory_names_the_key_where_reads_stay_in_the_workspace`
`verified-by: bravebot_agent::turn::a_link_in_a_distrusted_subdirectory_of_an_added_directory_is_refused_with_nothing_offered`
`verified-by: bravebot_agent::tools::tests::confinement::a_link_out_of_an_added_directory_is_told_the_same_whatever_it_leads_to`
`verified-by: bravebot_agent::workspace::creating_a_file_through_a_symlinked_directory_out_of_the_workspace_is_refused`
`verified-by: bravebot_agent::workspace::creating_a_file_through_a_symlinked_directory_in_an_added_directory_is_refused`
`verified-by: bravebot_agent::workspace::writing_to_a_dangling_symlink_out_of_the_workspace_is_refused`
`verified-by: bravebot_agent::workspace::overwriting_a_file_through_a_symlink_out_of_the_workspace_is_refused`
`verified-by: bravebot_agent::workspace::creating_a_file_through_a_symlink_inside_the_workspace_returns_where_it_landed`
`verified-by: bravebot_agent::workspace::writing_to_a_dangling_symlink_inside_the_workspace_lands_at_its_target`
`verified-by: bravebot_agent::workspace::a_destination_reached_through_a_dangling_symlink_out_of_the_workspace_is_refused`
`verified-by: bravebot_agent::workspace::a_rewind_does_not_write_through_a_directory_since_linked_out_of_the_workspace`
`verified-by: bravebot_agent::workspace::a_rewind_does_not_delete_through_a_directory_since_linked_out_of_the_workspace`
`verified-by: bravebot_agent::workspace::a_rewind_does_not_write_through_a_file_since_replaced_by_a_link_out_of_the_workspace`
`verified-by: bravebot_agent::workspace::a_rewind_with_one_path_linked_out_still_puts_the_others_back`
`verified-by: bravebot_agent::workspace::a_rewind_does_not_put_a_project_file_back_through_a_link_into_an_opened_directory`
`verified-by: bravebot_agent::workspace::a_rewind_removes_a_created_file_since_replaced_by_a_link_without_following_it`
`verified-by: bravebot_tui::undo_tests::undo_refuses_the_paths_a_directory_since_linked_out_of_the_workspace_would_carry_outside`
`verified-by: bravebot_agent::turn::a_refused_line_is_not_put_back_through_a_directory_it_linked_out_of_the_workspace`
`verified-by: bravebot_agent::workspace::a_redirection_outside_is_offered_the_directory_the_file_tools_offer`
`verified-by: bravebot_agent::workspace::a_redirection_into_a_directory_holding_the_root_says_it_ends_checkouts`
`verified-by: bravebot_agent::workspace::a_redirection_into_a_credential_location_is_offered_no_directory`
`verified-by: bravebot_agent::workspace::a_redirection_a_link_carries_out_or_into_the_stores_is_offered_nothing`
`verified-by: bravebot_agent::workspace::a_redirection_climbing_above_the_top_of_the_file_system_is_offered_nothing`
`verified-by: bravebot_agent::workspace::a_redirection_onto_a_name_that_is_not_utf8_is_offered_nothing`
`verified-by: bravebot_agent::workspace::a_refused_redirection_is_let_through_once_the_directory_it_names_is_opened`
`verified-by: bravebot_agent::workspace::a_redirection_outside_where_reads_stay_inside_is_offered_no_directory`
`verified-by: bravebot_agent::turn::a_redirection_an_earlier_part_of_its_line_linked_out_of_the_workspace_is_refused_when_opened`
`verified-by: bravebot_agent::tools::tests::confinement::a_redirection_outside_with_nobody_to_ask_names_no_route_and_asks_for_the_path`
`verified-by: bravebot_agent::turn::a_read_outside_the_workspace_nobody_can_be_asked_in_names_no_persons_route`
`verified-by: bravebot_agent::turn::an_unattended_turn_refused_outside_by_read_file_and_by_run_is_given_one_answer`
`verified-by: bravebot_agent::tools::tests::confinement::file_tools_with_nobody_to_ask_name_no_route_and_record_none`

A read of a file in the workspace opens the path the resolve answered with no link at any
component, on Unix. That covers `read_file`'s page, the survey made of a quarantined file and the
current contents shown to a reviewer before a write. Each directory on the way is opened from the
one above it, and the file is opened without following a link and without waiting for a writer,
and its type and change token are read from the opened file. A directory on the way, or the file,
replaced by a link after the resolve and the checks made on what it answered is refused, and
nothing beneath the link is read. Elsewhere the file is opened by path, and such a link is followed
(Known costs).

`verified-by: bravebot_agent::workspace::a_read_does_not_follow_a_directory_swapped_for_a_link_after_the_resolve`
`verified-by: bravebot_agent::workspace::a_survey_and_a_peek_do_not_follow_a_directory_swapped_for_a_link_after_the_resolve`
`verified-by: bravebot_agent::workspace::a_labelled_read_does_not_follow_a_directory_swapped_for_a_link_after_the_resolve`
`verified-by: bravebot_agent::workspace::a_reference_image_does_not_follow_a_directory_swapped_for_a_link_after_the_resolve`

A rewind and a `/hunks` put back write, remove and read again where the confinement found the path
lands, on Unix. The directory holding the file is opened from `/` with no link at any component,
and the file is written, removed or read from that descriptor without following a link in its
last place. A directory on the way replaced by a link after the confinement is refused, and
nothing beneath the link is written, removed or read. Elsewhere the file is written, removed and
read by path, and such a link is followed (Known costs).

`verified-by: bravebot_agent::workspace::a_put_back_does_not_write_or_remove_through_a_directory_swapped_for_a_link`
`verified-by: bravebot_agent::workspace::a_read_back_does_not_follow_a_directory_swapped_for_a_link_after_the_confinement`

A `write_file` write and a streamed write land where the resolve answered, on Unix. The directory
holding the file is opened from `/` with no link at any component, and the file is written from
that descriptor without following a link at its name. A streamed write is staged, given its mode
and renamed into place in that same directory. An attachment and each file `repo_map` reads are
opened as a read is, and their length is the opened file's. Each file a search reads is opened as
a read is. A directory on the way replaced by a link after the resolve, or after the walk of
`repo_map` or a search, is refused, and nothing beneath the link is written or read. Elsewhere
these go by path, and such a link is followed (Known costs).

`verified-by: bravebot_agent::workspace::a_write_does_not_follow_a_directory_swapped_for_a_link_after_the_resolve`
`verified-by: bravebot_agent::workspace::a_streamed_write_does_not_follow_a_directory_swapped_for_a_link_after_the_resolve`
`verified-by: bravebot_agent::workspace::an_attachment_does_not_follow_a_directory_swapped_for_a_link_after_the_resolve`
`verified-by: bravebot_agent::workspace::a_repo_map_does_not_follow_a_directory_swapped_for_a_link_after_the_walk`
`verified-by: bravebot_agent::workspace::a_search_does_not_follow_a_directory_swapped_for_a_link_after_the_walk`

<a id="TRUST-11"></a>
### TRUST-11: the map does not govern `~/.bravebot`

The user's own directory is read as trusted by provenance rather than by any rule here. A
project's own files are **not** covered by that and are read through this spec, whatever their
names. What is kept in that directory and how it is found is
[instructions.md](instructions.md); what it is trusted for is [skills.md](skills.md). That includes
`~/.bravebot/plugins`: an installed plugin's skills and definitions are read from provenance as the
user's own are ([PLUGIN-5](plugins.md#PLUGIN-5)), and the map has no rule for any path there.
[CHECKOUT-6](checkouts.md#CHECKOUT-6) puts the checkouts delegates are given under that directory. They hold a project's files, so they are read through this spec
([CHECKOUT-8](checkouts.md#CHECKOUT-8)).

**Why.** The map is keyed by workspace-relative paths and has nothing to say about a path outside
the workspace. Asking it about one would be laundering.

`verified-by: bravebot_agent::skills::a_skill_the_trust_map_distrusts_stops_being_offered`

<a id="TRUST-12"></a>
### TRUST-12: `/status` lists the rules in force

Every rule the session holds is readable back, so what a line vouched for does not have to be
remembered. So is a kept answer about the working directory ([TRUST-24](#TRUST-24)), there and in
the permissions a desktop session lists. A rule is listed under its name spelled as a prompt spells
one ([PROMPT-1](prompting.md#PROMPT-1)), so a rule about a name made of whitespace, or ending in
it, is not a row that reads as nothing or as another name. The project root is the empty name and
is listed as `.` in the terminal and as the project root in the window.

`verified-by: bravebot_tui::status::an_added_directory_is_reported`
`verified-by: bravebot_tui::status::the_report_says_a_directory_is_trusted_by_a_remembered_answer`
`verified-by: bravebot_ui_bridge::remembered_trust::a_remembered_yes_settles_the_next_session_started_there`
`verified-by: bravebot_tui::status::every_trust_rule_is_listed_however_many_there_are`
`verified-by: bravebot_tui::status::a_rule_about_a_name_that_would_draw_as_another_is_listed_as_what_it_is`
`verified-by: bravebot_ui_bridge::bridge::the_permissions_list_sends_each_rule_spelled_beside_the_name_it_holds`
`verified-by: by-construction (the desktop window is not a crate this workspace compiles; ui/scripts/shown-name.test.mjs renders the permissions list through react-dom and asserts each rule is drawn as the bridge spelled it and the root as the project root, and make check-ui runs it)`

## Moving the working directory

<a id="TRUST-13"></a>
### TRUST-13: `/cd` moves the working directory, and the map moves with it

`/cd ~/projects/other` makes that directory the working directory: it is what a relative path
means from then on, where commands run, and where the project's own instructions are looked for.
The directory left behind closes, and so does any directory opened by name that holds the new one
or sits inside it, each said out loud as it happens.

The map travels with the session and says what it always said. Every rule is keyed on the full path
it is about (TRUST-2), so a working directory that moves carries none of them with it: each still
names the file it always named, and what changes is which of them a relative name reaches and how
each is spelled back. The new directory is then vouched for, on the same footing as `/add-dir`:
the person typed the path, and a later decision replaces an earlier one.

A relative name is taken against the working directory as `/add-dir` takes one ([TRUST-9](#TRUST-9)),
and where that directory's name is not text it is refused and the working directory stays.

The permission rules do not travel. They are read again for the new directory, and an `allow` rule
granted for the checkout left behind stays with it ([PERM-15](permissions.md#PERM-15)).

The interface does the same where a session starts outside the launch directory: a bot's session,
in the bot's folder, and a session begun in a directory `/cd` moved to, after `/resume` or
`/layout`. The rules, the rules proposed for granting and `additionalDirectories` are read for the
directory the session works in, and the launch directory's are not applied there. `bypassUnreachable`
([PERM-17](permissions.md#PERM-17)) and `readsStayInWorkspace`
([PERM-16](permissions.md#PERM-16)) are read there too, and since each only narrows, one the launch
directory turned on stays on. A `readsStayInWorkspace` read for the directory lasts as long as that
session and no longer: the next session reads its own. A `permissions` key that directory's settings
spell wrong or write twice is named as the session opens ([PERM-11](permissions.md#PERM-11)).

Nor do the answers to the credential question ([CRED-15](credential-protection.md#CRED-15)). One
about a file inside the working directory is kept under the file's name from there, and from a new
one that name is another file, so every answer is dropped and such a file is asked about again.

The commands vouched for do travel. Each names the tree it was given in
([RUN-8](tools/run.md#RUN-8)), so after the move it covers that tree and no other, the new working
directory included. So does the list of run prompts already drawn, which grants nothing
([RUN-20](tools/run.md#RUN-20)).

**Why.** A yes given for one project must not become a yes for another, and a no given inside the
old one must not be forgotten. Both follow from a rule naming the file rather than the directory it
was written from, and neither grants nor withdraws anything, which is what makes this something
that can be done without asking.

Nothing may overlap the new working directory, and that is not tidiness: a directory that holds the
new root, or sits inside it, is reachable through the root already, so leaving it open would record
a second open directory for a path to be named under (TRUST-18) with nothing to choose between
them.

`verified-by: bravebot_core::trust::a_yes_for_one_project_does_not_follow_a_move_to_another`
`verified-by: bravebot_core::trust::a_no_inside_the_new_directory_survives_the_move`
`verified-by: bravebot_core::trust::a_rule_in_an_added_directory_becomes_relative_when_it_is_moved_into`
`verified-by: bravebot_core::trust::rebasing_neither_grants_nor_withdraws_anything`
`verified-by: bravebot_agent::workspace::a_relative_path_means_the_new_working_directory_once_it_has_moved`
`verified-by: bravebot_agent::workspace::moving_closes_the_directory_left_behind`
`verified-by: bravebot_agent::workspace::moving_closes_an_added_directory_that_overlaps_the_new_one`
`verified-by: bravebot_agent::workspace::moving_leaves_an_unrelated_added_directory_open`
`verified-by: bravebot_tui::app::tests::trust_paths::changing_directory_moves_the_workspace_and_vouches_for_where_it_moved`
`verified-by: bravebot_tui::app::tests::trust_paths::changing_directory_leaves_the_previous_answer_where_it_was_given`
`verified-by: bravebot_tui::app::tests::trust_paths::moving_keeps_the_programs_vouched_for_and_the_prompts_already_drawn`
`verified-by: bravebot_tui::app::tests::trust_paths::moving_into_a_directory_keeps_the_answers_given_inside_it`
`verified-by: bravebot_tui::app::tests::permissions::a_rule_granted_in_one_checkout_is_not_in_force_after_moving_to_another`
`verified-by: bravebot_tui::app::tests::permissions::an_answer_to_show_a_file_does_not_cover_the_file_by_that_name_after_moving`
`verified-by: bravebot_tui::app::tests::trust_paths::a_relative_name_is_refused_against_a_working_directory_whose_name_is_not_text`
`verified-by: bravebot_cli::bot_session_rules::a_bots_session_is_held_to_the_rules_of_its_folder_and_not_the_launch_directorys`
`verified-by: bravebot_cli::bot_session_rules::a_bots_session_opens_the_directories_its_folder_names`
`verified-by: bravebot_cli::bot_session_rules::a_bot_folder_that_keeps_reads_inside_is_asked_about_no_directory`
`verified-by: bravebot_cli::bot_session_rules::a_session_begun_after_cd_is_held_to_the_rules_of_the_directory_it_works_in`
`verified-by: bravebot_tui::app::tests::permissions::a_directorys_read_restriction_ends_with_the_session_that_read_it`
`verified-by: bravebot_tui::app::tests::permissions::a_launchs_read_restriction_outlasts_a_directory_that_does_not_ask_for_it`
`verified-by: bravebot_tui::app::tests::permissions::a_session_names_the_unread_permission_keys_of_the_directory_it_works_in`
`verified-by: bravebot_agent::dropped_keys::only_the_unsaid_permission_keys_of_another_directory_are_added`

## A scratch directory outside the workspace

Without a directory of its own a session has nowhere to put an intermediate file. TRUST-10 confines
reading, writing, editing, listing and searching to the working directory and to whatever was opened
beside it, and decides confinement by where an operation lands rather than by how a path is spelled. A redirection target on a command
line is a write destination held to that same confinement
([tools/command-line.md](tools/command-line.md)), so `cargo metadata > /tmp/meta.json` is refused
before the map is consulted at all. That is not a missing grant. The map decides which reachable
paths prompt, an unreachable path never reaches that question, and so no answer to that question,
however wide, makes `/tmp` writable. Only making the path reachable would, and the one route a
person has to that is `/add-dir /tmp`, which under TRUST-9 marks whatever every other process on the
machine has left in a world-writable directory as trusted input in the same action. What is left is
writing into the project, where the file is untracked and a build, a test run, a `git add -A` and a
reviewer each have to deal with it, and somebody has to remember to delete it.

The exception is a line the person approves with no sandbox ([SANDBOX-29](sandboxing.md#SANDBOX-29)),
and any line under the mode `off`: its redirection targets are not confined, because nothing holds
its programs back, and the person is shown each file before it runs. That reaches one file for one
line and makes no directory reachable or trusted.

<a id="TRUST-14"></a>
### TRUST-14: a session is given a directory of its own, outside the project

A session has a directory of its own in the system temporary directory, created as the session
opens. On Unix it is made in a directory of the account's own inside the temporary directory, named
`bravebot-` and the account's numeric id, and in the temporary directory itself where that one
cannot be used. Its name carries this program's prefix and enough besides to tell two sessions
apart. It is created rather than adopted, so a name something else holds is refused, and on Unix
nobody but its owner can enter it: it is made at a mode that lets nobody else in, and is at `0700`
once the session holds it ([TRUST-25](#TRUST-25)). `/status` reports it as the session's own. A
one-shot run has one for as long as it runs. A session that cannot be given one runs without one
and says so.

**Why.** Both of the other places to put an intermediate file cost more than this one. In the
project it is a file a build, a test run, a `git add -A` and a reviewer each have to deal with, and
one somebody has to remember to delete; it is also a file several walks would each have to be taught
to skip, none of them reading a project's ignore file, on the ground that a tree that can hide its
files from a search can hide them from review ([tools/search.md](tools/search.md)). Reached by
`/add-dir /tmp` it costs the trust that line grants in the same action, over everything every other
process on the machine has left in a world-writable directory. Out here neither is true.

Which directory the platform keeps temporary files in is a question the standard library already
answers: `TMPDIR` on Unix, falling back to `/tmp`, and on Windows the operating system's own answer,
which resolves `TMP`, then `TEMP`, then the profile directory. An undefined `TMPDIR` therefore needs
nothing written here.

The account's directory is there so that opening a session does not wait on how many entries the
temporary directory holds. Other programs fill a temporary directory with entries nothing removes,
and in one holding hundreds of thousands, making a directory took seconds and every session
waited for it. Every session after the first finds the account's directory by name, and the sweep
([TRUST-25](#TRUST-25)) reads it alone instead of the whole temporary directory. It is made at
`0700` and used only where what stands at its name is a directory the account owns, opened without
following a link. A directory of the account's own at another mode is set back to `0700`. A name
another account created first, a link and a file are not used, and the session's directory is made
in the temporary directory itself, so the name cannot be used to refuse a session its directory or
to point it elsewhere. The account's directory serves the
session, server and checkout directories alike, and is not removed with any of them. Windows has no
account's directory, since its temporary path is the account's own already. Where the session has a
directory of its own, a stage on Windows is handed a `temp` directory inside it as `TEMP` and `TMP`
and is granted that and not the account's temporary directory
([SANDBOX-12](sandboxing.md#SANDBOX-12)).

Created rather than adopted, and its owner's alone, because that directory is shared. On macOS it is the
account's own, but on Linux it is ordinarily the world-writable `/tmp`, where a name this program
composes is one another account can create first, or leave pointing at a file of theirs. Refusing a
name already taken is what keeps a write from going through one of those, and the mode is what keeps
another account away from what lands inside, because a file arriving there comes in at a umask
whether this program opened it for a redirection or a program wrote it itself. The editor hand-off
creates its one file the same way, at `0600` and refusing a name already taken, but makes it in a
directory under the account's cache directory and not in the temporary directory
([INPUT-14](terminal-input.md#INPUT-14)), because a stage that can write the temporary directory can
replace a file there whatever its mode and name, and the editor's text is read back. The
mode is Unix's alone: the Windows temporary path is ordinarily the account's own and takes its
permissions from that, and the refusal to reuse a name covers the rest.

Enough in the name to tell two apart rather than a fixed name, because two sessions sharing one
directory could each read and overwrite what the other wrote, and because a fixed name is one
another account can take first. Not the session's identifier either, which would name a session in
a directory anybody on the machine can list.

Saying so rather than refusing to open the session, because a session with nowhere to put an
intermediate file can still do everything else.

A local MCP server in a session that keeps nothing is given a directory on the same terms, as its
home ([SERVERS-10](mcp-servers.md#SERVERS-10)). That one is the server's and not the session's: it
is not opened beside the working directory, and its name says it was made for a server.

The session keeps which directory it made, the device and inode of the directory it holds the lock
on, with the name. Every stage may write the temporary directory, so what stands at the name can
change, and a grant of the directory holds only while the name still leads to the one the session
made ([SANDBOX-18](sandboxing.md#SANDBOX-18)). A session that cannot read that identity has no
scratch directory to grant.

The workspace keeps the same record for the directory it was opened on and for each directory added
with `/add-dir`, `--add-dir` or `additionalDirectories` or reopened by a resume: the device and
inode of the directory at the time it was opened, added or reopened, with the name. A copy of the
workspace made for a delegate or a checkout carries the records. A stage's grant of such a directory
holds only while its name still leads to that directory ([SANDBOX-18](sandboxing.md#SANDBOX-18)).
The session record keeps the device and inode of each added directory, and a resume reopens one only
where its name leads to the identity the record holds ([TRUST-9](#TRUST-9)), so the identity a
reopened directory is recorded with is the one the person added.

A delegate is given a directory of its own inside the session's, made as the delegate starts. Its
name is the delegate's number, which the driver assigns (`d2`, and `d1.1` for a delegate the first
started), so no word a planner or a delegate wrote reaches the path, and a delegate that a delegate
starts has its directory beside its parent's and not inside it. A delegate in a checkout is given
its directory in the session's and not in the checkout. It is made at a mode that lets nobody else
in, and it is created rather than adopted: a name already taken is refused and what is there is left
as it was. Nothing is made while the name of the session's directory no longer leads to the
directory the session made ([SANDBOX-18](sandboxing.md#SANDBOX-18)). Where the directory cannot be
made the delegate goes on with the session's, told that other delegates write there as well
([instructions.md](instructions.md)), and a session that has no directory gives its delegates none.

**Why a directory for each delegate.** The delegates of one call run at the same time. Given the
session's directory, two of them write the same name there and one reads back what the other wrote,
which a delegate then reports as its own work. A directory for each makes a name one delegate
chooses a name in its own directory, with no instruction a model has to follow. The number is the
driver's own and is unique among the delegates running at once, which is why it is the name and a
word from the task is not. Beside the parent's rather than inside it, and in the session's rather
than in a checkout, because a directory ends with the delegate that owns it: inside its parent's it
would go when the parent did, under a delegate still running, and inside a checkout a commit from
the checkout could take it. The session's directory is made as the session opens, so a delegate's
needs no further lock; what stands in for one is refusing a name already taken.

`verified-by: bravebot_agent::scratch::a_session_is_given_a_directory_of_its_own`
`verified-by: bravebot_agent::scratch::a_name_something_else_holds_is_refused`
`verified-by: bravebot_agent::scratch::nobody_else_may_read_what_a_session_writes_there`
`verified-by: bravebot_agent::scratch::a_session_is_given_its_directory_inside_one_of_this_accounts_own`
`verified-by: bravebot_agent::scratch::the_sessions_of_one_account_are_given_directories_in_the_same_one`
`verified-by: bravebot_agent::scratch::a_link_under_the_accounts_directorys_name_is_not_followed`
`verified-by: bravebot_agent::scratch::a_directory_of_another_accounts_under_the_name_is_not_used`
`verified-by: bravebot_agent::scratch::an_account_directory_that_cannot_be_written_is_put_back_to_private`
`verified-by: bravebot_agent::scratch::a_name_that_leads_anywhere_but_to_the_directory_made_is_not_that_directory`
`verified-by: bravebot_agent::scratch::a_directory_is_observed_only_where_the_name_leads_to_one`
`verified-by: bravebot_agent::workspace::the_session_directories_are_the_directories_recorded_as_they_were_opened`
`verified-by: bravebot_agent::workspace::a_delegates_checkout_records_its_own_root_and_carries_its_parents_records`
`verified-by: bravebot_tui::status::the_sessions_scratch_directory_is_reported_for_what_it_is`
`verified-by: bravebot_tui::status::a_session_with_no_scratch_directory_reports_none`
`verified-by: bravebot_ui_bridge::dispatch::a_desktop_session_is_given_a_directory_of_its_own`
`verified-by: bravebot_agent::scratch::a_delegate_is_given_a_directory_named_for_its_number_that_goes_when_it_ends`
`verified-by: bravebot_agent::scratch::delegates_and_a_nested_delegate_are_each_given_a_directory_of_their_own`
`verified-by: bravebot_agent::scratch::a_delegate_directory_that_is_already_taken_is_refused_and_left_alone`
`verified-by: bravebot_agent::scratch::a_delegate_directory_is_not_made_through_a_name_that_leads_elsewhere`
`verified-by: bravebot_agent::turn::each_delegate_of_one_call_is_given_its_own_scratch_directory`
`verified-by: bravebot_agent::turn::a_delegate_in_a_checkout_is_given_its_own_scratch_directory_in_the_sessions`
`verified-by: bravebot_agent::turn::a_delegate_of_a_delegate_is_given_a_scratch_directory_of_its_own`
`verified-by: bravebot_agent::turn::a_delegate_whose_directory_cannot_be_made_is_given_the_sessions_and_told_it_is_shared`
`verified-by: bravebot_agent::turn::a_delegate_of_a_session_with_no_scratch_directory_is_told_nothing_of_one_and_still_starts`

<a id="TRUST-15"></a>
### TRUST-15: nothing in the session's directory outlives the session

The directory goes as the session ends, with everything written in it, whether the session ended by
being left or by an error on the way out. A session that carries on from another is given its own: a
resume, a fork, the session `/clear` begins and the copy `/branch` carries on in
([SESSION-31](sessions.md#SESSION-31)) each open a new directory, and the one belonging to the
session they followed is removed rather than handed on.

A delegate's directory goes as the delegate ends, with everything written in it, whichever way it
ends: an answer, a failure, a stop by the person or its bound. A panic in its thread removes it
too wherever panics unwind, which is every build but a release one. A release build aborts on a
panic, so the process ends with the directory still there, and it goes with the session's directory
at the next start ([TRUST-25](#TRUST-25)). It is removed only while its name still leads to the
directory the delegate was given, so a directory or a link a program put at that name is left
alone, and goes with the session's directory when the session ends.
What one delegate wrote is not there for a delegate that starts after it ends.

Ending the session waits a quarter of a second at most for the directory to go, and for the
directory of its temporary checkouts ([CHECKOUT-6](checkouts.md#CHECKOUT-6)), which is waited for
once as a whole and not once per checkout. The removal runs on
a thread of its own that keeps the directory's lock until it has finished, so a directory too large
to go in that time is still being removed while the process runs, and a session opening beside it
does not take it for a leftover ([TRUST-25](#TRUST-25)). If the process ends first, what remains is
what a killed session leaves, and the next session to open takes it. On Windows, where nothing takes
what a session leaves, ending the session waits for the whole removal.

The checkouts a session with no state directory made ([CHECKOUT-6](checkouts.md#CHECKOUT-6)) are
in a directory of their own, which goes the same way: the `worktrees/<id>/` entry of each checkout is
removed first, and then that directory, with every checkout in it, is removed under the same bound
and not one checkout after another. What is left when the process ends is a
directory that no entry in the person's repository names.

**Why.** A resume can come days later, and bytes surviving that gap are a cache nothing evicts.
There is nothing to reconstruct anyway, since the name carries what tells one directory from its
neighbours rather than the session's identifier. What a cleared context wrote is not something the
session after it should find lying there either.

**Why the wait is bounded.** A directory can hold a large tree, and a person leaving should not wait
on removing one, or the trees of several checkouts one after another. The sweep
([TRUST-25](#TRUST-25)) already takes a directory whose session is gone,
so handing it the remainder adds no way for one to be left that a killed session did not already
have.

A `/cd` needs nothing done to the directory, which is the one lifetime rule this location removes
rather than restates: the directory is not under the working directory, so a move does not leave it
behind, and there is no ordering to get right between removing it and still being able to reach it
(TRUST-13).

`verified-by: bravebot_agent::scratch::nothing_written_in_it_outlives_the_session`
`verified-by: bravebot_agent::scratch::ending_a_session_does_not_wait_for_a_directory_that_is_slow_to_go`
`verified-by: bravebot_agent::scratch::leaving_waits_for_a_directory_that_goes_quickly`
`verified-by: bravebot_agent::scratch::a_directory_being_removed_stays_held_until_it_is_gone`
`verified-by: bravebot_agent::workspace::checkouts::leaving_does_not_wait_for_a_temporary_checkout_that_is_slow_to_go`
`verified-by: bravebot_agent::workspace::checkouts::no_entry_names_a_checkout_that_is_gone_when_the_removal_stops`
`verified-by: bravebot_agent::scratch::no_two_sessions_are_given_the_same_directory`
`verified-by: bravebot_agent::scratch::a_delegate_directory_is_removed_when_the_delegate_panics`
`verified-by: bravebot_agent::scratch::a_delegate_directory_replaced_by_a_link_is_not_followed_when_the_delegate_ends`
`verified-by: bravebot_agent::scratch::a_directory_put_at_the_delegates_name_is_not_removed_when_the_delegate_ends`
`verified-by: bravebot_agent::turn::a_delegate_that_failed_leaves_no_scratch_directory_behind`
`verified-by: bravebot_agent::turn::a_delegate_a_person_stopped_leaves_no_scratch_directory_behind`
`verified-by: bravebot_agent::turn::a_delegate_held_to_its_bound_leaves_no_scratch_directory_behind`
`verified-by: bravebot_tui::app::tests::trust_paths::branching_replaces_the_sessions_directory_only_where_a_copy_was_made`
`verified-by: bravebot_tui::app::tests::trust_paths::clearing_and_a_handoff_each_replace_the_sessions_directory`
`verified-by: bravebot_tui::app::tests::trust_paths::a_session_begun_from_a_record_is_given_a_directory_of_its_own`

<a id="TRUST-16"></a>
### TRUST-16: the session's directory is reachable, and its reach grants no trust

A path under the session's own directory resolves, so a file there is read, written, listed and
searched by its absolute path. What that reach covers is that directory: the temporary directory it
sits in is not reachable, a path leaving it is refused as one leaving the project is (TRUST-10), and
it is not one of the directories the user opened by name.

A delegate's reach is the session's directory as well, and not only the directory it was given. A
delegate reads, writes, lists and searches the files its parent left there, and a path under the
directory of a sibling delegate resolves for it by that path, since the reach is the whole directory
the session made. The directory each delegate is given keeps a name one delegate chooses from
being the name another chooses. It does not keep a delegate from naming another's directory by its
path, and a delegate that does is held to the gates any path in the session's directory is held to.

Neither `/add-dir` nor `/cd` takes it, and a directory inside it is refused the same way. Adding it
would write a rule over a directory whose whole point is carrying none, and it is reachable without
one already. Moving into it would make the working directory a directory this session removes when it
ends, leaving every read after that against a directory that is no longer there. The temporary
directory it sits in is not refused, since that is a directory a person may open and their answer
about it is theirs to give.

Nothing is trusted for being there. The directory carries no rule of its own, and a path under it
that no rule covers is answered by what was said about the workspace (TRUST-7), which trusts nothing
where it was declined. Per file the answer is reconciliation's, marking the exact path a write went
to (TRUST-4, TRUST-5), and a rule recorded inside the directory answers for the file it names and
weakens what is read along with it.

**Why.** The directory is outside the working directory, so nothing reaches it unless something says
so, and what says so here is this program rather than a person. The grounds are that the directory
was created here, empty, owned by this account and readable by nobody else, so there is no content in
it anybody could be asked to vouch for. Those are grounds about reach and they do not extend to
trust: TRUST-1 is that nothing is trusted until it is granted, and a directory this program created
is not a person's answer. Emptiness is also true only for an instant, and what keeps it true
afterwards is the ownership and the mode rather than anything the map records.

The workspace's answer rather than no answer, because a path nobody has said anything about prompts
on every write and is quarantined on every read (TRUST-4). In a directory whose whole purpose is
being written to and read back that is a prompt for every intermediate file and a quarantine on
reading one back, which is a session asked about its own workings instead of about the work. What was
said about the workspace is what this session already decided about the files a turn deals with, so
taking it here asks what the workspace asks and no more.

The rules recorded inside the directory still weaken the answer, because a line whose output is
untrusted distrusts the file it redirected into, under every name the file has
([tools/command-line.md](tools/command-line.md#CMDLINE-5)). Without that a turn could read its own untrusted
output back as trusted through the directory around it, which is the case worth having right in a
place intermediate files are written.

This is deliberately not what `/add-dir` does. TRUST-9 grants reach and trust together and says
either half alone is no use, one leaving a rule about files nothing can open and the other a
directory that prompts on every edit. Neither is what happens here, because the reach comes from this
program while the label comes from the workspace's own answer, so the directory prompts exactly when
the workspace prompts and no more. What `/add-dir` would add on top of that is trust the startup
answer withheld, over a directory nobody looked at.

A standing quarantine is refused for what it costs at the other end. A line a person vouched for
prints trusted output, and a redirection on such a line leaves the map as it was, so a standing
quarantine would make a plan pay a prompt to read back the file it just asked for. A default every
session works around is not a default.

It is a place to write and not a place writes stop being asked about. A path under it appears in a
plan's write set, is shown in the prompt, and takes every write gate a path in the project takes
([tools/command-line.md](tools/command-line.md)). What it buys is a fixed place that needs no name
invented for it, that a repository does not report, that no walk has to skip, and that goes when the
session does. It buys no prompt anybody would otherwise see.

[CHECKOUT-7](checkouts.md#CHECKOUT-7) reaches a delegate's checkout on
like grounds: it was created here and is this account's, and in place of being empty it holds only
what the driver wrote from a `.git` the map trusts, each file labelled as the same path in the
working directory is. [CHECKOUT-11](checkouts.md#CHECKOUT-11) has a write there take every gate the
same write in the working directory takes.

One directory inside the temporary directory is reached and not the directory that one sits in, so
`/tmp` is no more writable than it was and the reason `/add-dir /tmp` is the wrong answer is
untouched. A directory reachable without a rule is also why `/status` has a line of its own for it
(TRUST-14): the rules in force (TRUST-12) cannot report a directory that has none, and reach nothing
says out loud is reach somebody discovers by accident.

`verified-by: bravebot_agent::workspace::a_file_in_the_sessions_own_directory_is_reachable_by_its_absolute_path`
`verified-by: bravebot_agent::workspace::a_file_in_the_sessions_own_directory_is_listed_by_its_absolute_path`
`verified-by: bravebot_agent::workspace::a_file_in_the_sessions_own_directory_is_searched_by_its_absolute_path`
`verified-by: bravebot_agent::workspace::the_temporary_directory_around_it_stays_unreachable`
`verified-by: bravebot_agent::workspace::the_directories_around_the_sessions_own_can_be_added_by_name`
`verified-by: bravebot_agent::workspace::a_symlink_out_of_the_sessions_own_directory_is_refused`
`verified-by: bravebot_agent::workspace::the_sessions_own_directory_is_not_one_the_user_added`
`verified-by: bravebot_agent::workspace::the_sessions_own_directory_cannot_be_added_by_name`
`verified-by: bravebot_agent::workspace::a_directory_inside_the_sessions_own_directory_cannot_be_added_by_name`
`verified-by: bravebot_agent::workspace::the_working_directory_cannot_be_moved_into_the_sessions_own_directory`
`verified-by: bravebot_agent::workspace::a_second_spelling_of_a_file_in_the_sessions_own_directory_reaches_the_same_rule`
`verified-by: bravebot_core::policy::a_write_in_the_sessions_own_directory_asks_what_a_write_in_the_project_asks`
`verified-by: bravebot_core::policy::a_declined_workspace_leaves_the_sessions_own_directory_untrusted`
`verified-by: bravebot_core::policy::an_untrusted_file_in_the_sessions_own_directory_stays_untrusted`
`verified-by: bravebot_core::policy::a_name_climbing_out_of_the_sessions_own_directory_is_not_answered_for_it`
`verified-by: bravebot_core::policy::a_line_reading_the_sessions_own_directory_still_sees_the_rules_inside_it`
`verified-by: bravebot_agent::workspace::a_file_in_a_directory_inside_the_sessions_own_directory_is_reachable_by_its_absolute_path`

<a id="TRUST-17"></a>
### TRUST-17: a program a `run` starts is told where its own directory is

Every stage of a line is spawned with `BRAVEBOT_SCRATCH_DIR` holding the path of the directory the
run was given (TRUST-14), in the background as in the foreground. For the planner of a session that
is the session's directory. For a delegate that was given a directory of its own it is that one, so
the programs of two delegates are told two paths, and for a delegate that keeps the session's it is
the session's. An assignment of that name on
the line wins, as the same assignment in front of a program wins in a shell
([tools/command-line.md](tools/command-line.md)). A session that has no directory of its own sets
nothing, so a program finds the name absent rather than pointing at a directory that is not there.

**Given as the session opens, not asked for by a tool.** The directory is there before the first
line runs and its path is in the environment each stage is spawned with, so a program that wants
somewhere to write finds it without anything having been called first. A delegate's directory is
made as the delegate starts, before its first line. The planner is told the
same way and at the same point, as one of the facts the system prompt states about this machine
([instructions.md](instructions.md)), since a variable nothing knows to read is a variable nothing
reads.

A tool that makes one on demand is the alternative, and is refused. It would cost a description in
every request whether or not a turn needs a scratch file at all, and the first line that redirects
would be written before the tool had been called, so a turn pays a refusal and a round trip to learn
what an environment variable would have told it for nothing.

The line itself expands nothing. A `$` in a line is refused, and quoted it is ordinary text
([tools/command-line.md](tools/command-line.md)), so what reads the variable is the program the line
named rather than anything between the two. That is why the name is worth having: an argument a
person endorsed is the text they were shown, and a program that needs the path reads it where paths
of that kind are kept.

Set on each stage as it is spawned rather than written into the environment this process holds. This
process reads its own environment from several threads, so rewriting that in place has no moment at
which nothing is reading it, and reaching the programs a line starts is the whole of what the
variable is for. A line the person typed themselves has nothing added to it, keeping their own
environment as it keeps everything else about their terminal ([RUN-12](tools/run.md#RUN-12)).

`$TMPDIR` for a program a `run` starts stays what it was on Linux and macOS, since the map governs the operations this
program performs and the redirection targets a line spells rather than what a program opens for
itself. A program's own temporary file is named in no plan and read back by nothing, so pointing that
variable at the session's directory would put files nobody decided anything about inside a directory
the map answers for, which is the known cost about a file another process drops in, arrived at on
purpose. Whether a confined program reaches a
temporary directory at all is a question for the base profile [sandboxing.md](sandboxing.md)
describes.

On Windows `TEMP` and `TMP` for a stage are the exception, where the session has a directory of its
own: they are handed over naming a `temp` directory inside it, made as the session opens, and the stage is granted that
directory in place of the account's temporary directory. A container's `TEMP` does not follow the
one handed over. In a stage on the Windows runner, `set TEMP` prints
`C:\Users\runneradmin\AppData\Local\Packages\<profile>\AC\Temp`, the container's own directory,
while the `temp` directory handed over is elsewhere (under `D:\a\_temp\confine`).
`a_stage_is_given_the_sessions_temp_and_cannot_write_the_accounts` therefore asserts that the
`TEMP` and `TMP` a stage sees are set and are not the account's temporary directory, writes in the
session's `temp` directory, and is refused a write in the account's; it does not assert that
`TEMP` names the session's `temp` directory. A program that writes to `%TEMP%` in a
container writes inside the container's own `AC\Temp`, which is not the directory the session
holds. A grant there is an entry written onto every
file beneath the directory as the stage starts, and the account's temporary directory holds the
files of every program the account runs, so granting it costs time proportional to what other
programs left and writes entries onto files that are not the session's. A `TEMP` or `TMP` the line
itself assigns is the line's, as `TMPDIR` is. With no directory of its own the session keeps the
account's temporary directory.

`verified-by: bravebot_agent::confine::tests::a_windows_stage_is_given_a_temporary_directory_of_the_sessions_and_not_the_accounts`
`verified-by: bravebot_agent::confine::tests::a_stage_is_told_the_sessions_temporary_directory_and_the_lines_own_wins`
`verified-by: bravebot_agent::confine::a_stage_is_given_the_sessions_temp_and_cannot_write_the_accounts`
`verified-by: bravebot_agent::exec::a_stage_is_told_where_the_sessions_own_directory_is`
`verified-by: bravebot_agent::exec::a_background_stage_is_told_where_the_sessions_own_directory_is`
`verified-by: bravebot_agent::exec::a_steps_own_assignment_wins_over_the_directory_it_was_given`
`verified-by: bravebot_agent::exec::a_session_with_no_directory_of_its_own_names_none`
`verified-by: bravebot_agent::exec::a_stage_keeps_the_temporary_directory_this_process_has`
`verified-by: bravebot_agent::turn::a_program_a_turn_runs_is_told_where_the_sessions_directory_is`
`verified-by: bravebot_agent::turn::each_delegate_of_one_call_is_given_its_own_scratch_directory`
`verified-by: bravebot_agent::turn::eight_delegates_of_one_call_each_read_back_the_text_they_wrote_to_body_md`
`verified-by: bravebot_agent::turn::a_confined_stage_of_a_delegate_writes_in_its_own_directory_and_nowhere_else`

## How a path is named to the map

<a id="TRUST-18"></a>
### TRUST-18: a path is asked about under the name of the open directory it lands in

**A key is `/`-spelled, and a name that is not one is read under the working directory.** A drive
letter is not a root here and a backslash is not a separator: a key arrives spelled from `/`, and a
backslash is a legal filename byte where paths are, so a file called `C:\notes` is a file in the
project and its name has to reach the project's rules. Resolving a platform's path into a key
therefore takes the host's answer about what separates, which the map does not ask. Where a
backslash separates, a name rooted at a drive letter is keyed from `/`, with the drive as its first
segment: `C:\work`, and `\\?\C:\work` as the platform resolves it, are both `/C:/work`, and so is a
name on this machine's own share of the drive, `\\localhost\C$\work`, `\\?\UNC\localhost\C$\work` or
`\\127.0.0.1\C$\work`, since Windows opens one file by every one of them. The working
directory is keyed that way, and so are a directory opened by name and a path landing in no open
directory, so the answer given about the project covers the project and nothing else on the drive.
Every other name the map is asked about is keyed the same way: a listing's entries, a command
line's operands, the session's own directory, a file an undo puts back and a rule replayed from a
saved session. A share on another host, one of this machine's that is not a drive, and a
device path have no such spelling, and every door that opens a directory by name, `/cd` as much as
`/add-dir`, refuses a resolved name it cannot spell from `/` rather than handing over one that
would be read as a path inside the project.

A name that is a network path is refused from its text before it is resolved. It is one in either of two
cases, and `bravebot_filetype::network_path::is_network_path` tells them, the same on every host. The first is a
name that starts with two separators, `\` or `/` in any mix, which covers a share (`\\host\share`), the
verbatim form of one (`\\?\UNC\host\share`) and a device path (`\\.\pipe\x`), except the verbatim form of
a drive (`\\?\C:\work`), which is a directory on this machine. The second is the native form `\??\`
when what follows is not a drive (`\??\UNC\host\share`). A drive path, a name from the root of the
current drive and a relative name are neither. On Windows `canonicalize` of such a name opens it and
connects to the host it names, which `refuse_unkeyable` cannot prevent because it judges the name after
it is resolved. This definition is the one every clause that refuses a network path uses, including
[LINK-3](deep-links.md#LINK-3) and [ACP-9](acp.md#ACP-9).

Two checks apply it, for two kinds of name. A name a person typed is refused by
`is_refused_as_a_typed_network_path`, which is the first check of the function every typed door resolves
through (`existing_directory`), so `--add-dir`, `/add-dir`, `/cd`, a folder added in a window and a
resume's recorded directory are covered, and the startup count of the written roots takes the same
decision ([CLI-11](cli.md#CLI-11)). A name that came from somewhere else is refused by
`refuse_network_path_from_settings`, whole, this machine's own share included: a name a settings file
gave (`additionalDirectories`, from any layer, so one a checkout wrote, reported as a name that cannot
be opened, [PERM-13](permissions.md#PERM-13)), an ACP `additionalDirectories` entry ([ACP-9](acp.md#ACP-9))
and the `path` of a `request_path` ([PATHREQ-3](tools/request-path.md#PATHREQ-3)), which is checked before
the sandbox judges it, since judging a name resolves it. A person who wants a drive that is also a share
writes the drive letter. A name a person typed keeps the own-share spelling, which `existing_directory`
lets through to be resolved and keyed as the drive path it names, since that name reaches no other host. A
`//x` name is refused on a host that reads it as an ordinary path as well, so a name is refused alike
wherever it is read.

The workspace separates a key with `/` whatever the host separates with, which is the same
respelling a rule written in advance is matched with ([permissions.md](permissions.md)), and the
question is put to the host rather than to the name: a backslash separates where the host makes it
one and is a filename byte everywhere else. A name carrying a root of its own is not respelled with
the rest, since respelling decides a name's spelling and not which namespace it is keyed in: a
drive letter is keyed as the paragraph above says, and any other root is left whole.
Without the respelling every name below the root is one opaque segment on such a host, so a rule
about a directory does not reach the files under it, the rule a write records about a path is
invisible to the next read of that path, and the broader answer given about the project at startup
decides both. That is the laundering this map exists to close, reachable from the host alone. A
rule a session recorded before its keys were spelled this way is respelled as the record is
replayed, so resuming does not leave a rule keyed under a name nothing asks about.

Every rule is written about a directory somebody opened, under the name that directory was opened
as: the working directory itself, which is what the startup answer covers (TRUST-7), and the path
it resolved to for one opened by name (TRUST-9). A path is therefore reduced to the open directory
it lands in, taking that directory's recorded name with the rest of the path as it was spelled.
This is the rule that two spellings of a path are one rule (TRUST-2), extended to the spellings
only a filesystem can tell apart: a directory named through a link is the same directory, and
`/tmp` being a link to `/private/tmp` is what a person types rather than a corner. A path landing
in no open directory is asked about as written, and so is one that reaches an open directory by a
link straight into the middle of it rather than through that directory's own name: neither has a
spelling under a recorded name, and nothing covers either.

A `..` component keeps the name it was given. Confinement refuses such a path rather than resolving
it (TRUST-10), so it is refused before anything reads it, and reducing it here would be guessing at
which file it named. A redirection in a `run` line is the one path that reaches the key without
that refusal, because the line is confined by where the destination lands, so `> d/../dd.txt`
writes `dd.txt` and is keyed as typed, a name no file tool reads. The line therefore records the
destination under the typed key and under each name `Workspace::names_reached` gives: the spelling
with each `..` taken out where no link is on the way (`dd.txt`), and the place the path lands. All
of them are entered in one reservation
([TRUST-4](#TRUST-4), [CMDLINE-5](tools/command-line.md#CMDLINE-5)).

Where the path lands decides which directory's name it takes and the spelling decides the rest, and
each half answers a different question. A name spelled inside the project that lands out of it
takes the name of the directory it lands in and not the project's, because the project has no rules
about a file it does not hold and confinement refuses that name's relative spelling outright.
Taking only the ancestor that reaches an open directory, rather than the whole destination, is what
keeps the reduction from being a laundering step of its own: resolving the rest would return the
rule for a *different* name, so a file in an untrusted subtree would be readable as trusted through
a link inside that subtree. A file with two names of its own therefore still has two rules, so a
read, a write and the writer reservation also ask under the file's other names (TRUST-4). What that
leaves is written down below.

The reduction is the workspace's, so it holds for what the workspace does: the reads, writes,
listings, vouches and quarantines that go through it. A proven `run` line has no reduction to make,
because it need not settle which name is the file's: it asks this map under every name the operand
has and labels its output from the weakest answer
([tools/command-line.md](tools/command-line.md#CMDLINE-8)). That is stronger than the reduction
wherever the two differ, and it is the form that road can hold, since nothing there has a filesystem
to settle a name with. A plain `run` line the sandbox holds is asked about its argument words the
same way, before the yes to the startup question lets it run ([RUN-5](tools/run.md#RUN-5)). One
thing stays outside both: the prompt before a write asks under the
spelling it was given, since it also matches the rules a person wrote in advance and those are
matched on the path as written, so it asks where a reduced name would not have.

Whether a name is below the working directory is decided in one spelling of both. On a host where a
backslash separates, the platform resolves the working directory to `\\?\C:\proj` and a person, a
command line or a language server names a file in it as `C:\proj\x`. `Path` reads those as two
different prefixes, so a comparison by components finds nothing below the directory, and a lookup
that is made under the relative name is made under an absolute one instead, which
`Workspace::resolve` refuses inside the root. `bravebot_core::spelling::below` compares both as keys,
with the drive letter in one case, and in the form every canonically equivalent spelling of a name
shares ([TRUST-2](#TRUST-2)), component by component, so a name spelled `cafe\u{301}` is below a
directory the platform resolved to `caf\u{e9}` and the reverse. What it returns is the part of the
name after the directory as the name spelled it. It is what takes a name below the working
directory for its relative spelling in the operands of a `run` line
([CMDLINE-8](tools/command-line.md#CMDLINE-8)), including the key a line's reads are asked about
the map under, and in the locations a language server reports ([LSP-3](tools/lsp.md#LSP-3)).
Where a slash is the only separator `C:\proj\x` is a file at the top of the project and is below
nothing.

The Unicode comparison joins two different directories on a volume that keeps `cafe\u{301}` and
`caf\u{e9}` apart: a name below one is read as below the other, so a rule written about the project
is asked about both and the weaker answer decides. That lowers trust and adds refusals and never
raises trust, and a directory that differs in a letter, or whose name only starts like the
workspace's, is not joined ([PATH-007](../best-practices/paths.md#PATH-007)). Case is not folded.
A distrust or an undecided boundary the map holds under the working directory spelled in another
Unicode form is still found for the relative name, since a lookup compares the keys of such a rule
in canonical form and not by the bytes of the working directory. A trust held under another form is
not found for the relative name, because a trust decides only the spelling it was written about.

**A link whose target is a network path is not followed.** On Windows a call that follows a link
whose target is `\\host\share`, a verbatim or device form of one, or `//host/share` connects to that
host, and a cloned repository chooses the target of the links it holds. Before `destination`, the
skill, agent and instruction-file loaders, the lookup of a project's prompt file and the `@` list
follow a link, each reads the target of every link on the way to the path, one at a time and
without following any (`bravebot_filetype::network_path::reaches_a_network_path`), and stops at
the first whose target is a network path ([`is_network_path`](../../crates/filetype/src/network_path.rs)
judges the text alone, on every host). A path that is one itself is stopped the same way. For
`destination` that is no destination, which every caller refuses; for a loader the directory or file
is not there; for the `@` list nothing is offered under it. A link to a path on this machine, in any
spelling of a drive, is followed as before. The text decides only whether the link is followed, and
no part of it reaches a sentence, a label or the planner. `canonicalize`, `metadata`, `is_file`,
`read_dir` and `open` each resolve a link before anything is said about where it leads, so a check
after the call is a check after the connection.

**Why.** Without the reduction a directory reached by a second spelling of its own name is covered
by nothing, so a file the user vouched for is quarantined under half its names; on macOS that is
the ordinary case rather than a corner, since `/tmp` and `$TMPDIR` are both links. And the refusal
is the fail-closed half of the first paragraph: a rule keyed under a name with no leading slash
would be read as a path inside the project, where the answer given about the project at startup
covers it. The drive-letter key is the half that lets a directory be opened at all where every
path starts at a drive, and it closes the same hole for a name no door opened: left as the platform
spells it, a path on the drive outside every open directory is read under the project too, and a
run whose output lands there is labelled by the answer about the project.

`verified-by: bravebot_core::trust::a_name_that_is_a_root_on_another_platform_is_read_under_the_working_directory`
`verified-by: bravebot_agent::workspace::a_trust_rule_covers_the_file_below_it_wherever_a_backslash_separates`
`verified-by: bravebot_agent::workspace::a_name_and_its_key_are_spelled_the_way_the_host_separates`
`verified-by: bravebot_filetype::network_path::a_name_starting_with_two_separators_is_a_network_path`
`verified-by: bravebot_filetype::network_path::a_name_on_this_machine_is_not_a_network_path`
`verified-by: bravebot_filetype::network_path::a_link_anywhere_on_the_way_to_a_network_path_is_found`
`verified-by: bravebot_filetype::network_path::a_link_to_a_local_path_is_not_a_network_path`
`verified-by: bravebot_filetype::network_path::a_dotdot_after_a_link_is_read_from_where_the_link_leads`
`verified-by: bravebot_filetype::network_path::nothing_is_asked_about_beyond_a_link_with_a_network_target`
`verified-by: bravebot_agent::workspace::destination_does_not_follow_a_link_whose_target_is_a_network_path`
`verified-by: bravebot_agent::skills::a_skill_reached_through_a_link_to_a_network_path_is_not_read`
`verified-by: bravebot_agent::agents::a_definition_reached_through_a_link_to_a_network_path_is_not_listed`
`verified-by: bravebot_agent::preamble::an_instruction_file_reached_through_a_link_to_a_network_path_is_not_found`
`verified-by: bravebot_mentions::lib::a_link_to_a_network_path_is_not_followed_by_a_reference`
`verified-by: bravebot_tui::prompt_files::a_prompt_file_that_is_a_link_to_a_network_path_is_not_looked_up`
`verified-by: bravebot_agent::workspace::a_directory_the_trust_map_cannot_key_is_refused`
`verified-by: bravebot_agent::workspace::each_door_that_opens_a_directory_by_name_refuses_one_the_trust_map_cannot_key`
`verified-by: bravebot_agent::workspace::the_public_doors_admit_an_ordinary_directory_where_a_backslash_separates`
`verified-by: bravebot_agent::workspace::every_door_refuses_a_network_path_before_the_file_system_is_asked`
`verified-by: bravebot_agent::workspace::a_typed_name_on_this_machines_own_share_is_not_refused_as_a_network_path`
`verified-by: bravebot_agent::workspace::a_network_path_named_by_settings_is_refused_whatever_share_it_names`
`verified-by: bravebot_agent::opening::a_network_path_a_settings_file_names_is_reported_without_being_resolved`
`verified-by: bravebot_tui::app::tests::permissions::add_dir_and_cd_refuse_a_network_path_before_resolving_it`
`verified-by: bravebot_ui_bridge::bridge::session_new_refuses_a_network_path_before_resolving_it`
`verified-by: bravebot_cli::main::a_network_path_named_by_add_dir_stops_the_run_before_it_is_resolved`
`verified-by: bravebot_agent::workspace::a_directory_on_a_drive_letter_is_opened_under_a_key_spelled_from_slash`
`verified-by: bravebot_core::policy::an_operand_in_another_unicode_form_of_the_root_is_also_named_relative_to_the_project`
`verified-by: bravebot_core::policy::a_line_reading_a_distrusted_file_spelled_in_another_unicode_form_of_the_root_is_untrusted`
`verified-by: bravebot_agent::workspace::a_rule_keyed_on_a_drive_letter_decides_that_directory_and_nothing_else`
`verified-by: bravebot_core::spelling::a_name_rooted_at_a_drive_letter_is_keyed_from_slash_where_a_backslash_separates`
`verified-by: bravebot_core::spelling::a_name_with_no_slash_spelling_is_not_keyed_as_a_full_path`
`verified-by: bravebot_core::spelling::a_name_shaped_like_a_drive_is_a_file_where_a_slash_is_the_only_separator`
`verified-by: bravebot_core::spelling::a_name_is_below_a_root_spelled_in_another_unicode_form`
`verified-by: bravebot_core::spelling::what_is_below_the_root_is_the_name_as_spelled_whichever_comparison_found_the_root`
`verified-by: bravebot_core::trust::a_rule_under_another_unicode_form_of_the_root_decides_the_relative_name`
`verified-by: bravebot_core::policy::an_operand_that_holds_a_root_that_is_not_text_is_named_as_the_project`
`verified-by: bravebot_agent::workspace::a_name_in_another_unicode_form_of_the_root_is_below_the_workspace_root`
`verified-by: bravebot_core::policy::a_listing_of_a_distrusted_directory_on_a_drive_letter_is_untrusted`
`verified-by: bravebot_core::policy::a_line_reading_a_distrusted_file_on_a_drive_letter_is_untrusted`
`verified-by: bravebot_core::policy::an_operand_on_a_drive_letter_is_also_named_relative_to_the_project`
`verified-by: bravebot_core::policy::the_sessions_own_directory_on_a_drive_letter_is_answered_as_the_workspace`
`verified-by: bravebot_agent::workspace::a_project_file_named_absolutely_is_read_under_its_relative_rule`
`verified-by: bravebot_core::policy::a_project_file_named_absolutely_is_answered_by_the_project_rule`
`verified-by: bravebot_agent::workspace::a_file_reached_through_a_link_out_of_the_project_keeps_its_own_rule`
`verified-by: bravebot_agent::workspace::a_file_in_an_added_directory_named_through_a_symlinked_ancestor_keeps_its_rule`
`verified-by: bravebot_agent::workspace::a_project_file_named_through_a_symlinked_ancestor_is_read_under_its_relative_rule`
`verified-by: bravebot_agent::workspace::a_file_reached_by_a_link_into_the_middle_of_an_added_directory_is_not_covered_by_its_rule`
`verified-by: bravebot_session::sessions::a_rule_recorded_under_a_drive_letter_is_replayed_under_the_key_spelled_from_slash`
`verified-by: bravebot_session::sessions::a_relative_rule_recorded_with_backslashes_is_replayed_under_the_slash_spelling`
`verified-by: bravebot_session::sessions::a_record_replays_its_rules_under_the_answer_of_the_host_it_runs_on`
`verified-by: bravebot_session::sessions::a_record_on_windows_replays_a_drive_letter_rule_under_the_key_spelled_from_slash`
`verified-by: bravebot_agent::workspace::the_doors_that_open_a_directory_by_name_admit_an_ordinary_directory_on_windows`
`verified-by: bravebot_agent::turn::vouching_for_a_project_file_named_absolutely_records_its_relative_rule`
`verified-by: bravebot_agent::workspace::a_file_vouched_under_a_link_spelling_outside_every_opened_directory_keeps_that_trust_in_a_search`
`verified-by: bravebot_agent::workspace::files_vouched_under_a_link_spelling_outside_every_opened_directory_keep_that_trust_in_a_walk`
`verified-by: bravebot_agent::workspace::a_search_or_listing_through_a_link_in_an_untrusted_subtree_stays_untrusted`
`verified-by: bravebot_core::policy::a_held_line_is_asked_about_every_name_of_a_word_and_fails_closed`
`verified-by: bravebot_agent::workspace::files_in_an_added_directory_named_through_a_link_are_labelled_as_a_read_labels_them`
`verified-by: bravebot_agent::workspace::a_repo_map_of_a_vouched_directory_reached_through_a_link_holds_its_files`
`verified-by: bravebot_core::spelling::a_name_is_below_a_verbatim_root_whichever_way_the_drive_path_is_spelled`
`verified-by: bravebot_core::spelling::a_drive_spelling_is_not_below_a_root_where_a_slash_is_the_only_separator`
`verified-by: bravebot_core::spelling::a_name_with_no_slash_spelling_is_not_keyed_as_a_full_path`
`verified-by: bravebot_core::spelling::a_name_on_this_machines_own_share_is_keyed_as_the_drive_path_it_names`
`verified-by: bravebot_core::spelling::a_name_on_this_machines_own_share_is_below_a_verbatim_root_it_lands_in`
`verified-by: bravebot_agent::workspace::a_name_on_this_machines_own_share_is_asked_of_the_map_as_the_drive_path_it_names`
`verified-by: bravebot_core::spelling::a_name_on_a_share_is_left_alone_where_a_slash_is_the_only_separator`
`verified-by: bravebot_agent::workspace::a_name_typed_with_a_drive_letter_is_below_the_workspace_root_that_resolved_to_a_verbatim_path`
`verified-by: by-construction (the host's answer about what separates reaches the two doors through Workspace, which holds BACKSLASH_SEPARATES, which is cfg!(windows), unless a test supplies another with with_door_host, and reaches the replay of a saved rule through restored_rules in crates/session/src/sessions.rs. The wrappers are driven with the Windows answer by the tests above. The other uses of BACKSLASH_SEPARATES in crates/agent/src (a search for the name lists them) have no test of their own that gives them the Windows answer)`

## What a rewind puts back

<a id="TRUST-19"></a>
### TRUST-19: what a turn writes in the session's own directory is not rewound

A write through a file tool into the session's own directory keeps no backup and records a scratch
coverage gap. Undo stays available. Scratch bytes remain outside the backup budget, and their file
rules meet the current and selected snapshot's effective decisions under
[SESSION-19](sessions.md#SESSION-19). Directories opened by the person remain inside the backup domain.

**Why.** Intermediate files need not consume the project-file backup budget. Keeping their current
bytes cannot justify restoring an earlier grant over them, so undo retains the lower decision
without blocking restoration of other files.

`verified-by: bravebot_agent::workspace::a_write_in_the_sessions_own_directory_is_not_kept_for_an_undo`
`verified-by: bravebot_agent::workspace::a_write_in_the_sessions_own_directory_leaves_the_budget_for_the_project`
`verified-by: bravebot_agent::workspace::a_write_in_the_sessions_own_directory_records_the_scratch_gap_and_no_other`
`verified-by: bravebot_agent::workspace::a_write_in_a_directory_the_person_opened_is_kept_for_an_undo_and_leaves_no_scratch_gap`
`verified-by: bravebot_agent::workspace::a_write_beside_the_sessions_directory_in_a_directory_that_holds_it_is_kept_for_an_undo`
`verified-by: bravebot_agent::workspace::an_untrusted_file_in_the_sessions_own_directory_stays_untrusted_after_an_undo`
`verified-by: bravebot_agent::workspace::an_explicit_distrust_on_either_side_survives_an_undo_and_the_snapshot_grants_nothing`
`verified-by: bravebot_agent::workspace::keeping_the_lower_decision_for_a_scratch_file_does_not_stop_the_other_files_being_restored`

## The session's directory in an incognito session

An incognito session has one as well, and [incognito.md](incognito.md) names it among the things
that still reach the filesystem in that mode: the name says nothing about which project or which
session, and nothing in it outlives the session, so what an empty one records is that this program
ran at this time rather than that a session ran in this project at this time. What a killed one
left is removed as the next session opens ([TRUST-25](#TRUST-25)), in that mode as in any other.

## A file helper a surface hands a directory to

A surface that draws files of its own reads and writes them through a helper it hands a directory
to, rather than through the turn's own file tools: what it shows a person is not something a turn
read and nothing it writes there enters a turn. The confinement that helper performs is
[layering.md](layering.md)'s, which is that every path component is resolved relative to the handed
directory and no link is followed, so nothing can leave the tree. What is left is which directory it
may be handed, which is this document's.

<a id="TRUST-20"></a>
### TRUST-20: a directory such a helper is pinned to is one a person opened

The directory is one somebody chose: the working directory a session was given, or the state
directory. Never a path a model wrote, and never one that arrived from the surface drawing the
files, which has only the directories it was already told about to name. A surface names one by
handing back a directory it was given, so what it may name is decided by what it has been given
and never by the shape of the string it sends.

**Why a person's directory and not any absolute path.** Deciding that a path is well formed bounds
nothing about which tree it names: a helper that resolved each component faithfully under a
directory its caller chose freely would still read and write anywhere on the account. The grounds
for reading these bytes are that somebody opened this place, so the place has to be one they
opened. A surface passes that test by construction when every directory it can name came from a
picker or from an answer it did not compose, and that is what the test is for.

**A list of what has been opened is not the authority.** Recording where somebody has been is a
convenience, and a surface asking to open a directory adds to that record like anything else. So
membership in it answers "has this been opened" and not "may this be opened", and a surface
checking its own additions is checking nothing.

**The state directory is admitted for what it is.** [TRUST-11](#TRUST-11) is that the map does not
govern `~/.bravebot`, so a path under it has no rule to be answered by, and its standing comes from
whose directory it is rather than from anything here. That is the same footing the rest of this
system reads it on, and it is why pinning to it is not an exception to the paragraph above but an
instance of it: it is the person's own directory.

`verified-by: by-construction (the desktop main process is not a crate this workspace compiles, so the bot-folder road onto a pinned directory is pinned instead by ui/scripts/bot-directory.test.mjs, which loads the real bots and opened modules against a picker it supplies the answer for and asserts that a bot takes a folder only once the picker handed that folder over and not the folder beside it, that a cancelled picker leaves nothing a window may name, and that editing a bot keeps the folder it already has whatever folder the payload states; make check-ui and the Front end CI job both run it, and the governs list above holds this file, ui/scripts/session-directory.test.mjs and ui/scripts/sanitise.test.mjs to existing. The session.new and session.open roads are pinned by ui/scripts/session-directory.test.mjs, which asserts that the main process admits a directory only once the picker handed it over or a list the main process itself keeps (the recents list, the directories the agent reported on session.list) did, and not a third absolute path beside them, and that the request handler refuses one before forwarding it, with the directory the window named as what it checks, and that every method in the main process's allow-list is placed as gated, as taking no directory or as using one for another purpose, so a method added there cannot carry a directory past the gate unnoticed. A session.list request never carries a directory of the window's own into the agent: ui/scripts/sanitise.test.mjs asserts the sanitiser drops it, so a window cannot choose which store is read, and the rows the bridge reports name the directory the store's record holds (bravebot_ui_bridge::listing::a_list_asked_about_one_path_reports_the_directory_the_record_holds). session.fork takes no directory: the root files.ts records for it is the child directory off the agent's answer.)`
`verified-by: bravebot_ui_bridge::listing::a_list_asked_about_one_path_reports_the_directory_the_record_holds`

<a id="TRUST-21"></a>
### TRUST-21: a directory the helper cannot pin itself to is refused rather than resolved

A relative directory is refused rather than resolved against anything, since there is no directory
it could be relative to that a person named. So is one reached through a link: the place a link
leads to is not the place somebody opened, and following one would answer a question about a
directory with bytes from another. The refusal is the whole answer: a directory this cannot pin
itself to gets no walk, not a walk from somewhere else.

**Why this is not the rule above.** These are the refusals a process can make reading its own
request, and neither is about where the request came from. They are what makes "pinned to a
directory" mean anything, the walk that keeps a read inside it being
[layering.md](layering.md)'s. They are also why a caller cannot read them as having answered
[TRUST-20](#TRUST-20), which asks about a directory those checks have nothing to say about.

`verified-by: bravebot_ui_files::main::a_root_that_is_not_an_absolute_path_is_refused`
`verified-by: bravebot_ui_files::main::a_symlink_replacing_the_root_or_leaf_is_refused`
`verified-by: bravebot_ui_files::main::traversal_nonregular_binary_and_oversized_reads_are_bounded`

<a id="TRUST-22"></a>
### TRUST-22: being handed such a directory grants nothing

It is not a rule in the map, so it neither trusts what is under it nor makes any of it reachable by
a turn: bytes a person read or wrote this way have not been vouched for, and a turn asking for the
same path is answered by whatever the map says about it. The map is where the question of what a
*turn* may read is settled, and this road does not reach it.

**Why the grant is nil.** The rules here are about what a turn may read, and the reason they are
worth having is that a turn's context is what an attacker is trying to reach. Bytes on a person's
screen are not in that context. Treating a read here as vouching would write standing rules about a
whole tree out of somebody looking at a file, which is the largest grant this document has
([TRUST-9](#TRUST-9)) issued for the smallest gesture. Writing there is the same: what a person
edited themselves is theirs, and a turn reading it later is a read like any other.

`verified-by: bravebot_cli::layering::the_ui_files_helper_starts_no_process`
`verified-by: by-construction (the helper is a process of its own that runs no command and speaks to no turn, so a byte it read reaches a screen and has no road into a turn's context: it holds no labelled value, mints no witness, and writes nothing the map is consulted about)`

## Keeping the answer to the startup question

The one record under `~/.bravebot` that decides what is trusted rather than whether somebody is
asked. Every other one ([tools/run.md](tools/run.md#RUN-19), [permissions.md](permissions.md#PERM-15))
stops a prompt appearing and leaves the labels alone. This one sets the label of every file in a
tree, which is why it is narrower than the answer it keeps.
[MEMORY-5](definition-memory.md#MEMORY-5) keeps a second, which can only take trust away: the paths
of definitions' memories a write left untrusted.

<a id="TRUST-23"></a>
### TRUST-23: a kept yes answers for later sessions started in that directory, or below the root of its git worktree

**Offered.** The yes at the question about the working directory keeps the answer, and no other
question does: not a directory a settings file named, not the rules a checkout proposed. The
terminal interface and the desktop interface read and write one record, under the name a turn
resolves the directory to, so a yes kept in either is honoured by the other and taken back from
either. A session in lines reads the same record, puts the same lines before its question, and keeps
a yes on the same terms ([cli.md](cli.md#CLI-14)). A line that is not yes there declines, and keeps
nothing. The local host puts the same lines and question on its own terminal about each workspace it
was given, before it starts a client, and keeps a yes on the same terms for the sessions it opens
there to honour ([local-host.md](local-host.md#HOST-1)).
A yes is kept only where the answer may be kept and later honoured: there is a state directory, the
working directory is not a filesystem root, not the user's home and not a directory holding it
(compared both as named and with links resolved, since `$HOME` is often named through a link the
working directory is resolved past), the filesystem says when the directory was made, and the
session is not incognito. One check decides that for every front end, so none keeps or honours an
answer another would refuse. The question says what the yes keeps, how far it reaches, how to take it
back, and the file it writes, since nobody can endorse a record they were not shown. Where the box is
too short for those lines they scroll below the keys, and `y` in the terminal interface is taken only
once they have all been on the screen in one draw; until then the row above the keys says why it does
nothing, or that they do not fit where they are taller than the box, and `n` still answers. The
desktop interface's question holds its yes to the same: the button that says yes, whether it reads
"Trust and remember" or "Trust for this session", takes no press until the directory, the rows saying
what each answer does and the row naming the file have been on screen, the directory being drawn in a
box that scrolls inside itself so that a long path cannot push those rows away, and "Don't trust"
answers at every draw. Until then the question says how many rows are left. Where
the yes may not be kept, the question says that the answer cannot be kept and that a session started
here later asks again, names no file, and `y` in the terminal interface trusts this session only and is taken at once; the desktop interface's yes
there waits on the rows it shows, as above. A no
writes nothing, and the question once answered offers nothing more. A paired device that answers through the local host is asked as where the yes may not be kept: its question names no file, and its yes trusts that session only and is never kept ([local-host.md](local-host.md#HOST-16)).

**Kept.** A yes writes the rule a yes writes, for this session, and appends one line to
`~/.bravebot/trusted/<key>.jsonl`, keyed as the other per-directory records are. The key is the
directory's path with every character outside letters, digits, `.` and `_` turned into `-`. A path
whose key would be longer than 200 bytes is cut there and ends in `-` and 32 hex digits of a digest of
the path's own bytes, so a key is at most 200 bytes, and two long directories that the turning into
`-` would join have two files. A key of up to 200 bytes is unchanged. The line names the
directory in full, which directory is at that path (when it was made and, where the platform has one,
its number on the volume), the session and when. A desktop session is named on its first turn, so a
line kept before one names no session, and nor does a line the local host keeps at startup; the name
decides nothing. A line that cannot be written
leaves the answer as a yes for this session, and the session says so and names the file. A yes to a
question that said confined lines run without asking ([RUN-5](tools/run.md#RUN-5)) also writes
`confined_lines`, and a line without it, as every line kept before the field is, says nothing of it: a session
it starts asks about every line until the person answers again, and the newest line for the directory decides.
An older build refuses a line holding a field it does not know, as it does for any such field, and asks.

**Honoured.** A later session started in that directory, fresh, by `/clear`, by a new session in the
desktop interface, by a session in lines, or by a resume or reopening whose record keeps no map, is
not asked. It starts from the rule a yes writes and from nothing else
([TRUST-6](#TRUST-6)), less the memories [MEMORY-5](definition-memory.md#MEMORY-5) keeps
untrusted, and says as it opens that it is trusting the directory because the person
trusted it, when, and how to be asked again. A session in lines has no `/forget-trust`, so
it names that command in the interface that draws, and the file holding the answer with the lines
naming the directory as what to delete, since a directory whose path is spelled alike shares the
file. A session started below the
directory is not asked either where that directory is the root of a git worktree: the nearest
directory above the session's, walking upward, that holds a `.git` entry (a directory or a file, so a
linked worktree and a submodule each end the walk at themselves) is the directory answered about. A
nested repository or a submodule is therefore below its own root and is asked unless it was answered
about itself, and a directory above the remembered one is asked, since an answer kept about
`~/projects` would otherwise answer for a session started in every repository cloned under it
later. Only whether the `.git` entry exists is read, never what is in it, and an entry whose
presence cannot be read leaves the session asked. The session starts from the rule a yes writes for
its own working directory and from nothing else, and says which directory the answer was kept about.
A directory below the root that was made after the answer is covered as one that arrived since is:
the person vouched for the root's tree as it grows, a copied tree included. A session started in the
remembered directory still trusts everything below it, what arrived since included, as a yes there
does. Only the directory that was answered about: one deleted and made again at the same path is
asked about, since a different clone at the same name is not what the person vouched for.

**Asked instead, whenever in doubt.** No state directory, a record that cannot be read, no line
about this directory, lines only about an earlier directory at this path, and a line about this
directory that this build cannot read all mean the question is put. The last is stricter than the
other records, which skip such a line: a later build narrows an entry by adding a field, and an older
one answering from it would be honouring an answer the newer one withdrew. A half-written line names
no directory and is skipped, a line cut inside a character included, so an answer written before it
still stands, and one kept after it starts a line of its own. The same refusals of a
root and of the home directory apply when reading, so a line written by hand is no way around them.

**What answers first.** A resume that brought its own map takes it (TRUST-6), and the mode that
asks about nothing answers before the record is read and never writes it (TRUST-7). A one-shot run
reads the record and writes none: it asks no question to keep an answer to, and `--trust-workspace`
([TRUST-26](#TRUST-26)) answers before the record is read. Where the record holds an answer that
settles a session here, about this directory or the root of its git worktree, the run opens
trusting this directory, as a session in lines does, and says so on stderr with
when it was kept and how to take it back. Where it holds none the run trusts nothing. In an
incognito session the record is read, as the other records are
([incognito.md](incognito.md#INCOG-5)), and a yes is not kept.

**Why.** See TRUST-6: a fresh yes already trusts whatever arrived since the last session, so asking
again only protects a person who reads the tree before pressing `y`, and a question answered daily
is not read. The narrowing is to what a yes could mean in that directory and not what it would
grant elsewhere: this directory, this one of the directories that has had that name, and the rule a
yes writes rather than everything the session went on to record.

`verified-by: bravebot_ui_bridge::device_listener::a_phones_trust_yes_holds_for_its_session_alone_and_stops_it_until_the_person_approves`
`verified-by: bravebot_agent::trusted::a_kept_answer_is_read_back_by_the_next_session_there`
`verified-by: bravebot_agent::trusted::an_answer_about_a_directory_with_a_very_long_path_is_kept_read_back_and_forgotten`
`verified-by: bravebot_agent::trusted::a_long_directory_is_not_answered_by_a_record_kept_for_another_long_directory`
`verified-by: bravebot_agent::home::a_path_of_any_length_has_a_key_that_fits_a_file_name`
`verified-by: bravebot_agent::home::a_path_whose_name_fits_keeps_it_and_the_next_byte_is_the_first_cut`
`verified-by: bravebot_agent::home::a_long_path_has_the_same_key_each_time`
`verified-by: bravebot_agent::home::the_key_of_a_long_path_is_a_fixed_string_the_session_review_script_also_pins`
`verified-by: bravebot_agent::home::two_long_paths_that_differ_only_late_have_two_keys`
`verified-by: bravebot_agent::home::long_paths_the_mangling_would_join_have_two_keys`
`verified-by: bravebot_agent::home::a_long_name_that_is_not_text_and_its_lossy_lookalike_have_two_keys`
`verified-by: bravebot_agent::home::the_key_of_a_long_path_can_name_a_file_and_a_directory`
`verified-by: bravebot_ui_bridge::remembered_trust::a_yes_about_a_directory_with_a_very_long_path_is_kept_and_forgotten`
`verified-by: bravebot_agent::trusted::an_answer_kept_before_the_question_said_so_does_not_say_so_until_answered_again`
`verified-by: bravebot_agent::trusted::an_answer_kept_about_one_directory_answers_for_no_other`
`verified-by: bravebot_agent::trusted::a_directory_sharing_a_key_with_another_is_not_answered_by_its_lines`
`verified-by: bravebot_agent::trusted::another_directory_at_the_same_path_is_asked_about`
`verified-by: bravebot_agent::trusted::a_directory_below_a_remembered_worktree_root_is_not_asked`
`verified-by: bravebot_agent::trusted::a_nested_repository_is_asked_about`
`verified-by: bravebot_agent::trusted::a_repository_made_again_asks_for_its_packages`
`verified-by: bravebot_agent::trusted::only_a_worktree_root_answers_for_what_is_below_it`
`verified-by: bravebot_agent::trusted::a_home_that_is_a_worktree_answers_for_nothing_below_it`
`verified-by: bravebot_ui_bridge::remembered_trust::a_remembered_worktree_root_answers_for_a_directory_below_it`
`verified-by: bravebot_cli::plain::a_remembered_worktree_root_settles_a_session_in_lines_below_it`
`verified-by: bravebot_agent::trusted::a_directory_removed_and_made_again_has_another_identity`
`verified-by: bravebot_agent::trusted::nothing_is_kept_about_a_directory_that_cannot_be_told_apart`
`verified-by: bravebot_agent::trusted::home_and_what_holds_it_are_never_remembered`
`verified-by: bravebot_agent::trusted::a_home_reached_through_a_link_is_still_never_remembered`
`verified-by: bravebot_agent::trusted::a_record_that_cannot_be_read_keeps_no_answer`
`verified-by: bravebot_agent::trusted::a_line_about_this_directory_this_build_cannot_read_stops_the_answer`
`verified-by: bravebot_agent::trusted::a_half_written_line_leaves_the_answer_before_it`
`verified-by: bravebot_agent::trusted::an_answer_kept_after_a_half_written_line_is_read_back`
`verified-by: bravebot_agent::trusted::a_line_cut_inside_a_character_is_skipped_like_any_half_written_line`
`verified-by: bravebot_agent::trusted::no_remembered_answer_is_read_about_the_home_or_what_holds_it`
`verified-by: bravebot_ui_bridge::remembered_trust::a_remembered_yes_settles_the_next_session_started_there`
`verified-by: bravebot_ui_bridge::remembered_trust::a_directory_named_another_way_shares_the_terminals_record`
`verified-by: bravebot_ui_bridge::remembered_trust::a_remembered_answer_answers_for_that_directory_alone`
`verified-by: bravebot_ui_bridge::remembered_trust::a_no_is_not_kept_and_the_next_session_asks`
`verified-by: bravebot_ui_bridge::remembered_trust::a_yes_is_written_once_and_an_unreadable_answer_answers_nothing`
`verified-by: bravebot_ui_bridge::remembered_trust::an_answer_that_cannot_be_kept_is_still_a_yes_for_this_session`
`verified-by: bravebot_ui_bridge::remembered_trust::a_resume_takes_its_own_map_before_a_kept_answer`
`verified-by: bravebot_agent::incognito::no_trusted_directory_is_written_down`
`verified-by: bravebot_agent::incognito::a_directory_an_earlier_session_kept_is_still_trusted`
`verified-by: bravebot_tui::app::tests::trust_paths::a_remembered_answer_settles_a_fresh_session`
`verified-by: bravebot_tui::app::tests::permissions::bypass_answers_before_a_remembered_answer_is_read`
`verified-by: bravebot_tui::app::tests::trust_paths::a_resume_starts_with_the_map_its_own_record_kept`
`verified-by: bravebot_cli::plain::a_remembered_answer_settles_a_session_in_lines_without_asking`
`verified-by: bravebot_cli::plain::a_yes_in_lines_is_kept_and_settles_the_next_session_without_asking`
`verified-by: bravebot_cli::plain::a_no_or_the_end_of_the_input_in_lines_keeps_nothing`
`verified-by: bravebot_cli::plain::the_question_in_lines_names_the_file_a_yes_is_kept_in`
`verified-by: bravebot_cli::plain::a_yes_in_lines_where_nothing_can_be_kept_trusts_the_session_only_and_says_so`
`verified-by: bravebot_cli::plain::a_yes_in_lines_whose_record_cannot_be_written_trusts_the_session_only_and_says_so`
`verified-by: bravebot_cli::plain::the_mode_that_asks_about_nothing_is_not_asked_about_the_directory`
`verified-by: bravebot_cli::main::a_kept_answer_trusts_a_one_shot_run_there_and_says_so`
`verified-by: bravebot_cli::main::a_kept_answer_about_another_directory_trusts_a_one_shot_run_nowhere`
`verified-by: bravebot_cli::main::a_kept_answer_about_the_repository_root_trusts_a_one_shot_run_in_a_package`
`verified-by: bravebot_cli::running::a_one_shot_run_in_a_directory_with_a_kept_answer_reads_a_project_file_as_trusted`
`verified-by: bravebot_tui::app::tests::trust_paths::a_yes_is_kept_and_the_next_session_there_is_not_asked`
`verified-by: bravebot_tui::app::tests::trust_paths::a_no_is_not_kept_and_the_next_session_there_is_asked`
`verified-by: bravebot_tui::app::tests::trust_paths::a_yes_the_record_refuses_says_so_and_a_yes_with_no_record_says_nothing`
`verified-by: bravebot_agent::trusted::a_yes_is_written_and_read_back_by_the_next_session_there`
`verified-by: bravebot_agent::trusted::a_no_and_a_yes_with_no_record_write_nothing`
`verified-by: bravebot_agent::trusted::a_yes_that_cannot_be_written_says_so`
`verified-by: bravebot_agent::incognito::a_yes_is_offered_no_record_to_be_kept_in`
`verified-by: bravebot_tui::trust_prompt::the_prompt_that_keeps_a_yes_names_the_record_it_writes`
`verified-by: bravebot_tui::trust_prompt::y_trusts_nothing_until_the_record_it_keeps_has_been_on_the_screen`
`verified-by: bravebot_tui::trust_prompt::the_prompt_that_cannot_keep_a_yes_says_so`
`verified-by: bravebot_tui::trust_prompt::a_question_that_cannot_keep_a_yes_takes_y_at_every_scroll`
`verified-by: bravebot_tui::trust_prompt::the_hint_says_when_no_scroll_can_show_what_a_key_waits_for`
`verified-by: bravebot_tui::trust_prompt::the_keys_stay_on_screen_when_the_offer_lengthens_the_question`
`verified-by: bravebot_tui::trust_prompt::a_tiny_terminal_offering_to_remember_still_renders`
`verified-by: by-construction (the desktop window is not a crate this workspace compiles; ui/scripts/shown-name.test.mjs renders the startup question through react-dom and asserts the directory, the rows saying what an answer does and the row naming the file are marked as deciding, that the yes is held shut under both of its labels and the no under neither, and that a directory of three 255-character components is drawn in a box that scrolls; ui/scripts/shown.test.mjs pins the rules of the count that question shares with the cards (it opens once every row has been wholly in view, starts again on a change of width and stays shut before anything is measured); ui/scripts/drive-shown.mjs asks it in the real window at 900x560 and checks that the yes is refused until those rows have been on screen; ui/scripts/drive-remembered-trust.mjs checks, for a directory of three 255-character components, that a record holding confined_lines is written only for a yes given after the sentence was on screen; both drivers are run by hand and not by make check-ui)`

<a id="TRUST-24"></a>
### TRUST-24: a kept answer is shown with the session's rules and taken back where they are

`/status` in the terminal interface, and the permissions a desktop session lists, say that a later
session started in the working directory will trust it without asking, when the person trusted
it, the file it is kept in and how to withdraw it. Where the answer was kept about the root
of the git worktree around the directory ([TRUST-23](#TRUST-23)), they name that root. The record is
read when the report is drawn rather than when the session began, since it belongs to every session
in the directory. Nothing is said where nothing is kept.

`/forget-trust`, or forgetting it from the desktop's list, removes every line kept about the working
directory and, where the answer settling it was kept about the root of the git worktree around it, every
line kept about that root, and names the root, whichever directory was at the path when each was written and whether or not this build
can read the rest of it, and leaves every line about another directory as it found it. A file left
empty is removed. The next session started there asks; this one keeps the map it has, and `/clear`
or a new desktop session starts one that asks. With nothing kept it says so rather than claiming to
have withdrawn anything. In an incognito session it writes nothing, and names the file so the person
can remove it themselves.

**Why every line, and not only the one that answers now.** A person taking the answer back means
the name. A line left about an earlier directory at the path would be read by nothing today, and
the file would still say they had vouched for it.

`verified-by: bravebot_tui::status::the_report_says_a_directory_is_trusted_by_a_remembered_answer`
`verified-by: bravebot_tui::app::tests::trust_paths::forgetting_trust_makes_the_next_session_here_ask`
`verified-by: bravebot_tui::app::tests::trust_paths::forgetting_trust_where_nothing_is_kept_says_so`
`verified-by: bravebot_tui::app::tests::trust_paths::forgetting_trust_below_a_remembered_root_takes_the_roots_answer_back`
`verified-by: bravebot_tui::status::the_report_names_the_root_whose_remembered_answer_settles_the_directory`
`verified-by: bravebot_ui_bridge::remembered_trust::a_remembered_worktree_root_answers_for_a_directory_below_it`
`verified-by: bravebot_ui_bridge::remembered_trust::forgetting_a_remembered_answer_makes_the_next_session_there_ask`
`verified-by: bravebot_ui_bridge::remembered_trust::a_remembered_yes_settles_the_next_session_started_there`
`verified-by: bravebot_agent::trusted::forgetting_removes_this_directorys_answers_and_keeps_the_rest`
`verified-by: bravebot_agent::trusted::forgetting_the_last_answer_removes_the_file`
`verified-by: bravebot_agent::trusted::a_line_cut_inside_a_character_is_skipped_like_any_half_written_line`
`verified-by: by-construction (the desktop renderer is not a crate this workspace compiles, so the permissions list is pinned instead by ui/scripts/remembered-trust-list.test.mjs, which renders the real list row through react-dom and asserts that it gives when the answer was kept, from the time the bridge sends, the file it is kept in, the git worktree root where the answer was kept about one (and no root where it was not) and a Forget button; make check-ui and the Front end CI job both run it, and the governs list above holds the file to existing)`

## Trusting the directory of a run nobody is watching

<a id="TRUST-26"></a>
### TRUST-26: `--trust-workspace` gives a one-shot run the map a yes to the startup question writes, with the directories `--add-dir` opens

`--trust-workspace` on the command line of a one-shot run starts it from the rule a yes writes
([TRUST-7](#TRUST-7)): the working directory and everything beneath it. Each directory `--add-dir`
opens is trusted with it, by the rule `/add-dir` records ([TRUST-9](#TRUST-9)), as in any one-shot
run whose map trusts its working directory, a run a kept answer trusts ([TRUST-23](#TRUST-23))
included ([CLI-11](cli.md#CLI-11)). Nothing else is trusted, and nothing is
written: no line is added under `~/.bravebot/trusted`. A run carrying on an earlier session
([CLI-25](cli.md#CLI-25)) keeps the map that session recorded and adds the rule to it. Given twice
it is given once.

It is read from the command line and from nothing else: no settings file, environment variable or
file in the directory carries it, so a checkout cannot turn it on for the person who runs a task
there. A path the run writes with untrusted content is still marked untrusted when it is written
([TRUST-4](#TRUST-4)), so what the run fetched and wrote is not read back as trusted.

**Why.** Nobody can be asked in a run nobody is watching, and an empty map quarantines every file in
the project, so the planner reads project files only through a processor or a file named with
`--file`. [CLI-1](cli.md#CLI-1) refuses to answer in a person's place. A flag the person typed is not
an answer in their place: it is the answer, given before the run and for the one run, as
`--dangerously-skip-permissions` is, and it grants trust alone, approving no effect.

`verified-by: bravebot_cli::main::a_flagged_run_trusts_its_directory_and_nothing_outside_it`
`verified-by: bravebot_cli::main::a_flagged_run_writes_no_record_and_says_nothing`
`verified-by: bravebot_cli::main::the_workspace_flag_is_read_from_the_command_line_and_may_repeat`
`verified-by: bravebot_cli::running::a_run_given_the_workspace_flag_reads_a_project_file_as_trusted_and_writes_no_record`
`verified-by: bravebot_cli::running::a_continued_run_given_the_workspace_flag_reads_a_project_file_as_trusted`
`verified-by: bravebot_cli::running::a_run_without_the_workspace_flag_reads_a_project_file_quarantined`
`verified-by: bravebot_cli::main::a_trusted_run_trusts_the_directories_the_command_line_opened_and_nothing_beside_them`
`verified-by: bravebot_cli::running::a_run_given_the_workspace_flag_reads_a_file_in_an_added_directory_as_trusted`

## What a killed session leaves

<a id="TRUST-25"></a>
### TRUST-25: a session opening removes the directories killed sessions left

On Unix a session holds a lock on its own directory for as long as it runs, and opening a session
removes every directory in the account's directory for them ([TRUST-14](#TRUST-14)) that nothing
holds, whose name is one this build gives, and that is this account's at mode `0700`. A start that
made the account's directory removes such directories that stand directly in the system temporary
directory as well, once. A directory reaches that mode only once
its lock is held, so one still being made is left, and a program a session starts does not inherit
the lock. A link under such a name is judged as a link rather than as what it points at. A local MCP
server's home is removed on the same terms. On Windows nothing is removed.
On Unix, [CHECKOUT-16](checkouts.md#CHECKOUT-16) sweeps delegates' checkouts under
the state directory with a lock of the same kind, taken as each is created, removing one that no
session record for its workspace lists and no running session holds. It takes only a directory
named `c` and digits, not a link, owned by the account that owns `checkouts/<key>` and at the mode
a claimed checkout is left at, and it leaves every other name and every one it cannot lock. The
directory of the checkouts a session with no state directory made
([CHECKOUT-6](checkouts.md#CHECKOUT-6)) is one of the directories this build names, so a killed
session's is removed whole, with whatever of its checkouts was left.

A session waits a second at most for its own directory's lock. One that cannot have it by then, or
on a file system that refuses a lock on a directory, keeps its directory at `1700`, which is as
private as `0700` and a mode the sweep leaves. The removal runs beside the opening session rather
than ahead of it.

**Why.** Removal as a session closes ([TRUST-15](#TRUST-15)) covers a session that closes. One
killed outright leaves its directory and everything written in it, and nothing else knows the
directory is there. The names are unrelated to each other precisely so that concurrent sessions
cannot collide ([TRUST-14](#TRUST-14)), so a name cannot tell a leftover from the directory of a
session running beside this one. A lock can, because the kernel lets go of it when the process ends,
however it ends. It is taken on the directory itself rather than on a file beside it, so a session is
still given an empty directory and there is nothing further to remove.

The owner and the mode keep the sweep to what a session of this account made. A directory another
account made is theirs however it is named, and on Linux the temporary directory is one every
account can create a name in. A name the sweep does not give could be a person's own or a test's, so
it is left however much it resembles one.

A directory under this build's names that stands directly in the temporary directory is out of reach
of a sweep of the account's directory, and nothing else removes it, so it is looked for once, by the
start that makes the account's directory. Looking for it at every start would read the whole
temporary directory each time, which costs what the account's directory is there to save
([TRUST-14](#TRUST-14)).

A build from before the lock names its directories `scratch` and `mcp` and holds nothing on them,
so to this build one still running would look exactly like a leftover. Naming this build's `session`
and `server` is what keeps a session opened just after an upgrade from removing the directory of
one opened just before it.

The lock is tried for a second rather than waited on. What holds a new directory's lock for a moment
is another session's sweep checking it, and that is waited out; what holds it longer is not a sweep,
and a session that waited on it would open when the holder pleased. Going without a directory
instead is what every session on NFS would then pay, since Linux's NFS client takes this lock as one
that needs the directory open for writing, which a directory never is. At `1700` the directory
stays its owner's alone and outside what the sweep takes, so an unclaimed one costs only the disk it
keeps if its session is killed. The removal has a thread of its own because a leftover can be as
large as whatever a turn unpacked there, and nothing in the opening session needs it gone first.

`verified-by: bravebot_agent::scratch::a_session_opening_removes_what_a_killed_one_left`
`verified-by: bravebot_agent::scratch::the_temporary_directory_is_swept_once_and_then_only_the_accounts_own`
`verified-by: bravebot_agent::scratch::a_directory_nothing_holds_is_taken_for_a_leftover`
`verified-by: bravebot_agent::scratch::a_checkouts_directory_nothing_holds_is_taken_for_a_leftover`
`verified-by: bravebot_agent::scratch::a_half_removed_checkouts_directory_is_taken_for_a_leftover`
`verified-by: bravebot_agent::scratch::a_live_sessions_directory_is_left_alone`
`verified-by: bravebot_agent::scratch::a_directory_still_being_made_is_left_alone`
`verified-by: bravebot_agent::scratch::another_accounts_directory_is_left_alone`
`verified-by: bravebot_agent::scratch::a_link_under_the_name_is_left_alone`
`verified-by: bravebot_agent::scratch::a_name_this_build_does_not_give_is_left_alone`
`verified-by: bravebot_agent::scratch::a_program_a_session_starts_does_not_hold_its_directory`
`verified-by: bravebot_agent::scratch::a_claim_held_for_a_moment_is_waited_out`
`verified-by: bravebot_agent::scratch::a_claim_held_by_something_else_does_not_stall_the_session`
`verified-by: bravebot_agent::scratch::a_file_system_that_refuses_the_lock_neither_fails_nor_stalls_the_session`
`verified-by: bravebot_agent::scratch::a_directory_waiting_on_its_lock_is_not_yet_at_the_mode_a_sweep_takes`
`verified-by: bravebot_agent::scratch::the_removal_of_leftovers_runs_beside_the_opening_session_and_not_ahead_of_it`
`verified-by: bravebot_agent::scratch::on_windows_nothing_a_killed_session_left_is_removed`
`verified-by: bravebot_agent::git::the_sweep_takes_only_an_unlisted_checkout_nobody_holds`
`verified-by: bravebot_agent::workspace::a_sweep_leaves_the_checkouts_a_session_made_or_took_back`
`verified-by: bravebot_tui::sessions::the_opening_sweep_leaves_a_checkout_a_record_lists_and_removes_the_other`
`verified-by: bravebot_ui_bridge::checkouts::a_checkout_stays_locked_between_turns`

## Known costs

Accepted deliberately. Do not "fix" one without changing this spec first.

- **A read, a write and a listing follow a link swapped in after the resolve, on Windows.** On
  Unix the driver's reads, writes and listings of the working directory open each directory on the
  way from the one above it without following a link: `read_file` and the labelled read, a survey,
  a peek, a reference image, an attachment, the files `repo_map` reads, a search, the `write_file`
  write and a streamed write, the `list_files` walk, and the walk a status makes of the working
  tree. A directory replaced by a link after the resolve is refused ([TRUST-10](#TRUST-10),
  [LIST-6](tools/list-files.md#LIST-6), [GIT-8](tools/read-git.md#GIT-8)). On Windows these go by
  path, and such a link is followed; a listing says so in its result. On Unix the git object store and the ref store are the
  exceptions, and both are opened by path. The pack, index and loose-object files under
  `.git/objects` are opened by path, so a link swapped in there is followed (#5532). Loose refs
  and `packed-refs` are read by path through gix_ref's file store, so a link swapped in under
  `.git/refs` or for `packed-refs` after the survey is followed (#5533). Both are listed in
  [read-git.md](tools/read-git.md) Known costs. A hard link to a file outside is read on every
  platform by each of these reads, since a hard link is the file and the resolve cannot tell it
  from one made inside ([TRUST-4](#TRUST-4) looks up its other names). The two reads of a checkout
  are the exception on Unix: [CHECKOUT-14](checkouts.md#CHECKOUT-14) and
  [CHECKOUT-23](checkouts.md#CHECKOUT-23) refuse a file with more than one hard link from the link
  count of the file they opened, and still read it on Windows. On Unix a write over a hard link to
  a file outside leaves the file outside as it was: a write in place is refused from the link
  count of the file opened, and a staged write puts a new file at the name
  ([WRITE-10](tools/write-file.md#WRITE-10)). On Windows the standard library gives no link count,
  so a write, a put back and a rewind follow the hard link and change the file outside.
- **A put back writes, removes and reads by path on Windows.** On Unix a rewind and a `/hunks` put
  back write, remove and read the file from a descriptor held on its directory, opened with no
  link at any component, so a directory replaced by a link after the confinement is refused
  ([TRUST-10](#TRUST-10)). On Windows the file is written, removed and read by path, and such a
  link is followed to wherever it leads.
- **A fresh session forgets what an earlier one poisoned.** The rule that untrusted data marks
  its destination untrusted holds within a session and
  across a resume of it. Across a fresh start it cannot, because the map it was recorded in is
  gone, so a file one session marked untrusted is read as trusted by the next session that vouches
  for the directory. The alternative is a per-directory map, which is a directory that trusts
  itself. If a file holds content you do not trust, the answer is to say no to the directory, or
  to not leave it there. A definition's memory is the exception
  [MEMORY-5](definition-memory.md#MEMORY-5) makes, since every later run under the definition is
  told to read it without anybody asking for it.
- **A file another process drops into a trusted directory is trusted.** TRUST-2 makes the rule
  about the path, so `npm install`, `git pull`, an editor, a background daemon, or a program the
  agent was allowed to run can all put a file inside a vouched-for tree and it will be read as
  trusted. TRUST-5 only fires on writes this system performs, so it never sees these.

  A redirection is the one exception: the harness opens that file itself, so what a line writes
  through `>` or `>>` is recorded
  ([tools/command-line.md](tools/command-line.md#CMDLINE-5)), under every name the destination has
  ([TRUST-4](#TRUST-4)), which includes each name `Workspace::names_reached` gives (the spelling
  with each `..` taken out where no link is on the way, and the place the path lands), and with the
  keying cost every other write has (below). A trusted line that appends with `>>` through a `..`
  spelling leaves the file untrusted under every name it was entered under, which costs the person a
  vouch to trust it again. A file the program opens on its own, which
  is `cmd -o notes.txt` or anything a build writes, is not.

  A line started with `background: true`, and a line a person moved to the background, has no
  redirection ([RUN-15](tools/run.md#RUN-15), [RUN-25](tools/run.md#RUN-25)), so the harness opens no
  destination for it and enters no name of one. What such a line's programs write is the file a
  program opens on its own, which is the cost of the previous sentence and is not looked at under any
  name.

  `/export` is the other file this process opens itself. It is not recorded, because a rule recorded
  here is gone in a fresh session while the file stays. It is kept free of what a screen alone was
  shown instead ([SESSION-17](sessions.md#SESSION-17)), so reading it as trusted gives the planner
  nothing it was not already given.

  A line the sandbox holds in a directory whose yes said confined lines run without asking is asked
  about when a word of its argument list names a path the map holds untrusted ([RUN-5](tools/run.md#RUN-5)),
  so `cp fetched.md AGENTS.md` is shown first. A line the audited table proves read-only is not, and a line that names no such path in its argument list
  (`sh -c`, `python3 -c`, `make`) is not.

  This is not an oversight and cannot be closed by watching the filesystem: by the time anything
  noticed, the question would be whether to distrust a file the user may have created themselves,
  and asking that on every change would make the map useless. What vouching for a directory means
  is a standing statement about that place, not about a set of files.

  The practical consequence is worth saying plainly: trusting a directory trusts what lands in it,
  so a tree that a build or a dependency manager writes into is a tree you are vouching for
  ahead of time.

  A scratch directory raises how often this runs without changing what it is. Writing a file and
  reading it back is incidental in a project and is the whole purpose of the directory above, and
  `cmd -o` into it is the ordinary case there rather than the odd one, so the exception in the
  second paragraph covers less of the traffic than it does elsewhere. No rule about that would
  help, since the same writes to the same effect are available one directory up: it is the standing
  statement about the place, met more often.
- **A kept yes vouches for what arrived while nobody was asked.** A session started from a kept
  yes trusts its directory as a yes given at its start would (TRUST-23), so both costs
  above apply to it: what landed in the tree since is trusted, and what an earlier session marked
  untrusted is forgotten. What it loses beyond a yes is the question itself, the moment a person who
  has just pulled a branch or added a dependency might have answered `n`. The line the session opens
  with, `/status` and `/forget-trust` are what is left of it. A one-shot run in the directory is
  the same case without even the opening line on a screen, so it says the same on stderr. Keeping the paths earlier sessions
  marked untrusted beside the answer would close the second half, and is not built.
  [MEMORY-5](definition-memory.md#MEMORY-5) keeps it for definitions' memories alone.
- **A directory is told from the one before it at the same path by what the filesystem keeps.**
  Where the filesystem does not say when a directory was made, a yes is not kept and every session
  there is asked, as before. Linux gives a freed number to the next directory made, so there the
  time alone tells a replacement apart, which holds because it was made after the answer and
  nobody can set it. Where the platform gives a directory no number on the volume, which is Windows,
  the time is all there is, and it is one the owner can set and NTFS can carry over (tunnelling) to
  a name made again within seconds of being removed, so a clone deleted and replaced that quickly
  there is taken for the one answered about.
- **A directory whose key is longer than 200 bytes loses its earlier records.** A key longer
  than 200 bytes is cut and ends in a digest ([TRUST-23](#TRUST-23)), including a key of up to 255
  bytes that a file system took whole before. For such a directory the earlier kept answer, granted
  rules, remembered command lines, findings, untrusted paths, checkout record and session directory
  filed under the longer key are not found under the new name. Its startup question is asked again
  and its earlier sessions are not listed there. Nothing migrates them.
- **Withdrawing can lose an answer being kept at the same moment.** `/forget-trust` reads the record
  and writes back what is left, so a line another session appends to the same file in between goes
  with the lines withdrawn. That directory is asked about next time, which is the direction every
  other failure of the record takes.
- **What a killed session left stays until the next one opens, and on Windows for good.** The
  Windows lock is `LockFileEx`, which nothing here reaches, so the sweep is Unix's and a Windows
  temporary directory leans on the platform's own cleaner. A directory a build from before the lock
  left is never taken on any platform, since its name is one the sweep does not give
  ([TRUST-25](#TRUST-25)).
- **Some of what a killed session left is never taken.** The sweep takes a directory at `0700`
  alone. One whose session was killed between making it and locking it is at the mode a directory
  still being made has, and empty, since nothing had been given its name yet. One whose lock could
  not be had is at `1700` ([TRUST-25](#TRUST-25)), and one whose mode a turn changed is at whatever
  the turn set. Each stays until somebody removes it.
- **A lock is seen only by the machine that took it.** Where the temporary directory is shared
  with another machine, a virtual one included, through a mount that keeps its locks to itself, a
  session there can take a live session's directory here for a leftover and remove what is in it.
  A temporary directory is ordinarily the machine's own.
- **Intermediate files stay until the session ends.** Scratch writes record incomplete undo
  coverage (TRUST-19); later turns can read those files under the current file decisions. Keeping their
  bytes for undo would spend the budget intended for project files.
- **Confinement does not keep a program out of the session's directory.** A program that cannot
  open a temporary file fails outright, so the base of a `run` profile names the system temporary
  directory for reading and writing ([sandboxing.md](sandboxing.md)), and TRUST-14 puts this
  session's directory inside it. Narrowing that row to this one directory is not available, since
  it leaves a compiler or a package manager nowhere to write a temporary file of its own. So a
  confined stage reads what a turn left here without its plan naming the path, and a file it
  writes here is answered by what was said about the workspace (TRUST-16). What keeps TRUST-16's
  grounds standing after the first instant is the ownership and the mode, and neither tells a
  program this session started from the session itself. A program `run` starts on Linux and macOS
  is confined ([SANDBOX-17](sandboxing.md#SANDBOX-17)), and this row is in its profile.
- **Confinement is decided before an operation runs, not while it runs.** Where a path lands is
  worked out by resolving it, and the operation happens after that, so a component that is a
  directory when it is resolved and a symlink when the file is opened carries the bytes with it.
  Closing that needs every component opened in turn with link-following refused, which is a
  different walk from the one that answers where a path goes. A tree already arranged to escape is
  refused; one rearranged inside that window is not.
- **A rule is keyed on the name, and a file's other names are found when it is read or written.**
  Confinement resolves a path to where it lands, but the record is written and read under the name
  the operation used below the open directory that name reaches. Rules can name paths that do not
  exist yet and directory prefixes, which have no identity to key on, so the record stays keyed on
  the name. A read, a write and the writer reservation therefore ask the map under every other
  name the file has as well: where a symlink lands, its hard links, and its spelling under another
  open directory that is the same directory (TRUST-4). `/add-dir` refuses to open a second path to
  a tree that is already open (TRUST-9). What remains a cost:
  - Where the other names cannot be found, the file reads as untrusted, which costs a question
    and never trust. That is a walk that stops at the search cap, a directory that cannot be
    listed, an entry of a directory that cannot be read, typed or stated, and a name that is not
    UTF-8. A write to a file with several links whose other names cannot be found asks, and is
    protected ([PERM-9](permissions.md#PERM-9)), since a name the walk missed may be the one a rule
    is about.
  - Windows has no hard link or second-path lookup, because the file index is not in the standard
    library. A hard link, a junction or a second path to a tree is still two names there, and a
    rule about one does not reach the other.
  - A second path made after the session opened the first, such as a mount, is found only when the
    directory it reaches is open under both names. A bind mount or a firmlink of a sub-directory of
    an open tree is not caught when it is opened, because the refusal compares whole directories,
    so a file under it has two names there.
  - The operands of a `run` line that is read-proven are asked about under every name the file
    has, as a read is ([CMDLINE-8](command-line.md)): the label is the weakest answer over the
    spelling, the root-relative form and the other names the caller found, and an operand whose
    lookup did not finish is untrusted. The words of a line the sandbox holds are asked about the
    same way before the directory's yes answers it ([RUN-5](tools/run.md#RUN-5)), unless the line is
    read-proven, which is not asked about its words: the answer is the weakest over the same names, and a word whose lookup did
    not finish makes the line ask. The lookup is of the operand itself. A directory operand
    is looked up as a directory, and a hard link to a file beneath it is not found, so a
    recursive `grep` or `wc` over a directory reaches such a file under the name the directory
    walk gives it. That is a cost in the label of a result and is not tested.
    Verified by `an_audited_line_reading_another_name_of_a_distrusted_file_is_asked_about`
    (crates/agent/tests/turn.rs: a hard link and a symbolic link to a distrusted file are asked
    about, a single file and a hard link pair no rule is about are not, and the test fails with
    the lookup disabled) and `an_operand_is_labelled_by_every_name_the_caller_found_and_fails_closed`
    (crates/core/src/policy.rs: other name under a distrusted rule, unfinished lookup, and an
    operand left out are each untrusted, with two controls). The words of a held line are verified
    by `a_held_line_is_asked_about_every_name_of_a_word_and_fails_closed` and
    `a_held_recursive_copy_of_a_directory_holding_an_untrusted_file_asks` (crates/core/src/policy.rs).
  - `read_git` asks under every name of the repository's directory, with `/.git` after each for
    `.git` and, for a status, as a subtree for the tree ([GIT-2](tools/read-git.md#GIT-2),
    [GIT-11](tools/read-git.md#GIT-11)), and under every name of each path an answer showed
    ([GIT-3](tools/read-git.md#GIT-3)), through `Policy::trusts_beneath_under_names` and
    `Policy::observe_repository_under_names`, in the capture that labels the answer. The names of
    `.git` are those of the repository's directory with `/.git` after them, so a link or a hard link
    made inside `.git` is not looked up as a name of its own, and a file that exists only in a
    commit has no other name to look up. A path of a delegate's checkout that a history answer is
    also labelled by is asked under the name the driver recorded it by alone
    ([CHECKOUT-12](checkouts.md#CHECKOUT-12)). A repository whose `.git` has a link inside it that a
    read follows is declined whole ([GIT-8](tools/read-git.md#GIT-8)).
  - The lookup of a spelling under a second path to an open tree is the one a read and a write use
    (`bravebot_agent::workspace::a_name_is_respelled_under_each_open_directory_that_is_the_same_directory`),
    and no test opens a second path to a tree and then runs `read_git`, a rewind, a `/hunks` put back
    or `make_checkout` through it. Those four ask under the spelling too, through the same function,
    and that is not pinned for them.
- **A refusal reaches a name the volume may hold apart, and a vouch does not lift it.** The round
  trip TRUST-4 closes requires that a file marked untrusted under one spelling is not read back as
  trusted under another, so a refusal is about every canonically equivalent spelling of its name
  (TRUST-2), because the volume cannot be asked whether it opens them as one file. Where it holds
  them apart, such as a Linux filesystem without `casefold`, refusing `cafe` with a combining
  accent also refuses the precomposed name, which is a second file there, and the person is asked
  about it. Trusting that second name does not help, whether by a vouch or by a trusted write that
  completes: the weakest rule among equivalent spellings decides each, as it does for case
  variants, so the refusal stays in force until a vouch replaces it under the spelling it was
  written about.
- **A share has no key, so a directory on one cannot be opened by name.** Every rule is keyed
  under a `/`-spelled name (TRUST-18). A drive letter has one, and so does this machine's own share
  of one (`\\localhost\C$\x`, `localhost.`, and any address in `127.0.0.0/8` such as
  `\\127.0.0.1\C$\x`). A share on any other host and a device path
  do not. The machine's own host name (`\\MYPC\C$\x`), its own address on a network interface
  and an `ipv6-literal.net` name for `::1` are not known to the crate that spells
  a name, so a name through any of them is a share on another host here and a deny rule about the file does
  not reach it. `/add-dir` and `/cd` refuse a network path from its text before it is resolved, so no call
  reaches the host it names, and a resolved path on either that has no key. Admitting one would key its rule under a
  name read as a path inside the project, where the answer given about the project at startup
  covers every file in it. A person's typed `\\localhost\C$\work` is not refused as a network path and
  is resolved, so on Windows it is opened as the drive path it names, while the same name in
  `additionalDirectories` is refused. A drive letter that the machine maps to a share cannot be told
  from its text, so `Z:\x` on a mapped drive is resolved and may connect to the host the drive maps to.
  The `directory` a window client names in a request (`session.new`, `session.stats`,
  `session.import` and the others) is the project a person picked, and the bridge resolves it
  without reading the name first, so a network path there is resolved. Two names that refusal does not reach are read that way anyway. A
  working directory on a share is not opened through a door, so nothing refuses it, and its rules
  reach only each other. And a path on a share that no open directory holds, such as one a `run`
  line writes to, is asked about under the project, so the answer about the project decides a
  file it does not decide on a drive letter. Giving a share a key is what closes both.
- **A recorded rule is about the name it is stored under, and the record does not say which file
  it was written for.** A session record keeps each rule under the name spelled relative to the
  working directory (TRUST-2). A record that holds a name without the whitespace its file had
  applies the rule to the name without the whitespace, and resuming cannot correct it. A record
  this build writes keeps names as written. A person who wants a resumed session without such a
  rule starts a new one.
- **A trust reaches names NTFS holds apart from the name it was written about.** A map told the
  volume folds case compares a trust by `fold_simple`, which joins `ſ` (U+017F) with `s`, `ı`
  (U+0131) with `i` and the Kelvin sign (U+212A) with `k`. APFS opens those as the ASCII letter and
  NTFS does not, so on NTFS `src/a.md` and `ſrc/a.md` are two files and a trust written for the
  first decides the second, which nobody was asked about. On a Windows host (Windows 11
  build 26200, NTFS, measured by the tests named below) the volume opens no character outside
  ASCII as an ASCII letter and joins 973 pairs of
  characters below U+10000 (1,946 characters, each in one pair only). Every one of them is joined by
  `fold_simple` and by `fold_case`, so a refusal reaches each name the volume joins and the
  direction that withholds trust has no gap. The other direction is the cost: below U+10000 the
  fold joins 268 pairs the volume holds apart. Six have an ASCII letter (the three characters, each
  with the upper and the lower case of its letter) and 262 are between other characters, among them the Greek
  variant forms (`ϐ`, `ϑ`, `ϕ`, `ϖ`, `ϰ`, `ϱ`, `ϵ`, `ς` with their letters), Georgian Mtavruli
  against Mkhedruli, Cherokee, Cyrillic Extended, Latin Extended letters such as `ɒ` and `Ɒ`, the Angstrom sign with `Å`, the micro sign with the Greek mu, and `ß` with
  `ẞ`. A character above U+FFFF was not asked about. The table is the volume's, so it follows the
  Windows version that formatted it.

  The cost is accepted and the fold is not narrowed. Leaving the three characters apart fixes 6 of
  the 268 pairs, still joins the 262 others, and stops a trust of `src/a.md` from covering
  `ſrc/a.md` on APFS, where both are one file. Leaving every non-ASCII letter apart for a trust,
  which is the narrowest fold, stops a trust of `Café.md` from covering `CAFÉ.md` on APFS and on
  NTFS, where both are one file, and so adds a question for every non-ASCII name that is spelled in
  two cases. It needs a second fold beside `fold_simple`, which `Name::is`,
  `copy_beneath`, `withdraw_beneath` and the permission rule's `fold` all call, and a change to
  `key_step_allowed` and to the functions `make check-security` reads. The map is told whether the
  volume folds case and not which volume it is, so no narrower reading is available for NTFS
  alone. A person who keeps a file named with one of these characters beside a file named with the
  ASCII letter, in a tree where only the ASCII-named file was vouched for, is not asked about the
  other file on NTFS. The `allow` list of the permission rules reads a path through the same fold, so
  `Edit(src/a.md)` also grants `ſrc/a.md` there. A map that does not fold case, and one that could
  not ask the volume, does not join them. A refusal recorded under either spelling decides both,
  since the weakest rule among the spellings of a name decides each. On NTFS that refusal reaches a
  name the volume does not open as that file (a distrust of `src/a.md` also refuses `ſrc/a.md`),
  which costs a question and never a grant, as TRUST-2 accepts for every refusal. A reader who wants
  the other reading changes `fold_simple` for a trust in `crates/core/src/trust.rs` and this entry,
  the `Long s` row of TRUST-2 and the tests named below in the same commit.

  Pinned on Windows by `bravebot_agent::trust_fold_volume::a_trust_for_one_name_labels_a_file_ntfs_holds_apart_from_it_as_trusted`
  (a file under each lookalike, made on the volume, is read as trusted after a trust of the ASCII
  name), `bravebot_agent::trust_fold_volume::the_trust_fold_joins_exactly_three_non_ascii_characters_with_ascii_letters_ntfs_holds_apart`
  (the ASCII pairs the fold joins and the volume does not are these six and no other, and the volume
  opens none as an ASCII letter) and `bravebot_agent::trust_fold_volume::a_refusal_about_one_name_decides_every_name_ntfs_joins_with_it`
  (a distrust of one of the 1,946 characters the volume joins decides the other, in both orders),
  and on every host by `bravebot_core::trust::a_trust_reaches_the_names_the_simple_fold_joins_and_a_refusal_under_them_wins`.
  CI runs the three Windows tests in the `Awkward names on Windows` job. The probe is
  `crates/agent/test-support/volume_folds.rs`, shared with `program_word_fold`.
