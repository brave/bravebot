# Reviewing for the rule

Everything here is predicated on one statement: **in every session, untrusted content never enters the driver's
context or the planner's, unless the person turned quarantine off in their own
`~/.bravebot/settings.json` before the session started** ([QUARANTINE](../specs/quarantine-off.md)). The *planner* is the model deciding what to do next. The *driver* is
this Rust code, meaning `bravebot-core` and `bravebot-agent` both. Both halves are stated as
clauses in [specs/labels.md](../specs/labels.md).

The subtle violations look like safety features, which is what makes them hard to spot. Four
things to look for in a diff:

**1. A branch on untrusted bytes.** The driver may carry untrusted content and hand it to an
effect. It may not branch on it: no `if`, `match`, comparison, or early return whose condition
derives from untrusted bytes.

```rust
// WRONG: the driver decided whether to write, from untrusted bytes.
let text = contents.declassify(&proof);
if text.matches(old).count() > 1 {
    return "error: ambiguous";
}
```

That reads like a careful refusal. It is a decision taken from bytes an attacker may have written,
and the specs refuse it: a decision may be taken only from trusted content. The right move is `Policy::read_trusted_content`, which hands over the
bytes when they are trusted and refuses otherwise, so the untrusted case cannot be taken by
accident.

**2. The same branch, moved into the kernel.** `bravebot-core` is the driver too, so relocating a
decision is not removing it. "It is only for a message to the model" does not help either, because
a message to the model *is* the planner's context.

**3. A `declassify` outside the gates.** A witness is not permission to inspect. Minting one
records that bytes moved somewhere they were already allowed to go: a filesystem write, an HTTP
body, or a person's screen. Each of those has a gate of its own, `Policy::present`,
`Policy::render_in_place` and `Policy::read_trusted_content`, and the planner's own arguments
have `Policy::read_planner_argument`. The planner's own path for a read has
`Policy::promote_confined_read` and the reference name it types has `Policy::accept_reference`:
each assumes the argument it is handed is the planner's own and cannot tell it from bytes a server
sent. A processor's answer that a crate outside the driver reads for
one number has `Policy::read_a_number`. A reshape that reads two pieces of content at once, which
a diff is, goes through `Policy::render_pair_in_place`: the same gate, taking the taint of both
rather than one side's label. The planner's own strings that go to a model or a check have
`Policy::before_advice`, `Policy::before_processor`, `Policy::before_chooser` and
`Policy::before_vetting`: each releases the string whatever its label and decides nothing from it.
`Policy::before_image_generate` is the one gate in this group that checks the label: it refuses
release when either the prompt or the conversation context is private.
A `declassify` anywhere else is almost certainly a
violation, and it can only be written inside the policy layer: `Declassification::authorise` is
`pub(in crate::policy)`, so no other module and no other crate can mint one at all. Every file
that declassifies is pinned with a count in [specs/labels.md](../specs/labels.md), so
`make check-spec` fails on a new one until somebody records it there, which is where a reviewer
is asked whether it belongs. The gates themselves are pinned the same way, because a reshape
releases content to a closure the driver wrote and hands back a value that is still labelled, so
a new call site needs no `declassify` of its own and would otherwise move nothing. The ten
functions that lower confidentiality for a write into the workspace or give bytes a trusted label
(`declassify_into_workspace`, `declassify_written_into_workspace`,
`declassify_checkout_into_workspace`, `promote_a_tool_list`, `promote_a_server_move`,
`adopt_edited_body`, `promote_vetted`, `promote_vetted_picture`, `promote_confined_read` and
`promote_reference_for_read`) are counted per file in
[specs/labels.md](../specs/labels.md) as well, so a new caller of one fails `make check-spec`.
`accept_reference` builds no label and is counted the same way, because it turns the planner's
argument into a slot name. A new caller of any of them is read for what it passes in: an
argument the planner wrote is the only thing that may reach `promote_confined_read` or
`accept_reference`.
Nothing checks the destination or the grant a caller passes, so a reviewer reads the new caller.
`note_for` in `crates/agent/src/tools.rs` is pinned the same way. It is the one function that takes
a closure from its caller and forwards it to a gate: a new caller of it writes such a closure
without touching the gate.

**4. A `Labelled` built by hand.** Never construct one to give a value a better label than its
inputs had. That is laundering, whichever crate it happens in. If a value derived from
untrusted input has to be trusted for something to work, the design is wrong, not the label.
No check can tell this shape from the rest: the constructor is how the program labels its own
data, so it is used everywhere legitimately, and only a reader can say which is which. Where
[specs/labels.md](../specs/labels.md) pins a constructor with a count per file, a new site moves
that count and `make check-spec` fails until somebody records it, which puts the question in front
of a reviewer without answering it.

Seventeen places do branch on untrusted bytes, deliberately. Three are in the kernel, the fourth is
the search in `bravebot-agent`, the fifth is the wording of the `lsp` diagnostics sentence from
the counts a server computed, in `crates/agent/src/lsp.rs`, the sixth is `read_git`, also in
`bravebot-agent`, the seventh is the text-or-binary sniff and decoding of a read of an unvouched
file, in `Workspace::survey`, `Workspace::read` and `Workspace::page`, the eighth is the
choice of which parts of a tool result are taken, in `ToolResult::output` and `ContentBlock::picture`
in `crates/mcp/src/protocol.rs`, the ninth is the read of a processor's answer for one number or
for an `apply` step's rows, in `crates/choice/src/number.rs` and `rows.rs`, the tenth is the trigger
listener's reading of a request's framing, path, signature and body length, in
`crates/cli/src/trigger.rs`, the eleventh is the device listener's reading of a connection
before it is a device, in `crates/listener/`, the twelfth is the comparison of the sender of a
server's event with the senders the person listed, in `StdioServer` in `crates/mcp/src/stdio.rs`,
the thirteenth is the read of a tool's result against the shape the person declared for it, in
`crates/mcp/src/shape.rs`, the fourteenth is the read of a delegate's answer against the shape
its definition declares, by the same reader, through `Policy::read_a_delegate_answer`, and the
fifteenth is the read of a team message from a delegate whose context met untrusted content, its
typed fields by the same reader against the shapes the board declares and its recipient against
the board's declared names, through `Policy::before_team_message`, `Policy::a_declared_recipient`
and `Policy::a_declared_group`, with its reference ids looked up in the sender's own quarantine by
`Policy::accept_reference_for_message`, which branches on whether the slot an id names holds text,
is a picture, is unread, is empty, is bound to a file or holds a decoding, and with the fields' total length deciding the refusal of a
message over the character bound, and the sixteenth is the choice of which parts of an external
worker's messages are read, in `crates/peer/src/lib.rs`, and the seventeenth is the read of a remote agent's card
and reply, in `crates/peer/src/a2a.rs`.
All seventeen are named under
Known costs in [specs/labels.md](../specs/labels.md), because an unlisted exception is
indistinguishable from a violation. A further one that mints a witness of its own moves a pinned count and so cannot arrive
quietly. One added inside a function that already holds a counted `declassify` moves nothing: the
counts pin how many times the bytes are released, not how many decisions are then taken from them,
so `crates/core/src/policy.rs` still has to be read rather than counted. `crates/core/src/vetting.rs`
holds no `declassify` and so no count either, and the third exception reads its word there, out of
bytes `policy.rs` released. The fourth holds none either: `Workspace::grep_shaped` in
`crates/agent/src/workspace.rs` opens files with `std::fs::read_to_string` and compares each line
with `Regex::matches`, and no pinned symbol counts that, so a second comparison of the same kind
elsewhere is found by reading the diff. What the comparison decides reaches the planner through
the `search` function in `crates/agent/src/tools.rs`, whose releases are counted gates. The sixth
is the same shape in `crates/agent/src/git/`: `Repository::search_blob` and `Repository::patch`
compare a blob's bytes, `Repository::show_blob` counts a blob's lines to decide where a show of a
file stops and whether its `offset` is past the end, and `Workspace::read_git` labels the answer from the paths shown, each asked
under every name its file has ([TRUST-4](../specs/trust-map.md#TRUST-4)). The shown path names choose
which files are looked up and no blob byte does, and a lookup only adds a name, which can only lower
the label. A comparison added to a fourth file there is found by reading the diff as well.
The seventh is the same shape: `bravebot_filetype::looks_binary` and `decode_text` hold no
`declassify`, so a second sniff or decoding of untrusted bytes elsewhere is found by reading the
diff. The eighth is the same shape in `bravebot-mcp`, which is not the driver: it holds no
`declassify`, the `Labelled::new` sites it labels with are counted, and a second comparison of a
server's `type` or `mimeType` elsewhere in the crate is found by reading the diff. It also holds the
read of an `elicitation/create` request's schema (`ElicitationRequest::from_line` in the same
file), which compares each property's `type` with `string`, `number`, `integer` and `boolean` and
looks for `enum` or `oneOf`, to decide whether the request is a form; it reads no title,
description, default, label or message in a condition, and the driver receives the words only as
untrusted values for a display gate. The same read also compares the `mode` with `form`, the schema's
`type` with `object`, the number of properties and of options with 16, each property's name with the
names in `required` (to mark the field required), the length of `enumNames` with that of `enum`, and
the JSON type of a `const`, a `default`, a `title` and a `description`. In `bravebot-agent` the driver
matches on `FieldKind`, `FieldDefault` and the `required` flag of the result, which are an
enumeration the crate chose and a flag, and compares no text. A comparison of a title, a description, a
default, an option's label or the message, in either crate, is a violation of shape 1.
What the driver does with the sorted result is to mint a reference for each part and tell the planner how many
parts were left out, so a new branch in `bravebot-agent` on a picture's bytes, or on anything but
the count and the type from the list, is a violation of shape 1.
The crate also sorts how a call ended from what the server wrote. `isError`, an error reply, a
reply it cannot use and a line past 16 MiB are replies, and a connection closed with no reply and
a bound that passed are not. Whether a plan run goes on is decided by one thing in that sorting,
which is whether a reply arrived, so a branch in a plan run on which kind of reply arrived is a
violation of shape 1, except in an `apply` step, where a call the server reported failed (`isError`,
an error reply or a reply the client cannot use, never the reply's text) skips the calls of that step
that depend on it ([MANIFEST-16](../specs/manifest.md#MANIFEST-16)).
The ninth is the same shape in `bravebot-choice`, which is not the driver: it holds no
`declassify` and no `Labelled::new`, and the text reaches it only through `Policy::read_a_number`,
`Policy::number_a_list` and `Policy::resolve_proposal`, whose uses are pinned; the first gives back
one byte labelled as the answer was. A second comparison
of an answer's text anywhere else in that crate is found by reading the diff. What the driver does
with the byte is carry it: as a `Labelled<u8>` in the slot store, as an opaque `Carried` into
`bravebot_mcp::protocol::with_choice`, and as digits for the person's screen from
`Policy::choice_for_display`. A comparison of the number, a branch on it, a different sentence to
the planner for any value of it, or a reader whose failure depends on what the answer said is a
violation of shape 1. A second function that releases an answer's text to another crate's function
is one of shape 3 and moves a pinned count. A copy of an answer's text kept for a later call in a
`static`, a `thread_local!`, interior mutability, a lock or an atomic in that crate fails
`the_reader_of_a_number_keeps_nothing_between_calls`; a lazy cell from another crate or a leaked
box does not, and is found by reading the diff. A `Carried` turned into a number in
`bravebot-core` or `bravebot-agent` is one of shape 3 as well, and moves the count of
`Carried::into_wire`.
The crate reads an `apply` step's lists and rows the same way, through two more pinned gates:
`Policy::number_a_list` hands it a read's reply to number the entries that hold the fields the plan
takes, and `Policy::resolve_proposal` hands it the processor's answer, which it resolves against the
plan's shape and those entries, typing each value as the server's list declares and dropping and
counting each row that does not fit. `Policy::keep_applied` works out which calls the person's
ticks keep and which a failed call takes with it, and `Policy::proposes_nothing` whether there is
any call. The driver carries the resolved list to the server and the call numbers it is handed, and
reads it only through `Policy::proposal_for_display` to draw it for the person (the question, the
outcome list and the count of dropped rows on the step's line), which no effect and no model reads.
A branch in the driver on a resolved value for anything else is a violation of shape 1.
The tenth is the trigger listener in `crates/cli/src/trigger.rs`, which is not the driver and holds
no `declassify`. It decides from the request line and headers only: the framing refusals of
`parse_head` (method, version, `Transfer-Encoding`, `Content-Length`, a path that is not a name),
the `Content-Length` against the cap, the path as a name among the person's own entries, and the
signature against the person's secret. The body is carried to the run's standard input and read by
nothing, so a branch on any byte of the body, or a header or path suffix that selects a trigger, an
event, a flag, a directory or a limit, is a violation of shape 1.

The twelfth is the same shape in `bravebot-mcp`, which is not the driver: it holds no
`declassify`, and the one `Labelled::new` that holds an event (`HeldEvent::new`) is counted. The
comparison is `StdioServer::note` in `crates/mcp/src/stdio.rs`: the sender a server wrote is
compared whole and byte for byte with the senders its declaration lists, and the length of the
sender and the text with 16 KiB and the events held with eight. The driver receives the events held,
labelled as the capability labels everything the server returns, and a number of events dropped.
A second comparison of a sender, a text or an event's length anywhere else in the crate is found by
reading the diff. A comparison in `bravebot-core` or `bravebot-agent` of any byte of an event, a
sentence the driver writes from a sender or a text, a different wake-up for any event's content, or
a count that holds a sender is a violation of shape 1. The label of the held event is never chosen
from the sender.

The thirteenth is `bravebot_mcp::shape::read` in `crates/mcp/src/shape.rs`, which is not the driver:
it holds no `declassify` and no `Labelled::new`. It is handed a tool's result text for the width of
one call by `Policy::read_a_shaped_result`, parses it as one JSON object, and compares each key and
value with the shape the person declared for that tool. It returns nothing, or a text it writes
from a fixed template, the person's own field names and enum words and the driver's own formatting
of numbers. The only characters of the result in the output are those of an id, looked up in a
fixed alphabet. The policy layer branches on one bit, whether the reader returned a text, and
labels that text `(T,pub)` on the declaration. A comparison of any byte of a result in
`bravebot-core` or `bravebot-agent`, a path where the output keeps text of the result outside an id,
or a label chosen from the result is a violation of shape 1. A server declared trusted is not this
entry: nothing is compared, and the whole text is released on the declaration alone.

The eleventh is the device listener in `crates/listener/`, which is not the driver and holds no
`declassify`. It decides from the key a connection showed, its first line, and a proof and a code:
`public_key_hash` reads the one place a P-256 key is in a certificate, `first_line` and `begin_of`
read at most 4,096 bytes as a request to pair, and the proof and the code are checked by the
library's equal-time comparison. The label a phone gives itself is carried to the person's screen
escaped and compared with nothing. A paired device's lines reach a service that holds no way to a
session. That service reads a line by method, as a client's is read. A line it can read as a
request asks to read or to control as its method says, and every other line asks to control. A
branch on any other byte of a connection, or a way from that service to a session before the scope
check and the destination policy exist, is a violation of shape 1.

A count that comes from file-type metadata is not one of the seventeen. A listing or a search tells the
planner how many symbolic links its walk did not enter. The walk reads each directory entry's file
type, which is not file content, and counts the links. The planner is given a number with no name
and nothing to branch on, and nothing in the driver branches on it: the count is released beside
the other shape facts of the result (the cap, the unreadable-directory flag) through the existing
`declassify` in `list_files` and `search`, which adds no use of `declassify` to the source. A change that put a link's
name or target in that sentence, or that read the target to decide what to say, would be a violation
of shape 1 or 3 and is not covered by this paragraph.

The count of search lines cut at the match-line cap (SEARCH-16) is the same class as the links
count. It is derived from the lengths of untrusted lines and not from their text, it is released
through the existing search release (`authorise_display_release`), and the driver branches on it
only to choose a fixed sentence (`shortened_note` in `crates/agent/src/turn/sentences.rs`, where
`shortened == 0` says nothing). A change that put the text of a cut line in that sentence, or that
chose the sentence from anything but the count, is a violation of shape 1 or 3.

The same holds for the counts of files and subdirectories a bounded listing left out of each
directory it cut (LIST-5). In `walk_filtered` in `crates/agent/src/workspace.rs` the walk sorts a
directory's files by name, drops each file the include pattern does not match or a permission rule
covers, and keeps the first 200 of the rest. Which 200 are kept is decided by that name order, which
is the order that already decides what the cap over the whole walk keeps. It then sorts the
directory's subdirectories by name and keeps the first 200 of those the walk's existing filters
leave (ignored directory names, links, the stores and the permission rules), whether it goes into
them or stops at them, from a budget the files do not spend. The count of files left out is taken
after the include pattern and the rules, which the walk applies to every file it reports whether or
not a cap applies. The count of subdirectories left out is taken after the rules, so a subdirectory
a rule covers is not counted, and the include pattern does not apply to directories. A walk made
for `repo_map` also sets aside each file the trust map does not vouch for and counts it as
unvouched, without adding it to the files held against the cap. That is decided from
the trust map's answer for the file's path alone and no byte of the file is read. A cut directory is
recorded under the name its caller passes to `walk_filtered`.
`Workspace::list` passes the walk root's name once, `.` when the resolved directory argument is the
workspace root and its relative name otherwise, and each recursive call passes the relative name it
built for the subdirectory. No name read from a directory entry is tested to tell the root from a
subdirectory. A directory has one record in `partly_listed` however it was cut: the pass over its
files adds the record when files were left out, and the pass over its subdirectories adds it when
none exists and otherwise adds to the subdirectory count of the one that does. Each cut directory
counts as one entry against the cap over the whole walk, in `Collected::len` during the walk and in
`at_the_cap` after it. `Workspace::list` sets `at_the_cap` when the files, the directories stopped
at and the cut directories together pass that cap, and sets
`truncated` to `at_the_cap || !partly_listed.is_empty()`. It sorts the cut directories by name and
truncates them to what the cap leaves after the files and the directories stopped at, the same sort
by name and truncation it applies to those two lists. Each pair of counts and `at_the_cap` are
released inside the existing release in `list_files`, as a pair of numbers for each directory, and
each pair reaches the planner as numbers beside the directory's reference. The driver branches on
them in these places: the comparison of the files taken from a directory with 200, whether the
count of files left out is above zero, the comparison of the subdirectories taken from it with 200
(`taken_directories >= most`, a count of directory entries kept by the filters above, no name
read), and whether the directory already has a record, in the walk; whether any directory was cut,
whether any cut left files out, whether any left
subdirectories out and `at_the_cap`, which together choose the sentences in `list_files`
(`listing.at_the_cap || !cut_per_directory`) and in `listing_capped_note` in
`crates/agent/src/turn/sentences.rs` (`cut.is_empty() || at_the_cap`); and each count's value,
which `left_out_clause` compares with zero to decide whether to say it and `tally` compares with 1
to write "file" or "files" and "subdirectory" or "subdirectories". Apart from the include pattern,
the rules, the fixed list of ignored directory names, the resolved directory argument and the name
order above, no name is in any of these conditions. A change that put the directory's name in the
sentence, or chose which directories to cut or how to word the sentence from a name, would be a
violation of shape 1 or 3 and is not covered by this paragraph.

A listing's walk is also stopped by a clock and does not open a subdirectory a pattern cannot match
beneath, and neither is one of the seventeen. `Workspace::list` gives the walk a deadline,
`search.maxSeconds` from the time of the call (LIST-4), and `walk_filtered` asks it before each file
and each subdirectory. That compares the time with the deadline and no name, decides where the walk
stops and never which names it keeps, and is recorded as one flag released inside the existing
release in `list_files`, which reaches the planner as one fixed sentence with no name. A search's walk
and a repository map's have no clock. The prune is `Wanted::could_hold_an_admitted_path`, which
compares the expanded pattern with the subdirectory's relative name by `glob::could_match_beneath`,
read the two ways `Wanted::admits` reads a file's path (LIST-3). It runs after the rules and after
the 200-subdirectory count and the depth stop, so what a bounded walk takes, names and leaves out is
the same as with no pattern, and it only skips the descent. It reads no file's bytes and no entry the walk did
not meet, and its one condition is on the include pattern and the directory's name, which the
sentence above already lists. A name in a sentence, or a choice of what the walk keeps made from a
name other than the pattern's comparison with it, would be a violation of shape 1 or 3 and is not
covered by this paragraph.

The reason in the sentence for a checkout's refused filesystem entry (SANDBOX-25) is chosen from
the entry's spelling by `resolve` in `bravebot-sandbox`, which already decides from that spelling
whether the entry is refused. It is a branch on bytes a checkout wrote whose result reaches the
planner. It is one of six sentences the driver wrote, it carries no byte of the entry, and it
changes no effect, so it is recorded under Known costs in
[specs/labels.md](../specs/labels.md) and is not counted among the seventeen. A sentence that put any part of the
spelling in it, a reason outside the closed set, or a choice made from the spelling for another
purpose is a violation of shape 1.

Whether a session directory's `.git` is a file or a directory is file-type metadata, like the link
count above. The failure sentence for a git step (`crates/agent/src/confine.rs`, SANDBOX-19) reads it with
`symlink_metadata` and branches on the kind, which says whether the checkout is a linked worktree
or a submodule. It never opens the `.git` file: the `gitdir:` line it holds is the checkout's
content, and a change that read it, or named the directory it points to, would be a violation of
shape 1.

The number a checkout gets (CHECKOUT-5, `highest_number` in `crates/agent/src/git/checkout.rs`) is
read from the names of directory entries, which a checkout or an earlier session may have written.
The driver lists `checkouts/<key>` and the repository's `worktrees/` directory, reads at most 10,000
names from each, and keeps the highest name that is `c` and one to six digits. It opens no entry and
reads no content. The result is one number of at most six digits, used only to number the next
checkout. The refusal for taken numbers names the checkout's path, which holds digits derived from
that number and no other part of a name. No label, gate, rule or effect depends on the number, and
nothing is chosen from it but the next checkout's number. A change that put a name or a longer
number in a sentence, or that chose
anything but the checkout's number from a name, would be a violation of shape 1 or 3 and is not
covered by this paragraph.

Whether the way to a path goes through a link whose target is a network path
(`bravebot_filetype::network_path::reaches_a_network_path`, used by `destination`, the skill, agent
and instruction-file loaders and the `@` list) decides one thing: whether the link is followed. It
is a branch on the text of a link's target, which a checkout wrote, taken before any call follows
the link. Its only effect is that a call does not happen, because on Windows a call on a share
connects to the host it names. The target is read with `read_link`, no byte of a file is read, no
part of the target reaches the planner, a sentence or a label, and no label is built or changed. A
change that put part of a target in a sentence, or chose from it anything but whether to follow,
would be a violation of shape 1.

Whether a `gitdir:` or `commondir` value in a checkout's `.git` file is a network path decides one
thing: whether that value is followed (`is_network_path` in `bravebot-filetype`, used by `find_git` and
`origin_of` in `bravebot-session` and by `linked_git_directory` in `bravebot-agent`). It is a branch
on the text of a value a checkout wrote, taken before any call is made on it, and the text is
already what those functions branch on to find the file's `gitdir:` line. Its only effect is that a
read does not happen, because on Windows a call on a share connects to the host it names. No byte of
the value reaches the planner, a label or an effect, and no label is built or changed. A change that
put any part of the value in a sentence, or chose from it anything but whether to read, would be a
violation of shape 1.

Whether a directory name is refused as a network path (`is_network_path`, in
`existing_directory` through `is_refused_as_a_typed_network_path`, and in
`refuse_network_path_from_settings`, both in `bravebot-agent`, which `opening::named_to_open`, the ACP
`additionalDirectories` adapter and `request_path` call) is the same shape. The name is a typed one or
an entry of
`additionalDirectories`, which a checkout may have written, and the branch is on its text alone,
taken before the name is joined, expanded or resolved. Its only effect is that the file system is
not asked about the name, which on Windows would connect to the host it names, and a refusal that
the session reports with the name and a fixed reason. No byte of a file is read, no label is built or
changed, and the reason is a sentence the driver wrote that holds no part of the name. A change that
chose the reason from the name, read the name's host, or let the text decide anything but whether to
resolve, would be a violation of shape 1.

Whether a `bravebot://open` link's `dir` is refused as a network path (`parse` in
`crates/cli/src/deep_link.rs`, and `place`, which sends one home without asking `listed` or the file
system) is the same shape. The link is the person's own command-line argument, decoded in the
command-line program, and is not content any context holds. The branch is on the text of `dir` alone,
`bravebot_filetype::network_path::is_network_path`, taken before a `Path` is made of it. Its effect is that the
link starts nothing, with a sentence the driver wrote that holds no part of the path, and that the file
system is not asked about the name, which on Windows would connect to the host it names. No label is
built or changed. A change that put the path in that sentence, or chose from it anything but whether to
refuse, would be a violation of shape 1.

`Workspace::landing` answering `NotText` for a name that lands on a name that is not UTF-8, and the
`hard_links()` arm that answers `None`, decide from file-system metadata (link status and whether a
file name is UTF-8). They only add a refusal or a question, and neither reads file bytes. A change
that read a file's content to decide either one would be a violation of shape 1.

`Workspace::names_of_a_linked_file` and its use in `refused_source` are the same class. The link
count, device and inode of the file a `<` source lands on, and the names the walk of the open
directories finds with that identity, decide whether the source is judged under another name and
whether it is refused because a name was not found. They add a refusal, and nothing from a file's
bytes or from a name is spelled into a label or a sentence. A change that read a file's content to
decide either one would be a violation of shape 1.

`Workspace::second_paths_of_a_landing` and its use in `refused_source` are the same class. They
compare the device and inode of the directories above where a `<` source lands with those of the
working directory and the added directories, and they branch on path ancestors and on whether a
name is UTF-8. The source is then judged under its spelling beneath each open directory that is the
same directory. It adds a refusal, and no file's bytes are read. A change that read a file's
content to decide it would be a violation of shape 1.

The wording of the refusal `refused_source` gives for a `<` source in a `run` line depends on where
a link leads and on whether a path exists. That is the same class as the `.git` and `hard_links()`
exceptions above: a path and file system metadata, and never file bytes.

The same holds for whether a `run` line is refused for standing for more than 100 names, or for
reading more than 4,096 directories (CMDLINE-4), and for a pattern reaching a name that is not valid
UTF-8. The compile compares how many names the patterns matched with the bound, and the refusal
states the cap and no count taken from the directory, so
no number out of a directory nobody vouched for is spelled into a sentence the driver writes. The
refusal for a name that is not valid UTF-8 is one fixed sentence that carries no name, no
rendering of one and no count. What
remains is one bit per call, whether the count passed the bound or whether a name the pattern
reaches is not text, which
[specs/labels.md](../specs/labels.md) lists under Known costs. A change that spelled the count, or
chose the sentence from a name, would be a violation of shape 1 or 3 and is not covered by this
paragraph.

A `run` line with a `~` whose home directory is not valid UTF-8 is refused the same way, and the
home is not a name read out of a directory. `home::profile` reads it from the person's own
environment, so no checkout, file or directory supplies it and no untrusted byte decides anything
about it. The refusal is one fixed sentence the driver wrote, holding no byte of the home and no
count, and it is raised before a command rule or a walk is asked about the word, so neither learns
anything from it. What remains is one bit about the session, whether this machine's home can be an
operand, which is the same kind of bit as whether it has a home at all. A change that put a byte of
the home in the sentence, or chose the sentence from the home's text, would be a violation of shape
1 or 3 and is not covered by this paragraph.

The same holds for whether a `run` line is refused by a `deny` command rule, or requires approval by
an `ask` one, according to the names a pattern in the line matched (PERM-1, CMDLINE-4). The rule is
matched against each stage's program word and complete expanded argv, and also against what is left
of it after each leading wrapper (PERM-20), and matching the words as written would let
`cat incoming/*` pass `Bash(cat *.pem)`. The compile checks the command rules after
each stage's operands are expanded and stops at the first stage the compiler checks that a deny rule covers, and the refusal
names that stage's program and no operand. The compiler checks a stage before it compiles the
substitutions of that stage's assignments, so where both are covered the refusal names the enclosing
stage, although the compiled plan lists a substitution's steps first. On a line of several stages the names therefore decide
which of the line's programs the refusal names, so the planner learns a choice among the line's
stages and not one bit. The planner wrote every program word and the number of stages, so nothing
the refusal spells is new to it, and a single-stage line gives one bit. A refusal that names no
program for the whole line would remove the choice, and is not done because CMDLINE-4 has the
refusal name the program. A line an `ask` rule covers goes to the permission mode and then the
confirmer: where the mode answers it, no question is put, and otherwise the person is shown the
expanded plan. A person can decline the run, and their optional note (PROMPT-12) changes how the
refusal ends, so that sentence follows their answer and not a name. Where the request needs an
interactive answer and nobody can be asked, the line is declined automatically with no note and the
planner is told so. What the planner observes therefore depends on the permission mode as well as
on the names, and the automatic decline gives one bit. An ordinary `ask` match does not refuse the
line at compile time. The 8.3 short-name check is a separate guard (PERM-5) that can refuse at
compile time while a `deny` or `ask` command rule is in force, and this paragraph does not widen it.
A configured `allow` rule is
matched against the same expanded argv as written, with no wrapper looked through, so the names also decide whether an `allow` rule supplies
approval. A line is granted only when every stage is granted (PERM-6), and private input, a requested
scope, a write, a line that runs outside the workspace root without every stage vouched for, and an
assignment come before an `allow` rule in the choice of the approval reason, so they prevent an
`allow` rule from answering the approval question, and a `deny` rule is applied at compile time, before
any approval question (MODE-6). Where an `allow` rule grants the line, no question is put, so the
names decide whether the question is put, with the same limits. Where an `allow` rule takes precedence
over directory-trust approval, both run the line unasked, but only directory-trust approval applies the
per-line closed network profile to an otherwise open session (RUN-5), and a line granted by a rule
keeps the network the session had. The names that decide whether a rule matches therefore also decide
which network profile the line runs with. The information in each is
listed in [specs/labels.md](../specs/labels.md) under Known costs. A change
that spelled an operand, a name or a count in the refusal or the decline, or chose the sentence from
one of them, would be a violation of shape 1 or 3 and is not covered by this paragraph.

A measurement of file names, lengths and modification times that the driver compares and reduces to
one bool is not a branch on untrusted content, for the same reason an exit status is not. The work
record's write signal for a `run` line (`crates/agent/src/workspace/tree_mark.rs`) is one: the
driver opens no file, reads no content or name into a decision (the only name match is against a
fixed list of skipped directories), and the count is made from one fact. A program can make that
fact true or false by what it writes, as it can with its exit status. A reviewer who sees a new
measurement of this kind checks the same three things: no file is opened, no name or content appears
in a condition, and one bounded fact reaches a count or a decision. A measurement that fails any of
them is a violation of shape 1 or 3 and is not covered by this paragraph.

The same comparison also lists the paths that differed, for the trail alone
([TRACE-14](../specs/trace.md#TRACE-14)). The driver compares listed names with each other, to match
the two listings and to list each path once, and with nothing else. Whether
a name is text, and how many there are past 1,000, decide only what that record holds. For a line or
a job, whether the list is empty or incomplete decides only whether the record is written, and a kept
checkout's record is written whatever its status found. A change that read a
listed name into a condition, or handed the list to anything but the trail, would be a violation of
shape 1.

The choice of a candidate spelling in `read_file` (READ-11, `Workspace::respelled_when_missing`) is
a measurement of the same kind. The candidates are built from the name the planner typed alone,
each is probed by path for whether it is a regular file, and the first that is one is chosen. No
directory is listed, no filename read from disk enters a condition, and the result is one bounded
fact: which of a fixed few variations of the typed name is there. The spelling chosen carries the
label of the typed argument. The hint that a space may differ in kind is added by `read_file` from
the typed name only, and is not added for a read through a reference.

The session view's byte bound (RPCVIEW-9) and the host's queue bound (HOST-8) in `bravebot-ui-bridge`
are measurements of the same kind, outside the driver. Each takes only the serialized length of a row
or a line, adds it to a running total, and compares the total with a fixed budget. No content is read
or altered, and the result is one bounded fact: how many of the oldest rows to drop, or whether the
connection is too far behind. A label, a kind or any part of a payload in that comparison would be a
violation of shape 1 or 3 and is not covered by this paragraph.

The size bound on a written file's text in the editor bridge (`fits` and `WRITTEN_TEXT_BYTES` in
`crates/ui-bridge/src/wire.rs`, ACP-12) is a measurement of the same kind. Whether the diff of a
landed write is sent depends on the length of file content nobody may have vouched for: the
bridge adds `String::len` of the old and new text and compares each with a fixed budget. The text
is moved into the item and is not read, searched or altered, and the result is one bounded fact:
whether a diff is sent. A reviewer who sees the texts compared, matched or searched, or the item
chosen from anything but the two lengths, has found a violation of shape 1 or 3. The same holds
for the count of lines of a command's output, which the agent's release cuts to a fixed figure.

`load_skill` also names the directory a project skill's link lands on inside the workspace. That
path is file-name content, so the rules and the trust map are asked about it first, and only a path
they let the planner read is examined further: it is dropped when it equals the name the skill is
found under or holds a control character, the same filter `files_beside` applies to each file name
before it is offered. Nothing is compared or searched in a path they refuse. A landing that is
refused, outside the workspace or not text leaves the skill with no listed file, because the files
are listed from that landing. Whether a link is on the way is read from the file type of each
component of the skill's path, with no name or content in a condition.

`turn::goal` (`crates/agent/src/turn.rs`) is the goal gate, and it has more than one consumer: the
goal judge of a session (`crates/cli/src/goal_run.rs`, the TUI and the UI bridge) and the rubric
judge of `skill eval` (`judge_rubrics` in `crates/cli/src/skill_eval.rs`, SKILLEVAL-7). Both put
the judge's reply through `Policy::present` and read it only as a `Verdict` the gate released. A
consumer that branches on the text of the reply, or on a verdict the gate did not release, is a
violation of shape 1, and a path that releases the reply's text around `Policy::present` is one of
shape 3. The skill eval branches only on the released `Verdict` variants and on the `Rubric` enum
built from them. It counts a withheld verdict and a request that was denied or failed apart, and
reads the text of neither.

The quiet-run `silent` bit ([SCHEDULE-9](../specs/schedule.md#SCHEDULE-9),
[CLI-12](../specs/cli.md#CLI-12)) is not one of the seventeen either. Only when `Task::check_quiet_marker`
is enabled for a `--quiet` scheduled firing (`BRAVEBOT_SCHEDULE_ENTRY` beside
`BRAVEBOT_SCHEDULE_QUIET=1`), `is_silent_answer` in `crates/agent/src/turn/result.rs` checks
`answer.label().is_trusted()` while the policy is open and reads only a trusted `Outcome::answer`
through `Policy::read_trusted_content` to test whether its trimmed text equals `[SILENT]`. The CLI
emits that single driver-computed boolean as `"silent"` on the `--json` result object, and
`bravebot-schedule` scans only that top-level boolean outside JSON strings to decide whether to skip
`--deliver-to` on a `--quiet` entry. It never decodes `reply` or any untrusted field. A change that
decodes `reply` outside `Policy::read_trusted_content` or lets an untrusted answer set `silent` to
`true` is a violation of shape 1 or 3 and is not covered by this paragraph.

A provider-stated cost (`usage.cost` and `usage.currency`, [BACKEND-31](../specs/backends.md#BACKEND-31),
[SESSION-43](../specs/sessions.md#SESSION-43)) is kept or dropped by a validity filter in
`bravebot-aichat`: it is kept only where it is a finite JSON number, not negative and at most 1e9,
and the currency is absent or `USD`. That is a branch on bytes a service wrote, in a crate that is not
the driver and holds no `declassify`. It decides only whether the number is kept. No limit, budget,
stop, route or label reads it, so it is recorded under Known costs in
[specs/labels.md](../specs/labels.md) and is not counted among the seventeen. A change that lets a
limit, a gate or a label depend on the stated cost, or that keeps a word from the reply, is a
violation of shape 1.

The resend of a read-only language server request ([LSP-7](../specs/tools/lsp.md#LSP-7),
`send_read_only` in `crates/lsp/src/server.rs`) compares the JSON-RPC error code a server wrote with
-32801 and -32802. That is a branch on a number a server chose, in a crate that is not the driver.
It decides only whether a request the planner already asked for is sent to the same server again,
within five sends and about six seconds. It is recorded under Known costs in
[specs/labels.md](../specs/labels.md) and is not counted among the seventeen. A resend chosen by the
error's message or data, a resend of a method outside the closed list, or a sentence that differs by
the number of sends is a violation of shape 1.

The voice mint reply (`mint_client_secret` in `crates/voice/src/openai.rs`) is refused on its shape:
the body is cut or over 16 KiB, is not a JSON object, or holds no non-empty string `value` (or
`client_secret.value`). That is a branch on bytes a service wrote, in a crate that is not the driver.
It decides only whether the voice session starts, the refusal names no text of the reply, and the
secret is carried unchanged into the upgrade request's `Authorization` header. It is recorded under
Known costs in [specs/labels.md](../specs/labels.md) and is not counted among the seventeen. A change
that reads another field of the reply, or lets the value choose the host, is a violation of shape 1.

## The inverse mistake: inventing a violation

This rule is about content that could reach the planner or steer a turn in progress. It is not a
general prohibition on reading bytes that arrived over a network, and it says nothing about this
program's own configuration and startup.

`GET /v1/models` is the example to keep in mind. It is fetched before any session, from the endpoint
the user configured, so a person can pick a model off a list they read. It carries
`Label::untrusted_public()` because that label records *where bytes came from*, not that the data is
injection-sensitive, and the code already branches on it freely: `usable` filters on
`capabilities`, compares `access` against `premium`, and `adopt_window` takes a number out of the
same response to decide when a conversation is shortened. None of that is a violation, and an
argument implying it is has misread the rule.

So before reaching for a trust or label argument, ask whether the bytes could reach a model's
context or influence a turn already running. If they could not, the question is an ordinary
engineering one: latency, offline behaviour, staleness, how many code paths. Argue it on those
terms.

**Why this is worth a section.** A wrong trust argument reads exactly like a safety feature, which
is the same thing that makes a real violation hard to spot, and it is more likely to be waved
through than a plain design mistake. It also talks you out of the better implementation for a reason
that does not exist. Getting the scope of the rule wrong in this direction is a real cost, not a
harmless excess of caution.

## Going looking, rather than waiting for a diff

Everything above is a review pass, and a review pass only sees what somebody wrote this week. The
[security-audit skill](../../agents/skills/security-audit/SKILL.md) is the same four shapes turned
on the whole tree: it enumerates every site each shape could hide in, reads them in lanes, tries to
disprove what it finds, and files one issue per finding that survives. It skips anything the tracker
already holds, open or closed, and it does not create a label.

`make check-security` is its deterministic half, and it holds the three things this document
cannot. The count above has to agree with the one in [specs/labels.md](../specs/labels.md), because
two documents disagreeing about how many exceptions are admitted is how an unlisted exception
becomes invisible. Shape 3's gates have to be counted and not merely named, and so does any function
that hands a caller's own closure to one, since neither moves a count that already exists. And shape
4 says only a reader can tell a laundered label from a sound one, which is
true of a single site and not of the surface: a spec can pin how many places construct a `Labelled`
just as it pins how many release one, and a new site then arrives red rather than unread.
